//! Diagnostics and results of imports, exports and validation.

use super::*;

#[pyclass(name = "HtmlDiagnostic", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyHtmlDiagnostic {
    pub location: String,
    pub property: Option<String>,
    pub message: String,
}

#[pymethods]
impl PyHtmlDiagnostic {
    fn __str__(&self) -> String {
        match &self.property {
            Some(property) => format!("{} ({}): {}", self.location, property, self.message),
            None => format!("{}: {}", self.location, self.message),
        }
    }

    fn __repr__(&self) -> String {
        format!(
            "HtmlDiagnostic(location={:?}, property={:?}, message={:?})",
            self.location, self.property, self.message
        )
    }
}

pub(super) fn html_diagnostics<'py>(
    py: Python<'py>,
    diagnostics: Vec<oxoffice_docx::HtmlDiagnostic>,
) -> PyResult<Bound<'py, PyTuple>> {
    let records = diagnostics
        .into_iter()
        .map(|value| {
            Py::new(
                py,
                PyHtmlDiagnostic {
                    location: value.location,
                    property: value.property,
                    message: value.message,
                },
            )
        })
        .collect::<PyResult<Vec<_>>>()?;
    PyTuple::new(py, records)
}

pub(super) fn read_import_text(path: PathBuf) -> PyResult<String> {
    use std::io::Read;
    const LIMIT: u64 = 64 * 1024 * 1024;
    let file = std::fs::File::open(&path)
        .map_err(|error| oxoffice_py_support::os_error_at(&path, &error))?;
    if file.metadata()?.len() > LIMIT {
        return Err(PyValueError::new_err(
            "HTML or Markdown input exceeds the 64 MiB limit",
        ));
    }
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(PyValueError::new_err(
            "HTML or Markdown input exceeds the 64 MiB limit",
        ));
    }
    String::from_utf8(bytes)
        .map_err(|_| PyValueError::new_err("HTML or Markdown input must be UTF-8"))
}

#[pyclass(name = "OdtDiagnostic", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyOdtDiagnostic {
    pub path: String,
    pub message: String,
}

#[pymethods]
impl PyOdtDiagnostic {
    fn __str__(&self) -> String {
        format!("{}: {}", self.path, self.message)
    }

    fn __repr__(&self) -> String {
        format!(
            "OdtDiagnostic(path={:?}, message={:?})",
            self.path, self.message
        )
    }
}

#[pyclass(name = "RtfDiagnostic", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyRtfDiagnostic {
    pub offset: usize,
    pub destination: Option<String>,
    pub message: String,
}

#[pymethods]
impl PyRtfDiagnostic {
    fn __str__(&self) -> String {
        match &self.destination {
            Some(destination) => format!(
                "offset {} in {}: {}",
                self.offset, destination, self.message
            ),
            None => format!("offset {}: {}", self.offset, self.message),
        }
    }

    fn __repr__(&self) -> String {
        format!(
            "RtfDiagnostic(offset={:?}, destination={:?}, message={:?})",
            self.offset, self.destination, self.message
        )
    }
}

#[pyclass(name = "EpubDiagnostic", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyEpubDiagnostic {
    pub path: String,
    pub message: String,
}

#[pymethods]
impl PyEpubDiagnostic {
    fn __str__(&self) -> String {
        format!("{}: {}", self.path, self.message)
    }

    fn __repr__(&self) -> String {
        format!(
            "EpubDiagnostic(path={:?}, message={:?})",
            self.path, self.message
        )
    }
}

#[pyclass(name = "TextDiagnostic", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyTextDiagnostic {
    pub message: String,
}

#[pymethods]
impl PyTextDiagnostic {
    fn __str__(&self) -> String {
        self.message.clone()
    }

    fn __repr__(&self) -> String {
        format!("TextDiagnostic(message={:?})", self.message)
    }
}

#[pyclass(name = "ValidationFinding", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyValidationFinding {
    pub severity: String,
    pub message: String,
}

#[pymethods]
impl PyValidationFinding {
    fn __str__(&self) -> String {
        format!("{}: {}", self.severity, self.message)
    }

    fn __repr__(&self) -> String {
        format!(
            "ValidationFinding(severity={:?}, message={:?})",
            self.severity, self.message
        )
    }
}
#[pymethods]
impl PyOdtExportResult {
    #[getter]
    fn bytes<'py>(&self, py: Python<'py>) -> Bound<'py, PyBytes> {
        PyBytes::new(py, &self.bytes)
    }
    #[getter]
    fn diagnostics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.diagnostics.iter().cloned())
    }
}
#[pymethods]
impl PyRtfExportResult {
    #[getter]
    fn bytes<'py>(&self, py: Python<'py>) -> Bound<'py, PyBytes> {
        PyBytes::new(py, &self.bytes)
    }
    #[getter]
    fn diagnostics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.diagnostics.iter().cloned())
    }
}
#[pymethods]
impl PyEpubExportResult {
    #[getter]
    fn bytes<'py>(&self, py: Python<'py>) -> Bound<'py, PyBytes> {
        PyBytes::new(py, &self.bytes)
    }
    #[getter]
    fn diagnostics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.diagnostics.iter().cloned())
    }
}

#[pyclass(name = "TextReport", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyTextReport {
    text: String,
    scope: String,
    revision_view: String,
    diagnostics: Vec<PyTextDiagnostic>,
}
#[pymethods]
impl PyTextReport {
    #[getter]
    fn text(&self) -> &str {
        &self.text
    }
    #[getter]
    fn scope(&self) -> &str {
        &self.scope
    }
    #[getter]
    fn revision_view(&self) -> &str {
        &self.revision_view
    }
    #[getter]
    fn diagnostics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.diagnostics.iter().cloned())
    }
}
impl From<oxoffice_docx::TextReport> for PyTextReport {
    fn from(report: oxoffice_docx::TextReport) -> Self {
        Self {
            text: report.text,
            scope: report.scope.to_owned(),
            revision_view: report.revision_view.to_owned(),
            diagnostics: report
                .diagnostics
                .into_iter()
                .map(|d| PyTextDiagnostic { message: d.message })
                .collect(),
        }
    }
}
#[pyclass(name = "ValidationReport", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyValidationReport {
    findings: Vec<PyValidationFinding>,
}
impl From<oxoffice_docx::ValidationReport> for PyValidationReport {
    fn from(report: oxoffice_docx::ValidationReport) -> Self {
        Self {
            findings: report
                .findings
                .into_iter()
                .map(|finding| PyValidationFinding {
                    severity: match finding.severity {
                        oxoffice_docx::ValidationSeverity::Error => "error",
                        oxoffice_docx::ValidationSeverity::Warning => "warning",
                    }
                    .to_owned(),
                    message: finding.message,
                })
                .collect(),
        }
    }
}
#[pymethods]
impl PyValidationReport {
    /// `valid` or `invalid`, then one line for each finding.
    fn __str__(&self) -> String {
        let verdict = if self.is_valid() { "valid" } else { "invalid" };
        let mut text = verdict.to_owned();
        if !self.findings.is_empty() {
            text.push_str(&format!(", {} finding(s):", self.findings.len()));
            for finding in &self.findings {
                text.push_str(&format!("\n  {}: {}", finding.severity, finding.message));
            }
        }
        text
    }

    fn __repr__(&self) -> String {
        let findings: Vec<String> = self
            .findings
            .iter()
            .map(|finding| {
                format!(
                    "ValidationFinding(severity={:?}, message={:?})",
                    finding.severity, finding.message
                )
            })
            .collect();
        format!(
            "ValidationReport(is_valid={}, findings=({}))",
            if self.is_valid() { "True" } else { "False" },
            findings.join(", ")
        )
    }
    #[getter]
    fn findings<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.findings.iter().cloned())
    }
    #[getter]
    fn is_valid(&self) -> bool {
        self.findings
            .iter()
            .all(|finding| finding.severity != "error")
    }
}
#[pyfunction]
pub fn validate_bytes(data: &[u8], py: Python<'_>) -> PyResult<PyValidationReport> {
    py.detach(|| oxoffice_docx::validate_document_bytes(data))
        .map(Into::into)
        .map_err(|error| docx_to_pyerr(py, error))
}
#[pyfunction]
pub fn validate_file(path: PathBuf, py: Python<'_>) -> PyResult<PyValidationReport> {
    py.detach(|| oxoffice_docx::validate_document_file(path))
        .map(Into::into)
        .map_err(|error| docx_to_pyerr(py, error))
}

/// One body index of [`PyTextSelection`].
#[pyclass(name = "BodyLine", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyBodyLine {
    pub body_index: usize,
    pub first_index: usize,
    pub kind: String,
    pub style: Option<String>,
    pub text: String,
}
impl From<oxoffice_docx::BodyLine> for PyBodyLine {
    fn from(line: oxoffice_docx::BodyLine) -> Self {
        Self {
            body_index: line.body_index,
            first_index: line.first_index,
            kind: line.kind.name().to_owned(),
            style: line.style,
            text: line.text,
        }
    }
}

/// One heading of the body.
#[pyclass(name = "OutlineEntry", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyOutlineEntry {
    pub body_index: usize,
    pub level: u32,
    pub style: Option<String>,
    pub text: String,
    pub page: Option<usize>,
    pub displayed_page: Option<usize>,
}
impl From<oxoffice_docx::OutlineEntry> for PyOutlineEntry {
    fn from(entry: oxoffice_docx::OutlineEntry) -> Self {
        Self {
            body_index: entry.body_index,
            level: entry.level,
            style: entry.style,
            text: entry.text,
            page: entry.page,
            displayed_page: entry.displayed_page,
        }
    }
}

/// The lines of a part of the body.
#[pyclass(name = "TextSelection", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyTextSelection {
    region: Option<(usize, usize)>,
    section: Option<PyOutlineEntry>,
    matches: Vec<usize>,
    groups: Vec<(usize, usize)>,
    lines: Vec<PyBodyLine>,
}
#[pymethods]
impl PyTextSelection {
    #[getter]
    fn region(&self) -> Option<(usize, usize)> {
        self.region
    }
    #[getter]
    fn section(&self) -> Option<PyOutlineEntry> {
        self.section.clone()
    }
    #[getter]
    fn matches<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.matches.iter().copied())
    }
    #[getter]
    fn groups<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.groups.iter().copied())
    }
    #[getter]
    fn lines<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.lines.iter().cloned())
    }
}
impl From<oxoffice_docx::TextSelection> for PyTextSelection {
    fn from(selection: oxoffice_docx::TextSelection) -> Self {
        Self {
            region: selection.region,
            section: selection.section.map(Into::into),
            matches: selection.matches,
            groups: selection.groups,
            lines: selection.lines.into_iter().map(Into::into).collect(),
        }
    }
}
