//! The `oxoffice._oxoffice` Python extension.
//!
//! One native module serves the whole `oxoffice` package. It registers the
//! Word bindings as `oxoffice.docx._native`, the PowerPoint bindings as
//! `oxoffice.pptx._native`, the Excel bindings as `oxoffice.xlsx._native`,
//! and exposes `run_cli` for the `oxoffice` console script.

use std::ffi::OsString;
use std::io::Write;

use pyo3::prelude::*;
use pyo3::types::PyModule;

/// Run the `oxoffice` command line on `argv`, the program name first.
///
/// `python` is the interpreter that runs it, which `oxoffice python` prints.
/// A command that succeeds returns 0. A failure or a verdict ends the process
/// with its exit status, exactly as the native binary does.
#[pyfunction]
#[pyo3(signature = (argv, python=None))]
fn run_cli(py: Python<'_>, argv: Vec<OsString>, python: Option<std::path::PathBuf>) -> i32 {
    if let Some(python) = python {
        oxoffice_cli::set_python(python);
    }
    py.detach(|| {
        oxoffice_cli::main(argv);
        let _ = std::io::stdout().flush();
        let _ = std::io::stderr().flush();
    });
    0
}

/// The known limitations of this build as a JSON array, see
/// `oxoffice.limitations()`.
#[pyfunction]
fn limitations_json() -> &'static str {
    oxoffice_cli::LIMITATIONS_JSON
}

/// The matches of an API search as schema-1 JSON, see `oxoffice.docx.api()`.
#[pyfunction]
fn api_search_json(format: &str, words: Vec<String>, doc: bool) -> PyResult<String> {
    oxoffice_cli::api_search_json(format, &words, doc).ok_or_else(|| {
        pyo3::exceptions::PyValueError::new_err(format!("unknown format {format:?}"))
    })
}

/// The sections of a guide look-up as schema-1 JSON, see
/// `oxoffice.docx.guide()`.
#[pyfunction]
fn guide_json(format: &str, args: Vec<String>, all: bool) -> PyResult<String> {
    oxoffice_cli::guide_json(format, &args, all).ok_or_else(|| {
        pyo3::exceptions::PyValueError::new_err(format!("unknown format {format:?}"))
    })
}

/// What `oxoffice <format> guide ARGS` prints, with `--all` when `all`, the
/// way to ask for everything named `all=True`.
#[pyfunction]
fn guide_text(format: &str, args: Vec<String>, all: bool) -> PyResult<String> {
    oxoffice_cli::guide_text(format, &args, all, "all=True").ok_or_else(|| {
        pyo3::exceptions::PyValueError::new_err(format!("unknown format {format:?}"))
    })
}

fn register_family(
    parent: &Bound<'_, PyModule>,
    qualified: &str,
    attribute: &str,
    register: fn(&Bound<'_, PyModule>) -> PyResult<()>,
) -> PyResult<()> {
    let py = parent.py();
    let module = PyModule::new(py, qualified)?;
    register(&module)?;
    parent.add(attribute, &module)?;
    py.import("sys")?
        .getattr("modules")?
        .set_item(qualified, &module)?;
    Ok(())
}

#[pymodule]
fn _oxoffice(module: &Bound<'_, PyModule>) -> PyResult<()> {
    register_family(
        module,
        "oxoffice.docx._native",
        "docx",
        oxoffice_docx_py::register,
    )?;
    register_family(
        module,
        "oxoffice.pptx._native",
        "pptx",
        oxoffice_pptx_py::register,
    )?;
    register_family(
        module,
        "oxoffice.xlsx._native",
        "xlsx",
        oxoffice_xlsx_py::register,
    )?;
    module.add_function(wrap_pyfunction!(run_cli, module)?)?;
    module.add_function(wrap_pyfunction!(limitations_json, module)?)?;
    module.add_function(wrap_pyfunction!(api_search_json, module)?)?;
    module.add_function(wrap_pyfunction!(guide_json, module)?)?;
    module.add_function(wrap_pyfunction!(guide_text, module)?)?;
    Ok(())
}
