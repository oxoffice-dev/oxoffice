use oxoffice_py_support::{ContentPath, PathSeg};
use pyo3::exceptions::{PyIndexError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyAny, PyList, PySlice};

use crate::document::PyDocument;
use crate::paragraph::{ParagraphLocation, paragraph_location};
use crate::{normalize_index, stale_to_pyerr};

fn checked_break_kind(value: &Bound<'_, PyAny>) -> PyResult<&'static str> {
    if !value.is_instance_of::<pyo3::types::PyBool>() {
        if let Ok(name) = value.extract::<String>() {
            match name.as_str() {
                "line" => return Ok("line"),
                "page" => return Ok("page"),
                "column" => return Ok("column"),
                _ => {}
            }
        } else if let Ok(number) = value.extract::<i64>() {
            match number {
                6 => return Ok("line"),
                7 => return Ok("page"),
                8 => return Ok("column"),
                _ => {}
            }
        }
    }
    Err(PyValueError::new_err(
        "use WD_BREAK.LINE/PAGE/COLUMN or line/page/column strings",
    ))
}

/// One run of text of a ``Paragraph`` with its own character formatting, reached from ``Paragraph.runs`` or
/// ``Paragraph.add_run``. A live handle: it raises ``StaleElementError`` once an edit has retired it.
#[pyclass(name = "Run")]
pub struct PyRun {
    document: Py<PyDocument>,
    path: ContentPath,
    run_path: oxoffice_docx::AcceptedRunPath,
    related: Option<oxoffice_docx::ContentLocation>,
    owner: Option<oxoffice_py_support::RevisionState>,
    furniture_scope: Option<oxoffice_py_support::RevisionState>,
}

impl PyRun {
    pub(crate) fn new(
        document: Py<PyDocument>,
        path: ContentPath,
        run_path: oxoffice_docx::AcceptedRunPath,
        related: Option<oxoffice_docx::ContentLocation>,
    ) -> Self {
        Self {
            document,
            path,
            run_path,
            related,
            owner: None,
            furniture_scope: None,
        }
    }

    pub(crate) fn bind_current(
        mut self,
        py: Python<'_>,
        furniture_scope: Option<oxoffice_py_support::RevisionState>,
    ) -> PyResult<Self> {
        self.furniture_scope = furniture_scope;
        let paragraph = self.related.as_ref().map_or_else(
            || paragraph_location(&self.path),
            |location| Ok(ParagraphLocation::Related(location.clone())),
        )?;
        {
            let document = self.document.borrow(py);
            match document.paragraph_route(&paragraph, None) {
                Ok(location) => {
                    let (path, owner) = document.capture_owner(
                        &crate::document::WordOwnerLocation::Run(location, self.run_path.clone()),
                        self.path.segs.clone(),
                        crate::document::WordView::Owner,
                        self.furniture_scope.as_ref(),
                    )?;
                    self.path = path;
                    self.owner = Some(owner);
                }
                Err(_) => {
                    self.path = document.capture_snapshot(self.path.segs.clone())?;
                }
            }
        }
        Ok(self)
    }

    pub(crate) fn bind_prepared(
        mut self,
        py: Python<'_>,
        document: &PyDocument,
        prepared: &crate::document::PreparedWordRevision,
        candidate: &oxoffice_docx::Document,
        furniture_scope: Option<oxoffice_py_support::RevisionState>,
    ) -> PyResult<Self> {
        self.furniture_scope =
            document.prepared_furniture_scope(prepared, furniture_scope.as_ref())?;
        let paragraph = self.related.as_ref().map_or_else(
            || paragraph_location(&self.path),
            |location| Ok(ParagraphLocation::Related(location.clone())),
        )?;
        let location = document
            .paragraph_route(&paragraph, Some((prepared, candidate)))
            .map_err(|error| crate::docx_to_pyerr(py, error))?;
        let (path, owner) = document.capture_prepared_owner(
            prepared,
            &crate::document::WordOwnerLocation::Run(location, self.run_path.clone()),
            self.path.segs.clone(),
            crate::document::WordView::Owner,
            self.furniture_scope.as_ref(),
        )?;
        self.path = path;
        self.owner = Some(owner);
        Ok(self)
    }

    /// This handle's path, its body block followed to where it sits now
    /// ([`PyDocument::followed_segments`]).
    pub(crate) fn current_path(&self, document: &PyDocument) -> ContentPath {
        let mut path = self.path.clone();
        if self.related.is_none() {
            path.segs = document.followed_segments(self.owner.as_ref(), &self.path.segs);
        }
        path
    }

    pub(crate) fn validate(&self, py: Python<'_>) -> PyResult<(ParagraphLocation, usize)> {
        let document = self.document.borrow(py);
        let current = self.current_path(&document);
        let recovery_hint = if self.related.is_some() {
            "Re-fetch it from the current rich story paragraph's runs.".to_owned()
        } else {
            match paragraph_location(&current)? {
                ParagraphLocation::Body(paragraph) => {
                    format!("Re-fetch it with doc.paragraphs[{paragraph}].runs[i].")
                }
                ParagraphLocation::Cell {
                    table,
                    row,
                    cell,
                    paragraph,
                } => format!(
                    "Re-fetch it with doc.tables[{table}].rows[{row}].cells[{cell}].paragraphs[{paragraph}].runs[i]."
                ),
                ParagraphLocation::Related(_) => {
                    "Re-fetch it from the current rich story paragraph's runs.".to_owned()
                }
            }
        };
        self.path
            .validate_scopes(&document.revisions, "run", &recovery_hint)
            .map_err(|error| stale_to_pyerr(py, error))?;
        let location = match &self.related {
            Some(location) => match &self.owner {
                Some(owner) => ParagraphLocation::Related(document.current_run_owner(owner)?.0),
                None => ParagraphLocation::Related(location.clone()),
            },
            None => paragraph_location(&current)?,
        };
        let index = location
            .read(&document.inner, |paragraph| {
                (0..paragraph.run_count())
                    .find(|index| paragraph.run_path(*index).as_ref() == Some(&self.run_path))
            })
            .map_err(|error| crate::docx_to_pyerr(py, error))?
            .ok_or_else(|| PyIndexError::new_err("run physical owner is no longer present"))?;
        Ok((location, index))
    }

    pub(crate) fn belongs_to(&self, py: Python<'_>, document: &Py<PyDocument>) -> bool {
        self.document.bind(py).is(document.bind(py))
    }

    /// Apply one edit to this run where it lives, in the body or in a cell.
    fn edit(
        &self,
        py: Python<'_>,
        operation: &'static str,
        mut edit: impl FnMut(&mut oxoffice_docx::run::Run<'_>),
    ) -> PyResult<()> {
        let (location, _) = self.validate(py)?;
        let mut document = self.document.borrow_mut(py);
        if let ParagraphLocation::Body(index) = location
            && self.owner.is_some()
        {
            let retention = if document.inner.tracks_changes() {
                crate::document::BlockRetention::EditedParagraphKeepsItsOwner
            } else {
                crate::document::BlockRetention::EditedRunsKeepTheirOwners
            };
            if document
                .edit_body_paragraph_in_place_with(py, index, operation, retention, |paragraph| {
                    paragraph.edit_run(&self.run_path, &mut edit)
                })?
                .is_some()
            {
                return Ok(());
            }
        }
        let mut candidate = document.inner.clone_for_staging();
        location
            .edit(&mut candidate, |paragraph| {
                paragraph.edit_run(&self.run_path, edit)
            })
            .map_err(|error| crate::docx_to_pyerr(py, error))?;
        if document.inner.tracks_changes() {
            let publication = document.paragraph_route(&location, None).map_or(
                crate::document::WordPublication::Conservative,
                crate::document::WordPublication::ParagraphEdit,
            );
            return document.publish_block_edit(py, candidate, operation, publication);
        }
        let text = location
            .read(&candidate, |paragraph| paragraph.text())
            .map_err(|error| crate::docx_to_pyerr(py, error))?;
        document.publish_run_content_candidate(candidate, self.owner.as_ref(), text)
    }
}

#[pymethods]
impl PyRun {
    /// This run itself, for python-docx code that reads ``.element``. It is not an XML element: read and write the
    /// XML with ``xml`` and ``replace_xml``.
    #[getter]
    fn element<'py>(slf: &Bound<'py, Self>) -> Bound<'py, Self> {
        slf.clone()
    }

    /// The ``w:r`` element of the run as an XML string, with the namespace declarations it needs.
    #[getter]
    fn xml(&self, py: Python<'_>) -> PyResult<String> {
        let (paragraph, _) = self.validate(py)?;
        let document = self.document.borrow(py);
        let owner = self
            .owner
            .as_ref()
            .ok_or_else(|| PyValueError::new_err("run XML owner route is unsupported"))?;
        let current = || -> PyResult<Vec<u8>> {
            let (location, path) = document.current_run_owner(owner)?;
            let location = document.refreshed_owner(&location, "paragraph")?;
            document
                .inner
                .run_element_xml(&location, &path)
                .map_err(|error| crate::docx_to_pyerr(py, error))
        };
        // A run of a direct body paragraph serializes with that paragraph
        // alone; one of a block content control or of a body table cell with
        // its control cut down to its paragraph or its table.
        let direct = document
            .direct_body_run_slot(owner)
            .and_then(|(slot, path)| {
                document
                    .inner
                    .direct_body_run_xml(slot, &path)
                    .ok()
                    .flatten()
            });
        let nested = || {
            let (_, path) = document.current_run_owner(owner).ok()?;
            match paragraph {
                ParagraphLocation::Body(index) => document.inner.control_run_xml(index, &path),
                ParagraphLocation::Cell {
                    table,
                    row,
                    cell,
                    paragraph,
                } => document
                    .inner
                    .cell_run_xml((table, row, cell, paragraph), &path),
                ParagraphLocation::Related(_) => Ok(None),
            }
            .ok()
            .flatten()
        };
        let bytes = match direct.or_else(nested) {
            Some(bytes) => {
                #[cfg(debug_assertions)]
                crate::document::assert_direct_read(&bytes, current, "run");
                bytes
            }
            None => current()?,
        };
        String::from_utf8(bytes).map_err(|error| PyValueError::new_err(error.to_string()))
    }

    #[getter]
    fn _r(&self, py: Python<'_>) -> PyResult<()> {
        self.validate(py)?;
        Err(pyo3::exceptions::PyNotImplementedError::new_err(
            "read run.xml and write run.replace_xml(xml) instead of lxml",
        ))
    }

    #[getter]
    fn _element(&self, py: Python<'_>) -> PyResult<()> {
        self.validate(py)?;
        Err(pyo3::exceptions::PyNotImplementedError::new_err(
            "read run.xml and write run.replace_xml(xml) instead of lxml",
        ))
    }

    /// Replace this run's XML with ``xml``, a ``w:r`` element. The ``Run`` stays valid; handles inside it are
    /// retired. Raises ``XmlError`` (also a ``ValueError``) for XML that is not well formed; the other refusals are
    /// those of ``Paragraph.replace_xml``.
    fn replace_xml(&self, py: Python<'_>, xml: &str) -> PyResult<()> {
        self.validate(py)?;
        let mut document = self.document.borrow_mut(py);
        let owner = self
            .owner
            .as_ref()
            .ok_or_else(|| PyValueError::new_err("run XML owner route is unsupported"))?;
        // A run of a direct body paragraph is replaced in place.
        if !document.inner.tracks_changes()
            && let Some(position) = document.in_place_run_position(py, owner)?
            && document.replace_run_xml_in_place(py, &position, xml)?
        {
            return Ok(());
        }
        let (location, path) = document.current_run_owner(owner)?;
        let location = document.refreshed_owner(&location, "paragraph")?;
        let current = document
            .inner
            .story_range_paragraph_snapshot(&location)
            .map_err(|error| crate::docx_to_pyerr(py, error))?;
        let paragraph = oxoffice_docx_oxml::CT_P::from_xml_fragment(current.xml())
            .map_err(|error| crate::docx_to_pyerr(py, error.into()))?;
        let run_index = paragraph
            .accepted_run_paths()
            .iter()
            .position(|candidate| candidate == &path)
            .ok_or_else(|| PyValueError::new_err("run XML owner is absent"))?;
        let mut candidate = document.inner.clone_for_staging();
        candidate
            .replace_run_xml(
                &oxoffice_docx::StoryRunPosition {
                    location: location.clone(),
                    run_index,
                },
                xml,
            )
            .map_err(|error| crate::docx_to_pyerr(py, error))?;
        document.publish_owner_candidate(
            py,
            candidate,
            "Run.replace_xml",
            crate::document::WordPublication::ElementXml(crate::document::WordOwnerLocation::Run(
                location, path,
            )),
        )
    }

    /// The text of the run: a tab is ``"\t"`` and a line or page break ``"\n"``. Assigning sets it as written, a tab
    /// or newline in the string staying a character of the text (use ``add_tab`` and ``add_break`` for the elements);
    /// ``XmlError`` for a character XML cannot carry. It retires the story items.
    #[getter]
    fn text(&self, py: Python<'_>) -> PyResult<String> {
        let (location, run_index) = self.validate(py)?;
        let document = self.document.borrow(py);
        location
            .read(&document.inner, |paragraph| {
                paragraph.run(run_index).map(|run| run.text())
            })
            .map_err(|error| crate::docx_to_pyerr(py, error))?
            .ok_or_else(|| PyIndexError::new_err("run index out of range"))
    }

    #[setter]
    fn set_text(&self, py: Python<'_>, text: &str) -> PyResult<()> {
        let (location, _) = self.validate(py)?;
        crate::refuse_non_xml_characters(py, "run text", text)?;
        let mut document = self.document.borrow_mut(py);
        // A run of a direct body paragraph is edited in place.
        if let ParagraphLocation::Body(index) = location
            && self.owner.is_some()
            && document.set_run_text_in_place(py, index, &self.run_path, text)?
        {
            return Ok(());
        }
        let publication = match &self.owner {
            Some(owner) => {
                let (location, path) = document.run_route(owner)?;
                crate::document::WordPublication::RunText(crate::document::WordOwnerLocation::Run(
                    location, path,
                ))
            }
            None => crate::document::WordPublication::Conservative,
        };
        // The typed edit below changes the paragraph of this run and nothing
        // else, so a run of a direct body paragraph compares that block.
        let slot = self
            .owner
            .as_ref()
            .and_then(|owner| document.typed_run_edit_slot(&location, owner));
        let mut candidate = document.inner.clone_for_staging();
        location
            .edit(&mut candidate, |paragraph| {
                paragraph.edit_run(&self.run_path, |run| run.set_text(text))
            })
            .map_err(|error| crate::docx_to_pyerr(py, error))?;
        match slot {
            Some(slot) => {
                document.publish_block_candidate(py, candidate, "Run.text", publication, slot)
            }
            None => document.publish_owner_candidate(py, candidate, "Run.text", publication),
        }
    }

    /// Add an inline picture in this run and return it as a ``Picture``. ``data`` is the bytes, a path or a binary
    /// stream of the image; ``width`` and ``height`` are lengths in EMU, both or neither (neither uses the image's
    /// own size, a width alone raises). ``options`` is a ``PictureOptions``. In a header or footer the image is
    /// related from that part.
    #[pyo3(signature = (data, filename=None, width=None, height=None, *, options=None))]
    fn add_picture(
        &self,
        py: Python<'_>,
        data: &Bound<'_, PyAny>,
        filename: Option<&str>,
        width: Option<&Bound<'_, PyAny>>,
        height: Option<&Bound<'_, PyAny>>,
        options: Option<PyRef<'_, crate::document::PyPictureOptions>>,
    ) -> PyResult<Py<crate::document::PyPicture>> {
        let (location, index) = self.validate(py)?;
        let (data, filename) = crate::document::picture_input(data, filename)?;
        let width =
            crate::length_argument(width, "Run.add_picture(width)", crate::LengthUnit::Emu)?
                .map(oxoffice_docx::Length::emu);
        let height =
            crate::length_argument(height, "Run.add_picture(height)", crate::LengthUnit::Emu)?
                .map(oxoffice_docx::Length::emu);
        let mut document = self.document.borrow_mut(py);
        let options = options.map(|o| o.inner.clone());
        // A run of a direct body paragraph: its block is edited in place (and
        // redlined under a session) and published by the block replacement,
        // which keeps the paragraph and every other handle, and retires the
        // paragraph's runs.
        let tracked = document.inner.tracks_changes();
        if let Some(owner) = self.owner.as_ref()
            && let Some(slot) = document.typed_run_edit_slot(&location, owner)
        {
            let (route, _) = document.run_route(owner)?;
            let story = route.story();
            let position = oxoffice_docx::StoryRunPosition {
                location: oxoffice_docx::ContentLocation::new(
                    oxoffice_docx::StoryId::new(
                        story.kind(),
                        story.part_name(),
                        story.owner_index(),
                    ),
                    route.item_kind(),
                    route.index_path().to_vec(),
                ),
                run_index: index + 1,
            };
            let block = oxoffice_docx::ControlBlock {
                slot,
                owner_index: 0,
                item_index: 0,
            };
            let in_block = options.clone();
            if let Some(picture) = document.publish_blocks_edited_in_place(
                py,
                "Run.add_picture",
                crate::document::BlockRetention::EditedParagraphKeepsItsOwner,
                |document| {
                    document.insert_picture_in_block(
                        &position, block, &data, &filename, width, height, in_block,
                    )
                },
            )? {
                return Py::new(
                    py,
                    crate::document::PyPicture {
                        inner: picture,
                        binding: document.capture_snapshot(smallvec::smallvec![])?,
                    },
                );
            }
        }
        let position = oxoffice_docx::StoryRunPosition {
            location: location
                .native(&document.inner)
                .map_err(|error| crate::docx_to_pyerr(py, error))?,
            run_index: index + 1,
        };
        let mut candidate = document.inner.clone_for_staging();
        let picture = candidate
            .insert_picture_with_options_at(&position, &data, &filename, width, height, options)
            .map_err(|error| crate::docx_to_pyerr(py, error))?;
        if tracked {
            candidate
                .redline_body_since(&document.inner)
                .map_err(|error| crate::docx_to_pyerr(py, error))?;
        }
        let prepared = document.prepare_word_revision(
            py,
            &candidate,
            "Run.add_picture",
            crate::document::WordPublication::Conservative,
        )?;
        let result = Py::new(
            py,
            crate::document::PyPicture {
                inner: picture,
                binding: document.capture_prepared_snapshot(&prepared, smallvec::smallvec![])?,
            },
        )?;
        document.commit_word_revision(prepared)?;
        document.install_inner(candidate);
        Ok(result)
    }

    // A tab is appended inside this run, so no run index moves and live
    // handles stay valid.
    /// Add a tab at the end of the run. No handle is retired.
    fn add_tab(&self, py: Python<'_>) -> PyResult<()> {
        self.edit(py, "Run.add_tab", |run| run.add_tab())
    }

    /// Add a break at the end of the run: ``"line"`` (default), ``"page"`` or ``"column"``, or a ``WD_BREAK`` member.
    /// Anything else raises ``ValueError``.
    #[pyo3(signature = (kind = "line"))]
    fn add_break(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = checked_break_kind)] kind: &str,
    ) -> PyResult<()> {
        let kind = match kind {
            "line" => oxoffice_docx::BreakKind::Line,
            "page" => oxoffice_docx::BreakKind::Page,
            "column" => oxoffice_docx::BreakKind::Column,
            _ => {
                return Err(pyo3::exceptions::PyValueError::new_err(
                    "break kind must be line, page or column",
                ));
            }
        };
        if kind == oxoffice_docx::BreakKind::Page {
            let (location, _) = self.validate(py)?;
            if let ParagraphLocation::Related(location) = location {
                let document = self.document.borrow(py);
                let in_header = document
                    .inner
                    .stories()
                    .map_err(|error| crate::docx_to_pyerr(py, error))?
                    .iter()
                    .any(|story| {
                        story.kind() == oxoffice_docx::StoryKind::Header
                            && story.part_name() == location.story().part_name()
                    });
                if in_header {
                    return Err(PyValueError::new_err(
                        "a page break cannot be added inside a header",
                    ));
                }
            }
        }
        self.edit(py, "Run.add_break", |run| run.add_break(kind))
    }

    /// Append a field. Under a tracked changes session it is written as inserted ``w:fldChar`` runs.
    ///
    /// A ``PAGE`` or ``NUMPAGES`` field in a header or footer is filled on every page when the document is laid out
    /// and drawn, whatever ``cached_result`` holds.
    #[pyo3(signature = (instruction, cached_result = ""))]
    fn add_field(&self, py: Python<'_>, instruction: &str, cached_result: &str) -> PyResult<()> {
        let (location, _) = self.validate(py)?;
        let mut document = self.document.borrow_mut(py);
        // Under a session, the field is written as `w:fldChar` runs, which a
        // tracked insertion holds.
        let tracked = document.inner.tracks_changes();
        let add = |run: &mut oxoffice_docx::Run<'_>| match tracked {
            true => run.add_complex_field(instruction, cached_result),
            false => run.add_field(instruction, cached_result),
        };
        if let ParagraphLocation::Body(index) = location
            && document
                .edit_body_paragraph_in_place(py, index, "Run.add_field", |paragraph| {
                    let mut added = Ok(());
                    paragraph.edit_run(&self.run_path, |run| added = add(run))?;
                    added
                })?
                .is_some()
        {
            return Ok(());
        }
        let mut candidate = document.inner.clone_for_staging();
        location
            .edit(&mut candidate, |paragraph| {
                let mut added = Ok(());
                paragraph.edit_run(&self.run_path, |run| added = add(run))?;
                added
            })
            .map_err(|error| crate::docx_to_pyerr(py, error))?;
        // A paragraph without a checked route retires every handle, as
        // these edits did before.
        let publication = document.paragraph_route(&location, None).map_or(
            crate::document::WordPublication::Conservative,
            crate::document::WordPublication::ParagraphEdit,
        );
        document.publish_block_edit(py, candidate, "Run.add_field", publication)
    }

    /// Add the legacy form field described by ``definition`` (a ``LegacyFormFieldDefinition``: text, check box or
    /// drop-down) at the end of the run.
    fn add_legacy_form_field(&self, py: Python<'_>, definition: &Bound<'_, PyAny>) -> PyResult<()> {
        let definition = definition
            .cast::<crate::document::PyLegacyFormFieldDefinition>()?
            .borrow();
        let field = definition.field();
        let (location, _) = self.validate(py)?;
        let mut document = self.document.borrow_mut(py);
        if let ParagraphLocation::Body(index) = location
            && document
                .edit_body_paragraph_in_place(
                    py,
                    index,
                    "Run.add_legacy_form_field",
                    |paragraph| {
                        let mut added = Ok(());
                        paragraph.edit_run(&self.run_path, |run| {
                            added = run.add_field_value(field.clone());
                        })?;
                        added
                    },
                )?
                .is_some()
        {
            return Ok(());
        }
        let mut candidate = document.inner.clone_for_staging();
        location
            .edit(&mut candidate, |paragraph| {
                let mut added = Ok(());
                paragraph.edit_run(&self.run_path, |run| {
                    added = run.add_field_value(field);
                })?;
                added
            })
            .map_err(|error| crate::docx_to_pyerr(py, error))?;
        // A paragraph without a checked route retires every handle, as
        // these edits did before.
        let publication = document.paragraph_route(&location, None).map_or(
            crate::document::WordPublication::Conservative,
            crate::document::WordPublication::ParagraphEdit,
        );
        document.publish_block_edit(py, candidate, "Run.add_legacy_form_field", publication)
    }

    /// Remove this run from its paragraph, keeping the markers around it.
    fn remove(&self, py: Python<'_>) -> PyResult<()> {
        let (location, run_index) = self.validate(py)?;
        let mut document = self.document.borrow_mut(py);
        if let ParagraphLocation::Body(index) = location
            && document
                .edit_body_paragraph_in_place(py, index, "Run.remove", |paragraph| {
                    paragraph.remove_run(run_index)
                })?
                .is_some()
        {
            return Ok(());
        }
        let mut candidate = document.inner.clone_for_staging();
        location
            .edit(&mut candidate, |paragraph| paragraph.remove_run(run_index))
            .map_err(|error| crate::docx_to_pyerr(py, error))?;
        // A paragraph without a checked route retires every handle, as
        // these edits did before.
        let publication = document.paragraph_route(&location, None).map_or(
            crate::document::WordPublication::Conservative,
            crate::document::WordPublication::ParagraphEdit,
        );
        document.publish_block_edit(py, candidate, "Run.remove", publication)
    }

    /// Whether the run is bold, ``None`` when inherited: the same as ``font.bold``.
    #[getter]
    fn bold(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        self.font(py)?.borrow(py).bold(py)
    }
    #[setter]
    fn set_bold(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.font(py)?.borrow(py).set_bold(py, value)
    }
    /// Whether the run is italic, ``None`` when inherited: the same as ``font.italic``.
    #[getter]
    fn italic(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        self.font(py)?.borrow(py).italic(py)
    }
    #[setter]
    fn set_italic(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.font(py)?.borrow(py).set_italic(py, value)
    }
    /// The underline, as ``Font.underline`` reads it: ``True``, ``False``, a ``WD_UNDERLINE`` member or ``None``.
    #[getter]
    fn underline(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.font(py)?.borrow(py).underline(py)
    }
    #[setter]
    fn set_underline(&self, py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        self.font(py)?.borrow(py).set_underline(py, value)
    }

    /// The ``Font`` of the run, a live view of its direct character formatting.
    #[getter]
    fn font(&self, py: Python<'_>) -> PyResult<Py<crate::formatting::PyFont>> {
        self.validate(py)?;
        let path = match &self.owner {
            Some(owner) => {
                let document = self.document.borrow(py);
                document.capture_current_view(
                    owner,
                    self.current_path(&document).segs,
                    crate::document::WordView::Content,
                    self.furniture_scope.as_ref(),
                )?
            }
            None => self.path.clone(),
        };
        Py::new(
            py,
            crate::formatting::PyFont::new(
                self.document.clone_ref(py),
                path,
                self.run_path.clone(),
                self.related.clone(),
                self.owner.clone(),
            ),
        )
    }

    /// The id of the character style of the run (``"Strong"``), or ``None`` when it has none.
    #[getter]
    fn style_id(&self, py: Python<'_>) -> PyResult<Option<String>> {
        let (location, run_index) = self.validate(py)?;
        Ok(crate::formatting::run_snapshot(py, &self.document, location, run_index)?.style_id)
    }

    /// The display name of the character style, ``None`` when the run has no style or the style has no name.
    #[getter]
    fn style_name(&self, py: Python<'_>) -> PyResult<Option<String>> {
        let id = self.style_id(py)?;
        Ok(crate::paragraph::style_name_of(
            &self.document.borrow(py).inner,
            id.as_deref(),
        ))
    }

    #[setter]
    fn set_style_id(&self, py: Python<'_>, value: Option<&str>) -> PyResult<()> {
        let (location, _) = self.validate(py)?;
        crate::formatting::apply_run_update(
            py,
            &self.document,
            location,
            &self.run_path,
            crate::formatting::FontUpdate::Style(value),
        )
    }
}

/// The runs of a ``Paragraph``, a sequence of ``Run`` indexed from 0 (negative from the end). Runs inside an inline
/// content control or a tracked insertion are included; the text of a simple field is not.
#[pyclass(name = "RunCollection")]
pub struct PyRunCollection {
    document: Py<PyDocument>,
    paragraph_path: ContentPath,
    related: Option<oxoffice_docx::ContentLocation>,
    paragraph_owner: Option<oxoffice_py_support::RevisionState>,
    furniture_scope: Option<oxoffice_py_support::RevisionState>,
}

impl PyRunCollection {
    pub(crate) fn new(
        document: Py<PyDocument>,
        paragraph_path: ContentPath,
        related: Option<oxoffice_docx::ContentLocation>,
        paragraph_owner: Option<oxoffice_py_support::RevisionState>,
        furniture_scope: Option<oxoffice_py_support::RevisionState>,
    ) -> Self {
        Self {
            document,
            paragraph_path,
            related,
            paragraph_owner,
            furniture_scope,
        }
    }

    /// The paragraph's path, its body block followed to where it sits now
    /// ([`PyDocument::followed_segments`]).
    fn current_path(&self, document: &PyDocument) -> ContentPath {
        let mut path = self.paragraph_path.clone();
        if self.related.is_none() {
            path.segs = document
                .followed_segments(self.paragraph_owner.as_ref(), &self.paragraph_path.segs);
        }
        path
    }

    fn validate(&self, py: Python<'_>) -> PyResult<ParagraphLocation> {
        let document = self.document.borrow(py);
        self.paragraph_path
            .validate_scopes(
                &document.revisions,
                "run collection",
                "Re-fetch it with paragraph.runs.",
            )
            .map_err(|error| stale_to_pyerr(py, error))?;
        match &self.related {
            Some(location) => match &self.paragraph_owner {
                Some(owner) => document
                    .current_paragraph_owner(owner)
                    .map(ParagraphLocation::Related),
                None => Ok(ParagraphLocation::Related(location.clone())),
            },
            None => paragraph_location(&self.current_path(&document)),
        }
    }

    fn len(&self, py: Python<'_>) -> PyResult<usize> {
        let location = self.validate(py)?;
        let document = self.document.borrow(py);
        location
            .read(&document.inner, |paragraph| paragraph.run_count())
            .map_err(|error| crate::docx_to_pyerr(py, error))
    }

    fn item(&self, py: Python<'_>, index: usize) -> PyResult<Py<PyRun>> {
        let location = self.validate(py)?;
        let (path, run_path) = {
            let document = self.document.borrow(py);
            let mut segments = self.current_path(&document).segs;
            segments.push(PathSeg::Run(index));
            let run_path = location
                .read(&document.inner, |paragraph| paragraph.run_path(index))
                .map_err(|error| crate::docx_to_pyerr(py, error))?
                .ok_or_else(|| PyIndexError::new_err("run index out of range"))?;
            (document.revisions.capture(segments), run_path)
        };
        Py::new(
            py,
            PyRun::new(
                self.document.clone_ref(py),
                path,
                run_path,
                match &location {
                    ParagraphLocation::Related(location) => Some(location.clone()),
                    _ => None,
                },
            )
            .bind_current(py, self.furniture_scope.clone())?,
        )
    }
}

#[pymethods]
impl PyRunCollection {
    fn __len__(&self, py: Python<'_>) -> PyResult<usize> {
        self.len(py)
    }

    fn __getitem__(&self, py: Python<'_>, key: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        let len = self.len(py)?;
        if let Ok(index) = key.extract::<isize>() {
            return Ok(self
                .item(py, normalize_index(index, len, "run")?)?
                .into_any());
        }
        if key.is_instance_of::<PySlice>() {
            let (start, stop, step): (isize, isize, isize) =
                key.call_method1("indices", (len,))?.extract()?;
            let items = PyList::empty(py);
            let mut index = start;
            while if step > 0 { index < stop } else { index > stop } {
                items.append(self.item(py, index as usize)?)?;
                index += step;
            }
            return Ok(items.into_any().unbind());
        }
        Err(PyTypeError::new_err(
            "run indices must be integers or slices",
        ))
    }

    fn __iter__(&self, py: Python<'_>) -> PyResult<Py<PyRunIterator>> {
        self.validate(py)?;
        Py::new(
            py,
            PyRunIterator {
                document: self.document.clone_ref(py),
                paragraph_path: self.paragraph_path.clone(),
                related: self.related.clone(),
                paragraph_owner: self.paragraph_owner.clone(),
                furniture_scope: self.furniture_scope.clone(),
                index: 0,
            },
        )
    }
}

#[pyclass]
struct PyRunIterator {
    document: Py<PyDocument>,
    paragraph_path: ContentPath,
    related: Option<oxoffice_docx::ContentLocation>,
    paragraph_owner: Option<oxoffice_py_support::RevisionState>,
    furniture_scope: Option<oxoffice_py_support::RevisionState>,
    index: usize,
}

#[pymethods]
impl PyRunIterator {
    fn __iter__(slf: Py<Self>) -> Py<Self> {
        slf
    }

    fn __next__(&mut self, py: Python<'_>) -> PyResult<Option<Py<PyRun>>> {
        let collection = PyRunCollection::new(
            self.document.clone_ref(py),
            self.paragraph_path.clone(),
            self.related.clone(),
            self.paragraph_owner.clone(),
            self.furniture_scope.clone(),
        );
        let len = collection.len(py)?;
        if self.index >= len {
            return Ok(None);
        }
        let index = self.index;
        self.index += 1;
        collection.item(py, index).map(Some)
    }
}
