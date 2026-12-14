//! Diagnostics and results of imports, exports and validation.

use super::*;

/// One report of HTML or Markdown content that was not carried over by ``Document.from_html``,
/// ``Document.open_html``, ``Document.from_markdown``, ``Document.open_markdown`` or ``Document.insert_html``.
/// Read-only snapshot data.
#[pyclass(name = "HtmlDiagnostic", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyHtmlDiagnostic {
    /// Where in the HTML input the loss happened, as a path such as ``html/body/p[1]/blink[1]``.
    pub location: String,
    /// The CSS property that was not carried over, or ``None`` when the diagnostic is not about a property.
    pub property: Option<String>,
    /// What was not carried over, as a stable description.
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

/// One report of content that ODT could not keep, in ``OdtExportResult.diagnostics``.
#[pyclass(name = "OdtDiagnostic", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyOdtDiagnostic {
    /// Where in the source document the content sits, for example ``body[0]/pPr``.
    pub path: String,
    /// What was dropped, as a stable description.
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

/// One report of content that RTF could not keep, in ``RtfExportResult.diagnostics``.
#[pyclass(name = "RtfDiagnostic", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyRtfDiagnostic {
    /// A number that identifies the location of the diagnostic. In the diagnostics of ``Document.to_rtf`` it is
    /// derived from ``destination``: it is not a byte offset into the RTF output.
    pub offset: usize,
    /// The location in the document of the content that RTF could not keep, as a path. ``None`` when there is none.
    pub destination: Option<String>,
    /// What was dropped, as a stable description.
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

/// One report of content that EPUB could not keep exactly, in ``EpubExportResult.diagnostics``.
#[pyclass(name = "EpubDiagnostic", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyEpubDiagnostic {
    /// Where in the source document the content sits, for example ``body[0]/properties/style``.
    pub path: String,
    /// What could not be kept, as a stable description.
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

/// One report that accompanies a ``TextReport``, in ``TextReport.diagnostics``.
#[pyclass(name = "TextDiagnostic", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyTextDiagnostic {
    /// Why part of the text could not be read, as a stable description.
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

/// One result of ``Document.validate``, with a severity, the check that found it, where, and a message.
#[pyclass(name = "ValidationFinding", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyValidationFinding {
    /// ``"error"`` or ``"warning"``. A warning does not make the document invalid.
    pub severity: String,
    /// The check that found it, a stable name such as ``"invalid_xml_child"`` (an element the schema does not allow
    /// there), ``"repeated_xml_child"``, ``"misplaced_xml_child"`` or ``"undefined_style"``.
    pub kind: &'static str,
    /// The part the finding is in, such as ``"/word/document.xml"``, or ``None`` when it is about no one part.
    pub part: Option<String>,
    /// The element the finding is about, from the part's root down, each name with its position among its
    /// parent's elements (``"/w:document[1]/w:body[1]/w:p[3]/w:br[2]"``), or ``None``. A name has the usual prefix
    /// of its namespace (``w``, ``m``, ``r``, ...) whatever prefix the part writes, else ``{uri}local``.
    pub path: Option<String>,
    /// What was found, as a stable description.
    pub message: String,
}

#[pymethods]
impl PyValidationFinding {
    fn __str__(&self) -> String {
        format!("{}: {}", self.severity, self.message)
    }

    fn __repr__(&self) -> String {
        format!(
            "ValidationFinding(severity={:?}, kind={:?}, message={:?})",
            self.severity, self.kind, self.message
        )
    }
}
#[pymethods]
impl PyOdtExportResult {
    /// The ODT file, as ``bytes``.
    #[getter]
    fn bytes<'py>(&self, py: Python<'py>) -> Bound<'py, PyBytes> {
        PyBytes::new(py, &self.bytes)
    }
    /// A tuple of ``OdtDiagnostic``, one for each part of the content that ODT could not keep. Empty when nothing was
    /// lost.
    #[getter]
    fn diagnostics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.diagnostics.iter().cloned())
    }
}
#[pymethods]
impl PyRtfExportResult {
    /// The RTF file, as ``bytes``.
    #[getter]
    fn bytes<'py>(&self, py: Python<'py>) -> Bound<'py, PyBytes> {
        PyBytes::new(py, &self.bytes)
    }
    /// A tuple of ``RtfDiagnostic``, one for each part of the content that RTF could not keep. Empty when nothing was
    /// lost.
    #[getter]
    fn diagnostics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.diagnostics.iter().cloned())
    }
}
#[pymethods]
impl PyEpubExportResult {
    /// The EPUB file, as ``bytes``.
    #[getter]
    fn bytes<'py>(&self, py: Python<'py>) -> Bound<'py, PyBytes> {
        PyBytes::new(py, &self.bytes)
    }
    /// A tuple of ``EpubDiagnostic``, one for each part of the content that EPUB could not keep exactly. Empty when
    /// nothing was lost.
    #[getter]
    fn diagnostics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.diagnostics.iter().cloned())
    }
}

/// What ``Document.text_report`` returns: the text of the document in the accepted view, the scope it covers and the
/// diagnostics. Read-only snapshot data.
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
    /// The text of the document as ``oxoffice docx text`` prints it.
    #[getter]
    fn text(&self) -> &str {
        &self.text
    }
    /// Which stories the text covers: ``"all-supported-stories"``, ``"partial"`` when a story part was left out (see
    /// ``diagnostics``), or ``"main"`` when the other stories cannot be read at all.
    #[getter]
    fn scope(&self) -> &str {
        &self.scope
    }
    /// The revision view the text is in, always ``"accepted"``: tracked insertions in, deletions out.
    #[getter]
    fn revision_view(&self) -> &str {
        &self.revision_view
    }
    /// A tuple of ``TextDiagnostic``, for the stories whose text could not be read. Empty when all were read.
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
/// What ``Document.validate`` returns: the findings, in document order. Read-only snapshot data.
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
                    kind: finding.kind,
                    part: finding.part,
                    path: finding.path,
                    message: finding.message,
                })
                .collect(),
        }
    }
}
#[pymethods]
impl PyValidationReport {
    /// ``valid`` or ``invalid``, then one line for each finding.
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
                    "ValidationFinding(severity={:?}, kind={:?}, message={:?})",
                    finding.severity, finding.kind, finding.message
                )
            })
            .collect();
        format!(
            "ValidationReport(is_valid={}, findings=({}))",
            if self.is_valid() { "True" } else { "False" },
            findings.join(", ")
        )
    }
    /// A tuple of ``ValidationFinding``, in document order.
    #[getter]
    fn findings<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.findings.iter().cloned())
    }
    /// ``True`` when no finding has the severity ``"error"``. Warnings do not invalidate a document.
    #[getter]
    fn is_valid(&self) -> bool {
        self.findings
            .iter()
            .all(|finding| finding.severity != "error")
    }
}
/// Validate the bytes of a Word file, with the checks of ``Document.validate`` (and ``oxoffice docx validate``), and
/// return a ``ValidationReport``. It also works on a file that does not open: a part that is not well-formed, a
/// truncated one for instance, is an ``"error"`` finding that names it. Bytes that are not a package raise
/// ``PackageError``.
#[pyfunction]
pub fn validate_bytes(data: &[u8], py: Python<'_>) -> PyResult<PyValidationReport> {
    py.detach(|| oxoffice_docx::validate_document_bytes(data))
        .map(Into::into)
        .map_err(|error| docx_to_pyerr(py, error))
}
/// Validate the Word file at ``path`` as ``validate_bytes`` validates bytes, and return a ``ValidationReport``.
#[pyfunction]
pub fn validate_file(path: PathBuf, py: Python<'_>) -> PyResult<PyValidationReport> {
    py.detach(|| oxoffice_docx::validate_document_file(path))
        .map(Into::into)
        .map_err(|error| docx_to_pyerr(py, error))
}

/// What one body index prints in ``text()``, without its final newline.
#[pyclass(name = "BodyLine", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyBodyLine {
    /// The direct body index of the line, as the rest of the API counts them. For paragraphs that join (a tracked
    /// deleted mark), the index of the last of them.
    pub body_index: usize,
    /// Below ``body_index`` only for paragraphs that join (a tracked deleted mark); a range naming any of them reads
    /// the line.
    pub first_index: usize,
    /// What the line is: ``"paragraph"``, ``"table"`` or ``"content-control"``.
    pub kind: String,
    /// The paragraph style id; None for a table, a content control or a paragraph without one.
    pub style: Option<String>,
    /// The accepted-view text of the line, without its final newline. A table or content control keeps one ``\n``
    /// between its lines.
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
    /// The direct body index of the heading paragraph, or of the block content control that wraps it.
    pub body_index: usize,
    /// The heading level, from 1 to 9.
    pub level: u32,
    /// The paragraph style id of the heading, or ``None`` when it names none.
    pub style: Option<String>,
    /// The accepted-view text of the heading, without any list number.
    pub text: String,
    /// One-based physical page the heading starts on; None without a layout.
    pub page: Option<usize>,
    /// The page number shown there, after section restarts.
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
    /// The body indexes the range and the section leave to read; None when they share none.
    #[getter]
    fn region(&self) -> Option<(usize, usize)> {
        self.region
    }
    /// The ``OutlineEntry`` of the heading that the ``section`` filter resolved to, or ``None`` when no section
    /// filter was given.
    #[getter]
    fn section(&self) -> Option<PyOutlineEntry> {
        self.section.clone()
    }
    /// A tuple of the body indexes that match the search, in order. Empty when no ``grep`` was given or nothing
    /// matched.
    #[getter]
    fn matches<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.matches.iter().copied())
    }
    /// The stretches of body indexes read, apart from each other; the region itself without a search.
    #[getter]
    fn groups<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.groups.iter().copied())
    }
    /// A tuple of ``BodyLine``, the lines of the body indexes that were read, in order.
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
