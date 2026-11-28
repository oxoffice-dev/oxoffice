//! Aggregates and the conditional ones: sums, counts, extremes, and the
//! `...IF` family over criteria ([`super::criteria`]).

use std::sync::Arc;

use oxoffice_xlsx_formula::{ErrorValue, Expr};

use super::criteria::{Grid, Matcher, area_of, each_match, resized};
use super::{eager, finite, row};
use crate::eval::{Abort, Conv, Eval, Operand, Res, number_of_at};
use crate::registry::{Arg, ArgKind::*, Body, Env, Registry};
use crate::value::{Value, text_to_number_at};
use crate::{Hiding, SkipReason};

pub(super) fn register(registry: &mut Registry) {
    eager(registry, ("SUM", 1, 255), &[Range], |env, a| {
        fold(env, a, Stat::Sum)
    });
    eager(registry, ("AVERAGE", 1, 255), &[Range], |env, a| {
        fold(env, a, Stat::Average)
    });
    eager(registry, ("MAX", 1, 255), &[Range], |env, a| {
        fold(env, a, Stat::Max)
    });
    eager(registry, ("MIN", 1, 255), &[Range], |env, a| {
        fold(env, a, Stat::Min)
    });
    eager(registry, ("MEDIAN", 1, 255), &[Range], |env, a| {
        fold(env, a, Stat::Median)
    });
    eager(registry, ("COUNT", 1, 255), &[Range], count);
    eager(registry, ("COUNTA", 1, 255), &[Range], counta);
    eager(registry, ("SUMPRODUCT", 1, 255), &[Array], sumproduct);
    row(
        registry,
        ("COUNTBLANK", 1, 1),
        &[Any],
        Body::Lazy(countblank),
    );
    row(registry, ("COUNTIF", 2, 2), &[Any], Body::Lazy(countif));
    row(registry, ("COUNTIFS", 2, 254), &[Any], Body::Lazy(countifs));
    row(registry, ("SUMIF", 2, 3), &[Any], Body::Lazy(sumif));
    row(registry, ("SUMIFS", 3, 255), &[Any], Body::Lazy(sumifs));
    row(registry, ("MAXIFS", 3, 253), &[Any], Body::Lazy(maxifs));
    row(registry, ("MINIFS", 3, 253), &[Any], Body::Lazy(minifs));
    row(registry, ("AVERAGEIF", 2, 3), &[Any], Body::Lazy(averageif));
    row(registry, ("SUBTOTAL", 2, 255), &[Any], Body::Lazy(subtotal));
}

// Folding the numbers of the arguments ------------------------------------

#[derive(Clone, Copy)]
enum Stat {
    Sum,
    Average,
    Max,
    Min,
    Median,
    Product,
    /// The sample (`true`) or population variance.
    Variance(bool),
    /// The sample (`true`) or population standard deviation.
    Deviation(bool),
}

impl Stat {
    fn of(self, mut numbers: Vec<f64>) -> Value {
        match self {
            Stat::Sum => finite(numbers.iter().sum()),
            Stat::Product => {
                if numbers.is_empty() {
                    Value::Number(0.0)
                } else {
                    finite(numbers.iter().product())
                }
            }
            Stat::Average => {
                if numbers.is_empty() {
                    Value::Error(ErrorValue::DivZero)
                } else {
                    finite(numbers.iter().sum::<f64>() / numbers.len() as f64)
                }
            }
            Stat::Max => Value::Number(numbers.into_iter().reduce(f64::max).unwrap_or(0.0)),
            Stat::Min => Value::Number(numbers.into_iter().reduce(f64::min).unwrap_or(0.0)),
            Stat::Variance(sample) | Stat::Deviation(sample) => {
                let n = numbers.len() as f64;
                if numbers.len() < if sample { 2 } else { 1 } {
                    return Value::Error(ErrorValue::DivZero);
                }
                let mean = numbers.iter().sum::<f64>() / n;
                let squares: f64 = numbers.iter().map(|x| (x - mean) * (x - mean)).sum();
                let variance = squares / if sample { n - 1.0 } else { n };
                finite(if matches!(self, Stat::Deviation(_)) {
                    variance.sqrt()
                } else {
                    variance
                })
            }
            Stat::Median => {
                if numbers.is_empty() {
                    return Value::Error(ErrorValue::Num);
                }
                numbers.sort_by(f64::total_cmp);
                let middle = numbers.len() / 2;
                if numbers.len() % 2 == 1 {
                    Value::Number(numbers[middle])
                } else {
                    finite((numbers[middle - 1] + numbers[middle]) / 2.0)
                }
            }
        }
    }
}

/// The numbers of the arguments, in order: those of a reference or an array
/// are its numbers (text, booleans and empty cells are left out), those
/// written in the call are coerced (`"3"` and `TRUE` count, other text is
/// `#VALUE!`), an error is the call's value as soon as it is met.
fn numbers(env: &Env, args: &[Arg], skip_missing: bool) -> Result<Vec<f64>, ErrorValue> {
    let mut found = Vec::new();
    for arg in args {
        match arg {
            Arg::Cells(values) => {
                for value in values {
                    match value {
                        Value::Number(n) => found.push(*n),
                        Value::Error(error) => return Err(*error),
                        _ => {}
                    }
                }
            }
            Arg::Direct(value) | Arg::Value(value) => match value {
                Value::Empty | Value::Array(_) => {}
                value => found.push(number_of_at(value, env.conv())?),
            },
            Arg::Number(n) => found.push(*n),
            Arg::Missing if !skip_missing => found.push(0.0),
            Arg::Missing => {}
            Arg::Array(_) => {}
        }
    }
    Ok(found)
}

pub(super) fn fold_product(env: &Env, args: &[Arg]) -> Value {
    fold(env, args, Stat::Product)
}

fn fold(env: &Env, args: &[Arg], stat: Stat) -> Value {
    match numbers(env, args, matches!(stat, Stat::Product)) {
        Ok(found) => match stat {
            // Whole-formula sums that cancel are snapped to zero, as `+`.
            Stat::Sum if env.is_final() && !found.is_empty() => {
                let last = found.len() - 1;
                let before: f64 = found[..last].iter().sum();
                finite(crate::eval::near_zero(
                    before + found[last],
                    before,
                    found[last],
                ))
            }
            _ => stat.of(found),
        },
        Err(error) => Value::Error(error),
    }
}

fn count(env: &Env, args: &[Arg]) -> Value {
    let mut total = 0.0;
    for arg in args {
        match arg {
            Arg::Cells(values) => {
                total += values
                    .iter()
                    .filter(|v| matches!(v, Value::Number(_)))
                    .count() as f64;
            }
            Arg::Direct(value) | Arg::Value(value) => match value {
                Value::Number(_) | Value::Bool(_) => total += 1.0,
                Value::Text(text)
                    if text_to_number_at(text, env.date_system, env.now.year).is_some() =>
                {
                    total += 1.0;
                }
                _ => {}
            },
            Arg::Number(_) | Arg::Missing => total += 1.0,
            Arg::Array(_) => {}
        }
    }
    Value::Number(total)
}

fn counta(_: &Env, args: &[Arg]) -> Value {
    let mut total = 0.0;
    for arg in args {
        match arg {
            Arg::Cells(values) => {
                total += values.iter().filter(|v| !matches!(v, Value::Empty)).count() as f64;
            }
            Arg::Direct(value) | Arg::Value(value) => {
                if !matches!(value, Value::Empty) {
                    total += 1.0;
                }
            }
            Arg::Number(_) | Arg::Missing => total += 1.0,
            Arg::Array(_) => {}
        }
    }
    Value::Number(total)
}

/// Each element of the arrays multiplied across them and added; an element
/// that is not a number counts as 0, an error is the result.
fn sumproduct(_: &Env, args: &[Arg]) -> Value {
    let arrays: Vec<_> = args
        .iter()
        .filter_map(|arg| match arg {
            Arg::Array(array) => Some(Arc::clone(array)),
            _ => None,
        })
        .collect();
    let first = &arrays[0];
    if arrays
        .iter()
        .any(|a| (a.rows, a.columns) != (first.rows, first.columns))
    {
        return Value::Error(ErrorValue::Value);
    }
    let mut total = 0.0;
    for at in 0..first.data.len() {
        let mut term = 1.0;
        for array in &arrays {
            match &array.data[at] {
                Value::Number(n) => term *= n,
                Value::Error(error) => return Value::Error(*error),
                _ => term *= 0.0,
            }
        }
        total += term;
    }
    finite(total)
}

// Counting blanks and the conditional functions ---------------------------

fn value(value: Value) -> Res<Operand> {
    Ok(Operand::Value(value))
}

fn error(error: ErrorValue) -> Res<Operand> {
    value(Value::Error(error))
}

/// `COUNTBLANK`: the empty cells of a range and those holding `""`.
fn countblank(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let (sheet, area) = match area_of(eval, args[0].as_ref())? {
        Ok(found) => found,
        Err(e) => return error(e),
    };
    let filled = eval
        .read_cells(sheet, area)?
        .iter()
        .filter(|(_, _, v)| !matches!(v, Value::Text(t) if t.is_empty()))
        .count() as u64;
    let size = u64::from(area.rows()) * u64::from(area.columns());
    value(Value::Number((size - filled) as f64))
}

/// The result for each criterion: one value, or an array shaped as the
/// array of criteria.
fn per_criterion(
    eval: &mut Eval<'_, '_>,
    expr: Option<&Expr>,
    mut each: impl FnMut(&Matcher) -> Value,
) -> Res<Operand> {
    let system = eval.conv();
    let criterion = eval.scalar_expr(expr)?;
    value(match &criterion {
        Value::Array(array) => Value::array(
            array.rows,
            array.columns,
            array
                .data
                .iter()
                .map(|c| match Matcher::new(c, system) {
                    Ok(matcher) => each(&matcher),
                    Err(e) => Value::Error(e),
                })
                .collect(),
        ),
        single => match Matcher::new(single, system) {
            Ok(matcher) => each(&matcher),
            Err(e) => Value::Error(e),
        },
    })
}

fn grid_of(eval: &mut Eval<'_, '_>, expr: Option<&Expr>) -> Res<Result<Grid, ErrorValue>> {
    let (sheet, area) = match area_of(eval, expr)? {
        Ok(found) => found,
        Err(e) => return Ok(Err(e)),
    };
    Ok(Ok(Grid::load(eval, sheet, area)?))
}

fn countif(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let system = eval.conv();
    let grid = match grid_of(eval, args[0].as_ref())? {
        Ok(found) => found,
        Err(e) => return error(e),
    };
    let mut failed = None;
    let result = per_criterion(eval, args[1].as_ref(), |matcher| {
        let mut total = 0u64;
        match each_match(
            &[(&grid, matcher)],
            (grid.rows, grid.columns),
            &[],
            system,
            |_, _| {
                total += 1;
            },
        ) {
            Ok(outside) => Value::Number((total + outside) as f64),
            Err(abort) => {
                failed = Some(abort);
                Value::Empty
            }
        }
    })?;
    match failed {
        Some(abort) => Err(abort),
        None => Ok(result),
    }
}

/// The criteria ranges and criteria of an `...IFS` call from `first`, all of
/// one shape.
struct Pairs {
    grids: Vec<Grid>,
    matchers: Vec<Matcher>,
}

fn pairs(
    eval: &mut Eval<'_, '_>,
    args: &[Option<Expr>],
    shape: Option<(u32, u32)>,
) -> Res<Result<Pairs, ErrorValue>> {
    let system = eval.conv();
    let mut found = Pairs {
        grids: Vec::new(),
        matchers: Vec::new(),
    };
    let mut shape = shape;
    for pair in args.chunks(2) {
        let [range, criterion] = pair else {
            return Ok(Err(ErrorValue::Value));
        };
        let grid = match grid_of(eval, range.as_ref())? {
            Ok(found) => found,
            Err(e) => return Ok(Err(e)),
        };
        match shape {
            Some(known) if known != (grid.rows, grid.columns) => {
                return Ok(Err(ErrorValue::Value));
            }
            _ => shape = Some((grid.rows, grid.columns)),
        }
        match eval.scalar_expr(criterion.as_ref())? {
            Value::Array(_) => {
                return Err(Abort(SkipReason::Unsupported(
                    "an array of criteria in a function with several ranges".to_owned(),
                )));
            }
            single => match Matcher::new(&single, system) {
                Ok(matcher) => found.matchers.push(matcher),
                Err(e) => return Ok(Err(e)),
            },
        }
        found.grids.push(grid);
    }
    Ok(Ok(found))
}

fn countifs(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let system = eval.conv();
    if !args.len().is_multiple_of(2) {
        return error(ErrorValue::Value);
    }
    let found = match pairs(eval, args, None)? {
        Ok(found) => found,
        Err(e) => return error(e),
    };
    let shape = (found.grids[0].rows, found.grids[0].columns);
    let tests: Vec<_> = found.grids.iter().zip(&found.matchers).collect();
    let mut total = 0u64;
    let outside = each_match(&tests, shape, &[], system, |_, _| total += 1)?;
    value(Value::Number((total + outside) as f64))
}

/// A sum range as large as the criteria range, from its first cell.
fn target_grid(
    eval: &mut Eval<'_, '_>,
    expr: Option<&Expr>,
    shape: (u32, u32),
) -> Res<Result<Grid, ErrorValue>> {
    let (sheet, area) = match area_of(eval, expr)? {
        Ok(found) => found,
        Err(e) => return Ok(Err(e)),
    };
    Ok(Ok(Grid::load(
        eval,
        sheet,
        resized(area, shape.0, shape.1),
    )?))
}

/// What `SUMIF` and `AVERAGEIF` keep of the cells that pass: their numbers,
/// the first error in the way.
fn matched_numbers(
    tests: &[(&Grid, &Matcher)],
    target: &Grid,
    shape: (u32, u32),
    system: Conv,
) -> Res<Result<Vec<f64>, ErrorValue>> {
    let mut found = Vec::new();
    let mut failed = None;
    each_match(
        tests,
        shape,
        &[target],
        system,
        |row, column| match target.at(row, column) {
            Value::Number(n) => found.push(*n),
            Value::Error(e) => {
                failed.get_or_insert(*e);
            }
            _ => {}
        },
    )?;
    Ok(match failed {
        Some(e) => Err(e),
        None => Ok(found),
    })
}

fn if_total(eval: &mut Eval<'_, '_>, args: &[Option<Expr>], average: bool) -> Res<Operand> {
    let system = eval.conv();
    let grid = match grid_of(eval, args[0].as_ref())? {
        Ok(found) => found,
        Err(e) => return error(e),
    };
    let shape = (grid.rows, grid.columns);
    let target = match args.get(2) {
        Some(expr @ Some(_)) => match target_grid(eval, expr.as_ref(), shape)? {
            Ok(target) => Some(target),
            Err(e) => return error(e),
        },
        _ => None,
    };
    let mut failed = None;
    let result = per_criterion(eval, args[1].as_ref(), |matcher| {
        let target = target.as_ref().unwrap_or(&grid);
        match matched_numbers(&[(&grid, matcher)], target, shape, system) {
            Ok(Ok(found)) if average => Stat::Average.of(found),
            Ok(Ok(found)) => Stat::Sum.of(found),
            Ok(Err(e)) => Value::Error(e),
            Err(abort) => {
                failed = Some(abort);
                Value::Empty
            }
        }
    })?;
    match failed {
        Some(abort) => Err(abort),
        None => Ok(result),
    }
}

fn sumif(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    if_total(eval, args, false)
}

fn averageif(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    if_total(eval, args, true)
}

fn sumifs(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    ifs(eval, args, Stat::Sum)
}

/// `MAXIFS`: the largest of the cells that pass every test, 0 for none.
fn maxifs(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    ifs(eval, args, Stat::Max)
}

fn minifs(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    ifs(eval, args, Stat::Min)
}

/// `SUMIFS` and its kin: `stat` of the target cells whose paired ranges
/// meet their criteria.
fn ifs(eval: &mut Eval<'_, '_>, args: &[Option<Expr>], stat: Stat) -> Res<Operand> {
    let system = eval.conv();
    if args.len().is_multiple_of(2) {
        return error(ErrorValue::Value);
    }
    let target = match grid_of(eval, args[0].as_ref())? {
        Ok(found) => found,
        Err(e) => return error(e),
    };
    let shape = (target.rows, target.columns);
    let found = match pairs(eval, &args[1..], Some(shape))? {
        Ok(found) => found,
        Err(e) => return error(e),
    };
    let tests: Vec<_> = found.grids.iter().zip(&found.matchers).collect();
    match matched_numbers(&tests, &target, shape, system)? {
        Ok(numbers) => value(stat.of(numbers)),
        Err(e) => error(e),
    }
}

// SUBTOTAL ------------------------------------------------------------------

/// `SUBTOTAL(number, ref1, ...)`: the function of the number over the
/// references, leaving out the cells that hold a `SUBTOTAL`, the rows a
/// filter hides and, from 101 on, the rows hidden by hand (a source that does
/// not know them keeps the old value). The statistical numbers (7, 8, 10, 11) are the
/// deviations and variances.
fn subtotal(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let system = eval.conv();
    let chosen = eval.scalar_expr(args[0].as_ref())?;
    let number = match number_of_at(&chosen, system) {
        Ok(n) => n.trunc() as i64,
        Err(e) => return error(e),
    };
    let hidden = number > 100;
    let base = if hidden { number - 100 } else { number };
    if !(1..=11).contains(&base) {
        return error(ErrorValue::Value);
    }
    let mut cells = Vec::new();
    for expr in &args[1..] {
        let areas = match expr {
            Some(expr) => match eval.eval(expr)? {
                Operand::Ref(areas) => areas,
                Operand::Value(Value::Error(e)) => return error(e),
                Operand::Value(_) => return error(ErrorValue::Value),
            },
            None => return error(ErrorValue::Value),
        };
        for (sheet, area) in areas {
            for (row, column, found) in eval.read_cells(sheet, area)? {
                match eval.run.source.row_hidden(sheet, row) {
                    Some(Hiding::Filter) => continue,
                    Some(Hiding::Manual) if hidden => continue,
                    Some(_) => {}
                    None => {
                        return Err(Abort(SkipReason::Unsupported(format!(
                            "SUBTOTAL({number}) when rows may be hidden"
                        ))));
                    }
                }
                let at = crate::CellAddress::new(sheet, row, column);
                if let Some(formula) = eval.run.source.formula(at)
                    && formula.text.to_ascii_uppercase().contains("SUBTOTAL(")
                {
                    continue;
                }
                cells.push(found);
            }
        }
    }
    let env = &eval.run.env;
    let items = [Arg::Cells(cells)];
    value(match base {
        1 => fold(env, &items, Stat::Average),
        2 => count(env, &items),
        3 => counta(env, &items),
        4 => fold(env, &items, Stat::Max),
        5 => fold(env, &items, Stat::Min),
        6 => fold(env, &items, Stat::Product),
        7 => fold(env, &items, Stat::Deviation(true)),
        8 => fold(env, &items, Stat::Deviation(false)),
        10 => fold(env, &items, Stat::Variance(true)),
        11 => fold(env, &items, Stat::Variance(false)),
        _ => fold(env, &items, Stat::Sum),
    })
}

#[cfg(test)]
mod tests {
    use crate::memory::{Memory, at, show};

    #[test]
    fn subtotal_leaves_out_hidden_rows_and_waits_for_a_source_that_cannot_tell() {
        let mut memory = Memory::new(&["Sheet1"]);
        memory.set("A1=1;A2=2;A3=4");
        memory.hidden_rows.push((0, 1));
        memory.formula("B1", "SUBTOTAL(109,A1:A3)", crate::FormulaKind::Plain);
        memory.formula("B2", "SUBTOTAL(9,A1:A3)", crate::FormulaKind::Plain);
        memory.calculate();
        let (_, outcome) = memory.calculate();
        assert!(outcome.skipped.is_empty());
        assert_eq!(
            (show(&memory.get("B1")), show(&memory.get("B2"))),
            ("5".into(), "7".into())
        );
        // The same workbook through a source with no row information.
        struct Blind(Memory);
        impl crate::Source for Blind {
            fn sheet_names(&self) -> &[String] {
                self.0.sheet_names()
            }
            fn cells(
                &self,
                s: usize,
                a: crate::Area,
                f: &mut dyn FnMut(crate::CellAddress, &crate::Value),
            ) {
                self.0.cells(s, a, f);
            }
            fn formulas(&self, f: &mut dyn FnMut(crate::CellAddress, crate::FormulaSource)) {
                self.0.formulas(f);
            }
            fn formula(&self, cell: crate::CellAddress) -> Option<crate::FormulaSource> {
                self.0.formula(cell)
            }
            fn name(&self, s: crate::NameScope<'_>, n: &str) -> Option<crate::DefinedName> {
                self.0.name(s, n)
            }
            fn table(&self, n: &str) -> Option<crate::TableInfo> {
                self.0.table(n)
            }
            fn date_system(&self) -> crate::DateSystem {
                self.0.date_system()
            }
        }
        let blind = Blind(memory);
        let mut calc = crate::Calc::build(&blind);
        let outcome = calc.recalculate(&blind, &crate::memory::everything());
        // Filtered rows matter to every code, so both formulas wait.
        let mut cells: Vec<_> = outcome.skipped.iter().map(|s| s.cell).collect();
        cells.sort();
        assert_eq!(cells, [at("B1"), at("B2")]);
    }
}
