use oxoffice_py_support::PathSeg;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use oxoffice_py_support::RevisionCounter;
use oxoffice_py_support::core_properties::{
    CORE_TEXT_LIMIT, datetime_to_w3cdtf, w3cdtf_to_datetime,
};

use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyAny, PyBytes, PyList, PyString, PyTuple};
use smallvec::smallvec;

use crate::layout::PyTextFrameLayout;
use crate::shape::length;
use crate::slide::{
    PySlideCollection, PySlideLayoutCollection, PySlideMaster, PySlideMasterCollection,
};
use crate::{pptx_to_pyerr, pptx_value_to_pyerr, replacement_count_to_pyerr};

/// The bundled 16:9 slide size, paired with the first dimension set on a deck
/// that has no `p:sldSz`.
const DEFAULT_SLIDE_SIZE: (i64, i64) = (12_192_000, 6_858_000);

/// An author of comments, as the file lists it: id, name, initials and user id.
#[pyclass(name = "CommentAuthor", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyCommentAuthor {
    /// The author id that comments name in ``author_id``, as stored in the file.
    pub id: String,
    /// The display name of the author.
    pub name: String,
    /// The initials, or ``None`` when the file has none.
    pub initials: Option<String>,
    /// The user id of the author in the identity provider, as stored in the file.
    pub user_id: String,
    /// The identity provider of the author, as stored in the file.
    pub provider_id: String,
}

impl From<&oxoffice_pptx::CommentAuthor> for PyCommentAuthor {
    fn from(author: &oxoffice_pptx::CommentAuthor) -> Self {
        Self {
            id: author.id.clone(),
            name: author.name.clone(),
            initials: author.initials.clone(),
            user_id: author.user_id.clone(),
            provider_id: author.provider_id.clone(),
        }
    }
}

/// A reply to a modern comment: id, author, status, creation time and text.
#[pyclass(name = "CommentReply", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyCommentReply {
    /// The id of the reply, as stored in the file.
    pub id: String,
    /// The ``id`` of the ``CommentAuthor`` who wrote the reply.
    pub author_id: String,
    /// The status stored on the reply, or ``None``.
    pub status: Option<String>,
    /// When the reply was created, as the string written in the file.
    pub created: String,
    /// The text of the reply, paragraphs joined by newlines.
    pub text: String,
}

impl From<&oxoffice_pptx::CommentReply> for PyCommentReply {
    fn from(reply: &oxoffice_pptx::CommentReply) -> Self {
        Self {
            id: reply.id.clone(),
            author_id: reply.author_id.clone(),
            status: reply.status.clone(),
            created: reply.created.clone(),
            text: reply.text(),
        }
    }
}

/// A modern (threaded) comment on a slide: id, author, status, creation time, text and its ``CommentReply`` replies.
#[pyclass(name = "Comment", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyComment {
    id: String,
    author_id: String,
    status: Option<String>,
    created: String,
    text: String,
    replies: Vec<PyCommentReply>,
}

impl From<&oxoffice_pptx::Comment> for PyComment {
    fn from(comment: &oxoffice_pptx::Comment) -> Self {
        Self {
            id: comment.id.clone(),
            author_id: comment.author_id.clone(),
            status: comment.status.clone(),
            created: comment.created.clone(),
            text: comment.text(),
            replies: comment.replies().iter().map(Into::into).collect(),
        }
    }
}

#[pymethods]
impl PyComment {
    /// The comment id that ``slide.resolve_comment`` and ``slide.remove_comment`` take.
    #[getter]
    fn id(&self) -> &str {
        &self.id
    }

    /// The ``id`` of the ``CommentAuthor`` who wrote the comment (``presentation.comment_authors``).
    #[getter]
    fn author_id(&self) -> &str {
        &self.author_id
    }

    /// The thread status stored on this comment: ``"resolved"`` once the thread is resolved, else ``None`` or the
    /// value the file holds.
    #[getter]
    fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    /// When the comment was created, as the string written in the file (not a ``datetime``).
    #[getter]
    fn created(&self) -> &str {
        &self.created
    }

    /// The text of the comment, paragraphs joined by newlines.
    #[getter]
    fn text(&self) -> &str {
        &self.text
    }

    /// The replies of the thread, oldest first, as a tuple of ``CommentReply``.
    #[getter]
    fn replies<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.replies.iter().cloned())
    }
}

/// One classic comment (PowerPoint 2007 to 2019, Google Slides), read only.
#[pyclass(name = "ClassicComment", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyClassicComment {
    /// The classic author id and ``idx`` that identify the comment.
    pub author_id: u32,
    /// The index of the comment among those of its author; with the author id it identifies the comment.
    pub idx: u32,
    /// The display name of the author.
    pub author: String,
    /// The initials of the author.
    pub initials: String,
    /// The ``dt`` attribute as written, when present.
    pub date: Option<String>,
    /// The text of the comment.
    pub text: String,
    /// The author id and ``idx`` of the comment this one replies to.
    pub parent: Option<(u32, u32)>,
    /// ``p:pos`` in 1/8 point (1587.5 EMU), as PowerPoint 2007 to 2019 place it.
    pub position: (i64, i64),
}

/// One modern comment or reply converted to a classic comment.
#[pyclass(name = "ConvertedComment", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyConvertedComment {
    /// Zero-based slide index.
    pub slide: usize,
    /// The modern comment or reply id.
    pub id: String,
    /// The modern thread id, for a reply.
    pub parent_id: Option<String>,
    /// The classic author id and ``idx`` the comment took.
    pub author_id: u32,
    /// The classic ``idx`` the converted comment took for its author.
    pub idx: u32,
    /// What it lost: ``resolved_state``, ``shape_anchor``, ``text_range_anchor``.
    pub losses: Vec<&'static str>,
    /// One sentence per loss, in the same order.
    pub loss_messages: Vec<String>,
}

impl From<&oxoffice_pptx::ConvertedComment> for PyConvertedComment {
    fn from(comment: &oxoffice_pptx::ConvertedComment) -> Self {
        Self {
            slide: comment.slide,
            id: comment.id.clone(),
            parent_id: comment.parent_id.clone(),
            author_id: comment.author_id,
            idx: comment.idx,
            losses: comment.losses.iter().map(|loss| loss.kind()).collect(),
            loss_messages: comment.losses.iter().map(ToString::to_string).collect(),
        }
    }
}

/// One thing another application drops or shows differently in a deck.
#[pyclass(name = "CompatibilityItem", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyCompatibilityItem {
    /// The application the item is about: ``"google-slides"``.
    pub target: &'static str,
    /// ``modern_comments``, ``equation_as_picture``, ``equation_dropped``, ``soft_edges``, ``glow`` or
    /// ``artistic_effect``.
    pub kind: &'static str,
    /// The part that holds it: a slide, a layout or a master.
    pub part: String,
    /// The zero-based slide index, when the part is a slide.
    pub slide: Option<usize>,
    /// The id of the shape concerned, or ``None`` when the item is about a whole part.
    pub shape_id: Option<u32>,
    /// The name of the shape concerned, or ``None``.
    pub shape_name: Option<String>,
    /// How many: the modern comments and replies of a slide, else 1.
    pub count: usize,
    /// One sentence saying what the other application drops or shows differently.
    pub message: String,
    /// What to do about it.
    pub hint: &'static str,
}

impl From<&oxoffice_pptx::CompatibilityItem> for PyCompatibilityItem {
    fn from(item: &oxoffice_pptx::CompatibilityItem) -> Self {
        Self {
            target: item.target.name(),
            kind: item.kind.name(),
            part: item.part.clone(),
            slide: item.slide,
            shape_id: item.shape_id,
            shape_name: item.shape_name.clone(),
            count: item.count,
            message: item.message(),
            hint: item.hint(),
        }
    }
}

#[pymethods]
impl PyCompatibilityItem {
    fn __repr__(&self) -> String {
        format!(
            "CompatibilityItem(kind={:?}, part={:?}, shape_id={:?}, message={:?})",
            self.kind, self.part, self.shape_id, self.message
        )
    }
}

/// One issue ``Presentation::validate`` reports, with the snake_case variant name and the line ``oxoffice pptx
/// validate`` prints for it.
#[pyclass(name = "ValidationIssue", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyValidationIssue {
    /// The snake_case name of the kind of issue.
    pub kind: &'static str,
    /// The line ``oxoffice pptx validate`` prints for the issue; ``str(issue)`` is the same text.
    pub message: String,
}

#[pymethods]
impl PyValidationIssue {
    fn __str__(&self) -> String {
        self.message.clone()
    }

    fn __repr__(&self) -> String {
        format!(
            "ValidationIssue(kind={:?}, message={:?})",
            self.kind, self.message
        )
    }
}

impl From<&oxoffice_pptx::ValidationIssue> for PyValidationIssue {
    fn from(issue: &oxoffice_pptx::ValidationIssue) -> Self {
        let kind = issue.kind();
        Self {
            kind,
            message: issue.to_string(),
        }
    }
}

/// One presentation section: a named, contiguous run of slides.
#[pyclass(name = "Section", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PySection {
    /// The braced GUID PowerPoint identifies the section by.
    pub id: String,
    pub name: String,
    /// The zero-based indices of the section's slides, in order.
    pub slide_indices: Vec<usize>,
    pub slide_ids: Vec<u32>,
}

#[pymethods]
impl PySection {
    /// The braced GUID PowerPoint identifies the section by.
    #[getter]
    fn id(&self) -> &str {
        &self.id
    }
    /// The name of the section.
    #[getter]
    fn name(&self) -> &str {
        &self.name
    }
    /// The zero-based indices of the slides of the section, in order.
    #[getter]
    fn slide_indices<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, &self.slide_indices)
    }
    /// The ids of the slides of the section (``slide.slide_id``), in order.
    #[getter]
    fn slide_ids<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, &self.slide_ids)
    }

    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        Ok(format!(
            "Section(id={}, name={}, slide_indices={:?})",
            pyo3::types::PyString::new(py, &self.id).repr()?,
            pyo3::types::PyString::new(py, &self.name).repr()?,
            self.slide_indices
        ))
    }
}

fn section_guid(name: &str, position: usize, attempt: u32) -> String {
    let hash = |seed: u64| {
        let mut hash = seed;
        for byte in name
            .bytes()
            .chain(position.to_le_bytes())
            .chain(attempt.to_le_bytes())
        {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
        }
        hash
    };
    let (high, low) = (hash(0xCBF2_9CE4_8422_2325), hash(0x6C62_272E_07BB_0142));
    format!(
        "{{{:08X}-{:04X}-4{:03X}-8{:03X}-{:012X}}}",
        high >> 32,
        (high >> 16) & 0xFFFF,
        high & 0x0FFF,
        (low >> 48) & 0x0FFF,
        low & 0xFFFF_FFFF_FFFF
    )
}

const DEFAULT_JPEG_QUALITY: u8 = 90;

/// Reads a raster format, refusing an option the format would ignore.
fn raster_format(
    format: &str,
    quality: Option<i64>,
    transparent: bool,
) -> PyResult<oxoffice_pptx::RasterFormat> {
    if quality.is_some() && !matches!(format, "jpg" | "jpeg") {
        return Err(PyValueError::new_err(format!(
            "quality applies to JPEG only, drop it or pass format=\"jpeg\" (format is {format:?})"
        )));
    }
    if transparent && format != "png" {
        return Err(PyValueError::new_err(format!(
            "transparent applies to PNG only, drop it or pass format=\"png\" (format is {format:?})"
        )));
    }
    match format {
        "png" => Ok(oxoffice_pptx::RasterFormat::Png {
            transparent_background: transparent,
        }),
        "jpg" | "jpeg" => match quality.unwrap_or(i64::from(DEFAULT_JPEG_QUALITY)) {
            quality @ 1..=100 => Ok(oxoffice_pptx::RasterFormat::Jpeg {
                quality: quality as u8,
            }),
            quality => Err(PyValueError::new_err(format!(
                "JPEG quality must be from 1 to 100, got {quality}"
            ))),
        },
        "tif" | "tiff" => Ok(oxoffice_pptx::RasterFormat::Tiff),
        other => Err(PyValueError::new_err(format!(
            "unknown raster format {other:?}, expected png, jpeg, or tiff"
        ))),
    }
}

fn handout_layout(slides_per_page: u8) -> PyResult<oxoffice_pptx::HandoutLayout> {
    Ok(match slides_per_page {
        1 => oxoffice_pptx::HandoutLayout::One,
        2 => oxoffice_pptx::HandoutLayout::Two,
        3 => oxoffice_pptx::HandoutLayout::Three,
        4 => oxoffice_pptx::HandoutLayout::Four,
        6 => oxoffice_pptx::HandoutLayout::Six,
        9 => oxoffice_pptx::HandoutLayout::Nine,
        _ => {
            return Err(PyValueError::new_err(format!(
                "slides_per_page must be 1, 2, 3, 4, 6, or 9, got {slides_per_page}"
            )));
        }
    })
}

/// One ODP conversion diagnostic as a `(path, message)` pair.
type OdpDiagnostics = Vec<(String, String)>;

fn odp_diagnostics(diagnostics: &[oxoffice_pptx::OdpDiagnostic]) -> OdpDiagnostics {
    diagnostics
        .iter()
        .map(|diagnostic| (diagnostic.path.clone(), diagnostic.message.clone()))
        .collect()
}

/// The extended (app) properties of a presentation, such as ``company``, ``manager`` and the counts of pages, words
/// and characters.
#[pyclass(name = "AppProperties")]
pub struct PyAppProperties {
    presentation: Py<PyPresentation>,
}
impl PyAppProperties {
    fn read<T: Clone>(
        &self,
        py: Python<'_>,
        field: fn(&mut oxoffice_pptx::AppProperties) -> &mut Option<T>,
    ) -> Option<T> {
        let mut properties = self
            .presentation
            .borrow(py)
            .inner
            .application_properties()?
            .clone();
        field(&mut properties).clone()
    }
    fn write<T: Clone + PartialEq>(
        &self,
        py: Python<'_>,
        field: fn(&mut oxoffice_pptx::AppProperties) -> &mut Option<T>,
        value: Option<T>,
    ) -> PyResult<()> {
        let mut presentation = self.presentation.borrow_mut(py);
        let mut properties = presentation
            .inner
            .application_properties()
            .cloned()
            .unwrap_or_default();
        if *field(&mut properties) == value {
            return Ok(());
        }
        *field(&mut properties) = value;
        presentation
            .inner
            .set_application_properties(properties)
            .map_err(|error| pptx_to_pyerr(py, error))
    }
}
#[pymethods]
impl PyAppProperties {
    /// The name of the template the deck was made from, or ``None`` when the file has none. Application properties
    /// are what the file says, except that a save after a slide edit refreshes the slide, notes and hidden-slide
    /// counts and drops the word and paragraph counts, which PowerPoint writes again. Assignable.
    #[getter]
    fn template(&self, py: Python<'_>) -> Option<String> {
        self.read(py, |p| &mut p.template)
    }
    #[setter]
    fn set_template(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.write(py, |p| &mut p.template, value)
    }
    /// The name of the manager of the author, or ``None``. Assignable.
    #[getter]
    fn manager(&self, py: Python<'_>) -> Option<String> {
        self.read(py, |p| &mut p.manager)
    }
    #[setter]
    fn set_manager(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.write(py, |p| &mut p.manager, value)
    }
    /// The company name, or ``None``. Assignable.
    #[getter]
    fn company(&self, py: Python<'_>) -> Option<String> {
        self.read(py, |p| &mut p.company)
    }
    #[setter]
    fn set_company(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.write(py, |p| &mut p.company, value)
    }
    /// The page count the application recorded, or ``None``. Assignable.
    #[getter]
    fn pages(&self, py: Python<'_>) -> Option<i32> {
        self.read(py, |p| &mut p.pages)
    }
    #[setter]
    fn set_pages(&self, py: Python<'_>, value: Option<i32>) -> PyResult<()> {
        self.write(py, |p| &mut p.pages, value)
    }
    /// The word count the application recorded, or ``None``. Assignable.
    #[getter]
    fn words(&self, py: Python<'_>) -> Option<i32> {
        self.read(py, |p| &mut p.words)
    }
    #[setter]
    fn set_words(&self, py: Python<'_>, value: Option<i32>) -> PyResult<()> {
        self.write(py, |p| &mut p.words, value)
    }
    /// The character count the application recorded, without spaces, or ``None``. Assignable.
    #[getter]
    fn characters(&self, py: Python<'_>) -> Option<i32> {
        self.read(py, |p| &mut p.characters)
    }
    #[setter]
    fn set_characters(&self, py: Python<'_>, value: Option<i32>) -> PyResult<()> {
        self.write(py, |p| &mut p.characters, value)
    }
    /// The intended output of the deck (for example ``"Widescreen"``), or ``None``. Assignable.
    #[getter]
    fn presentation_format(&self, py: Python<'_>) -> Option<String> {
        self.read(py, |p| &mut p.presentation_format)
    }
    #[setter]
    fn set_presentation_format(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.write(py, |p| &mut p.presentation_format, value)
    }
    /// The line count the application recorded, or ``None``. Assignable.
    #[getter]
    fn lines(&self, py: Python<'_>) -> Option<i32> {
        self.read(py, |p| &mut p.lines)
    }
    #[setter]
    fn set_lines(&self, py: Python<'_>, value: Option<i32>) -> PyResult<()> {
        self.write(py, |p| &mut p.lines, value)
    }
    /// The paragraph count the application recorded, or ``None``. Assignable.
    #[getter]
    fn paragraphs(&self, py: Python<'_>) -> Option<i32> {
        self.read(py, |p| &mut p.paragraphs)
    }
    #[setter]
    fn set_paragraphs(&self, py: Python<'_>, value: Option<i32>) -> PyResult<()> {
        self.write(py, |p| &mut p.paragraphs, value)
    }
    /// The slide count the application recorded, or ``None``. Assignable.
    #[getter]
    fn slides(&self, py: Python<'_>) -> Option<i32> {
        self.read(py, |p| &mut p.slides)
    }
    #[setter]
    fn set_slides(&self, py: Python<'_>, value: Option<i32>) -> PyResult<()> {
        self.write(py, |p| &mut p.slides, value)
    }
    /// The number of slides with notes the application recorded, or ``None``. Assignable.
    #[getter]
    fn notes(&self, py: Python<'_>) -> Option<i32> {
        self.read(py, |p| &mut p.notes)
    }
    #[setter]
    fn set_notes(&self, py: Python<'_>, value: Option<i32>) -> PyResult<()> {
        self.write(py, |p| &mut p.notes, value)
    }
    /// The total editing time in minutes the application recorded, or ``None``. Assignable.
    #[getter]
    fn total_time(&self, py: Python<'_>) -> Option<i32> {
        self.read(py, |p| &mut p.total_time)
    }
    #[setter]
    fn set_total_time(&self, py: Python<'_>, value: Option<i32>) -> PyResult<()> {
        self.write(py, |p| &mut p.total_time, value)
    }
    /// The number of hidden slides the application recorded, or ``None``. Assignable.
    #[getter]
    fn hidden_slides(&self, py: Python<'_>) -> Option<i32> {
        self.read(py, |p| &mut p.hidden_slides)
    }
    #[setter]
    fn set_hidden_slides(&self, py: Python<'_>, value: Option<i32>) -> PyResult<()> {
        self.write(py, |p| &mut p.hidden_slides, value)
    }
    /// The number of sound or video clips the application recorded, or ``None``. Assignable.
    #[getter]
    fn multimedia_clips(&self, py: Python<'_>) -> Option<i32> {
        self.read(py, |p| &mut p.multimedia_clips)
    }
    #[setter]
    fn set_multimedia_clips(&self, py: Python<'_>, value: Option<i32>) -> PyResult<()> {
        self.write(py, |p| &mut p.multimedia_clips, value)
    }
    /// Whether the thumbnail is scaled (``True``) or cropped (``False``), or ``None`` when not set. Assignable.
    #[getter]
    fn scale_crop(&self, py: Python<'_>) -> Option<bool> {
        self.read(py, |p| &mut p.scale_crop)
    }
    #[setter]
    fn set_scale_crop(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.write(py, |p| &mut p.scale_crop, value)
    }
    /// Whether the links of the deck are up to date, or ``None`` when not set. Assignable.
    #[getter]
    fn links_up_to_date(&self, py: Python<'_>) -> Option<bool> {
        self.read(py, |p| &mut p.links_up_to_date)
    }
    #[setter]
    fn set_links_up_to_date(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.write(py, |p| &mut p.links_up_to_date, value)
    }
    /// The character count the application recorded, spaces included, or ``None``. Assignable.
    #[getter]
    fn characters_with_spaces(&self, py: Python<'_>) -> Option<i32> {
        self.read(py, |p| &mut p.characters_with_spaces)
    }
    #[setter]
    fn set_characters_with_spaces(&self, py: Python<'_>, value: Option<i32>) -> PyResult<()> {
        self.write(py, |p| &mut p.characters_with_spaces, value)
    }
    /// Whether the deck is shared between several producers, or ``None`` when not set. Assignable.
    #[getter]
    fn shared_document(&self, py: Python<'_>) -> Option<bool> {
        self.read(py, |p| &mut p.shared_document)
    }
    #[setter]
    fn set_shared_document(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.write(py, |p| &mut p.shared_document, value)
    }
    /// Whether the hyperlinks were changed since the last save by the application, or ``None`` when not set.
    /// Assignable.
    #[getter]
    fn hyperlinks_changed(&self, py: Python<'_>) -> Option<bool> {
        self.read(py, |p| &mut p.hyperlinks_changed)
    }
    #[setter]
    fn set_hyperlinks_changed(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.write(py, |p| &mut p.hyperlinks_changed, value)
    }
    /// The name of the application that last saved the deck (for example ``"Microsoft Office PowerPoint"``), or
    /// ``None``. Assignable.
    #[getter]
    fn application(&self, py: Python<'_>) -> Option<String> {
        self.read(py, |p| &mut p.application)
    }
    #[setter]
    fn set_application(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.write(py, |p| &mut p.application, value)
    }
    /// The version of that application as the file writes it (for example ``"16.0000"``), or ``None``. Assignable.
    #[getter]
    fn application_version(&self, py: Python<'_>) -> Option<String> {
        self.read(py, |p| &mut p.application_version)
    }
    #[setter]
    fn set_application_version(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.write(py, |p| &mut p.application_version, value)
    }
}

/// A custom property value holding a date and time, given as the RFC 3339 string the file holds.
#[pyclass(name = "CustomFileTime", frozen, get_all)]
pub struct PyCustomFileTime {
    /// The date and time as the RFC 3339 string the file holds, with its time zone.
    value: String,
}
#[pymethods]
impl PyCustomFileTime {
    #[new]
    fn new(value: String) -> Self {
        Self { value }
    }
}
/// One custom document property: its name, id, format id, kind and value.
#[pyclass(name = "CustomProperty", frozen, get_all)]
pub struct PyCustomProperty {
    /// The name of the property, or ``None`` when the file gives none.
    name: Option<String>,
    /// The property id, unique in the file.
    pid: i32,
    /// The format id (a braced GUID) of the property.
    fmtid: String,
    /// How the value is typed in the file: ``"lpstr"``, ``"lpwstr"``, ``"i4"``, ``"r8"``, ``"bool"``, ``"filetime"``,
    /// ``"empty"`` or ``"raw"`` (a type kept as bytes).
    kind: &'static str,
    /// The value: a ``str``, ``int``, ``float``, ``bool``, ``CustomFileTime``, ``None`` (kind ``"empty"``) or
    /// ``bytes`` (kind ``"raw"``).
    value: Py<PyAny>,
}
fn custom_property_result(
    py: Python<'_>,
    property: &oxoffice_pptx::CustomProperty,
) -> PyResult<Py<PyCustomProperty>> {
    use oxoffice_pptx::CustomPropertyValue as Value;
    let (kind, value) = match &property.value {
        Value::Lpstr(v) => ("lpstr", v.clone().into_pyobject(py)?.into_any().unbind()),
        Value::Lpwstr(v) => ("lpwstr", v.clone().into_pyobject(py)?.into_any().unbind()),
        Value::I4(v) => ("i4", v.into_pyobject(py)?.into_any().unbind()),
        Value::R8(v) => ("r8", v.into_pyobject(py)?.into_any().unbind()),
        Value::Bool(v) => ("bool", v.into_pyobject(py)?.to_owned().into_any().unbind()),
        Value::FileTime(v) => (
            "filetime",
            Py::new(py, PyCustomFileTime { value: v.clone() })?.into_any(),
        ),
        Value::Empty => ("empty", py.None()),
        Value::Raw(v) => ("raw", PyBytes::new(py, v).into_any().unbind()),
    };
    Py::new(
        py,
        PyCustomProperty {
            name: property.name.clone(),
            pid: property.pid,
            fmtid: property.fmtid.clone(),
            kind,
            value,
        },
    )
}
/// The custom document properties of a presentation, looked up by name with ``get``, ``set`` and ``delete``.
#[pyclass(name = "CustomProperties")]
pub struct PyCustomProperties {
    presentation: Py<PyPresentation>,
}
#[pymethods]
impl PyCustomProperties {
    fn __len__(&self, py: Python<'_>) -> usize {
        self.presentation.borrow(py).inner.custom_properties().len()
    }
    /// The ``CustomProperty`` called ``name``, or ``None`` when there is none.
    fn get(&self, py: Python<'_>, name: &str) -> PyResult<Option<Py<PyCustomProperty>>> {
        self.presentation
            .borrow(py)
            .inner
            .custom_property(name)
            .map(|p| custom_property_result(py, p))
            .transpose()
    }
    fn __iter__(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        let p = self.presentation.borrow(py);
        let values = p
            .inner
            .custom_properties()
            .iter()
            .map(|p| custom_property_result(py, p))
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, values)?
            .call_method0("__iter__")
            .map(Bound::unbind)
    }
    /// Sets the custom property ``name``, adding it when it is new. ``value`` is a ``str``, an ``int`` that fits in
    /// 32 bits, a finite ``float``, a ``bool``, a ``CustomFileTime`` or ``None`` (an empty value); another type
    /// raises ``TypeError``, a number out of range ``ValueError`` or ``OverflowError``. An existing property keeps
    /// its id.
    fn set(&self, py: Python<'_>, name: String, value: &Bound<'_, PyAny>) -> PyResult<()> {
        use oxoffice_pptx::CustomPropertyValue as Value;
        let mut p = self.presentation.borrow_mut(py);
        let existing = p.inner.custom_property(&name);
        let converted = if value.is_none() {
            Value::Empty
        } else if value.is_instance_of::<pyo3::types::PyBool>() {
            Value::Bool(value.extract()?)
        } else if value.is_instance_of::<pyo3::types::PyInt>() {
            Value::I4(value.extract::<i32>()?)
        } else if value.is_instance_of::<pyo3::types::PyFloat>() {
            let number = value.extract::<f64>()?;
            if !number.is_finite() {
                return Err(PyValueError::new_err("custom float must be finite"));
            }
            Value::R8(number)
        } else if value.is_instance_of::<PyString>() {
            let text = value.extract::<String>()?;
            if existing.is_some_and(|p| matches!(p.value, Value::Lpstr(_))) {
                Value::Lpstr(text)
            } else {
                Value::Lpwstr(text)
            }
        } else if let Ok(filetime) = value.extract::<PyRef<'_, PyCustomFileTime>>() {
            Value::FileTime(filetime.value.clone())
        } else {
            return Err(PyTypeError::new_err(
                "custom value must be string, signed32 int, finite float, bool, CustomFileTime or None",
            ));
        };
        let (pid, fmtid) = if let Some(old) = existing {
            (old.pid, old.fmtid.clone())
        } else {
            let mut pid = 2i32;
            while p
                .inner
                .custom_properties()
                .iter()
                .any(|prop| prop.pid == pid)
            {
                pid = pid.checked_add(1).ok_or_else(|| {
                    pyo3::exceptions::PyOverflowError::new_err("custom property PID exhausted")
                })?;
            }
            (pid, "{D5CDD505-2E9C-101B-9397-08002B2CF9AE}".to_owned())
        };
        p.inner
            .set_custom_property(oxoffice_pptx::CustomProperty {
                fmtid,
                pid,
                name: Some(name),
                value: converted,
            })
            .map_err(|error| pptx_to_pyerr(py, error))
    }
    /// Removes the custom property ``name``; a name that is not there is ignored.
    fn delete(&self, py: Python<'_>, name: &str) -> PyResult<()> {
        self.presentation
            .borrow_mut(py)
            .inner
            .remove_custom_property(name)
            .map(|_| ())
            .map_err(|error| pptx_to_pyerr(py, error))
    }
}

type CoreField = fn(&mut oxoffice_pptx::CoreProperties) -> &mut Option<String>;

/// The core properties of a presentation, such as ``author``, ``title``, ``created`` and ``modified``.
#[pyclass(name = "CoreProperties")]
pub struct PyCoreProperties {
    presentation: Py<PyPresentation>,
}

impl PyCoreProperties {
    fn read(&self, py: Python<'_>, field: CoreField) -> Option<String> {
        let presentation = self.presentation.borrow(py);
        let mut properties = presentation.inner.core_properties()?.clone();
        field(&mut properties).take()
    }

    fn write(&self, py: Python<'_>, field: CoreField, value: Option<String>) -> PyResult<()> {
        let mut presentation = self.presentation.borrow_mut(py);
        let mut properties = presentation
            .inner
            .core_properties()
            .cloned()
            .unwrap_or_default();
        let value = value.filter(|value| !value.is_empty());
        if *field(&mut properties) == value {
            return Ok(());
        }
        *field(&mut properties) = value;
        presentation
            .inner
            .set_core_properties(properties)
            .map_err(|error| pptx_to_pyerr(py, error))
    }

    fn text(&self, py: Python<'_>, field: CoreField) -> String {
        self.read(py, field).unwrap_or_default()
    }

    fn set_text(&self, py: Python<'_>, field: CoreField, value: Option<String>) -> PyResult<()> {
        if value
            .as_deref()
            .is_some_and(|value| value.chars().count() > CORE_TEXT_LIMIT)
        {
            return Err(PyValueError::new_err(format!(
                "a core property holds at most {CORE_TEXT_LIMIT} characters"
            )));
        }
        self.write(py, field, value)
    }

    fn date(&self, py: Python<'_>, field: CoreField) -> PyResult<Option<Py<PyAny>>> {
        match self.read(py, field) {
            Some(value) => w3cdtf_to_datetime(py, &value),
            None => Ok(None),
        }
    }

    fn set_date(
        &self,
        py: Python<'_>,
        field: CoreField,
        value: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let value = value
            .filter(|value| !value.is_none())
            .map(datetime_to_w3cdtf)
            .transpose()?;
        self.write(py, field, value)
    }
}

#[pymethods]
impl PyCoreProperties {
    /// The author (``dc:creator``). Empty text when unset; assign ``None`` to clear. Text of more than 255 characters
    /// raises ``ValueError``.
    #[getter]
    fn author(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.creator)
    }
    #[setter]
    fn set_author(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.creator, value)
    }
    /// The category, empty text when unset; assign ``None`` to clear. At most 255 characters.
    #[getter]
    fn category(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.category)
    }
    #[setter]
    fn set_category(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.category, value)
    }
    /// The description (``dc:description``), empty text when unset; assign ``None`` to clear. At most 255 characters.
    #[getter]
    fn comments(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.description)
    }
    #[setter]
    fn set_comments(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.description, value)
    }
    /// The content status (for example ``"Draft"``), empty text when unset; assign ``None`` to clear. At most 255
    /// characters.
    #[getter]
    fn content_status(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.content_status)
    }
    #[setter]
    fn set_content_status(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.content_status, value)
    }
    /// When the deck was created, as an aware UTC ``datetime``; ``None`` when unset or unreadable. Assign a
    /// ``datetime`` (a naive one is taken as UTC, an aware one converted to UTC) or ``None`` to clear.
    #[getter]
    fn created(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.date(py, |properties| &mut properties.created)
    }
    #[setter]
    fn set_created(&self, py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        self.set_date(py, |properties| &mut properties.created, value)
    }
    /// The identifier, empty text when unset; assign ``None`` to clear. At most 255 characters.
    #[getter]
    fn identifier(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.identifier)
    }
    #[setter]
    fn set_identifier(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.identifier, value)
    }
    /// The keywords, empty text when unset; assign ``None`` to clear. At most 255 characters.
    #[getter]
    fn keywords(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.keywords)
    }
    #[setter]
    fn set_keywords(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.keywords, value)
    }
    /// The language, empty text when unset; assign ``None`` to clear. At most 255 characters.
    #[getter]
    fn language(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.language)
    }
    #[setter]
    fn set_language(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.language, value)
    }
    /// The name of the last person who modified the deck, empty text when unset; assign ``None`` to clear. At most
    /// 255 characters.
    #[getter]
    fn last_modified_by(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.last_modified_by)
    }
    #[setter]
    fn set_last_modified_by(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.last_modified_by, value)
    }
    /// When the deck was last printed, as an aware UTC ``datetime``; ``None`` when unset or unreadable. Assign a
    /// ``datetime`` or ``None``.
    #[getter]
    fn last_printed(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.date(py, |properties| &mut properties.last_printed)
    }
    #[setter]
    fn set_last_printed(&self, py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        self.set_date(py, |properties| &mut properties.last_printed, value)
    }
    /// When the deck was last modified, as an aware UTC ``datetime``; ``None`` when unset or unreadable. Assign a
    /// ``datetime`` or ``None``.
    #[getter]
    fn modified(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.date(py, |properties| &mut properties.modified)
    }
    #[setter]
    fn set_modified(&self, py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        self.set_date(py, |properties| &mut properties.modified, value)
    }
    /// The revision number, 0 when unset or unreadable. Assign an ``int`` of at least 1 (anything lower raises
    /// ``ValueError``) or ``None`` to clear.
    #[getter]
    fn revision(&self, py: Python<'_>) -> i64 {
        self.read(py, |properties| &mut properties.revision)
            .and_then(|value| value.trim().parse::<i64>().ok())
            .map_or(0, |value| value.max(0))
    }
    #[setter]
    fn set_revision(&self, py: Python<'_>, value: Option<i64>) -> PyResult<()> {
        if value.is_some_and(|value| value < 1) {
            return Err(PyValueError::new_err("revision must be a positive integer"));
        }
        self.write(
            py,
            |properties| &mut properties.revision,
            value.map(|value| value.to_string()),
        )
    }
    /// The subject, empty text when unset; assign ``None`` to clear. At most 255 characters.
    #[getter]
    fn subject(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.subject)
    }
    #[setter]
    fn set_subject(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.subject, value)
    }
    /// The title of the deck, empty text when unset; assign ``None`` to clear. At most 255 characters.
    #[getter]
    fn title(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.title)
    }
    #[setter]
    fn set_title(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.title, value)
    }
    /// The version, empty text when unset; assign ``None`` to clear. At most 255 characters.
    #[getter]
    fn version(&self, py: Python<'_>) -> String {
        self.text(py, |properties| &mut properties.version)
    }
    #[setter]
    fn set_version(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        self.set_text(py, |properties| &mut properties.version, value)
    }
}

/// Detached semantic text, owned image bytes, and loss diagnostics.
#[pyclass(name = "PresentationTextExport", frozen)]
pub struct PyPresentationTextExport {
    result: oxoffice_pptx::PresentationTextExport,
}

#[pymethods]
impl PyPresentationTextExport {
    /// The exported HTML or Markdown text, depending on the method that made the export.
    #[getter]
    fn text(&self) -> &str {
        &self.result.text
    }

    /// The images the text refers to when they are not inlined, as a tuple of ``(name, bytes)``.
    #[getter]
    fn assets<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.result
                .assets
                .iter()
                .map(|(name, bytes)| (name.as_str(), PyBytes::new(py, bytes))),
        )
    }

    /// What the export left out or approximated, one message each, as a tuple of ``str``.
    #[getter]
    fn diagnostics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, &self.result.diagnostics)
    }
}

/// An open PowerPoint presentation (``.pptx``, ``.potx``): its slides, masters, layouts, properties and the render
/// and export methods.
#[pyclass(name = "Presentation")]
pub struct PyPresentation {
    pub(crate) inner: oxoffice_pptx::Presentation,
    pub(crate) revisions: RevisionCounter,
    owners: OwnerInventory,
    pub(crate) gradient_stops: Vec<crate::dml::GradientStopTokens>,
    pub(crate) next_gradient_stop: u64,
    slides: oxoffice_py_support::RevisionState,
    layouts: oxoffice_py_support::RevisionState,
    masters: oxoffice_py_support::RevisionState,
}

impl PyPresentation {
    fn set_slide_size(
        &mut self,
        py: Python<'_>,
        width: Option<i64>,
        height: Option<i64>,
    ) -> PyResult<()> {
        let (current_width, current_height) = self
            .inner
            .slide_size()
            .map_or(DEFAULT_SLIDE_SIZE, |(width, height)| (width.0, height.0));
        for (name, selected, current) in [
            ("slide_width", width, current_width),
            ("slide_height", height, current_height),
        ] {
            if selected
                .is_some_and(|value| value != current && !(914_400..=51_206_400).contains(&value))
            {
                return Err(PyValueError::new_err(format!(
                    "{name} must be between 1 and 56 inches"
                )));
            }
        }
        self.inner
            .set_slide_size(
                oxoffice_pptx::Emu(width.unwrap_or(current_width)),
                oxoffice_pptx::Emu(height.unwrap_or(current_height)),
            )
            .map_err(|error| pptx_to_pyerr(py, error))
    }
}

#[pymethods]
impl PyPresentation {
    #[new]
    #[pyo3(signature = (path = None))]
    fn new(path: Option<&Bound<'_, PyAny>>, py: Python<'_>) -> PyResult<Self> {
        match path {
            Some(path) => match oxoffice_py_support::file_input(path, "Presentation")? {
                oxoffice_py_support::FileInput::Path(path) => {
                    oxoffice_pptx::Presentation::open(path)
                }
                oxoffice_py_support::FileInput::Bytes(bytes) => {
                    oxoffice_pptx::Presentation::from_bytes(&bytes)
                }
            }
            .map_err(|error| pptx_to_pyerr(py, error))
            .and_then(Self::from_presentation_owned),
            None => oxoffice_pptx::Presentation::new()
                .map_err(|error| pptx_to_pyerr(py, error))
                .and_then(Self::from_presentation_owned),
        }
    }

    /// Opens the presentation at ``path`` (or from a seekable binary stream), as ``Presentation(path)`` does.
    #[staticmethod]
    fn open(path: &Bound<'_, PyAny>, py: Python<'_>) -> PyResult<Self> {
        Self::new(Some(path), py)
    }

    /// Opens the password-protected presentation at ``path``.
    #[staticmethod]
    fn open_encrypted(path: PathBuf, password: &str, py: Python<'_>) -> PyResult<Self> {
        py.detach(|| oxoffice_pptx::Presentation::open_encrypted(path, password))
            .map_err(|error| pptx_to_pyerr(py, error))
            .and_then(Self::from_presentation_owned)
    }

    /// Opens a password-protected presentation from the bytes of a file.
    #[staticmethod]
    fn from_encrypted_bytes(bytes: &[u8], password: &str, py: Python<'_>) -> PyResult<Self> {
        py.detach(|| oxoffice_pptx::Presentation::from_encrypted_bytes(bytes, password))
            .map_err(|error| pptx_to_pyerr(py, error))
            .and_then(Self::from_presentation_owned)
    }

    /// Opens a presentation from the bytes of a file, as ``Presentation(BytesIO(data))`` does.
    #[staticmethod]
    fn from_bytes(bytes: &[u8], py: Python<'_>) -> PyResult<Self> {
        oxoffice_pptx::Presentation::from_bytes(bytes)
            .map_err(|error| pptx_to_pyerr(py, error))
            .and_then(Self::from_presentation_owned)
    }

    /// Sign current content with DER or one unencrypted PKCS#8/X.509 PEM block.
    fn sign(
        &mut self,
        private_key: &[u8],
        certificate: &[u8],
        py: Python<'_>,
    ) -> PyResult<Py<pyo3::types::PyDict>> {
        let mut candidate = self.inner.clone();
        let report = py
            .detach(|| candidate.sign(private_key, certificate))
            .map_err(|error| pptx_to_pyerr(py, error))?;
        let result = oxoffice_py_support::signature_report_to_py(py, &report)?;
        let survivors = self.unchanged_owners()?;
        let prepared = self.prepare_owners(
            &candidate,
            "Presentation.sign",
            &survivors,
            false,
            false,
            false,
        )?;
        self.publish_owners(candidate, prepared)?;
        Ok(result)
    }

    /// Verify current content. Identity does not assert certificate-chain trust.
    fn verify_signatures(&self, py: Python<'_>) -> PyResult<Py<PyTuple>> {
        let reports = py
            .detach(|| self.inner.verify_signatures())
            .map_err(|error| pptx_to_pyerr(py, error))?;
        let reports = reports
            .iter()
            .map(|report| oxoffice_py_support::signature_report_to_py(py, report))
            .collect::<PyResult<Vec<_>>>()?;
        Ok(PyTuple::new(py, reports)?.unbind())
    }

    /// Saves to ``path``, which refuses the file the presentation was opened from unless ``overwrite_source`` is
    /// true. Even then it raises ``PackageError``, writing nothing, if that file holds other bytes than the
    /// presentation was opened from (someone else saved it since): open it again and redo the edits.
    #[pyo3(signature = (path, *, overwrite_source = false))]
    fn save(&self, path: PathBuf, overwrite_source: bool, py: Python<'_>) -> PyResult<()> {
        if path
            .extension()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value.eq_ignore_ascii_case("pdf"))
        {
            return Err(PyValueError::new_err(
                "save writes PPTX, use to_pdf for PDF output",
            ));
        }
        self.inner
            .save_with_options(path, oxoffice_pptx::SaveOptions { overwrite_source })
            .map_err(|error| pptx_to_pyerr(py, error))
    }

    /// Saves to ``path`` protected by ``password``, as ``save`` does.
    #[pyo3(signature = (path, password, *, overwrite_source = false))]
    fn save_encrypted(
        &self,
        py: Python<'_>,
        path: PathBuf,
        password: &str,
        overwrite_source: bool,
    ) -> PyResult<()> {
        let options = oxoffice_pptx::SaveOptions { overwrite_source };
        py.detach(|| {
            self.inner
                .save_encrypted_with_options(path, password, options)
        })
        .map_err(|error| pptx_to_pyerr(py, error))
    }

    /// The bytes of the presentation protected by ``password``.
    fn to_encrypted_bytes<'py>(
        &self,
        py: Python<'py>,
        password: &str,
    ) -> PyResult<Bound<'py, PyBytes>> {
        py.detach(|| self.inner.to_encrypted_bytes(password))
            .map(|bytes| PyBytes::new(py, &bytes))
            .map_err(|error| pptx_to_pyerr(py, error))
    }

    /// The bytes of the saved file, for what ``save`` writes to a path.
    #[pyo3(name = "to_bytes")]
    fn serialize<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        self.inner
            .to_bytes()
            .map(|bytes| PyBytes::new(py, &bytes))
            .map_err(|error| pptx_to_pyerr(py, error))
    }

    /// The custom document properties (``docProps/custom.xml``), a live view of this presentation.
    #[getter]
    fn custom_properties(slf: Py<Self>, py: Python<'_>) -> PyResult<Py<PyCustomProperties>> {
        Py::new(py, PyCustomProperties { presentation: slf })
    }

    /// The application properties (``docProps/app.xml``), a live view of this presentation.
    #[getter]
    fn app_properties(slf: Py<Self>, py: Python<'_>) -> PyResult<Py<PyAppProperties>> {
        Py::new(py, PyAppProperties { presentation: slf })
    }

    /// The core properties (title, author, dates), a live view of this presentation.
    #[getter]
    fn core_properties(slf: Py<Self>, py: Python<'_>) -> PyResult<Py<PyCoreProperties>> {
        Py::new(py, PyCoreProperties { presentation: slf })
    }

    /// The presentation sections in order, empty without sections.
    #[getter]
    fn sections<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let indices = self
            .inner
            .slides()
            .enumerate()
            .map(|(index, slide)| (slide.id(), index))
            .collect::<std::collections::HashMap<_, _>>();
        PyTuple::new(
            py,
            self.inner.sections().iter().map(|section| PySection {
                id: section.id.clone().unwrap_or_default(),
                name: section.name.clone().unwrap_or_default(),
                slide_ids: section.slide_ids.clone(),
                slide_indices: section
                    .slide_ids
                    .iter()
                    .filter_map(|id| indices.get(id).copied())
                    .collect(),
            }),
        )
    }

    /// Replaces the sections with ``(name, slide_indices)`` pairs. The sections must take every slide once, in slide
    /// order, as PowerPoint requires, and an empty list removes them. A section keeps the id of a current section
    /// with the same name.
    fn set_sections(
        &mut self,
        py: Python<'_>,
        sections: Vec<(String, Vec<usize>)>,
    ) -> PyResult<()> {
        let slide_ids = self
            .inner
            .slides()
            .map(|slide| slide.id())
            .collect::<Vec<_>>();
        let assigned = sections
            .iter()
            .flat_map(|(_, indices)| indices.iter().copied())
            .collect::<Vec<_>>();
        if !sections.is_empty() && assigned != (0..slide_ids.len()).collect::<Vec<_>>() {
            return Err(PyValueError::new_err(
                "sections must take every slide once, in slide order",
            ));
        }
        let mut current = self
            .inner
            .sections()
            .iter()
            .filter_map(|section| Some((section.name.clone()?, section.id.clone()?)))
            .collect::<Vec<_>>();
        let mut used = std::collections::HashSet::new();
        let mut native = Vec::with_capacity(sections.len());
        for (position, (name, indices)) in sections.into_iter().enumerate() {
            let reused = current
                .iter()
                .position(|(current_name, _)| *current_name == name)
                .map(|index| current.remove(index).1);
            let id = match reused {
                Some(id) if !used.contains(&id) => id,
                _ => (0..)
                    .map(|attempt| section_guid(&name, position, attempt))
                    .find(|id| !used.contains(id))
                    .expect("an unused section id exists"),
            };
            used.insert(id.clone());
            let ids = indices.iter().map(|index| slide_ids[*index]).collect();
            native.push(
                oxoffice_pptx::Section::new(id, name, ids)
                    .map_err(|error| pptx_value_to_pyerr(py, error.to_string()))?,
            );
        }
        self.inner
            .set_sections(native)
            .map_err(|error| pptx_to_pyerr(py, error))
    }

    /// The deck as a PDF, one page per slide, as ``bytes``. Fonts: the fonts embedded in the deck, then ``fonts`` (a
    /// list of ``(family, bytes)``) and the directories ``font_dir`` or ``font_dirs`` (not both: ``ValueError``),
    /// then the bundled fonts, then a system font for a character those lack. ``bundled_fonts_only=True`` leaves out
    /// the system fonts, so the render is the same on every machine and a missing character is drawn as an empty box
    /// that a diagnostic names.
    #[pyo3(signature = (*, fonts = None, font_dir = None, font_dirs = None, bundled_fonts_only = false))]
    fn to_pdf<'py>(
        &self,
        py: Python<'py>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });

        let font_refs = font_refs.as_deref().unwrap_or(&[]);
        py.detach(|| {
            self.inner
                .to_pdf_with_diagnostics(font_refs, render_options(bundled_fonts_only))
                .map(|(bytes, _)| bytes)
        })
        .map(|bytes| PyBytes::new(py, &bytes))
        .map_err(|error| pptx_to_pyerr(py, error))
    }

    /// ``to_pdf`` and the messages about what the render approximated or left out, as ``(pdf_bytes, messages)``.
    #[pyo3(signature = (*, fonts = None, font_dir = None, font_dirs = None, bundled_fonts_only = false))]
    fn to_pdf_with_diagnostics<'py>(
        &self,
        py: Python<'py>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
    ) -> PyResult<(Bound<'py, PyBytes>, Bound<'py, PyTuple>)> {
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });
        let font_refs = font_refs.as_deref().unwrap_or(&[]);
        let (payload, diagnostics) = py
            .detach(|| {
                self.inner
                    .to_pdf_with_diagnostics(font_refs, render_options(bundled_fonts_only))
            })
            .map_err(|error| pptx_to_pyerr(py, error))?;
        let messages = PyTuple::new(py, diagnostics.iter().map(|d| d.message.as_str()))?;
        Ok((PyBytes::new(py, &payload), messages))
    }
    /// One slide as a PNG at ``dpi``, as ``bytes``, or ``None`` when ``slide_index`` (zero-based) is past the last
    /// slide. Only that slide is laid out. Fonts as ``to_pdf``.
    #[pyo3(signature = (slide_index, dpi = 150.0, *, fonts = None, font_dir = None, font_dirs = None, bundled_fonts_only = false))]
    #[allow(clippy::too_many_arguments)]
    fn render_slide_to_png<'py>(
        &self,
        py: Python<'py>,
        slide_index: usize,
        dpi: f64,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
    ) -> PyResult<Option<Bound<'py, PyBytes>>> {
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });

        let font_refs = font_refs.as_deref().unwrap_or(&[]);
        py.detach(|| {
            self.inner
                .render_slide_to_png_with_diagnostics(
                    slide_index,
                    dpi,
                    font_refs,
                    render_options(bundled_fonts_only),
                )
                .map(|(bytes, _)| bytes)
        })
        .map(|bytes| bytes.map(|bytes| PyBytes::new(py, &bytes)))
        .map_err(|error| pptx_to_pyerr(py, error))
    }

    /// ``render_slide_to_png`` and the messages of that slide's render, as ``(png_or_none, messages)``.
    #[pyo3(signature = (slide_index, dpi = 150.0, *, fonts = None, font_dir = None, font_dirs = None, bundled_fonts_only = false))]
    #[allow(clippy::too_many_arguments)]
    fn render_slide_to_png_with_diagnostics<'py>(
        &self,
        py: Python<'py>,
        slide_index: usize,
        dpi: f64,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
    ) -> PyResult<(Option<Bound<'py, PyBytes>>, Bound<'py, PyTuple>)> {
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });
        let font_refs = font_refs.as_deref().unwrap_or(&[]);
        let (payload, diagnostics) = py
            .detach(|| {
                self.inner.render_slide_to_png_with_diagnostics(
                    slide_index,
                    dpi,
                    font_refs,
                    render_options(bundled_fonts_only),
                )
            })
            .map_err(|error| pptx_to_pyerr(py, error))?;
        let messages = PyTuple::new(py, diagnostics.iter().map(|d| d.message.as_str()))?;
        Ok((payload.map(|bytes| PyBytes::new(py, &bytes)), messages))
    }
    /// Every slide as a PNG at ``dpi``, a list of ``bytes`` in slide order. Fonts as ``to_pdf``; ``render_slides``
    /// also picks slides and formats.
    #[pyo3(signature = (dpi = 150.0, *, fonts = None, font_dir = None, font_dirs = None, bundled_fonts_only = false))]
    fn render_all_slides<'py>(
        &self,
        py: Python<'py>,
        dpi: f64,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
    ) -> PyResult<Bound<'py, PyList>> {
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });

        let slides = py
            .detach(|| {
                self.inner
                    .render_all_slides_with_diagnostics(
                        dpi,
                        font_refs.as_deref().unwrap_or(&[]),
                        render_options(bundled_fonts_only),
                    )
                    .map(|(slides, _)| slides)
            })
            .map_err(|error| pptx_to_pyerr(py, error))?;
        PyList::new(py, slides.iter().map(|slide| PyBytes::new(py, slide)))
    }

    /// ``render_all_slides`` and the messages about the render, as ``(pngs, messages)``.
    #[pyo3(signature = (dpi = 150.0, *, fonts = None, font_dir = None, font_dirs = None, bundled_fonts_only = false))]
    fn render_all_slides_with_diagnostics<'py>(
        &self,
        py: Python<'py>,
        dpi: f64,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
    ) -> PyResult<(Bound<'py, PyList>, Bound<'py, PyTuple>)> {
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });
        let font_refs = font_refs.as_deref().unwrap_or(&[]);
        let (payload, diagnostics) = py
            .detach(|| {
                self.inner.render_all_slides_with_diagnostics(
                    dpi,
                    font_refs,
                    render_options(bundled_fonts_only),
                )
            })
            .map_err(|error| pptx_to_pyerr(py, error))?;
        let messages = PyTuple::new(py, diagnostics.iter().map(|d| d.message.as_str()))?;
        Ok((
            PyList::new(py, payload.iter().map(|bytes| PyBytes::new(py, bytes)))?,
            messages,
        ))
    }
    /// Where the text of each slide shape breaks into lines, as a tuple of ``TextFrameLayout`` in slide then draw
    /// order, measured with the renderer's line breaker. ``width_factor`` scales every usable width first (``0.95``
    /// asks whether the text still fits a narrower frame); ``slides`` limits the measure to those zero-based slides
    /// (an empty, repeated or unknown index raises). ``fonts``, ``font_dir`` and ``font_dirs`` add fonts to the
    /// embedded and bundled ones.
    #[pyo3(signature = (*, width_factor = 1.0, slides = None, fonts = None, font_dir = None, font_dirs = None))]
    fn text_layout<'py>(
        &self,
        py: Python<'py>,
        width_factor: f64,
        slides: Option<Vec<usize>>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });

        let frames = py
            .detach(|| {
                let fonts = font_refs.as_deref().unwrap_or(&[]);
                match &slides {
                    None => self
                        .inner
                        .text_layout_deterministic_with_fonts(width_factor, fonts),
                    Some(slides) => {
                        self.inner
                            .text_layout_slides_with_fonts(slides, width_factor, fonts)
                    }
                }
            })
            .map_err(|error| pptx_to_pyerr(py, error))?;
        PyTuple::new(py, frames.iter().map(PyTextFrameLayout::from))
    }

    /// Renders slides as PNG or JPEG images, one per slide, or as one multi-page TIFF. ``slides`` picks zero-based
    /// slides, all by default. ``quality`` (JPEG, 90 by default) and ``transparent`` (PNG) raise for another format
    /// rather than being ignored.
    #[pyo3(signature = (*, dpi = 150.0, format = "png", quality = None, transparent = false, slides = None, fonts = None, font_dir = None, font_dirs = None, bundled_fonts_only = false))]
    #[allow(clippy::too_many_arguments)] // Preserve the eight public keyword options at this PyO3 boundary.
    fn render_slides<'py>(
        &self,
        py: Python<'py>,
        dpi: f64,
        format: &str,
        quality: Option<i64>,
        transparent: bool,
        slides: Option<Vec<usize>>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
    ) -> PyResult<Py<PyAny>> {
        let format = raster_format(format, quality, transparent)?;
        let slides = slides.unwrap_or_else(|| (0..self.inner.len()).collect());
        let files = collect_caller_fonts(py, fonts, font_dir, font_dirs)?.unwrap_or_default();
        let refs = files
            .iter()
            .map(|font| (font.family.as_str(), font.data.as_slice()))
            .collect::<Vec<_>>();
        let (rendered, _) = py
            .detach(|| {
                self.inner.render_slides_with_diagnostics(
                    &slides,
                    oxoffice_pptx::RasterOptions { dpi, format },
                    &refs,
                    render_options(bundled_fonts_only),
                )
            })
            .map_err(|error| pptx_to_pyerr(py, error))?;
        match rendered {
            oxoffice_pptx::RasterOutput::SeparatePages(pages) => Ok(PyList::new(
                py,
                pages.iter().map(|page| PyBytes::new(py, page)),
            )?
            .into_any()
            .unbind()),
            oxoffice_pptx::RasterOutput::MultiPageTiff(tiff) => {
                Ok(PyBytes::new(py, &tiff).into_any().unbind())
            }
        }
    }

    /// The zero-based slides of this deck that are not drawn as the slide in the same position of ``other``, an
    /// earlier version of it: the check after an edit, and the argument of ``render_slides(slides=...)``. Slides are
    /// compared by position, by what they draw (a text and a formatting change alike), with the bundled fonts only; a
    /// slide past the end of ``other`` is changed. Compare ``len`` of both for a different slide count. Slides are
    /// zero-based here, one-based in the CLI.
    fn changed_slides(
        &self,
        py: Python<'_>,
        other: PyRef<'_, PyPresentation>,
    ) -> PyResult<Vec<usize>> {
        let other = &other.inner;
        py.detach(|| {
            self.inner
                .changed_slides(other, &[], render_options(true))
                .map(|found| found.changed)
        })
        .map_err(|error| pptx_to_pyerr(py, error))
    }

    /// One PNG of the zero-based ``slides`` (all by default) as thumbnails numbered with their one-based slide
    /// number, in a grid of ``columns`` (0 chooses the number that makes them largest). ``dpi`` is the most the
    /// thumbnails use; the longest side of the image stays within ``max_size`` pixels, the thumbnails shrinking to
    /// fit; a selection too large to read raises the presentation error. Bundled fonts only (the CLI uses system
    /// fonts unless ``--bundled-fonts-only``); slides are zero-based, labels one-based.
    #[pyo3(signature = (slides = None, *, dpi = 150.0, columns = 0, max_size = 1600))]
    fn contact_sheet<'py>(
        &self,
        py: Python<'py>,
        slides: Option<Vec<usize>>,
        dpi: f64,
        columns: usize,
        max_size: u32,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let sheet = oxoffice_pptx::ContactSheetOptions {
            dpi,
            columns,
            max_width: max_size,
            max_height: max_size,
        };
        py.detach(|| {
            self.inner
                .contact_sheet(slides.as_deref(), &[], render_options(true), sheet)
        })
        .map(|sheet| PyBytes::new(py, &sheet.png))
        .map_err(|error| pptx_to_pyerr(py, error))
    }

    /// Read-only fit facts from the shared native solver, with caller fonts.
    #[pyo3(signature=(*,fonts=None,font_dir=None,font_dirs=None))]
    fn fit_report<'py>(
        &self,
        py: Python<'py>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
    ) -> PyResult<crate::layout::PyFitReport> {
        let files = collect_caller_fonts(py, fonts, font_dir, font_dirs)?.unwrap_or_default();
        let refs = files
            .iter()
            .map(|f| (f.family.as_str(), f.data.as_slice()))
            .collect::<Vec<_>>();
        let result = py
            .detach(|| self.inner.fit_report(&refs))
            .map_err(|e| pptx_to_pyerr(py, e))?;
        Ok(crate::layout::PyFitReport::from(&result))
    }

    /// Explicit authoring transaction. Existing content handles keep their paths.
    #[pyo3(signature=(*,fonts=None,font_dir=None,font_dirs=None))]
    fn refresh_autofit<'py>(
        &mut self,
        py: Python<'py>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
    ) -> PyResult<crate::layout::PyAutofitRefreshResult> {
        let files = collect_caller_fonts(py, fonts, font_dir, font_dirs)?.unwrap_or_default();
        let refs = files
            .iter()
            .map(|f| (f.family.as_str(), f.data.as_slice()))
            .collect::<Vec<_>>();
        let result = py
            .detach(|| self.inner.refresh_autofit(&refs))
            .map_err(|e| pptx_to_pyerr(py, e))?;
        Ok(crate::layout::PyAutofitRefreshResult::from(&result))
    }

    /// The notes pages of the deck as a PDF, as ``bytes``. Fonts: the fonts embedded in the deck, then ``fonts`` (a
    /// list of ``(family, bytes)``) and the directories ``font_dir`` or ``font_dirs`` (not both: ``ValueError``),
    /// then the bundled fonts, then a system font for a character those lack. ``bundled_fonts_only=True`` leaves out
    /// the system fonts, so the render is the same on every machine and a missing character is drawn as an empty box
    /// that a diagnostic names.
    #[pyo3(signature = (*, fonts = None, font_dir = None, font_dirs = None, bundled_fonts_only = false))]
    fn to_notes_pdf<'py>(
        &self,
        py: Python<'py>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });

        let font_refs = font_refs.as_deref().unwrap_or(&[]);
        py.detach(|| {
            self.inner
                .to_notes_pdf_with_diagnostics(font_refs, render_options(bundled_fonts_only))
                .map(|(bytes, _)| bytes)
        })
        .map(|bytes| PyBytes::new(py, &bytes))
        .map_err(|error| pptx_to_pyerr(py, error))
    }

    /// Archival PDF from one caller-font bundle with the selected exact profile.
    #[pyo3(signature = (profile = "pdfa-2b", *, fonts = None, font_dir = None, font_dirs = None, bundled_fonts_only = false))]
    fn to_pdfa<'py>(
        &self,
        py: Python<'py>,
        profile: &str,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let profile = match profile {
            "pdfa-2b" => oxoffice_pptx::PdfConformance::PdfA2b,
            "pdfa-3b" => oxoffice_pptx::PdfConformance::PdfA3b,
            _ => return Err(PyValueError::new_err("profile must be pdfa-2b or pdfa-3b")),
        };
        let files = collect_caller_fonts(py, fonts, font_dir, font_dirs)?.unwrap_or_default();
        let refs = files
            .iter()
            .map(|font| (font.family.as_str(), font.data.as_slice()))
            .collect::<Vec<_>>();
        py.detach(|| {
            self.inner
                .to_pdfa_with_diagnostics(profile, &refs, render_options(bundled_fonts_only))
                .map(|(bytes, _)| bytes)
        })
        .map(|bytes| PyBytes::new(py, &bytes))
        .map_err(|error| pptx_to_pyerr(py, error))
    }

    /// Audience handout PDF. Legal absent masters use read-only neutral defaults.
    #[pyo3(signature = (slides_per_page = 6, *, fonts = None, font_dir = None, font_dirs = None, bundled_fonts_only = false))]
    fn to_handout_pdf<'py>(
        &self,
        py: Python<'py>,
        slides_per_page: u8,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let arrangement = handout_layout(slides_per_page)?;
        let files = collect_caller_fonts(py, fonts, font_dir, font_dirs)?.unwrap_or_default();
        let refs = files
            .iter()
            .map(|font| (font.family.as_str(), font.data.as_slice()))
            .collect::<Vec<_>>();
        py.detach(|| {
            self.inner
                .to_handout_pdf_with_diagnostics(
                    arrangement,
                    &refs,
                    render_options(bundled_fonts_only),
                )
                .map(|(bytes, _)| bytes)
        })
        .map(|bytes| PyBytes::new(py, &bytes))
        .map_err(|error| pptx_to_pyerr(py, error))
    }

    /// The handout pages as PNGs at ``dpi``, a list of ``bytes``, with ``slides_per_page`` slides on each page: 1, 2,
    /// 3, 4, 6 or 9, else ``ValueError``. Fonts as ``to_pdf``.
    #[pyo3(signature = (slides_per_page = 6, dpi = 150.0, *, fonts = None, font_dir = None, font_dirs = None, bundled_fonts_only = false))]
    #[allow(clippy::too_many_arguments)]
    fn render_all_handouts<'py>(
        &self,
        py: Python<'py>,
        slides_per_page: u8,
        dpi: f64,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
    ) -> PyResult<Bound<'py, PyList>> {
        let arrangement = handout_layout(slides_per_page)?;
        let files = collect_caller_fonts(py, fonts, font_dir, font_dirs)?.unwrap_or_default();
        let refs = files
            .iter()
            .map(|font| (font.family.as_str(), font.data.as_slice()))
            .collect::<Vec<_>>();
        let pages = py
            .detach(|| {
                self.inner
                    .render_all_handouts_with_diagnostics(
                        arrangement,
                        dpi,
                        &refs,
                        render_options(bundled_fonts_only),
                    )
                    .map(|(pages, _)| pages)
            })
            .map_err(|error| pptx_to_pyerr(py, error))?;
        PyList::new(py, pages.iter().map(|bytes| PyBytes::new(py, bytes)))
    }

    /// Returns semantic html text. Use export_html for diagnostics and assets.
    #[pyo3(signature = (*, include_notes = false, skip_hidden = false, inline_images = true))]
    fn to_html(
        &self,
        py: Python<'_>,
        include_notes: bool,
        skip_hidden: bool,
        inline_images: bool,
    ) -> PyResult<String> {
        if !inline_images {
            return Err(PyValueError::new_err(
                "inline_images=False requires export_html or save_html to retain image assets",
            ));
        }
        let options = oxoffice_pptx::PresentationTextExportOptions {
            include_notes,
            skip_hidden,
            inline_images,
        };
        py.detach(|| self.inner.to_html_with_options(&options))
            .map(|result| result.text)
            .map_err(|error| pptx_to_pyerr(py, error))
    }

    /// Returns detached semantic text, image assets, and diagnostics.
    #[pyo3(signature = (*, include_notes = false, skip_hidden = false, inline_images = true))]
    fn export_html(
        &self,
        py: Python<'_>,
        include_notes: bool,
        skip_hidden: bool,
        inline_images: bool,
    ) -> PyResult<PyPresentationTextExport> {
        let options = oxoffice_pptx::PresentationTextExportOptions {
            include_notes,
            skip_hidden,
            inline_images,
        };
        py.detach(|| self.inner.to_html_with_options(&options))
            .map(|result| PyPresentationTextExport { result })
            .map_err(|error| pptx_to_pyerr(py, error))
    }

    /// Atomically saves semantic text and adjacent assets, returning diagnostics.
    #[pyo3(signature = (path, *, include_notes = false, skip_hidden = false, inline_images = false))]
    fn save_html<'py>(
        &self,
        py: Python<'py>,
        path: PathBuf,
        include_notes: bool,
        skip_hidden: bool,
        inline_images: bool,
    ) -> PyResult<Bound<'py, PyTuple>> {
        let options = oxoffice_pptx::PresentationTextExportOptions {
            include_notes,
            skip_hidden,
            inline_images,
        };
        let diagnostics = py
            .detach(|| self.inner.save_html(&path, &options))
            .map_err(|error| pptx_to_pyerr(py, error))?;
        PyTuple::new(py, diagnostics)
    }

    /// Returns semantic markdown text. Use export_markdown for diagnostics and assets.
    #[pyo3(signature = (*, include_notes = false, skip_hidden = false, inline_images = true))]
    fn to_markdown(
        &self,
        py: Python<'_>,
        include_notes: bool,
        skip_hidden: bool,
        inline_images: bool,
    ) -> PyResult<String> {
        if !inline_images {
            return Err(PyValueError::new_err(
                "inline_images=False requires export_markdown or save_markdown to retain image assets",
            ));
        }
        let options = oxoffice_pptx::PresentationTextExportOptions {
            include_notes,
            skip_hidden,
            inline_images,
        };
        py.detach(|| self.inner.to_markdown_with_options(&options))
            .map(|result| result.text)
            .map_err(|error| pptx_to_pyerr(py, error))
    }

    /// Returns detached semantic text, image assets, and diagnostics.
    #[pyo3(signature = (*, include_notes = false, skip_hidden = false, inline_images = true))]
    fn export_markdown(
        &self,
        py: Python<'_>,
        include_notes: bool,
        skip_hidden: bool,
        inline_images: bool,
    ) -> PyResult<PyPresentationTextExport> {
        let options = oxoffice_pptx::PresentationTextExportOptions {
            include_notes,
            skip_hidden,
            inline_images,
        };
        py.detach(|| self.inner.to_markdown_with_options(&options))
            .map(|result| PyPresentationTextExport { result })
            .map_err(|error| pptx_to_pyerr(py, error))
    }

    /// Atomically saves semantic text and adjacent assets, returning diagnostics.
    #[pyo3(signature = (path, *, include_notes = false, skip_hidden = false, inline_images = false))]
    fn save_markdown<'py>(
        &self,
        py: Python<'py>,
        path: PathBuf,
        include_notes: bool,
        skip_hidden: bool,
        inline_images: bool,
    ) -> PyResult<Bound<'py, PyTuple>> {
        let options = oxoffice_pptx::PresentationTextExportOptions {
            include_notes,
            skip_hidden,
            inline_images,
        };
        let diagnostics = py
            .detach(|| self.inner.save_markdown(&path, &options))
            .map_err(|error| pptx_to_pyerr(py, error))?;
        PyTuple::new(py, diagnostics)
    }

    /// Converts an OpenDocument presentation, from a path or bytes, and returns the deck with the ``(path, message)``
    /// diagnostics of what the conversion changed or left out.
    #[staticmethod]
    fn from_odp(py: Python<'_>, file: &Bound<'_, PyAny>) -> PyResult<(Self, OdpDiagnostics)> {
        let result = if let Ok(bytes) = file.extract::<Vec<u8>>()
            && !file.is_instance_of::<pyo3::types::PyString>()
        {
            py.detach(|| oxoffice_pptx::Presentation::from_odp_bytes(&bytes))
        } else {
            let path = file.extract::<PathBuf>()?;
            py.detach(|| oxoffice_pptx::Presentation::open_odp(path))
        }
        .map_err(|error| pptx_to_pyerr(py, error))?;
        let diagnostics = odp_diagnostics(&result.diagnostics);
        Ok((
            Self::from_presentation_owned(result.presentation)?,
            diagnostics,
        ))
    }

    /// Serializes the deck as an OpenDocument presentation and returns the bytes with the ``(path, message)``
    /// diagnostics of what was left out.
    fn to_odp<'py>(&self, py: Python<'py>) -> PyResult<(Bound<'py, PyBytes>, OdpDiagnostics)> {
        let result = py
            .detach(|| self.inner.to_odp_bytes())
            .map_err(|error| pptx_to_pyerr(py, error))?;
        Ok((
            PyBytes::new(py, &result.bytes),
            odp_diagnostics(&result.diagnostics),
        ))
    }

    /// Saves the deck as an OpenDocument presentation and returns the ``(path, message)`` diagnostics of what was
    /// left out.
    fn save_odp(&self, py: Python<'_>, path: PathBuf) -> PyResult<OdpDiagnostics> {
        py.detach(|| self.inner.save_odp(path))
            .map(|diagnostics| odp_diagnostics(&diagnostics))
            .map_err(|error| pptx_to_pyerr(py, error))
    }

    /// The notes pages as PNGs at ``dpi``, a list of ``bytes``. Fonts as ``to_pdf``.
    #[pyo3(signature = (dpi = 150.0, *, fonts = None, font_dir = None, font_dirs = None, bundled_fonts_only = false))]
    fn render_all_notes<'py>(
        &self,
        py: Python<'py>,
        dpi: f64,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
    ) -> PyResult<Bound<'py, PyList>> {
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });

        let notes = py
            .detach(|| {
                self.inner
                    .render_all_notes_with_diagnostics(
                        dpi,
                        font_refs.as_deref().unwrap_or(&[]),
                        render_options(bundled_fonts_only),
                    )
                    .map(|(pages, _)| pages)
            })
            .map_err(|error| pptx_to_pyerr(py, error))?;
        PyList::new(py, notes.iter().map(|page| PyBytes::new(py, page)))
    }

    /// ``to_notes_pdf`` and the messages about the render, as ``(pdf_bytes, messages)``.
    #[pyo3(signature = (*, fonts = None, font_dir = None, font_dirs = None, bundled_fonts_only = false))]
    fn to_notes_pdf_with_diagnostics<'py>(
        &self,
        py: Python<'py>,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
    ) -> PyResult<(Bound<'py, PyBytes>, Bound<'py, PyTuple>)> {
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });
        let font_refs = font_refs.as_deref().unwrap_or(&[]);
        let (payload, diagnostics) = py
            .detach(|| {
                self.inner
                    .to_notes_pdf_with_diagnostics(font_refs, render_options(bundled_fonts_only))
            })
            .map_err(|error| pptx_to_pyerr(py, error))?;
        let messages = PyTuple::new(py, diagnostics.iter().map(|d| d.message.as_str()))?;
        Ok((PyBytes::new(py, &payload), messages))
    }
    /// ``render_all_notes`` and the messages about the render, as ``(pngs, messages)``.
    #[pyo3(signature = (dpi = 150.0, *, fonts = None, font_dir = None, font_dirs = None, bundled_fonts_only = false))]
    fn render_all_notes_with_diagnostics<'py>(
        &self,
        py: Python<'py>,
        dpi: f64,
        fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
        font_dir: Option<PathBuf>,
        font_dirs: Option<Bound<'py, PyAny>>,
        bundled_fonts_only: bool,
    ) -> PyResult<(Bound<'py, PyList>, Bound<'py, PyTuple>)> {
        let caller_fonts = collect_caller_fonts(py, fonts, font_dir, font_dirs)?;
        let font_refs = caller_fonts.as_ref().map(|files| {
            files
                .iter()
                .map(|font| (font.family.as_str(), font.data.as_slice()))
                .collect::<Vec<_>>()
        });
        let font_refs = font_refs.as_deref().unwrap_or(&[]);
        let (payload, diagnostics) = py
            .detach(|| {
                self.inner.render_all_notes_with_diagnostics(
                    dpi,
                    font_refs,
                    render_options(bundled_fonts_only),
                )
            })
            .map_err(|error| pptx_to_pyerr(py, error))?;
        let messages = PyTuple::new(py, diagnostics.iter().map(|d| d.message.as_str()))?;
        Ok((
            PyList::new(py, payload.iter().map(|bytes| PyBytes::new(py, bytes)))?,
            messages,
        ))
    }

    /// Replaces literal text in slides and speaker notes and returns the count.
    ///
    /// With ``expect``, the replacement runs on a clone, so a count that differs raises and leaves the presentation
    /// and its revision as they were. Both paths prepare owner retirement before publication. The revision advances
    /// once only when something was replaced.
    #[pyo3(signature = (placeholder, replacement, *, expect = None))]
    fn try_replace_text(
        &mut self,
        py: Python<'_>,
        placeholder: &str,
        replacement: &str,
        expect: Option<usize>,
    ) -> PyResult<usize> {
        self.replace_text_candidate(
            py,
            placeholder,
            replacement,
            expect,
            "Presentation.try_replace_text",
        )
    }

    /// Applies an ordered counted batch and publishes one owner revision.
    fn replace_all<'py>(
        &mut self,
        py: Python<'py>,
        pairs: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        let mut owned = Vec::new();
        for (index, pair) in pairs.try_iter()?.enumerate() {
            let pair = pair?;
            let parsed = match pair.extract::<(String, String)>() {
                Ok((old, new)) => (old, new, None),
                Err(_) => pair.extract::<(String, String, Option<usize>)>().map_err(|_| {
                    PyTypeError::new_err(format!("pair {index} must be an (old, new) or (old, new, expected) tuple, where expected is a nonnegative int or None"))
                })?,
            };
            owned.push(parsed);
        }
        let pairs = owned
            .iter()
            .map(|(old, new, expected)| (old.as_str(), new.as_str(), *expected))
            .collect::<Vec<_>>();
        let mut candidate = self.inner.clone();
        let counts = py
            .detach(|| candidate.try_replace_all_expected(&pairs))
            .map_err(|error| pptx_to_pyerr(py, error))?
            .map_err(|mismatch| {
                let error = replacement_count_to_pyerr(
                    py,
                    &mismatch.placeholder,
                    mismatch.expected,
                    mismatch.found,
                    &mismatch.near_miss_note(),
                );
                if let Err(attribute_error) = error
                    .value(py)
                    .setattr("index", mismatch.index)
                    .and_then(|()| error.value(py).setattr("placeholder", mismatch.placeholder))
                {
                    return attribute_error;
                }
                error
            })?;
        let result = PyTuple::new(py, counts)?;
        let changed = py
            .detach(|| -> oxoffice_pptx::Result<bool> { Ok(!self.inner.saves_as(&candidate)?) })
            .map_err(|error| pptx_to_pyerr(py, error))?;
        if changed {
            let survivors = self.replaced_text_owners(&candidate)?;
            let prepared = self.prepare_owners(
                &candidate,
                "Presentation.replace_all",
                &survivors,
                false,
                false,
                false,
            )?;
            self.publish_owners(candidate, prepared)?;
        }
        Ok(result)
    }

    /// Alias for the checked literal replacement operation.
    #[pyo3(signature = (placeholder, replacement, *, expect = None))]
    fn replace_text(
        &mut self,
        py: Python<'_>,
        placeholder: &str,
        replacement: &str,
        expect: Option<usize>,
    ) -> PyResult<usize> {
        self.replace_text_candidate(
            py,
            placeholder,
            replacement,
            expect,
            "Presentation.replace_text",
        )
    }

    /// Converts every modern comment to a classic one (the format PowerPoint 2007 to 2019 wrote), for Google Slides,
    /// which shows classic comments only. ``format`` must be ``"classic"``. Returns each converted comment with what
    /// it lost.
    #[pyo3(signature = (format))]
    fn convert_comments<'py>(
        &mut self,
        py: Python<'py>,
        format: &str,
    ) -> PyResult<Bound<'py, PyTuple>> {
        if format != "classic" {
            return Err(PyValueError::new_err(format!(
                "comments convert to \"classic\" only, not {format:?}"
            )));
        }
        let mut candidate = self.inner.clone();
        let converted = candidate
            .convert_comments_to_classic()
            .map_err(|error| pptx_to_pyerr(py, error))?;
        let survivors = self.unchanged_owners()?;
        let prepared = self.prepare_owners(
            &candidate,
            "Presentation.convert_comments",
            &survivors,
            false,
            false,
            false,
        )?;
        self.publish_owners(candidate, prepared)?;
        PyTuple::new(py, converted.iter().map(PyConvertedComment::from))
    }

    /// Returns what ``target`` (``"google-slides"``) drops or shows differently in this deck: slides first, then
    /// layouts and masters.
    fn compatibility_report<'py>(
        &self,
        py: Python<'py>,
        target: &str,
    ) -> PyResult<Bound<'py, PyTuple>> {
        let target = oxoffice_pptx::CompatibilityTarget::from_name(target).ok_or_else(|| {
            PyValueError::new_err(format!(
                "unknown target {target:?}; expected \"google-slides\""
            ))
        })?;
        let items = self
            .inner
            .compatibility_report(target)
            .map_err(|error| pptx_to_pyerr(py, error))?;
        PyTuple::new(py, items.iter().map(PyCompatibilityItem::from))
    }

    /// Returns every package and PresentationML invariant violation.
    fn validate<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let issues = py.detach(|| self.inner.validate());
        PyTuple::new(py, issues.iter().map(PyValidationIssue::from))
    }

    /// The slide width as a ``Length`` (EMU; ``.inches``, ``.pt``), or ``None`` when the deck has no slide size.
    /// Assign an ``int`` (EMU) or a ``Length``, between 1 and 56 inches, else ``ValueError``.
    #[getter]
    fn slide_width(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        length(py, self.inner.slide_size().map(|(width, _)| width))
    }

    #[setter(slide_width)]
    fn set_slide_width(&mut self, py: Python<'_>, value: &Bound<'_, PyAny>) -> PyResult<()> {
        let value =
            crate::required_length(value, "Presentation.slide_width", crate::LengthUnit::Emu)?;
        self.set_slide_size(py, Some(value), None)
    }

    /// The slide height as a ``Length`` (EMU; ``.inches``, ``.pt``), or ``None`` when the deck has no slide size.
    /// Assign an ``int`` (EMU) or a ``Length``, between 1 and 56 inches, else ``ValueError``.
    #[getter]
    fn slide_height(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        length(py, self.inner.slide_size().map(|(_, height)| height))
    }

    #[setter(slide_height)]
    fn set_slide_height(&mut self, py: Python<'_>, value: &Bound<'_, PyAny>) -> PyResult<()> {
        let value =
            crate::required_length(value, "Presentation.slide_height", crate::LengthUnit::Emu)?;
        self.set_slide_size(py, None, Some(value))
    }

    /// The authors of the modern comments of the deck, as a tuple of ``CommentAuthor``.
    #[getter]
    fn comment_authors<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.inner
                .comment_authors()
                .iter()
                .map(PyCommentAuthor::from),
        )
    }

    /// Applies selected branding schemes, optionally importing a fresh master graph.
    #[pyo3(signature = (source, *, source_master=None, import_masters=false, layout_map=None))]
    fn apply_theme(
        &mut self,
        py: Python<'_>,
        source: &Bound<'_, PyAny>,
        source_master: Option<usize>,
        import_masters: bool,
        layout_map: Option<Vec<(usize, usize)>>,
    ) -> PyResult<()> {
        let bytes = if source.is_instance_of::<PyBytes>() {
            source.extract::<Vec<u8>>()?
        } else {
            let path = source.extract::<PathBuf>()?;
            std::fs::read(&path).map_err(|error| oxoffice_py_support::os_error_at(&path, &error))?
        };
        let package = oxoffice_pptx::OpcPackage::from_reader(std::io::Cursor::new(bytes))
            .map_err(|error| pptx_to_pyerr(py, error.into()))?;
        let mut candidate = self.inner.clone();
        candidate
            .apply_theme(
                &package,
                source_master,
                import_masters,
                layout_map.as_deref().unwrap_or(&[]),
            )
            .map_err(|error| pptx_to_pyerr(py, error))?;
        let proofs = self.unchanged_owners()?;
        let prepared = self.prepare_owners(
            &candidate,
            "Presentation.apply_theme",
            &proofs,
            false,
            import_masters,
            import_masters,
        )?;
        self.publish_owners(candidate, prepared)
    }

    /// Adds a comment author with the id ``id`` that comments then name in ``author_id``; ``initials`` is optional.
    /// An empty field, or an id already used, raises.
    #[pyo3(signature = (*, id, name, user_id, provider_id, initials = None))]
    fn add_comment_author(
        &mut self,
        id: String,
        name: String,
        user_id: String,
        provider_id: String,
        initials: Option<&str>,
        py: Python<'_>,
    ) -> PyResult<()> {
        let author = oxoffice_pptx::CommentAuthor::new(id, name, initials, user_id, provider_id)
            .map_err(|error| pptx_value_to_pyerr(py, error.to_string()))?;
        let mut candidate = self.inner.clone();
        candidate
            .add_comment_author(author)
            .map_err(|error| pptx_to_pyerr(py, error))?;
        let survivors = self.unchanged_owners()?;
        let prepared = self.prepare_owners(
            &candidate,
            "Presentation.add_comment_author",
            &survivors,
            false,
            false,
            false,
        )?;
        self.publish_owners(candidate, prepared)?;
        Ok(())
    }

    /// Sets the slide number, footer and date of every slide as PowerPoint's Header and Footer dialog does with Apply
    /// to All, on the masters and layouts too, so a slide added later gets them. ``footer`` is the footer text
    /// (``None`` for no footer). ``date`` is a fixed text, ``"auto"`` for a date that updates (its field is
    /// ``date_format``, ``"datetime1"`` by default, and ``date_cache`` the text shown until it is refreshed) or
    /// ``None`` for no date. ``hide_on_title=True`` leaves the slides on a title layout without any. It raises,
    /// changing nothing, when a layout lacks a placeholder a slide needs.
    #[pyo3(signature = (slide_number=true, footer=None, date=None, hide_on_title=true, date_format="datetime1", *, date_cache=None))]
    fn set_header_footer(
        mut slf: PyRefMut<'_, Self>,
        slide_number: bool,
        footer: Option<String>,
        date: Option<String>,
        hide_on_title: bool,
        date_format: &str,
        date_cache: Option<String>,
    ) -> PyResult<()> {
        let py = slf.py();
        let presentation = &mut *slf;
        let settings = crate::slide::header_footer_settings(
            slide_number,
            footer,
            date,
            date_format,
            date_cache,
        );
        let mut candidate = presentation.inner.clone();
        if candidate
            .set_header_footer(&settings, hide_on_title)
            .map_err(|e| pptx_to_pyerr(py, e))?
        {
            let proofs = presentation.footer_owners(&candidate)?;
            let prepared = presentation.prepare_owners(
                &candidate,
                "Presentation.set_header_footer",
                &proofs,
                false,
                false,
                false,
            )?;
            presentation.publish_owners(candidate, prepared)?;
        }
        Ok(())
    }

    /// The number the first slide shows (``firstSlideNum``), or ``None`` when the file does not say. Assign an
    /// ``int`` or ``None``.
    #[getter]
    fn slide_number_start(&self, py: Python<'_>) -> PyResult<Option<u32>> {
        self.inner
            .slide_number_start()
            .map_err(|e| pptx_to_pyerr(py, e))
    }

    #[setter]
    fn set_slide_number_start(&mut self, py: Python<'_>, value: Option<u32>) -> PyResult<()> {
        if self
            .inner
            .slide_number_start()
            .map_err(|e| pptx_to_pyerr(py, e))?
            == value
        {
            return Ok(());
        }
        let mut candidate = self.inner.clone();
        candidate
            .set_slide_number_start(value)
            .map_err(|e| pptx_to_pyerr(py, e))?;
        let proofs = self.unchanged_owners()?;
        let prepared = self.prepare_owners(
            &candidate,
            "Presentation.slide_number_start",
            &proofs,
            false,
            false,
            false,
        )?;
        self.publish_owners(candidate, prepared)
    }

    /// The slide masters of the deck, as a ``SlideMasterCollection``.
    #[getter]
    fn slide_masters(slf: Py<Self>, py: Python<'_>) -> PyResult<Py<PySlideMasterCollection>> {
        let path = slf
            .borrow(py)
            .revisions
            .capture_scopes(smallvec![], &[slf.borrow(py).masters.clone()])
            .map_err(oxoffice_py_support::revision_to_pyerr)?;
        Py::new(py, PySlideMasterCollection::new(slf, path))
    }

    /// The first slide master (``slide_masters[0]``), as a ``SlideMaster``.
    #[getter]
    fn slide_master(slf: Py<Self>, py: Python<'_>) -> PyResult<Py<PySlideMaster>> {
        let path = slf
            .borrow(py)
            .revisions
            .capture_scopes(smallvec![], &[slf.borrow(py).masters.clone()])
            .map_err(oxoffice_py_support::revision_to_pyerr)?;
        PySlideMasterCollection::new(slf, path).item(py, 0)
    }

    /// The slide layouts of the deck, as a ``SlideLayoutCollection``.
    #[getter]
    fn slide_layouts(slf: Py<Self>, py: Python<'_>) -> PyResult<Py<PySlideLayoutCollection>> {
        let path = slf
            .borrow(py)
            .revisions
            .capture_scopes(smallvec![], &[slf.borrow(py).layouts.clone()])
            .map_err(oxoffice_py_support::revision_to_pyerr)?;
        Py::new(py, PySlideLayoutCollection::new(slf, path))
    }

    /// The slides of the deck, as a ``SlideCollection`` (``len``, indexing, iteration, ``add_slide``).
    #[getter]
    fn slides(slf: Py<Self>, py: Python<'_>) -> PyResult<Py<PySlideCollection>> {
        let path = slf.borrow(py).capture_path(smallvec![], None)?;
        Py::new(py, PySlideCollection::new(slf, path))
    }

    /// The fonts embedded in the deck, one ``EmbeddedTypeface`` per typeface with its faces, as a tuple.
    #[getter]
    fn embedded_fonts(&self, py: Python<'_>) -> PyResult<Py<PyTuple>> {
        let fonts = self
            .inner
            .embedded_fonts()
            .map_err(|e| pptx_to_pyerr(py, e))?;
        let mut snapshots = Vec::new();
        snapshots.try_reserve_exact(fonts.len()).map_err(|_| {
            pyo3::exceptions::PyMemoryError::new_err("font listing allocation failed")
        })?;
        let mut bodies = std::collections::BTreeMap::new();
        for font in fonts {
            snapshots.push(PyEmbeddedTypeface::snapshot(py, font, &mut bodies)?);
        }
        Ok(PyTuple::new(py, snapshots)?.unbind())
    }
    /// Embeds one face of the typeface ``name``. ``font`` is the font file (path, ``bytes``, binary stream or an
    /// ``EmbeddedFont``), a single TrueType or OpenType face (an unreadable one, or one over 64 MiB, raises).
    /// ``kind`` is ``"regular"``, ``"bold"``, ``"italic"`` or ``"bold_italic"``; the face of that kind is replaced.
    /// ``license`` is required and must be authorized with a non-empty identity, else ``ValueError``: embedding is
    /// never silent.
    #[pyo3(signature = (name, font, kind="regular", *, license))]
    fn embed_font(
        &mut self,
        py: Python<'_>,
        name: &str,
        font: &Bound<'_, PyAny>,
        kind: &str,
        license: PyRef<'_, PyFontEmbeddingLicense>,
    ) -> PyResult<()> {
        let kind = checked_font_kind(kind)?;
        let license = checked_font_license(&license)?;
        let data = if let Ok(value) = font.extract::<PyRef<'_, PyEmbeddedFont>>() {
            let original = value.license.borrow(py);
            if original.authorized != license.authorized
                || original.identity != license.identity
                || checked_font_kind(value.kind)? != kind
            {
                return Err(PyValueError::new_err(
                    "authored font kind and license must match the embedding request",
                ));
            }
            checked_font_input(value.data.bind(py).as_any())?
        } else {
            checked_font_input(font)?
        };
        let mut candidate = self.inner.clone();
        candidate
            .embed_font(name, oxoffice_pptx::EmbeddedFont::new(kind, data, license))
            .map_err(|e| pptx_to_pyerr(py, e))?;
        self.publish_font_candidate(py, candidate, "Presentation.embed_font")
    }
    /// Removes the face ``kind`` of the typeface ``name`` and returns it as an ``EmbeddedFontFace``, or ``None`` when
    /// there was none.
    #[pyo3(signature = (name, kind="regular"))]
    fn remove_embedded_font(
        &mut self,
        py: Python<'_>,
        name: &str,
        kind: &str,
    ) -> PyResult<Option<Py<PyEmbeddedFontFace>>> {
        let kind = checked_font_kind(kind)?;
        let mut candidate = self.inner.clone();
        let removed = candidate
            .remove_embedded_font(name, kind)
            .map_err(|e| pptx_to_pyerr(py, e))?
            .map(|font| {
                PyEmbeddedFontFace::snapshot(py, font, &mut std::collections::BTreeMap::new())
            })
            .transpose()?;
        self.publish_font_candidate(py, candidate, "Presentation.remove_embedded_font")?;
        Ok(removed)
    }
    /// Removes the typeface ``name`` with all its faces and returns it as an ``EmbeddedTypeface``, or ``None`` when
    /// there was none.
    fn remove_font(
        &mut self,
        py: Python<'_>,
        name: &str,
    ) -> PyResult<Option<Py<PyEmbeddedTypeface>>> {
        let mut candidate = self.inner.clone();
        let removed = candidate
            .remove_font(name)
            .map_err(|e| pptx_to_pyerr(py, e))?
            .map(|font| {
                PyEmbeddedTypeface::snapshot(py, font, &mut std::collections::BTreeMap::new())
            })
            .transpose()?;
        self.publish_font_candidate(py, candidate, "Presentation.remove_font")?;
        Ok(removed)
    }

    /// Whether PowerPoint embeds the TrueType fonts the deck uses when it saves (``embedTrueTypeFonts``); ``None``
    /// when the file does not say. Assign ``True``, ``False`` or ``None``.
    #[getter]
    fn embed_true_type_fonts(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        self.inner
            .embed_true_type_fonts()
            .map_err(|e| pptx_to_pyerr(py, e))
    }
    #[setter]
    fn set_embed_true_type_fonts(&mut self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        let mut candidate = self.inner.clone();
        candidate
            .set_embed_true_type_fonts(value)
            .map_err(|e| pptx_to_pyerr(py, e))?;
        self.publish_font_candidate(py, candidate, "Presentation.set_embed_true_type_fonts")
    }
    /// Whether PowerPoint embeds only the characters used (``saveSubsetFonts``); ``None`` when the file does not say.
    /// Assign ``True``, ``False`` or ``None``.
    #[getter]
    fn save_subset_fonts(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        self.inner
            .save_subset_fonts()
            .map_err(|e| pptx_to_pyerr(py, e))
    }
    #[setter]
    fn set_save_subset_fonts(&mut self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        let mut candidate = self.inner.clone();
        candidate
            .set_save_subset_fonts(value)
            .map_err(|e| pptx_to_pyerr(py, e))?;
        self.publish_font_candidate(py, candidate, "Presentation.set_save_subset_fonts")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PptElementKind {
    Shape,
    Table,
    Cell,
    TextBody,
    Paragraph,
    Run,
    Slide,
    Layout,
    Master,
}

/// A checked physical XML owner. Snapshots are detached strings, while writes stage the native package and all owner
/// tokens before one publication.
#[pyclass(name = "Element", frozen)]
pub struct PyPptElement {
    presentation: Py<PyPresentation>,
    path: oxoffice_py_support::ContentPath,
    kind: PptElementKind,
}

impl PyPptElement {
    pub(crate) fn new_checked(
        py: Python<'_>,
        presentation: Py<PyPresentation>,
        path: oxoffice_py_support::ContentPath,
        kind: PptElementKind,
    ) -> PyResult<Py<Self>> {
        let element = Self {
            presentation,
            path,
            kind,
        };
        let owner = element.presentation.borrow(py);
        let path = element.checked_path(py, &owner)?;
        element.read_xml(py, &owner.inner, &path)?;
        drop(owner);
        Py::new(py, element)
    }

    fn checked_path(
        &self,
        py: Python<'_>,
        owner: &PyPresentation,
    ) -> PyResult<oxoffice_py_support::ContentPath> {
        crate::validate_path(py, owner, &self.path, "Element", ".element")?;
        let generation = self.path.owner_generation().ok_or_else(|| {
            pyo3::exceptions::PyNotImplementedError::new_err(
                "Element requires a physical XML owner",
            )
        })?;
        let actual = owner
            .owners
            .owner(generation)
            .ok_or_else(|| PyValueError::new_err("Element owner is absent"))?;
        let valid = matches!(
            (self.kind, &actual.address.physical),
            (
                PptElementKind::Shape | PptElementKind::Table,
                PhysicalOwner::Shape { .. }
            ) | (PptElementKind::Cell, PhysicalOwner::Cell { .. })
                | (PptElementKind::TextBody, PhysicalOwner::TextBody { .. })
                | (PptElementKind::Paragraph, PhysicalOwner::Paragraph { .. })
                | (PptElementKind::Run, PhysicalOwner::Run { .. })
                | (PptElementKind::Slide, PhysicalOwner::Slide(_))
                | (PptElementKind::Layout, PhysicalOwner::Layout(_))
                | (PptElementKind::Master, PhysicalOwner::Master(_))
        );
        if !valid {
            return Err(pyo3::exceptions::PyNotImplementedError::new_err(
                "Element is not backed by the requested physical XML owner",
            ));
        }
        owner
            .current_path(&self.path)
            .ok_or_else(|| PyValueError::new_err("Element owner is absent"))
    }

    fn read_xml(
        &self,
        py: Python<'_>,
        inner: &oxoffice_pptx::Presentation,
        path: &oxoffice_py_support::ContentPath,
    ) -> PyResult<Vec<u8>> {
        use oxoffice_py_support::PathSeg;
        let part = crate::shape::shape_owner(path)?;
        let shapes = path
            .segs
            .iter()
            .filter_map(|seg| {
                if let PathSeg::Shape(i) = seg {
                    Some(*i)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        let row = path.segs.iter().find_map(|seg| {
            if let PathSeg::Row(i) = seg {
                Some(*i)
            } else {
                None
            }
        });
        let col = path.segs.iter().find_map(|seg| {
            if let PathSeg::Cell(i) = seg {
                Some(*i)
            } else {
                None
            }
        });
        let cell = row.zip(col);
        let paragraph = path
            .segs
            .iter()
            .find_map(|seg| {
                if let PathSeg::Para(i) = seg {
                    Some(*i)
                } else {
                    None
                }
            })
            .unwrap_or(0);
        let run = path
            .segs
            .iter()
            .find_map(|seg| {
                if let PathSeg::Run(i) = seg {
                    Some(*i)
                } else {
                    None
                }
            })
            .unwrap_or(0);
        let result = match self.kind {
            PptElementKind::Shape => inner.shape_xml_at(part, &shapes),
            PptElementKind::Table => inner.table_xml_at(part, &shapes),
            PptElementKind::Cell => {
                let (r, c) = cell.ok_or_else(|| PyValueError::new_err("cell address is absent"))?;
                inner.cell_xml_at(part, &shapes, r, c)
            }
            PptElementKind::TextBody => inner.text_body_xml_at(part, &shapes, cell),
            PptElementKind::Paragraph => inner.paragraph_xml_at(part, &shapes, cell, paragraph),
            PptElementKind::Run => inner.run_xml_at(part, &shapes, cell, paragraph, run),
            PptElementKind::Slide => {
                let oxoffice_pptx::ShapeOwner::Slide(i) = part else {
                    return Err(PyValueError::new_err("slide address is absent"));
                };
                inner.slide_xml(i)
            }
            PptElementKind::Layout => {
                let oxoffice_pptx::ShapeOwner::Layout(i) = part else {
                    return Err(PyValueError::new_err("layout address is absent"));
                };
                inner.layout_xml(i)
            }
            PptElementKind::Master => {
                let oxoffice_pptx::ShapeOwner::Master(i) = part else {
                    return Err(PyValueError::new_err("master address is absent"));
                };
                inner.master_xml(i)
            }
        };
        result.map_err(|error| pptx_to_pyerr(py, error))
    }
    fn write_xml(
        &self,
        py: Python<'_>,
        inner: &mut oxoffice_pptx::Presentation,
        path: &oxoffice_py_support::ContentPath,
        xml: &str,
    ) -> PyResult<()> {
        let part = crate::shape::shape_owner(path)?;
        let shapes = path
            .segs
            .iter()
            .filter_map(|seg| {
                if let PathSeg::Shape(i) = seg {
                    Some(*i)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        let row = path.segs.iter().find_map(|seg| {
            if let PathSeg::Row(i) = seg {
                Some(*i)
            } else {
                None
            }
        });
        let col = path.segs.iter().find_map(|seg| {
            if let PathSeg::Cell(i) = seg {
                Some(*i)
            } else {
                None
            }
        });
        let cell = row.zip(col);
        let paragraph = path
            .segs
            .iter()
            .find_map(|seg| {
                if let PathSeg::Para(i) = seg {
                    Some(*i)
                } else {
                    None
                }
            })
            .unwrap_or(0);
        let run = path
            .segs
            .iter()
            .find_map(|seg| {
                if let PathSeg::Run(i) = seg {
                    Some(*i)
                } else {
                    None
                }
            })
            .unwrap_or(0);
        let result = match self.kind {
            PptElementKind::Shape => inner.replace_shape_xml_at(part, &shapes, xml),
            PptElementKind::Table => inner.replace_table_xml_at(part, &shapes, xml),
            PptElementKind::Cell => {
                let (r, c) = cell.ok_or_else(|| PyValueError::new_err("cell address is absent"))?;
                inner.replace_cell_xml_at(part, &shapes, r, c, xml)
            }
            PptElementKind::TextBody => inner.replace_text_body_xml_at(part, &shapes, cell, xml),
            PptElementKind::Paragraph => {
                inner.replace_paragraph_xml_at(part, &shapes, cell, paragraph, xml)
            }
            PptElementKind::Run => {
                inner.replace_run_xml_at(part, &shapes, cell, paragraph, run, xml)
            }
            PptElementKind::Slide => {
                let oxoffice_pptx::ShapeOwner::Slide(i) = part else {
                    return Err(PyValueError::new_err("slide address is absent"));
                };
                inner.replace_slide_xml(i, xml)
            }
            PptElementKind::Layout => {
                let oxoffice_pptx::ShapeOwner::Layout(i) = part else {
                    return Err(PyValueError::new_err("layout address is absent"));
                };
                inner.replace_layout_xml(i, xml)
            }
            PptElementKind::Master => {
                let oxoffice_pptx::ShapeOwner::Master(i) = part else {
                    return Err(PyValueError::new_err("master address is absent"));
                };
                inner.replace_master_xml(i, xml)
            }
        };
        result.map_err(|error| pptx_to_pyerr(py, error))
    }
}

#[pymethods]
impl PyPptElement {
    /// The XML of the element as a string, a detached snapshot: editing it changes nothing until ``replace_xml``.
    #[getter]
    fn xml(&self, py: Python<'_>) -> PyResult<String> {
        let owner = self.presentation.borrow(py);
        let path = self.checked_path(py, &owner)?;
        String::from_utf8(self.read_xml(py, &owner.inner, &path)?)
            .map_err(|_| PyValueError::new_err("physical XML snapshot is not UTF-8"))
    }

    /// Replaces the element with ``xml``, whose root must be the same element (namespace and name), with
    /// relationships it already has; it raises ``PptxError`` (``XmlError`` when the XML is malformed) and changes
    /// nothing when the check fails.
    fn replace_xml(&self, py: Python<'_>, xml: &str) -> PyResult<()> {
        let mut owner = self.presentation.borrow_mut(py);
        let path = self.checked_path(py, &owner)?;
        let before_xml = self.read_xml(py, &owner.inner, &path)?;
        // Native checked replacement has the same exact-snapshot no-op rule.
        if before_xml == xml.as_bytes() {
            return Ok(());
        }
        if self.kind == PptElementKind::Shape
            && prove_local_shape_xml(&owner.inner, &path, &before_xml, xml.as_bytes())?
        {
            let prepared = owner.prepare_shape_xml(&path)?;
            self.write_xml(py, &mut owner.inner, &path, xml)?;
            // The pre-native scalar witness establishes an actual change.
            // No fallible read, inventory discovery or fallback follows it.
            return owner.commit_shape_xml(prepared);
        }
        let before_structure = (self.kind == PptElementKind::Shape)
            .then(|| shape_structure(&owner.inner, &path))
            .transpose()?;
        let mut candidate = owner.inner.clone();
        self.write_xml(py, &mut candidate, &path, xml)?;
        let after_xml = self.read_xml(py, &candidate, &path)?;
        if before_xml == after_xml {
            return Ok(());
        }
        if let Some(before) = before_structure
            && before.has_table != shape_structure(&candidate, &path)?.has_table
        {
            return Err(pyo3::exceptions::PyNotImplementedError::new_err(
                "Shape.element.replace_xml does not support changing table payload presence",
            ));
        }
        let generation = self
            .path
            .owner_generation()
            .ok_or_else(|| PyValueError::new_err("Element owner is absent"))?;
        let survivors = owner.element_xml_survivors(&path, self.kind, generation)?;
        let prepared = owner.prepare_owners(
            &candidate,
            "Element.replace_xml",
            &survivors,
            false,
            false,
            false,
        )?;
        owner.publish_owners(candidate, prepared)
    }
}

// Physical addresses are current lookup locations, not lifetime identities.
#[derive(Clone, Copy)]
pub(crate) enum SlideOwnerEdit {
    Insert(usize),
    InsertMany { at: usize, count: usize },
    Remove(usize),
    Move { from: usize, to: usize },
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum PartIdentity {
    Slide(u32),
    Layout(String),
    Master(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum PhysicalOwner {
    Master(String),
    Slide(u32),
    Shape {
        slide: PartIdentity,
        id: Option<u32>,
        kind: oxoffice_pptx::ShapeKind,
    },
    Cell {
        slide: PartIdentity,
        table: Option<u32>,
        row: usize,
        column: usize,
    },
    Layout(String),
    TextBody {
        slide: PartIdentity,
        shape: Option<u32>,
        cell: Option<(usize, usize)>,
    },
    Paragraph {
        slide: PartIdentity,
        shape: Option<u32>,
        cell: Option<(usize, usize)>,
        index: usize,
    },
    Run {
        slide: PartIdentity,
        shape: Option<u32>,
        cell: Option<(usize, usize)>,
        paragraph: usize,
        index: usize,
    },
}

#[derive(Clone, Debug, PartialEq)]
struct OwnerAddress {
    physical: PhysicalOwner,
    path: smallvec::SmallVec<[oxoffice_py_support::PathSeg; 5]>,
    layout_index: Option<usize>,
    table: bool,
}

/// A stored owner's address within its part. A slide part's paths leave out
/// the leading `Slide(i)`, so a part whose slide moves is shared as it is;
/// the layout and master part keeps whole paths.
#[derive(Clone, Debug, PartialEq)]
struct PartAddress {
    physical: PhysicalOwner,
    local: smallvec::SmallVec<[oxoffice_py_support::PathSeg; 5]>,
    layout_index: Option<usize>,
    table: bool,
}

impl PartAddress {
    /// The stored form of a walked address of `part`.
    fn new(address: OwnerAddress, part: OwnerPart) -> Self {
        debug_assert_eq!(OwnerPart::of(&address.path), part, "owner address part");
        let local = match part {
            OwnerPart::Slide(_) => smallvec::SmallVec::from_slice(part.local_path(&address.path)),
            OwnerPart::Masters => address.path,
        };
        Self {
            physical: address.physical,
            local,
            layout_index: address.layout_index,
            table: address.table,
        }
    }
}

#[derive(Clone, Debug)]
struct LiveOwner {
    address: PartAddress,
    owner: oxoffice_py_support::RevisionState,
    text: oxoffice_py_support::RevisionState,
    xml_children: oxoffice_py_support::RevisionState,
    grid: Option<oxoffice_py_support::RevisionState>,
}

/// One owner's explicit survival proof.
/// A matching native ID never constructs this proof automatically.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OwnerSurvival {
    pub(crate) generation: u64,
    pub(crate) destination: smallvec::SmallVec<[oxoffice_py_support::PathSeg; 5]>,
    pub(crate) layout_index: Option<usize>,
    pub(crate) text_changed: bool,
    pub(crate) xml_children_changed: bool,
    pub(crate) grid_changed: bool,
}

/// An operation's explicit survival proofs. Omitted old generations are deleted.
pub(crate) struct OwnerProofs {
    /// How slide or layout ordinals move. Every owner of a part absent from
    /// `parts` survives unchanged at its path under this edit.
    edit: PartEdit,
    /// Parts whose surviving owners are exactly these proofs, in inventory order.
    parts: Vec<(OwnerPart, Vec<OwnerSurvival>)>,
}

#[derive(Clone, Copy)]
enum PartEdit {
    Unchanged,
    Slides(SlideOwnerEdit),
    RemoveLayout(usize),
}

impl PartEdit {
    /// Where a live slide ends up, or `None` when the edit removes it.
    fn slide_index(self, index: usize) -> Option<usize> {
        let Self::Slides(edit) = self else {
            return Some(index);
        };
        Some(match edit {
            SlideOwnerEdit::Insert(at) if index >= at => index + 1,
            SlideOwnerEdit::InsertMany { at, count } if index >= at => index
                .checked_add(count)
                .expect("native slide count was checked"),
            SlideOwnerEdit::Remove(at) if index == at => return None,
            SlideOwnerEdit::Remove(at) if index > at => index - 1,
            SlideOwnerEdit::Move { from, to } if index == from => to,
            SlideOwnerEdit::Move { from, to } if from < to && index > from && index <= to => {
                index - 1
            }
            SlideOwnerEdit::Move { from, to } if to < from && index >= to && index < from => {
                index + 1
            }
            _ => index,
        })
    }

    /// The proof of an owner this edit keeps unchanged, or `None` when it
    /// removes the owner's slide or layout.
    fn proof(self, owner: OwnerView<'_>) -> Option<OwnerSurvival> {
        let mut proof = OwnerSurvival {
            generation: owner.owner.generation(),
            destination: owner.path(),
            layout_index: owner.address.layout_index,
            text_changed: false,
            xml_children_changed: false,
            grid_changed: false,
        };
        match self {
            Self::Unchanged => {}
            Self::Slides(_) => {
                if let Some(PathSeg::Slide(index)) = proof.destination.first_mut() {
                    *index = self.slide_index(*index)?;
                }
            }
            Self::RemoveLayout(removed) => {
                if proof.layout_index == Some(removed)
                    || matches!(proof.destination.first(), Some(PathSeg::Layout(index)) if *index == removed)
                {
                    return None;
                }
                if let Some(index) = &mut proof.layout_index
                    && *index > removed
                {
                    *index -= 1;
                }
                if let Some(PathSeg::Layout(index)) = proof.destination.first_mut()
                    && *index > removed
                {
                    *index -= 1;
                }
            }
        }
        Some(proof)
    }
}

impl OwnerProofs {
    fn edit(edit: PartEdit) -> Self {
        Self {
            edit,
            parts: Vec::new(),
        }
    }

    /// The proofs of one live part's owners, in inventory order.
    fn for_part(
        &self,
        part: OwnerPart,
        owners: &PartOwners,
    ) -> PyResult<std::borrow::Cow<'_, [OwnerSurvival]>> {
        if let Some((_, proofs)) = self.parts.iter().find(|(listed, _)| *listed == part) {
            return Ok(std::borrow::Cow::Borrowed(proofs));
        }
        let mut proofs = Vec::new();
        proofs.try_reserve_exact(owners.owners.len()).map_err(|_| {
            pyo3::exceptions::PyMemoryError::new_err("owner proofs allocation failed")
        })?;
        proofs.extend(
            owners
                .owners
                .iter()
                .filter_map(|live| self.edit.proof(OwnerView { live, part })),
        );
        Ok(std::borrow::Cow::Owned(proofs))
    }
}

type OwnerPathKey = (
    smallvec::SmallVec<[oxoffice_py_support::PathSeg; 5]>,
    Option<usize>,
    bool,
);

struct PreparedShapeXml {
    revision: oxoffice_py_support::PreparedRevision,
    part: OwnerPart,
    updates: Vec<(usize, LiveOwner)>,
}

/// One part of the owner inventory: a slide, or every layout and master.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum OwnerPart {
    Slide(usize),
    Masters,
}

impl OwnerPart {
    /// The part that holds the owners under a path. Layout owners have an
    /// empty path and belong with the layout and master shapes.
    fn of(path: &[PathSeg]) -> Self {
        match path.first() {
            Some(PathSeg::Slide(index)) => Self::Slide(*index),
            _ => Self::Masters,
        }
    }

    /// A path of this part without its slide, as the part stores it.
    fn local_path(self, path: &[PathSeg]) -> &[PathSeg] {
        match self {
            Self::Slide(_) => path.get(1..).unwrap_or_default(),
            Self::Masters => path,
        }
    }

    /// The whole path of an owner this part stores at `local`.
    fn full_path(self, local: &[PathSeg]) -> smallvec::SmallVec<[PathSeg; 5]> {
        let mut path = smallvec::SmallVec::new();
        if let Self::Slide(index) = self {
            path.push(PathSeg::Slide(index));
        }
        path.extend_from_slice(local);
        path
    }
}

/// A stored owner seen from the part it sits in, which gives its whole path.
#[derive(Clone, Copy, Debug)]
struct OwnerView<'a> {
    live: &'a LiveOwner,
    part: OwnerPart,
}

impl std::ops::Deref for OwnerView<'_> {
    type Target = LiveOwner;

    fn deref(&self) -> &LiveOwner {
        self.live
    }
}

impl OwnerView<'_> {
    fn path(&self) -> smallvec::SmallVec<[PathSeg; 5]> {
        self.part.full_path(&self.live.address.local)
    }

    /// Whether the whole path starts with `prefix`, without building it.
    fn path_starts_with(&self, prefix: &[PathSeg]) -> bool {
        let local = &self.live.address.local;
        match (self.part, prefix.split_first()) {
            (OwnerPart::Slide(index), Some((first, rest))) => {
                *first == PathSeg::Slide(index) && local.starts_with(rest)
            }
            (OwnerPart::Slide(_), None) => true,
            (OwnerPart::Masters, _) => local.starts_with(prefix),
        }
    }
}

/// A key a part keeps for its whole life, whatever slide ordinal it moves
/// to. A part walked again gets a new one.
type PartKey = u64;

fn next_part_key() -> PartKey {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// The owners of one part in inventory order, with their local lookups.
#[derive(Clone, Debug, Default)]
struct PartOwners {
    key: PartKey,
    owners: Vec<LiveOwner>,
    by_path: HashMap<OwnerPathKey, usize>,
    shape_ids: HashMap<(PartIdentity, u32), usize>,
    /// The structural proof's refusal when the whole part survives unchanged:
    /// its first shape without an ID or with one the part repeats.
    refusal: Option<&'static str>,
}

impl PartOwners {
    fn new(owners: Vec<LiveOwner>) -> PyResult<Self> {
        let mut part = Self {
            key: next_part_key(),
            owners,
            ..Self::default()
        };
        let fail = |_| {
            pyo3::exceptions::PyMemoryError::new_err("PowerPoint owner index allocation failed")
        };
        part.by_path.try_reserve(part.owners.len()).map_err(fail)?;
        part.shape_ids
            .try_reserve(part.owners.len())
            .map_err(fail)?;
        for index in 0..part.owners.len() {
            part.index(index);
        }
        part.refusal = part.structural_refusal();
        Ok(part)
    }

    fn reserve(&mut self, additional: usize) -> PyResult<()> {
        let fail = |_| {
            pyo3::exceptions::PyMemoryError::new_err("PowerPoint owner index allocation failed")
        };
        self.owners.try_reserve(additional).map_err(fail)?;
        self.by_path.try_reserve(additional).map_err(fail)?;
        self.shape_ids.try_reserve(additional).map_err(fail)?;
        Ok(())
    }

    fn index(&mut self, index: usize) {
        let owner = &self.owners[index];
        let body = matches!(owner.address.physical, PhysicalOwner::TextBody { .. });
        self.by_path
            .entry((
                owner.address.local.clone(),
                owner.address.layout_index,
                body,
            ))
            .or_insert(index);
        if let PhysicalOwner::Shape {
            slide,
            id: Some(id),
            ..
        } = &owner.address.physical
        {
            *self.shape_ids.entry((slide.clone(), *id)).or_default() += 1;
        }
    }

    fn structural_refusal(&self) -> Option<&'static str> {
        self.owners
            .iter()
            .find_map(|owner| match &owner.address.physical {
                PhysicalOwner::Shape {
                    kind: oxoffice_pptx::ShapeKind::AlternateContent,
                    ..
                } => None,
                PhysicalOwner::Shape { id: None, .. } => {
                    Some("structural owner proof requires a shape id")
                }
                PhysicalOwner::Shape {
                    slide,
                    id: Some(id),
                    ..
                } => (self.shape_ids.get(&(slide.clone(), *id)) != Some(&1))
                    .then_some("structural owner proof has an ambiguous shape id"),
                _ => None,
            })
    }
}

/// The owner inventory in parts, one per slide in slide order, then the
/// layouts and masters. Untouched parts are shared with a prepared edit, and
/// so is a part whose slide only moved.
#[derive(Clone, Debug, Default)]
struct OwnerParts {
    slides: Vec<Arc<PartOwners>>,
    masters: Arc<PartOwners>,
    /// The slide ordinal of each slide part's key.
    positions: HashMap<PartKey, usize>,
}

impl OwnerParts {
    fn new(slides: Vec<Arc<PartOwners>>, masters: Arc<PartOwners>) -> PyResult<Self> {
        let mut positions = HashMap::new();
        positions.try_reserve(slides.len()).map_err(|_| {
            pyo3::exceptions::PyMemoryError::new_err("PowerPoint owner part allocation failed")
        })?;
        positions.extend(slides.iter().enumerate().map(|(at, part)| (part.key, at)));
        Ok(Self {
            slides,
            masters,
            positions,
        })
    }

    /// Where the part with this key sits.
    fn position(&self, key: PartKey) -> Option<OwnerPart> {
        if key == self.masters.key {
            return Some(OwnerPart::Masters);
        }
        self.positions.get(&key).copied().map(OwnerPart::Slide)
    }

    fn part(&self, part: OwnerPart) -> Option<&PartOwners> {
        match part {
            OwnerPart::Slide(index) => self.slides.get(index).map(|owners| &**owners),
            OwnerPart::Masters => Some(&self.masters),
        }
    }

    fn part_mut(&mut self, part: OwnerPart) -> Option<&mut PartOwners> {
        match part {
            OwnerPart::Slide(index) => self.slides.get_mut(index).map(Arc::make_mut),
            OwnerPart::Masters => Some(Arc::make_mut(&mut self.masters)),
        }
    }

    /// Every part in inventory order.
    fn iter(&self) -> impl Iterator<Item = (OwnerPart, &PartOwners)> {
        self.slides
            .iter()
            .enumerate()
            .map(|(index, owners)| (OwnerPart::Slide(index), &**owners))
            .chain(std::iter::once((OwnerPart::Masters, &*self.masters)))
    }

    fn len(&self) -> usize {
        self.iter().map(|(_, part)| part.owners.len()).sum()
    }

    fn owner_at(
        &self,
        path: &[PathSeg],
        layout_index: Option<usize>,
        body: bool,
    ) -> Option<OwnerView<'_>> {
        let part = OwnerPart::of(path);
        let owners = self.part(part)?;
        let key = (
            smallvec::SmallVec::from_slice(part.local_path(path)),
            layout_index,
            body,
        );
        Some(OwnerView {
            live: owners.owners.get(*owners.by_path.get(&key)?)?,
            part,
        })
    }
}

/// The live owner inventory with its generation and shape ID indexes.
#[derive(Debug, Default)]
struct OwnerInventory {
    parts: OwnerParts,
    /// Each owner's part key and index in that part. A part that moves
    /// keeps its key, so its owners keep their entries.
    by_generation: HashMap<u64, (PartKey, usize)>,
    shape_ids: HashMap<(PartIdentity, u32), usize>,
}

impl OwnerInventory {
    fn new(parts: OwnerParts) -> PyResult<Self> {
        let mut inventory = Self {
            parts,
            ..Self::default()
        };
        let fail = |_| {
            pyo3::exceptions::PyMemoryError::new_err("PowerPoint owner index allocation failed")
        };
        let parts = &inventory.parts;
        inventory
            .by_generation
            .try_reserve(parts.len())
            .map_err(fail)?;
        for (_, owners) in parts.iter() {
            for (index, owner) in owners.owners.iter().enumerate() {
                inventory
                    .by_generation
                    .insert(owner.owner.generation(), (owners.key, index));
            }
            for (key, count) in &owners.shape_ids {
                *inventory.shape_ids.entry(key.clone()).or_default() += count;
            }
        }
        Ok(inventory)
    }

    /// The part and index of the owner with this generation.
    fn locate(&self, generation: u64) -> Option<(OwnerPart, usize)> {
        let (key, index) = self.by_generation.get(&generation)?;
        Some((self.parts.position(*key)?, *index))
    }

    fn owner(&self, generation: u64) -> Option<OwnerView<'_>> {
        let (part, index) = self.locate(generation)?;
        Some(OwnerView {
            live: self.parts.part(part)?.owners.get(index)?,
            part,
        })
    }

    /// Reserves every index entry a prepared change adds, before its commit.
    fn reserve(&mut self, change: &InventoryChange) -> PyResult<()> {
        let fail = |_| {
            pyo3::exceptions::PyMemoryError::new_err("PowerPoint owner index allocation failed")
        };
        let mut owners = 0;
        let mut ids = 0;
        for part in &change.rebuilt {
            let part = change.parts.part(*part).expect("prepared inventory part");
            owners += part.owners.len();
            ids += part.shape_ids.len();
        }
        self.by_generation.try_reserve(owners).map_err(fail)?;
        self.shape_ids.try_reserve(ids).map_err(fail)?;
        Ok(())
    }

    /// Installs a prepared change. Nothing here can fail. Carried parts,
    /// moved or not, keep their keys and so their index entries.
    fn apply(&mut self, change: InventoryChange) {
        for part in &change.dropped {
            let owners = self.parts.part(*part).expect("dropped live part");
            for owner in &owners.owners {
                self.by_generation.remove(&owner.owner.generation());
            }
            for (key, count) in &owners.shape_ids {
                match self.shape_ids.get_mut(key) {
                    Some(total) if *total > *count => *total -= count,
                    _ => {
                        self.shape_ids.remove(key);
                    }
                }
            }
        }
        self.parts = change.parts;
        for part in &change.rebuilt {
            let owners = self.parts.part(*part).expect("rebuilt inventory part");
            for (index, owner) in owners.owners.iter().enumerate() {
                self.by_generation
                    .insert(owner.owner.generation(), (owners.key, index));
            }
            for (key, count) in &owners.shape_ids {
                *self.shape_ids.entry(key.clone()).or_default() += count;
            }
        }
        #[cfg(debug_assertions)]
        self.assert_indexes();
    }

    /// Debug builds check that the indexes kept by deltas match a rebuild,
    /// and that every part has its own key at its own position.
    #[cfg(debug_assertions)]
    fn assert_indexes(&self) {
        let rebuilt = Self::new(self.parts.clone()).expect("debug index rebuild");
        assert_eq!(
            self.by_generation, rebuilt.by_generation,
            "owner generation index"
        );
        assert_eq!(self.shape_ids, rebuilt.shape_ids, "shape ID index");
        let positions = &self.parts.positions;
        for (at, part) in self.parts.slides.iter().enumerate() {
            assert_eq!(
                positions.get(&part.key),
                Some(&at),
                "slide part key position"
            );
        }
        assert_eq!(
            positions.len(),
            self.parts.slides.len(),
            "one key per slide part"
        );
        assert!(
            !positions.contains_key(&self.parts.masters.key),
            "the master part has its own key"
        );
    }
}

/// A prepared inventory and the live parts it replaces.
struct InventoryChange {
    parts: OwnerParts,
    /// Live parts whose owners leave the indexes.
    dropped: Vec<OwnerPart>,
    /// Prepared parts walked again, whose owners enter the indexes.
    rebuilt: Vec<OwnerPart>,
}

/// The live parts a prepared edit keeps.
struct CarriedParts {
    /// For each candidate slide, the live slide whose part it keeps.
    slides: Vec<Option<usize>>,
    /// Whether the layout and master part is kept.
    masters: bool,
}

impl CarriedParts {
    fn none(candidate: &oxoffice_pptx::Presentation) -> Self {
        Self {
            slides: vec![None; candidate.len()],
            masters: false,
        }
    }

    /// For each live slide, whether a candidate part keeps it.
    fn kept_live_slides(&self, live_slides: usize) -> Vec<bool> {
        let mut kept = vec![false; live_slides];
        for from in self.slides.iter().flatten() {
            kept[*from] = true;
        }
        kept
    }

    /// Whether a candidate part is kept from the live inventory.
    fn keeps(&self, part: OwnerPart) -> bool {
        match part {
            OwnerPart::Slide(at) => self.slides.get(at).is_some_and(Option::is_some),
            OwnerPart::Masters => self.masters,
        }
    }
}

enum OwnerChanges {
    Replace(InventoryChange),
    /// Owners appended to one slide's part.
    Append(usize, Vec<LiveOwner>),
}

pub(crate) struct PreparedOwners {
    revision: oxoffice_py_support::PreparedRevision,
    owners: OwnerChanges,
    slides: oxoffice_py_support::RevisionState,
    layouts: oxoffice_py_support::RevisionState,
    masters: oxoffice_py_support::RevisionState,
    /// The generations this edit retires or replaces, in preparation order.
    #[cfg(debug_assertions)]
    retired: Vec<u64>,
}

/// Debug builds check that carrying parts over prepares what walking every
/// part prepares: the same error, or the same retired generations, owners,
/// generations and inventory scopes.
#[cfg(debug_assertions)]
fn assert_same_preparation(carried: &PyResult<PreparedOwners>, walked: &PyResult<PreparedOwners>) {
    let summary = |prepared: &PreparedOwners| {
        let OwnerChanges::Replace(change) = &prepared.owners else {
            unreachable!("a full preparation replaces the inventory");
        };
        let owners = change
            .parts
            .iter()
            .flat_map(|(part, owners)| {
                owners
                    .owners
                    .iter()
                    .map(move |live| OwnerView { live, part })
            })
            .map(|owner| {
                (
                    owner.path(),
                    owner.address.clone(),
                    owner.owner.generation(),
                    owner.text.generation(),
                    owner.xml_children.generation(),
                    owner
                        .grid
                        .as_ref()
                        .map(oxoffice_py_support::RevisionState::generation),
                )
            })
            .collect::<Vec<_>>();
        let scopes = [&prepared.slides, &prepared.layouts, &prepared.masters]
            .map(oxoffice_py_support::RevisionState::generation);
        (prepared.retired.clone(), owners, scopes)
    };
    match (carried, walked) {
        (Ok(carried), Ok(walked)) => {
            assert!(
                summary(carried) == summary(walked),
                "carried owner inventory differs from a full walk"
            );
        }
        (Err(carried), Err(walked)) => assert_eq!(carried.to_string(), walked.to_string()),
        _ => panic!(
            "carried and walked owner inventories disagree: {:?} {:?}",
            carried.as_ref().err(),
            walked.as_ref().err()
        ),
    }
}
fn text_owner_addresses(
    frame: oxoffice_pptx::TextFrameRef<'_>,
    slide: PartIdentity,
    shape: Option<u32>,
    cell: Option<(usize, usize)>,
    path: smallvec::SmallVec<[PathSeg; 5]>,
    out: &mut Vec<OwnerAddress>,
) -> PyResult<()> {
    out.try_reserve(1).map_err(|_| {
        pyo3::exceptions::PyMemoryError::new_err("text body owner allocation failed")
    })?;
    out.push(OwnerAddress {
        physical: PhysicalOwner::TextBody {
            slide: slide.clone(),
            shape,
            cell,
        },
        path: path.clone(),
        layout_index: None,
        table: false,
    });
    for index in 0..frame.paragraph_count() {
        let paragraph = frame
            .paragraph(index)
            .ok_or_else(|| PyValueError::new_err("physical paragraph is absent"))?;
        let mut paragraph_path = path.clone();
        paragraph_path.try_reserve(1).map_err(|_| {
            pyo3::exceptions::PyMemoryError::new_err("paragraph owner path allocation failed")
        })?;
        paragraph_path.push(PathSeg::Para(index));
        out.try_reserve(1).map_err(|_| {
            pyo3::exceptions::PyMemoryError::new_err("paragraph owner allocation failed")
        })?;
        out.push(OwnerAddress {
            physical: PhysicalOwner::Paragraph {
                slide: slide.clone(),
                shape,
                cell,
                index,
            },
            path: paragraph_path.clone(),
            layout_index: None,
            table: false,
        });
        for run in 0..paragraph.run_count() {
            let mut run_path = paragraph_path.clone();
            run_path.try_reserve(1).map_err(|_| {
                pyo3::exceptions::PyMemoryError::new_err("run owner path allocation failed")
            })?;
            run_path.push(PathSeg::Run(run));
            out.try_reserve(1).map_err(|_| {
                pyo3::exceptions::PyMemoryError::new_err("run owner allocation failed")
            })?;
            out.push(OwnerAddress {
                physical: PhysicalOwner::Run {
                    slide: slide.clone(),
                    shape,
                    cell,
                    paragraph: index,
                    index: run,
                },
                path: run_path,
                layout_index: None,
                table: false,
            });
        }
    }
    Ok(())
}
fn shape_owner_addresses(
    shape: oxoffice_pptx::ShapeRef<'_>,
    slide: PartIdentity,
    path: smallvec::SmallVec<[PathSeg; 5]>,
    out: &mut Vec<OwnerAddress>,
) -> PyResult<()> {
    // AlternateContent remains an opaque physical owner. Its fallback
    // children cannot become mutable addresses by traversing this inventory.
    out.try_reserve(1).map_err(|_| {
        pyo3::exceptions::PyMemoryError::new_err("owner inventory allocation failed")
    })?;
    out.push(OwnerAddress {
        physical: PhysicalOwner::Shape {
            slide: slide.clone(),
            id: shape.non_visual_id(),
            kind: shape.kind(),
        },
        path: path.clone(),
        layout_index: None,
        table: shape.table().is_some(),
    });
    if let Some(frame) = shape.text_frame() {
        text_owner_addresses(
            frame,
            slide.clone(),
            shape.non_visual_id(),
            None,
            path.clone(),
            out,
        )?;
    }
    if let Some(table) = shape.table() {
        for row in 0..table.row_count() {
            for column in 0..table.column_count() {
                let Some(cell) = table.cell(row, column) else {
                    continue;
                };
                let mut cell_path = path.clone();
                cell_path.try_reserve(2).map_err(|_| {
                    pyo3::exceptions::PyMemoryError::new_err("cell owner path allocation failed")
                })?;
                cell_path.extend([PathSeg::Row(row), PathSeg::Cell(column)]);
                out.try_reserve(1).map_err(|_| {
                    pyo3::exceptions::PyMemoryError::new_err("cell inventory allocation failed")
                })?;
                out.push(OwnerAddress {
                    physical: PhysicalOwner::Cell {
                        slide: slide.clone(),
                        table: shape.non_visual_id(),
                        row,
                        column,
                    },
                    path: cell_path.clone(),
                    layout_index: None,
                    table: false,
                });
                if let Some(frame) = cell.text_frame() {
                    text_owner_addresses(
                        frame,
                        slide.clone(),
                        shape.non_visual_id(),
                        Some((row, column)),
                        cell_path,
                        out,
                    )?;
                }
            }
        }
    }
    if shape.kind() == oxoffice_pptx::ShapeKind::Group {
        for (index, child) in shape.children().enumerate() {
            let mut nested = path.clone();
            nested.try_reserve(1).map_err(|_| {
                pyo3::exceptions::PyMemoryError::new_err("owner path allocation failed")
            })?;
            nested.push(PathSeg::Shape(index));
            shape_owner_addresses(child, slide.clone(), nested, out)?;
        }
    }
    Ok(())
}

/// The owners of one slide part: the slide and its shapes.
fn slide_owner_addresses(
    inner: &oxoffice_pptx::Presentation,
    index: usize,
    out: &mut Vec<OwnerAddress>,
) -> PyResult<()> {
    let slide = inner
        .slide(index)
        .ok_or_else(|| PyValueError::new_err("slide owner is absent"))?;
    out.try_reserve(1).map_err(|_| {
        pyo3::exceptions::PyMemoryError::new_err("owner inventory allocation failed")
    })?;
    out.push(OwnerAddress {
        physical: PhysicalOwner::Slide(slide.id()),
        path: smallvec![PathSeg::Slide(index)],
        layout_index: None,
        table: false,
    });
    for (shape_index, shape) in slide.shapes().enumerate() {
        shape_owner_addresses(
            shape,
            PartIdentity::Slide(slide.id()),
            smallvec![PathSeg::Slide(index), PathSeg::Shape(shape_index)],
            out,
        )?;
    }
    Ok(())
}

/// The owners of the layout and master part: every layout, then the layout
/// shapes, then each master with its shapes.
fn master_owner_addresses(
    inner: &oxoffice_pptx::Presentation,
    out: &mut Vec<OwnerAddress>,
) -> PyResult<()> {
    for index in 0..inner.layout_count() {
        // Originating layout parts provide physical ownership independently of order.
        let part = inner
            .layout_part_name(index)
            .ok_or_else(|| pyo3::exceptions::PyValueError::new_err("layout owner is absent"))?;
        out.try_reserve(1).map_err(|_| {
            pyo3::exceptions::PyMemoryError::new_err("owner inventory allocation failed")
        })?;
        out.push(OwnerAddress {
            physical: PhysicalOwner::Layout(part.to_owned()),
            path: smallvec![],
            layout_index: Some(index),
            table: false,
        });
    }
    for index in 0..inner.layout_count() {
        let part = inner
            .layout_part_name(index)
            .expect("layout inventory")
            .to_owned();
        for (shape_index, _) in inner
            .layout(index)
            .expect("layout inventory")
            .common_slide_data
            .shape_tree
            .children
            .iter()
            .enumerate()
        {
            shape_owner_addresses(
                inner
                    .part_shape_at(oxoffice_pptx::ShapeOwner::Layout(index), &[shape_index])
                    .map_err(|e| PyValueError::new_err(e.to_string()))?,
                PartIdentity::Layout(part.clone()),
                smallvec![PathSeg::Layout(index), PathSeg::Shape(shape_index)],
                out,
            )?;
        }
    }
    for index in 0..inner.master_count() {
        let part = inner
            .slide_master_part_name(index)
            .map_err(|e| PyValueError::new_err(e.to_string()))?
            .ok_or_else(|| PyValueError::new_err("master owner absent"))?;
        out.try_reserve(1).map_err(|_| {
            pyo3::exceptions::PyMemoryError::new_err("master owner allocation failed")
        })?;
        out.push(OwnerAddress {
            physical: PhysicalOwner::Master(part.clone()),
            path: smallvec![PathSeg::Master(index)],
            layout_index: None,
            table: false,
        });
        if let Some(master) = inner.master(index) {
            for shape_index in 0..master.common_slide_data.shape_tree.children.len() {
                shape_owner_addresses(
                    inner
                        .part_shape_at(oxoffice_pptx::ShapeOwner::Master(index), &[shape_index])
                        .map_err(|e| PyValueError::new_err(e.to_string()))?,
                    PartIdentity::Master(part.clone()),
                    smallvec![PathSeg::Master(index), PathSeg::Shape(shape_index)],
                    out,
                )?;
            }
        }
    }
    Ok(())
}

impl PyPresentation {
    /// Fallible construction before any Python handles can escape.
    fn from_presentation_owned(inner: oxoffice_pptx::Presentation) -> PyResult<Self> {
        use oxoffice_py_support::RevisionScope as S;
        let mut addresses = Vec::new();
        let mut slide_ends = Vec::new();
        for index in 0..inner.len() {
            slide_owner_addresses(&inner, index, &mut addresses)?;
            slide_ends.push(addresses.len());
        }
        master_owner_addresses(&inner, &mut addresses)?;
        let mut kinds = vec![S::SlideInventory, S::LayoutInventory, S::MasterInventory];
        for address in &addresses {
            kinds.try_reserve(4).map_err(|_| {
                pyo3::exceptions::PyMemoryError::new_err("owner scopes allocation failed")
            })?;
            kinds.extend([S::Owner, S::Text, S::Text]);
            if address.table {
                kinds.push(S::Grid);
            }
        }
        let mut revisions = oxoffice_py_support::RevisionCounter::new();
        let mut states = revisions
            .initialize_scopes(&kinds)
            .map_err(oxoffice_py_support::revision_to_pyerr)?
            .into_iter();
        let slides = states
            .next()
            .expect("three inventory scopes were initialized");
        let layouts = states
            .next()
            .expect("three inventory scopes were initialized");
        let masters = states
            .next()
            .expect("three inventory scopes were initialized");
        let mut slide_parts = Vec::new();
        let mut owners = Vec::new();
        for (at, address) in addresses.into_iter().enumerate() {
            while slide_parts.len() < slide_ends.len() && at == slide_ends[slide_parts.len()] {
                slide_parts.push(Arc::new(PartOwners::new(std::mem::take(&mut owners))?));
            }
            let part = if slide_parts.len() < slide_ends.len() {
                OwnerPart::Slide(slide_parts.len())
            } else {
                OwnerPart::Masters
            };
            let owner = states.next().expect("owner scope was initialized");
            let text = states.next().expect("text scope was initialized");
            let xml_children = states.next().expect("XML child scope was initialized");
            let grid = address
                .table
                .then(|| states.next().expect("table grid scope was initialized"));
            owners.try_reserve(1).map_err(|_| {
                pyo3::exceptions::PyMemoryError::new_err("owner inventory allocation failed")
            })?;
            owners.push(LiveOwner {
                address: PartAddress::new(address, part),
                owner,
                text,
                xml_children,
                grid,
            });
        }
        while slide_parts.len() < slide_ends.len() {
            slide_parts.push(Arc::new(PartOwners::new(std::mem::take(&mut owners))?));
        }
        let parts = OwnerParts::new(slide_parts, Arc::new(PartOwners::new(owners)?))?;
        Ok(Self {
            inner,
            revisions,
            owners: OwnerInventory::new(parts)?,
            gradient_stops: Vec::new(),
            next_gradient_stop: 0,
            slides,
            layouts,
            masters,
        })
    }

    fn indexed_owner_at(
        &self,
        path: &[oxoffice_py_support::PathSeg],
        layout_index: Option<usize>,
        body: bool,
    ) -> Option<OwnerView<'_>> {
        self.owners.parts.owner_at(path, layout_index, body)
    }

    fn owner_at(
        &self,
        path: &[oxoffice_py_support::PathSeg],
        layout_index: Option<usize>,
    ) -> Option<OwnerView<'_>> {
        self.indexed_owner_at(path, layout_index, false)
    }

    fn body_owner_at(&self, path: &[oxoffice_py_support::PathSeg]) -> Option<OwnerView<'_>> {
        self.indexed_owner_at(path, None, true)
    }

    pub(crate) fn current_path(
        &self,
        captured: &oxoffice_py_support::ContentPath,
    ) -> Option<oxoffice_py_support::ContentPath> {
        use oxoffice_py_support::PathSeg;
        if !captured.belongs_to(&self.revisions) {
            return None;
        }
        let Some(generation) = captured.owner_generation() else {
            return Some(captured.clone());
        };
        let owner = self.owners.owner(generation)?;
        let mut path = captured.clone();
        let end = match &owner.address.physical {
            PhysicalOwner::TextBody { cell, .. } => {
                let native_path =
                    oxoffice_py_support::ContentPath::new(owner.path(), self.revisions.current());
                let shape = crate::shape::native_shape_ref_at(&self.inner, &native_path)?;
                let exists = match cell {
                    Some((row, column)) => {
                        shape.table()?.cell(*row, *column)?.text_frame().is_some()
                    }
                    None => shape.text_frame().is_some(),
                };
                if !exists {
                    return None;
                }
                captured
                    .segs
                    .iter()
                    .rposition(|seg| matches!(seg, PathSeg::Shape(_) | PathSeg::Cell(_)))?
            }
            PhysicalOwner::Paragraph { .. } => captured
                .segs
                .iter()
                .rposition(|seg| matches!(seg, PathSeg::Para(_)))?,
            PhysicalOwner::Run { .. } => captured
                .segs
                .iter()
                .rposition(|seg| matches!(seg, PathSeg::Run(_)))?,
            PhysicalOwner::Cell { .. } => captured
                .segs
                .iter()
                .rposition(|seg| matches!(seg, PathSeg::Cell(_)))?,
            PhysicalOwner::Shape { .. } => captured
                .segs
                .iter()
                .rposition(|seg| matches!(seg, PathSeg::Shape(_)))?,
            PhysicalOwner::Slide(_) => captured
                .segs
                .iter()
                .position(|seg| matches!(seg, PathSeg::Slide(_)))?,
            PhysicalOwner::Layout(_) => {
                if let Some(index) = owner.address.layout_index {
                    for segment in &mut path.segs {
                        if let PathSeg::Layout(at) = segment {
                            *at = index;
                        }
                    }
                }
                return Some(path);
            }
            PhysicalOwner::Master(_) => captured
                .segs
                .iter()
                .position(|seg| matches!(seg, PathSeg::Master(_)))?,
        };
        let suffix = captured.segs.iter().skip(end + 1).copied();
        path.segs = owner.path();
        path.segs.extend(suffix);
        Some(path)
    }

    /// ID-based native operations require one qualified current physical owner.
    /// A parsed duplicate ID remains inspectable but cannot select another shape.
    pub(crate) fn checked_shape_id(
        &self,
        path: &oxoffice_py_support::ContentPath,
    ) -> PyResult<u32> {
        let current = self
            .current_path(path)
            .ok_or_else(|| pyo3::exceptions::PyIndexError::new_err("shape owner is absent"))?;
        let owner = self.owner_at(&current.segs, None).ok_or_else(|| {
            pyo3::exceptions::PyValueError::new_err("shape is not a modeled mutable owner")
        })?;
        let PhysicalOwner::Shape {
            slide,
            id: Some(id),
            kind,
        } = &owner.address.physical
        else {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "shape has no qualified id",
            ));
        };
        if *kind == oxoffice_pptx::ShapeKind::AlternateContent
            || self.owners.shape_ids.get(&(slide.clone(), *id)) != Some(&1)
        {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "shape id is ambiguous or read-only",
            ));
        }
        Ok(*id)
    }

    pub(crate) fn capture_path(
        &self,
        segs: smallvec::SmallVec<[oxoffice_py_support::PathSeg; 5]>,
        descendants: Option<oxoffice_py_support::RevisionScope>,
    ) -> PyResult<oxoffice_py_support::ContentPath> {
        self.capture_owner_path(
            &self.owners.parts,
            &self.slides,
            self.revisions.current(),
            segs,
            (descendants, false, false),
        )
    }

    pub(crate) fn capture_prepared_path(
        &self,
        prepared: &PreparedOwners,
        segs: smallvec::SmallVec<[oxoffice_py_support::PathSeg; 5]>,
        descendants: Option<oxoffice_py_support::RevisionScope>,
    ) -> PyResult<oxoffice_py_support::ContentPath> {
        match &prepared.owners {
            OwnerChanges::Replace(change) => self.capture_owner_path(
                &change.parts,
                &prepared.slides,
                prepared.revision.committed_serial(),
                segs,
                (descendants, false, false),
            ),
            OwnerChanges::Append(appended_to, owners) => {
                use oxoffice_py_support::PathSeg;
                let [PathSeg::Slide(slide), PathSeg::Shape(_)] = segs.as_slice() else {
                    return Err(PyValueError::new_err("append requires a root shape owner"));
                };
                if descendants.is_some() {
                    return Err(PyValueError::new_err(
                        "append does not capture descendant views",
                    ));
                }
                let part = self
                    .owner_at(&[PathSeg::Slide(*slide)], None)
                    .ok_or_else(|| PyValueError::new_err("append slide owner is absent"))?;
                let shape = owners
                    .iter()
                    .find(|owner| {
                        slide == appended_to
                            && owner.address.local.as_slice() == &segs[1..]
                            && matches!(owner.address.physical, PhysicalOwner::Shape { .. })
                    })
                    .ok_or_else(|| PyValueError::new_err("append shape owner is absent"))?;
                let mut path = self
                    .revisions
                    .capture_scopes(segs, &[part.owner.clone(), shape.owner.clone()])
                    .map_err(oxoffice_py_support::revision_to_pyerr)?;
                path.revision = prepared.revision.committed_serial();
                Ok(path)
            }
        }
    }

    pub(crate) fn capture_text_body_path(
        &self,
        segs: smallvec::SmallVec<[oxoffice_py_support::PathSeg; 5]>,
        descendants: Option<oxoffice_py_support::RevisionScope>,
    ) -> PyResult<oxoffice_py_support::ContentPath> {
        self.capture_owner_path(
            &self.owners.parts,
            &self.slides,
            self.revisions.current(),
            segs,
            (descendants, true, false),
        )
    }

    pub(crate) fn capture_xml_children_path(
        &self,
        segs: smallvec::SmallVec<[oxoffice_py_support::PathSeg; 5]>,
    ) -> PyResult<oxoffice_py_support::ContentPath> {
        self.capture_owner_path(
            &self.owners.parts,
            &self.slides,
            self.revisions.current(),
            segs,
            (None, false, true),
        )
    }

    fn capture_owner_path(
        &self,
        parts: &OwnerParts,
        slides: &oxoffice_py_support::RevisionState,
        serial: u64,
        segs: smallvec::SmallVec<[oxoffice_py_support::PathSeg; 5]>,
        selection: (Option<oxoffice_py_support::RevisionScope>, bool, bool),
    ) -> PyResult<oxoffice_py_support::ContentPath> {
        use oxoffice_py_support::PathSeg;
        let (descendants, select_body, xml_children) = selection;
        let owner_at = |path: &[PathSeg], layout_index: Option<usize>, body: bool| {
            parts.owner_at(path, layout_index, body)
        };
        if segs.is_empty() {
            let mut path = self
                .revisions
                .capture_scopes(segs, std::slice::from_ref(slides))
                .map_err(oxoffice_py_support::revision_to_pyerr)?;
            path.revision = serial;
            return Ok(path);
        }
        let physical = segs
            .iter()
            .filter(|seg| {
                matches!(
                    seg,
                    PathSeg::Slide(_) | PathSeg::Layout(_) | PathSeg::Master(_) | PathSeg::Shape(_)
                )
            })
            .copied()
            .collect::<smallvec::SmallVec<[PathSeg; 5]>>();
        let cell = segs.iter().any(|seg| matches!(seg, PathSeg::Row(_)))
            && segs.iter().any(|seg| matches!(seg, PathSeg::Cell(_)));
        let styled = segs.iter().any(|seg| matches!(seg, PathSeg::TextStyle(_)));
        let node = !styled
            && segs
                .iter()
                .any(|seg| matches!(seg, PathSeg::Para(_) | PathSeg::Run(_)));
        let base = if cell {
            segs.iter()
                .filter(|seg| !matches!(seg, PathSeg::Para(_) | PathSeg::Run(_)))
                .copied()
                .collect::<smallvec::SmallVec<[PathSeg; 5]>>()
        } else {
            physical.clone()
        };
        let owner_path = if node { segs.clone() } else { base.clone() };
        // An absent cell body has one established virtual paragraph view. It
        // remains bound to the cell, never inventing a physical paragraph.
        let virtual_cell = cell
            && node
            && !select_body
            && segs.last() == Some(&PathSeg::Para(0))
            && owner_at(&base, None, true).is_none();
        let direct = if virtual_cell {
            owner_at(&base, None, false)
        } else {
            match owner_path.as_slice() {
                [PathSeg::Layout(index)] if !select_body => owner_at(&[], Some(*index), false),
                _ => owner_at(&owner_path, None, select_body),
            }
        };
        let owner = match direct {
            Some(owner) => owner,
            None => {
                // An opaque ancestor shares the first segment, so its part.
                let owner_part = OwnerPart::of(&owner_path);
                let local = owner_part.local_path(&owner_path);
                let opaque_parent = !select_body
                    && parts.part(owner_part).is_some_and(|part| {
                        part.owners.iter().any(|owner| {
                            matches!(
                                &owner.address.physical,
                                PhysicalOwner::Shape {
                                    kind: oxoffice_pptx::ShapeKind::AlternateContent,
                                    ..
                                }
                            ) && local.starts_with(&owner.address.local)
                                && local.len() > owner.address.local.len()
                        })
                    });
                if opaque_parent && serial == self.revisions.current() {
                    return Ok(self.revisions.capture(segs));
                }
                if select_body {
                    return Err(pyo3::exceptions::PyNotImplementedError::new_err(
                        "TextFrame.element requires an existing physical text body, not a virtual cell or inherited text-style view",
                    ));
                }
                return Err(pyo3::exceptions::PyIndexError::new_err(
                    "physical XML owner is absent",
                ));
            }
        };
        let part_path = physical
            .first()
            .copied()
            .into_iter()
            .collect::<smallvec::SmallVec<[PathSeg; 5]>>();
        let part = match part_path.as_slice() {
            [PathSeg::Layout(index)] => owner_at(&[], Some(*index), false),
            _ => owner_at(&part_path, None, false),
        }
        .ok_or_else(|| pyo3::exceptions::PyIndexError::new_err("part owner is absent"))?;
        let mut scopes = smallvec::SmallVec::<[oxoffice_py_support::RevisionState; 4]>::new();
        scopes.try_reserve(segs.len() + 4).map_err(|_| {
            pyo3::exceptions::PyMemoryError::new_err("captured owner scopes allocation failed")
        })?;
        scopes.push(part.owner.clone());
        let mut prefix = smallvec::SmallVec::<[PathSeg; 5]>::new();
        prefix.try_reserve(segs.len()).map_err(|_| {
            pyo3::exceptions::PyMemoryError::new_err("captured owner path allocation failed")
        })?;
        for segment in &segs {
            prefix.push(*segment);
            if matches!(segment, PathSeg::Para(_)) && !styled && !virtual_cell {
                let body = owner_at(&base, None, true).ok_or_else(|| {
                    pyo3::exceptions::PyIndexError::new_err("text body owner is absent")
                })?;
                if !scopes.iter().any(|state| state.same_state(&body.owner)) {
                    scopes.push(body.owner.clone());
                }
            }
            if matches!(
                segment,
                PathSeg::Shape(_) | PathSeg::Cell(_) | PathSeg::Para(_) | PathSeg::Run(_)
            ) && !styled
                && (!matches!(segment, PathSeg::Shape(_)) || prefix == physical)
                && let Some(ancestor) = owner_at(&prefix, None, false)
                && !scopes.iter().any(|state| state.same_state(&ancestor.owner))
            {
                scopes.push(ancestor.owner.clone());
            }
        }
        if !scopes.iter().any(|state| state.same_state(&owner.owner)) {
            scopes.push(owner.owner.clone());
        }
        if descendants == Some(oxoffice_py_support::RevisionScope::Grid)
            || cell
            || segs.iter().any(|seg| matches!(seg, PathSeg::Row(_)))
        {
            let table = owner_at(&physical, None, false)
                .ok_or_else(|| pyo3::exceptions::PyIndexError::new_err("table owner is absent"))?;
            scopes.push(
                table
                    .grid
                    .as_ref()
                    .ok_or_else(|| PyValueError::new_err("owner has no table grid"))?
                    .clone(),
            );
        }
        if descendants == Some(oxoffice_py_support::RevisionScope::Text) || virtual_cell || styled {
            scopes.push(owner.text.clone());
        }
        if xml_children || virtual_cell || styled {
            scopes.push(owner.xml_children.clone());
        }
        let mut path = self
            .revisions
            .capture_scopes(segs, &scopes)
            .map_err(oxoffice_py_support::revision_to_pyerr)?;
        path.revision = serial;
        Ok(path)
    }

    pub(crate) fn capture_layout(
        &self,
        index: usize,
    ) -> PyResult<oxoffice_py_support::ContentPath> {
        let owner = self
            .owner_at(&[], Some(index))
            .ok_or_else(|| pyo3::exceptions::PyIndexError::new_err("layout owner is absent"))?;
        self.revisions
            .capture_scopes(smallvec![], std::slice::from_ref(&owner.owner))
            .map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))
    }

    pub(crate) fn current_layout_index(
        &self,
        path: &oxoffice_py_support::ContentPath,
    ) -> Option<usize> {
        self.owners
            .owner(path.owner_generation()?)?
            .address
            .layout_index
    }

    /// Build the candidate inventory, checking all survival proofs.
    /// It never infers that an ID still names the same incarnation.
    ///
    /// A part whose native records the candidate still shares, and whose
    /// owners all survive unchanged, is kept. Every other part is walked
    /// again, so the work follows the parts an edit touches.
    pub(crate) fn prepare_owners(
        &self,
        candidate: &oxoffice_pptx::Presentation,
        operation: &'static str,
        preserved: &OwnerProofs,
        slides_changed: bool,
        layouts_changed: bool,
        masters_changed: bool,
    ) -> PyResult<PreparedOwners> {
        let changed = [slides_changed, layouts_changed, masters_changed];
        let carried = self.carried_parts(candidate, preserved);
        let prepared = self.prepare_parts(candidate, operation, preserved, &carried, changed);
        // Debug builds, which run the binding tests, check that carrying
        // parts over prepares exactly what walking every part prepares.
        #[cfg(debug_assertions)]
        if carried.masters || carried.slides.iter().any(Option::is_some) {
            let walked = {
                let none = CarriedParts::none(candidate);
                self.prepare_parts(candidate, operation, preserved, &none, changed)
            };
            assert_same_preparation(&prepared, &walked);
        }
        prepared
    }

    /// The live parts a candidate keeps: those whose native records it
    /// shares, at the ordinal the proofs move them to, without an explicit
    /// proof. Any doubt walks every part.
    fn carried_parts(
        &self,
        candidate: &oxoffice_pptx::Presentation,
        proofs: &OwnerProofs,
    ) -> CarriedParts {
        let walk_all = CarriedParts::none(candidate);
        // Shape ID counts stay local to a part while slide IDs are unique.
        let unique = |inner: &oxoffice_pptx::Presentation| {
            let mut ids = HashSet::new();
            inner.slides().all(|slide| ids.insert(slide.id()))
        };
        if self.owners.parts.slides.len() != self.inner.len()
            || !unique(&self.inner)
            || !unique(candidate)
        {
            return walk_all;
        }
        let listed = proofs
            .parts
            .iter()
            .map(|(part, _)| *part)
            .collect::<HashSet<_>>();
        let slides = candidate
            .unchanged_slides_since(&self.inner)
            .into_iter()
            .enumerate()
            .map(|(at, origin)| {
                origin.filter(|from| {
                    proofs.edit.slide_index(*from) == Some(at)
                        && !listed.contains(&OwnerPart::Slide(*from))
                })
            })
            .collect::<Vec<_>>();
        // Master part names come from the presentation relationships, not
        // from the master records, so they are compared too.
        let masters = !matches!(proofs.edit, PartEdit::RemoveLayout(_))
            && !listed.contains(&OwnerPart::Masters)
            && candidate.unchanged_layouts_and_masters_since(&self.inner)
            && (0..candidate.master_count()).all(|index| {
                let live = self.owners.parts.owner_at(&[PathSeg::Master(index)], None, false);
                matches!(
                    (live.map(|owner| &owner.live.address.physical), candidate.slide_master_part_name(index)),
                    (Some(PhysicalOwner::Master(live)), Ok(Some(part))) if *live == part
                )
            });
        let carried = CarriedParts { slides, masters };
        // Explicit proofs must prove owners of their own part and land in a
        // part walked again, as every proof of a full walk does.
        for (part, list) in &proofs.parts {
            for proof in list {
                let own = self
                    .owners
                    .locate(proof.generation)
                    .is_some_and(|(at, _)| at == *part);
                if !own || carried.keeps(OwnerPart::of(&proof.destination)) {
                    return walk_all;
                }
            }
        }
        carried
    }

    fn prepare_parts(
        &self,
        candidate: &oxoffice_pptx::Presentation,
        operation: &'static str,
        proofs: &OwnerProofs,
        carried: &CarriedParts,
        [slides_changed, layouts_changed, masters_changed]: [bool; 3],
    ) -> PyResult<PreparedOwners> {
        use oxoffice_py_support::RevisionScope as S;
        let fail = |message: &str| pyo3::exceptions::PyValueError::new_err(message.to_owned());
        let live = &self.owners.parts;
        let kept = carried.kept_live_slides(live.slides.len());
        let kept_part = |part: OwnerPart| match part {
            OwnerPart::Slide(index) => kept[index],
            OwnerPart::Masters => carried.masters,
        };
        // Live parts nothing carries over, with the proofs of their owners.
        let mut old_parts = Vec::new();
        for (part, owners) in live.iter() {
            if !kept_part(part) {
                old_parts.push((part, owners, proofs.for_part(part, owners)?));
            }
        }
        // Candidate parts walked again, in inventory order.
        let mut new_parts = Vec::new();
        for (at, origin) in carried.slides.iter().enumerate() {
            if origin.is_none() {
                let mut addresses = Vec::new();
                slide_owner_addresses(candidate, at, &mut addresses)?;
                new_parts.push((OwnerPart::Slide(at), addresses));
            }
        }
        if !carried.masters {
            let mut addresses = Vec::new();
            master_owner_addresses(candidate, &mut addresses)?;
            new_parts.push((OwnerPart::Masters, addresses));
        }
        let mut destinations = HashMap::new();
        for (part_at, (_, addresses)) in new_parts.iter().enumerate() {
            destinations.try_reserve(addresses.len()).map_err(|_| {
                pyo3::exceptions::PyMemoryError::new_err("survival destinations allocation failed")
            })?;
            for (index, address) in addresses.iter().enumerate() {
                let key = (
                    address.path.clone(),
                    address.layout_index,
                    std::mem::discriminant(&address.physical),
                );
                destinations.entry(key).or_insert((part_at, index));
            }
        }
        let mut claims = new_parts
            .iter()
            .map(|(_, addresses)| vec![None; addresses.len()])
            .collect::<Vec<_>>();
        let mut seen = HashSet::new();
        let mut retained = Vec::new();
        let mut retained_ends = Vec::new();
        for (_, _, list) in &old_parts {
            for proof in list.iter() {
                if !seen.insert(proof.generation) {
                    return Err(fail("duplicate owner survival proof"));
                }
                let old = self
                    .owners
                    .owner(proof.generation)
                    .ok_or_else(|| fail("survival proof has no current owner"))?;
                let key = (
                    proof.destination.clone(),
                    proof.layout_index,
                    std::mem::discriminant(&old.address.physical),
                );
                let &(part_at, index) = destinations
                    .get(&key)
                    .ok_or_else(|| fail("survival destination is absent"))?;
                if claims[part_at][index].is_some() {
                    return Err(fail("two owners claim one destination"));
                }
                let next = &new_parts[part_at].1[index];
                if old.address.physical != next.physical || old.address.table != next.table {
                    return Err(fail("survival proof changes physical owner identity"));
                }
                claims[part_at][index] = Some(retained.len());
                retained.push((old, proof));
            }
            retained_ends.push(retained.len());
        }
        let next_len = carried
            .slides
            .iter()
            .flatten()
            .map(|from| live.slides[*from].owners.len())
            .chain(carried.masters.then(|| live.masters.owners.len()))
            .chain(new_parts.iter().map(|(_, addresses)| addresses.len()))
            .sum::<usize>();
        let structural = next_len != live.len()
            || carried
                .slides
                .iter()
                .enumerate()
                .any(|(at, from)| from.is_some_and(|from| from != at))
            || retained.iter().any(|(old, proof)| {
                old.path() != proof.destination || old.address.layout_index != proof.layout_index
            });
        if structural {
            // A mutation cannot disambiguate imported missing/duplicate IDs by
            // merely finding the same number again in a candidate tree. The
            // candidate counts are the live ones with the walked parts swapped.
            let mut walked_ids = HashMap::<(PartIdentity, u32), (usize, usize)>::new();
            for (_, owners, _) in &old_parts {
                for (key, count) in &owners.shape_ids {
                    walked_ids.entry(key.clone()).or_default().0 += count;
                }
            }
            for (_, addresses) in &new_parts {
                for address in addresses {
                    if let PhysicalOwner::Shape {
                        slide,
                        id: Some(id),
                        ..
                    } = &address.physical
                    {
                        walked_ids.entry((slide.clone(), *id)).or_default().1 += 1;
                    }
                }
            }
            let mut walked = 0_usize;
            for (part, owners) in live.iter() {
                if kept_part(part) {
                    if let Some(refusal) = owners.refusal {
                        return Err(fail(refusal));
                    }
                    continue;
                }
                let start = walked.checked_sub(1).map_or(0, |at| retained_ends[at]);
                for (old, _) in &retained[start..retained_ends[walked]] {
                    if let PhysicalOwner::Shape { slide, id, kind } = &old.address.physical {
                        if *kind == oxoffice_pptx::ShapeKind::AlternateContent {
                            continue;
                        }
                        let Some(id) = id else {
                            return Err(fail("structural owner proof requires a shape id"));
                        };
                        let key = (slide.clone(), *id);
                        let original = self.owners.shape_ids.get(&key).copied().unwrap_or(0);
                        let (before, after) = walked_ids.get(&key).copied().unwrap_or_default();
                        if original != 1 || original - before + after != 1 {
                            return Err(fail("structural owner proof has an ambiguous shape id"));
                        }
                    }
                }
                walked += 1;
            }
        }
        let mut affected = Vec::new();
        let walked_owners = old_parts
            .iter()
            .map(|(_, owners, _)| owners.owners.len())
            .sum::<usize>();
        let affected_capacity = walked_owners
            .checked_mul(4)
            .and_then(|count| count.checked_add(3))
            .ok_or_else(|| {
                pyo3::exceptions::PyOverflowError::new_err("owner retirement count overflow")
            })?;
        affected.try_reserve_exact(affected_capacity).map_err(|_| {
            pyo3::exceptions::PyMemoryError::new_err("owner retirement allocation failed")
        })?;
        for (_, owners, _) in &old_parts {
            for old in &owners.owners {
                if !seen.contains(&old.owner.generation()) {
                    affected.push(old.owner.clone());
                    affected.push(old.text.clone());
                    affected.push(old.xml_children.clone());
                    if let Some(grid) = &old.grid {
                        affected.push(grid.clone());
                    }
                }
            }
        }
        let mut successors = Vec::new();
        successors.try_reserve_exact(retained.len()).map_err(|_| {
            pyo3::exceptions::PyMemoryError::new_err("owner replacements allocation failed")
        })?;
        for (old, proof) in &retained {
            let mut push = |state: &oxoffice_py_support::RevisionState| {
                affected.push(state.clone());
                affected.len() - 1
            };
            let xml_children = proof.xml_children_changed.then(|| push(&old.xml_children));
            let text = proof.text_changed.then(|| push(&old.text));
            let grid = if proof.grid_changed {
                Some(push(
                    old.grid
                        .as_ref()
                        .ok_or_else(|| fail("grid change on non-table"))?,
                ))
            } else {
                None
            };
            successors.push((xml_children, text, grid));
        }
        let slides_at = slides_changed.then(|| {
            let index = affected.len();
            affected.push(self.slides.clone());
            index
        });
        let layouts_at = layouts_changed.then(|| {
            let index = affected.len();
            affected.push(self.layouts.clone());
            index
        });
        let masters_at = masters_changed.then(|| {
            let index = affected.len();
            affected.push(self.masters.clone());
            index
        });
        let mut births = Vec::new();
        let walked_addresses = new_parts
            .iter()
            .map(|(_, addresses)| addresses.len())
            .sum::<usize>();
        births
            .try_reserve_exact(walked_addresses.checked_mul(4).ok_or_else(|| {
                pyo3::exceptions::PyOverflowError::new_err("owner birth count overflow")
            })?)
            .map_err(|_| {
                pyo3::exceptions::PyMemoryError::new_err("owner births allocation failed")
            })?;
        for (part_at, (_, addresses)) in new_parts.iter().enumerate() {
            for (index, address) in addresses.iter().enumerate() {
                if claims[part_at][index].is_none() {
                    births.extend([S::Owner, S::Text, S::Text]);
                    if address.table {
                        births.push(S::Grid);
                    }
                }
            }
        }
        let revision = self
            .revisions
            .prepare_scopes(operation, &affected, &births)
            .map_err(oxoffice_py_support::revision_to_pyerr)?;
        let mut born = 0;
        let mut rebuilt = Vec::new();
        for (part_at, (part, addresses)) in new_parts.into_iter().enumerate() {
            let mut owners = Vec::new();
            owners.try_reserve_exact(addresses.len()).map_err(|_| {
                pyo3::exceptions::PyMemoryError::new_err(
                    "candidate owner inventory allocation failed",
                )
            })?;
            for (index, address) in addresses.into_iter().enumerate() {
                if let Some(at) = claims[part_at][index] {
                    let (old, _) = retained[at];
                    let (xml_children, text, grid) = successors[at];
                    let successor = |at: usize| {
                        revision
                            .successor(at)
                            .expect("affected scope successor exists")
                    };
                    let mut owner = old.live.clone();
                    owner.address = PartAddress::new(address, part);
                    if let Some(at) = text {
                        owner.text = successor(at);
                    }
                    if let Some(at) = grid {
                        owner.grid = Some(successor(at));
                    }
                    if let Some(at) = xml_children {
                        owner.xml_children = successor(at);
                    }
                    owners.push(owner);
                } else {
                    let start = born;
                    born += 3 + usize::from(address.table);
                    let grid = address
                        .table
                        .then(|| revision.born(start + 3).expect("table birth exists"));
                    owners.push(LiveOwner {
                        address: PartAddress::new(address, part),
                        owner: revision.born(start).expect("owner birth exists"),
                        text: revision.born(start + 1).expect("text birth exists"),
                        xml_children: revision.born(start + 2).expect("XML child birth exists"),
                        grid,
                    });
                }
            }
            rebuilt.push((part, Arc::new(PartOwners::new(owners)?)));
        }
        // A carried part is shared wherever its slide lands: its paths leave
        // out the slide, and its key gives the new position.
        let mut walked = rebuilt.iter();
        let mut slide_parts = Vec::new();
        slide_parts
            .try_reserve_exact(carried.slides.len())
            .map_err(|_| {
                pyo3::exceptions::PyMemoryError::new_err("candidate owner parts allocation failed")
            })?;
        slide_parts.extend(carried.slides.iter().map(|from| match from {
            Some(from) => Arc::clone(&live.slides[*from]),
            None => Arc::clone(&walked.next().expect("walked slide part").1),
        }));
        let masters_part = if carried.masters {
            Arc::clone(&live.masters)
        } else {
            Arc::clone(&walked.next().expect("walked master part").1)
        };
        let parts = OwnerParts::new(slide_parts, masters_part)?;
        let slides = slides_at.map_or_else(
            || self.slides.clone(),
            |at| revision.successor(at).expect("inventory successor exists"),
        );
        let layouts = layouts_at.map_or_else(
            || self.layouts.clone(),
            |at| revision.successor(at).expect("inventory successor exists"),
        );
        let masters = masters_at.map_or_else(
            || self.masters.clone(),
            |at| revision.successor(at).expect("inventory successor exists"),
        );
        Ok(PreparedOwners {
            revision,
            owners: OwnerChanges::Replace(InventoryChange {
                parts,
                dropped: old_parts.iter().map(|(part, _, _)| *part).collect(),
                rebuilt: rebuilt.into_iter().map(|(part, _)| part).collect(),
            }),
            slides,
            layouts,
            masters,
            #[cfg(debug_assertions)]
            retired: affected.iter().map(|state| state.generation()).collect(),
        })
    }

    /// No fallible action or Python allocation follows successful token commit.
    pub(crate) fn publish_owners(
        &mut self,
        candidate: oxoffice_pptx::Presentation,
        prepared: PreparedOwners,
    ) -> PyResult<()> {
        self.commit_prepared(prepared)?;
        self.inner = candidate;
        Ok(())
    }

    pub(crate) fn commit_prepared(&mut self, prepared: PreparedOwners) -> PyResult<()> {
        match &prepared.owners {
            OwnerChanges::Replace(change) => self.owners.reserve(change)?,
            OwnerChanges::Append(_, owners) => {
                self.owners
                    .by_generation
                    .try_reserve(owners.len())
                    .map_err(|_| {
                        pyo3::exceptions::PyMemoryError::new_err(
                            "PowerPoint owner index allocation failed",
                        )
                    })?;
                self.owners.shape_ids.try_reserve(1).map_err(|_| {
                    pyo3::exceptions::PyMemoryError::new_err(
                        "PowerPoint owner index allocation failed",
                    )
                })?;
            }
        }
        self.revisions
            .commit_scopes(prepared.revision)
            .map_err(oxoffice_py_support::revision_to_pyerr)?;
        match prepared.owners {
            OwnerChanges::Replace(change) => self.owners.apply(change),
            OwnerChanges::Append(slide, owners) => {
                let owners_part = self
                    .owners
                    .parts
                    .part_mut(OwnerPart::Slide(slide))
                    .expect("appended slide part");
                let key = owners_part.key;
                for owner in owners {
                    let index = owners_part.owners.len();
                    if let PhysicalOwner::Shape {
                        slide,
                        id: Some(id),
                        ..
                    } = &owner.address.physical
                    {
                        *self
                            .owners
                            .shape_ids
                            .entry((slide.clone(), *id))
                            .or_default() += 1;
                    }
                    self.owners
                        .by_generation
                        .insert(owner.owner.generation(), (key, index));
                    owners_part.owners.push(owner);
                    owners_part.index(index);
                }
                owners_part.refusal = owners_part.structural_refusal();
            }
        }
        self.slides = prepared.slides;
        self.layouts = prepared.layouts;
        self.masters = prepared.masters;
        Ok(())
    }

    /// A property edit that keeps every physical owner identity.
    /// The document serial advances and no slide inventory is rebuilt.
    pub(crate) fn prepare_local_property(
        &self,
        operation: &'static str,
    ) -> PyResult<oxoffice_py_support::PreparedRevision> {
        self.revisions
            .prepare_scopes(operation, &[], &[])
            .map_err(oxoffice_py_support::revision_to_pyerr)
    }

    pub(crate) fn commit_local_property(
        &mut self,
        revision: oxoffice_py_support::PreparedRevision,
    ) -> PyResult<()> {
        self.revisions
            .commit_scopes(revision)
            .map_err(oxoffice_py_support::revision_to_pyerr)?;
        Ok(())
    }

    /// Birth the shape, text body and empty paragraph of one appended text box.
    /// Any other new child rebuilds the owner inventory.
    pub(crate) fn prepare_appended_textbox(
        &mut self,
        operation: &'static str,
        slide_index: usize,
        shape_index: usize,
    ) -> PyResult<PreparedOwners> {
        use oxoffice_py_support::PathSeg;
        use oxoffice_py_support::RevisionScope as S;
        self.owners
            .parts
            .part_mut(OwnerPart::Slide(slide_index))
            .ok_or_else(|| PyValueError::new_err("slide owner is absent"))?
            .reserve(3)?;
        let slide_id = self
            .inner
            .slide(slide_index)
            .ok_or_else(|| PyValueError::new_err("slide owner is absent"))?
            .id();
        // The constructor has fixed shape/body/paragraph arity. Its native ID
        // is bound after successful append, before installing these owners.
        let shape_id = None;
        let kind = oxoffice_pptx::ShapeKind::Shape;
        let slide_identity = PartIdentity::Slide(slide_id);
        let shape_path = smallvec![PathSeg::Slide(slide_index), PathSeg::Shape(shape_index)];
        let mut paragraph_path = shape_path.clone();
        paragraph_path.push(PathSeg::Para(0));
        let addresses = [
            OwnerAddress {
                physical: PhysicalOwner::Shape {
                    slide: slide_identity.clone(),
                    id: shape_id,
                    kind,
                },
                path: shape_path.clone(),
                layout_index: None,
                table: false,
            },
            OwnerAddress {
                physical: PhysicalOwner::TextBody {
                    slide: slide_identity.clone(),
                    shape: shape_id,
                    cell: None,
                },
                path: shape_path,
                layout_index: None,
                table: false,
            },
            OwnerAddress {
                physical: PhysicalOwner::Paragraph {
                    slide: slide_identity,
                    shape: shape_id,
                    cell: None,
                    index: 0,
                },
                path: paragraph_path,
                layout_index: None,
                table: false,
            },
        ];
        let births = [
            S::Owner,
            S::Text,
            S::Text,
            S::Owner,
            S::Text,
            S::Text,
            S::Owner,
            S::Text,
            S::Text,
        ];
        let revision = self
            .revisions
            .prepare_scopes(operation, &[], &births)
            .map_err(oxoffice_py_support::revision_to_pyerr)?;
        let born = addresses
            .into_iter()
            .enumerate()
            .map(|(index, address)| {
                let start = index * 3;
                LiveOwner {
                    address: PartAddress::new(address, OwnerPart::Slide(slide_index)),
                    owner: revision.born(start).expect("textbox owner birth"),
                    text: revision.born(start + 1).expect("textbox text birth"),
                    xml_children: revision.born(start + 2).expect("textbox xml birth"),
                    grid: None,
                }
            })
            .collect::<Vec<_>>();
        Ok(PreparedOwners {
            revision,
            owners: OwnerChanges::Append(slide_index, born),
            slides: self.slides.clone(),
            layouts: self.layouts.clone(),
            masters: self.masters.clone(),
            #[cfg(debug_assertions)]
            retired: Vec::new(),
        })
    }

    pub(crate) fn bind_appended_textbox(
        &self,
        prepared: &mut PreparedOwners,
        slide_index: usize,
        shape_index: usize,
    ) {
        let shape = self
            .inner
            .slide(slide_index)
            .expect("validated append slide")
            .shape(shape_index)
            .expect("successful textbox append");
        let id = shape.non_visual_id();
        let kind = shape.kind();
        let OwnerChanges::Append(_, owners) = &mut prepared.owners else {
            unreachable!("textbox append has prepared births");
        };
        for owner in owners {
            match &mut owner.address.physical {
                PhysicalOwner::Shape {
                    id: stored,
                    kind: stored_kind,
                    ..
                } => {
                    *stored = id;
                    *stored_kind = kind;
                }
                PhysicalOwner::TextBody { shape, .. } | PhysicalOwner::Paragraph { shape, .. } => {
                    *shape = id
                }
                _ => unreachable!("textbox births have fixed owner kinds"),
            }
        }
    }

    fn element_xml_survivors(
        &self,
        path: &oxoffice_py_support::ContentPath,
        kind: PptElementKind,
        generation: u64,
    ) -> PyResult<OwnerProofs> {
        use oxoffice_py_support::PathSeg;
        let mut parts = self.prefix_parts(&path.segs);
        if let Some((part, _)) = self.owners.locate(generation)
            && !parts.contains(&part)
        {
            parts.push(part);
        }
        self.part_owner_proofs(parts, |old, proof| {
            let old_path = if let Some(index) = old.address.layout_index {
                smallvec![PathSeg::Layout(index)]
            } else {
                old.path()
            };
            if proof.generation == generation {
                proof.xml_children_changed = kind != PptElementKind::Table;
                proof.text_changed = kind != PptElementKind::Run;
                proof.grid_changed = old.address.table;
                return Ok(true);
            }
            if !old_path.starts_with(&path.segs) {
                return Ok(true);
            }
            Ok(match kind {
                PptElementKind::Run => true,
                PptElementKind::Paragraph => {
                    !matches!(old.address.physical, PhysicalOwner::Run { .. })
                }
                PptElementKind::TextBody => !matches!(
                    old.address.physical,
                    PhysicalOwner::Paragraph { .. } | PhysicalOwner::Run { .. }
                ),
                _ => false,
            })
        })
    }

    fn prepare_shape_xml(
        &mut self,
        path: &oxoffice_py_support::ContentPath,
    ) -> PyResult<PreparedShapeXml> {
        let (part, selected) = self
            .owners
            .locate(
                path.owner_generation()
                    .ok_or_else(|| PyValueError::new_err("Element owner is absent"))?,
            )
            .ok_or_else(|| PyValueError::new_err("Element owner is absent"))?;
        let owners = self
            .owners
            .parts
            .part(part)
            .ok_or_else(|| PyValueError::new_err("Element owner is absent"))?;
        let PhysicalOwner::Shape { slide, .. } = &owners.owners[selected].address.physical else {
            return Err(PyValueError::new_err("Element is not a shape owner"));
        };
        let shape = crate::shape::native_shape_ref_at(&self.inner, path)
            .ok_or_else(|| PyValueError::new_err("shape owner is absent"))?;
        let mut addresses = Vec::new();
        shape_owner_addresses(shape, slide.clone(), path.segs.clone(), &mut addresses)?;
        let mut indices = Vec::with_capacity(addresses.len());
        for address in addresses {
            let body = matches!(address.physical, PhysicalOwner::TextBody { .. });
            let key = (
                smallvec::SmallVec::from_slice(part.local_path(&address.path)),
                address.layout_index,
                body,
            );
            let index = *owners
                .by_path
                .get(&key)
                .ok_or_else(|| PyValueError::new_err("local shape descendant owner is absent"))?;
            if owners.owners[index].address.physical != address.physical {
                return Err(PyValueError::new_err(
                    "local shape descendant identity changed",
                ));
            }
            indices.push(index);
        }
        let mut retired = Vec::new();
        for &index in &indices {
            let owner = &owners.owners[index];
            if index != selected {
                retired.push(owner.owner.clone());
            }
            retired.push(owner.text.clone());
            retired.push(owner.xml_children.clone());
            if let Some(grid) = &owner.grid {
                retired.push(grid.clone());
            }
        }
        let revision = self
            .revisions
            .prepare_scopes("Element.replace_xml", &retired, &[])
            .map_err(oxoffice_py_support::revision_to_pyerr)?;
        let mut next = 0;
        let updates = indices
            .into_iter()
            .map(|index| {
                let mut owner = owners.owners[index].clone();
                if index != selected {
                    owner.owner = revision
                        .successor(next)
                        .expect("shape child owner successor");
                    next += 1;
                }
                owner.text = revision.successor(next).expect("shape text successor");
                owner.xml_children = revision.successor(next + 1).expect("shape XML successor");
                next += 2;
                if owner.grid.is_some() {
                    owner.grid = Some(revision.successor(next).expect("shape grid successor"));
                    next += 1;
                }
                (index, owner)
            })
            .collect::<Vec<_>>();
        self.owners
            .by_generation
            .try_reserve(updates.len())
            .map_err(|_| {
                pyo3::exceptions::PyMemoryError::new_err("shape successor index allocation failed")
            })?;
        // Unshare the part before the commit, after which nothing may fail.
        self.owners.parts.part_mut(part);
        Ok(PreparedShapeXml {
            revision,
            part,
            updates,
        })
    }

    fn commit_shape_xml(&mut self, prepared: PreparedShapeXml) -> PyResult<()> {
        self.revisions
            .commit_scopes(prepared.revision)
            .map_err(oxoffice_py_support::revision_to_pyerr)?;
        let owners = self
            .owners
            .parts
            .part_mut(prepared.part)
            .expect("prepared shape part");
        let key = owners.key;
        for (index, owner) in prepared.updates {
            self.owners
                .by_generation
                .remove(&owners.owners[index].owner.generation());
            self.owners
                .by_generation
                .insert(owner.owner.generation(), (key, index));
            owners.owners[index] = owner;
        }
        Ok(())
    }
}

#[derive(PartialEq, Eq)]
struct ShapeStructure {
    id: Option<u32>,
    kind: oxoffice_pptx::ShapeKind,
    has_table: bool,
    paragraph_runs: Option<Vec<usize>>,
}

fn shape_structure(
    inner: &oxoffice_pptx::Presentation,
    path: &oxoffice_py_support::ContentPath,
) -> PyResult<ShapeStructure> {
    let shape = crate::shape::native_shape_ref_at(inner, path)
        .ok_or_else(|| PyValueError::new_err("shape owner is absent"))?;
    let paragraph_runs = shape.text_frame().map(|frame| {
        (0..frame.paragraph_count())
            .map(|index| {
                frame
                    .paragraph(index)
                    .expect("current paragraph index")
                    .run_count()
            })
            .collect()
    });
    Ok(ShapeStructure {
        id: shape.non_visual_id(),
        kind: shape.kind(),
        has_table: shape.table().is_some(),
        paragraph_runs,
    })
}

fn projected_runs(body: Option<&oxoffice_drawing::text::CT_TextBody>) -> Option<Vec<usize>> {
    body.map(|body| {
        body.paragraphs()
            .iter()
            .map(|paragraph| {
                paragraph
                    .runs
                    .iter()
                    .filter(|run| matches!(run, oxoffice_drawing::text::TextRun::Run(_)))
                    .count()
            })
            .collect()
    })
}

fn geometry_witness(
    shape: &oxoffice_pptx::ShapeRef<'_>,
    before: Option<&oxoffice_drawing::xfrm::CT_Transform2D>,
    after: Option<&oxoffice_drawing::xfrm::CT_Transform2D>,
) -> bool {
    let Some(before) = before else {
        return false;
    };
    let position = |transform: &oxoffice_drawing::xfrm::CT_Transform2D| {
        transform.offset.as_ref().map(|offset| (offset.x, offset.y))
    };
    let size = |transform: &oxoffice_drawing::xfrm::CT_Transform2D| {
        transform
            .extent
            .as_ref()
            .map(|extent| (extent.cx, extent.cy))
    };
    if shape.position() != position(before)
        || shape.size() != size(before)
        || shape.rotation() != Some(before.rotation)
        || shape.flips() != Some((before.flip_horizontal, before.flip_vertical))
    {
        return false;
    }
    let Some(after) = after else {
        return position(before).is_some()
            || size(before).is_some()
            || before.rotation != oxoffice_pptx::Angle(0)
            || before.flip_horizontal
            || before.flip_vertical;
    };
    position(before) != position(after)
        || size(before) != size(after)
        || before.rotation != after.rotation
        || before.flip_horizontal != after.flip_horizontal
        || before.flip_vertical != after.flip_vertical
}

fn prove_local_shape_xml(
    inner: &oxoffice_pptx::Presentation,
    path: &oxoffice_py_support::ContentPath,
    before: &[u8],
    after: &[u8],
) -> PyResult<bool> {
    use oxoffice_pptx_oxml::shape_tree::{CT_Shape, ShapeTreeChild};
    // Template writers also carry dirty-part bookkeeping. Keep those uncertain
    // native contexts on a candidate, including native rejection paths.
    if !matches!(
        crate::shape::shape_owner(path)?,
        oxoffice_pptx::ShapeOwner::Slide(_)
    ) {
        return Ok(false);
    }
    let shape = crate::shape::native_shape_ref_at(inner, path)
        .ok_or_else(|| PyValueError::new_err("shape owner is absent"))?;
    let actual = shape_structure(inner, path)?;
    match actual.kind {
        oxoffice_pptx::ShapeKind::Shape => {
            let (Ok(old), Ok(new)) = (CT_Shape::from_xml(before), CT_Shape::from_xml(after)) else {
                return Ok(false);
            };
            let old_runs = projected_runs(old.text_body.as_ref());
            let new_runs = projected_runs(new.text_body.as_ref());
            let old_alt = old.alt_text();
            let new_alt = new.alt_text();
            let geometry = geometry_witness(
                &shape,
                old.shape_properties.transform.as_ref(),
                new.shape_properties.transform.as_ref(),
            );
            let old = ShapeTreeChild::Shape(old);
            let new = ShapeTreeChild::Shape(new);
            if actual.id != old.non_visual_id()
                || actual.id != new.non_visual_id()
                || actual.has_table
                || actual.paragraph_runs != old_runs
                || actual.paragraph_runs != new_runs
            {
                return Ok(false);
            }
            let name = shape.non_visual_name() == old.non_visual_name()
                && old.non_visual_name() != new.non_visual_name();
            let alt = shape.alt_text() == old_alt && old_alt != new_alt;
            Ok(name || alt || geometry)
        }
        oxoffice_pptx::ShapeKind::GraphicFrame => {
            use oxoffice_pptx_oxml::graphic_frame::{CT_GraphicFrame, GraphicDataPayload};
            let (Ok(old), Ok(new)) = (
                CT_GraphicFrame::from_xml(before),
                CT_GraphicFrame::from_xml(after),
            ) else {
                return Ok(false);
            };
            let old_table = matches!(old.graphic_data.payload(), GraphicDataPayload::Table(_));
            let new_table = matches!(new.graphic_data.payload(), GraphicDataPayload::Table(_));
            let payload_same = old.graphic_data == new.graphic_data;
            let geometry = geometry_witness(&shape, Some(&old.transform), Some(&new.transform));
            let old = ShapeTreeChild::GraphicFrame(Box::new(old));
            let new = ShapeTreeChild::GraphicFrame(Box::new(new));
            if actual.id != old.non_visual_id() || actual.has_table != old_table {
                return Ok(false);
            }
            if old_table != new_table {
                return Err(pyo3::exceptions::PyNotImplementedError::new_err(
                    "Shape.element.replace_xml does not support changing table payload presence",
                ));
            }
            if actual.id != new.non_visual_id() || !payload_same {
                return Ok(false);
            }
            Ok((shape.non_visual_name() == old.non_visual_name()
                && old.non_visual_name() != new.non_visual_name())
                || geometry)
        }
        _ => Ok(false),
    }
}

// Existing presentation.rs helpers. No current-owner history is retained.
impl PyPresentation {
    fn replace_text_candidate(
        &mut self,
        py: Python<'_>,
        placeholder: &str,
        replacement: &str,
        expect: Option<usize>,
        operation: &'static str,
    ) -> PyResult<usize> {
        let mut candidate = self.inner.clone();
        let count = py
            .detach(|| candidate.try_replace_text(placeholder, replacement))
            .map_err(|error| pptx_to_pyerr(py, error))?;
        if let Some(expected) = expect.filter(|expected| *expected != count) {
            let note = if count < expected {
                self.inner.near_miss_note(placeholder, None)
            } else {
                String::new()
            };
            return Err(replacement_count_to_pyerr(
                py,
                placeholder,
                expected,
                count,
                &note,
            ));
        }
        if count > 0 {
            let survivors = self.replaced_text_owners(&candidate)?;
            let prepared =
                self.prepare_owners(&candidate, operation, &survivors, false, false, false)?;
            self.publish_owners(candidate, prepared)?;
        }
        Ok(count)
    }

    /// Footer staging only removes owned footer shapes, appends fresh copies,
    /// and preserves every surviving physical identity. Match that explicit
    /// native guarantee and compare complete text owners before publication.
    ///
    /// A part the candidate still shares keeps its owners unchanged, so only
    /// the other parts are walked and matched. A physical identity names its
    /// part, and a slide ID is held by one slide, so an owner of a matched
    /// part can only match within that part, and gets the proof that
    /// matching every part gives. A kept part is not matched at all, so a
    /// physical identity two of its owners share, such as a repeated shape
    /// ID or two `mc:AlternateContent` shapes, no longer refuses the edit as
    /// ambiguous. Debug builds check both against matching every part.
    pub(crate) fn footer_owners(
        &self,
        candidate: &oxoffice_pptx::Presentation,
    ) -> PyResult<OwnerProofs> {
        let carried = self.carried_parts(candidate, &OwnerProofs::edit(PartEdit::Unchanged));
        let kept = carried.kept_live_slides(self.owners.parts.slides.len());
        let changed = self
            .prefix_parts(&[])
            .into_iter()
            .filter(|part| match part {
                OwnerPart::Slide(index) => !kept[*index],
                OwnerPart::Masters => !carried.masters,
            })
            .collect::<Vec<_>>();
        let mut next = Vec::new();
        for (at, origin) in carried.slides.iter().enumerate() {
            if origin.is_none() {
                slide_owner_addresses(candidate, at, &mut next)?;
            }
        }
        if !carried.masters {
            master_owner_addresses(candidate, &mut next)?;
        }
        let proofs = self.matched_footer_owners(candidate, changed.clone(), &next);
        #[cfg(debug_assertions)]
        self.assert_footer_owners(candidate, &carried, &changed, &proofs)?;
        proofs
    }

    /// Debug builds check footer proofs against matching every part: when
    /// that succeeds the proofs are the same, those of a kept part being its
    /// unchanged ones, and when it refuses, matching the kept parts alone
    /// refuses too, the one difference footer_owners states.
    #[cfg(debug_assertions)]
    fn assert_footer_owners(
        &self,
        candidate: &oxoffice_pptx::Presentation,
        carried: &CarriedParts,
        changed: &[OwnerPart],
        proofs: &PyResult<OwnerProofs>,
    ) -> PyResult<()> {
        let mut every = Vec::new();
        let mut kept_next = Vec::new();
        for (at, origin) in carried.slides.iter().enumerate() {
            slide_owner_addresses(candidate, at, &mut every)?;
            if origin.is_some() {
                slide_owner_addresses(candidate, at, &mut kept_next)?;
            }
        }
        master_owner_addresses(candidate, &mut every)?;
        if carried.masters {
            master_owner_addresses(candidate, &mut kept_next)?;
        }
        let whole = self.matched_footer_owners(candidate, self.prefix_parts(&[]), &every);
        match (whole, proofs) {
            (Ok(whole), Ok(proofs)) => {
                for (part, list) in &whole.parts {
                    match proofs.parts.iter().find(|(listed, _)| listed == part) {
                        Some((_, listed)) => assert_eq!(listed, list, "footer proofs of {part:?}"),
                        None => {
                            let owners = self.owners.parts.part(*part).expect("live part");
                            let unchanged = owners
                                .owners
                                .iter()
                                .filter_map(|live| {
                                    PartEdit::Unchanged.proof(OwnerView { live, part: *part })
                                })
                                .collect::<Vec<_>>();
                            assert_eq!(&unchanged, list, "footer proofs of kept {part:?}");
                        }
                    }
                }
            }
            (Err(whole), Ok(_)) => {
                let kept_parts = self
                    .prefix_parts(&[])
                    .into_iter()
                    .filter(|part| !changed.contains(part))
                    .collect();
                assert!(
                    self.matched_footer_owners(candidate, kept_parts, &kept_next)
                        .is_err(),
                    "footer proofs accept what matching every part refuses: {whole}"
                );
            }
            (Ok(_), Err(error)) => {
                panic!("footer proofs refuse what matching every part accepts: {error}")
            }
            (Err(whole), Err(error)) => assert_eq!(whole.to_string(), error.to_string()),
        }
        Ok(())
    }

    /// Survival proofs for the owners of `parts`, each matched by physical
    /// identity to its one address in `next`.
    fn matched_footer_owners(
        &self,
        candidate: &oxoffice_pptx::Presentation,
        parts: Vec<OwnerPart>,
        next: &[OwnerAddress],
    ) -> PyResult<OwnerProofs> {
        use oxoffice_py_support::ContentPath;
        let mut by_physical =
            HashMap::<&PhysicalOwner, smallvec::SmallVec<[&OwnerAddress; 1]>>::new();
        by_physical.try_reserve(next.len()).map_err(|_| {
            pyo3::exceptions::PyMemoryError::new_err("footer owner allocation failed")
        })?;
        for address in next {
            by_physical
                .entry(&address.physical)
                .or_default()
                .push(address);
        }
        let mut changed_bodies = Vec::<smallvec::SmallVec<[PathSeg; 5]>>::new();
        self.part_owner_proofs(parts, |old, proof| {
            // The native footer provider retains the body but replaces its
            // text children. Earlier nodes do not survive by ordinal.
            if matches!(
                old.address.physical,
                PhysicalOwner::Paragraph { .. } | PhysicalOwner::Run { .. }
            ) && changed_bodies.iter().any(|base| old.path_starts_with(base))
            {
                return Ok(false);
            }
            let after = match by_physical
                .get(&old.address.physical)
                .map(|found| found.as_slice())
            {
                None | Some([]) => return Ok(false),
                Some([after]) => *after,
                Some(_) => {
                    return Err(PyValueError::new_err("footer owner identity is ambiguous"));
                }
            };
            let before_path = ContentPath::new(old.path(), self.revisions.current());
            let after_path = ContentPath::new(after.path.clone(), self.revisions.current());
            let text_changed = match &old.address.physical {
                PhysicalOwner::Shape { .. } => {
                    crate::shape::native_shape_ref_at(&self.inner, &before_path)
                        .and_then(|shape| shape.text_frame())
                        != crate::shape::native_shape_ref_at(candidate, &after_path)
                            .and_then(|shape| shape.text_frame())
                }
                PhysicalOwner::TextBody { cell, .. } => {
                    let frame = |inner, path| {
                        let shape = crate::shape::native_shape_ref_at(inner, path)?;
                        match cell {
                            Some((row, col)) => shape.table()?.cell(*row, *col)?.text_frame(),
                            None => shape.text_frame(),
                        }
                    };
                    frame(&self.inner, &before_path) != frame(candidate, &after_path)
                }
                // Footer publication does not change notes or any table cell.
                PhysicalOwner::Slide(_)
                | PhysicalOwner::Cell { .. }
                | PhysicalOwner::Layout(_)
                | PhysicalOwner::Master(_)
                | PhysicalOwner::Paragraph { .. }
                | PhysicalOwner::Run { .. } => false,
            };
            if text_changed && matches!(old.address.physical, PhysicalOwner::TextBody { .. }) {
                changed_bodies.push(old.path());
            }
            proof.destination = after.path.clone();
            proof.layout_index = after.layout_index;
            proof.text_changed = text_changed;
            Ok(true)
        })
    }

    /// The parts holding the owners under a path prefix, every part for an
    /// empty prefix.
    fn prefix_parts(&self, prefix: &[PathSeg]) -> Vec<OwnerPart> {
        if prefix.is_empty() {
            self.owners.parts.iter().map(|(part, _)| part).collect()
        } else {
            vec![OwnerPart::of(prefix)]
        }
    }

    /// Explicit proofs for every owner of `parts`, each starting as the
    /// owner's unchanged proof. `edit` adjusts one proof, or returns false to
    /// retire its owner. Owners of other parts survive unchanged.
    fn part_owner_proofs(
        &self,
        parts: Vec<OwnerPart>,
        mut edit: impl FnMut(OwnerView<'_>, &mut OwnerSurvival) -> PyResult<bool>,
    ) -> PyResult<OwnerProofs> {
        let mut listed = Vec::new();
        for part in parts {
            let Some(owners) = self.owners.parts.part(part) else {
                continue;
            };
            let mut proofs = Vec::new();
            proofs.try_reserve_exact(owners.owners.len()).map_err(|_| {
                pyo3::exceptions::PyMemoryError::new_err("owner proofs allocation failed")
            })?;
            for live in &owners.owners {
                let owner = OwnerView { live, part };
                let mut proof = PartEdit::Unchanged
                    .proof(owner)
                    .expect("an unchanged owner survives");
                if edit(owner, &mut proof)? {
                    proofs.push(proof);
                }
            }
            listed.push((part, proofs));
        }
        Ok(OwnerProofs {
            edit: PartEdit::Unchanged,
            parts: listed,
        })
    }

    pub(crate) fn unchanged_owners(&self) -> PyResult<OwnerProofs> {
        Ok(OwnerProofs::edit(PartEdit::Unchanged))
    }

    /// Retires one removed layout and its descendants, preserving exact surviving part owners.
    pub(crate) fn removed_layout_owners(&self, removed: usize) -> PyResult<OwnerProofs> {
        Ok(OwnerProofs::edit(PartEdit::RemoveLayout(removed)))
    }

    /// Remap exactly one existing sibling ordinal. The operation must use this
    /// same permutation on its staged native tree before preparing publication.
    pub(crate) fn moved_shape_owners(
        &self,
        parent: &[oxoffice_py_support::PathSeg],
        from: usize,
        to: usize,
    ) -> PyResult<OwnerProofs> {
        use oxoffice_py_support::PathSeg;
        self.part_owner_proofs(self.prefix_parts(parent), |_, proof| {
            if proof.layout_index.is_some() || !proof.destination.starts_with(parent) {
                return Ok(true);
            }
            let Some(PathSeg::Shape(index)) = proof.destination.get_mut(parent.len()) else {
                return Ok(true);
            };
            *index = if *index == from {
                to
            } else if from < to && *index > from && *index <= to {
                *index - 1
            } else if to < from && *index >= to && *index < from {
                *index + 1
            } else {
                *index
            };
            Ok(true)
        })
    }

    /// Retires one shape replaced in place with every owner under it.
    pub(crate) fn replaced_shape_owners(
        &self,
        shape: &[oxoffice_py_support::PathSeg],
    ) -> PyResult<OwnerProofs> {
        self.part_owner_proofs(self.prefix_parts(shape), |_, proof| {
            Ok(proof.layout_index.is_some() || !proof.destination.starts_with(shape))
        })
    }

    pub(crate) fn removed_shape_owners(
        &self,
        parent: &[oxoffice_py_support::PathSeg],
        removed: usize,
    ) -> PyResult<OwnerProofs> {
        use oxoffice_py_support::PathSeg;
        self.part_owner_proofs(self.prefix_parts(parent), |_, proof| {
            if proof.layout_index.is_some() || !proof.destination.starts_with(parent) {
                return Ok(true);
            }
            let Some(PathSeg::Shape(index)) = proof.destination.get_mut(parent.len()) else {
                return Ok(true);
            };
            if *index == removed {
                return Ok(false);
            }
            if *index > removed {
                *index -= 1;
            }
            Ok(true)
        })
    }

    /// Apply the same explicit ordinal operation to every surviving physical
    /// slide descendant. Removed members never contribute a survival proof.
    pub(crate) fn slide_owner_edit(&self, edit: SlideOwnerEdit) -> PyResult<OwnerProofs> {
        Ok(OwnerProofs::edit(PartEdit::Slides(edit)))
    }

    /// Literal edits preserve bodies but retire the actual old text nodes in
    /// each changed body. Matching ordinals are not survival evidence. A part
    /// whose native records the candidate still shares has no changed text.
    pub(crate) fn replaced_text_owners(
        &self,
        candidate: &oxoffice_pptx::Presentation,
    ) -> PyResult<OwnerProofs> {
        use oxoffice_py_support::ContentPath;
        let origins = candidate.unchanged_slides_since(&self.inner);
        let masters = candidate.unchanged_layouts_and_masters_since(&self.inner);
        let parts = self
            .owners
            .parts
            .iter()
            .map(|(part, _)| part)
            .filter(|part| match part {
                OwnerPart::Slide(index) => origins.get(*index) != Some(&Some(*index)),
                OwnerPart::Masters => !masters,
            })
            .collect();
        let mut proofs = self.part_owner_proofs(parts, |owner, proof| {
            let path = ContentPath::new(owner.path(), self.revisions.current());
            proof.text_changed = match &owner.address.physical {
                PhysicalOwner::Slide(_) => {
                    let index = crate::shape::slide_index(&path)?;
                    match (self.inner.slide(index), candidate.slide(index)) {
                        (Some(before), Some(after)) => !before.notes_text_matches(&after),
                        (None, None) => false,
                        _ => true,
                    }
                }
                PhysicalOwner::TextBody { cell, .. } => {
                    let frame = |inner| {
                        let shape = crate::shape::native_shape_ref_at(inner, &path)?;
                        match cell {
                            Some((row, col)) => shape.table()?.cell(*row, *col)?.text_frame(),
                            None => shape.text_frame(),
                        }
                    };
                    frame(&self.inner) != frame(candidate)
                }
                _ => false,
            };
            Ok(true)
        })?;
        // A changed body's paragraphs and runs share its part.
        for (part, list) in &mut proofs.parts {
            let owners = &self
                .owners
                .parts
                .part(*part)
                .expect("listed live part")
                .owners;
            let changed = owners
                .iter()
                .zip(list.iter())
                .filter(|(owner, proof)| {
                    proof.text_changed
                        && matches!(owner.address.physical, PhysicalOwner::TextBody { .. })
                })
                .map(|(owner, _)| owner.address.local.clone())
                .collect::<Vec<_>>();
            let mut owners = owners.iter();
            list.retain(|_| {
                let owner = owners.next().expect("one proof per owner");
                !matches!(
                    owner.address.physical,
                    PhysicalOwner::Paragraph { .. } | PhysicalOwner::Run { .. }
                ) || !changed
                    .iter()
                    .any(|base| owner.address.local.starts_with(base))
            });
        }
        Ok(proofs)
    }

    pub(crate) fn cell_text_owners(
        &self,
        path: &oxoffice_py_support::ContentPath,
        first_row: usize,
        last_row: usize,
        first_column: usize,
        last_column: usize,
    ) -> PyResult<OwnerProofs> {
        use oxoffice_py_support::PathSeg;
        let table_path = path
            .segs
            .iter()
            .filter(|seg| {
                matches!(
                    seg,
                    PathSeg::Slide(_) | PathSeg::Layout(_) | PathSeg::Master(_) | PathSeg::Shape(_)
                )
            })
            .copied()
            .collect::<smallvec::SmallVec<[PathSeg; 5]>>();
        self.part_owner_proofs(self.prefix_parts(&table_path), |owner, proof| {
            if owner.address.layout_index.is_some() || !owner.path_starts_with(&table_path) {
                return Ok(true);
            }
            let cell = match owner.address.physical {
                PhysicalOwner::Cell { row, column, .. } => Some((row, column)),
                PhysicalOwner::TextBody { cell, .. }
                | PhysicalOwner::Paragraph { cell, .. }
                | PhysicalOwner::Run { cell, .. } => cell,
                _ => None,
            };
            let affected = cell.is_some_and(|(row, column)| {
                row >= first_row
                    && row <= last_row
                    && column >= first_column
                    && column <= last_column
            });
            if affected
                && matches!(
                    owner.address.physical,
                    PhysicalOwner::Paragraph { .. } | PhysicalOwner::Run { .. }
                )
            {
                return Ok(false);
            }
            proof.text_changed = affected;
            Ok(true)
        })
    }

    /// Keep earlier paragraph and run owners. Retire only the appended
    /// owner's cached text view, so a materialised collection is not refreshed.
    pub(crate) fn appended_text_owners(
        &self,
        path: &oxoffice_py_support::ContentPath,
    ) -> PyResult<OwnerProofs> {
        let generation = path
            .owner_generation()
            .ok_or_else(|| PyValueError::new_err("text append needs a bound owner"))?;
        let (part, _) = self
            .owners
            .locate(generation)
            .ok_or_else(|| PyValueError::new_err("text append owner is absent"))?;
        self.part_owner_proofs(vec![part], |_, proof| {
            proof.text_changed |= proof.generation == generation;
            Ok(true)
        })
    }

    /// Text replacement retains its physical paragraph and body ancestors,
    /// while the replaced runs and whole-body paragraph descendants retire.
    pub(crate) fn text_changed_owners(
        &self,
        path: &oxoffice_py_support::ContentPath,
    ) -> PyResult<OwnerProofs> {
        use oxoffice_py_support::PathSeg;
        let current = self
            .current_path(path)
            .ok_or_else(|| PyValueError::new_err("text mutation owner is absent"))?;
        let generation = path
            .owner_generation()
            .ok_or_else(|| PyValueError::new_err("text mutation needs a bound owner"))?;
        let paragraph = current
            .segs
            .iter()
            .any(|seg| matches!(seg, PathSeg::Para(_)));
        let base = current
            .segs
            .iter()
            .filter(|seg| !matches!(seg, PathSeg::Para(_) | PathSeg::Run(_)))
            .copied()
            .collect::<smallvec::SmallVec<[PathSeg; 5]>>();
        let body = self
            .body_owner_at(&base)
            .map(|owner| owner.owner.generation());
        let owner = self.owners.locate(generation);
        // The slide scalar setter edits only the notes part. Slide body
        // owners are unrelated and cannot be retired by that operation.
        if let Some((part, index)) = owner
            && matches!(
                self.owners
                    .parts
                    .part(part)
                    .map(|owners| &owners.owners[index].address.physical),
                Some(PhysicalOwner::Slide(_))
            )
        {
            return self.part_owner_proofs(vec![part], |_, proof| {
                proof.text_changed |= proof.generation == generation;
                Ok(true)
            });
        }
        let mut parts = self.prefix_parts(&base);
        if let Some((part, _)) = owner
            && !parts.contains(&part)
        {
            parts.push(part);
        }
        self.part_owner_proofs(parts, |old, proof| {
            let removed = if paragraph {
                matches!(old.address.physical, PhysicalOwner::Run { .. })
                    && old.path_starts_with(&current.segs)
            } else {
                matches!(
                    old.address.physical,
                    PhysicalOwner::Paragraph { .. } | PhysicalOwner::Run { .. }
                ) && old.path_starts_with(&base)
            };
            if removed {
                return Ok(false);
            }
            if proof.generation == generation || !paragraph && Some(proof.generation) == body {
                proof.text_changed = true;
            }
            Ok(true)
        })
    }

    pub(crate) fn grid_changed_owners(
        &self,
        path: &oxoffice_py_support::ContentPath,
    ) -> PyResult<OwnerProofs> {
        use oxoffice_py_support::PathSeg;
        let current = self
            .current_path(path)
            .ok_or_else(|| pyo3::exceptions::PyValueError::new_err("grid owner is absent"))?;
        let table_path = current
            .segs
            .iter()
            .filter(|seg| {
                matches!(
                    seg,
                    PathSeg::Slide(_) | PathSeg::Layout(_) | PathSeg::Master(_) | PathSeg::Shape(_)
                )
            })
            .copied()
            .collect::<smallvec::SmallVec<[PathSeg; 5]>>();
        let table = self
            .owner_at(&table_path, None)
            .ok_or_else(|| pyo3::exceptions::PyValueError::new_err("table owner is absent"))?
            .owner
            .generation();
        // Every old physical cell retires on grid restructure. The table
        // survives with a fresh grid generation, and new cells get births.
        self.part_owner_proofs(self.prefix_parts(&table_path), |_, proof| {
            if proof.destination.starts_with(&table_path)
                && proof
                    .destination
                    .get(table_path.len())
                    .is_some_and(|seg| matches!(seg, PathSeg::Row(_)))
            {
                return Ok(false);
            }
            proof.grid_changed |= proof.generation == table;
            Ok(true)
        })
    }
}

// Replacement of existing shape.rs move_shape body AFTER range validation.
// Concrete source insertion, not a forwarding wrapper.
// let parent = smallvec![PathSeg::Slide(slide_index)];
// let mut presentation = self.presentation.borrow_mut(py);
// let mut candidate = presentation.inner.clone();
// candidate.move_shape(slide_index, from_, to).map_err(|e| pptx_to_pyerr(py, e))?;
// let proofs = presentation.moved_shape_owners(&parent, from_, to)?;
// let prepared = presentation.prepare_owners(&candidate, "ShapeCollection.move", &proofs, false, false, false)?;
// presentation.publish_owners(candidate, prepared)
// Preserve the existing native no-op definition for from_==to before serial prep.

// Removal cannot use remove_shape alone as final acceptance. It must first
// detach incoming endpoints and preserve their last resolved geometry in this
// SAME candidate. The final authored removal method returns only after both
// detachment and native structural removal succeed. The owner proof excludes
// the removed subtree and shifts surviving ordinals. Publication is one serial.

// Candidate additions inside existing presentation.rs impl, not a new module.
impl PyPresentation {
    pub(crate) fn grouped_shape_owners(
        &self,
        parent: &[oxoffice_py_support::PathSeg],
        start: usize,
        count: usize,
    ) -> PyResult<OwnerProofs> {
        use oxoffice_py_support::PathSeg;
        let end = start
            .checked_add(count)
            .ok_or_else(|| pyo3::exceptions::PyOverflowError::new_err("group range overflow"))?;
        if count == 0 {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "empty group selection",
            ));
        }
        self.part_owner_proofs(self.prefix_parts(parent), |_, proof| {
            if proof.layout_index.is_some() || !proof.destination.starts_with(parent) {
                return Ok(true);
            }
            let Some(PathSeg::Shape(index)) = proof.destination.get(parent.len()).copied() else {
                return Ok(true);
            };
            if index >= start && index < end {
                proof.destination.try_reserve(1).map_err(|_| {
                    pyo3::exceptions::PyMemoryError::new_err("group path allocation failed")
                })?;
                proof.destination[parent.len()] = PathSeg::Shape(start);
                proof
                    .destination
                    .insert(parent.len() + 1, PathSeg::Shape(index - start));
            } else if index >= end {
                proof.destination[parent.len()] = PathSeg::Shape(index - (count - 1));
            }
            Ok(true)
        })
    }
    pub(crate) fn ungrouped_shape_owners(
        &self,
        parent: &[oxoffice_py_support::PathSeg],
        index: usize,
        count: usize,
    ) -> PyResult<OwnerProofs> {
        use oxoffice_py_support::PathSeg;
        let group = |destination: &[PathSeg]| {
            destination.starts_with(parent)
                && destination.len() == parent.len() + 1
                && destination[parent.len()] == PathSeg::Shape(index)
        };
        // Retire the group first, then remap, so that a remap error names
        // the first proof the original two passes would have rejected.
        let mut proofs = self.part_owner_proofs(self.prefix_parts(parent), |_, proof| {
            Ok(!group(&proof.destination))
        })?;
        for (_, list) in &mut proofs.parts {
            for proof in list {
                if proof.layout_index.is_some() || !proof.destination.starts_with(parent) {
                    continue;
                }
                let Some(PathSeg::Shape(at)) = proof.destination.get(parent.len()).copied() else {
                    continue;
                };
                if at == index {
                    let Some(PathSeg::Shape(child)) =
                        proof.destination.get(parent.len() + 1).copied()
                    else {
                        return Err(pyo3::exceptions::PyValueError::new_err(
                            "invalid group child proof",
                        ));
                    };
                    if child >= count {
                        return Err(pyo3::exceptions::PyValueError::new_err(
                            "group child proof out of range",
                        ));
                    }
                    proof.destination[parent.len()] =
                        PathSeg::Shape(index.checked_add(child).ok_or_else(|| {
                            pyo3::exceptions::PyOverflowError::new_err("ungroup index overflow")
                        })?);
                    proof.destination.remove(parent.len() + 1);
                } else if at > index {
                    proof.destination[parent.len()] = PathSeg::Shape(
                        at.checked_sub(1)
                            .and_then(|v| v.checked_add(count))
                            .ok_or_else(|| {
                                pyo3::exceptions::PyOverflowError::new_err("ungroup index overflow")
                            })?,
                    );
                }
            }
        }
        Ok(proofs)
    }
}

pub(crate) fn collect_caller_fonts<'py>(
    py: Python<'py>,
    fonts: Option<Vec<(String, Bound<'py, PyBytes>)>>,
    font_dir: Option<PathBuf>,
    font_dirs: Option<Bound<'py, PyAny>>,
) -> PyResult<Option<Vec<oxoffice_layout::FontFile>>> {
    oxoffice_py_support::fonts::collect_caller_fonts(py, fonts, font_dir, font_dirs, |error| {
        pptx_value_to_pyerr(py, error.to_string())
    })
}

/// Caller authorization is required independently of the font's own fsType bits.
#[pyclass(
    name = "FontEmbeddingLicense",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyFontEmbeddingLicense {
    /// Whether the caller states they may embed the font. ``False`` makes ``embed_font`` raise.
    pub authorized: bool,
    /// The name of the license the caller embeds the font under; it must not be empty, else ``embed_font`` raises.
    pub identity: String,
}
#[pymethods]
impl PyFontEmbeddingLicense {
    #[new]
    #[pyo3(signature = (*, authorized, identity))]
    fn new(authorized: bool, identity: String) -> Self {
        Self {
            authorized,
            identity,
        }
    }
}

use oxoffice_py_support::fonts::checked_font_input;

fn font_kind_name(kind: oxoffice_pptx::EmbeddedFontKind) -> &'static str {
    match kind {
        oxoffice_pptx::EmbeddedFontKind::Regular => "regular",
        oxoffice_pptx::EmbeddedFontKind::Bold => "bold",
        oxoffice_pptx::EmbeddedFontKind::Italic => "italic",
        oxoffice_pptx::EmbeddedFontKind::BoldItalic => "bold_italic",
    }
}
fn checked_font_kind(kind: &str) -> PyResult<oxoffice_pptx::EmbeddedFontKind> {
    match kind {
        "regular" => Ok(oxoffice_pptx::EmbeddedFontKind::Regular),
        "bold" => Ok(oxoffice_pptx::EmbeddedFontKind::Bold),
        "italic" => Ok(oxoffice_pptx::EmbeddedFontKind::Italic),
        "bold_italic" => Ok(oxoffice_pptx::EmbeddedFontKind::BoldItalic),
        _ => Err(PyValueError::new_err(
            "font kind must be regular, bold, italic or bold_italic",
        )),
    }
}
fn checked_font_license(
    license: &PyFontEmbeddingLicense,
) -> PyResult<oxoffice_pptx::FontEmbeddingLicense> {
    if !license.authorized || license.identity.trim().is_empty() {
        return Err(PyValueError::new_err(
            "font embedding requires explicit authorization and nonempty license identity",
        ));
    }
    Ok(oxoffice_pptx::FontEmbeddingLicense::new(
        license.authorized,
        license.identity.clone(),
    ))
}

/// A font file to embed in a presentation: its face, bytes and ``FontEmbeddingLicense``.
#[pyclass(name = "EmbeddedFont", frozen, get_all, skip_from_py_object)]
pub struct PyEmbeddedFont {
    /// The face the font is for: ``"regular"``, ``"bold"``, ``"italic"`` or ``"bold_italic"``.
    pub kind: &'static str,
    /// The bytes of the font file.
    pub data: Py<PyBytes>,
    /// The ``FontEmbeddingLicense`` it was authorized with.
    pub license: Py<PyFontEmbeddingLicense>,
}
#[pymethods]
impl PyEmbeddedFont {
    #[new]
    #[pyo3(signature = (font, kind="regular", *, license))]
    fn new(
        py: Python<'_>,
        font: &Bound<'_, PyAny>,
        kind: &str,
        license: PyRef<'_, PyFontEmbeddingLicense>,
    ) -> PyResult<Self> {
        let kind = checked_font_kind(kind)?;
        checked_font_license(&license)?;
        let bytes = checked_font_input(font)?;
        let data = PyBytes::new_with(py, bytes.len(), |out| {
            out.copy_from_slice(&bytes);
            Ok(())
        })?
        .unbind();
        let license = Py::new(py, license.clone())?;
        Ok(Self {
            kind: font_kind_name(kind),
            data,
            license,
        })
    }
}
/// One embedded face of a typeface, as the file stores it: relationship, part name and storage format.
#[pyclass(name = "EmbeddedFontFace", frozen, get_all, skip_from_py_object)]
pub struct PyEmbeddedFontFace {
    /// The face: ``"regular"``, ``"bold"``, ``"italic"`` or ``"bold_italic"``.
    pub kind: &'static str,
    /// The id of the relationship that points to the font part.
    pub relationship_id: String,
    /// The name of the font part in the package, or ``None`` when the relationship is missing, external or of another
    /// type.
    pub part_name: Option<String>,
    /// How the font is stored: ``"eot"``, ``"compressed_eot"``, ``"sfnt"`` or ``"unknown"``.
    pub format: &'static str,
    /// The size in bytes of the stored font part.
    pub stored_len: usize,
    /// The decoded TrueType or OpenType bytes, or ``None`` when the stored form cannot be decoded.
    pub data: Option<Py<PyBytes>>,
}
impl PyEmbeddedFontFace {
    fn snapshot(
        py: Python<'_>,
        font: oxoffice_pptx::EmbeddedFontFace,
        bodies: &mut std::collections::BTreeMap<String, Py<PyBytes>>,
    ) -> PyResult<Py<Self>> {
        let data = if let Some(bytes) = &font.data {
            let part = font
                .part_name
                .as_ref()
                .ok_or_else(|| PyValueError::new_err("decoded font has no source part"))?;
            if let Some(bytes) = bodies.get(part) {
                Some(bytes.clone_ref(py))
            } else {
                let body = PyBytes::new_with(py, bytes.len(), |out| {
                    out.copy_from_slice(bytes);
                    Ok(())
                })?
                .unbind();
                bodies.insert(part.clone(), body.clone_ref(py));
                Some(body)
            }
        } else {
            None
        };
        let format = match font.format {
            oxoffice_pptx::EmbeddedFontFormat::Eot => "eot",
            oxoffice_pptx::EmbeddedFontFormat::CompressedEot => "compressed_eot",
            oxoffice_pptx::EmbeddedFontFormat::Sfnt => "sfnt",
            oxoffice_pptx::EmbeddedFontFormat::Unknown => "unknown",
        };
        Py::new(
            py,
            Self {
                kind: font_kind_name(font.kind),
                relationship_id: font.relationship_id,
                part_name: font.part_name,
                format,
                stored_len: font.stored_len,
                data,
            },
        )
    }
}
/// One typeface embedded in a presentation, with the faces the file holds.
#[pyclass(name = "EmbeddedTypeface", frozen, get_all, skip_from_py_object)]
pub struct PyEmbeddedTypeface {
    /// The name of the typeface.
    pub typeface: String,
    /// The PANOSE classification the file records, or ``None``.
    pub panose: Option<String>,
    /// The pitch and family byte the file records, or ``None``.
    pub pitch_family: Option<i8>,
    /// The character set byte the file records, or ``None``.
    pub charset: Option<i8>,
    /// The embedded faces of the typeface, as a tuple of ``EmbeddedFontFace``.
    pub faces: Py<PyTuple>,
}
impl PyEmbeddedTypeface {
    fn snapshot(
        py: Python<'_>,
        font: oxoffice_pptx::EmbeddedTypeface,
        bodies: &mut std::collections::BTreeMap<String, Py<PyBytes>>,
    ) -> PyResult<Py<Self>> {
        let mut faces = Vec::new();
        faces.try_reserve_exact(font.faces.len()).map_err(|_| {
            pyo3::exceptions::PyMemoryError::new_err("font snapshot allocation failed")
        })?;
        for face in font.faces {
            faces.push(PyEmbeddedFontFace::snapshot(py, face, bodies)?);
        }
        let faces = PyTuple::new(py, faces)?.unbind();
        Py::new(
            py,
            Self {
                typeface: font.typeface,
                panose: font.panose,
                pitch_family: font.pitch_family,
                charset: font.charset,
                faces,
            },
        )
    }
}
impl PyPresentation {
    fn publish_font_candidate(
        &mut self,
        py: Python<'_>,
        candidate: oxoffice_pptx::Presentation,
        operation: &'static str,
    ) -> PyResult<()> {
        if self
            .inner
            .saves_as(&candidate)
            .map_err(|e| pptx_to_pyerr(py, e))?
        {
            return Ok(());
        }
        let survivors = self.unchanged_owners()?;
        let prepared =
            self.prepare_owners(&candidate, operation, &survivors, false, false, false)?;
        self.publish_owners(candidate, prepared)
    }
}

/// The deck render options a Python render method asks for.
fn render_options(bundled_fonts_only: bool) -> oxoffice_pptx::PptxRenderOptions {
    oxoffice_pptx::PptxRenderOptions::default().with_bundled_fonts_only(bundled_fonts_only)
}
