//! Text content elements: `CT_P` (paragraph), `CT_R` (run), `CT_Text`.

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use oxoffice_core::xml_reader::{NsReader, Reader};
use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};
use quick_xml::name::{Namespace, ResolveResult};
use quick_xml::{Writer, XmlVersion};

use crate::content_control::{CT_Sdt, SdtContent, SdtOwner};
use crate::drawing::CT_Drawing;
use crate::error::{OxmlError, Result};
use crate::math::OfficeMath;
use crate::namespace::{R_NS, matches_local_name};
use crate::numbering::{namespace_bindings, word_prefixes_at};
use crate::properties::{CT_PPr, CT_RPr, is_word_attribute, is_word_element};
use crate::raw_xml::{capture_element, capture_empty};
use crate::revision::{CT_Revision, RevisionKind};
use crate::ruby::CT_Ruby;
use crate::table::{CT_Row, CT_Tbl, CT_Tc, CellContent};

mod bindings;
mod emission;
mod owner_check;
mod run;
mod run_property_copies;
mod work;

pub(crate) use run_property_copies::{RunPropertyCursor, merge_run_property_copies};
#[doc(hidden)]
pub use run_property_copies::{RunPropertyRole, run_property_roles};

use bindings::{
    GeneratedWordPrefix, MC_NS, ROOT_ATTRIBUTES_ELEMENT, ROOT_BINDINGS, W14_NS, WP_NS,
    affected_source_dynamic_work, external_binding_indices_used_by_raw, namespace_declaration,
    needs_generated_word_binding, published_field_root_plan, published_field_roots_in,
    push_root_attribute_record_in, qualified_name_prefix, raw_with_root_bindings_in,
    retain_foreign_word_alias_declaration, write_retained_roots_final_transport,
};
pub(crate) use bindings::{
    ROOT_ATTRIBUTES_POSITION, ROOT_MC_BINDING, ROOT_R_BINDING, ROOT_WP_BINDING, RootBindingScope,
    XmlWriteRole, bindings_outside_retained_root, capture_root_attribute_record,
    emit_retained_roots, emit_retained_roots_in, emit_retained_roots_mapped_in,
    emitted_ancestor_scope, emitted_binding_scope, emitted_bindings, emitted_root_binding_scope,
    external_bindings_used_by_raw, field_scope_bindings, generated_subtree_end,
    generated_word_name, generated_word_start, generated_word_start_in, plan_w14_on_part_root,
    push_root_attribute_record, raw_namespace_declarations, raw_root_binding_scope,
    raw_with_external_bindings, raw_with_external_bindings_and_map, raw_with_external_bindings_in,
    restore_generated_word_binding, retained_binding_plan, retained_binding_work,
    retained_owner_work, retained_raw_roots, retained_root_plan, retained_source_envelope,
    root_attribute_value_prefixes, root_binding_scope, with_publication_bindings,
    write_raw_with_word_override_in,
};
pub use bindings::{
    W16DU_NS, declare_w14_on_part_root, declare_w16du_on_part_root, is_root_attribute_record,
};
use emission::{FieldXmlRecord, field_source_prefix};
pub(crate) use owner_check::{discard_checked_paragraph, validate_word_owner_fragment};
pub use run::{
    BreakClear, BreakType, CT_R, CommentRangeMarker, ComplexFieldHyperlink, HyperlinkSpan,
    RunContent, ST_PTabAlignment, ST_PTabLeader, ST_PTabRelativeTo, SpecialCharacter,
    hyperlink_revision_index,
};
use run::{
    ParsedHyperlinkAttributes, RAW_COMMENT_REFERENCE_FLAG, retained_comment_reference_id,
    run_xml_root, write_run_raw_source,
};
pub(crate) use run::{
    RunChildAction, RunChildPlan, SpecialRunValue, comment_reference_has_payload_attributes,
    decode_run_text_span, field_run, hyperlink_revision_slot, parse_run_raw,
    parse_run_raw_with_input, parse_run_raw_with_observation, parse_typed_special_run_child,
    started_reference_has_payload,
};
use work::{
    FieldOriginEntry, MappedFieldRange, OriginalFieldFacts, ParsedFieldCache, StoredSourceOrigin,
    TemplateFieldRegistry, TemplateParagraphTextLease, TemplateScalarBorrow, TemplateScalarOrigin,
    TemplateTextCloneLease, WordPayloadRange, WordPayloadTransport, admit_initial_field_capture,
    append_escaped_source, checked_field_scope_bytes, escaped_source_len, escaped_source_piece,
    field_argument_work, field_switch_work, initial_field_work_base, initial_field_work_bytes,
    legacy_field_work_bytes, template_word_scalar_input, template_word_text_input,
};
pub(crate) use work::{
    FinalWordBlock, ParsedWordRunTexts, ParsedWordText, TemplateParagraphCloneLease,
    TemplateWordEvent, TemplateWordOrigin, WordParagraphReadFacts, WordParagraphTextFacts,
    escaped_source, final_word_source, ordered_normalization_children, write_final_word_block,
    write_prepared_validation_xml,
};

mod field;
mod field_complex;
mod field_instruction;
mod field_legacy_form;
mod field_rewrite;
mod field_simple;
mod field_write;
mod written;

#[doc(hidden)]
pub use written::WrittenVisitor;

pub use field::FieldInstruction;
use field::{FIELD_CACHE_VALIDATION_SCOPE, cached_run_display};
use field_complex::{
    FieldSpanPart, field_break_type, field_span_parts, has_typed_boundary_inside,
    project_complex_fields,
};
pub(crate) use field_complex::{
    WordBlockComponent, WordBlockSourceMaps, WordExtraSourceMaps, WordParagraphReadOutput,
    inline_field_paragraph_from_facts, preflight_inline_field_copies, pure_complex_marker_run,
};
use field_instruction::{
    InstructionOperand, InstructionPart, classify_instruction_tokens, lex_field_text,
    parse_field_instruction, parse_instruction_syntax, switch_is_known_flag, switch_takes_argument,
};
pub use field_instruction::{
    NESTED_FIELD_STAND_IN, bibliography_option_switch_edits, bookmark_reference_span,
    bookmark_reference_spans, hyperlink_has_address, story_field_instruction_has_name,
};
use field_legacy_form::{
    InlineFieldParagraph, NestedEffectiveSegment, PhysicalRunSources, complex_outer_result_present,
    field_publication_bytes, legacy_form_author_parts, legacy_form_canonical_display,
    legacy_text_value_only_change, lenient_legacy_form_name, parse_legacy_form_data,
    rewrite_legacy_form_source, validate_legacy_form_authoring, write_legacy_form_ff_data,
    write_missing_legacy_result_region,
};
use field_rewrite::{
    CachedFieldSource, FieldSourcePiece, cached_field_source, cached_runs_need_typed_projection,
    field_attribute_source, field_source_has_unmodeled_semantic_attributes, field_source_lock,
    is_field_word_attribute, lexical_attribute_value_range, nested_instruction_source_edits,
    replace_typed_field_cache, scan_complex_source, source_has_note_reference_name,
    update_complex_field_source, update_complex_instruction_source, update_nested_field_sources,
    update_simple_field_source, usable_qualified_word_prefix, validate_cached_comment_ranges,
    write_field_lock_update, write_typed_cached_runs,
};
pub use field_simple::story_simple_field_is_typed;
pub(crate) use field_simple::{
    SimpleFieldHeader, SimpleOwnershipAction, ordered_paragraph_xml_in,
    paragraph_content_mapped_in, parse_simple_field, retain_ordered_field_source_identities,
    retain_ordered_field_source_identities_in, simple_ownership_action,
    source_has_ordered_field_owner,
};
use field_simple::{
    contiguous_ordered_result_runs, ordered_paragraph_mapped_xml_in, parse_empty_simple_field,
    parse_ordered_field_result, parse_simple_field_with_summary, replace_ordered_result_runs,
    replace_ordered_result_text,
};
use field_write::{
    FieldResultPart, FieldResultParts, canonical_instruction_text, capture_standalone_event,
    collect_story_complex_field_sources, instruction_contains_nested, instruction_for_write,
    instruction_source_identity_eq, instruction_structure_eq, is_xml_whitespace,
    needs_space_preservation, source_contains_own_bookmark, write_field, write_field_raw_output,
    write_field_result_content_inner, write_field_result_content_with_binding,
    write_field_result_run, write_field_text_with_source, write_field_with_result_properties,
    write_word_run_start,
};
pub(crate) use field_write::{write_mixed_field_run, write_published_run_field, write_run_field};

mod block_bookmarks;
pub use block_bookmarks::BlockBookmarks;
mod ref_cycles;
pub use ref_cycles::{
    bookmark_name_key, bookmarks_depending_on, field_ref_targets, same_bookmark_name,
};
mod paragraph_projection;
mod paragraph_read;
mod paragraph_write;

use paragraph_projection::{
    accepted_control_bookmark_projection, accepted_revision_bookmark_projection,
    append_nested_bookmark_projection, current_paragraph_bookmark_projection,
    element_prefix_has_binding, is_content_revision_element, is_element_in_namespace,
    parse_hyperlink_attributes, parse_hyperlink_children, prefixes_with_assumed_word_owner,
    sdt_content_bookmark_starts,
};
use paragraph_write::{safe_hyperlink_name, write_hyperlink_record};

mod accepted_runs;
mod accepted_text;
mod accepted_view;
mod boundary_items;
mod comment_text;
mod content_removal;
mod field_clone;
mod field_spans;
mod mark_join;
mod range_anchors;
mod raw_marks;
mod run_edits;
mod run_insertion;
mod run_removal;
mod run_wrappers;

pub(crate) use accepted_runs::append_accepted_paragraph_run_paths;
use accepted_runs::{
    accepted_paragraph_run_paths, accepted_paragraph_runs, accepted_revision_content,
    append_accepted_control_runs, append_accepted_inline_control, append_accepted_inline_paragraph,
    append_tracked_revision_runs, tracked_paragraph_runs, walk_tracked_paragraph,
};
use accepted_text::{append_accepted_text, append_current_run_text};
use accepted_view::{shifted_bookmarks, shifted_equations};
use range_anchors::comment_reference_run;
pub(crate) use raw_marks::{
    optional_word_attribute, raw_comment_marker_id, raw_comment_range_marker,
    remap_authored_bookmark_marker, required_word_i32_attribute, source_modeled_attributes,
    source_value_is_modeled,
};
use raw_marks::{push_comment_marker, range_marker_xml, raw_is_complex_field_part};
pub(crate) use run_wrappers::{
    boundary_owners, run_wrapper_paragraph, run_wrapper_paragraph_in, set_simple_field_source,
    set_simple_field_source_in, simple_field_source, with_run_wrapper_content,
    with_run_wrapper_content_in,
};
use run_wrappers::{is_run_wrapper, ordered_boundary_owners};

static NEXT_FIELD_SOURCE_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy)]
pub(crate) struct GeneratedWordName<'a> {
    prefix: GeneratedWordPrefix<'a>,
    declaration: bool,
}

/// Primitive root attribute facts. Namespace URIs remain borrowed from the
/// caller's binding owner until actual record emission.
pub(crate) struct RootAttributePlan {
    attributes: Vec<(String, String)>,
    used_prefixes: Vec<Vec<u8>>,
}

/// `CT_Text` — The text content of a run, with optional xml:space="preserve".
#[derive(Debug, Clone, PartialEq)]
pub struct CT_Text {
    pub text: String,
    pub preserve_space: bool,
}

impl CT_Text {
    pub fn new(text: &str) -> Self {
        CT_Text {
            text: text.to_string(),
            preserve_space: text.starts_with(' ') || text.ends_with(' '),
        }
    }

    /// Keep the first `at` characters and return the rest.
    ///
    /// Either part preserves space when the original did or when the split
    /// leaves a space at one of its ends.
    fn split_off_at(&mut self, at: usize) -> CT_Text {
        let byte = self
            .text
            .char_indices()
            .nth(at)
            .map_or(self.text.len(), |(byte, _)| byte);
        let rest = self.text.split_off(byte);
        let inherited = self.preserve_space;
        let preserve = |text: &str| inherited || text.starts_with(' ') || text.ends_with(' ');
        let rest = CT_Text {
            preserve_space: preserve(&rest),
            text: rest,
        };
        self.preserve_space = preserve(&self.text);
        rest
    }
}

/// A parsed Word field with its stored result and update marker.
#[derive(Debug)]
pub struct Field {
    pub instruction: FieldInstruction,
    pub cached_result: String,
    pub dirty: Option<bool>,
    locked: Option<bool>,
    /// Typed legacy form metadata retained below the begin `w:fldChar`.
    pub legacy_form: Option<LegacyFormFieldData>,
    legacy_form_parse_error: bool,
    /// Explicit reset default. Absent metadata stays `None`.
    legacy_reset_default: Option<LegacyFormFieldValue>,
    /// Borrowed text fallback for an absent result region.
    legacy_text_default: Option<String>,
    /// A physical result region is present, or a setter published one.
    legacy_result_published: bool,
    /// Last parent cache derived from children or from the imported source.
    /// A later direct parent assignment diverges from this baseline.
    derived_parent_cache: String,
    /// Authoring facts written on a new begin `w:ffData` only.
    legacy_author: Option<LegacyFormAuthor>,
    nested_order: Vec<NestedFieldPosition>,
    cached_fields: Vec<(std::ops::Range<usize>, Field)>,
    simple_cached_runs: Option<Vec<CT_R>>,
    typed_cached_runs: Option<Vec<CT_R>>,
    /// Checked complete source sizes for immutable authored baseline and current
    /// typed replacement. Baseline runs can remain shared after replacement.
    checked_payload_source_bytes: (usize, usize),
    typed_cached_comment_ranges: Vec<CommentRangeMarker>,
    parsed_cached_comment_ranges: Vec<CommentRangeMarker>,
    parsed_cached_runs: Option<Vec<CT_R>>,
    ordered_result: Option<OrderedFieldResult>,
    source: Arc<FieldSource>,
    // Inert movable producer identity. All interval facts belong to the
    // operation. Ordinary models and parsers have no receipt.
    template_word_receipt: Option<(std::sync::Weak<()>, usize)>,
    /// The physical run this field shares with text outside it, if any.
    span: Option<Arc<FieldRunSpan>>,
}

/// One current ordered stored owner. The outer Field retains its original locator.
#[derive(Debug, Clone)]
struct OrderedFieldResult {
    paragraph: Arc<CT_P>,
    source_range: std::ops::Range<usize>,
    normalized_xml: Arc<Vec<u8>>,
    normalized_cache: String,
    pending: bool,
    pending_payload: bool,
    pending_payload_source_bytes: usize,
}

/// The actual normalization phase selected before its candidate Field clone.
/// Child normalization and source emission still use their concrete producers.
struct OrderedNormalizationPlan<'a> {
    work: usize,
    field_changes: bool,
    cache_override: bool,
    requested: &'a str,
    source_context: Vec<(&'a str, &'a str)>,
}

struct ParsedFieldMetadata {
    legacy_form: Option<LegacyFormFieldData>,
    reset_default: Option<LegacyFormFieldValue>,
    text_default: Option<String>,
    parse_error: bool,
    result_published: bool,
    form: FieldForm,
}

/// The unchanged local formula split into actual input roles. These sizes do
/// not prove physical provenance or grant independent operation credit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NormalizationInputWork {
    retained_source: usize,
    scope: usize,
    current: usize,
    checked_payload: [usize; 2],
    stored_result: usize,
    pending_payload: usize,
}

#[derive(Default)]
pub(crate) struct FieldOriginRegistry {
    source_resource_refused: bool,
    source_resource_message: Option<String>,
    entries: std::collections::HashMap<usize, FieldOriginEntry>,
    sweep: std::collections::VecDeque<usize>,
    stored: std::collections::HashMap<usize, StoredSourceOrigin>,
    stored_sweep: std::collections::VecDeque<usize>,
    original_facts: std::collections::HashMap<OriginalFieldKey, Arc<OriginalFieldFacts>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct OriginalFieldKey {
    physical: Vec<(usize, usize, usize)>,
    // None denotes the actual simple-field opening. Some indexes the canonical
    // complex scanner's raw child slot inside this proved physical run.
    marker: Option<usize>,
}

/// One checked model ingress. Derived models never register another baseline.
/// This is the model-source branch of the operation context, not original OPC
/// correspondence. Original parser admission must supply its mapped branch.
pub(crate) struct WordOperationWork {
    constructor_allowance: usize,
    constructor_actions: usize,
    field_output_metric: bool,
    resource_refused: bool,
    current_inputs: HashSet<usize>,
    template_current_inputs: HashSet<usize>,
    retained_inputs: HashSet<usize>,
    stored_inputs: HashSet<usize>,
    original_current_inputs: HashSet<OriginalFieldKey>,
    original_source_ranges: std::collections::BTreeMap<(usize, usize), usize>,
    pub(crate) field_origins: Arc<std::sync::Mutex<FieldOriginRegistry>>,
    normalized_output: Arc<std::sync::Mutex<NormalizedOutputWork>>,
    template_word_capture: Option<Arc<std::sync::Mutex<TemplateWordCapture>>>,
    template_field_registry: Option<TemplateFieldRegistry>,
}

pub(crate) struct TemplateWordCapture {
    note_drawing_bindings: bool,
    text_origins: Arc<std::collections::HashMap<usize, (TemplateWordOrigin, usize)>>,
    produced_texts: std::collections::HashMap<usize, TemplateScalarOrigin>,
    returned_raw: std::collections::BTreeMap<usize, (usize, crate::document::WordSourceMap)>,
    raw_origins: Arc<std::collections::BTreeMap<usize, (usize, usize)>>,
    output: Arc<std::sync::Mutex<NormalizedOutputWork>>,
    fields: Arc<std::collections::HashMap<usize, TemplateScalarOrigin>>,
    receipts: Arc<std::sync::Mutex<std::collections::HashMap<usize, TemplateScalarOrigin>>>,
    scalar: Option<TemplateScalarBorrow>,
}

/// A selected operand plus the exact operation metadata anchor. This carries
/// no allowance and is only consumed at a real Word Text payload producer.
pub(crate) struct TemplateWordTextInput {
    origin: TemplateScalarOrigin,
    output: Arc<std::sync::Mutex<NormalizedOutputWork>>,
}

struct TemplateProducedText {
    run: usize,
    content: usize,
    origin: TemplateScalarOrigin,
}

struct NormalizedOutputWork {
    allowance: usize,
    emitted: usize,
    refused: bool,
    retained_revision: Option<RetainedRevisionRange>,
    new_field: bool,
    mapped_transport: Option<MappedFieldRange>,
    prepaid_xml: Option<RetainedRevisionRange>,
    // Only concrete final block/preservation publishers install this live role.
    // This is not an input identity or a Publication-wide exemption.
    final_validation_writer: Option<usize>,
    word_payload: Option<WordPayloadRange>,
    publication_field: bool,
}

pub(crate) struct PrepaidXmlTransport<'a> {
    _produced: &'a [u8],
    previous: Option<RetainedRevisionRange>,
    work: Arc<std::sync::Mutex<NormalizedOutputWork>>,
}

#[derive(Clone, Copy)]
struct RetainedRevisionRange {
    next: usize,
    end: usize,
}

/// Actual normalized XML bytes, distinct from unchanged captured transport.
pub(crate) struct NormalizedWordOutput {
    bytes: Vec<u8>,
    source_map: crate::document::WordSourceMap,
    local_limit: Option<usize>,
    field_only: bool,
    new_source_record: bool,
    final_writer: Option<usize>,
    word_capture: Option<Arc<std::sync::Mutex<TemplateWordCapture>>>,
    work: Arc<std::sync::Mutex<NormalizedOutputWork>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ParsedFieldSummary {
    affine: (usize, usize),
    maxima: (usize, usize),
}

/// Output work supplied only by an actual parent Field producer.
/// The metadata-only Arc does not own a model or source buffer.
pub(crate) struct FieldXmlEmission {
    enabled: bool,
    output: Arc<std::sync::Mutex<NormalizedOutputWork>>,
    word_capture: Option<Arc<std::sync::Mutex<TemplateWordCapture>>>,
}

// Actual sparse edits of one unchanged-cache source. The input bounds the
// number of reached End/DocType edits. Unchanged event gaps stay borrowed.
struct FieldXmlSourceRecord<'a> {
    original: &'a [u8],
    edits: Vec<FieldSourceEdit<'a>>,
}

/// One actual owned event buffer, reserved incrementally before each growth.
/// Ruby, controls and retained RPr attributes share this concrete producer.
pub(crate) struct FieldXmlStart<'a, 'name> {
    start: BytesStart<'name>,
    emission: Option<&'a FieldXmlEmission>,
    prepaid: bool,
    reserved: usize,
}

/// The model runs a physical field span was split into on read.
///
/// A run such as `Page {PAGE} of the report` holds text outside the field.
/// The reader turns it into sibling runs so every consumer sees that text,
/// and the writer puts the original bytes back while the runs are untouched.
#[derive(Debug, Clone)]
struct FieldRunSpan {
    /// The span's runs in order, `None` where a field of the span sits.
    runs: Vec<Option<CT_R>>,
    /// Where this field sits among `runs`.
    position: usize,
    /// Which field of the span this is, counted from the first.
    field_index: usize,
}

/// The bounded legacy form kind projected from `w:ffData`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyFormFieldKind {
    TextInput,
    CheckBox,
    DropDownList,
}

/// The current value stored by one legacy form field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegacyFormFieldValue {
    Text(String),
    Checked(bool),
    SelectedIndex(usize),
}

/// Supported metadata from one structurally valid `w:ffData` subtree.
///
/// Non-exhaustive: more `w:ffData` facts may join it without breaking
/// callers, who read it and never build it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct LegacyFormFieldData {
    pub name: Option<String>,
    pub enabled: bool,
    pub calculate_on_exit: bool,
    pub kind: LegacyFormFieldKind,
    pub value: LegacyFormFieldValue,
    pub choices: Vec<String>,
    pub max_length: Option<usize>,
    /// A checkbox's drawn size, `None` for the other kinds.
    pub checkbox_size: Option<LegacyCheckBoxSize>,
    /// `w:helpText`, what Word shows on F1.
    pub help_text: Option<LegacyFormInfoText>,
    /// A text input's kind, `None` for regular text, stated or not, and for
    /// the other kinds.
    pub text_input_type: Option<LegacyTextInputType>,
}

/// Help or status text stored on a legacy form field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegacyFormInfoText {
    /// Literal help or status text. An empty string is stored.
    Text(String),
    /// An AutoText entry name.
    AutoText(String),
}

/// The six stored text-input kinds. This crate does not evaluate them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyTextInputType {
    Regular,
    Number,
    Date,
    CurrentTime,
    CurrentDate,
    Calculated,
}

impl LegacyTextInputType {
    fn as_str(self) -> &'static str {
        match self {
            Self::Regular => "regular",
            Self::Number => "number",
            Self::Date => "date",
            Self::CurrentTime => "currentTime",
            Self::CurrentDate => "currentDate",
            Self::Calculated => "calculated",
        }
    }
}

/// Checkbox size for a newly authored legacy field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyCheckBoxSize {
    /// `w:sizeAuto`.
    Auto,
    /// Exact half-points from 0 through `u64::MAX`.
    HalfPoints(u64),
}

/// Shared legacy form options. Omitted help and status stay absent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacyFormFieldOptions {
    pub name: Option<String>,
    pub enabled: bool,
    pub calculate_on_exit: bool,
    pub help_text: Option<LegacyFormInfoText>,
    pub status_text: Option<LegacyFormInfoText>,
}

impl Default for LegacyFormFieldOptions {
    fn default() -> Self {
        Self {
            name: None,
            enabled: true,
            calculate_on_exit: false,
            help_text: None,
            status_text: None,
        }
    }
}

/// One complete legacy form definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegacyFormFieldDefinition {
    TextInput {
        input_type: LegacyTextInputType,
        default: Option<String>,
        value: String,
        max_length: Option<usize>,
        format: Option<String>,
    },
    CheckBox {
        size: LegacyCheckBoxSize,
        default: bool,
        checked: bool,
    },
    DropDownList {
        choices: Vec<String>,
        default_index: usize,
        selected_index: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LegacyFormAuthor {
    help_text: Option<LegacyFormInfoText>,
    status_text: Option<LegacyFormInfoText>,
    text_type: Option<LegacyTextInputType>,
    text_default: Option<String>,
    format: Option<String>,
    checkbox_size: Option<LegacyCheckBoxSize>,
    checkbox_default: Option<bool>,
    list_default: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NestedFieldPosition {
    Argument(usize),
    Switch(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub enum FieldArgument {
    Text(String),
    Nested(Box<Field>),
    /// One operand made of several pieces in source order, each `Text` or
    /// `Nested`, at least one of them `Nested`: `"Mr { MERGEFIELD Name }"`
    /// or `{ MERGEFIELD Qty }*2`. Word reads it as the pieces' values joined.
    Joined(Vec<FieldArgument>),
}

impl FieldArgument {
    /// The fields nested in this operand, in source order.
    #[doc(hidden)]
    pub fn nested_fields(&self) -> Vec<&Field> {
        match self {
            Self::Text(_) => Vec::new(),
            Self::Nested(field) => vec![field.as_ref()],
            Self::Joined(pieces) => pieces.iter().flat_map(Self::nested_fields).collect(),
        }
    }

    /// The fields nested in this operand, in source order.
    #[doc(hidden)]
    pub fn nested_fields_mut(&mut self) -> Vec<&mut Field> {
        match self {
            Self::Text(_) => Vec::new(),
            Self::Nested(field) => vec![field.as_mut()],
            Self::Joined(pieces) => pieces
                .iter_mut()
                .flat_map(Self::nested_fields_mut)
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FieldSwitch {
    pub name: String,
    pub argument: Option<FieldArgument>,
}

#[derive(Debug, Clone)]
enum FieldSource {
    New {
        original_instruction: FieldInstruction,
        form: FieldForm,
        cached_runs: Option<Vec<CT_R>>,
        original_cached_result: String,
        cached_segments: Vec<CachedDisplaySegment>,
    },
    Parsed {
        source_id: u64,
        owner_id: u64,
        form: FieldForm,
        raw_xml: Vec<u8>,
        publication_owned: Option<Vec<std::ops::Range<usize>>>,
        original_instruction: FieldInstruction,
        original_cached_result: String,
        cached_segments: Vec<CachedDisplaySegment>,
        original_dirty: Option<bool>,
        original_locked: Option<bool>,
        original_legacy_form: Option<LegacyFormFieldData>,
        original_result_published: bool,
        word_prefixes: Vec<String>,
    },
}

#[derive(Debug, Clone)]
struct CachedDisplaySegment {
    run_index: usize,
    text: String,
    properties: Option<CT_RPr>,
}

/// The representation used to serialize a Word field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldForm {
    /// One `w:fldSimple` element.
    Simple,
    /// Ordered begin, instruction, separate, result and end runs.
    Complex,
}

/// Read projection of a bookmark marker retained at a run boundary.
#[derive(Clone)]
pub struct BookmarkMarker {
    start: bool,
    id: Option<i32>,
    name: Option<String>,
    run_index: usize,
    raw_before: usize,
    projected_run_index: usize,
    tracked_run_index: usize,
    word_prefixes: Vec<String>,
    has_child_content: bool,
}

struct RunRawContext<'a, 'b> {
    foreign_word_namespace: Option<&'a str>,
    bindings: &'a [(String, String)],
    localized: &'a [(String, String)],
    source_context: Option<&'a [(&'a str, &'a str)]>,
    source_budget: Option<&'b mut usize>,
    emission: Option<&'a FieldXmlEmission>,
}

struct ParsedHyperlinkChildren {
    ordinary_runs: Vec<Option<crate::document::WordOrdinaryFact>>,
    runs: Vec<CT_R>,
    run_sources: Vec<Option<Vec<u8>>>,
    revisions: Vec<(usize, CT_Revision)>,
    extra_xml: Vec<(usize, usize, Vec<u8>)>,
    bookmark_markers: Vec<BookmarkMarker>,
    projected_run_count: usize,
    tracked_run_count: usize,
    run_maps: Vec<Option<Arc<crate::document::WordSourceMap>>>,
    text_facts: WordParagraphTextFacts,
    extra_maps: Vec<Option<Arc<crate::document::WordSourceMap>>>,
}

#[derive(Default)]
struct AcceptedBookmarkProjection {
    markers: Vec<BookmarkMarker>,
    projected_run_count: usize,
    tracked_run_count: usize,
}

struct WordProjectionSourceMaps {
    text_facts_enabled: bool,
    collect_properties: bool,
    ordinary_runs: Vec<Option<crate::document::WordOrdinaryFact>>,
    ordinary_controls: Vec<Vec<crate::document::WordOrdinaryFact>>,
    retained_control_slots: Option<Vec<usize>>,
    retained_revision_slots: Option<Vec<usize>>,
    texts: WordParagraphTextFacts,
    runs: Vec<Option<Arc<crate::document::WordSourceMap>>>,
    extras: Vec<Option<Arc<crate::document::WordSourceMap>>>,
    comments: Vec<Option<Arc<crate::document::WordSourceMap>>>,
    controls: Vec<Option<Arc<crate::document::WordSourceMap>>>,
    hyperlink_sources: Vec<Option<Arc<crate::document::WordSourceMap>>>,
    hyperlink_extras: Vec<Vec<Option<Arc<crate::document::WordSourceMap>>>>,
    registry: Arc<std::sync::Mutex<FieldOriginRegistry>>,
    initial_delivery: bool,
}

struct ComplexFieldProjection<'a> {
    source_maps: Option<&'a mut WordProjectionSourceMaps>,
    inline_complete_only: bool,
    legacy_consumed_owner: bool,
    run_coverage: Option<&'a mut Vec<std::ops::Range<usize>>>,
    runs: &'a mut Vec<CT_R>,
    run_sources: &'a mut Vec<Option<Vec<u8>>>,
    simple_field_summaries: &'a [(usize, ParsedFieldSummary)],
    extra_xml: &'a mut Vec<(usize, Vec<u8>)>,
    comment_ranges: &'a mut Vec<CommentRangeMarker>,
    comment_sources: &'a [(CommentRangeMarker, Vec<u8>)],
    control_sources: &'a [(usize, usize, usize, Vec<u8>)],
    hyperlink_sources: &'a [(usize, usize, Vec<u8>)],
    run_projection_ends: &'a [(usize, usize, usize)],
    bookmark_markers: &'a mut Vec<BookmarkMarker>,
    content_controls: &'a mut Vec<(usize, usize, usize, CT_Sdt)>,
    revisions: &'a mut Vec<(usize, usize, CT_Revision)>,
    hyperlinks: &'a mut Vec<HyperlinkSpan>,
    rubies: &'a mut Vec<CT_Ruby>,
    word_prefixes: &'a [String],
}

/// Where a run split puts the text-free content at its cut: tabs, breaks,
/// fields, drawings and raw children, which have no literal width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SplitEdge {
    /// With the text after the cut. A cut at either end of the run splits
    /// nothing.
    Plain,
    /// The cut starts a span: the text-free content before the span's first
    /// character stays in the first run, even at the start of the run.
    SpanStart,
    /// The cut ends a span: the text-free content after the span's last
    /// character goes to the second run, even at the end of the run.
    SpanEnd,
}

/// Where [`CT_R::split_point`] cuts a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunCut {
    /// Inside the text item at `index`, after `within` of its characters.
    Inside { index: usize, within: usize },
    /// Before the content item at `index`. The first run keeps the raw
    /// children positioned up to `head_raw` content items.
    Between { index: usize, head_raw: usize },
}

/// Why [`CT_P::split_run`] could not split a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RunSplitError {
    #[error("run index {run_index} is out of range for a paragraph with {run_count} runs")]
    RunOutOfRange { run_index: usize, run_count: usize },
    #[error("split offset {offset} exceeds a run's literal text length of {len} characters")]
    OffsetOutOfRange { offset: usize, len: usize },
    #[error("bookmark markers could not be projected after the split")]
    BookmarkProjection,
}

/// The range kind that [`CT_P::anchor_accepted_range`] writes.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeAnchor<'a> {
    /// Comment range markers, with the reference run right after the end.
    Comment(i32),
    /// Bookmark markers.
    Bookmark { id: i32, name: &'a str },
    /// Permission range with one selected editor or editor group.
    Permission {
        id: i32,
        editor: Option<&'a str>,
        group: Option<&'a str>,
    },
    /// Spelling or grammar proofing range, which has no numeric identifier.
    Proofing { kind: &'a str },
}

/// Why [`CT_P::anchor_accepted_range`] could not place a range exactly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RangeAnchorError {
    #[error("run boundary {boundary} exceeds the paragraph run count {run_count}")]
    OutOfRange { boundary: usize, run_count: usize },
    #[error("run range {start}..{end} ends before it starts")]
    Reversed { start: usize, end: usize },
    #[error("run range {start}..{end} crosses the edge of an inline content control")]
    CrossesControl { start: usize, end: usize },
    #[error(
        "run boundary {boundary} falls inside an inline content control, where a range that continues into another paragraph cannot start or end"
    )]
    InsideControl { boundary: usize },
    #[error("run boundary {boundary} falls inside a tracked insertion or move")]
    InsideRevision { boundary: usize },
    #[error("run boundary {boundary} sits next to a tracked change inside a hyperlink")]
    HyperlinkRevision { boundary: usize },
    #[error("range markers could not be written into the paragraph")]
    Write,
}

/// One physical place for a range marker.
#[derive(Debug, Clone, PartialEq, Eq)]
enum MarkerSite {
    /// A position among the paragraph-level children at a direct run boundary.
    Paragraph { boundary: usize, position: usize },
    /// A `w:sdtContent` child index in the inline control that `controls`
    /// reaches: a paragraph control index, then nested content indexes.
    Control { controls: Vec<usize>, index: usize },
}

/// A direct run boundary and a position among its paragraph-level children.
type ChildPosition = (usize, usize);

/// One paragraph-level child at a direct run boundary, in serialization order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BoundaryItem {
    Control(usize),
    Marker(usize),
    Raw(usize),
}

/// `CT_P` — A paragraph element containing runs and properties.
#[derive(Debug, Clone, PartialEq)]
#[allow(non_snake_case)]
pub struct CT_P {
    pub properties: Option<Box<CT_PPr>>,
    pub runs: Vec<CT_R>,
    /// Hyperlink spans referencing ranges of runs.
    pub hyperlinks: Vec<HyperlinkSpan>,
    /// Typed comment range boundaries at run insertion points.
    pub comment_ranges: Vec<CommentRangeMarker>,
    /// Typed projections of preserved bookmark markers.
    pub bookmark_markers: Vec<BookmarkMarker>,
    /// Unknown child elements captured as raw XML with their insertion position (run index).
    pub extra_xml: Vec<(usize, Vec<u8>)>,
    /// Typed run controls at
    /// `(run index, raw children before, comment markers before, control)`.
    pub content_controls: Vec<(usize, usize, usize, CT_Sdt)>,
    /// Read projections of revision wrappers retained at paragraph or hyperlink boundaries.
    pub revisions: Vec<(usize, usize, CT_Revision)>,
    /// Typed OfficeMath projections keyed by `(run boundary, raw child slot)`.
    pub equations: Vec<(usize, usize, OfficeMath)>,
    /// Ruby phonetic guides over half-open spans of [`Self::runs`].
    ///
    /// The base runs are ordinary paragraph runs, so text extraction, search
    /// and redaction see them without knowing about ruby. The phonetic runs
    /// stay inside the annotation, which is what keeps them out of every
    /// text projection.
    pub rubies: Vec<CT_Ruby>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum AcceptedOwnerOrder {
    BeforeRaw,
    Raw(usize),
    AfterRaw,
}

/// One recursive step to a visible accepted-view run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AcceptedRunPathSegment {
    /// A direct run index in the current paragraph or content control.
    Run(usize),
    /// A content-control index in the current paragraph or content control.
    ContentControl(usize),
    /// A revision index in the current paragraph or content control.
    Revision(usize),
}

/// A checked recursive address for one visible accepted-view run.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AcceptedRunPath {
    pub(crate) segments: Vec<AcceptedRunPathSegment>,
}

impl AcceptedRunPath {
    /// Return the recursive source steps for this run.
    pub fn segments(&self) -> &[AcceptedRunPathSegment] {
        &self.segments
    }
}

/// A content control or a revision wrapper at a run boundary of a paragraph.
#[derive(Clone, Copy)]
pub(crate) enum BoundaryOwner {
    /// An index into [`CT_P::content_controls`].
    ContentControl(usize),
    /// An index into [`CT_P::revisions`].
    Revision(usize),
    /// An index into [`CT_P::extra_xml`] of a smart tag or an inline custom
    /// XML element, see [`run_wrapper_paragraph`].
    Wrapper(usize),
}

/// The runs of a tracked walk, and where each content control starts among
/// them when the caller asks for it.
#[derive(Default)]
struct TrackedRuns<'a> {
    runs: Vec<&'a CT_R>,
    starts: Option<Vec<(&'a CT_Sdt, usize)>>,
}

/// A paragraph's accepted view, as [`CT_P::accepted_view_with_bookmarks`]
/// gives it.
#[doc(hidden)]
pub struct AcceptedView<'a> {
    /// The view: plain runs, hyperlink spans and equations.
    pub paragraph: Cow<'a, CT_P>,
    /// The run boundaries of its simple fields and wrappers, when asked.
    pub field_boundaries: Vec<usize>,
    /// The bookmarks that start in it, by run boundary in the view.
    pub bookmark_starts: Vec<(usize, String)>,
}

#[allow(non_snake_case)]
impl CT_P {
    pub fn new() -> Self {
        CT_P {
            properties: None,
            runs: Vec::new(),
            hyperlinks: Vec::new(),
            comment_ranges: Vec::new(),
            bookmark_markers: Vec::new(),
            extra_xml: Vec::new(),
            content_controls: Vec::new(),
            revisions: Vec::new(),
            equations: Vec::new(),
            rubies: Vec::new(),
        }
    }

    /// Report whether one raw paragraph carrier retains root attributes.
    #[doc(hidden)]
    pub fn raw_is_root_attributes(position: usize, raw: &[u8]) -> bool {
        position == ROOT_ATTRIBUTES_POSITION && is_root_attribute_record(raw)
    }

    pub(crate) fn from_empty_root(root: &BytesStart<'_>, word_prefixes: &[String]) -> Result<Self> {
        let mut paragraph = Self::new();
        if let Some(record) = capture_root_attribute_record(root, word_prefixes)? {
            paragraph.extra_xml.push((ROOT_ATTRIBUTES_POSITION, record));
        }
        Ok(paragraph)
    }

    /// Get the combined raw text of [`Self::runs`], each read by `CT_R::text`.
    ///
    /// It leaves out simple field results and tracked insertions.
    /// [`Self::accepted_text`] reads the text a reader of the document sees.
    pub fn text(&self) -> String {
        self.runs().iter().map(|run| run.text()).collect()
    }

    /// Return valid complex `HYPERLINK` fields projected into synthetic runs:
    /// those with an address, a bookmark (`\l`), or both.
    pub fn complex_field_hyperlinks(&self) -> Vec<ComplexFieldHyperlink> {
        self.runs
            .iter()
            .enumerate()
            .filter_map(|(run_index, run)| {
                let [RunContent::Field(field)] = run.content.as_slice() else {
                    return None;
                };
                if !field.is_parsed_complex()
                    || field.dirty == Some(true)
                    || field.cached_result.is_empty()
                    || field.instruction.name != "HYPERLINK"
                {
                    return None;
                }
                let target = field.instruction.arguments.iter().find_map(|argument| {
                    let FieldArgument::Text(target) = argument else {
                        return None;
                    };
                    (!target.is_empty()).then(|| target.clone())
                });
                let anchor = field.instruction.switches.iter().find_map(|switch| {
                    let Some(FieldArgument::Text(anchor)) = &switch.argument else {
                        return None;
                    };
                    (switch.name == "l" && !anchor.is_empty()).then(|| anchor.clone())
                });
                (target.is_some() || anchor.is_some()).then_some(ComplexFieldHyperlink {
                    run_start: run_index,
                    run_end: run_index + 1,
                    target,
                    anchor,
                })
            })
            .collect()
    }

    /// Return direct and content-control-wrapped runs in document order.
    pub fn runs(&self) -> Vec<&CT_R> {
        let mut runs = Vec::new();
        self.collect_runs(&mut runs);
        runs
    }

    /// Borrow typed source runs in physical order, including revision owners.
    /// Deleted runs reserve identity but selection remains the caller's job.
    /// Opaque wrapper XML does not become a typed source.
    #[doc(hidden)]
    pub fn source_runs(&self) -> Vec<&CT_R> {
        tracked_paragraph_runs(self)
    }

    /// Where each content control starts among [`Self::source_runs`]: the
    /// number of source runs before it, nested controls included, in the
    /// order the walk meets them. A control with no run starts where the
    /// next run would sit, so it still has a place.
    #[doc(hidden)]
    pub fn source_control_starts(&self) -> Vec<(&CT_Sdt, usize)> {
        let mut output = TrackedRuns {
            runs: Vec::new(),
            starts: Some(Vec::new()),
        };
        walk_tracked_paragraph(self, &mut output);
        output.starts.unwrap_or_default()
    }

    /// Return the text of the accepted view, as `Paragraph::text` reads it:
    /// the text of [`Self::accepted_bookmark_runs`], and that of the runs
    /// inside smart tags, inline custom XML elements and simple fields, in
    /// document order, nested ones included. The runs of a wrapper inside a
    /// content control, a revision or a hyperlink are not read. A legacy
    /// drop-down that stores no result reads its selected entry, as Word
    /// shows it ([`Field::reader_display`]).
    #[doc(hidden)]
    pub fn accepted_text(&self) -> String {
        let mut text = String::new();
        append_accepted_text(self, &mut text);
        text
    }

    /// Return the text of hyperlink `index` as a reader sees it: its runs
    /// with their field results, and the runs of the tracked insertions inside
    /// it, in document order. Tracked deletions are left out.
    #[doc(hidden)]
    pub fn accepted_hyperlink_text(&self, index: usize) -> String {
        let mut text = String::new();
        let Some(hyperlink) = self.hyperlinks.get(index) else {
            return text;
        };
        let start = hyperlink.run_start.min(self.runs.len());
        let end = hyperlink.run_end.clamp(start, self.runs.len());
        // This hyperlink's revisions, taken once rather than at each boundary.
        let revisions = self
            .revisions
            .iter()
            .filter(|(_, slot, _)| hyperlink_revision_index(*slot) == Some(index))
            .collect::<Vec<_>>();
        for boundary in start..=end {
            for (_, _, revision) in revisions.iter().filter(|(at, _, _)| *at == boundary) {
                if let Some(content) = accepted_revision_content(revision) {
                    append_accepted_text(content, &mut text);
                }
            }
            if boundary < end {
                append_current_run_text(&self.runs[boundary], &mut text, &mut |_| true);
            }
        }
        text
    }

    /// Remap facade-authored bookmark marker ids without reserializing any
    /// unrelated preserved child XML.
    #[doc(hidden)]
    pub fn remap_authored_bookmark_ids(
        &mut self,
        remap: &std::collections::HashMap<i32, i32>,
    ) -> bool {
        for (_, raw) in &mut self.extra_xml {
            remap_authored_bookmark_marker(raw, remap);
        }
        // Markers anchored inside an inline control are its content children.
        for (_, _, _, control) in &mut self.content_controls {
            control.remap_authored_bookmark_ids(remap);
        }
        self.refresh_bookmark_projection()
    }

    fn refresh_bookmark_projection(&mut self) -> bool {
        let mut word_prefixes = vec![
            "w".to_owned(),
            format!("\0r\0{R_NS}"),
            format!("\0mc\0{}", crate::namespace::MC_NS),
        ];
        // Inline controls keep the source prefix of their preserved runs,
        // which the isolated paragraph no longer declares.
        for prefix in self
            .bookmark_markers
            .iter()
            .flat_map(|marker| marker.word_prefixes.iter())
            .chain(
                self.content_controls
                    .iter()
                    .flat_map(|(_, _, _, control)| control.word_prefixes()),
            )
        {
            if !word_prefixes.contains(prefix) {
                word_prefixes.push(prefix.clone());
            }
        }
        let mut raw = Vec::new();
        if self.to_xml(&mut Writer::new(&mut raw)).is_err() {
            return false;
        }
        let mut reader = Reader::from_reader(raw.as_slice());
        reader.config_mut().trim_text(false);
        let mut buffer = Vec::new();
        loop {
            match reader.read_event_into(&mut buffer) {
                Ok(Event::Start(start)) if matches_local_name(start.name().as_ref(), b"p") => {
                    let Ok(parsed) = CT_P::from_xml_with_prefixes(&mut reader, &word_prefixes)
                    else {
                        return false;
                    };
                    self.bookmark_markers = parsed.bookmark_markers;
                    return true;
                }
                Ok(Event::Eof) | Err(_) => return false,
                Ok(_) => {}
            }
            buffer.clear();
        }
    }

    /// Validate borrowed owners before cloning or serializing this paragraph.
    #[doc(hidden)]
    pub fn validate_resource_limits(&self) -> Result<()> {
        crate::document::admit_word_model(crate::document::WordOwner::Paragraph(self))
    }

    pub(crate) fn collect_runs<'a>(&'a self, runs: &mut Vec<&'a CT_R>) {
        for index in 0..=self.runs.len() {
            for (_, _, _, sdt) in self
                .content_controls
                .iter()
                .filter(|(at, _, _, _)| *at == index)
            {
                sdt.collect_runs(runs);
            }
            if let Some(run) = self.runs.get(index) {
                runs.push(run);
            }
        }
    }

    pub(crate) fn collect_controls<'a>(&'a self, controls: &mut Vec<&'a CT_Sdt>) {
        for (_, _, _, sdt) in &self.content_controls {
            controls.push(sdt);
            sdt.collect_controls(SdtOwner::Inline, controls);
        }
    }
}

struct FieldSourceEdit<'a> {
    source_bytes: usize,
    range: std::ops::Range<usize>,
    replacement: Vec<FieldSourcePiece<'a>>,
    replacement_bytes: usize,
    projected: usize,
}

fn raw_element_has_child_content(raw: &[u8]) -> bool {
    let mut reader = Reader::from_reader(raw);
    reader.config_mut().trim_text(false);
    let mut buffer = Vec::new();
    let mut depth = 0usize;
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(_)) => {
                if depth > 0 {
                    return true;
                }
                depth += 1;
            }
            Ok(Event::Empty(_)) if depth > 0 => return true,
            Ok(Event::Text(text))
                if depth > 0 && !text.as_ref().iter().all(u8::is_ascii_whitespace) =>
            {
                return true;
            }
            Ok(Event::CData(text))
                if depth > 0 && !text.as_ref().iter().all(u8::is_ascii_whitespace) =>
            {
                return true;
            }
            Ok(Event::GeneralRef(reference)) if depth > 0 => match reference.resolve_char_ref() {
                Ok(Some(character)) if !character.is_ascii_whitespace() => return true,
                Ok(Some(_)) => {}
                Ok(None) => return true,
                Err(_) => return false,
            },
            Ok(Event::End(_)) => depth = depth.saturating_sub(1),
            Ok(Event::Eof) | Err(_) => return false,
            _ => {}
        }
        buffer.clear();
    }
}

fn raw_xml_count_at(extra_xml: &[(usize, Vec<u8>)], run_index: usize) -> usize {
    extra_xml
        .iter()
        .filter(|(position, raw)| *position == run_index && !is_xml_whitespace(raw))
        .count()
}

fn common_prefix_len(left: &[AcceptedRunPathSegment], right: &[AcceptedRunPathSegment]) -> usize {
    left.iter()
        .zip(right)
        .take_while(|(left, right)| left == right)
        .count()
}

fn attribute_in_namespace(name: &[u8], local: &[u8], namespace: &str, scope: &[String]) -> bool {
    let Some(separator) = name.iter().position(|byte| *byte == b':') else {
        return false;
    };
    if name.get(separator + 1..) != Some(local) {
        return false;
    }
    let prefix = &name[..separator];
    let bound_namespace = scope.iter().find_map(|binding| {
        binding
            .strip_prefix('\0')
            .and_then(|binding| binding.split_once('\0'))
            .filter(|(candidate, _)| candidate.as_bytes() == prefix)
            .map(|(_, value)| value)
    });
    match bound_namespace {
        Some(value) => value == namespace,
        None if namespace == crate::namespace::W_NS => {
            scope.iter().any(|candidate| candidate.as_bytes() == prefix)
        }
        None => false,
    }
}

struct ParagraphBoundary<'a> {
    role: XmlWriteRole,
    emission: Option<&'a FieldXmlEmission>,
    source_context: Option<&'a [(&'a str, &'a str)]>,
    extra_xml: &'a [(usize, Vec<u8>)],
    extra_maps: Option<&'a WordExtraSourceMaps>,
    content_controls: &'a [(usize, usize, usize, CT_Sdt)],
    markers: &'a [CommentRangeMarker],
    hyperlinks: &'a [HyperlinkSpan],
    revisions: &'a [(usize, usize, CT_Revision)],
    equations: &'a [(usize, usize, OfficeMath)],
}

struct InstructionToken {
    argument: InstructionOperand,
    quoted: bool,
    source_span: Option<std::ops::Range<usize>>,
    well_formed: bool,
}

/// Shared lexer/classifier output, independent of recursively owned fields.
#[derive(Debug, Clone)]
struct InstructionSyntax {
    raw: String,
    name: String,
    arguments: Vec<InstructionOperand>,
    switches: Vec<(String, Option<InstructionOperand>)>,
    nested_order: Vec<NestedFieldPosition>,
    /// Scope-independent scalar work, with overflow deferred until admission.
    instruction_work: Option<usize>,
}

impl Default for CT_P {
    fn default() -> Self {
        Self::new()
    }
}
