//! `LAMBDA` and the functions that take one: `MAP`, `BYROW`, `BYCOL`,
//! `REDUCE`, `SCAN` and `MAKEARRAY`. A lambda is never a value of the
//! evaluator (see `Eval::callable`): it is called where it is written, or by
//! the name `LET` bound it to.

use std::sync::Arc;

use oxoffice_xlsx_formula::{ErrorValue, Expr, NameRef, Scope};

use super::{error_of, shaped, value_of, zero_empty};
use crate::SkipReason;
use crate::eval::{Abort, Callable, Eval, Local, Operand, Res, number_of_at};
use crate::registry::{ArgKind, Body, FunctionDef, Lazy, Registry};
use crate::value::{ArrayValue, MAX_ARRAY, Value};

pub(super) fn register(registry: &mut Registry) {
    let lazy: [(&'static str, usize, usize, Lazy); 7] = [
        ("LAMBDA", 1, 253, lambda),
        ("ISOMITTED", 1, 1, isomitted),
        ("MAP", 2, 253, map),
        ("BYROW", 1, 2, |eval, args| by_line(eval, args, false)),
        ("BYCOL", 1, 2, |eval, args| by_line(eval, args, true)),
        ("REDUCE", 3, 3, |eval, args| fold(eval, args, false)),
        ("SCAN", 3, 3, |eval, args| fold(eval, args, true)),
    ];
    for (name, min, max, body) in lazy {
        registry.add(FunctionDef {
            name,
            min,
            max,
            args: &[ArgKind::Any],
            volatile: false,
            dynamic: false,
            body: Body::Lazy(body),
        });
    }
    registry.add(FunctionDef {
        name: "MAKEARRAY",
        min: 3,
        max: 3,
        args: &[ArgKind::Any],
        volatile: false,
        dynamic: false,
        body: Body::Lazy(makearray),
    });
}

/// A `LAMBDA` that is neither called nor passed: its result would be a
/// lambda, which no cell shows (Excel gives `#CALC!`), so the formula is
/// skipped.
fn lambda(_: &mut Eval<'_, '_>, _: &[Option<Expr>]) -> Res<Operand> {
    Err(Abort(SkipReason::Unsupported(
        "a LAMBDA that is the result of a formula".to_owned(),
    )))
}

fn isomitted(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let Some(Some(Expr::Name(NameRef {
        scope: Scope::Home,
        name,
    }))) = args.first()
    else {
        return error_of(ErrorValue::Value);
    };
    match eval.local(name) {
        Some(Local::Omitted) => value_of(Value::Bool(true)),
        Some(_) => value_of(Value::Bool(false)),
        None => error_of(ErrorValue::Name),
    }
}

// Shared ---------------------------------------------------------------------

/// What an array argument evaluates to, or the error it is.
pub(super) fn array_arg(
    eval: &mut Eval<'_, '_>,
    expr: Option<&Expr>,
) -> Res<Result<Arc<ArrayValue>, ErrorValue>> {
    Ok(match eval.array_expr(expr)? {
        Value::Error(error) => Err(error),
        Value::Array(array) => Ok(array),
        single => Ok(Arc::new(ArrayValue {
            rows: 1,
            columns: 1,
            data: vec![single],
        })),
    })
}

/// A number argument, truncated.
fn whole_arg(eval: &mut Eval<'_, '_>, expr: Option<&Expr>) -> Res<Result<f64, ErrorValue>> {
    let value = eval.scalar_expr(expr)?;
    Ok(number_of_at(&value, eval.conv()).map(f64::trunc))
}

/// What a lambda returned, as the value of one element: an error is that
/// element's value; more than one element is `#CALC!`.
pub(super) fn element(eval: &mut Eval<'_, '_>, result: Operand) -> Res<Result<Value, ErrorValue>> {
    Ok(match eval.array_value(result)? {
        Value::Array(array) => match array.data.as_slice() {
            [one] => Ok(one.clone()),
            _ => Err(ErrorValue::Calc),
        },
        value => Ok(value),
    })
}

/// A call's argument for an element of an array.
fn item(value: &Value) -> Option<Operand> {
    Some(Operand::Value(value.clone()))
}

/// The function an argument is, or the error that ends the call: a value
/// that is not a function, or a lambda that does not take `count` arguments.
fn function(
    eval: &mut Eval<'_, '_>,
    expr: Option<&Expr>,
    count: usize,
) -> Res<Result<Callable, ErrorValue>> {
    Ok(match eval.callable(expr)? {
        Callable::Error(error) => Err(error),
        callable if !callable.accepts(count) => Err(ErrorValue::Value),
        callable => Ok(callable),
    })
}

// MAP, BYROW and BYCOL -------------------------------------------------------

fn map(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let (last, arrays) = args.split_last().expect("two arguments or more");
    let callable = match function(eval, last.as_ref(), arrays.len())? {
        Ok(callable) => callable,
        Err(error) => return error_of(error),
    };
    let mut inputs = Vec::with_capacity(arrays.len());
    for array in arrays {
        match array_arg(eval, array.as_ref())? {
            Ok(array) => inputs.push(array),
            Err(error) => return error_of(error),
        }
    }
    let (rows, columns) = (inputs[0].rows, inputs[0].columns);
    if inputs
        .iter()
        .any(|array| array.rows != rows || array.columns != columns)
    {
        return error_of(ErrorValue::Value);
    }
    let mut data = Vec::with_capacity(rows * columns);
    for at in 0..rows * columns {
        let arguments = inputs.iter().map(|array| item(&array.data[at])).collect();
        let result = eval.apply(&callable, arguments)?;
        match element(eval, result)? {
            Ok(value) => data.push(value),
            Err(error) => return error_of(error),
        }
    }
    value_of(zero_empty(shaped(rows, columns, data)))
}

fn by_line(eval: &mut Eval<'_, '_>, args: &[Option<Expr>], by_column: bool) -> Res<Operand> {
    if args.len() != 2 {
        return error_of(ErrorValue::Value);
    }
    let callable = match function(eval, args[1].as_ref(), 1)? {
        Ok(callable) => callable,
        Err(error) => return error_of(error),
    };
    let array = match array_arg(eval, args[0].as_ref())? {
        Ok(array) => array,
        Err(error) => return error_of(error),
    };
    let count = if by_column { array.columns } else { array.rows };
    let mut data = Vec::with_capacity(count);
    for at in 0..count {
        let line: Vec<Value> = if by_column {
            (0..array.rows).map(|r| array.get(r, at).clone()).collect()
        } else {
            (0..array.columns)
                .map(|c| array.get(at, c).clone())
                .collect()
        };
        let argument = if by_column {
            shaped(line.len(), 1, line)
        } else {
            shaped(1, line.len(), line)
        };
        let result = eval.apply(&callable, vec![Some(Operand::Value(argument))])?;
        match element(eval, result)? {
            Ok(value) => data.push(value),
            Err(error) => return error_of(error),
        }
    }
    let (rows, columns) = if by_column { (1, count) } else { (count, 1) };
    value_of(zero_empty(shaped(rows, columns, data)))
}

// REDUCE and SCAN ------------------------------------------------------------

fn fold(eval: &mut Eval<'_, '_>, args: &[Option<Expr>], scan: bool) -> Res<Operand> {
    let callable = match function(eval, args[2].as_ref(), 2)? {
        Ok(callable) => callable,
        Err(error) => return error_of(error),
    };
    let initial = match args[0].as_ref() {
        None => None,
        Some(expr) => match array_arg(eval, Some(expr))? {
            Ok(array) if array.data.len() == 1 => Some(array.data[0].clone()),
            // REDUCE carries an array; SCAN writes one value per element.
            Ok(array) if !scan => Some(Value::Array(array)),
            Ok(_) => return error_of(ErrorValue::Value),
            Err(error) => return error_of(error),
        },
    };
    let array = match array_arg(eval, args[1].as_ref())? {
        Ok(array) => array,
        Err(error) => return error_of(error),
    };
    let (mut accumulator, rest) = match initial {
        Some(initial) => (initial, &array.data[..]),
        None => (array.data[0].clone(), &array.data[1..]),
    };
    let mut seen = Vec::with_capacity(array.data.len());
    if scan && rest.len() < array.data.len() {
        seen.push(accumulator.clone());
    }
    for value in rest {
        let result = eval.apply(&callable, vec![item(&accumulator), item(value)])?;
        accumulator = if scan {
            match element(eval, result)? {
                Ok(value) => value,
                Err(error) => return error_of(error),
            }
        } else {
            eval.array_value(result)?
        };
        if scan {
            seen.push(accumulator.clone());
        }
    }
    if scan {
        return value_of(zero_empty(shaped(array.rows, array.columns, seen)));
    }
    value_of(zero_empty(accumulator))
}

// MAKEARRAY ------------------------------------------------------------------

fn makearray(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let callable = match function(eval, args[2].as_ref(), 2)? {
        Ok(callable) => callable,
        Err(error) => return error_of(error),
    };
    let rows = match whole_arg(eval, args[0].as_ref())? {
        Ok(rows) => rows,
        Err(error) => return error_of(error),
    };
    let columns = match whole_arg(eval, args[1].as_ref())? {
        Ok(columns) => columns,
        Err(error) => return error_of(error),
    };
    if rows < 1.0 || columns < 1.0 {
        return error_of(ErrorValue::Value);
    }
    if rows * columns > MAX_ARRAY as f64 {
        return error_of(ErrorValue::Num);
    }
    let (rows, columns) = (rows as usize, columns as usize);
    let mut data = Vec::with_capacity(rows * columns);
    for row in 0..rows {
        for column in 0..columns {
            let result = eval.apply(
                &callable,
                vec![
                    Some(Operand::Value(Value::Number((row + 1) as f64))),
                    Some(Operand::Value(Value::Number((column + 1) as f64))),
                ],
            )?;
            match element(eval, result)? {
                Ok(value) => data.push(value),
                Err(error) => return error_of(error),
            }
        }
    }
    value_of(zero_empty(shaped(rows, columns, data)))
}
