//! Information: what a value is.

use oxoffice_xlsx_formula::{ErrorValue, Expr, move_references, to_displayed};

use super::{error_of, lifted, operand, row, value_of};
use crate::SkipReason;
use crate::eval::{Abort, Eval, Operand, Res};
use crate::registry::{Arg, ArgKind, Body, FunctionDef, Registry};
use crate::source::{CellAddress, FormulaKind};
use crate::value::{MAX_ARRAY, Value};

pub(super) fn register(registry: &mut Registry) {
    let rows: [(&'static str, usize, crate::registry::Eager); 9] = [
        ("ISBLANK", 1, |_, a| test(a, |v| matches!(v, Value::Empty))),
        ("ISERROR", 1, |_, a| {
            test(a, |v| matches!(v, Value::Error(_)))
        }),
        ("ISERR", 1, |_, a| {
            test(
                a,
                |v| matches!(v, Value::Error(error) if *error != ErrorValue::Na),
            )
        }),
        ("ISNONTEXT", 1, |_, a| {
            test(a, |v| !matches!(v, Value::Text(_)))
        }),
        ("ISNA", 1, |_, a| {
            test(a, |v| matches!(v, Value::Error(ErrorValue::Na)))
        }),
        ("ISNUMBER", 1, |_, a| {
            test(a, |v| matches!(v, Value::Number(_)))
        }),
        ("ISTEXT", 1, |_, a| test(a, |v| matches!(v, Value::Text(_)))),
        ("ISLOGICAL", 1, |_, a| {
            test(a, |v| matches!(v, Value::Bool(_)))
        }),
        ("NA", 0, |_, _| Value::Error(ErrorValue::Na)),
    ];
    for (name, count, body) in rows {
        registry.add(FunctionDef {
            name,
            min: count,
            max: count,
            args: &[ArgKind::Lenient],
            volatile: false,
            dynamic: false,
            body: Body::Eager(body),
        });
    }
    row(registry, ("N", 1, 1), &[ArgKind::Any], Body::Lazy(n));
    row(
        registry,
        ("ISFORMULA", 1, 1),
        &[ArgKind::Any],
        Body::Lazy(is_formula),
    );
    row(
        registry,
        ("ISREF", 1, 1),
        &[ArgKind::Any],
        Body::Lazy(is_ref),
    );
    row(
        registry,
        ("FORMULATEXT", 1, 1),
        &[ArgKind::Any],
        Body::Lazy(formula_text),
    );
}

/// The cells a reference argument names, when it is one area: a value that is
/// not a reference is `#VALUE!` (an error stays itself).
fn one_area(operand: Operand) -> Result<(usize, crate::source::Area), ErrorValue> {
    match operand {
        Operand::Ref(areas) => match areas.as_slice() {
            [(sheet, area)] => Ok((*sheet, *area)),
            _ => Err(ErrorValue::Value),
        },
        Operand::Value(Value::Error(error)) => Err(error),
        Operand::Value(_) => Err(ErrorValue::Value),
    }
}

/// `ISFORMULA`: whether the cell holds a formula, one a spill or an array
/// formula fills included. A range gives one answer per cell where an array
/// is kept whole, else the cell that crosses the formula's own row or column.
fn is_formula(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let given = operand(eval, args.first())?;
    let (sheet, area) = match one_area(given) {
        Ok(found) => found,
        Err(error) => return error_of(error),
    };
    if area.is_cell() {
        let holds = eval.holds_formula(sheet, area.first_row, area.first_column);
        return value_of(Value::Bool(holds));
    }
    if !eval.array_mode() {
        return match eval.crossing(area) {
            Some((row, column)) => value_of(Value::Bool(eval.holds_formula(sheet, row, column))),
            None => error_of(ErrorValue::Value),
        };
    }
    let (rows, columns) = (area.rows() as usize, area.columns() as usize);
    if rows.saturating_mul(columns) > MAX_ARRAY {
        return Err(Abort(SkipReason::TooLarge));
    }
    let mut data = Vec::with_capacity(rows * columns);
    for row in 0..rows {
        for column in 0..columns {
            let (row, column) = (
                area.first_row + row as u32,
                area.first_column + column as u32,
            );
            data.push(Value::Bool(eval.holds_formula(sheet, row, column)));
        }
    }
    value_of(Value::array(rows, columns, data))
}

/// `ISREF`: whether the argument is a reference (to cells, by a name, by
/// `INDIRECT`, `OFFSET`...), not what it holds.
fn is_ref(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let given = operand(eval, args.first())?;
    value_of(Value::Bool(matches!(given, Operand::Ref(_))))
}

/// The most characters (UTF-16 units) of a formula `FORMULATEXT` shows: a
/// longer one is `#N/A`.
const MAX_SHOWN: usize = 8192;

/// `FORMULATEXT`: the formula of a cell with its `=`, as the file stores it
/// less the `_xlfn.` of future functions (a producer that does not write
/// functions and references in capitals shows its own spelling: the formula
/// crate has no printer of the canonical form); `#N/A` for a cell with none
/// and for one over 8,192 characters. A range gives its first cell. What this
/// does not know how to write keeps the old value: the formula an array or a
/// data table holds, the part of a table's row `[@Col]`, and every formula of
/// a protected sheet (Excel shows `#N/A` for a formula the cell's protection
/// hides, and the source keeps no cell's protection: the old value is Excel's
/// own, and never a formula it hides).
fn formula_text(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let given = operand(eval, args.first())?;
    let (sheet, area) = match one_area(given) {
        Ok(found) => found,
        Err(error) => return error_of(error),
    };
    let at = CellAddress::new(sheet, area.first_row, area.first_column);
    let unknown = |what: &str| Err(Abort(SkipReason::Unsupported(what.to_owned())));
    let Some(formula) = eval.run.source.formula(at) else {
        return if eval.holds_formula(sheet, at.row, at.column) {
            unknown("FORMULATEXT of a cell an array fills")
        } else {
            error_of(ErrorValue::Na)
        };
    };
    if eval.run.source.protected(sheet) {
        return unknown("FORMULATEXT on a protected sheet");
    }
    let text = match &formula.kind {
        FormulaKind::Plain | FormulaKind::Dynamic { .. } => formula.text.to_string(),
        FormulaKind::Shared { master } => {
            let moved = move_references(
                &formula.text,
                i64::from(at.row) - i64::from(master.row),
                i64::from(at.column) - i64::from(master.column),
            );
            match moved {
                Ok(text) => text,
                Err(_) => return unknown("FORMULATEXT of a formula it cannot read"),
            }
        }
        FormulaKind::Array { .. } | FormulaKind::DataTable => {
            return unknown("FORMULATEXT of an array formula");
        }
    };
    if text.contains("[#This Row]") {
        return unknown("FORMULATEXT of a formula with a table's row");
    }
    let shown = to_displayed(&text);
    if shown.encode_utf16().count() > MAX_SHOWN {
        return error_of(ErrorValue::Na);
    }
    value_of(Value::Text(format!("={shown}")))
}

/// `N`: a number is itself, `TRUE` is 1, text and an empty cell are 0, an
/// error is the result. A reference to several cells gives its first cell;
/// an array (`{1,2}`, `A1:A3=1`) applies to each element.
fn n(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let value = match operand(eval, args.first())? {
        Operand::Ref(areas) => match areas.first() {
            Some((sheet, area)) => eval.cell_value(*sheet, area.first_row, area.first_column)?,
            None => Value::Error(ErrorValue::Value),
        },
        Operand::Value(value) => value,
    };
    value_of(lifted(&[value], |v| match &v[0] {
        Value::Number(number) => Value::Number(*number),
        Value::Bool(boolean) => Value::Number(f64::from(u8::from(*boolean))),
        Value::Error(error) => Value::Error(*error),
        _ => Value::Number(0.0),
    }))
}

fn test(args: &[Arg], is: impl Fn(&Value) -> bool) -> Value {
    match &args[0] {
        Arg::Value(value) => Value::Bool(is(value)),
        _ => Value::Bool(false),
    }
}
