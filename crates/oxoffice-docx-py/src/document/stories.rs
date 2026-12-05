//! Stories and their items, paragraphs, run positions and run ranges.

use super::*;

#[pymethods]
impl PyStory {
    /// The kind of the story: ``"body"``, ``"table_cell"``, ``"header"``, ``"footer"``, ``"footnote"``,
    /// ``"endnote"``, ``"comment"`` or ``"text_box"``.
    #[getter]
    fn kind(&self) -> &str {
        &self.kind
    }
    /// The name of the package part the story is in, for example ``/word/document.xml``.
    #[getter]
    fn part_name(&self) -> &str {
        &self.part_name
    }
    /// The index of the story's owner in its part. It is 0 for the body.
    #[getter]
    fn owner_index(&self) -> usize {
        self.owner_index
    }
    #[new]
    #[pyo3(signature = (*, kind, part_name, owner_index))]
    fn new(kind: String, part_name: String, owner_index: usize) -> Self {
        Self {
            kind,
            part_name,
            owner_index,
            binding: None,
        }
    }
}

#[pymethods]
impl PyStoryItem {
    #[new]
    #[pyo3(signature = (*, story, kind, index_path, text, xml=None, direct_body_index=None, revision=0))]
    fn new(
        story: PyRef<'_, PyStory>,
        kind: String,
        index_path: Vec<usize>,
        text: Option<String>,
        xml: Option<&[u8]>,
        direct_body_index: Option<usize>,
        revision: u64,
    ) -> Self {
        Self {
            story: story.clone(),
            kind,
            index_path,
            direct_body_index,
            text,
            xml: xml.unwrap_or_default().to_vec(),
            revision,
            binding: None,
            document: None,
        }
    }

    /// The ``Story`` that holds the item.
    #[getter]
    fn story(&self) -> PyStory {
        self.story.clone()
    }

    /// The kind of item: ``"paragraph"``, ``"table"``, ``"content_control"``, ``"field"``, ``"drawing"`` or
    /// ``"preserved_node"``.
    #[getter]
    fn kind(&self) -> &str {
        &self.kind
    }

    /// The position of the item in its story, as a tuple of indexes through nested content.
    #[getter]
    fn index_path<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.index_path.iter().copied())
    }

    /// The index of the item among the direct children of the main body, the coordinate ``RunPosition`` takes.
    /// ``None`` for an item outside the main body or nested in a table or a content control.
    #[getter]
    fn direct_body_index(&self) -> Option<usize> {
        self.direct_body_index
    }

    /// The text of the item, or ``None`` when it has none (a table, a preserved node or an empty paragraph).
    #[getter]
    fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    /// The XML of the item as ``bytes``, with the namespaces in scope declared so it parses alone.
    #[getter]
    fn xml<'py>(&self, py: Python<'py>) -> Bound<'py, PyBytes> {
        PyBytes::new(py, &self.xml)
    }

    /// The document revision counter at the moment of the snapshot. It lets the document tell that the item is stale
    /// after a structural edit.
    #[getter]
    fn revision(&self) -> u64 {
        self.revision
    }

    /// A paragraph handle for this paragraph item, or ``None`` for another kind or an item that was not read from a
    /// document.
    #[getter]
    fn paragraph(&self, py: Python<'_>) -> PyResult<Option<Py<PyParagraph>>> {
        let (Some(document), "paragraph", [index, ..]) = (
            &self.document,
            self.kind.as_str(),
            self.index_path.as_slice(),
        ) else {
            return Ok(None);
        };
        let document = document.clone_ref(py);
        let (location, path) = {
            let owner = document.borrow(py);
            let location = owner.native_location(py, self)?;
            let path = owner.revisions.capture(smallvec![PathSeg::Para(*index)]);
            (location, path)
        };
        Py::new(
            py,
            PyParagraph::for_story(document, path, location).bind_current(py, None)?,
        )
        .map(Some)
    }
}

impl PyStoryParagraph {
    /// A paragraph whose story is not bound to a document, as a refusal
    /// reports it after the candidate it was read from is dropped.
    pub(crate) fn unbound(paragraph: oxoffice_docx::StoryParagraph) -> Self {
        Self {
            kind: story_kind_name(paragraph.kind).to_owned(),
            story: story_snapshot(paragraph.location.story()),
            index_path: paragraph.location.index_path().to_vec(),
            style: paragraph.style,
            style_name: None,
            text: paragraph.text,
        }
    }
}

#[pymethods]
impl PyStoryParagraph {
    /// The story of the part: body, header, footer, footnote, endnote or comment. A table cell or a text box takes
    /// the kind of the story around it.
    #[getter]
    fn kind(&self) -> &str {
        &self.kind
    }

    /// The name of the package part the paragraph is in, for example ``/word/document.xml``.
    #[getter]
    fn part_name(&self) -> &str {
        &self.story.part_name
    }

    /// The story that holds the paragraph: the part's story, a table cell or a text box.
    #[getter]
    fn story(&self) -> PyStory {
        self.story.clone()
    }

    /// The index path of the paragraph's item in its story, as ``Document.story_items`` uses it. It counts every item
    /// of the story, not only paragraphs.
    #[getter]
    fn index_path<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.index_path.iter().copied())
    }

    /// The style the paragraph names in its own properties, or ``None`` when it names none and the default paragraph
    /// style applies.
    #[getter]
    fn style(&self) -> Option<&str> {
        self.style.as_deref()
    }

    /// The display name of the style, ``None`` when the paragraph has none or the style has no name (and for a
    /// paragraph read from a refusal).
    #[getter]
    fn style_name(&self) -> Option<&str> {
        self.style_name.as_deref()
    }

    /// The accepted-view text of the paragraph: tracked insertions in, deletions and moved-away text out, a tab as
    /// ``\t`` and a break as ``\n``.
    #[getter]
    fn text(&self) -> &str {
        &self.text
    }

    fn __repr__(&self) -> String {
        format!(
            "StoryParagraph(kind={:?}, part_name={:?}, style={}, text={:?})",
            self.kind,
            self.story.part_name,
            self.style
                .as_ref()
                .map_or_else(|| "None".to_owned(), |style| format!("{style:?}")),
            self.text
        )
    }
}

#[pymethods]
impl PyStoryRunPosition {
    /// Take a `StoryItem`, or a `Paragraph` handle, which also reaches a
    /// paragraph inside a block content control.
    #[new]
    #[pyo3(signature = (*, item = None, run_index, paragraph = None))]
    fn new(
        py: Python<'_>,
        item: Option<PyRef<'_, PyStoryItem>>,
        run_index: usize,
        paragraph: Option<PyRef<'_, PyParagraph>>,
    ) -> PyResult<Self> {
        let item = match (item, paragraph) {
            (Some(item), None) => item.clone(),
            (None, Some(paragraph)) => PyDocument::paragraph_story_item(py, &paragraph)?,
            _ => {
                return Err(PyTypeError::new_err(
                    "StoryRunPosition takes exactly one of item and paragraph",
                ));
            }
        };
        Ok(Self { item, run_index })
    }

    /// The ``StoryItem`` of the paragraph the position is in.
    #[getter]
    fn item(&self) -> PyStoryItem {
        self.item.clone()
    }

    /// The run boundary in the paragraph, counted from zero.
    #[getter]
    fn run_index(&self) -> usize {
        self.run_index
    }
}

#[pymethods]
impl PyStoryRunRange {
    #[new]
    #[pyo3(signature = (*, start, end))]
    fn new(start: PyRef<'_, PyStoryRunPosition>, end: PyRef<'_, PyStoryRunPosition>) -> Self {
        Self {
            start: start.clone(),
            end: end.clone(),
        }
    }

    /// The ``StoryRunPosition`` where the range starts, included.
    #[getter]
    fn start(&self) -> PyStoryRunPosition {
        self.start.clone()
    }

    /// The ``StoryRunPosition`` where the range ends, excluded.
    #[getter]
    fn end(&self) -> PyStoryRunPosition {
        self.end.clone()
    }
}
