//! Information: what a value is.

use oxoffice_xlsx_formula::{ErrorValue, Expr};

use super::{lifted, operand, row, value_of};
use crate::eval::{Eval, Operand, Res};
use crate::registry::{Arg, ArgKind, Body, FunctionDef, Registry};
use crate::value::Value;

pub(super) fn register(registry: &mut Registry) {
    let rows: [(&'static str, usize, crate::registry::Eager); 7] = [
        ("ISBLANK", 1, |_, a| test(a, |v| matches!(v, Value::Empty))),
        ("ISERROR", 1, |_, a| {
            test(a, |v| matches!(v, Value::Error(_)))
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
