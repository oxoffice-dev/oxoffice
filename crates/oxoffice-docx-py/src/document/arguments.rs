//! Python arguments checked and converted: documents and streams, lengths, indexes, dates and render options.

use super::*;

pub(super) fn binary_stream_bytes(value: &Bound<'_, PyAny>, seek: bool) -> PyResult<Vec<u8>> {
    if seek {
        value.call_method1("seek", (0,)).map_err(|error| {
            if error.is_instance_of::<pyo3::exceptions::PyAttributeError>(value.py()) {
                PyTypeError::new_err(
                    "Document requires a seekable binary stream; use Document.from_bytes(stream.read())",
                )
            } else {
                error
            }
        })?;
    }
    let bytes = value.call_method0("read").map_err(|error| {
        if error.is_instance_of::<pyo3::exceptions::PyAttributeError>(value.py()) {
            PyTypeError::new_err(
                "use a binary stream, filesystem path or Document.from_bytes(bytes)",
            )
        } else {
            error
        }
    })?;
    bytes
        .cast::<PyBytes>()
        .map(|bytes| bytes.as_bytes().to_vec())
        .map_err(|_| {
            PyTypeError::new_err(
                "stream.read() must return binary bytes; use Document.from_bytes(bytes)",
            )
        })
}

pub(super) fn open_document_input(
    py: Python<'_>,
    value: &Bound<'_, PyAny>,
) -> PyResult<oxoffice_docx::Document> {
    match oxoffice_py_support::file_input(value, "Document")? {
        oxoffice_py_support::FileInput::Path(path) => oxoffice_docx::Document::open(path),
        oxoffice_py_support::FileInput::Bytes(bytes) => oxoffice_docx::Document::from_bytes(&bytes),
    }
    .map_err(|error| docx_to_pyerr(py, error))
}

pub(super) fn checked_heading_level(value: &Bound<'_, PyAny>) -> PyResult<i64> {
    if value.is_instance_of::<PyBool>() {
        return Err(PyTypeError::new_err(
            "heading level must be an integer from 0 through 9, not bool",
        ));
    }
    value.extract()
}

/// What `find_content_index` says of a block that is no direct body child.
const NO_BODY_INDEX_ROUTE: &str = "and has no body index: pass the paragraph or table itself (or its ContentLocation) to clone_content, move_content, pop_content or insert_content";

impl PyDocument {
    pub(super) fn direct_content_index(
        slf: &Py<Self>,
        py: Python<'_>,
        content: &Bound<'_, PyAny>,
        argument: &str,
    ) -> PyResult<usize> {
        if let Ok(paragraph) = content.cast::<PyParagraph>() {
            let paragraph = paragraph.borrow();
            if !paragraph.belongs_to(py, slf) {
                return Err(PyValueError::new_err(
                    "content handle belongs to a different document",
                ));
            }
            let paragraph_index = match paragraph.validate(py)? {
                crate::paragraph::ParagraphLocation::Body(index) => index,
                crate::paragraph::ParagraphLocation::Cell { .. } => {
                    return Err(PyValueError::new_err(format!(
                        "the paragraph is in a table cell {NO_BODY_INDEX_ROUTE}"
                    )));
                }
                crate::paragraph::ParagraphLocation::Related(_) => {
                    return Err(PyValueError::new_err(format!(
                        "the paragraph is in a header, footer, note, comment or text box {NO_BODY_INDEX_ROUTE}"
                    )));
                }
            };
            return slf
                .borrow(py)
                .inner
                .content_index_of_paragraph(paragraph_index)
                .ok_or_else(|| {
                    PyValueError::new_err(format!(
                        "the paragraph is inside a block content control {NO_BODY_INDEX_ROUTE}"
                    ))
                });
        }
        if let Ok(table) = content.cast::<PyTable>() {
            let table = table.borrow();
            if !table.belongs_to(py, slf) {
                return Err(PyValueError::new_err(
                    "content handle belongs to a different document",
                ));
            }
            return table
                .direct_body_index(py)
                .map_err(|_| match table.in_block_control(py) {
                    Ok(true) => PyValueError::new_err(format!(
                        "the table is inside a block content control {NO_BODY_INDEX_ROUTE}"
                    )),
                    _ => PyValueError::new_err(format!(
                        "the table is not a direct body child {NO_BODY_INDEX_ROUTE}"
                    )),
                });
        }
        Err(PyTypeError::new_err(format!(
            "{argument} must be a Paragraph or Table handle"
        )))
    }

    /// The block location a location argument names: a `ContentLocation`;
    /// a `StoryItem`, its location; a `Paragraph` or `Table` handle, the
    /// location of that block in its story, at any depth of block content
    /// controls; an int, a direct body index whose item count is the body's
    /// end; a `Story`, its end.
    /// Resolve `value` to a direct body block slot (or `content_count()` when
    /// `allow_end` is true) without scanning stories. Returns `Ok(None)` for
    /// non-body targets, nested content controls, or unvalidated/out-of-range
    /// selectors so the caller falls back to [`Self::location_argument`].
    pub(crate) fn direct_body_slot_argument(
        slf: &Py<Self>,
        py: Python<'_>,
        value: &Bound<'_, PyAny>,
        allow_end: bool,
    ) -> PyResult<Option<usize>> {
        if let Ok(paragraph) = value.cast::<PyParagraph>() {
            let paragraph = paragraph.borrow();
            if !paragraph.belongs_to(py, slf) {
                return Err(PyValueError::new_err(
                    "content handle belongs to a different document",
                ));
            }
            let location = paragraph.validate(py)?;
            if let ParagraphLocation::Body(index) = location {
                return Ok(slf.borrow(py).inner.content_index_of_paragraph(index));
            }
            return Ok(None);
        }
        if let Ok(table) = value.cast::<PyTable>() {
            let table = table.borrow();
            if !table.belongs_to(py, slf) {
                return Err(PyValueError::new_err(
                    "content handle belongs to a different document",
                ));
            }
            return table.direct_body_slot(py);
        }
        let slot_matches_kind =
            |document: &PyDocument, slot: usize, kind: oxoffice_docx::StoryItemKind| {
                matches!(
                    (document.inner.body_children().get(slot), kind),
                    (
                        Some(oxoffice_docx_oxml::BodyContent::Paragraph(_)),
                        oxoffice_docx::StoryItemKind::Paragraph
                    ) | (
                        Some(oxoffice_docx_oxml::BodyContent::Table(_)),
                        oxoffice_docx::StoryItemKind::Table
                    ) | (
                        Some(oxoffice_docx_oxml::BodyContent::ContentControl(_)),
                        oxoffice_docx::StoryItemKind::ContentControl
                    )
                )
            };
        if let Ok(item) = value.cast::<PyStoryItem>() {
            let item = item.borrow();
            if item.binding.is_some() && item.story.kind == "body" && item.index_path.len() == 1 {
                let mut document = slf.borrow_mut(py);
                if let Some(location) = document.in_place_location(py, &item)?
                    && let Some(block) = document.story_item_block(py, &location)?
                    && block.item_index == 0
                    && slot_matches_kind(&document, block.slot, location.item_kind())
                {
                    return Ok(Some(block.slot));
                }
            }
            return Ok(None);
        }
        if let Ok(story) = value.cast::<PyStory>() {
            let story = story.borrow();
            if allow_end
                && story.binding.is_some()
                && story.kind == "body"
                && story.owner_index == 0
            {
                let document = slf.borrow(py);
                document.validate_owned_story(py, &story)?;
                if story.part_name == document.inner.body_item_context().part_name() {
                    return Ok(Some(document.inner.content_count()));
                }
            }
            return Ok(None);
        }
        if let Ok(location) = value.cast::<PyContentLocation>() {
            return slf.borrow_mut(py).direct_body_slot_for_location(
                py,
                &location.borrow(),
                allow_end,
            );
        }
        if !value.is_instance_of::<PyBool>()
            && value.is_instance_of::<pyo3::types::PyInt>()
            && let Ok(index) = value.extract::<usize>()
        {
            let count = slf.borrow(py).inner.content_count();
            if index < count || (allow_end && index == count) {
                return Ok(Some(index));
            }
        }
        Ok(None)
    }

    /// Resolve a `PyContentLocation` to a direct body block slot (or
    /// `content_count()` when `allow_end` is true) without scanning stories.
    pub(crate) fn direct_body_slot_for_location(
        &mut self,
        py: Python<'_>,
        location: &PyContentLocation,
        allow_end: bool,
    ) -> PyResult<Option<usize>> {
        if location.story.binding.is_none()
            || location.story.kind != "body"
            || location.story.owner_index != 0
        {
            return Ok(None);
        }
        self.validate_owned_story(py, &location.story)?;
        if location.story.part_name != self.inner.body_item_context().part_name() {
            return Ok(None);
        }
        if location.is_end {
            return Ok(
                (allow_end && location.index_path.is_empty()).then_some(self.inner.content_count())
            );
        }
        if location.index_path.len() != 1 {
            return Ok(None);
        }
        let kind = story_item_kind_from_name(&location.kind)?;
        let native = oxoffice_docx::ContentLocation::new(
            oxoffice_docx::StoryId::new(
                oxoffice_docx::StoryKind::Body,
                location.story.part_name.clone(),
                0,
            ),
            kind,
            location.index_path.clone(),
        );
        let Some(block) = self.story_item_block(py, &native)? else {
            return Ok(None);
        };
        if block.item_index != 0 {
            return Ok(None);
        }
        let matches_kind = matches!(
            (self.inner.body_children().get(block.slot), kind),
            (
                Some(oxoffice_docx_oxml::BodyContent::Paragraph(_)),
                oxoffice_docx::StoryItemKind::Paragraph
            ) | (
                Some(oxoffice_docx_oxml::BodyContent::Table(_)),
                oxoffice_docx::StoryItemKind::Table
            ) | (
                Some(oxoffice_docx_oxml::BodyContent::ContentControl(_)),
                oxoffice_docx::StoryItemKind::ContentControl
            )
        );
        Ok(matches_kind.then_some(block.slot))
    }

    pub(crate) fn location_argument(
        slf: &Py<Self>,
        py: Python<'_>,
        value: &Bound<'_, PyAny>,
        argument: &str,
    ) -> PyResult<oxoffice_docx::ContentLocation> {
        if let Ok(location) = value.cast::<PyContentLocation>() {
            return location.borrow().native(py, &slf.borrow(py));
        }
        if let Ok(item) = value.cast::<PyStoryItem>() {
            return slf.borrow(py).native_location(py, &item.borrow());
        }
        if let Ok(story) = value.cast::<PyStory>() {
            let story = slf.borrow(py).native_story(py, &story.borrow())?;
            return Ok(oxoffice_docx::ContentLocation::end(story));
        }
        if let Ok(paragraph) = value.cast::<PyParagraph>() {
            let paragraph = paragraph.borrow();
            if !paragraph.belongs_to(py, slf) {
                return Err(PyValueError::new_err(
                    "content handle belongs to a different document",
                ));
            }
            let location = paragraph.validate(py)?;
            return location
                .native(&slf.borrow(py).inner)
                .map_err(|error| docx_to_pyerr(py, error));
        }
        if let Ok(table) = value.cast::<PyTable>() {
            let table = table.borrow();
            if !table.belongs_to(py, slf) {
                return Err(PyValueError::new_err(
                    "content handle belongs to a different document",
                ));
            }
            return table.block_location(py);
        }
        if !value.is_instance_of::<PyBool>() && value.is_instance_of::<pyo3::types::PyInt>() {
            return slf.borrow(py).body_location(py, value.extract::<usize>()?);
        }
        Err(PyTypeError::new_err(format!(
            "{argument} must be an int, a Paragraph or Table, a StoryItem, a Story or a ContentLocation"
        )))
    }
}

impl PyDocument {
    /// Check the names and the section of one header or footer variant.
    pub(super) fn section_story_target(
        &self,
        section_index: usize,
        kind: &str,
        variant: &str,
    ) -> PyResult<(oxoffice_docx::HeaderFooterKind, oxoffice_docx::HdrFtrType)> {
        let kind = header_footer_kind_from_name(kind)?;
        let variant = header_footer_variant_from_name(variant)?;
        if section_index >= self.inner.section_count() {
            return Err(PyIndexError::new_err("section index out of range"));
        }
        Ok((kind, variant))
    }
}

/// The date `date` and `undated` give a new comment or reply: the current
/// time when neither is given. Both together are refused.
pub(super) fn comment_date(
    date: Option<&str>,
    undated: bool,
) -> PyResult<oxoffice_docx::CommentDate<'_>> {
    match (date, undated) {
        (Some(_), true) => Err(PyValueError::new_err(
            "date and undated=True contradict each other: pass one of them",
        )),
        (Some(date), false) => Ok(oxoffice_docx::CommentDate::At(date)),
        (None, true) => Ok(oxoffice_docx::CommentDate::Undated),
        (None, false) => Ok(oxoffice_docx::CommentDate::Now),
    }
}

/// Extract a direct body index, naming the accepted forms on a type error.
pub(super) fn body_index_argument(
    value: &Bound<'_, PyAny>,
    message: &'static str,
) -> PyResult<usize> {
    value.extract::<usize>().map_err(|error| {
        if error.is_instance_of::<PyTypeError>(value.py()) {
            PyTypeError::new_err(message)
        } else {
            error
        }
    })
}

/// A section length the caller gave, its explicit value, or its layout default.
pub(super) fn given_or_current_length(
    given: Option<i64>,
    current: Option<oxoffice_docx::Twips>,
    default: oxoffice_docx::Twips,
) -> oxoffice_docx::Length {
    match (given, current) {
        (Some(emu), _) => oxoffice_docx::Length::emu(emu),
        (None, Some(twips)) => oxoffice_docx::Length::twips(twips.0),
        (None, None) => oxoffice_docx::Length::twips(default.0),
    }
}

/// Fillable forms need the accepted view: a field value would mix inserted
/// and deleted text. Refused here, before Rust, like the other clashes.
pub(super) fn check_fillable_forms(
    fillable_forms: bool,
    revision_view: &str,
    comments: &str,
) -> PyResult<bool> {
    if fillable_forms && comments == "margin" {
        return Err(PyValueError::new_err(
            "comments in a margin and fillable forms exclude each other",
        ));
    }
    if fillable_forms && revision_view == "tracked" {
        return Err(PyValueError::new_err(
            "fillable_forms applies only with revision_view=\"accepted\"",
        ));
    }
    Ok(fillable_forms)
}

/// `options` with the two font switches, which exclude each other.
pub(super) fn with_font_switches(
    options: oxoffice_docx::RenderOptions,
    system_fonts: bool,
    bundled_fonts_only: bool,
) -> PyResult<oxoffice_docx::RenderOptions> {
    if system_fonts && bundled_fonts_only {
        return Err(PyValueError::new_err(
            "system_fonts and bundled_fonts_only exclude each other",
        ));
    }
    Ok(options
        .with_system_fonts(system_fonts)
        .with_bundled_fonts_only(bundled_fonts_only))
}

pub(super) fn parse_render_options(
    revision_view: &str,
    revision_style: &str,
    comments: &str,
) -> PyResult<oxoffice_docx::RenderOptions> {
    let comments = match comments {
        "none" => oxoffice_docx::CommentsDisplay::None,
        "margin" => oxoffice_docx::CommentsDisplay::Margin,
        other => {
            return Err(PyValueError::new_err(format!(
                "unknown comments display {other:?}, expected none or margin"
            )));
        }
    };
    let revision_view = match revision_view {
        "accepted" => oxoffice_docx::RevisionView::Accepted,
        "tracked" => oxoffice_docx::RevisionView::Tracked,
        other => {
            return Err(PyValueError::new_err(format!(
                "unknown revision view {other:?}, expected accepted or tracked"
            )));
        }
    };
    let revision_style = match revision_style {
        "plain" => oxoffice_docx::RevisionStyle::Plain,
        "legal" => oxoffice_docx::RevisionStyle::Legal,
        other => {
            return Err(PyValueError::new_err(format!(
                "unknown revision style {other:?}, expected plain or legal"
            )));
        }
    };
    if revision_style != oxoffice_docx::RevisionStyle::Plain
        && revision_view != oxoffice_docx::RevisionView::Tracked
    {
        return Err(PyValueError::new_err(
            "revision_style applies only with revision_view=\"tracked\"",
        ));
    }
    Ok(oxoffice_docx::RenderOptions::default()
        .with_revision_view(revision_view)
        .with_revision_style(revision_style)
        .with_comments(comments))
}

pub(super) fn parse_raster_format(
    format: &str,
    quality: u8,
    transparent: bool,
) -> oxoffice_docx::Result<oxoffice_docx::RasterFormat> {
    match format {
        "png" => Ok(oxoffice_docx::RasterFormat::Png {
            transparent_background: transparent,
        }),
        "jpg" | "jpeg" => Ok(oxoffice_docx::RasterFormat::Jpeg { quality }),
        "tif" | "tiff" => Ok(oxoffice_docx::RasterFormat::Tiff),
        other => Err(oxoffice_docx::Error::Other(format!(
            "unknown raster format {other:?}, expected png, jpeg, or tiff"
        ))),
    }
}

pub(super) fn parse_comparison_granularity(
    name: &str,
) -> oxoffice_docx::Result<oxoffice_docx::ComparisonGranularity> {
    match name {
        "run" => Ok(oxoffice_docx::ComparisonGranularity::Run),
        "word" => Ok(oxoffice_docx::ComparisonGranularity::Word),
        "character" => Ok(oxoffice_docx::ComparisonGranularity::Character),
        other => Err(oxoffice_docx::Error::Other(format!(
            "unknown comparison granularity {other:?}, expected run, word, or character"
        ))),
    }
}

/// Story names follow `Story.kind`, so `body` selects the main story.
pub(super) fn parse_comparison_story(
    name: &str,
) -> oxoffice_docx::Result<oxoffice_docx::ComparisonStoryKind> {
    match name {
        "body" => Ok(oxoffice_docx::ComparisonStoryKind::Main),
        "header" => Ok(oxoffice_docx::ComparisonStoryKind::Header),
        "footer" => Ok(oxoffice_docx::ComparisonStoryKind::Footer),
        "comment" => Ok(oxoffice_docx::ComparisonStoryKind::Comment),
        "text_box" => Ok(oxoffice_docx::ComparisonStoryKind::TextBox),
        "footnote" => Ok(oxoffice_docx::ComparisonStoryKind::Footnote),
        "endnote" => Ok(oxoffice_docx::ComparisonStoryKind::Endnote),
        other => Err(oxoffice_docx::Error::Other(format!(
            "unknown comparison story {other:?}, expected body, header, footer, comment, \
             text_box, footnote, or endnote"
        ))),
    }
}
