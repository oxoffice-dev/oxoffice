//! The Document class's Python methods: one `#[pymethods]` block, as PyO3 allows one per class.

use super::*;
use crate::document::forms::value_options;

#[pymethods]
impl PyDocument {
    /// Start a tracked changes session by ``author``, also a context manager that ends it.
    ///
    /// Until it stops, the edits Word records as revisions are written as tracked changes by ``author``, dated
    /// ``timestamp`` (RFC 3339; the time of this call when absent, none with ``undated``): text edits in the body,
    /// headers, footers and notes (``Run.text``, ``Paragraph.text``, ``Cell.text``, ``set_story_text`` and the
    /// replace calls), run, paragraph, table, row, cell and section properties (``Run.bold``, ``Paragraph.style``,
    /// ``Table.style``, section margins...), paragraphs, tables and rows added or removed, a picture or a field added
    /// to a run (``Run.add_picture``, ``Run.add_field``), a link added to a paragraph (``Paragraph.add_hyperlink``),
    /// notes added, and ``move_content``; a replacement deletes each whole match and inserts its value, as Word's
    /// tracked Replace All. Edits Word records no revision for (document properties, settings, styles, numbering
    /// definitions, fonts, comments, bookmarks, protection, accepting and rejecting) run as without a session; any
    /// other edit raises ``DocxError`` and leaves the document unchanged. An edit of a paragraph's text retires that
    /// paragraph's run handles, as ``Paragraph.text`` does. A second session while one runs raises ``DocxError``.
    #[pyo3(signature = (author, *, timestamp = None, undated = false))]
    fn track_changes(
        slf: &Bound<'_, Self>,
        author: &str,
        timestamp: Option<&str>,
        undated: bool,
    ) -> PyResult<PyTrackedChanges> {
        tracked::track_changes(slf, author, timestamp, undated)
    }

    /// The tracked changes session the document's edits run in, if any.
    #[getter]
    fn tracked_changes(slf: &Bound<'_, Self>) -> Option<PyTrackedChanges> {
        tracked::tracked_changes(slf)
    }

    /// The document default font name written in ``w:docDefaults``, or ``None`` when it sets none. A new document has
    /// ``"Calibri"``. Assigning writes ``w:docDefaults``; a style that sets its own font keeps it.
    #[getter]
    fn default_font_name(&self) -> Option<String> {
        self.inner.default_font_name().map(str::to_owned)
    }

    #[setter]
    fn set_default_font_name(&mut self, py: Python<'_>, value: Option<&str>) -> PyResult<()> {
        self.inner
            .set_default_font_name_value(value)
            .map_err(|error| docx_to_pyerr(py, error))
    }

    /// The document default font size as a ``Length`` (EMU: 139700 for 11 pt), or ``None`` when unset. Assigning
    /// writes ``w:docDefaults``; a style that sets its own size, such as a heading, keeps it.
    #[getter]
    fn default_font_size(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.inner
            .default_font_size()
            .map(|value| crate::length_object(py, value))
            .transpose()
    }

    #[setter]
    fn set_default_font_size(
        &mut self,
        py: Python<'_>,
        value: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let value = crate::length_argument(
            value,
            "Document.default_font_size",
            crate::LengthUnit::HalfPoints,
        )?
        .map(oxoffice_docx::Length::emu);
        if value.is_some_and(|value| {
            value.to_emu() < 0 || u32::try_from(value.to_emu() / 6350).is_err()
        }) {
            return Err(PyValueError::new_err(
                "Document.default_font_size must fit nonnegative half-points",
            ));
        }
        self.inner
            .set_default_font_size_value(value)
            .map_err(|error| docx_to_pyerr(py, error))
    }

    #[new]
    #[pyo3(signature = (path = None))]
    fn new(path: Option<&Bound<'_, PyAny>>, py: Python<'_>) -> PyResult<Self> {
        let inner = match path {
            Some(path) => open_document_input(py, path)?,
            None => oxoffice_docx::Document::new(),
        };
        Self::from_document(inner, py)
    }

    /// Open the document at ``path``, a filesystem path or a seekable binary stream read from its start (use
    /// ``Document.from_bytes`` for bytes). ``PackageError`` when the file is missing or is not a valid package.
    /// A Strict Open XML document is read as the Transitional one it twins, and a save writes Transitional.
    /// Static method.
    #[staticmethod]
    fn open(path: &Bound<'_, PyAny>, py: Python<'_>) -> PyResult<Self> {
        Self::from_document(open_document_input(py, path)?, py)
    }

    /// Static method: opens a document from the bytes of a .docx or .dotx file. Raises ``PackageError`` when the
    /// bytes are not a valid package. A Strict Open XML document is read as the Transitional one it twins, and a
    /// save writes Transitional.
    #[staticmethod]
    fn from_bytes(bytes: &[u8], py: Python<'_>) -> PyResult<Self> {
        oxoffice_docx::Document::from_bytes(bytes)
            .map_err(|error| docx_to_pyerr(py, error))
            .and_then(|inner| Self::from_document(inner, py))
    }

    /// Opens the password-protected document at ``path``. A wrong password raises ``PackageError``, as ``Document``,
    /// ``Document.open`` and ``Document.from_bytes`` do for a protected file. The document is written without a
    /// password by ``to_bytes``, which is always plain (``to_encrypted_bytes`` protects it); ``save`` writes the same
    /// password back, until ``remove_password()``.
    #[staticmethod]
    fn open_encrypted(path: PathBuf, password: &str, py: Python<'_>) -> PyResult<Self> {
        let inner = py
            .detach(|| oxoffice_docx::Document::open_encrypted(path, password))
            .map_err(|error| docx_to_pyerr(py, error))?;
        Self::from_document(inner, py)
    }

    /// Opens a password-protected document from the bytes of a file. ``save`` writes the same password back, as for
    /// ``open_encrypted``.
    #[staticmethod]
    fn from_encrypted_bytes(bytes: &[u8], password: &str, py: Python<'_>) -> PyResult<Self> {
        let inner = py
            .detach(|| oxoffice_docx::Document::from_encrypted_bytes(bytes, password))
            .map_err(|error| docx_to_pyerr(py, error))?;
        Self::from_document(inner, py)
    }

    /// Static method: builds a new document from an HTML string and returns ``(document, diagnostics)``, each
    /// ``HtmlDiagnostic`` (``location``, ``message``) naming what was dropped or approximated, such as a script or an
    /// image not found. ``images`` is a list of ``(source, bytes, filename)`` the HTML may refer to, ``filename``
    /// choosing the media extension; nothing is read from disk. A picture takes the ``width`` and ``height`` of its
    /// attributes or inline ``style``, else its own size; one wider than the text column of the section is scaled
    /// down to it, keeping its aspect ratio, and none is scaled up.
    ///
    /// Links with a safe target and ``data:`` images are kept; a ``javascript:`` link loses its target and keeps
    /// its text, with a diagnostic. A space before or after a bold, italic, underlined or struck span stays outside
    /// the span, spaces on both sides of a span edge collapse into one (``a <s>b </s> c`` reads ``a b c``), and
    /// ``&nbsp;`` is kept. ``HtmlDiagnostic.property`` names the CSS property a diagnostic is about.
    #[staticmethod]
    #[pyo3(signature = (html, *, images=Vec::new()))]
    fn from_html<'py>(
        py: Python<'py>,
        html: &str,
        images: Vec<(String, Py<PyBytes>, String)>,
    ) -> PyResult<(Py<Self>, Bound<'py, PyTuple>)> {
        Self::imported_text(py, html, false, None, &images)
    }

    /// Read the UTF-8 HTML file at ``path`` (at most 64 MiB) and convert it to a new document; returns ``(document,
    /// diagnostics)`` where ``diagnostics`` is a tuple of ``HtmlDiagnostic`` (unsupported CSS properties and the
    /// like). ``images`` is a list of ``(source, bytes, filename)`` for ``<img src>`` values. ``FileNotFoundError``
    /// for a missing file, ``ValueError`` for input that is not UTF-8 or is too big. Static method.
    #[staticmethod]
    #[pyo3(signature = (path, *, images=Vec::new()))]
    fn open_html<'py>(
        py: Python<'py>,
        path: PathBuf,
        images: Vec<(String, Py<PyBytes>, String)>,
    ) -> PyResult<(Py<Self>, Bound<'py, PyTuple>)> {
        Self::imported_text(py, &read_import_text(path)?, false, None, &images)
    }

    /// Static method: builds a new document from CommonMark text (with GitHub tables and strikethrough) and returns
    /// ``(document, diagnostics)``. ``template`` is a ``Document`` or a path whose styles, numbering, headers and
    /// footers the new document takes, its own content is not kept; ``images`` is a list of ``(source, bytes,
    /// filename)`` the text may refer to, ``filename`` choosing the media extension, nothing is read from disk. A
    /// picture wider than the text column of the section is scaled down to it, keeping its aspect ratio; none is
    /// scaled up.
    ///
    /// Headings take ``Heading 1`` to ``Heading 6``, block quotes ``Quote``, code ``HTMLPreformatted``, lists
    /// numbering, links hyperlinks, and a table gets a header row. In a diagnostic, ``location`` is a byte range of
    /// the Markdown text such as ``"bytes 0..23"``.
    #[staticmethod]
    #[pyo3(signature = (markdown, *, template=None, images=Vec::new()))]
    fn from_markdown<'py>(
        py: Python<'py>,
        markdown: &str,
        template: Option<&Bound<'py, PyAny>>,
        images: Vec<(String, Py<PyBytes>, String)>,
    ) -> PyResult<(Py<Self>, Bound<'py, PyTuple>)> {
        Self::imported_text(py, markdown, true, template, &images)
    }

    /// Read the UTF-8 Markdown file at ``path`` (at most 64 MiB) and convert it to a new document; returns
    /// ``(document, diagnostics)`` where ``diagnostics`` is a tuple of ``HtmlDiagnostic``. ``template`` (a
    /// ``Document`` or a path) supplies the styles, numbering, headers and footers of the result; ``images`` is a
    /// list of ``(source, bytes, filename)``, and an image not listed is dropped with its alternate text kept and a
    /// diagnostic. ``FileNotFoundError`` for a missing file. Static method.
    #[staticmethod]
    #[pyo3(signature = (path, *, template=None, images=Vec::new()))]
    fn open_markdown<'py>(
        py: Python<'py>,
        path: PathBuf,
        template: Option<&Bound<'py, PyAny>>,
        images: Vec<(String, Py<PyBytes>, String)>,
    ) -> PyResult<(Py<Self>, Bound<'py, PyTuple>)> {
        Self::imported_text(py, &read_import_text(path)?, true, template, &images)
    }

    /// Parse ``html`` and insert the resulting blocks right after the body paragraph ``after``
    /// (``doc.paragraphs[-1]`` for the end); it returns a tuple of ``HtmlDiagnostic`` for what the importer dropped
    /// or did not understand (empty when nothing was). ``images`` is a list of ``(source, bytes, filename)`` that
    /// ``<img src>`` values are matched against; a picture wider than the room it is in (the text column of the
    /// section, or the table cell: its own width, else the grid columns it spans, else its share of the table's
    /// width or of the text column; less the paragraph's indents) is scaled down to it, keeping its aspect ratio, and
    /// one taller than the text height too; none is scaled up. ``ValueError`` when ``after`` is not a live paragraph of this
    /// document; under a tracked changes session the inserted content is a tracked insertion.
    #[pyo3(signature = (html, *, after, images=Vec::new()))]
    fn insert_html<'py>(
        slf: Py<Self>,
        py: Python<'py>,
        html: &str,
        after: PyRef<'_, PyParagraph>,
        images: Vec<(String, Py<PyBytes>, String)>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        if !after.belongs_to(py, &slf) {
            return Err(PyValueError::new_err(
                "after must be a live paragraph of this document",
            ));
        }
        let paragraph = after.validate(py)?;
        let mut document = slf.borrow_mut(py);
        if !document.inner.tracks_changes()
            && let ParagraphLocation::Body(index) = &paragraph
            && let Some(slot) = document.inner.content_index_of_paragraph(*index)
        {
            let dest_slot = slot + 1;
            let html_owned = html.to_owned();
            let owned_images = images
                .iter()
                .map(|(source, bytes, filename)| {
                    (
                        source.clone(),
                        bytes.bind(py).as_bytes().to_vec(),
                        filename.clone(),
                    )
                })
                .collect::<Vec<_>>();
            if let Some(diagnostics) = document.publish_blocks_edited_in_place(
                py,
                "Document.insert_html",
                crate::document::paragraph_in_place::BlockRetention::Spliced,
                move |doc| {
                    let resources = owned_images
                        .iter()
                        .map(
                            |(source, bytes, filename)| oxoffice_docx::HtmlImageResource {
                                source,
                                bytes,
                                filename,
                            },
                        )
                        .collect::<Vec<_>>();
                    doc.insert_html_in_body(dest_slot, &html_owned, &resources)
                },
            )? {
                return html_diagnostics(py, diagnostics);
            }
        }
        let location = paragraph
            .native(&document.inner)
            .map_err(|error| docx_to_pyerr(py, error))?;
        let snapshots = document
            .inner
            .story_item_snapshots()
            .map_err(|error| docx_to_pyerr(py, error))?;
        let direct = snapshots
            .iter()
            .filter(|item| {
                item.location().story() == location.story()
                    && item.is_direct_child()
                    && (location.story().kind() != oxoffice_docx::StoryKind::Body
                        || item.direct_body_index().is_some())
            })
            .collect::<Vec<_>>();
        let index = direct
            .iter()
            .position(|item| item.location() == &location)
            .ok_or_else(|| {
                PyValueError::new_err("after must be a supported direct-child paragraph")
            })?;
        let destination = direct.get(index + 1).map_or_else(
            || oxoffice_docx::ContentLocation::end(location.story().clone()),
            |item| item.location().clone(),
        );
        let resources = images
            .iter()
            .map(
                |(source, bytes, filename)| oxoffice_docx::HtmlImageResource {
                    source,
                    bytes: bytes.bind(py).as_bytes(),
                    filename,
                },
            )
            .collect::<Vec<_>>();
        let mut candidate = document.inner.clone_for_staging();
        let result = py
            .detach(|| candidate.insert_html_fragment(&destination, html, &resources))
            .map_err(|error| docx_to_pyerr(py, error))?;
        let diagnostics = html_diagnostics(py, result.diagnostics)?;
        candidate
            .mark_body_insertion_since(&document.inner)
            .map_err(|error| docx_to_pyerr(py, error))?;
        document.publish_api_candidate(py, candidate, "Document.insert_html")?;
        Ok(diagnostics)
    }

    /// Sign current typed content with DER or one unencrypted PKCS#8/X.509 PEM block.
    ///
    /// ``private_key`` is the bytes of an RSA key in PKCS#8, ``certificate`` the bytes of an X.509 certificate. The
    /// signature covers every part and relationship and is in the document when the call returns; it returns the
    /// report ``verify_signatures`` returns for it. A document that already holds a signature raises ``PackageError``.
    /// A report is a dict: ``signature_part``, ``signer`` (``subject``, ``issuer``, ``serial_number``),
    /// ``cryptographically_valid``, ``coverage_complete``, ``covered_parts``, ``covered_relationships`` and
    /// ``issues``, a list of ``{"kind": ..., "details": {...}}`` such as ``changed_reference`` or
    /// ``uncovered_relationship``.
    fn sign(
        &mut self,
        private_key: &[u8],
        certificate: &[u8],
        py: Python<'_>,
    ) -> PyResult<Py<pyo3::types::PyDict>> {
        let mut candidate = self.inner.clone_for_staging();
        let report = py
            .detach(|| candidate.sign(private_key, certificate))
            .map_err(|error| docx_to_pyerr(py, error))?;
        let result = oxoffice_py_support::signature_report_to_py(py, &report)?;
        let prepared =
            self.prepare_word_revision(py, &candidate, "Document.sign", WordPublication::Signing)?;
        self.commit_word_revision(prepared)?;
        self.install_inner(candidate);
        Ok(result)
    }

    /// Verify serialized current content, without publishing state or asserting chain trust. It returns one report
    /// (the dict ``sign`` describes) for each signature, an empty tuple when the document is unsigned. It checks the
    /// document as it is now, so an edit made after signing shows in ``issues``.
    fn verify_signatures(&self, py: Python<'_>) -> PyResult<Py<PyTuple>> {
        let reports = py
            .detach(|| {
                let mut current = self.inner.clone_for_staging();
                let bytes = current.to_bytes()?;
                oxoffice_docx::Document::from_bytes(&bytes)?
                    .verify_signatures()
                    .map_err(oxoffice_docx::Error::from)
            })
            .map_err(|error| docx_to_pyerr(py, error))?;
        let reports = reports
            .iter()
            .map(|report| oxoffice_py_support::signature_report_to_py(py, report))
            .collect::<PyResult<Vec<_>>>()?;
        Ok(PyTuple::new(py, reports)?.unbind())
    }

    /// Save to ``path``, a filesystem path or a binary stream (a ``BytesIO``, ``open(f, "wb")``). A document opened
    /// from a file refuses to replace that file unless ``overwrite_source`` is true, unlike python-docx. Even then it
    /// raises ``PackageError``, writing nothing, if that file holds other bytes than the document was opened from
    /// (someone else saved it since): open it again and redo the edits. A document opened with a password
    /// (``open_encrypted``) is saved with the same password; ``remove_password()`` first writes a plain file, and a
    /// stream cannot take a protected file (use ``to_encrypted_bytes``). A signed document that was edited keeps
    /// its signatures marked invalid, and ``verify_signatures`` reports them invalid.
    ///
    /// The refusal holds however the path is spelled or linked. A path ending ``.docx``, ``.docm``, ``.dotx`` or
    /// ``.dotm`` writes that package class (a template saved as ``.docx`` becomes a document); any other extension
    /// keeps the class the document has. A document with a VBA project refuses a macro-free extension. A ``.pdf``
    /// path raises ``ValueError``: use ``to_pdf``. The file is replaced atomically and keeps its mode.
    #[pyo3(signature = (path, *, overwrite_source = false))]
    fn save(
        &mut self,
        path: &Bound<'_, PyAny>,
        overwrite_source: bool,
        py: Python<'_>,
    ) -> PyResult<()> {
        if let Ok(path) = path.extract::<PathBuf>() {
            if path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
            {
                return Err(PyValueError::new_err(
                    "use to_pdf() to export a PDF instead of save()",
                ));
            }
            let options = oxoffice_docx::SaveOptions { overwrite_source };
            return py
                .detach(|| self.inner.save_with_options(path, options))
                .map_err(|error| docx_to_pyerr(py, error));
        }
        let write = path.getattr("write").map_err(|_| PyTypeError::new_err(
            "save requires a filesystem path or binary writable stream; use stream.write(document.to_bytes())",
        ))?;
        if self.inner.is_password_protected() {
            return Err(PyValueError::new_err(
                "the document was opened with a password, and a stream would get it plain: call remove_password() first, or write to_encrypted_bytes(password)",
            ));
        }
        let bytes = self
            .inner
            .to_bytes()
            .map_err(|error| docx_to_pyerr(py, error))?;
        let written = write.call1((PyBytes::new(py, &bytes),))?;
        if written.extract::<usize>().ok() != Some(bytes.len()) {
            return Err(pyo3::exceptions::PyOSError::new_err(
                "binary stream write returned a short or invalid byte count",
            ));
        }
        Ok(())
    }

    /// Whether ``save`` writes the file protected by a password: true for a file opened with a password
    /// (``open_encrypted``, ``from_encrypted_bytes``) or after ``save_encrypted``, until ``remove_password()``.
    #[getter]
    fn is_password_protected(&self) -> bool {
        self.inner.is_password_protected()
    }

    /// Makes the next ``save`` write a plain file: a document opened with a password is otherwise saved with the same
    /// password. ``save_encrypted`` is unchanged, and makes its password the one later saves keep.
    fn remove_password(&mut self) {
        self.inner.remove_password();
    }

    /// Save to ``path`` protected by ``password``, refusing the file the document was opened from as ``save`` does
    /// (``overwrite_source=True`` replaces it). Later ``save`` calls keep this password.
    #[pyo3(signature = (path, password, *, overwrite_source = false))]
    fn save_encrypted(
        &self,
        py: Python<'_>,
        path: PathBuf,
        password: &str,
        overwrite_source: bool,
    ) -> PyResult<()> {
        let options = oxoffice_docx::SaveOptions { overwrite_source };
        py.detach(|| {
            self.inner
                .save_encrypted_with_options(path, password, options)
        })
        .map_err(|error| docx_to_pyerr(py, error))
    }

    /// The bytes of the document protected by ``password``.
    fn to_encrypted_bytes<'py>(
        &self,
        py: Python<'py>,
        password: &str,
    ) -> PyResult<Bound<'py, PyBytes>> {
        py.detach(|| self.inner.to_encrypted_bytes(password))
            .map(|bytes| PyBytes::new(py, &bytes))
            .map_err(|error| docx_to_pyerr(py, error))
    }

    /// Serializes the document to the bytes of a ``.docx`` file, always plain, also for a document opened with a
    /// password (``to_encrypted_bytes`` protects it); the document stays open and unchanged.
    #[pyo3(name = "to_bytes")]
    fn serialize<'py>(&mut self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        py.detach(|| self.inner.to_bytes())
            .map(|bytes| PyBytes::new(py, &bytes))
            .map_err(|error| docx_to_pyerr(py, error))
    }

    /// The body as a complete HTML document: comments, notes, headers and footers are left out (``oxoffice docx
    /// convert`` appends them); equations are written as MathML; a chart is written as a table of its cached data.
    fn to_html(&self, py: Python<'_>) -> String {
        py.detach(|| self.inner.to_html())
    }
    /// The body as Markdown: comments, notes, headers and footers are left out (``oxoffice docx convert`` appends
    /// them); equations are written as LaTeX; a chart is written as a table of its cached data.
    fn to_markdown(&self, py: Python<'_>) -> String {
        py.detach(|| self.inner.to_markdown())
    }
    /// A method, not a property: returns the accepted-view text of the body as one string. A paragraph ends with a
    /// newline, a table row is one line whose cell paragraphs end with a tab, tracked insertions are included and
    /// tracked deletions are left out. Headers, footers and notes are not included; see ``text_report``.
    fn text(&self, py: Python<'_>) -> String {
        py.detach(|| self.inner.text_report().text)
    }
    /// The body text of ``text`` followed by the other stories, each under a ``--- kind (part name) ---`` line, as a
    /// ``TextReport`` (``text``, ``scope``, ``revision_view`` always ``"accepted"``, ``diagnostics``). When a story
    /// part cannot be read (cut short, or with another root element than its kind has), it is left out and ``diagnostics`` names it, the other stories are kept and ``scope`` is
    /// ``"partial"``; when the other stories cannot be read at all, ``scope`` is ``"main"`` and only the body is
    /// returned.
    fn text_report(&self, py: Python<'_>) -> PyTextReport {
        py.detach(|| self.inner.text_report()).into()
    }
    /// The lines of a part of the body, by body index (``oxoffice docx text --range --section --grep --context``):
    /// the indexes ``body_range`` (first and last, inclusive; a last index past the end is cut), the section whose
    /// heading reads ``section`` (see ``section_range``), the indexes whose accepted text contains ``grep`` with
    /// ``context`` indexes around each. Every filter given applies. The other stories are not read. Raises when the
    /// range starts past the body or ends before it starts, when the section matches no heading or several, and for
    /// an empty ``grep``.
    #[pyo3(signature = (*, body_range = None, section = None, grep = None, ignore_case = false, context = 0))]
    fn select_text(
        &self,
        py: Python<'_>,
        body_range: Option<(usize, usize)>,
        section: Option<String>,
        grep: Option<String>,
        ignore_case: bool,
        context: usize,
    ) -> PyResult<PyTextSelection> {
        let select = oxoffice_docx::TextSelect {
            range: body_range,
            section: section.as_deref(),
            grep: grep.as_deref(),
            ignore_case,
            context,
        };
        py.detach(|| self.inner.select_text(&select))
            .map(Into::into)
            .map_err(|error| docx_to_pyerr(py, error))
    }
    /// First and last body index of a heading and what it holds, down to the next heading of its level or higher (to
    /// the end of the body for the last). ``heading`` is matched exactly, then without regard to case; no match, or
    /// several, raises with the candidate headings.
    fn section_range(&self, py: Python<'_>, heading: &str) -> PyResult<(usize, usize)> {
        py.detach(|| self.inner.section_range(heading))
            .map(|(_, range)| range)
            .map_err(|error| docx_to_pyerr(py, error))
    }
    /// The headings alone (``oxoffice docx text --outline``), each with its body index, level, style and, with
    /// ``pages``, its page: the document is laid out with the bundled fonts, as ``page_count`` and ``inspect`` do;
    /// ``pages=False`` lays nothing out. The filters are those of ``select_text``.
    #[pyo3(signature = (*, pages = true, body_range = None, section = None, grep = None, ignore_case = false))]
    fn outline<'py>(
        &self,
        py: Python<'py>,
        pages: bool,
        body_range: Option<(usize, usize)>,
        section: Option<String>,
        grep: Option<String>,
        ignore_case: bool,
    ) -> PyResult<Bound<'py, PyTuple>> {
        let select = oxoffice_docx::TextSelect {
            range: body_range,
            section: section.as_deref(),
            grep: grep.as_deref(),
            ignore_case,
            context: 0,
        };
        let entries = py
            .detach(|| self.inner.outline(&select, pages))
            .map_err(|error| docx_to_pyerr(py, error))?;
        PyTuple::new(
            py,
            entries
                .into_iter()
                .map(|entry| Py::new(py, PyOutlineEntry::from(entry)))
                .collect::<PyResult<Vec<_>>>()?,
        )
    }
    /// A method, not a property: returns the number of whitespace-separated words of the accepted body text as an
    /// ``int`` (tracked insertions counted, deletions not). Headers, footers and notes are not counted.
    fn word_count(&self) -> usize {
        self.inner.word_count()
    }
    /// Returns the number of characters of the body and its tables, as Word counts them; ``include_spaces=False``
    /// leaves the spaces out.
    #[pyo3(signature = (*, include_spaces = true))]
    fn character_count(&self, include_spaces: bool) -> usize {
        self.inner.character_count(include_spaces)
    }
    /// Checks the package and the document against the rules oxoffice knows and returns a ``ValidationReport``:
    /// ``findings`` (each with a ``severity`` of ``"error"`` or ``"warning"`` and a ``message``) and ``is_valid``. It
    /// checks the document as a save would write it now, with the checks of ``oxoffice docx validate``. A missing
    /// title or author is only a warning.
    fn validate(&self, py: Python<'_>) -> PyResult<PyValidationReport> {
        py.detach(|| self.inner.validate())
            .map(Into::into)
            .map_err(|error| docx_to_pyerr(py, error))
    }
    /// Exports the document to OpenDocument Text and returns an ``OdtExportResult`` (``bytes``, ``diagnostics``);
    /// each ``OdtDiagnostic`` (``path``, ``message``) names something that was dropped. Equations are kept (LibreOffice
    /// reads them back as equations).
    fn to_odt(&self, py: Python<'_>) -> PyResult<PyOdtExportResult> {
        let result = py
            .detach(|| self.inner.to_odt_bytes())
            .map_err(|error| docx_to_pyerr(py, error))?;
        Ok(PyOdtExportResult {
            bytes: result.bytes,
            diagnostics: result
                .diagnostics
                .into_iter()
                .map(|d| PyOdtDiagnostic {
                    path: d.path,
                    message: d.message,
                })
                .collect(),
        })
    }
    /// Exports the document to RTF and returns an ``RtfExportResult`` (``bytes``, ``diagnostics``); each
    /// ``RtfDiagnostic`` (``offset``, ``destination``, ``message``) names something that was dropped. Equations are
    /// kept (Word reads them back as equations), and so are the paragraph styles and each section's page size,
    /// orientation, margins and columns.
    fn to_rtf(&self, py: Python<'_>) -> PyResult<PyRtfExportResult> {
        let result = py
            .detach(|| self.inner.to_rtf_bytes())
            .map_err(|error| docx_to_pyerr(py, error))?;
        Ok(PyRtfExportResult {
            bytes: result.bytes,
            diagnostics: result
                .diagnostics
                .into_iter()
                .map(|d| PyRtfDiagnostic {
                    offset: d.offset,
                    destination: d.destination,
                    message: d.message,
                })
                .collect(),
        })
    }
    /// Exports the document to EPUB and returns an ``EpubExportResult`` (``bytes``, ``diagnostics``); each
    /// ``EpubDiagnostic`` (``path``, ``message``) names something that was dropped or simplified.
    fn to_epub(&self, py: Python<'_>) -> PyResult<PyEpubExportResult> {
        let result = py
            .detach(|| self.inner.to_epub_bytes())
            .map_err(|error| docx_to_pyerr(py, error))?;
        Ok(PyEpubExportResult {
            bytes: result.bytes,
            diagnostics: result
                .diagnostics
                .into_iter()
                .map(|d| PyEpubDiagnostic {
                    path: d.path,
                    message: d.message,
                })
                .collect(),
        })
    }
    /// The number of pages of oxoffice's own layout of the document, an ``int``. The keyword arguments choose the
    /// fonts as for ``to_pdf`` (``system_fonts`` and ``bundled_fonts_only`` exclude each other, ``ValueError``; a
    /// missing ``font_dir`` raises ``FileNotFoundError``), so the count can differ with other fonts.
    #[pyo3(signature = (*, fonts = None, font_dir = None, font_dirs = None, system_fonts = false, bundled_fonts_only = false))]
    fn page_count<'py>(
        &self,
        py: Python<'py>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        system_fonts: bool,
        bundled_fonts_only: bool,
    ) -> PyResult<usize> {
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });
        let options = with_font_switches(
            oxoffice_docx::RenderOptions::default(),
            system_fonts,
            bundled_fonts_only,
        )?;
        py.detach(|| {
            self.inner
                .layout_for_render(refs.as_deref().unwrap_or(&[]), options)
                .map(|layout| layout.layout.pages.len())
        })
        .map_err(|error| docx_to_pyerr(py, error))
    }
    /// The zero-based pages that hold a text (every body item whose accepted text contains it, a table by all its
    /// cells) or a body item (``body_index``), ascending and each once: the argument of ``render_pages(pages=...)``,
    /// so a render of the pages around a text needs no page computed first. Pages are those of the layout with the
    /// bundled fonts only (the same on every machine, as ``page_count`` with ``bundled_fonts_only``), which can
    /// differ from the pages of the CLI (one-based, system fonts unless ``--bundled-fonts-only``). Only the body is
    /// searched, not headers, footers, text boxes or notes. In a table a text gives the pages its matching cells
    /// start on, a body index every page of the table; in a block content control (a table of contents) a text gives
    /// the pages of the paragraphs that hold it, a body index every page the control spans. Exactly one of ``text``
    /// and ``body_index`` (else ``ValueError``); a body index past the body raises ``DocxError``, a text found
    /// nowhere in the body gives ``[]``.
    #[pyo3(signature = (text = None, *, body_index = None, ignore_case = false))]
    fn pages_holding(
        &self,
        py: Python<'_>,
        text: Option<&str>,
        body_index: Option<usize>,
        ignore_case: bool,
    ) -> PyResult<Vec<usize>> {
        let target = match (text, body_index) {
            (Some(text), None) => oxoffice_docx::PageTarget::Text { text, ignore_case },
            (None, Some(index)) => oxoffice_docx::PageTarget::BodyIndex(index),
            _ => {
                return Err(PyValueError::new_err(
                    "give exactly one of text and body_index",
                ));
            }
        };
        py.detach(|| {
            let layout = self.inner.layout_deterministic()?;
            self.inner
                .pages_holding(&layout, target)
                .map(|found| found.pages.into_iter().map(|page| page - 1).collect())
        })
        .map_err(|error| docx_to_pyerr(py, error))
    }

    /// The zero-based pages of this document that are not drawn as the same page of ``other``, an earlier version of
    /// it: the check after an edit, and the argument of ``render_pages(pages=...)``. Pages are compared by position,
    /// by what they draw (a text and a formatting change alike), with the bundled fonts only. A page past the end of
    /// ``other`` is changed; a change that moves the text of the following pages marks them too. Compare
    /// ``page_count`` of both for a different page count.
    fn changed_pages(&self, py: Python<'_>, other: PyRef<'_, PyDocument>) -> PyResult<Vec<usize>> {
        let other = &other.inner;
        py.detach(|| self.inner.changed_pages(other).map(|found| found.changed))
            .map_err(|error| docx_to_pyerr(py, error))
    }

    /// One PNG of the zero-based ``pages`` (all by default) as thumbnails numbered with their one-based page number,
    /// in a grid of ``columns`` (0 chooses the number that makes them largest). ``dpi`` is the most the thumbnails
    /// use; the longest side of the image stays within ``max_size`` pixels, the thumbnails shrinking to fit, and a
    /// selection too large to read, or a page that does not exist, raises ``DocxError``. Bundled fonts only; pages
    /// are zero-based, labels one-based.
    #[pyo3(signature = (pages = None, *, dpi = 150.0, columns = 0, max_size = 1600))]
    fn contact_sheet<'py>(
        &self,
        py: Python<'py>,
        pages: Option<Vec<usize>>,
        dpi: f64,
        columns: usize,
        max_size: u32,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let options = oxoffice_docx::ContactSheetOptions {
            dpi,
            columns,
            max_width: max_size,
            max_height: max_size,
        };
        py.detach(|| self.inner.contact_sheet(pages.as_deref(), options))
            .map(|sheet| PyBytes::new(py, &sheet.png))
            .map_err(|error| docx_to_pyerr(py, error))
    }
    /// Render ``{{ path }}`` tags from data; comments are left as written. It returns the number of tags rendered.
    ///
    /// A tag may span runs; the text takes the format of its first run. ``{% for x in path %}`` and ``{% if path %}``
    /// blocks are closed by ``{% endfor %}`` and ``{% endif %}``, and each marker sits alone in its paragraph or
    /// table row. Values are written as JSON writes them (``3``, ``1.5``, ``true``): pass a string to control the
    /// format. A missing path, a marker that is not alone or one that is not closed raises ``ValueError`` naming the
    /// problem, and the document is left unchanged.
    #[pyo3(signature = (data, *, grammar_version=None))]
    fn render_template(
        &mut self,
        py: Python<'_>,
        data: &Bound<'_, PyAny>,
        grammar_version: Option<u32>,
    ) -> PyResult<usize> {
        if !data.is_instance_of::<PyDict>() {
            return Err(PyTypeError::new_err(
                "render_template data must be a dict with string keys",
            ));
        }
        let data = template_value(data, "data", &mut Vec::new())?;
        let before = self
            .inner
            .to_bytes()
            .map_err(|error| docx_to_pyerr(py, error))?;
        let mut candidate = self.inner.clone_for_staging();
        let count = py
            .detach(|| match grammar_version {
                None => candidate.render_template(&data),
                Some(version) => candidate.render_template_versioned(&data, version),
            })
            .map_err(|error| template_render_pyerr(py, error))?;
        let after = candidate
            .to_bytes()
            .map_err(|error| docx_to_pyerr(py, error))?;
        if after != before {
            let prepared = self.prepare_word_revision(
                py,
                &candidate,
                "Document.render_template",
                crate::document::WordPublication::Conservative,
            )?;
            self.commit_word_revision(prepared)?;
            self.install_inner(candidate);
        }
        Ok(count)
    }

    /// Report the issues of the form's fields. With the fallback, a date control in another language is read as
    /// fill_form writes it: its shown date must be the one the fallback's names give.
    ///
    /// A form is the body content controls (by tag) and the legacy form fields of every story, checked against the
    /// ``FormFieldRule`` list passed each call: the file stores no rules. Nothing changes. Each
    /// ``FormValidationIssue`` (``target``, ``source_part``, ``ordinal``, ``message``) is an empty required field
    /// (``"required value is empty"``) or a value its control does not accept (``"current form value is invalid"``).
    /// The whole document is read on each call, so pass every rule in one call.
    #[pyo3(signature = (rules, *, date_names_fallback=None))]
    fn validate_form<'py>(
        &self,
        py: Python<'py>,
        rules: &Bound<'_, PyAny>,
        date_names_fallback: Option<String>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        let rules = copied_rules(py, rules)?;
        let options = value_options(date_names_fallback);
        let issues = self
            .inner
            .validate_form_with_options(&rules, &options)
            .map_err(|error| docx_to_pyerr(py, error))?;
        let issues = issues
            .into_iter()
            .map(|issue| issue_to_py(py, issue))
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, issues)
    }

    /// Write the assignments' values.
    ///
    /// Each ``FormFieldAssignment`` names a target that a rule names and a ``FormFieldValue``: ``text`` for a text
    /// field, a date control or a combo box or drop-down control (one of its items, by value or display text),
    /// ``checked`` for a check box, ``selected_index`` for a legacy drop-down. It returns, for each assignment, the
    /// number of fields reached. It does not check ``required``: run ``validate_form`` after. It is all or nothing:
    /// an unknown target, a target no rule names or a value of the wrong kind raises ``DocxError`` and changes
    /// nothing.
    #[pyo3(signature = (rules, assignments, *, date_names_fallback=None))]
    fn fill_form(
        &mut self,
        py: Python<'_>,
        rules: &Bound<'_, PyAny>,
        assignments: &Bound<'_, PyAny>,
        date_names_fallback: Option<String>,
    ) -> PyResult<Py<PyTuple>> {
        self.inner
            .refuse_under_tracked_changes("Document.fill_form")
            .map_err(|error| docx_to_pyerr(py, error))?;
        let rules = copied_rules(py, rules)?;
        let assignments = copied_assignments(py, assignments)?;
        let options = value_options(date_names_fallback);
        if let Some(counts) =
            self.publish_form_edited_in_place(py, "Document.fill_form", |document| {
                document.fill_form_in_blocks_with_options(&rules, &assignments, &options)
            })?
        {
            return Ok(PyTuple::new(py, counts)?.unbind());
        }
        let mut candidate = self.inner.clone_for_staging();
        let counts = candidate
            .fill_form_with_options(&rules, &assignments, &options)
            .map_err(|error| docx_to_pyerr(py, error))?;
        let result = PyTuple::new(py, counts)?.unbind();
        self.publish_form_candidate(
            py,
            candidate,
            "Document.fill_form",
            WordPublication::ModernFormValues,
        )?;
        Ok(result)
    }

    /// Write the rules' reset values.
    ///
    /// Each rule's ``FormResetValue`` is a ``value`` or, for content controls only, a ``placeholder`` text. It
    /// returns, for each rule, the number of fields reached, does not check ``required`` and is all or nothing.
    #[pyo3(signature = (rules, *, date_names_fallback=None))]
    fn reset_form(
        &mut self,
        py: Python<'_>,
        rules: &Bound<'_, PyAny>,
        date_names_fallback: Option<String>,
    ) -> PyResult<Py<PyTuple>> {
        self.inner
            .refuse_under_tracked_changes("Document.reset_form")
            .map_err(|error| docx_to_pyerr(py, error))?;
        let rules = copied_rules(py, rules)?;
        let options = value_options(date_names_fallback);
        if let Some(counts) =
            self.publish_form_edited_in_place(py, "Document.reset_form", |document| {
                document.reset_form_in_blocks_with_options(&rules, &options)
            })?
        {
            return Ok(PyTuple::new(py, counts)?.unbind());
        }
        let mut candidate = self.inner.clone_for_staging();
        let counts = candidate
            .reset_form_with_options(&rules, &options)
            .map_err(|error| docx_to_pyerr(py, error))?;
        let result = PyTuple::new(py, counts)?.unbind();
        self.publish_form_candidate(
            py,
            candidate,
            "Document.reset_form",
            WordPublication::ModernFormValues,
        )?;
        Ok(result)
    }

    /// Protect the document for forms when validate_form reports no issue, read with the same fallback.
    ///
    /// ``protection`` must be a ``DocumentProtection`` of mode ``"forms"`` (``DocxError`` for another mode), and an
    /// invalid form is refused with nothing changed.
    #[pyo3(signature = (rules, protection, *, date_names_fallback=None))]
    fn protect_form(
        &mut self,
        py: Python<'_>,
        rules: &Bound<'_, PyAny>,
        protection: &PyDocumentProtection,
        date_names_fallback: Option<String>,
    ) -> PyResult<()> {
        self.inner
            .refuse_under_tracked_changes("Document.protect_form")
            .map_err(|error| docx_to_pyerr(py, error))?;
        let rules = copied_rules(py, rules)?;
        let protection = protection.inner.clone();
        // It validates, then writes the settings in place, as
        // set_document_protection: no handle reads them.
        self.inner
            .protect_form_with_options(&rules, protection, &value_options(date_names_fallback))
            .map_err(|error| docx_to_pyerr(py, error))
    }

    /// The document's Restrict Editing settings as a ``DocumentProtection``, or ``None`` when it has none.
    #[getter]
    fn document_protection(&self) -> Option<PyDocumentProtection> {
        self.inner
            .document_protection()
            .cloned()
            .map(|inner| PyDocumentProtection { inner })
    }

    /// Writes Word's Restrict Editing setting (``w:documentProtection``) from a ``DocumentProtection``, replacing the
    /// one in the file. It derives no password and writes no revision, also under ``track_changes``; read it back
    /// with ``document_protection``.
    fn set_document_protection(
        &mut self,
        py: Python<'_>,
        value: &PyDocumentProtection,
    ) -> PyResult<()> {
        // Settings only: no handle reads them, so the edit publishes nothing.
        self.inner
            .set_document_protection(value.inner.clone())
            .map_err(|error| docx_to_pyerr(py, error))
    }

    /// Remove the document protection (Word's Restrict Editing) and return the ``DocumentProtection`` that was set,
    /// or ``None`` when the document had none.
    fn remove_document_protection(
        &mut self,
        py: Python<'_>,
    ) -> PyResult<Option<Py<PyDocumentProtection>>> {
        // Py::new runs before publication. Allocation failure here is a source
        // ordering counterfactual, not an observed allocation RED.
        let snapshot = self
            .inner
            .document_protection()
            .cloned()
            .map(|inner| Py::new(py, PyDocumentProtection { inner }))
            .transpose()?;
        self.inner
            .remove_document_protection()
            .map_err(|error| docx_to_pyerr(py, error))?;
        Ok(snapshot)
    }

    /// Marks ``range``, a ``StoryRunRange``, as editable by one ``editor`` (an account) or one ``group`` (such as
    /// ``"everyone"``) in a document under Restrict Editing, and returns the range id. Exactly one of ``editor`` and
    /// ``group`` is required (``DocxError`` otherwise), and the call retires the story item handles.
    #[pyo3(
        signature = (range, *, editor=None, group=None),
        text_signature = "($self, range, *, editor=None, group=None)"
    )]
    fn add_story_permission_range(
        &mut self,
        py: Python<'_>,
        range: &Bound<'_, PyAny>,
        editor: Option<String>,
        group: Option<String>,
    ) -> PyResult<Py<PyInt>> {
        let range = range
            .cast::<PyStoryRunRange>()
            .map_err(|_| PyTypeError::new_err("range must be a StoryRunRange"))?;
        let range = range.borrow();
        let in_place = (
            self.in_place_location(py, &range.start.item)?,
            self.in_place_location(py, &range.end.item)?,
        );
        if let (Some(start), Some(end)) = in_place
            && start == end
            && let Some(block) = self.story_item_block(py, &start)?
        {
            let in_place = oxoffice_docx::StoryRunRange {
                start: oxoffice_docx::StoryRunPosition {
                    location: start,
                    run_index: range.start.run_index,
                },
                end: oxoffice_docx::StoryRunPosition {
                    location: end,
                    run_index: range.end.run_index,
                },
            };
            if let Some(id) = self.publish_blocks_edited_in_place(
                py,
                "Document.add_story_permission_range",
                super::paragraph_in_place::BlockRetention::EditedParagraphKeepsItsOwner,
                |document| {
                    document.add_story_permission_range_in_block(
                        editor.as_deref(),
                        group.as_deref(),
                        &in_place,
                        block,
                    )
                },
            )? {
                return Ok(id.into_pyobject(py)?.unbind());
            }
        }
        let start = oxoffice_docx::StoryRunPosition {
            location: self.native_location(py, &range.start.item)?,
            run_index: range.start.run_index,
        };
        let end = oxoffice_docx::StoryRunPosition {
            location: self.native_location(py, &range.end.item)?,
            run_index: range.end.run_index,
        };
        drop(range);
        let native = oxoffice_docx::StoryRunRange { start, end };
        let mut candidate = self.inner.clone_for_staging();
        let id = candidate
            .add_story_permission_range(editor.as_deref(), group.as_deref(), native)
            .map_err(|error| docx_to_pyerr(py, error))?;
        let id = id.into_pyobject(py)?.unbind();
        self.publish_api_candidate(py, candidate, "Document.add_story_permission_range")?;
        Ok(id)
    }

    /// Set values by tag, then by alias. A key that is neither the tag nor the alias of any control raises
    /// ``KeyError`` naming the unknown keys, and nothing changes; ``ignore_unknown=True`` skips such keys, for one
    /// dictionary bound to several templates. For ``date_names_fallback`` see set_content_control_value_by_tag.
    #[pyo3(signature = (values, *, date_names_fallback=None, ignore_unknown=false))]
    fn bind_content_controls(
        &mut self,
        py: Python<'_>,
        values: &Bound<'_, PyDict>,
        date_names_fallback: Option<String>,
        ignore_unknown: bool,
    ) -> PyResult<Py<PyInt>> {
        self.inner
            .refuse_under_tracked_changes("Document.bind_content_controls")
            .map_err(|error| docx_to_pyerr(py, error))?;
        let values = values
            .iter()
            .map(|(key, value)| Ok((key.extract::<String>()?, value.extract::<String>()?)))
            .collect::<PyResult<HashMap<_, _>>>()?;
        // The unknown keys are checked here, so the Rust call skips its own scan.
        let options = value_options(date_names_fallback).with_ignore_unknown();
        if !ignore_unknown {
            let unknown = self.inner.unknown_content_control_keys(&values);
            if !unknown.is_empty() {
                return Err(pyo3::exceptions::PyKeyError::new_err(format!(
                    "no content control has the tag or alias {}",
                    unknown
                        .iter()
                        .map(|key| format!("{key:?}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )));
            }
        }
        let mut candidate = self.inner.clone_for_staging();
        let count = py
            .detach(|| candidate.bind_content_controls_with_options(&values, &options))
            .map_err(|error| docx_to_pyerr(py, error))?;
        let result = count.into_pyobject(py)?.unbind();
        self.publish_form_candidate(
            py,
            candidate,
            "Document.bind_content_controls",
            WordPublication::FormValues,
        )?;
        Ok(result)
    }

    /// A method, not a property: returns a tuple of the document's legacy form fields (Word's ``FORMTEXT``,
    /// ``FORMCHECKBOX`` and ``FORMDROPDOWN`` fields, in every story) as ``LegacyFormField`` (``name``, ``type``,
    /// ``value``, ``default_value``, ``choices``, ``source_part``, ``ordinal``...); empty when there are none. Use
    /// ``source_part`` and ``ordinal`` to address one in ``set_legacy_form_field_value``.
    fn legacy_form_fields<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let fields = self
            .inner
            .legacy_form_fields_with_defaults()
            .map_err(|error| docx_to_pyerr(py, error))?;
        let fields = fields
            .into_iter()
            .map(|(field, default_value)| {
                Py::new(py, PyLegacyFormField::from_info(py, field, default_value)?)
            })
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, fields)
    }

    // Bibliography; the bodies are in `bibliography.rs`.

    /// Returns a tuple of ``BibliographySourceInfo``, one per source in the bibliography sources part, empty when
    /// there are none. ``supported`` is a ``BibliographySource`` for a source that can be edited whole and ``None``
    /// otherwise, and ``diagnostics`` says why.
    fn bibliography_sources<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        self.bibliography_sources_impl(py)
    }

    /// Add a source and return its GUID: the one it holds, or one derived from its content when it holds none.
    fn add_bibliography_source(
        &mut self,
        py: Python<'_>,
        source: &Bound<'_, PyAny>,
    ) -> PyResult<String> {
        self.add_bibliography_source_impl(py, source)
    }

    /// Replace the source with the same tag, keeping its GUID: an empty ``guid`` is the one the source has.
    fn replace_bibliography_source(
        &mut self,
        py: Python<'_>,
        source: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        self.replace_bibliography_source_impl(py, source)
    }

    /// Remove the bibliography source whose tag is ``tag``. ``DocxError`` when the document has no source with that
    /// tag.
    fn remove_bibliography_source(&mut self, py: Python<'_>, tag: &str) -> PyResult<()> {
        self.remove_bibliography_source_impl(py, tag)
    }

    /// Returns the ``BibliographyStyleInfo`` (``style_key``, ``style_path``, ``locale``, ``supported_style``) of the
    /// document's bibliography style, or ``None`` when none is set.
    fn bibliography_style(&self, py: Python<'_>) -> PyResult<Option<PyBibliographyStyleInfo>> {
        self.bibliography_style_impl(py)
    }

    /// Set the style, and the selectors of every bibliography in the document.
    ///
    /// ``style`` is one of the twelve names listed on ``BibliographyStyleInfo`` (``ValueError`` otherwise, naming
    /// them). ``locale`` and ``locale_filter`` are Windows locale ids (1033 is en-US).
    #[pyo3(signature = (style, *, locale = None, locale_filter = None, tags = None))]
    fn set_bibliography_options(
        &mut self,
        py: Python<'_>,
        style: &str,
        locale: Option<u32>,
        locale_filter: Option<u32>,
        tags: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        self.inner
            .refuse_under_tracked_changes("Document.set_bibliography_options")
            .map_err(|error| docx_to_pyerr(py, error))?;
        self.set_bibliography_options_impl(py, style, locale, locale_filter, tags)
    }

    /// Inserts a ``CITATION`` field at ``position``, a ``StoryRunPosition`` (the run boundary ``run_index`` of a
    /// paragraph item), for ``sources``, a list of tags or ``CitationSource`` objects. The tags are not checked
    /// against ``bibliography_sources``, an empty list raises ``DocxError``, and ``locale`` is a Windows LCID such as
    /// 1033. It raises ``DocxError`` under ``track_changes``, where it is not recorded yet.
    #[pyo3(signature = (position, sources, *, locale = None))]
    fn insert_citation(
        &mut self,
        py: Python<'_>,
        position: &Bound<'_, PyAny>,
        sources: &Bound<'_, PyAny>,
        locale: Option<u32>,
    ) -> PyResult<()> {
        self.insert_citation_impl(py, position, sources, locale)
    }

    /// Cite right after the ``occurrence``-th match of ``text`` in the main story, found as ``add_comment_on_text``
    /// finds its anchor.
    #[pyo3(signature = (text, sources, *, occurrence = 0, locale = None))]
    fn insert_citation_after_text(
        &mut self,
        py: Python<'_>,
        text: &str,
        sources: &Bound<'_, PyAny>,
        occurrence: usize,
        locale: Option<u32>,
    ) -> PyResult<()> {
        self.inner
            .refuse_under_tracked_changes("Document.insert_citation_after_text")
            .map_err(|error| docx_to_pyerr(py, error))?;
        self.insert_citation_after_text_impl(py, text, sources, occurrence, locale)
    }

    /// Insert a bibliography where ``insert_content`` would put content (a body index, a ``StoryItem`` or a
    /// ``Story``), and set the style, a name listed on ``BibliographyStyleInfo``.
    #[pyo3(signature = (destination, style, *, locale = None, locale_filter = None, tags = None))]
    #[allow(clippy::too_many_arguments)]
    fn insert_bibliography(
        &mut self,
        py: Python<'_>,
        destination: &Bound<'_, PyAny>,
        style: &str,
        locale: Option<u32>,
        locale_filter: Option<u32>,
        tags: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        self.insert_bibliography_impl(py, destination, style, locale, locale_filter, tags)
    }

    /// Rebuild every citation and bibliography result. A field not covered yet fails the whole update and changes
    /// nothing.
    ///
    /// A citation or bibliography field that names no locale takes ``default_locale`` (a Windows locale id such as
    /// 1033); without it, such a field raises ``DocxError``. Every source kind is covered in the ``"apa6"`` style;
    /// in the 11 other styles only some kinds are (a one-author book is), and a source kind a style does not cover
    /// yet raises ``DocxError`` ("has no bibliography entry yet"). Only ``"apa6"`` in en-US is checked against
    /// Word's own results.
    #[pyo3(signature = (*, default_locale = None))]
    fn update_bibliography(
        &mut self,
        py: Python<'_>,
        default_locale: Option<u32>,
    ) -> PyResult<PyBibliographyUpdateReport> {
        self.inner
            .refuse_under_tracked_changes("Document.update_bibliography")
            .map_err(|error| docx_to_pyerr(py, error))?;
        self.update_bibliography_impl(py, default_locale)
    }

    /// Insert a legacy form field (Word's older ``FORMTEXT``, ``FORMCHECKBOX`` or ``FORMDROPDOWN`` field) built from
    /// ``definition`` (a ``LegacyFormFieldDefinition``) at ``position`` (a ``StoryRunPosition``): before run
    /// ``position.run_index`` of the story paragraph, or after the last run when it equals the run count; a larger
    /// index raises ``DocxError``. Story item handles are retired, so build a fresh ``StoryRunPosition`` for the next
    /// call; ``DocxError`` under a tracked changes session.
    fn insert_legacy_form_field(
        &mut self,
        py: Python<'_>,
        position: &Bound<'_, PyAny>,
        definition: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let definition = definition.cast::<PyLegacyFormFieldDefinition>()?.borrow();
        let position = position.cast::<PyStoryRunPosition>()?.borrow();
        let field = definition.field();
        if let Some(location) = self.in_place_location(py, &position.item)?
            && let Some(block) = self.story_item_block(py, &location)?
        {
            let in_place = oxoffice_docx::StoryRunPosition {
                location,
                run_index: position.run_index,
            };
            let in_block = field.clone();
            if self
                .publish_blocks_edited_in_place(
                    py,
                    "Document.insert_legacy_form_field",
                    super::paragraph_in_place::BlockRetention::EditedParagraphKeepsItsOwner,
                    |document| document.insert_field_in_block(&in_place, block, in_block),
                )?
                .is_some()
            {
                return Ok(());
            }
        }
        let native = oxoffice_docx::StoryRunPosition {
            location: self.native_location(py, &position.item)?,
            run_index: position.run_index,
        };
        let mut candidate = self.inner.clone_for_staging();
        py.detach(|| candidate.insert_field(&native, field))
            .map_err(|error| docx_to_pyerr(py, error))?;
        self.publish_api_candidate(py, candidate, "Document.insert_legacy_form_field")?;
        Ok(())
    }

    /// Set the value of the legacy form field (``FORMTEXT``, ``FORMCHECKBOX``, ``FORMDROPDOWN``) called ``name`` and
    /// return the updated ``LegacyFormField``. ``name`` is required; when several fields share it, ``source_part``
    /// and ``ordinal`` (both, from ``LegacyFormField``) pick one, and ``source_part`` without ``ordinal`` raises
    /// ``ValueError``. An unknown or ambiguous name, or a ``name`` that does not match the field at that ordinal,
    /// raises ``ValueError``. A text field takes a ``str``, a check box a ``bool``, a drop-down the index of one of
    /// its choices: a wrong type raises ``TypeError``, an index past the choices ``XmlError``, a negative one
    /// ``OverflowError``. Under ``track_changes`` it raises ``DocxError``.
    #[pyo3(signature = (name, value, *, source_part=None, ordinal=None))]
    fn set_legacy_form_field_value(
        &mut self,
        py: Python<'_>,
        name: Option<&str>,
        value: &Bound<'_, PyAny>,
        source_part: Option<&str>,
        ordinal: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Py<PyLegacyFormField>> {
        self.inner
            .refuse_under_tracked_changes("Document.set_legacy_form_field_value")
            .map_err(|error| docx_to_pyerr(py, error))?;
        let ordinal = ordinal
            .map(|value| {
                if !value.is_instance_of::<PyInt>() || value.is_instance_of::<PyBool>() {
                    return Err(PyTypeError::new_err(
                        "legacy field ordinal must be a nonnegative int, not bool",
                    ));
                }
                value.extract::<usize>()
            })
            .transpose()?;
        if source_part.is_some() != ordinal.is_some() {
            return Err(PyValueError::new_err(
                "source_part and ordinal must be supplied together",
            ));
        }
        if source_part.is_none() && name.is_none() {
            return Err(PyValueError::new_err(
                "name is required without source_part and ordinal",
            ));
        }
        let fields = self
            .inner
            .legacy_form_fields()
            .map_err(|error| docx_to_pyerr(py, error))?;
        let mut matches = fields.into_iter().filter(|field| {
            if let (Some(part), Some(ordinal)) = (source_part, ordinal) {
                field.source_part == part
                    && field.ordinal == ordinal
                    && name.is_none_or(|name| field.name.as_deref() == Some(name))
            } else {
                field.name.as_deref() == name
            }
        });
        let field = matches
            .next()
            .ok_or_else(|| PyValueError::new_err("unknown or stale legacy form field identity"))?;
        if matches.next().is_some() {
            return Err(PyValueError::new_err(
                "ambiguous legacy form field name; supply source_part and ordinal",
            ));
        }
        let value = match field.kind {
            oxoffice_docx::LegacyFormFieldKind::TextInput => {
                oxoffice_docx::LegacyFormFieldValue::Text(value.extract::<String>()?)
            }
            oxoffice_docx::LegacyFormFieldKind::CheckBox => {
                if !value.is_instance_of::<PyBool>() {
                    return Err(PyTypeError::new_err("legacy checkbox requires bool"));
                }
                oxoffice_docx::LegacyFormFieldValue::Checked(value.extract::<bool>()?)
            }
            oxoffice_docx::LegacyFormFieldKind::DropDownList => {
                if !value.is_instance_of::<PyInt>() || value.is_instance_of::<PyBool>() {
                    return Err(PyTypeError::new_err(format!(
                        "legacy dropdown received {}. Use a nonnegative integer index, not bool, from document.legacy_form_fields() snapshot choices",
                        value.get_type().name()?,
                    )));
                }
                oxoffice_docx::LegacyFormFieldValue::SelectedIndex(value.extract::<usize>()?)
            }
        };
        let mut candidate = self.inner.clone_for_staging();
        let reopened = py
            .detach(|| {
                candidate.set_legacy_form_field_value(&field.source_part, field.ordinal, value)
            })
            .map_err(|error| docx_to_pyerr(py, error))?;
        let default_value = candidate
            .legacy_form_fields_with_defaults()
            .map_err(|error| docx_to_pyerr(py, error))?
            .into_iter()
            .find(|(info, _)| {
                info.source_part == reopened.source_part && info.ordinal == reopened.ordinal
            })
            .map(|(_, default_value)| default_value)
            .ok_or_else(|| PyValueError::new_err("legacy form identity did not survive reopen"))?;
        let prepared = Py::new(
            py,
            PyLegacyFormField::from_info(py, reopened, default_value)?,
        )?;
        self.publish_form_candidate(
            py,
            candidate,
            "Document.set_legacy_form_field_value",
            WordPublication::FormValues,
        )?;
        Ok(prepared)
    }

    /// A method, not a property: returns the content controls of the body as a tuple of ``ContentControl`` (``tag``,
    /// ``alias``, ``id``, ``type``, ``text``), empty when there are none.
    fn content_controls<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.inner
                .content_controls()
                .into_iter()
                .map(PyContentControl::from),
        )
    }
    /// Set the value of the controls with ``tag``. A date control whose format shows names (MMMM, dddd, MMM, ddd,
    /// AM/PM) in a language outside en, fr, de, es, it, pt and nl is refused. ``date_names_fallback`` names one of
    /// those languages ("en", "fr", "de", "es", "it", "pt", "nl", or a tag such as "de-AT") whose names such a
    /// control takes instead; a language that is not one of them raises ValueError. Short names (MMM, ddd) need "en",
    /// the day period (AM/PM) "en-US" ("en" reads as "en-US"). A control in a shipped language is never changed by
    /// it.
    ///
    /// ``KeyError`` for a tag that no control carries. The value is written as Word does: the placeholder flag goes;
    /// a check box takes ``"true"`` or ``"false"``; a date control takes ``YYYY-MM-DD``, or ``YYYY-MM-DDTHH:MM[:SS]``
    /// when its format shows a time (``ValueError`` for a time the format cannot show), gets ``w:fullDate`` and shows
    /// the date in its format; a drop-down takes one of its items by value or display text and shows the display
    /// text (``ValueError`` naming the items for another value). The keyword ``date_names_fallback`` is also on
    /// ``bind_content_controls``, ``fill_form``, ``reset_form``, ``validate_form`` and ``protect_form``.
    #[pyo3(signature = (tag, value, *, date_names_fallback=None))]
    fn set_content_control_value_by_tag(
        &mut self,
        py: Python<'_>,
        tag: &str,
        value: &str,
        date_names_fallback: Option<String>,
    ) -> PyResult<usize> {
        self.inner
            .refuse_under_tracked_changes("Document.set_content_control_value_by_tag")
            .map_err(|error| docx_to_pyerr(py, error))?;
        self.set_control_value(py, tag, value, true, &value_options(date_names_fallback))
    }
    /// Set the values of distinct tags, all or none.
    #[pyo3(signature = (pairs, *, date_names_fallback=None))]
    fn fill_content_control_tags<'py>(
        &mut self,
        py: Python<'py>,
        pairs: Vec<(String, String)>,
        date_names_fallback: Option<String>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        self.inner
            .refuse_under_tracked_changes("Document.fill_content_control_tags")
            .map_err(|error| docx_to_pyerr(py, error))?;
        let pairs = pairs
            .iter()
            .map(|(tag, value)| (tag.as_str(), value.as_str()))
            .collect::<Vec<_>>();
        let mut candidate = self.inner.clone_for_staging();
        let counts = py
            .detach(|| {
                candidate.fill_content_control_tags_with_options(
                    &pairs,
                    &value_options(date_names_fallback),
                )
            })
            .map_err(|error| docx_to_pyerr(py, error))?;

        let result = PyTuple::new(py, counts)?;
        self.publish_api_candidate(py, candidate, "Document.fill_content_control_tags")?;

        Ok(result)
    }

    /// Insert an empty content control before ``destination`` (a ``ContentLocation``; ``ContentLocation.end(story)``
    /// appends at the end of a story). ``placement`` (``"block"``, ``"row"``, ``"cell"``, ``"paragraph"`` or
    /// ``"inline"``) must match the kind of container the destination sits in, otherwise ``DocxError``; ``kind`` is
    /// ``"rich_text"`` or ``"plain_text"`` in practice (the other kinds raise ``DocxError``: create a rich or plain
    /// control, then use ``set_content_control_type``). ``lock`` and ``appearance`` take the same names as their
    /// setters, ``placeholder`` must be a bool or None, and an unknown name raises ``ValueError``. ``DocxError``
    /// under a tracked changes session.
    #[allow(clippy::too_many_arguments)] // Q21 keeps each public operand explicit.
    #[pyo3(signature = (destination, placement, kind, tag=None, alias=None, lock=None, appearance=None, placeholder=None))]
    fn insert_content_control(
        &mut self,
        py: Python<'_>,
        destination: PyRef<'_, PyContentLocation>,
        placement: &str,
        kind: &str,
        tag: Option<String>,
        alias: Option<String>,
        lock: Option<String>,
        appearance: Option<String>,
        placeholder: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let spec = oxoffice_docx::ContentControlSpec {
            placement: content_control_placement_from_name(placement)?,
            kind: content_control_kind_from_name(kind)?,
            tag,
            alias,
            lock: lock
                .as_deref()
                .map(content_control_lock_from_name)
                .transpose()?,
            appearance: appearance
                .as_deref()
                .map(content_control_appearance_from_name)
                .transpose()?,
            placeholder: optional_python_bool(placeholder, "placeholder")?,
        };
        if !self.inner.tracks_changes()
            && let Some(dest_slot) = self.direct_body_slot_for_location(py, &destination, true)?
        {
            let spec_in_place = spec.clone();
            if self
                .publish_blocks_edited_in_place(
                    py,
                    "Document.insert_content_control",
                    crate::document::paragraph_in_place::BlockRetention::Spliced,
                    move |document| {
                        document.insert_block_content_control_in_body(dest_slot, spec_in_place)
                    },
                )?
                .is_some()
            {
                return Ok(());
            }
        }
        let destination = destination.native(py, self)?;
        let mut candidate = self.inner.clone_for_staging();
        py.detach(|| candidate.insert_content_control(&destination, spec))
            .map_err(|error| docx_to_pyerr(py, error))?;
        self.publish_api_candidate(py, candidate, "Document.insert_content_control")
    }

    /// Sets the tag of the content control at ``location``, or removes it when ``tag`` is ``None``. A ``location``
    /// that is not a content control raises ``DocxError``, as does a call under ``track_changes``.
    #[pyo3(signature = (location, tag=None))]
    fn set_content_control_tag(
        &mut self,
        py: Python<'_>,
        location: PyRef<'_, PyContentLocation>,
        tag: Option<String>,
    ) -> PyResult<()> {
        self.inner
            .refuse_under_tracked_changes("Document.set_content_control_tag")
            .map_err(|error| docx_to_pyerr(py, error))?;
        self.edit_content_control_property(
            py,
            &location,
            "Document.set_content_control_tag",
            oxoffice_docx::ContentControlEdit::Tag(tag),
        )
    }

    /// Sets the alias (the title Word shows) of the content control at ``location``, or removes it when ``alias`` is
    /// ``None``. Under ``track_changes`` it raises ``DocxError``.
    #[pyo3(signature = (location, alias=None))]
    fn set_content_control_alias(
        &mut self,
        py: Python<'_>,
        location: PyRef<'_, PyContentLocation>,
        alias: Option<String>,
    ) -> PyResult<()> {
        self.inner
            .refuse_under_tracked_changes("Document.set_content_control_alias")
            .map_err(|error| docx_to_pyerr(py, error))?;
        self.edit_content_control_property(
            py,
            &location,
            "Document.set_content_control_alias",
            oxoffice_docx::ContentControlEdit::Alias(alias),
        )
    }

    /// Sets the lock of the content control at ``location``: ``"unlocked"``, ``"sdtLocked"`` (the control cannot be
    /// deleted), ``"contentLocked"`` (its content cannot be edited) or ``"sdtContentLocked"`` (both), or ``None`` to
    /// remove the setting. Any other string raises ``ValueError``; under ``track_changes`` it raises ``DocxError``.
    #[pyo3(signature = (location, lock=None))]
    fn set_content_control_lock(
        &mut self,
        py: Python<'_>,
        location: PyRef<'_, PyContentLocation>,
        lock: Option<String>,
    ) -> PyResult<()> {
        self.inner
            .refuse_under_tracked_changes("Document.set_content_control_lock")
            .map_err(|error| docx_to_pyerr(py, error))?;
        let lock = lock
            .as_deref()
            .map(content_control_lock_from_name)
            .transpose()?;
        self.edit_content_control_property(
            py,
            &location,
            "Document.set_content_control_lock",
            oxoffice_docx::ContentControlEdit::Lock(lock),
        )
    }

    /// Sets how the content control at ``location`` is drawn: ``"boundingBox"``, ``"tags"`` or ``"hidden"``, or
    /// ``None`` to remove the setting. Any other string raises ``ValueError``; under ``track_changes`` it raises
    /// ``DocxError``.
    #[pyo3(signature = (location, appearance=None))]
    fn set_content_control_appearance(
        &mut self,
        py: Python<'_>,
        location: PyRef<'_, PyContentLocation>,
        appearance: Option<String>,
    ) -> PyResult<()> {
        self.inner
            .refuse_under_tracked_changes("Document.set_content_control_appearance")
            .map_err(|error| docx_to_pyerr(py, error))?;
        let appearance = appearance
            .as_deref()
            .map(content_control_appearance_from_name)
            .transpose()?;
        self.edit_content_control_property(
            py,
            &location,
            "Document.set_content_control_appearance",
            oxoffice_docx::ContentControlEdit::Appearance(appearance),
        )
    }

    /// Sets or clears the flag that marks the content of the control at ``location`` as placeholder text (``True``,
    /// ``False``), or removes the setting with ``None``. Anything else raises ``TypeError``; under ``track_changes``
    /// it raises ``DocxError``.
    #[pyo3(signature = (location, placeholder=None))]
    fn set_content_control_placeholder(
        &mut self,
        py: Python<'_>,
        location: PyRef<'_, PyContentLocation>,
        placeholder: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        self.inner
            .refuse_under_tracked_changes("Document.set_content_control_placeholder")
            .map_err(|error| docx_to_pyerr(py, error))?;
        let placeholder = optional_python_bool(placeholder, "placeholder")?;
        self.edit_content_control_property(
            py,
            &location,
            "Document.set_content_control_placeholder",
            oxoffice_docx::ContentControlEdit::Placeholder(placeholder),
        )
    }

    /// Remove the content control at ``location`` (a ``ContentLocation``) with its content;
    /// ``unwrap_content_control`` keeps the content instead. ``DocxError`` when the location is not a content
    /// control, or under a tracked changes session.
    fn remove_content_control(
        &mut self,
        py: Python<'_>,
        location: PyRef<'_, PyContentLocation>,
    ) -> PyResult<()> {
        if !self.inner.tracks_changes()
            && let Some(slot) = self.direct_body_slot_for_location(py, &location, false)?
            && self
                .inner
                .can_remove_block_content_control_in_body(slot)
                .map_err(|error| docx_to_pyerr(py, error))?
                .is_some()
            && self
                .remove_body_blocks_local(py, slot, slot + 1, "Document.remove_content_control")?
                .is_some()
        {
            return Ok(());
        }
        self.edit_content_control(
            py,
            &location,
            "Document.remove_content_control",
            |document, location| document.remove_content_control(location),
        )
    }

    /// Removes the content control at ``location`` but keeps its content in place as ordinary content. Under
    /// ``track_changes`` it raises ``DocxError``; ``remove_content_control`` removes the content too.
    fn unwrap_content_control(
        &mut self,
        py: Python<'_>,
        location: PyRef<'_, PyContentLocation>,
    ) -> PyResult<()> {
        if !self.inner.tracks_changes()
            && let Some(slot) = self.direct_body_slot_for_location(py, &location, false)?
            && self
                .publish_blocks_edited_in_place(
                    py,
                    "Document.unwrap_content_control",
                    crate::document::paragraph_in_place::BlockRetention::Spliced,
                    move |document| document.unwrap_content_control_in_block(slot),
                )?
                .is_some()
        {
            return Ok(());
        }
        self.edit_content_control(
            py,
            &location,
            "Document.unwrap_content_control",
            |document, location| document.unwrap_content_control(location),
        )
    }

    /// Move the block content control at ``source`` to just before ``destination`` (``ContentLocation.end(story)``
    /// for the end of a story); both are ``ContentLocation`` and ``source`` must name a content control, otherwise
    /// ``DocxError``. The control keeps its id within one story. ``DocxError`` under a tracked changes session.
    fn move_content_control(
        &mut self,
        py: Python<'_>,
        source: PyRef<'_, PyContentLocation>,
        destination: PyRef<'_, PyContentLocation>,
    ) -> PyResult<()> {
        self.inner
            .refuse_under_tracked_changes("Document.move_content_control")
            .map_err(|error| docx_to_pyerr(py, error))?;
        if let Some(from_slot) = self.direct_body_slot_for_location(py, &source, false)?
            && let Some(to_slot) = self.direct_body_slot_for_location(py, &destination, true)?
            && self
                .inner
                .can_move_block_content_control_in_body(from_slot)
                .map_err(|error| docx_to_pyerr(py, error))?
                .is_some()
            && self
                .publish_body_block_move(py, from_slot, to_slot, "Document.move_content_control")?
                .is_some()
        {
            return Ok(());
        }
        let source = source.native(py, self)?;
        let destination = destination.native(py, self)?;
        let mut candidate = self.inner.clone_for_staging();
        py.detach(|| candidate.move_content_control(&source, &destination))
            .map_err(|error| docx_to_pyerr(py, error))?;
        self.publish_api_candidate(py, candidate, "Document.move_content_control")
    }

    /// Copies the content control at ``source`` (a ``ContentLocation``) before the block at ``destination``, or at
    /// the end of a story with ``ContentLocation.end(story)``. The copy keeps the tag and alias and gets a new id;
    /// the destination must suit the control's kind (a block control cannot go among paragraph-level content,
    /// ``DocxError``).
    fn clone_content_control(
        &mut self,
        py: Python<'_>,
        source: PyRef<'_, PyContentLocation>,
        destination: PyRef<'_, PyContentLocation>,
    ) -> PyResult<()> {
        if !self.inner.tracks_changes()
            && let Some(from_slot) = self.direct_body_slot_for_location(py, &source, false)?
            && let Some(to_slot) = self.direct_body_slot_for_location(py, &destination, true)?
            && self
                .inner
                .can_clone_block_content_control_in_body(from_slot)
                .map_err(|error| docx_to_pyerr(py, error))?
                .is_some()
            && self
                .publish_blocks_edited_in_place(
                    py,
                    "Document.clone_content_control",
                    crate::document::paragraph_in_place::BlockRetention::Spliced,
                    move |document| document.clone_body_block_in_place(from_slot, to_slot),
                )?
                .is_some()
        {
            return Ok(());
        }
        let source = source.native(py, self)?;
        let destination = destination.native(py, self)?;
        let mut candidate = self.inner.clone_for_staging();
        py.detach(|| candidate.clone_content_control(&source, &destination))
            .map_err(|error| docx_to_pyerr(py, error))?;
        self.publish_api_candidate(py, candidate, "Document.clone_content_control")
    }

    /// Changes the type of the content control at ``location`` to the one described by a
    /// ``ContentControlTypePayload`` (for example ``ContentControlTypePayload.checkbox()``); read it back with
    /// ``content_controls()``. A type whose payload is not supported yet raises ``DocxError``, as does a call under
    /// ``track_changes``.
    fn set_content_control_type(
        &mut self,
        py: Python<'_>,
        location: PyRef<'_, PyContentLocation>,
        payload: PyRef<'_, PyContentControlTypePayload>,
    ) -> PyResult<()> {
        self.inner
            .refuse_under_tracked_changes("Document.set_content_control_type")
            .map_err(|error| docx_to_pyerr(py, error))?;
        let payload = payload.inner.clone();
        self.edit_content_control_property(
            py,
            &location,
            "Document.set_content_control_type",
            oxoffice_docx::ContentControlEdit::Type(payload),
        )
    }

    /// Add one more item to the repeating section content control at ``location`` (a ``ContentLocation``).
    /// ``DocxError`` when the location is not a content control or under a tracked changes session.
    fn repeat_content_control(
        &mut self,
        py: Python<'_>,
        location: PyRef<'_, PyContentLocation>,
    ) -> PyResult<()> {
        if !self.inner.tracks_changes()
            && let Some(slot) = self.direct_body_slot_for_location(py, &location, false)?
            && self
                .publish_blocks_edited_in_place(
                    py,
                    "Document.repeat_content_control",
                    crate::document::paragraph_in_place::BlockRetention::Spliced,
                    move |document| document.repeat_content_control_in_block(slot),
                )?
                .is_some()
        {
            return Ok(());
        }
        self.edit_content_control(
            py,
            &location,
            "Document.repeat_content_control",
            |document, location| document.repeat_content_control(location),
        )
    }

    /// Adds a custom XML part holding the UTF-8 bytes ``item_xml``, with ``schema_uris`` as its schema references,
    /// and returns the item id as a braced GUID string, the id ``set_content_control_binding`` takes. Raises
    /// ``DocxError`` when the bytes are not well-formed XML. No body content changes, so every handle stays valid.
    #[pyo3(signature = (item_xml, schema_uris=Vec::new()), text_signature = "($self, item_xml, schema_uris=())")]
    fn add_custom_xml_store(
        &mut self,
        py: Python<'_>,
        item_xml: &[u8],
        schema_uris: Vec<String>,
    ) -> PyResult<String> {
        // The store is added in place: no body content changes, so every
        // handle stays bound.
        let inner = &mut self.inner;
        py.detach(|| {
            let uris = schema_uris.iter().map(String::as_str).collect::<Vec<_>>();
            inner.add_custom_xml_store(item_xml, &uris)
        })
        .map_err(|error| docx_to_pyerr(py, error))
    }

    /// Binds the content control at ``location`` to an element of a custom XML store: ``store_item_id`` is the id
    /// ``add_custom_xml_store`` returned, ``xpath`` selects the element, and ``prefix_mappings`` declares its
    /// namespace prefixes (for example ``"xmlns:ns0='urn:x'"``). A store id that does not exist, or an XPath that
    /// selects no element, raises ``DocxError``, as does a call under ``track_changes``.
    #[pyo3(signature = (location, store_item_id, xpath, prefix_mappings=None))]
    fn set_content_control_binding(
        &mut self,
        py: Python<'_>,
        location: PyRef<'_, PyContentLocation>,
        store_item_id: String,
        xpath: String,
        prefix_mappings: Option<String>,
    ) -> PyResult<()> {
        self.inner
            .refuse_under_tracked_changes("Document.set_content_control_binding")
            .map_err(|error| docx_to_pyerr(py, error))?;
        self.edit_content_control_property(
            py,
            &location,
            "Document.set_content_control_binding",
            oxoffice_docx::ContentControlEdit::Binding {
                store_item_id,
                xpath,
                prefix_mappings,
            },
        )
    }

    /// Set the value of the controls with ``alias``.
    #[pyo3(signature = (alias, value, *, date_names_fallback=None))]
    fn set_content_control_value_by_alias(
        &mut self,
        py: Python<'_>,
        alias: &str,
        value: &str,
        date_names_fallback: Option<String>,
    ) -> PyResult<usize> {
        self.inner
            .refuse_under_tracked_changes("Document.set_content_control_value_by_alias")
            .map_err(|error| docx_to_pyerr(py, error))?;
        self.set_control_value(py, alias, value, false, &value_options(date_names_fallback))
    }
    /// Inserts a ``DocumentFragment`` into the body: before the block at ``destination`` (a ``ContentLocation`` or a
    /// body paragraph or table), or at the end with ``ContentLocation.end(story)``. ``policy`` is a
    /// ``FragmentConflictPolicy``; by default identical styles are reused and a different one comes in under a new id
    /// such as ``Heading1Merge1``, and lists reuse an equivalent numbering. Text that names no style keeps the
    /// default font and size of the source document when the destination's differ. Under ``track_changes`` the
    /// content is written as insertions.
    #[pyo3(signature = (destination, fragment, *, policy=None))]
    fn import_fragment(
        slf: Py<Self>,
        py: Python<'_>,
        destination: &Bound<'_, PyAny>,
        fragment: PyRef<'_, PyDocumentFragment>,
        policy: Option<PyRef<'_, PyFragmentConflictPolicy>>,
    ) -> PyResult<()> {
        let policy = policy.map(|p| p.inner).unwrap_or_default();
        if !slf.borrow(py).inner.tracks_changes()
            && let Some(dest_slot) = Self::direct_body_slot_argument(&slf, py, destination, true)?
        {
            let fragment_owned = fragment.inner.clone();
            if slf
                .borrow_mut(py)
                .publish_blocks_edited_in_place(
                    py,
                    "Document.import_fragment",
                    crate::document::paragraph_in_place::BlockRetention::Spliced,
                    move |document| {
                        document.import_fragment_in_body(dest_slot, &fragment_owned, policy)
                    },
                )?
                .is_some()
            {
                return Ok(());
            }
        }
        let destination = Self::location_argument(&slf, py, destination, "destination")?;
        let mut document = slf.borrow_mut(py);
        let mut candidate = document.inner.clone_for_staging();
        candidate
            .import_fragment(&destination, &fragment.inner, policy)
            .map_err(|e| docx_to_pyerr(py, e))?;
        candidate
            .mark_body_insertion_since(&document.inner)
            .map_err(|error| docx_to_pyerr(py, error))?;
        document.publish_api_candidate(py, candidate, "Document.import_fragment")
    }
    /// Insert the whole body of ``other`` before body index ``at`` (``0`` is the start, ``len(doc.paragraphs) +
    /// len(doc.tables)`` the end of a plain body), with its styles, lists, pictures, links, notes and comments;
    /// ``other`` is not changed. ``policy`` (a ``FragmentConflictPolicy``) decides how styles and other dependencies
    /// that clash with the destination are reused or renamed. ``IndexError`` when ``at`` is past the end,
    /// ``TypeError`` for a bool; under a tracked changes session the inserted blocks are written as tracked
    /// insertions. Handles into the document are retired.
    ///
    /// Without ``policy`` the inserted text takes the target's formatting, as Word's Insert > Text from File does: a
    /// style the target defines under the same id and type keeps the target's definition, the document defaults of
    /// ``other`` are not written, and each inserted list is numbered on its own (it restarts at 1). With a ``policy``
    /// the named styles of ``other`` are kept: identical ones are reused, a different one comes in under a new id,
    /// and the default paragraph style and document defaults of ``other`` come in as ``NormalMerge1``. The headers,
    /// footers and page setup of ``other`` are not copied. To insert only some blocks of ``other``, build a
    /// ``DocumentFragment`` with ``DocumentFragment.from_range`` and use ``import_fragment``.
    #[pyo3(signature = (other, *, at, policy=None))]
    fn insert_document(
        &mut self,
        py: Python<'_>,
        other: PyRef<'_, PyDocument>,
        at: &Bound<'_, PyAny>,
        policy: Option<PyRef<'_, PyFragmentConflictPolicy>>,
    ) -> PyResult<()> {
        if at.is_instance_of::<PyBool>() {
            return Err(PyTypeError::new_err(
                "at must be a physical body index, not bool",
            ));
        }
        let at = at.extract::<usize>()?;
        let count = self.inner.content_count();
        if other.inner.content_count() == 0 {
            self.body_location(py, at)?;
            return Ok(());
        }
        let start = other.body_location(py, 0)?;
        let end = oxoffice_docx::ContentLocation::end(other.body_story(py)?);
        let fragment =
            oxoffice_docx::DocumentFragment::from_range(&other.inner, &start, &end, false)
                .map_err(|e| docx_to_pyerr(py, e))?;
        let policy =
            oxoffice_docx::FragmentConflictPolicy::for_insert_document(policy.map(|p| p.inner));
        if at <= count && !self.inner.tracks_changes() {
            let fragment_owned = fragment.clone();
            if self
                .publish_blocks_edited_in_place(
                    py,
                    "Document.insert_document",
                    crate::document::paragraph_in_place::BlockRetention::Spliced,
                    move |document| document.import_fragment_in_body(at, &fragment_owned, policy),
                )?
                .is_some()
            {
                return Ok(());
            }
        }
        let destination = self.body_location(py, at)?;
        let mut candidate = self.inner.clone_for_staging();
        candidate
            .import_fragment(&destination, &fragment, policy)
            .map_err(|e| docx_to_pyerr(py, e))?;
        candidate
            .mark_body_insertion_since(&self.inner)
            .map_err(|error| docx_to_pyerr(py, error))?;
        self.publish_api_candidate(py, candidate, "Document.insert_document")
    }
    /// The custom file properties (``docProps/custom.xml``) as a ``CustomProperties`` accessor bound to this
    /// document. Google Docs drops custom properties.
    #[getter]
    fn custom_properties(slf: Py<Self>) -> PyCustomProperties {
        PyCustomProperties { document: slf }
    }
    /// The extended properties (``docProps/app.xml``) as an ``AppProperties`` accessor bound to this document.
    #[getter]
    fn app_properties(slf: Py<Self>) -> PyAppProperties {
        PyAppProperties { document: slf }
    }

    /// The package core properties (``docProps/core.xml``: title, author, dates, revision) as a ``CoreProperties``
    /// accessor bound to this document. Reading and assigning go through it.
    #[getter]
    fn core_properties(slf: Py<Self>, py: Python<'_>) -> PyResult<Py<PyCoreProperties>> {
        Py::new(py, PyCoreProperties { document: slf })
    }

    /// Whether Word is asked to refresh the fields when it opens the file (``w:updateFields``): ``True``, ``False``,
    /// or ``None`` when the file does not say. It is a property and can be assigned.
    #[getter]
    fn update_fields_on_open(&self) -> Option<bool> {
        self.inner.update_fields_on_open()
    }

    #[setter]
    fn set_update_fields_on_open(&mut self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.inner
            .set_update_fields_on_open(value)
            .map_err(|error| docx_to_pyerr(py, error))
    }

    /// Returns the bytes of the image stored under the relationship id ``relationship_id``
    /// (``Picture.relationship_id``), or ``None`` when there is no such image.
    fn image_data<'py>(
        &self,
        py: Python<'py>,
        relationship_id: &str,
    ) -> Option<Bound<'py, PyBytes>> {
        self.inner
            .image_data(relationship_id)
            .map(|bytes| PyBytes::new(py, &bytes))
    }

    /// Replace the bytes of the image that relationship id ``relationship_id`` (``Picture.relationship_id``) names in
    /// the main document, with the PNG, JPEG or other image in ``data``; the picture keeps its size on the page.
    /// ``DocxError`` when the id names no image of the document, when ``data`` is not a supported image, or under a
    /// tracked changes session.
    fn replace_image(
        &mut self,
        py: Python<'_>,
        relationship_id: &str,
        data: &[u8],
    ) -> PyResult<()> {
        self.inner
            .refuse_under_tracked_changes("Document.replace_image")
            .map_err(|error| docx_to_pyerr(py, error))?;
        // No content moves, so live handles stay valid.
        self.inner
            .replace_image(relationship_id, data)
            .map_err(|error| docx_to_pyerr(py, error))
    }

    /// Like ``replace_image`` for an image used in ``story`` (a ``Story``, such as a header, a footer or a note),
    /// whose relationship ids are its own. ``DocxError`` when the story has no such relationship, when ``data`` is
    /// not a supported image, or under a tracked changes session.
    fn replace_image_for_story(
        &mut self,
        py: Python<'_>,
        story: PyRef<'_, PyStory>,
        relationship_id: &str,
        data: &[u8],
    ) -> PyResult<()> {
        self.inner
            .refuse_under_tracked_changes("Document.replace_image_for_story")
            .map_err(|error| docx_to_pyerr(py, error))?;
        // The body story of the main part is always there: it needs no
        // story listing, which writes the whole main part. No content
        // moves, so live handles stay valid.
        if story.kind == story_kind_name(oxoffice_docx::StoryKind::Body)
            && story.owner_index == 0
            && story.part_name == self.inner.body_item_context().part_name()
        {
            self.validate_owned_story(py, &story)?;
            return self
                .inner
                .replace_image_for_body_story(relationship_id, data)
                .map_err(|error| docx_to_pyerr(py, error));
        }
        let story = self.native_story(py, &story)?;
        self.inner
            .replace_image_for_story(&story, relationship_id, data)
            .map_err(|error| docx_to_pyerr(py, error))
    }

    /// Appends to ``paragraph`` a link, shown as ``text``, that jumps to the outline heading paragraph ``heading``,
    /// and returns the new ``Run``. ``heading`` gets a ``Heading_N`` bookmark when it has none, and ``tooltip`` is
    /// written but not read back; raises ``DocxError`` when ``heading`` is not an outline heading, ``ValueError`` for
    /// paragraphs of another document, and ``DocxError`` under ``track_changes``, where it is not recorded yet. The
    /// ``paragraph`` handle stays valid.
    #[pyo3(signature = (paragraph, heading, text, *, tooltip=None))]
    fn add_heading_hyperlink(
        slf: Py<Self>,
        py: Python<'_>,
        paragraph: PyRef<'_, PyParagraph>,
        heading: PyRef<'_, PyParagraph>,
        text: &str,
        tooltip: Option<&str>,
    ) -> PyResult<Py<crate::run::PyRun>> {
        if !paragraph.belongs_to(py, &slf) || !heading.belongs_to(py, &slf) {
            return Err(PyValueError::new_err(
                "heading hyperlink paragraphs belong to a different document",
            ));
        }
        let source = paragraph.validate(py)?;
        let destination = heading.validate(py)?;
        if let (ParagraphLocation::Body(source_index), ParagraphLocation::Body(heading_index)) =
            (&source, &destination)
        {
            let inserted = {
                let mut document = slf.borrow_mut(py);
                document.ensure_word_authority(py)?;
                if let (Ok(source_route), Ok(heading_route)) = (
                    document.paragraph_route(&source, None),
                    document.paragraph_route(&destination, None),
                ) && let Some((run_index, run_path)) = document.add_heading_hyperlink_in_place(
                    py,
                    *source_index,
                    *heading_index,
                    &source_route,
                    &heading_route,
                    text,
                    tooltip,
                )? {
                    let path = document.capture_snapshot(smallvec![
                        PathSeg::Body(0),
                        PathSeg::Para(*source_index),
                        PathSeg::Run(run_index)
                    ])?;
                    Some((path, run_path))
                } else {
                    None
                }
            };
            if let Some((path, run_path)) = inserted {
                return Py::new(
                    py,
                    crate::run::PyRun::new(slf.clone_ref(py), path, run_path, None)
                        .bind_current(py, None)?,
                );
            }
        }
        let mut document = slf.borrow_mut(py);
        let source = source
            .native(&document.inner)
            .map_err(|error| docx_to_pyerr(py, error))?;
        let destination = destination
            .native(&document.inner)
            .map_err(|error| docx_to_pyerr(py, error))?;
        let mut candidate = document.inner.clone_for_staging();
        let position = candidate
            .add_heading_hyperlink_at(&source, &destination, text, tooltip)
            .map_err(|error| docx_to_pyerr(py, error))?;
        let run_path = candidate
            .read_story_paragraph(&position.location, |p| p.run_path(position.run_index))
            .map_err(|error| docx_to_pyerr(py, error))?
            .ok_or_else(|| PyIndexError::new_err("heading link run was not found"))?;
        let prepared = document.prepare_word_revision(
            py,
            &candidate,
            "Document.add_heading_hyperlink",
            crate::document::WordPublication::Conservative,
        )?;
        let path = document
            .revisions
            .capture_prepared(
                &prepared.revision,
                smallvec![
                    PathSeg::Para(*position.location.index_path().last().unwrap_or(&0)),
                    PathSeg::Run(position.run_index)
                ],
            )
            .map_err(revision_to_pyerr)?;
        let result = Py::new(
            py,
            crate::run::PyRun::new(slf.clone_ref(py), path, run_path, Some(position.location))
                .bind_prepared(py, &document, &prepared, &candidate, None)?,
        )?;
        document.commit_word_revision(prepared)?;
        document.install_inner(candidate);
        Ok(result)
    }

    /// A method, not a property: returns a tuple of ``Picture`` snapshots, one per drawing of an image in the stories
    /// of the document (the body, headers and footers among them). ``Picture.media_part_name`` tells when two
    /// drawings share one image.
    fn pictures<'py>(&mut self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        self.ensure_word_authority(py)?;
        let values = self
            .inner
            .pictures()
            .map_err(|error| docx_to_pyerr(py, error))?
            .into_iter()
            .map(|inner| {
                Py::new(
                    py,
                    PyPicture {
                        inner,
                        binding: self.capture_snapshot(smallvec![])?,
                    },
                )
            })
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, values)
    }

    /// Resizes that one ``Picture`` to ``width`` by ``height``, plain ints in EMU or ``Length`` values; zero or
    /// negative sizes raise ``DocxError``. The picture handle is retired by the edit, so re-fetch with ``pictures()``
    /// before another call, and no tracked revision is written.
    fn set_picture_size(
        &mut self,
        py: Python<'_>,
        picture: PyRef<'_, PyPicture>,
        width: &Bound<'_, PyAny>,
        height: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        picture
            .binding
            .validate_scopes(
                &self.revisions,
                "picture",
                "Re-fetch it with document.pictures().",
            )
            .map_err(|error| crate::stale_to_pyerr(py, error))?;
        if picture.binding.revision != self.revisions.current() {
            return Err(crate::stale_to_pyerr(
                py,
                StaleElementError {
                    element_kind: "picture".into(),
                    captured_revision: picture.binding.revision,
                    current_revision: self.revisions.current(),
                    recovery_hint: "Re-fetch it with document.pictures().".into(),
                },
            ));
        }
        let width = crate::required_length(
            width,
            "Document.set_picture_size(width)",
            crate::LengthUnit::Emu,
        )?;
        let height = crate::required_length(
            height,
            "Document.set_picture_size(height)",
            crate::LengthUnit::Emu,
        )?;
        let (width, height) = (
            oxoffice_docx::Length::emu(width),
            oxoffice_docx::Length::emu(height),
        );
        // A picture of a direct body paragraph: its block is edited in place
        // and published by the block replacement, which keeps the paragraph
        // and every other handle, and retires the paragraph's runs. This
        // handle and every picture read before hold the old size: they go
        // stale, as after the staged route.
        if let Some(block) = self.story_item_block(py, &picture.inner.location)? {
            let occurrence = picture.inner.clone();
            if self
                .publish_blocks_edited_in_place(
                    py,
                    "Document.set_picture_size",
                    super::paragraph_in_place::BlockRetention::EditedParagraphKeepsItsOwner,
                    |document| {
                        document.set_picture_size_in_block(&occurrence, block, width, height)
                    },
                )?
                .is_some()
            {
                return Ok(());
            }
        }
        let occurrence = self.current_picture_occurrence(py, &picture.inner)?;
        let (width, height) = (width.to_emu(), height.to_emu());
        let mut candidate = self.inner.clone_for_staging();
        candidate
            .set_picture_size_at(
                &occurrence,
                oxoffice_docx::Length::emu(width),
                oxoffice_docx::Length::emu(height),
            )
            .map_err(|error| docx_to_pyerr(py, error))?;
        if (width, height) == (picture.inner.width, picture.inner.height) {
            return Ok(());
        }
        let prepared = self.prepare_word_revision(
            py,
            &candidate,
            "Document.set_picture_size",
            crate::document::WordPublication::Conservative,
        )?;
        self.commit_word_revision(prepared)?;
        self.install_inner(candidate);
        Ok(())
    }

    /// Resizes every picture that shows the image relationship ``relationship_id`` (``Picture.relationship_id``) to
    /// ``width`` by ``height`` (plain ints in EMU or ``Length`` values) and returns how many pictures changed. An
    /// unknown relationship id raises ``DocxError``, as does a call under ``track_changes``.
    fn set_picture_sizes_for_relationship(
        &mut self,
        py: Python<'_>,
        relationship_id: &str,
        width: &Bound<'_, PyAny>,
        height: &Bound<'_, PyAny>,
    ) -> PyResult<usize> {
        self.inner
            .refuse_under_tracked_changes("Document.set_picture_sizes_for_relationship")
            .map_err(|error| docx_to_pyerr(py, error))?;
        let width = crate::required_length(
            width,
            "Document.set_picture_sizes_for_relationship(width)",
            crate::LengthUnit::Emu,
        )?;
        let height = crate::required_length(
            height,
            "Document.set_picture_sizes_for_relationship(height)",
            crate::LengthUnit::Emu,
        )?;
        // No content moves, so live handles stay valid. In place, the blocks
        // that show the relationship are edited alone and their pieces read
        // again.
        self.edit_blocks_keeping_owners(py, |document| {
            document.set_picture_size(
                relationship_id,
                oxoffice_docx::Length::emu(width),
                oxoffice_docx::Length::emu(height),
            )
        })
    }

    /// Split runs so that ``span``, from ``Paragraph.find_text``, covers whole runs, and return the indexes ``(first,
    /// last)`` of those runs, the last excluded, as ``Paragraph.runs`` counts them. The text does not change, and a
    /// tab, a break or another text-free item right before or right after the span stays out of those runs, so
    /// formatting them or setting their text leaves it alone. A paragraph of the body, a table cell, a header, a
    /// footer, a note or a comment is accepted. In a paragraph of the body itself, the handles of other paragraphs
    /// and the paragraph's own handle stay bound, and the paragraph's runs are new. Elsewhere a change stales the
    /// document's earlier handles, the paragraphs of other spans included: find the next span after.
    fn isolate_span(
        slf: Py<Self>,
        py: Python<'_>,
        span: PyRef<'_, crate::paragraph::PyTextSpan>,
    ) -> PyResult<(usize, usize)> {
        let paragraph = span.paragraph.bind(py).borrow();
        if !paragraph.belongs_to(py, &slf) {
            return Err(PyValueError::new_err(
                "span belongs to a different document",
            ));
        }
        let location = paragraph.validate(py)?;
        let mut document = slf.borrow_mut(py);
        let text_span = oxoffice_docx::TextSpan {
            start: span.start,
            end: span.end,
        };
        // A direct body paragraph is edited where it stands; a paragraph
        // equal to what it was publishes nothing, as the staged route does
        // when the run count stays.
        if let ParagraphLocation::Body(index) = location
            && let Some(runs) = document.edit_body_paragraph_in_place(
                py,
                index,
                "Document.isolate_span",
                |paragraph| paragraph.isolate_span(text_span),
            )?
        {
            return Ok((runs.start, runs.end));
        }
        let run_count = |document: &oxoffice_docx::Document| {
            location.read(document, |paragraph| paragraph.run_count())
        };
        let before = run_count(&document.inner).map_err(|error| docx_to_pyerr(py, error))?;
        let mut candidate = document.inner.clone_for_staging();
        let runs = location
            .edit(&mut candidate, |paragraph| {
                paragraph.isolate_span(text_span)
            })
            .map_err(|error| docx_to_pyerr(py, error))?;
        if run_count(&candidate).map_err(|error| docx_to_pyerr(py, error))? != before {
            let prepared = document.prepare_word_revision(
                py,
                &candidate,
                "Document.isolate_span",
                crate::document::WordPublication::Conservative,
            )?;
            document.commit_word_revision(prepared)?;
            document.install_inner(candidate);
        }
        Ok((runs.start, runs.end))
    }

    /// Splits the run ``run_index`` of the body paragraph ``body_index`` (a direct body index as an ``int``, or a
    /// ``Paragraph`` handle) after ``character_offset`` characters, so the formatting of the two halves can differ,
    /// and returns the index of the run that starts at the split. An offset at either edge of the run splits nothing;
    /// an offset past the end, a run index or a body index out of range raises ``DocxError``.
    fn split_run(
        slf: Py<Self>,
        py: Python<'_>,
        body_index: &Bound<'_, PyAny>,
        run_index: usize,
        character_offset: usize,
    ) -> PyResult<usize> {
        let Ok(paragraph) = body_index.cast::<PyParagraph>() else {
            // An integer is the direct body index, as in `RunPosition`.
            let body_index = body_index.extract::<usize>().map_err(|error| {
                if error.is_instance_of::<PyTypeError>(py) {
                    PyTypeError::new_err("body_index must be an int or a Paragraph handle")
                } else {
                    error
                }
            })?;
            return slf.borrow_mut(py).split_run_in_place_or_staged(
                py,
                body_index,
                run_index,
                character_offset,
            );
        };
        let paragraph = paragraph.borrow();
        if !paragraph.belongs_to(py, &slf) {
            return Err(PyValueError::new_err(
                "paragraph handle belongs to a different document",
            ));
        }
        // A cell handle counts paragraphs inside cell content controls, which
        // `Cell::paragraph_mut` does not, so it could name another paragraph.
        let ParagraphLocation::Body(paragraph_index) = paragraph.validate(py)? else {
            return Err(PyValueError::new_err(
                "split_run does not accept a table cell paragraph handle",
            ));
        };
        let mut document = slf.borrow_mut(py);
        if let Some(body_index) = document.inner.content_index_of_paragraph(paragraph_index) {
            return document.split_run_in_place_or_staged(
                py,
                body_index,
                run_index,
                character_offset,
            );
        }
        // A paragraph inside a block content control has no direct body index.
        let run_count = |document: &oxoffice_docx::Document| {
            document
                .paragraph(paragraph_index)
                .map(|paragraph| paragraph.run_count())
        };
        let before = run_count(&document.inner);
        let mut candidate = document.inner.clone_for_staging();
        let boundary = candidate
            .paragraph_mut(paragraph_index)
            .ok_or_else(|| PyIndexError::new_err("paragraph index out of range"))?
            .split_run(run_index, character_offset)
            .map_err(|error| docx_to_pyerr(py, error))?;
        if run_count(&candidate) != before {
            let publication = document
                .paragraph_route(&ParagraphLocation::Body(paragraph_index), None)
                .map_or(
                    WordPublication::Conservative,
                    WordPublication::ParagraphEdit,
                );
            document.publish_block_edit(py, candidate, "Document.split_run", publication)?;
        }
        Ok(boundary)
    }

    /// Render PDF with ordered caller fonts first, then the embedded and bundled fonts. By default a system font
    /// draws only the characters those fonts cannot, such as most Chinese, Japanese and Korean text, and
    /// to_pdf_with_diagnostics names it. bundled_fonts_only=True never takes a system font: the same output on every
    /// machine, with such text drawn as empty boxes. system_fonts=True resolves font families in the system fonts
    /// first. The two switches exclude each other (ValueError).
    ///
    /// Directory faces load in sequence order and explicit fonts win last. Singular font_dir and ordered font_dirs
    /// are mutually exclusive. Missing directories fail, malformed supported font files fail, and empty valid inputs
    /// retain ordinary fallback. Tracked rendering accepts revision_style="legal" for blue double-underlined
    /// insertions, red struck deletions and green moves. Plain is the default. Unknown values or legal styling with
    /// accepted view raise ValueError.
    ///
    /// fillable_forms=True exports the content controls and legacy form fields of the body, its text boxes, the
    /// headers and footers and the notes as fillable PDF form fields: text, check boxes, lists and dates with their
    /// values. A control tagged "signature" or "signature:<name>" becomes an empty signature field. It needs the
    /// accepted view, and raises ValueError with revision_view="tracked".
    ///
    /// revision_view="tracked" draws deletions struck through, insertions underlined and a change bar. A link to a
    /// bookmark (a table of contents entry, ``add_internal_hyperlink``) goes to the bookmark's paragraph, and links
    /// are tagged for screen readers. Pictures in PNG (interlaced too) and JPEG are drawn. A chart number format
    /// oxoffice cannot apply draws its labels as General, with a diagnostic, and Wingdings 2 bullets are mapped to
    /// Unicode. Every render has a ``..._with_diagnostics`` twin that returns ``(result, diagnostics)``.
    ///
    /// comments="margin" prints the comments of the body in a pane on the right of each page, as Word prints its
    /// markup; the page shrinks to leave room on the same paper. The default is "none". It excludes fillable_forms
    /// (ValueError), as does any other value than "none" or "margin".
    #[pyo3(signature = (*, fonts = None, font_dir = None, font_dirs = None, system_fonts = false, bundled_fonts_only = false, revision_view = "accepted", revision_style = "plain", comments = "none", fillable_forms = false))]
    #[allow(clippy::too_many_arguments)]
    fn to_pdf<'py>(
        &self,
        py: Python<'py>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        system_fonts: bool,
        bundled_fonts_only: bool,
        revision_view: &str,
        revision_style: &str,
        comments: &str,
        fillable_forms: bool,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let mut options = parse_render_options(revision_view, revision_style, comments)?;
        options = with_font_switches(options, system_fonts, bundled_fonts_only)?;
        options.fillable_forms = check_fillable_forms(fillable_forms, revision_view, comments)?;
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });
        py.detach(|| {
            self.inner
                .to_pdf_with_diagnostics(font_refs.as_deref().unwrap_or(&[]), options)
                .map(|(bytes, _)| bytes)
        })
        .map(|bytes| PyBytes::new(py, &bytes))
        .map_err(|error| docx_to_pyerr(py, error))
    }

    /// Renders the document to PDF as ``to_pdf`` does and returns ``(pdf_bytes, diagnostics)``, where ``diagnostics``
    /// is a tuple of strings such as the font substitutions made (for example ``"Font 'Calibri' substituted: selected
    /// 'Carlito' from the bundled tier"``). ``revision_view`` is ``"accepted"`` (default) or ``"tracked"``,
    /// ``revision_style`` ``"plain"`` or ``"legal"`` (only with ``"tracked"``), and ``fillable_forms`` (only with
    /// ``"accepted"``) writes form fields as fillable. ``comments`` is ``"none"`` (default) or ``"margin"``, as for
    /// ``to_pdf``.
    #[pyo3(signature = (*, fonts = None, font_dir = None, font_dirs = None, system_fonts = false, bundled_fonts_only = false, revision_view = "accepted", revision_style = "plain", comments = "none", fillable_forms = false))]
    #[allow(clippy::too_many_arguments)]
    fn to_pdf_with_diagnostics<'py>(
        &self,
        py: Python<'py>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        system_fonts: bool,
        bundled_fonts_only: bool,
        revision_view: &str,
        revision_style: &str,
        comments: &str,
        fillable_forms: bool,
    ) -> PyResult<(Bound<'py, PyBytes>, Bound<'py, PyTuple>)> {
        let mut options = parse_render_options(revision_view, revision_style, comments)?;
        options = with_font_switches(options, system_fonts, bundled_fonts_only)?;
        options.fillable_forms = check_fillable_forms(fillable_forms, revision_view, comments)?;
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });
        let (payload, diagnostics) = py
            .detach(|| {
                self.inner
                    .to_pdf_with_diagnostics(font_refs.as_deref().unwrap_or(&[]), options)
            })
            .map_err(|error| docx_to_pyerr(py, error))?;
        let messages = PyTuple::new(py, diagnostics.iter().map(|d| d.message.as_str()))?;
        Ok((PyBytes::new(py, &payload), messages))
    }
    /// Renders the document to a byte-for-byte reproducible PDF/A and returns its bytes; ``profile`` is ``"pdfa-2b"``
    /// (default) or ``"pdfa-3b"``, anything else raises ``ValueError``, and ``fillable_forms=True`` writes form
    /// fields as fillable. It takes no font or revision options (bundled fonts, accepted view).
    #[pyo3(signature = (profile = "pdfa-2b", *, fillable_forms = false))]
    fn to_pdfa_deterministic<'py>(
        &self,
        py: Python<'py>,
        profile: &str,
        fillable_forms: bool,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let profile = match profile {
            "pdfa-2b" => oxoffice_docx::PdfConformance::PdfA2b,
            "pdfa-3b" => oxoffice_docx::PdfConformance::PdfA3b,
            _ => {
                return Err(PyValueError::new_err(format!(
                    "profile must be pdfa-2b or pdfa-3b, not {profile:?}"
                )));
            }
        };
        let options = oxoffice_docx::RenderOptions::default().with_fillable_forms(fillable_forms);
        py.detach(|| {
            self.inner
                .to_pdfa_deterministic_with_options(profile, options)
        })
        .map(|bytes| PyBytes::new(py, &bytes))
        .map_err(|error| docx_to_pyerr(py, error))
    }

    /// Render the page at the zero-based ``page_index`` to PNG at ``dpi`` (default 150) and return the ``bytes``, or
    /// ``None`` when the document has no such page. ``revision_view`` is ``"accepted"`` (default) or ``"tracked"``,
    /// ``revision_style`` ``"plain"`` or ``"legal"`` (tracked view only); the font arguments and ``comments`` are those of ``to_pdf``.
    #[pyo3(signature = (page_index, dpi = 150.0, *, fonts = None, font_dir = None, font_dirs = None, system_fonts = false, bundled_fonts_only = false, revision_view = "accepted", revision_style = "plain", comments = "none"))]
    #[allow(clippy::too_many_arguments)]
    fn render_page_to_png<'py>(
        &self,
        py: Python<'py>,
        page_index: usize,
        dpi: f64,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        system_fonts: bool,
        bundled_fonts_only: bool,
        revision_view: &str,
        revision_style: &str,
        comments: &str,
    ) -> PyResult<Option<Bound<'py, PyBytes>>> {
        let mut options = parse_render_options(revision_view, revision_style, comments)?;
        options = with_font_switches(options, system_fonts, bundled_fonts_only)?;
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });
        py.detach(|| {
            self.inner
                .render_page_to_png_with_diagnostics(
                    page_index,
                    dpi,
                    font_refs.as_deref().unwrap_or(&[]),
                    options,
                )
                .map(|(bytes, _)| bytes)
        })
        .map(|bytes| bytes.map(|bytes| PyBytes::new(py, &bytes)))
        .map_err(|error| docx_to_pyerr(py, error))
    }

    /// Like ``render_page_to_png``, returning ``(png, diagnostics)``: the PNG ``bytes`` (``None`` for a page that
    /// does not exist) and a tuple of ``str`` messages about the render, such as a font that was substituted.
    /// ``comments="margin"`` prints the comments in a pane on the right of each page, as for ``to_pdf``.
    #[pyo3(signature = (page_index, dpi = 150.0, *, fonts = None, font_dir = None, font_dirs = None, system_fonts = false, bundled_fonts_only = false, revision_view = "accepted", revision_style = "plain", comments = "none"))]
    #[allow(clippy::too_many_arguments)]
    fn render_page_to_png_with_diagnostics<'py>(
        &self,
        py: Python<'py>,
        page_index: usize,
        dpi: f64,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        system_fonts: bool,
        bundled_fonts_only: bool,
        revision_view: &str,
        revision_style: &str,
        comments: &str,
    ) -> PyResult<(Option<Bound<'py, PyBytes>>, Bound<'py, PyTuple>)> {
        let mut options = parse_render_options(revision_view, revision_style, comments)?;
        options = with_font_switches(options, system_fonts, bundled_fonts_only)?;
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });
        let (payload, diagnostics) = py
            .detach(|| {
                self.inner.render_page_to_png_with_diagnostics(
                    page_index,
                    dpi,
                    font_refs.as_deref().unwrap_or(&[]),
                    options,
                )
            })
            .map_err(|error| docx_to_pyerr(py, error))?;
        let messages = PyTuple::new(py, diagnostics.iter().map(|d| d.message.as_str()))?;
        Ok((payload.map(|bytes| PyBytes::new(py, &bytes)), messages))
    }
    /// Render the page at the zero-based ``page_index`` to SVG and return a ``SvgRenderResult`` (``svg``, the markup
    /// as a ``str``, and ``diagnostics``, a tuple of ``SvgDiagnostic``), or ``None`` when the document has no such
    /// page. The font arguments are those of ``to_pdf``.
    #[pyo3(signature = (page_index, *, fonts = None, font_dir = None, font_dirs = None, system_fonts = false, bundled_fonts_only = false))]
    #[allow(clippy::too_many_arguments)]
    fn render_page_to_svg<'py>(
        &self,
        py: Python<'py>,
        page_index: usize,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        system_fonts: bool,
        bundled_fonts_only: bool,
    ) -> PyResult<Option<PySvgRenderResult>> {
        let options = with_font_switches(
            oxoffice_docx::RenderOptions::default(),
            system_fonts,
            bundled_fonts_only,
        )?;
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });
        let rendered = py
            .detach(|| {
                self.inner
                    .layout_for_render(font_refs.as_deref().unwrap_or(&[]), options)
                    .map(|layout| oxoffice_docx::render_page(&layout.layout, page_index))
            })
            .map_err(|error| docx_to_pyerr(py, error))?;
        Ok(rendered.map(|result| PySvgRenderResult {
            svg: result.svg,
            diagnostics: result
                .diagnostics
                .into_iter()
                .map(|diagnostic| PySvgDiagnostic {
                    path: diagnostic.path,
                    message: diagnostic.message,
                })
                .collect(),
        }))
    }

    /// Render every page to PNG at ``dpi`` (default 150) and return a list of ``bytes``, one per page in order. The
    /// font arguments are those of ``to_pdf`` (``system_fonts`` and ``bundled_fonts_only`` exclude each other,
    /// ``ValueError``); ``revision_view`` is ``"accepted"`` (default) or ``"tracked"``, and ``revision_style`` is
    /// ``"plain"`` (default) or ``"legal"``, which needs the tracked view (``ValueError`` otherwise). ``comments="margin"`` prints the comments in a pane on
    /// the right of each page, as for ``to_pdf``.
    #[pyo3(signature = (dpi = 150.0, *, fonts = None, font_dir = None, font_dirs = None, system_fonts = false, bundled_fonts_only = false, revision_view = "accepted", revision_style = "plain", comments = "none"))]
    #[allow(clippy::too_many_arguments)] // Explicit public rendering keyword operands.
    fn render_all_pages<'py>(
        &self,
        py: Python<'py>,
        dpi: f64,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        system_fonts: bool,
        bundled_fonts_only: bool,
        revision_view: &str,
        revision_style: &str,
        comments: &str,
    ) -> PyResult<Bound<'py, PyList>> {
        let mut options = parse_render_options(revision_view, revision_style, comments)?;
        options = with_font_switches(options, system_fonts, bundled_fonts_only)?;
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });
        let pages = py
            .detach(|| {
                self.inner
                    .render_all_pages_with_diagnostics(
                        dpi,
                        font_refs.as_deref().unwrap_or(&[]),
                        options,
                    )
                    .map(|(pages, _)| pages)
            })
            .map_err(|error| docx_to_pyerr(py, error))?;
        PyList::new(py, pages.iter().map(|page| PyBytes::new(py, page)))
    }

    /// Like ``render_all_pages``, returning ``(pages, diagnostics)``: the list of PNG ``bytes`` and a tuple of
    /// ``str`` messages about the render, such as a font that was substituted. ``comments="margin"`` prints the
    /// comments in a pane on the right of each page, as for ``to_pdf``.
    #[pyo3(signature = (dpi = 150.0, *, fonts = None, font_dir = None, font_dirs = None, system_fonts = false, bundled_fonts_only = false, revision_view = "accepted", revision_style = "plain", comments = "none"))]
    #[allow(clippy::too_many_arguments)] // Explicit public rendering keyword operands.
    fn render_all_pages_with_diagnostics<'py>(
        &self,
        py: Python<'py>,
        dpi: f64,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        system_fonts: bool,
        bundled_fonts_only: bool,
        revision_view: &str,
        revision_style: &str,
        comments: &str,
    ) -> PyResult<(Bound<'py, PyList>, Bound<'py, PyTuple>)> {
        let mut options = parse_render_options(revision_view, revision_style, comments)?;
        options = with_font_switches(options, system_fonts, bundled_fonts_only)?;
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });
        let (payload, diagnostics) = py
            .detach(|| {
                self.inner.render_all_pages_with_diagnostics(
                    dpi,
                    font_refs.as_deref().unwrap_or(&[]),
                    options,
                )
            })
            .map_err(|error| docx_to_pyerr(py, error))?;
        let messages = PyTuple::new(py, diagnostics.iter().map(|d| d.message.as_str()))?;
        Ok((
            PyList::new(py, payload.iter().map(|bytes| PyBytes::new(py, bytes)))?,
            messages,
        ))
    }
    /// Render pages to images and return them: for ``format`` ``"png"`` (default) or ``"jpeg"`` a list of ``bytes``,
    /// one per page, for ``"tiff"`` a single ``bytes`` holding one multi-page TIFF. ``pages`` is a list of distinct
    /// zero-based page indices, rendered in the order given (all pages when None). ``dpi`` defaults to 150,
    /// ``quality`` (JPEG) to 90, and ``transparent=True`` leaves a PNG background transparent. ``LayoutError`` for a
    /// page out of range, a repeated page or an empty list, ``DocxError`` for another ``format``; ``revision_view``
    /// and ``revision_style`` as for ``render_page_to_png``; ``comments="margin"`` prints the comments in a pane on
    /// the right of each page, as for ``to_pdf``.
    #[pyo3(signature = (*, dpi = 150.0, format = "png", quality = 90, transparent = false, pages = None, fonts = None, font_dir = None, font_dirs = None, system_fonts = false, bundled_fonts_only = false, revision_view = "accepted", revision_style = "plain", comments = "none"))]
    #[allow(clippy::too_many_arguments)]
    fn render_pages<'py>(
        &self,
        py: Python<'py>,
        dpi: f64,
        format: &str,
        quality: u8,
        transparent: bool,
        pages: Option<Vec<usize>>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        system_fonts: bool,
        bundled_fonts_only: bool,
        revision_view: &str,
        revision_style: &str,
        comments: &str,
    ) -> PyResult<Py<PyAny>> {
        // The twin selects page indices from the exact layout it paints.
        // Reuse that path so caller fonts cannot leave stale page bounds.
        self.render_pages_with_diagnostics(
            py,
            dpi,
            format,
            quality,
            transparent,
            pages,
            fonts,
            font_dir,
            font_dirs,
            system_fonts,
            bundled_fonts_only,
            revision_view,
            revision_style,
            comments,
        )
        .map(|(payload, _)| payload)
    }

    /// Like ``render_pages``, returning ``(images, diagnostics)``: the rendered pages (a list of ``bytes``, or one
    /// TIFF ``bytes``) and a tuple of ``str`` messages about the render, such as a font that was substituted.
    /// ``comments="margin"`` prints the comments in a pane on the right of each page, as for ``to_pdf``.
    #[pyo3(signature = (*, dpi = 150.0, format = "png", quality = 90, transparent = false, pages = None, fonts = None, font_dir = None, font_dirs = None, system_fonts = false, bundled_fonts_only = false, revision_view = "accepted", revision_style = "plain", comments = "none"))]
    #[allow(clippy::too_many_arguments)]
    fn render_pages_with_diagnostics<'py>(
        &self,
        py: Python<'py>,
        dpi: f64,
        format: &str,
        quality: u8,
        transparent: bool,
        pages: Option<Vec<usize>>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        system_fonts: bool,
        bundled_fonts_only: bool,
        revision_view: &str,
        revision_style: &str,
        comments: &str,
    ) -> PyResult<(Py<PyAny>, Bound<'py, PyTuple>)> {
        let mut options = parse_render_options(revision_view, revision_style, comments)?;
        options = with_font_switches(options, system_fonts, bundled_fonts_only)?;
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });
        let (rendered, diagnostics) = py
            .detach(|| {
                let format = parse_raster_format(format, quality, transparent)?;
                let raster = oxoffice_docx::RasterOptions { dpi, format };
                self.inner.render_pages_with_diagnostics(
                    pages.as_deref(),
                    raster,
                    font_refs.as_deref().unwrap_or(&[]),
                    options,
                )
            })
            .map_err(|error| docx_to_pyerr(py, error))?;
        let payload = match rendered {
            oxoffice_docx::RasterOutput::SeparatePages(pages) => {
                PyList::new(py, pages.iter().map(|bytes| PyBytes::new(py, bytes)))?
                    .into_any()
                    .unbind()
            }
            oxoffice_docx::RasterOutput::MultiPageTiff(bytes) => {
                PyBytes::new(py, &bytes).into_any().unbind()
            }
        };
        let messages = PyTuple::new(py, diagnostics.iter().map(|d| d.message.as_str()))?;
        Ok((payload, messages))
    }
    /// Record how ``edited`` differs from this document as tracked changes.
    ///
    /// ``granularity`` selects the unit of a text change. The default ``"run"`` replaces a changed run whole, while
    /// ``"word"`` and ``"character"`` mark only the changed words or characters (``"word"`` writes one deletion then
    /// one insertion for each changed stretch). A paragraph deleted and inserted whole carries its simple fields in
    /// Word's complex form and its links as ``HYPERLINK`` fields. ``ignored_stories`` takes
    /// ``Story.kind`` names. The ignore options and ``ignored_stories`` are left-biased: an ignored difference or
    /// story keeps this document's content. With ``ignore_comments=True`` the result keeps this document's comments
    /// and anchors, and the comments of ``edited`` are not carried over. An unknown option value raises
    /// ``DocxError``.
    ///
    /// This document may already hold tracked changes, such as the redline of an earlier comparison. A paragraph,
    /// table or content control that holds one is kept byte for byte when ``edited`` holds it unchanged, and the new
    /// revisions take ids that no compared story of either document uses. Any other change to such a paragraph, table
    /// or content control raises ``DocxError`` with its location, and the document is left unchanged. Section
    /// properties holding revisions must also stay unchanged in both inputs. Changing them raises ``DocxError``.
    /// The error names ``accept_existing=True``: Word's "compare as if tracked changes were accepted". With it, each
    /// of this document and ``edited`` that holds tracked changes is compared in its accepted view, so the redline
    /// holds only the new revisions, and the result says it with one ``ComparisonDiagnostic`` per such document
    /// (location ``original`` or ``edited``: ``accepted N existing tracked revisions of the original before
    /// comparing``, plus ``; N comments of the deleted text dropped`` when accepting a deletion removed comments). Neither input is changed by the acceptance, and a refused comparison leaves this document as it
    /// was. Without tracked changes in either, it does nothing.
    ///
    /// Bookmark ids, which Word renumbers on every save, and the ``_Toc`` names a rebuilt table of contents gives its
    /// heading bookmarks are no change: a body bookmark both documents hold keeps this document's id, a heading
    /// paired with one of this document's takes its ``_Toc`` name, a new heading takes a fresh one where this
    /// document uses its own, and the links and page references of ``edited`` follow them. Footnote and endnote ids,
    /// which Word also renumbers, take this document's, the notes of each kind paired in reference order. A footnote
    /// or an endnote added or removed is inserted or deleted whole with its reference, and one whose reference moved
    /// is deleted with its old reference and inserted again, under a new id, with the new one, as Word shows it.
    /// Comment ids, which Word renumbers too, follow the same rule: a comment of the edited document written as one of
    /// the original, apart from its id (same attributes, same content as written), is that comment and takes its id; a
    /// changed author, date or paragraph id makes it another comment, which keeps its own id unless the original uses
    /// it.
    ///
    /// No tracked change records a bookmark: a paragraph whose bookmarks differ is deleted and inserted whole, the
    /// insertion first, and a bookmark both documents hold is written once, outside the revision marks, its start in
    /// the insertion and its end in the deletion, as Word resolves them. Accepting leaves such an end just after the
    /// inserted paragraph, and rejecting such a start at the restored paragraph's start, over the same text. Such a
    /// paragraph is still refused when a bookmark both documents hold starts or ends inside its text, or sits under
    /// another id or inside a hyperlink or control, or when it holds a complex field or a comment range both
    /// documents hold. A bookmark start or end between two paragraphs, as Google Docs writes the start of each
    /// heading's bookmark, goes into the deleted or inserted paragraph beside it, in a revision of its own; with no
    /// such paragraph it is refused. One both documents hold, after paragraphs added or removed with no paragraph
    /// before them, goes at the start of the paragraph after it.
    #[pyo3(signature = (
        edited,
        author,
        timestamp,
        *,
        granularity = "run",
        ignore_formatting = false,
        ignore_whitespace = false,
        ignore_fields = false,
        ignore_comments = false,
        accept_existing = false,
        ignored_stories = None,
    ))]
    #[allow(clippy::too_many_arguments)]
    fn compare<'py>(
        &mut self,
        edited: &PyDocument,
        author: &str,
        timestamp: &str,
        py: Python<'py>,
        granularity: &str,
        ignore_formatting: bool,
        ignore_whitespace: bool,
        ignore_fields: bool,
        ignore_comments: bool,
        accept_existing: bool,
        ignored_stories: Option<Vec<String>>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        self.inner
            .refuse_under_tracked_changes("Document.compare")
            .map_err(|error| docx_to_pyerr(py, error))?;
        let mut candidate = self.inner.clone_for_staging();
        let (diagnostics, changed) = py
            .detach(|| {
                let options = oxoffice_docx::ComparisonOptions {
                    granularity: parse_comparison_granularity(granularity)?,
                    ignore_formatting,
                    ignore_whitespace,
                    ignore_fields,
                    ignore_comments,
                    accept_existing,
                    ignored_stories: ignored_stories
                        .iter()
                        .flatten()
                        .map(|name| parse_comparison_story(name))
                        .collect::<oxoffice_docx::Result<_>>()?,
                };
                let before = candidate.to_bytes()?;
                let diagnostics =
                    candidate.compare_with_options(&edited.inner, author, timestamp, &options)?;
                let changed = candidate.to_bytes()? != before;
                Ok::<_, oxoffice_docx::Error>((diagnostics, changed))
            })
            .map_err(|error| docx_to_pyerr(py, error))?;
        let result = PyTuple::new(
            py,
            diagnostics.into_iter().map(|item| PyComparisonDiagnostic {
                location: item.location,
                message: item.message,
            }),
        )?;
        if changed {
            let prepared = self.prepare_word_revision(
                py,
                &candidate,
                "Document.compare",
                crate::document::WordPublication::Conservative,
            )?;
            self.commit_word_revision(prepared)?;
            self.install_inner(candidate);
        }
        Ok(result)
    }

    /// Every comment of the document as a tuple of ``Comment``, replies included (``parent_id`` names the comment
    /// replied to), in a property that returns a new snapshot each time. A ``date`` is ``None`` for an undated
    /// comment.
    #[getter]
    fn comments<'py>(slf: &Bound<'py, Self>) -> PyResult<Bound<'py, PyTuple>> {
        let py = slf.py();
        let owner = std::sync::Arc::new(slf.clone().unbind());
        let mut this = slf.borrow_mut();
        this.ensure_word_authority(py)?;
        let mut anchors = this
            .inner
            .comment_anchor_snapshot_results()
            .map_err(|error| docx_to_pyerr(py, error))?;
        let mut items = this
            .inner
            .standalone_story_item_snapshots()
            .map_err(|error| docx_to_pyerr(py, error))?
            .into_iter()
            .map(|item| (item.location().clone(), item))
            .collect::<HashMap<_, _>>();
        let mut metadata = this.inner.comment_metadata();
        let records = this
            .inner
            .comments()
            .into_iter()
            .map(|comment| {
                let snapshot = anchors.remove(&comment.id()).ok_or_else(|| {
                    PyValueError::new_err(
                        "comment snapshot is missing its checked ownership record",
                    )
                })?;
                // A comment whose anchor cannot be read or placed keeps its
                // record. The reason is that comment's issue.
                let (anchor, anchor_text, anchor_issue) = match snapshot
                    .map_err(|error| error.to_string())
                    .and_then(|(range, text)| {
                        range
                            .map(|range| -> PyResult<PyStoryRunRange> {
                                Ok(PyStoryRunRange {
                                    start: this.comment_story_position(
                                        py,
                                        &range.start,
                                        &mut items,
                                        &owner,
                                    )?,
                                    end: this.comment_story_position(
                                        py, &range.end, &mut items, &owner,
                                    )?,
                                })
                            })
                            .transpose()
                            .map(|anchor| (anchor, text))
                            .map_err(|error| error.to_string())
                    }) {
                    Ok((anchor, text)) => (anchor, text, None),
                    Err(issue) => (None, None, Some(issue)),
                };
                let metadata = metadata.remove(&comment.id()).unwrap_or_default();
                Ok(PyComment {
                    id: comment.id(),
                    author: comment.author().map(str::to_owned),
                    initials: comment.initials().map(str::to_owned),
                    date: comment.date().map(str::to_owned),
                    text: comment.text(),
                    parent_id: comment.parent_id(),
                    resolved: comment.resolved(),
                    durable_id: metadata.durable_id,
                    date_utc: metadata.date_utc,
                    anchor_text,
                    anchor,
                    anchor_issue,
                })
            })
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, records)
    }

    /// Every field of the document as a tuple of ``Field``, in document order, in a property that returns a new
    /// snapshot each time: the fields of the body, headers, footers, notes, comments and text boxes, nested fields
    /// included, each with the paragraph that holds it (``Field.anchor.start.item``). It reads the whole document, so
    /// call it once and keep the result.
    #[getter]
    fn fields<'py>(slf: &Bound<'py, Self>) -> PyResult<Bound<'py, PyTuple>> {
        let py = slf.py();
        let owner = std::sync::Arc::new(slf.clone().unbind());
        let mut this = slf.borrow_mut();
        this.ensure_word_authority(py)?;
        let fields = this
            .inner
            .fields()
            .map_err(|error| docx_to_pyerr(py, error))?;
        let mut items = this
            .inner
            .standalone_story_item_snapshots()
            .map_err(|error| docx_to_pyerr(py, error))?
            .into_iter()
            .map(|item| (item.location().clone(), item))
            .collect::<HashMap<_, _>>();
        let records = fields
            .iter()
            .map(|field| {
                Ok(PyField {
                    index: field.index(),
                    instruction: field.instruction().to_owned(),
                    result: field.result().to_owned(),
                    kind: match field.kind() {
                        oxoffice_docx::FieldKind::Simple => "simple",
                        oxoffice_docx::FieldKind::Complex => "complex",
                    }
                    .to_owned(),
                    story_kind: story_kind_name(field.story().kind()).to_owned(),
                    anchor: PyStoryRunRange {
                        start: this.comment_story_position(
                            py,
                            &field.anchor().start,
                            &mut items,
                            &owner,
                        )?,
                        end: this.comment_story_position(
                            py,
                            &field.anchor().end,
                            &mut items,
                            &owner,
                        )?,
                    },
                    spans_paragraphs: field.spans_paragraphs(),
                    dirty: field.dirty(),
                    locked: field.locked(),
                })
            })
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, records)
    }

    /// The sections of the document as a tuple of ``Section`` snapshots, in order, the last one being the section
    /// that ends the body (``is_final``). Lengths in a snapshot are plain EMU ints, ``None`` when the section sets
    /// none. A snapshot is read only: edit a section through ``section(i)`` or ``update_section``.
    #[getter]
    fn sections<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let sections = self
            .inner
            .sections()
            .map(section_snapshot)
            .collect::<Vec<_>>();
        PyTuple::new(py, sections)
    }

    /// Changes the page setup of section ``index`` (zero-based) and returns the updated ``Section`` snapshot; only
    /// the arguments given change. Lengths (``page_width``, ``page_height``, the margins, ``gutter``,
    /// ``column_spacing``, ``header_distance``, ``footer_distance``) are ``Length`` values or plain ints in EMU,
    /// stored in twips. A bare int is EMU: for every length but ``column_spacing`` one below 0.05 inch (45720) and not 0
    /// raises ``ValueError``, as it is nearly always twips (``1440``); pass ``Twips(1440)`` or ``Inches(1)``. For
    /// ``column_spacing`` a bare int that rounds to zero twips raises it. ``orientation`` is
    /// ``"portrait"`` or ``"landscape"`` (a change swaps the page size), ``break_type`` ``"nextPage"``,
    /// ``"continuous"``, ``"evenPage"``, ``"oddPage"`` or ``"nextColumn"``; an index out of range raises
    /// ``IndexError``, and under ``track_changes`` the edit is written as a section-properties revision.
    #[pyo3(signature = (
        index,
        *,
        orientation = None,
        page_width = None,
        page_height = None,
        margin_top = None,
        margin_right = None,
        margin_bottom = None,
        margin_left = None,
        gutter = None,
        column_count = None,
        column_spacing = None,
        page_number_start = None,
        header_distance = None,
        footer_distance = None,
        different_first_page = None,
        break_type = None,
    ))]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn update_section(
        &mut self,
        py: Python<'_>,
        index: usize,
        orientation: Option<&str>,
        page_width: Option<Bound<'_, PyAny>>,
        page_height: Option<Bound<'_, PyAny>>,
        margin_top: Option<Bound<'_, PyAny>>,
        margin_right: Option<Bound<'_, PyAny>>,
        margin_bottom: Option<Bound<'_, PyAny>>,
        margin_left: Option<Bound<'_, PyAny>>,
        gutter: Option<Bound<'_, PyAny>>,
        column_count: Option<u32>,
        column_spacing: Option<Bound<'_, PyAny>>,
        page_number_start: Option<u32>,
        header_distance: Option<Bound<'_, PyAny>>,
        footer_distance: Option<Bound<'_, PyAny>>,
        different_first_page: Option<bool>,
        break_type: Option<&str>,
    ) -> PyResult<PySection> {
        // Under tracked changes, the edit is written as a section change.
        let before = self.inner.section_properties_before_edit(index);
        let length = |value: Option<Bound<'_, PyAny>>, name: &str| {
            crate::length_argument(
                value.as_ref(),
                &format!("Document.update_section({name})"),
                crate::LengthUnit::PageGeometry,
            )
        };
        let page_width = length(page_width, "page_width")?;
        let page_height = length(page_height, "page_height")?;
        let margin_top = length(margin_top, "margin_top")?;
        let margin_right = length(margin_right, "margin_right")?;
        let margin_bottom = length(margin_bottom, "margin_bottom")?;
        let margin_left = length(margin_left, "margin_left")?;
        let gutter = length(gutter, "gutter")?;
        let column_spacing = crate::length_argument(
            column_spacing.as_ref(),
            "Document.update_section(column_spacing)",
            crate::LengthUnit::Twips,
        )?;
        let header_distance = length(header_distance, "header_distance")?;
        let footer_distance = length(footer_distance, "footer_distance")?;
        let orientation = orientation
            .map(|value| {
                ST_PageOrientation::from_str(value)
                    .map_err(|_| PyValueError::new_err("orientation must be portrait or landscape"))
            })
            .transpose()?;
        let break_type = break_type
            .map(|value| {
                ST_SectionType::from_str(value).map_err(|_| {
                    PyValueError::new_err(
                        "break type must be nextPage, continuous, evenPage, oddPage or nextColumn",
                    )
                })
            })
            .transpose()?;
        let mut section = self
            .inner
            .section_mut(index)
            .ok_or_else(|| PyIndexError::new_err("section index out of range"))?;

        let current = section.properties();
        let defaults = oxoffice_docx_oxml::CT_SectPr::default_letter();
        let page_size = if page_width.is_some() || page_height.is_some() {
            Some((
                given_or_current_length(
                    page_width,
                    current.page_width,
                    defaults.page_width.unwrap(),
                ),
                given_or_current_length(
                    page_height,
                    current.page_height,
                    defaults.page_height.unwrap(),
                ),
            ))
        } else {
            None
        };
        let margins = if [margin_top, margin_right, margin_bottom, margin_left]
            .iter()
            .any(Option::is_some)
        {
            Some((
                given_or_current_length(
                    margin_top,
                    current.margin_top,
                    defaults.margin_top.unwrap(),
                ),
                given_or_current_length(
                    margin_right,
                    current.margin_right,
                    defaults.margin_right.unwrap(),
                ),
                given_or_current_length(
                    margin_bottom,
                    current.margin_bottom,
                    defaults.margin_bottom.unwrap(),
                ),
                given_or_current_length(
                    margin_left,
                    current.margin_left,
                    defaults.margin_left.unwrap(),
                ),
            ))
        } else {
            None
        };
        let columns = if column_count.is_some() || column_spacing.is_some() {
            let current = section.columns();
            if current.is_none()
                && section.properties().columns.is_some()
                && (column_count.is_none() || column_spacing.is_none())
            {
                return Err(PyValueError::new_err(
                    "unequal-width columns require both column_count and column_spacing",
                ));
            }
            let count = column_count
                .or(current.map(|(count, _)| count))
                .unwrap_or(1);
            let spacing = given_or_current_length(
                column_spacing,
                current.map(|(_, spacing)| spacing.as_twips()),
                oxoffice_docx::Twips(720),
            );
            Some((count, spacing))
        } else {
            None
        };
        let distances = if header_distance.is_some() || footer_distance.is_some() {
            Some((
                given_or_current_length(
                    header_distance,
                    current.header_distance,
                    defaults.header_distance.unwrap(),
                ),
                given_or_current_length(
                    footer_distance,
                    current.footer_distance,
                    defaults.footer_distance.unwrap(),
                ),
            ))
        } else {
            None
        };

        // The native setters check one value at a time, so restore the
        // section if a later value is rejected after an earlier one applied.
        let saved = section.properties().clone();
        let applied = (|| -> oxoffice_docx::Result<()> {
            if let Some((width, height)) = page_size {
                section.set_page_size(width, height)?;
            }
            if let Some(orientation) = orientation {
                section.set_orientation(orientation);
            }
            if let Some((top, right, bottom, left)) = margins {
                section.set_margins(top, right, bottom, left)?;
            }
            if let Some(gutter) = gutter {
                section.set_gutter(oxoffice_docx::Length::emu(gutter))?;
            }
            if let Some((count, spacing)) = columns {
                section.set_columns(count, spacing)?;
            }
            if let Some(start) = page_number_start {
                section.set_page_number_start(start)?;
            }
            if let Some((header, footer)) = distances {
                section.set_header_footer_distance(header, footer)?;
            }
            if let Some(enabled) = different_first_page {
                section.set_different_first_page(enabled);
            }
            if let Some(break_type) = break_type {
                section.set_break_type(break_type);
            }
            Ok(())
        })();
        if let Err(error) = applied {
            *section.properties_mut() = saved;
            return Err(docx_to_pyerr(py, error));
        }
        if let Some(before) = before {
            self.inner
                .redline_section_edit(index, before)
                .map_err(|error| docx_to_pyerr(py, error))?;
        }
        Ok(self
            .inner
            .sections()
            .nth(index)
            .map(section_snapshot)
            .expect("the updated section exists"))
    }

    /// Add a footnote whose reference goes at the end of ``reference``. Under a tracked changes session the reference
    /// and the note's content are written as inserted: rejecting removes the note.
    ///
    /// ``reference`` is a body paragraph or its last run. The reference mark takes Word's ``FootnoteReference``
    /// style, and a notes part that is new gets Word's separator notes. The returned handle is retired by a
    /// structural edit and cannot be fetched again: keep its ``id`` to remove the note later with
    /// ``remove_footnote``.
    #[pyo3(signature = (reference, text = ""))]
    fn add_footnote(
        slf: &Bound<'_, Self>,
        py: Python<'_>,
        reference: &Bound<'_, PyAny>,
        text: &str,
    ) -> PyResult<Py<PyNote>> {
        Self::create_note(slf, py, reference, text, false)
    }
    /// Add an endnote, as ``add_footnote`` adds a footnote, tracked the same way under a session.
    #[pyo3(signature = (reference, text = ""))]
    fn add_endnote(
        slf: &Bound<'_, Self>,
        py: Python<'_>,
        reference: &Bound<'_, PyAny>,
        text: &str,
    ) -> PyResult<Py<PyNote>> {
        Self::create_note(slf, py, reference, text, true)
    }

    /// Sets how the document numbers and places its footnotes or endnotes: ``family`` is ``"footnote"`` or
    /// ``"endnote"``, ``format`` one of ``"decimal"``, ``"upperRoman"``, ``"lowerRoman"``, ``"upperLetter"``,
    /// ``"lowerLetter"``, ``"chicago"`` (the asterisk, dagger, double dagger and section sign, then doubled; ``None``
    /// keeps the family default: footnotes 1, 2, 3 and endnotes i, ii, iii, as Word shows them and a PDF draws them
    /// when the file sets no format), ``start`` the first number (a positive ``int``), ``restart`` ``"continuous"``,
    /// ``"eachSect"`` or ``"eachPage"``, and ``placement`` ``"pageBottom"``,
    /// ``"beneathText"``, ``"sectEnd"`` or ``"docEnd"`` (default ``"pageBottom"`` for footnotes, ``"docEnd"`` for
    /// endnotes). An unknown value raises ``ValueError``, ``start`` of 0 raises ``DocxError``; for one section use
    /// ``section(i).set_note_policy``.
    #[pyo3(signature = (family, *, format=None, start=None, restart="continuous", placement=None))]
    fn set_note_policy(
        &mut self,
        py: Python<'_>,
        family: &str,
        format: Option<&str>,
        start: Option<&Bound<'_, PyAny>>,
        restart: &str,
        placement: Option<&str>,
    ) -> PyResult<()> {
        let (family, policy) = checked_note_policy(family, format, start, restart, placement)?;
        // Settings only: no handle reads them, so the edit publishes nothing.
        self.inner
            .set_note_policy(family, policy)
            .map_err(|error| docx_to_pyerr(py, error))
    }

    /// Sets the page background colour of the document from six hex digits without ``#`` (for example ``"FDF6E3"``)
    /// and turns on its display. Anything else, ``"auto"`` included, raises ``DocxError``; under ``track_changes`` it
    /// raises ``DocxError`` too. There is no getter.
    fn set_page_color(&mut self, py: Python<'_>, color: &str) -> PyResult<()> {
        self.inner
            .refuse_under_tracked_changes("Document.set_page_color")
            .map_err(|error| docx_to_pyerr(py, error))?;
        // The page background and the settings, in place: no handle reads
        // them, so the edit publishes nothing and every handle stays.
        self.inner
            .set_page_color(color)
            .map_err(|error| docx_to_pyerr(py, error))?;
        #[cfg(debug_assertions)]
        if self.snapshot_scope.is_some() {
            self.assert_word_inventory_rebuilds(false);
        }
        Ok(())
    }

    /// Author the existing native VML compatibility watermark: a VML shape in every active header variant, creating
    /// the headers where there are none. Google Docs drops it. For one section and variant, with the size, rotation,
    /// colour and opacity, use ``section(i).set_text_watermark``.
    fn set_text_watermark(&mut self, py: Python<'_>, text: &str) -> PyResult<()> {
        self.edit_story_parts(py, "Document.set_text_watermark", |document| {
            document.set_text_watermark(text)
        })?;
        Ok(())
    }

    /// Author the existing native VML image watermark, with checked EMU dimensions, in every active header variant.
    /// Google Docs drops it. For one section and variant, use ``section(i).set_image_watermark``.
    fn set_image_watermark(
        &mut self,
        py: Python<'_>,
        data: &[u8],
        filename: &str,
        width: &Bound<'_, PyAny>,
        height: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let width = crate::required_length(
            width,
            "Document.set_image_watermark(width)",
            crate::LengthUnit::Emu,
        )?;
        let height = crate::required_length(
            height,
            "Document.set_image_watermark(height)",
            crate::LengthUnit::Emu,
        )?;
        self.edit_story_parts(py, "Document.set_image_watermark", |document| {
            document.set_image_watermark(
                data,
                filename,
                oxoffice_docx::Length::emu(width),
                oxoffice_docx::Length::emu(height),
            )
        })?;
        Ok(())
    }

    /// Returns the live ``SectionHandle`` of the section at ``index`` (zero-based), whose headers, footers,
    /// watermark, page border and note policy can be edited; ``IndexError`` when ``index`` is out of range. For a
    /// read-only snapshot use ``sections``, and for page setup ``update_section``.
    fn section(slf: &Bound<'_, Self>, index: usize) -> PyResult<PySectionHandle> {
        let mut document = slf.borrow_mut();
        if index >= document.inner.section_count() {
            return Err(PyIndexError::new_err("section index out of range"));
        }
        document.ensure_word_authority(slf.py())?;
        let (path, owner) = document.capture_owner(
            &WordOwnerLocation::Section(index),
            smallvec![],
            WordView::Owner,
            None,
        )?;
        Ok(PySectionHandle {
            document: slf.clone().unbind(),
            index,
            path,
            owner,
        })
    }
    /// The ``Settings`` of the document, a live view of the flags Word keeps in ``settings.xml``: ``track_revisions``
    /// (``True``, ``False`` or ``None``) and ``odd_and_even_pages_header_footer``, both readable and assignable.
    #[getter]
    fn settings(slf: &Bound<'_, Self>) -> PySettings {
        PySettings {
            document: slf.clone().unbind(),
        }
    }

    /// Insert a section break at section index ``index`` (``0`` to ``len(doc.sections)``, the last position appends
    /// one after the final section); it is carried by an empty paragraph, and the new section copies the page size,
    /// margins and columns of the previous one. ``IndexError`` when ``index`` is greater than the number of sections;
    /// ``DocxError`` under a tracked changes session.
    fn insert_section(&mut self, py: Python<'_>, index: usize) -> PyResult<()> {
        if index > self.inner.section_count() {
            return Err(PyIndexError::new_err("section index out of range"));
        }
        if self
            .publish_section_change_in_place(py, "Document.insert_section", |document| {
                document.try_insert_section_in_place(index)
            })?
            .is_some()
        {
            return Ok(());
        }
        let mut candidate = self.inner.clone_for_staging();
        candidate
            .insert_section(index)
            .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = self.prepare_word_revision(
            py,
            &candidate,
            "Document.insert_section",
            crate::document::WordPublication::Conservative,
        )?;
        self.commit_word_revision(prepared)?;
        self.install_inner(candidate);
        Ok(())
    }

    /// Remove the section break at section index ``index`` (zero-based); the paragraphs stay and join the
    /// neighbouring section. ``IndexError`` when ``index`` is out of range; ``DocxError`` for the only section of a
    /// document or under a tracked changes session.
    fn remove_section(&mut self, py: Python<'_>, index: usize) -> PyResult<()> {
        if index >= self.inner.section_count() {
            return Err(PyIndexError::new_err("section index out of range"));
        }
        if self
            .publish_section_change_in_place(py, "Document.remove_section", |document| {
                document.try_remove_section_in_place(index)
            })?
            .is_some()
        {
            return Ok(());
        }
        let mut candidate = self.inner.clone_for_staging();
        candidate
            .remove_section(index)
            .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = self.prepare_word_revision(
            py,
            &candidate,
            "Document.remove_section",
            crate::document::WordPublication::Conservative,
        )?;
        self.commit_word_revision(prepared)?;
        self.install_inner(candidate);
        Ok(())
    }

    /// The styles of the document as a tuple of ``Style`` snapshots in file order (``name``, ``style_id``,
    /// ``style_type``, ``is_default``, ``based_on``, ...). Looking one up by name raises ``NotImplementedError``: use
    /// ``set_style`` to change one.
    #[getter]
    fn styles<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let snapshots = PyTuple::new(py, self.inner.styles().into_iter().map(style_snapshot))?;
        py.import("oxoffice.docx")?
            .getattr("_StyleSnapshots")?
            .call1((snapshots,))?
            .cast_into::<PyTuple>()
            .map_err(Into::into)
    }

    // Create a style as python-docx's `styles.add_style` does, deriving the
    // ID from the name unless one is given, with the formatting given as
    // keywords. Styles change no content, so handles stay valid.
    /// Create a style as python-docx's ``styles.add_style`` does.
    ///
    /// Unless ``style_id`` is given, the ID keeps the ASCII letters, digits and hyphens of the name, as Word derives
    /// one, or is ``a``, ``a0`` and so on when none is left. ``based_on`` and ``next_style`` take an ID or a name.
    /// Lengths and the font size are EMU. A Length line_spacing writes an exact pitch, and an int or float writes a
    /// line multiple with the auto rule. Raises ``KeyError`` when a base or next style names no style, ``TypeError``
    /// for a bool or another line_spacing type, and ``ValueError`` for a duplicate ID or name or any other invalid
    /// argument.
    ///
    /// ``borders`` maps an edge (``top``, ``bottom``, ``left``, ``right``, ``between`` or ``bar``) to ``(style, size,
    /// color)``: a border style name (``none``, ``single``, ``thick``, ``double``, ``dotted``, ``dashed``,
    /// ``dotDash`` or ``wave``), the width in eighths of a point, and an ``RGBColor``. ``tab_stops`` is a list of
    /// ``(position, alignment, leader)``: a length, a ``WD_TAB_ALIGNMENT`` member and a ``WD_TAB_LEADER`` member or
    /// ``None``. The paragraph keywords (spacing, indents, alignment, line spacing, keep and page-break flags, borders,
    /// shading, tab stops) raise ``ValueError`` on a character style.
    #[pyo3(signature = (
        name,
        style_type = "paragraph",
        *,
        style_id = None,
        based_on = None,
        next_style = None,
        font_name = None,
        font_size = None,
        bold = None,
        italic = None,
        color = None,
        space_before = None,
        space_after = None,
        left_indent = None,
        right_indent = None,
        first_line_indent = None,
        alignment = None,
        line_spacing = None,
        underline = None,
        keep_with_next = None,
        keep_together = None,
        page_break_before = None,
        borders = None,
        shading = None,
        tab_stops = None,
    ))]
    #[allow(clippy::too_many_arguments)]
    fn add_style(
        &mut self,
        py: Python<'_>,
        name: &str,
        style_type: &str,
        style_id: Option<&str>,
        based_on: Option<&str>,
        next_style: Option<&str>,
        font_name: Option<String>,
        font_size: Option<&Bound<'_, PyAny>>,
        bold: Option<bool>,
        italic: Option<bool>,
        color: Option<&Bound<'_, PyAny>>,
        space_before: Option<&Bound<'_, PyAny>>,
        space_after: Option<&Bound<'_, PyAny>>,
        left_indent: Option<&Bound<'_, PyAny>>,
        right_indent: Option<&Bound<'_, PyAny>>,
        first_line_indent: Option<&Bound<'_, PyAny>>,
        alignment: Option<i32>,
        line_spacing: Option<&Bound<'_, PyAny>>,
        underline: Option<&Bound<'_, PyAny>>,
        keep_with_next: Option<bool>,
        keep_together: Option<bool>,
        page_break_before: Option<bool>,
        borders: Option<&Bound<'_, PyAny>>,
        shading: Option<&Bound<'_, PyAny>>,
        tab_stops: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<PyStyle> {
        let color = color
            .filter(|value| !value.is_none())
            .map(|value| oxoffice_py_support::rgb_channels(value, "Document.add_style(color)"))
            .transpose()?;
        let length = |value, name: &str, unit| {
            crate::length_argument(value, &format!("Document.add_style({name})"), unit)
        };
        let font_size = length(font_size, "font_size", crate::LengthUnit::HalfPoints)?;
        let space_before = length(space_before, "space_before", crate::LengthUnit::Twips)?;
        let space_after = length(space_after, "space_after", crate::LengthUnit::Twips)?;
        let left_indent = length(left_indent, "left_indent", crate::LengthUnit::Twips)?;
        let right_indent = length(right_indent, "right_indent", crate::LengthUnit::Twips)?;
        let first_line_indent = length(
            first_line_indent,
            "first_line_indent",
            crate::LengthUnit::Twips,
        )?;
        type NewStyle = fn(&str, &str) -> oxoffice_docx::StyleBuilder;
        let (native_type, new_style): (oxoffice_docx::StyleType, NewStyle) = match style_type {
            "paragraph" => (
                oxoffice_docx::StyleType::Paragraph,
                oxoffice_docx::StyleBuilder::paragraph,
            ),
            "character" => (
                oxoffice_docx::StyleType::Character,
                oxoffice_docx::StyleBuilder::character,
            ),
            "table" => (
                oxoffice_docx::StyleType::Table,
                oxoffice_docx::StyleBuilder::table,
            ),
            _ => {
                return Err(PyValueError::new_err(
                    "style_type must be 'paragraph', 'character' or 'table'",
                ));
            }
        };
        let style_id =
            style_id.map_or_else(|| style_id_from_name(&self.inner, name), str::to_owned);
        if name.trim().is_empty() || style_id.trim().is_empty() {
            return Err(PyValueError::new_err(
                "a style name and style ID cannot be blank",
            ));
        }
        if self.inner.style(&style_id).is_some() {
            return Err(PyValueError::new_err(format!(
                "a style with the ID '{style_id}' already exists"
            )));
        }
        let lowered = name.to_lowercase();
        if self.inner.styles().iter().any(|style| {
            style
                .name()
                .is_some_and(|name| name.to_lowercase() == lowered)
        }) {
            return Err(PyValueError::new_err(format!(
                "a style named '{name}' already exists"
            )));
        }
        let formatting = StyleFormatting {
            method: "Document.add_style",
            font_name,
            font_size,
            bold,
            italic,
            color,
            space_before,
            space_after,
            left_indent,
            right_indent,
            first_line_indent,
            alignment,
            line_spacing: line_spacing
                .filter(|v| !v.is_none())
                .map(|v| Some(v.clone().unbind())),
            underline: underline
                .filter(|v| !v.is_none())
                .map(|v| v.clone().unbind()),
            keep_with_next,
            keep_together,
            page_break_before,
            borders: borders.filter(|v| !v.is_none()).map(|v| v.clone().unbind()),
            shading: shading.filter(|v| !v.is_none()).map(|v| v.clone().unbind()),
            tab_stops: tab_stops
                .filter(|v| !v.is_none())
                .map(|v| v.clone().unbind()),
        };
        let mut builder = new_style(&style_id, name);
        if let Some(parent) = based_on {
            builder = builder.based_on(&style_id_of_type(&self.inner, parent, native_type)?);
        }
        if let Some(next) = next_style {
            if native_type != oxoffice_docx::StyleType::Paragraph {
                return Err(PyValueError::new_err(
                    "only a paragraph style has a next style",
                ));
            }
            builder = builder.next_style(&style_id_of_type(
                &self.inner,
                next,
                oxoffice_docx::StyleType::Paragraph,
            )?);
        }
        if let Some(properties) = formatting.paragraph_properties(py, None)? {
            if native_type == oxoffice_docx::StyleType::Character {
                return Err(PyValueError::new_err(
                    "a character style takes no paragraph formatting",
                ));
            }
            builder = builder.replace_paragraph_properties(properties);
        }
        if let Some(properties) = formatting.run_properties(py, None)? {
            builder = builder.run_properties(properties);
            if let Some(name) = &formatting.font_name {
                builder = builder.font(name);
            }
            if let Some((r, g, b)) = formatting.color {
                builder = builder.color(&format!("{r:02X}{g:02X}{b:02X}"));
            }
        }
        self.inner
            .add_style(builder)
            .map_err(|error| docx_to_pyerr(py, error))?;
        Ok(style_snapshot(
            self.inner
                .style(&style_id)
                .expect("the style was just added"),
        ))
    }

    // Update only the supplied formatting on a defined style. The native
    // setter stages and validates the complete style graph before publishing.
    /// Update the supplied formatting on a style selected by ID or name.
    ///
    /// Unspecified properties keep their existing values. None for line_spacing clears the line and its rule.
    /// Omitting line_spacing keeps both. Lengths and font size are EMU. A Length line_spacing writes an exact pitch,
    /// and an int or float writes a line multiple with the auto rule. Invalid style references, invalid values or
    /// graph changes leave the document unchanged.
    ///
    /// ``borders`` and ``tab_stops`` take the forms of ``add_style``. ``borders`` sets the edges it names and leaves
    /// the others; an empty mapping removes all of them. ``tab_stops`` replaces the whole set; an empty list removes
    /// it. ``KeyError`` when the style does not exist. ``font_name`` clears the theme font attributes it replaces,
    /// and ``color`` the theme colour attributes.
    #[pyo3(signature = (
        style,
        *,
        based_on = None,
        next_style = None,
        font_name = None,
        font_size = None,
        bold = None,
        italic = None,
        color = None,
        space_before = None,
        space_after = None,
        left_indent = None,
        right_indent = None,
        first_line_indent = None,
        alignment = None,
        line_spacing = StyleLineSpacingArg::Omitted,
        underline = None,
        keep_with_next = None,
        keep_together = None,
        page_break_before = None,
        borders = None,
        shading = None,
        tab_stops = None,
    ))]
    #[allow(clippy::too_many_arguments)]
    fn set_style(
        &mut self,
        py: Python<'_>,
        style: &str,
        based_on: Option<&str>,
        next_style: Option<&str>,
        font_name: Option<String>,
        font_size: Option<&Bound<'_, PyAny>>,
        bold: Option<bool>,
        italic: Option<bool>,
        color: Option<&Bound<'_, PyAny>>,
        space_before: Option<&Bound<'_, PyAny>>,
        space_after: Option<&Bound<'_, PyAny>>,
        left_indent: Option<&Bound<'_, PyAny>>,
        right_indent: Option<&Bound<'_, PyAny>>,
        first_line_indent: Option<&Bound<'_, PyAny>>,
        alignment: Option<i32>,
        line_spacing: StyleLineSpacingArg,
        underline: Option<&Bound<'_, PyAny>>,
        keep_with_next: Option<bool>,
        keep_together: Option<bool>,
        page_break_before: Option<bool>,
        borders: Option<&Bound<'_, PyAny>>,
        shading: Option<&Bound<'_, PyAny>>,
        tab_stops: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<PyStyle> {
        let color = color
            .filter(|value| !value.is_none())
            .map(|value| oxoffice_py_support::rgb_channels(value, "Document.set_style(color)"))
            .transpose()?;
        let length = |value, name: &str, unit| {
            crate::length_argument(value, &format!("Document.set_style({name})"), unit)
        };
        let font_size = length(font_size, "font_size", crate::LengthUnit::HalfPoints)?;
        let space_before = length(space_before, "space_before", crate::LengthUnit::Twips)?;
        let space_after = length(space_after, "space_after", crate::LengthUnit::Twips)?;
        let left_indent = length(left_indent, "left_indent", crate::LengthUnit::Twips)?;
        let right_indent = length(right_indent, "right_indent", crate::LengthUnit::Twips)?;
        let first_line_indent = length(
            first_line_indent,
            "first_line_indent",
            crate::LengthUnit::Twips,
        )?;
        let (style_type, style_id) = defined_style(&self.inner, style)?;
        let existing = self.inner.style(&style_id).expect("the style was found");
        let name = existing.name().unwrap_or(&style_id).to_owned();
        let mut builder = match style_type {
            oxoffice_docx::StyleType::Paragraph => {
                oxoffice_docx::StyleBuilder::paragraph(&style_id, &name)
            }
            oxoffice_docx::StyleType::Character => {
                oxoffice_docx::StyleBuilder::character(&style_id, &name)
            }
            oxoffice_docx::StyleType::Table => oxoffice_docx::StyleBuilder::table(&style_id, &name),
            _ => return Err(PyValueError::new_err("unsupported style type")),
        };
        if let Some(parent) = based_on {
            builder = builder.based_on(&style_id_of_type(&self.inner, parent, style_type)?);
        }
        if let Some(next) = next_style {
            if style_type != oxoffice_docx::StyleType::Paragraph {
                return Err(PyValueError::new_err(
                    "only a paragraph style has a next style",
                ));
            }
            builder = builder.next_style(&style_id_of_type(
                &self.inner,
                next,
                oxoffice_docx::StyleType::Paragraph,
            )?);
        }
        let formatting = StyleFormatting {
            method: "Document.set_style",
            font_name,
            font_size,
            bold,
            italic,
            color,
            space_before,
            space_after,
            left_indent,
            right_indent,
            first_line_indent,
            alignment,
            line_spacing: match line_spacing {
                StyleLineSpacingArg::Omitted => None,
                StyleLineSpacingArg::Given(value) => Some(value),
            },
            underline: underline
                .filter(|v| !v.is_none())
                .map(|v| v.clone().unbind()),
            keep_with_next,
            keep_together,
            page_break_before,
            borders: borders.filter(|v| !v.is_none()).map(|v| v.clone().unbind()),
            shading: shading.filter(|v| !v.is_none()).map(|v| v.clone().unbind()),
            tab_stops: tab_stops
                .filter(|v| !v.is_none())
                .map(|v| v.clone().unbind()),
        };
        if let Some(properties) =
            formatting.paragraph_properties(py, existing.paragraph_properties())?
        {
            if style_type == oxoffice_docx::StyleType::Character {
                return Err(PyValueError::new_err(
                    "a character style takes no paragraph formatting",
                ));
            }
            builder = builder.replace_paragraph_properties(properties);
        }
        if let Some(properties) = formatting.run_properties(py, existing.run_properties())? {
            builder = builder.run_properties(properties);
            if let Some(name) = &formatting.font_name {
                builder = builder.font(name);
            }
            if let Some((r, g, b)) = formatting.color {
                builder = builder.color(&format!("{r:02X}{g:02X}{b:02X}"));
            }
        }
        self.inner
            .set_style(builder)
            .map_err(|error| docx_to_pyerr(py, error))?;
        Ok(style_snapshot(
            self.inner
                .style(&style_id)
                .expect("the style was just updated"),
        ))
    }

    // Return false when no style has the ID or name. The native call removes
    // the linked style that links back too, releases a numbering level the
    // style points at and that names it back, and refuses a style that
    // content, another style or a numbering level still uses.
    /// Remove the style ``style`` (a name or an id) and return ``True``; ``False`` when no such style is defined.
    /// ``DocxError`` when another style is based on it or document content still uses it, so change those first.
    fn remove_style(&mut self, py: Python<'_>, style: &str) -> PyResult<bool> {
        let Ok((_, style_id)) = defined_style(&self.inner, style) else {
            return Ok(false);
        };
        self.inner
            .remove_style(&style_id)
            .map_err(|error| docx_to_pyerr(py, error))
    }

    /// Makes the paragraph, character or table style ``style`` (name or id) the default of its type, the one Word
    /// applies when none is named; the style that was the default loses that flag. An unknown style raises
    /// ``KeyError``.
    fn set_default_style(&mut self, py: Python<'_>, style: &str) -> PyResult<()> {
        let (style_type, style_id) = defined_style(&self.inner, style)?;
        self.inner
            .set_default_style(style_type, &style_id)
            .map_err(|error| docx_to_pyerr(py, error))
    }

    /// The paragraph spacing every paragraph inherits unless its style or itself sets one, as a
    /// ``DefaultParagraphFormat`` snapshot (``space_before``, ``space_after``, ``line_spacing``, each ``None`` when
    /// unset). A new document has 8 pt after and 1.08 lines.
    #[getter]
    fn default_paragraph_format(&self, py: Python<'_>) -> PyResult<PyDefaultParagraphFormat> {
        default_paragraph_format_snapshot(py, self.inner.default_paragraph_properties())
    }

    /// Set document default paragraph spacing.
    ///
    /// An omitted keyword keeps its stored value. None clears only that keyword. A Length or a bare integer EMU
    /// writes that spacing; a bare integer that would round to zero twips is refused. A Length line_spacing writes an
    /// exact rule, and a float or int line_spacing writes a line multiple with the auto rule, as set_style does, so
    /// the value default_paragraph_format reads writes back unchanged. A float for space_before or space_after, a
    /// bool, or any other type is refused and the document stays unchanged. The ``DefaultParagraphFormat`` read
    /// before is a snapshot: read it again after setting. No handle is retired.
    #[pyo3(signature = (**kwargs))]
    fn set_default_paragraph_format(
        &mut self,
        py: Python<'_>,
        kwargs: Option<&Bound<'_, PyDict>>,
    ) -> PyResult<()> {
        let Some(kwargs) = kwargs else {
            return Ok(());
        };
        for (key, _) in kwargs.iter() {
            let key = key.extract::<String>()?;
            if !matches!(
                key.as_str(),
                "space_before" | "space_after" | "line_spacing"
            ) {
                return Err(PyTypeError::new_err(format!(
                    "set_default_paragraph_format() got an unexpected keyword argument '{key}'"
                )));
            }
        }
        let mut next = self
            .inner
            .default_paragraph_properties()
            .cloned()
            .unwrap_or_default();
        for name in ["space_before", "space_after", "line_spacing"] {
            let Some(value) = kwargs.get_item(name)? else {
                continue;
            };
            match name {
                "space_before" => {
                    next.space_before = length_keyword(
                        &value,
                        "Document.set_default_paragraph_format(space_before)",
                    )?;
                }
                "space_after" => {
                    next.space_after = length_keyword(
                        &value,
                        "Document.set_default_paragraph_format(space_after)",
                    )?;
                }
                "line_spacing" => {
                    let line = line_spacing_keyword(py, &value)?;
                    // A missing rule already means auto, so the same multiple
                    // writes back without adding one.
                    let kept = line.is_some_and(|(twips, rule)| {
                        rule == "auto"
                            && next.line_rule.is_none()
                            && next.line_spacing == Some(twips)
                    });
                    next.line_spacing = line.map(|(twips, _)| twips);
                    if !kept {
                        next.line_rule = line.map(|(_, rule)| rule.to_owned());
                    }
                }
                _ => unreachable!("keyword was checked above"),
            }
        }
        let current = self.inner.default_paragraph_properties().cloned();
        if current.as_ref() == Some(&next)
            || (current.is_none() && next == oxoffice_docx::CT_PPr::default())
        {
            return Ok(());
        }
        self.inner
            .set_default_paragraph_properties(Some(next))
            .map_err(|error| docx_to_pyerr(py, error))
    }

    /// A method, not a property: returns the names of every part the package would write now, as a sorted tuple of
    /// ``str`` with a leading slash (``/[Content_Types].xml``, ``/_rels/.rels`` and the other ``.rels`` parts
    /// included).
    fn part_names<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.inner
                .part_names()
                .map_err(|error| docx_to_pyerr(py, error))?,
        )
    }

    /// The XML of the package part ``name`` as a save would write it now, edits included, as a ``str``; the leading
    /// slash of ``name`` is optional (``"word/styles.xml"``). Read only. ``DocxError`` for a missing part or a binary
    /// one.
    fn part_xml(&self, py: Python<'_>, name: &str) -> PyResult<String> {
        self.inner
            .part_xml(name)
            .map_err(|error| docx_to_pyerr(py, error))
    }

    /// Adds a list definition made of 1 to 9 ``ListLevel`` objects and returns its definition id (otherwise
    /// ``DocxError``). It is not a list yet: make an instance with ``add_numbering_instance`` and assign
    /// ``paragraph.numbering = (num_id, level)``. The ids it and ``add_numbering_instance`` return keep naming the
    /// same definition and instance after later edits and after a save.
    fn add_numbering_definition(
        &mut self,
        py: Python<'_>,
        levels: Vec<PyRef<'_, PyListLevel>>,
    ) -> PyResult<u32> {
        let levels = levels
            .iter()
            .map(|level| level.native())
            .collect::<Vec<_>>();
        self.inner
            .add_numbering_definition(&levels)
            .map_err(|error| docx_to_pyerr(py, error))
    }

    /// Makes a list instance of the definition ``definition_id`` and returns its ``num_id``, the first half of
    /// ``paragraph.numbering``. ``start`` writes a start override for ``level``; a nonzero ``level`` requires
    /// ``start`` (``ValueError``), and ``level`` must be 0 to 8. An unknown definition raises ``DocxError``.
    #[pyo3(signature = (definition_id, *, start = None, level = 0))]
    fn add_numbering_instance(
        &mut self,
        py: Python<'_>,
        definition_id: u32,
        start: Option<i64>,
        level: i64,
    ) -> PyResult<u32> {
        if !(0..=8).contains(&level) {
            return Err(PyValueError::new_err("level must be between 0 and 8"));
        }
        if start.is_none() && level != 0 {
            return Err(PyValueError::new_err("nonzero level requires start"));
        }
        let overrides = start
            .map(|start| {
                let start = u32::try_from(start)
                    .map_err(|_| PyValueError::new_err("start must be between 0 and 4294967295"))?;
                Ok::<_, PyErr>(
                    oxoffice_docx::NumberingLevelOverride::new(level as u32).start(start),
                )
            })
            .transpose()?
            .into_iter()
            .collect::<Vec<_>>();
        self.inner
            .add_numbering_instance(definition_id, &overrides)
            .map_err(|error| docx_to_pyerr(py, error))
    }

    /// The charts of the body as a tuple of ``Chart`` (``chart_type``, ``categories``, ``series``), a property that
    /// returns read-only snapshots, empty when there are none.
    #[getter]
    fn charts<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let values = self
            .inner
            .charts()
            .map_err(|e| docx_to_pyerr(py, e))?
            .into_iter()
            .map(|(chart_type, data)| Py::new(py, PyChart { chart_type, data }))
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, values)
    }

    /// Moves ``paragraph`` and the rest of its list (the later items at its level or deeper, up to the next item
    /// above it) to a new numbering instance that counts from ``start`` (default 1), and returns the new ``num_id``.
    /// A paragraph numbered through its style (``List Number``, a numbered heading) gets its own numbering and keeps
    /// its style. ``paragraph`` must be a direct body paragraph that shows a number: a paragraph with none raises
    /// ``DocxError``, a ``start`` that is not an ``int`` (or is a ``bool``) raises ``TypeError``, and under
    /// ``track_changes`` the call raises ``DocxError``.
    #[pyo3(signature = (paragraph, *, start=Python::attach(|py| PyInt::new(py, 1).into_any().unbind())), text_signature = "($self, paragraph, *, start=1)")]
    fn restart_numbering(
        slf: Py<Self>,
        py: Python<'_>,
        paragraph: PyRef<'_, PyParagraph>,
        start: Py<PyAny>,
    ) -> PyResult<u32> {
        slf.borrow(py)
            .inner
            .refuse_under_tracked_changes("Document.restart_numbering")
            .map_err(|error| docx_to_pyerr(py, error))?;
        let start = start.bind(py);
        if !start.is_instance_of::<PyInt>() || start.is_instance_of::<PyBool>() {
            return Err(PyTypeError::new_err("start must be a non-bool integer"));
        }
        let start = start.extract::<u32>()?;
        if !paragraph.belongs_to(py, &slf) {
            return Err(PyValueError::new_err(
                "paragraph belongs to a different document",
            ));
        }
        let ParagraphLocation::Body(index) = paragraph.validate(py)? else {
            return Err(PyValueError::new_err(
                "numbering restart requires a direct body paragraph",
            ));
        };
        // The restart edits the numbering part and the `w:numPr` of body
        // paragraphs in place, so every handle stays bound.
        slf.borrow_mut(py)
            .inner
            .restart_numbering(index, start)
            .map_err(|e| docx_to_pyerr(py, e))
    }

    /// Remove the footnote with id ``id`` (``FootnoteEndnote.id``, still valid after later edits) and its reference
    /// mark in the text. ``DocxError`` when no footnote has that id or under a tracked changes session, ``TypeError`` when
    /// ``id`` is not an int.
    fn remove_footnote(&mut self, py: Python<'_>, id: &Bound<'_, PyAny>) -> PyResult<()> {
        self.remove_note_by_id(py, id, false)
    }

    /// Remove the endnote with id ``id`` (``FootnoteEndnote.id``, still valid after later edits) and its reference
    /// mark in the text. ``DocxError`` when no endnote has that id or under a tracked changes session, ``TypeError`` when
    /// ``id`` is not an int.
    fn remove_endnote(&mut self, py: Python<'_>, id: &Bound<'_, PyAny>) -> PyResult<()> {
        self.remove_note_by_id(py, id, true)
    }

    /// Effective legend properties of the live direct-body chart paragraph.
    ///
    /// Returns ``{"visible", "position", "overlay"}``. A new chart has no legend, so ``visible`` is False.
    /// ``position`` is one of ``r``, ``l``, ``t``, ``b``, ``tr``.
    fn chart_legend(
        slf: Py<Self>,
        py: Python<'_>,
        paragraph: PyRef<'_, PyParagraph>,
    ) -> PyResult<Py<PyDict>> {
        if !paragraph.belongs_to(py, &slf) {
            return Err(PyValueError::new_err(
                "paragraph belongs to a different document",
            ));
        }
        let ParagraphLocation::Body(index) = paragraph.validate(py)? else {
            return Err(PyValueError::new_err(
                "chart legend requires a direct body paragraph",
            ));
        };
        let settings = slf
            .borrow(py)
            .inner
            .chart_legend(index)
            .map_err(|e| docx_to_pyerr(py, e))?;
        let result = PyDict::new(py);
        result.set_item("visible", settings.visible)?;
        result.set_item("position", settings.position.as_str())?;
        result.set_item("overlay", settings.overlay)?;
        Ok(result.unbind())
    }

    /// None leaves a property unchanged. Hidden legends discard their settings.
    ///
    /// ``visible=True`` adds the legend to a chart that has none. ``position`` takes ``r``, ``l``, ``t``, ``b`` or
    /// ``tr``; any other value raises ``ValueError``.
    #[pyo3(signature=(paragraph, *, visible=None, position=None, overlay=None))]
    fn set_chart_legend(
        slf: Py<Self>,
        py: Python<'_>,
        paragraph: PyRef<'_, PyParagraph>,
        visible: Option<&Bound<'_, PyAny>>,
        position: Option<&str>,
        overlay: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        slf.borrow(py)
            .inner
            .refuse_under_tracked_changes("Document.set_chart_legend")
            .map_err(|error| docx_to_pyerr(py, error))?;
        let checked_bool = |value: Option<&Bound<'_, PyAny>>| -> PyResult<Option<bool>> {
            value
                .map(|v| {
                    if !v.is_instance_of::<PyBool>() {
                        return Err(PyTypeError::new_err(
                            "legend visibility and overlay require bool",
                        ));
                    }
                    v.extract()
                })
                .transpose()
        };
        let visible = checked_bool(visible)?;
        let overlay = checked_bool(overlay)?;
        let position = position
            .map(oxoffice_docx::LegendPosition::parse)
            .transpose()
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        if !paragraph.belongs_to(py, &slf) {
            return Err(PyValueError::new_err(
                "paragraph belongs to a different document",
            ));
        }
        let ParagraphLocation::Body(index) = paragraph.validate(py)? else {
            return Err(PyValueError::new_err(
                "chart legend requires a direct body paragraph",
            ));
        };
        let mut document = slf.borrow_mut(py);
        // A chart no other element names is edited in its part alone: no
        // element of the body changes, so every handle stays.
        if document
            .inner
            .set_unshared_chart_legend(index, visible, position, overlay)
            .map_err(|e| docx_to_pyerr(py, e))?
            .is_some()
        {
            return Ok(());
        }
        let location = document
            .paragraph_route(&ParagraphLocation::Body(index), None)
            .map_err(|e| docx_to_pyerr(py, e))?;
        let mut candidate = document.inner.clone_for_staging();
        candidate
            .set_chart_legend(index, visible, position, overlay)
            .map_err(|e| docx_to_pyerr(py, e))?;
        document.publish_owner_candidate(
            py,
            candidate,
            "Document.set_chart_legend",
            WordPublication::ElementXml(WordOwnerLocation::Paragraph(location)),
        )
    }

    /// The kind and cached data of the live direct-body chart paragraph.
    fn chart_data(
        slf: Py<Self>,
        py: Python<'_>,
        paragraph: PyRef<'_, PyParagraph>,
    ) -> PyResult<Py<PyChart>> {
        if !paragraph.belongs_to(py, &slf) {
            return Err(PyValueError::new_err(
                "paragraph belongs to a different document",
            ));
        }
        let ParagraphLocation::Body(index) = paragraph.validate(py)? else {
            return Err(PyValueError::new_err(
                "chart data requires a direct body paragraph",
            ));
        };
        let (kind, data) = slf
            .borrow(py)
            .inner
            .chart_data(index)
            .map_err(|e| docx_to_pyerr(py, e))?;
        let chart_type = Some(kind.xl_value());
        Py::new(py, PyChart { chart_type, data })
    }

    /// Replaces the data of the chart in a direct body paragraph, in the chart and in its embedded workbook; the
    /// series formatting is kept and a chart another drawing shares is copied first.
    ///
    /// The chart kind is kept. A chart linked to an outside workbook raises ``DocxError``, and so does a document
    /// with track changes on.
    fn replace_chart_data(
        slf: Py<Self>,
        py: Python<'_>,
        paragraph: PyRef<'_, PyParagraph>,
        chart_data: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        slf.borrow(py)
            .inner
            .refuse_under_tracked_changes("Document.replace_chart_data")
            .map_err(|error| docx_to_pyerr(py, error))?;
        if !paragraph.belongs_to(py, &slf) {
            return Err(PyValueError::new_err(
                "paragraph belongs to a different document",
            ));
        }
        let ParagraphLocation::Body(index) = paragraph.validate(py)? else {
            return Err(PyValueError::new_err(
                "chart data requires a direct body paragraph",
            ));
        };
        let kind = slf
            .borrow_mut(py)
            .inner
            .chart_kind(index)
            .map_err(|e| docx_to_pyerr(py, e))?;
        let chart_type = kind.xl_value();
        let chart_type = chart_type.into_pyobject(py)?;
        let (_, data) = checked_chart_inputs(chart_type.as_any(), chart_data)?;
        let mut document = slf.borrow_mut(py);
        // A chart and workbook nobody else names change in place: only
        // their parts change, so every handle stays.
        if document
            .inner
            .replace_unshared_chart_data(index, &data)
            .map_err(|e| docx_to_pyerr(py, e))?
            .is_some()
        {
            return Ok(());
        }
        let location = document
            .paragraph_route(&ParagraphLocation::Body(index), None)
            .map_err(|e| docx_to_pyerr(py, e))?;
        let mut candidate = document.inner.clone_for_staging();
        candidate
            .replace_chart_data(index, &data)
            .map_err(|e| docx_to_pyerr(py, e))?;
        document.publish_owner_candidate(
            py,
            candidate,
            "Document.replace_chart_data",
            WordPublication::ElementXml(WordOwnerLocation::Paragraph(location)),
        )
    }

    /// Adds an editable chart with its embedded workbook and returns the ``Paragraph`` that holds it (its ``text`` is
    /// ``""``). ``chart_type`` is an ``XL_CHART_TYPE`` member, ``chart_data`` a ``CategoryChartData`` or
    /// ``XyChartData`` (the members are python-pptx's: ``LINE`` draws no markers, ``LINE_MARKERS`` does, ``XY_SCATTER``
    /// draws markers only, ``XY_SCATTER_LINES`` joins them), ``width`` and ``height`` are in EMU; the chart goes at the end of the body, or after the body
    /// ``Paragraph`` ``after``. Raises ``ValueError`` for an unsupported chart type, and ``DocxError`` under
    /// ``track_changes``, where it is not recorded yet.
    #[pyo3(signature = (chart_type, chart_data, width, height, *, after=None))]
    fn add_chart(
        slf: Py<Self>,
        py: Python<'_>,
        chart_type: &Bound<'_, PyAny>,
        chart_data: &Bound<'_, PyAny>,
        width: &Bound<'_, PyAny>,
        height: &Bound<'_, PyAny>,
        after: Option<PyRef<'_, PyParagraph>>,
    ) -> PyResult<Py<PyParagraph>> {
        let (kind, data) = checked_chart_inputs(chart_type, chart_data)?;
        let width = oxoffice_docx::Length::emu(crate::required_length(
            width,
            "Document.add_chart(width)",
            crate::LengthUnit::Emu,
        )?);
        let height = oxoffice_docx::Length::emu(crate::required_length(
            height,
            "Document.add_chart(height)",
            crate::LengthUnit::Emu,
        )?);
        let after = after
            .map(|paragraph| {
                if !paragraph.belongs_to(py, &slf) {
                    return Err(PyValueError::new_err(
                        "paragraph belongs to a different document",
                    ));
                }
                let ParagraphLocation::Body(index) = paragraph.validate(py)? else {
                    return Err(PyValueError::new_err(
                        "chart insertion requires a direct body paragraph",
                    ));
                };
                Ok(index)
            })
            .transpose()?;
        let inserted = {
            let mut document = slf.borrow_mut(py);
            let index = after.map_or(document.inner.paragraph_count(), |index| index + 1);
            if document
                .publish_blocks_edited_in_place(
                    py,
                    "Document.add_chart",
                    super::paragraph_in_place::BlockRetention::Spliced,
                    |doc| doc.insert_chart_in_body(after, kind, width, height, &data),
                )?
                .is_some()
            {
                let path =
                    document.capture_snapshot(smallvec![PathSeg::Body(0), PathSeg::Para(index)])?;
                Some(path)
            } else {
                None
            }
        };
        if let Some(path) = inserted {
            return Py::new(
                py,
                PyParagraph::new(slf.clone_ref(py), path).bind_current(py, None)?,
            );
        }
        let mut document = slf.borrow_mut(py);
        let index = after.map_or(document.inner.paragraph_count(), |index| index + 1);
        let mut candidate = document.inner.clone_for_staging();
        match after {
            Some(after) => candidate.add_chart_after(after, kind, width, height, &data),
            None => candidate.add_chart(kind, width, height, &data),
        }
        .map(drop)
        .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = document.prepare_word_revision(
            py,
            &candidate,
            "Document.add_chart",
            if after.is_none() {
                WordPublication::AppendBody
            } else {
                WordPublication::Conservative
            },
        )?;
        let path = document
            .revisions
            .capture_prepared(
                &prepared.revision,
                smallvec![PathSeg::Body(0), PathSeg::Para(index)],
            )
            .map_err(revision_to_pyerr)?;
        let result = Py::new(
            py,
            PyParagraph::new(slf.clone_ref(py), path)
                .bind_prepared(py, &document, &prepared, &candidate, None)?,
        )?;
        document.commit_word_revision(prepared)?;
        document.install_inner(candidate);
        Ok(result)
    }

    /// Appends a bullet list item with ``text`` at the end of the body at list level ``level`` (0 to 8, else
    /// ``ValueError``) and returns the new ``Paragraph``. All bullet items share one list, and the paragraph keeps no
    /// style. Under ``track_changes`` the item is written as an insertion.
    #[pyo3(signature = (text, level = 0))]
    fn add_bullet_list_item(
        slf: Py<Self>,
        py: Python<'_>,
        text: &str,
        level: i64,
    ) -> PyResult<Py<PyParagraph>> {
        if !(0..=8).contains(&level) {
            return Err(PyValueError::new_err("level must be between 0 and 8"));
        }
        Self::append_list_item(
            slf,
            py,
            oxoffice_docx::ListItemKind::Bullet,
            text,
            level as u32,
            "Document.add_bullet_list_item",
        )
    }

    /// Appends a numbered list item with ``text`` at the end of the body at list level ``level`` (0 to 8, else
    /// ``ValueError``) and returns the new ``Paragraph``. Successive items continue the same list; ``restart=True``
    /// gives the item a numbering instance of its own, so it counts from 1 again, and every earlier handle is
    /// retired; the items added after it continue that restarted list. Under ``track_changes`` the item is written
    /// as an insertion.
    #[pyo3(signature = (text, level = 0, *, restart = false))]
    fn add_numbered_list_item(
        slf: Py<Self>,
        py: Python<'_>,
        text: &str,
        level: i64,
        restart: bool,
    ) -> PyResult<Py<PyParagraph>> {
        if !(0..=8).contains(&level) {
            return Err(PyValueError::new_err("level must be between 0 and 8"));
        }
        if !restart {
            return Self::append_list_item(
                slf,
                py,
                oxoffice_docx::ListItemKind::Numbered,
                text,
                level as u32,
                "Document.add_numbered_list_item",
            );
        }
        // A restart gives the item an instance of its own through the
        // facade's staged restart.
        let mut document = slf.borrow_mut(py);
        let index = document.inner.paragraph_count();
        let slot = document.inner.content_count();
        let mut candidate = document.inner.clone_for_staging();
        candidate
            .try_add_numbered_list_item_with_restart(text, level as u32, restart)
            .map(|_| ())
            .map_err(|error| docx_to_pyerr(py, error))?;
        candidate
            .mark_inserted_body_blocks(slot, 1)
            .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = document.prepare_word_revision(
            py,
            &candidate,
            "Document.add_numbered_list_item",
            crate::document::WordPublication::Conservative,
        )?;
        let path = document
            .revisions
            .capture_prepared(
                &prepared.revision,
                smallvec![PathSeg::Body(0), PathSeg::Para(index)],
            )
            .map_err(oxoffice_py_support::revision_to_pyerr)?;
        let result = Py::new(
            py,
            PyParagraph::new(slf.clone_ref(py), path)
                .bind_prepared(py, &document, &prepared, &candidate, None)?,
        )?;
        document.commit_word_revision(prepared)?;
        document.install_inner(candidate);
        Ok(result)
    }

    /// Attach a list to a paragraph style: paragraphs of ``style`` (a name or id) then number as level ``level``
    /// (zero-based) of the numbering instance ``num_id`` (from ``add_numbering_instance``). ``KeyError`` for an
    /// unknown style, ``ValueError`` for a character or table style, ``DocxError`` when ``num_id`` does not exist or
    /// has no such level.
    fn link_style_to_numbering(
        &mut self,
        py: Python<'_>,
        style: &str,
        num_id: u32,
        level: u32,
    ) -> PyResult<()> {
        let style_id = style_id_of_type(&self.inner, style, oxoffice_docx::StyleType::Paragraph)?;
        self.inner
            .link_style_to_numbering(&style_id, num_id, level)
            .map_err(|error| docx_to_pyerr(py, error))
    }

    /// Every story of the document as a tuple of ``Story`` (``kind``, ``part_name``, ``owner_index``): the body, each
    /// table cell, text box, header, footer, footnote, endnote and comment. A ``Story`` goes with ``ContentLocation``
    /// to address blocks.
    #[getter]
    fn stories<'py>(&mut self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        self.ensure_word_authority(py)?;
        let stories = self
            .inner
            .stories()
            .map_err(|error| docx_to_pyerr(py, error))?;
        PyTuple::new(
            py,
            stories
                .iter()
                .map(|story| self.owned_story_snapshot(story))
                .collect::<PyResult<Vec<_>>>()?,
        )
    }

    /// The direct items of every story as a tuple of ``StoryItem`` snapshots (``kind`` such as ``"paragraph"``,
    /// ``"table"``, ``"content_control"`` or ``"preserved_node"``, ``story``, ``index_path``, ``direct_body_index``
    /// (``None`` outside the body), ``text`` (``None`` for items with no text), ``xml``). They are what
    /// ``set_story_text`` takes and go stale after an edit.
    #[getter]
    fn story_items<'py>(slf: &Bound<'py, Self>) -> PyResult<Bound<'py, PyTuple>> {
        let py = slf.py();
        let owner = std::sync::Arc::new(slf.clone().unbind());
        let mut this = slf.borrow_mut();
        this.ensure_word_authority(py)?;
        let items = this
            .inner
            .standalone_story_item_snapshots()
            .map_err(|error| docx_to_pyerr(py, error))?;
        let snapshots = items
            .into_iter()
            .map(|item| {
                Ok(PyStoryItem {
                    story: this.owned_story_snapshot(item.location().story())?,
                    kind: story_item_kind_name(item.location().item_kind()).to_owned(),
                    index_path: item.location().index_path().to_vec(),
                    direct_body_index: item.direct_body_index(),
                    text: item.text().map(str::to_owned),
                    xml: item.xml().to_vec(),
                    revision: this.revisions.current(),
                    binding: Some(this.capture_snapshot(smallvec![])?),
                    document: Some(owner.clone()),
                })
            })
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, snapshots)
    }

    /// Every paragraph of every story, including header, footer, note and table-cell paragraphs, as a tuple of
    /// ``StoryParagraph`` (``kind``, ``story``, ``part_name``, ``index_path``, ``style`` (the style id or ``None``),
    /// ``style_name``, ``text`` in the accepted view).
    #[getter]
    fn story_paragraphs<'py>(&mut self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        self.ensure_word_authority(py)?;
        let paragraphs = py
            .detach(|| self.inner.story_paragraphs())
            .map_err(|error| docx_to_pyerr(py, error))?;
        let snapshots = paragraphs
            .into_iter()
            .map(|paragraph| {
                Ok(PyStoryParagraph {
                    kind: story_kind_name(paragraph.kind).to_owned(),
                    story: self.owned_story_snapshot(paragraph.location.story())?,
                    index_path: paragraph.location.index_path().to_vec(),
                    style_name: crate::paragraph::style_name_of(
                        &self.inner,
                        paragraph.style.as_deref(),
                    ),
                    style: paragraph.style,
                    text: paragraph.text,
                })
            })
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, snapshots)
    }

    /// Counts the occurrences of ``text`` without overlaps, matching case, and not across a paragraph end, and
    /// returns a dict keyed by story kind (``{"body": 3}``); a story kind with no match is absent. The text is
    /// searched in the text a reader sees, where a body paragraph whose mark is deleted joins the next one, as
    /// replacing reads it, and an empty ``text`` raises ``ValueError``.
    ///
    /// The comments' own text is counted under ``"comment"``, but ``try_replace_text`` does not change it.
    fn count_text<'py>(&self, py: Python<'py>, text: &str) -> PyResult<Bound<'py, PyDict>> {
        if text.is_empty() {
            return Err(PyValueError::new_err("count_text needs a text to count"));
        }
        let counts = py
            .detach(|| self.inner.count_text(text))
            .map_err(|error| docx_to_pyerr(py, error))?;
        let by_kind = PyDict::new(py);
        for (kind, count) in counts {
            by_kind.set_item(story_kind_name(kind), count)?;
        }
        Ok(by_kind)
    }

    /// Returns a tuple of ``HeaderFooterVariant``, six per section in order (header then footer, each ``"default"``,
    /// ``"first"``, ``"even"``), a property. Each has ``section_index``, ``kind``, ``variant``, ``story`` (``None``
    /// when the section has no such story), ``inherited`` and ``source_section``, the section a story is inherited
    /// from.
    #[getter]
    fn header_footer_variants<'py>(&mut self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        self.ensure_word_authority(py)?;
        let mut snapshots = Vec::new();
        for section_index in 0..self.inner.section_count() {
            for (kind, kind_name) in [
                (oxoffice_docx::HeaderFooterKind::Header, "header"),
                (oxoffice_docx::HeaderFooterKind::Footer, "footer"),
            ] {
                for variant in [
                    oxoffice_docx::HdrFtrType::Default,
                    oxoffice_docx::HdrFtrType::First,
                    oxoffice_docx::HdrFtrType::Even,
                ] {
                    let resolved = self
                        .inner
                        .section_story(section_index, kind, variant)
                        .map_err(|error| docx_to_pyerr(py, error))?;
                    snapshots.push(PyHeaderFooterVariant {
                        section_index,
                        kind: kind_name.to_owned(),
                        variant: variant.to_str().to_owned(),
                        story: resolved
                            .as_ref()
                            .map(|value| self.owned_story_snapshot(value.story()))
                            .transpose()?,
                        source_section: resolved
                            .as_ref()
                            .map(oxoffice_docx::SectionStory::source_section),
                        inherited: resolved.is_some_and(|value| value.is_inherited()),
                    });
                }
            }
        }
        PyTuple::new(py, snapshots)
    }

    // The section story operations edit the live document and publish the
    // story parts they add or retire and the sections that show another
    // story (`edit_story_parts`); a call that changes nothing publishes
    // nothing.
    /// Returns the ``Story`` for the header or footer of section ``section_index`` (0-based; ``IndexError`` out of
    /// range), creating it when the section has none. ``kind`` is ``"header"`` or ``"footer"``, ``variant`` is
    /// ``"default"``, ``"first"`` or ``"even"`` (``ValueError`` otherwise). An existing story is returned with its
    /// content intact, and the call raises ``DocxError`` under ``track_changes``.
    fn create_section_story(
        &mut self,
        py: Python<'_>,
        section_index: usize,
        kind: &str,
        variant: &str,
    ) -> PyResult<Py<PyStory>> {
        let (kind, variant) = self.section_story_target(section_index, kind, variant)?;
        self.ensure_word_authority(py)?;
        let (story, _) =
            self.edit_story_parts(py, "Document.create_section_story", |document| {
                document.create_section_story(section_index, kind, variant)
            })?;
        let mut snapshot = story_snapshot(&story);
        snapshot.binding = Some(self.capture_snapshot(smallvec![])?);
        Py::new(py, snapshot)
    }

    /// Make the header or footer of section ``section_index`` (zero-based) share an existing story: ``kind`` is
    /// ``"header"`` or ``"footer"``, ``variant`` is ``"default"``, ``"first"`` or ``"even"``, and ``story`` must be a
    /// story of that kind (for example one from ``create_section_story`` or ``doc.stories``). Returns the linked
    /// ``Story``. Both story handles passed in and every earlier ``Story`` are retired, so fetch ``doc.stories``
    /// again. ``IndexError`` for a section out of range, ``ValueError`` for an unknown ``kind`` or ``variant``,
    /// ``DocxError`` for a story of the wrong kind or under a tracked changes session.
    fn link_section_story(
        &mut self,
        py: Python<'_>,
        section_index: usize,
        kind: &str,
        variant: &str,
        story: PyRef<'_, PyStory>,
    ) -> PyResult<Py<PyStory>> {
        let (kind, variant) = self.section_story_target(section_index, kind, variant)?;
        let story = self.native_story(py, &story)?;
        self.ensure_word_authority(py)?;
        let (linked, _) = self.edit_story_parts(py, "Document.link_section_story", |document| {
            document.link_section_story(section_index, kind, variant, &story)
        })?;
        let mut snapshot = story_snapshot(&linked);
        snapshot.binding = Some(self.capture_snapshot(smallvec![])?);
        Py::new(py, snapshot)
    }

    /// Gives section ``section_index`` its own copy of the header or footer it shows (``kind`` ``"header"`` or
    /// ``"footer"``, ``variant`` ``"default"``, ``"first"`` or ``"even"``), so editing it no longer changes the
    /// sections that share it, and returns the new ``Story``. It raises ``DocxError`` when the section shows no such
    /// story, ``ValueError`` for a bad ``kind`` or ``variant`` and ``IndexError`` for a section out of range; under
    /// ``track_changes`` it raises ``DocxError``.
    fn unlink_section_story(
        &mut self,
        py: Python<'_>,
        section_index: usize,
        kind: &str,
        variant: &str,
    ) -> PyResult<Py<PyStory>> {
        let (kind, variant) = self.section_story_target(section_index, kind, variant)?;
        self.ensure_word_authority(py)?;
        let (story, _) =
            self.edit_story_parts(py, "Document.unlink_section_story", |document| {
                document.unlink_section_story(section_index, kind, variant)
            })?;
        let mut snapshot = story_snapshot(&story);
        snapshot.binding = Some(self.capture_snapshot(smallvec![])?);
        Py::new(py, snapshot)
    }

    /// Every hyperlink of every story as a tuple of ``Hyperlink`` (``text``, ``url``, ``anchor``, ``story``,
    /// ``relationship_id``, ``index_path``), a property; ``url`` is ``None`` for a link to a bookmark, whose name is
    /// in ``anchor``. After a link is removed or added, older entries of that story raise ``DocxError``, so fetch it
    /// again.
    #[getter]
    fn hyperlinks<'py>(&mut self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        self.ensure_word_authority(py)?;
        let links = self
            .inner
            .story_link_snapshots()
            .map_err(|error| docx_to_pyerr(py, error))?;
        let mut story_links = HashMap::<_, Vec<_>>::new();
        for (location, link) in &links {
            story_links
                .entry(location.story().clone())
                .or_default()
                .push((location.index_path(), link.text.as_str()));
        }
        let mut layouts = story_links
            .into_iter()
            .map(|(story, links)| (story, (0usize, story_link_layout(links))))
            .collect::<HashMap<_, _>>();
        let snapshots = links
            .into_iter()
            .map(|(location, link)| {
                let (next, layout) = layouts
                    .get_mut(location.story())
                    .expect("every snapshot story has a layout");
                let position = Some((*next, *layout));
                let owner = self
                    .owners
                    .iter()
                    .find(|owner| {
                        matches!(&*owner.location(), WordOwnerLocation::Hyperlink(current, _)
                        if same_content_owner(current, &location))
                            && owner.projection_ordinal() == Some(*next)
                    })
                    .ok_or_else(|| {
                        PyValueError::new_err("hyperlink has no checked physical source owner")
                    })?;
                let binding = self
                    .revisions
                    .capture_scopes(smallvec![], std::slice::from_ref(&owner.owner))
                    .map_err(revision_to_pyerr)?;
                let owner = Some((binding, owner.owner.clone()));
                *next += 1;
                Ok(PyHyperlink {
                    story: self.owned_story_snapshot(location.story())?,
                    index_path: location.index_path().to_vec(),
                    text: link.text,
                    url: link.url,
                    anchor: link.anchor,
                    relationship_id: link.rel_id,
                    position,
                    owner,
                })
            })
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, snapshots)
    }

    /// Retargets the external link ``hyperlink`` (from ``hyperlinks``) to ``url``, leaving its text and the other
    /// links alone, also those that showed the same address. Under ``track_changes`` it raises ``DocxError``; the
    /// ``Hyperlink`` snapshot you passed keeps the old ``url``, so read ``hyperlinks`` again.
    fn set_hyperlink_url(
        &mut self,
        py: Python<'_>,
        hyperlink: PyRef<'_, PyHyperlink>,
        url: &str,
    ) -> PyResult<()> {
        self.inner
            .refuse_under_tracked_changes("Document.set_hyperlink_url")
            .map_err(|error| docx_to_pyerr(py, error))?;
        // A link of the main part's body whose relationship no other
        // element names is retargeted in place, found in its body block: no
        // story is listed, which writes the whole main part.
        if let Some((location, local, index)) = self.hyperlink_owner(py, &hyperlink)?
            && let Some(block) = self.story_item_block(py, &location)?
            && self
                .inner
                .set_hyperlink_url_in_block(&location, block, local, index, url)
                .map_err(|error| docx_to_pyerr(py, error))?
                .is_some()
        {
            return Ok(());
        }
        let (story, link_index) = self.native_hyperlink(py, &hyperlink)?;
        // No content moves, so live handles stay valid.
        py.detach(|| self.inner.set_hyperlink_url(&story, link_index, url))
            .map_err(|error| docx_to_pyerr(py, error))
    }

    /// Remove the link of ``hyperlink`` (an entry of ``doc.hyperlinks``) and keep its text. The other ``Hyperlink``
    /// entries of that story go stale (``DocxError``): fetch ``doc.hyperlinks`` again. ``TypeError`` when the
    /// argument is not a ``Hyperlink``.
    fn remove_hyperlink(
        &mut self,
        py: Python<'_>,
        hyperlink: PyRef<'_, PyHyperlink>,
    ) -> PyResult<()> {
        if let Some((location, local, index)) = self.hyperlink_owner(py, &hyperlink)?
            && let Some(block) = self.story_item_block(py, &location)?
            && self
                .publish_blocks_edited_in_place(
                    py,
                    "Document.remove_hyperlink",
                    super::paragraph_in_place::BlockRetention::EditedParagraphKeepsItsOwner,
                    |document| document.remove_hyperlink_in_block(&location, block, local, index),
                )?
                .is_some()
        {
            return Ok(());
        }
        let (story, link_index) = self.native_hyperlink(py, &hyperlink)?;
        let mut candidate = self.inner.clone_for_staging();
        py.detach(|| candidate.remove_hyperlink(&story, link_index))
            .map_err(|error| docx_to_pyerr(py, error))?;
        self.ensure_word_authority(py)?;
        let selected = self
            .owners
            .iter()
            .find_map(|owner| match &*owner.location() {
                WordOwnerLocation::Hyperlink(location, _)
                    if same_story_owner(location.story(), &story)
                        && owner.projection_ordinal() == Some(link_index) =>
                {
                    Some(owner.location().into_owned())
                }
                _ => None,
            })
            .ok_or_else(|| {
                PyValueError::new_err("hyperlink has no checked physical source owner")
            })?;
        self.publish_owner_candidate(
            py,
            candidate,
            "Document.remove_hyperlink",
            WordPublication::HyperlinkRemove(selected),
        )
    }

    /// Replaces the content of the default header with the plain text ``text`` (fields included), adding the header
    /// part when there is none. It applies to the header the last section shows: when that header is inherited from
    /// an earlier section the shared header changes. A comment anchored in the replaced header goes with it. Adding
    /// the part retires the ``SectionHandle`` and header or footer handles taken before; replacing the text of an
    /// existing part retires none. Under ``track_changes`` it raises ``DocxError``.
    fn set_header(&mut self, py: Python<'_>, text: &str) -> PyResult<()> {
        // In place: the header or footer part it writes or adds is spliced.
        self.edit_story_parts(py, "Document.set_header", |document| {
            document.try_set_header(text)
        })?;
        Ok(())
    }

    /// Replaces the content of the default footer with the plain text ``text`` (fields included), adding the footer
    /// part when there is none. It applies to the footer the last section shows: when that footer is inherited from
    /// an earlier section the shared footer changes. A comment anchored in the replaced footer goes with it. Adding
    /// the part retires the ``SectionHandle`` and header or footer handles taken before; replacing the text of an
    /// existing part retires none. Under ``track_changes`` it raises ``DocxError``.
    fn set_footer(&mut self, py: Python<'_>, text: &str) -> PyResult<()> {
        // In place: the header or footer part it writes or adds is spliced.
        self.edit_story_parts(py, "Document.set_footer", |document| {
            document.try_set_footer(text)
        })?;
        Ok(())
    }

    /// Replaces the text of the paragraph ``item`` (a ``StoryItem`` from ``story_items``, in any story: body, header,
    /// footer, note, cell) with ``text``, keeping the formatting of its first run; a ``\t`` or ``\n`` in ``text`` is
    /// written as a tab or a line break. Under ``track_changes`` it writes a deletion and an insertion; the
    /// ``StoryItem`` handles taken before the edit go stale, so read ``story_items`` again.
    fn set_story_text(
        &mut self,
        py: Python<'_>,
        item: PyRef<'_, PyStoryItem>,
        text: &str,
    ) -> PyResult<()> {
        if let Some(location) = self.in_place_location(py, &item)?
            && let Some(block) = self.story_item_block(py, &location)?
            && self
                .publish_blocks_edited_in_place(
                    py,
                    "Document.set_story_text",
                    super::paragraph_in_place::BlockRetention::EditedParagraphKeepsItsOwner,
                    |document| document.set_story_text_in_block(&location, block, text),
                )?
                .is_some()
        {
            return Ok(());
        }
        let location = self.native_location(py, &item)?;
        let mut candidate = self.inner.clone_for_staging();
        py.detach(|| candidate.set_story_text(&location, text))
            .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = self.prepare_word_revision(
            py,
            &candidate,
            "Document.set_story_text",
            crate::document::WordPublication::Conservative,
        )?;
        self.commit_word_revision(prepared)?;
        self.install_inner(candidate);
        Ok(())
    }

    /// Appends a new paragraph holding a hyperlink with the display ``text`` and the target ``url`` at the end of
    /// ``story`` (a ``Story`` from ``Document.stories`` or ``create_section_story``). The url is not checked or
    /// rewritten. It retires the story handle, so fetch ``Document.stories`` again, and raises ``DocxError`` under
    /// ``track_changes``, where it is not recorded yet.
    fn add_hyperlink_to_story(
        &mut self,
        py: Python<'_>,
        story: PyRef<'_, PyStory>,
        text: &str,
        url: &str,
    ) -> PyResult<()> {
        self.validate_owned_story(py, &story)?;
        if story.kind == "body"
            && story.owner_index == 0
            && story.part_name == self.inner.body_item_context().part_name()
            && self
                .publish_blocks_edited_in_place(
                    py,
                    "Document.add_hyperlink_to_story",
                    super::paragraph_in_place::BlockRetention::Spliced,
                    |document| document.append_hyperlink_to_body_in_place(text, url),
                )?
                .is_some()
        {
            return Ok(());
        }
        let mut candidate = self.inner.clone_for_staging();
        let story = self.native_story(py, &story)?;
        py.detach(|| candidate.add_hyperlink_to_story(&story, text, url))
            .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = self.prepare_word_revision(
            py,
            &candidate,
            "Document.add_hyperlink_to_story",
            crate::document::WordPublication::Conservative,
        )?;
        self.commit_word_revision(prepared)?;
        self.install_inner(candidate);
        Ok(())
    }

    /// Adds an inline picture in a new paragraph at the end of the body, or after ``after`` (a body ``StoryItem`` or
    /// ``Picture``), and returns the ``Picture``. ``data`` is bytes, a path or a binary file; ``width`` and
    /// ``height`` are in EMU and must be given together, or both left out for the image's own size (``DocxError``
    /// otherwise, as for an unsupported image). ``options`` is a ``PictureOptions``. Raises ``DocxError`` under
    /// ``track_changes``, where it is not recorded yet.
    #[allow(clippy::too_many_arguments)] // Preserve explicit checked public picture operands.
    #[pyo3(signature = (data, filename=None, width=None, height=None, *, after=None, options=None))]
    fn add_picture(
        &mut self,
        py: Python<'_>,
        data: &Bound<'_, PyAny>,
        filename: Option<&str>,
        width: Option<&Bound<'_, PyAny>>,
        height: Option<&Bound<'_, PyAny>>,
        after: Option<&Bound<'_, PyAny>>,
        options: Option<PyRef<'_, PyPictureOptions>>,
    ) -> PyResult<Py<PyPicture>> {
        let (data, filename) = picture_input(data, filename)?;
        let width =
            crate::length_argument(width, "Document.add_picture(width)", crate::LengthUnit::Emu)?
                .map(oxoffice_docx::Length::emu);
        let height = crate::length_argument(
            height,
            "Document.add_picture(height)",
            crate::LengthUnit::Emu,
        )?
        .map(oxoffice_docx::Length::emu);
        if width.is_some() != height.is_some() {
            return Err(crate::docx_to_pyerr(
                py,
                oxoffice_docx::Error::Other(
                    "use add_picture(..., width=..., height=...) with both dimensions; omit both for the native image size".to_owned(),
                ),
            ));
        }
        let options_inner = options.as_ref().map(|options| options.inner.clone());
        // Direct body insertion (at end or after a direct body StoryItem or
        // Picture): edits one body slot in place without reading all stories.
        let in_place_after = match after {
            None => Some(None),
            Some(value) => {
                if let Ok(item) = value.extract::<PyRef<'_, PyStoryItem>>() {
                    match self.in_place_location(py, &item)? {
                        Some(location)
                            if location.story().kind() == oxoffice_docx::StoryKind::Body
                                && location.story().owner_index() == 0
                                && location.index_path().len() == 1 =>
                        {
                            self.story_item_block(py, &location)?
                                .filter(|block| block.owner_index == 0 && block.item_index == 0)
                                .map(|block| Some((location, block)))
                        }
                        _ => None,
                    }
                } else if let Ok(picture) = value.extract::<PyRef<'_, PyPicture>>() {
                    picture
                        .binding
                        .validate_scopes(
                            &self.revisions,
                            "picture",
                            "Re-fetch it with document.pictures().",
                        )
                        .map_err(|error| crate::stale_to_pyerr(py, error))?;
                    let location = &picture.inner.location;
                    if location.story().kind() == oxoffice_docx::StoryKind::Body
                        && location.story().owner_index() == 0
                        && location.index_path().len() == 1
                        && let Some(block) = self.story_item_block(py, location)?
                        && block.owner_index == 0
                        && block.item_index == 0
                    {
                        match self
                            .inner
                            .block_contains_picture(&picture.inner, block)
                            .map_err(|error| docx_to_pyerr(py, error))?
                        {
                            Some(true) => Some(Some((location.clone(), block))),
                            Some(false) => {
                                return Err(PyValueError::new_err(
                                    "picture placement source changed",
                                ));
                            }
                            None => None,
                        }
                    } else {
                        None
                    }
                } else {
                    return Err(PyTypeError::new_err("after must be a StoryItem or Picture"));
                }
            }
        };
        if let Some(after_spec) = in_place_after {
            self.ensure_word_authority(py)?;
            let insert_slot = match &after_spec {
                None => self.inner.body_children().len(),
                Some((_, block)) => block.slot + 1,
            };
            if let Some(inserted_item_index) = self.body_item_count_before_slot(insert_slot) {
                let in_block_options = options_inner.clone();
                if let Some((_, picture)) = self.publish_blocks_edited_in_place(
                    py,
                    "Document.add_picture",
                    super::paragraph_in_place::BlockRetention::Spliced,
                    |document| {
                        document.insert_picture_paragraph_in_body(
                            after_spec.as_ref().map(|(loc, block)| (loc, *block)),
                            inserted_item_index,
                            &data,
                            &filename,
                            width,
                            height,
                            in_block_options,
                        )
                    },
                )? {
                    return Py::new(
                        py,
                        PyPicture {
                            inner: picture,
                            binding: self.capture_snapshot(smallvec![])?,
                        },
                    );
                }
            }
        }
        let after = after
            .map(|value| -> PyResult<oxoffice_docx::ContentLocation> {
                if let Ok(item) = value.extract::<PyRef<'_, PyStoryItem>>() {
                    return self.native_location(py, &item);
                }
                if let Ok(picture) = value.extract::<PyRef<'_, PyPicture>>() {
                    picture
                        .binding
                        .validate_scopes(
                            &self.revisions,
                            "picture",
                            "Re-fetch it with document.pictures().",
                        )
                        .map_err(|error| crate::stale_to_pyerr(py, error))?;
                    // A picture an in-place route returned has no story
                    // fingerprint: read at this revision, it is the story's
                    // occurrence now.
                    let occurrence = if picture.binding.revision == self.revisions.current() {
                        self.current_picture_occurrence(py, &picture.inner)?
                    } else {
                        picture.inner.clone()
                    };
                    let current = self
                        .inner
                        .pictures()
                        .map_err(|error| docx_to_pyerr(py, error))?;
                    if !current.contains(&occurrence) {
                        return Err(PyValueError::new_err("picture placement source changed"));
                    }
                    return Ok(occurrence.location);
                }
                Err(PyTypeError::new_err("after must be a StoryItem or Picture"))
            })
            .transpose()?;
        let story = match &after {
            Some(location) => location.story().clone(),
            None => self.body_story(py)?,
        };
        let candidate = self.inner.clone_for_staging();
        let (candidate, location, pictures) = candidate
            .insert_picture_to_story_with_options_and_inventory_owned(
                &story,
                after.as_ref(),
                &data,
                &filename,
                width,
                height,
                options_inner,
            )
            .map_err(|error| docx_to_pyerr(py, error))?;
        let picture = pictures
            .into_iter()
            .find(|picture| picture.location == location)
            .ok_or_else(|| PyIndexError::new_err("inserted picture was not inventoried"))?;
        let prepared = self.prepare_word_revision(
            py,
            &candidate,
            "Document.add_picture",
            crate::document::WordPublication::Conservative,
        )?;
        let result = Py::new(
            py,
            PyPicture {
                inner: picture,
                binding: self.capture_prepared_snapshot(&prepared, smallvec![])?,
            },
        )?;
        self.commit_word_revision(prepared)?;
        self.install_inner(candidate);
        Ok(result)
    }

    /// Adds a comment anchored on ``range``, a ``RunRange`` in the body or a ``StoryRunRange`` in another story, and
    /// returns its id. The date is the current UTC time unless ``date`` gives an RFC 3339 string or ``undated=True``
    /// writes none (both together raise ``ValueError``; a malformed date raises ``DocxError``); ``initials`` stays
    /// unset when not given. A comment is not a revision, so ``track_changes`` writes none for it, and the call
    /// retires the handles taken before it. A comment oxoffice writes opens with Word's annotation mark run
    /// (``w:annotationRef``, style ``CommentReference``) in a ``CommentText`` paragraph, both styles added when
    /// missing: the first run of the comment's paragraph is that empty run.
    #[pyo3(signature = (range, *, author, text, initials = None, date = None, undated = false))]
    #[allow(clippy::too_many_arguments)]
    fn add_comment(
        &mut self,
        range: &Bound<'_, PyAny>,
        author: &str,
        text: &str,
        initials: Option<&str>,
        date: Option<&str>,
        undated: bool,
        py: Python<'_>,
    ) -> PyResult<i32> {
        let date = comment_date(date, undated)?;
        if let Ok(range) = range.cast::<PyRunRange>()
            && let Some(id) = self.add_body_comment_in_place(
                py,
                (*range.borrow()).into(),
                author,
                initials,
                text,
                date,
            )?
        {
            return Ok(id);
        }
        let mut candidate = self.inner.clone_for_staging();
        let id = if let Ok(range) = range.cast::<PyRunRange>() {
            candidate.add_comment_with_date((*range.borrow()).into(), author, initials, text, date)
        } else if let Ok(range) = range.cast::<PyStoryRunRange>() {
            let range = range.borrow();
            let start = oxoffice_docx::StoryRunPosition {
                location: self.native_location(py, &range.start.item)?,
                run_index: range.start.run_index,
            };
            let end = oxoffice_docx::StoryRunPosition {
                location: self.native_location(py, &range.end.item)?,
                run_index: range.end.run_index,
            };
            candidate.add_story_comment_with_date(
                oxoffice_docx::StoryRunRange { start, end },
                author,
                initials,
                text,
                date,
            )
        } else {
            return Err(PyTypeError::new_err(
                "range must be a RunRange or StoryRunRange",
            ));
        }
        .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = self.prepare_word_revision(
            py,
            &candidate,
            "Document.add_comment",
            crate::document::WordPublication::Conservative,
        )?;
        self.commit_word_revision(prepared)?;
        self.install_inner(candidate);
        Ok(id)
    }

    /// Comment on the ``occurrence``-th match of ``anchor``, counted from zero, in the main story, or among the
    /// matches in table cells only with ``tables_only``. Matching is case-sensitive, non-overlapping and within one
    /// paragraph. A match whose range would also show other text, such as a field result, raises.
    #[pyo3(signature = (anchor, *, author, text, occurrence = 0, tables_only = false, initials = None, date = None, undated = false))]
    #[allow(clippy::too_many_arguments)]
    fn add_comment_on_text(
        &mut self,
        anchor: &str,
        author: &str,
        text: &str,
        occurrence: usize,
        tables_only: bool,
        initials: Option<&str>,
        date: Option<&str>,
        undated: bool,
        py: Python<'_>,
    ) -> PyResult<i32> {
        let date = comment_date(date, undated)?;
        let mut candidate = self.inner.clone_for_staging();
        let id = candidate
            .add_comment_on_text(
                anchor,
                author,
                text,
                oxoffice_docx::TextCommentOptions {
                    occurrence,
                    tables_only,
                    initials,
                    date,
                },
            )
            .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = self.prepare_word_revision(
            py,
            &candidate,
            "Document.add_comment_on_text",
            crate::document::WordPublication::Conservative,
        )?;
        self.commit_word_revision(prepared)?;
        self.install_inner(candidate);
        Ok(id)
    }

    /// Move an existing root thread to a checked current story range, atomically. Replies with their own range and
    /// reference move with the root and cross its new range as ``reply_to`` writes them. Replies with no marker at
    /// all follow through the thread. Any other reply anchor, such as a reference without a range, refuses the move.
    /// A reply id is refused: move its thread root. Moving a root onto its own range reattaches replies an earlier
    /// move left behind. The comment keeps its id, author, date, text and resolved flag; a ``Comment.anchor`` read
    /// back is a valid ``range``. An unknown id or a range that cannot be placed raises ``DocxError``.
    fn move_comment(
        &mut self,
        id: i32,
        range: PyRef<'_, PyStoryRunRange>,
        py: Python<'_>,
    ) -> PyResult<()> {
        if self.move_comment_in_place(py, id, &range)? {
            return Ok(());
        }
        let mut candidate = self.inner.clone_for_staging();
        let start = oxoffice_docx::StoryRunPosition {
            location: self.native_location(py, &range.start.item)?,
            run_index: range.start.run_index,
        };
        let end = oxoffice_docx::StoryRunPosition {
            location: self.native_location(py, &range.end.item)?,
            run_index: range.end.run_index,
        };
        py.detach(|| candidate.move_comment(id, oxoffice_docx::StoryRunRange { start, end }))
            .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = self.prepare_word_revision(
            py,
            &candidate,
            "Document.move_comment",
            crate::document::WordPublication::Conservative,
        )?;
        self.commit_word_revision(prepared)?;
        self.install_inner(candidate);
        Ok(())
    }

    /// Move a root comment and its replies onto a literal main-story occurrence, atomically. Replies move with the
    /// root, as in ``move_comment``.
    #[pyo3(signature = (id, anchor, *, occurrence = 0))]
    fn move_comment_to_text(
        &mut self,
        id: i32,
        anchor: &str,
        occurrence: usize,
        py: Python<'_>,
    ) -> PyResult<()> {
        let mut candidate = self.inner.clone_for_staging();
        py.detach(|| candidate.move_comment_to_text(id, anchor, occurrence))
            .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = self.prepare_word_revision(
            py,
            &candidate,
            "Document.move_comment_to_text",
            crate::document::WordPublication::Conservative,
        )?;
        self.commit_word_revision(prepared)?;
        self.install_inner(candidate);
        Ok(())
    }

    /// Add a reply by ``author`` with ``text`` to the comment ``parent_id`` and return the id of the new comment. The
    /// reply has its own range over the parent's text; ``initials`` are written on it, ``date`` is an RFC 3339 string
    /// (the current time when absent) and ``undated=True`` writes none (together with ``date`` it raises
    /// ``ValueError``). A reply to a reply is attached to the root of the thread. ``DocxError`` for an unknown
    /// ``parent_id`` or an invalid date; comments are not tracked changes, so it runs as a plain edit under a tracked
    /// changes session. The reply has its own reference mark, as Word gives it.
    #[pyo3(signature = (parent_id, *, author, text, date = None, initials = None, undated = false), text_signature = "($self, parent_id, *, author, text, date=None, initials=None, undated=False)")]
    #[allow(clippy::too_many_arguments)]
    fn reply_to(
        &mut self,
        parent_id: i32,
        author: &str,
        text: &str,
        date: Option<&str>,
        initials: Option<&str>,
        undated: bool,
        py: Python<'_>,
    ) -> PyResult<i32> {
        let date = comment_date(date, undated)?;
        if let Some(id) = self.reply_in_place(py, parent_id, author, initials, text, date)? {
            return Ok(id);
        }
        let mut candidate = self.inner.clone_for_staging();
        let id = candidate
            .reply_to_with_initials(parent_id, author, initials, text, date)
            .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = self.prepare_word_revision(
            py,
            &candidate,
            "Document.reply_to",
            crate::document::WordPublication::Conservative,
        )?;
        self.commit_word_revision(prepared)?;
        self.install_inner(candidate);
        Ok(id)
    }

    /// Sets (``resolved=True``, the default) or clears the resolved flag of the comment with this ``id`` and returns
    /// ``True``, or returns ``False`` when no comment has that id. It writes no revision, also under
    /// ``track_changes``, and retires no handle.
    #[pyo3(signature = (id, *, resolved = true))]
    fn resolve_comment(&mut self, id: i32, resolved: bool, py: Python<'_>) -> PyResult<bool> {
        if self
            .inner
            .comment_paragraph_count(id)
            .is_some_and(|count| count > 0)
        {
            // The flag lives in the comments extension part and the paragraph
            // id beside the paragraph: no element a handle names changes, so
            // the in-place edit publishes nothing and every handle stays.
            let updated = self
                .inner
                .resolve_comment(id, resolved)
                .map_err(|error| docx_to_pyerr(py, error))?;
            #[cfg(debug_assertions)]
            if self.snapshot_scope.is_some() {
                self.assert_word_inventory_rebuilds(false);
            }
            return Ok(updated);
        }
        // An unknown id answers false on the staged route; an empty comment
        // gains a paragraph there, which the inventory must publish.
        let mut candidate = self.inner.clone_for_staging();
        let updated = candidate
            .resolve_comment(id, resolved)
            .map_err(|error| docx_to_pyerr(py, error))?;
        if updated {
            let prepared = self.prepare_word_revision(
                py,
                &candidate,
                "Document.resolve_comment",
                crate::document::WordPublication::Conservative,
            )?;
            self.commit_word_revision(prepared)?;
            self.install_inner(candidate);
        }
        Ok(updated)
    }

    /// Remove the comment with id ``id`` together with its anchor and its replies (a reply alone can be removed too);
    /// returns ``True`` when a comment was removed and ``False`` when the id does not exist. Comments are not tracked
    /// changes, so it runs as a plain edit under a tracked changes session.
    fn remove_comment(&mut self, id: i32, py: Python<'_>) -> PyResult<bool> {
        if self
            .inner
            .comments()
            .iter()
            .any(|comment| comment.id() == id)
            && self.remove_stories_in_place(py, "Document.remove_comment", |document| {
                document.remove_comment_in_place(id)
            })?
        {
            return Ok(true);
        }
        let mut candidate = self.inner.clone_for_staging();
        let removed = candidate
            .remove_comment(id)
            .map_err(|error| docx_to_pyerr(py, error))?;
        if removed {
            let prepared = self.prepare_word_revision(
                py,
                &candidate,
                "Document.remove_comment",
                crate::document::WordPublication::Conservative,
            )?;
            self.commit_word_revision(prepared)?;
            self.install_inner(candidate);
        }
        Ok(removed)
    }

    /// Every bookmark of the document as a tuple of ``Bookmark`` (``id``, ``name``, ``text``, ``range``,
    /// ``direct_range``, ``issue``), in a property that returns a new snapshot each time.
    #[getter]
    fn bookmarks<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.inner
                .bookmarks()
                .into_iter()
                .map(|bookmark| PyBookmark {
                    id: bookmark.id(),
                    name: bookmark.name().map(str::to_owned),
                    range: bookmark.range().map(PyRunRange::from),
                    direct_range: bookmark.direct_range().map(PyRunRange::from),
                    text: bookmark.text().to_owned(),
                    issue: bookmark.issue().map(str::to_owned),
                }),
        )
    }

    /// Adds a bookmark called ``name`` around the body ``RunRange`` ``range`` and returns its id. Raises
    /// ``DocxError`` for a name Word does not accept or one that already exists, compared without regard to case, and
    /// for a range that does not sit in body paragraphs. Bookmark markers sit between runs, so no handle is retired,
    /// and nothing is written as a tracked change.
    fn add_bookmark(
        &mut self,
        py: Python<'_>,
        name: &str,
        range: PyRef<'_, PyRunRange>,
    ) -> PyResult<i32> {
        let range: oxoffice_docx::RunRange = (*range).into();
        // Bookmark markers sit between runs, so no content moves and live
        // handles stay valid. Refresh the cached pieces of the 1 or 2 touched
        // body slots so subsequent in-place edits on those paragraphs stay
        // aligned with `self.pieces`.
        let id = self
            .inner
            .add_bookmark(name, range)
            .map_err(|error| docx_to_pyerr(py, error))?;
        let context = self.inner.body_item_context();
        if self.pieces.as_ref().is_some_and(|pieces| {
            pieces.context.as_ref() == Some(&context)
                && pieces.blocks.len() == self.inner.body_children().len()
        }) {
            let slots = if range.start.body_index == range.end.body_index {
                vec![range.start.body_index]
            } else {
                vec![range.start.body_index, range.end.body_index]
            };
            for slot in slots {
                if let Some(block) = self.inner.body_children().get(slot).cloned() {
                    let owners = word_block_owners(&self.inner, &block).ok().flatten();
                    if let Some(pieces) = self.pieces.as_mut()
                        && let Some(slot_ref) = pieces.blocks.get_mut(slot)
                    {
                        *slot_ref = std::sync::Arc::new(WordBlockPiece {
                            block: std::sync::Arc::new(block),
                            owners,
                        });
                    }
                }
            }
        }
        Ok(id)
    }

    /// The layout of the document as a tuple of ``LayoutFragment``, one for each stretch of a body block (paragraph
    /// or table) that sits on one page, in body order; a block split across pages gives one fragment per page. A
    /// fragment gives ``body_index``, ``physical_page`` and ``displayed_page`` (both one-based) and ``bounds`` in
    /// points (72 per inch). The keyword arguments choose the fonts the same way as for ``to_pdf``; ``system_fonts``
    /// and ``bundled_fonts_only`` exclude each other (``ValueError``).
    #[pyo3(signature = (*, fonts = None, font_dir = None, font_dirs = None, system_fonts = false, bundled_fonts_only = false))]
    fn layout<'py>(
        &self,
        py: Python<'py>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        system_fonts: bool,
        bundled_fonts_only: bool,
    ) -> PyResult<Bound<'py, PyTuple>> {
        let options = with_font_switches(
            oxoffice_docx::RenderOptions::default(),
            system_fonts,
            bundled_fonts_only,
        )?;
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });
        let fragments = py
            .detach(|| {
                let layout = self
                    .inner
                    .layout_for_render(font_refs.as_deref().unwrap_or(&[]), options)?;
                let mut fragments = Vec::new();
                for body_index in 0..self.inner.content_count() {
                    let Some(body_fragments) = layout.body_layout_fragments(body_index) else {
                        continue;
                    };
                    fragments.extend(body_fragments.iter().map(|fragment| PyLayoutFragment {
                        body_index,
                        physical_page: fragment.physical_page,
                        displayed_page: fragment.displayed_page,
                        bounds: PyBoundingBox {
                            x: fragment.x,
                            y: fragment.y,
                            width: fragment.width,
                            height: fragment.height,
                        },
                    }));
                }
                Ok::<_, oxoffice_docx::Error>(fragments)
            })
            .map_err(|error| docx_to_pyerr(py, error))?;
        PyTuple::new(py, fragments)
    }

    /// The pages ``item`` takes: one ``LayoutFragment`` per page, with its physical and displayed page and its extent
    /// in points, in page order.
    ///
    /// ``item`` is a paragraph or table of the body, direct or inside a block content control at any depth (a table
    /// of contents as Word and Google Docs write it); each fragment's ``body_index`` is the direct body item that
    /// holds it. A paragraph that takes no room has none. A paragraph of a table cell, or of another story, is
    /// refused: pass its table. The font options are those of ``layout``.
    #[pyo3(signature = (item, *, fonts = None, font_dir = None, font_dirs = None, system_fonts = false, bundled_fonts_only = false))]
    #[allow(clippy::too_many_arguments)]
    fn page_of<'py>(
        slf: Py<Self>,
        py: Python<'py>,
        item: &Bound<'py, PyAny>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        system_fonts: bool,
        bundled_fonts_only: bool,
    ) -> PyResult<Bound<'py, PyTuple>> {
        #[derive(Clone, Copy)]
        enum Block {
            Paragraph(usize),
            Table(usize),
        }
        let block = if let Ok(paragraph) = item.cast::<PyParagraph>() {
            let paragraph = paragraph.borrow();
            if !paragraph.belongs_to(py, &slf) {
                return Err(PyValueError::new_err(
                    "item belongs to a different document",
                ));
            }
            match paragraph.validate(py)? {
                crate::paragraph::ParagraphLocation::Body(index) => Block::Paragraph(index),
                crate::paragraph::ParagraphLocation::Cell { table, .. } => {
                    // Named as `docx layout --body-index N --path I,J` names it.
                    let named = match slf.borrow(py).inner.table_path(table).as_deref() {
                        Some([body_index]) => format!(" at body index {body_index}"),
                        Some([body_index, path @ ..]) => {
                            let path = path.iter().map(usize::to_string).collect::<Vec<_>>();
                            format!(" at body index {body_index}, path {}", path.join(","))
                        }
                        _ => String::new(),
                    };
                    return Err(PyValueError::new_err(format!(
                        "the paragraph is in a cell of the table{named}, and a cell paragraph has no page of its own here: pass that table"
                    )));
                }
                crate::paragraph::ParagraphLocation::Related(location)
                    if location.story().kind() == oxoffice_docx::StoryKind::TableCell =>
                {
                    return Err(PyValueError::new_err(
                        "the paragraph is in a cell of a table nested in a table cell, and a cell paragraph has no page of its own here: pass the outermost table, from doc.tables",
                    ));
                }
                crate::paragraph::ParagraphLocation::Related(_) => {
                    return Err(PyValueError::new_err(
                        "the paragraph is in a header, footer, note, comment or text box, not in the body",
                    ));
                }
            }
        } else if let Ok(table) = item.cast::<PyTable>() {
            let table = table.borrow();
            if !table.belongs_to(py, &slf) {
                return Err(PyValueError::new_err(
                    "item belongs to a different document",
                ));
            }
            Block::Table(table.validate(py)?)
        } else {
            return Err(PyTypeError::new_err(
                "item must be a Paragraph or Table handle",
            ));
        };
        let this = slf.borrow(py);
        let options = with_font_switches(
            oxoffice_docx::RenderOptions::default(),
            system_fonts,
            bundled_fonts_only,
        )?;
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });
        let document = &this.inner;
        let pages = py
            .detach(|| {
                let layout =
                    document.layout_for_render(font_refs.as_deref().unwrap_or(&[]), options)?;
                Ok::<_, oxoffice_docx::Error>(match block {
                    Block::Paragraph(index) => document.paragraph_pages(&layout, index),
                    Block::Table(index) => document.table_pages(&layout, index),
                })
            })
            .map_err(|error| docx_to_pyerr(py, error))?
            .ok_or_else(|| {
                PyValueError::new_err(match block {
                    Block::Paragraph(_) => "the layout does not place this paragraph",
                    Block::Table(_) => "the table is nested in a table cell: pass its outer table",
                })
            })?;
        PyTuple::new(
            py,
            pages.fragments.iter().map(|fragment| PyLayoutFragment {
                body_index: pages.body_index,
                physical_page: fragment.physical_page,
                displayed_page: fragment.displayed_page,
                bounds: PyBoundingBox {
                    x: fragment.x,
                    y: fragment.y,
                    width: fragment.width,
                    height: fragment.height,
                },
            }),
        )
    }

    /// The ``LayoutPage`` of the page at the zero-based ``page_index``, or ``None`` when the document has no such
    /// page. The page gives ``page_number`` and ``displayed_page_number`` (both one-based: the page at index 0 has
    /// number 1), and ``width`` and ``height`` in points. The font arguments are those of ``layout``.
    #[pyo3(signature = (page_index, *, fonts = None, font_dir = None, font_dirs = None, system_fonts = false, bundled_fonts_only = false))]
    #[allow(clippy::too_many_arguments)]
    fn layout_page<'py>(
        &self,
        page_index: usize,
        py: Python<'py>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        system_fonts: bool,
        bundled_fonts_only: bool,
    ) -> PyResult<Option<PyLayoutPage>> {
        let options = with_font_switches(
            oxoffice_docx::RenderOptions::default(),
            system_fonts,
            bundled_fonts_only,
        )?;
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });
        py.detach(|| {
            let layout = self
                .inner
                .layout_for_render(font_refs.as_deref().unwrap_or(&[]), options)?;
            Ok(layout
                .layout
                .pages
                .get(page_index)
                .map(|page| PyLayoutPage {
                    page_number: page.page_number,
                    displayed_page_number: page.displayed_page_number,
                    width: page.width,
                    height: page.height,
                }))
        })
        .map_err(|error| docx_to_pyerr(py, error))
    }

    /// Refill the table of contents of the document with entries for its headings, with their page numbers (from
    /// oxoffice's layout) and the ``TOC1``... styles. Returns a ``TocRebuildReport`` (``entry_count``,
    /// ``bookmark_count``, ``diagnostics``); a document without a TOC gives a report and no change. ``DocxError``
    /// under a tracked changes session.
    ///
    /// The entry of a numbered heading gets a left tab stop after its number, as Word writes it. The field's ``\o
    /// "1-N"`` switch bounds the levels listed and ``\u`` adds the paragraphs whose outline level lies within it.
    /// The entry paragraphs are replaced, so a comment or bookmark marker placed on one is dropped with it.
    fn rebuild_toc(&mut self, py: Python<'_>) -> PyResult<Py<PyTocRebuildReport>> {
        self.inner
            .refuse_under_tracked_changes("Document.rebuild_toc")
            .map_err(|error| docx_to_pyerr(py, error))?;
        let mut candidate = self.inner.clone_for_staging();
        let (report, changed) = py
            .detach(|| {
                let before = candidate.to_bytes()?;
                let report = candidate.rebuild_toc()?;
                let changed = candidate.to_bytes()? != before;
                Ok::<_, oxoffice_docx::Error>((report, changed))
            })
            .map_err(|error| docx_to_pyerr(py, error))?;
        let result = Py::new(
            py,
            PyTocRebuildReport {
                entry_count: report.entry_count,
                bookmark_count: report.bookmark_count,
                diagnostics: report.diagnostics,
            },
        )?;
        if changed {
            let prepared = self.prepare_word_revision(
                py,
                &candidate,
                "Document.rebuild_toc",
                crate::document::WordPublication::Conservative,
            )?;
            self.commit_word_revision(prepared)?;
            self.install_inner(candidate);
        }
        Ok(result)
    }

    /// The tracked changes of the document, in every story, as a tuple of ``Revision`` snapshots (``id``, ``author``,
    /// ``timestamp`` (``None`` when undated), ``kind``, ``story``, ``text``); empty when there are none. Read it
    /// again after an edit.
    #[getter(revisions)]
    fn revision_snapshots<'py>(&mut self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        self.ensure_word_authority(py)?;
        let revisions = self
            .inner
            .story_revisions()
            .map_err(|error| docx_to_pyerr(py, error))?;
        PyTuple::new(
            py,
            revisions
                .iter()
                .map(|revision| {
                    Ok(PyRevision {
                        id: revision.id(),
                        author: revision.author().to_owned(),
                        timestamp: revision.timestamp().map(str::to_owned),
                        kind: revision_kind_name(revision.kind()).to_owned(),
                        story: Some(self.owned_story_snapshot(revision.story())?),
                        text: revision.text().to_owned(),
                    })
                })
                .collect::<PyResult<Vec<_>>>()?,
        )
    }

    /// Accepts every tracked change in every supported story and returns the number of revisions accepted (0 when
    /// there are none). It retires every handle taken before the call.
    fn accept_all(&mut self, py: Python<'_>) -> PyResult<usize> {
        self.counted_mutation(
            py,
            "Document.accept_all",
            oxoffice_docx::Document::accept_all,
        )
    }

    /// Reject every tracked change of every supported story, restoring the text as it was before the edits; returns
    /// the number of revisions rejected (``0`` when there were none). Handles into the document are retired.
    fn reject_all(&mut self, py: Python<'_>) -> PyResult<usize> {
        self.counted_mutation(
            py,
            "Document.reject_all",
            oxoffice_docx::Document::reject_all,
        )
    }

    /// Accepts every revision written by ``author`` and returns the number accepted. The author is compared exactly,
    /// case included, so a name that matches nothing returns 0. It retires every handle taken before the call.
    fn accept_revisions_by_author(&mut self, py: Python<'_>, author: &str) -> PyResult<usize> {
        self.counted_mutation(py, "Document.accept_revisions_by_author", |document| {
            document.accept_revisions_by_author(author)
        })
    }

    /// Reject every tracked change whose author is ``author``; returns the number of revisions rejected, ``0`` when
    /// that author has none. Handles into the document are retired.
    fn reject_revisions_by_author(&mut self, py: Python<'_>, author: &str) -> PyResult<usize> {
        self.counted_mutation(py, "Document.reject_revisions_by_author", |document| {
            document.reject_revisions_by_author(author)
        })
    }

    /// Accepts every revision whose timestamp lies between ``start`` and ``end``, both included, given as RFC 3339
    /// strings, and returns the number accepted. Raises ``DocxError`` for a string that is not RFC 3339 or when
    /// ``start`` is after ``end``. It retires every handle taken before the call.
    #[pyo3(signature = (*, start, end))]
    fn accept_revisions_in_date_range(
        &mut self,
        py: Python<'_>,
        start: &str,
        end: &str,
    ) -> PyResult<usize> {
        self.counted_mutation(py, "Document.accept_revisions_in_date_range", |document| {
            document.accept_revisions_in_date_range(start, end)
        })
    }

    /// Reject every tracked change dated between ``start`` and ``end``, RFC 3339 strings (for example
    /// ``"2026-03-01T00:00:00Z"``); returns the number of revisions rejected. ``DocxError`` for an invalid timestamp
    /// or when ``start`` is after ``end``. Handles into the document are retired.
    #[pyo3(signature = (*, start, end))]
    fn reject_revisions_in_date_range(
        &mut self,
        py: Python<'_>,
        start: &str,
        end: &str,
    ) -> PyResult<usize> {
        self.counted_mutation(py, "Document.reject_revisions_in_date_range", |document| {
            document.reject_revisions_in_date_range(start, end)
        })
    }

    /// Accept the one revision whose id is ``id`` (see ``Document.revisions``) and return the number accepted; an
    /// unknown id is not an error and returns 0. Every handle stays valid, those of the paragraph that held the
    /// revision included, which read the accepted text.
    fn accept_revision_id(&mut self, py: Python<'_>, id: i64) -> PyResult<usize> {
        const OPERATION: &str = "Document.accept_revision_id";
        if let Some(count) = self.revision_id_in_place(py, id, true, OPERATION)? {
            return Ok(count);
        }
        self.counted_mutation(py, "Document.accept_revision_id", |document| {
            document.accept_revision_id(id)
        })
    }

    /// Reject the revision whose id is ``id`` (see ``Document.revisions``); returns the number of revisions rejected,
    /// ``0`` when no revision has that id. Every handle stays valid, those of the paragraph that held the revision
    /// included, which read the rejected text.
    fn reject_revision_id(&mut self, py: Python<'_>, id: i64) -> PyResult<usize> {
        const OPERATION: &str = "Document.reject_revision_id";
        if let Some(count) = self.revision_id_in_place(py, id, false, OPERATION)? {
            return Ok(count);
        }
        self.counted_mutation(py, "Document.reject_revision_id", |document| {
            document.reject_revision_id(id)
        })
    }

    /// Replace literal text only inside a checked paragraph, table or control item.
    ///
    /// ``item`` is a ``StoryItem`` from ``story_items``, of any story: a body paragraph or table, a table cell's
    /// paragraph, a header, footer, footnote or endnote paragraph. Matching never crosses a paragraph boundary: a match
    /// that starts here and runs across a deleted paragraph mark, which the accepted view joins over, raises
    /// ``DocxError`` (``try_replace_text`` replaces it), and a count that differs from ``expect`` raises
    /// ``ReplacementCountError`` and changes nothing. A match across the edge
    /// of a content control, a tracked insertion, a smart tag, a custom XML element or a field, or in the result of a
    /// complex field, cannot be edited: it raises ``DocxError`` naming the match and why, and changes nothing; there is
    /// no ``allow_unreached`` here, ``replace_all`` has one. For one paragraph or cell, ``Paragraph.replace_text`` and
    /// ``Cell.replace_text`` do the same from the handle.
    #[pyo3(signature = (item, old, new, *, expect = None))]
    fn replace_text_at(
        &mut self,
        py: Python<'_>,
        item: &PyStoryItem,
        old: &str,
        new: &str,
        expect: Option<usize>,
    ) -> PyResult<usize> {
        // Constructed/numeric/unknown/nested-control selectors retain the
        // original resolver and its exact validation/error order.
        let story_kind = match item.story.kind.as_str() {
            "body" => Some(oxoffice_docx::StoryKind::Body),
            "table_cell" => Some(oxoffice_docx::StoryKind::TableCell),
            "header" => Some(oxoffice_docx::StoryKind::Header),
            "footer" => Some(oxoffice_docx::StoryKind::Footer),
            "footnote" => Some(oxoffice_docx::StoryKind::Footnote),
            "endnote" => Some(oxoffice_docx::StoryKind::Endnote),
            "comment" => Some(oxoffice_docx::StoryKind::Comment),
            "text_box" => Some(oxoffice_docx::StoryKind::TextBox),
            _ => None,
        };
        let item_kind = match item.kind.as_str() {
            "paragraph" => Some(oxoffice_docx::StoryItemKind::Paragraph),
            "table" => Some(oxoffice_docx::StoryItemKind::Table),
            "content_control" => Some(oxoffice_docx::StoryItemKind::ContentControl),
            _ => None,
        };
        if item.binding.is_some()
            && item.index_path.len() == 1
            && let (Some(story_kind), Some(item_kind)) = (story_kind, item_kind)
        {
            if story_kind == oxoffice_docx::StoryKind::Body
                && item_kind == oxoffice_docx::StoryItemKind::Paragraph
                && let Some(location) = self.in_place_location(py, item)?
                && let Some(count) = self.replace_text_in_place(
                    py,
                    &location,
                    "Document.replace_text_at",
                    old,
                    new,
                    expect,
                )?
            {
                return Ok(count);
            }
            self.validate_owned_item(py, item)?;
            let part_name = item.story.part_name.clone();
            let owner_index = item.story.owner_index;
            let index_path = item.index_path.clone();
            return self.scoped_replacement(py, "Document.replace_text_at", |document| {
                document.try_replace_text_at_selector_owned(
                    story_kind,
                    &part_name,
                    owner_index,
                    item_kind,
                    &index_path,
                    old,
                    new,
                    expect,
                )
            });
        }
        let location = self.native_location(py, item)?;
        self.scoped_replacement(py, "Document.replace_text_at", |document| {
            document.try_replace_text_at_owned(&location, old, new, expect)
        })
    }

    /// Replaces every occurrence of ``placeholder`` in the whole document (body, headers, footers, notes) with
    /// ``replacement`` and returns the number of replacements, 0 when there is no match. With ``expect=n`` it raises
    /// ``ReplacementCountError`` and changes nothing when the count is not ``n``; a replacement holding a character
    /// XML cannot carry raises ``DocxError``. A match across the edge of a content control, a tracked insertion, a
    /// smart tag, a custom XML element or a field, or in the result of a complex field (``w:fldChar``, such as PAGE,
    /// MERGEFIELD or a REF whose result spans paragraphs), which is the field's own, cannot be edited: it raises
    /// ``DocxError`` naming the match and why, and changes nothing. The text of a table of contents' entries is
    /// replaced like body text, so a heading and its entry change together; a field inside an entry, such as the
    /// ``PAGEREF`` of its page number, is a field result. A match inside the result of a simple field
    /// (``w:fldSimple``) directly in the paragraph is replaced there; inside a content control or a tracked insertion
    /// it is a field result. Under ``track_changes`` each match becomes a deletion and an insertion.
    ///
    /// It searches the body, its tables (nested too) and content controls at every level, the text boxes of the body,
    /// headers and footers (a Word text box, written twice, counts once), headers and footers with their tables
    /// (once per variant part), and footnotes and endnotes. Matching runs across run
    /// boundaries on the text ``Paragraph.text`` reads: a tracked insertion is replaced inside its revision and
    /// deleted text is not searched. A ``\t`` in ``replacement`` becomes a tab, a ``\n`` a line break. Chart labels
    /// are not text of the document: rename a category in the chart data with ``replace_chart_data``.
    #[pyo3(signature = (placeholder, replacement, *, expect = None))]
    fn try_replace_text<'py>(
        &mut self,
        py: Python<'py>,
        placeholder: &str,
        replacement: &str,
        expect: Option<usize>,
    ) -> PyResult<Bound<'py, PyInt>> {
        if self.snapshot_scope.is_none() {
            if expect.is_none() && replacement.chars().any(|character| {
                !matches!(character as u32, 0x9 | 0xA | 0xD | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF)
            }) {
                // The native singular API owns this exact upfront error and ordering.
                oxoffice_docx::Document::new().try_replace_text(placeholder, replacement)
                    .map_err(|error| docx_to_pyerr(py, error))?;
            }
            let (Some((candidate, counts)), _) =
                self.dormant_replacements(py, &[(placeholder, replacement, expect)], false, None)?
            else {
                return Ok(PyInt::new(py, 0));
            };
            let result = PyInt::new(py, counts[0]);
            self.commit_dormant_replacement(candidate, "Document.try_replace_text")?;
            return Ok(result);
        }
        if expect.is_none() {
            return self
                .counted_mutation(py, "Document.try_replace_text", |document| {
                    document.try_replace_text(placeholder, replacement)
                })
                .map(|count| PyInt::new(py, count));
        }
        let (candidate, counts, _) =
            self.expected_replacements(py, &[(placeholder, replacement, expect)], false, None)?;
        if counts[0] > 0 {
            let prepared = self.prepare_word_revision(
                py,
                &candidate,
                "Document.try_replace_text",
                crate::document::WordPublication::Conservative,
            )?;
            self.commit_word_revision(prepared)?;
            self.install_inner(candidate);
        }
        Ok(PyInt::new(py, counts[0]))
    }

    /// Apply (old, new) or (old, new, expected) pairs in order, one after another, all or nothing: a later pair sees
    /// what an earlier one wrote, unlike the Rust ``Document::replace_all`` over a map, whose pairs apply together.
    /// Returns the count of each pair as a tuple, ``(2, 1)`` for two pairs. Raises UnreachedTextError when a pair's text
    /// is still in a paragraph after its replacement, out of its reach (a match across the edge of a content control,
    /// a tracked change or a field, or in the result of a complex field such as PAGE), and nothing changes. With
    /// ``allow_unreached=True`` such a match is left as it is and the others are replaced: the count leaves it out, and
    /// an ``UnreachedTextWarning`` names each match left. All the pairs are applied in one pass that reads and writes
    /// the document once: prefer it to a loop of ``try_replace_text`` calls. It searches what ``try_replace_text``
    /// searches.
    #[pyo3(signature = (pairs, *, allow_unreached = false))]
    fn replace_all<'py>(
        &mut self,
        py: Python<'py>,
        pairs: &Bound<'py, PyAny>,
        allow_unreached: bool,
    ) -> PyResult<Bound<'py, PyTuple>> {
        let check = Some(oxoffice_docx::ReplaceOptions { allow_unreached });
        let mut owned = Vec::new();
        for (index, pair) in pairs.try_iter()?.enumerate() {
            let pair = pair?;
            let parsed = match pair.extract::<(String, String)>() {
                Ok((placeholder, replacement)) => (placeholder, replacement, None),
                Err(_) => pair
                    .extract::<(String, String, Option<usize>)>()
                    .map_err(|_| {
                        PyTypeError::new_err(format!(
                            "pair {} must be an (old, new) or (old, new, expected) tuple, \
                         where expected is a nonnegative int or None",
                            index + 1
                        ))
                    })?,
            };
            owned.push(parsed);
        }
        let pairs = owned
            .iter()
            .map(|(placeholder, replacement, expected)| {
                (placeholder.as_str(), replacement.as_str(), *expected)
            })
            .collect::<Vec<_>>();
        if self.snapshot_scope.is_none() {
            let (changed, left) = self.dormant_replacements(py, &pairs, true, check)?;
            let (candidate, counts) = match changed {
                Some((candidate, counts)) => (Some(candidate), counts),
                None => (None, vec![0; pairs.len()]),
            };
            let result = PyTuple::new(py, counts)?;
            crate::warn_left(py, &left)?;
            if let Some(candidate) = candidate {
                self.commit_dormant_replacement(candidate, "Document.replace_all")?;
            }
            return Ok(result);
        }
        let (candidate, counts, left) = self.expected_replacements(py, &pairs, true, check)?;
        let changed = counts.iter().any(|count| *count > 0);
        let result = PyTuple::new(py, counts)?;
        crate::warn_left(py, &left)?;
        if changed {
            let prepared = self.prepare_word_revision(
                py,
                &candidate,
                "Document.replace_all",
                crate::document::WordPublication::Conservative,
            )?;
            self.commit_word_revision(prepared)?;
            self.install_inner(candidate);
        }
        Ok(result)
    }

    /// Like ``replace_all_regex`` but with a check on the counts: each item is ``(pattern, replacement)`` or
    /// ``(pattern, replacement, expected)`` where ``expected`` is the number of matches that must be found (``None``
    /// for no check). Returns a tuple with the number of replacements of each pair; if one count differs,
    /// ``ReplacementCountError`` is raised and nothing is replaced. ``TypeError`` for a malformed item, ``DocxError``
    /// for a pattern that does not parse or a match across the edge of a content control, a tracked insertion, a
    /// smart tag, a custom XML element or a field, or in the result of a complex field, which the replacement cannot
    /// edit (nothing is replaced). With ``allow_unreached=True`` such a match is left as it is and the others are
    /// replaced: the count leaves it out (``expected`` is checked against what was replaced), and an
    /// ``UnreachedTextWarning`` names each match left.
    #[pyo3(signature = (pairs, *, allow_unreached = false))]
    fn replace_all_regex_expected<'py>(
        &mut self,
        py: Python<'py>,
        pairs: &Bound<'py, PyAny>,
        allow_unreached: bool,
    ) -> PyResult<Bound<'py, PyTuple>> {
        let mut owned = Vec::new();
        for (index, pair) in pairs.try_iter()?.enumerate() {
            let pair = pair?;
            let parsed = match pair.extract::<(String, String)>() {
                Ok((placeholder, replacement)) => (placeholder, replacement, None),
                Err(_) => pair
                    .extract::<(String, String, Option<usize>)>()
                    .map_err(|_| {
                        PyTypeError::new_err(format!(
                            "pair {} must be an (old, new) or (old, new, expected) tuple, \
                         where expected is a nonnegative int or None",
                            index + 1
                        ))
                    })?,
            };
            owned.push(parsed);
        }
        let pairs = owned
            .iter()
            .map(|(placeholder, replacement, expected)| {
                (placeholder.as_str(), replacement.as_str(), *expected)
            })
            .collect::<Vec<_>>();
        let options = oxoffice_docx::ReplaceOptions { allow_unreached };
        let (candidate, report) = {
            let mut candidate = self.inner.clone_for_staging();
            let report = py
                .detach(|| candidate.try_replace_all_regex_checked(&pairs, options))
                .map_err(|error| docx_to_pyerr(py, error))?
                .map_err(|refusal| crate::replacement_refusal_to_pyerr(py, refusal, true))?;
            (candidate, report)
        };

        let result = PyTuple::new(py, report.counts)?;
        crate::warn_left(py, &report.left)?;
        self.publish_api_candidate(py, candidate, "Document.replace_all_regex_expected")?;

        Ok(result)
    }

    /// Replace every match of each ``(pattern, replacement)`` pair of ``patterns`` in the body, tables, headers,
    /// footers, notes and the other stories ``replace_all`` reaches, across run boundaries. Patterns use Rust regex
    /// syntax and replacements refer to groups as ``$1`` (not ``\1``); a pattern that does not parse raises
    /// ``DocxError``, as does a match across the edge of a content control, a tracked insertion, a smart tag, a custom
    /// XML element or a field, or in the result of a complex field, which the replacement cannot edit (nothing is
    /// replaced). With ``allow_unreached=True`` such a match is left as it is and the others are replaced: the total
    /// leaves it out, and an ``UnreachedTextWarning`` names each match left. Returns the total
    /// number of matches replaced, ``0`` when none matched; under a tracked changes session each match is a tracked
    /// deletion and insertion. Handles into the document are retired.
    #[pyo3(signature = (patterns, *, allow_unreached = false))]
    fn replace_all_regex(
        &mut self,
        py: Python<'_>,
        patterns: Vec<(String, String)>,
        allow_unreached: bool,
    ) -> PyResult<usize> {
        let options = oxoffice_docx::ReplaceOptions { allow_unreached };
        let mut candidate = self.inner.clone_for_staging();
        let report = py
            .detach(|| candidate.replace_all_regex_with(&patterns, options))
            .map_err(|error| docx_to_pyerr(py, error))?
            .map_err(|refusal| crate::replacement_refusal_to_pyerr(py, refusal, true))?;
        crate::warn_left(py, &report.left)?;
        let count = report.counts.iter().sum();
        if count > 0 {
            let prepared = self.prepare_word_revision(
                py,
                &candidate,
                "Document.replace_all_regex",
                crate::document::WordPublication::Conservative,
            )?;
            self.commit_word_revision(prepared)?;
            self.install_inner(candidate);
        }
        Ok(count)
    }

    /// Recomputes the cached result of every field it can evaluate and returns how many were rewritten. ``now`` (a
    /// ``datetime``, used as given) feeds date fields, ``file_name`` and ``file_path`` feed ``FILENAME`` and
    /// ``FILEPATH``, ``merge_fields`` feeds ``MERGEFIELD``, ``included_text`` feeds ``INCLUDETEXT``, and
    /// ``merge_record_number`` and ``merge_sequence_number`` feed the merge counters. ``PAGE``, ``NUMPAGES`` and
    /// ``PAGEREF`` are not recomputed (see ``update_page_fields``); under ``track_changes`` it raises ``DocxError``.
    #[pyo3(signature = (
        *,
        now = None,
        file_name = None,
        file_path = None,
        merge_fields = None,
        included_text = None,
        merge_record_number = None,
        merge_sequence_number = None,
    ))]
    #[allow(clippy::too_many_arguments)]
    fn update_fields(
        &mut self,
        py: Python<'_>,
        now: Option<&Bound<'_, PyAny>>,
        file_name: Option<String>,
        file_path: Option<String>,
        merge_fields: Option<BTreeMap<String, String>>,
        included_text: Option<BTreeMap<String, String>>,
        merge_record_number: Option<u32>,
        merge_sequence_number: Option<u32>,
    ) -> PyResult<usize> {
        self.inner
            .refuse_under_tracked_changes("Document.update_fields")
            .map_err(|error| docx_to_pyerr(py, error))?;
        // Read field by field: the abi3 build has no datetime accessors, and
        // the wall-clock values are used as given.
        let now = now
            .map(|now| {
                Ok::<_, PyErr>(oxoffice_docx::FieldDateTime {
                    year: now.getattr("year")?.extract()?,
                    month: now.getattr("month")?.extract()?,
                    day: now.getattr("day")?.extract()?,
                    hour: now.getattr("hour")?.extract()?,
                    minute: now.getattr("minute")?.extract()?,
                    second: now.getattr("second")?.extract()?,
                })
            })
            .transpose()?;
        let context = oxoffice_docx::FieldEvaluationContext {
            now,
            file_name,
            file_path,
            merge_fields: merge_fields.unwrap_or_default(),
            included_text: included_text.unwrap_or_default(),
            merge_record_number,
            merge_sequence_number,
        };
        self.counted_mutation(py, "Document.update_fields", |document| {
            document.update_fields(&context)
        })
    }

    /// Refreshes the cached results of the fields that do not depend on layout (as ``update_fields`` does) and those
    /// that do (as ``update_layout_backed_fields`` does) in one step, and returns a ``FieldsUpdateReport``
    /// (``ordinary_updated``, ``layout``, ``evaluations``, ``diagnostics``, ``total_updated``,
    /// ``saved_cache_scope``). The keyword arguments are those of ``update_fields``; under ``track_changes`` it
    /// raises ``DocxError``.
    #[pyo3(signature = (
        *,
        now = None,
        file_name = None,
        file_path = None,
        merge_fields = None,
        included_text = None,
        merge_record_number = None,
        merge_sequence_number = None,
    ))]
    #[allow(clippy::too_many_arguments)]
    fn update_all_fields(
        &mut self,
        py: Python<'_>,
        now: Option<&Bound<'_, PyAny>>,
        file_name: Option<String>,
        file_path: Option<String>,
        merge_fields: Option<BTreeMap<String, String>>,
        included_text: Option<BTreeMap<String, String>>,
        merge_record_number: Option<u32>,
        merge_sequence_number: Option<u32>,
    ) -> PyResult<Py<PyFieldsUpdateReport>> {
        self.inner
            .refuse_under_tracked_changes("Document.update_all_fields")
            .map_err(|error| docx_to_pyerr(py, error))?;
        // Read field by field: the abi3 build has no datetime accessors, and
        // the wall-clock values are used as given.
        let now = now
            .map(|now| {
                Ok::<_, PyErr>(oxoffice_docx::FieldDateTime {
                    year: now.getattr("year")?.extract()?,
                    month: now.getattr("month")?.extract()?,
                    day: now.getattr("day")?.extract()?,
                    hour: now.getattr("hour")?.extract()?,
                    minute: now.getattr("minute")?.extract()?,
                    second: now.getattr("second")?.extract()?,
                })
            })
            .transpose()?;
        let context = oxoffice_docx::FieldEvaluationContext {
            now,
            file_name,
            file_path,
            merge_fields: merge_fields.unwrap_or_default(),
            included_text: included_text.unwrap_or_default(),
            merge_record_number,
            merge_sequence_number,
        };
        let mut candidate = self.inner.clone_for_staging();
        let report = py
            .detach(|| candidate.update_all_fields(&context))
            .map_err(|error| docx_to_pyerr(py, error))?;

        // Every returned object, including nested outcomes and tuples, exists
        // before publishing. Returning this owned Py object needs no allocation.
        let json_loads = py.import("json")?.getattr("loads")?;
        let evaluations = report
            .evaluations
            .iter()
            .map(|evaluation| {
                let outcome = json_loads
                    .call1((evaluation.to_json_value()["outcome"].to_string(),))?
                    .cast_into::<PyDict>()?
                    .unbind();
                Py::new(
                    py,
                    PyFieldEvaluation {
                        field_index: evaluation.field_index,
                        instruction: evaluation.instruction.clone(),
                        cached_result: evaluation.cached_result.clone(),
                        outcome,
                    },
                )
            })
            .collect::<PyResult<Vec<_>>>()?;
        let evaluations = PyTuple::new(py, evaluations)?.unbind();
        let diagnostics = PyTuple::new(py, &report.diagnostics)?.unbind();
        let layout = Py::new(
            py,
            PyLayoutBackedFieldUpdateReport {
                page_fields: report.layout.page_fields,
                num_pages_fields: report.layout.num_pages_fields,
                page_reference_fields: report.layout.page_reference_fields,
                section_fields: report.layout.section_fields,
                section_pages_fields: report.layout.section_pages_fields,
                diagnostics: report.layout.diagnostics,
            },
        )?;
        let result = Py::new(
            py,
            PyFieldsUpdateReport {
                ordinary_updated: report.ordinary_updated,
                layout,
                evaluations,
                diagnostics,
                total_updated: report.total_updated,
                saved_cache_scope: report.saved_cache_scope.to_owned(),
            },
        )?;
        self.publish_api_candidate(py, candidate, "Document.update_all_fields")?;

        Ok(result)
    }

    /// Lays the document out and rewrites the cached numbers of the ``PAGE`` and ``PAGEREF`` fields it can place (and
    /// the other layout-backed fields), returning how many caches changed. Header and footer ``PAGE`` and
    /// ``NUMPAGES`` caches stay as stored; use ``update_layout_backed_fields`` for per-kind counts. Under
    /// ``track_changes`` it raises ``DocxError``.
    fn update_page_fields(&mut self, py: Python<'_>) -> PyResult<usize> {
        self.inner
            .refuse_under_tracked_changes("Document.update_page_fields")
            .map_err(|error| docx_to_pyerr(py, error))?;
        let mut candidate = self.inner.clone_for_staging();
        let updated = py
            .detach(|| candidate.update_page_fields())
            .map_err(|error| docx_to_pyerr(py, error))?;
        if updated != 0 {
            let prepared = self.prepare_word_revision(
                py,
                &candidate,
                "Document.update_page_fields",
                crate::document::WordPublication::Conservative,
            )?;
            self.commit_word_revision(prepared)?;
            self.install_inner(candidate);
        }
        Ok(updated)
    }

    /// Lays the document out and writes the caches of the page-dependent fields (``PAGE``, ``NUMPAGES``, section
    /// numbers and page counts, ``PAGEREF``), returning a ``LayoutBackedFieldUpdateReport`` with a count per kind and
    /// ``diagnostics``. As Word keeps them on save, ``PAGE`` and ``NUMPAGES`` in headers and footers are left as
    /// stored; under ``track_changes`` it raises ``DocxError``.
    fn update_layout_backed_fields(
        &mut self,
        py: Python<'_>,
    ) -> PyResult<Py<PyLayoutBackedFieldUpdateReport>> {
        self.inner
            .refuse_under_tracked_changes("Document.update_layout_backed_fields")
            .map_err(|error| docx_to_pyerr(py, error))?;
        let mut candidate = self.inner.clone_for_staging();
        let report = py
            .detach(|| candidate.update_layout_backed_fields())
            .map_err(|error| docx_to_pyerr(py, error))?;
        let changed = report.updated_count() != 0;
        let result = Py::new(
            py,
            PyLayoutBackedFieldUpdateReport {
                page_fields: report.page_fields,
                num_pages_fields: report.num_pages_fields,
                page_reference_fields: report.page_reference_fields,
                section_fields: report.section_fields,
                section_pages_fields: report.section_pages_fields,
                diagnostics: report.diagnostics,
            },
        )?;
        if changed {
            let prepared = self.prepare_word_revision(
                py,
                &candidate,
                "Document.update_layout_backed_fields",
                crate::document::WordPublication::Conservative,
            )?;
            self.commit_word_revision(prepared)?;
            self.install_inner(candidate);
        }
        Ok(result)
    }

    /// Insert a table of contents field (``TOC \o "1-N" \h``) at body index ``index`` (``0`` to the number of body
    /// blocks), preceded by a "Table of Contents" title paragraph; it holds no entries until ``rebuild_toc()`` is
    /// called, which lists the headings the document holds then, so the table may be inserted before them; with no
    /// headings yet, an empty paragraph after the title ends the field. ``max_level`` (1 to 9,
    /// default 3) is the deepest heading level listed. ``IndexError`` for an index
    /// past the end, ``ValueError`` for a ``max_level`` outside 1..9, ``DocxError`` under a tracked changes session.
    #[pyo3(signature = (index, max_level = 3))]
    fn insert_toc(&mut self, py: Python<'_>, index: usize, max_level: u32) -> PyResult<()> {
        self.inner
            .refuse_under_tracked_changes("Document.insert_toc")
            .map_err(|error| docx_to_pyerr(py, error))?;
        let mut candidate = self.inner.clone_for_staging();
        if index > candidate.content_count() {
            return Err(PyIndexError::new_err("content index out of range"));
        }
        if !(1..=9).contains(&max_level) {
            return Err(PyValueError::new_err("max_level must be between 1 and 9"));
        }
        candidate
            .insert_toc(index, max_level)
            .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = self.prepare_word_revision(
            py,
            &candidate,
            "Document.insert_toc",
            crate::document::WordPublication::Conservative,
        )?;
        self.commit_word_revision(prepared)?;
        self.install_inner(candidate);
        Ok(())
    }

    /// The body's paragraphs, those of its block content controls too; a table's, in the body or in a control, are
    /// reached through ``tables``.
    #[getter]
    fn paragraphs(slf: Py<Self>, py: Python<'_>) -> PyResult<Py<PyParagraphCollection>> {
        slf.borrow_mut(py).ensure_word_authority(py)?;
        Py::new(py, PyParagraphCollection::new(slf))
    }

    /// The body's tables, those written in its block content controls too.
    #[getter]
    fn tables(slf: Py<Self>, py: Python<'_>) -> PyResult<Py<PyTableCollection>> {
        slf.borrow_mut(py).ensure_word_authority(py)?;
        Py::new(py, PyTableCollection::new(slf))
    }

    /// Appends a paragraph with ``text`` at the end of the body and returns the new ``Paragraph``. ``style`` is a
    /// style id or name that the document must have (``KeyError`` otherwise); ``None`` leaves the default style.
    /// Under ``track_changes`` the paragraph is written as an insertion.
    #[pyo3(signature = (text = "", style = None))]
    fn add_paragraph(
        slf: Py<Self>,
        py: Python<'_>,
        text: &str,
        style: Option<&str>,
    ) -> PyResult<Py<PyParagraph>> {
        Self::append_paragraph_candidate(slf, py, text, style, false)
    }

    /// Appends a heading paragraph with ``text`` at the end of the body and returns the new ``Paragraph``. ``level``
    /// runs from 0 to 9, else ``ValueError``: level 0 uses the ``Title`` style, any other level uses ``HeadingN``.
    /// Under ``track_changes`` the paragraph is written as an insertion.
    #[pyo3(signature = (text = "", level = 1))]
    fn add_heading(
        slf: Py<Self>,
        py: Python<'_>,
        text: &str,
        #[pyo3(from_py_with = checked_heading_level)] level: i64,
    ) -> PyResult<Py<PyParagraph>> {
        if !(0..=9).contains(&level) {
            return Err(PyValueError::new_err(
                "heading level must be from 0 through 9",
            ));
        }
        let style = if level == 0 {
            "Title".to_owned()
        } else {
            format!("Heading{level}")
        };
        Self::append_paragraph_candidate(slf, py, text, Some(&style), false)
    }

    /// Appends a paragraph holding only a page break at the end of the body and returns it. Under ``track_changes``
    /// it is written as an insertion.
    fn add_page_break(slf: Py<Self>, py: Python<'_>) -> PyResult<Py<PyParagraph>> {
        Self::append_paragraph_candidate(slf, py, "", None, true)
    }

    /// Always raises ``NotImplementedError``: it exists only so that python-docx code gets a pointer to
    /// ``document.insert_section(len(document.sections))`` followed by ``update_section(index, break_type=...)``.
    #[pyo3(signature = (start_type = None))]
    fn add_section(&self, start_type: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let _ = start_type;
        Err(pyo3::exceptions::PyNotImplementedError::new_err(
            "use document.insert_section(len(document.sections)) and document.update_section(index, break_type=...); existing native insertion copies geometry only",
        ))
    }

    /// Appends a table of ``rows`` by ``cols`` empty cells at the end of the body and returns the ``Table``.
    /// ``style`` is a style id or name the document must have (``KeyError`` otherwise). Under ``track_changes`` the
    /// table is written as an insertion.
    #[pyo3(signature = (rows, cols, style = None))]
    fn add_table(
        slf: Py<Self>,
        py: Python<'_>,
        rows: usize,
        cols: usize,
        style: Option<&str>,
    ) -> PyResult<Py<PyTable>> {
        let mut document = slf.borrow_mut(py);
        let index = document.inner.table_count();
        document.refuse_unsavable_body_edit(py)?;
        // A style may add its definition, so only a plain table splices.
        let slot = document.inner.content_count();
        if style.is_none() {
            let mut appended = oxoffice_docx::Document::detached_table(rows, cols);
            // Under a session, the table placed is written as inserted.
            let tracked = document.inner.tracks_changes();
            if tracked {
                let oxoffice_docx_oxml::BodyContent::Table(marked) = document
                    .tracked_inserted_block(
                        py,
                        oxoffice_docx_oxml::BodyContent::Table(Box::new(appended)),
                        slot,
                        true,
                    )?
                else {
                    unreachable!("a table is marked as a table")
                };
                appended = *marked;
            }
            if let Ok((xml, snapshots)) = document.inner.detached_table_owner_snapshots(&appended)
                && let Some(plan) = document.plan_body_splice(
                    py,
                    BodySplice {
                        slot,
                        removed: 0,
                        inserted: Some(SplicedBodyItem::Table(xml, snapshots)),
                    },
                )?
            {
                // Every fallible step precedes the in-place native append.
                let publication = crate::document::WordPublication::AppendBody;
                let prepared =
                    document.prepare_body_splice(plan, "Document.add_table", &publication)?;
                let path = document
                    .revisions
                    .capture_prepared(&prepared.revision, smallvec![PathSeg::Body(index)])
                    .map_err(revision_to_pyerr)?;
                let result = Py::new(
                    py,
                    PyTable::new(slf.clone_ref(py), path)
                        .bind_prepared_splice(&document, &prepared)?,
                )?;
                let savable = document.inner.unsavable_body_edit().is_none();
                match tracked {
                    true => document.inner.insert_body_block(
                        slot,
                        oxoffice_docx_oxml::BodyContent::Table(Box::new(appended)),
                    ),
                    false => {
                        document.inner.add_table(rows, cols);
                    }
                }
                debug_assert_eq!(prepared.plan.table, index);
                document.commit_body_splice(prepared, &publication)?;
                document
                    .inner
                    .keep_body_savable_after_typed_insert(slot, savable);
                return Ok(result);
            }
        }
        let mut candidate = document.inner.clone_for_staging();
        let style = style
            .map(|value| crate::table::checked_table_style(py, &mut candidate, value))
            .transpose()?;
        let mut table = candidate.add_table(rows, cols);
        if let Some(style) = style {
            table.set_style(&style);
        }
        candidate
            .mark_inserted_body_blocks(slot, 1)
            .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = document.prepare_word_revision(
            py,
            &candidate,
            "Document.add_table",
            crate::document::WordPublication::AppendBody,
        )?;
        let path = document
            .revisions
            .capture_prepared(&prepared.revision, smallvec![PathSeg::Body(index)])
            .map_err(revision_to_pyerr)?;
        let result = Py::new(
            py,
            PyTable::new(slf.clone_ref(py), path)
                .bind_prepared(py, &document, &prepared, &candidate, None)?,
        )?;
        document.commit_word_revision(prepared)?;
        document.install_inner(candidate);
        Ok(result)
    }

    /// Remove the direct body item at ``index``.
    ///
    /// A bookmark start written between blocks belongs to the block after it (Google Docs writes a heading's bookmark
    /// so): the starts just before the item whose bookmark ends inside it, or in the bookmark ends written just after
    /// it, go too, with those ends and the ends just after it that close a bookmark started inside it; each start
    /// that goes moves the later items back by one more index.
    ///
    /// A comment the item covers whole goes with its replies. A removal that would cut a comment in part raises
    /// ``DocxError`` and changes nothing: move the thread first. Removing a picture also removes its image part once
    /// nothing else uses it.
    ///
    /// Under a tracked changes session the item stays, written as removed (Word's deletion): it keeps its index and
    /// reads as its accepted text, ``""`` for a paragraph, until the revisions are resolved. Bookmark markers written
    /// between blocks stay. A block holding a revision, its own session's included, a section break or a content
    /// control is refused.
    fn remove_content(&mut self, py: Python<'_>, index: usize) -> PyResult<bool> {
        // Under a session, the block stays, marked removed.
        if self.inner.tracks_changes() {
            if index >= self.inner.content_count() {
                return Ok(false);
            }
            self.remove_body_blocks_tracked(py, index, index + 1, "Document.remove_content")?;
            return Ok(true);
        }
        // A paragraph that ends a section is not removable in place: its
        // removal merges two sections, which the kept section owners would
        // not follow.
        if self.inner.plain_direct_paragraph(index)
            && self.inner.plain_removable_paragraph(index)
            && self.inner.block_insertion_index(index) == index
            && let Some((range, revision)) = self.prepare_tail_body_removal(index)?
        {
            #[cfg(debug_assertions)]
            let before = (self.inner.clone_for_staging(), self.owners.clone());
            let removed = py
                .detach(|| self.inner.try_remove_content(index))
                .map_err(|error| docx_to_pyerr(py, error))?;
            if removed {
                self.commit_tail_body_removal(index, range, revision)?;
                // A run born locally sits after the owners of later blocks,
                // so the inventory is compared in any order.
                #[cfg(debug_assertions)]
                {
                    self.assert_word_inventory_rebuilds(false);
                    assert_kept_owners_name_their_elements(
                        (&before.0, &before.1),
                        (&self.inner, &self.owners),
                        None,
                    );
                }
            }
            return Ok(removed);
        }
        // The block and the markers it owns, removed in place and published
        // as a splice of their owners alone.
        if self
            .remove_body_blocks_local(py, index, index + 1, "Document.remove_content")?
            .is_some()
        {
            return Ok(true);
        }
        if let Some(plan) = self.plan_body_splice(
            py,
            BodySplice {
                slot: index,
                removed: 1,
                inserted: None,
            },
        )? {
            let publication = crate::document::WordPublication::BodySplice;
            let prepared =
                self.prepare_body_splice(plan, "Document.remove_content", &publication)?;
            let removed = py
                .detach(|| self.inner.try_remove_content(index))
                .map_err(|error| docx_to_pyerr(py, error))?;
            if removed {
                self.commit_body_splice(prepared, &publication)?;
            }
            return Ok(removed);
        }
        let mut candidate = self.inner.clone_for_staging();
        let removed = py
            .detach(|| candidate.try_remove_content(index))
            .map_err(|error| docx_to_pyerr(py, error))?;
        if removed {
            let prepared = self.prepare_word_revision(
                py,
                &candidate,
                "Document.remove_content",
                crate::document::WordPublication::Conservative,
            )?;
            self.commit_word_revision(prepared)?;
            self.install_inner(candidate);
        }
        Ok(removed)
    }

    /// Remove the direct body items ``start`` to ``end`` (excluded) and return how many items went.
    ///
    /// A bookmark start written between blocks belongs to the block after it (Google Docs writes a heading's bookmark
    /// so): the starts just before ``start`` whose bookmark ends inside the range, or in the bookmark ends written
    /// just after it, go too, with those ends and the ends just after it that close a bookmark started inside it; all
    /// count in the result.
    ///
    /// A comment the range covers whole goes with its replies; one it would cut in part raises ``DocxError`` and
    /// changes nothing. A reversed range or one outside the body raises ``DocxError``; an empty range removes
    /// nothing and returns 0. Removing a picture also removes its image part once nothing else uses it. One call
    /// takes the whole range in one edit, so prefer it to a loop of ``remove_content`` calls.
    ///
    /// Under a tracked changes session the item stays, written as removed (Word's deletion): it keeps its index and
    /// reads as its accepted text, ``""`` for a paragraph, until the revisions are resolved. Bookmark markers written
    /// between blocks stay. A block holding a revision, its own session's included, a section break or a content
    /// control is refused.
    fn remove_content_range(
        &mut self,
        py: Python<'_>,
        start: usize,
        end: usize,
    ) -> PyResult<usize> {
        let len = self.inner.content_count();
        if start > end || end > len {
            return Err(docx_to_pyerr(
                py,
                oxoffice_docx::Error::Other("content range is reversed or out of range".to_owned()),
            ));
        }
        if start == end {
            return Ok(0);
        }
        // Under a session, the blocks stay, marked removed.
        if self.inner.tracks_changes() {
            self.remove_body_blocks_tracked(py, start, end, "Document.remove_content_range")?;
            return Ok(end - start);
        }
        if let Some(removed) =
            self.remove_body_blocks_local(py, start, end, "Document.remove_content_range")?
        {
            return Ok(removed);
        }
        if let Some(plan) = self.plan_body_splice(
            py,
            BodySplice {
                slot: start,
                removed: end - start,
                inserted: None,
            },
        )? {
            let publication = crate::document::WordPublication::BodySplice;
            let prepared =
                self.prepare_body_splice(plan, "Document.remove_content_range", &publication)?;
            let removed = py
                .detach(|| self.inner.remove_content_range(start, end))
                .map_err(|error| docx_to_pyerr(py, error))?;
            self.commit_body_splice(prepared, &publication)?;
            return Ok(removed);
        }
        let mut candidate = self.inner.clone_for_staging();
        let removed = py
            .detach(|| candidate.remove_content_range(start, end))
            .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = self.prepare_word_revision(
            py,
            &candidate,
            "Document.remove_content_range",
            crate::document::WordPublication::Conservative,
        )?;
        self.commit_word_revision(prepared)?;
        self.install_inner(candidate);
        Ok(removed)
    }

    /// The direct body index of a direct body block. Any other block (in a block content control, a cell, another
    /// story) has none, so ``ValueError``: pass the handle itself to the location calls.
    ///
    /// A ``str`` is taken as text: the index of the first top-level block that ``find_content_indices`` finds for it,
    /// ``ValueError`` when there is none.
    fn find_content_index(
        slf: Py<Self>,
        py: Python<'_>,
        content: &Bound<'_, PyAny>,
    ) -> PyResult<usize> {
        if let Ok(text) = content.extract::<String>() {
            return slf
                .borrow(py)
                .inner
                .find_content_index(&text)
                .ok_or_else(|| PyValueError::new_err("text was not found in body content"));
        }
        Self::direct_content_index(&slf, py, content, "content")
    }

    /// Returns the body indices (tables count as blocks) of every top-level paragraph whose text contains ``text``,
    /// matching case, as a tuple, empty when none. It does not search inside tables. The entries of a table of contents
    /// (a ``TOC`` field's paragraphs, the ``TOC 1``... styles) are left out, so a heading's text finds the heading and
    /// not its entry; a block content control that holds a table of contents is found by its other paragraphs.
    fn find_content_indices<'py>(
        &self,
        py: Python<'py>,
        text: &str,
    ) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.inner.find_content_indices(text))
    }

    /// Insert a paragraph before the direct body item at ``index``.
    ///
    /// A bookmark start written between blocks belongs to the block after it (Google Docs writes a heading's bookmark
    /// so): the paragraph goes before those starts, at the index of the first one.
    #[pyo3(signature = (index, text, style = None))]
    pub(crate) fn insert_paragraph(
        slf: Py<Self>,
        py: Python<'_>,
        index: usize,
        text: &str,
        style: Option<&str>,
    ) -> PyResult<Py<PyParagraph>> {
        let result = {
            let mut document = slf.borrow_mut(py);
            if index > document.inner.content_count() {
                return Err(PyIndexError::new_err("content index out of range"));
            }
            // The paragraph goes before the bookmark starts that lead the
            // block at `index`, as the native insertion places it.
            let index = document.inner.block_insertion_index(index);
            let style = style
                .map(|value| {
                    style_id_of_type(&document.inner, value, oxoffice_docx::StyleType::Paragraph)
                })
                .transpose()?;
            document.refuse_non_xml_paragraph_text(py, text)?;
            document.refuse_unsavable_body_edit(py)?;
            // The same edit builds the paragraph read for the inventory and
            // the paragraph placed.
            let edit = |paragraph: &mut oxoffice_docx::Paragraph<'_>| {
                if let Some(style) = &style {
                    paragraph.set_style(style);
                }
            };
            let mut inserted = oxoffice_docx::Document::detached_text_paragraph(text);
            edit(&mut oxoffice_docx::Paragraph::detached(&mut inserted));
            // Under a session, the paragraph placed is written as inserted,
            // after the mark before it, whose refusals come before any id is
            // taken.
            let tracked = document.inner.tracks_changes();
            let mark = match tracked {
                true => document.mark_before_paragraph(py, index)?,
                false => None,
            };
            if tracked {
                let last = index == document.inner.content_count();
                let oxoffice_docx_oxml::BodyContent::Paragraph(marked) = document
                    .tracked_inserted_block(
                        py,
                        oxoffice_docx_oxml::BodyContent::Paragraph(Box::new(inserted)),
                        index,
                        last,
                    )?
                else {
                    unreachable!("a paragraph is marked as a paragraph")
                };
                inserted = *marked;
            }
            let place = |document: &mut oxoffice_docx::Document| match tracked {
                true => document.insert_body_block(
                    index,
                    oxoffice_docx_oxml::BodyContent::Paragraph(Box::new(inserted.clone())),
                ),
                false => edit(&mut document.insert_paragraph(index, text)),
            };
            let splice = match tracked {
                true => document.inner.inserted_body_paragraph_facts(&inserted),
                false => document.inner.direct_body_paragraph_facts(&inserted),
            };
            if let Ok(Some(facts)) = splice
                && let Some(plan) = document.plan_body_splice(
                    py,
                    BodySplice {
                        slot: index,
                        removed: 0,
                        inserted: Some(SplicedBodyItem::Paragraph(facts.0, facts.1)),
                    },
                )?
            {
                // Every fallible step precedes the in-place native insertion.
                let publication = crate::document::WordPublication::BodySplice;
                let prepared = document.prepare_body_splice(
                    plan,
                    "Document.insert_paragraph",
                    &publication,
                )?;
                let path = document
                    .revisions
                    .capture_prepared(
                        &prepared.revision,
                        smallvec![PathSeg::Body(0), PathSeg::Para(prepared.plan.paragraph)],
                    )
                    .map_err(revision_to_pyerr)?;
                let result = Py::new(
                    py,
                    PyParagraph::new(slf.clone_ref(py), path)
                        .bind_prepared_splice(&document, &prepared)?,
                )?;
                let savable = document.inner.unsavable_body_edit().is_none();
                place(&mut document.inner);
                debug_assert_eq!(
                    document.inner.paragraph_index_of_content(index),
                    Some(prepared.plan.paragraph)
                );
                document.commit_body_splice(prepared, &publication)?;
                document
                    .inner
                    .keep_body_savable_after_typed_insert(index, savable);
                document.place_mark_before(mark);
                return Ok(result);
            }
            let mut candidate = document.inner.clone_for_staging();
            place(&mut candidate);
            let paragraph = candidate
                .paragraph_index_of_content(index)
                .expect("an inserted body paragraph has a paragraph index");
            let prepared = document.prepare_word_revision(
                py,
                &candidate,
                "Document.insert_paragraph",
                crate::document::WordPublication::Conservative,
            )?;
            let path = document
                .revisions
                .capture_prepared(
                    &prepared.revision,
                    smallvec![PathSeg::Body(0), PathSeg::Para(paragraph)],
                )
                .map_err(revision_to_pyerr)?;
            let result = Py::new(
                py,
                PyParagraph::new(slf.clone_ref(py), path)
                    .bind_prepared(py, &document, &prepared, &candidate, None)?,
            )?;
            document.commit_word_revision(prepared)?;
            document.install_inner(candidate);
            document.place_mark_before(mark);
            result
        };
        Ok(result)
    }

    /// Insert a table before the direct body item at ``index``.
    ///
    /// A bookmark start written between blocks belongs to the block after it (Google Docs writes a heading's bookmark
    /// so): the table goes before those starts, at the index of the first one.
    #[pyo3(signature = (index, rows, cols))]
    fn insert_table(
        slf: Py<Self>,
        py: Python<'_>,
        index: usize,
        rows: usize,
        cols: usize,
    ) -> PyResult<Py<PyTable>> {
        let result = {
            let mut document = slf.borrow_mut(py);
            if index > document.inner.content_count() {
                return Err(PyIndexError::new_err("content index out of range"));
            }
            // The table goes before the bookmark starts that lead the block
            // at `index`, as the native insertion places it.
            let index = document.inner.block_insertion_index(index);
            document.refuse_unsavable_body_edit(py)?;
            let mut inserted = oxoffice_docx::Document::detached_table(rows, cols);
            // Under a session, the table placed is written as inserted.
            let tracked = document.inner.tracks_changes();
            if tracked {
                let oxoffice_docx_oxml::BodyContent::Table(marked) = document
                    .tracked_inserted_block(
                        py,
                        oxoffice_docx_oxml::BodyContent::Table(Box::new(inserted)),
                        index,
                        false,
                    )?
                else {
                    unreachable!("a table is marked as a table")
                };
                inserted = *marked;
            }
            let place = |document: &mut oxoffice_docx::Document| match tracked {
                true => document.insert_body_block(
                    index,
                    oxoffice_docx_oxml::BodyContent::Table(Box::new(inserted.clone())),
                ),
                false => {
                    document.insert_table(index, rows, cols);
                }
            };
            if let Ok((xml, snapshots)) = document.inner.detached_table_owner_snapshots(&inserted)
                && let Some(plan) = document.plan_body_splice(
                    py,
                    BodySplice {
                        slot: index,
                        removed: 0,
                        inserted: Some(SplicedBodyItem::Table(xml, snapshots)),
                    },
                )?
            {
                // Every fallible step precedes the in-place native insertion.
                let publication = crate::document::WordPublication::BodySplice;
                let prepared =
                    document.prepare_body_splice(plan, "Document.insert_table", &publication)?;
                let path = document
                    .revisions
                    .capture_prepared(
                        &prepared.revision,
                        smallvec![PathSeg::Body(prepared.plan.table)],
                    )
                    .map_err(revision_to_pyerr)?;
                let result = Py::new(
                    py,
                    PyTable::new(slf.clone_ref(py), path)
                        .bind_prepared_splice(&document, &prepared)?,
                )?;
                let savable = document.inner.unsavable_body_edit().is_none();
                place(&mut document.inner);
                debug_assert_eq!(
                    document.inner.content_index_of_table(prepared.plan.table),
                    Some(index)
                );
                document.commit_body_splice(prepared, &publication)?;
                document
                    .inner
                    .keep_body_savable_after_typed_insert(index, savable);
                return Ok(result);
            }
            let mut candidate = document.inner.clone_for_staging();
            place(&mut candidate);
            // Preserve the direct body table ordinal while capturing its physical owner.
            let table = (0..candidate.table_count())
                .find(|table| candidate.content_index_of_table(*table) == Some(index))
                .expect("an inserted body table has a table index");
            let prepared = document.prepare_word_revision(
                py,
                &candidate,
                "Document.insert_table",
                crate::document::WordPublication::Conservative,
            )?;
            let path = document
                .revisions
                .capture_prepared(&prepared.revision, smallvec![PathSeg::Body(table)])
                .map_err(revision_to_pyerr)?;
            let result = Py::new(
                py,
                PyTable::new(slf.clone_ref(py), path)
                    .bind_prepared(py, &document, &prepared, &candidate, None)?,
            )?;
            document.commit_word_revision(prepared)?;
            document.install_inner(candidate);
            result
        };
        Ok(result)
    }

    /// Remove the block at ``index`` (a direct body index, or any location form) and return it as a fragment.
    ///
    /// A bookmark start written between blocks belongs to the block after it (Google Docs writes a heading's bookmark
    /// so): the starts just before the item whose bookmark ends inside it, or in the bookmark ends written just after
    /// it (a bookmark around a whole table), go too, with those ends, in the fragment. ``insert_content`` writes them
    /// back around the item.
    ///
    /// Content that carries a comment raises ``DocxError`` and changes nothing: fragments do not own comment
    /// threads. The fragment keeps the bytes of a picture it holds, so ``insert_content`` writes the image part back.
    ///
    /// Under a tracked changes session, ``index`` must be a direct body index: the block stays, written as removed,
    /// as for ``remove_content``, and the fragment holds it as it was.
    fn pop_content(
        slf: Py<Self>,
        py: Python<'_>,
        index: &Bound<'_, PyAny>,
    ) -> PyResult<Py<PyContentFragment>> {
        // Under a session, a body block named by its index stays, marked
        // removed; its fragment is the block as it was.
        if slf.borrow(py).inner.tracks_changes() {
            if index.is_instance_of::<PyBool>() || !index.is_instance_of::<pyo3::types::PyInt>() {
                return Err(docx_to_pyerr(
                    py,
                    oxoffice_docx::Error::Other(
                        "pop_content of a handle or a location is not recorded as a tracked change yet; pass its body index"
                            .to_owned(),
                    ),
                ));
            }
            let index = body_index_argument(index, "index must be an int")?;
            let mut document = slf.borrow_mut(py);
            if index >= document.inner.content_count() {
                return Err(PyIndexError::new_err("content index out of range"));
            }
            let fragment = document
                .inner
                .body_block_fragment(index, index..index + 1)
                .map_err(|error| docx_to_pyerr(py, error))?;
            document.remove_body_blocks_tracked(py, index, index + 1, "Document.pop_content")?;
            drop(document);
            return Py::new(py, PyContentFragment { inner: fragment });
        }
        // A direct body item is taken in place when the splice of its
        // owners publishes it; any other item, or a refusal, stages.
        let location = if let Ok(item) = index.cast::<PyStoryItem>() {
            let location = slf.borrow(py).native_location(py, &item.borrow())?;
            // Only the item that is the block at its slot: a field, a
            // drawing or a paragraph inside a block control names the slot
            // of the block that holds it.
            let slot = item.borrow().direct_body_index.filter(|slot| {
                location.story().kind() == oxoffice_docx::StoryKind::Body
                    && location.index_path().len() == 1
                    && slf
                        .borrow(py)
                        .is_body_block_item(*slot, location.index_path()[0])
            });
            if let Some(slot) = slot
                && let Some(fragment) =
                    slf.borrow_mut(py)
                        .pop_body_block_local(py, slot, Some(&location))?
            {
                return Py::new(py, PyContentFragment { inner: fragment });
            }
            location
        } else if index.is_instance_of::<PyBool>() || !index.is_instance_of::<pyo3::types::PyInt>()
        {
            Self::location_argument(&slf, py, index, "index")?
        } else {
            let index = body_index_argument(
                index,
                "index must be an int, a Paragraph or Table, a StoryItem or a ContentLocation",
            )?;
            if index < slf.borrow(py).inner.content_count()
                && let Some(fragment) = slf.borrow_mut(py).pop_body_block_local(py, index, None)?
            {
                return Py::new(py, PyContentFragment { inner: fragment });
            }
            let location = slf.borrow(py).body_location(py, index)?;
            if index == slf.borrow(py).inner.content_count() {
                return Err(PyIndexError::new_err("content index out of range"));
            }
            location
        };
        let mut document = slf.borrow_mut(py);
        let mut candidate = document.inner.clone_for_staging();
        let fragment = candidate
            .remove_content_at(&location)
            .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = document.prepare_word_revision(
            py,
            &candidate,
            "Document.pop_content",
            crate::document::WordPublication::Conservative,
        )?;
        let result = Py::new(py, PyContentFragment { inner: fragment })?;
        document.commit_word_revision(prepared)?;
        document.install_inner(candidate);
        Ok(result)
    }

    /// Insert a fragment, with the bookmark markers it carries.
    ///
    /// An identity the document already holds takes a fresh value (a bookmark id or name, whose REF fields in the
    /// fragment follow; a control or drawing id), and a note reference whose note another reference shows gets a copy
    /// of the note; the rest is kept, so a cut and paste changes nothing and the same fragment can be inserted twice.
    /// A fragment holding a lone bookmark start, whose end it does not hold, keeps its id: inserted where that
    /// bookmark is whole, it is refused and changes nothing.
    fn insert_content(
        slf: Py<Self>,
        py: Python<'_>,
        destination: &Bound<'_, PyAny>,
        fragment: PyRef<'_, PyContentFragment>,
    ) -> PyResult<()> {
        if !slf.borrow(py).inner.tracks_changes()
            && let Some(dest_slot) = Self::direct_body_slot_argument(&slf, py, destination, true)?
        {
            let fragment_owned = fragment.inner.clone();
            if slf
                .borrow_mut(py)
                .publish_blocks_edited_in_place(
                    py,
                    "Document.insert_content",
                    crate::document::paragraph_in_place::BlockRetention::Spliced,
                    move |document| {
                        document.insert_body_fragment_in_place(dest_slot, fragment_owned)
                    },
                )?
                .is_some()
            {
                return Ok(());
            }
        }
        // A story item or a handle names the boundary before its block, a
        // story its end.
        let location = Self::location_argument(&slf, py, destination, "destination")?;
        let fragment = fragment.inner.clone();
        let mut document = slf.borrow_mut(py);
        let mut candidate = document.inner.clone_for_staging();
        candidate
            .insert_content(&location, fragment)
            .map_err(|error| docx_to_pyerr(py, error))?;
        candidate
            .mark_body_insertion_since(&document.inner)
            .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = document.prepare_word_revision(
            py,
            &candidate,
            "Document.insert_content",
            crate::document::WordPublication::Conservative,
        )?;
        document.commit_word_revision(prepared)?;
        document.install_inner(candidate);
        Ok(())
    }

    /// Copy the block at ``source`` before the block at ``destination``, or at an end. A block holding only part of a
    /// complex field is refused.
    ///
    /// The copy keeps the formatting, fields and bookmarks; a copied bookmark is renamed ``MailMerge1``,
    /// ``MailMerge2`` and so on. The comments anchored in the block are copied with it, replies included, under new
    /// ids. A comment whose range is only partly in the block is copied with its range cut to the block; a comment
    /// that is only a reference mark stays one.
    fn clone_content(
        slf: Py<Self>,
        py: Python<'_>,
        source: &Bound<'_, PyAny>,
        destination: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        if !slf.borrow(py).inner.tracks_changes()
            && let Some(from_slot) = Self::direct_body_slot_argument(&slf, py, source, false)?
            && let Some(to_slot) = Self::direct_body_slot_argument(&slf, py, destination, true)?
            && slf
                .borrow_mut(py)
                .publish_blocks_edited_in_place(
                    py,
                    "Document.clone_content",
                    crate::document::paragraph_in_place::BlockRetention::Spliced,
                    move |document| document.clone_body_block_in_place(from_slot, to_slot),
                )?
                .is_some()
        {
            return Ok(());
        }
        let source = Self::location_argument(&slf, py, source, "source")?;
        let destination = Self::location_argument(&slf, py, destination, "destination")?;
        let mut document = slf.borrow_mut(py);
        let mut candidate = document.inner.clone_for_staging();
        candidate
            .clone_content(&source, &destination)
            .map_err(|error| docx_to_pyerr(py, error))?;
        candidate
            .mark_body_insertion_since(&document.inner)
            .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = document.prepare_word_revision(
            py,
            &candidate,
            "Document.clone_content",
            crate::document::WordPublication::Conservative,
        )?;
        document.commit_word_revision(prepared)?;
        document.install_inner(candidate);
        Ok(())
    }

    /// Move the block at ``source`` within its story, into or out of a block content control too. A block holding
    /// only part of a complex field is refused, and so is the only block of a control, header, note or text box.
    ///
    /// ``destination`` is counted before the move: moving the second of ``A B C D E`` to index 3 gives ``A C B D E``.
    /// The bookmark starts written between blocks whose bookmark ends inside the block move with it.
    ///
    /// Under a tracked changes session, a body paragraph is moved as Word tracks a move: the source stays as moved
    /// from, the copy goes in as moved to, each side in a range named alike, and one revision id resolves both.
    /// Refused there: a block outside the body or inside another, a move to the body's end, a table, a content
    /// control, a section break, the body's last paragraph, and a block that holds a revision, declares namespaces of
    /// its own, or holds a bookmark, a comment, a note reference or a drawing.
    fn move_content(
        slf: Py<Self>,
        py: Python<'_>,
        source: &Bound<'_, PyAny>,
        destination: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        if !slf.borrow(py).inner.tracks_changes()
            && let Some(from_slot) = Self::direct_body_slot_argument(&slf, py, source, false)?
            && let Some(to_slot) = Self::direct_body_slot_argument(&slf, py, destination, true)?
            && slf
                .borrow_mut(py)
                .publish_body_block_move(py, from_slot, to_slot, "Document.move_content")?
                .is_some()
        {
            return Ok(());
        }
        let source = Self::location_argument(&slf, py, source, "source")?;
        let destination = Self::location_argument(&slf, py, destination, "destination")?;
        let mut document = slf.borrow_mut(py);
        let mut candidate = document.inner.clone_for_staging();
        // Under a session, the move is written as Word writes one.
        match candidate.tracks_changes() {
            true => candidate.move_content_tracked(&source, &destination),
            false => candidate.move_content(&source, &destination),
        }
        .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = document.prepare_word_revision(
            py,
            &candidate,
            "Document.move_content",
            crate::document::WordPublication::Conservative,
        )?;
        document.commit_word_revision(prepared)?;
        document.install_inner(candidate);
        Ok(())
    }

    /// The font table as a tuple of ``FontDefinition`` (``name``, ``alternate_name``, ``family``, ``pitch``,
    /// ``embedded_fonts``), a snapshot taken at each access; the index of a record is what ``embed_font_at`` takes.
    /// A font table can hold two records of one name: the calls that take a name refuse it with ``DocxError``, so
    /// use the ``_at`` calls with the index.
    #[getter]
    fn fonts(&self, py: Python<'_>) -> PyResult<Py<PyTuple>> {
        let fonts = self.inner.try_fonts().map_err(|e| docx_to_pyerr(py, e))?;
        let mut snapshots = Vec::new();
        snapshots.try_reserve_exact(fonts.len()).map_err(|_| {
            pyo3::exceptions::PyMemoryError::new_err("font listing allocation failed")
        })?;
        for font in fonts {
            snapshots.push(PyFontDefinition::snapshot(py, font)?);
        }
        Ok(PyTuple::new(py, snapshots)?.unbind())
    }
    /// Adds a font record to the font table, or replaces the record of the same name with the given
    /// ``FontDefinition`` (its embedded faces are kept, its other fields come from the new definition). Returns
    /// ``None``. ``DocxError`` when ``family`` or ``pitch`` is not one of the values listed on ``FontDefinition``, or
    /// when the name matches several records (``set_font_at`` then addresses one).
    fn set_font(&mut self, py: Python<'_>, font: PyRef<'_, PyFontDefinition>) -> PyResult<()> {
        let native = descriptive_font(py, &font, "set_font")?;
        self.inner
            .set_font(native)
            .map_err(|e| docx_to_pyerr(py, e))
    }
    /// Replaces the font record at ``index`` of the font table with ``font``. The name must stay the record's own,
    /// else ``DocxError`` ("does not rename"); an ``index`` out of range raises ``IndexError``.
    fn set_font_at(
        &mut self,
        py: Python<'_>,
        index: usize,
        font: PyRef<'_, PyFontDefinition>,
    ) -> PyResult<()> {
        let native = descriptive_font(py, &font, "set_font_at")?;
        self.check_font_index(py, index)?;
        self.inner
            .set_font_at(index, native)
            .map_err(|e| docx_to_pyerr(py, e))
    }
    /// Remove the font record called ``name`` and its embedded faces from the font table; returns the removed
    /// ``FontDefinition``, or ``None`` when no record has that name. ``DocxError`` when several records carry the
    /// name: use ``remove_font_at``.
    fn remove_font(
        &mut self,
        py: Python<'_>,
        name: &str,
    ) -> PyResult<Option<Py<PyFontDefinition>>> {
        let removed = self
            .inner
            .remove_font(name)
            .map_err(|e| docx_to_pyerr(py, e))?
            .map(|font| PyFontDefinition::snapshot(py, font))
            .transpose()?;
        Ok(removed)
    }
    /// Remove the font record at the zero-based ``index`` of ``doc.fonts`` and return it as a ``FontDefinition``;
    /// ``IndexError`` when the index is out of range.
    fn remove_font_at(&mut self, py: Python<'_>, index: usize) -> PyResult<Py<PyFontDefinition>> {
        self.check_font_index(py, index)?;
        let removed = self
            .inner
            .remove_font_at(index)
            .map_err(|e| docx_to_pyerr(py, e))?;
        let removed = PyFontDefinition::snapshot(py, removed)?;
        Ok(removed)
    }
    /// Remove one embedded face of the font record called ``name``; ``kind`` is ``"regular"`` (default), ``"bold"``,
    /// ``"italic"`` or ``"bold_italic"`` (``ValueError`` otherwise). The record stays in the font table. Returns the
    /// removed ``EmbeddedFont``, or ``None`` when there was none. ``DocxError`` when several records carry the name:
    /// use ``remove_embedded_font_at``.
    #[pyo3(signature = (name, kind="regular"))]
    fn remove_embedded_font(
        &mut self,
        py: Python<'_>,
        name: &str,
        kind: &str,
    ) -> PyResult<Option<Py<PyEmbeddedFont>>> {
        let kind = checked_font_kind(kind)?;
        let removed = self
            .inner
            .remove_embedded_font(name, kind)
            .map_err(|e| docx_to_pyerr(py, e))?
            .map(|font| PyEmbeddedFont::snapshot(py, font))
            .transpose()?;
        Ok(removed)
    }
    /// Remove one embedded face of the font record at the zero-based ``index`` of ``doc.fonts``; ``kind`` is
    /// ``"regular"`` (default), ``"bold"``, ``"italic"`` or ``"bold_italic"``. Returns the removed ``EmbeddedFont``,
    /// or ``None`` when there was none; ``IndexError`` for an index out of range.
    #[pyo3(signature = (index, kind="regular"))]
    fn remove_embedded_font_at(
        &mut self,
        py: Python<'_>,
        index: usize,
        kind: &str,
    ) -> PyResult<Option<Py<PyEmbeddedFont>>> {
        let kind = checked_font_kind(kind)?;
        self.check_font_index(py, index)?;
        let removed = self
            .inner
            .remove_embedded_font_at(index, kind)
            .map_err(|e| docx_to_pyerr(py, e))?
            .map(|font| PyEmbeddedFont::snapshot(py, font))
            .transpose()?;
        Ok(removed)
    }
    /// Embed the TrueType or OpenType face ``font`` (a path, bytes or a binary file) in the font record called
    /// ``name``, creating the record when there is none, as the face ``kind`` (``"regular"``, ``"bold"``,
    /// ``"italic"`` or ``"bold_italic"``). ``license`` is required, with ``authorized=True`` and a non-empty identity
    /// (``ValueError`` otherwise); a face whose own licence forbids embedding (the ``fsType`` of its ``OS/2`` table is
    /// Restricted License or bitmap embedding only, as Word reads it) raises ``DocxError`` unless the licence has
    /// ``overrides_font_restriction=True``, for a caller who holds a separate licence. A face of the same kind is
    /// replaced, and an unsupported font raises ``DocxError``.
    /// ``font_key`` is the GUID the face is stored under, derived from the font data when omitted; one that is not a
    /// 16-byte GUID raises ``DocxError``. ``subsetted`` only writes the flag that says the font is a subset: the
    /// whole font is stored. Every handle stays valid.
    ///
    /// Embedding turns ``embed_true_type_fonts`` on. The renders of oxoffice (``to_pdf``, the page images) draw
    /// the embedded face; a font of the same name given by ``fonts=`` or ``font_dir=`` wins over it, and a document
    /// whose ``embed_true_type_fonts`` is ``False`` has its embedded faces ignored (an absent flag counts as on).
    /// All four kinds are stored, and the renders of oxoffice use the faces supplied.
    #[pyo3(signature = (name, font, kind="regular", *, license, font_key=None, subsetted=false))]
    #[allow(clippy::too_many_arguments)] // Explicit operands match the native font authoring contract.
    fn embed_font(
        &mut self,
        py: Python<'_>,
        name: &str,
        font: &Bound<'_, PyAny>,
        kind: &str,
        license: PyRef<'_, PyFontEmbeddingLicense>,
        font_key: Option<String>,
        subsetted: bool,
    ) -> PyResult<()> {
        let font = embedded_face(py, font, kind, &license, font_key, subsetted)?;
        if license.overrides_font_restriction {
            self.inner.embed_font_overriding_restriction(name, font)
        } else {
            self.inner.embed_font(name, font)
        }
        .map_err(|e| docx_to_pyerr(py, e))
    }
    /// Like ``embed_font`` but addresses the font record by its 0-based index in ``Document.fonts`` instead of its
    /// name (``IndexError`` when out of range) and never creates a record. The same ``license`` is required, a face
    /// of the same kind is replaced, and every handle stays valid.
    #[pyo3(signature = (index, font, kind="regular", *, license, font_key=None, subsetted=false))]
    #[allow(clippy::too_many_arguments)] // Explicit operands match the native font authoring contract.
    fn embed_font_at(
        &mut self,
        py: Python<'_>,
        index: usize,
        font: &Bound<'_, PyAny>,
        kind: &str,
        license: PyRef<'_, PyFontEmbeddingLicense>,
        font_key: Option<String>,
        subsetted: bool,
    ) -> PyResult<()> {
        let font = embedded_face(py, font, kind, &license, font_key, subsetted)?;
        self.check_font_index(py, index)?;
        if license.overrides_font_restriction {
            self.inner.embed_font_at_overriding_restriction(index, font)
        } else {
            self.inner.embed_font_at(index, font)
        }
        .map_err(|e| docx_to_pyerr(py, e))
    }

    /// Whether Word keeps embedding the document's TrueType fonts when it saves again (``w:embedTrueTypeFonts``):
    /// ``True``, ``False`` or ``None`` when unset.
    #[getter]
    fn embed_true_type_fonts(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        self.inner
            .embed_true_type_fonts()
            .map_err(|e| docx_to_pyerr(py, e))
    }
    #[setter]
    fn set_embed_true_type_fonts(&mut self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.inner
            .set_embed_true_type_fonts(value)
            .map_err(|e| docx_to_pyerr(py, e))
    }
    /// Whether Word also embeds common system fonts when it saves the document again (``w:embedSystemFonts``):
    /// ``True``, ``False`` or ``None`` when unset.
    #[getter]
    fn embed_system_fonts(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        self.inner
            .embed_system_fonts()
            .map_err(|e| docx_to_pyerr(py, e))
    }
    #[setter]
    fn set_embed_system_fonts(&mut self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.inner
            .set_embed_system_fonts(value)
            .map_err(|e| docx_to_pyerr(py, e))
    }
    /// Whether Word embeds only the characters in use when it saves the document again (``w:saveSubsetFonts``):
    /// ``True``, ``False``, or ``None`` when the file does not say.
    #[getter]
    fn save_subset_fonts(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        self.inner
            .save_subset_fonts()
            .map_err(|e| docx_to_pyerr(py, e))
    }
    #[setter]
    fn set_save_subset_fonts(&mut self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.inner
            .set_save_subset_fonts(value)
            .map_err(|e| docx_to_pyerr(py, e))
    }

    /// Writes Word's mail-merge setup from a ``MailMergePackageOptions`` (data source, settings, field mappings,
    /// recipients) without merging anything, replacing any setup the file already had; read it back with
    /// ``mail_merge_package()``.
    fn set_mail_merge_package(
        &mut self,
        py: Python<'_>,
        options: &Bound<'_, PyMailMergePackageOptions>,
    ) -> PyResult<()> {
        // Settings and the merge parts only: no handle reads them, so the
        // in-place edit publishes nothing and every handle stays.
        self.inner
            .set_mail_merge_package(options.borrow().inner.clone())
            .map_err(|error| docx_to_pyerr(py, error))?;
        #[cfg(debug_assertions)]
        if self.snapshot_scope.is_some() {
            self.assert_word_inventory_rebuilds(false);
        }
        Ok(())
    }

    /// The mail-merge setup stored in the document (Word's ``w:mailMerge`` settings and data source) as a
    /// ``MailMergePackageOptions``, or ``None`` when the document has none. A method, not a property.
    fn mail_merge_package(&self, py: Python<'_>) -> PyResult<Option<PyMailMergePackageOptions>> {
        Ok(self
            .inner
            .mail_merge_package()
            .map_err(|error| docx_to_pyerr(py, error))?
            .map(|inner| PyMailMergePackageOptions { inner }))
    }

    /// Remove the mail-merge package (settings and data source) from the document; returns ``True`` when there was
    /// one and ``False`` otherwise.
    fn remove_mail_merge_package(&mut self, py: Python<'_>) -> PyResult<bool> {
        // As set_mail_merge_package: settings and merge parts only.
        let removed = self
            .inner
            .remove_mail_merge_package()
            .map_err(|error| docx_to_pyerr(py, error))?;
        #[cfg(debug_assertions)]
        if self.snapshot_scope.is_some() {
            self.assert_word_inventory_rebuilds(false);
        }
        Ok(removed)
    }

    /// Read the records of the stored mail-merge package without merging: returns a ``MailMergePreparedData`` whose
    /// ``records`` are dicts (column to text) and ``diagnostics`` explain what could not be read. With
    /// ``policy="offline"`` (default) only an embedded data source is read: an external one gives an
    /// ``external_source_blocked`` diagnostic and no records, and an embedded one with field mappings or recipients
    /// gives an ``unsupported_source`` diagnostic and no records. With ``policy="caller_supplied"`` the
    /// rows you pass in ``external_records`` are returned instead. ``DocxError`` when the document has no mail-merge
    /// package or when ``external_records`` is given with the offline policy; ``ValueError`` for another ``policy``.
    #[pyo3(
        signature = (*, policy = "offline", external_records = None),
        text_signature = "($self, *, policy='offline', external_records=None)"
    )]
    fn prepare_mail_merge_data(
        &self,
        py: Python<'_>,
        policy: &str,
        external_records: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<PyMailMergePreparedData> {
        let native_policy = match policy {
            "offline" => oxoffice_docx::MailMergeSourcePolicy::Offline,
            "caller_supplied" => oxoffice_docx::MailMergeSourcePolicy::CallerSupplied,
            _ => {
                return Err(PyValueError::new_err(
                    "policy must be 'offline' or 'caller_supplied'",
                ));
            }
        };
        let prepared = if let Some(external_records) = external_records {
            require_carrier_sequence(external_records, "external_records")?;
            let probe = self
                .inner
                .prepare_mail_merge_data(native_policy, Some(&[]))
                .map_err(|error| docx_to_pyerr(py, error))?;
            if !probe.diagnostics.is_empty() {
                probe
            } else {
                let rows = copied_external_rows(py, external_records)?;
                self.inner
                    .prepare_mail_merge_data(native_policy, Some(&rows))
                    .map_err(|error| docx_to_pyerr(py, error))?
            }
        } else {
            self.inner
                .prepare_mail_merge_data(native_policy, None)
                .map_err(|error| docx_to_pyerr(py, error))?
        };
        Ok(PyMailMergePreparedData { inner: prepared })
    }
}
