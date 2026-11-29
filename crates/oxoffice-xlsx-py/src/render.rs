//! What the render methods of `Workbook` share: the sheets, fonts and
//! options of a call, and the messages of its result.

use std::path::PathBuf;

use oxoffice_xlsx::{PageModel, RenderOptions, SheetSelector};
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyTuple};

use crate::MODULE;

/// The sheets of `sheets=`: names and numbers from 1.
fn selectors(sheets: Option<Vec<Bound<'_, PyAny>>>) -> PyResult<Vec<SheetSelector>> {
    sheets
        .unwrap_or_default()
        .iter()
        .map(|sheet| {
            if sheet.is_instance_of::<pyo3::types::PyBool>() {
                return Err(PyTypeError::new_err(
                    "sheets are names or numbers from 1, not booleans",
                ));
            }
            if let Ok(name) = sheet.extract::<String>() {
                Ok(SheetSelector::Name(name))
            } else if let Ok(number) = sheet.extract::<usize>() {
                Ok(SheetSelector::Number(number))
            } else {
                Err(PyTypeError::new_err("sheets are names or numbers from 1"))
            }
        })
        .collect()
}

/// `excel=`: `"windows"` or `"mac"`, case apart.
pub(crate) fn page_model(excel: &str) -> PyResult<PageModel> {
    excel.parse().map_err(PyValueError::new_err)
}

pub(crate) struct Prepared {
    pub(crate) options: RenderOptions,
    fonts: Vec<oxoffice_layout::FontFile>,
}

impl Prepared {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new<'py>(
        py: Python<'py>,
        sheets: Option<Vec<Bound<'py, PyAny>>>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
        system_fonts: bool,
        date: Option<String>,
        excel: &str,
    ) -> PyResult<Self> {
        let files = oxoffice_py_support::fonts::collect_caller_fonts(
            py,
            fonts,
            font_dir,
            font_dirs,
            |error| oxoffice_py_support::public_error(py, MODULE, "XlsxError", error.to_string()),
        )?
        .unwrap_or_default();
        let mut options = RenderOptions::default()
            .with_excel(page_model(excel)?)
            .with_sheets(selectors(sheets)?)
            .with_bundled_fonts_only(bundled_fonts_only)
            .with_system_fonts(system_fonts);
        options.date = date;
        Ok(Prepared {
            options,
            fonts: files,
        })
    }

    pub(crate) fn refs(&self) -> Vec<(&str, &[u8])> {
        self.fonts
            .iter()
            .map(|font| (font.family.as_str(), font.data.as_slice()))
            .collect()
    }
}

pub(crate) fn messages<'py>(
    py: Python<'py>,
    diagnostics: &[oxoffice_layout::Diagnostic],
) -> PyResult<Bound<'py, PyTuple>> {
    PyTuple::new(py, diagnostics.iter().map(|d| d.message.as_str()))
}

pub(crate) fn check_pages(pages: &[i64]) -> PyResult<Vec<usize>> {
    pages
        .iter()
        .map(|page| {
            usize::try_from(*page)
                .map_err(|_| PyValueError::new_err(format!("page {page} is not a page index")))
        })
        .collect()
}
