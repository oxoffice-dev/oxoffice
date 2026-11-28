//! Logic: `IF` and its kin choose between their arguments, so they take them
//! unevaluated; `AND`, `OR` and `NOT` read logical values.

use std::sync::Arc;

use oxoffice_numfmt::DateSystem;
use oxoffice_xlsx_formula::{ErrorValue, Expr};

use super::{eager, row};
use crate::SkipReason;
use crate::eval::{Abort, Eval, Operand, Res};
use crate::registry::{Arg, ArgKind::*, Body, Env, Registry};
use crate::value::{ArrayValue, Value, compare, text_to_number};

pub(super) fn register(registry: &mut Registry) {
    row(registry, ("IF", 1, 3), &[Any], Body::Lazy(if_function));
    row(registry, ("IFS", 2, 254), &[Any], Body::Lazy(ifs));
    row(registry, ("IFERROR", 2, 2), &[Any], Body::Lazy(iferror));
    row(registry, ("IFNA", 2, 2), &[Any], Body::Lazy(ifna));
    row(registry, ("SWITCH", 3, 254), &[Any], Body::Lazy(switch));
    eager(registry, ("TRUE", 0, 0), &[], |_, _| Value::Bool(true));
    eager(registry, ("FALSE", 0, 0), &[], |_, _| Value::Bool(false));
    eager(registry, ("AND", 1, 255), &[Range], |env, a| {
        gather(env, a, true)
    });
    eager(registry, ("OR", 1, 255), &[Range], |env, a| {
        gather(env, a, false)
    });
    eager(registry, ("NOT", 1, 1), &[Scalar], |env, a| {
        match a.first() {
            Some(Arg::Value(value)) => match strict(value, env.date_system) {
                Ok(b) => Value::Bool(!b),
                Err(e) => Value::Error(e),
            },
            _ => Value::Error(ErrorValue::Value),
        }
    });
}

/// What `IF` and the logical functions take as true.
pub(crate) fn truthy(value: &Value, system: DateSystem) -> Result<bool, ErrorValue> {
    match value {
        Value::Bool(boolean) => Ok(*boolean),
        Value::Number(number) => Ok(*number != 0.0),
        Value::Empty => Ok(false),
        Value::Error(error) => Err(*error),
        Value::Text(text) if text.eq_ignore_ascii_case("TRUE") => Ok(true),
        Value::Text(text) if text.eq_ignore_ascii_case("FALSE") => Ok(false),
        Value::Text(text) => text_to_number(text, system)
            .map(|number| number != 0.0)
            .ok_or(ErrorValue::Value),
        Value::Array(_) => Err(ErrorValue::Value),
    }
}

/// What `IF`, `IFS` and `NOT` take as true: only `"TRUE"` and `"FALSE"` convert
/// from text, numeric text is `#VALUE!`.
fn strict(value: &Value, system: DateSystem) -> Result<bool, ErrorValue> {
    match value {
        Value::Text(text)
            if !text.eq_ignore_ascii_case("TRUE") && !text.eq_ignore_ascii_case("FALSE") =>
        {
            Err(ErrorValue::Value)
        }
        value => truthy(value, system),
    }
}

/// `AND` (`all`) and `OR`: the logical values of references and arrays
/// (numbers count, text and empty cells do not), the written ones coerced;
/// an error is the result, no logical value at all is `#VALUE!`.
fn gather(env: &Env, args: &[Arg], all: bool) -> Value {
    let mut result = all;
    let mut seen = false;
    let mut failed = None;
    let mut take = |state: Result<bool, ErrorValue>| match state {
        Ok(b) => {
            seen = true;
            result = if all { result && b } else { result || b };
        }
        Err(e) => {
            failed.get_or_insert(e);
        }
    };
    for arg in args {
        match arg {
            Arg::Cells(values) => {
                for value in values {
                    match value {
                        Value::Bool(_) | Value::Number(_) | Value::Error(_) => {
                            take(truthy(value, env.date_system));
                        }
                        _ => {}
                    }
                }
            }
            Arg::Direct(value) | Arg::Value(value) => match value {
                Value::Empty | Value::Array(_) => {}
                value => take(truthy(value, env.date_system)),
            },
            Arg::Number(n) => take(Ok(*n != 0.0)),
            Arg::Missing => take(Ok(false)),
            Arg::Array(_) => {}
        }
    }
    if let Some(e) = failed {
        return Value::Error(e);
    }
    if !seen {
        return Value::Error(ErrorValue::Value);
    }
    Value::Bool(result)
}

fn as_array(value: Value) -> Arc<ArrayValue> {
    match value {
        Value::Array(array) => array,
        single => Arc::new(ArrayValue {
            rows: 1,
            columns: 1,
            data: vec![single],
        }),
    }
}

fn operand(value: Value) -> Res<Operand> {
    Ok(Operand::Value(value))
}

/// `IF(test, then, else)`: only the branch taken is evaluated; an array
/// test chooses for each element.
fn if_function(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let test = eval.scalar_expr(args[0].as_ref())?;
    let system = eval.date_system();
    let missing_then = || Operand::Value(Value::Number(0.0));
    let missing_else = |written: bool| {
        Operand::Value(if written {
            Value::Number(0.0)
        } else {
            Value::Bool(false)
        })
    };
    let branch = |eval: &mut Eval<'_, '_>, chosen: bool| -> Res<Operand> {
        if args.len() == 1 {
            return operand(Value::Bool(chosen));
        }
        let (arg, absent) = if chosen {
            (args.get(1).and_then(Option::as_ref), missing_then())
        } else {
            (
                args.get(2).and_then(Option::as_ref),
                missing_else(args.len() > 2),
            )
        };
        match arg {
            Some(expr) => eval.eval(expr),
            None => Ok(absent),
        }
    };
    match test {
        Value::Array(tests) => {
            let then = branch(eval, true)?;
            let then = eval.array_value(then)?;
            let otherwise = branch(eval, false)?;
            let otherwise = eval.array_value(otherwise)?;
            let (then, otherwise) = (as_array(then), as_array(otherwise));
            let mut data = Vec::with_capacity(tests.data.len());
            for row in 0..tests.rows {
                for column in 0..tests.columns {
                    data.push(match strict(tests.get(row, column), system) {
                        Ok(true) => then.broadcast(row, column),
                        Ok(false) => otherwise.broadcast(row, column),
                        Err(error) => Value::Error(error),
                    });
                }
            }
            operand(Value::array(tests.rows, tests.columns, data))
        }
        test => match strict(&test, system) {
            Ok(chosen) => branch(eval, chosen),
            Err(error) => operand(Value::Error(error)),
        },
    }
}

/// `IFS(test1, value1, ...)`: the value of the first test that holds, `#N/A`
/// when none does. A test that is an array is not computed yet.
fn ifs(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    if !args.len().is_multiple_of(2) {
        return operand(Value::Error(ErrorValue::Na));
    }
    let system = eval.date_system();
    for pair in args.chunks(2) {
        match eval.scalar_expr(pair[0].as_ref())? {
            Value::Array(_) => {
                return Err(Abort(SkipReason::Unsupported(
                    "IFS with an array test".to_owned(),
                )));
            }
            test => match strict(&test, system) {
                Ok(true) => return eval_or_zero(eval, pair[1].as_ref()),
                Ok(false) => {}
                Err(error) => return operand(Value::Error(error)),
            },
        }
    }
    operand(Value::Error(ErrorValue::Na))
}

fn eval_or_zero(eval: &mut Eval<'_, '_>, expr: Option<&Expr>) -> Res<Operand> {
    match expr {
        Some(expr) => eval.eval(expr),
        None => operand(Value::Number(0.0)),
    }
}

/// `IFERROR` and `IFNA`: the value, or the fallback where it is an error
/// (any, or `#N/A`), element by element for an array.
fn replaced(
    eval: &mut Eval<'_, '_>,
    args: &[Option<Expr>],
    caught: fn(ErrorValue) -> bool,
) -> Res<Operand> {
    let first = eval.scalar_expr(args[0].as_ref())?;
    match first {
        Value::Array(array) => {
            if !array
                .data
                .iter()
                .any(|v| matches!(v, Value::Error(e) if caught(*e)))
            {
                return operand(Value::Array(array));
            }
            let fallback = match args[1].as_ref() {
                Some(expr) => eval.scalar_expr(Some(expr))?,
                None => Value::Number(0.0),
            };
            let fallback = as_array(fallback);
            let mut data = Vec::with_capacity(array.data.len());
            for row in 0..array.rows {
                for column in 0..array.columns {
                    data.push(match array.get(row, column) {
                        Value::Error(e) if caught(*e) => fallback.broadcast(row, column),
                        other => other.clone(),
                    });
                }
            }
            operand(Value::array(array.rows, array.columns, data))
        }
        Value::Error(e) if caught(e) => eval_or_zero(eval, args[1].as_ref()),
        other => operand(other),
    }
}

fn iferror(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    replaced(eval, args, |_| true)
}

fn ifna(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    replaced(eval, args, |e| e == ErrorValue::Na)
}

/// `SWITCH(value, match1, result1, ..., [default])`.
fn switch(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let subject = match eval.scalar_expr(args[0].as_ref())? {
        Value::Array(_) => {
            return Err(Abort(SkipReason::Unsupported(
                "SWITCH with an array value".to_owned(),
            )));
        }
        Value::Error(e) => return operand(Value::Error(e)),
        subject => subject,
    };
    let rest = &args[1..];
    for pair in rest.chunks(2) {
        let [candidate, result] = pair else {
            return eval_or_zero(eval, pair[0].as_ref());
        };
        match eval.scalar_expr(candidate.as_ref())? {
            Value::Error(e) => return operand(Value::Error(e)),
            candidate if compare(&subject, &candidate).is_eq() => {
                return eval_or_zero(eval, result.as_ref());
            }
            _ => {}
        }
    }
    operand(Value::Error(ErrorValue::Na))
}
