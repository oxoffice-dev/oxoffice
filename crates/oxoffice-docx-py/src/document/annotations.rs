//! Bookmarks, comments, revisions and hyperlinks.

use super::*;

#[pymethods]
impl PyBookmark {
    #[new]
    #[pyo3(signature = (*, id, name, range, direct_range, text, issue))]
    fn new(
        id: Option<i32>,
        name: Option<String>,
        range: Option<PyRef<'_, PyRunRange>>,
        direct_range: Option<PyRef<'_, PyRunRange>>,
        text: String,
        issue: Option<String>,
    ) -> Self {
        Self {
            id,
            name,
            range: range.map(|range| *range),
            direct_range: direct_range.map(|range| *range),
            text,
            issue,
        }
    }

    /// The ``w:id`` of the bookmark as an ``int``, or ``None`` when the marker has none.
    #[getter]
    fn id(&self) -> Option<i32> {
        self.id
    }

    /// The bookmark name, or ``None`` when the marker has none.
    #[getter]
    fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// The bookmark as a ``RunRange`` that counts paragraphs through tables and block content controls, or ``None``
    /// when it cannot be placed.
    #[getter]
    fn range(&self) -> Option<PyRunRange> {
        self.range
    }

    /// The bookmark as a ``RunRange`` in direct body indexes, the ones ``Document.add_bookmark`` takes. ``None`` when
    /// a marker sits in a table cell or a block content control, or when the bookmark has an ``issue``.
    #[getter]
    fn direct_range(&self) -> Option<PyRunRange> {
        self.direct_range
    }

    /// The text the bookmark covers, with the paragraphs it spans joined by a newline.
    #[getter]
    fn text(&self) -> &str {
        &self.text
    }

    /// ``None`` for a well-formed bookmark; otherwise a message that says what is wrong with the marker.
    #[getter]
    fn issue(&self) -> Option<&str> {
        self.issue.as_deref()
    }
}

/// A comment of the document, a read-only snapshot taken by ``Document.comments``. A reply has a ``parent_id``. Edit
/// comments through ``Document`` (``add_comment``, ``reply_to``, ``resolve_comment``, ``move_comment``,
/// ``remove_comment``).
#[pyclass(name = "Comment", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone)]
pub struct PyComment {
    /// The comment ``w:id``, an ``int``. The ids ``Document.reply_to``, ``resolve_comment``, ``move_comment`` and
    /// ``remove_comment`` take. A save and a reopen keep it.
    pub id: i32,
    /// The author name, or ``None`` when the file holds none.
    pub author: Option<String>,
    /// The author initials, or ``None`` when the file holds none.
    pub initials: Option<String>,
    /// The comment date as the string stored in the file (RFC 3339 form, for example ``"2026-12-05T22:21:22Z"``), or
    /// ``None`` for a comment written undated.
    pub date: Option<String>,
    /// The text of the comment, with its paragraphs joined by a newline.
    pub text: String,
    /// The ``id`` of the comment this one replies to, or ``None`` for a top-level comment.
    pub parent_id: Option<i32>,
    /// ``True`` when the comment is marked done, ``False`` when it is not, and ``None`` when the file holds no
    /// resolution entry for it (no ``commentsExtended`` entry). A comment written by oxoffice has an entry, so it
    /// reads ``False`` until resolved.
    pub resolved: Option<bool>,
    /// The durable id Word keeps for the comment in ``commentsIds.xml``, eight hexadecimal digits, or ``None`` when
    /// the file holds none.
    pub durable_id: Option<String>,
    /// The instant of the comment in UTC as a string, as Word keeps it in ``commentsExtensible.xml``, or ``None``
    /// when the file holds none for the comment.
    pub date_utc: Option<String>,
    /// The text the comment is anchored to, as a reader sees it in the accepted view, with the paragraphs it spans
    /// joined by a newline; ``None`` when the anchor could not be read (``anchor_issue`` says why). A reply reads the
    /// text of the range it was written on.
    pub anchor_text: Option<String>,
    /// The commented text as a ``StoryRunRange``, or ``None`` when the comment has no readable anchor;
    /// ``anchor_issue`` then says why.
    pub anchor: Option<PyStoryRunRange>,
    /// ``None`` when the anchor was read; otherwise the message that says why it could not be read or placed, and
    /// ``anchor_text`` and ``anchor`` are ``None``. One comment with an unreadable anchor does not stop
    /// ``Document.comments`` from listing the others.
    pub anchor_issue: Option<String>,
}

// Preserve the established metadata value equality. Derived anchor snapshots
// carry document revisions and do not change the identity of a comment record.
impl PartialEq for PyComment {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.author == other.author
            && self.initials == other.initials
            && self.date == other.date
            && self.text == other.text
            && self.parent_id == other.parent_id
            && self.resolved == other.resolved
            && self.durable_id == other.durable_id
            && self.date_utc == other.date_utc
    }
}

impl Eq for PyComment {}

#[pymethods]
impl PyComment {
    #[new]
    #[pyo3(signature = (*, id, author, initials, date, text, parent_id, resolved, anchor_text=None, anchor=None, anchor_issue=None, durable_id=None, date_utc=None))]
    #[allow(clippy::too_many_arguments)] // Preserve seven original fields plus optional anchor snapshots and Word's metadata.
    fn new(
        id: i32,
        author: Option<String>,
        initials: Option<String>,
        date: Option<String>,
        text: String,
        parent_id: Option<i32>,
        resolved: Option<bool>,
        anchor_text: Option<String>,
        anchor: Option<PyRef<'_, PyStoryRunRange>>,
        anchor_issue: Option<String>,
        durable_id: Option<String>,
        date_utc: Option<String>,
    ) -> Self {
        Self {
            durable_id,
            date_utc,
            anchor_text,
            anchor: anchor.map(|range| (*range).clone()),
            anchor_issue,
            id,
            author,
            initials,
            date,
            text,
            parent_id,
            resolved,
        }
    }
}

/// A field of the document with its place, a read-only snapshot taken by ``Document.fields``. ``anchor`` runs from the
/// field's begin to its end as a ``StoryRunRange``, so ``anchor.start.item`` is the paragraph that holds the field and
/// ``anchor.start.item.story`` the story it lives in. Find a field's paragraph this way and edit through ``Document``;
/// a snapshot changes nothing.
#[pyclass(name = "Field", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone)]
pub struct PyField {
    /// The position of the field in ``Document.fields``, from zero, in document order. It is NOT the ``field_index``
    /// of ``Document.update_all_fields``, which numbers the fields it evaluates and leaves some out.
    pub index: usize,
    /// The field instruction, trimmed, as ``FieldEvaluation.instruction`` gives it (``"PAGE"``).
    pub instruction: String,
    /// The result text stored in the document. For a field that spans paragraphs, the paragraphs between its separator
    /// and its end joined with ``"\n"``. Empty for a field with no result.
    pub result: String,
    /// ``"simple"`` for a ``w:fldSimple`` element, ``"complex"`` for a ``w:fldChar`` begin, separate and end sequence.
    pub kind: String,
    /// The kind of story that holds the field's beginning: ``"body"``, ``"table_cell"``, ``"header"``, ``"footer"``,
    /// ``"footnote"``, ``"endnote"``, ``"comment"`` or ``"text_box"``.
    pub story_kind: String,
    /// The field from its begin to its end as a ``StoryRunRange``: ``start.run_index`` and ``end.run_index`` bound the
    /// run that holds a field inside one paragraph (the whole hyperlink, content control or revision that owns it, so
    /// a comment moved onto the anchor wraps the owner), and the two ends are in different paragraphs for a field that
    /// spans paragraphs. ``anchor.start.item`` leads to the paragraph.
    pub anchor: PyStoryRunRange,
    /// ``True`` when the field begins and ends in different paragraphs, as a table of contents or an ``IF`` over two
    /// paragraphs does.
    pub spans_paragraphs: bool,
    /// The producer's update marker (``w:dirty``) when the file writes one, else ``None``.
    pub dirty: Option<bool>,
    /// The field's own lock (``w:fldLock``) when the file writes one, else ``None``.
    pub locked: Option<bool>,
}

// A snapshot compares by what the field is. Its anchor carries the document
// revision it was read at, as a comment's does.
impl PartialEq for PyField {
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index
            && self.instruction == other.instruction
            && self.result == other.result
            && self.kind == other.kind
            && self.story_kind == other.story_kind
            && self.spans_paragraphs == other.spans_paragraphs
            && self.dirty == other.dirty
            && self.locked == other.locked
    }
}

impl Eq for PyField {}

/// A tracked change of the document, a read-only snapshot taken by ``Document.revisions``. Accept or reject one with
/// ``Document.accept_revision_id`` or ``Document.reject_revision_id``.
#[pyclass(name = "Revision", frozen, get_all, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyRevision {
    /// The ``w:id`` of the change, an ``int``, as ``Document.accept_revision_id`` and ``reject_revision_id`` take it.
    pub id: i64,
    /// The author of the change.
    pub author: String,
    /// The date of the change as the string stored in the file (RFC 3339 form), or ``None`` when the change is
    /// undated.
    pub timestamp: Option<String>,
    /// The kind as a string: ``"insertion"``, ``"deletion"``, ``"move_from"``, ``"move_to"``,
    /// ``"run_property_change"``, ``"paragraph_property_change"``, ``"table_property_change"``,
    /// ``"section_property_change"``, ``"row_property_change"``, ``"cell_property_change"``,
    /// ``"table_property_exception_change"``, ``"table_grid_change"``, ``"numbering_change"``, ``"cell_insertion"``
    /// or ``"cell_deletion"``.
    pub kind: String,
    /// The ``Story`` that holds the change, or ``None`` when it is not known. ``Document.revisions`` lists the
    /// changes of every story, and ``story.kind`` says which (``"body"``, ``"header"``, ``"footnote"``...).
    pub story: Option<PyStory>,
    /// The text the change covers: the inserted or deleted text, or the text of the runs a property change applies
    /// to. An empty string when the change covers no text, as for an inserted paragraph mark.
    pub text: String,
}

#[pymethods]
impl PyRevision {
    #[new]
    #[pyo3(signature = (*, id, author, timestamp, kind, story=None, text=String::new()), text_signature = "(*, id, author, timestamp, kind, story=None, text='')")]
    fn new(
        id: i64,
        author: String,
        timestamp: Option<String>,
        kind: String,
        story: Option<PyRef<'_, PyStory>>,
        text: String,
    ) -> Self {
        Self {
            id,
            author,
            timestamp,
            kind,
            story: story.map(|story| story.clone()),
            text,
        }
    }
}

pub(super) fn revision_kind_name(kind: oxoffice_docx::RevisionKind) -> &'static str {
    kind.name()
}

/// Equality covers the public fields only, so a snapshot equals a record
/// rebuilt from them.
impl PartialEq for PyHyperlink {
    fn eq(&self, other: &Self) -> bool {
        self.story == other.story
            && self.index_path == other.index_path
            && self.text == other.text
            && self.url == other.url
            && self.anchor == other.anchor
            && self.relationship_id == other.relationship_id
    }
}

impl Eq for PyHyperlink {}

/// A digest of one story's link layout: the item path and text of every link
/// in order. Retargeting a link keeps it, and adding or removing one changes it.
pub(super) fn story_link_layout<'a>(
    links: impl IntoIterator<Item = (&'a [usize], &'a str)>,
) -> u64 {
    let mut hasher = DefaultHasher::new();
    for (index_path, text) in links {
        index_path.hash(&mut hasher);
        text.hash(&mut hasher);
    }
    hasher.finish()
}

#[pymethods]
impl PyHyperlink {
    #[new]
    #[pyo3(signature = (*, story, index_path, text, url, anchor, relationship_id))]
    fn new(
        story: PyRef<'_, PyStory>,
        index_path: Vec<usize>,
        text: String,
        url: Option<String>,
        anchor: Option<String>,
        relationship_id: Option<String>,
    ) -> Self {
        Self {
            story: story.clone(),
            index_path,
            text,
            url,
            anchor,
            relationship_id,
            position: None,
            owner: None,
        }
    }

    /// The ``Story`` that holds the link.
    #[getter]
    fn story(&self) -> PyStory {
        self.story.clone()
    }

    /// The position of the paragraph that holds the link in its story, as a tuple of indexes; links in one paragraph
    /// share it.
    #[getter]
    fn index_path<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.index_path.iter().copied())
    }

    /// The visible text of the link.
    #[getter]
    fn text(&self) -> &str {
        &self.text
    }

    /// The target address of an external link, or ``None`` for an internal link.
    #[getter]
    fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }

    /// The bookmark name an internal link points to, or ``None`` for an external link.
    #[getter]
    fn anchor(&self) -> Option<&str> {
        self.anchor.as_deref()
    }

    /// The relationship id (for example ``"rId1"``) of an external link, or ``None`` for an internal link.
    #[getter]
    fn relationship_id(&self) -> Option<&str> {
        self.relationship_id.as_deref()
    }
}
