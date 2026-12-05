//! Sorting for Python (piece 10b of #724): `Worksheet.sort`, its outcome,
//! and the `sortState` an `AutoFilter` remembers.

use oxoffice_xlsx::{ColumnKey, SortKey, SortOutcome, SortState};
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;

/// What a sort did: the rows that changed place, and the rows sorted.
#[pyclass(
    name = "SortOutcome",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PySortOutcome {
    /// The rows that changed place.
    moved: u32,
    /// The rows sorted (the body of the block).
    rows: u32,
}

#[pymethods]
impl PySortOutcome {
    fn __repr__(&self) -> String {
        format!("<SortOutcome moved={} rows={}>", self.moved, self.rows)
    }
}

impl From<SortOutcome> for PySortOutcome {
    fn from(outcome: SortOutcome) -> Self {
        PySortOutcome {
            moved: outcome.moved,
            rows: outcome.rows,
        }
    }
}

/// A key of a sort a filter remembers: its column (from 0), its letter and
/// its direction.
#[pyclass(
    name = "SortCondition",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PySortCondition {
    /// From 0, in the sheet.
    column: u32,
    /// The column's name in the sheet (``"C"``).
    letter: String,
    /// Whether the key sorts from the highest to the lowest.
    descending: bool,
}

#[pymethods]
impl PySortCondition {
    fn __repr__(&self) -> String {
        format!(
            "<SortCondition {}{}>",
            self.letter,
            if self.descending { " desc" } else { "" }
        )
    }
}

/// The last sort of a filter: the rows sorted (`range`, header excluded),
/// its `conditions`, the main key first, and whether case counted.
#[pyclass(
    name = "SortState",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PySortState {
    /// The rows sorted, header excluded.
    range: String,
    /// The keys, the main one first.
    conditions: Vec<PySortCondition>,
    /// Whether upper and lower case counted as different in the sort.
    case_sensitive: bool,
}

#[pymethods]
impl PySortState {
    fn __repr__(&self) -> String {
        format!("<SortState {} {} keys>", self.range, self.conditions.len())
    }
}

impl From<&SortState> for PySortState {
    fn from(state: &SortState) -> Self {
        PySortState {
            range: state.range.to_string(),
            conditions: state
                .conditions
                .iter()
                .map(|condition| PySortCondition {
                    column: condition.column,
                    letter: crate::filter::letters(condition.column),
                    descending: condition.descending,
                })
                .collect(),
            case_sensitive: state.case_sensitive,
        }
    }
}

fn descending(word: &str) -> PyResult<bool> {
    match word {
        "asc" => Ok(false),
        "desc" => Ok(true),
        other => Err(PyValueError::new_err(format!(
            "a direction is \"asc\" or \"desc\", not {other:?}"
        ))),
    }
}

/// A key given as `"C"`, `("C", "desc")`, `("header", "Amount")` or
/// `("header", "Amount", "desc")`.
pub fn key_of(value: &Bound<'_, PyAny>) -> PyResult<SortKey> {
    let wrong = || {
        PyTypeError::new_err(
            "a sort key is \"C\", (\"C\", \"desc\"), (\"header\", \"Amount\") or (\"header\", \"Amount\", \"desc\")"
                .to_owned(),
        )
    };
    if let Ok(letter) = value.extract::<String>() {
        return Ok(SortKey {
            column: ColumnKey::Letter(letter),
            descending: false,
        });
    }
    if let Ok((kind, text, direction)) = value.extract::<(String, String, String)>() {
        if kind != "header" {
            return Err(wrong());
        }
        return Ok(SortKey {
            column: ColumnKey::Header(text),
            descending: descending(&direction)?,
        });
    }
    match value.extract::<(String, String)>() {
        Ok((kind, text)) if kind == "header" => Ok(SortKey {
            column: ColumnKey::Header(text),
            descending: false,
        }),
        Ok((letter, direction)) => Ok(SortKey {
            column: ColumnKey::Letter(letter),
            descending: descending(&direction)?,
        }),
        Err(_) => Err(wrong()),
    }
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PySortOutcome>()?;
    module.add_class::<PySortCondition>()?;
    module.add_class::<PySortState>()?;
    Ok(())
}
