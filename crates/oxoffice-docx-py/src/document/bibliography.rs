//! Bibliography sources, style, citations, bibliographies and the update of
//! their results.
//!
//! Styles, kinds, roles and fields are the facade's stable snake-case names
//! (`BibliographyStyle::name` and its siblings). The value classes hold the
//! native values, so they compare as the facade does.

use super::*;

use oxoffice_docx::{
    BibliographyAuthor, BibliographyContributor, BibliographyContributorRole, BibliographyOptions,
    BibliographyPerson, BibliographyProperty, BibliographySource, BibliographySourceField,
    BibliographySourceInfo, BibliographySourceKind, BibliographyStyle, BibliographyStyleInfo,
    BibliographyUpdateReport, CitationOptions, CitationSourceOptions,
};

fn style_from_name(name: &str) -> PyResult<BibliographyStyle> {
    BibliographyStyle::from_name(name).ok_or_else(|| {
        PyValueError::new_err(format!(
            "unknown bibliography style {name:?}, expected one of {}",
            BibliographyStyle::ALL
                .map(BibliographyStyle::name)
                .join(", ")
        ))
    })
}

/// The strings of `value`: one string, or a sequence of them.
fn name_parts(value: &Bound<'_, PyAny>, label: &str) -> PyResult<Vec<String>> {
    if let Ok(part) = value.cast::<PyString>() {
        return Ok(vec![part.to_str()?.to_owned()]);
    }
    require_carrier_sequence(value, label)?;
    value
        .try_iter()?
        .map(|part| {
            part?
                .extract::<String>()
                .map_err(|_| PyTypeError::new_err(format!("{label} must hold strings")))
        })
        .collect()
}

/// The items of a sequence argument that must not be a bare string.
fn sequence_items<'py>(value: &Bound<'py, PyAny>, label: &str) -> PyResult<Vec<Bound<'py, PyAny>>> {
    require_carrier_sequence(value, label)?;
    value.try_iter()?.collect()
}

fn strings(value: &Bound<'_, PyAny>, label: &str) -> PyResult<Vec<String>> {
    sequence_items(value, label)?
        .iter()
        .map(|item| {
            item.extract::<String>()
                .map_err(|_| PyTypeError::new_err(format!("{label} must hold strings")))
        })
        .collect()
}

/// One person's name: last, first and middle parts, each in order.
///
/// Each part takes one string or a sequence of strings (``last=["van", "Gogh"]`` keeps two last-name parts).
#[pyclass(name = "BibliographyPerson", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyBibliographyPerson {
    inner: BibliographyPerson,
}

#[pymethods]
impl PyBibliographyPerson {
    #[new]
    #[pyo3(signature = (last, first = None, middle = None))]
    fn new(
        last: &Bound<'_, PyAny>,
        first: Option<&Bound<'_, PyAny>>,
        middle: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let optional = |value: Option<&Bound<'_, PyAny>>, label| {
            value.map_or(Ok(Vec::new()), |value| name_parts(value, label))
        };
        Ok(Self {
            inner: BibliographyPerson {
                last: name_parts(last, "last")?,
                first: optional(first, "first")?,
                middle: optional(middle, "middle")?,
            },
        })
    }

    /// The last-name parts of the person, in order, as a tuple of ``str`` (empty when there are none).
    #[getter]
    fn last<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, &self.inner.last)
    }

    /// The first-name parts of the person, in order, as a tuple of ``str`` (empty when there are none).
    #[getter]
    fn first<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, &self.inner.first)
    }

    /// The middle-name parts of the person, in order, as a tuple of ``str`` (empty when there are none).
    #[getter]
    fn middle<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, &self.inner.middle)
    }
}

/// One contributor in source order: a role and either people or a corporate name.
///
/// Build it as ``BibliographyContributor(role, people=[BibliographyPerson(...)])`` or
/// ``BibliographyContributor(role, corporate="NASA")``; giving both or neither raises ``ValueError``.
#[pyclass(name = "BibliographyContributor", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyBibliographyContributor {
    inner: BibliographyContributor,
}

#[pymethods]
impl PyBibliographyContributor {
    #[new]
    #[pyo3(signature = (role, *, people = None, corporate = None))]
    fn new(
        role: &str,
        people: Option<&Bound<'_, PyAny>>,
        corporate: Option<String>,
    ) -> PyResult<Self> {
        let role = BibliographyContributorRole::from_name(role)
            .ok_or_else(|| PyValueError::new_err(format!("unknown contributor role {role:?}")))?;
        let value = match (people, corporate) {
            (Some(people), None) => BibliographyAuthor::People(
                sequence_items(people, "people")?
                    .iter()
                    .map(|person| {
                        person
                            .cast::<PyBibliographyPerson>()
                            .map(|person| person.get().inner.clone())
                            .map_err(|_| {
                                PyTypeError::new_err("people must hold BibliographyPerson values")
                            })
                    })
                    .collect::<PyResult<_>>()?,
            ),
            (None, Some(name)) => BibliographyAuthor::Corporate(name),
            _ => {
                return Err(PyValueError::new_err(
                    "a contributor takes exactly one of people and corporate",
                ));
            }
        };
        Ok(Self {
            inner: BibliographyContributor { role, value },
        })
    }

    /// The role of this contributor in the source: ``"artist"``, ``"author"``, ``"book_author"``, ``"compiler"``,
    /// ``"composer"``, ``"conductor"``, ``"counsel"``, ``"director"``, ``"editor"``, ``"interviewee"``,
    /// ``"interviewer"``, ``"inventor"``, ``"performer"``, ``"producer_name"``, ``"translator"`` or ``"writer"``; the
    /// constructor raises ``ValueError`` for another role.
    #[getter]
    fn role(&self) -> &'static str {
        self.inner.role.name()
    }

    /// The people of this contributor as a tuple of ``BibliographyPerson`` in source order, or ``None`` when the
    /// contributor is a corporate name (see ``corporate``).
    #[getter]
    fn people<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyTuple>>> {
        let BibliographyAuthor::People(people) = &self.inner.value else {
            return Ok(None);
        };
        let people = people
            .iter()
            .map(|person| {
                Py::new(
                    py,
                    PyBibliographyPerson {
                        inner: person.clone(),
                    },
                )
            })
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, people).map(Some)
    }

    /// The corporate (organisation) name of this contributor, or ``None`` when the contributor is made of people (see
    /// ``people``).
    #[getter]
    fn corporate(&self) -> Option<&str> {
        match &self.inner.value {
            BibliographyAuthor::Corporate(name) => Some(name),
            BibliographyAuthor::People(_) => None,
        }
    }
}

/// An editable source: tag, kind, GUID, locale, contributors and fields, each in order.
///
/// ``kind`` is one of ``"article_in_a_periodical"``, ``"book"``, ``"book_section"``, ``"journal_article"``,
/// ``"conference_proceedings"``, ``"report"``, ``"sound_recording"``, ``"performance"``, ``"art"``,
/// ``"document_from_internet_site"``, ``"internet_site"``, ``"film"``, ``"interview"``, ``"patent"``,
/// ``"electronic_source"``, ``"case"`` or ``"misc"``; another value raises ``ValueError``. ``fields`` are
/// ``(field, value)`` pairs of strings (a list of two strings is accepted too), for example ``("title", "...")``,
/// ``("year", "1903")``, ``("city", "...")``, ``("publisher", "...")``, ``("journal_name", "...")``,
/// ``("pages", "...")`` or ``("url", "...")``; the full list of field names is on ``fields``.
#[pyclass(name = "BibliographySource", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyBibliographySource {
    inner: BibliographySource,
}

#[pymethods]
impl PyBibliographySource {
    #[new]
    #[pyo3(signature = (tag, kind, *, guid = String::new(), locale = None, contributors = None, fields = None))]
    fn new(
        tag: String,
        kind: &str,
        guid: String,
        locale: Option<u32>,
        contributors: Option<&Bound<'_, PyAny>>,
        fields: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let kind = BibliographySourceKind::from_name(kind)
            .ok_or_else(|| PyValueError::new_err(format!("unknown source kind {kind:?}")))?;
        let contributors = match contributors {
            None => Vec::new(),
            Some(contributors) => sequence_items(contributors, "contributors")?
                .iter()
                .map(|contributor| {
                    contributor
                        .cast::<PyBibliographyContributor>()
                        .map(|contributor| contributor.get().inner.clone())
                        .map_err(|_| {
                            PyTypeError::new_err(
                                "contributors must hold BibliographyContributor values",
                            )
                        })
                })
                .collect::<PyResult<_>>()?,
        };
        let properties = match fields {
            None => Vec::new(),
            Some(fields) => sequence_items(fields, "fields")?
                .iter()
                .map(|pair| {
                    // Any pair: a tuple, or a list as `json.load` reads `sources --json`.
                    let shape =
                        || PyValueError::new_err("a field is a (field, value) pair of strings");
                    let items = sequence_items(pair, "a field").map_err(|_| shape())?;
                    let [field, value] = items.as_slice() else {
                        return Err(shape());
                    };
                    let (field, value) = (
                        field.extract::<String>().map_err(|_| shape())?,
                        value.extract::<String>().map_err(|_| shape())?,
                    );
                    let field = BibliographySourceField::from_name(&field).ok_or_else(|| {
                        PyValueError::new_err(format!("unknown source field {field:?}"))
                    })?;
                    Ok(BibliographyProperty { field, value })
                })
                .collect::<PyResult<_>>()?,
        };
        Ok(Self {
            inner: BibliographySource {
                tag,
                guid,
                kind,
                locale,
                contributors,
                properties,
            },
        })
    }

    /// The tag of the source, the key a citation uses to refer to it.
    #[getter]
    fn tag(&self) -> &str {
        &self.inner.tag
    }

    /// The kind of the source, for example ``"book"``, ``"journal_article"`` or ``"report"``.
    #[getter]
    fn kind(&self) -> &'static str {
        self.inner.kind.name()
    }

    /// The GUID of the source. It is an empty string when the source holds none.
    #[getter]
    fn guid(&self) -> &str {
        &self.inner.guid
    }

    /// The locale of the source as a Windows LCID, or ``None`` when the source names none.
    #[getter]
    fn locale(&self) -> Option<u32> {
        self.inner.locale
    }

    /// The contributors of the source, in source order, as a tuple of ``BibliographyContributor``.
    #[getter]
    fn contributors<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let contributors = self
            .inner
            .contributors
            .iter()
            .map(|contributor| {
                Py::new(
                    py,
                    PyBibliographyContributor {
                        inner: contributor.clone(),
                    },
                )
            })
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, contributors)
    }

    /// The fields of the source as a tuple of ``(field, value)`` pairs in source order, where ``field`` is a field
    /// name such as ``"journal_name"`` or ``"city"`` and ``value`` its text. The names are ``abbreviated_case_number``,
    /// ``album_title``, ``book_title``, ``broadcaster``, ``broadcast_title``, ``case_number``, ``chapter_number``,
    /// ``city``, ``comments``, ``conference_name``, ``country_region``, ``court``, ``day``, ``day_accessed``,
    /// ``department``, ``distributor``, ``edition``, ``institution``, ``internet_site_title``, ``issue``,
    /// ``journal_name``, ``medium``, ``month``, ``month_accessed``, ``number_volumes``, ``pages``, ``patent_number``,
    /// ``periodical_title``, ``production_company``, ``publication_title``, ``publisher``, ``recording_number``,
    /// ``reference_order``, ``reporter``, ``short_title``, ``standard_number``, ``state_province``, ``station``,
    /// ``theater``, ``thesis_type``, ``title``, ``patent_type``, ``url``, ``version``, ``volume``, ``year`` and
    /// ``year_accessed``; the constructor raises ``ValueError`` for another name.
    #[getter]
    fn fields<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(
            py,
            self.inner
                .properties
                .iter()
                .map(|property| (property.field.name(), property.value.as_str())),
        )
    }
}

/// One cited source and its own switches.
///
/// ``CitationSource(tag, *, pages=None, volume=None, prefix=None, suffix=None, suppress_author=False,
/// suppress_year=False, suppress_title=False)``: ``pages``, ``volume``, ``prefix`` and ``suffix`` are strings shown
/// in the citation.
#[pyclass(name = "CitationSource", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyCitationSource {
    inner: CitationSourceOptions,
}

#[pymethods]
impl PyCitationSource {
    #[new]
    #[pyo3(signature = (tag, *, pages = None, volume = None, prefix = None, suffix = None, suppress_author = false, suppress_year = false, suppress_title = false))]
    #[allow(clippy::too_many_arguments)]
    fn new(
        tag: String,
        pages: Option<String>,
        volume: Option<String>,
        prefix: Option<String>,
        suffix: Option<String>,
        suppress_author: bool,
        suppress_year: bool,
        suppress_title: bool,
    ) -> Self {
        Self {
            inner: CitationSourceOptions {
                tag,
                pages,
                volume,
                prefix,
                suffix,
                suppress_author,
                suppress_year,
                suppress_title,
            },
        }
    }

    /// The tag of the cited source, as in ``BibliographySource.tag``.
    #[getter]
    fn tag(&self) -> &str {
        &self.inner.tag
    }

    /// The page or page range shown in the citation, or ``None`` when none is set.
    #[getter]
    fn pages(&self) -> Option<&str> {
        self.inner.pages.as_deref()
    }

    /// The volume shown in the citation, or ``None`` when none is set.
    #[getter]
    fn volume(&self) -> Option<&str> {
        self.inner.volume.as_deref()
    }

    /// The text shown before the citation, or ``None`` when none is set.
    #[getter]
    fn prefix(&self) -> Option<&str> {
        self.inner.prefix.as_deref()
    }

    /// The text shown after the citation, or ``None`` when none is set.
    #[getter]
    fn suffix(&self) -> Option<&str> {
        self.inner.suffix.as_deref()
    }

    /// ``True`` when the citation leaves out the author for this source.
    #[getter]
    fn suppress_author(&self) -> bool {
        self.inner.suppress_author
    }

    /// ``True`` when the citation leaves out the year for this source.
    #[getter]
    fn suppress_year(&self) -> bool {
        self.inner.suppress_year
    }

    /// ``True`` when the citation leaves out the title for this source.
    #[getter]
    fn suppress_title(&self) -> bool {
        self.inner.suppress_title
    }
}

/// A source as saved: its identity, the editable source when it has one, and what could not be read.
#[pyclass(name = "BibliographySourceInfo", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyBibliographySourceInfo {
    inner: BibliographySourceInfo,
}

#[pymethods]
impl PyBibliographySourceInfo {
    /// The tag of the source as saved.
    #[getter]
    fn tag(&self) -> &str {
        &self.inner.tag
    }

    /// The GUID of the source as saved, or ``None`` when it has none.
    #[getter]
    fn guid(&self) -> Option<&str> {
        self.inner.guid.as_deref()
    }

    /// The source type as saved in the file, or ``None`` when absent. It is reported even when the source is not
    /// editable.
    #[getter]
    fn source_type(&self) -> Option<&str> {
        self.inner.source_type.as_deref()
    }

    /// The editable ``BibliographySource`` for this source, or ``None`` when its content is not one oxoffice can edit
    /// (see ``diagnostics``).
    #[getter]
    fn supported(&self) -> Option<PyBibliographySource> {
        self.inner
            .supported
            .clone()
            .map(|inner| PyBibliographySource { inner })
    }

    /// What could not be read of this source, as a tuple of messages. It is empty when the source was read in full.
    #[getter]
    fn diagnostics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, &self.inner.diagnostics)
    }
}

/// The saved style metadata and the style it names, when it is one of the twelve: ``"apa6"``, ``"chicago"``,
/// ``"gb7714"``, ``"gost_name"``, ``"gost_title"``, ``"harvard_anglia"``, ``"ieee"``, ``"iso690_author_date"``,
/// ``"iso690_numeric"``, ``"mla7"``, ``"sist02"`` and ``"turabian"``.
#[pyclass(name = "BibliographyStyleInfo", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyBibliographyStyleInfo {
    inner: BibliographyStyleInfo,
}

#[pymethods]
impl PyBibliographyStyleInfo {
    /// The saved style name (the ``StyleName`` attribute of the sources collection), or ``None`` when absent.
    #[getter]
    fn style_key(&self) -> Option<&str> {
        self.inner.style_key.as_deref()
    }

    /// The saved style path (the ``SelectedStyle`` attribute of the sources collection), or ``None`` when absent.
    #[getter]
    fn style_path(&self) -> Option<&str> {
        self.inner.style_path.as_deref()
    }

    /// Always ``None`` for a style read from a document: the saved style metadata has no formatting locale, which
    /// belongs to each citation and bibliography field.
    #[getter]
    fn locale(&self) -> Option<u32> {
        self.inner.locale
    }

    /// The name of the style, such as ``"apa6"`` or ``"ieee"``, when the saved style is one of the twelve oxoffice
    /// knows, else ``None``.
    #[getter]
    fn supported_style(&self) -> Option<&'static str> {
        self.inner.supported_style.map(BibliographyStyle::name)
    }
}

/// What an update rebuilt.
#[pyclass(name = "BibliographyUpdateReport", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyBibliographyUpdateReport {
    inner: BibliographyUpdateReport,
}

#[pymethods]
impl PyBibliographyUpdateReport {
    /// The number of citations whose result the update rewrote.
    #[getter]
    fn updated_citations(&self) -> usize {
        self.inner.updated_citations
    }

    /// The number of bibliographies whose result the update rebuilt.
    #[getter]
    fn rebuilt_bibliographies(&self) -> usize {
        self.inner.rebuilt_bibliographies
    }

    /// Messages about what the update could not do or had to skip, as a tuple of ``str``.
    #[getter]
    fn diagnostics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, &self.inner.diagnostics)
    }
}

fn source_argument(source: &Bound<'_, PyAny>) -> PyResult<BibliographySource> {
    source
        .cast::<PyBibliographySource>()
        .map(|source| source.get().inner.clone())
        .map_err(|_| PyTypeError::new_err("source must be a BibliographySource"))
}

fn citation_options(sources: &Bound<'_, PyAny>, locale: Option<u32>) -> PyResult<CitationOptions> {
    let sources = sequence_items(sources, "sources")?
        .iter()
        .map(|source| {
            if let Ok(tag) = source.cast::<PyString>() {
                return Ok(CitationSourceOptions {
                    tag: tag.to_str()?.to_owned(),
                    pages: None,
                    volume: None,
                    prefix: None,
                    suffix: None,
                    suppress_author: false,
                    suppress_year: false,
                    suppress_title: false,
                });
            }
            source
                .cast::<PyCitationSource>()
                .map(|source| source.get().inner.clone())
                .map_err(|_| {
                    PyTypeError::new_err("sources must hold tags or CitationSource values")
                })
        })
        .collect::<PyResult<_>>()?;
    Ok(CitationOptions { sources, locale })
}

fn bibliography_options(
    style: &str,
    locale: Option<u32>,
    locale_filter: Option<u32>,
    tags: Option<&Bound<'_, PyAny>>,
) -> PyResult<BibliographyOptions> {
    Ok(BibliographyOptions {
        style: style_from_name(style)?,
        locale,
        locale_filter,
        tags: tags.map_or(Ok(Vec::new()), |tags| strings(tags, "tags"))?,
    })
}

impl PyDocument {
    pub(super) fn bibliography_sources_impl<'py>(
        &self,
        py: Python<'py>,
    ) -> PyResult<Bound<'py, PyTuple>> {
        let sources = self
            .inner
            .bibliography_sources()
            .map_err(|error| docx_to_pyerr(py, error))?
            .into_iter()
            .map(|inner| Py::new(py, PyBibliographySourceInfo { inner }))
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, sources)
    }

    pub(super) fn add_bibliography_source_impl(
        &mut self,
        py: Python<'_>,
        source: &Bound<'_, PyAny>,
    ) -> PyResult<String> {
        let source = source_argument(source)?;
        // The source collection is edited in place: no body content
        // changes, so every handle stays bound.
        self.inner
            .add_bibliography_source(&source)
            .map_err(|error| docx_to_pyerr(py, error))
    }

    pub(super) fn replace_bibliography_source_impl(
        &mut self,
        py: Python<'_>,
        source: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let mut source = source_argument(source)?;
        if source.guid.is_empty() {
            // The refusals `replace-source` gives for the same case.
            let refused = |message: String| {
                docx_to_pyerr(
                    py,
                    oxoffice_docx::Error::Other(format!("bibliography: {message}")),
                )
            };
            let existing = self
                .inner
                .bibliography_sources()
                .map_err(|error| docx_to_pyerr(py, error))?
                .into_iter()
                .find(|info| info.tag == source.tag)
                .ok_or_else(|| {
                    refused(format!("source {:?}: no source has this tag", source.tag))
                })?;
            source.guid = existing.guid.ok_or_else(|| {
                refused(format!("source {:?}: the source has no GUID", source.tag))
            })?;
        }
        // In place, as add_bibliography_source.
        self.inner
            .replace_bibliography_source(&source)
            .map_err(|error| docx_to_pyerr(py, error))
    }

    pub(super) fn remove_bibliography_source_impl(
        &mut self,
        py: Python<'_>,
        tag: &str,
    ) -> PyResult<()> {
        let mut candidate = self.inner.clone_for_staging();
        candidate
            .remove_bibliography_source(tag)
            .map_err(|error| docx_to_pyerr(py, error))?;
        self.publish_api_candidate(py, candidate, "Document.remove_bibliography_source")
    }

    pub(super) fn bibliography_style_impl(
        &self,
        py: Python<'_>,
    ) -> PyResult<Option<PyBibliographyStyleInfo>> {
        Ok(self
            .inner
            .bibliography_style()
            .map_err(|error| docx_to_pyerr(py, error))?
            .map(|inner| PyBibliographyStyleInfo { inner }))
    }

    pub(super) fn set_bibliography_options_impl(
        &mut self,
        py: Python<'_>,
        style: &str,
        locale: Option<u32>,
        locale_filter: Option<u32>,
        tags: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let options = bibliography_options(style, locale, locale_filter, tags)?;
        let mut candidate = self.inner.clone_for_staging();
        candidate
            .set_bibliography_options(&options)
            .map_err(|error| docx_to_pyerr(py, error))?;
        self.publish_api_candidate(py, candidate, "Document.set_bibliography_options")
    }

    pub(super) fn insert_citation_impl(
        &mut self,
        py: Python<'_>,
        position: &Bound<'_, PyAny>,
        sources: &Bound<'_, PyAny>,
        locale: Option<u32>,
    ) -> PyResult<()> {
        let position = position
            .cast::<PyStoryRunPosition>()
            .map_err(|_| PyTypeError::new_err("position must be a StoryRunPosition"))?
            .borrow();
        let options = citation_options(sources, locale)?;
        if self.insert_citation_in_place(py, &position, &options)? {
            return Ok(());
        }
        let native = oxoffice_docx::StoryRunPosition {
            location: self.native_location(py, &position.item)?,
            run_index: position.run_index,
        };
        let mut candidate = self.inner.clone_for_staging();
        candidate
            .insert_citation(&native, &options)
            .map_err(|error| docx_to_pyerr(py, error))?;
        self.publish_api_candidate(py, candidate, "Document.insert_citation")
    }

    /// `Document.insert_citation` at a position in a direct body paragraph,
    /// edited where it stands and published alone: the paragraph keeps its
    /// owner, its runs are born again, and every other handle stays. `false`
    /// leaves the document and every handle as they were, and the caller
    /// takes the staged route: a position the document did not list (its
    /// direct body index unchecked), one outside a direct body paragraph (a
    /// cell, a header, a note, a block content control), or a paragraph the
    /// block replacement does not take. A refusal leaves them as they were
    /// too. Debug builds check the outcome against the staged route.
    fn insert_citation_in_place(
        &mut self,
        py: Python<'_>,
        position: &PyStoryRunPosition,
        options: &CitationOptions,
    ) -> PyResult<bool> {
        let item = &position.item;
        // A listed item is bound to the snapshot scope, which every edit
        // that moves a body item retires: once validated, its direct body
        // index is current. A caller-built one may name any slot.
        if item.binding.is_none()
            || item.story.kind != "body"
            || item.kind != "paragraph"
            || item.index_path.len() != 1
        {
            return Ok(false);
        }
        let Some(slot) = item.direct_body_index else {
            return Ok(false);
        };
        self.validate_owned_item(py, item)?;
        self.ensure_word_authority(py)?;
        // The slot's paragraph owner names the item's story position.
        let names_item = self.indexes.direct_body_paragraph(slot).is_some_and(|key| {
            match &*self.owners[key].location() {
                WordOwnerLocation::Paragraph(location) => {
                    location.index_path() == item.index_path.as_slice()
                }
                _ => false,
            }
        });
        let Some(index) = names_item
            .then(|| self.inner.paragraph_index_of_content(slot))
            .flatten()
        else {
            return Ok(false);
        };
        // The staged route's position, read before the edit; a position it
        // refuses must not be taken here.
        #[cfg(debug_assertions)]
        let before = (
            self.inner.clone_for_staging(),
            self.native_location(py, item)
                .map_err(|error| error.to_string()),
        );
        let result =
            self.edit_body_paragraph_in_place(py, index, "Document.insert_citation", |paragraph| {
                paragraph.insert_citation(position.run_index, options)
            });
        #[cfg(debug_assertions)]
        if !matches!(result, Ok(None)) {
            let (document, location) = before;
            let location = location.unwrap_or_else(|error| {
                panic!("an in-place citation took a position the staged route refuses: {error}")
            });
            self.inner.assert_citation_matches_staged(
                document,
                &oxoffice_docx::StoryRunPosition {
                    location,
                    run_index: position.run_index,
                },
                options,
                result
                    .as_ref()
                    .map(|_| ())
                    .map_err(|error| error.to_string()),
            );
        }
        Ok(result?.is_some())
    }

    pub(super) fn insert_citation_after_text_impl(
        &mut self,
        py: Python<'_>,
        text: &str,
        sources: &Bound<'_, PyAny>,
        occurrence: usize,
        locale: Option<u32>,
    ) -> PyResult<()> {
        let options = citation_options(sources, locale)?;
        let mut candidate = self.inner.clone_for_staging();
        candidate
            .insert_citation_after_text(text, occurrence, &options)
            .map_err(|error| docx_to_pyerr(py, error))?;
        self.publish_api_candidate(py, candidate, "Document.insert_citation_after_text")
    }

    pub(super) fn insert_bibliography_impl(
        &mut self,
        py: Python<'_>,
        destination: &Bound<'_, PyAny>,
        style: &str,
        locale: Option<u32>,
        locale_filter: Option<u32>,
        tags: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<()> {
        let options = bibliography_options(style, locale, locale_filter, tags)?;
        let direct_slot = if !self.inner.tracks_changes() {
            if let Ok(item) = destination.cast::<PyStoryItem>() {
                let item = item.borrow();
                if item.binding.is_some() && item.story.kind == "body" && item.index_path.len() == 1
                {
                    if let Some(location) = self.in_place_location(py, &item)?
                        && let Some(block) = self.story_item_block(py, &location)?
                        && block.item_index == 0
                        && matches!(
                            (
                                self.inner.body_children().get(block.slot),
                                location.item_kind()
                            ),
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
                    {
                        Some(block.slot)
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else if let Ok(story) = destination.cast::<PyStory>() {
                let story = story.borrow();
                if story.binding.is_some() && story.kind == "body" && story.owner_index == 0 {
                    self.validate_owned_story(py, &story)?;
                    (story.part_name == self.inner.body_item_context().part_name())
                        .then_some(self.inner.content_count())
                } else {
                    None
                }
            } else if !destination.is_instance_of::<PyBool>()
                && destination.is_instance_of::<pyo3::types::PyInt>()
                && let Ok(index) = destination.extract::<usize>()
            {
                (index <= self.inner.content_count()).then_some(index)
            } else {
                None
            }
        } else {
            None
        };
        if let Some(dest_slot) = direct_slot
            && self
                .publish_blocks_edited_in_place(
                    py,
                    "Document.insert_bibliography",
                    crate::document::paragraph_in_place::BlockRetention::Spliced,
                    |document| document.insert_bibliography_in_body(dest_slot, &options),
                )?
                .is_some()
        {
            return Ok(());
        }
        // A story item names the boundary before it, and a story its end.
        let location = if let Ok(item) = destination.cast::<PyStoryItem>() {
            self.native_location(py, &item.borrow())?
        } else if let Ok(story) = destination.cast::<PyStory>() {
            oxoffice_docx::ContentLocation::end(self.native_story(py, &story.borrow())?)
        } else {
            let destination = body_index_argument(
                destination,
                "destination must be an int, a StoryItem or a Story",
            )?;
            self.body_location(py, destination)?
        };
        let mut candidate = self.inner.clone_for_staging();
        candidate
            .insert_bibliography(&location, &options)
            .map_err(|error| docx_to_pyerr(py, error))?;
        self.publish_api_candidate(py, candidate, "Document.insert_bibliography")
    }

    pub(super) fn update_bibliography_impl(
        &mut self,
        py: Python<'_>,
        default_locale: Option<u32>,
    ) -> PyResult<PyBibliographyUpdateReport> {
        let mut candidate = self.inner.clone_for_staging();
        let report = match default_locale {
            Some(locale) => candidate.update_bibliography_with_default_locale(locale),
            None => candidate.update_bibliography(),
        }
        .map_err(|error| docx_to_pyerr(py, error))?;
        self.publish_api_candidate(py, candidate, "Document.update_bibliography")?;
        Ok(PyBibliographyUpdateReport { inner: report })
    }
}
