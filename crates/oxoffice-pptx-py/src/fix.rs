//! `oxoffice.pptx.fix_file` and the classes of its report.

use std::path::PathBuf;

use pyo3::prelude::*;
use pyo3::types::PyTuple;

use crate::pptx_to_pyerr;

/// One fault ``fix_file`` fixed, with the rewrite of the closed list that fixed it.
#[pyclass(name = "FixedIssue", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyFixedIssue {
    /// The kind ``validate`` gives the fault, such as ``"repeated_xml_child"``.
    pub kind: String,
    /// The rewrite that fixed it: ``"drop_identical_copy"``, ``"give_master_own_theme"`` or ``"move_to_schema_place"``.
    pub rewrite: &'static str,
    /// The part the fault was in, such as ``"/ppt/slides/slide1.xml"``.
    pub part: String,
    /// The place ``validate`` printed for the fault, in the input.
    pub path: String,
    /// What the rewrite did, one sentence.
    pub message: String,
}

#[pymethods]
impl PyFixedIssue {
    fn __str__(&self) -> String {
        format!("Fixed {} {}: {}", self.part, self.path, self.message)
    }

    fn __repr__(&self) -> String {
        format!(
            "FixedIssue(kind={:?}, rewrite={:?}, part={:?}, path={:?}, message={:?})",
            self.kind, self.rewrite, self.part, self.path, self.message
        )
    }
}

/// One issue ``validate`` still reports on the file ``fix_file`` wrote, and why no rewrite fixed it.
#[pyclass(name = "LeftIssue", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyLeftIssue {
    /// The kind ``validate`` gives the issue.
    pub kind: String,
    /// The line ``oxoffice pptx validate`` prints for it on the written file.
    pub message: String,
    /// Why it was left, one clause.
    pub reason: String,
}

#[pymethods]
impl PyLeftIssue {
    fn __str__(&self) -> String {
        format!("Left {} ({})", self.message, self.reason)
    }

    fn __repr__(&self) -> String {
        format!(
            "LeftIssue(kind={:?}, message={:?}, reason={:?})",
            self.kind, self.message, self.reason
        )
    }
}

/// What ``fix_file`` did: the faults it fixed, then exactly the issues ``validate`` reports on the file it wrote.
/// ``str(report)`` is one line per issue, as ``oxoffice pptx validate --fix`` prints them.
#[pyclass(name = "FixReport", frozen, skip_from_py_object)]
pub struct PyFixReport {
    fixed: Vec<PyFixedIssue>,
    left: Vec<PyLeftIssue>,
}

#[pymethods]
impl PyFixReport {
    /// The faults fixed, as ``FixedIssue`` values, in the order of the parts and of the places in them.
    #[getter]
    fn fixed<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.fixed.iter().cloned())
    }

    /// The issues ``validate`` reports on the written file, as ``LeftIssue`` values, in its order.
    #[getter]
    fn left<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.left.iter().cloned())
    }

    /// Whether nothing is left: ``validate`` passes the written file.
    #[getter]
    fn valid(&self) -> bool {
        self.left.is_empty()
    }

    fn __str__(&self) -> String {
        self.fixed
            .iter()
            .map(PyFixedIssue::__str__)
            .chain(self.left.iter().map(PyLeftIssue::__str__))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn __repr__(&self) -> String {
        format!(
            "FixReport(fixed={}, left={})",
            self.fixed.len(),
            self.left.len()
        )
    }
}

impl From<oxoffice_pptx::FixReport> for PyFixReport {
    fn from(report: oxoffice_pptx::FixReport) -> Self {
        Self {
            fixed: report
                .fixed
                .into_iter()
                .map(|issue| PyFixedIssue {
                    kind: issue.kind,
                    rewrite: issue.rewrite,
                    part: issue.part,
                    path: issue.path,
                    message: issue.message,
                })
                .collect(),
            left: report
                .left
                .into_iter()
                .map(|issue| PyLeftIssue {
                    kind: issue.kind,
                    message: issue.message,
                    reason: issue.reason,
                })
                .collect(),
        }
    }
}

/// Write to ``output`` the deck stored at ``input`` with the faults of form ``validate`` reports fixed by a closed
/// list of rewrites that cannot change what the deck shows, and return a ``FixReport``: what was fixed, and what
/// ``validate`` still reports on ``output``, each with why it was left. The command is ``oxoffice pptx validate
/// --fix``.
///
/// It works on the stored file, never through a ``Presentation``: save an edited deck first. A repeated property
/// element that is an identical copy of the first in its parent is dropped (``a:pPr`` and ``a:endParaRPr`` in a
/// paragraph, ``p:spPr`` and ``p:style`` in a shape, ``a:avLst``, ``p:clrMapOvr``), a notes master on a slide
/// master's theme part gets its own copy of it, and the children of ``p:presentation`` are put in the schema's order. Every other byte is kept, and a deck with nothing to fix is
/// copied as it is. ``output`` naming the file ``input`` names raises ``PackageError`` before anything is read.
#[pyfunction]
pub fn fix_file(input: PathBuf, output: PathBuf, py: Python<'_>) -> PyResult<PyFixReport> {
    py.detach(|| oxoffice_pptx::fix_presentation_file(&input, &output))
        .map(Into::into)
        .map_err(|error| pptx_to_pyerr(py, error))
}

/// Register ``fix_file`` and the classes of its report on `module`.
pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyFixReport>()?;
    module.add_class::<PyFixedIssue>()?;
    module.add_class::<PyLeftIssue>()?;
    module.add_function(wrap_pyfunction!(fix_file, module)?)?;
    Ok(())
}
