//! Lookup and reference: searching a table, and naming cells by position.

use std::cmp::Ordering;
use std::sync::Arc;

use oxoffice_xlsx_formula::{ErrorValue, Expr, MAX_COLUMNS, MAX_ROWS};

use super::criteria::Pattern;
use super::logic::truthy;
use super::{error_of, lifted, operand, value_of, whole, zero_empty};
use crate::SkipReason;
use crate::eval::{Abort, Eval, Operand, Res, number_of_at};
use crate::registry::{ArgKind, Body, FunctionDef, Lazy, Registry};
use crate::source::Area;
use crate::value::{ArrayValue, MAX_ARRAY, Value, compare};

pub(super) fn register(registry: &mut Registry) {
    let rows: [(&'static str, usize, usize, bool, Lazy); 10] = [
        ("VLOOKUP", 3, 4, false, |e, a| table_lookup(e, a, false)),
        ("HLOOKUP", 3, 4, false, |e, a| table_lookup(e, a, true)),
        ("XLOOKUP", 3, 6, false, xlookup),
        ("INDEX", 2, 4, false, index),
        ("MATCH", 2, 3, false, match_function),
        ("CHOOSE", 2, 255, false, choose),
        ("ROW", 0, 1, false, |e, a| row_column(e, a, false)),
        ("COLUMN", 0, 1, false, |e, a| row_column(e, a, true)),
        ("OFFSET", 3, 5, true, offset),
        ("INDIRECT", 1, 2, true, indirect),
    ];
    for (name, min, max, dynamic, body) in rows {
        registry.add(FunctionDef {
            name,
            min,
            max,
            args: &[ArgKind::Any],
            volatile: dynamic,
            dynamic,
            body: Body::Lazy(body),
        });
    }
}

// A table read from its operand ------------------------------------------

static EMPTY: Value = Value::Empty;

/// The cells of a range or an array: the declared shape, and the values of
/// the part that holds any (a whole column is not read to its end).
struct Grid {
    rows: usize,
    columns: usize,
    used_rows: usize,
    used_columns: usize,
    data: Vec<Value>,
    /// The range it was read from, when it is one.
    origin: Option<(usize, Area)>,
}

impl Grid {
    fn get(&self, row: usize, column: usize) -> &Value {
        if row < self.used_rows && column < self.used_columns {
            &self.data[row * self.used_columns + column]
        } else {
            &EMPTY
        }
    }

    fn of_array(array: &ArrayValue) -> Grid {
        Grid {
            rows: array.rows,
            columns: array.columns,
            used_rows: array.rows,
            used_columns: array.columns,
            data: array.data.clone(),
            origin: None,
        }
    }
}

/// The grid an operand is, or the error it is.
fn grid(eval: &mut Eval<'_, '_>, operand: Operand) -> Res<Result<Grid, ErrorValue>> {
    match operand {
        Operand::Value(Value::Error(error)) => Ok(Err(error)),
        Operand::Value(Value::Array(array)) => Ok(Ok(Grid::of_array(&array))),
        Operand::Value(single) => Ok(Ok(Grid::of_array(&ArrayValue {
            rows: 1,
            columns: 1,
            data: vec![single],
        }))),
        Operand::Ref(areas) => {
            let [(sheet, area)] = areas.as_slice() else {
                return Ok(Err(ErrorValue::Value));
            };
            let cells = eval.read_cells(*sheet, *area)?;
            let used_rows = cells
                .iter()
                .map(|c| (c.0 - area.first_row) as usize + 1)
                .max()
                .unwrap_or(0);
            let used_columns = cells
                .iter()
                .map(|c| (c.1 - area.first_column) as usize + 1)
                .max()
                .unwrap_or(0);
            if used_rows.saturating_mul(used_columns) > MAX_ARRAY {
                return Err(Abort(SkipReason::TooLarge));
            }
            let mut data = vec![Value::Empty; used_rows * used_columns];
            for (row, column, value) in cells {
                data[(row - area.first_row) as usize * used_columns
                    + (column - area.first_column) as usize] = value;
            }
            Ok(Ok(Grid {
                rows: area.rows() as usize,
                columns: area.columns() as usize,
                used_rows,
                used_columns,
                data,
                origin: Some((*sheet, *area)),
            }))
        }
    }
}

// Matching ------------------------------------------------------------------

#[derive(PartialEq, Clone, Copy)]
enum Kind {
    Number,
    Text,
    Bool,
    Error,
    Empty,
}

fn kind(value: &Value) -> Kind {
    match value {
        Value::Number(_) => Kind::Number,
        Value::Text(_) => Kind::Text,
        Value::Bool(_) => Kind::Bool,
        Value::Error(_) => Kind::Error,
        _ => Kind::Empty,
    }
}

/// What a lookup value is searched as: an empty one is 0.
fn searched(value: Value) -> Value {
    match value {
        Value::Empty => Value::Number(0.0),
        other => other,
    }
}

fn has_wildcard(text: &str) -> bool {
    text.contains(['*', '?', '~'])
}

/// Whether a cell is what an exact search looks for: the same kind of
/// value and equal; text may carry wildcards.
fn is_match(cell: &Value, wanted: &Value, wildcards: bool) -> bool {
    if kind(cell) != kind(wanted) || kind(cell) == Kind::Empty {
        return false;
    }
    match (cell, wanted) {
        (Value::Text(text), Value::Text(pattern)) if wildcards && has_wildcard(pattern) => {
            Pattern::new(pattern).full(text)
        }
        (Value::Error(a), Value::Error(b)) => a == b,
        _ => compare(cell, wanted).is_eq(),
    }
}

fn exact_position<'a>(
    len: usize,
    at: &dyn Fn(usize) -> &'a Value,
    wanted: &Value,
    wildcards: bool,
    reverse: bool,
) -> Option<usize> {
    let mut found = |i: usize| is_match(at(i), wanted, wildcards).then_some(i);
    if reverse {
        (0..len).rev().find_map(&mut found)
    } else {
        (0..len).find_map(&mut found)
    }
}

/// Excel's binary search: among the cells of the searched kind, the last
/// whose value is not past `wanted` (`ascending`) or not before it
/// (descending). An unsorted column gives the answer of the search, not the
/// right one.
fn binary_position<'a>(
    len: usize,
    at: &dyn Fn(usize) -> &'a Value,
    wanted: &Value,
    ascending: bool,
) -> Option<usize> {
    let wanted_kind = kind(wanted);
    if matches!(wanted_kind, Kind::Error | Kind::Empty) {
        return None;
    }
    let positions: Vec<usize> = (0..len).filter(|i| kind(at(*i)) == wanted_kind).collect();
    // Excel finds nothing when the first value is already past the key.
    if let Some(&first) = positions.first() {
        let order = compare(at(first), wanted);
        if (ascending && order == Ordering::Greater) || (!ascending && order == Ordering::Less) {
            return None;
        }
    }
    let (mut low, mut high) = (0, positions.len());
    let mut best = None;
    while low < high {
        let middle = (low + high) / 2;
        let order = compare(at(positions[middle]), wanted);
        let before = if ascending {
            order != Ordering::Greater
        } else {
            order != Ordering::Less
        };
        if before {
            best = Some(positions[middle]);
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    best
}

/// The closest cell on one side of `wanted` when none is equal, by a scan:
/// the largest below (`below`) or the smallest above; the first of equals
/// in scan order.
fn nearest_position<'a>(
    len: usize,
    at: &dyn Fn(usize) -> &'a Value,
    wanted: &Value,
    below: bool,
    reverse: bool,
) -> Option<usize> {
    let wanted_kind = kind(wanted);
    if matches!(wanted_kind, Kind::Error | Kind::Empty) {
        return None;
    }
    let order: Vec<usize> = if reverse {
        (0..len).rev().collect()
    } else {
        (0..len).collect()
    };
    let mut best: Option<usize> = None;
    for i in order {
        let cell = at(i);
        if kind(cell) != wanted_kind {
            continue;
        }
        let side = compare(cell, wanted);
        let fits = if below {
            side == Ordering::Less
        } else {
            side == Ordering::Greater
        };
        if !fits {
            continue;
        }
        let better = best.is_none_or(|b| {
            let against = compare(cell, at(b));
            if below {
                against == Ordering::Greater
            } else {
                against == Ordering::Less
            }
        });
        if better {
            best = Some(i);
        }
    }
    best
}

// VLOOKUP and HLOOKUP -----------------------------------------------------

fn table_lookup(eval: &mut Eval<'_, '_>, args: &[Option<Expr>], by_row: bool) -> Res<Operand> {
    let lookup = eval.scalar_expr(args[0].as_ref())?;
    let table = operand(eval, args.get(1))?;
    let table = grid(eval, table)?;
    let index = eval.scalar_expr(args[2].as_ref())?;
    let approximate = match args.get(3) {
        None => Ok(true),
        Some(arg) => {
            let value = eval.scalar_expr(arg.as_ref())?;
            truthy(&value, eval.conv())
        }
    };
    let table = match table {
        Ok(table) => table,
        Err(error) => return error_of(error),
    };
    // An error looked up is that error: no cell is found equal to it.
    if let Value::Error(error) = lookup {
        return error_of(error);
    }
    let approximate = match approximate {
        Ok(approximate) => approximate,
        Err(error) => return error_of(error),
    };
    let system = eval.conv();
    let result = lifted(&[lookup, index], |values| {
        let position = match number_of_at(&values[1], system) {
            Ok(number) => number.trunc(),
            Err(error) => return Value::Error(error),
        };
        let across = if by_row { table.rows } else { table.columns };
        if position < 1.0 {
            return Value::Error(ErrorValue::Value);
        }
        if position > across as f64 {
            return Value::Error(ErrorValue::Ref);
        }
        let position = position as usize - 1;
        let key = |i: usize| {
            if by_row {
                table.get(0, i)
            } else {
                table.get(i, 0)
            }
        };
        let used = if by_row {
            table.used_columns
        } else {
            table.used_rows
        };
        let wanted = searched(values[0].clone());
        let found = if approximate {
            binary_position(used, &key, &wanted, true)
        } else {
            exact_position(used, &key, &wanted, true, false)
        };
        match found {
            Some(at) => (if by_row {
                table.get(position, at)
            } else {
                table.get(at, position)
            })
            .clone(),
            None => Value::Error(ErrorValue::Na),
        }
    });
    value_of(match result {
        Value::Array(_) => zero_empty(result),
        scalar => scalar,
    })
}

// MATCH -----------------------------------------------------------------------

fn match_function(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let lookup = eval.scalar_expr(args[0].as_ref())?;
    let array = operand(eval, args.get(1))?;
    let array = grid(eval, array)?;
    let kind = match whole(eval, args.get(2), 1)? {
        Ok(kind) => kind,
        Err(error) => return error_of(error),
    };
    let array = match array {
        Ok(array) => array,
        Err(error) => return error_of(error),
    };
    if array.rows > 1 && array.columns > 1 {
        return error_of(ErrorValue::Na);
    }
    if let Value::Error(error) = lookup {
        return error_of(error);
    }
    let len = array.used_rows.max(array.used_columns);
    let vertical = array.columns == 1;
    let at = |i: usize| {
        if vertical {
            array.get(i, 0)
        } else {
            array.get(0, i)
        }
    };
    let result = lifted(&[lookup], |values| {
        let wanted = searched(values[0].clone());
        let found = match kind.cmp(&0) {
            Ordering::Equal => exact_position(len, &at, &wanted, true, false),
            Ordering::Greater => binary_position(len, &at, &wanted, true),
            Ordering::Less => binary_position(len, &at, &wanted, false),
        };
        match found {
            Some(position) => Value::Number(position as f64 + 1.0),
            None => Value::Error(ErrorValue::Na),
        }
    });
    value_of(result)
}

// XLOOKUP ---------------------------------------------------------------------

fn xlookup(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let lookup = eval.scalar_expr(args[0].as_ref())?;
    let keys = operand(eval, args.get(1))?;
    let keys = grid(eval, keys)?;
    let returns = operand(eval, args.get(2))?;
    let returns = grid(eval, returns)?;
    let match_mode = whole(eval, args.get(4), 0)?;
    let search_mode = whole(eval, args.get(5), 1)?;
    let (keys, returns) = match (keys, returns) {
        (Ok(keys), Ok(returns)) => (keys, returns),
        (Err(error), _) | (_, Err(error)) => return error_of(error),
    };
    let (match_mode, search_mode) = match (match_mode, search_mode) {
        (Ok(a), Ok(b)) if (-1..=2).contains(&a) && matches!(b, -2 | -1 | 1 | 2) => (a, b),
        (Err(error), _) | (_, Err(error)) => return error_of(error),
        _ => return error_of(ErrorValue::Value),
    };
    if keys.rows > 1 && keys.columns > 1 {
        return error_of(ErrorValue::Value);
    }
    let vertical = keys.columns == 1;
    let len = if vertical { keys.rows } else { keys.columns };
    if (vertical && returns.rows != len) || (!vertical && returns.columns != len) {
        return error_of(ErrorValue::Value);
    }
    let used = if vertical {
        keys.used_rows
    } else {
        keys.used_columns
    };
    let at = |i: usize| {
        if vertical {
            keys.get(i, 0)
        } else {
            keys.get(0, i)
        }
    };
    let find = |wanted: &Value| -> Option<usize> {
        let reverse = search_mode == -1;
        if search_mode.abs() == 2 {
            let ascending = search_mode == 2;
            let near = binary_position(used, &at, wanted, ascending);
            match (near, match_mode) {
                (Some(p), _) if is_match(at(p), wanted, match_mode == 2) => Some(p),
                (near, -1) if ascending => near,
                // Descending search of a column that starts below the key:
                // Excel's "next smaller" is that first value.
                (None, -1) if (0..used).any(|i| kind(at(i)) == kind(wanted)) => {
                    (0..used).find(|i| kind(at(*i)) == kind(wanted))
                }
                (near, 1) if !ascending => near,
                (_, 1) | (_, -1) => nearest_position(used, &at, wanted, match_mode == -1, false),
                _ => exact_position(used, &at, wanted, match_mode == 2, false),
            }
        } else {
            exact_position(used, &at, wanted, match_mode == 2, reverse).or_else(|| match match_mode
            {
                -1 => nearest_position(used, &at, wanted, true, reverse),
                1 => nearest_position(used, &at, wanted, false, reverse),
                _ => None,
            })
        }
    };
    // What was found: a row (or column) of the return array.
    let (rows, columns) = if vertical {
        (1, returns.columns)
    } else {
        (returns.rows, 1)
    };
    let found = |at: usize| {
        let mut data = Vec::with_capacity(rows * columns);
        for row in 0..rows {
            for column in 0..columns {
                data.push(if vertical {
                    returns.get(at, column).clone()
                } else {
                    returns.get(row, at).clone()
                });
            }
        }
        super::shaped(rows, columns, data)
    };
    let missing = |eval: &mut Eval<'_, '_>| match args.get(3).and_then(Option::as_ref) {
        Some(fallback) => eval.eval(fallback),
        None => error_of(ErrorValue::Na),
    };
    if let Value::Error(error) = lookup {
        return error_of(error);
    }
    let Value::Array(lookups) = lookup else {
        return match find(&searched(lookup)) {
            Some(at) if returns.origin.is_some() && rows * columns == 1 => {
                // The cells themselves, as Excel gives them.
                let (sheet, range) = returns.origin.expect("an origin");
                let area = if vertical {
                    Area {
                        first_row: range.first_row + at as u32,
                        last_row: range.first_row + at as u32,
                        ..range
                    }
                } else {
                    Area {
                        first_column: range.first_column + at as u32,
                        last_column: range.first_column + at as u32,
                        ..range
                    }
                };
                Ok(Operand::Ref(vec![(sheet, area)]))
            }
            Some(at) => value_of(found(at)),
            None => missing(eval),
        };
    };
    // An array of values to look up: one result each, `if_not_found` read
    // once, when one is not found.
    let results: Vec<Option<Value>> = lookups
        .data
        .iter()
        .map(|wanted| find(&searched(wanted.clone())).map(found))
        .collect();
    let fallback = if results.iter().any(Option::is_none) {
        let operand = missing(eval)?;
        Some(eval.array_value(operand)?)
    } else {
        None
    };
    let data = results
        .into_iter()
        .map(|result| result.map(zero_empty))
        .enumerate()
        .map(|(n, result)| {
            match result.or_else(|| {
                fallback.as_ref().map(|value| match value {
                    Value::Array(array) => {
                        array.broadcast(n / lookups.columns, n % lookups.columns)
                    }
                    single => single.clone(),
                })
            }) {
                Some(Value::Array(_)) | None => Value::Error(ErrorValue::Value),
                Some(value) => value,
            }
        })
        .collect();
    value_of(Value::array(lookups.rows, lookups.columns, data))
}

// INDEX -------------------------------------------------------------------

fn index(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let source = operand(eval, args.first())?;
    let row = eval.scalar_expr(args.get(1).and_then(Option::as_ref))?;
    let column_given = args.get(2).is_some_and(Option::is_some);
    let column = eval.scalar_expr(args.get(2).and_then(Option::as_ref))?;
    let area = whole(eval, args.get(3), 1)?;
    let system = eval.conv();
    if matches!(row, Value::Array(_)) || matches!(column, Value::Array(_)) {
        let source = eval.array_value(source)?;
        let Ok(1) = area else {
            return error_of(ErrorValue::Ref);
        };
        let table = match &source {
            Value::Error(error) => return error_of(*error),
            Value::Array(array) => Grid::of_array(array),
            single => Grid::of_array(&ArrayValue {
                rows: 1,
                columns: 1,
                data: vec![single.clone()],
            }),
        };
        let result = lifted(&[row, column], |values| {
            match positions(
                &values[0],
                &values[1],
                column_given,
                table.rows,
                table.columns,
                system,
            ) {
                Ok((rows, columns)) => zero_empty(slice(&table, rows, columns)),
                Err(error) => Value::Error(error),
            }
        });
        return value_of(result);
    }
    let area = match area {
        Ok(area) => area,
        Err(error) => return error_of(error),
    };
    match source {
        Operand::Value(Value::Error(error)) => error_of(error),
        Operand::Ref(areas) => {
            if area < 1 || area as usize > areas.len() {
                return error_of(ErrorValue::Ref);
            }
            let (sheet, range) = areas[area as usize - 1];
            // A whole row of a table in a plain cell: Excel gives #REF!, not
            // the row (`INDEX(A1:B6,2)`).
            if args.len() < 3 && !eval.array_mode() && range.rows() > 1 && range.columns() > 1 {
                return error_of(ErrorValue::Ref);
            }
            match positions(
                &row,
                &column,
                column_given,
                range.rows() as usize,
                range.columns() as usize,
                system,
            ) {
                Ok(((first_row, last_row), (first_column, last_column))) => {
                    Ok(Operand::Ref(vec![(
                        sheet,
                        Area {
                            first_row: range.first_row + first_row as u32,
                            last_row: range.first_row + last_row as u32,
                            first_column: range.first_column + first_column as u32,
                            last_column: range.first_column + last_column as u32,
                        },
                    )]))
                }
                Err(error) => error_of(error),
            }
        }
        Operand::Value(value) => {
            if area != 1 {
                return error_of(ErrorValue::Ref);
            }
            let table = match &value {
                Value::Array(array) => Grid::of_array(array),
                single => Grid::of_array(&ArrayValue {
                    rows: 1,
                    columns: 1,
                    data: vec![single.clone()],
                }),
            };
            match positions(
                &row,
                &column,
                column_given,
                table.rows,
                table.columns,
                system,
            ) {
                Ok((rows, columns)) => value_of(zero_empty(slice(&table, rows, columns))),
                Err(error) => error_of(error),
            }
        }
    }
}

type Span = (usize, usize);

/// The rows and columns (0-based, inclusive) `INDEX` picks of a table: a
/// number of 0 or left out is all of that dimension; a table of one row
/// takes its only number as the column.
fn positions(
    row: &Value,
    column: &Value,
    column_given: bool,
    rows: usize,
    columns: usize,
    system: crate::eval::Conv,
) -> Result<(Span, Span), ErrorValue> {
    let number = |value: &Value| number_of_at(value, system).map(f64::trunc);
    let (mut row, mut column) = (number(row)?, number(column)?);
    if rows == 1 && columns > 1 && !column_given {
        (row, column) = (1.0, row);
    }
    if row < 0.0 || column < 0.0 {
        return Err(ErrorValue::Value);
    }
    if row > rows as f64 || column > columns as f64 {
        return Err(ErrorValue::Ref);
    }
    let span = |at: f64, all: usize| {
        if at == 0.0 {
            (0, all - 1)
        } else {
            (at as usize - 1, at as usize - 1)
        }
    };
    Ok((span(row, rows), span(column, columns)))
}

fn slice(table: &Grid, rows: Span, columns: Span) -> Value {
    let (height, width) = (rows.1 - rows.0 + 1, columns.1 - columns.0 + 1);
    let mut data = Vec::with_capacity(height * width);
    for row in rows.0..=rows.1 {
        for column in columns.0..=columns.1 {
            data.push(table.get(row, column).clone());
        }
    }
    super::shaped(height, width, data)
}

// CHOOSE ------------------------------------------------------------------

fn choose(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let chosen = eval.scalar_expr(args[0].as_ref())?;
    let system = eval.conv();
    let count = args.len() - 1;
    let pick = |value: &Value| match number_of_at(value, system) {
        Ok(number) if number.trunc() >= 1.0 && number.trunc() <= count as f64 => {
            Ok(number.trunc() as usize)
        }
        Ok(_) => Err(ErrorValue::Value),
        Err(error) => Err(error),
    };
    let Value::Array(indexes) = &chosen else {
        return match pick(&chosen) {
            Ok(at) => match &args[at] {
                Some(expr) => eval.eval(expr),
                None => value_of(Value::Number(0.0)),
            },
            Err(error) => error_of(error),
        };
    };
    let mut options: Vec<Option<Arc<ArrayValue>>> = vec![None; count + 1];
    let mut data = Vec::with_capacity(indexes.data.len());
    for (n, index) in indexes.data.iter().enumerate() {
        let (row, column) = (n / indexes.columns, n % indexes.columns);
        data.push(match pick(index) {
            Ok(at) => {
                if options[at].is_none() {
                    let value = eval.array_expr(args[at].as_ref())?;
                    options[at] = Some(match value {
                        Value::Array(array) => array,
                        single => Arc::new(ArrayValue {
                            rows: 1,
                            columns: 1,
                            data: vec![single],
                        }),
                    });
                }
                options[at]
                    .as_ref()
                    .map_or(Value::Empty, |a| a.broadcast(row, column))
            }
            Err(error) => Value::Error(error),
        });
    }
    value_of(zero_empty(Value::array(
        indexes.rows,
        indexes.columns,
        data,
    )))
}

// ROW and COLUMN --------------------------------------------------------------

fn row_column(eval: &mut Eval<'_, '_>, args: &[Option<Expr>], column: bool) -> Res<Operand> {
    let Some(Some(expr)) = args.first() else {
        let home = eval.home;
        return value_of(Value::Number(
            f64::from(if column { home.column } else { home.row }) + 1.0,
        ));
    };
    match eval.eval(expr)? {
        Operand::Ref(areas) => {
            let (_, area) = areas[0];
            let (first, count) = if column {
                (area.first_column, area.columns())
            } else {
                (area.first_row, area.rows())
            };
            if count == 1 || !eval.array_mode() {
                return value_of(Value::Number(f64::from(first) + 1.0));
            }
            if count as usize > MAX_ARRAY {
                return Err(Abort(SkipReason::TooLarge));
            }
            let data = (0..count)
                .map(|n| Value::Number(f64::from(first + n) + 1.0))
                .collect();
            value_of(if column {
                Value::array(1, count as usize, data)
            } else {
                Value::array(count as usize, 1, data)
            })
        }
        Operand::Value(Value::Error(error)) => error_of(error),
        Operand::Value(_) => error_of(ErrorValue::Value),
    }
}

// OFFSET and INDIRECT ---------------------------------------------------------

fn offset(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let base = operand(eval, args.first())?;
    let mut numbers = [0i64; 4];
    let mut failed = None;
    for (n, arg) in args.iter().enumerate().skip(1) {
        let Some(expr) = arg else { continue };
        let value = eval.scalar_expr(Some(expr))?;
        let system = eval.conv();
        match number_of_at(&value, system) {
            Ok(number) => numbers[n - 1] = number.trunc() as i64,
            Err(error) => {
                failed.get_or_insert(error);
            }
        }
    }
    let (sheet, area) = match base {
        Operand::Ref(areas) if areas.len() == 1 => areas[0],
        Operand::Value(Value::Error(error)) => return error_of(error),
        _ => return error_of(ErrorValue::Value),
    };
    if let Some(error) = failed {
        return error_of(error);
    }
    let height = if args.get(3).is_some_and(Option::is_some) {
        numbers[2]
    } else {
        i64::from(area.rows())
    };
    let width = if args.get(4).is_some_and(Option::is_some) {
        numbers[3]
    } else {
        i64::from(area.columns())
    };
    if height == 0 || width == 0 {
        return error_of(ErrorValue::Ref);
    }
    // A negative height or width extends up or left from the corner.
    let corner_row = i64::from(area.first_row) + numbers[0];
    let corner_column = i64::from(area.first_column) + numbers[1];
    let (first_row, last_row) = if height > 0 {
        (corner_row, corner_row + height - 1)
    } else {
        (corner_row + height + 1, corner_row)
    };
    let (first_column, last_column) = if width > 0 {
        (corner_column, corner_column + width - 1)
    } else {
        (corner_column + width + 1, corner_column)
    };
    if first_row < 0
        || first_column < 0
        || last_row >= i64::from(MAX_ROWS)
        || last_column >= i64::from(MAX_COLUMNS)
    {
        return error_of(ErrorValue::Ref);
    }
    Ok(Operand::Ref(vec![(
        sheet,
        Area {
            first_row: first_row as u32,
            last_row: last_row as u32,
            first_column: first_column as u32,
            last_column: last_column as u32,
        },
    )]))
}

fn indirect(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    let text = eval.scalar_expr(args[0].as_ref())?;
    let a1 = match args.get(1) {
        None => Ok(true),
        Some(arg) => {
            let value = eval.scalar_expr(arg.as_ref())?;
            truthy(&value, eval.conv())
        }
    };
    let text = match text {
        Value::Text(text) => text,
        Value::Error(error) => return error_of(error),
        Value::Array(_) => return error_of(ErrorValue::Value),
        other => match crate::eval::text_of(&other) {
            Ok(text) => text,
            Err(error) => return error_of(error),
        },
    };
    match a1 {
        Err(error) => error_of(error),
        Ok(false) => Err(Abort(SkipReason::Unsupported(
            "INDIRECT in R1C1 style".to_owned(),
        ))),
        Ok(true) => eval.text_reference(&text),
    }
}
