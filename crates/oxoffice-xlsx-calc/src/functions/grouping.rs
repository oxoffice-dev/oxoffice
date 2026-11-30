//! `GROUPBY` and `PIVOTBY`: rows grouped on the key columns, a function
//! applied to the values of each group. What the specification of the
//! workbook leaves out is skipped (the formula keeps its old value), never
//! guessed: subtotals, generated headers, several functions, several value
//! columns in `PIVOTBY`.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::Arc;

use oxoffice_xlsx_formula::{ErrorValue, Expr};

use super::dynamic::key_of;
use super::lambda::{array_arg, element};
use super::{error_of, shaped, value_of, zero_empty};
use crate::SkipReason;
use crate::eval::{Abort, Callable, Eval, Operand, Res, number_of_at};
use crate::registry::{ArgKind, Body, FunctionDef, Lazy, Registry};
use crate::value::{ArrayValue, Value, sort_order};

pub(super) fn register(registry: &mut Registry) {
    let lazy: [(&'static str, usize, usize, Lazy); 2] =
        [("GROUPBY", 3, 8, groupby), ("PIVOTBY", 4, 11, pivotby)];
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
}

/// Why a call has no result: an error value, or an argument the evaluator
/// does not support (the formula is skipped).
enum Stop {
    Error(ErrorValue),
    Skip(&'static str),
}

impl From<ErrorValue> for Stop {
    fn from(error: ErrorValue) -> Stop {
        Stop::Error(error)
    }
}

type Outcome<T> = Result<T, Stop>;

/// Columns to sort by, each with whether it is descending.
type SortOrder = Vec<(usize, bool)>;

fn conclude(result: Res<Outcome<Value>>) -> Res<Operand> {
    match result? {
        Ok(value) => value_of(zero_empty(value)),
        Err(Stop::Error(error)) => error_of(error),
        Err(Stop::Skip(what)) => Err(Abort(SkipReason::Unsupported(what.to_owned()))),
    }
}

// Arguments ------------------------------------------------------------------

/// Where the arguments of one of the two functions are.
struct Positions {
    headers: usize,
    filter: usize,
}

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

/// A field argument: an array of at least one cell.
fn field(
    eval: &mut Eval<'_, '_>,
    args: &[Option<Expr>],
    at: usize,
) -> Res<Outcome<Arc<ArrayValue>>> {
    Ok(array_arg(eval, args.get(at).and_then(Option::as_ref))?.map_err(Stop::Error))
}

/// A number argument, truncated: `None` when it is left out or empty.
fn setting(eval: &mut Eval<'_, '_>, args: &[Option<Expr>], at: usize) -> Res<Outcome<Option<f64>>> {
    let Some(Some(expr)) = args.get(at) else {
        return Ok(Ok(None));
    };
    let value = eval.scalar_expr(Some(expr))?;
    if matches!(value, Value::Empty) {
        return Ok(Ok(None));
    }
    Ok(number_of_at(&value, eval.conv())
        .map(|number| Some(number.trunc()))
        .map_err(Stop::Error))
}

/// A sort argument: column numbers, negative for descending.
fn sorting(
    eval: &mut Eval<'_, '_>,
    args: &[Option<Expr>],
    at: usize,
    columns: usize,
) -> Res<Outcome<Option<SortOrder>>> {
    if !matches!(args.get(at), Some(Some(_))) {
        return Ok(Ok(None));
    }
    let array = match field(eval, args, at)? {
        Ok(array) => array,
        Err(stop) => return Ok(Err(stop)),
    };
    let mut order = Vec::new();
    for value in &array.data {
        let number = match number_of_at(value, eval.conv()) {
            Ok(number) => number.trunc(),
            Err(error) => return Ok(Err(Stop::Error(error))),
        };
        if number == 0.0 || number.abs() > columns as f64 {
            return Ok(Err(Stop::Error(ErrorValue::Value)));
        }
        order.push((number.abs() as usize - 1, number < 0.0));
    }
    Ok(Ok(Some(order)))
}

/// The function of the call: a `LAMBDA` or a function's name.
fn function_of(
    eval: &mut Eval<'_, '_>,
    args: &[Option<Expr>],
    at: usize,
) -> Res<Outcome<Callable>> {
    let expr = args.get(at).and_then(Option::as_ref);
    Ok(match eval.callable(expr)? {
        Callable::Error(error) => match expr {
            Some(Expr::Name(_)) | None => Err(Stop::Error(error)),
            Some(_) => Err(Stop::Skip("a function that is not a LAMBDA or a name")),
        },
        callable if !callable.accepts(1) => Err(Stop::Error(ErrorValue::Value)),
        callable => Ok(callable),
    })
}

/// Whether the first row is headers when the call does not say: text over
/// every value column, and no text under it (*chosen*).
fn detect_headers(values: &ArrayValue) -> bool {
    let text_at = |row: usize, column: usize| matches!(values.get(row, column), Value::Text(_));
    (0..values.columns).all(|c| text_at(0, c))
        && (values.rows < 2 || (0..values.columns).all(|c| !text_at(1, c)))
}

/// The rows the call works on, the headers and the groups.
struct Table {
    /// The header of each key column and each value column, when shown.
    headers: Option<(Vec<Value>, Vec<Value>)>,
    groups: Vec<Group>,
    /// The rows kept, as indexes in the arrays.
    kept: Vec<usize>,
    values: Arc<ArrayValue>,
}

struct Group {
    keys: Vec<Value>,
    rows: Vec<usize>,
}

/// Reads the rows: headers, filter, groups in the order they appear.
fn table(
    eval: &mut Eval<'_, '_>,
    args: &[Option<Expr>],
    keys: Arc<ArrayValue>,
    values: Arc<ArrayValue>,
    positions: &Positions,
    headers_shown_only: bool,
) -> Res<Outcome<Table>> {
    if keys.rows != values.rows {
        return Ok(Err(Stop::Error(ErrorValue::Value)));
    }
    let mode = match setting(eval, args, positions.headers)? {
        Ok(mode) => mode,
        Err(stop) => return Ok(Err(stop)),
    };
    let (present, shown) = match mode {
        None => {
            let present = detect_headers(&values);
            (present, present)
        }
        Some(0.0) => (false, false),
        Some(1.0) => (true, false),
        Some(3.0) => (true, true),
        Some(2.0) => return Ok(Err(Stop::Skip("generated field headers"))),
        Some(_) => return Ok(Err(Stop::Error(ErrorValue::Value))),
    };
    if headers_shown_only && shown {
        return Ok(Err(Stop::Skip("PIVOTBY with its field headers shown")));
    }
    let first = usize::from(present);
    let filter = match args.get(positions.filter) {
        Some(Some(_)) => {
            let array = match field(eval, args, positions.filter)? {
                Ok(array) => array,
                Err(stop) => return Ok(Err(stop)),
            };
            if array.data.len() != keys.rows || (array.rows != 1 && array.columns != 1) {
                return Ok(Err(Stop::Error(ErrorValue::Value)));
            }
            let mut keep = Vec::with_capacity(array.data.len());
            for value in &array.data {
                keep.push(match value {
                    Value::Bool(keep) => *keep,
                    Value::Number(number) => *number != 0.0,
                    Value::Error(error) => return Ok(Err(Stop::Error(*error))),
                    _ => return Ok(Err(Stop::Error(ErrorValue::Value))),
                });
            }
            Some(keep)
        }
        _ => None,
    };
    let kept: Vec<usize> = (first..keys.rows)
        .filter(|row| filter.as_ref().is_none_or(|keep| keep[*row]))
        .collect();
    if kept.is_empty() {
        return Ok(Err(Stop::Error(ErrorValue::Calc)));
    }
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut groups: Vec<Group> = Vec::new();
    for &row in &kept {
        let line: Vec<Value> = (0..keys.columns)
            .map(|c| keys.get(row, c).clone())
            .collect();
        let id = line.iter().map(key_of).collect::<Vec<_>>().join("\u{1}");
        let at = *seen.entry(id).or_insert_with(|| {
            groups.push(Group {
                keys: line,
                rows: Vec::new(),
            });
            groups.len() - 1
        });
        groups[at].rows.push(row);
    }
    let headers = (present && shown).then(|| {
        (
            (0..keys.columns).map(|c| keys.get(0, c).clone()).collect(),
            (0..values.columns)
                .map(|c| values.get(0, c).clone())
                .collect(),
        )
    });
    Ok(Ok(Table {
        headers,
        groups,
        kept,
        values,
    }))
}

/// The function on the values of one column over some rows.
fn aggregate(
    eval: &mut Eval<'_, '_>,
    function: &Callable,
    values: &ArrayValue,
    column: usize,
    rows: &[usize],
) -> Res<Outcome<Value>> {
    let items: Vec<Value> = rows
        .iter()
        .map(|&row| values.get(row, column).clone())
        .collect();
    let argument = Value::array(items.len(), 1, items);
    let result = eval.apply(function, vec![Some(Operand::Value(argument))])?;
    Ok(element(eval, result)?.map_err(Stop::Error))
}

/// The order of `count` items by columns, each a function of the item.
fn ordered(
    count: usize,
    order: &[(usize, bool)],
    value: impl Fn(usize, usize) -> Value,
) -> Vec<usize> {
    let mut items: Vec<usize> = (0..count).collect();
    items.sort_by(|&a, &b| {
        order
            .iter()
            .map(|&(column, descending)| {
                sort_order(&value(a, column), &value(b, column), descending, false)
            })
            .find(|order| order.is_ne())
            .unwrap_or(Ordering::Equal)
    });
    items
}

/// A total's depth: 0 none, 1 at the end, -1 at the start; deeper levels
/// are subtotals.
fn depth(setting: Option<f64>) -> Outcome<i64> {
    match setting {
        None => Ok(1),
        Some(depth) if (-1.0..=1.0).contains(&depth) => Ok(depth as i64),
        Some(_) => Err(Stop::Skip("subtotals")),
    }
}

// GROUPBY --------------------------------------------------------------------

fn groupby(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    conclude(run_groupby(eval, args))
}

fn run_groupby(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Outcome<Value>> {
    let function = match function_of(eval, args, 2)? {
        Ok(function) => function,
        Err(stop) => return Ok(Err(stop)),
    };
    let keys = match field(eval, args, 0)? {
        Ok(array) => array,
        Err(stop) => return Ok(Err(stop)),
    };
    let values = match field(eval, args, 1)? {
        Ok(array) => array,
        Err(stop) => return Ok(Err(stop)),
    };
    let total = match setting(eval, args, 4)? {
        Ok(total) => total,
        Err(stop) => return Ok(Err(stop)),
    };
    let total = match depth(total) {
        Ok(total) => total,
        Err(stop) => return Ok(Err(stop)),
    };
    match setting(eval, args, 7)? {
        Ok(None | Some(0.0)) => {}
        Ok(Some(_)) => return Ok(Err(Stop::Skip("fields related as a table"))),
        Err(stop) => return Ok(Err(stop)),
    }
    let (k, v) = (keys.columns, values.columns);
    let order = match sorting(eval, args, 5, k + v)? {
        Ok(order) => order,
        Err(stop) => return Ok(Err(stop)),
    };
    let positions = Positions {
        headers: 3,
        filter: 6,
    };
    let table = match table(eval, args, keys, values, &positions, false)? {
        Ok(table) => table,
        Err(stop) => return Ok(Err(stop)),
    };
    let mut results: Vec<Vec<Value>> = Vec::with_capacity(table.groups.len());
    for group in &table.groups {
        let mut line = Vec::with_capacity(v);
        for column in 0..v {
            match aggregate(eval, &function, &table.values, column, &group.rows)? {
                Ok(value) => line.push(value),
                Err(stop) => return Ok(Err(stop)),
            }
        }
        results.push(line);
    }
    let mut totals = Vec::with_capacity(v);
    for column in (0..v).filter(|_| total != 0) {
        match aggregate(eval, &function, &table.values, column, &table.kept)? {
            Ok(value) => totals.push(value),
            Err(stop) => return Ok(Err(stop)),
        }
    }
    let order = order.unwrap_or_else(|| (0..k).map(|c| (c, false)).collect());
    let lines = ordered(table.groups.len(), &order, |group, column| {
        if column < k {
            table.groups[group].keys[column].clone()
        } else {
            results[group][column - k].clone()
        }
    });
    let mut rows: Vec<Vec<Value>> = Vec::new();
    if let Some((key_headers, value_headers)) = &table.headers {
        rows.push(key_headers.iter().chain(value_headers).cloned().collect());
    }
    let total_row = || -> Vec<Value> {
        let mut row = vec![text("Total")];
        row.extend((1..k).map(|_| text("")));
        row.extend(totals.iter().cloned());
        row
    };
    if total == -1 {
        rows.push(total_row());
    }
    for group in lines {
        let mut row = table.groups[group].keys.clone();
        row.extend(results[group].iter().cloned());
        rows.push(row);
    }
    if total == 1 {
        rows.push(total_row());
    }
    let count = rows.len();
    Ok(Ok(shaped(
        count,
        k + v,
        rows.into_iter().flatten().collect(),
    )))
}

// PIVOTBY --------------------------------------------------------------------

fn pivotby(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Operand> {
    conclude(run_pivotby(eval, args))
}

fn run_pivotby(eval: &mut Eval<'_, '_>, args: &[Option<Expr>]) -> Res<Outcome<Value>> {
    if matches!(args.get(10), Some(Some(_))) {
        return Ok(Err(Stop::Skip("PIVOTBY relative to")));
    }
    let function = match function_of(eval, args, 3)? {
        Ok(function) => function,
        Err(stop) => return Ok(Err(stop)),
    };
    let keys = match field(eval, args, 0)? {
        Ok(array) => array,
        Err(stop) => return Ok(Err(stop)),
    };
    let across = match field(eval, args, 1)? {
        Ok(array) => array,
        Err(stop) => return Ok(Err(stop)),
    };
    let values = match field(eval, args, 2)? {
        Ok(array) => array,
        Err(stop) => return Ok(Err(stop)),
    };
    if across.columns != 1 {
        return Ok(Err(Stop::Skip("PIVOTBY on several column fields")));
    }
    if values.columns != 1 {
        return Ok(Err(Stop::Skip("PIVOTBY of several value columns")));
    }
    if across.rows != keys.rows {
        return Ok(Err(Stop::Error(ErrorValue::Value)));
    }
    let mut depths = [1, 1];
    for (slot, at) in [(0, 5), (1, 7)] {
        let setting = match setting(eval, args, at)? {
            Ok(setting) => setting,
            Err(stop) => return Ok(Err(stop)),
        };
        depths[slot] = match depth(setting) {
            Ok(depth) => depth,
            Err(stop) => return Ok(Err(stop)),
        };
    }
    let k = keys.columns;
    let row_order = match sorting(eval, args, 6, k + 1)? {
        Ok(order) => order,
        Err(stop) => return Ok(Err(stop)),
    };
    let column_order = match sorting(eval, args, 8, 2)? {
        Ok(order) => order,
        Err(stop) => return Ok(Err(stop)),
    };
    let positions = Positions {
        headers: 4,
        filter: 9,
    };
    let table = match table(eval, args, keys, values, &positions, true)? {
        Ok(table) => table,
        Err(stop) => return Ok(Err(stop)),
    };

    // The column groups, in the order they appear.
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut columns: Vec<Group> = Vec::new();
    for &row in &table.kept {
        let value = across.get(row, 0).clone();
        let at = *seen.entry(key_of(&value)).or_insert_with(|| {
            columns.push(Group {
                keys: vec![value],
                rows: Vec::new(),
            });
            columns.len() - 1
        });
        columns[at].rows.push(row);
    }

    // Each cell: the rows of its group and its column group.
    let (r, c) = (table.groups.len(), columns.len());
    let mut cells: Vec<Vec<Option<Value>>> = Vec::with_capacity(r);
    for group in &table.groups {
        let mut line = Vec::with_capacity(c);
        for column in &columns {
            let rows: Vec<usize> = group
                .rows
                .iter()
                .copied()
                .filter(|row| column.rows.contains(row))
                .collect();
            line.push(if rows.is_empty() {
                None
            } else {
                match aggregate(eval, &function, &table.values, 0, &rows)? {
                    Ok(value) => Some(value),
                    Err(stop) => return Ok(Err(stop)),
                }
            });
        }
        cells.push(line);
    }
    let mut row_totals = Vec::with_capacity(r);
    for group in &table.groups {
        match aggregate(eval, &function, &table.values, 0, &group.rows)? {
            Ok(value) => row_totals.push(value),
            Err(stop) => return Ok(Err(stop)),
        }
    }
    let mut column_totals = Vec::with_capacity(c);
    for column in &columns {
        match aggregate(eval, &function, &table.values, 0, &column.rows)? {
            Ok(value) => column_totals.push(value),
            Err(stop) => return Ok(Err(stop)),
        }
    }
    let grand = match aggregate(eval, &function, &table.values, 0, &table.kept)? {
        Ok(value) => value,
        Err(stop) => return Ok(Err(stop)),
    };

    let row_order = row_order.unwrap_or_else(|| (0..k).map(|n| (n, false)).collect());
    let column_order = column_order.unwrap_or_else(|| vec![(0, false)]);
    let row_lines = ordered(r, &row_order, |group, column| {
        if column < k {
            table.groups[group].keys[column].clone()
        } else {
            row_totals[group].clone()
        }
    });
    let column_lines = ordered(c, &column_order, |column, by| {
        if by == 0 {
            columns[column].keys[0].clone()
        } else {
            column_totals[column].clone()
        }
    });

    let blank = || text("");
    let [total_rows, total_columns] = depths;
    // One line of the pivot: its labels, its cells and its total.
    let line = |labels: Vec<Value>, cells: Vec<Value>, total: Value| -> Vec<Value> {
        let mut line = labels;
        if total_columns == -1 {
            line.push(total.clone());
        }
        line.extend(cells);
        if total_columns == 1 {
            line.push(total);
        }
        line
    };
    let mut rows: Vec<Vec<Value>> = Vec::new();
    rows.push(line(
        (0..k).map(|_| blank()).collect(),
        column_lines
            .iter()
            .map(|&n| columns[n].keys[0].clone())
            .collect(),
        text("Total"),
    ));
    let total_line = || {
        let mut labels = vec![text("Total")];
        labels.extend((1..k).map(|_| blank()));
        line(
            labels,
            column_lines
                .iter()
                .map(|&n| column_totals[n].clone())
                .collect(),
            grand.clone(),
        )
    };
    if total_rows == -1 {
        rows.push(total_line());
    }
    for &group in &row_lines {
        rows.push(line(
            table.groups[group].keys.clone(),
            column_lines
                .iter()
                .map(|&n| cells[group][n].clone().unwrap_or_else(blank))
                .collect(),
            row_totals[group].clone(),
        ));
    }
    if total_rows == 1 {
        rows.push(total_line());
    }
    let width = k + c + usize::from(total_columns != 0);
    let count = rows.len();
    Ok(Ok(shaped(
        count,
        width,
        rows.into_iter().flatten().collect(),
    )))
}
