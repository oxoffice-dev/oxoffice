//! Column widths, row heights and the sheet's defaults, as frozen snapshots.

use pyo3::prelude::*;

use oxoffice_xlsx::{ColumnDimension, HiddenRow, RowDimension, SheetFormat};

/// The sheet's defaults for what it does not name.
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
    /// In characters, read as ``ColumnDimension.width`` is (a Mac default of 8.83203125 reads 8.14).
    default_column_width: f64,
    /// ``defaultColWidth`` as the file writes it, in 256ths of a digit; ``None`` when the sheet writes none.
    /// Compare or copy this one between sheets: ``default_column_width`` is read through the digit of the Normal
    /// font, so the same file gives another number.
    stored_default_column_width: Option<f64>,
    /// In points.
    default_row_height: f64,
    /// Whether ``default_row_height`` was set by hand (``customHeight``).
    custom_height: bool,
    /// Rows the sheet does not write are hidden.
    zero_height: bool,
    /// The deepest outline level of the columns, 0 for none.
    outline_level_column: u32,
    /// The deepest outline level of the rows, 0 for none.
    outline_level_row: u32,
    /// A row group's summary row is below it.
    summary_below: bool,
    /// A column group's summary column is right of it.
    summary_right: bool,
}

/// A run of columns that share a ``col``; ``first`` and ``last`` are 0-based, both included.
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
    /// The first column of the run, 0-based.
    first: u32,
    /// The last column of the run, 0-based, included.
    last: u32,
    /// In characters, under the rule of 5 pixels of padding on the digit of the Normal font at 96 dpi (7 pixels
    /// for Calibri 11 / Arial 10, 9 for Arial 12): exact for files written by ``set_column_width`` or by Windows
    /// Excel, approximate (about 0.2) for one Excel for Mac wrote on its own digit. ``None`` when the run writes
    /// none and the columns take the sheet's default.
    width: Option<f64>,
    /// The file's own value, with the padding, in 256ths of a digit: exact.
    stored_width: Option<f64>,
    /// Whether the width was set by hand (``customWidth``) rather than fitted by Excel.
    custom_width: bool,
    /// Whether the width was fitted to the content (``bestFit``).
    best_fit: bool,
    /// Whether the columns are hidden.
    hidden: bool,
    /// The outline (group) level, 0 for none, up to 7.
    outline_level: u32,
    /// Whether the group these columns close is collapsed.
    collapsed: bool,
    /// The style record of the cells the sheet does not write, 0 for none.
    style: u32,
}

/// A row, 0-based.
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
    /// The first row, 0-based (the binding's convention: A1-style labels go in, 0-based indexes come out, so
    /// ``row_dimension("3").row == 2``).
    row: u32,
    /// The last row asked for, 0-based; equal to ``row`` for a listed row.
    last: u32,
    /// In points; ``None`` when the row writes none and takes the sheet's default.
    height: Option<f64>,
    /// Whether the height was set by hand (``customHeight``) rather than fitted to the content.
    custom_height: bool,
    /// Whether the row is hidden, by hand or by a filter.
    hidden: bool,
    /// ``"manual"`` or ``"filter"`` for a hidden row, else ``None``.
    hidden_by: Option<&'static str>,
    /// The outline (group) level, 0 for none, up to 7.
    outline_level: u32,
    /// Whether the group this row closes is collapsed.
    collapsed: bool,
    /// The style record of the cells the row does not write, when the row has its own.
    style: Option<u32>,
}

/// A hidden row, 0-based, and who hid it.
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
    /// The hidden row, 0-based.
    row: u32,
    /// ``"manual"`` or ``"filter"``.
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
