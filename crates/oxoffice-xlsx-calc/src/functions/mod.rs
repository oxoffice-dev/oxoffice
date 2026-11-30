//! The tier-1 functions, one file per group: each registers its rows in the
//! table [`Registry::tier1`] builds. A test checks every name is in the
//! argument table of `oxoffice-xlsx-formula` with the same arity.

mod aggregate;
pub(crate) mod criteria;

mod dates;
#[cfg(test)]
mod declared;
mod dynamic;
mod grouping;
mod information;
mod lambda;
mod logic;
mod lookup;
mod math;
mod text;

use std::sync::Arc;

use oxoffice_xlsx_formula::ErrorValue;

use crate::eval::{Eval, Operand, Res, number_of_at};
use crate::registry::{Arg, ArgKind, Body, Eager, FunctionDef, Registry};
use crate::value::{ArrayValue, MAX_ARRAY, Value};

impl Registry {
    /// The functions of tier 1.
    pub fn tier1() -> Registry {
        let mut registry = Registry::default();
        math::register(&mut registry);
        aggregate::register(&mut registry);
        logic::register(&mut registry);
        text::register(&mut registry);
        lookup::register(&mut registry);
        dates::register(&mut registry);
        information::register(&mut registry);
        dynamic::register(&mut registry);
        lambda::register(&mut registry);
        grouping::register(&mut registry);
        registry
    }
}

/// One row of the table: a function, its arity, how each argument is taken
/// and its body.
pub(crate) fn row(
    registry: &mut Registry,
    (name, min, max): (&'static str, usize, usize),
    args: &'static [ArgKind],
    body: Body,
) {
    registry.add(FunctionDef {
        name,
        min,
        max,
        args,
        volatile: false,
        dynamic: false,
        body,
    });
}

/// A row whose body takes its arguments evaluated.
pub(crate) fn eager(
    registry: &mut Registry,
    key: (&'static str, usize, usize),
    args: &'static [ArgKind],
    body: Eager,
) {
    row(registry, key, args, Body::Eager(body));
}

/// A number, or a finite one: a result beyond the range is `#NUM!`.
pub(crate) fn finite(number: f64) -> Value {
    if number.is_finite() {
        Value::Number(number + 0.0)
    } else {
        Value::Error(ErrorValue::Num)
    }
}

/// The number a `Number` parameter holds; `default` when the argument is
/// not written, `0` when it is written empty.
pub(crate) fn number_or(args: &[Arg], at: usize, default: f64) -> f64 {
    match args.get(at) {
        None => default,
        Some(Arg::Number(number)) => *number,
        Some(_) => 0.0,
    }
}

/// `f` on the values, or on each element when one is an array (a dimension
/// of 1 repeats, `#N/A` where one is short). An element that is itself an
/// array is `#VALUE!`: arrays never nest.
pub(super) fn lifted(values: &[Value], f: impl Fn(&[Value]) -> Value) -> Value {
    let (mut rows, mut columns) = (0, 0);
    for value in values {
        if let Value::Array(array) = value {
            rows = rows.max(array.rows);
            columns = columns.max(array.columns);
        }
    }
    if rows == 0 {
        return f(values);
    }
    let mut data = Vec::with_capacity(rows * columns);
    for row in 0..rows {
        for column in 0..columns {
            let element: Vec<Value> = values
                .iter()
                .map(|value| match value {
                    Value::Array(array) => array.broadcast(row, column),
                    single => single.clone(),
                })
                .collect();
            data.push(match f(&element) {
                Value::Array(_) => Value::Error(ErrorValue::Value),
                value => value,
            });
        }
    }
    Value::array(rows, columns, data)
}

pub(super) fn value_of(value: Value) -> Res<Operand> {
    Ok(Operand::Value(value))
}

pub(super) fn error_of(error: ErrorValue) -> Res<Operand> {
    value_of(Value::Error(error))
}

/// An argument as an operand; a left-out one is an empty value.
pub(super) fn operand(
    eval: &mut Eval<'_, '_>,
    arg: Option<&Option<oxoffice_xlsx_formula::Expr>>,
) -> Res<Operand> {
    match arg.and_then(Option::as_ref) {
        Some(expr) => eval.eval(expr),
        None => Ok(Operand::Value(Value::Empty)),
    }
}

/// A scalar argument as a whole number (truncated), `default` when it is
/// absent or left empty.
pub(super) fn whole(
    eval: &mut Eval<'_, '_>,
    arg: Option<&Option<oxoffice_xlsx_formula::Expr>>,
    default: i64,
) -> Res<Result<i64, ErrorValue>> {
    let Some(Some(expr)) = arg else {
        return Ok(Ok(default));
    };
    let value = eval.scalar_expr(Some(expr))?;
    Ok(number_of_at(&value, eval.conv()).map(|number| number.trunc() as i64))
}

/// An array whose empty elements are the 0 a worksheet shows for them.
pub(super) fn zero_empty(value: Value) -> Value {
    match value {
        Value::Empty => Value::Number(0.0),
        Value::Array(array) if array.data.iter().any(|v| matches!(v, Value::Empty)) => {
            Value::array(
                array.rows,
                array.columns,
                array
                    .data
                    .iter()
                    .map(|v| match v {
                        Value::Empty => Value::Number(0.0),
                        other => other.clone(),
                    })
                    .collect(),
            )
        }
        other => other,
    }
}

/// A result array of this shape, or the error a size no worksheet holds is.
pub(super) fn shaped(rows: usize, columns: usize, data: Vec<Value>) -> Value {
    if rows.saturating_mul(columns) > MAX_ARRAY {
        return Value::Error(ErrorValue::Num);
    }
    if rows == 1 && columns == 1 {
        return data.into_iter().next().unwrap_or(Value::Empty);
    }
    Value::Array(Arc::new(ArrayValue {
        rows,
        columns,
        data,
    }))
}

#[cfg(test)]
mod tests {
    use oxoffice_xlsx_formula::function;

    use crate::Registry;

    #[test]
    fn every_function_has_the_arity_of_the_formula_table() {
        let registry = Registry::tier1();
        for name in registry.names() {
            let known = function(name).unwrap_or_else(|| panic!("{name} is not in the table"));
            let ours = registry.get(name).expect("registered");
            assert_eq!(
                (
                    usize::from(known.min_arguments),
                    usize::from(known.max_arguments)
                ),
                (ours.min, ours.max),
                "{name}"
            );
        }
    }
}
