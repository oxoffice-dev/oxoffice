use oxoffice_py_support::{ContentPath, PathSeg};
use pyo3::exceptions::{PyIndexError, PyKeyError, PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyAny, PyList, PySlice, PyTuple};
use smallvec::smallvec;

use crate::document::PyDocument;
use crate::run::{PyRun, PyRunCollection};
use crate::{normalize_index, stale_to_pyerr};

/// A note that an equation conversion could not represent something, with the ``path`` where it happened. Read-only.
#[pyclass(
    name = "MathConversionDiagnostic",
    frozen,
    get_all,
    skip_from_py_object
)]
#[derive(Clone)]
pub struct PyMathConversionDiagnostic {
    /// Where in the equation the problem is, as a path such as ``"/oMath"``.
    path: String,
    /// What the conversion could not represent, as text.
    message: String,
}
impl From<oxoffice_docx::MathConversionDiagnostic> for PyMathConversionDiagnostic {
    fn from(value: oxoffice_docx::MathConversionDiagnostic) -> Self {
        Self {
            path: value.path,
            message: value.message,
        }
    }
}
#[pymethods]
impl PyMathConversionDiagnostic {
    fn __str__(&self) -> String {
        format!("{}: {}", self.path, self.message)
    }

    fn __repr__(&self) -> String {
        format!(
            "MathConversionDiagnostic(path={:?}, message={:?})",
            self.path, self.message
        )
    }
}
/// The converted text of one equation (LaTeX or MathML) and the diagnostics of its conversion. Read-only; found in
/// ``EquationConversionResult.equations``.
#[pyclass(name = "MathConversionResult", frozen, skip_from_py_object)]
#[derive(Clone)]
pub struct PyMathConversionResult {
    value: String,
    diagnostics: Vec<PyMathConversionDiagnostic>,
}
#[pymethods]
impl PyMathConversionResult {
    /// The converted text: LaTeX or MathML, depending on the call that produced it.
    #[getter]
    fn value(&self) -> &str {
        &self.value
    }
    /// What this conversion could not represent, as a tuple of ``MathConversionDiagnostic`` (empty when nothing was
    /// lost).
    #[getter]
    fn diagnostics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let values = self
            .diagnostics
            .iter()
            .cloned()
            .map(|v| Py::new(py, v))
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, values)
    }
}
/// The result of ``Equation.to_latex()`` or ``Equation.to_mathml()``: one ``MathConversionResult`` per equation, plus
/// the diagnostics of the whole equation. Read-only.
#[pyclass(name = "EquationConversionResult", frozen, skip_from_py_object)]
pub struct PyEquationConversionResult {
    is_display: bool,
    equations: Vec<PyMathConversionResult>,
    diagnostics: Vec<PyMathConversionDiagnostic>,
}
#[pymethods]
impl PyEquationConversionResult {
    /// ``True`` when the converted equation is a display equation, ``False`` when it is inline.
    #[getter]
    fn is_display(&self) -> bool {
        self.is_display
    }
    /// The converted equations as a tuple of ``MathConversionResult``: one for an inline equation, one per equation
    /// of the group for a display equation.
    #[getter]
    fn equations<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let values = self
            .equations
            .iter()
            .cloned()
            .map(|v| Py::new(py, v))
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, values)
    }
    /// Diagnostics that concern the whole equation (for example display-group content or justification the
    /// per-equation conversion does not represent), as a tuple of ``MathConversionDiagnostic``. The diagnostics of
    /// each converted equation are on that result.
    #[getter]
    fn diagnostics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let values = self
            .diagnostics
            .iter()
            .cloned()
            .map(|v| Py::new(py, v))
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, values)
    }
}
/// A read-only snapshot of one Office Math equation of a paragraph, returned by ``Paragraph.equations`` (or by
/// ``EquationInsertResult.equation``). ``to_latex()`` and ``to_mathml()`` convert it.
#[pyclass(name = "Equation", frozen, skip_from_py_object)]
#[derive(Clone)]
pub struct PyEquation {
    inner: oxoffice_docx::OfficeMath,
}
impl PyEquation {
    fn conversion(&self, mathml: bool) -> PyEquationConversionResult {
        let mut diagnostics = Vec::new();
        let children: Vec<&oxoffice_docx::CT_OMath> = match &self.inner {
            oxoffice_docx::OfficeMath::Inline(equation) => vec![equation],
            oxoffice_docx::OfficeMath::Display(display) => {
                let mut remainder = display.clone();
                remainder.equations.clear();
                if remainder.has_unsupported_content() {
                    diagnostics.push(PyMathConversionDiagnostic { path: "/oMathPara".into(), message: "display wrapper preserved content is not represented by per-equation conversion".into() });
                }
                if display.properties.justification.is_some() {
                    diagnostics.push(PyMathConversionDiagnostic { path: "/oMathPara/oMathParaPr/jc".into(), message: "display group justification is not represented by per-equation conversion".into() });
                }
                display.equations.iter().collect()
            }
        };
        let equations = children.into_iter().map(|child| {
            let argument = oxoffice_docx::MathArgument::new(child.expressions.clone());
            let converted = if mathml { oxoffice_docx::equation_to_mathml(&argument) } else { oxoffice_docx::equation_to_latex(&argument) };
            let mut diagnostics: Vec<_> = converted.diagnostics.into_iter().map(PyMathConversionDiagnostic::from).collect();
            let mut remainder = child.clone();
            remainder.expressions.clear();
            if remainder.has_unsupported_content() {
                diagnostics.push(PyMathConversionDiagnostic { path: "/oMath".into(), message: "equation container preserved content is not represented by expression conversion".into() });
            }
            PyMathConversionResult { value: converted.value, diagnostics }
        }).collect();
        PyEquationConversionResult {
            is_display: matches!(self.inner, oxoffice_docx::OfficeMath::Display(_)),
            equations,
            diagnostics,
        }
    }
}
#[pymethods]
impl PyEquation {
    /// ``True`` for a display equation (an ``oMathPara`` that may group several equations), ``False`` for an inline
    /// one.
    #[getter]
    fn is_display(&self) -> bool {
        matches!(self.inner, oxoffice_docx::OfficeMath::Display(_))
    }
    /// Convert the equation to LaTeX and return an ``EquationConversionResult``. A display equation gives one result
    /// per equation of the group; what the conversion cannot represent is listed in ``diagnostics``.
    fn to_latex(&self) -> PyEquationConversionResult {
        self.conversion(false)
    }
    /// Convert the equation to MathML and return an ``EquationConversionResult``. A display equation gives one result
    /// per equation of the group; what the conversion cannot represent is listed in ``diagnostics``.
    fn to_mathml(&self) -> PyEquationConversionResult {
        self.conversion(true)
    }
}
/// The result of ``Paragraph.add_equation``: the inserted ``Equation`` and the diagnostics of converting the source.
/// Read-only.
#[pyclass(name = "EquationInsertResult", frozen, skip_from_py_object)]
pub struct PyEquationInsertResult {
    equation: PyEquation,
    diagnostics: Vec<PyMathConversionDiagnostic>,
}
#[pymethods]
impl PyEquationInsertResult {
    /// The ``Equation`` that was inserted.
    #[getter]
    fn equation(&self) -> PyEquation {
        self.equation.clone()
    }
    /// What the conversion of the source could not represent, as a tuple of ``MathConversionDiagnostic`` (empty when
    /// nothing was lost).
    #[getter]
    fn diagnostics<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let values = self
            .diagnostics
            .iter()
            .cloned()
            .map(|v| Py::new(py, v))
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, values)
    }
}

#[derive(Clone)]
pub(crate) enum ParagraphLocation {
    Related(oxoffice_docx::ContentLocation),
    Body(usize),
    Cell {
        table: usize,
        row: usize,
        cell: usize,
        paragraph: usize,
    },
}

/// `location` with the current fingerprint of its story, the owner of the
/// same kind and ordinal in the same part. Only that part's stories are
/// listed: a header, a note or a comment is read alone, without the main part.
/// `what` names the owner in the error when that story is gone.
pub(crate) fn refreshed(
    document: &oxoffice_docx::Document,
    location: &oxoffice_docx::ContentLocation,
    what: &str,
) -> oxoffice_docx::Result<oxoffice_docx::ContentLocation> {
    let owner = location.story();
    let story = document
        .stories_in_part(owner.part_name())?
        .into_iter()
        .find(|story| story.kind() == owner.kind() && story.owner_index() == owner.owner_index())
        .ok_or_else(|| oxoffice_docx::Error::Other(format!("rich {what} owner disappeared")))?;
    Ok(oxoffice_docx::ContentLocation::new(
        story,
        location.item_kind(),
        location.index_path().to_vec(),
    ))
}

/// The XML of the body paragraph at `location` when a block content control
/// or a body table cell holds it, read from its direct body block alone.
pub(crate) fn nested_paragraph_xml(
    document: &oxoffice_docx::Document,
    location: &ParagraphLocation,
) -> Option<Vec<u8>> {
    match *location {
        ParagraphLocation::Body(index) => document.control_paragraph_xml(index),
        ParagraphLocation::Cell {
            table,
            row,
            cell,
            paragraph,
        } => document.cell_paragraph_xml(table, row, cell, paragraph),
        ParagraphLocation::Related(_) => Ok(None),
    }
    .ok()
    .flatten()
}

impl ParagraphLocation {
    fn refreshed(
        document: &oxoffice_docx::Document,
        location: &oxoffice_docx::ContentLocation,
    ) -> oxoffice_docx::Result<oxoffice_docx::ContentLocation> {
        refreshed(document, location, "paragraph")
    }

    pub(crate) fn native(
        &self,
        document: &oxoffice_docx::Document,
    ) -> oxoffice_docx::Result<oxoffice_docx::ContentLocation> {
        match self {
            Self::Body(index) => document.paragraph_story_location(*index)?.ok_or_else(|| {
                oxoffice_docx::Error::Other("paragraph has no checked physical owner".to_owned())
            }),
            Self::Cell {
                table,
                row,
                cell,
                paragraph,
            } => document.cell_paragraph_story_location(*table, *row, *cell, *paragraph),
            Self::Related(location) => Self::refreshed(document, location),
        }
    }

    pub(crate) fn read<T>(
        &self,
        document: &oxoffice_docx::Document,
        read: impl FnOnce(oxoffice_docx::ParagraphRef<'_>) -> T,
    ) -> oxoffice_docx::Result<T> {
        match self {
            Self::Body(index) => document.paragraph(*index).map(read).ok_or_else(|| {
                oxoffice_docx::Error::Other("paragraph index out of range".to_owned())
            }),
            Self::Cell {
                table,
                row,
                cell,
                paragraph,
            } => {
                let table = document.table(*table).ok_or_else(|| {
                    oxoffice_docx::Error::Other("table index out of range".to_owned())
                })?;
                let cell = table.cell(*row, *cell).ok_or_else(|| {
                    oxoffice_docx::Error::Other("cell index out of range".to_owned())
                })?;
                let paragraph = cell.paragraph(*paragraph).ok_or_else(|| {
                    oxoffice_docx::Error::Other("cell paragraph index out of range".to_owned())
                })?;
                Ok(read(paragraph))
            }
            Self::Related(location) => {
                document.read_story_paragraph(&Self::refreshed(document, location)?, read)
            }
        }
    }

    pub(crate) fn edit<T>(
        &self,
        document: &mut oxoffice_docx::Document,
        edit: impl FnOnce(&mut oxoffice_docx::Paragraph<'_>) -> oxoffice_docx::Result<T>,
    ) -> oxoffice_docx::Result<T> {
        match self {
            // Under tracked changes, the edit is written as revisions.
            Self::Body(index) => document.edit_paragraph_mut(*index, edit),
            Self::Cell {
                table,
                row,
                cell,
                paragraph,
            } => document.edit_cell_paragraph(*table, *row, *cell, *paragraph, edit),
            Self::Related(location) => {
                document.edit_story_paragraph(&Self::refreshed(document, location)?, edit)
            }
        }
    }
}

pub(crate) fn paragraph_location(path: &ContentPath) -> PyResult<ParagraphLocation> {
    let paragraph = path
        .segs
        .iter()
        .rev()
        .find_map(|segment| match segment {
            PathSeg::Para(index) => Some(*index),
            _ => None,
        })
        .ok_or_else(|| PyRuntimeError::new_err("paragraph path has no paragraph index"))?;
    let table = path.segs.iter().find_map(|segment| match segment {
        PathSeg::Body(index) => Some(*index),
        _ => None,
    });
    let row = path.segs.iter().find_map(|segment| match segment {
        PathSeg::Row(index) => Some(*index),
        _ => None,
    });
    let cell = path.segs.iter().find_map(|segment| match segment {
        PathSeg::Cell(index) => Some(*index),
        _ => None,
    });
    match (table, row, cell) {
        (Some(table), Some(row), Some(cell)) => Ok(ParagraphLocation::Cell {
            table,
            row,
            cell,
            paragraph,
        }),
        (_, None, None) => Ok(ParagraphLocation::Body(paragraph)),
        _ => Err(PyRuntimeError::new_err("paragraph path is incomplete")),
    }
}

/// Find the style a value names among `styles` of `style_type`, or among
/// every style when it is `None`: a style ID or, as python-docx accepts, a
/// style name.
///
/// The ID is tried first, so a value read from `Paragraph.style` always
/// finds the same style. A name then matches exactly before it matches
/// regardless of case, which is how "Heading 1" finds Word's "heading 1".
fn find_style<'s, 'a>(
    styles: &'s [oxoffice_docx::Style<'a>],
    value: &str,
    style_type: Option<oxoffice_docx::StyleType>,
) -> Option<&'s oxoffice_docx::Style<'a>> {
    let lowered = value.to_lowercase();
    let candidates = || {
        styles
            .iter()
            .filter(move |style| style_type.is_none_or(|wanted| style.style_type() == wanted))
    };
    candidates()
        .find(|style| style.style_id() == value)
        .or_else(|| candidates().find(|style| style.name() == Some(value)))
        .or_else(|| {
            candidates().find(|style| {
                style
                    .name()
                    .is_some_and(|name| name.to_lowercase() == lowered)
            })
        })
}

fn no_style_error(value: &str) -> PyErr {
    PyKeyError::new_err(format!(
        "no style with ID or name '{value}'; use document.add_style/set_style; lists use document.add_numbering_definition and add_numbering_instance",
    ))
}

/// Resolve a style of `style_type`, given by ID or name, to the ID the
/// package defines.
///
/// Each step of [`find_style`] looks at styles of that type only, so a
/// character style cannot hide a paragraph style of that name. As in
/// python-docx, a value naming no style raises `KeyError` and one naming only
/// a style of another type raises `ValueError`.
pub(crate) fn style_id_of_type(
    document: &oxoffice_docx::Document,
    value: &str,
    style_type: oxoffice_docx::StyleType,
) -> PyResult<String> {
    let styles = document.styles();
    if let Some(style) = find_style(&styles, value, Some(style_type)) {
        return Ok(style.style_id().to_owned());
    }
    match find_style(&styles, value, None) {
        Some(style) => Err(PyValueError::new_err(format!(
            "style '{value}' is a {} style, not a {} style",
            style.style_type().to_str(),
            style_type.to_str()
        ))),
        None => Err(no_style_error(value)),
    }
}

/// The display name of the style whose ID is `style_id`, `None` when the
/// package defines no such style or it has no name.
pub(crate) fn style_name_of(
    document: &oxoffice_docx::Document,
    style_id: Option<&str>,
) -> Option<String> {
    let style_id = style_id?;
    document
        .styles()
        .iter()
        .find(|style| style.style_id() == style_id)
        .and_then(|style| style.name().map(ui_style_name))
}

/// The name Word shows for a style stored under `name`: the built-in styles
/// are stored lower case (`heading 1`) and shown as `Heading 1`, as
/// python-docx translates them. Other names are kept as stored.
fn ui_style_name(name: &str) -> String {
    match name {
        "caption" | "footer" | "header" => {
            let mut shown = name.to_owned();
            shown[..1].make_ascii_uppercase();
            shown
        }
        _ => match name.strip_prefix("heading ") {
            Some(level) if matches!(level.as_bytes(), [b'1'..=b'9']) => format!("Heading {level}"),
            _ => name.to_owned(),
        },
    }
}

/// The type and ID of the style of any type a value names, as [`find_style`]
/// finds it, or `KeyError`.
pub(crate) fn defined_style(
    document: &oxoffice_docx::Document,
    value: &str,
) -> PyResult<(oxoffice_docx::StyleType, String)> {
    let styles = document.styles();
    find_style(&styles, value, None)
        .map(|style| (style.style_type(), style.style_id().to_owned()))
        .ok_or_else(|| no_style_error(value))
}

/// One paragraph of the body, a table cell, a header or footer or a note. A live handle: it raises
/// ``StaleElementError`` once an edit has retired it. Use ``text``, ``runs``, ``paragraph_format`` and ``style`` to
/// read and format it.
#[pyclass(name = "Paragraph")]
pub struct PyParagraph {
    pub(crate) document: Py<PyDocument>,
    path: ContentPath,
    related: Option<oxoffice_docx::ContentLocation>,
    owner: Option<oxoffice_py_support::RevisionState>,
    furniture_scope: Option<oxoffice_py_support::RevisionState>,
}

impl PyParagraph {
    pub(crate) fn new(document: Py<PyDocument>, path: ContentPath) -> Self {
        Self {
            document,
            path,
            related: None,
            owner: None,
            furniture_scope: None,
        }
    }

    pub(crate) fn for_story(
        document: Py<PyDocument>,
        path: ContentPath,
        location: oxoffice_docx::ContentLocation,
    ) -> Self {
        Self {
            document,
            path,
            related: Some(location),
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
        let location = self.related.as_ref().map_or_else(
            || paragraph_location(&self.path),
            |location| Ok(ParagraphLocation::Related(location.clone())),
        )?;
        {
            let document = self.document.borrow(py);
            match document.paragraph_route(&location, None) {
                Ok(location) => {
                    let (path, owner) = document.capture_owner(
                        &crate::document::WordOwnerLocation::Paragraph(location),
                        self.path.segs.clone(),
                        crate::document::WordView::Owner,
                        self.furniture_scope.as_ref(),
                    )?;
                    self.path = path;
                    self.owner = Some(owner);
                }
                Err(_) => {
                    // Ordinary facade reads retain unsupported legacy routes.
                    // Their snapshot authority retires on every XML publication.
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
        let location = self.related.as_ref().map_or_else(
            || paragraph_location(&self.path),
            |location| Ok(ParagraphLocation::Related(location.clone())),
        )?;
        let location = document
            .paragraph_route(&location, Some((prepared, candidate)))
            .map_err(|error| crate::docx_to_pyerr(py, error))?;
        let (path, owner) = document.capture_prepared_owner(
            prepared,
            &crate::document::WordOwnerLocation::Paragraph(location),
            self.path.segs.clone(),
            crate::document::WordView::Owner,
            self.furniture_scope.as_ref(),
        )?;
        self.path = path;
        self.owner = Some(owner);
        Ok(self)
    }

    /// Bind the paragraph a prepared plain body splice inserts, before the
    /// native edit places it.
    pub(crate) fn bind_prepared_splice(
        mut self,
        document: &PyDocument,
        prepared: &crate::document::PreparedBodySplice,
    ) -> PyResult<Self> {
        self.furniture_scope = None;
        let (path, owner) =
            document.capture_prepared_splice_owner(prepared, self.path.segs.clone())?;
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

    pub(crate) fn validate(&self, py: Python<'_>) -> PyResult<ParagraphLocation> {
        let document = self.document.borrow(py);
        let location = match &self.related {
            Some(location) => ParagraphLocation::Related(location.clone()),
            None => paragraph_location(&self.current_path(&document))?,
        };
        let recovery_hint = match &location {
            ParagraphLocation::Related(_) => {
                "Re-fetch it from the current rich story owner.".to_owned()
            }
            ParagraphLocation::Body(_) => "Re-fetch it with doc.paragraphs[i].".to_owned(),
            ParagraphLocation::Cell {
                table,
                row,
                cell,
                paragraph,
            } => format!(
                "Re-fetch it with doc.tables[{table}].rows[{row}].cells[{cell}].paragraphs[{paragraph}]."
            ),
        };
        self.path
            .validate_scopes(&document.revisions, "paragraph", &recovery_hint)
            .map_err(|error| stale_to_pyerr(py, error))?;
        if let (Some(owner), ParagraphLocation::Related(_)) = (&self.owner, &location) {
            return document
                .current_paragraph_owner(owner)
                .map(ParagraphLocation::Related);
        }
        Ok(location)
    }

    pub(crate) fn belongs_to(&self, py: Python<'_>, document: &Py<PyDocument>) -> bool {
        self.document.bind(py).is(document.bind(py))
    }

    fn append_internal_run(
        &self,
        py: Python<'_>,
        text: &str,
        bookmark: &str,
        tooltip: Option<&str>,
    ) -> PyResult<Py<PyRun>> {
        let location = self.validate(py)?;
        if let ParagraphLocation::Body(index) = location {
            let appended = {
                let mut document = self.document.borrow_mut(py);
                document.ensure_word_authority(py)?;
                if let Ok(route) = document.paragraph_route(&location, None)
                    && let Some((run_index, run_path)) = document.publish_blocks_edited_in_place(
                        py,
                        "Paragraph.add_internal_hyperlink",
                        crate::document::BlockRetention::EditedParagraphKeepsItsOwner,
                        |doc| {
                            doc.append_internal_hyperlink_in_block(
                                index, &route, text, bookmark, tooltip,
                            )
                        },
                    )?
                {
                    let mut segments = self.current_path(&document).segs;
                    segments.push(PathSeg::Run(run_index));
                    let path = document.capture_snapshot(segments)?;
                    Some((path, run_path))
                } else {
                    None
                }
            };
            if let Some((path, run_path)) = appended {
                return Py::new(
                    py,
                    PyRun::new(self.document.clone_ref(py), path, run_path, None)
                        .bind_current(py, self.furniture_scope.clone())?,
                );
            }
        }
        let mut document = self.document.borrow_mut(py);
        let native = location
            .native(&document.inner)
            .map_err(|error| crate::docx_to_pyerr(py, error))?;
        let mut candidate = document.inner.clone_for_staging();
        let position = candidate
            .add_internal_hyperlink_at(&native, text, bookmark, tooltip)
            .map_err(|error| crate::docx_to_pyerr(py, error))?;
        let run_path = candidate
            .read_story_paragraph(&position.location, |p| p.run_path(position.run_index))
            .map_err(|error| crate::docx_to_pyerr(py, error))?
            .ok_or_else(|| PyIndexError::new_err("inserted link run was not found"))?;
        let publication = crate::document::WordPublication::ParagraphAppend(
            document
                .paragraph_route(&location, None)
                .map_err(|error| crate::docx_to_pyerr(py, error))?,
        );
        let prepared = document.prepare_word_revision(
            py,
            &candidate,
            "Paragraph.add_internal_hyperlink",
            publication,
        )?;
        let mut segments = self.current_path(&document).segs;
        segments.push(PathSeg::Run(position.run_index));
        let path = document
            .revisions
            .capture_prepared(&prepared.revision, segments)
            .map_err(oxoffice_py_support::revision_to_pyerr)?;
        let result = Py::new(
            py,
            PyRun::new(
                self.document.clone_ref(py),
                path,
                run_path,
                Some(position.location),
            )
            .bind_prepared(
                py,
                &document,
                &prepared,
                &candidate,
                self.furniture_scope.clone(),
            )?,
        )?;
        document.commit_word_revision(prepared)?;
        document.install_inner(candidate);
        Ok(result)
    }

    /// Append one run, or one external hyperlink run when `url` is given, and
    /// return its handle.
    fn append_run(
        &self,
        py: Python<'_>,
        text: &str,
        url: Option<&str>,
        tooltip: Option<&str>,
    ) -> PyResult<Py<PyRun>> {
        let location = self.validate(py)?;
        crate::refuse_non_xml_characters(py, "run text", text)?;
        if let Some(url) = url {
            crate::refuse_non_xml_characters(py, "hyperlink address", url)?;
        }
        if let ParagraphLocation::Body(index) = location {
            let appended = {
                let mut document = self.document.borrow_mut(py);
                match url {
                    None => document
                        .edit_body_paragraph_in_place(
                            py,
                            index,
                            "Paragraph.add_run",
                            |paragraph| {
                                let run_index = paragraph.run_count();
                                paragraph.add_run(text);
                                let run_path = paragraph
                                    .run_path(run_index)
                                    .expect("the appended run has an accepted source path");
                                Ok((run_index, run_path))
                            },
                        )?
                        .map(|appended| {
                            let mut segments = self.current_path(&document).segs;
                            segments.push(PathSeg::Run(appended.0));
                            // Under tracked changes the run went into an
                            // insertion, which its path now passes through.
                            let run_path = match document.inner.tracks_changes() {
                                true => {
                                    tracked_run_path(py, &document.inner, &location, appended.0)?
                                }
                                false => appended.1,
                            };
                            document
                                .capture_snapshot(segments)
                                .map(|path| (path, run_path))
                        })
                        .transpose()?,
                    Some(url) => document
                        .publish_blocks_edited_in_place(
                            py,
                            "Paragraph.add_hyperlink",
                            crate::document::BlockRetention::EditedParagraphKeepsItsOwner,
                            |doc| doc.append_external_hyperlink_in_block(index, text, url, tooltip),
                        )?
                        .map(|(run_index, run_path)| {
                            let mut segments = self.current_path(&document).segs;
                            segments.push(PathSeg::Run(run_index));
                            document
                                .capture_snapshot(segments)
                                .map(|path| (path, run_path))
                        })
                        .transpose()?,
                }
            };
            if let Some((path, run_path)) = appended {
                return Py::new(
                    py,
                    PyRun::new(self.document.clone_ref(py), path, run_path, None)
                        .bind_current(py, self.furniture_scope.clone())?,
                );
            }
        }
        let result = {
            let mut document = self.document.borrow_mut(py);
            let mut candidate = document.inner.clone_for_staging();
            // Under a session, a link is a HYPERLINK field, whose runs a
            // tracked insertion holds: it needs no relationship.
            let tracked = candidate.tracks_changes();
            let field = url.filter(|_| tracked).map(|url| {
                let quoted = |value: &str| value.replace('\\', "\\\\").replace('"', "\\\"");
                match tooltip {
                    Some(tooltip) => {
                        format!("HYPERLINK \"{}\" \\o \"{}\"", quoted(url), quoted(tooltip))
                    }
                    None => format!("HYPERLINK \"{}\"", quoted(url)),
                }
            });
            let relationship_id = match url.filter(|_| !tracked) {
                Some(url) => {
                    // Check the paragraph first, so a failure leaves no
                    // orphaned relationship behind.
                    location
                        .read(&candidate, |_| ())
                        .map_err(|error| crate::docx_to_pyerr(py, error))?;
                    Some(match &location {
                        ParagraphLocation::Related(location) => {
                            let location = ParagraphLocation::refreshed(&candidate, location)
                                .map_err(|error| crate::docx_to_pyerr(py, error))?;
                            candidate
                                .add_hyperlink_relationship_to_story(location.story(), url)
                                .map_err(|error| crate::docx_to_pyerr(py, error))?
                        }
                        _ => candidate.add_hyperlink_relationship(url),
                    })
                }
                None => None,
            };
            let append = |paragraph: &mut oxoffice_docx::Paragraph<'_>| {
                let run_index = paragraph.run_count();
                match (&relationship_id, &field) {
                    (Some(relationship_id), _) => {
                        paragraph.add_hyperlink_with_tooltip(text, relationship_id, tooltip)?;
                    }
                    (None, Some(field)) => {
                        // The link's text takes the style an untracked link has.
                        paragraph.add_run("").add_styled_complex_field(
                            field,
                            text,
                            Some("Hyperlink"),
                        )?;
                    }
                    (None, None) => {
                        paragraph.add_run(text);
                    }
                }
                let run_path = paragraph
                    .run_path(run_index)
                    .expect("the appended run has an accepted source path");
                Ok((run_index, run_path))
            };
            let (run_index, mut run_path) = location
                .edit(&mut candidate, append)
                .map_err(|error| crate::docx_to_pyerr(py, error))?;
            if candidate.tracks_changes() {
                run_path = tracked_run_path(py, &candidate, &location, run_index)?;
            }
            let route = document
                .paragraph_route(&location, None)
                .map_err(|error| crate::docx_to_pyerr(py, error))?;
            // A hyperlink also adds a relationship to the part, which its
            // own publication accounts for.
            let (operation, publication) = if url.is_some() {
                (
                    "Paragraph.add_hyperlink",
                    crate::document::WordPublication::ParagraphAppend(route),
                )
            } else {
                (
                    "Paragraph.add_run",
                    crate::document::WordPublication::ParagraphEdit(route),
                )
            };
            let prepared =
                document.prepare_word_revision(py, &candidate, operation, publication)?;
            let mut segments = self.current_path(&document).segs;
            segments.push(PathSeg::Run(run_index));
            let path = document
                .revisions
                .capture_prepared(&prepared.revision, segments)
                .map_err(oxoffice_py_support::revision_to_pyerr)?;
            let result = Py::new(
                py,
                PyRun::new(
                    self.document.clone_ref(py),
                    path,
                    run_path,
                    self.related.clone(),
                )
                .bind_prepared(
                    py,
                    &document,
                    &prepared,
                    &candidate,
                    self.furniture_scope.clone(),
                )?,
            )?;
            document.commit_word_revision(prepared)?;
            document.install_inner(candidate);
            result
        };
        Ok(result)
    }
}

/// A stretch of a paragraph's literal run text, as ``Paragraph.find_text`` finds it, for ``Document.isolate_span``.
#[pyclass(name = "TextSpan", frozen, skip_from_py_object)]
pub struct PyTextSpan {
    pub(crate) paragraph: Py<PyParagraph>,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

#[pymethods]
impl PyTextSpan {
    /// The ``Paragraph`` that holds the match.
    #[getter]
    fn paragraph(&self, py: Python<'_>) -> Py<PyParagraph> {
        self.paragraph.clone_ref(py)
    }

    /// The start of the match, included, counted in Unicode characters of the paragraph's literal run text.
    #[getter]
    fn start(&self) -> usize {
        self.start
    }

    /// The end of the match, excluded, counted in Unicode characters of the paragraph's literal run text.
    #[getter]
    fn end(&self) -> usize {
        self.end
    }

    fn __repr__(&self) -> String {
        format!("TextSpan(start={}, end={})", self.start, self.end)
    }
}

#[pymethods]
impl PyParagraph {
    /// This paragraph itself, for python-docx code that reads ``.element``. It is not an XML element: read and write
    /// the XML with ``xml`` and ``replace_xml``.
    #[getter]
    fn element<'py>(slf: &Bound<'py, Self>) -> Bound<'py, Self> {
        slf.clone()
    }

    /// The ``occurrence``-th match of ``text``, counted from zero, in the paragraph's literal run text, or ``None``.
    /// Tabs, breaks, field results, drawings, symbols, smart tags and custom XML are not searched, and a match never
    /// crosses a tab, a break, a field, a drawing, a symbol, a non-breaking hyphen, or a picture, shape or object
    /// kept as raw XML. A footnote, endnote or comment reference mark is not a barrier.
    #[pyo3(signature = (text, occurrence = 0))]
    fn find_text(
        slf: &Bound<'_, Self>,
        text: &str,
        occurrence: usize,
    ) -> PyResult<Option<PyTextSpan>> {
        let py = slf.py();
        let this = slf.borrow();
        let location = this.validate(py)?;
        let span = {
            let document = this.document.borrow(py);
            location
                .read(&document.inner, |paragraph| {
                    paragraph.find_text(text, occurrence)
                })
                .map_err(|error| crate::docx_to_pyerr(py, error))?
        };
        Ok(span.map(|span| PyTextSpan {
            paragraph: slf.clone().unbind(),
            start: span.start,
            end: span.end,
        }))
    }

    /// The ``w:p`` element of the paragraph as an XML string, with the namespace declarations it needs.
    #[getter]
    pub(crate) fn xml(&self, py: Python<'_>) -> PyResult<String> {
        let handle = self.validate(py)?;
        let document = self.document.borrow(py);
        let owner = self
            .owner
            .as_ref()
            .ok_or_else(|| PyValueError::new_err("paragraph XML owner route is unsupported"))?;
        let current = || -> PyResult<Vec<u8>> {
            let location =
                document.refreshed_owner(&document.current_paragraph_owner(owner)?, "paragraph")?;
            document
                .inner
                .paragraph_element_xml(&location)
                .map_err(|error| crate::docx_to_pyerr(py, error))
        };
        // A direct body paragraph serializes alone, without the `w14`
        // declaration that only the rest of the body can bring; one of a
        // block content control or of a body table cell with its control cut
        // down to it or its table. Any other owner reads the whole story
        // source.
        let direct = document.direct_body_paragraph_slot(owner).and_then(|slot| {
            document
                .inner
                .direct_body_paragraph_xml(slot)
                .ok()
                .flatten()
        });
        let bytes = match direct.or_else(|| nested_paragraph_xml(&document.inner, &handle)) {
            Some(bytes) => {
                #[cfg(debug_assertions)]
                crate::document::assert_direct_read(&bytes, current, "paragraph");
                bytes
            }
            None => current()?,
        };
        String::from_utf8(bytes).map_err(|error| PyValueError::new_err(error.to_string()))
    }

    #[getter]
    fn _p(&self, py: Python<'_>) -> PyResult<()> {
        self.validate(py)?;
        Err(pyo3::exceptions::PyNotImplementedError::new_err(
            "read paragraph.xml and write paragraph.replace_xml(xml) instead of lxml",
        ))
    }

    #[getter]
    fn _element(&self, py: Python<'_>) -> PyResult<()> {
        self.validate(py)?;
        Err(pyo3::exceptions::PyNotImplementedError::new_err(
            "use document.remove_content(document.find_content_index(paragraph)); read paragraph.xml and write paragraph.replace_xml(xml) instead of lxml",
        ))
    }

    /// Insert a paragraph before this one, wherever it is: the body, a block content control at any depth, a table
    /// cell, a header, footer, note, comment or text box. A direct body paragraph keeps the other handles; elsewhere
    /// they are re-fetched, as after ``Document.insert_content``.
    #[pyo3(signature = (text = "", style = None))]
    fn insert_paragraph_before(
        &self,
        py: Python<'_>,
        text: &str,
        style: Option<&str>,
    ) -> PyResult<Py<PyParagraph>> {
        let location = self.validate(py)?;
        // A direct body paragraph takes the body splice, which keeps the
        // handles; any other inserts at its location.
        let content = match location {
            ParagraphLocation::Body(index) => self
                .document
                .borrow(py)
                .inner
                .content_index_of_paragraph(index),
            _ => None,
        };
        if let Some(content) = content {
            return PyDocument::insert_paragraph(
                self.document.clone_ref(py),
                py,
                content,
                text,
                style,
            );
        }
        let segments = self.current_path(&self.document.borrow(py)).segs;
        PyDocument::insert_paragraph_at(
            self.document.clone_ref(py),
            py,
            &location,
            segments,
            text,
            style,
        )
    }

    /// Replace this paragraph's XML with ``xml``, a ``w:p`` element. The ``Paragraph`` stays valid; its runs and the
    /// story items are retired. Raises ``XmlError`` (also a ``ValueError``) for XML that is not well formed.
    ///
    /// Start from ``xml`` and change it: ``xml`` declares the namespace prefixes on its root, and every prefix the
    /// replacement uses must be declared in it (a bare ``<w:p>`` raises ``XmlError``). A DOCTYPE, a second element or
    /// an element of another kind raises ``XmlError`` too. The document is left unchanged and ``DocxError`` is raised
    /// for a ``w:`` element oxoffice does not model, a foreign element whose namespace the root's ``mc:Ignorable``
    /// does not list, a relationship id the part holding the paragraph lacks (a header's ids are those of its own
    /// part), or a section break added or changed (``SectionHandle.replace_xml`` edits those).
    pub(crate) fn replace_xml(&self, py: Python<'_>, xml: &str) -> PyResult<()> {
        {
            let mut document = self.document.borrow_mut(py);
            self.path
                .validate_scopes(
                    &document.revisions,
                    "paragraph",
                    "Re-fetch the current paragraph.",
                )
                .map_err(|error| stale_to_pyerr(py, error))?;
            let owner = self
                .owner
                .as_ref()
                .ok_or_else(|| PyValueError::new_err("paragraph XML owner route is unsupported"))?;
            if !document.inner.tracks_changes()
                && let Some((selected, slot)) = document.plain_paragraph_owner(owner)
                && document.inner.plain_direct_paragraph(slot)
                && let Ok(parsed) = oxoffice_docx_oxml::CT_P::from_xml_fragment(xml.as_bytes())
            {
                let text = parsed.accepted_text();
                let prepared = document.prepare_plain_paragraph_xml(selected, &parsed)?;
                match document
                    .inner
                    .try_replace_plain_body_paragraph(slot, xml)
                    .map_err(|error| crate::docx_to_pyerr(py, error))?
                {
                    Some(false) => return Ok(()),
                    Some(true) => {
                        document.commit_plain_paragraph_xml(selected, prepared, text)?;
                        return Ok(());
                    }
                    None => {}
                }
            }
        }
        self.validate(py)?;
        let mut document = self.document.borrow_mut(py);
        let owner = self
            .owner
            .as_ref()
            .ok_or_else(|| PyValueError::new_err("paragraph XML owner route is unsupported"))?;
        if let Some(location) = document.in_place_paragraph_location(py, owner)?
            && document.replace_paragraph_xml_in_place(py, &location, xml)?
        {
            return Ok(());
        }
        let location =
            document.refreshed_owner(&document.current_paragraph_owner(owner)?, "paragraph")?;
        let mut candidate = document.inner.clone_for_staging();
        candidate
            .replace_paragraph_xml(&location, xml)
            .map_err(|error| crate::docx_to_pyerr(py, error))?;
        document.publish_owner_candidate(
            py,
            candidate,
            "Paragraph.replace_xml",
            crate::document::WordPublication::ElementXml(
                crate::document::WordOwnerLocation::Paragraph(location),
            ),
        )
    }

    /// Call it: ``equations()`` returns a tuple of the paragraph's ``Equation`` objects, in order.
    fn equations<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let location = self.validate(py)?;
        let document = self.document.borrow(py);
        let equations = location
            .read(&document.inner, |p| {
                p.equations()
                    .cloned()
                    .map(|inner| PyEquation { inner })
                    .collect::<Vec<_>>()
            })
            .map_err(|e| crate::docx_to_pyerr(py, e))?;
        let values = equations
            .into_iter()
            .map(|v| Py::new(py, v))
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, values)
    }
    /// Add the equation ``source`` to the paragraph. ``format`` is ``"latex"`` or ``"mathml"``, else ``ValueError``;
    /// ``display=True`` makes a display equation on its own line, the default an inline one. Returns an
    /// ``EquationInsertResult``: the ``equation`` and the ``diagnostics`` for what did not convert.
    ///
    /// ``DocxError`` when ``source`` does not parse. The LaTeX
    /// subset that is kept covers fractions, radicals, scripts on their own base, ``\pi``, ``\infty``, ``\to``, an
    /// upright ``\lim`` and ``\,`` thin spaces; anything else is dropped and reported in ``diagnostics``. The
    /// equation reads back normalized: ``E = mc^2`` becomes ``E=m{c}^{2}``.
    #[pyo3(signature = (source, *, format, display=false))]
    fn add_equation(
        &self,
        py: Python<'_>,
        source: &str,
        format: &str,
        display: bool,
    ) -> PyResult<Py<PyEquationInsertResult>> {
        let converted = match format {
            "latex" => oxoffice_docx::equation_from_latex(source),
            "mathml" => oxoffice_docx::equation_from_mathml(source),
            _ => {
                return Err(PyValueError::new_err(
                    "equation format must be latex or mathml",
                ));
            }
        }
        .map_err(|e| crate::docx_to_pyerr(py, e))?;
        let equation = if display {
            oxoffice_docx::OfficeMath::display(vec![oxoffice_docx::CT_OMath::new(
                converted.value.expressions,
            )])
        } else {
            oxoffice_docx::OfficeMath::inline(converted.value.expressions)
        };
        let result = Py::new(
            py,
            PyEquationInsertResult {
                equation: PyEquation {
                    inner: equation.clone(),
                },
                diagnostics: converted
                    .diagnostics
                    .into_iter()
                    .map(PyMathConversionDiagnostic::from)
                    .collect(),
            },
        )?;
        let location = self.validate(py)?;
        let mut document = self.document.borrow_mut(py);
        if let ParagraphLocation::Body(index) = location
            && document
                .edit_body_paragraph_in_place(py, index, "Paragraph.add_equation", |p| {
                    p.add_equation(equation.clone())
                })?
                .is_some()
        {
            return Ok(result);
        }
        let mut candidate = document.inner.clone_for_staging();
        location
            .edit(&mut candidate, |p| p.add_equation(equation))
            .map_err(|e| crate::docx_to_pyerr(py, e))?;
        let publication = crate::document::WordPublication::ParagraphEdit(
            document
                .paragraph_route(&location, None)
                .map_err(|error| crate::docx_to_pyerr(py, error))?,
        );
        document.publish_block_edit(py, candidate, "Paragraph.add_equation", publication)?;
        Ok(result)
    }

    /// Replace literal text within this paragraph, retaining run formatting. Returns the number of replacements.
    ///
    /// When ``expect`` is given and the count differs, ``ReplacementCountError`` is raised and nothing changes. A
    /// match across the edge of a content control, a tracked insertion, a smart tag, a custom XML element or a field,
    /// or in the result of a complex field, cannot be edited: it raises ``DocxError`` naming the match and why, and
    /// nothing changes. There is no ``allow_unreached`` here; ``Document.replace_all`` with ``allow_unreached=True``
    /// leaves such a match and replaces the others.
    #[pyo3(signature = (old, new, *, expect = None))]
    fn replace_text(
        &self,
        py: Python<'_>,
        old: &str,
        new: &str,
        expect: Option<usize>,
    ) -> PyResult<usize> {
        let location = self.validate(py)?;
        let mut document = self.document.borrow_mut(py);
        match location {
            ParagraphLocation::Related(location) => {
                let location = ParagraphLocation::refreshed(&document.inner, &location)
                    .map_err(|error| crate::docx_to_pyerr(py, error))?;
                document.scoped_replacement(py, "Paragraph.replace_text", |document| {
                    document.try_replace_text_at_owned(&location, old, new, expect)
                })
            }
            ParagraphLocation::Body(index) => {
                if let Some(owner) = self.owner.as_ref()
                    && let Some(location) = document.in_place_paragraph_location(py, owner)?
                    && let Some(count) = document.replace_text_in_place(
                        py,
                        &location,
                        "Paragraph.replace_text",
                        old,
                        new,
                        expect,
                    )?
                {
                    return Ok(count);
                }
                let location = document
                    .inner
                    .paragraph_story_location(index)
                    .map_err(|error| crate::docx_to_pyerr(py, error))?
                    .ok_or_else(|| PyIndexError::new_err("paragraph index out of range"))?;
                document.scoped_replacement(py, "Paragraph.replace_text", |document| {
                    document.try_replace_text_at_owned(&location, old, new, expect)
                })
            }
            ParagraphLocation::Cell {
                table,
                row,
                cell,
                paragraph,
            } => document.scoped_replacement(py, "Paragraph.replace_text", |document| {
                document.try_replace_text_in_cell_owned(
                    (table, row, cell),
                    Some(paragraph),
                    old,
                    new,
                    expect,
                )
            }),
        }
    }

    /// The text of the paragraph as it reads with tracked changes accepted: a tab is ``"\t"``, a line break ``"\n"``,
    /// and the result of a field is included. Assigning sets the text (``XmlError`` for a character XML cannot carry)
    /// and retires the paragraph's runs and the story items.
    ///
    /// Assigning leaves one run without direct formatting, and keeps the paragraph style and format and the comment
    /// ranges. It raises ``DocxError`` for a paragraph that holds one end of a field spanning several paragraphs, a
    /// table of contents for instance.
    #[getter]
    fn text(&self, py: Python<'_>) -> PyResult<String> {
        {
            let document = self.document.borrow(py);
            self.path
                .validate_scopes(
                    &document.revisions,
                    "paragraph",
                    "Re-fetch it from its current physical owner.",
                )
                .map_err(|error| stale_to_pyerr(py, error))?;
            if let Some(owner) = &self.owner
                && let Some(text) = document.cached_paragraph_text(owner)
            {
                return Ok(text.to_owned());
            }
        }
        let location = self.validate(py)?;
        let document = self.document.borrow(py);
        location
            .read(&document.inner, |paragraph| paragraph.text())
            .map_err(|error| crate::docx_to_pyerr(py, error))
    }

    // Replace the content with one run holding `text`, keeping the paragraph
    // properties, comments and bookmarks. `None` is empty text. A success
    // retires the paragraph's runs and what the edit renumbers; this handle
    // and the handles of other paragraphs stay. Text the paragraph already
    // shows as its only run changes nothing and keeps every handle.
    #[setter]
    fn set_text(&self, py: Python<'_>, text: Option<&str>) -> PyResult<()> {
        let location = self.validate(py)?;
        let text = text.unwrap_or_default();
        let mut document = self.document.borrow_mut(py);
        // A paragraph without a checked route (one in a nested block content
        // control) retires every handle.
        let native = document.paragraph_route(&location, None).ok();
        if let Some(native) = &native
            && document.try_local_cell_paragraph_text(py, native, text)?
        {
            return Ok(());
        }
        if let ParagraphLocation::Body(index) = location
            && document
                .edit_body_paragraph_in_place(py, index, "Paragraph.text", |paragraph| {
                    paragraph.set_text(text)
                })?
                .is_some()
        {
            return Ok(());
        }
        let mut candidate = document.inner.clone_for_staging();
        location
            .edit(&mut candidate, |paragraph| paragraph.set_text(text))
            .map_err(|error| crate::docx_to_pyerr(py, error))?;
        let publication = native.map_or(
            crate::document::WordPublication::Conservative,
            crate::document::WordPublication::ParagraphEdit,
        );
        document.publish_block_edit(py, candidate, "Paragraph.text", publication)
    }

    /// The runs of the paragraph, a sequence of ``Run`` indexed from 0. It does not hold the text of a simple field,
    /// a smart tag or a custom XML element, which ``text`` does: an offset in ``text`` is not a run offset.
    #[getter]
    fn runs(&self, py: Python<'_>) -> PyResult<Py<PyRunCollection>> {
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
            PyRunCollection::new(
                self.document.clone_ref(py),
                path,
                self.related.clone(),
                self.owner.clone(),
                self.furniture_scope.clone(),
            ),
        )
    }

    /// The paragraph alignment as a ``WD_ALIGN_PARAGRAPH`` member, or ``None`` when inherited. Assign a member, or
    /// ``None`` to clear the direct value.
    #[getter]
    fn alignment(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        let location = self.validate(py)?;
        let document = self.document.borrow(py);
        let alignment = location
            .read(&document.inner, |paragraph| paragraph.alignment())
            .map_err(|error| crate::docx_to_pyerr(py, error))?;
        alignment
            .map(|value| {
                crate::enum_object(
                    py,
                    "WD_ALIGN_PARAGRAPH",
                    crate::formatting::alignment_to_int(value),
                )
            })
            .transpose()
    }

    #[setter]
    fn set_alignment(&self, py: Python<'_>, value: Option<i32>) -> PyResult<()> {
        let location = self.validate(py)?;
        let value = value
            .map(crate::formatting::alignment_from_int)
            .transpose()?;
        let mut document = self.document.borrow_mut(py);
        crate::formatting::edit_paragraph_properties(
            py,
            &mut document,
            &location,
            "Paragraph.alignment",
            |paragraph| {
                paragraph.set_alignment_value(value);
                Ok(())
            },
        )
    }

    /// Append a run holding ``text`` at the end of the paragraph and return it. Retires the paragraph's other ``Run``
    /// handles and the story items.
    #[pyo3(signature = (text = ""))]
    fn add_run(&self, py: Python<'_>, text: &str) -> PyResult<Py<PyRun>> {
        self.append_run(py, text, None, None)
    }

    /// Append a link run. Under a tracked changes session an external link is written as an inserted ``HYPERLINK``
    /// field (``\o`` for the tooltip), as a tracked insertion holds it.
    ///
    /// A ``url`` that starts with ``#`` names a bookmark of the document (``DocxError`` when there is none). The run
    /// takes the ``Hyperlink`` character style, so ``run.style_id`` reads ``"Hyperlink"``; a document without that
    /// style gets it, defined as Word does (blue ``0563C1``, underlined). The ``tooltip`` is written but a
    /// ``Hyperlink`` snapshot has no field to read it back.
    #[pyo3(signature = (text, url=None, *, tooltip=None, anchor=None))]
    fn add_hyperlink(
        &self,
        py: Python<'_>,
        text: &str,
        url: Option<&str>,
        tooltip: Option<&str>,
        anchor: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Py<PyRun>> {
        self.validate(py)?;
        if anchor.is_some() {
            return Err(pyo3::exceptions::PyNotImplementedError::new_err(
                "use document.add_bookmark(...) then paragraph.add_internal_hyperlink(text, bookmark); anchor=Paragraph does not infer bookmarks",
            ));
        }
        let url = url.ok_or_else(|| {
            PyTypeError::new_err(
                "use add_hyperlink(text, url) or add_internal_hyperlink(text, bookmark)",
            )
        })?;
        if let Some(bookmark) = url.strip_prefix('#') {
            self.append_internal_run(py, text, bookmark, tooltip)
        } else {
            self.append_run(py, text, Some(url), tooltip)
        }
    }

    /// Append a link that jumps to the bookmark ``bookmark`` of this document, showing ``text``, and return its
    /// ``Run``. ``tooltip`` is the hover text. Raises ``DocxError`` when the bookmark does not exist or the name
    /// matches several.
    #[pyo3(signature = (text, bookmark, *, tooltip=None))]
    fn add_internal_hyperlink(
        &self,
        py: Python<'_>,
        text: &str,
        bookmark: &str,
        tooltip: Option<&str>,
    ) -> PyResult<Py<PyRun>> {
        self.append_internal_run(py, text, bookmark, tooltip)
    }

    /// The ``ParagraphFormat`` of the paragraph, a live view of its direct formatting.
    #[getter]
    fn paragraph_format(
        &self,
        py: Python<'_>,
    ) -> PyResult<Py<crate::formatting::PyParagraphFormat>> {
        self.validate(py)?;
        let path = match &self.owner {
            Some(owner) => {
                let document = self.document.borrow(py);
                document
                    .capture_owner(
                        &crate::document::WordOwnerLocation::Paragraph(
                            document.current_paragraph_owner(owner)?,
                        ),
                        self.current_path(&document).segs,
                        crate::document::WordView::Properties,
                        self.furniture_scope.as_ref(),
                    )?
                    .0
            }
            None => self.path.clone(),
        };
        Py::new(
            py,
            crate::formatting::PyParagraphFormat::new(
                self.document.clone_ref(py),
                path,
                self.related.clone(),
                self.owner.clone(),
            ),
        )
    }

    /// The paragraph style's ID (``"Heading1"``), the string ``style`` accepts back, not python-docx's style object;
    /// ``style_name`` is its display name.
    ///
    /// Assign a style id or name that the document defines; ``None`` removes the style. ``KeyError`` when the document
    /// has no style of that id or name, ``ValueError`` when it is a character or table style.
    #[getter]
    fn style(&self, py: Python<'_>) -> PyResult<Option<String>> {
        let location = self.validate(py)?;
        Ok(crate::formatting::paragraph_snapshot(py, &self.document, location)?.style_id)
    }

    /// The display name of the paragraph style (``"Heading 1"``), ``None`` when the paragraph has no style or the
    /// style has no name.
    #[getter]
    fn style_name(&self, py: Python<'_>) -> PyResult<Option<String>> {
        let id = self.style(py)?;
        Ok(style_name_of(
            &self.document.borrow(py).inner,
            id.as_deref(),
        ))
    }

    #[setter]
    fn set_style(&self, py: Python<'_>, value: Option<String>) -> PyResult<()> {
        let location = self.validate(py)?;
        let value = value
            .map(|value| {
                style_id_of_type(
                    &self.document.borrow(py).inner,
                    &value,
                    oxoffice_docx::StyleType::Paragraph,
                )
            })
            .transpose()?;
        crate::formatting::apply_paragraph_update(
            py,
            &self.document,
            location,
            crate::formatting::ParagraphUpdate::Style(value),
        )
    }

    /// The list the paragraph belongs to as ``(num_id, level)``, the level from 0 to 8, or ``None`` when it is not
    /// numbered. Assign a pair or ``None``; a level above 8, or a ``num_id`` the document does not define
    /// (``add_numbering_instance`` makes one; ``0`` is Word's "no list"), raises ``ValueError``.
    #[getter]
    fn numbering(&self, py: Python<'_>) -> PyResult<Option<(u32, u32)>> {
        let location = self.validate(py)?;
        Ok(crate::formatting::paragraph_snapshot(py, &self.document, location)?.numbering)
    }

    #[setter]
    fn set_numbering(&self, py: Python<'_>, value: Option<(u32, u32)>) -> PyResult<()> {
        let location = self.validate(py)?;
        if value.is_some_and(|(_, level)| level > 8) {
            return Err(PyValueError::new_err(
                "numbering level must be between 0 and 8",
            ));
        }
        if let Some((num_id, _)) = value
            && num_id != 0
            && self
                .document
                .borrow(py)
                .inner
                .numbering_instance(num_id)
                .is_none()
        {
            return Err(PyValueError::new_err(format!(
                "numbering num_id {num_id} is not defined by the document; add it with add_numbering_instance first"
            )));
        }
        crate::formatting::apply_paragraph_update(
            py,
            &self.document,
            location,
            crate::formatting::ParagraphUpdate::Numbering(value),
        )
    }
}

/// The paragraphs of the document outside tables, a sequence of ``Paragraph`` indexed from 0 (negative from the end),
/// those in block content controls included.
#[pyclass(name = "ParagraphCollection")]
pub struct PyParagraphCollection {
    document: Py<PyDocument>,
}

impl PyParagraphCollection {
    pub(crate) fn new(document: Py<PyDocument>) -> Self {
        Self { document }
    }

    fn item(&self, py: Python<'_>, index: usize) -> PyResult<Py<PyParagraph>> {
        let path = {
            let document = self.document.borrow(py);
            document
                .revisions
                .capture(smallvec![PathSeg::Body(0), PathSeg::Para(index)])
        };
        Py::new(
            py,
            PyParagraph::new(self.document.clone_ref(py), path).bind_current(py, None)?,
        )
    }
}

#[pymethods]
impl PyParagraphCollection {
    fn __len__(&self, py: Python<'_>) -> usize {
        self.document
            .borrow(py)
            .cached_body_paragraph_count()
            .unwrap_or_else(|| self.document.borrow(py).inner.paragraph_count())
    }

    fn __getitem__(&self, py: Python<'_>, key: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        let len = self.__len__(py);
        if let Ok(index) = key.extract::<isize>() {
            return Ok(self
                .item(py, normalize_index(index, len, "paragraph")?)?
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
            "paragraph indices must be integers or slices",
        ))
    }

    fn __iter__(&self, py: Python<'_>) -> PyResult<Py<PyParagraphIterator>> {
        Py::new(
            py,
            PyParagraphIterator {
                document: self.document.clone_ref(py),
                index: 0,
            },
        )
    }
}

#[pyclass]
struct PyParagraphIterator {
    document: Py<PyDocument>,
    index: usize,
}

#[pymethods]
impl PyParagraphIterator {
    fn __iter__(slf: Py<Self>) -> Py<Self> {
        slf
    }

    fn __next__(&mut self, py: Python<'_>) -> PyResult<Option<Py<PyParagraph>>> {
        let len = self
            .document
            .borrow(py)
            .cached_body_paragraph_count()
            .unwrap_or_else(|| self.document.borrow(py).inner.paragraph_count());
        if self.index >= len {
            return Ok(None);
        }
        let index = self.index;
        self.index += 1;
        let path = self
            .document
            .borrow(py)
            .revisions
            .capture(smallvec![PathSeg::Body(0), PathSeg::Para(index)]);
        Py::new(
            py,
            PyParagraph::new(self.document.clone_ref(py), path).bind_current(py, None)?,
        )
        .map(Some)
    }
}

/// The source path of accepted run `index` of the paragraph at `location`,
/// read again after a tracked edit wrote the run inside an insertion.
fn tracked_run_path(
    py: Python<'_>,
    document: &oxoffice_docx::Document,
    location: &ParagraphLocation,
    index: usize,
) -> PyResult<oxoffice_docx::AcceptedRunPath> {
    location
        .read(document, |paragraph| paragraph.run_path(index))
        .map_err(|error| crate::docx_to_pyerr(py, error))?
        .ok_or_else(|| PyValueError::new_err("the appended run has no source path"))
}
