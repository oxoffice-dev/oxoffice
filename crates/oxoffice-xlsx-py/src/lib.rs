//! Python bindings for the oxoffice-xlsx facade, published as
//! `oxoffice.xlsx`.

mod cell;
mod dimensions;
mod filter;
mod hyperlink;
mod layout;
mod objects;
mod page_setup;
mod properties;
mod render;
mod rich_text;
mod sort;
mod style;
mod write;

use std::path::PathBuf;

use pyo3::exceptions::{PyIndexError, PyKeyError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyList, PyString, PyTuple};

use oxoffice_xlsx::{
    Clear, ConditionalFormatOptions, CopyRowsOptions, CsvImport, CsvOptions, Error,
    HeaderFooterPatch, MAX_BULK_CELLS, Orientation, PageSetupPatch, SaveOptions, StylePart,
    StylePatch, Target,
};

use crate::cell::{PyCell, PyComment, Values};
use crate::dimensions::{PyColumnDimension, PyHiddenRow, PyRowDimension, PySheetFormat};
use crate::layout::PyPanes;
use crate::page_setup::PyPageSetup;
use crate::write::Inputs;

const MODULE: &str = "oxoffice.xlsx";

/// The exception an error of the facade raises: a `ValueError` for an
/// argument that is not valid (a reference that names no cell or range
/// among them), else the public exception of `oxoffice.xlsx`: `XmlError`
/// (also a `ValueError`) for a part that is no well-formed SpreadsheetML or a
/// character XML cannot carry, `PackageError` for a file that does not open
/// or cannot be written, `XlsxError` for the rest (a refused edit or read).
fn xlsx_to_pyerr(py: Python<'_>, error: Error) -> PyErr {
    let message = error.to_string();
    let class = if message.contains(oxoffice_core::xml::NON_XML_CHARACTER_REFUSAL) {
        "XmlError"
    } else {
        match error {
            Error::InvalidArgument(_) => return PyValueError::new_err(message),
            Error::MalformedPart { .. } => "XmlError",
            Error::InvalidReference { .. }
            | Error::NotACell { .. }
            | Error::RangeTooLarge { .. } => return PyValueError::new_err(message),
            Error::MacroFreeExtension { .. }
            | Error::OtherFormatExtension { .. }
            | Error::Refused(_)
            | Error::NotAWorksheet { .. } => "XlsxError",
            _ => "PackageError",
        }
    };
    oxoffice_py_support::public_error(py, MODULE, class, message)
}

/// The calculation mode named `"automatic"` or `"manual"`.
fn calculation_mode(mode: &str) -> PyResult<oxoffice_xlsx::Calculation> {
    match mode {
        "automatic" => Ok(oxoffice_xlsx::Calculation::Automatic),
        "manual" => Ok(oxoffice_xlsx::Calculation::Manual),
        other => Err(PyValueError::new_err(format!(
            "calculation is \"automatic\" or \"manual\", not {other:?}"
        ))),
    }
}

/// What makes a `str` given to `import_csv` the name of a file rather than
/// CSV text, if anything: one line that names an existing file or folder,
/// or that ends in `.csv`, `.tsv` or `.txt` and holds no `,`, the only
/// delimiter the import reads (a file name, maybe of a file not there).
fn names_a_file(text: &str) -> Option<&'static str> {
    if text.contains(['\n', '\r']) {
        return None;
    }
    let path = std::path::Path::new(text);
    if path.is_file() {
        return Some("is the name of a file");
    }
    if path.is_dir() {
        return Some("is the name of a folder");
    }
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    (!text.contains(',') && matches!(extension.as_deref(), Some("csv" | "tsv" | "txt")))
        .then_some("reads as the name of a file, which is not there")
}

/// A cell with its sheet as a formula writes it: `Sheet1!B2`, `'Q1 data'!B2`.
fn place(sheet: &str, cell: &oxoffice_xlsx::CellRef) -> String {
    if sheet.chars().all(|c| c.is_alphanumeric() || c == '_') {
        format!("{sheet}!{cell}")
    } else {
        format!("'{}'!{cell}", sheet.replace('\'', "''"))
    }
}

/// Raises `message` as an `oxoffice.xlsx.XlsxWarning` (a `UserWarning`), at
/// the line of the caller's own code.
fn warn(py: Python<'_>, message: &str) -> PyResult<()> {
    let class = py.import("oxoffice.xlsx")?.getattr("XlsxWarning")?;
    let message = std::ffi::CString::new(message.replace('\0', " ")).unwrap_or_default();
    PyErr::warn(py, &class, &message, 1)
}

/// Warns of what the edits since the last call did that the caller may not
/// have meant (the notes of the facade).
fn warn_of_notes(py: Python<'_>, notes: Vec<oxoffice_xlsx::EditNote>) -> PyResult<()> {
    for note in notes {
        let message = match note {
            oxoffice_xlsx::EditNote::TextReadsAsFormula { sheet, cell, text } => {
                let text_repr = PyString::new(py, &text).repr()?;
                format!(
                    "{} holds the str {text_repr}, stored as text: a str is never a formula. Write a formula with Formula({text_repr}) (or set_formula); to keep the text, filter oxoffice.xlsx.XlsxWarning",
                    place(&sheet, &cell)
                )
            }
            oxoffice_xlsx::EditNote::SpillWithoutRange { sheet, cell } => format!(
                "{} spills (spill=True), but its text gives no range and it is not calculated: it is stored on its cell alone, so Google Sheets shows one value. Give the range the result fills: spill=\"{cell}:{}\"",
                place(&sheet, &cell),
                oxoffice_xlsx::CellRef::new(cell.row + 3, cell.column)
            ),
        };
        warn(py, &message)?;
    }
    Ok(())
}

/// Warns of the formulas that keep their old cached value, which a caller
/// who reads a figure now would take for the current one.
fn warn_of_skipped(py: Python<'_>, skipped: &[oxoffice_xlsx::Skipped]) -> PyResult<()> {
    match oxoffice_xlsx::Skipped::summary(skipped, 5) {
        Some(summary) => warn(
            py,
            &format!(
                "{summary}; Excel recalculates them on open. Workbook.recalculate().skipped lists them all, with the reason"
            ),
        ),
        None => Ok(()),
    }
}

/// What a save warns of: the formulas that keep an old value, and the
/// threads to repair.
fn warn_at_save(py: Python<'_>, workbook: &oxoffice_xlsx::Workbook) -> PyResult<()> {
    warn_of_skipped(py, &workbook.skipped_formulas())?;
    warn_of_threads(py, workbook)
}

/// Warns of the comment threads that Excel or Google Sheets saved in their own
/// form only, which the other shows spoilt (``repair_threads`` fixes them).
fn warn_of_threads(py: Python<'_>, workbook: &oxoffice_xlsx::Workbook) -> PyResult<()> {
    match workbook.threads_needing_repair() {
        Ok(0) | Err(_) => Ok(()),
        Ok(count) => {
            let (noun, verb) = if count == 1 {
                ("thread is", "it")
            } else {
                ("threads are", "them")
            };
            warn(
                py,
                &format!(
                    "{count} comment {noun} in the form of only one of Excel and Google Sheets, so the other shows {verb} spoilt (a note full of ======, or without authors); Workbook.repair_threads() makes {verb} show in both"
                ),
            )
        }
    }
}

/// A number of the units of the argument: characters for a column width,
/// points for a row height. A `bool` or a `Length` of another package
/// (`oxoffice.docx.Pt(12)` is an EMU count, not a width) is refused.
fn number_argument(value: &Bound<'_, PyAny>, name: &str, unit: &str) -> PyResult<f64> {
    let is_length = value
        .get_type()
        .mro()
        .iter()
        .any(|class| {
            let named = class.getattr("__name__").and_then(|name| name.extract::<String>());
            let module = class.getattr("__module__").and_then(|name| name.extract::<String>());
            matches!((named, module), (Ok(name), Ok(module)) if name == "Length" && module.starts_with("oxoffice."))
        });
    if value.is_instance_of::<pyo3::types::PyBool>() || is_length {
        return Err(PyTypeError::new_err(format!(
            "{name} is a number of {unit}, not a Length or a bool"
        )));
    }
    value
        .extract::<f64>()
        .map_err(|_| PyTypeError::new_err(format!("{name} is a number of {unit}")))
}

/// The `datetime` an ISO 8601 date and time string stands for, as
/// `Comment.date` writes it (`2026-01-02T03:04:05.00`): a fraction of any
/// length, then none, `Z` or an offset (`+02:00`); without one, UTC.
fn datetime_from_text<'py>(py: Python<'py>, text: &str) -> PyResult<Bound<'py, PyAny>> {
    let bad = || {
        PyValueError::new_err(format!(
            "{text:?} is not a date and time like '2026-01-02T03:04:05' (a datetime is accepted too)"
        ))
    };
    let number = |part: &str, digits: usize| -> PyResult<u32> {
        if part.len() == digits && part.bytes().all(|byte| byte.is_ascii_digit()) {
            part.parse().map_err(|_| bad())
        } else {
            Err(bad())
        }
    };
    let (date, time) = text.split_once(['T', ' ']).ok_or_else(bad)?;
    let (clock, offset) = match time.strip_suffix('Z') {
        Some(clock) => (clock, Some((1, "00:00"))),
        None => match time.rfind(['+', '-']) {
            Some(at) => (
                &time[..at],
                Some((
                    if time[at..].starts_with('-') { -1 } else { 1 },
                    &time[at + 1..],
                )),
            ),
            None => (time, None),
        },
    };
    let mut date = date.split('-');
    let (year, month, day) = (
        number(date.next().ok_or_else(bad)?, 4)?,
        number(date.next().ok_or_else(bad)?, 2)?,
        number(date.next().ok_or_else(bad)?, 2)?,
    );
    let (clock, fraction) = clock.split_once('.').unwrap_or((clock, ""));
    let mut parts = clock.split(':');
    let hour = number(parts.next().ok_or_else(bad)?, 2)?;
    let minute = number(parts.next().ok_or_else(bad)?, 2)?;
    let second = parts.next().map_or(Ok(0), |part| number(part, 2))?;
    if date.next().is_some()
        || parts.next().is_some()
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(bad());
    }
    let micro: u32 = fraction
        .chars()
        .chain("000000".chars())
        .take(6)
        .collect::<String>()
        .parse()
        .map_err(|_| bad())?;
    let datetime = py.import("datetime")?;
    let zone = match offset {
        None => None,
        Some((sign, offset)) => {
            let (hours, minutes) = match offset.split_once(':') {
                Some(parts) => parts,
                None if offset.len() == 4 && offset.is_ascii() => offset.split_at(2),
                None => (offset, "00"),
            };
            let minutes = sign * (number(hours, 2)? * 60 + number(minutes, 2)?) as i64;
            let delta = datetime
                .getattr("timedelta")?
                .call((0, minutes * 60), None)?;
            Some(datetime.getattr("timezone")?.call1((delta,))?)
        }
    };
    datetime
        .getattr("datetime")?
        .call1((year, month, day, hour, minute, second, micro, zone))
        .map_err(|_| bad())
}

/// A `datetime` argument in UTC, or none: one with a time zone is converted,
/// one without is taken as UTC. An ISO 8601 string, as `Comment.date` gives,
/// stands for the `datetime` it reads as.
fn datetime_argument(
    value: Option<&Bound<'_, PyAny>>,
) -> PyResult<Option<oxoffice_xlsx::DateTime>> {
    let Some(value) = value.filter(|value| !value.is_none()) else {
        return Ok(None);
    };
    let parsed;
    let value = match value.extract::<&str>() {
        Ok(text) => {
            parsed = datetime_from_text(value.py(), text)?;
            &parsed
        }
        Err(_) => value,
    };
    let offset = value.getattr_opt("utcoffset")?;
    let aware = match offset {
        Some(offset) => !offset.call0()?.is_none(),
        None => false,
    };
    let value = if aware {
        let utc = (value.py().import("datetime")?)
            .getattr("timezone")?
            .getattr("utc")?;
        value.call_method1("astimezone", (utc,))?
    } else {
        value.clone()
    };
    let part = |name: &str| value.getattr(name)?.extract::<u32>();
    Ok(Some(oxoffice_xlsx::DateTime {
        year: value.getattr("year")?.extract()?,
        month: part("month")?,
        day: part("day")?,
        hour: part("hour").unwrap_or(0),
        minute: part("minute").unwrap_or(0),
        second: part("second").unwrap_or(0),
        millisecond: part("microsecond").unwrap_or(0) / 1000,
    }))
}

/// The parts a `reset` names: a list of their names, not one string.
fn style_parts(value: &Bound<'_, PyAny>) -> PyResult<Vec<StylePart>> {
    let names = StylePart::ALL.map(StylePart::as_str).join(", ");
    if value.is_instance_of::<pyo3::types::PyString>() {
        return Err(PyValueError::new_err(format!(
            "reset is a list of the parts to put back ({names}), not one string"
        )));
    }
    let list = value.extract::<Vec<String>>().map_err(|_| {
        PyTypeError::new_err(format!("reset is a list of the parts to put back: {names}"))
    })?;
    list.iter()
        .map(|name| {
            StylePart::parse(name).ok_or_else(|| {
                PyValueError::new_err(format!("reset names {name:?} but a part is one of {names}"))
            })
        })
        .collect()
}

/// The size of a note's box: a width and a height in points, or neither.
fn note_size(width: Option<f64>, height: Option<f64>) -> PyResult<Option<(f64, f64)>> {
    match (width, height) {
        (Some(width), Some(height)) => {
            oxoffice_xlsx::check_note_size(width, height)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            Ok(Some((width, height)))
        }
        (None, None) => Ok(None),
        _ => Err(PyValueError::new_err(
            "a note's box takes a width and a height, both in points",
        )),
    }
}

/// The A1 text of a cell given as text or as a 0-based `(row, column)`.
fn cell_argument(value: &Bound<'_, PyAny>) -> PyResult<String> {
    if let Ok(text) = value.extract::<String>() {
        return Ok(text);
    }
    let Ok((row, column)) = value.extract::<(i64, i64)>() else {
        return Err(PyTypeError::new_err(
            "a cell is a string such as \"B2\", or a (row, column) tuple counted from 0",
        ));
    };
    if !(0..MAX_ROWS).contains(&row) || !(0..MAX_COLUMNS).contains(&column) {
        return Err(PyIndexError::new_err(format!(
            "({row}, {column}) is outside the sheet: rows 0 to {}, columns 0 to {}",
            MAX_ROWS - 1,
            MAX_COLUMNS - 1
        )));
    }
    let mut letters = Vec::new();
    let mut rest = column + 1;
    while rest > 0 {
        letters.push(b'A' + ((rest - 1) % 26) as u8);
        rest = (rest - 1) / 26;
    }
    letters.reverse();
    Ok(format!(
        "{}{}",
        String::from_utf8(letters).expect("ASCII letters"),
        row + 1
    ))
}

/// The rows and columns of a sheet.
const MAX_ROWS: i64 = 1_048_576;
const MAX_COLUMNS: i64 = 16_384;

/// What a calculation did.
#[pyclass(
    name = "Recalculation",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    skip_from_py_object
)]
#[derive(Clone)]
pub struct PyRecalculation {
    /// The formulas calculated.
    computed: usize,
    /// The cells whose cached value changed, spilled cells included.
    changed: usize,
    /// The formulas that keep their old value: ``("Sheet1!B2", "INDIRECT is not computed yet")``.
    skipped: Vec<(String, String)>,
    /// The circular references found, each a list of cells such as ``"Sheet1!A1"``.
    cycles: Vec<Vec<String>>,
}

#[pymethods]
impl PyRecalculation {
    fn __repr__(&self) -> String {
        format!(
            "<Recalculation computed={} changed={} skipped={}>",
            self.computed,
            self.changed,
            self.skipped.len()
        )
    }
}

/// An Excel-compatible workbook (``.xlsx``, ``.xlsm``, ``.xltx``, ``.xltm``).
///
/// A file that is not one (a legacy ``.xls``, a binary ``.xlsb``, an
/// OpenDocument spreadsheet, a Word or PowerPoint file, a password-protected
/// workbook) raises ``PackageError`` with a plain message naming the way out.
#[pyclass(name = "Workbook", module = "oxoffice.xlsx")]
pub struct PyWorkbook {
    inner: oxoffice_xlsx::Workbook,
}

impl PyWorkbook {
    /// The scope of a name: a sheet's name, or the workbook.
    fn name_scope<'a>(&self, sheet: Option<&'a str>) -> PyResult<oxoffice_xlsx::NameScope<'a>> {
        match sheet {
            None => Ok(oxoffice_xlsx::NameScope::Workbook),
            Some(name) => {
                self.require_sheet(name)?;
                Ok(oxoffice_xlsx::NameScope::Sheet(name))
            }
        }
    }

    /// A sheet by name, or the `KeyError` of a sheet that is not there.
    fn require_sheet(&self, name: &str) -> PyResult<()> {
        self.inner
            .sheet(name)
            .map(|_| ())
            .ok_or_else(|| PyKeyError::new_err(format!("no sheet named {name:?}")))
    }
}

fn workbook(
    py: Python<'_>,
    opened: Result<oxoffice_xlsx::Workbook, Error>,
) -> PyResult<PyWorkbook> {
    opened
        .map(|inner| PyWorkbook { inner })
        .map_err(|error| xlsx_to_pyerr(py, error))
}

#[pymethods]
impl PyWorkbook {
    /// Opens the workbook at `path`, or makes a new one: with one empty sheet
    /// `Sheet1`, or with an empty sheet for each name of `sheets`.
    #[new]
    #[pyo3(signature = (path = None, *, sheets = None))]
    fn new(
        py: Python<'_>,
        path: Option<&Bound<'_, PyAny>>,
        sheets: Option<Vec<String>>,
    ) -> PyResult<Self> {
        match (path, sheets) {
            (Some(path), None) => match oxoffice_py_support::file_input(path, "Workbook")? {
                oxoffice_py_support::FileInput::Path(path) => {
                    workbook(py, py.detach(|| oxoffice_xlsx::Workbook::open(path)))
                }
                oxoffice_py_support::FileInput::Bytes(bytes) => workbook(
                    py,
                    py.detach(|| oxoffice_xlsx::Workbook::from_bytes(&bytes)),
                ),
            },
            (None, None) => Ok(PyWorkbook {
                inner: oxoffice_xlsx::Workbook::new(),
            }),
            (None, Some(names)) => workbook(py, oxoffice_xlsx::Workbook::with_sheet_names(&names)),
            (Some(_), Some(_)) => Err(PyTypeError::new_err(
                "sheets names the sheets of a new workbook: give a path or sheets, not both",
            )),
        }
    }

    /// Opens the workbook at ``path`` (or from a seekable binary stream), as ``Workbook(path)`` does.
    #[staticmethod]
    fn open(py: Python<'_>, path: &Bound<'_, PyAny>) -> PyResult<Self> {
        Self::new(py, Some(path), None)
    }

    /// Opens a workbook from the bytes of a file.
    #[staticmethod]
    fn from_bytes(py: Python<'_>, data: &[u8]) -> PyResult<Self> {
        workbook(py, py.detach(|| oxoffice_xlsx::Workbook::from_bytes(data)))
    }

    /// Opens the password-protected workbook at ``path``.
    ///
    /// A wrong password raises ``PackageError`` (``invalid password``).
    #[staticmethod]
    fn open_encrypted(py: Python<'_>, path: PathBuf, password: &str) -> PyResult<Self> {
        workbook(
            py,
            py.detach(|| oxoffice_xlsx::Workbook::open_encrypted(path, password)),
        )
    }

    /// Opens a password-protected workbook from the bytes of a file. ``save`` writes the same password back, as for
    /// ``open_encrypted``.
    #[staticmethod]
    fn from_encrypted_bytes(py: Python<'_>, data: &[u8], password: &str) -> PyResult<Self> {
        workbook(
            py,
            py.detach(|| oxoffice_xlsx::Workbook::from_encrypted_bytes(data, password)),
        )
    }

    /// The sheets, in the order of the workbook's tabs.
    #[getter]
    fn sheets<'py>(slf: &Bound<'py, Self>) -> PyResult<Bound<'py, PyTuple>> {
        let py = slf.py();
        let ids: Vec<String> = slf
            .borrow()
            .inner
            .sheets()
            .map(|sheet| sheet.relationship_id().to_owned())
            .collect();
        let sheets = ids
            .into_iter()
            .map(|relationship_id| {
                Py::new(
                    py,
                    PyWorksheet {
                        workbook: slf.clone().unbind(),
                        relationship_id,
                    },
                )
            })
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, sheets)
    }

    /// The sheet named ``name``, the exact name first, then in any case.
    ///
    /// Raises ``KeyError`` when there is none.
    fn sheet(slf: &Bound<'_, Self>, name: &str) -> PyResult<PyWorksheet> {
        let relationship_id = slf
            .borrow()
            .inner
            .sheet(name)
            .map(|sheet| sheet.relationship_id().to_owned())
            .ok_or_else(|| PyKeyError::new_err(format!("no sheet named {name:?}")))?;
        Ok(PyWorksheet {
            workbook: slf.clone().unbind(),
            relationship_id,
        })
    }

    /// Adds an empty sheet after the others, or at the 0-based position ``at``, and gives it.
    ///
    /// The name follows Excel's rules: 1 to 31 characters, none of
    /// ``: \ / ? * [ ]``, no apostrophe at either end, not ``History``.
    /// Raises ``ValueError`` for a name that breaks them or a position past the end, and ``XlsxError``
    /// when another sheet has the name in any case. A name scoped to a sheet keeps its sheet, and the tab
    /// the workbook opens on stays on its sheet.
    #[pyo3(signature = (name, *, at = None))]
    fn add_sheet(slf: &Bound<'_, Self>, name: &str, at: Option<usize>) -> PyResult<PyWorksheet> {
        let py = slf.py();
        let relationship_id = {
            let mut workbook = slf.borrow_mut();
            let at = at.unwrap_or_else(|| workbook.inner.sheets().len());
            workbook
                .inner
                .insert_sheet(name, at)
                .map(|sheet| sheet.relationship_id().to_owned())
                .map_err(|error| xlsx_to_pyerr(py, error))?
        };
        Ok(PyWorksheet {
            workbook: slf.clone().unbind(),
            relationship_id,
        })
    }

    /// Renames the sheet ``old``; every reference to it follows.
    ///
    /// The formulas of cells, names, conditional formats, validations, table formulas, charts, hyperlinks
    /// and shapes' links that read it are rewritten, the prefix quoted when Excel quotes it; a name scoped
    /// to the sheet keeps its scope. ``new`` follows the rules of ``add_sheet``; a change of case alone is
    /// allowed. Raises ``KeyError`` for a sheet that is not there, ``ValueError`` for a name Excel refuses,
    /// ``XlsxError`` for a name another sheet has or a reference this library cannot rewrite (a form
    /// control linked to a cell of the sheet), and then changes nothing.
    fn rename_sheet(&mut self, py: Python<'_>, old: &str, new: &str) -> PyResult<()> {
        self.require_sheet(old)?;
        self.inner
            .rename_sheet(old, new)
            .map_err(|error| xlsx_to_pyerr(py, error))
    }

    /// Removes a sheet with its part and the parts only it used (drawing, charts, pictures, notes, tables).
    ///
    /// A reference to it becomes ``#REF!`` alone, as Excel writes it, in formulas, names, conditional formats,
    /// validations, table formulas and charts; a 3D reference loses the sheet; a name scoped to the sheet
    /// goes. The handle of the sheet raises ``XlsxError`` afterwards. Raises ``KeyError`` for a sheet that is
    /// not there and ``XlsxError`` for the last sheet, the last visible one, or a sheet that holds a slicer
    /// or a reference this library cannot rewrite, and then changes nothing.
    fn remove_sheet(&mut self, py: Python<'_>, name: &str) -> PyResult<()> {
        self.require_sheet(name)?;
        self.inner
            .remove_sheet(name)
            .map_err(|error| xlsx_to_pyerr(py, error))
    }

    /// Makes every comment thread one that Excel and Google Sheets both show, and returns how many it changed.
    ///
    /// For an ``.xlsx`` that went through both without conversion: a thread that Google Sheets saved as a note is a
    /// thread of Excel again, and a note copy in which Excel put its notice says the authors, the dates and the
    /// replies again, which is what Google Sheets shows. Texts, authors, dates and resolved states stay, as do the
    /// notes and the threads that need nothing. What was lost in the file (the limitation
    /// ``xlsx-threads-google-sheets``) does not come back. A save raises an ``XlsxWarning`` while threads need this. A
    /// refusal raises ``XlsxError`` and changes nothing.
    fn repair_threads(&mut self, py: Python<'_>) -> PyResult<usize> {
        self.inner
            .repair_threads()
            .map_err(|error| xlsx_to_pyerr(py, error))
    }

    /// Moves a sheet to the 0-based tab position ``to`` it has once moved.
    ///
    /// Names scoped to a sheet keep their sheet, the tab the workbook opens on stays on its sheet, and a
    /// 3D reference keeps its text and spans the tabs between its ends. Raises ``KeyError`` for a sheet
    /// that is not there and ``ValueError`` for a position past the last tab.
    fn move_sheet(&mut self, py: Python<'_>, name: &str, to: usize) -> PyResult<()> {
        self.require_sheet(name)?;
        self.inner
            .move_sheet(name, to)
            .map_err(|error| xlsx_to_pyerr(py, error))
    }

    /// The sheet the workbook opens on (``workbookView activeTab``), ``None`` for a workbook that lists no sheet.
    ///
    /// Assign a sheet, its name or its 0-based tab position: the workbook then opens on it, with its tab selected
    /// and no other (a selection of several tabs ends), and the tab bar scrolled to it when it opened scrolled past
    /// it. Raises ``KeyError`` or ``IndexError`` for a sheet that is not there, ``TypeError`` for another type and
    /// ``XlsxError`` for a hidden or very hidden sheet, which Excel cannot open on.
    #[getter]
    fn active_sheet(slf: &Bound<'_, Self>) -> Option<PyWorksheet> {
        let relationship_id = slf
            .borrow()
            .inner
            .active_sheet()
            .map(|sheet| sheet.relationship_id().to_owned())?;
        Some(PyWorksheet {
            workbook: slf.clone().unbind(),
            relationship_id,
        })
    }

    /// Makes a sheet the one the workbook opens on: its name, its 0-based
    /// tab position or the sheet itself. Raises `KeyError` or `IndexError`
    /// for a sheet that is not there, `TypeError` for anything else and
    /// `XlsxError` for a hidden sheet.
    #[setter]
    fn set_active_sheet(&mut self, py: Python<'_>, sheet: &Bound<'_, PyAny>) -> PyResult<()> {
        let name = if let Ok(worksheet) = sheet.extract::<PyRef<'_, PyWorksheet>>() {
            self.inner
                .sheets()
                .find(|other| other.relationship_id() == worksheet.relationship_id)
                .map(|other| other.name().to_owned())
                .ok_or_else(|| PyKeyError::new_err("the sheet is not in this workbook"))?
        } else if sheet.is_instance_of::<pyo3::types::PyBool>() {
            return Err(PyTypeError::new_err(
                "the active sheet is a sheet, its name or its position, not a bool",
            ));
        } else if let Ok(position) = sheet.extract::<usize>() {
            self.inner
                .sheet_at(position)
                .map(|other| other.name().to_owned())
                .ok_or_else(|| {
                    PyIndexError::new_err(format!(
                        "no sheet at position {position}: the workbook has {} sheets, numbered from 0",
                        self.inner.sheets().len()
                    ))
                })?
        } else if let Ok(name) = sheet.extract::<String>() {
            self.require_sheet(&name)?;
            name
        } else {
            return Err(PyTypeError::new_err(
                "the active sheet is a sheet, its name or its 0-based position",
            ));
        };
        self.inner
            .set_active_sheet(&name)
            .map_err(|error| xlsx_to_pyerr(py, error))
    }

    /// The defined names, the built-in ones (``_xlnm.Print_Area``) included.
    #[getter]
    fn names(&self) -> Vec<objects::PyDefinedName> {
        self.inner.names().iter().map(Into::into).collect()
    }

    /// Creates the defined name ``name``, or changes the one of that name in that scope.
    ///
    /// ``refers_to`` is a formula as Excel displays it (``"Budget!$B$15"``, ``"0.2"``, ``"SUM(Data!A:A)"``);
    /// ``scope`` is the name of the sheet the name belongs to, none for the workbook. Raises ``ValueError``
    /// for a name Excel refuses (empty, over 255 characters, shaped like a cell such as ``A1`` or ``R1C1``, a
    /// character other than letters, digits, ``_``, ``.`` and ``\``), a formula it would not read, or one that names
    /// a sheet the workbook lacks or a spaced sheet name without its quotes (``'Q1 data'!$B$2``), and
    /// ``XlsxError`` for a built-in ``_xlnm.`` name or a table's name. A formula that used the name before it
    /// existed shows ``#NAME?`` until Excel calculates the workbook, which the save asks for.
    #[pyo3(signature = (name, refers_to, *, scope = None, hidden = false, comment = None))]
    fn define_name(
        &mut self,
        py: Python<'_>,
        name: &str,
        refers_to: &str,
        scope: Option<&str>,
        hidden: bool,
        comment: Option<String>,
    ) -> PyResult<()> {
        let scope = self.name_scope(scope)?;
        self.inner
            .define_name(
                name,
                refers_to,
                scope,
                objects::name_options(hidden, comment),
            )
            .map_err(|error| xlsx_to_pyerr(py, error))
    }

    /// Removes a defined name; the formulas that used it show ``#NAME?``.
    #[pyo3(signature = (name, *, scope = None))]
    fn remove_name(&mut self, py: Python<'_>, name: &str, scope: Option<&str>) -> PyResult<()> {
        let scope = self.name_scope(scope)?;
        self.inner
            .remove_name(name, scope)
            .map_err(|error| xlsx_to_pyerr(py, error))
    }

    /// Renames a defined name; every formula that uses it follows.
    #[pyo3(signature = (old, new, *, scope = None))]
    fn rename_name(
        &mut self,
        py: Python<'_>,
        old: &str,
        new: &str,
        scope: Option<&str>,
    ) -> PyResult<()> {
        let scope = self.name_scope(scope)?;
        self.inner
            .rename_name(old, new, scope)
            .map_err(|error| xlsx_to_pyerr(py, error))
    }

    /// Hides or shows a sheet. Hiding the sheet the workbook opens on moves the tab to the next visible
    /// sheet to its right, else to its left. Raises ``XlsxError`` for the last visible sheet.
    fn set_sheet_state(&mut self, py: Python<'_>, name: &str, state: &str) -> PyResult<()> {
        self.require_sheet(name)?;
        let state = match state {
            "visible" => oxoffice_xlsx::SheetState::Visible,
            "hidden" => oxoffice_xlsx::SheetState::Hidden,
            "veryHidden" => oxoffice_xlsx::SheetState::VeryHidden,
            other => {
                return Err(PyValueError::new_err(format!(
                    "a sheet state is \"visible\", \"hidden\" or \"veryHidden\", not {other:?}"
                )));
            }
        };
        self.inner
            .set_sheet_state(name, state)
            .map_err(|error| xlsx_to_pyerr(py, error))
    }

    /// Whether dates count from 1904 rather than 1900.
    #[getter]
    fn date1904(&self) -> bool {
        self.inner.date_system() == oxoffice_xlsx::DateSystem::Date1904
    }

    /// Whether the cached values of formulas may be out of date: the file asks for a recalculation on open,
    /// or an edit since the workbook was opened changed a workbook that holds a formula.
    ///
    /// In automatic mode an edit that was calculated leaves it false again, for a new workbook as for an opened one;
    /// a formula the evaluator cannot compute keeps it true. A saved file that holds a formula whose function is not
    /// computed (see ``recalculate().skipped``) asks for a calculation when it is opened again.
    #[getter]
    fn recalculation_needed(&self) -> bool {
        self.inner.recalculation_needed()
    }

    /// When the formulas are calculated: after each edit call (``"automatic"``) or when ``recalculate()`` is called.
    ///
    /// A new workbook is ``"automatic"``, an opened one keeps the mode its file has. The mode set is saved with the
    /// workbook, a new one as an opened one: a workbook set to ``"manual"`` reopens manual, in Excel too. To hold the
    /// calculation back during a batch of edits without changing the file, use ``set_session_calculation``.
    /// Setting ``"automatic"`` calculates what manual edits changed, and the whole workbook when its file was saved
    /// manual without a calculation; a formula the evaluator cannot compute keeps ``recalculation_needed`` true.
    #[getter]
    fn calculation(&self) -> &'static str {
        match self.inner.calculation() {
            oxoffice_xlsx::Calculation::Automatic => "automatic",
            oxoffice_xlsx::Calculation::Manual => "manual",
        }
    }

    #[setter(calculation)]
    fn set_calculation(&mut self, py: Python<'_>, mode: &str) -> PyResult<()> {
        let mode = calculation_mode(mode)?;
        self.inner
            .set_calculation(mode)
            .map_err(|error| xlsx_to_pyerr(py, error))
    }

    /// Sets when the formulas are calculated for this session only: the saved file keeps the mode it has.
    ///
    /// ``mode`` is ``"manual"`` (the edits wait for ``recalculate()``) or ``"automatic"`` (what manual edits changed
    /// is calculated now): ``"manual"`` before a batch of edits and ``"automatic"`` after it calculate them once.
    /// ``calculation`` reads the mode in force; setting it instead saves the mode with the file.
    fn set_session_calculation(&mut self, py: Python<'_>, mode: &str) -> PyResult<()> {
        let mode = calculation_mode(mode)?;
        self.inner
            .set_session_calculation(mode)
            .map_err(|error| xlsx_to_pyerr(py, error))
    }

    /// Calculates what edits changed and the volatile formulas, and writes the values as cached values.
    ///
    /// ``everything`` calculates every formula, ``now`` is the time ``TODAY`` and ``NOW`` read. A formula the
    /// evaluator does not compute yet keeps its old value, as does every formula that reads it; the save asks
    /// Excel to calculate them on open.
    #[pyo3(signature = (*, everything = false, now = None))]
    fn recalculate(
        &mut self,
        py: Python<'_>,
        everything: bool,
        now: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<PyRecalculation> {
        let now = now
            .map(|now| -> PyResult<oxoffice_xlsx::DateTime> {
                let part = |name: &str| now.getattr(name)?.extract::<u32>();
                Ok(oxoffice_xlsx::DateTime {
                    year: now.getattr("year")?.extract()?,
                    month: part("month")?,
                    day: part("day")?,
                    hour: part("hour")?,
                    minute: part("minute")?,
                    second: part("second")?,
                    millisecond: part("microsecond")? / 1000,
                })
            })
            .transpose()?;
        let options = oxoffice_xlsx::CalcOptions {
            now,
            everything,
            ..Default::default()
        };
        let done = self
            .inner
            .recalculate_with(options)
            .map_err(|error| xlsx_to_pyerr(py, error))?;
        Ok(PyRecalculation {
            computed: done.computed,
            changed: done.changed,
            skipped: done
                .skipped
                .iter()
                .map(|item| (place(&item.sheet, &item.cell), item.reason.to_string()))
                .collect(),
            cycles: done
                .cycles
                .iter()
                .map(|cycle| cycle.iter().map(|at| place(&at.sheet, &at.cell)).collect())
                .collect(),
        })
    }

    /// The workbook as PDF: every visible sheet, or the ``sheets`` named (by name or number from 1), on
    /// its own paper, one after the other, as Excel's own export. Fonts are the caller's over the bundled
    /// ones; a system font draws only what they lack unless ``bundled_fonts_only`` (never one) or
    /// ``system_fonts`` (system fonts first). A refusal (no sheet to print, an unknown sheet, too much to
    /// print) raises ``XlsxError`` or ``ValueError``. ``date`` (ISO 8601, ``2026-11-28`` or ``2026-11-28T15:27``) is what ``&D`` and
    /// ``&T`` of a header or footer print: the workbook's last-modified date by default, never the clock.
    /// ``locale`` (a BCP 47 tag, any case: ``"en-US"`` by default, ``"en-GB"``, ``"fr-FR"``, ``"de-DE"``, ``"es-ES"``,
    /// ``"it-IT"``, ``"nl-NL"``, ``"pt-PT"``, ``"pt-BR"``) is the locale a machine set to it shows the numbers and
    /// dates in: its decimal and group separators (``135 425,43`` for ``135,425.43``), the short date of the formats
    /// that follow the system, and the month and day names of a date code that names no language. Format codes keep
    /// their en-US form; ``cell.text``, ``to_csv`` and ``to_markdown`` stay en-US. Any other tag raises ``ValueError``
    /// naming the supported ones. Every render method takes it.
    ///
    /// A workbook in ``"automatic"`` mode that asks for a calculation, or whose formulas hold no cached value, is
    /// calculated on a copy first: the workbook itself is not changed. A ``"manual"`` one is drawn as stored.
    /// ``date`` is also what ``TODAY`` and ``NOW`` read in that calculation. The sheets' page setup applies: its
    /// scale or fit to pages decides how many pages there are.
    #[pyo3(signature = (*, sheets = None, fonts = None, font_dir = None, font_dirs = None, bundled_fonts_only = false, system_fonts = false, date = None, locale = None))]
    #[allow(clippy::too_many_arguments)]
    fn to_pdf<'py>(
        &self,
        py: Python<'py>,
        sheets: Option<Vec<Bound<'py, PyAny>>>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
        system_fonts: bool,
        date: Option<String>,
        locale: Option<String>,
    ) -> PyResult<Bound<'py, PyBytes>> {
        self.to_pdf_with_diagnostics(
            py,
            sheets,
            fonts,
            font_dir,
            font_dirs,
            bundled_fonts_only,
            system_fonts,
            date,
            locale,
        )
        .map(|(bytes, _)| bytes)
    }

    /// ``to_pdf`` and the messages about what the render approximated or left out.
    #[pyo3(signature = (*, sheets = None, fonts = None, font_dir = None, font_dirs = None, bundled_fonts_only = false, system_fonts = false, date = None, locale = None))]
    #[allow(clippy::too_many_arguments)]
    fn to_pdf_with_diagnostics<'py>(
        &self,
        py: Python<'py>,
        sheets: Option<Vec<Bound<'py, PyAny>>>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
        system_fonts: bool,
        date: Option<String>,
        locale: Option<String>,
    ) -> PyResult<(Bound<'py, PyBytes>, Bound<'py, PyTuple>)> {
        let prepared = render::Prepared::new(
            py,
            sheets,
            fonts,
            font_dir,
            font_dirs,
            bundled_fonts_only,
            system_fonts,
            date,
            locale,
        )?;
        let (bytes, diagnostics) = py
            .detach(|| {
                self.inner
                    .to_pdf_with_diagnostics(&prepared.refs(), &prepared.options)
            })
            .map_err(|error| xlsx_to_pyerr(py, error))?;
        Ok((
            PyBytes::new(py, &bytes),
            render::messages(py, &diagnostics)?,
        ))
    }

    /// How many pages the render has.
    #[pyo3(signature = (*, sheets = None, fonts = None, font_dir = None, font_dirs = None, bundled_fonts_only = false, system_fonts = false, date = None, locale = None))]
    #[allow(clippy::too_many_arguments)]
    fn page_count<'py>(
        &self,
        py: Python<'py>,
        sheets: Option<Vec<Bound<'py, PyAny>>>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
        system_fonts: bool,
        date: Option<String>,
        locale: Option<String>,
    ) -> PyResult<usize> {
        let prepared = render::Prepared::new(
            py,
            sheets,
            fonts,
            font_dir,
            font_dirs,
            bundled_fonts_only,
            system_fonts,
            date,
            locale,
        )?;
        py.detach(|| {
            self.inner
                .render_layout(&prepared.refs(), &prepared.options)
                .map(|layout| layout.pages.len())
        })
        .map_err(|error| xlsx_to_pyerr(py, error))
    }

    /// The pages at the 0-based `pages` as PNG images at `dpi`, with the
    /// render's messages.
    #[pyo3(signature = (pages, dpi = 150.0, *, sheets = None, fonts = None, font_dir = None, font_dirs = None, bundled_fonts_only = false, system_fonts = false, date = None, locale = None))]
    #[allow(clippy::too_many_arguments)]
    fn render_pages_with_diagnostics<'py>(
        &self,
        py: Python<'py>,
        pages: Vec<i64>,
        dpi: f64,
        sheets: Option<Vec<Bound<'py, PyAny>>>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
        system_fonts: bool,
        date: Option<String>,
        locale: Option<String>,
    ) -> PyResult<(Bound<'py, PyList>, Bound<'py, PyTuple>)> {
        let pages = render::check_pages(&pages)?;
        let prepared = render::Prepared::new(
            py,
            sheets,
            fonts,
            font_dir,
            font_dirs,
            bundled_fonts_only,
            system_fonts,
            date,
            locale,
        )?;
        let (images, diagnostics) = py
            .detach(|| {
                self.inner.render_pages_with_diagnostics(
                    &pages,
                    dpi,
                    &prepared.refs(),
                    &prepared.options,
                )
            })
            .map_err(|error| xlsx_to_pyerr(py, error))?;
        Ok((
            PyList::new(py, images.iter().map(|image| PyBytes::new(py, image)))?,
            render::messages(py, &diagnostics)?,
        ))
    }

    /// The 0-based ``pages`` as PNG images; a page past the last raises ``ValueError``.
    #[pyo3(signature = (pages, dpi = 150.0, *, sheets = None, fonts = None, font_dir = None, font_dirs = None, bundled_fonts_only = false, system_fonts = false, date = None, locale = None))]
    #[allow(clippy::too_many_arguments)]
    fn render_pages<'py>(
        &self,
        py: Python<'py>,
        pages: Vec<i64>,
        dpi: f64,
        sheets: Option<Vec<Bound<'py, PyAny>>>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
        system_fonts: bool,
        date: Option<String>,
        locale: Option<String>,
    ) -> PyResult<Bound<'py, PyList>> {
        self.render_pages_with_diagnostics(
            py,
            pages,
            dpi,
            sheets,
            fonts,
            font_dir,
            font_dirs,
            bundled_fonts_only,
            system_fonts,
            date,
            locale,
        )
        .map(|(images, _)| images)
    }

    /// The 0-based ``page`` as a PNG image, ``None`` past the last page.
    #[pyo3(signature = (page, dpi = 150.0, *, sheets = None, fonts = None, font_dir = None, font_dirs = None, bundled_fonts_only = false, system_fonts = false, date = None, locale = None))]
    #[allow(clippy::too_many_arguments)]
    fn render_page_to_png<'py>(
        &self,
        py: Python<'py>,
        page: i64,
        dpi: f64,
        sheets: Option<Vec<Bound<'py, PyAny>>>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
        system_fonts: bool,
        date: Option<String>,
        locale: Option<String>,
    ) -> PyResult<Option<Bound<'py, PyBytes>>> {
        let page = render::check_pages(&[page])?[0];
        let prepared = render::Prepared::new(
            py,
            sheets,
            fonts,
            font_dir,
            font_dirs,
            bundled_fonts_only,
            system_fonts,
            date,
            locale,
        )?;
        let image = py
            .detach(|| {
                let layout = self
                    .inner
                    .render_layout(&prepared.refs(), &prepared.options)?;
                if page >= layout.pages.len() {
                    return Ok(None);
                }
                oxoffice_xlsx::layout_pages_to_png(&layout, &[page], dpi)
                    .map(|mut images| images.pop())
            })
            .map_err(|error| xlsx_to_pyerr(py, error))?;
        Ok(image.map(|image| PyBytes::new(py, &image)))
    }

    /// Every page as a PNG image.
    #[pyo3(signature = (dpi = 150.0, *, sheets = None, fonts = None, font_dir = None, font_dirs = None, bundled_fonts_only = false, system_fonts = false, date = None, locale = None))]
    #[allow(clippy::too_many_arguments)]
    fn render_all_pages<'py>(
        &self,
        py: Python<'py>,
        dpi: f64,
        sheets: Option<Vec<Bound<'py, PyAny>>>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
        system_fonts: bool,
        date: Option<String>,
        locale: Option<String>,
    ) -> PyResult<Bound<'py, PyList>> {
        let prepared = render::Prepared::new(
            py,
            sheets,
            fonts,
            font_dir,
            font_dirs,
            bundled_fonts_only,
            system_fonts,
            date,
            locale,
        )?;
        let images = py
            .detach(|| {
                let layout = self
                    .inner
                    .render_layout(&prepared.refs(), &prepared.options)?;
                let all: Vec<usize> = (0..layout.pages.len()).collect();
                oxoffice_xlsx::layout_pages_to_png(&layout, &all, dpi)
            })
            .map_err(|error| xlsx_to_pyerr(py, error))?;
        PyList::new(py, images.iter().map(|image| PyBytes::new(py, image)))
    }

    /// The workbook as Markdown: ``## <name>`` and a table per sheet, hidden ones included.
    ///
    /// A chartsheet, dialogsheet or macrosheet is ``## <name> (chartsheet)``, with no table.
    ///
    /// Each table is headed by the column letters and each row led by its number, so every value keeps its
    /// address. The texts are the displayed ones; ``|`` is escaped and line breaks are written ``<br>``.
    fn to_markdown(&self, py: Python<'_>) -> PyResult<String> {
        py.detach(|| self.inner.to_markdown())
            .map_err(|error| xlsx_to_pyerr(py, error))
    }

    /// Saves to ``path``, staged and renamed so a failed save changes nothing.
    ///
    /// The extension (``.xlsx``, ``.xlsm``, ``.xltx``, ``.xltm``) selects the
    /// class; one that names another format (``.xls``, ``.xlsb``, ``.ods``,
    /// ``.csv``, ``.docx``, ``.pdf``...) raises ``XlsxError``, since the file
    /// is an Open XML workbook. A workbook opened from a file refuses to replace it unless
    /// ``overwrite_source`` is true, and then raises ``PackageError``, writing nothing,
    /// if the file holds other bytes than the workbook was opened from (someone else
    /// saved it since). ``drop_cached_values`` drops the cached
    /// value of every formula, so that LibreOffice, which does not calculate
    /// on open by default, computes them (a function it lacks then shows an
    /// error); Excel and Google Sheets calculate an edited workbook anyway.
    ///
    /// A workbook opened with a password (``open_encrypted``) is saved with the same password;
    /// ``remove_password()`` first writes a plain file. ``save_encrypted`` protects the file with the password it is given, and later ``save`` calls keep that one.
    #[pyo3(signature = (path, *, overwrite_source = false, drop_cached_values = false))]
    fn save(
        &self,
        py: Python<'_>,
        path: PathBuf,
        overwrite_source: bool,
        drop_cached_values: bool,
    ) -> PyResult<()> {
        let options = SaveOptions {
            overwrite_source,
            drop_cached_values,
        };
        py.detach(|| self.inner.save_with_options(path, options))
            .map_err(|error| xlsx_to_pyerr(py, error))?;
        warn_at_save(py, &self.inner)
    }

    /// The bytes of the workbook as it stands, always plain, also for one opened with a password
    /// (``to_encrypted_bytes`` protects it).
    #[pyo3(signature = (*, drop_cached_values = false))]
    fn to_bytes<'py>(
        &self,
        py: Python<'py>,
        drop_cached_values: bool,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let options = SaveOptions {
            drop_cached_values,
            ..SaveOptions::default()
        };
        let bytes = py
            .detach(|| self.inner.to_bytes_with_options(options))
            .map_err(|error| xlsx_to_pyerr(py, error))?;
        warn_at_save(py, &self.inner)?;
        Ok(PyBytes::new(py, &bytes))
    }

    /// Whether ``save`` writes the file protected by a password: true for a file opened with a password
    /// (``open_encrypted``, ``from_encrypted_bytes``) or after ``save_encrypted``, until ``remove_password()``.
    #[getter]
    fn is_password_protected(&self) -> bool {
        self.inner.is_password_protected()
    }

    /// Makes the next ``save`` write a plain file: a workbook opened with a password is otherwise saved with the same
    /// password. ``save_encrypted`` is unchanged, and makes its password the one later saves keep.
    fn remove_password(&mut self) {
        self.inner.remove_password();
    }

    /// Saves to ``path`` protected by ``password``, as ``save`` does. Later ``save`` calls keep this password.
    #[pyo3(signature = (path, password, *, overwrite_source = false, drop_cached_values = false))]
    fn save_encrypted(
        &self,
        py: Python<'_>,
        path: PathBuf,
        password: &str,
        overwrite_source: bool,
        drop_cached_values: bool,
    ) -> PyResult<()> {
        let options = SaveOptions {
            overwrite_source,
            drop_cached_values,
        };
        py.detach(|| {
            self.inner
                .save_encrypted_with_options(path, password, options)
        })
        .map_err(|error| xlsx_to_pyerr(py, error))?;
        warn_at_save(py, &self.inner)
    }

    /// The bytes of the workbook protected by ``password``.
    #[pyo3(signature = (password, *, drop_cached_values = false))]
    fn to_encrypted_bytes<'py>(
        &self,
        py: Python<'py>,
        password: &str,
        drop_cached_values: bool,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let options = SaveOptions {
            drop_cached_values,
            ..SaveOptions::default()
        };
        let bytes = py
            .detach(|| {
                self.inner
                    .to_encrypted_bytes_with_options(password, options)
            })
            .map_err(|error| xlsx_to_pyerr(py, error))?;
        warn_at_save(py, &self.inner)?;
        Ok(PyBytes::new(py, &bytes))
    }

    /// The document properties: title, subject, author, keywords, comments and the dates.
    #[getter]
    fn core_properties(
        slf: Py<Self>,
        py: Python<'_>,
    ) -> PyResult<Py<properties::PyCoreProperties>> {
        properties::core(slf, py)
    }

    /// The application properties: the producer, the manager and the company.
    #[getter]
    fn app_properties(slf: Py<Self>, py: Python<'_>) -> PyResult<Py<properties::PyAppProperties>> {
        properties::app(slf, py)
    }

    /// The custom properties, by name.
    #[getter]
    fn custom_properties(
        slf: Py<Self>,
        py: Python<'_>,
    ) -> PyResult<Py<properties::PyCustomProperties>> {
        properties::custom(slf, py)
    }

    fn __repr__(&self) -> String {
        format!("<Workbook with {} sheets>", self.inner.sheets().len())
    }
}

/// A sheet of a workbook, valid through every edit of the workbook.
#[pyclass(name = "Worksheet", module = "oxoffice.xlsx", frozen)]
pub struct PyWorksheet {
    workbook: Py<PyWorkbook>,
    relationship_id: String,
}

impl PyWorksheet {
    /// `read` of this sheet of the workbook, its error raised.
    fn read<T>(
        &self,
        py: Python<'_>,
        read: impl FnOnce(oxoffice_xlsx::Worksheet<'_>) -> Result<T, Error>,
    ) -> PyResult<T> {
        self.with(py, read)?
            .map_err(|error| xlsx_to_pyerr(py, error))
    }

    /// `read` of this sheet of the workbook.
    fn with<T>(
        &self,
        py: Python<'_>,
        read: impl FnOnce(oxoffice_xlsx::Worksheet<'_>) -> T,
    ) -> PyResult<T> {
        let workbook = self.workbook.borrow(py);
        let sheet = workbook
            .inner
            .sheets()
            .find(|sheet| sheet.relationship_id() == self.relationship_id)
            .ok_or_else(|| {
                oxoffice_py_support::public_error(
                    py,
                    MODULE,
                    "XlsxError",
                    "this sheet was removed".to_owned(),
                )
            })?;
        Ok(read(sheet))
    }
}

impl PyWorksheet {
    /// `edit` of this sheet of the workbook, which changes it.
    fn edit<T>(
        &self,
        py: Python<'_>,
        edit: impl FnOnce(&mut oxoffice_xlsx::WorksheetMut<'_>) -> Result<T, Error>,
    ) -> PyResult<T> {
        let mut workbook = self.workbook.borrow_mut(py);
        let position = workbook
            .inner
            .sheets()
            .find(|sheet| sheet.relationship_id() == self.relationship_id)
            .map(|sheet| sheet.position())
            .ok_or_else(|| {
                oxoffice_py_support::public_error(
                    py,
                    MODULE,
                    "XlsxError",
                    "this sheet was removed".to_owned(),
                )
            })?;
        let mut sheet = workbook
            .inner
            .sheet_at_mut(position)
            .expect("the position was just found");
        let done = edit(&mut sheet).map_err(|error| xlsx_to_pyerr(py, error))?;
        let notes = workbook.inner.take_notes();
        drop(workbook);
        warn_of_notes(py, notes)?;
        Ok(done)
    }
}

impl PyWorksheet {
    /// `change` of the workbook, given the name this sheet has now.
    fn change<T>(
        &self,
        py: Python<'_>,
        change: impl FnOnce(&mut oxoffice_xlsx::Workbook, &str) -> Result<T, Error>,
    ) -> PyResult<T> {
        let name = self.with(py, |sheet| sheet.name().to_owned())?;
        let mut workbook = self.workbook.borrow_mut(py);
        change(&mut workbook.inner, &name).map_err(|error| xlsx_to_pyerr(py, error))
    }
}

#[pymethods]
impl PyWorksheet {
    /// Renames the sheet, as ``Workbook.rename_sheet`` does.
    fn rename(&self, py: Python<'_>, new: &str) -> PyResult<()> {
        self.change(py, |workbook, name| workbook.rename_sheet(name, new))
    }

    /// Removes the sheet from its workbook, as ``Workbook.remove_sheet`` does. Every later call on this
    /// handle raises ``XlsxError("this sheet was removed")``.
    fn remove(&self, py: Python<'_>) -> PyResult<()> {
        self.change(py, |workbook, name| workbook.remove_sheet(name))
    }

    /// Moves the sheet to the 0-based tab position ``to`` it has once moved.
    #[pyo3(name = "move")]
    fn move_to(&self, py: Python<'_>, to: usize) -> PyResult<()> {
        self.change(py, |workbook, name| workbook.move_sheet(name, to))
    }

    /// Hides the sheet; ``very`` also keeps it out of Excel's Unhide list.
    #[pyo3(signature = (*, very = false))]
    fn hide(&self, py: Python<'_>, very: bool) -> PyResult<()> {
        let state = if very {
            oxoffice_xlsx::SheetState::VeryHidden
        } else {
            oxoffice_xlsx::SheetState::Hidden
        };
        self.change(py, |workbook, name| workbook.set_sheet_state(name, state))
    }

    /// Shows the sheet.
    fn show(&self, py: Python<'_>) -> PyResult<()> {
        self.change(py, |workbook, name| {
            workbook.set_sheet_state(name, oxoffice_xlsx::SheetState::Visible)
        })
    }

    /// The name, as its tab shows it.
    #[getter]
    fn name(&self, py: Python<'_>) -> PyResult<String> {
        self.with(py, |sheet| sheet.name().to_owned())
    }

    /// The 0-based position among the workbook's tabs.
    #[getter]
    fn index(&self, py: Python<'_>) -> PyResult<usize> {
        self.with(py, |sheet| sheet.position())
    }

    /// Whether the sheet shows in the tabs, or is hidden or very hidden.
    #[getter]
    fn state(&self, py: Python<'_>) -> PyResult<&'static str> {
        self.with(py, |sheet| sheet.state().as_str())
    }

    /// What the sheet holds.
    #[getter]
    fn kind(&self, py: Python<'_>) -> PyResult<&'static str> {
        self.with(py, |sheet| sheet.kind().as_str())
    }

    /// Sets the width of columns, in characters: ``"B"`` or ``"A:C"``.
    ///
    /// The width is what Excel's Column Width box shows for the workbook's
    /// Normal font (counted on its digit at 96 dpi: 7 pixels for Calibri 11,
    /// 9 for Arial 12), above 0 and at most 255. The digit is exact for
    /// Calibri, Cambria, Arial, Times New Roman and Courier New, whose metrics
    /// are bundled; any other Normal font takes the digit of the fallback face,
    /// an estimate. A ``Length`` or a ``bool`` raises
    /// ``TypeError``, a width out of range or a span that is not columns
    /// ``ValueError``, a sheet that holds no cells ``XlsxError``.
    fn set_column_width(
        &self,
        py: Python<'_>,
        columns: &str,
        width: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let width = number_argument(width, "width", "characters")?;
        self.edit(py, |sheet| sheet.set_column_width(columns, width))
    }

    /// Inserts rows before the rows ``rows`` names: ``"5"`` or ``"5:6"`` (two rows).
    ///
    /// Every reference follows: formulas, names, tables, merges, validations, conditional formats, links, shapes,
    /// notes, the filter, panes and breaks. The new rows take the formats of the row above. A change that cannot
    /// be made whole (rows through an array formula or a data table, a table's header cut, content pushed off the
    /// sheet, a pivot table cut, form controls below) raises ``XlsxError`` and changes nothing; a span that is
    /// not rows raises ``ValueError``.
    fn insert_rows(&self, py: Python<'_>, rows: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.insert_rows(rows))
    }

    /// Copies the rows ``rows`` (``"5"`` or ``"5:9"``) as a block to the row ``to`` (A1 text, ``"20"``: the first
    /// row of the copy), as Excel's Copy and Insert Copied Cells of whole rows does.
    ///
    /// With ``insert`` (the default) the copy is inserted before row ``to`` exactly as ``insert_rows`` inserts rows
    /// (every reference follows), then the rows, where they are after that, are copied into the new rows; ``to``
    /// strictly inside ``rows`` raises ``XlsxError``. With ``insert=False`` the copy is written over the rows from
    /// ``to``, which must not overlap ``rows``; whole rows are replaced, so what a source row does not write is
    /// emptied. With ``contents=False`` nothing is replaced: the cells keep their values and formulas and take the
    /// formats, the row takes the height, style and outline level, and whether it shows stays (Paste Formats).
    ///
    /// Each copy takes the row's height, style and outline level, every cell with its style and, with ``contents``,
    /// its value and formula. Formulas are written as copies: a relative reference shifts by the distance, an
    /// absolute one stays, a shared formula becomes ordinary formulas. Hidden state is not copied: the copies show
    /// (rows an autofilter hides are copied, and shown).
    /// With ``contents=False`` only the formats are copied: inserted rows hold no value and no formula.
    ///
    /// A merge inside the rows is copied. The data validations and conditional formats that cover cells of the rows
    /// (the extension list's too) cover the copies: the translated cells are added to the same rule, its priority and
    /// flags (``stop_if_true``) unchanged, and the cells a rule had in the rows the copy takes are first cut out.
    /// Not copied: notes and threads, hyperlinks, pictures, shapes, charts and sparklines; a table is not duplicated
    /// (its cells copy as plain cells, and a copy inserted inside a table grows it as ``insert_rows`` does).
    ///
    /// ``to`` is A1 text, never a 0-based int (``TypeError``); a span that is not rows raises ``ValueError``. A merge
    /// or an array formula that crosses the edge of the rows copied (or overwritten), a data table or a pivot table in
    /// the rows, the header of a table overwritten, rows past the last row, and what ``insert_rows`` refuses raise
    /// ``XlsxError`` and change nothing; so do source rows the insertion would push off the sheet.
    #[pyo3(signature = (rows, to, *, insert = true, contents = true))]
    fn copy_rows(
        &self,
        py: Python<'_>,
        rows: &str,
        to: &str,
        insert: bool,
        contents: bool,
    ) -> PyResult<()> {
        let options = CopyRowsOptions { insert, contents };
        self.edit(py, |sheet| sheet.copy_rows(rows, to, options))
    }

    /// Deletes the rows ``rows`` names; a reference to a deleted row becomes ``#REF!``. See ``insert_rows``.
    fn delete_rows(&self, py: Python<'_>, rows: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.delete_rows(rows))
    }

    /// Inserts columns before the columns ``columns`` names: ``"C"`` or ``"C:D"``. The new columns take the
    /// width (when it was set), format and outline of the column to their left. See ``insert_rows``.
    fn insert_columns(&self, py: Python<'_>, columns: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.insert_columns(columns))
    }

    /// Deletes the columns ``columns`` names; a reference to a deleted column becomes ``#REF!``.
    fn delete_columns(&self, py: Python<'_>, columns: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.delete_columns(columns))
    }

    /// Sets the height of rows, in points: ``"3"`` or ``"2:5"``.
    ///
    /// Above 0 and at most 409.5, at most 100,000 rows at once; a row the
    /// sheet does not hold is written. Raises the errors of
    /// ``set_column_width``.
    fn set_row_height(
        &self,
        py: Python<'_>,
        rows: &str,
        height: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let height = number_argument(height, "height", "points")?;
        self.edit(py, |sheet| sheet.set_row_height(rows, height))
    }

    /// Freezes the panes above and left of ``cell``, or removes them.
    ///
    /// ``"B2"`` keeps row 1 and column A in view; a tuple is ``(row,
    /// column)`` counted from 0. ``None`` removes the frozen panes; the
    /// argument is required, so a call without one is a ``TypeError``. ``A1``,
    /// which has nothing above or left of it, raises ``ValueError``.
    #[pyo3(signature = (cell))]
    fn freeze_panes(&self, py: Python<'_>, cell: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let cell = cell
            .filter(|cell| !cell.is_none())
            .map(cell_argument)
            .transpose()?;
        self.edit(py, |sheet| sheet.freeze_panes(cell.as_deref()))
    }

    /// Whether the first view shows the grid lines (``True`` unless the sheet says otherwise).
    ///
    /// Assigning shows or hides them on every view of the sheet, as Excel's View > Gridlines does.
    #[getter]
    fn show_gridlines(&self, py: Python<'_>) -> PyResult<bool> {
        self.read(py, |sheet| sheet.show_gridlines())
    }

    #[setter]
    fn set_show_gridlines(&self, py: Python<'_>, show: bool) -> PyResult<()> {
        self.edit(py, |sheet| sheet.set_show_gridlines(show))
    }

    /// The colour of the sheet's tab as it shows, ``"RRGGBB"`` (a theme colour resolved), or ``None``.
    ///
    /// Assign ``"RRGGBB"`` (a leading ``#`` is fine) to colour the tab, ``None`` to remove the colour; a worksheet only.
    #[getter]
    fn tab_color(&self, py: Python<'_>) -> PyResult<Option<String>> {
        self.read(py, |sheet| sheet.tab_color())
    }

    #[setter]
    fn set_tab_color(&self, py: Python<'_>, color: Option<String>) -> PyResult<()> {
        self.edit(py, |sheet| sheet.set_tab_color(color.as_deref()))
    }

    /// Sets the paper, orientation, scale, pages the sheet is fitted to, or headers and footers; ``None`` leaves a part as it is.
    ///
    /// ``paper_size`` is the paper's id, 1 to 118 (``1`` Letter, ``5`` Legal, ``8`` A3, ``9`` A4, ``11`` A5).
    /// ``orientation`` is ``"portrait"``, ``"landscape"`` or ``"default"`` (the printer's). ``scale`` is a percent from
    /// 10 to 400 and turns off fit to pages. ``fit_to_width`` and ``fit_to_height`` are the pages across and down (0
    /// for as many as it takes) and turn fit to pages on; a side not given stays as the sheet has it, 1 when it says
    /// nothing, so ``fit_to_width=1, fit_to_height=0`` is one page wide and as many tall as it takes. A sheet is
    /// scaled or fitted, not both (``ValueError``).
    ///
    /// The six header and footer strings are kept as given, with Excel's codes: ``&L``, ``&C`` and ``&R`` start
    /// the left, centre and right sections, ``&P`` is the page number, ``&N`` the number of pages, ``&D`` the date,
    /// ``&T`` the time, ``&F`` the file, ``&A`` the sheet, ``&&`` an ampersand. ``""`` removes one; more than
    /// 255 characters (the codes counted) raises ``ValueError``. The even and the first strings print only with
    /// ``different_odd_even`` and ``different_first``; ``scale_with_doc`` and ``align_with_margins`` are on by
    /// default. Margins, breaks, centring on the page, printed headings and printed grid lines
    /// (``page_setup.grid_lines``; ``show_gridlines`` is the screen) and the printer settings are not changed; read it
    /// all back with ``page_setup``.
    #[pyo3(signature = (*, paper_size = None, orientation = None, scale = None, fit_to_width = None, fit_to_height = None, odd_header = None, odd_footer = None, even_header = None, even_footer = None, first_header = None, first_footer = None, different_odd_even = None, different_first = None, scale_with_doc = None, align_with_margins = None))]
    #[allow(clippy::too_many_arguments)]
    fn set_page_setup(
        &self,
        py: Python<'_>,
        paper_size: Option<i64>,
        orientation: Option<&str>,
        scale: Option<i64>,
        fit_to_width: Option<i64>,
        fit_to_height: Option<i64>,
        odd_header: Option<String>,
        odd_footer: Option<String>,
        even_header: Option<String>,
        even_footer: Option<String>,
        first_header: Option<String>,
        first_footer: Option<String>,
        different_odd_even: Option<bool>,
        different_first: Option<bool>,
        scale_with_doc: Option<bool>,
        align_with_margins: Option<bool>,
    ) -> PyResult<()> {
        let whole = |value: Option<i64>, name: &str| -> PyResult<Option<u32>> {
            value
                .map(|value| {
                    u32::try_from(value).map_err(|_| {
                        PyValueError::new_err(format!("{name} is a whole number, not {value}"))
                    })
                })
                .transpose()
        };
        let orientation = orientation
            .map(|name| {
                Orientation::from_name(name).ok_or_else(|| {
                    PyValueError::new_err(format!(
                        "orientation is \"portrait\", \"landscape\" or \"default\", not {name:?}"
                    ))
                })
            })
            .transpose()?;
        let patch = PageSetupPatch {
            paper_size: whole(paper_size, "paper_size")?,
            orientation,
            scale: whole(scale, "scale")?,
            fit_to_width: whole(fit_to_width, "fit_to_width")?,
            fit_to_height: whole(fit_to_height, "fit_to_height")?,
            header_footer: HeaderFooterPatch {
                odd_header,
                odd_footer,
                even_header,
                even_footer,
                first_header,
                first_footer,
                different_odd_even,
                different_first,
                scale_with_doc,
                align_with_margins,
            },
        };
        self.edit(py, |sheet| sheet.set_page_setup(&patch))
    }

    /// Sets the print area: a range (``"A1:B10"``), several separated by commas or in a list, whole rows
    /// (``"1:3"``) or whole columns (``"A:C"``); ``None`` clears it.
    ///
    /// What ``page_setup.print_area`` reads (``"Sheet1!$A$1:$B$10"``) is accepted back; another sheet's name is
    /// not. It is written as Excel writes it, the built-in name ``_xlnm.Print_Area`` of the sheet with absolute
    /// references, and follows the sheet through renames and moves and the rows inserted or deleted. Raises
    /// ``ValueError`` for text that is no range and ``XlsxError`` on a chartsheet.
    #[pyo3(signature = (ranges))]
    fn set_print_area(&self, py: Python<'_>, ranges: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let ranges = match ranges.filter(|ranges| !ranges.is_none()) {
            None => None,
            Some(ranges) => Some(match ranges.extract::<String>() {
                Ok(text) => text,
                Err(_) => ranges
                    .extract::<Vec<String>>()
                    .map_err(|_| {
                        PyTypeError::new_err("the print area is a range, a list of ranges or None")
                    })?
                    .join(","),
            }),
        };
        self.edit(py, |sheet| sheet.set_print_area(ranges.as_deref()))
    }

    /// Sets the rows (``"1:2"``) and the columns (``"A:B"``) repeated on every printed page.
    ///
    /// What is not given is cleared, so no argument clears them. Written as the built-in name
    /// ``_xlnm.Print_Titles`` of the sheet (``Sheet1!$A:$B,Sheet1!$1:$2``). Raises ``ValueError`` for text that is
    /// no span of whole rows or columns.
    #[pyo3(signature = (*, rows = None, columns = None))]
    fn set_print_titles(
        &self,
        py: Python<'_>,
        rows: Option<String>,
        columns: Option<String>,
    ) -> PyResult<()> {
        self.edit(py, |sheet| {
            sheet.set_print_titles(rows.as_deref(), columns.as_deref())
        })
    }

    /// Merges the cells of ``range``: the top-left cell keeps its content, the others lose theirs and keep their
    /// styles. Returns the cells that lost a value or a formula. ``across`` makes one merge for each row. A merge
    /// that cuts another, touches an array formula, a table, a pivot table or more than one row of a filter, or
    /// would drop a note, a thread or a hyperlink with a cell's content raises ``XlsxError``.
    #[pyo3(signature = (range, *, across = false))]
    fn merge(&self, py: Python<'_>, range: &str, across: bool) -> PyResult<Vec<String>> {
        self.edit(py, |sheet| {
            sheet
                .merge_cells(range, across)
                .map(|merged| merged.cleared.iter().map(ToString::to_string).collect())
        })
    }

    /// Removes every merge ``range`` touches, whole or in part; returns the merges removed.
    fn unmerge(&self, py: Python<'_>, range: &str) -> PyResult<Vec<String>> {
        self.edit(py, |sheet| {
            sheet
                .unmerge_cells(range)
                .map(|removed| removed.iter().map(ToString::to_string).collect())
        })
    }

    /// Hides rows (``"3:5"``), keeping their height.
    fn hide_rows(&self, py: Python<'_>, rows: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.hide_rows(rows))
    }

    /// Shows rows; a row a filter hides raises ``XlsxError``.
    fn show_rows(&self, py: Python<'_>, rows: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.show_rows(rows))
    }

    /// Hides columns (``"B:D"``), keeping their width.
    fn hide_columns(&self, py: Python<'_>, columns: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.hide_columns(columns))
    }

    /// Shows columns (``"B:D"``) that were hidden.
    fn show_columns(&self, py: Python<'_>, columns: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.show_columns(columns))
    }

    /// Outline level +1 on the rows; a span at level 7 raises ``XlsxError``.
    fn group_rows(&self, py: Python<'_>, rows: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.group_rows(rows))
    }

    /// Outline level -1 on the rows (0 stays 0).
    fn ungroup_rows(&self, py: Python<'_>, rows: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.ungroup_rows(rows))
    }

    /// Outline level +1 on the columns (``"B:D"``); a span at level 7 raises ``XlsxError``.
    fn group_columns(&self, py: Python<'_>, columns: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.group_columns(columns))
    }

    /// Outline level -1 on the columns (0 stays 0).
    fn ungroup_columns(&self, py: Python<'_>, columns: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.ungroup_columns(columns))
    }

    /// Hides the group the rows are in and flags its summary row; raises ``XlsxError`` when they hold no group.
    fn collapse_rows(&self, py: Python<'_>, rows: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.collapse_rows(rows))
    }

    /// Shows the group the rows are in and clears the flag on its summary row, the reverse of ``collapse_rows``; raises ``XlsxError`` when they hold no group.
    fn expand_rows(&self, py: Python<'_>, rows: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.expand_rows(rows))
    }

    /// Hides the group the columns are in and flags its summary column; raises ``XlsxError`` when they hold no group.
    fn collapse_columns(&self, py: Python<'_>, columns: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.collapse_columns(columns))
    }

    /// Shows the group the columns are in and clears the flag on its summary column, the reverse of ``collapse_columns``; raises ``XlsxError`` when they hold no group.
    fn expand_columns(&self, py: Python<'_>, columns: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.expand_columns(columns))
    }

    /// Writes an outline level, 0 to 7, on rows (``"3:5"``) or columns (``"B:D"``), told by the spelling.
    fn set_outline_level(&self, py: Python<'_>, span: &str, level: u8) -> PyResult<()> {
        let rows = span
            .trim_start_matches('$')
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_digit());
        self.edit(py, |sheet| {
            if rows {
                sheet.set_row_outline_level(span, level)
            } else {
                sheet.set_column_outline_level(span, level)
            }
        })
    }

    /// Which side of a group its summary line is on: below the rows, right of the columns.
    #[pyo3(signature = (below = true, right = true))]
    fn set_outline_summary(&self, py: Python<'_>, below: bool, right: bool) -> PyResult<()> {
        self.edit(py, |sheet| sheet.set_outline_summary(below, right))
    }

    /// Takes columns back to the sheet's default width.
    fn reset_column_width(&self, py: Python<'_>, columns: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.reset_column_width(columns))
    }

    /// Sets columns to the width their cells need, in characters; returns {letter: width} in characters of the Mac's 6-pixel digit
    /// (column_dimension reads the Windows one, 7 pixels for Calibri 11).
    ///
    /// `min` and `max` clamp, `rows` (such as "2:100") limits the cells read. A font that is
    /// not measured gives a UserWarning: its widths are an estimate.
    ///
    /// The text is measured with the fonts of the render: the displayed text of each cached value (number format,
    /// rich runs, bold, italic, indent, rotation, the room of a filter button), the longest line of a wrapped one.
    /// Empty cells, hidden rows and cells of a merge across columns are not measured; a column with nothing to
    /// measure, or hidden, stays as it is.
    #[pyo3(signature = (columns, *, min = None, max = None, rows = None))]
    fn autofit_columns<'py>(
        &self,
        py: Python<'py>,
        columns: &str,
        min: Option<f64>,
        max: Option<f64>,
        rows: Option<String>,
    ) -> PyResult<Bound<'py, pyo3::types::PyDict>> {
        let fit = self.edit(py, |sheet| {
            sheet.autofit_columns(columns, oxoffice_xlsx::AutofitOptions { min, max, rows })
        })?;
        let widths = pyo3::types::PyDict::new(py);
        for (column, width) in &fit.widths {
            let letters = oxoffice_xlsx::CellRef::new(0, *column).to_string();
            widths.set_item(
                letters.trim_end_matches(|c: char| c.is_ascii_digit()),
                width,
            )?;
        }
        for font in &fit.substituted {
            warn(
                py,
                &format!("{font} is not measured: its column widths are an estimate"),
            )?;
        }
        Ok(widths)
    }

    /// Fits rows (such as "2:40") to their cells; returns {row number: ht} for the rows given a height.
    fn autofit_rows<'py>(
        &self,
        py: Python<'py>,
        rows: &str,
    ) -> PyResult<Bound<'py, pyo3::types::PyDict>> {
        let fit = self.edit(py, |sheet| sheet.autofit_rows(rows))?;
        let heights = pyo3::types::PyDict::new(py);
        for (row, height) in &fit.heights {
            heights.set_item(row + 1, height)?;
        }
        Ok(heights)
    }

    /// Takes rows back to the height of their font; Excel measures them on open.
    fn reset_row_height(&self, py: Python<'_>, rows: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.reset_row_height(rows))
    }

    /// The width of a column no `col` names, in characters.
    #[getter]
    fn default_column_width(&self, py: Python<'_>) -> PyResult<f64> {
        self.read(py, |sheet| {
            sheet
                .sheet_format()
                .map(|format| format.default_column_width)
        })
    }

    #[setter]
    fn set_default_column_width(&self, py: Python<'_>, width: &Bound<'_, PyAny>) -> PyResult<()> {
        let width = number_argument(width, "width", "characters")?;
        self.edit(py, |sheet| sheet.set_default_column_width(width))
    }

    /// The height of a row no `row` gives one, in points.
    #[getter]
    fn default_row_height(&self, py: Python<'_>) -> PyResult<f64> {
        self.read(py, |sheet| {
            sheet.sheet_format().map(|format| format.default_row_height)
        })
    }

    #[setter]
    fn set_default_row_height(&self, py: Python<'_>, height: &Bound<'_, PyAny>) -> PyResult<()> {
        let height = number_argument(height, "height", "points")?;
        self.edit(py, |sheet| sheet.set_default_row_height(height))
    }

    /// Splits the view in panes that scroll, ``x`` and ``y`` points from the top-left of the window (0 for no split on that axis, not both: ``ValueError``; ``remove_panes`` removes the panes).
    fn split_panes(
        &self,
        py: Python<'_>,
        x: &Bound<'_, PyAny>,
        y: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let (x, y) = (
            number_argument(x, "x", "points")?,
            number_argument(y, "y", "points")?,
        );
        self.edit(py, |sheet| sheet.split_panes(x, y))
    }

    /// Removes the panes, frozen or split.
    fn remove_panes(&self, py: Python<'_>) -> PyResult<()> {
        self.edit(py, |sheet| sheet.remove_panes())
    }

    /// The panes of the first view.
    #[getter]
    fn panes(&self, py: Python<'_>) -> PyResult<Option<PyPanes>> {
        self.read(py, |sheet| {
            sheet.panes().map(|panes| panes.map(PyPanes::from))
        })
    }

    /// Writes ``value`` into ``cell``, keeping its style.
    ///
    /// A number, a ``str`` (stored as text, never as a formula; ``""`` clears), a ``bool``, a ``CellError``, ``None``
    /// (the content cleared), a ``datetime``, ``date``, ``time`` or ``timedelta`` (its serial; a cell shown as
    /// General takes ``yyyy-mm-dd``, ``yyyy-mm-dd hh:mm:ss``, ``hh:mm:ss`` or ``[h]:mm:ss``), or a ``Formula``. A
    /// ``str`` that starts with ``=`` and reads as a formula is stored as text and raises an ``XlsxWarning`` that
    /// points to ``Formula(...)``. A write into a shared formula's range turns the group's other cells into plain
    /// formulas. A date written into a column with no explicit width widens it as Excel does when a date is typed,
    /// so that it shows and not ``#####``; a column with an explicit width (``set_column_width``) is never touched.
    /// Raises ``XlsxError`` for a
    /// cell of an array formula written alone, a value under a merged range but its first cell, a table header
    /// that would no longer name its column, a cell of a pivot table; ``ValueError`` for a value a cell cannot
    /// hold; ``TypeError`` for another type. A refusal changes nothing.
    fn set_value(
        &self,
        py: Python<'_>,
        cell: &Bound<'_, PyAny>,
        value: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let cell = cell_argument(cell)?;
        let input = Inputs::new(py)?.convert(value)?;
        self.edit(py, |sheet| sheet.set_value(&cell, input))
    }

    /// Writes rich text into ``cell``, keeping its style.
    ///
    /// ``runs`` lists the runs: a ``RichRun`` (what ``Cell.runs`` gives, with its colour source, ``family``, ``charset``
    /// and ``scheme``, so ``ws.set_rich_text(c, cell.runs)`` copies rich text), a ``str`` (shown in the cell's font),
    /// or a ``(text, parts)`` pair, ``parts`` a dict of ``bold``, ``italic``, ``strike``, ``underline`` (``True``, or
    /// ``"double"``...), ``vertical_align`` (``"superscript"`` or ``"subscript"``), ``font_name``, ``font_size`` (1 to
    /// 409), ``font_color`` (``"RRGGBB"``), ``family`` (0 to 14), ``charset`` (0 to 255) and ``scheme`` (``"major"``,
    /// ``"minor"``, ``"none"``): ``ws.set_rich_text("A1", ["plain ", ("bold red", {"bold": True, "font_color": "C00000"})])``.
    /// A part a run leaves out is not set. The text goes to the shared strings as one item with runs, reused when
    /// identical; a run without text is dropped, and no text at all clears the cell as ``""`` does. The phonetic
    /// runs of the string the cell held stay when the text is the same. ``set_value`` over a rich cell writes plain
    /// text. A font Excel would not write raises ``ValueError`` (``TypeError`` for an unknown part or another type); a
    /// cell ``set_value`` refuses raises ``XlsxError``. A refusal changes nothing.
    fn set_rich_text(
        &self,
        py: Python<'_>,
        cell: &Bound<'_, PyAny>,
        runs: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let cell = cell_argument(cell)?;
        let runs = rich_text::runs_argument(runs)?;
        self.edit(py, |sheet| sheet.set_rich_text(&cell, runs))
    }

    /// Writes a formula into ``cell``, as Excel displays it after its ``=`` (an ``=`` is accepted).
    ///
    /// ``stored`` takes the form the file stores (``_xlfn.XLOOKUP(...)``); ``spill`` writes a dynamic array
    /// formula that spills from the cell, over a range whose other cells are empty, which Google Sheets takes from
    /// the file: ``True`` for its result's range (``SORT(A2:A10)``), or the most the data can fill
    /// (``UNIQUE(A2:A10)``), when the formula gives it or the calculation sizes it; or the range (``"J2:J5"``).
    /// ``spill=True`` on a formula that gives no size and is not calculated is stored on its cell alone, which
    /// Google Sheets shows as one value: it raises an ``XlsxWarning`` naming the cell, to be written with
    /// ``spill="J2:J5"``. A formula Excel would repair
    /// (``IF(B2>0;1;0)``, ``B2*``, ``IF(1,2,3,4)``) raises ``ValueError``, and so does one that names a sheet the
    /// workbook lacks (``Nope!B2``; ``#REF!`` stays accepted) or writes a sheet name with a space without its quotes
    /// (``Q1 data!B2`` for ``'Q1 data'!B2``); another workbook's sheet (``[1]Sheet1!A1``) is not checked. The names
    /// of functions are not checked. Written without a cached value, the workbook is
    /// calculated on open. A formula whose function is not computed leaves the cell ``None``, or at the value it
    /// held, until Excel calculates (``Workbook.recalculate().skipped`` lists it).
    #[pyo3(signature = (cell, formula, *, stored = false, spill = None))]
    fn set_formula(
        &self,
        py: Python<'_>,
        cell: &Bound<'_, PyAny>,
        formula: &str,
        stored: bool,
        spill: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let cell = cell_argument(cell)?;
        let spill = spill.map(write::spill_argument).transpose()?.flatten();
        let options = oxoffice_xlsx::FormulaOptions { stored, spill };
        self.edit(py, |sheet| sheet.set_formula(&cell, formula, options))
    }

    /// Writes ``rows`` from ``cell`` down and right, each value as ``set_value`` writes it.
    ///
    /// A row shorter than another leaves the cells after it as they are.
    fn write(
        &self,
        py: Python<'_>,
        cell: &Bound<'_, PyAny>,
        rows: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let cell = cell_argument(cell)?;
        if rows.is_instance_of::<pyo3::types::PyString>() {
            return Err(PyTypeError::new_err(
                "rows is a sequence of rows, each a sequence of values",
            ));
        }
        let inputs = Inputs::new(py)?;
        let mut converted = Vec::new();
        for row in rows.try_iter()? {
            let row = row?;
            if row.is_instance_of::<pyo3::types::PyString>() {
                return Err(PyTypeError::new_err(
                    "each row is a sequence of values, not a str",
                ));
            }
            let values = row
                .try_iter()
                .map_err(|_| PyTypeError::new_err("each row is a sequence of values"))?
                .map(|value| inputs.convert(&value?))
                .collect::<PyResult<Vec<_>>>()?;
            converted.push(values);
        }
        self.edit(py, |sheet| sheet.write(&cell, converted))
    }

    /// Clears ``range`` (``"A1:C10"``, ``"B3"``, ``"A:C"``, ``"2:5"``): its contents, its formats, or both.
    ///
    /// The formats of whole columns or rows go from the columns or rows themselves too; on a range, a cell the sheet
    /// does not write under a styled row or column is written with the default format, at most 1,000,000 of them
    /// (``XlsxError`` past that). A whole array formula is removed; part of one raises ``XlsxError``.
    #[pyo3(signature = (range, *, contents = true, formats = false))]
    fn clear(&self, py: Python<'_>, range: &str, contents: bool, formats: bool) -> PyResult<()> {
        let what = match (contents, formats) {
            (true, true) => Clear::All,
            (true, false) => Clear::Contents,
            (false, true) => Clear::Formats,
            (false, false) => return Ok(()),
        };
        self.edit(py, |sheet| sheet.clear(range, what))
    }

    /// Sets the number format code (``"0.00"``, ``"yyyy-mm-dd"``) of every cell of ``range``.
    ///
    /// A code that would add a custom format to a workbook holding 200 raises ``XlsxError``: Excel keeps only the
    /// first 200 to 250, depending on its language, and shows the cells of the others as General.
    fn set_number_format(&self, py: Python<'_>, range: &str, code: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.set_number_format(range, code))
    }

    /// Changes the parts of the style of every cell of ``range`` that are given; ``None`` leaves one as it is.
    ///
    /// Colours are ``"RRGGBB"``; ``fill`` is a solid fill, ``border`` the style of the four sides (``"thin"``,
    /// ``"medium"``, ``"thick"``, ``"double"``, ``"none"``...) and ``border_color`` their colour. One side takes
    /// ``border_left``, ``border_right``, ``border_top``, ``border_bottom`` (and ``border_diagonal``, drawn up
    /// and/or down with ``border_diagonal_up`` / ``border_diagonal_down``), each with its own ``..._color``: a side
    /// no key names keeps what the cell has, a side key wins over ``border`` for that side, ``"none"`` clears a
    /// side. ``border_color`` colours every side the call writes that has no colour of its own; a side written
    /// without a colour is automatic. ``indent`` is 0 to 250 steps (a step is three spaces; on a general alignment
    /// it makes it left, as Excel's Increase Indent does), ``text_rotation`` 0-180 degrees (as the alignment reads
    /// it) or 255 for vertical text, ``reading_order`` 0, 1 or 2, ``shrink_to_fit`` a flag (Excel takes it or
    /// ``wrap_text``: one written on takes the other off, both on is refused). ``border_diagonal="none"`` clears
    /// the directions too. ``font_vertical_align`` is ``"superscript"``, ``"subscript"`` or ``"baseline"`` (neither);
    /// ``locked`` and ``hidden`` are the protection of the cell, which counts once the sheet is protected.
    ///
    /// Parts go back to their default: ``fill="none"`` takes the fill away, ``font_color="auto"`` puts Excel's
    /// automatic colour back, and ``reset`` is a list of whole parts (``"font"``, ``"fill"``, ``"border"``,
    /// ``"alignment"``, ``"protection"``, ``"number_format"``) put back to what the workbook's first cell format says (the
    /// default of a cell without style, which ``clear(formats=True)`` gives back) before the other keys of the call
    /// are written, so
    /// ``reset=["alignment"], horizontal="center"`` replaces the alignment. The cell's named style stays. A
    /// conditional format takes none of these. Identical style records
    /// are reused, others appended. Whole columns (``"A:C"``) or rows (``"2:5"``) take the style themselves, so a cell typed later takes
    /// it; a range of cells writes at most 1,000,000 of them, whole rows at most 100,000 rows (``XlsxError`` past
    /// either).
    #[pyo3(signature = (
        range, *, bold = None, italic = None, underline = None, strike = None,
        font_name = None, font_size = None, font_color = None, fill = None,
        border = None, border_color = None, border_left = None, border_right = None,
        border_top = None, border_bottom = None, border_diagonal = None,
        border_left_color = None, border_right_color = None, border_top_color = None,
        border_bottom_color = None, border_diagonal_color = None,
        border_diagonal_up = None, border_diagonal_down = None,
        horizontal = None, vertical = None, wrap_text = None, shrink_to_fit = None,
        indent = None, text_rotation = None, reading_order = None, number_format = None,
        font_vertical_align = None, locked = None, hidden = None, reset = None
    ))]
    #[allow(clippy::too_many_arguments)]
    fn set_style(
        &self,
        py: Python<'_>,
        range: &str,
        bold: Option<bool>,
        italic: Option<bool>,
        underline: Option<bool>,
        strike: Option<bool>,
        font_name: Option<String>,
        font_size: Option<&Bound<'_, PyAny>>,
        font_color: Option<String>,
        fill: Option<String>,
        border: Option<String>,
        border_color: Option<String>,
        border_left: Option<String>,
        border_right: Option<String>,
        border_top: Option<String>,
        border_bottom: Option<String>,
        border_diagonal: Option<String>,
        border_left_color: Option<String>,
        border_right_color: Option<String>,
        border_top_color: Option<String>,
        border_bottom_color: Option<String>,
        border_diagonal_color: Option<String>,
        border_diagonal_up: Option<bool>,
        border_diagonal_down: Option<bool>,
        horizontal: Option<String>,
        vertical: Option<String>,
        wrap_text: Option<bool>,
        shrink_to_fit: Option<bool>,
        indent: Option<i64>,
        text_rotation: Option<i64>,
        reading_order: Option<i64>,
        number_format: Option<String>,
        font_vertical_align: Option<String>,
        locked: Option<bool>,
        hidden: Option<bool>,
        reset: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let reset = reset.map(style_parts).transpose()?.unwrap_or_default();
        let font_size = font_size
            .map(|size| number_argument(size, "font_size", "points"))
            .transpose()?;
        // The range of each is the style's own message.
        let whole = |name: &str, value: Option<i64>| -> PyResult<Option<u32>> {
            value
                .map(|value| match u32::try_from(value) {
                    Ok(value) => Ok(value),
                    Err(_) if value < 0 => Err(PyValueError::new_err(format!(
                        "{name} is a whole number from 0, not {value}"
                    ))),
                    Err(_) => Ok(u32::MAX),
                })
                .transpose()
        };
        let (indent, text_rotation, reading_order) = (
            whole("indent", indent)?,
            whole("text_rotation", text_rotation)?,
            whole("reading_order", reading_order)?,
        );
        let patch = StylePatch {
            bold,
            italic,
            underline,
            strike,
            font_name,
            font_size,
            font_color,
            fill,
            border,
            border_color,
            border_left,
            border_right,
            border_top,
            border_bottom,
            border_diagonal,
            border_left_color,
            border_right_color,
            border_top_color,
            border_bottom_color,
            border_diagonal_color,
            border_diagonal_up,
            border_diagonal_down,
            horizontal,
            vertical,
            wrap_text,
            shrink_to_fit,
            indent,
            text_rotation,
            reading_order,
            number_format,
            font_vertical_align,
            locked,
            hidden,
            reset,
        };
        self.edit(py, |sheet| sheet.set_style(range, &patch))
    }

    /// Gives every cell of ``to_range`` the whole style of ``from_cell``.
    ///
    /// ``from_cell`` is one cell, ``"A1"`` (this sheet), or ``"Template!A1"`` / ``"'My Sheet'!A1"`` for a cell of
    /// another sheet of this workbook: every cell of ``to_range`` takes its style, and ``to_range`` is a range, whole
    /// columns or rows as ``set_style`` takes them. It is also a range, ``"A5:H5"`` or ``"Template!A5:H9"``: then
    /// ``to_range`` is a range of the same shape or a whole multiple of it in each direction
    /// (``ws.copy_style("A5:H5", "A20:H22")``) and each target cell takes the style of the source cell at the same
    /// offset, the pattern tiling as Excel's paste of formats does; any other shape, whole rows or columns as a
    /// range source, and whole rows or columns as the target of a range source raise ``XlsxError`` (``ValueError``)
    /// naming both shapes. Source and target may overlap: the result is the source as it was before the call.
    ///
    /// The cells point at the source's style record, so its number format, font, fill, border, alignment,
    /// protection, quote prefix and named cell style all come along and no record is added; a source cell the
    /// sheet does not write gives its row's or its column's style. Values are not touched, nor are merged ranges and
    /// conditional formats, which are not part of a cell's style. A cell of another workbook
    /// (``"[Book.xlsx]Sheet1!A1"``) raises ``XlsxError``: a style is copied inside one workbook. At most 1,000,000
    /// cells at once.
    fn copy_style(
        &self,
        py: Python<'_>,
        from_cell: &Bound<'_, PyAny>,
        to_range: &str,
    ) -> PyResult<()> {
        let from = cell_argument(from_cell)?;
        self.edit(py, |sheet| sheet.copy_style(&from, to_range))
    }

    /// Writes a CSV from the cell ``at``: ``source`` is a ``str`` (the CSV text itself), ``bytes`` (its UTF-8) or a
    /// ``pathlib.Path`` (the file that holds it).
    ///
    /// A file is a ``pathlib.Path``: a one-line ``str`` that names an existing file or folder, or that ends in
    /// ``.csv``, ``.tsv`` or ``.txt`` and holds no ``,`` (a file name, maybe mistyped), raises ``ValueError`` asking
    /// for the ``Path``, so that a path is never written as a cell. One line of CSV text (``"a,b"``) is read.
    ///
    /// The rectangle it covers is written, an empty field clearing its cell. With ``infer``, a field is a number
    /// (digits with an optional ``-``, fraction and exponent: no ``+``, no bare ``.5``, no leading zero, at most 15
    /// significant digits), ``true`` / ``false`` in any case, a date ``YYYY-MM-DD`` with a time or not, else a str (a
    /// leading ``=`` included); without, every field is a str.
    #[pyo3(signature = (source, *, at = None, infer = true))]
    fn import_csv(
        &self,
        py: Python<'_>,
        source: &Bound<'_, PyAny>,
        at: Option<&Bound<'_, PyAny>>,
        infer: bool,
    ) -> PyResult<()> {
        let at = match at {
            Some(at) => cell_argument(at)?,
            None => "A1".to_owned(),
        };
        let bytes: Vec<u8> = if let Ok(text) = source.cast::<pyo3::types::PyString>() {
            let text = text.to_str()?;
            if let Some(what) = names_a_file(text) {
                return Err(PyValueError::new_err(format!(
                    "{text:?} {what}, and a str is read as the CSV text itself: \
                     pass pathlib.Path({text:?}) to read the file"
                )));
            }
            text.as_bytes().to_vec()
        } else if let Ok(bytes) = source.cast::<PyBytes>() {
            bytes.as_bytes().to_vec()
        } else if let Ok(path) = source.extract::<PathBuf>() {
            std::fs::read(&path).map_err(|error| {
                oxoffice_py_support::public_error(
                    py,
                    MODULE,
                    "PackageError",
                    format!("{}: {error}", path.display()),
                )
            })?
        } else {
            return Err(PyTypeError::new_err(
                "source is the CSV as a str, its UTF-8 bytes, or the path of its file",
            ));
        };
        self.edit(py, |sheet| {
            sheet.import_csv(&at, &bytes, CsvImport { infer })
        })
    }

    /// The smallest range holding every cell with a value or a formula (``"A1:F16"``), ``None`` for none.
    ///
    /// Read once. A chartsheet, dialogsheet or macrosheet has none, no merges and no comments; a read of its cells
    /// (``cell``, ``values``, ``cells``, ``to_csv``) raises ``XlsxError``.
    #[getter]
    fn used_range(&self, py: Python<'_>) -> PyResult<Option<String>> {
        self.read(py, |sheet| {
            sheet
                .used_range()
                .map(|range| range.map(|range| range.to_string()))
        })
    }

    /// The smallest range holding every cell with a value, a formula or a style of its own (``"A1:F16"``).
    ///
    /// As Excel's ``UsedRange`` and openpyxl's ``dimensions`` read a sheet: a bordered empty table body is in it.
    /// ``used_range`` stays the range of the values. ``None`` for a sheet without such a cell. Not stored: read at
    /// each call.
    #[getter]
    fn used_range_including_styled(&self, py: Python<'_>) -> PyResult<Option<String>> {
        self.read(py, |sheet| {
            sheet
                .used_range_including_styled()
                .map(|range| range.map(|range| range.to_string()))
        })
    }

    /// The cell at an A1 reference (``"B3"``) or a 0-based ``(row, column)``.
    ///
    /// A cell the sheet does not write reads as empty. A chartsheet, dialogsheet or macrosheet raises
    /// ``XlsxError``; a reference that names no cell ``ValueError``, a position outside the sheet
    /// ``IndexError``.
    fn cell(&self, py: Python<'_>, cell: &Bound<'_, PyAny>) -> PyResult<PyCell> {
        if let Ok(reference) = cell.extract::<String>() {
            return self.read(py, |sheet| sheet.cell(&reference).map(PyCell::from));
        }
        let Ok((row, column)) = cell.extract::<(i64, i64)>() else {
            return Err(PyTypeError::new_err(
                "a cell is an A1 reference such as \"B3\" or a 0-based (row, column)",
            ));
        };
        if !(0..MAX_ROWS).contains(&row) || !(0..MAX_COLUMNS).contains(&column) {
            return Err(PyIndexError::new_err(format!(
                "({row}, {column}) is outside the sheet"
            )));
        }
        let (row, column) = (row as u32, column as u32);
        self.read(py, |sheet| sheet.cell_at(row, column).map(PyCell::from))
    }

    /// The values of ``range``, one list per row, in one native call.
    ///
    /// ``range`` is ``"A1:C10"``, ``"B3"``, whole columns ``"A:C"`` or rows ``"2:5"`` (clipped to the used
    /// range). Numbers are ``float`` (dates too: serial days), errors ``CellError``, an empty cell ``None``.
    /// With ``text``, the displayed texts, ``""`` for an empty cell.
    #[pyo3(signature = (range, text = false))]
    fn values<'py>(
        &self,
        py: Python<'py>,
        range: &str,
        text: bool,
    ) -> PyResult<Bound<'py, PyList>> {
        if text {
            let rows = self.read(py, |sheet| displayed_texts(sheet, range))?;
            return PyList::new(py, rows);
        }
        let rows = self.read(py, |sheet| sheet.values(range))?;
        let values = Values::new(py)?;
        let list = PyList::empty(py);
        for row in &rows {
            let converted = row
                .iter()
                .map(|value| values.convert(value))
                .collect::<PyResult<Vec<_>>>()?;
            list.append(PyList::new(py, converted)?)?;
        }
        Ok(list)
    }

    /// The cells of ``range`` that hold a value or a formula, row by row.
    ///
    /// With ``include_styled``, the cells the sheet writes with a style of its own and no value too (a bordered
    /// empty table body), and whole columns or rows are clipped to ``used_range_including_styled``. A cell the
    /// sheet does not write is never listed, even under a styled row or column: the style of a whole row or column
    /// is in ``row_dimensions`` and ``column_dimensions``.
    #[pyo3(signature = (range, include_styled = false))]
    fn cells(&self, py: Python<'_>, range: &str, include_styled: bool) -> PyResult<Vec<PyCell>> {
        self.read(py, |sheet| {
            let cells = if include_styled {
                sheet.cells_including_styled(range)
            } else {
                sheet.cells(range)
            };
            cells.map(|cells| cells.into_iter().map(PyCell::from).collect())
        })
    }

    /// The merged ranges, ``["A1:J1", ...]``.
    #[getter]
    fn merged_ranges(&self, py: Python<'_>) -> PyResult<Vec<String>> {
        self.read(py, |sheet| {
            sheet
                .merged_ranges()
                .map(|ranges| ranges.iter().map(ToString::to_string).collect())
        })
    }

    /// What the sheet says about the columns and rows it does not name: default width and height, whether
    /// unwritten rows are hidden, the deepest outline levels.
    #[getter]
    fn sheet_format(&self, py: Python<'_>) -> PyResult<PySheetFormat> {
        self.read(py, |sheet| {
            sheet
                .sheet_format()
                .map(|format| PySheetFormat::from(&format))
        })
    }

    /// The ``col`` runs the sheet writes, in order. Widths are characters, as ``set_column_width`` takes them;
    /// nothing is measured in pixels.
    #[getter]
    fn column_dimensions(&self, py: Python<'_>) -> PyResult<Vec<PyColumnDimension>> {
        self.read(py, |sheet| {
            sheet
                .column_dimensions()
                .map(|columns| columns.iter().map(PyColumnDimension::from).collect())
        })
    }

    /// The columns ``columns`` names (``"B"`` or ``"A:C"``). A column no run names reads as unwritten (width
    /// ``None``). Columns that do not read alike raise.
    fn column_dimension(&self, py: Python<'_>, columns: &str) -> PyResult<PyColumnDimension> {
        self.read(py, |sheet| {
            sheet
                .column_dimension(columns)
                .map(|column| PyColumnDimension::from(&column))
        })
    }

    /// The rows the sheet writes with a height, a state, an outline level or a style of their own, by row.
    #[getter]
    fn row_dimensions(&self, py: Python<'_>) -> PyResult<Vec<PyRowDimension>> {
        self.read(py, |sheet| {
            sheet
                .row_dimensions()
                .map(|rows| rows.iter().map(PyRowDimension::from).collect())
        })
    }

    /// The rows ``rows`` names (``"3"`` or ``"2:5"``, 1-based labels), in points; ``.row`` and ``.last`` of the result
    /// are 0-based. A row of a ``zero_height`` sheet that is not written reads hidden. Rows that do not read alike
    /// raise.
    fn row_dimension(&self, py: Python<'_>, rows: &str) -> PyResult<PyRowDimension> {
        self.read(py, |sheet| {
            sheet
                .row_dimension(rows)
                .map(|row| PyRowDimension::from(&row))
        })
    }

    /// The hidden rows, in order, each with who hid it: ``"manual"`` (by hand or a collapsed group: ``SUBTOTAL``
    /// 1-11 count it) or ``"filter"`` (under a filter with a criterion: no ``SUBTOTAL`` counts it).
    #[getter]
    fn hidden_rows(&self, py: Python<'_>) -> PyResult<Vec<PyHiddenRow>> {
        self.read(py, |sheet| {
            sheet
                .hidden_rows()
                .map(|rows| rows.iter().map(PyHiddenRow::from).collect())
        })
    }

    /// The notes and comment threads, by cell, row by row. A note in the text form Google Sheets saves a thread in
    /// is that thread. Who wrote a thread typed in Excel is lost once Google saved it: its authors are ``None``.
    #[getter]
    fn comments(&self, py: Python<'_>) -> PyResult<Vec<PyComment>> {
        self.read(py, |sheet| {
            sheet
                .comments()
                .map(|comments| comments.iter().map(PyComment::from).collect())
        })
    }

    /// The page setup: margins, paper, scale, header and footer, breaks, print area and titles.
    #[getter]
    fn page_setup(&self, py: Python<'_>) -> PyResult<PyPageSetup> {
        self.read(py, |sheet| {
            sheet.page_setup().map(|setup| PyPageSetup::from(&setup))
        })
    }

    /// The sheet as CSV, from A1 to the end of the used range, CRLF line ends, RFC 4180 quoting.
    ///
    /// The displayed texts (what Excel's CSV export writes), or the stored values with ``raw`` (the
    /// shortest number, dates as serials, ``TRUE`` / ``FALSE``, error codes). ``bom`` starts the text with
    /// a byte order mark.
    #[pyo3(signature = (*, raw = false, delimiter = ",", bom = false))]
    fn to_csv(&self, py: Python<'_>, raw: bool, delimiter: &str, bom: bool) -> PyResult<String> {
        let mut characters = delimiter.chars();
        let delimiter = match (characters.next(), characters.next()) {
            (Some(character), None) if !matches!(character, '"' | '\r' | '\n') => character,
            _ => {
                return Err(PyValueError::new_err(format!(
                    "delimiter is one character other than a quote or a line break, not {delimiter:?}"
                )));
            }
        };
        let options = CsvOptions {
            delimiter,
            raw,
            bom,
        };
        self.read(py, |sheet| sheet.to_csv(&options))
    }

    /// Puts an autofilter on ``range`` (``"A1:F20"``): its first row is the header, no row is hidden. A sheet that
    /// has a filter, a range that meets a table or a merge over several rows of its body raises ``XlsxError``.
    fn set_autofilter(&self, py: Python<'_>, range: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.set_autofilter(range))
    }

    /// The autofilter of the sheet, or of the table ``table``, with the criteria of its columns; ``None`` when
    /// there is none. A filter of another kind (top 10, average, colour, icon, date) reads as ``Other``.
    #[pyo3(signature = (table = None))]
    fn autofilter(
        &self,
        py: Python<'_>,
        table: Option<String>,
    ) -> PyResult<Option<filter::PyAutoFilter>> {
        let found = self.read(py, |sheet| {
            sheet.autofilter(table.as_deref().map_or(Target::Sheet, Target::Table))
        })?;
        found.map(|found| filter::snapshot(py, &found)).transpose()
    }

    /// Filters ``column`` (``"C"``, or ``("header", "Amount")``) and hides the body rows that do not pass every
    /// criterion; a row a collapsed group keeps hidden stays hidden. Values not known to be current are calculated
    /// first; a formula in the column that cannot be (a function not computed yet, ``calculation`` ``"manual"``), or
    /// a column that holds a filter of another kind, raises ``XlsxError``, naming it.
    #[pyo3(signature = (column, criterion, *, table = None))]
    fn set_filter(
        &self,
        py: Python<'_>,
        column: &Bound<'_, PyAny>,
        criterion: &Bound<'_, PyAny>,
        table: Option<String>,
    ) -> PyResult<filter::PyFilterOutcome> {
        let column = filter::Column::of(column)?;
        let criterion = filter::criterion_of(criterion)?;
        let target = table.as_deref().map_or(Target::Sheet, Target::Table);
        self.edit(py, |sheet| {
            sheet.set_filter(target, column.col(), criterion)
        })
        .map(Into::into)
    }

    /// Takes the criterion off a column, or off every column, and applies what remains.
    #[pyo3(signature = (column = None, *, table = None))]
    fn clear_filter(
        &self,
        py: Python<'_>,
        column: Option<&Bound<'_, PyAny>>,
        table: Option<String>,
    ) -> PyResult<filter::PyFilterOutcome> {
        let column = column.map(filter::Column::of).transpose()?;
        let target = table.as_deref().map_or(Target::Sheet, Target::Table);
        self.edit(py, |sheet| {
            sheet.clear_filter(target, column.as_ref().map(filter::Column::col))
        })
        .map(Into::into)
    }

    /// Applies the filter again: the rows that pass show, the others hide. Editing a cell does not.
    #[pyo3(signature = (table = None))]
    fn reapply_filter(
        &self,
        py: Python<'_>,
        table: Option<String>,
    ) -> PyResult<filter::PyFilterOutcome> {
        let target = table.as_deref().map_or(Target::Sheet, Target::Table);
        self.edit(py, |sheet| sheet.reapply_filter(target))
            .map(Into::into)
    }

    /// Removes the filter and shows its rows (a collapsed group stays collapsed).
    #[pyo3(signature = (table = None))]
    fn remove_autofilter(
        &self,
        py: Python<'_>,
        table: Option<String>,
    ) -> PyResult<filter::PyFilterOutcome> {
        let target = table.as_deref().map_or(Target::Sheet, Target::Table);
        self.edit(py, |sheet| sheet.remove_autofilter(target))
            .map(Into::into)
    }

    /// Sorts the rows of ``range`` (exactly that range, never widened), of the sheet's filter (``filter=True``) or
    /// of the table ``table``, by the keys ``by`` (the main one first): ``"C"``, ``("C", "desc")``,
    /// ``("header", "Amount")`` or ``("header", "Amount", "desc")`` (one key, or a list of them). ``header`` says that the first row of a range is
    /// a header; a filter and a table always have one. Numbers come first, then text, then booleans, then errors,
    /// blanks last (the reverse but the blanks when descending); equal rows keep their order, and ``case_sensitive``
    /// puts lower case first at equal letters. The cells of a row move with their formulas written as if copied,
    /// their styles, notes and links; a row keeps its height and visibility; rows a filter hides do not move. A key
    /// outside the block or twice, a merge, an array formula or a pivot table in the block and a range that cuts a
    /// table raise ``XlsxError``, and nothing changes. Values not known to be current are calculated first; a key
    /// formula that cannot be calculated (a function not computed yet, ``calculation`` ``"manual"``) is refused the
    /// same way.
    #[pyo3(signature = (range = None, *, by, header = false, case_sensitive = false, table = None, filter = false))]
    #[allow(clippy::too_many_arguments)]
    fn sort(
        &self,
        py: Python<'_>,
        range: Option<String>,
        by: &Bound<'_, PyAny>,
        header: bool,
        case_sensitive: bool,
        table: Option<String>,
        filter: bool,
    ) -> PyResult<sort::PySortOutcome> {
        // A str or a tuple is one key, any other iterable (a list) holds several.
        let keys = if by.is_instance_of::<pyo3::types::PyString>()
            || by.is_instance_of::<pyo3::types::PyTuple>()
        {
            vec![sort::key_of(by)?]
        } else {
            by.try_iter()?
                .map(|key| sort::key_of(&key?))
                .collect::<PyResult<Vec<_>>>()?
        };
        let spec = oxoffice_xlsx::SortSpec {
            keys,
            header,
            case_sensitive,
        };
        let target = match (&range, &table, filter) {
            (Some(range), None, false) => Target::Range(range),
            (None, Some(table), false) => Target::Table(table),
            (None, None, true) => Target::Sheet,
            _ => {
                return Err(pyo3::exceptions::PyValueError::new_err(
                    "sort a range, a table (table=...) or the sheet's filter (filter=True): one of them",
                ));
            }
        };
        self.edit(py, |sheet| sheet.sort(target, &spec))
            .map(Into::into)
    }

    /// The tables of the sheet.
    ///
    /// The list is read at each access: read it again after an edit.
    #[getter]
    fn tables(&self, py: Python<'_>) -> PyResult<Vec<objects::PyTable>> {
        self.with(py, |sheet| sheet.tables().iter().map(Into::into).collect())
    }

    /// Makes a table of ``range``: its first row holds the name of each column, with the filter buttons.
    ///
    /// Each header cell is a plain text, not empty, unique in any case; the cells are not changed. ``style`` is
    /// a table style (``TableStyleMedium2`` by default, ``TableStyleLight1`` to 21, ``Medium1`` to 28,
    /// ``Dark1`` to 11, or one the workbook defines). ``totals_row`` adds the totals row under the range.
    /// Raises ``XlsxError`` for a header that is empty, not text or repeated, a name a table or a defined name
    /// has, and a range that meets another table, a merged range, an array formula or the sheet's own filter.
    #[pyo3(signature = (
        name, range, *, style = None, totals_row = false, first_column = false,
        last_column = false, row_stripes = true, column_stripes = false
    ))]
    #[allow(clippy::too_many_arguments)]
    fn add_table(
        &self,
        py: Python<'_>,
        name: &str,
        range: &str,
        style: Option<String>,
        totals_row: bool,
        first_column: bool,
        last_column: bool,
        row_stripes: bool,
        column_stripes: bool,
    ) -> PyResult<()> {
        let options = objects::table_options(
            style,
            totals_row,
            first_column,
            last_column,
            row_stripes,
            column_stripes,
        );
        self.edit(py, |sheet| sheet.add_table(name, range, options))
    }

    /// Gives the table the cells of ``range``, which starts where the table does.
    ///
    /// A column added takes the text of its header cell, or ``Column1``...; a row added takes the formula of each
    /// calculated column; a column taken off drops its column, and the formulas that named it read ``#REF!``;
    /// cells that leave the table keep their content. A table with a totals row is refused.
    fn resize_table(&self, py: Python<'_>, name: &str, range: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.resize_table(name, range))
    }

    /// Renames the table; every formula that names it follows.
    fn rename_table(&self, py: Python<'_>, old: &str, new: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.rename_table(old, new))
    }

    /// Renames a column: its header cell, the column and every structured reference to it (cells, calculated
    /// columns, names, conditional formats, validations, charts).
    fn rename_table_column(
        &self,
        py: Python<'_>,
        table: &str,
        old: &str,
        new: &str,
    ) -> PyResult<()> {
        self.edit(py, |sheet| sheet.rename_table_column(table, old, new))
    }

    /// Gives the table a style, or none with ``None``.
    fn set_table_style(&self, py: Python<'_>, name: &str, style: Option<&str>) -> PyResult<()> {
        self.edit(py, |sheet| sheet.set_table_style(name, style))
    }

    /// Turns the totals row on (written under the table: ``Total`` in the first column, a ``SUBTOTAL`` in the
    /// last, a sum of numbers or else a count) or off (the row is cleared). The row under the table must be free.
    #[pyo3(signature = (name, on = true))]
    fn set_totals_row(&self, py: Python<'_>, name: &str, on: bool) -> PyResult<()> {
        self.edit(py, |sheet| sheet.set_totals_row(name, on))
    }

    /// Chooses what the totals row of ``table`` shows under ``column``: ``"none"``, ``"sum"``, ``"average"``,
    /// ``"count"``, ``"countNums"``, ``"max"``, ``"min"``, ``"stdDev"``, ``"var"`` (the ``SUBTOTAL`` Excel writes),
    /// or a formula that starts with ``=``. The table needs its totals row; the column's label is replaced.
    fn set_table_total(
        &self,
        py: Python<'_>,
        table: &str,
        column: &str,
        function: &str,
    ) -> PyResult<()> {
        self.edit(py, |sheet| {
            let total = oxoffice_xlsx::TableTotal::parse(function)?;
            sheet.set_table_total(table, column, &total)
        })
    }

    /// Puts a note on ``cell`` (text only, in the font Excel gives notes, hidden until hovered). A cell that holds
    /// a note has its text replaced; one that holds a thread is refused. ``width`` and ``height`` (points, both or
    /// neither) size its box, as ``set_note_size`` does; Excel's default box is 108 by 59.25 points. An empty text,
    /// one over 32,767 characters and a thread on the cell raise ``XlsxError``. Google Sheets shows a note of an
    /// ``.xlsx`` it did not convert as a comment; for a discussion, use ``add_thread``.
    #[pyo3(signature = (cell, author, text, *, width = None, height = None))]
    fn add_note(
        &self,
        py: Python<'_>,
        cell: &Bound<'_, PyAny>,
        author: &str,
        text: &str,
        width: Option<f64>,
        height: Option<f64>,
    ) -> PyResult<()> {
        let cell = cell_argument(cell)?;
        let size = note_size(width, height)?;
        self.edit(py, |sheet| {
            sheet.add_note(&cell, author, text)?;
            size.map_or(Ok(()), |(width, height)| {
                sheet.set_note_size(&cell, width, height)
            })
        })
    }

    /// Starts a comment thread, with a person for ``author`` and the note copy that older Excel and Google Sheets
    /// read. ``at`` dates it, in UTC: a ``datetime`` with a time zone is converted, one without is taken as UTC; a string, as ``Comment.date`` gives, is read as ISO 8601.
    /// Without ``at`` the clock is read, so only a call that passes it writes the same bytes twice. ``width`` and
    /// ``height`` size the box of the note copy, as for ``add_note``.
    ///
    /// Excel shows the thread. Google Sheets, on an ``.xlsx`` it did not convert, shows the copy, whose text is
    /// written so that it reads the authors, the dates and the replies. When Excel saves the file it writes its own
    /// notice in every copy, and when Google saves it, it replaces every thread by a note: see the limitation
    /// ``xlsx-threads-google-sheets``.
    #[pyo3(signature = (cell, author, text, at = None, *, width = None, height = None))]
    #[allow(clippy::too_many_arguments)]
    fn add_thread(
        &self,
        py: Python<'_>,
        cell: &Bound<'_, PyAny>,
        author: &str,
        text: &str,
        at: Option<&Bound<'_, PyAny>>,
        width: Option<f64>,
        height: Option<f64>,
    ) -> PyResult<()> {
        let (cell, at) = (cell_argument(cell)?, datetime_argument(at)?);
        let size = note_size(width, height)?;
        self.edit(py, |sheet| {
            sheet.add_thread(&cell, author, text, at)?;
            size.map_or(Ok(()), |(width, height)| {
                sheet.set_note_size(&cell, width, height)
            })
        })
    }

    /// Sizes the box of the note on ``cell`` (a note, or a thread's note copy): ``width`` and ``height`` in
    /// points, from above 0 to 4000. The box keeps its top-left corner; its anchor, which Excel draws it from, is
    /// measured on the sheet's column widths and row heights. A size out of range raises ``ValueError``, a cell with
    /// no note ``XlsxError``.
    fn set_note_size(
        &self,
        py: Python<'_>,
        cell: &Bound<'_, PyAny>,
        width: f64,
        height: f64,
    ) -> PyResult<()> {
        let cell = cell_argument(cell)?;
        self.edit(py, |sheet| sheet.set_note_size(&cell, width, height))
    }

    /// Adds a reply to the thread on ``cell``; ``at`` as in ``add_thread``. A thread that Google Sheets saved as a
    /// note becomes a thread of Excel again, as it does when it is edited, resolved or loses a reply;
    /// ``Workbook.repair_threads`` does it for every thread.
    #[pyo3(signature = (cell, author, text, at = None))]
    fn reply(
        &self,
        py: Python<'_>,
        cell: &Bound<'_, PyAny>,
        author: &str,
        text: &str,
        at: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let (cell, at) = (cell_argument(cell)?, datetime_argument(at)?);
        self.edit(py, |sheet| sheet.reply(&cell, author, text, at))
    }

    /// Changes the text of the note on ``cell``, or of the first comment of its thread (the replies stay).
    fn edit_comment(&self, py: Python<'_>, cell: &Bound<'_, PyAny>, text: &str) -> PyResult<()> {
        let cell = cell_argument(cell)?;
        self.edit(py, |sheet| sheet.edit_comment(&cell, text))
    }

    /// Resolves the thread on ``cell``, or reopens it.
    #[pyo3(signature = (cell, resolved = true))]
    fn resolve(&self, py: Python<'_>, cell: &Bound<'_, PyAny>, resolved: bool) -> PyResult<()> {
        let cell = cell_argument(cell)?;
        self.edit(py, |sheet| sheet.resolve(&cell, resolved))
    }

    /// Removes the note on ``cell``, or the thread with its replies, its note copy and its shape.
    fn remove_comment(&self, py: Python<'_>, cell: &Bound<'_, PyAny>) -> PyResult<()> {
        let cell = cell_argument(cell)?;
        self.edit(py, |sheet| sheet.remove_comment(&cell))
    }

    /// Removes reply ``index`` (from 0, by date) of the thread on ``cell``.
    fn remove_reply(&self, py: Python<'_>, cell: &Bound<'_, PyAny>, index: usize) -> PyResult<()> {
        let cell = cell_argument(cell)?;
        self.edit(py, |sheet| sheet.remove_reply(&cell, index))
    }

    /// Removes the table: its cells stay, and the formulas that named it read the cells (``Sales[Qty]`` is
    /// ``$B$2:$B$4``), as Convert to Range does, but the table's banding and header look is not baked into the cells.
    fn remove_table(&self, py: Python<'_>, name: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.remove_table(name))
    }

    /// The data validation rules of the sheet.
    ///
    /// The list is read at each access: read it again after an edit.
    #[getter]
    fn validations(&self, py: Python<'_>) -> PyResult<Vec<objects::PyValidation>> {
        self.with(py, |sheet| {
            sheet.validations().iter().map(Into::into).collect()
        })
    }

    /// Makes a validation rule over the cells of ``range`` (``"B2:B10"``, ``"B2:B4 B8:B10"``).
    ///
    /// ``between`` gives the two bounds of ``between``; else ``operator`` (``between``, ``notBetween``, ``equal``,
    /// ``notEqual``, ``lessThan``, ``lessThanOrEqual``, ``greaterThan``, ``greaterThanOrEqual``) and ``value``
    /// (``value2``). A value is a number, a date (``"2026-01-01"``), a time, or a formula after ``=``
    /// (``"=TODAY()"``); a list is ``"a,b,c"`` (at most 255 characters) or ``"=$D$1:$D$5"``; a custom rule is a
    /// formula. A rule over exactly the cells of an existing one replaces it; one that only shares some of them
    /// raises ``XlsxError`` (remove the old one first). Titles are at most 32 characters, messages 255. A formula
    /// that names a sheet the workbook lacks, or a spaced sheet name without its quotes, raises ``ValueError``.
    #[pyo3(signature = (
        range, r#type, *, operator = None, value = None, value2 = None, between = None,
        allow_blank = true, dropdown = true, show_input = true, show_error = true,
        error_style = "stop".to_owned(), input_title = None, input_message = None,
        error_title = None, error_message = None
    ))]
    #[allow(clippy::too_many_arguments)]
    fn set_validation(
        &self,
        py: Python<'_>,
        range: &str,
        r#type: String,
        operator: Option<String>,
        value: Option<&Bound<'_, PyAny>>,
        value2: Option<&Bound<'_, PyAny>>,
        between: Option<(Bound<'_, PyAny>, Bound<'_, PyAny>)>,
        allow_blank: bool,
        dropdown: bool,
        show_input: bool,
        show_error: bool,
        error_style: String,
        input_title: Option<String>,
        input_message: Option<String>,
        error_title: Option<String>,
        error_message: Option<String>,
    ) -> PyResult<()> {
        let rule = objects::ValidationArgs {
            kind: r#type,
            operator,
            value: value.map(|v| objects::value_text(v, "value")).transpose()?,
            value2: value2
                .map(|v| objects::value_text(v, "value2"))
                .transpose()?,
            between: between
                .map(|(a, b)| {
                    Ok::<_, PyErr>((
                        objects::value_text(&a, "between")?,
                        objects::value_text(&b, "between")?,
                    ))
                })
                .transpose()?,
            allow_blank,
            dropdown,
            show_input,
            show_error,
            error_style,
            input_title,
            input_message,
            error_title,
            error_message,
        }
        .build()?;
        self.edit(py, |sheet| sheet.set_validation(range, rule))
    }

    /// Removes the validation of exactly the cells of ``range``.
    fn remove_validation(&self, py: Python<'_>, range: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.remove_validation(range))
    }

    /// The hyperlinks of the sheet, in the order of the file.
    #[getter]
    fn hyperlinks(&self, py: Python<'_>) -> PyResult<Vec<hyperlink::PyHyperlink>> {
        self.read(py, |sheet| {
            sheet
                .hyperlinks()
                .map(|links| links.iter().map(Into::into).collect())
        })
    }

    /// Makes a hyperlink over the cells of ``range`` (a cell, or a rectangle such as a merged area).
    ///
    /// ``target`` is an address outside the workbook, written as the file stores it (``"https://..."``,
    /// ``"mailto:ann@example.org"``, a file; no scheme is added), kept in a relationship of the sheet that a
    /// replaced or removed link takes with it. ``location`` is a place of the workbook (``"Sheet2!A1"``,
    /// ``"'My Sheet'!B2:C3"``, a defined name; a target of ``"#Sheet2!A1"`` is one too), or with a ``target`` a place
    /// in the other file. ``tooltip`` is at most 255 characters. A link over exactly these cells is replaced; one
    /// that shares only some of them, a location that names a sheet the workbook lacks, and a link that leads
    /// nowhere raise ``XlsxError``. The cells' values and styles stay as they are: set the text and the look of a
    /// link yourself.
    #[pyo3(signature = (range, target = None, *, location = None, tooltip = None, display = None))]
    fn set_hyperlink(
        &self,
        py: Python<'_>,
        range: &str,
        target: Option<String>,
        location: Option<String>,
        tooltip: Option<String>,
        display: Option<String>,
    ) -> PyResult<()> {
        let link = oxoffice_xlsx::Hyperlink {
            range: String::new(),
            target,
            location,
            tooltip,
            display,
        };
        self.edit(py, |sheet| sheet.set_hyperlink(range, link))
    }

    /// Removes the hyperlinks that lie within the cells of ``range``; one that reaches beyond them, or none,
    /// raises ``XlsxError``.
    fn remove_hyperlink(&self, py: Python<'_>, range: &str) -> PyResult<()> {
        self.edit(py, |sheet| sheet.remove_hyperlink(range))
    }

    /// The conditional formats of the sheet, one per rule; a kind this library does not write reads as
    /// ``other:<type>``.
    ///
    /// The list is read at each access: read it again after an edit.
    #[getter]
    fn conditional_formats(&self, py: Python<'_>) -> PyResult<Vec<objects::PyConditionalFormat>> {
        self.with(py, |sheet| {
            sheet.conditional_formats().iter().map(Into::into).collect()
        })
    }

    /// Adds a conditional format over ``range``: the rule and what it changes (the style parts).
    ///
    /// Its priority is the largest of the sheet plus one. ``expression`` is a formula relative to the top-left
    /// cell of the range (of all its areas together, for a range of several); a colour scale takes two or three
    /// colours (``RRGGBB``, lowest first) and a data bar a colour, neither a style. Both are anchored on ``thresholds`` of ``threshold_type``: one per colour for a
    /// scale, two for a bar, the first possibly ``"min"`` and the last ``"max"`` (``[-3, 0, 3]`` with ``"num"``,
    /// ``["min", 0, "max"]``, a bar ``[0, 1]``); left out, Excel's defaults (lowest, 50th percentile, highest). An
    /// icon set (``icons``: ``3Arrows``, ``3TrafficLights1``, ``4Rating``, ``5Quarters``...
    /// the 17 sets of ECMA-376) takes one threshold fewer than its icons (``thresholds``, of ``threshold_type``;
    /// even percents when left out), ``reverse`` and ``show_value``, no style. Another rule raises ``ValueError``
    /// for ``thresholds``. A formula (``formula``, a value or a threshold after ``=``) that names a sheet the workbook
    /// lacks, or a spaced sheet name without its quotes, raises ``ValueError``. A border style takes one side alone
    /// (``border_bottom`` with ``border_bottom_color``, as ``set_style`` does), not the diagonal. Raises ``XlsxError`` for a style with a font name, size or alignment.
    ///
    /// ``stop_if_true`` writes Excel's "Stop If True": where this rule holds, the rules after it (a higher priority
    /// number) do not format the cell too; read back as ``ConditionalFormat.stop_if_true``. A colour scale, a data
    /// bar or an icon set with ``stop_if_true=True`` raises ``XlsxError`` (Excel greys the option out), and nothing
    /// changes.
    #[pyo3(signature = (
        range, rule, *, operator = None, value = None, value2 = None, formula = None,
        text = None, rank = 10, percent = false, bottom = false, below = false,
        equal = false, colors = None, color = None, icons = None, thresholds = None,
        threshold_type = "percent".to_owned(), reverse = false, show_value = true, bold = None, italic = None,
        underline = None, strike = None, font_color = None, fill = None,
        border = None, border_color = None, border_left = None, border_right = None,
        border_top = None, border_bottom = None, border_left_color = None,
        border_right_color = None, border_top_color = None, border_bottom_color = None,
        number_format = None, stop_if_true = false
    ))]
    #[allow(clippy::too_many_arguments)]
    fn add_conditional_format(
        &self,
        py: Python<'_>,
        range: &str,
        rule: String,
        operator: Option<String>,
        value: Option<&Bound<'_, PyAny>>,
        value2: Option<&Bound<'_, PyAny>>,
        formula: Option<String>,
        text: Option<String>,
        rank: u32,
        percent: bool,
        bottom: bool,
        below: bool,
        equal: bool,
        colors: Option<Vec<String>>,
        color: Option<String>,
        icons: Option<String>,
        thresholds: Option<Vec<Bound<'_, PyAny>>>,
        threshold_type: String,
        reverse: bool,
        show_value: bool,
        bold: Option<bool>,
        italic: Option<bool>,
        underline: Option<bool>,
        strike: Option<bool>,
        font_color: Option<String>,
        fill: Option<String>,
        border: Option<String>,
        border_color: Option<String>,
        border_left: Option<String>,
        border_right: Option<String>,
        border_top: Option<String>,
        border_bottom: Option<String>,
        border_left_color: Option<String>,
        border_right_color: Option<String>,
        border_top_color: Option<String>,
        border_bottom_color: Option<String>,
        number_format: Option<String>,
        stop_if_true: bool,
    ) -> PyResult<()> {
        let rule = objects::RuleArgs {
            rule,
            operator,
            value: value.map(|v| objects::value_text(v, "value")).transpose()?,
            value2: value2
                .map(|v| objects::value_text(v, "value2"))
                .transpose()?,
            formula,
            text,
            rank,
            percent,
            bottom,
            below,
            equal,
            colors,
            color,
            icons,
            thresholds: thresholds
                .unwrap_or_default()
                .iter()
                .map(|v| objects::value_text(v, "thresholds"))
                .collect::<PyResult<_>>()?,
            threshold_type,
            reverse,
            show_value,
        }
        .build()?;
        let style = objects::style_patch(
            bold,
            italic,
            underline,
            strike,
            font_color,
            fill,
            border,
            border_color,
            objects::BorderSides {
                left: border_left,
                right: border_right,
                top: border_top,
                bottom: border_bottom,
                left_color: border_left_color,
                right_color: border_right_color,
                top_color: border_top_color,
                bottom_color: border_bottom_color,
            },
            number_format,
        );
        let options = ConditionalFormatOptions { stop_if_true };
        self.edit(py, |sheet| {
            sheet.add_conditional_format_with(range, rule, style, options)
        })
    }

    /// Removes the conditional formats over exactly the cells of ``range`` (required); ``priority`` narrows it to the one
    /// of that priority.
    #[pyo3(signature = (range, priority = None))]
    fn remove_conditional_format(
        &self,
        py: Python<'_>,
        range: &str,
        priority: Option<u32>,
    ) -> PyResult<()> {
        self.edit(py, |sheet| sheet.remove_conditional_format(range, priority))
    }

    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        self.with(py, |sheet| format!("<Worksheet {:?}>", sheet.name()))
    }
}

/// The displayed texts of `range`, one list per row, `""` where the sheet
/// has no value.
fn displayed_texts(
    sheet: oxoffice_xlsx::Worksheet<'_>,
    range: &str,
) -> Result<Vec<Vec<String>>, Error> {
    let Some(rectangle) = sheet.range(range)? else {
        return Ok(Vec::new());
    };
    let height = rectangle.last.row - rectangle.first.row + 1;
    let width = rectangle.last.column - rectangle.first.column + 1;
    if u64::from(height) * u64::from(width) > MAX_BULK_CELLS {
        return Err(Error::RangeTooLarge {
            range: rectangle.to_string(),
        });
    }
    let mut rows = vec![vec![String::new(); width as usize]; height as usize];
    for cell in sheet.cells(range)? {
        let (row, column) = (cell.row(), cell.column());
        rows[(row - rectangle.first.row) as usize][(column - rectangle.first.column) as usize] =
            cell.text;
    }
    Ok(rows)
}

/// The JSON of the diff of two workbooks, each a `Workbook` or a path.
#[pyfunction]
#[pyo3(signature = (old, new, sheets = None, align = "auto", form = false))]
fn diff_json(
    py: Python<'_>,
    old: &Bound<'_, PyAny>,
    new: &Bound<'_, PyAny>,
    sheets: Option<Vec<String>>,
    align: &str,
    form: bool,
) -> PyResult<String> {
    let align = match align {
        "auto" => oxoffice_xlsx::Align::Auto,
        "none" => oxoffice_xlsx::Align::None,
        other => {
            return Err(PyValueError::new_err(format!(
                "align is \"auto\" or \"none\", not {other:?}"
            )));
        }
    };
    let load = |value: &Bound<'_, PyAny>| -> PyResult<oxoffice_xlsx::Workbook> {
        if let Ok(workbook) = value.extract::<PyRef<'_, PyWorkbook>>() {
            return Ok(workbook.inner.clone());
        }
        let path: PathBuf = value
            .extract()
            .map_err(|_| PyTypeError::new_err("a workbook is a Workbook or the path of a file"))?;
        py.detach(|| oxoffice_xlsx::Workbook::open(path))
            .map_err(|error| xlsx_to_pyerr(py, error))
    };
    let (old, new) = (load(old)?, load(new)?);
    let options = oxoffice_xlsx::DiffOptions {
        sheets,
        align,
        form,
    };
    oxoffice_xlsx::diff(&old, &new, &options)
        .map(|diff| diff.to_json())
        .map_err(|error| xlsx_to_pyerr(py, error))
}

/// Register every class of the xlsx bindings on `module`.
pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyWorkbook>()?;
    module.add_class::<PyWorksheet>()?;
    module.add_function(wrap_pyfunction!(diff_json, module)?)?;
    module.add_class::<PyRecalculation>()?;
    cell::register(module)?;
    style::register(module)?;
    write::register(module)?;
    rich_text::register(module)?;
    page_setup::register(module)?;
    dimensions::register(module)?;
    layout::register(module)?;
    filter::register(module)?;
    sort::register(module)?;
    objects::register(module)?;
    hyperlink::register(module)?;
    properties::register(module)?;
    Ok(())
}
