use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;

use oxoffice_py_support::{
    ContentPath, PathSeg, PreparedRevision, RevisionCounter, RevisionPreparation, RevisionScope,
    RevisionState, StaleElementError, revision_to_pyerr,
};
use pyo3::exceptions::{PyIndexError, PyKeyError, PyOverflowError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{
    PyAny, PyBool, PyBytes, PyDict, PyFloat, PyInt, PyList, PyMapping, PyString, PyTuple,
};
use smallvec::smallvec;

use oxoffice_docx_oxml::{ST_PageOrientation, ST_SectionType};

use crate::docx_to_pyerr;
use crate::paragraph::{
    ParagraphLocation, PyParagraph, PyParagraphCollection, defined_style, style_id_of_type,
};
use crate::table::{PyTable, PyTableCollection};

mod annotations;
mod bibliography;
mod charts;
mod content_controls;
mod conversions;
mod fonts;
mod forms;
mod fragments;
mod headers_footers;
mod lists;
mod mail_merge;
mod notes;
mod pictures;
mod positions;
mod properties;
mod results;
mod sections;
mod settings;
mod stories;
mod styles;
mod templates;
mod tracked;
pub use tracked::PyTrackedChanges;

pub use annotations::{PyComment, PyField, PyRevision};
use annotations::{revision_kind_name, story_link_layout};
pub use bibliography::{
    PyBibliographyContributor, PyBibliographyPerson, PyBibliographySource,
    PyBibliographySourceInfo, PyBibliographyStyleInfo, PyBibliographyUpdateReport,
    PyCitationSource,
};
use charts::checked_chart_inputs;
pub use content_controls::PyContentControl;
use content_controls::{
    content_control_appearance_from_name, content_control_kind_from_name,
    content_control_lock_from_name, content_control_placement_from_name, optional_python_bool,
};
pub use conversions::{
    PyBodyLine, PyEpubDiagnostic, PyHtmlDiagnostic, PyOdtDiagnostic, PyOutlineEntry,
    PyRtfDiagnostic, PyTextDiagnostic, PyTextReport, PyTextSelection, PyValidationFinding,
    PyValidationReport, validate_bytes, validate_file,
};
use conversions::{html_diagnostics, read_import_text};
pub use fonts::{PyEmbeddedFont, PyFontDefinition, PyFontEmbeddingLicense};
use fonts::{checked_font_kind, collect_caller_fonts, descriptive_font, embedded_face};
pub use forms::{
    PyFormFieldAssignment, PyFormFieldRule, PyFormFieldTarget, PyFormFieldValue, PyFormResetValue,
    PyFormValidationIssue, PyLegacyFormField, PyLegacyFormFieldDefinition,
};
use forms::{copied_assignments, copied_rules, issue_to_py, require_carrier_sequence};
pub use lists::PyListLevel;
use mail_merge::copied_external_rows;
pub(crate) use mail_merge::{
    PyMailMergeFieldMapping, PyMailMergePackageDiagnostic, PyMailMergePackageSource,
    PyMailMergeRecipient, PyMailMergeSettings,
};
pub(crate) use pictures::picture_input;
pub use pictures::{PyPicture, PyPictureOptions};
pub use positions::{PyRunPosition, PyRunRange};
pub use properties::{PyCustomFileTime, PyCustomProperty, PyDefaultParagraphFormat};
use properties::{default_paragraph_format_snapshot, length_keyword, line_spacing_keyword};
pub use results::{PyBoundingBox, PyComparisonDiagnostic, PyLayoutPage, PySvgDiagnostic};
pub use sections::PySection;
use sections::checked_note_policy;
pub use styles::PyStyle;
use styles::{StyleLineSpacingArg, style_id_from_name};
use templates::{template_render_pyerr, template_value};

mod block_edits;
mod block_edits_in_place;
mod blocks_spliced;
mod body_splice;
mod inventory_matches;
mod marks_in_place;
mod owner_anchors;
mod owner_facts;
mod owner_locations;
mod owner_pieces;
mod paragraph_in_place;
mod publication;

pub(crate) use block_edits::BlockShift;
#[cfg(debug_assertions)]
use block_edits::assert_kept_owners_name_their_elements;
use block_edits::block_retention;
pub(crate) use body_splice::{BodySplice, PreparedBodySplice, SplicedBodyItem, StagedAppend};
use cell_paragraph_edits::LocalCellParagraph;
use inventory_matches::{
    append_word_owners_with_states, indexed_inventory_matches, property_owner_key,
    relocated_property_owners, word_owners_with_states,
};
use owner_anchors::{AnchoredRoute, WordBodyItems, WordOwner, route_key};
use owner_facts::{
    FormOwnerRoute, FormSourceKey, FormStoryKey, StoryEntry, WordOwnerSnapshots,
    WordParagraphFacts, content_body_slot, form_owner_route, form_source_key, with_control_tables,
    word_owner_facts, word_piece_owner_addresses, word_table_facts, word_table_read_facts,
};
use owner_locations::{
    CellParagraphIndex, IndexMap, WordReadFacts, same_content_owner, same_story_owner,
    word_owner_capture,
};
pub(crate) use owner_locations::{WordOwnerLocation, WordView};
use owner_pieces::{
    CellParagraphRoutes, WordPartPiece, aligned_block, placed_route, placed_story,
    plain_paragraph_owners, table_owners, validate_word_facts, word_block_owners,
    word_owner_addresses, word_owner_locations,
};
pub(crate) use paragraph_in_place::{BlockRetention, TableRetention};
pub(crate) use publication::WordPublication;
use publication::{
    form_owner_certificates, modern_form_owner_certificates, signing_owner_certificates,
    unchanged_related_owner_parts,
};

mod arguments;
mod cell_paragraph_edits;
mod construction;
mod inventory_reads;
mod methods;
mod owner_edits;
mod replacements;
mod snapshots;

use arguments::{
    binary_stream_bytes, body_index_argument, check_fillable_forms, checked_heading_level,
    comment_date, given_or_current_length, open_document_input, parse_comparison_granularity,
    parse_comparison_story, parse_raster_format, parse_render_options, with_font_switches,
};
use snapshots::{
    header_footer_kind_from_name, header_footer_variant_from_name, section_snapshot,
    story_item_kind_from_name, story_item_kind_name, story_kind_name, story_snapshot,
    style_snapshot,
};

/// A bookmark, or a marker problem, read by ``Document.bookmarks``.
///
/// ``range`` counts paragraphs through tables and block content controls. ``direct_range`` uses the direct body index
/// ``add_bookmark`` takes and is ``None`` when a marker sits in a table cell or a block content control.
#[pyclass(name = "Bookmark", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyBookmark {
    id: Option<i32>,
    name: Option<String>,
    range: Option<PyRunRange>,
    direct_range: Option<PyRunRange>,
    text: String,
    issue: Option<String>,
}

/// What ``Document.render_page_to_svg`` returns: one page as an SVG document and the diagnostics of the conversion.
#[pyclass(name = "SvgRenderResult", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PySvgRenderResult {
    svg: String,
    diagnostics: Vec<PySvgDiagnostic>,
}

/// The part of one body block that sits on one page, as ``Document.layout`` returns it. A block that runs over
/// several pages gives one fragment on each. Read-only snapshot data.
#[pyclass(name = "LayoutFragment", frozen, eq, skip_from_py_object)]
#[derive(Clone, Copy, PartialEq)]
pub struct PyLayoutFragment {
    body_index: usize,
    physical_page: usize,
    displayed_page: usize,
    bounds: PyBoundingBox,
}

/// What ``Document.rebuild_toc`` returns: how many entries and bookmarks the rebuild wrote, and its diagnostics.
/// Read-only snapshot data.
#[pyclass(name = "TocRebuildReport", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyTocRebuildReport {
    entry_count: usize,
    bookmark_count: usize,
    diagnostics: Vec<String>,
}

/// How many field caches that depend on the page layout were written, by kind, by
/// ``Document.update_layout_backed_fields``; also the ``layout`` of a ``FieldsUpdateReport``. Read-only snapshot
/// data.
#[pyclass(
    name = "LayoutBackedFieldUpdateReport",
    frozen,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyLayoutBackedFieldUpdateReport {
    page_fields: usize,
    num_pages_fields: usize,
    page_reference_fields: usize,
    section_fields: usize,
    section_pages_fields: usize,
    diagnostics: Vec<String>,
}

/// The evaluation of one field, in ``FieldsUpdateReport.evaluations``. Read-only snapshot data.
#[pyclass(name = "FieldEvaluation", frozen, get_all, skip_from_py_object)]
pub struct PyFieldEvaluation {
    /// The position of the field among the document's fields, in document order.
    field_index: usize,
    /// The field's instruction text.
    instruction: String,
    /// The result text stored in the document for the field before the update.
    cached_result: String,
    /// What the evaluation decided, as a dict with a ``"kind"`` key (``"resolved"``, ``"deferred_pagination"``,
    /// ``"keep_stored"``, ``"table_of_contents"``, ``"table_of_contents_entry"``, ``"mail_merge_control"`` or
    /// ``"barcode"``) and the facts of that kind, such as ``"text"`` for ``"resolved"`` and ``"diagnostic"`` for
    /// ``"keep_stored"``.
    outcome: Py<PyDict>,
}

/// What ``Document.update_all_fields`` returns: how many field caches were updated, the evaluation of each field and
/// the diagnostics. Read-only snapshot data.
#[pyclass(name = "FieldsUpdateReport", frozen, get_all, skip_from_py_object)]
pub struct PyFieldsUpdateReport {
    /// How many fields whose result does not depend on the page layout were updated.
    ordinary_updated: usize,
    /// The ``LayoutBackedFieldUpdateReport`` for the caches that depend on the page layout (page numbers, page
    /// counts, page references, sections).
    layout: Py<PyLayoutBackedFieldUpdateReport>,
    /// A tuple of ``FieldEvaluation``, one for each field, in document order.
    evaluations: Py<PyTuple>,
    /// A tuple of strings, one for each problem met while updating the fields. Empty when there was none.
    diagnostics: Py<PyTuple>,
    /// The number of field caches updated in all: ``ordinary_updated`` plus those of ``layout``.
    total_updated: usize,
    /// A string naming which caches were saved. Header and footer PAGE and NUMPAGES fields stay stored as they were.
    saved_cache_scope: String,
}

/// A story of the document: the body, a header, a footer, a footnote, an endnote, a comment, a table cell or a text
/// box, named by its kind, its part and its owner. ``Document.stories`` lists them.
///
/// A header or a footer is one story per part, so each variant (default, first page, even pages) is its own story. A
/// text box that Word writes twice (a DrawingML copy and a VML fallback) is one story.
#[pyclass(name = "Story", frozen, eq, skip_from_py_object)]
#[derive(Clone)]
pub struct PyStory {
    pub kind: String,
    pub part_name: String,
    pub owner_index: usize,
    binding: Option<oxoffice_py_support::ContentPath>,
}

/// One top-level item of a story (a paragraph, a table, a content control and so on), a snapshot taken by
/// ``Document.story_items`` with the XML of the item.
///
/// The ``text`` of a ``"field"`` item is the result the field shows, read across all its runs for a complex field. A
/// paragraph inside a block content control is not listed itself (its control is), but the item that
/// ``Comment.anchor`` or ``StoryRunPosition(paragraph=...)`` gives for it has its own ``text`` and a standalone
/// ``xml``. ``paragraph`` gives a handle for a paragraph item of any story, a text box included; a replacement or a
/// format edit through it reaches both copies of a text box that Word writes twice.
#[pyclass(name = "StoryItem", frozen, eq, skip_from_py_object)]
#[derive(Clone)]
pub struct PyStoryItem {
    story: PyStory,
    kind: String,
    index_path: Vec<usize>,
    direct_body_index: Option<usize>,
    text: Option<String>,
    xml: Vec<u8>,
    revision: u64,
    binding: Option<oxoffice_py_support::ContentPath>,
    /// The document that listed this item. A caller-built item has none.
    document: Option<std::sync::Arc<Py<PyDocument>>>,
}

/// One paragraph of a story, as ``Document.story_paragraphs`` reads it.
#[pyclass(name = "StoryParagraph", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyStoryParagraph {
    kind: String,
    story: PyStory,
    index_path: Vec<usize>,
    style: Option<String>,
    style_name: Option<String>,
    text: String,
}

/// An insertion point between two runs of a paragraph in any story, named by the paragraph's ``StoryItem`` and a run
/// boundary.
#[pyclass(name = "StoryRunPosition", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyStoryRunPosition {
    item: PyStoryItem,
    run_index: usize,
}

/// A half-open range of runs in a story: ``start`` is included and ``end`` is excluded. Placing a range takes one
/// story owner.
#[pyclass(name = "StoryRunRange", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyStoryRunRange {
    start: PyStoryRunPosition,
    end: PyStoryRunPosition,
}

/// A block of content taken out of a document by ``Document.pop_content``, ready for ``Document.insert_content``. It
/// carries the bookmark markers of the block.
#[pyclass(name = "ContentFragment", frozen, skip_from_py_object)]
pub struct PyContentFragment {
    inner: oxoffice_docx::ContentFragment,
}

/// A hyperlink of the document, a read-only snapshot taken by ``Document.hyperlinks``. An external link has a
/// ``url``; an internal link has an ``anchor`` (a bookmark name). Change one with ``Document.set_hyperlink_url`` or
/// ``Document.remove_hyperlink``.
///
/// The snapshot has no ``tooltip``: a tooltip is written by the calls that add a link, and not read back.
#[pyclass(name = "Hyperlink", frozen, eq, skip_from_py_object)]
#[derive(Clone)]
pub struct PyHyperlink {
    story: PyStory,
    index_path: Vec<usize>,
    text: String,
    url: Option<String>,
    anchor: Option<String>,
    relationship_id: Option<String>,
    /// The position among the native `story_links` of `story`, which
    /// selects one of several identical links, and the story's link layout
    /// when the snapshot was taken. A constructed record has neither.
    position: Option<(usize, u64)>,
    owner: Option<(ContentPath, RevisionState)>,
}

/// One slot of the header and footer layout of a section, read from ``Document.header_footer_variants``: a header or
/// a footer, in the default, first-page or even-page variant, with the story it shows. It is a read-only snapshot.
#[pyclass(name = "HeaderFooterVariant", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyHeaderFooterVariant {
    section_index: usize,
    kind: String,
    variant: String,
    story: Option<PyStory>,
    source_section: Option<usize>,
    inherited: bool,
}

/// The live page setup of one section, from ``Document.section(i)``: margins, page size, orientation, columns,
/// headers and footers, watermarks, page borders and note numbering. Reads and writes in place; it raises
/// ``StaleElementError`` once an edit has retired it.
#[pyclass(name = "SectionHandle")]
pub struct PySectionHandle {
    document: Py<PyDocument>,
    index: usize,
    path: oxoffice_py_support::ContentPath,
    owner: RevisionState,
}

fn related_table_fragment(rows: usize, cols: usize) -> PyResult<oxoffice_docx::ContentFragment> {
    use oxoffice_docx_oxml::table::{
        CT_Row, CT_Tbl, CT_TblGrid, CT_TblGridCol, CT_TblPr, CT_TblWidth, CT_Tc,
    };
    if rows == 0 || cols == 0 {
        return Err(PyValueError::new_err("table dimensions must be positive"));
    }
    let columns = i32::try_from(cols)
        .map_err(|_| PyOverflowError::new_err("table column count is too large"))?;
    let width = 9360 / columns;
    if width == 0 {
        return Err(PyValueError::new_err(
            "table columns must be at least one twip wide",
        ));
    }
    let mut table = CT_Tbl::new();
    table.properties = Some(Box::new(CT_TblPr {
        width: Some(CT_TblWidth::dxa(width * columns)),
        ..Default::default()
    }));
    table.grid = Some(CT_TblGrid {
        columns: (0..cols)
            .map(|_| CT_TblGridCol {
                width: oxoffice_docx_oxml::units::Twips(width),
            })
            .collect(),
        ..Default::default()
    });
    for _ in 0..rows {
        let mut row = CT_Row::new();
        row.cells.extend((0..cols).map(|_| CT_Tc::new()));
        table.rows.push(row);
    }
    oxoffice_docx::ContentFragment::table(table)
        .map_err(|error| PyValueError::new_err(error.to_string()))
}

/// The header or footer of one section for one variant (default, first-page or even-page), read from a
/// ``Document.section(index)`` handle. A section without a story of its own is linked to the previous one.
///
/// A header or footer that has just been created holds no paragraph: add one with ``add_paragraph``. Word ignores
/// even-page headers while ``Document.settings.odd_and_even_pages_header_footer`` is off.
#[pyclass(name = "HeaderFooter")]
pub struct PyHeaderFooter {
    document: Py<PyDocument>,
    index: usize,
    kind: oxoffice_docx::HeaderFooterKind,
    variant: oxoffice_docx::HdrFtrType,
    path: oxoffice_py_support::ContentPath,
}

/// A footnote or an endnote of the document, returned by ``Document.add_footnote`` and ``Document.add_endnote``. It
/// stays valid until the note is deleted; a later read then raises ``StaleElementError``.
#[pyclass(name = "FootnoteEndnote")]
pub struct PyNote {
    document: Py<PyDocument>,
    id: i32,
    endnote: bool,
    path: oxoffice_py_support::ContentPath,
}

/// The document settings (``word/settings.xml``) the library exposes, read from ``Document.settings``.
#[pyclass(name = "Settings")]
pub struct PySettings {
    document: Py<PyDocument>,
}

/// Owned, read-only snapshot of one qualified direct-body chart occurrence.
#[pyclass(name = "Chart", frozen)]
pub struct PyChart {
    chart_type: Option<i64>,
    data: oxoffice_docx::ChartData,
}

/// The formatting `Document.add_style` gives a new style. Lengths and the
/// font size are EMU, as `Length` values are, and `None` leaves a property to
/// the style's base.
struct StyleFormatting {
    /// `Document.add_style` or `Document.set_style`, for messages.
    method: &'static str,
    font_name: Option<String>,
    font_size: Option<i64>,
    bold: Option<bool>,
    italic: Option<bool>,
    color: Option<(u8, u8, u8)>,
    space_before: Option<i64>,
    space_after: Option<i64>,
    left_indent: Option<i64>,
    right_indent: Option<i64>,
    first_line_indent: Option<i64>,
    alignment: Option<i32>,
    /// None omits the write. `Some(None)` clears the line and rule.
    /// `Some(Some(value))` assigns a length or a line multiple.
    line_spacing: Option<Option<Py<PyAny>>>,
    underline: Option<Py<PyAny>>,
    keep_with_next: Option<bool>,
    keep_together: Option<bool>,
    page_break_before: Option<bool>,
    borders: Option<Py<PyAny>>,
    shading: Option<Py<PyAny>>,
    tab_stops: Option<Py<PyAny>>,
}

/// The custom document properties (``docProps/custom.xml``), read from ``Document.custom_properties``. It behaves
/// like a mapping by name: ``props[name]``, ``props[name] = value``, ``del props[name]``, ``name in props`` and
/// ``len(props)``; a missing name raises ``KeyError`` on read or delete. Iterating yields ``CustomProperty``
/// snapshots.
#[pyclass(name = "CustomProperties")]
pub struct PyCustomProperties {
    document: Py<PyDocument>,
}
/// The application properties of the package (``docProps/app.xml``), read from ``Document.app_properties``. A
/// property the file does not hold reads as ``None``. The text fields can be assigned, and ``None`` clears one; the
/// counts and flags are read-only.
#[pyclass(name = "AppProperties")]
pub struct PyAppProperties {
    document: Py<PyDocument>,
}

/// The package core properties (``docProps/core.xml``) under python-docx's attribute names.
///
/// Text properties read as an empty string when absent, ``revision`` as zero, and dates as ``None``. Assigning
/// ``None`` or empty text removes a property. A write replaces the native model and creates the part, its package
/// relationship and its content type when the document has none. It changes no content, so handles stay valid.
#[pyclass(name = "CoreProperties")]
pub struct PyCoreProperties {
    document: Py<PyDocument>,
}

#[derive(Clone)]
#[cfg_attr(debug_assertions, derive(Debug, PartialEq, Eq))]
struct WordOwnerAddress {
    location: WordOwnerLocation,
    parent: Option<usize>,
    body_slot: Option<usize>,
    projection_ordinal: Option<usize>,
    read_facts: WordReadFacts,
}

/// The indexes of an owner inventory. An owner's key is its index in the
/// inventory, which an insertion never changes.
struct WordOwnerIndexes {
    /// The body items the body owners and projection routes are stored
    /// relative to.
    items: WordBodyItems,
    by_generation: IndexMap<u64, usize>,
    /// Owner keys by [`route_key`] of their stored route.
    by_route: IndexMap<u64, Vec<usize>>,
    /// The direct body paragraph owner of each direct body slot.
    direct_body_paragraphs: Vec<Option<usize>>,
    body_paragraphs: Option<Vec<Option<AnchoredRoute>>>,
    body_tables: Vec<Option<AnchoredRoute>>,
    cell_paragraphs: CellParagraphIndex,
    paragraphs_by_parent: IndexMap<usize, Vec<usize>>,
    tables_by_parent: IndexMap<usize, Vec<usize>>,
    cells_by_parent: IndexMap<usize, Vec<usize>>,
    runs_by_parent: IndexMap<usize, Vec<usize>>,
}

pub(crate) struct PreparedPlainParagraphXml {
    revision: PreparedRevision,
    states: Vec<RevisionState>,
    runs: Vec<usize>,
    newborn: Vec<WordOwner>,
    route_buckets: HashMap<u64, Vec<usize>>,
}

pub(crate) struct PreparedWordRevision {
    pub(crate) revision: PreparedRevision,
    owners: Vec<WordOwner>,
    indexes: WordOwnerIndexes,
    snapshot_scope: RevisionState,
    /// Pieces for the candidate, or `None` when this publication did not
    /// assemble them and the cache must reset.
    pieces: Option<WordPieces>,
}

/// Under debug assertions, check a direct read against the whole-source
/// read: the same bytes up to the root `w14` declaration, which a direct
/// read decides from the root and the read item alone.
#[cfg(debug_assertions)]
pub(crate) fn assert_direct_read(
    direct: &[u8],
    whole: impl FnOnce() -> PyResult<Vec<u8>>,
    owner: &str,
) {
    let without_w14 = |xml: &[u8]| {
        let xml = String::from_utf8_lossy(xml).into_owned();
        let root = xml.find('>').unwrap_or(xml.len());
        let declaration = r#" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml""#;
        format!(
            "{}{}",
            xml[..root].replacen(declaration, "", 1),
            &xml[root..]
        )
    };
    let whole = whole().expect("a direct read has a whole-source read");
    assert_eq!(
        without_w14(direct),
        without_w14(&whole),
        "direct {owner} XML"
    );
}

/// Under debug assertions, check a handle's route bound from an owner
/// inventory against the route the document resolves, story fingerprints
/// aside.
#[cfg(debug_assertions)]
pub(crate) fn assert_indexed_route(
    indexed: &oxoffice_docx::ContentLocation,
    native: impl FnOnce() -> oxoffice_docx::Result<oxoffice_docx::ContentLocation>,
    owner: &str,
) {
    let native = native().expect("an indexed route resolves in the document");
    assert_eq!(
        unfingerprinted_location(indexed),
        unfingerprinted_location(&native),
        "indexed {owner} route"
    );
}

#[cfg(debug_assertions)]
fn unfingerprinted_location(
    location: &oxoffice_docx::ContentLocation,
) -> oxoffice_docx::ContentLocation {
    oxoffice_docx::ContentLocation::new(
        unfingerprinted_story(location.story()),
        location.item_kind(),
        location.index_path().to_vec(),
    )
}

#[cfg(debug_assertions)]
fn unfingerprinted_owner_location(location: &WordOwnerLocation) -> WordOwnerLocation {
    match location {
        WordOwnerLocation::Paragraph(location) => {
            WordOwnerLocation::Paragraph(unfingerprinted_location(location))
        }
        WordOwnerLocation::Table(location) => {
            WordOwnerLocation::Table(unfingerprinted_location(location))
        }
        WordOwnerLocation::Run(location, path) => {
            WordOwnerLocation::Run(unfingerprinted_location(location), path.clone())
        }
        WordOwnerLocation::Hyperlink(location, index) => {
            WordOwnerLocation::Hyperlink(unfingerprinted_location(location), *index)
        }
        WordOwnerLocation::Cell {
            table,
            row,
            cell,
            story,
        } => WordOwnerLocation::Cell {
            table: unfingerprinted_location(table),
            row: *row,
            cell: *cell,
            story: unfingerprinted_story(story),
        },
        WordOwnerLocation::Section(index) => WordOwnerLocation::Section(*index),
    }
}

#[cfg(debug_assertions)]
fn unfingerprinted_story(story: &oxoffice_docx::StoryId) -> oxoffice_docx::StoryId {
    oxoffice_docx::StoryId::new(story.kind(), story.part_name(), story.owner_index())
}

/// `routes` with their story fingerprints set aside.
#[cfg(debug_assertions)]
fn unfingerprinted_routes(routes: &CellParagraphRoutes) -> CellParagraphRoutes {
    routes
        .iter()
        .map(|(key, locations)| {
            (
                *key,
                locations.iter().map(unfingerprinted_location).collect(),
            )
        })
        .collect()
}

#[derive(Default)]
struct FormSources {
    xml: HashMap<FormOwnerRoute, Option<Vec<u8>>>,
    cells: HashMap<FormOwnerRoute, usize>,
    cell_stories: HashMap<FormStoryKey, usize>,
}

/// Owner facts in snapshot order: tables, paragraphs and content controls,
/// physical cells, range paragraphs, and hyperlink items.
#[derive(Clone, Default)]
struct WordOwnerFacts {
    items: Vec<(oxoffice_docx::ContentLocation, Option<usize>, WordReadFacts)>,
    cells: Vec<(
        oxoffice_docx::ContentLocation,
        usize,
        usize,
        oxoffice_docx::StoryId,
    )>,
    paragraphs: Vec<WordParagraphFacts>,
    links: Vec<oxoffice_docx::ContentLocation>,
}

#[derive(Default)]
struct WordIndexProjections {
    body_paragraphs: Option<Vec<Option<oxoffice_docx::ContentLocation>>>,
    cell_paragraphs: CellParagraphRoutes,
    table_slots: Vec<Option<usize>>,
}

struct WordBlockOwners {
    facts: WordOwnerFacts,
    relationships: Vec<String>,
    body_items: usize,
    cell_stories: usize,
    text_boxes: usize,
    paragraphs: Vec<Option<Vec<usize>>>,
    tables: usize,
    /// Complete native physical-to-indexed membership and standalone story base.
    local_table_membership: bool,
    cell_paragraphs: Option<(CellParagraphRoutes, bool)>,
    holds_field: bool,
    /// The top-level items of the item's table cell stories, where read: a
    /// paragraph and each field or drawing it holds are items of their own.
    cell_items: Option<usize>,
}

/// The part of a body table an in-place property edit changes: the table's
/// properties, its rows' and its cells', or one row's.
#[derive(Clone, Copy)]
pub(crate) enum TablePropertyScope {
    Table,
    Row(usize),
}

struct WordBlockPiece {
    block: std::sync::Arc<oxoffice_docx_oxml::BodyContent>,
    owners: Option<WordBlockOwners>,
}

/// Cached body blocks and related story parts.
#[derive(Clone, Default)]
pub(crate) struct WordPieces {
    context: Option<oxoffice_docx::BodyItemContext>,
    blocks: Vec<std::sync::Arc<WordBlockPiece>>,
    parts: Vec<std::sync::Arc<WordPartPiece>>,
}

#[cfg(debug_assertions)]
fn unfingerprinted_address(address: &WordOwnerAddress) -> WordOwnerAddress {
    WordOwnerAddress {
        location: unfingerprinted_owner_location(&address.location),
        parent: address.parent,
        body_slot: address.body_slot,
        projection_ordinal: address.projection_ordinal,
        read_facts: address.read_facts.clone(),
    }
}

/// Debug proof that a piece inventory matches the full inventory.
/// Story fingerprints are set aside: the inventory keeps neither the body's
/// nor, after a local edit of one of its paragraphs, a cell's. Other fields
/// and projections compare as the full path publishes them.
#[cfg(debug_assertions)]
fn assert_word_pieces_rebuild(
    document: &oxoffice_docx::Document,
    locations: &[WordOwnerAddress],
    projections: &WordIndexProjections,
) {
    let expected =
        word_owner_locations(document, None).expect("an inventory from pieces has a rebuild");
    assert_eq!(
        locations
            .iter()
            .map(unfingerprinted_address)
            .collect::<Vec<_>>(),
        expected
            .iter()
            .map(unfingerprinted_address)
            .collect::<Vec<_>>(),
        "Word owner inventory from pieces"
    );
    let expected = WordIndexProjections::of(document);
    let paragraphs = |projections: &WordIndexProjections| {
        projections.body_paragraphs.as_ref().map(|locations| {
            locations
                .iter()
                .map(|location| location.as_ref().map(unfingerprinted_location))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(
        paragraphs(projections),
        paragraphs(&expected),
        "body paragraph projection from pieces"
    );
    assert_eq!(
        unfingerprinted_routes(&projections.cell_paragraphs),
        unfingerprinted_routes(&expected.cell_paragraphs),
        "cell paragraph projection from pieces"
    );
    assert_eq!(
        &projections.table_slots, &expected.table_slots,
        "body table projection from pieces"
    );
}

/// A Word document (.docx or .dotx) opened from a path or a stream, or created empty with ``Document()``. Read it
/// with ``paragraphs``, ``tables``, ``comments``, ``revisions``; edit it with the ``add_*``, ``insert_*``,
/// ``replace_*`` and ``remove_*`` methods; write it with ``save`` or ``to_bytes``. Handles read from it
/// (``Paragraph``, ``Run``, ``Table``) go stale after an edit that retires them.
///
/// A new document holds Word's usual styles: Normal, Heading 1 to 9, Title, Subtitle, No Spacing, Quote, List
/// Paragraph, Caption and Table Grid.
#[pyclass(name = "Document")]
pub struct PyDocument {
    pub(crate) inner: oxoffice_docx::Document,
    pub(crate) revisions: RevisionCounter,
    owners: Vec<WordOwner>,
    indexes: WordOwnerIndexes,
    snapshot_scope: Option<RevisionState>,
    pieces: Option<WordPieces>,
    /// Installed by the next `install_inner` after a successful publication.
    pending_pieces: Option<WordPieces>,
}

/// How content imported from another document is reconciled with the destination: whether equivalent styles,
/// numbering definitions and related parts are reused or given a fresh identity. Start from
/// ``FragmentConflictPolicy.reuse_equivalent()`` or ``FragmentConflictPolicy.rename_all()`` and adjust with the
/// ``with_*`` methods, each of which returns a new policy.
#[pyclass(name = "FragmentConflictPolicy", frozen, skip_from_py_object)]
#[derive(Clone, Copy)]
pub struct PyFragmentConflictPolicy {
    inner: oxoffice_docx::FragmentConflictPolicy,
}

/// Where a block operation reads or writes: ``(i,)``, story item ``i`` (a direct child of the story, or a block
/// content control written in another block control); ``(c, k)``, paragraph ``k`` of block content control ``c``, or
/// with the item kind ``"table"`` its table ``k``; ``end(story)``, after the story's last block; ``control_end(story,
/// c)``, after the last child of control ``c``'s content.
#[pyclass(name = "ContentLocation", frozen, skip_from_py_object)]
#[derive(Clone)]
pub struct PyContentLocation {
    story: PyStory,
    kind: String,
    index_path: Vec<usize>,
    is_end: bool,
}

/// A range of blocks taken from a document with ``DocumentFragment.from_range``, carrying the relationships they use,
/// to insert with ``Document.import_fragment``. It is not built directly.
#[pyclass(name = "DocumentFragment", frozen, skip_from_py_object)]
pub struct PyDocumentFragment {
    inner: oxoffice_docx::DocumentFragment,
}

/// Caller-supplied ``w:documentProtection`` metadata. No password is derived.
#[pyclass(name = "DocumentProtection", frozen, skip_from_py_object)]
#[derive(Clone)]
pub struct PyDocumentProtection {
    inner: oxoffice_docx::DocumentProtection,
}

/// Everything of a document's mail-merge setup: data source, settings, field mappings and recipients. Passed to
/// ``Document.set_mail_merge_package`` and returned by ``Document.mail_merge_package``.
#[pyclass(frozen, name = "MailMergePackageOptions")]
pub(crate) struct PyMailMergePackageOptions {
    inner: oxoffice_docx::MailMergePackageOptions,
}

/// The result of ``Document.prepare_mail_merge_data``: the records as dicts keyed by column name, or no records and
/// the diagnostics that explain why. Read-only.
#[pyclass(frozen, name = "MailMergePreparedData")]
pub(crate) struct PyMailMergePreparedData {
    inner: oxoffice_docx::MailMergePreparedData,
}

/// Type payload for ``Document.set_content_control_type``.
#[pyclass(name = "ContentControlTypePayload", frozen, skip_from_py_object)]
#[derive(Clone)]
pub struct PyContentControlTypePayload {
    inner: oxoffice_docx::ContentControlTypePayload,
}

/// What ``Document.to_odt`` returns: the ODT file and the losses of the conversion.
#[pyclass(name = "OdtExportResult", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyOdtExportResult {
    bytes: Vec<u8>,
    diagnostics: Vec<PyOdtDiagnostic>,
}

/// What ``Document.to_rtf`` returns: the RTF file and the losses of the conversion.
#[pyclass(name = "RtfExportResult", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyRtfExportResult {
    bytes: Vec<u8>,
    diagnostics: Vec<PyRtfDiagnostic>,
}

/// What ``Document.to_epub`` returns: the EPUB file and the losses of the conversion.
#[pyclass(name = "EpubExportResult", frozen, eq, skip_from_py_object)]
#[derive(Clone, PartialEq, Eq)]
pub struct PyEpubExportResult {
    bytes: Vec<u8>,
    diagnostics: Vec<PyEpubDiagnostic>,
}
