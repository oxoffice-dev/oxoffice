//! Dynamic arrays: functions whose result is an array that spills.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::Arc;

use oxoffice_xlsx_formula::{ErrorValue, Expr, NameRef, Scope};

use super::logic::truthy;
use super::text::simple_lower;
use super::{error_of, shaped, value_of, zero_empty};
use crate::SkipReason;
use crate::eval::{Abort, Eval, Operand, Res, number_of_at, text_of};
use crate::registry::{Arg, ArgKind, Body, Eager, Env, FunctionDef, Lazy, Registry};
use crate::value::{ArrayValue, Value, fifteen_digits};

pub(super) fn register(registry: &mut Registry) {
    use ArgKind::{Any, Array};
    let eager: [(&'static str, usize, usize, &'static [ArgKind], Eager); 6] = [
        ("SORT", 1, 4, &[Array, Array, Array, Any], sort),
        ("FILTER", 2, 3, &[Array, Array, Any], filter),
        ("UNIQUE", 1, 3, &[Array, Any, Any], unique),
        ("SEQUENCE", 1, 4, &[Any], sequence),
        ("TRANSPOSE", 1, 1, &[Array], transpose),
        ("TEXTSPLIT", 2, 6, &[Array], textsplit),
    ];
    for (name, min, max, args, body) in eager {
        registry.add(FunctionDef {
            name,
            min,
            max,
            args,
            volatile: false,
            dynamic: false,
            body: Body::Eager(body),
        });
    }
    let lazy: [(&'static str, usize, usize, Lazy); 3] = [
        ("SORTBY", 2, 253, sortby),
        ("LET", 3, 253, let_function),
        ("EXPAND", 2, 4, expand_call),
    ];
    for (name, min, max, body) in lazy {
        registry.add(FunctionDef {
            name,
            min,
            max,
            args: &[Any],
            volatile: false,
            dynamic: false,
            body: Body::Lazy(body),
        });
    }
}

// Shared ---------------------------------------------------------------------

/// The array of an argument, or the error it is.
fn array_of(arg: Option<&Arg>) -> Result<Arc<ArrayValue>, ErrorValue> {
    match arg {
        Some(Arg::Array(array)) => match array.data.as_slice() {
            [Value::Error(error)] => Err(*error),
            _ => Ok(array.clone()),
        },
        _ => Ok(Arc::new(ArrayValue {
            rows: 1,
            columns: 1,
            data: vec![Value::Empty],
        })),
    }
}

fn number(arg: Option<&Arg>, default: f64, env: &Env) -> Result<f64, ErrorValue> {
    match arg {
        None | Some(Arg::Missing) => Ok(default),
        Some(Arg::Number(number)) => Ok(*number),
        Some(Arg::Value(value)) | Some(Arg::Direct(value)) => number_of_at(value, env.conv()),
        Some(_) => Err(ErrorValue::Value),
    }
}

fn flag(arg: Option<&Arg>, env: &Env) -> Result<bool, ErrorValue> {
    match arg {
        None | Some(Arg::Missing) => Ok(false),
        Some(Arg::Value(value)) | Some(Arg::Direct(value)) => truthy(value, env.conv()),
        Some(Arg::Number(number)) => Ok(*number != 0.0),
        Some(_) => Err(ErrorValue::Value),
    }
}

/// Sort order: numbers, text, booleans, errors; empty cells last whichever
/// the direction. See [`crate::value::sort_order`].
fn sort_order(a: &Value, b: &Value, descending: bool) -> Ordering {
    crate::value::sort_order(a, b, descending, false)
}

/// The order of `count` lines by keys, each a value per line and a
/// direction; stable.
fn ordered(count: usize, keys: &[(Vec<&Value>, bool)]) -> Vec<usize> {
    let mut lines: Vec<usize> = (0..count).collect();
    lines.sort_by(|a, b| {
        keys.iter()
            .map(|(values, descending)| sort_order(values[*a], values[*b], *descending))
            .find(|order| order.is_ne())
            .unwrap_or(Ordering::Equal)
    });
    lines
}

/// The array with its rows (or columns) in this order.
fn reordered(array: &ArrayValue, lines: &[usize], by_column: bool) -> Value {
    let mut data = Vec::with_capacity(array.data.len());
    if by_column {
        for row in 0..array.rows {
            data.extend(lines.iter().map(|&c| array.get(row, c).clone()));
        }
    } else {
        for &row in lines {
            data.extend((0..array.columns).map(|c| array.get(row, c).clone()));
        }
    }
    zero_empty(shaped(array.rows, array.columns, data))
}

fn line(array: &ArrayValue, at: usize, by_column: bool) -> Vec<&Value> {
    if by_column {
        (0..array.rows).map(|r| array.get(r, at)).collect()
    } else {
        (0..array.columns).map(|c| array.get(at, c)).collect()
    }
}

fn direction(value: &Value, env: &Env) -> Result<bool, ErrorValue> {
    match number_of_at(value, env.conv())? {
        1.0 => Ok(false),
        -1.0 => Ok(true),
        _ => Err(ErrorValue::Value),
    }
}

// SORT and SORTBY -----------------------------------------------------------

fn sort(env: &Env, args: &[Arg]) -> Value {
    let run = || -> Result<Value, ErrorValue> {
        let array = array_of(args.first())?;
        let by_column = flag(args.get(3), env)?;
        let indexes = match args.get(1) {
            Some(Arg::Array(indexes)) => indexes.data.clone(),
            _ => vec![Value::Number(1.0)],
        };
        let orders = match args.get(2) {
            Some(Arg::Array(orders)) => orders.data.clone(),
            _ => vec![Value::Number(1.0)],
        };
        if orders.len() != 1 && orders.len() != indexes.len() {
            return Err(ErrorValue::Value);
        }
        let (lines, across) = if by_column {
            (array.columns, array.rows)
        } else {
            (array.rows, array.columns)
        };
        let mut keys = Vec::new();
        for (n, index) in indexes.iter().enumerate() {
            let at = number_of_at(index, env.conv())?.trunc();
            if at < 1.0 || at > across as f64 {
                return Err(ErrorValue::Value);
            }
            let descending = direction(&orders[if orders.len() == 1 { 0 } else { n }], env)?;
            let values = if by_column {
                (0..array.columns)
                    .map(|c| array.get(at as usize - 1, c))
                    .collect()
            } else {
                (0..array.rows)
                    .map(|r| array.get(r, at as usize - 1))
                    .collect()
            };
            keys.push((values, descending));
        }
        let order = ordered(lines, &keys);
        Ok(reordered(&array, &order, by_column))
    };
    run().unwrap_or_else(Value::Error)
}

fn sortby(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let array = eval.array_expr(args[0].as_ref())?;
    let array = match array {
        Value::Error(error) => return error_of(error),
        Value::Array(array) => array,
        single => Arc::new(ArrayValue {
            rows: 1,
            columns: 1,
            data: vec![single],
        }),
    };
    let mut by_arrays = Vec::new();
    let mut at = 1;
    while at < args.len() {
        let by = eval.array_expr(args[at].as_ref())?;
        let descending = match args.get(at + 1) {
            Some(arg) => eval.scalar_expr(arg.as_ref())?,
            None => Value::Number(1.0),
        };
        by_arrays.push((by, descending));
        at += 2;
    }
    let env = &eval.run.env;
    let run = || -> Result<Value, ErrorValue> {
        let mut orientation: Option<bool> = None;
        let mut keys = Vec::new();
        let mut holders = Vec::new();
        for (by, descending) in &by_arrays {
            let by = match by {
                Value::Error(error) => return Err(*error),
                Value::Array(by) => by.clone(),
                single => Arc::new(ArrayValue {
                    rows: 1,
                    columns: 1,
                    data: vec![single.clone()],
                }),
            };
            let by_column = if by.columns == 1 && by.rows == array.rows {
                false
            } else if by.rows == 1 && by.columns == array.columns {
                true
            } else {
                return Err(ErrorValue::Value);
            };
            if *orientation.get_or_insert(by_column) != by_column {
                return Err(ErrorValue::Value);
            }
            holders.push((by, direction(descending, env)?));
        }
        let by_column = orientation.unwrap_or(false);
        let count = if by_column { array.columns } else { array.rows };
        for (by, descending) in &holders {
            keys.push((by.data.iter().collect::<Vec<_>>(), *descending));
        }
        let order = ordered(count, &keys);
        Ok(reordered(&array, &order, by_column))
    };
    value_of(run().unwrap_or_else(Value::Error))
}

// FILTER ----------------------------------------------------------------------

fn filter(env: &Env, args: &[Arg]) -> Value {
    let run = || -> Result<Value, ErrorValue> {
        let array = array_of(args.first())?;
        let include = array_of(args.get(1))?;
        let by_column = if include.columns == 1 && include.rows == array.rows {
            false
        } else if include.rows == 1 && include.columns == array.columns {
            true
        } else {
            return Err(ErrorValue::Value);
        };
        let mut kept = Vec::new();
        for (at, value) in include.data.iter().enumerate() {
            let keep = match value {
                Value::Bool(keep) => *keep,
                Value::Number(number) => *number != 0.0,
                Value::Empty => false,
                Value::Error(error) => return Err(*error),
                _ => return Err(ErrorValue::Value),
            };
            if keep {
                kept.push(at);
            }
        }
        if kept.is_empty() {
            return match args.get(2) {
                Some(Arg::Value(value)) | Some(Arg::Direct(value)) => Ok(zero_empty(value.clone())),
                _ => Err(ErrorValue::Calc),
            };
        }
        let _ = env;
        let (rows, columns) = if by_column {
            (array.rows, kept.len())
        } else {
            (kept.len(), array.columns)
        };
        let mut data = Vec::with_capacity(rows * columns);
        if by_column {
            for row in 0..array.rows {
                data.extend(kept.iter().map(|&c| array.get(row, c).clone()));
            }
        } else {
            for &row in &kept {
                data.extend((0..array.columns).map(|c| array.get(row, c).clone()));
            }
        }
        Ok(zero_empty(shaped(rows, columns, data)))
    };
    run().unwrap_or_else(Value::Error)
}

// UNIQUE ----------------------------------------------------------------------

pub(super) fn key_of(value: &Value) -> String {
    match value {
        Value::Number(n) => format!("n{:x}", (fifteen_digits(*n) + 0.0).to_bits()),
        Value::Text(text) => format!("t{}", text.to_lowercase()),
        Value::Bool(b) => format!("b{b}"),
        Value::Error(error) => format!("e{error:?}"),
        Value::Empty | Value::Array(_) => "-".to_owned(),
    }
}

fn unique(env: &Env, args: &[Arg]) -> Value {
    let run = || -> Result<Value, ErrorValue> {
        let array = array_of(args.first())?;
        let by_column = flag(args.get(1), env)?;
        let once = flag(args.get(2), env)?;
        let count = if by_column { array.columns } else { array.rows };
        let mut seen: HashMap<String, usize> = HashMap::new();
        let mut order: Vec<(usize, String)> = Vec::new();
        for at in 0..count {
            let key = line(&array, at, by_column)
                .iter()
                .map(|v| key_of(v))
                .collect::<Vec<_>>()
                .join("\u{1}");
            let times = seen.entry(key.clone()).or_insert(0);
            *times += 1;
            if *times == 1 {
                order.push((at, key));
            }
        }
        let kept: Vec<usize> = order
            .into_iter()
            .filter(|(_, key)| !once || seen[key] == 1)
            .map(|(at, _)| at)
            .collect();
        if kept.is_empty() {
            return Err(ErrorValue::Calc);
        }
        Ok(reordered_subset(&array, &kept, by_column))
    };
    run().unwrap_or_else(Value::Error)
}

fn reordered_subset(array: &ArrayValue, lines: &[usize], by_column: bool) -> Value {
    let (rows, columns) = if by_column {
        (array.rows, lines.len())
    } else {
        (lines.len(), array.columns)
    };
    let mut data = Vec::with_capacity(rows * columns);
    if by_column {
        for row in 0..array.rows {
            data.extend(lines.iter().map(|&c| array.get(row, c).clone()));
        }
    } else {
        for &row in lines {
            data.extend((0..array.columns).map(|c| array.get(row, c).clone()));
        }
    }
    zero_empty(shaped(rows, columns, data))
}

// SEQUENCE and TRANSPOSE ------------------------------------------------------

fn sequence(env: &Env, args: &[Arg]) -> Value {
    let run = || -> Result<Value, ErrorValue> {
        let rows = number(args.first(), 1.0, env)?.trunc();
        let columns = number(args.get(1), 1.0, env)?.trunc();
        let start = number(args.get(2), 1.0, env)?;
        let step = number(args.get(3), 1.0, env)?;
        if rows < 0.0 || columns < 0.0 {
            return Err(ErrorValue::Value);
        }
        if rows == 0.0 || columns == 0.0 {
            return Err(ErrorValue::Calc);
        }
        if rows * columns > crate::value::MAX_ARRAY as f64 {
            return Err(ErrorValue::Num);
        }
        let (rows, columns) = (rows as usize, columns as usize);
        let data = (0..rows * columns)
            .map(|n| Value::Number(start + step * n as f64))
            .collect();
        Ok(shaped(rows, columns, data))
    };
    run().unwrap_or_else(Value::Error)
}

fn transpose(_: &Env, args: &[Arg]) -> Value {
    match array_of(args.first()) {
        Err(error) => Value::Error(error),
        Ok(array) => {
            let mut data = Vec::with_capacity(array.data.len());
            for column in 0..array.columns {
                for row in 0..array.rows {
                    data.push(array.get(row, column).clone());
                }
            }
            zero_empty(shaped(array.columns, array.rows, data))
        }
    }
}

// TEXTSPLIT and EXPAND --------------------------------------------------------

/// The value of a one-element argument (an error is a value here: `pad_with`
/// may be one), `None` when it is left out, `#VALUE!` for an array of more
/// than one element.
fn single(arg: Option<&Arg>) -> Result<Option<Value>, ErrorValue> {
    match arg {
        None | Some(Arg::Missing) => Ok(None),
        Some(Arg::Array(array)) => match array.data.as_slice() {
            [value] => Ok(Some(value.clone())),
            _ => Err(ErrorValue::Value),
        },
        Some(Arg::Value(value)) | Some(Arg::Direct(value)) => Ok(Some(value.clone())),
        Some(Arg::Number(number)) => Ok(Some(Value::Number(*number))),
        Some(Arg::Cells(_)) => Err(ErrorValue::Value),
    }
}

/// The delimiters of an argument, each as characters: any text of an array,
/// none when the argument is left out; an empty one is `#VALUE!`.
fn delimiters(arg: Option<&Arg>, lower: bool) -> Result<Vec<Vec<char>>, ErrorValue> {
    let Some(Arg::Array(array)) = arg else {
        return Ok(Vec::new());
    };
    let mut found = Vec::new();
    for value in &array.data {
        let text = text_of(value)?;
        if text.is_empty() {
            return Err(ErrorValue::Value);
        }
        found.push(if lower {
            text.chars().map(simple_lower).collect()
        } else {
            text.chars().collect()
        });
    }
    Ok(found)
}

/// `text` cut at every delimiter, scanning left to right; where several match
/// at one place the longest cuts.
fn cut(text: &[char], delimiters: &[Vec<char>], lower: bool) -> Vec<Vec<char>> {
    let mut pieces = Vec::new();
    let mut piece = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let matched = delimiters
            .iter()
            .filter(|delimiter| {
                text.len() - at >= delimiter.len()
                    && delimiter.iter().enumerate().all(|(n, &c)| {
                        let t = text[at + n];
                        c == if lower { simple_lower(t) } else { t }
                    })
            })
            .map(Vec::len)
            .max();
        match matched {
            Some(length) => {
                pieces.push(std::mem::take(&mut piece));
                at += length;
            }
            None => {
                piece.push(text[at]);
                at += 1;
            }
        }
    }
    pieces.push(piece);
    pieces
}

fn textsplit(env: &Env, args: &[Arg]) -> Value {
    let run = || -> Result<Value, ErrorValue> {
        let text = match single(args.first())? {
            Some(value) => text_of(&value)?,
            None => String::new(),
        };
        let ignore_empty = match single(args.get(3))? {
            Some(value) => truthy(&value, env.conv())?,
            None => false,
        };
        let lower = match single(args.get(4))? {
            Some(value) => match number_of_at(&value, env.conv())?.trunc() {
                0.0 => false,
                1.0 => true,
                _ => return Err(ErrorValue::Value),
            },
            None => false,
        };
        let pad = single(args.get(5))?.unwrap_or(Value::Error(ErrorValue::Na));
        let by_column = delimiters(args.get(1), lower)?;
        let by_row = delimiters(args.get(2), lower)?;
        if by_column.is_empty() && by_row.is_empty() {
            return Err(ErrorValue::Value);
        }
        let text: Vec<char> = text.chars().collect();
        let mut lines = if by_row.is_empty() {
            vec![text]
        } else {
            cut(&text, &by_row, lower)
        };
        if ignore_empty {
            lines.retain(|line| !line.is_empty());
        }
        let mut cells: Vec<Vec<String>> = Vec::new();
        for line in lines {
            let mut pieces = if by_column.is_empty() {
                vec![line]
            } else {
                cut(&line, &by_column, lower)
            };
            if ignore_empty {
                pieces.retain(|piece| !piece.is_empty());
                if pieces.is_empty() {
                    continue;
                }
            }
            cells.push(
                pieces
                    .into_iter()
                    .map(|p| p.into_iter().collect())
                    .collect(),
            );
        }
        let columns = cells.iter().map(Vec::len).max().unwrap_or(0);
        if columns == 0 {
            return Err(ErrorValue::Calc);
        }
        let mut data = Vec::with_capacity(cells.len() * columns);
        for line in &cells {
            for at in 0..columns {
                data.push(match line.get(at) {
                    Some(piece) => Value::Text(piece.clone()),
                    None => pad.clone(),
                });
            }
        }
        Ok(zero_empty(shaped(cells.len(), columns, data)))
    };
    run().unwrap_or_else(Value::Error)
}

/// A size of `EXPAND`: `None` when it is left out.
fn size(arg: Option<&Arg>, env: &Env) -> Result<Option<f64>, ErrorValue> {
    match single(arg)? {
        None => Ok(None),
        Some(value) => Ok(Some(number_of_at(&value, env.conv())?.trunc())),
    }
}

/// `EXPAND` with its arguments evaluated as arrays. A size read from a blank
/// cell is skipped, not guessed: Excel's answer for it is not known here
/// (left out, 0 or an error).
fn expand_call(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let mut given = Vec::with_capacity(args.len());
    for (at, arg) in args.iter().enumerate() {
        let Some(expr) = arg else {
            given.push(Arg::Missing);
            continue;
        };
        let array = match eval.array_expr(Some(expr))? {
            Value::Array(array) => array,
            single => Arc::new(ArrayValue {
                rows: 1,
                columns: 1,
                data: vec![single],
            }),
        };
        if matches!(at, 1 | 2) && matches!(array.data.as_slice(), [Value::Empty]) {
            return Err(Abort(SkipReason::Unsupported(
                "EXPAND with a size read from a blank cell".to_owned(),
            )));
        }
        given.push(Arg::Array(array));
    }
    value_of(expand(&eval.run.env, &given))
}

fn expand(env: &Env, args: &[Arg]) -> Value {
    let run = || -> Result<Value, ErrorValue> {
        let array = array_of(args.first())?;
        let rows = size(args.get(1), env)?;
        let columns = size(args.get(2), env)?;
        let pad = single(args.get(3))?.unwrap_or(Value::Error(ErrorValue::Na));
        let rows = rows.unwrap_or(array.rows as f64);
        let columns = columns.unwrap_or(array.columns as f64);
        if rows < array.rows as f64 || columns < array.columns as f64 {
            return Err(ErrorValue::Value);
        }
        if rows * columns > crate::value::MAX_ARRAY as f64 {
            return Err(ErrorValue::Num);
        }
        let (rows, columns) = (rows as usize, columns as usize);
        let mut data = Vec::with_capacity(rows * columns);
        for row in 0..rows {
            for column in 0..columns {
                data.push(if row < array.rows && column < array.columns {
                    array.get(row, column).clone()
                } else {
                    pad.clone()
                });
            }
        }
        Ok(zero_empty(shaped(rows, columns, data)))
    };
    run().unwrap_or_else(Value::Error)
}

// LET -------------------------------------------------------------------------

fn let_function(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    if args.len().is_multiple_of(2) {
        return error_of(ErrorValue::Value);
    }
    let keep = eval.bound();
    let result = bind_and_calculate(eval, args);
    eval.unbind(keep);
    result
}

fn bind_and_calculate(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let (last, pairs) = args.split_last().expect("an odd count of 3 or more");
    for pair in pairs.chunks(2) {
        let Some(Expr::Name(NameRef {
            scope: Scope::Home,
            name,
        })) = &pair[0]
        else {
            return error_of(ErrorValue::Value);
        };
        if let Some(lambda) = pair[1].as_ref().and_then(|expr| eval.lambda_of(expr)) {
            match lambda {
                Ok(closure) => eval.bind_lambda(name, closure),
                Err(error) => eval.bind(name, Operand::Value(Value::Error(error))),
            }
            continue;
        }
        let value = match &pair[1] {
            Some(expr) => eval.eval(expr)?,
            None => Operand::Value(Value::Empty),
        };
        eval.bind(name, value);
    }
    match last {
        Some(expr) => eval.eval(expr),
        None => value_of(Value::Number(0.0)),
    }
}
