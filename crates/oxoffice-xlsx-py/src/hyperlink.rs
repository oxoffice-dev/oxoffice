//! The hyperlink of a cell or a sheet for Python.

use oxoffice_xlsx::Hyperlink;
use pyo3::prelude::*;

/// A hyperlink: the cells it covers, where it leads, what it shows.
#[pyclass(
    name = "Hyperlink",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyHyperlink {
    /// The cells it covers, ``"B2"`` or ``"B2:C2"``.
    range: String,
    /// The address outside the workbook, as the file stores it.
    target: Option<String>,
    /// The place it leads to, ``"Sheet2!A1"``, without a leading ``#``.
    location: Option<String>,
    /// The tooltip, ``None`` when unset.
    tooltip: Option<String>,
    /// The text the link displays, ``None`` when unset.
    display: Option<String>,
}

#[pymethods]
impl PyHyperlink {
    fn __repr__(&self) -> String {
        match (&self.target, &self.location) {
            (Some(target), Some(location)) => {
                format!("<Hyperlink {} {target:?} {location:?}>", self.range)
            }
            (Some(place), None) | (None, Some(place)) => {
                format!("<Hyperlink {} {place:?}>", self.range)
            }
            (None, None) => format!("<Hyperlink {}>", self.range),
        }
    }
}

impl From<&Hyperlink> for PyHyperlink {
    fn from(link: &Hyperlink) -> Self {
        PyHyperlink {
            range: link.range.clone(),
            target: link.target.clone(),
            location: link.location.clone(),
            tooltip: link.tooltip.clone(),
            display: link.display.clone(),
        }
    }
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyHyperlink>()?;
    Ok(())
}
