//! Cells and comments, as frozen snapshots read by address.

use pyo3::prelude::*;

use oxoffice_xlsx::{Cell, Comment, Value};

use crate::rich_text::PyRichRun;
use crate::style::PyStyle;

/// What turns cell values into Python objects: `float`, `str`, `bool`,
/// `CellError` or `None`. The `CellError` class is looked up once.
pub struct Values<'py> {
    cell_error: Bound<'py, PyAny>,
}

impl<'py> Values<'py> {
    pub fn new(py: Python<'py>) -> PyResult<Self> {
        Ok(Values {
            cell_error: py.import("oxoffice.xlsx")?.getattr("CellError")?,
        })
    }

    pub fn convert(&self, value: &Value) -> PyResult<Bound<'py, PyAny>> {
        let py = self.cell_error.py();
        Ok(match value {
            Value::Empty => py.None().into_bound(py),
            Value::Number(number) => number.into_pyobject(py)?.into_any(),
            Value::Text(text) => text.into_pyobject(py)?.into_any(),
            Value::Boolean(boolean) => boolean.into_pyobject(py)?.to_owned().into_any(),
            Value::Error(error) => self.cell_error.call1((error.code(),))?,
        })
    }
}

/// A cell, read by its address: a snapshot an edit does not change, its attributes read only.
#[pyclass(
    name = "Cell",
    module = "oxoffice.xlsx",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyCell {
    inner: Cell,
}

impl From<Cell> for PyCell {
    fn from(inner: Cell) -> Self {
        PyCell { inner }
    }
}

#[pymethods]
impl PyCell {
    /// The A1 reference, `B3`.
    #[getter(r#ref)]
    fn reference(&self) -> String {
        self.inner.address.to_string()
    }

    /// The hyperlink over the cell, or ``None``.
    #[getter]
    fn hyperlink(&self) -> Option<crate::hyperlink::PyHyperlink> {
        self.inner
            .hyperlink
            .as_deref()
            .map(crate::hyperlink::PyHyperlink::from)
    }

    /// The 0-based row.
    #[getter]
    fn row(&self) -> u32 {
        self.inner.row()
    }

    /// The 0-based column.
    #[getter]
    fn column(&self) -> u32 {
        self.inner.column()
    }

    /// ``float``, ``str``, ``bool``, ``CellError`` or ``None``; for a formula, the value its producer cached.
    #[getter]
    fn value<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        Values::new(py)?.convert(&self.inner.value)
    }

    /// The formula as Excel displays it after its ``=`` (``XLOOKUP(...)``, a shared member's moved form).
    #[getter]
    fn formula(&self) -> Option<String> {
        self.inner.formula.clone()
    }

    /// The formula as the file stores it (``_xlfn.XLOOKUP(...)``).
    #[getter]
    fn stored_formula(&self) -> Option<String> {
        self.inner.stored_formula.clone()
    }

    /// The kind of the cell's formula, or of the array formula or data table whose range holds the cell;
    /// ``None`` for a plain formula or none.
    #[getter]
    fn formula_kind(&self) -> Option<&'static str> {
        self.inner.formula_kind.map(|kind| kind.as_str())
    }

    /// The range of the array formula or data table the cell is in.
    #[getter]
    fn array_range(&self) -> Option<String> {
        self.inner.array_range.map(|range| range.to_string())
    }

    /// Whether the cached value of the formula, or of the array formula whose range holds the cell, may be out
    /// of date.
    ///
    /// A formula computed by an edit in automatic mode is not stale, in a new workbook as in an opened one; a formula
    /// not computed yet, one the evaluator cannot compute, a volatile one and any in manual mode after an edit are.
    #[getter]
    fn stale(&self) -> bool {
        self.inner.stale
    }

    /// The number format code, a built-in id resolved.
    #[getter]
    fn number_format(&self) -> String {
        self.inner.number_format.clone()
    }

    /// The value as Excel displays it in a column wide enough for it, en-US.
    #[getter]
    fn text(&self) -> String {
        self.inner.text.clone()
    }

    /// The resolved style.
    #[getter]
    fn style(&self) -> PyStyle {
        PyStyle::from(self.inner.style.as_ref())
    }

    /// The number as a date and time when its format shows a date, a time or both (not a duration).
    #[getter]
    fn datetime<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyAny>>> {
        let Some(at) = self.inner.datetime else {
            return Ok(None);
        };
        py.import("datetime")?
            .getattr("datetime")?
            .call1((
                at.year,
                at.month,
                at.day,
                at.hour,
                at.minute,
                at.second,
                at.millisecond * 1000,
            ))
            .map(Some)
    }

    /// The number as a duration when its format shows one (``[h]:mm``, ``[mm]:ss``); ``None`` when negative.
    #[getter]
    fn duration<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyAny>>> {
        let Some(duration) = self.inner.duration else {
            return Ok(None);
        };
        let kwargs = pyo3::types::PyDict::new(py);
        kwargs.set_item("milliseconds", duration.as_millis() as u64)?;
        py.import("datetime")?
            .getattr("timedelta")?
            .call((), Some(&kwargs))
            .map(Some)
    }

    /// The runs of a rich text cell (a shared string or an inline string with runs), each with the font parts it
    /// names; ``[]`` for any other cell. ``value`` holds their text joined.
    #[getter]
    fn runs(&self) -> Vec<PyRichRun> {
        self.inner.runs.iter().map(PyRichRun::from).collect()
    }

    fn __repr__(&self) -> String {
        match &self.inner.formula {
            Some(formula) => format!(
                "<Cell {} ={formula} {:?}>",
                self.inner.address, self.inner.text
            ),
            None => format!("<Cell {} {:?}>", self.inner.address, self.inner.text),
        }
    }
}

/// A reply in a comment thread.
#[pyclass(
    name = "Reply",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyReply {
    /// Whoever wrote it, ``None`` when the file names nobody.
    author: Option<String>,
    /// When it was written, ISO 8601 as stored, ``None`` when unset.
    date: Option<String>,
    /// The text of the reply.
    text: String,
}

/// A note or a comment thread on a cell.
#[pyclass(
    name = "Comment",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyComment {
    /// The cell, ``"C3"``.
    #[pyo3(name = "ref")]
    reference: String,
    /// ``"note"`` for a note, ``"thread"`` for a threaded comment.
    kind: &'static str,
    /// Whoever wrote it, ``None`` when the file names nobody.
    author: Option<String>,
    /// When it was written, ISO 8601 as stored: threads only.
    date: Option<String>,
    /// The text of the note, or of the first comment of the thread.
    text: String,
    /// Whether the thread is marked resolved; always ``False`` for a note.
    resolved: bool,
    /// The replies of a thread, by date.
    replies: Vec<PyReply>,
}

#[pymethods]
impl PyComment {
    fn __repr__(&self) -> String {
        format!("<Comment {} {} {:?}>", self.reference, self.kind, self.text)
    }
}

impl From<&Comment> for PyComment {
    fn from(comment: &Comment) -> Self {
        PyComment {
            reference: comment.address.to_string(),
            kind: comment.kind.as_str(),
            author: comment.author.clone(),
            date: comment.date.clone(),
            text: comment.text.clone(),
            resolved: comment.resolved,
            replies: comment
                .replies
                .iter()
                .map(|reply| PyReply {
                    author: reply.author.clone(),
                    date: reply.date.clone(),
                    text: reply.text.clone(),
                })
                .collect(),
        }
    }
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyCell>()?;
    module.add_class::<PyReply>()?;
    module.add_class::<PyComment>()?;
    Ok(())
}
