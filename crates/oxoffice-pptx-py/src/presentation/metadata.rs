//! The records of a presentation that are not slides: comments, sections, validation, properties and text exports.

use super::*;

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

/// The extended (app) properties of a presentation, such as ``company``, ``manager`` and the counts of pages, words
/// and characters.
#[pyclass(name = "AppProperties")]
pub struct PyAppProperties {
    pub(super) presentation: Py<PyPresentation>,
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
    pub(super) presentation: Py<PyPresentation>,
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
///
/// A new presentation is stamped ``created`` and ``modified`` at 2000-01-01 UTC with revision 1. The date setters
/// take a ``datetime``; a ``str`` raises ``TypeError``.
#[pyclass(name = "CoreProperties")]
pub struct PyCoreProperties {
    pub(super) presentation: Py<PyPresentation>,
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
    pub(super) result: oxoffice_pptx::PresentationTextExport,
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
