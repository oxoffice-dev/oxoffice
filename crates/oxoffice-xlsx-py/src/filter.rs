//! The autofilter of a sheet or a table for Python (piece 10a of #724):
//! snapshots read by call, and the criteria, which are the plain classes
//! `Values`, `Compare`, `Blanks`, `NonBlanks` and `Other` of
//! `oxoffice.xlsx` (read here by what they hold).

use oxoffice_xlsx::{
    AutoFilter, Col, Comparison, Criterion, FilterOperator, FilterOutcome, Join, Value,
};
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyBool;

/// The body rows after a filter call.
#[pyclass(
    name = "FilterOutcome",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyFilterOutcome {
    /// The body rows left visible after the filter.
    shown: u32,
    /// The body rows the filter hides.
    hidden: u32,
}

#[pymethods]
impl PyFilterOutcome {
    fn __repr__(&self) -> String {
        format!(
            "<FilterOutcome shown={} hidden={}>",
            self.shown, self.hidden
        )
    }
}

impl From<FilterOutcome> for PyFilterOutcome {
    fn from(outcome: FilterOutcome) -> Self {
        PyFilterOutcome {
            shown: outcome.shown,
            hidden: outcome.hidden,
        }
    }
}

/// A column that has a criterion: `column` counts from 0, `letter` is its
/// name in the sheet, `header` the text of its header cell.
#[pyclass(
    name = "ColumnFilter",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    skip_from_py_object
)]
pub struct PyColumnFilter {
    /// From 0, in the sheet.
    column: u32,
    /// The column's name in the sheet (``"C"``).
    letter: String,
    /// The displayed text of its header cell.
    header: Option<String>,
    /// The criterion the column filters by: a ``Values``, ``Compare``, ``Blanks``, ``NonBlanks`` or ``Other``.
    criterion: Py<PyAny>,
}

#[pymethods]
impl PyColumnFilter {
    fn __repr__(&self, py: Python<'_>) -> String {
        format!(
            "<ColumnFilter {} {}>",
            self.letter,
            self.criterion
                .bind(py)
                .repr()
                .map_or_else(|_| String::new(), |text| text.to_string())
        )
    }
}

/// An autofilter: its `range` (the first row is the header), the criteria
/// of its `columns` and its last `sort`.
#[pyclass(
    name = "AutoFilter",
    module = "oxoffice.xlsx",
    frozen,
    skip_from_py_object
)]
pub struct PyAutoFilter {
    /// The cells of the filter, ``"A1:F40"``; its first row is the header.
    #[pyo3(get)]
    range: String,
    columns: Vec<Py<PyColumnFilter>>,
    /// The last sort of its rows (``sortState``), when the filter remembers one.
    #[pyo3(get)]
    sort: Option<crate::sort::PySortState>,
}

#[pymethods]
impl PyAutoFilter {
    /// The columns that have a criterion, as ``ColumnFilter``, in the order of the file.
    #[getter]
    fn columns(&self, py: Python<'_>) -> Vec<Py<PyColumnFilter>> {
        self.columns
            .iter()
            .map(|column| column.clone_ref(py))
            .collect()
    }

    fn __repr__(&self) -> String {
        format!("<AutoFilter {} {} columns>", self.range, self.columns.len())
    }
}

pub fn letters(column: u32) -> String {
    oxoffice_xlsx::CellRef::new(0, column)
        .to_string()
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .to_owned()
}

fn python_value(py: Python<'_>, value: &Value) -> PyResult<Py<PyAny>> {
    Ok(match value {
        Value::Number(number) => number.into_pyobject(py)?.into_any().unbind(),
        Value::Text(text) => text.into_pyobject(py)?.into_any().unbind(),
        Value::Boolean(boolean) => boolean.into_pyobject(py)?.to_owned().into_any().unbind(),
        _ => py.None(),
    })
}

const OPERATORS: [(&str, FilterOperator); 12] = [
    ("=", FilterOperator::Equal),
    ("==", FilterOperator::Equal),
    ("!=", FilterOperator::NotEqual),
    ("<>", FilterOperator::NotEqual),
    ("<", FilterOperator::Less),
    ("<=", FilterOperator::LessEqual),
    (">", FilterOperator::Greater),
    (">=", FilterOperator::GreaterEqual),
    ("begins", FilterOperator::BeginsWith),
    ("ends", FilterOperator::EndsWith),
    ("contains", FilterOperator::Contains),
    ("not contains", FilterOperator::NotContains),
];

/// The operator as the classes spell it: `"="`, `">="`, `"begins"`...
fn operator_name(operator: FilterOperator) -> &'static str {
    match operator {
        FilterOperator::Equal => "=",
        FilterOperator::NotEqual => "!=",
        FilterOperator::Less => "<",
        FilterOperator::LessEqual => "<=",
        FilterOperator::Greater => ">",
        FilterOperator::GreaterEqual => ">=",
        FilterOperator::BeginsWith => "begins",
        FilterOperator::EndsWith => "ends",
        FilterOperator::Contains => "contains",
        FilterOperator::NotContains => "not contains",
    }
}

/// The criterion as the Python class that stands for it.
fn python_criterion(py: Python<'_>, criterion: &Criterion) -> PyResult<Py<PyAny>> {
    let module = py.import("oxoffice.xlsx")?;
    let class = |name: &str| module.getattr(name);
    Ok(match criterion {
        Criterion::Values { values, blanks } => {
            let values = values
                .iter()
                .map(|value| python_value(py, value))
                .collect::<PyResult<Vec<_>>>()?;
            class("Values")?.call1((values, *blanks))?.unbind()
        }
        Criterion::Custom { first, second } => {
            let operand = python_value(py, &first.operand)?;
            let mut compare = class("Compare")?.call1((operator_name(first.operator), operand))?;
            if let Some((join, second)) = second {
                let method = if *join == Join::And { "and_" } else { "or_" };
                let operand = python_value(py, &second.operand)?;
                compare =
                    compare.call_method1(method, (operator_name(second.operator), operand))?;
            }
            compare.unbind()
        }
        Criterion::Blanks => class("Blanks")?.call0()?.unbind(),
        Criterion::NonBlanks => class("NonBlanks")?.call0()?.unbind(),
        Criterion::Other { kind } => class("Other")?.call1((kind,))?.unbind(),
    })
}

pub fn snapshot(py: Python<'_>, filter: &AutoFilter) -> PyResult<PyAutoFilter> {
    let columns = filter
        .columns
        .iter()
        .map(|column| {
            Py::new(
                py,
                PyColumnFilter {
                    column: column.column,
                    letter: letters(column.column),
                    header: column.header.clone(),
                    criterion: python_criterion(py, &column.criterion)?,
                },
            )
        })
        .collect::<PyResult<Vec<_>>>()?;
    Ok(PyAutoFilter {
        range: filter.range.to_string(),
        columns,
        sort: filter.sort.as_ref().map(Into::into),
    })
}

fn value_of(value: &Bound<'_, PyAny>) -> PyResult<Value> {
    if value.is_instance_of::<PyBool>() {
        return Ok(Value::Boolean(value.extract()?));
    }
    if let Ok(text) = value.extract::<String>() {
        return Ok(Value::Text(text));
    }
    value
        .extract::<f64>()
        .map(Value::Number)
        .map_err(|_| PyTypeError::new_err("a filter value is a number, a str or a bool".to_owned()))
}

fn comparison(operator: &Bound<'_, PyAny>, operand: &Bound<'_, PyAny>) -> PyResult<Comparison> {
    let name: String = operator.extract()?;
    let operator = OPERATORS
        .iter()
        .find(|(spelling, _)| *spelling == name)
        .map(|(_, operator)| *operator)
        .ok_or_else(|| {
            PyValueError::new_err(format!(
                "{name:?} is not a comparison: =, !=, <, <=, >, >=, begins, ends, contains or not contains"
            ))
        })?;
    Ok(Comparison {
        operator,
        operand: value_of(operand)?,
    })
}

/// The criterion a `Values`, `Compare`, `Blanks`, `NonBlanks` or `Other`
/// object stands for.
pub fn criterion_of(object: &Bound<'_, PyAny>) -> PyResult<Criterion> {
    let class = object.get_type().name()?.to_string();
    match class.as_str() {
        "Values" => Ok(Criterion::Values {
            values: object
                .getattr("values")?
                .try_iter()?
                .map(|item| value_of(&item?))
                .collect::<PyResult<_>>()?,
            blanks: object.getattr("blanks")?.extract()?,
        }),
        "Compare" => {
            let first = comparison(&object.getattr("operator")?, &object.getattr("operand")?)?;
            let join = object.getattr("join")?;
            let second = if join.is_none() {
                None
            } else {
                let join = if join.extract::<String>()? == "and" {
                    Join::And
                } else {
                    Join::Or
                };
                Some((
                    join,
                    comparison(
                        &object.getattr("second_operator")?,
                        &object.getattr("second_operand")?,
                    )?,
                ))
            };
            Ok(Criterion::Custom { first, second })
        }
        "Blanks" => Ok(Criterion::Blanks),
        "NonBlanks" => Ok(Criterion::NonBlanks),
        "Other" => Ok(Criterion::Other {
            kind: object.getattr("kind")?.extract()?,
        }),
        other => Err(PyTypeError::new_err(format!(
            "a criterion is a Values, Compare, Blanks or NonBlanks, not {other}"
        ))),
    }
}

/// A column given as `"C"` or `("header", "Amount")`.
pub enum Column {
    Letter(String),
    Header(String),
}

impl Column {
    pub fn of(value: &Bound<'_, PyAny>) -> PyResult<Column> {
        if let Ok(letter) = value.extract::<String>() {
            return Ok(Column::Letter(letter));
        }
        match value.extract::<(String, String)>() {
            Ok((kind, text)) if kind == "header" => Ok(Column::Header(text)),
            _ => Err(PyTypeError::new_err(
                "a column is a letter such as \"C\", or (\"header\", \"Amount\")".to_owned(),
            )),
        }
    }

    pub fn col(&self) -> Col<'_> {
        match self {
            Column::Letter(letter) => Col::Letter(letter),
            Column::Header(text) => Col::Header(text),
        }
    }
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyFilterOutcome>()?;
    module.add_class::<PyColumnFilter>()?;
    module.add_class::<PyAutoFilter>()?;
    Ok(())
}
