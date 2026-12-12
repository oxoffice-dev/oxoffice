use oxoffice_py_support::{ContentPath, PathSeg, revision_to_pyerr};
use pyo3::exceptions::{PyIndexError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyAny, PyList, PySlice, PyTuple};
use smallvec::smallvec;

use crate::document::{BlockRetention, PyDocument, TableRetention};
use crate::paragraph::PyParagraph;
use crate::{
    LengthUnit, color_hex, color_object, docx_to_pyerr, enum_object, length_argument,
    length_object, normalize_index, required_length, stale_to_pyerr,
};

fn path_index(
    path: &ContentPath,
    expected: fn(PathSeg) -> Option<usize>,
    kind: &str,
) -> PyResult<usize> {
    path.segs
        .iter()
        .copied()
        .find_map(expected)
        .ok_or_else(|| PyIndexError::new_err(format!("{kind} index is missing")))
}

pub(crate) fn checked_table_style(
    py: Python<'_>,
    candidate: &mut oxoffice_docx::Document,
    value: &str,
) -> PyResult<String> {
    candidate
        .ensure_builtin_table_style(value)
        .map_err(|e| docx_to_pyerr(py, e))?;
    let style_id = {
        let styles = candidate.styles();
        let exact_id = styles.iter().any(|style| {
            style.style_id() == value && style.style_type() == oxoffice_docx::StyleType::Table
        });
        if !exact_id {
            let matching = styles
                .iter()
                .filter(|style| {
                    style.style_type() == oxoffice_docx::StyleType::Table
                        && style
                            .name()
                            .is_some_and(|name| name.eq_ignore_ascii_case(value))
                })
                .count();
            if matching > 1 {
                return Err(PyValueError::new_err("table style name is ambiguous"));
            }
        }
        crate::paragraph::style_id_of_type(candidate, value, oxoffice_docx::StyleType::Table)?
    };
    Ok(style_id)
}

#[derive(Clone)]
pub(crate) enum TableLocation {
    Body(usize),
    Related(oxoffice_docx::ContentLocation),
}
impl TableLocation {
    pub(crate) fn new(index: usize, related: &Option<oxoffice_docx::ContentLocation>) -> Self {
        related.as_ref().map_or(Self::Body(index), |location| {
            Self::Related(location.clone())
        })
    }
    pub(crate) fn native(
        &self,
        document: &oxoffice_docx::Document,
    ) -> oxoffice_docx::Result<oxoffice_docx::ContentLocation> {
        match self {
            Self::Related(location) => Self::refreshed(document, location),
            Self::Body(index) => {
                // A table written in a block content control: `[c, k]`.
                let Some(slot) = document.content_index_of_table(*index) else {
                    return document.table_story_location(*index)?.ok_or_else(|| {
                        oxoffice_docx::Error::Other(
                            "table has no checked physical source owner".into(),
                        )
                    });
                };
                document
                    .direct_body_item_location(slot)?
                    .filter(|location| location.item_kind() == oxoffice_docx::StoryItemKind::Table)
                    .ok_or_else(|| {
                        oxoffice_docx::Error::Other(
                            "table has no checked physical source owner".into(),
                        )
                    })
            }
        }
    }
    fn refreshed(
        document: &oxoffice_docx::Document,
        location: &oxoffice_docx::ContentLocation,
    ) -> oxoffice_docx::Result<oxoffice_docx::ContentLocation> {
        crate::paragraph::refreshed(document, location, "table")
    }
    fn read<T>(
        &self,
        document: &oxoffice_docx::Document,
        read: impl FnOnce(oxoffice_docx::TableRef<'_>) -> T,
    ) -> oxoffice_docx::Result<T> {
        match self {
            Self::Body(index) => document
                .table(*index)
                .map(read)
                .ok_or_else(|| oxoffice_docx::Error::Other("table index out of range".to_owned())),
            Self::Related(location) => {
                document.read_story_table(&Self::refreshed(document, location)?, read)
            }
        }
    }
    fn edit<T>(
        &self,
        document: &mut oxoffice_docx::Document,
        edit: impl FnOnce(&mut oxoffice_docx::Table<'_>) -> oxoffice_docx::Result<T>,
    ) -> oxoffice_docx::Result<T> {
        match self {
            Self::Body(index) => edit(&mut document.table_mut(*index).ok_or_else(|| {
                oxoffice_docx::Error::Other("table index out of range".to_owned())
            })?),
            Self::Related(location) => {
                document.edit_story_table(&Self::refreshed(document, location)?, edit)
            }
        }
    }
}

/// The route of a table handle's physical owner in the inventory of
/// `prepared`, which holds the route `candidate` resolves.
fn prepared_table_location(
    py: Python<'_>,
    document: &PyDocument,
    prepared: &crate::document::PreparedWordRevision,
    candidate: &oxoffice_docx::Document,
    index: usize,
    related: &Option<oxoffice_docx::ContentLocation>,
) -> PyResult<oxoffice_docx::ContentLocation> {
    let native = || TableLocation::new(index, related).native(candidate);
    match document.indexed_table_location(index, related, Some(prepared)) {
        Some(indexed) => {
            #[cfg(debug_assertions)]
            crate::document::assert_indexed_route(&indexed, native, "table");
            Ok(indexed)
        }
        None => native().map_err(|error| docx_to_pyerr(py, error)),
    }
}

/// Run `edit`, a facade edit in place of a direct body table, for a handle
/// whose route outside the body is `related`, and publish the table's owners
/// alone. `None`, the document and every handle as they were, for a table
/// elsewhere and an edit or a shape the in-place route does not take: the
/// caller then takes its staged route.
fn edit_body_table_in_place<T: Send>(
    py: Python<'_>,
    document: &mut PyDocument,
    related: &Option<oxoffice_docx::ContentLocation>,
    operation: &'static str,
    retention: TableRetention,
    edit: impl FnOnce(&mut oxoffice_docx::Document) -> oxoffice_docx::Result<Option<T>> + Send,
) -> PyResult<Option<T>> {
    if related.is_some() {
        return Ok(None);
    }
    document.publish_blocks_edited_in_place(
        py,
        operation,
        BlockRetention::EditedTable(retention),
        edit,
    )
}

/// `path` of a body handle bound to `owner`, its body block followed to
/// where it sits now ([`PyDocument::followed_segments`]). A handle into a
/// rich story (`related`) re-reads its route from its owner instead.
fn followed_path(
    document: &PyDocument,
    path: &ContentPath,
    owner: Option<&oxoffice_py_support::RevisionState>,
    related: &Option<oxoffice_docx::ContentLocation>,
) -> ContentPath {
    let mut followed = path.clone();
    if related.is_none() {
        followed.segs = document.followed_segments(owner, &path.segs);
    }
    followed
}

/// Whether the current table owner `owner` is a table of the body story, the
/// tables `Document::table` counts (a table of another story or of a cell is
/// not).
fn body_table_owner(document: &PyDocument, owner: &oxoffice_py_support::RevisionState) -> bool {
    document
        .current_table_owner(owner)
        .is_ok_and(|location| location.story().kind() == oxoffice_docx::StoryKind::Body)
}

fn table_index(path: &ContentPath) -> PyResult<usize> {
    path_index(
        path,
        |segment| match segment {
            PathSeg::Body(index) => Some(index),
            _ => None,
        },
        "table",
    )
}

fn row_index(path: &ContentPath) -> PyResult<usize> {
    path_index(
        path,
        |segment| match segment {
            PathSeg::Row(index) => Some(index),
            _ => None,
        },
        "row",
    )
}

fn cell_index(path: &ContentPath) -> PyResult<usize> {
    path_index(
        path,
        |segment| match segment {
            PathSeg::Cell(index) => Some(index),
            _ => None,
        },
        "cell",
    )
}

fn alignment_from_int(value: i32) -> PyResult<oxoffice_docx::Alignment> {
    match value {
        0 => Ok(oxoffice_docx::Alignment::Left),
        1 => Ok(oxoffice_docx::Alignment::Center),
        2 => Ok(oxoffice_docx::Alignment::Right),
        _ => Err(PyValueError::new_err("unsupported table alignment")),
    }
}

fn alignment_to_int(value: oxoffice_docx::Alignment) -> Option<i32> {
    match value {
        oxoffice_docx::Alignment::Left => Some(0),
        oxoffice_docx::Alignment::Center => Some(1),
        oxoffice_docx::Alignment::Right => Some(2),
        oxoffice_docx::Alignment::Justify => None,
    }
}

fn vertical_from_int(value: i32) -> PyResult<oxoffice_docx::VerticalAlignment> {
    match value {
        0 => Ok(oxoffice_docx::VerticalAlignment::Top),
        1 => Ok(oxoffice_docx::VerticalAlignment::Center),
        3 => Ok(oxoffice_docx::VerticalAlignment::Bottom),
        _ => Err(PyValueError::new_err("unsupported cell vertical alignment")),
    }
}

fn vertical_to_int(value: oxoffice_docx::VerticalAlignment) -> i32 {
    match value {
        oxoffice_docx::VerticalAlignment::Top => 0,
        oxoffice_docx::VerticalAlignment::Center => 1,
        oxoffice_docx::VerticalAlignment::Bottom => 3,
    }
}

pub(crate) fn border_style_from_name(value: &str) -> PyResult<oxoffice_docx::BorderStyle> {
    match value {
        "none" => Ok(oxoffice_docx::BorderStyle::None),
        "single" => Ok(oxoffice_docx::BorderStyle::Single),
        "thick" => Ok(oxoffice_docx::BorderStyle::Thick),
        "double" => Ok(oxoffice_docx::BorderStyle::Double),
        "dotted" => Ok(oxoffice_docx::BorderStyle::Dotted),
        "dashed" => Ok(oxoffice_docx::BorderStyle::Dashed),
        "dotDash" => Ok(oxoffice_docx::BorderStyle::DotDash),
        "wave" => Ok(oxoffice_docx::BorderStyle::Wave),
        _ => Err(PyValueError::new_err(
            "border style must be none, single, thick, double, dotted, dashed, dotDash or wave",
        )),
    }
}

fn table_border_edge(value: &str) -> PyResult<oxoffice_docx::TableBorderEdge> {
    match value {
        "top" => Ok(oxoffice_docx::TableBorderEdge::Top),
        "bottom" => Ok(oxoffice_docx::TableBorderEdge::Bottom),
        "left" => Ok(oxoffice_docx::TableBorderEdge::Left),
        "right" => Ok(oxoffice_docx::TableBorderEdge::Right),
        "insideH" => Ok(oxoffice_docx::TableBorderEdge::InsideHorizontal),
        "insideV" => Ok(oxoffice_docx::TableBorderEdge::InsideVertical),
        _ => Err(PyValueError::new_err(
            "border edge must be top, bottom, left, right, insideH or insideV",
        )),
    }
}

fn cell_border_edge(value: &str) -> PyResult<oxoffice_docx::CellBorderEdge> {
    match value {
        "top" => Ok(oxoffice_docx::CellBorderEdge::Top),
        "bottom" => Ok(oxoffice_docx::CellBorderEdge::Bottom),
        "left" => Ok(oxoffice_docx::CellBorderEdge::Left),
        "right" => Ok(oxoffice_docx::CellBorderEdge::Right),
        "insideH" => Ok(oxoffice_docx::CellBorderEdge::InsideHorizontal),
        "insideV" => Ok(oxoffice_docx::CellBorderEdge::InsideVertical),
        _ => Err(PyValueError::new_err(
            "border edge must be top, bottom, left, right, insideH or insideV",
        )),
    }
}

/// A border edge as `(style, size in eighths of a point, color)`.
type BorderSnapshot = (String, Option<u32>, Option<Py<PyAny>>);

fn table_color_hex(value: &Bound<'_, PyAny>, parameter: &str) -> PyResult<String> {
    if value
        .extract::<String>()
        .is_ok_and(|value| value.eq_ignore_ascii_case("auto"))
    {
        Ok("auto".to_owned())
    } else {
        color_hex(value, parameter)
    }
}

fn border_snapshot(
    py: Python<'_>,
    border: oxoffice_docx::TableBorderRef<'_>,
) -> PyResult<BorderSnapshot> {
    Ok((
        border.style().to_owned(),
        border.size_eighths_pt(),
        border
            .color()
            .map(|value| color_object(py, value))
            .transpose()?,
    ))
}

/// Cell margins as `(top, right, bottom, left)`, each a `Length` or `None`.
type MarginSnapshot = (
    Option<Py<PyAny>>,
    Option<Py<PyAny>>,
    Option<Py<PyAny>>,
    Option<Py<PyAny>>,
);

fn margin_snapshot(
    py: Python<'_>,
    margins: oxoffice_docx::TableCellMargins,
) -> PyResult<MarginSnapshot> {
    let length = |value: Option<oxoffice_docx::Length>| {
        value.map(|value| length_object(py, value)).transpose()
    };
    Ok((
        length(margins.top)?,
        length(margins.right)?,
        length(margins.bottom)?,
        length(margins.left)?,
    ))
}

/// Read a `WD_ROW_HEIGHT_RULE` value, where `AT_LEAST` is 1 and `EXACTLY` is 2.
fn row_height_rule_is_exact(value: i32) -> PyResult<bool> {
    match value {
        1 => Ok(false),
        2 => Ok(true),
        _ => Err(PyValueError::new_err("unsupported row height rule")),
    }
}

fn row_height(length: oxoffice_docx::Length, exact: bool) -> oxoffice_docx::RowHeight {
    if exact {
        oxoffice_docx::RowHeight::Exact(length)
    } else {
        oxoffice_docx::RowHeight::AtLeast(length)
    }
}

fn row_height_parts(value: oxoffice_docx::RowHeight) -> (oxoffice_docx::Length, bool) {
    match value {
        oxoffice_docx::RowHeight::AtLeast(length) => (length, false),
        oxoffice_docx::RowHeight::Exact(length) => (length, true),
    }
}

fn vertical_merge_from_name(value: Option<&str>) -> PyResult<Option<oxoffice_docx::VMerge>> {
    match value {
        None => Ok(None),
        Some("restart") => Ok(Some(oxoffice_docx::VMerge::Restart)),
        Some("continue") => Ok(Some(oxoffice_docx::VMerge::Continue)),
        Some(_) => Err(PyValueError::new_err(
            "vertical merge must be restart, continue or None",
        )),
    }
}

fn vertical_merge_name(value: oxoffice_docx::VMerge) -> &'static str {
    match value {
        oxoffice_docx::VMerge::Restart => "restart",
        oxoffice_docx::VMerge::Continue => "continue",
    }
}

/// The tables of the document body, a sequence of ``Table`` indexed from 0 (negative from the end).
#[pyclass(name = "TableCollection")]
pub struct PyTableCollection {
    document: Py<PyDocument>,
}

impl PyTableCollection {
    pub(crate) fn new(document: Py<PyDocument>) -> Self {
        Self { document }
    }

    fn item(&self, py: Python<'_>, index: usize) -> PyResult<Py<PyTable>> {
        let path = self
            .document
            .borrow(py)
            .revisions
            .capture(smallvec![PathSeg::Body(index)]);
        Py::new(
            py,
            PyTable::new(self.document.clone_ref(py), path).bind_current(py, None)?,
        )
    }
}

#[pymethods]
impl PyTableCollection {
    fn __len__(&self, py: Python<'_>) -> usize {
        self.document.borrow(py).cached_body_table_count()
    }

    fn __getitem__(&self, py: Python<'_>, key: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        let len = self.__len__(py);
        if let Ok(index) = key.extract::<isize>() {
            return Ok(self
                .item(py, normalize_index(index, len, "table")?)?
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
            "table indices must be integers or slices",
        ))
    }

    fn __iter__(&self, py: Python<'_>) -> PyResult<Py<PyTableIterator>> {
        Py::new(
            py,
            PyTableIterator {
                document: self.document.clone_ref(py),
                index: 0,
            },
        )
    }
}

#[pyclass]
struct PyTableIterator {
    document: Py<PyDocument>,
    index: usize,
}

#[pymethods]
impl PyTableIterator {
    fn __iter__(slf: Py<Self>) -> Py<Self> {
        slf
    }

    fn __next__(&mut self, py: Python<'_>) -> PyResult<Option<Py<PyTable>>> {
        let collection = PyTableCollection::new(self.document.clone_ref(py));
        if self.index >= collection.__len__(py) {
            return Ok(None);
        }
        let index = self.index;
        self.index += 1;
        collection.item(py, index).map(Some)
    }
}

/// One table, reached from ``Document.tables``, ``Document.add_table`` or ``Cell.tables``. A live handle: it raises
/// ``StaleElementError`` once an edit has retired it, except that structural edits of its own rows and columns keep
/// the ``Table`` valid and retire its rows and cells.
#[pyclass(name = "Table")]
pub struct PyTable {
    document: Py<PyDocument>,
    path: ContentPath,
    related: Option<oxoffice_docx::ContentLocation>,
    owner: Option<oxoffice_py_support::RevisionState>,
    furniture_scope: Option<oxoffice_py_support::RevisionState>,
}

impl PyTable {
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
        let index = table_index(&self.path)?;
        {
            let document = self.document.borrow(py);
            match document
                .indexed_table_location(index, &self.related, None)
                .map(Ok)
                .unwrap_or_else(|| TableLocation::new(index, &self.related).native(&document.inner))
            {
                Ok(location) => {
                    let (path, owner) = document.capture_owner(
                        &crate::document::WordOwnerLocation::Table(location),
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

    /// Bind the table a prepared body splice inserts, before the native edit
    /// places it.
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
        let index = table_index(&self.path)?;
        let location =
            prepared_table_location(py, document, prepared, candidate, index, &self.related)?;
        let (path, owner) = document.capture_prepared_owner(
            prepared,
            &crate::document::WordOwnerLocation::Table(location),
            self.path.segs.clone(),
            crate::document::WordView::Owner,
            self.furniture_scope.as_ref(),
        )?;
        self.path = path;
        self.owner = Some(owner);
        Ok(self)
    }

    fn current_related(&self, py: Python<'_>) -> PyResult<Option<oxoffice_docx::ContentLocation>> {
        if let (Some(owner), Some(_)) = (&self.owner, &self.related) {
            self.path
                .validate_scopes(
                    &self.document.borrow(py).revisions,
                    "table",
                    "Re-fetch it from its current physical owner.",
                )
                .map_err(|error| stale_to_pyerr(py, error))?;
            let document = self.document.borrow(py);
            return document
                .indexed_table_owner_location(owner)
                .map(Ok)
                .unwrap_or_else(|| document.current_table_owner(owner))
                .map(Some);
        }
        Ok(self.related.clone())
    }

    fn read<T>(
        &self,
        py: Python<'_>,
        read: impl FnOnce(oxoffice_docx::TableRef<'_>) -> T,
    ) -> PyResult<T> {
        let index = self.validate(py)?;
        TableLocation::new(index, &self.current_related(py)?)
            .read(&self.document.borrow(py).inner, read)
            .map_err(|error| docx_to_pyerr(py, error))
    }
    /// Whether this is a body table written in a block content control.
    pub(crate) fn in_block_control(&self, py: Python<'_>) -> PyResult<bool> {
        let index = self.validate(py)?;
        let related = self.current_related(py)?;
        Ok(related.is_none()
            && self
                .document
                .borrow(py)
                .inner
                .content_index_of_table(index)
                .is_none())
    }

    /// The block location of this table in its story.
    pub(crate) fn block_location(
        &self,
        py: Python<'_>,
    ) -> PyResult<oxoffice_docx::ContentLocation> {
        let index = self.validate(py)?;
        let related = self.current_related(py)?;
        TableLocation::new(index, &related)
            .native(&self.document.borrow(py).inner)
            .map_err(|error| docx_to_pyerr(py, error))
    }

    /// The direct body slot of this table when it is a direct body child,
    /// read without scanning stories. `None` for nested or related-story tables.
    pub(crate) fn direct_body_slot(&self, py: Python<'_>) -> PyResult<Option<usize>> {
        let index = self.validate(py)?;
        if self.current_related(py)?.is_some() {
            return Ok(None);
        }
        let document = self.document.borrow(py);
        if let Some(owner) = self.owner.as_ref()
            && let Some((_, entry)) = document.indexed_owner(owner)
            && let Some(slot) = entry.body_slot()
            && matches!(
                document.inner.body_children().get(slot),
                Some(oxoffice_docx_oxml::BodyContent::Table(_))
            )
        {
            return Ok(Some(slot));
        }
        Ok(document.inner.content_index_of_table(index))
    }

    pub(crate) fn direct_body_index(&self, py: Python<'_>) -> PyResult<usize> {
        let index = self.validate(py)?;
        let document = self.document.borrow(py);
        if let Some(location) = &self.current_related(py)? {
            let location = TableLocation::refreshed(&document.inner, location)
                .map_err(|error| docx_to_pyerr(py, error))?;
            return document
                .inner
                .story_item_snapshots()
                .map_err(|error| docx_to_pyerr(py, error))?
                .into_iter()
                .find(|item| {
                    item.location() == &location
                        && item.is_direct_child()
                        && location.story().kind() == oxoffice_docx::StoryKind::Body
                })
                .and_then(|item| item.direct_body_index())
                .ok_or_else(|| PyValueError::new_err("content handle is not a direct body child"));
        }
        document
            .inner
            .content_index_of_table(index)
            .ok_or_else(|| PyValueError::new_err("content handle is not a direct body child"))
    }
    pub(crate) fn validate(&self, py: Python<'_>) -> PyResult<usize> {
        let document = self.document.borrow(py);
        self.path
            .validate_scopes(
                &document.revisions,
                "table",
                "Re-fetch it with doc.tables[i].",
            )
            .map_err(|error| stale_to_pyerr(py, error))?;
        table_index(&followed_path(
            &document,
            &self.path,
            self.owner.as_ref(),
            &self.related,
        ))
    }

    pub(crate) fn belongs_to(&self, py: Python<'_>, document: &Py<PyDocument>) -> bool {
        self.document.bind(py).is(document.bind(py))
    }

    /// The handle of row `row`, which an edit in place of this body table
    /// just added.
    fn row_added_in_place(
        &self,
        py: Python<'_>,
        document: PyRefMut<'_, PyDocument>,
        row: usize,
    ) -> PyResult<Py<PyRow>> {
        let mut segments =
            followed_path(&document, &self.path, self.owner.as_ref(), &self.related).segs;
        segments.push(PathSeg::Row(row));
        let path = document.revisions.capture(segments);
        drop(document);
        Py::new(
            py,
            PyRow::new(self.document.clone_ref(py), path, None)
                .bind_current(py, self.furniture_scope.clone())?,
        )
    }

    /// Apply one checked native table edit without advancing the revision.
    /// A body table whose edit changes properties only is edited in place,
    /// and its owners stay as they are; any other edit is published from a
    /// candidate document.
    fn edit<T>(
        &self,
        py: Python<'_>,
        edit: impl Fn(&mut oxoffice_docx::Table<'_>) -> oxoffice_docx::Result<T>,
    ) -> PyResult<T> {
        let index = self.validate(py)?;
        let current_related = self.current_related(py)?;
        let mut document = self.document.borrow_mut(py);
        if current_related.is_none()
            && let Some(result) = document
                .inner
                .edit_table_properties_in_place(index, &edit)
                .map_err(|error| docx_to_pyerr(py, error))?
        {
            if let Some(slot) = document.inner.content_index_of_table(index) {
                document
                    .follow_table_property_edit(slot, crate::document::TablePropertyScope::Table);
            }
            #[cfg(debug_assertions)]
            document.assert_word_inventory_rebuilds(false);
            return Ok(result);
        }
        let mut candidate = document.inner.clone_for_staging();
        let result = TableLocation::new(index, &current_related.clone())
            .edit(&mut candidate, edit)
            .map_err(|error| docx_to_pyerr(py, error))?;
        document.adopt_property_edit(py, candidate, "Table property edit")?;
        Ok(result)
    }

    /// Resolve possibly negative row and cell indexes against this table.
    fn cell_coordinates(&self, py: Python<'_>, row: isize, col: isize) -> PyResult<(usize, usize)> {
        self.read(py, |table| {
            let row = normalize_index(row, table.row_count(), "row")?;
            let col = normalize_index(
                col,
                table.row(row).map(|row| row.cell_count()).unwrap_or(0),
                "cell",
            )?;
            Ok((row, col))
        })?
    }
}

#[pymethods]
impl PyTable {
    /// This table itself, for python-docx code that reads ``.element``.
    #[getter]
    fn element<'py>(slf: &Bound<'py, Self>) -> Bound<'py, Self> {
        slf.clone()
    }

    /// The ``w:tbl`` element as an XML string, with the namespace declarations it needs. A table in the body
    /// serializes alone.
    #[getter]
    fn xml(&self, py: Python<'_>) -> PyResult<String> {
        let table = self.validate(py)?;
        let document = self.document.borrow(py);
        let owner = self
            .owner
            .as_ref()
            .ok_or_else(|| PyValueError::new_err("table XML owner route is unsupported"))?;
        let current = || -> PyResult<Vec<u8>> {
            let location =
                document.refreshed_owner(&document.current_table_owner(owner)?, "table")?;
            document
                .inner
                .table_element_xml(&location)
                .map_err(|error| docx_to_pyerr(py, error))
        };
        // A direct body table serializes alone, without the `w14`
        // declaration that only the rest of the body can bring; one of a
        // block content control with its control cut down to it.
        let direct = document
            .direct_body_table_slot(owner)
            .and_then(|slot| document.inner.direct_body_table_xml(slot).ok().flatten());
        let nested = || {
            body_table_owner(&document, owner)
                .then(|| document.inner.control_table_xml(table).ok().flatten())
                .flatten()
        };
        let bytes = match direct.or_else(nested) {
            Some(bytes) => {
                #[cfg(debug_assertions)]
                crate::document::assert_direct_read(&bytes, current, "table");
                bytes
            }
            None => current()?,
        };
        String::from_utf8(bytes).map_err(|error| PyValueError::new_err(error.to_string()))
    }

    /// Replace this table's XML with ``xml``, a ``w:tbl`` element. The ``Table`` stays valid; the rows, cells and
    /// paragraphs read before the call are retired. Raises ``XmlError`` (also a ``ValueError``) when the XML is not
    /// well formed or holds a character XML cannot carry. The other refusals are those of ``Paragraph.replace_xml``.
    fn replace_xml(&self, py: Python<'_>, xml: &str) -> PyResult<()> {
        let table = self.validate(py)?;
        let current_related = self.current_related(py)?;
        let mut document = self.document.borrow_mut(py);
        if self.owner.is_some()
            && edit_body_table_in_place(
                py,
                &mut document,
                &current_related,
                "Table.replace_xml",
                TableRetention::XML,
                |document| document.replace_table_xml_in_block(table, xml),
            )?
            .is_some()
        {
            return Ok(());
        }
        let owner = self
            .owner
            .as_ref()
            .ok_or_else(|| PyValueError::new_err("table XML owner route is unsupported"))?;
        let location = document.refreshed_owner(&document.current_table_owner(owner)?, "table")?;
        let mut candidate = document.inner.clone_for_staging();
        candidate
            .replace_table_xml(&location, xml)
            .map_err(|error| docx_to_pyerr(py, error))?;
        document.publish_owner_candidate(
            py,
            candidate,
            "Table.replace_xml",
            crate::document::WordPublication::ElementXml(
                crate::document::WordOwnerLocation::Table(location),
            ),
        )
    }

    /// The rows of the table, a sequence of ``Row`` indexed from 0 (negative indexes count from the end).
    #[getter]
    fn rows(&self, py: Python<'_>) -> PyResult<Py<PyRowCollection>> {
        self.validate(py)?;
        let path = match &self.owner {
            Some(owner) => {
                let document = self.document.borrow(py);
                document.capture_current_view(
                    owner,
                    followed_path(&document, &self.path, Some(owner), &self.related).segs,
                    crate::document::WordView::Grid,
                    self.furniture_scope.as_ref(),
                )?
            }
            None => self.path.clone(),
        };
        Py::new(
            py,
            PyRowCollection::new(
                self.document.clone_ref(py),
                path,
                self.current_related(py)?,
                self.owner.clone(),
                self.furniture_scope.clone(),
            ),
        )
    }

    /// The ``Cell`` at ``row`` and ``col``, both zero-based, negative counted from the end. ``col`` counts the cells
    /// of that row, so a merged cell is one cell and a row with merges has fewer than ``column_count``.
    /// ``IndexError`` when either is out of range.
    fn cell(&self, py: Python<'_>, row: isize, col: isize) -> PyResult<Py<PyCell>> {
        let (row, col) = self.cell_coordinates(py, row, col)?;
        let table_index = self.validate(py)?;
        let path = self.document.borrow(py).revisions.capture(smallvec![
            PathSeg::Body(table_index),
            PathSeg::Row(row),
            PathSeg::Cell(col)
        ]);
        Py::new(
            py,
            PyCell::new(self.document.clone_ref(py), path, self.current_related(py)?)
                .bind_current(py, self.furniture_scope.clone())?,
        )
    }

    /// Not modelled: raises ``NotImplementedError`` naming ``insert_column`` and ``set_column_width``.
    #[pyo3(signature = (width))]
    fn add_column(&self, py: Python<'_>, width: &Bound<'_, PyAny>) -> PyResult<()> {
        self.validate(py)?;
        let _ = width;
        Err(pyo3::exceptions::PyNotImplementedError::new_err(
            "use table.insert_column(index, before=...) and table.set_column_width(column, width); construct an empty grid with Document.add_table(rows, cols)",
        ))
    }

    /// Not modelled: raises ``NotImplementedError`` naming ``column_count``.
    #[getter]
    fn columns(&self, py: Python<'_>) -> PyResult<()> {
        self.validate(py)?;
        Err(pyo3::exceptions::PyNotImplementedError::new_err(
            "use table.column_count for the number of grid columns (len(table.rows[i].cells) counts the cells of one row, fewer when cells are merged), table.grid_widths and table.set_column_width(column, width) for the widths, or cell.width",
        ))
    }

    /// The table style's ID, the string the setter accepts back (it also takes the name); ``style_name`` is its
    /// display name.
    #[getter]
    fn style(&self, py: Python<'_>) -> PyResult<Option<String>> {
        self.read(py, |table| table.style_id().map(str::to_owned))
    }

    /// The display name of the table style, ``None`` when the table has no style or the style has no name.
    #[getter]
    fn style_name(&self, py: Python<'_>) -> PyResult<Option<String>> {
        let id = self.style(py)?;
        Ok(crate::paragraph::style_name_of(
            &self.document.borrow(py).inner,
            id.as_deref(),
        ))
    }

    /// The number of columns of the table grid (what python-docx's ``len(table.columns)`` gives; ``columns`` itself
    /// raises).
    #[getter]
    fn column_count(&self, py: Python<'_>) -> PyResult<usize> {
        self.read(py, |table| table.column_count())
    }

    #[setter]
    fn set_style(&self, py: Python<'_>, value: &str) -> PyResult<()> {
        let index = self.validate(py)?;
        if !self
            .document
            .borrow(py)
            .inner
            .builtin_table_style_is_missing(value)
        {
            // No style to add: the style is resolved on the live document
            // and only the table changes, on its own route.
            let style_id = checked_table_style(py, &mut self.document.borrow_mut(py).inner, value)?;
            return self.edit(py, |table| {
                table.set_style(&style_id);
                Ok(())
            });
        }
        let related = self.current_related(py)?;
        let mut document = self.document.borrow_mut(py);
        // Under tracked changes, the table's property change on its tracked
        // route, then the style made where styles are (untracked), so that a
        // refused change leaves no style behind.
        if document.inner.tracks_changes() {
            let style_id = checked_table_style(py, &mut document.inner.clone_for_staging(), value)?;
            drop(document);
            self.edit(py, |table| {
                table.set_style(&style_id);
                Ok(())
            })?;
            checked_table_style(py, &mut self.document.borrow_mut(py).inner, value)?;
            return Ok(());
        }
        let mut candidate = document.inner.clone_for_staging();
        let style_id = checked_table_style(py, &mut candidate, value)?;
        TableLocation::new(index, &related)
            .edit(&mut candidate, |table| {
                table.set_style(&style_id);
                Ok(())
            })
            .map_err(|e| docx_to_pyerr(py, e))?;
        document.install_inner(candidate);
        Ok(())
    }

    /// Whether the columns resize to their content. ``False`` means the table has a fixed layout; a table that names
    /// no layout is autofit. Assign a ``bool``.
    #[getter]
    fn autofit(&self, py: Python<'_>) -> PyResult<bool> {
        self.read(py, |table| {
            table.layout() != Some(oxoffice_docx::TableLayout::Fixed)
        })
    }

    #[setter]
    fn set_autofit(&self, py: Python<'_>, value: bool) -> PyResult<()> {
        self.edit(py, |table| {
            table.set_layout(if value {
                oxoffice_docx::TableLayout::AutoFit
            } else {
                oxoffice_docx::TableLayout::Fixed
            });
            Ok(())
        })
    }

    /// Whether the table style's first-row conditional format applies (the ``w:tblLook`` flag). Assign a ``bool``.
    #[getter]
    fn first_row(&self, py: Python<'_>) -> PyResult<bool> {
        self.read(py, |table| {
            table
                .look()
                .unwrap_or(oxoffice_docx::TableLook {
                    horizontal_banding: true,
                    vertical_banding: true,
                    ..oxoffice_docx::TableLook::default()
                })
                .first_row
        })
    }

    #[setter]
    fn set_first_row(&self, py: Python<'_>, value: bool) -> PyResult<()> {
        let mut look = self.read(py, |table| {
            table.look().unwrap_or(oxoffice_docx::TableLook {
                horizontal_banding: true,
                vertical_banding: true,
                ..oxoffice_docx::TableLook::default()
            })
        })?;
        look.first_row = value;
        self.edit(py, |table| {
            table.set_look(look);
            Ok(())
        })
    }

    /// Whether the table style's last-row conditional format applies. Assign a ``bool``.
    #[getter]
    fn last_row(&self, py: Python<'_>) -> PyResult<bool> {
        self.read(py, |table| {
            table
                .look()
                .unwrap_or(oxoffice_docx::TableLook {
                    horizontal_banding: true,
                    vertical_banding: true,
                    ..oxoffice_docx::TableLook::default()
                })
                .last_row
        })
    }

    #[setter]
    fn set_last_row(&self, py: Python<'_>, value: bool) -> PyResult<()> {
        let mut look = self.read(py, |table| {
            table.look().unwrap_or(oxoffice_docx::TableLook {
                horizontal_banding: true,
                vertical_banding: true,
                ..oxoffice_docx::TableLook::default()
            })
        })?;
        look.last_row = value;
        self.edit(py, |table| {
            table.set_look(look);
            Ok(())
        })
    }

    /// Whether the table style's first-column conditional format applies. Assign a ``bool``.
    #[getter]
    fn first_column(&self, py: Python<'_>) -> PyResult<bool> {
        self.read(py, |table| {
            table
                .look()
                .unwrap_or(oxoffice_docx::TableLook {
                    horizontal_banding: true,
                    vertical_banding: true,
                    ..oxoffice_docx::TableLook::default()
                })
                .first_column
        })
    }

    #[setter]
    fn set_first_column(&self, py: Python<'_>, value: bool) -> PyResult<()> {
        let mut look = self.read(py, |table| {
            table.look().unwrap_or(oxoffice_docx::TableLook {
                horizontal_banding: true,
                vertical_banding: true,
                ..oxoffice_docx::TableLook::default()
            })
        })?;
        look.first_column = value;
        self.edit(py, |table| {
            table.set_look(look);
            Ok(())
        })
    }

    /// Whether the table style's last-column conditional format applies. Assign a ``bool``.
    #[getter]
    fn last_column(&self, py: Python<'_>) -> PyResult<bool> {
        self.read(py, |table| {
            table
                .look()
                .unwrap_or(oxoffice_docx::TableLook {
                    horizontal_banding: true,
                    vertical_banding: true,
                    ..oxoffice_docx::TableLook::default()
                })
                .last_column
        })
    }

    #[setter]
    fn set_last_column(&self, py: Python<'_>, value: bool) -> PyResult<()> {
        let mut look = self.read(py, |table| {
            table.look().unwrap_or(oxoffice_docx::TableLook {
                horizontal_banding: true,
                vertical_banding: true,
                ..oxoffice_docx::TableLook::default()
            })
        })?;
        look.last_column = value;
        self.edit(py, |table| {
            table.set_look(look);
            Ok(())
        })
    }

    /// Whether the table style's banded-row format applies (alternate rows shaded). Assign a ``bool``.
    #[getter]
    fn banded_rows(&self, py: Python<'_>) -> PyResult<bool> {
        self.read(py, |table| {
            table
                .look()
                .unwrap_or(oxoffice_docx::TableLook {
                    horizontal_banding: true,
                    vertical_banding: true,
                    ..oxoffice_docx::TableLook::default()
                })
                .horizontal_banding
        })
    }

    #[setter]
    fn set_banded_rows(&self, py: Python<'_>, value: bool) -> PyResult<()> {
        let mut look = self.read(py, |table| {
            table.look().unwrap_or(oxoffice_docx::TableLook {
                horizontal_banding: true,
                vertical_banding: true,
                ..oxoffice_docx::TableLook::default()
            })
        })?;
        look.horizontal_banding = value;
        self.edit(py, |table| {
            table.set_look(look);
            Ok(())
        })
    }

    /// Whether the table style's banded-column format applies. Assign a ``bool``.
    #[getter]
    fn banded_columns(&self, py: Python<'_>) -> PyResult<bool> {
        self.read(py, |table| {
            table
                .look()
                .unwrap_or(oxoffice_docx::TableLook {
                    horizontal_banding: true,
                    vertical_banding: true,
                    ..oxoffice_docx::TableLook::default()
                })
                .vertical_banding
        })
    }

    #[setter]
    fn set_banded_columns(&self, py: Python<'_>, value: bool) -> PyResult<()> {
        let mut look = self.read(py, |table| {
            table.look().unwrap_or(oxoffice_docx::TableLook {
                horizontal_banding: true,
                vertical_banding: true,
                ..oxoffice_docx::TableLook::default()
            })
        })?;
        look.vertical_banding = value;
        self.edit(py, |table| {
            table.set_look(look);
            Ok(())
        })
    }

    /// The indent of the table from the left margin as a ``Length`` (EMU); a negative value pulls the table into the
    /// margin. ``None`` when not set; assigning ``None`` removes it.
    #[getter]
    fn indent(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.read(py, |table| table.indent())?
            .map(|value| length_object(py, value))
            .transpose()
    }

    #[setter]
    fn set_indent(&self, py: Python<'_>, value: Option<&Bound<'_, PyAny>>) -> PyResult<()> {
        let value = length_argument(value, "Table.indent", LengthUnit::Twips)?;
        self.edit(py, |table| {
            table.set_indent_value(value.map(oxoffice_docx::Length::emu))
        })
    }

    /// The alignment of the table between the margins, as a ``WD_TABLE_ALIGNMENT`` member, or ``None`` when it is
    /// inherited. Assign a member, or ``None`` to clear it.
    #[getter]
    fn alignment(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.read(py, |table| table.alignment())?
            .and_then(alignment_to_int)
            .map(|value| enum_object(py, "WD_TABLE_ALIGNMENT", value))
            .transpose()
    }

    #[setter]
    fn set_alignment(&self, py: Python<'_>, value: i32) -> PyResult<()> {
        let value = alignment_from_int(value)?;
        self.edit(py, |table| {
            table.set_alignment(value);
            Ok(())
        })
    }

    /// The preferred width of the table as a ``Length`` (EMU), or ``None`` when it is not a fixed width (automatic or
    /// percentage). Assign a length.
    #[getter]
    fn width(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.read(py, |table| table.width())?
            .map(|value| length_object(py, value))
            .transpose()
    }

    #[setter]
    fn set_width(&self, py: Python<'_>, value: &Bound<'_, PyAny>) -> PyResult<()> {
        let value = required_length(value, "Table.width", LengthUnit::Twips)?;
        self.edit(py, |table| {
            table.set_width(oxoffice_docx::Length::emu(value));
            Ok(())
        })
    }

    /// Set all six edges of the table (the outer four and the two inside lines) to the same ``style``, ``size``
    /// (eighths of a point) and ``color``, as ``set_border`` takes them.
    #[pyo3(signature = (style, *, size, color))]
    fn set_borders(
        &self,
        py: Python<'_>,
        style: &str,
        size: u32,
        color: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let color = table_color_hex(color, "Table.set_borders(color)")?;
        let style = border_style_from_name(style)?;
        self.edit(py, |table| {
            table.set_all_borders_checked(style, size, &color)
        })
    }

    /// Set one table edge without touching the others. ``style`` is ``"none"``, ``"single"``, ``"thick"``,
    /// ``"double"``, ``"dotted"``, ``"dashed"``, ``"dotDash"`` or ``"wave"``; ``size`` is in eighths of a point;
    /// ``color`` an ``RGBColor``, a hex string or an ``(r, g, b)`` triple. ``ValueError`` for an unknown edge, style
    /// or colour.
    #[pyo3(signature = (edge, style, *, size, color))]
    fn set_border(
        &self,
        py: Python<'_>,
        edge: &str,
        style: &str,
        size: u32,
        color: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let color = table_color_hex(color, "Table.set_border(color)")?;
        let edge = table_border_edge(edge)?;
        let style = border_style_from_name(style)?;
        self.edit(py, |table| {
            table.set_border_checked(edge, style, size, &color)
        })
    }

    /// The explicit border of one table edge as ``(style, size, color)``, or ``None`` when the table does not set it.
    /// ``edge`` is ``"top"``, ``"bottom"``, ``"left"``, ``"right"``, ``"insideH"`` or ``"insideV"``; ``size`` is in
    /// eighths of a point and ``color`` an ``RGBColor`` or ``"auto"``. ``ValueError`` for another edge.
    fn border(&self, py: Python<'_>, edge: &str) -> PyResult<Option<BorderSnapshot>> {
        let edge = table_border_edge(edge)?;
        self.read(py, |table| {
            table.border(edge).map(|border| border_snapshot(py, border))
        })?
        .transpose()
    }

    /// The default cell margins of the table as ``(top, right, bottom, left)`` ``Length`` values (EMU), or ``None``
    /// when the table sets none. A cell's own ``margins`` win over them.
    #[getter]
    fn cell_margins(&self, py: Python<'_>) -> PyResult<Option<MarginSnapshot>> {
        self.read(py, |table| table.cell_margins())?
            .map(|margins| margin_snapshot(py, margins))
            .transpose()
    }

    /// Set the default cell margins of the table. The four lengths are required, keyword-only, and written in twips
    /// (a bare integer is EMU: build them with ``Pt``, ``Twips`` or ``Cm``).
    #[pyo3(signature = (*, top, right, bottom, left))]
    fn set_cell_margins(
        &self,
        py: Python<'_>,
        top: &Bound<'_, PyAny>,
        right: &Bound<'_, PyAny>,
        bottom: &Bound<'_, PyAny>,
        left: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let margin = |value, name: &str| {
            required_length(
                value,
                &format!("Table.set_cell_margins({name})"),
                LengthUnit::Twips,
            )
            .map(oxoffice_docx::Length::emu)
        };
        let (top, right, bottom, left) = (
            margin(top, "top")?,
            margin(right, "right")?,
            margin(bottom, "bottom")?,
            margin(left, "left")?,
        );
        self.edit(py, |table| {
            table.set_cell_margins_checked(top, right, bottom, left)
        })
    }

    /// The width of each grid column as a tuple of ``Length`` (EMU), in column order. Assign a sequence of lengths to
    /// change them.
    #[getter]
    fn grid_widths<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let widths = self
            .read(py, |table| table.grid_widths())?
            .into_iter()
            .map(|width| length_object(py, width))
            .collect::<PyResult<Vec<_>>>()?;
        PyTuple::new(py, widths)
    }

    #[setter]
    fn set_grid_widths(&self, py: Python<'_>, value: Vec<Bound<'_, PyAny>>) -> PyResult<()> {
        let widths = value
            .iter()
            .map(|width| {
                required_length(width, "Table.grid_widths", LengthUnit::Twips)
                    .map(oxoffice_docx::Length::emu)
            })
            .collect::<PyResult<Vec<_>>>()?;
        self.edit(py, |table| table.set_grid_widths(&widths))
    }

    /// Set the width of grid column ``column`` (zero-based) and of every cell that covers it, keeping the table grid
    /// in step. A cell that spans several columns gets the sum of their widths. ``width`` is a ``Length`` or a bare
    /// integer EMU; ``IndexError`` for a column out of range, ``ValueError`` for a negative width.
    fn set_column_width(
        &self,
        py: Python<'_>,
        column: isize,
        width: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let width = required_length(width, "Table.set_column_width(width)", LengthUnit::Twips)?;
        let columns = self.read(py, |table| table.grid_widths().len())?;
        let column = normalize_index(column, columns, "column")?;
        let applied = self.edit(py, |table| {
            Ok(table.set_column_width(column, oxoffice_docx::Length::emu(width)))
        })?;
        if !applied {
            return Err(PyValueError::new_err(
                "column width must be nonnegative and every row must fit the table grid",
            ));
        }
        Ok(())
    }

    /// Set how many grid columns the cell at (``row``, ``col``) spans, as ``Cell.merge`` does: widening takes the
    /// empty cells to its right, a formatted empty cell included (a cell that cannot be taken raises), and narrowing
    /// gives cells back. ``None`` or ``1`` removes the span. Retires the table's rows and cells.
    #[pyo3(signature = (row, col, span))]
    fn set_cell_grid_span(
        &self,
        py: Python<'_>,
        row: isize,
        col: isize,
        span: Option<u32>,
    ) -> PyResult<()> {
        let (row, col) = self.cell_coordinates(py, row, col)?;
        let table_index = self.validate(py)?;
        let current_related = self.current_related(py)?;
        // The same span rewrites the cell's properties alone; another takes
        // cells away or gives them back.
        let same_span = current_related.is_none()
            && self
                .document
                .borrow(py)
                .inner
                .table(table_index)
                .and_then(|table| Some(table.cell(row, col)?.grid_span().unwrap_or(1)))
                == Some(span.unwrap_or(1));
        if same_span && !self.document.borrow(py).inner.tracks_changes() {
            return self.edit(py, |table| table.set_cell_grid_span_checked(row, col, span));
        }
        let mut document = self.document.borrow_mut(py);
        if edit_body_table_in_place(
            py,
            &mut document,
            &current_related,
            "Table.set_cell_grid_span",
            TableRetention::GRID,
            |document| document.set_table_cell_grid_span_in_block(table_index, (row, col), span),
        )?
        .is_some()
        {
            return Ok(());
        }
        let mut candidate = document.inner.clone_for_staging();
        let changed = {
            TableLocation::new(table_index, &current_related.clone())
                .edit(&mut candidate, |table| {
                    let before = table.row(row).map(|row| row.cell_count());
                    table.set_cell_grid_span_checked(row, col, span)?;
                    Ok(table.row(row).map(|row| row.cell_count()) != before)
                })
                .map_err(|error| docx_to_pyerr(py, error))?
        };
        if changed {
            let prepared = document.prepare_word_revision(
                py,
                &candidate,
                "Table.set_cell_grid_span",
                crate::document::WordPublication::Conservative,
            )?;
            document.commit_word_revision(prepared)?;
            document.install_inner(candidate);
        } else {
            document.adopt_property_edit(py, candidate, "Table.set_cell_grid_span")?;
        }
        Ok(())
    }

    /// Set the vertical merge of the cell at (``row``, ``col``): ``"restart"`` starts a merged run, ``"continue"``
    /// continues the one above, ``None`` clears it. The whole merge topology is checked first, and a column left
    /// inconsistent raises. The table, its rows and its cells stay valid.
    #[pyo3(signature = (row, col, merge))]
    fn set_cell_vertical_merge(
        &self,
        py: Python<'_>,
        row: isize,
        col: isize,
        merge: Option<&str>,
    ) -> PyResult<()> {
        let merge = vertical_merge_from_name(merge)?;
        let (row, col) = self.cell_coordinates(py, row, col)?;
        // Word does not track a cell merge (Word check W8).
        self.document
            .borrow(py)
            .inner
            .refuse_under_tracked_changes("Table.set_cell_vertical_merge")
            .map_err(|error| docx_to_pyerr(py, error))?;
        self.edit(py, |table| table.set_cell_vertical_merge(row, col, merge))
    }

    /// Append a row. Under a tracked changes session it is written as inserted (body tables only).
    ///
    /// Each new cell takes the paragraph formatting and the paragraph-mark formatting of the cell it copies, and not
    /// its list numbering.
    fn add_row(&self, py: Python<'_>) -> PyResult<Py<PyRow>> {
        let index = self.validate(py)?;
        let current_related = self.current_related(py)?;
        let mut document = self.document.borrow_mut(py);
        if let Some(row) = edit_body_table_in_place(
            py,
            &mut document,
            &current_related,
            "Table.add_row",
            TableRetention::GRID,
            |document| document.add_table_row_in_block(index),
        )? {
            return self.row_added_in_place(py, document, row);
        }
        let mut candidate = document.inner.clone_for_staging();
        let tracked = candidate.tracks_changes();
        if tracked && current_related.is_some() {
            return Err(docx_to_pyerr(
                py,
                oxoffice_docx::Error::Other(
                    "a row added to a table outside the body is not recorded as a tracked change yet"
                        .to_owned(),
                ),
            ));
        }
        let inserted = match &current_related.clone() {
            None => candidate.add_empty_table_row(index),
            Some(location) => {
                let location = TableLocation::refreshed(&candidate, location)
                    .map_err(|error| docx_to_pyerr(py, error))?;
                candidate.edit_story_table(&location, |table| {
                    let index = table.row_count();
                    table.add_row()?;
                    Ok(index)
                })
            }
        }
        .map_err(|error| docx_to_pyerr(py, error))?;
        // Under a session, the row is written as inserted.
        if tracked {
            candidate
                .mark_body_table_row(index, inserted, false)
                .map_err(|error| docx_to_pyerr(py, error))?;
        }
        let publication = crate::document::WordPublication::TableGrid(
            document
                .table_route(index, &current_related)
                .map_err(|error| docx_to_pyerr(py, error))?,
        );
        let prepared =
            document.prepare_word_revision(py, &candidate, "Table.add_row", publication)?;
        let mut segments =
            followed_path(&document, &self.path, self.owner.as_ref(), &self.related).segs;
        segments.push(PathSeg::Row(inserted));
        let path = document
            .revisions
            .capture_prepared(&prepared.revision, segments)
            .map_err(oxoffice_py_support::revision_to_pyerr)?;
        let result = Py::new(
            py,
            PyRow::new(self.document.clone_ref(py), path, current_related.clone()).bind_prepared(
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

    /// Insert a column before (default) or after grid column ``index``, copying the width and the cell formatting of
    /// that column. The new cells take the paragraph formatting and the paragraph-mark formatting of the cells they
    /// copy, and not their list numbering. A merged cell that spans the boundary grows by one column. ``IndexError``
    /// when ``index`` is not a grid column; the table is unchanged on error. Retires the table's rows and cells.
    #[pyo3(signature = (index, *, before = true))]
    fn insert_column(&self, py: Python<'_>, index: usize, before: bool) -> PyResult<()> {
        let table_index = self.validate(py)?;
        if index >= self.read(py, |table| table.column_count())? {
            return Err(PyIndexError::new_err(
                "column insertion index is out of range",
            ));
        }
        let current_related = self.current_related(py)?;
        let mut document = self.document.borrow_mut(py);
        if edit_body_table_in_place(
            py,
            &mut document,
            &current_related,
            "Table.insert_column",
            TableRetention::GRID,
            |document| document.insert_table_column_in_block(table_index, index, before),
        )?
        .is_some()
        {
            return Ok(());
        }
        let mut candidate = document.inner.clone_for_staging();
        match &current_related.clone() {
            None => candidate.insert_table_column(table_index, index, before),
            Some(location) => {
                let location = TableLocation::refreshed(&candidate, location)
                    .map_err(|error| docx_to_pyerr(py, error))?;
                candidate
                    .edit_story_table(&location, |table| table.insert_column(index, before, None))
            }
        }
        .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = document.prepare_word_revision(
            py,
            &candidate,
            "Table.insert_column",
            crate::document::WordPublication::Conservative,
        )?;
        document.commit_word_revision(prepared)?;
        document.install_inner(candidate);
        Ok(())
    }

    /// Delete grid column ``index`` from every row, narrowing the merged cells that span it; ``DocxError`` when
    /// ``index`` is out of range. Retires the table's rows and cells.
    fn delete_column(&self, py: Python<'_>, index: usize) -> PyResult<()> {
        let table_index = self.validate(py)?;
        let current_related = self.current_related(py)?;
        let mut document = self.document.borrow_mut(py);
        if edit_body_table_in_place(
            py,
            &mut document,
            &current_related,
            "Table.delete_column",
            TableRetention::GRID,
            |document| document.delete_table_column_in_block(table_index, index),
        )?
        .is_some()
        {
            return Ok(());
        }
        let mut candidate = document.inner.clone_for_staging();
        match &current_related.clone() {
            None => candidate.delete_table_column(table_index, index),
            Some(location) => candidate.delete_story_table_column(
                &TableLocation::refreshed(&candidate, location)
                    .map_err(|error| docx_to_pyerr(py, error))?,
                index,
            ),
        }
        .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = document.prepare_word_revision(
            py,
            &candidate,
            "Table.delete_column",
            crate::document::WordPublication::Conservative,
        )?;
        document.commit_word_revision(prepared)?;
        document.install_inner(candidate);
        Ok(())
    }

    /// Copy row ``index`` to ``at`` (after it by default). Under a tracked changes session the copy is written as
    /// inserted (body tables only).
    #[pyo3(signature = (index, at = None))]
    fn clone_row(&self, py: Python<'_>, index: isize, at: Option<usize>) -> PyResult<Py<PyRow>> {
        let table_index = self.validate(py)?;
        let result = {
            let current_related = self.current_related(py)?;
            let mut document = self.document.borrow_mut(py);
            let row_count = TableLocation::new(table_index, &current_related.clone())
                .read(&document.inner, |table| table.row_count())
                .map_err(|error| docx_to_pyerr(py, error))?;
            let source = normalize_index(index, row_count, "row")?;
            let insert_at = at.unwrap_or(source + 1);
            if insert_at > row_count {
                return Err(PyIndexError::new_err("row insertion index out of range"));
            }
            if let Some(row) = edit_body_table_in_place(
                py,
                &mut document,
                &current_related,
                "Table.clone_row",
                TableRetention::GRID,
                |document| document.clone_table_row_in_block(table_index, source, insert_at),
            )? {
                return self.row_added_in_place(py, document, row);
            }
            let mut candidate = document.inner.clone_for_staging();
            let tracked = candidate.tracks_changes();
            if tracked && current_related.is_some() {
                return Err(docx_to_pyerr(
                    py,
                    oxoffice_docx::Error::Other(
                        "a row copied in a table outside the body is not recorded as a tracked change yet"
                            .to_owned(),
                    ),
                ));
            }
            let inserted = match &current_related.clone() {
                Some(location) => {
                    let location = TableLocation::refreshed(&candidate, location)
                        .map_err(|error| docx_to_pyerr(py, error))?;
                    candidate.clone_story_table_row(&location, source, insert_at)
                }
                None => candidate.clone_table_row(table_index, source, insert_at),
            }
            .map_err(|error| docx_to_pyerr(py, error))?;
            // Under a session, the copy is written as inserted.
            if tracked {
                candidate
                    .mark_body_table_row(table_index, inserted, false)
                    .map_err(|error| docx_to_pyerr(py, error))?;
            }
            let prepared = document.prepare_word_revision(
                py,
                &candidate,
                "Table.clone_row",
                crate::document::WordPublication::Conservative,
            )?;
            let mut segments =
                followed_path(&document, &self.path, self.owner.as_ref(), &self.related).segs;
            segments.push(PathSeg::Row(inserted));
            let path = document
                .revisions
                .capture_prepared(&prepared.revision, segments)
                .map_err(oxoffice_py_support::revision_to_pyerr)?;
            let result = Py::new(
                py,
                PyRow::new(self.document.clone_ref(py), path, current_related.clone())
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

    /// Remove row ``index``; a comment inside the row goes with it. Under a tracked changes session the row stays,
    /// written as removed, and still counts in ``rows`` until the revisions are resolved (body tables only; a row
    /// holding a revision is refused).
    fn remove_row(&self, py: Python<'_>, index: isize) -> PyResult<()> {
        let table_index = self.validate(py)?;
        let current_related = self.current_related(py)?;
        let mut document = self.document.borrow_mut(py);
        let row_count = TableLocation::new(table_index, &current_related.clone())
            .read(&document.inner, |table| table.row_count())
            .map_err(|error| docx_to_pyerr(py, error))?;
        let row_index = normalize_index(index, row_count, "row")?;
        if edit_body_table_in_place(
            py,
            &mut document,
            &current_related,
            "Table.remove_row",
            TableRetention::GRID,
            |document| document.remove_table_row_in_block(table_index, row_index),
        )?
        .is_some()
        {
            return Ok(());
        }
        let mut candidate = document.inner.clone_for_staging();
        // Under a session, the row stays, written as removed.
        if candidate.tracks_changes() {
            if current_related.is_some() {
                return Err(docx_to_pyerr(
                    py,
                    oxoffice_docx::Error::Other(
                        "a row removed from a table outside the body is not recorded as a tracked change yet"
                            .to_owned(),
                    ),
                ));
            }
            candidate
                .mark_body_table_row(table_index, row_index, true)
                .map_err(|error| docx_to_pyerr(py, error))?;
            let publication = crate::document::WordPublication::TableGrid(
                document
                    .table_route(table_index, &current_related)
                    .map_err(|error| docx_to_pyerr(py, error))?,
            );
            let prepared =
                document.prepare_word_revision(py, &candidate, "Table.remove_row", publication)?;
            document.commit_word_revision(prepared)?;
            document.install_inner(candidate);
            return Ok(());
        }
        match &current_related.clone() {
            Some(location) => {
                let location = TableLocation::refreshed(&candidate, location)
                    .map_err(|error| docx_to_pyerr(py, error))?;
                candidate.remove_story_table_row(&location, row_index)
            }
            None => candidate.remove_table_row(table_index, row_index),
        }
        .map_err(|error| docx_to_pyerr(py, error))?;
        // A removed row takes the notes only it referenced. The table-grid
        // route keeps note handles by position, so once a note goes every
        // handle is checked again.
        let note_count = |doc: &oxoffice_docx::Document| {
            doc.stories().map(|stories| {
                stories
                    .iter()
                    .filter(|story| {
                        matches!(
                            story.kind(),
                            oxoffice_docx::StoryKind::Footnote | oxoffice_docx::StoryKind::Endnote
                        )
                    })
                    .count()
            })
        };
        let notes_kept = note_count(&document.inner).map_err(|error| docx_to_pyerr(py, error))?
            == note_count(&candidate).map_err(|error| docx_to_pyerr(py, error))?;
        let publication = if notes_kept {
            crate::document::WordPublication::TableGrid(
                document
                    .table_route(table_index, &current_related)
                    .map_err(|error| docx_to_pyerr(py, error))?,
            )
        } else {
            crate::document::WordPublication::Conservative
        };
        let prepared =
            document.prepare_word_revision(py, &candidate, "Table.remove_row", publication)?;
        document.commit_word_revision(prepared)?;
        document.install_inner(candidate);
        Ok(())
    }
}

/// The rows of a ``Table``, a sequence of ``Row`` indexed from 0 (negative from the end).
#[pyclass(name = "RowCollection")]
pub struct PyRowCollection {
    document: Py<PyDocument>,
    table_path: ContentPath,
    related: Option<oxoffice_docx::ContentLocation>,
    table_owner: Option<oxoffice_py_support::RevisionState>,
    furniture_scope: Option<oxoffice_py_support::RevisionState>,
}

impl PyRowCollection {
    fn new(
        document: Py<PyDocument>,
        table_path: ContentPath,
        related: Option<oxoffice_docx::ContentLocation>,
        table_owner: Option<oxoffice_py_support::RevisionState>,
        furniture_scope: Option<oxoffice_py_support::RevisionState>,
    ) -> Self {
        Self {
            document,
            table_path,
            related,
            table_owner,
            furniture_scope,
        }
    }
    fn current_related(&self, py: Python<'_>) -> PyResult<Option<oxoffice_docx::ContentLocation>> {
        self.table_path
            .validate_scopes(
                &self.document.borrow(py).revisions,
                "table grid view",
                "Re-fetch it from its current physical table.",
            )
            .map_err(|error| stale_to_pyerr(py, error))?;
        if let (Some(owner), Some(_)) = (&self.table_owner, &self.related) {
            let document = self.document.borrow(py);
            return document
                .indexed_table_owner_location(owner)
                .map(Ok)
                .unwrap_or_else(|| document.current_table_owner(owner))
                .map(Some);
        }
        Ok(self.related.clone())
    }

    fn validate(&self, py: Python<'_>) -> PyResult<usize> {
        let document = self.document.borrow(py);
        self.table_path
            .validate_scopes(
                &document.revisions,
                "row collection",
                "Re-fetch it with table.rows.",
            )
            .map_err(|error| stale_to_pyerr(py, error))?;
        table_index(&followed_path(
            &document,
            &self.table_path,
            self.table_owner.as_ref(),
            &self.related,
        ))
    }
    fn len(&self, py: Python<'_>) -> PyResult<usize> {
        let index = self.validate(py)?;
        if let Some(owner) = &self.table_owner
            && let Some(rows) = self.document.borrow(py).cached_table_rows(owner)
        {
            return Ok(rows.len());
        }
        TableLocation::new(index, &self.current_related(py)?)
            .read(&self.document.borrow(py).inner, |table| table.row_count())
            .map_err(|error| docx_to_pyerr(py, error))
    }
    fn item(&self, py: Python<'_>, index: usize) -> PyResult<Py<PyRow>> {
        self.validate(py)?;
        let mut segments = followed_path(
            &self.document.borrow(py),
            &self.table_path,
            self.table_owner.as_ref(),
            &self.related,
        )
        .segs;
        segments.push(PathSeg::Row(index));
        let mut path = self.table_path.clone();
        path.segs = segments;
        Py::new(
            py,
            PyRow::new(self.document.clone_ref(py), path, self.current_related(py)?)
                .bind_current(py, self.furniture_scope.clone())?,
        )
    }
}

#[pymethods]
impl PyRowCollection {
    fn __len__(&self, py: Python<'_>) -> PyResult<usize> {
        self.len(py)
    }
    fn __getitem__(&self, py: Python<'_>, key: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        let len = self.len(py)?;
        if let Ok(index) = key.extract::<isize>() {
            return Ok(self
                .item(py, normalize_index(index, len, "row")?)?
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
            "row indices must be integers or slices",
        ))
    }
    fn __iter__(&self, py: Python<'_>) -> PyResult<Py<PyRowIterator>> {
        self.validate(py)?;
        Py::new(
            py,
            PyRowIterator {
                document: self.document.clone_ref(py),
                table_path: self.table_path.clone(),
                related: self.current_related(py)?,
                table_owner: self.table_owner.clone(),
                furniture_scope: self.furniture_scope.clone(),
                index: 0,
            },
        )
    }
}

#[pyclass]
struct PyRowIterator {
    document: Py<PyDocument>,
    table_path: ContentPath,
    index: usize,
    related: Option<oxoffice_docx::ContentLocation>,
    table_owner: Option<oxoffice_py_support::RevisionState>,
    furniture_scope: Option<oxoffice_py_support::RevisionState>,
}

#[pymethods]
impl PyRowIterator {
    fn __iter__(slf: Py<Self>) -> Py<Self> {
        slf
    }

    fn __next__(&mut self, py: Python<'_>) -> PyResult<Option<Py<PyRow>>> {
        let collection = PyRowCollection::new(
            self.document.clone_ref(py),
            self.table_path.clone(),
            self.related.clone(),
            self.table_owner.clone(),
            self.furniture_scope.clone(),
        );
        if self.index >= collection.len(py)? {
            return Ok(None);
        }
        let index = self.index;
        self.index += 1;
        collection.item(py, index).map(Some)
    }
}

/// One row of a ``Table``, reached from ``Table.rows``. A live handle: it raises ``StaleElementError`` once an edit
/// has retired it.
#[pyclass(name = "Row")]
pub struct PyRow {
    document: Py<PyDocument>,
    path: ContentPath,
    related: Option<oxoffice_docx::ContentLocation>,
    table_owner: Option<oxoffice_py_support::RevisionState>,
    furniture_scope: Option<oxoffice_py_support::RevisionState>,
}

impl PyRow {
    fn new(
        document: Py<PyDocument>,
        path: ContentPath,
        related: Option<oxoffice_docx::ContentLocation>,
    ) -> Self {
        Self {
            document,
            path,
            related,
            table_owner: None,
            furniture_scope: None,
        }
    }
    fn bind_current(
        mut self,
        py: Python<'_>,
        furniture_scope: Option<oxoffice_py_support::RevisionState>,
    ) -> PyResult<Self> {
        self.furniture_scope = furniture_scope;
        let index = table_index(&self.path)?;
        {
            let document = self.document.borrow(py);
            match document
                .indexed_table_location(index, &self.related, None)
                .map(Ok)
                .unwrap_or_else(|| TableLocation::new(index, &self.related).native(&document.inner))
            {
                Ok(location) => {
                    let (path, owner) = document.capture_owner(
                        &crate::document::WordOwnerLocation::Table(location),
                        self.path.segs.clone(),
                        crate::document::WordView::Grid,
                        self.furniture_scope.as_ref(),
                    )?;
                    self.path = path;
                    self.table_owner = Some(owner);
                }
                Err(_) => {
                    self.path = document.capture_snapshot(self.path.segs.clone())?;
                }
            }
        }
        Ok(self)
    }

    fn bind_prepared(
        mut self,
        py: Python<'_>,
        document: &PyDocument,
        prepared: &crate::document::PreparedWordRevision,
        candidate: &oxoffice_docx::Document,
        furniture_scope: Option<oxoffice_py_support::RevisionState>,
    ) -> PyResult<Self> {
        self.furniture_scope =
            document.prepared_furniture_scope(prepared, furniture_scope.as_ref())?;
        let location = prepared_table_location(
            py,
            document,
            prepared,
            candidate,
            table_index(&self.path)?,
            &self.related,
        )?;
        let (path, owner) = document.capture_prepared_owner(
            prepared,
            &crate::document::WordOwnerLocation::Table(location),
            self.path.segs.clone(),
            crate::document::WordView::Grid,
            self.furniture_scope.as_ref(),
        )?;
        self.path = path;
        self.table_owner = Some(owner);
        Ok(self)
    }

    fn current_related(&self, py: Python<'_>) -> PyResult<Option<oxoffice_docx::ContentLocation>> {
        self.path
            .validate_scopes(
                &self.document.borrow(py).revisions,
                "table grid view",
                "Re-fetch it from its current physical table.",
            )
            .map_err(|error| stale_to_pyerr(py, error))?;
        if let (Some(owner), Some(_)) = (&self.table_owner, &self.related) {
            let document = self.document.borrow(py);
            return document
                .indexed_table_owner_location(owner)
                .map(Ok)
                .unwrap_or_else(|| document.current_table_owner(owner))
                .map(Some);
        }
        Ok(self.related.clone())
    }

    fn validate(&self, py: Python<'_>) -> PyResult<(usize, usize)> {
        let document = self.document.borrow(py);
        self.path
            .validate_scopes(
                &document.revisions,
                "row",
                "Re-fetch it with table.rows[i].",
            )
            .map_err(|error| stale_to_pyerr(py, error))?;
        let path = followed_path(
            &document,
            &self.path,
            self.table_owner.as_ref(),
            &self.related,
        );
        Ok((table_index(&path)?, row_index(&path)?))
    }

    fn read<T>(
        &self,
        py: Python<'_>,
        read: impl FnOnce(oxoffice_docx::RowRef<'_>) -> T,
    ) -> PyResult<T> {
        let (table, row) = self.validate(py)?;
        TableLocation::new(table, &self.current_related(py)?)
            .read(&self.document.borrow(py).inner, |table| {
                let row = table
                    .row(row)
                    .ok_or_else(|| PyIndexError::new_err("row index out of range"))?;
                Ok(read(row))
            })
            .map_err(|error| docx_to_pyerr(py, error))?
    }

    /// Apply one checked native row edit that moves no content, so live
    /// handles stay valid: in place in a body table, from a candidate
    /// document elsewhere.
    fn edit(
        &self,
        py: Python<'_>,
        edit: impl Fn(&mut oxoffice_docx::Row<'_>) -> oxoffice_docx::Result<()>,
    ) -> PyResult<()> {
        let (table, row) = self.validate(py)?;
        let current_related = self.current_related(py)?;
        let mut document = self.document.borrow_mut(py);
        if current_related.is_none()
            && document
                .inner
                .edit_table_row_properties_in_place(table, row, &edit)
                .map_err(|error| docx_to_pyerr(py, error))?
                .is_some()
        {
            if let Some(slot) = document.inner.content_index_of_table(table) {
                document.follow_table_property_edit(
                    slot,
                    crate::document::TablePropertyScope::Row(row),
                );
            }
            #[cfg(debug_assertions)]
            document.assert_word_inventory_rebuilds(false);
            return Ok(());
        }
        let mut candidate = document.inner.clone_for_staging();
        TableLocation::new(table, &current_related.clone())
            .edit(&mut candidate, |table| {
                let mut row = table.row(row).ok_or_else(|| {
                    oxoffice_docx::Error::Other("row index out of range".to_owned())
                })?;
                edit(&mut row)
            })
            .map_err(|error| docx_to_pyerr(py, error))?;
        document.adopt_property_edit(py, candidate, "Row property edit")?;
        Ok(())
    }
}

#[pymethods]
impl PyRow {
    /// The cells of the row, a sequence of ``Cell``. A merged cell appears once, so the row can have fewer cells than
    /// ``Table.column_count``: use ``cells[-1]`` for the last column.
    #[getter]
    fn cells(&self, py: Python<'_>) -> PyResult<Py<PyCellCollection>> {
        self.validate(py)?;
        Py::new(
            py,
            PyCellCollection::new(
                self.document.clone_ref(py),
                self.path.clone(),
                self.current_related(py)?,
                self.table_owner.clone(),
                self.furniture_scope.clone(),
            ),
        )
    }

    /// The row height as a ``Length`` (EMU), or ``None`` when the row sets none. Read ``height_rule`` for whether it
    /// is exact or a minimum.
    #[getter]
    fn height(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.read(py, |row| row.height())?
            .map(|height| length_object(py, row_height_parts(height).0))
            .transpose()
    }

    // An exact height keeps its rule. Any other row gets a minimum height,
    // including one whose w:trHeight has an auto rule or no value, which the
    // native reader reports as no height.
    #[setter]
    fn set_height(&self, py: Python<'_>, value: &Bound<'_, PyAny>) -> PyResult<()> {
        let value = required_length(value, "Row.height", LengthUnit::Twips)?;
        let exact = self
            .read(py, |row| row.height())?
            .is_some_and(|height| row_height_parts(height).1);
        let height = row_height(oxoffice_docx::Length::emu(value), exact);
        self.edit(py, |row| row.set_height_checked(height))
    }

    /// How ``height`` applies, as a ``WD_ROW_HEIGHT_RULE`` member: ``EXACTLY`` or ``AT_LEAST``. ``None`` when the row
    /// sets no height.
    #[getter]
    fn height_rule(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.read(py, |row| row.height())?
            .map(|height| {
                let exact = row_height_parts(height).1;
                enum_object(py, "WD_ROW_HEIGHT_RULE", if exact { 2 } else { 1 })
            })
            .transpose()
    }

    #[setter]
    fn set_height_rule(&self, py: Python<'_>, value: i32) -> PyResult<()> {
        let exact = row_height_rule_is_exact(value)?;
        let length = self
            .read(py, |row| row.height())?
            .map(|height| row_height_parts(height).0)
            .ok_or_else(|| {
                PyValueError::new_err(
                    "row has no height for the rule to apply to, set height first",
                )
            })?;
        self.edit(py, |row| row.set_height_checked(row_height(length, exact)))
    }

    /// Whether the row is kept on one page instead of splitting across a page break. ``None`` when the row does not
    /// say. Assign a ``bool``.
    #[getter]
    fn cant_split(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        self.read(py, |row| row.cant_split_value())
    }

    #[setter]
    fn set_cant_split(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.edit(py, |row| {
            row.set_cant_split_value(value);
            Ok(())
        })
    }

    /// Whether the row repeats at the top of each page (a table header row). ``None`` when the row does not say;
    /// ``False`` when it says no. Assign a ``bool``.
    #[getter]
    fn is_header(&self, py: Python<'_>) -> PyResult<Option<bool>> {
        self.read(py, |row| row.header_value())
    }

    #[setter]
    fn set_is_header(&self, py: Python<'_>, value: Option<bool>) -> PyResult<()> {
        self.edit(py, |row| {
            row.set_header_value(value);
            Ok(())
        })
    }
}

/// The cells of a ``Row``, a sequence indexed from 0. A merged cell appears once.
#[pyclass(name = "CellCollection")]
pub struct PyCellCollection {
    document: Py<PyDocument>,
    row_path: ContentPath,
    related: Option<oxoffice_docx::ContentLocation>,
    table_owner: Option<oxoffice_py_support::RevisionState>,
    furniture_scope: Option<oxoffice_py_support::RevisionState>,
}

impl PyCellCollection {
    fn new(
        document: Py<PyDocument>,
        row_path: ContentPath,
        related: Option<oxoffice_docx::ContentLocation>,
        table_owner: Option<oxoffice_py_support::RevisionState>,
        furniture_scope: Option<oxoffice_py_support::RevisionState>,
    ) -> Self {
        Self {
            document,
            row_path,
            related,
            table_owner,
            furniture_scope,
        }
    }
    fn current_related(&self, py: Python<'_>) -> PyResult<Option<oxoffice_docx::ContentLocation>> {
        self.row_path
            .validate_scopes(
                &self.document.borrow(py).revisions,
                "table grid view",
                "Re-fetch it from its current physical table.",
            )
            .map_err(|error| stale_to_pyerr(py, error))?;
        if let (Some(owner), Some(_)) = (&self.table_owner, &self.related) {
            let document = self.document.borrow(py);
            return document
                .indexed_table_owner_location(owner)
                .map(Ok)
                .unwrap_or_else(|| document.current_table_owner(owner))
                .map(Some);
        }
        Ok(self.related.clone())
    }

    fn validate(&self, py: Python<'_>) -> PyResult<(usize, usize)> {
        let document = self.document.borrow(py);
        self.row_path
            .validate_scopes(
                &document.revisions,
                "cell collection",
                "Re-fetch it with row.cells.",
            )
            .map_err(|error| stale_to_pyerr(py, error))?;
        let path = followed_path(
            &document,
            &self.row_path,
            self.table_owner.as_ref(),
            &self.related,
        );
        Ok((table_index(&path)?, row_index(&path)?))
    }
    fn len(&self, py: Python<'_>) -> PyResult<usize> {
        let (table, row) = self.validate(py)?;
        if let Some(owner) = &self.table_owner
            && let Some(rows) = self.document.borrow(py).cached_table_rows(owner)
        {
            return rows
                .get(row)
                .map(Vec::len)
                .ok_or_else(|| PyIndexError::new_err("row index out of range"));
        }
        TableLocation::new(table, &self.current_related(py)?)
            .read(&self.document.borrow(py).inner, |table| {
                table.row(row).map(|row| row.cell_count())
            })
            .map_err(|error| docx_to_pyerr(py, error))?
            .ok_or_else(|| PyIndexError::new_err("row index out of range"))
    }
    fn item(&self, py: Python<'_>, index: usize) -> PyResult<Py<PyCell>> {
        self.validate(py)?;
        let mut segments = followed_path(
            &self.document.borrow(py),
            &self.row_path,
            self.table_owner.as_ref(),
            &self.related,
        )
        .segs;
        segments.push(PathSeg::Cell(index));
        let mut path = self.row_path.clone();
        path.segs = segments;
        Py::new(
            py,
            PyCell::new(self.document.clone_ref(py), path, self.current_related(py)?)
                .bind_current(py, self.furniture_scope.clone())?,
        )
    }
}

#[pymethods]
impl PyCellCollection {
    fn __len__(&self, py: Python<'_>) -> PyResult<usize> {
        self.len(py)
    }
    fn __getitem__(&self, py: Python<'_>, key: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        let len = self.len(py)?;
        if let Ok(index) = key.extract::<isize>() {
            return Ok(self
                .item(py, normalize_index(index, len, "cell")?)?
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
            "cell indices must be integers or slices",
        ))
    }
    fn __iter__(&self, py: Python<'_>) -> PyResult<Py<PyCellIterator>> {
        self.validate(py)?;
        Py::new(
            py,
            PyCellIterator {
                document: self.document.clone_ref(py),
                row_path: self.row_path.clone(),
                related: self.current_related(py)?,
                table_owner: self.table_owner.clone(),
                furniture_scope: self.furniture_scope.clone(),
                index: 0,
            },
        )
    }
}

#[pyclass]
struct PyCellIterator {
    document: Py<PyDocument>,
    row_path: ContentPath,
    index: usize,
    related: Option<oxoffice_docx::ContentLocation>,
    table_owner: Option<oxoffice_py_support::RevisionState>,
    furniture_scope: Option<oxoffice_py_support::RevisionState>,
}

#[pymethods]
impl PyCellIterator {
    fn __iter__(slf: Py<Self>) -> Py<Self> {
        slf
    }

    fn __next__(&mut self, py: Python<'_>) -> PyResult<Option<Py<PyCell>>> {
        let collection = PyCellCollection::new(
            self.document.clone_ref(py),
            self.row_path.clone(),
            self.related.clone(),
            self.table_owner.clone(),
            self.furniture_scope.clone(),
        );
        if self.index >= collection.len(py)? {
            return Ok(None);
        }
        let index = self.index;
        self.index += 1;
        collection.item(py, index).map(Some)
    }
}

/// One cell of a ``Table``, reached from ``Table.cell(row, col)`` or ``Row.cells``. A live handle: it raises
/// ``StaleElementError`` once an edit has retired it, so re-fetch it from the table after a structural edit.
#[pyclass(name = "Cell")]
pub struct PyCell {
    document: Py<PyDocument>,
    path: ContentPath,
    related: Option<oxoffice_docx::ContentLocation>,
    owner: Option<oxoffice_py_support::RevisionState>,
    furniture_scope: Option<oxoffice_py_support::RevisionState>,
}

impl PyCell {
    fn physical_story(
        &self,
        py: Python<'_>,
        document: &oxoffice_docx::Document,
        related: &Option<oxoffice_docx::ContentLocation>,
        table: usize,
        row: usize,
        cell: usize,
    ) -> PyResult<oxoffice_docx::StoryId> {
        let location = TableLocation::new(table, related)
            .native(document)
            .map_err(|error| docx_to_pyerr(py, error))?;
        document
            .story_table_cell(&location, row, cell)
            .map_err(|error| docx_to_pyerr(py, error))
    }

    fn new(
        document: Py<PyDocument>,
        path: ContentPath,
        related: Option<oxoffice_docx::ContentLocation>,
    ) -> Self {
        Self {
            document,
            path,
            related,
            owner: None,
            furniture_scope: None,
        }
    }
    fn bind_current(
        mut self,
        py: Python<'_>,
        furniture_scope: Option<oxoffice_py_support::RevisionState>,
    ) -> PyResult<Self> {
        self.furniture_scope = furniture_scope;
        let table = table_index(&self.path)?;
        let row = row_index(&self.path)?;
        let cell = cell_index(&self.path)?;
        {
            let document = self.document.borrow(py);
            match document
                .indexed_table_location(table, &self.related, None)
                .map(Ok)
                .unwrap_or_else(|| TableLocation::new(table, &self.related).native(&document.inner))
            {
                Ok(table) => {
                    let location = match document.indexed_cell_location(&table, row, cell) {
                        Some(location) => location,
                        None => {
                            // An inventory's body story has no fingerprint.
                            let native = TableLocation::Related(table.clone())
                                .native(&document.inner)
                                .map_err(|error| docx_to_pyerr(py, error))?;
                            let story = document
                                .inner
                                .story_table_cell(&native, row, cell)
                                .map_err(|error| docx_to_pyerr(py, error))?;
                            crate::document::WordOwnerLocation::Cell {
                                table,
                                row,
                                cell,
                                story,
                            }
                        }
                    };
                    let (path, owner) = document.capture_owner(
                        &location,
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

    fn current_related(&self, py: Python<'_>) -> PyResult<Option<oxoffice_docx::ContentLocation>> {
        self.path
            .validate_scopes(
                &self.document.borrow(py).revisions,
                "cell",
                "Re-fetch it from its current physical owner.",
            )
            .map_err(|error| stale_to_pyerr(py, error))?;
        if let (Some(owner), Some(_)) = (&self.owner, &self.related) {
            let document = self.document.borrow(py);
            if let Some(table) = document.indexed_cell_parent_location(owner) {
                return Ok(Some(table));
            }
            return document
                .current_cell_owner(owner)
                .map(|(table, _, _)| Some(table));
        }
        Ok(self.related.clone())
    }

    fn validate(&self, py: Python<'_>) -> PyResult<(usize, usize, usize)> {
        let document = self.document.borrow(py);
        self.path
            .validate_scopes(
                &document.revisions,
                "cell",
                "Re-fetch it with row.cells[i].",
            )
            .map_err(|error| stale_to_pyerr(py, error))?;
        let path = followed_path(&document, &self.path, self.owner.as_ref(), &self.related);
        Ok((table_index(&path)?, row_index(&path)?, cell_index(&path)?))
    }

    fn read<T>(
        &self,
        py: Python<'_>,
        read: impl FnOnce(oxoffice_docx::CellRef<'_>) -> T,
    ) -> PyResult<T> {
        let (table, row, cell) = self.validate(py)?;
        TableLocation::new(table, &self.current_related(py)?)
            .read(&self.document.borrow(py).inner, |table| {
                let cell = table
                    .cell(row, cell)
                    .ok_or_else(|| PyIndexError::new_err("cell index out of range"))?;
                Ok(read(cell))
            })
            .map_err(|error| docx_to_pyerr(py, error))?
    }

    /// Apply one checked native cell edit that moves no content, so live
    /// handles stay valid.
    fn edit(
        &self,
        py: Python<'_>,
        edit: impl Fn(&mut oxoffice_docx::Cell<'_>) -> oxoffice_docx::Result<()>,
    ) -> PyResult<()> {
        let (table, row, cell) = self.validate(py)?;
        let current_related = self.current_related(py)?;
        let mut document = self.document.borrow_mut(py);
        if let Some(owner) = &self.owner
            && let Some((slot, ordinal, row, cell)) = document.local_cell_route(owner)
            && let Some(candidate) = document
                .inner
                .direct_body_table_cell_candidate(slot, row, cell, &edit)
                .map_err(|error| docx_to_pyerr(py, error))?
            && document.apply_local_cell_edit(
                py,
                slot,
                ordinal,
                row,
                cell,
                candidate,
                "Cell property edit",
                None,
            )?
        {
            return Ok(());
        }
        if current_related.is_none()
            && document
                .inner
                .edit_table_cell_properties_in_place(table, row, cell, &edit)
                .map_err(|error| docx_to_pyerr(py, error))?
                .is_some()
        {
            #[cfg(debug_assertions)]
            document.assert_word_inventory_rebuilds(false);
            return Ok(());
        }
        let mut candidate = document.inner.clone_for_staging();
        TableLocation::new(table, &current_related.clone())
            .edit(&mut candidate, |table| {
                let mut cell = table.cell(row, cell).ok_or_else(|| {
                    oxoffice_docx::Error::Other("cell index out of range".to_owned())
                })?;
                edit(&mut cell)
            })
            .map_err(|error| docx_to_pyerr(py, error))?;
        document.adopt_property_edit(py, candidate, "Cell property edit")?;
        Ok(())
    }
}

#[pymethods]
impl PyCell {
    /// This cell itself, for python-docx code that reads ``.element``.
    #[getter]
    fn element<'py>(slf: &Bound<'py, Self>) -> Bound<'py, Self> {
        slf.clone()
    }

    /// The ``w:tc`` element of the cell as an XML string, with the namespace declarations it needs.
    #[getter]
    fn xml(&self, py: Python<'_>) -> PyResult<String> {
        let (table, row, column) = self.validate(py)?;
        let document = self.document.borrow(py);
        let owner = self
            .owner
            .as_ref()
            .ok_or_else(|| PyValueError::new_err("cell XML owner route is unsupported"))?;
        let current = || -> PyResult<Vec<u8>> {
            let (location, row, cell) = document.current_cell_owner(owner)?;
            let location = document.refreshed_owner(&location, "table")?;
            document
                .inner
                .cell_element_xml(&location, row, cell)
                .map_err(|error| docx_to_pyerr(py, error))
        };
        // A cell of a direct body table serializes with that table alone, one
        // of a table of a block content control with its control cut down to
        // the table.
        let direct = document
            .direct_body_cell_slot(owner)
            .and_then(|(slot, row, cell)| {
                document
                    .inner
                    .direct_body_cell_xml(slot, row, cell)
                    .ok()
                    .flatten()
            });
        let nested = || {
            let (location, ..) = document.current_cell_owner(owner).ok()?;
            (location.story().kind() == oxoffice_docx::StoryKind::Body)
                .then(|| {
                    document
                        .inner
                        .control_cell_xml(table, row, column)
                        .ok()
                        .flatten()
                })
                .flatten()
        };
        let bytes = match direct.or_else(nested) {
            Some(bytes) => {
                #[cfg(debug_assertions)]
                crate::document::assert_direct_read(&bytes, current, "cell");
                bytes
            }
            None => current()?,
        };
        String::from_utf8(bytes).map_err(|error| PyValueError::new_err(error.to_string()))
    }

    /// Replace this cell's XML with ``xml``, a ``w:tc`` element. The ``Cell`` stays valid; the paragraphs and tables
    /// read from it before the call are retired. Raises ``XmlError`` (also a ``ValueError``) for XML that is not well
    /// formed. A cell left without a paragraph gets an empty one; the other refusals are those of
    /// ``Paragraph.replace_xml``.
    fn replace_xml(&self, py: Python<'_>, xml: &str) -> PyResult<()> {
        let (table, row, cell) = self.validate(py)?;
        let current_related = self.current_related(py)?;
        let mut document = self.document.borrow_mut(py);
        if self.owner.is_some()
            && edit_body_table_in_place(
                py,
                &mut document,
                &current_related,
                "Cell.replace_xml",
                TableRetention::cell_content(row, cell),
                |document| document.replace_cell_xml_in_block(table, (row, cell), xml),
            )?
            .is_some()
        {
            return Ok(());
        }
        let owner = self
            .owner
            .as_ref()
            .ok_or_else(|| PyValueError::new_err("cell XML owner route is unsupported"))?;
        let (location, row, cell) = document.current_cell_owner(owner)?;
        let location = document.refreshed_owner(&location, "table")?;
        let story = document
            .inner
            .story_table_cell(&location, row, cell)
            .map_err(|error| docx_to_pyerr(py, error))?;
        let mut candidate = document.inner.clone_for_staging();
        candidate
            .replace_cell_xml(&location, row, cell, xml)
            .map_err(|error| docx_to_pyerr(py, error))?;
        document.publish_owner_candidate(
            py,
            candidate,
            "Cell.replace_xml",
            crate::document::WordPublication::ElementXml(
                crate::document::WordOwnerLocation::Cell {
                    table: location,
                    row,
                    cell,
                    story,
                },
            ),
        )
    }

    /// Add an inline picture at the end of the cell, in a new paragraph, and return it as a ``Picture``. ``data`` is
    /// the bytes, a path or a binary stream of the image; ``width`` and ``height`` are lengths in EMU, both or
    /// neither (neither uses the image's own size). ``options`` is a ``PictureOptions``.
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
        let (table, row, cell) = self.validate(py)?;
        let (data, filename) = crate::document::picture_input(data, filename)?;
        let width =
            crate::length_argument(width, "Cell.add_picture(width)", crate::LengthUnit::Emu)?
                .map(oxoffice_docx::Length::emu);
        let height =
            crate::length_argument(height, "Cell.add_picture(height)", crate::LengthUnit::Emu)?
                .map(oxoffice_docx::Length::emu);
        let current_related = self.current_related(py)?;
        let mut document = self.document.borrow_mut(py);
        let options = options.map(|options| options.inner.clone());
        if current_related.is_none() {
            document.ensure_word_authority(py)?;
        }
        if let Some(story) = document.body_cell_story(&current_related, table, row, cell)
            && let Some(picture) = edit_body_table_in_place(
                py,
                &mut document,
                &current_related,
                "Cell.add_picture",
                TableRetention::cell_content(row, cell),
                |document| {
                    document.insert_cell_picture_in_block(
                        table,
                        (row, cell),
                        &story,
                        &data,
                        &filename,
                        width,
                        height,
                        options.clone(),
                    )
                },
            )?
        {
            return Py::new(
                py,
                crate::document::PyPicture {
                    inner: picture,
                    binding: document.capture_snapshot(smallvec![])?,
                },
            );
        }
        let direct = current_related
            .is_none()
            .then(|| document.inner.content_index_of_table(table))
            .flatten();
        let story = if let Some(slot) = direct {
            document
                .inner
                .direct_body_cell_story(slot, row, cell)
                .map_err(|error| docx_to_pyerr(py, error))?
                .ok_or_else(|| {
                    docx_to_pyerr(
                        py,
                        oxoffice_docx::Error::Other(
                            "table has no checked physical source owner".into(),
                        ),
                    )
                })?
        } else {
            self.physical_story(py, &document.inner, &current_related, table, row, cell)?
        };
        let candidate = document.inner.clone_for_staging();
        let (candidate, location, pictures) = candidate
            .insert_picture_to_story_with_options_and_inventory_owned(
                &story, None, &data, &filename, width, height, options,
            )
            .map_err(|error| docx_to_pyerr(py, error))?;
        let picture = pictures
            .into_iter()
            .find(|p| p.location == location)
            .ok_or_else(|| PyIndexError::new_err("inserted cell picture was not inventoried"))?;
        let prepared = document.prepare_word_revision(
            py,
            &candidate,
            "Cell.add_picture",
            crate::document::WordPublication::Conservative,
        )?;
        let result = Py::new(
            py,
            crate::document::PyPicture {
                inner: picture,
                binding: document
                    .revisions
                    .capture_prepared(&prepared.revision, smallvec![])
                    .map_err(revision_to_pyerr)?,
            },
        )?;
        document.commit_word_revision(prepared)?;
        document.install_inner(candidate);
        Ok(result)
    }

    /// Replace literal text in this cell and its supported nested descendants. Returns the number of replacements.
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
        let (table, row, cell) = self.validate(py)?;
        let current_related = self.current_related(py)?;
        if let Some(replaced) = edit_body_table_in_place(
            py,
            &mut self.document.borrow_mut(py),
            &current_related,
            "Cell.replace_text",
            TableRetention::cell_content(row, cell),
            |document| document.replace_cell_text_in_block(table, (row, cell), old, new, expect),
        )? {
            return replaced
                .map_err(|mismatch| crate::replacement_count_to_pyerr(py, &mismatch, false));
        }
        let related = match &current_related {
            Some(location) => {
                let document = self.document.borrow(py);
                let location = TableLocation::refreshed(&document.inner, location)
                    .map_err(|error| docx_to_pyerr(py, error))?;
                Some(
                    document
                        .inner
                        .story_table_cell(&location, row, cell)
                        .map_err(|error| docx_to_pyerr(py, error))?,
                )
            }
            None => None,
        };
        self.document
            .borrow_mut(py)
            .scoped_replacement(py, "Cell.replace_text", |document| match related.as_ref() {
                Some(story) => {
                    document.try_replace_text_in_story_cell_owned(story, old, new, expect)
                }
                None => document.try_replace_text_in_cell_owned(
                    (table, row, cell),
                    None,
                    old,
                    new,
                    expect,
                ),
            })
    }

    /// Merge this cell with ``other`` (the rectangle between the two cells) and return the merged ``Cell``, which
    /// keeps the paragraphs of every cell it took. A cell that holds one empty paragraph adds no blank paragraph, also
    /// when the paragraph carries formatting such as an alignment; a paragraph with a tracked mark or a tracked
    /// property change counts as content and is kept. Raises ``ValueError`` for
    /// a cell of another document, ``DocxError`` when a merged paragraph holds section properties. Retires the
    /// table's rows and cells.
    fn merge(
        slf: &Bound<'_, Self>,
        py: Python<'_>,
        other: &Bound<'_, Self>,
    ) -> PyResult<Py<PyCell>> {
        let this = slf.borrow();
        let other = other.borrow();
        if this.document.as_ptr() != other.document.as_ptr() {
            return Err(PyValueError::new_err(
                "merge cell belongs to a different document",
            ));
        }
        let (table, row, cell) = this.validate(py)?;
        let (other_table, other_row, other_cell) = other.validate(py)?;
        let related = this.current_related(py)?;
        let other_related = other.current_related(py)?;
        let mut document = this.document.borrow_mut(py);
        if related.is_none() && other_related.is_none() && table == other_table {
            if (row, cell) == (other_row, other_cell) {
                return Ok(slf.clone().unbind());
            }
            if let Some((row, cell)) = edit_body_table_in_place(
                py,
                &mut document,
                &related,
                "Cell.merge",
                TableRetention::GRID,
                |document| {
                    document.merge_table_cells_in_block(table, (row, cell), (other_row, other_cell))
                },
            )? {
                let path = document.revisions.capture(smallvec![
                    PathSeg::Body(table),
                    PathSeg::Row(row),
                    PathSeg::Cell(cell)
                ]);
                drop(document);
                return Py::new(
                    py,
                    PyCell::new(this.document.clone_ref(py), path, None)
                        .bind_current(py, this.furniture_scope.clone())?,
                );
            }
        }
        let location = TableLocation::new(table, &related)
            .native(&document.inner)
            .map_err(|e| docx_to_pyerr(py, e))?;
        let other_location = TableLocation::new(other_table, &other_related)
            .native(&document.inner)
            .map_err(|e| docx_to_pyerr(py, e))?;
        if location != other_location {
            return Err(PyValueError::new_err(
                "merge cells belong to different physical tables",
            ));
        }
        if (row, cell) == (other_row, other_cell) {
            return Ok(slf.clone().unbind());
        }
        let mut candidate = document.inner.clone_for_staging();
        let merged = candidate
            .edit_story_table(&location, |table| {
                table.merge_cells((row, cell), (other_row, other_cell))
            })
            .map_err(|e| docx_to_pyerr(py, e))?;
        let candidate_location = TableLocation::new(table, &related)
            .native(&candidate)
            .map_err(|e| docx_to_pyerr(py, e))?;
        let story = candidate
            .story_table_cell(&candidate_location, merged.0, merged.1)
            .map_err(|e| docx_to_pyerr(py, e))?;
        let prepared = document.prepare_word_revision(
            py,
            &candidate,
            "Cell.merge",
            crate::document::WordPublication::TableGrid(location),
        )?;
        let segments = smallvec![
            PathSeg::Body(table),
            PathSeg::Row(merged.0),
            PathSeg::Cell(merged.1)
        ];
        let (path, owner) = document.capture_prepared_owner(
            &prepared,
            &crate::document::WordOwnerLocation::Cell {
                table: candidate_location,
                row: merged.0,
                cell: merged.1,
                story,
            },
            segments,
            crate::document::WordView::Owner,
            this.furniture_scope.as_ref(),
        )?;
        let mut result = PyCell::new(this.document.clone_ref(py), path, related);
        result.owner = Some(owner);
        result.furniture_scope = this.furniture_scope.clone();
        let result = Py::new(py, result)?;
        document.commit_word_revision(prepared)?;
        document.install_inner(candidate);
        Ok(result)
    }

    /// Split a merged cell back into single cells: a horizontal span becomes one cell per grid column and a vertical
    /// merge ends. Does nothing for a cell that is not merged. Retires the table's rows and cells.
    fn split(&self, py: Python<'_>) -> PyResult<()> {
        let (table, row, cell) = self.validate(py)?;
        let noop = self.read(py, |cell| {
            cell.grid_span().unwrap_or(1) == 1
                && cell.v_merge().is_none()
                && !cell.has_horizontal_merge()
        })?;
        if noop {
            return Ok(());
        }
        let current_related = self.current_related(py)?;
        let mut document = self.document.borrow_mut(py);
        // The grid column the cell starts at, which a body table splits by.
        let logical_column = match &current_related {
            Some(_) => 0,
            None => document
                .inner
                .table(table)
                .and_then(|table| {
                    let row = table.row(row)?;
                    (0..cell).try_fold(row.grid_before().unwrap_or(0) as usize, |column, index| {
                        column.checked_add(row.cell(index)?.grid_span().unwrap_or(1) as usize)
                    })
                })
                .ok_or_else(|| {
                    PyValueError::new_err("cell has no checked logical grid position")
                })?,
        };
        if edit_body_table_in_place(
            py,
            &mut document,
            &current_related,
            "Cell.split",
            TableRetention::GRID,
            |document| document.split_table_cell_in_block(table, row, logical_column),
        )?
        .is_some()
        {
            return Ok(());
        }
        let mut candidate = document.inner.clone_for_staging();
        match &current_related.clone() {
            Some(location) => {
                let location = TableLocation::refreshed(&candidate, location)
                    .map_err(|error| docx_to_pyerr(py, error))?;
                candidate.edit_story_table(&location, |table| {
                    table.split_cell(row, cell)?;
                    Ok(())
                })
            }
            None => candidate
                .split_table_cell(table, row, logical_column)
                .map(|_| ()),
        }
        .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = document.prepare_word_revision(
            py,
            &candidate,
            "Cell.split",
            crate::document::WordPublication::Conservative,
        )?;
        document.commit_word_revision(prepared)?;
        document.install_inner(candidate);
        Ok(())
    }

    /// The text of the cell's paragraphs, joined with ``"\n"``, as the paragraphs read it with tracked changes
    /// accepted. Assigning sets the text of the first paragraph and leaves the other paragraphs as they are (a
    /// character XML cannot carry raises ``XmlError``); it retires the paragraph and run handles of the cell and the
    /// story items.
    #[getter]
    fn text(&self, py: Python<'_>) -> PyResult<String> {
        self.read(py, |cell| cell.text())
    }
    /// The tables of the cell, those written in its block content controls too.
    #[getter]
    fn tables<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        let (table, row, cell) = self.validate(py)?;
        let cached = self
            .owner
            .as_ref()
            .and_then(|owner| self.document.borrow(py).cached_cell_tables(owner));
        let locations = match cached {
            Some(locations) => locations,
            None => {
                let current_related = self.current_related(py)?;
                let document = self.document.borrow(py);
                let story =
                    self.physical_story(py, &document.inner, &current_related, table, row, cell)?;
                document
                    .inner
                    .story_tables(&story)
                    .map_err(|error| docx_to_pyerr(py, error))?
            }
        };
        let mut tables = Vec::new();
        for location in locations {
            let path = self
                .document
                .borrow(py)
                .revisions
                .capture(smallvec![PathSeg::Body(location.index_path()[0])]);
            tables.push(Py::new(
                py,
                PyTable::for_story(self.document.clone_ref(py), path, location)
                    .bind_current(py, self.furniture_scope.clone())?,
            )?);
        }
        PyTuple::new(py, tables)
    }

    /// Append a table of ``rows`` by ``cols`` at the end of the cell, as wide as the cell, and return it. Retires
    /// what the cell held before.
    fn add_table(&self, py: Python<'_>, rows: usize, cols: usize) -> PyResult<Py<PyTable>> {
        let (table, row, cell) = self.validate(py)?;
        let current_related = self.current_related(py)?;
        let mut document = self.document.borrow_mut(py);
        if edit_body_table_in_place(
            py,
            &mut document,
            &current_related,
            "Cell.add_table",
            TableRetention::cell_content(row, cell),
            |document| document.add_cell_table_in_block(table, (row, cell), rows, cols),
        )?
        .is_some()
        {
            // The table goes at the end of the cell.
            let location = document
                .body_cell_tables(table, row, cell)
                .and_then(|tables| tables.last().cloned())
                .ok_or_else(|| PyValueError::new_err("nested table was not published"))?;
            let path = document
                .revisions
                .capture(smallvec![PathSeg::Body(location.index_path()[0])]);
            drop(document);
            return Py::new(
                py,
                PyTable::for_story(self.document.clone_ref(py), path, location)
                    .bind_current(py, self.furniture_scope.clone())?,
            );
        }
        let mut candidate = document.inner.clone_for_staging();
        let story = self.physical_story(py, &candidate, &current_related, table, row, cell)?;
        let before = candidate
            .story_items(&story)
            .map_err(|error| docx_to_pyerr(py, error))?
            .into_iter()
            .filter(|item| item.kind() == oxoffice_docx::StoryItemKind::Table)
            .count();
        TableLocation::new(table, &current_related.clone())
            .edit(&mut candidate, |table| {
                table
                    .cell(row, cell)
                    .ok_or_else(|| {
                        oxoffice_docx::Error::Other("cell index out of range".to_owned())
                    })?
                    .add_table_checked(rows, cols)?;
                Ok(())
            })
            .map_err(|error| docx_to_pyerr(py, error))?;
        let story = self.physical_story(py, &candidate, &current_related, table, row, cell)?;
        let tables = candidate
            .story_items(&story)
            .map_err(|error| docx_to_pyerr(py, error))?
            .into_iter()
            .filter(|item| item.kind() == oxoffice_docx::StoryItemKind::Table)
            .map(|item| item.location().clone())
            .collect::<Vec<_>>();
        if tables.len() != before + 1 {
            return Err(PyValueError::new_err(
                "nested table insertion did not retain physical owner correspondence",
            ));
        }
        let location = tables
            .last()
            .cloned()
            .ok_or_else(|| PyValueError::new_err("nested table was not published"))?;
        // Under a session, the table is written as inserted, with the
        // paragraph that ends the cell after it when the insertion added one.
        if candidate.tracks_changes() {
            let items = candidate
                .story_items(&story)
                .map_err(|error| docx_to_pyerr(py, error))?
                .len();
            let count = items - location.index_path()[0];
            candidate
                .mark_story_insertion(&location, count.min(2))
                .map_err(|error| docx_to_pyerr(py, error))?;
        }
        let publication = document
            .table_route(table, &current_related)
            .map(|location| crate::document::WordPublication::CellInsert(location, row, cell))
            .unwrap_or(crate::document::WordPublication::Conservative);
        let prepared =
            document.prepare_word_revision(py, &candidate, "Cell.add_table", publication)?;
        let path = document
            .revisions
            .capture_prepared(
                &prepared.revision,
                smallvec![PathSeg::Body(location.index_path()[0])],
            )
            .map_err(oxoffice_py_support::revision_to_pyerr)?;
        let result = Py::new(
            py,
            PyTable::for_story(self.document.clone_ref(py), path, location).bind_prepared(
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
    #[setter]
    fn set_text(&self, py: Python<'_>, value: &str) -> PyResult<()> {
        let (table, row, cell) = self.validate(py)?;
        let current_related = self.current_related(py)?;
        let mut document = self.document.borrow_mut(py);
        if let Some(owner) = &self.owner
            && let Some(location) = document.indexed_cell_parent_location(owner)
            && let Some((slot, ordinal, row, cell)) = document.local_cell_route(owner)
            && let Some(candidate) = document
                .inner
                .direct_body_table_cell_candidate(slot, row, cell, |cell| cell.try_set_text(value))
                .map_err(|error| docx_to_pyerr(py, error))?
            && document.apply_local_cell_edit(
                py,
                slot,
                ordinal,
                row,
                cell,
                candidate,
                "Cell.text",
                Some(crate::document::WordPublication::CellText(
                    location, row, cell,
                )),
            )?
        {
            return Ok(());
        }
        if edit_body_table_in_place(
            py,
            &mut document,
            &current_related,
            "Cell.text",
            TableRetention::cell_text(row, cell),
            |document| document.set_cell_text_in_block(table, (row, cell), value),
        )?
        .is_some()
        {
            return Ok(());
        }
        let mut candidate = document.inner.clone_for_staging();
        match &current_related.clone() {
            Some(_) => {
                TableLocation::new(table, &current_related.clone()).edit(&mut candidate, |table| {
                    table
                        .cell(row, cell)
                        .ok_or_else(|| {
                            oxoffice_docx::Error::Other("cell index out of range".to_owned())
                        })?
                        .try_set_text(value)
                })
            }
            None => candidate.try_set_cell_text(table, row, cell, value),
        }
        .map_err(|error| docx_to_pyerr(py, error))?;
        let publication = document
            .table_route(table, &current_related)
            .map(|location| crate::document::WordPublication::CellText(location, row, cell))
            .unwrap_or(crate::document::WordPublication::Conservative);
        let prepared = document.prepare_word_revision(py, &candidate, "Cell.text", publication)?;
        document.commit_word_revision(prepared)?;
        document.install_inner(candidate);
        Ok(())
    }
    /// The paragraphs of the cell, a sequence of ``Paragraph``; a paragraph of a table nested in the cell is not in
    /// it (see ``Cell.tables``).
    #[getter]
    fn paragraphs(&self, py: Python<'_>) -> PyResult<Py<PyCellParagraphCollection>> {
        self.validate(py)?;
        let path = match &self.owner {
            Some(owner) => {
                let document = self.document.borrow(py);
                document.capture_current_view(
                    owner,
                    followed_path(&document, &self.path, Some(owner), &self.related).segs,
                    crate::document::WordView::Content,
                    self.furniture_scope.as_ref(),
                )?
            }
            None => self.path.clone(),
        };
        Py::new(
            py,
            PyCellParagraphCollection::new(
                self.document.clone_ref(py),
                path,
                self.current_related(py)?,
                self.owner.clone(),
                self.furniture_scope.clone(),
            ),
        )
    }
    /// Append a paragraph with ``text`` at the end of the cell and return it. Retires what the cell held before.
    #[pyo3(signature = (text = ""))]
    fn add_paragraph(&self, py: Python<'_>, text: &str) -> PyResult<Py<PyParagraph>> {
        let (table, row, cell) = self.validate(py)?;
        crate::refuse_non_xml_characters(py, "paragraph text", text)?;
        let result = {
            let current_related = self.current_related(py)?;
            let mut document = self.document.borrow_mut(py);
            if let Some(paragraph) = edit_body_table_in_place(
                py,
                &mut document,
                &current_related,
                "Cell.add_paragraph",
                TableRetention::cell_content(row, cell),
                |document| document.add_cell_paragraph_in_block(table, (row, cell), text),
            )? {
                let path = document.revisions.capture(smallvec![
                    PathSeg::Body(table),
                    PathSeg::Row(row),
                    PathSeg::Cell(cell),
                    PathSeg::Para(paragraph)
                ]);
                drop(document);
                return Py::new(
                    py,
                    PyParagraph::new(self.document.clone_ref(py), path)
                        .bind_current(py, self.furniture_scope.clone())?,
                );
            }
            let mut candidate = document.inner.clone_for_staging();
            let paragraph = TableLocation::new(table, &current_related.clone())
                .edit(&mut candidate, |table| {
                    let mut cell = table.cell(row, cell).ok_or_else(|| {
                        oxoffice_docx::Error::Other("cell index out of range".to_owned())
                    })?;
                    let paragraph = cell.paragraph_count();
                    cell.add_paragraph(text);
                    Ok(paragraph)
                })
                .map_err(|error| docx_to_pyerr(py, error))?;
            // Under a session, the paragraph is written as inserted.
            if candidate.tracks_changes() {
                let story =
                    self.physical_story(py, &candidate, &current_related, table, row, cell)?;
                let count = candidate
                    .story_items(&story)
                    .map_err(|error| docx_to_pyerr(py, error))?
                    .len();
                candidate
                    .mark_story_insertion(
                        &oxoffice_docx::ContentLocation::new(
                            story,
                            oxoffice_docx::StoryItemKind::Paragraph,
                            vec![count - 1],
                        ),
                        1,
                    )
                    .map_err(|error| docx_to_pyerr(py, error))?;
            }
            let publication = document
                .table_route(table, &current_related)
                .map(|location| crate::document::WordPublication::CellInsert(location, row, cell))
                .unwrap_or(crate::document::WordPublication::Conservative);
            let prepared = document.prepare_word_revision(
                py,
                &candidate,
                "Cell.add_paragraph",
                publication,
            )?;
            let path = document
                .revisions
                .capture_prepared(
                    &prepared.revision,
                    smallvec![
                        PathSeg::Body(table),
                        PathSeg::Row(row),
                        PathSeg::Cell(cell),
                        PathSeg::Para(paragraph)
                    ],
                )
                .map_err(oxoffice_py_support::revision_to_pyerr)?;
            let paragraph = match &current_related.clone() {
                Some(location) => {
                    let location = TableLocation::refreshed(&candidate, location)
                        .map_err(|error| docx_to_pyerr(py, error))?;
                    let location = candidate
                        .story_table_cell_paragraph_location(&location, row, cell, paragraph)
                        .map_err(|error| docx_to_pyerr(py, error))?;
                    PyParagraph::for_story(self.document.clone_ref(py), path, location)
                        .bind_prepared(
                            py,
                            &document,
                            &prepared,
                            &candidate,
                            self.furniture_scope.clone(),
                        )?
                }
                None => PyParagraph::new(self.document.clone_ref(py), path).bind_prepared(
                    py,
                    &document,
                    &prepared,
                    &candidate,
                    self.furniture_scope.clone(),
                )?,
            };
            let result = Py::new(py, paragraph)?;
            document.commit_word_revision(prepared)?;
            document.install_inner(candidate);
            result
        };
        Ok(result)
    }
    /// The width written on the cell as a ``Length`` (EMU), or ``None`` when it has none. Assigning writes the cell
    /// width, not the table grid: use ``Table.set_column_width`` for the grid.
    #[getter]
    fn width(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.read(py, |cell| cell.width())?
            .map(|value| length_object(py, value))
            .transpose()
    }
    #[setter]
    fn set_width(&self, py: Python<'_>, value: &Bound<'_, PyAny>) -> PyResult<()> {
        let value = required_length(value, "Cell.width", LengthUnit::Twips)?;
        self.edit(py, |cell| {
            cell.set_width(oxoffice_docx::Length::emu(value));
            Ok(())
        })
    }
    /// The vertical alignment of the content, as a ``WD_CELL_VERTICAL_ALIGNMENT`` member, or ``None`` when inherited.
    /// Assign a member, or ``None`` to clear it.
    #[getter]
    fn vertical_alignment(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.read(py, |cell| cell.vertical_alignment())?
            .map(|value| enum_object(py, "WD_CELL_VERTICAL_ALIGNMENT", vertical_to_int(value)))
            .transpose()
    }
    #[setter]
    fn set_vertical_alignment(&self, py: Python<'_>, value: i32) -> PyResult<()> {
        let value = vertical_from_int(value)?;
        self.edit(py, |cell| {
            cell.set_vertical_alignment(value);
            Ok(())
        })
    }

    /// The number of grid columns the cell spans, ``1`` for a cell that does not span.
    #[getter]
    fn grid_span(&self, py: Python<'_>) -> PyResult<u32> {
        self.read(py, |cell| cell.grid_span().unwrap_or(1))
    }

    /// The vertical merge state: ``"restart"`` for the first cell of a merged run, ``"continue"`` for a cell merged
    /// into the one above, ``None`` for no vertical merge.
    #[getter]
    fn vertical_merge(&self, py: Python<'_>) -> PyResult<Option<&'static str>> {
        self.read(py, |cell| cell.v_merge().copied().map(vertical_merge_name))
    }

    /// The background fill of the cell as an ``RGBColor``, ``"auto"`` for the automatic fill, or ``None`` when there
    /// is none. Assign a colour (an ``RGBColor``, a hex string or an ``(r, g, b)`` triple), or ``None`` to remove the
    /// fill.
    #[getter]
    fn shading(&self, py: Python<'_>) -> PyResult<Option<Py<PyAny>>> {
        self.read(py, |cell| cell.shading_fill().map(str::to_owned))?
            .as_deref()
            .map(|value| color_object(py, value))
            .transpose()
    }

    #[setter]
    fn set_shading(&self, py: Python<'_>, value: &Bound<'_, PyAny>) -> PyResult<()> {
        let value = table_color_hex(value, "Cell.shading")?;
        self.edit(py, |cell| cell.set_shading_checked(&value))
    }

    /// The explicit border of one edge of this cell as ``(style, size, color)``, or ``None`` when the cell does not
    /// set it. ``edge`` is ``"top"``, ``"bottom"``, ``"left"``, ``"right"``, ``"insideH"`` or ``"insideV"``; ``size``
    /// is in eighths of a point. ``ValueError`` for another edge.
    fn border(&self, py: Python<'_>, edge: &str) -> PyResult<Option<BorderSnapshot>> {
        let edge = cell_border_edge(edge)?;
        self.read(py, |cell| {
            cell.border(edge).map(|border| border_snapshot(py, border))
        })?
        .transpose()
    }

    /// Set one border of this cell without touching the others. ``style`` is ``"none"``, ``"single"``, ``"thick"``,
    /// ``"double"``, ``"dotted"``, ``"dashed"``, ``"dotDash"`` or ``"wave"``; ``size`` is in eighths of a point;
    /// ``color`` an ``RGBColor``, a hex string or an ``(r, g, b)`` triple. ``ValueError`` for an unknown edge, style
    /// or colour.
    #[pyo3(signature = (edge, style, *, size, color))]
    fn set_border(
        &self,
        py: Python<'_>,
        edge: &str,
        style: &str,
        size: u32,
        color: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let color = table_color_hex(color, "Cell.set_border(color)")?;
        let edge = cell_border_edge(edge)?;
        let style = border_style_from_name(style)?;
        self.edit(py, |cell| {
            cell.set_border_checked(edge, style, size, &color)
        })
    }

    /// The margins of this cell as ``(top, right, bottom, left)`` ``Length`` values (EMU), or ``None`` when the cell
    /// sets none; they win over ``Table.cell_margins``.
    #[getter]
    fn margins(&self, py: Python<'_>) -> PyResult<Option<MarginSnapshot>> {
        self.read(py, |cell| cell.margins())?
            .map(|margins| margin_snapshot(py, margins))
            .transpose()
    }

    /// Set the margins of this cell. The four lengths are required, keyword-only, and written in twips (a bare
    /// integer is EMU: build them with ``Pt``, ``Twips`` or ``Cm``).
    #[pyo3(signature = (*, top, right, bottom, left))]
    fn set_margins(
        &self,
        py: Python<'_>,
        top: &Bound<'_, PyAny>,
        right: &Bound<'_, PyAny>,
        bottom: &Bound<'_, PyAny>,
        left: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let margin = |value, name: &str| {
            required_length(
                value,
                &format!("Cell.set_margins({name})"),
                LengthUnit::Twips,
            )
            .map(oxoffice_docx::Length::emu)
        };
        let (top, right, bottom, left) = (
            margin(top, "top")?,
            margin(right, "right")?,
            margin(bottom, "bottom")?,
            margin(left, "left")?,
        );
        self.edit(py, |cell| {
            cell.set_margins_checked(top, right, bottom, left)
        })
    }
}

/// The paragraphs of a ``Cell``, a sequence of ``Paragraph`` indexed from 0 (negative from the end).
#[pyclass(name = "CellParagraphCollection")]
pub struct PyCellParagraphCollection {
    document: Py<PyDocument>,
    cell_path: ContentPath,
    related: Option<oxoffice_docx::ContentLocation>,
    cell_owner: Option<oxoffice_py_support::RevisionState>,
    furniture_scope: Option<oxoffice_py_support::RevisionState>,
}

impl PyCellParagraphCollection {
    fn new(
        document: Py<PyDocument>,
        cell_path: ContentPath,
        related: Option<oxoffice_docx::ContentLocation>,
        cell_owner: Option<oxoffice_py_support::RevisionState>,
        furniture_scope: Option<oxoffice_py_support::RevisionState>,
    ) -> Self {
        Self {
            document,
            cell_path,
            related,
            cell_owner,
            furniture_scope,
        }
    }
    fn current_related(&self, py: Python<'_>) -> PyResult<Option<oxoffice_docx::ContentLocation>> {
        self.cell_path
            .validate_scopes(
                &self.document.borrow(py).revisions,
                "cell paragraph collection",
                "Re-fetch it from its current physical cell.",
            )
            .map_err(|error| stale_to_pyerr(py, error))?;
        if let (Some(owner), Some(_)) = (&self.cell_owner, &self.related) {
            let document = self.document.borrow(py);
            if let Some(table) = document.indexed_cell_parent_location(owner) {
                return Ok(Some(table));
            }
            return document
                .current_cell_owner(owner)
                .map(|(table, _, _)| Some(table));
        }
        Ok(self.related.clone())
    }

    fn validate(&self, py: Python<'_>) -> PyResult<(usize, usize, usize)> {
        let document = self.document.borrow(py);
        self.cell_path
            .validate_scopes(
                &document.revisions,
                "cell paragraph collection",
                "Re-fetch it with cell.paragraphs.",
            )
            .map_err(|error| stale_to_pyerr(py, error))?;
        let path = followed_path(
            &document,
            &self.cell_path,
            self.cell_owner.as_ref(),
            &self.related,
        );
        Ok((table_index(&path)?, row_index(&path)?, cell_index(&path)?))
    }
    fn len(&self, py: Python<'_>) -> PyResult<usize> {
        let (table, row, cell) = self.validate(py)?;
        if let Some(owner) = &self.cell_owner
            && let Some(count) = self.document.borrow(py).cached_cell_paragraph_count(owner)
        {
            return Ok(count);
        }
        TableLocation::new(table, &self.current_related(py)?)
            .read(&self.document.borrow(py).inner, |table| {
                table.cell(row, cell).map(|cell| cell.paragraph_count())
            })
            .map_err(|error| docx_to_pyerr(py, error))?
            .ok_or_else(|| PyIndexError::new_err("cell index out of range"))
    }
    fn item(&self, py: Python<'_>, index: usize) -> PyResult<Py<PyParagraph>> {
        self.validate(py)?;
        let mut segments = followed_path(
            &self.document.borrow(py),
            &self.cell_path,
            self.cell_owner.as_ref(),
            &self.related,
        )
        .segs;
        segments.push(PathSeg::Para(index));
        let path = self.document.borrow(py).revisions.capture(segments);
        let cached = self
            .cell_owner
            .as_ref()
            .and_then(|owner| self.document.borrow(py).cached_cell_paragraph(owner, index));
        if let Some(location) = cached {
            let paragraph = if self.related.is_some() {
                PyParagraph::for_story(self.document.clone_ref(py), path, location)
            } else {
                PyParagraph::new(self.document.clone_ref(py), path)
            };
            return Py::new(
                py,
                paragraph.bind_current(py, self.furniture_scope.clone())?,
            );
        }
        let related = match &self.current_related(py)? {
            Some(location) => {
                let (_, row, cell) = self.validate(py)?;
                let document = self.document.borrow(py);
                let location = TableLocation::refreshed(&document.inner, location)
                    .map_err(|error| docx_to_pyerr(py, error))?;
                Some(
                    document
                        .inner
                        .story_table_cell_paragraph_location(&location, row, cell, index)
                        .map_err(|error| docx_to_pyerr(py, error))?,
                )
            }
            None => None,
        };
        let paragraph = match related {
            Some(location) => PyParagraph::for_story(self.document.clone_ref(py), path, location)
                .bind_current(py, self.furniture_scope.clone())?,
            None => PyParagraph::new(self.document.clone_ref(py), path)
                .bind_current(py, self.furniture_scope.clone())?,
        };
        Py::new(py, paragraph)
    }
}

#[pymethods]
impl PyCellParagraphCollection {
    fn __len__(&self, py: Python<'_>) -> PyResult<usize> {
        self.len(py)
    }
    fn __getitem__(&self, py: Python<'_>, key: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
        let len = self.len(py)?;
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
    fn __iter__(&self, py: Python<'_>) -> PyResult<Py<PyCellParagraphIterator>> {
        self.validate(py)?;
        Py::new(
            py,
            PyCellParagraphIterator {
                document: self.document.clone_ref(py),
                cell_path: self.cell_path.clone(),
                related: self.current_related(py)?,
                cell_owner: self.cell_owner.clone(),
                furniture_scope: self.furniture_scope.clone(),
                index: 0,
            },
        )
    }
}

#[pyclass]
struct PyCellParagraphIterator {
    document: Py<PyDocument>,
    cell_path: ContentPath,
    index: usize,
    related: Option<oxoffice_docx::ContentLocation>,
    cell_owner: Option<oxoffice_py_support::RevisionState>,
    furniture_scope: Option<oxoffice_py_support::RevisionState>,
}

#[pymethods]
impl PyCellParagraphIterator {
    fn __iter__(slf: Py<Self>) -> Py<Self> {
        slf
    }

    fn __next__(&mut self, py: Python<'_>) -> PyResult<Option<Py<PyParagraph>>> {
        let collection = PyCellParagraphCollection::new(
            self.document.clone_ref(py),
            self.cell_path.clone(),
            self.related.clone(),
            self.cell_owner.clone(),
            self.furniture_scope.clone(),
        );
        if self.index >= collection.len(py)? {
            return Ok(None);
        }
        let index = self.index;
        self.index += 1;
        collection.item(py, index).map(Some)
    }
}
