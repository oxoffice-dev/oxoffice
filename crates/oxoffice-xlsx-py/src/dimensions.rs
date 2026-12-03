//! Column widths, row heights and the sheet's defaults, as frozen snapshots.

use pyo3::prelude::*;

use oxoffice_xlsx::{ColumnDimension, HiddenRow, RowDimension, SheetFormat};

/// What a sheet says about the columns and rows it does not name.
#[pyclass(
    name = "SheetFormat",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PySheetFormat {
    default_column_width: f64,
    stored_default_column_width: Option<f64>,
    default_row_height: f64,
    custom_height: bool,
    zero_height: bool,
    outline_level_column: u32,
    outline_level_row: u32,
    summary_below: bool,
    summary_right: bool,
}

/// A run of columns that share a `col`, 0-based, both ends included.
#[pyclass(
    name = "ColumnDimension",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyColumnDimension {
    first: u32,
    last: u32,
    width: Option<f64>,
    stored_width: Option<f64>,
    custom_width: bool,
    best_fit: bool,
    hidden: bool,
    outline_level: u32,
    collapsed: bool,
    style: u32,
}

/// A row the sheet writes with a height, a state, a level or a style of its own, 0-based.
#[pyclass(
    name = "RowDimension",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyRowDimension {
    row: u32,
    last: u32,
    height: Option<f64>,
    custom_height: bool,
    hidden: bool,
    hidden_by: Option<&'static str>,
    outline_level: u32,
    collapsed: bool,
    style: Option<u32>,
}

/// A hidden row, 0-based, and who hid it: `"manual"` or `"filter"`.
#[pyclass(
    name = "HiddenRow",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyHiddenRow {
    row: u32,
    by: &'static str,
}

#[pymethods]
impl PyColumnDimension {
    fn __repr__(&self) -> String {
        format!(
            "<ColumnDimension {}..{} width {:?}>",
            self.first, self.last, self.width
        )
    }
}

#[pymethods]
impl PyRowDimension {
    fn __repr__(&self) -> String {
        format!("<RowDimension {} height {:?}>", self.row, self.height)
    }
}

#[pymethods]
impl PyHiddenRow {
    fn __repr__(&self) -> String {
        format!("<HiddenRow {} by {}>", self.row, self.by)
    }
}

impl From<&SheetFormat> for PySheetFormat {
    fn from(format: &SheetFormat) -> Self {
        PySheetFormat {
            default_column_width: format.default_column_width,
            stored_default_column_width: format.stored_default_column_width,
            default_row_height: format.default_row_height,
            custom_height: format.custom_height,
            zero_height: format.zero_height,
            outline_level_column: format.outline_level_column,
            outline_level_row: format.outline_level_row,
            summary_below: format.summary_below,
            summary_right: format.summary_right,
        }
    }
}

impl From<&ColumnDimension> for PyColumnDimension {
    fn from(column: &ColumnDimension) -> Self {
        PyColumnDimension {
            first: column.first,
            last: column.last,
            width: column.width,
            stored_width: column.stored_width,
            custom_width: column.custom_width,
            best_fit: column.best_fit,
            hidden: column.hidden,
            outline_level: column.outline_level,
            collapsed: column.collapsed,
            style: column.style,
        }
    }
}

impl From<&RowDimension> for PyRowDimension {
    fn from(row: &RowDimension) -> Self {
        PyRowDimension {
            row: row.row,
            last: row.last,
            height: row.height,
            custom_height: row.custom_height,
            hidden: row.hidden,
            hidden_by: row.hidden_by.map(|by| by.as_str()),
            outline_level: row.outline_level,
            collapsed: row.collapsed,
            style: row.style,
        }
    }
}

impl From<&HiddenRow> for PyHiddenRow {
    fn from(hidden: &HiddenRow) -> Self {
        PyHiddenRow {
            row: hidden.row,
            by: hidden.by.as_str(),
        }
    }
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PySheetFormat>()?;
    module.add_class::<PyColumnDimension>()?;
    module.add_class::<PyRowDimension>()?;
    module.add_class::<PyHiddenRow>()?;
    Ok(())
}
