//! The conditional format rules a formula decides, calculated for the render.
//!
//! The layout has no evaluator, so the facade calculates what a formula
//! decides before the layout runs: an `expression` or `timePeriod` rule and a
//! `cellIs` rule with a formula for an operand become the cells they mark
//! (`CfKind::Matched`), and a colour scale, data bar or icon set whose value
//! is a formula gets its number. Every formula is read from the top-left cell
//! of all the ranges of its format together, as Excel reads it, and calculated in each cell
//! of those ranges the render prints. A formula that cannot be calculated
//! leaves its rule out, with a diagnostic that says why.

use std::collections::BTreeSet;

use oxoffice_xlsx_calc as calc;
use oxoffice_xlsx_oxml::conditional::{
    CfKind, CfRule, CfValue, Cfvo, ConditionalFormat, FormulaRule,
};
use oxoffice_xlsx_oxml::{CellRange, CellRef};

use crate::recalc::Evaluator;

/// Whether a rule of `formats` needs a formula calculated.
pub(crate) fn needs_calculation(formats: &[ConditionalFormat]) -> bool {
    formats
        .iter()
        .flat_map(|format| &format.rules)
        .any(needs_formula)
}

fn needs_formula(rule: &CfRule) -> bool {
    match &rule.kind {
        CfKind::Formula(_) => true,
        CfKind::ColorScale(scale) => scale.values.iter().any(is_formula),
        CfKind::DataBar(bar) => is_formula(&bar.min) || is_formula(&bar.max),
        CfKind::IconSet(set) => set.values.iter().any(is_formula),
        _ => false,
    }
}

fn is_formula(cfvo: &Cfvo) -> bool {
    matches!(
        cfvo.value,
        CfValue::Formula(_) | CfValue::PercentFormula(_) | CfValue::PercentileFormula(_)
    )
}

/// Calculates the formulas of the rules of the conditional formats of the
/// sheet at `sheet`, in the cells of `bounds` (what the sheet prints).
pub(crate) fn calculate_rules(
    evaluator: &Evaluator<'_>,
    sheet: usize,
    formats: &mut [ConditionalFormat],
    bounds: &[CellRange],
) {
    for format in formats {
        if !format.rules.iter().any(needs_formula) {
            continue;
        }
        let Some(base) = base_of(&format.ranges) else {
            continue;
        };
        let cells = printed_cells(&format.ranges, bounds);
        let calculator = Calculator {
            evaluator,
            sheet,
            base,
            cells: &cells,
        };
        for rule in &mut format.rules {
            if let Some(why) = calculator.calculate(rule) {
                let name = match &rule.kind {
                    CfKind::Formula(formula) => formula.kind.clone(),
                    CfKind::ColorScale(_) => "colorScale".to_owned(),
                    CfKind::DataBar(_) => "dataBar".to_owned(),
                    _ => "iconSet".to_owned(),
                };
                rule.kind = CfKind::NeedsFormulas(format!("{name}: {why}"));
            }
        }
    }
}

/// Leaves out every rule of `formats` that needs a formula calculated, for a
/// reason that holds for all of them.
pub(crate) fn leave_out(formats: &mut [ConditionalFormat], why: &str) {
    for rule in formats.iter_mut().flat_map(|format| &mut format.rules) {
        if needs_formula(rule) {
            rule.kind = CfKind::NeedsFormulas(format!("its formulas cannot be calculated: {why}"));
        }
    }
}

struct Calculator<'a> {
    evaluator: &'a Evaluator<'a>,
    sheet: usize,
    /// The top-left cell of the ranges together: what a relative reference is
    /// read from.
    base: CellRef,
    /// The cells of the ranges the render prints.
    cells: &'a [CellRef],
}

impl Calculator<'_> {
    /// Calculates what `rule` needs; the reason it cannot, when it cannot.
    fn calculate(&self, rule: &mut CfRule) -> Option<String> {
        match &mut rule.kind {
            CfKind::Formula(formula) => match self.matched(formula) {
                Ok(cells) => {
                    rule.kind = CfKind::Matched(cells);
                    None
                }
                Err(why) => Some(why),
            },
            CfKind::ColorScale(scale) => self.numbers(scale.values.iter_mut()),
            CfKind::DataBar(bar) => self.numbers([&mut bar.min, &mut bar.max].into_iter()),
            CfKind::IconSet(set) => self.numbers(set.values.iter_mut()),
            _ => None,
        }
    }

    /// The cells of the ranges a formula rule marks.
    fn matched(&self, rule: &FormulaRule) -> Result<Vec<(u32, u32)>, String> {
        let formula = formula_of(rule, self.base)?;
        let values = self
            .evaluator
            .formula_in(self.sheet, &formula, self.base, self.cells);
        let mut matched = Vec::new();
        for (cell, value) in self.cells.iter().zip(values) {
            let value =
                value.map_err(|reason| format!("{formula} cannot be calculated: {reason}"))?;
            if truthy(&value) {
                matched.push((cell.row, cell.column));
            }
        }
        Ok(matched)
    }

    /// Gives a number to each value of a scale, a bar or an icon set that is
    /// a formula: read once, in the top-left cell.
    fn numbers<'v>(&self, values: impl Iterator<Item = &'v mut Cfvo>) -> Option<String> {
        for cfvo in values {
            // What the formula gives is a number, a percent or a percentile.
            let (text, result): (&String, fn(f64) -> CfValue) = match &cfvo.value {
                CfValue::Formula(text) => (text, CfValue::Number),
                CfValue::PercentFormula(text) => (text, CfValue::Percent),
                CfValue::PercentileFormula(text) => (text, CfValue::Percentile),
                _ => continue,
            };
            let formula = text.trim().trim_start_matches('=').to_owned();
            let value = self
                .evaluator
                .formula_in(self.sheet, &formula, self.base, &[self.base])
                .pop()?;
            match value {
                Ok(calc::Value::Number(number)) => cfvo.value = result(number),
                Ok(_) => return Some(format!("{formula} does not give a number")),
                Err(reason) => return Some(format!("{formula} cannot be calculated: {reason}")),
            }
        }
        None
    }
}

/// The top-left cell of the ranges together (the smallest row, the smallest
/// column): what a relative reference of a rule's formula is read from, in
/// Excel whatever the order of the ranges, and what `add_conditional_format`
/// and the row and column edits write it for.
fn base_of(ranges: &[CellRange]) -> Option<CellRef> {
    let row = ranges.iter().map(|range| range.first.row).min()?;
    let column = ranges.iter().map(|range| range.first.column).min()?;
    Some(CellRef::new(row, column))
}

/// The cells of `ranges` that lie in `bounds`, row by row, once each.
fn printed_cells(ranges: &[CellRange], bounds: &[CellRange]) -> Vec<CellRef> {
    let mut cells = BTreeSet::new();
    for range in ranges {
        for bound in bounds {
            let rows = range.first.row.max(bound.first.row)..=range.last.row.min(bound.last.row);
            let columns = range.first.column.max(bound.first.column)
                ..=range.last.column.min(bound.last.column);
            for row in rows {
                for column in columns.clone() {
                    cells.insert((row, column));
                }
            }
        }
    }
    cells
        .into_iter()
        .map(|(row, column)| CellRef::new(row, column))
        .collect()
}

/// The formula a rule is, as one test of the cell at `base`: a `cellIs` rule
/// compares the cell with its operands as a formula does.
fn formula_of(rule: &FormulaRule, base: CellRef) -> Result<String, String> {
    let text = |at: usize| {
        rule.formulas
            .get(at)
            .map(|formula| formula.trim().trim_start_matches('='))
            .filter(|formula| !formula.is_empty())
            .ok_or_else(|| format!("the {} rule has no formula", rule.kind))
    };
    if rule.kind != "cellIs" {
        return text(0).map(str::to_owned);
    }
    let cell = base.to_string();
    let operator = rule.operator.as_deref().unwrap_or_default();
    let compare = |symbol: &str| Ok(format!("{cell}{symbol}({})", text(0)?));
    match operator {
        "equal" => compare("="),
        "notEqual" => compare("<>"),
        "greaterThan" => compare(">"),
        "lessThan" => compare("<"),
        "greaterThanOrEqual" => compare(">="),
        "lessThanOrEqual" => compare("<="),
        "between" => Ok(format!(
            "AND({cell}>=({}),{cell}<=({}))",
            text(0)?,
            text(1)?
        )),
        "notBetween" => Ok(format!("OR({cell}<({}),{cell}>({}))", text(0)?, text(1)?)),
        other => Err(format!("the operator {other:?} is not known")),
    }
}

/// Whether a formula's result marks the cell: TRUE, or a number that is not 0.
fn truthy(value: &calc::Value) -> bool {
    match value {
        calc::Value::Bool(marked) => *marked,
        calc::Value::Number(number) => *number != 0.0,
        calc::Value::Array(array) => array.data.first().is_some_and(truthy),
        _ => false,
    }
}
