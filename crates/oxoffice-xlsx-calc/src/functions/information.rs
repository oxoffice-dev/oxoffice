//! Information: what a value is.

use oxoffice_xlsx_formula::ErrorValue;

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
}

fn test(args: &[Arg], is: impl Fn(&Value) -> bool) -> Value {
    match &args[0] {
        Arg::Value(value) => Value::Bool(is(value)),
        _ => Value::Bool(false),
    }
}
