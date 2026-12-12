//! Paragraph layout: the entries, and the state their stages share.

use super::*;

mod bookmarks;
mod field_content;
mod field_values;
mod finish;
mod form_marks;
mod lines;
mod links;
mod numbering;
mod paragraph_mark;
mod projection;
mod properties;
mod run;
mod run_content;
mod run_text;

use bookmarks::{place_bookmarks, push_targeted_bookmark_markers, record_bookmark_sources};
use field_content::{push_field, push_sequence_context_markers, push_structural_field_marker};
use field_values::computed_layout_field;
pub(crate) use field_values::source_fields;
pub(super) use field_values::{drawn_legacy_checkbox, drawn_legacy_dropdown};
use finish::finish_block;
use form_marks::{empty_control_anchors, form_mark_of_run, push_form_anchor};
use lines::{break_lines, line_setup};
use links::{hyperlink_url_of_field, hyperlink_url_of_run, is_toc_entry, run_hyperlink_urls};
use numbering::push_numbering_marker;
use paragraph_mark::{
    paragraph_mark_properties, paragraph_mark_segment, push_trailing_items, stand_on_paragraph_mark,
};
use projection::{
    bind_prepared_runs, compute_fields, expand_stored_displays, prepare_runs, source_field_indices,
    stored_displays,
};
use properties::{record_heading, resolve_properties};
use run::layout_run;
use run_content::push_run_content;
use run_text::{east_asian_measure_font, push_text};

/// The source index of each field, by its address: the field of the
/// paragraph, and its copy in a prepared run.
type FieldIndices = HashMap<*const oxoffice_docx_oxml::text::Field, u32>;

/// The value a field computes and the kind it is substituted by after
/// pagination.
type ComputedField = (Option<String>, Option<FieldKind>);

/// What every stage reads: the paragraph, where it stands and its resolved
/// properties.
struct ParagraphContext<'a> {
    para: &'a CT_P,
    available_width: f64,
    styles: &'a CT_Styles,
    input: &'a LayoutInput,
    media: &'a MediaRegistry,
    source_node: Option<SourceNodeId>,
    table_run_properties: Option<&'a oxoffice_docx_oxml::properties::CT_RPr>,
    in_table_cell: bool,
    /// Set when the paragraph draws form marks.
    form_paragraph: Option<crate::forms::FormParagraph>,
    /// Whether a block control field encloses the paragraph.
    form_block: bool,
    /// The paragraph's bookmarks, the block markers it takes included.
    current_bookmarks: Vec<BookmarkMarker>,
    block_before: &'a [BookmarkMarker],
    block_after: &'a [BookmarkMarker],
    para_style_id: Option<&'a str>,
    direct_ppr: Option<&'a oxoffice_docx_oxml::properties::CT_PPr>,
    properties: ParagraphProperties,
}

/// The paragraph's effective properties and the values read from them.
struct ParagraphProperties {
    effective_ppr: CT_PPr,
    list_num_id: Option<u32>,
    list_ilvl: u32,
    base_direction: TextDirection,
    automatic_hyphenation: bool,
    grid_char_space_pt: f64,
    /// The line pitch of the section's grid. The paragraph's own lines take
    /// [`LineSetup::grid_line_pitch_pt`], which an exact line rule clears.
    section_line_pitch_pt: Option<f64>,
    shading: Option<Color>,
    /// The colour of text in the automatic colour, black or white.
    automatic_color: Color,
    toc_paragraph: bool,
}

/// The paragraph as a heading: its level, if it is one, and its text.
struct ParagraphHeading {
    heading_level: Option<u32>,
    heading_text: String,
}

/// The inline items pushed so far and what goes with them.
#[derive(Default)]
struct ParagraphItems {
    inline_items: Vec<InlineItem>,
    /// Word's facts about a text item, by item index.
    multilingual_styles: HashMap<usize, WordMultilingualStyle>,
    /// The budget of `FontManager::copy_font_request_context`, spent over
    /// the whole paragraph.
    requested_context_bytes: usize,
    requested_context_entries: usize,
    /// The next equation of the paragraph to push.
    equation_cursor: usize,
    /// The line break after the last display equation.
    display_break: Option<usize>,
    /// The spaces the line ends with so far, valid while `space_run_end` is
    /// the number of items pushed.
    space_run: usize,
    space_run_end: usize,
}

/// The stored results of the projected runs, by run.
struct StoredDisplays {
    /// The runs a field's stored result draws instead of the field's run.
    stored_caches: Vec<Option<Vec<StoredFieldRun>>>,
    stored_char_lengths: Vec<usize>,
    /// The legacy form field a whole run holds, by projected run: its stored
    /// result draws as ordinary runs, which take the field's mark.
    legacy_marks: HashMap<usize, oxoffice_layout::FormMark>,
}

/// One run to lay out: a projected run, or a run of its stored result.
struct DisplayRun<'a> {
    projected_index: usize,
    projected: ProjectedRun<'a>,
    projected_run_start: usize,
    /// Whether the run comes from a stored result.
    stored_cache: bool,
    /// Whether it is the first display run of its projected run.
    first: bool,
    stored_source: Option<FieldSource>,
    stored_field_kind: Option<FieldKind>,
    stored_occurrence: Option<WordFieldOccurrence>,
}

/// What a run is looked up in, made from all the runs of the paragraph.
struct RunTables<'a> {
    original_runs: &'a [ProjectedRun<'a>],
    /// The copy of each run that holds a field, its stored result normalised.
    prepared_runs: &'a [Option<CT_R>],
    field_indices: &'a FieldIndices,
    computed_fields: &'a HashMap<*const oxoffice_docx_oxml::text::Field, ComputedField>,
    /// The fields of the paragraph by source index, which a stored run names
    /// as the field that displays it.
    paragraph_fields: Vec<&'a oxoffice_docx_oxml::text::Field>,
    legacy_marks: &'a HashMap<usize, oxoffice_layout::FormMark>,
    /// The URL of each ordinary run inside a hyperlink.
    run_hyperlink_url: HashMap<usize, String>,
    inline_controls: Option<crate::forms::InlineControls<'a>>,
}

/// The resolved formatting of a run, or of one segment of a field's result.
struct RunFormat {
    effective_rpr: CT_RPr,
    font_size: f64,
    bold: bool,
    italic: bool,
    font_family: Option<String>,
    highlight: Option<Color>,
    color: Color,
    underline: Option<Underline>,
    strike: bool,
    dstrike: bool,
    baseline_offset: f64,
    font_id: FontId,
    measure_font: FontId,
    metrics: oxoffice_layout::FontMetrics,
}

/// One run while its content is pushed.
struct CurrentRun<'a> {
    display: DisplayRun<'a>,
    current_form_mark: Option<oxoffice_layout::FormMark>,
    current_hyperlink_url: Option<String>,
    toc_entry: bool,
    format: RunFormat,
}

/// How the paragraph's lines are broken and placed.
struct LineSetup {
    layout_direction: TextDirection,
    right_to_left: bool,
    ind_left: f64,
    ind_right: f64,
    jc: Option<oxoffice_layout::Align>,
    line_params: oxoffice_layout::LineBreakParams,
    paragraph_mark: Option<oxoffice_layout::FontMetrics>,
    /// The grid pitch the lines snap to, if they do.
    grid_line_pitch_pt: Option<f64>,
}

/// The paragraph's lines, with the shaped items they were broken from.
struct BrokenLines {
    lines: Vec<oxoffice_layout::LayoutLine>,
    inline_items: Vec<InlineItem>,
    paint: WordParagraphPaint,
}

/// Lay out one paragraph on a section character grid.
#[allow(clippy::too_many_arguments)]
pub(crate) fn layout_paragraph_with_grid(
    para: &CT_P,
    available_width: f64,
    styles: &CT_Styles,
    input: &LayoutInput,
    media: &MediaRegistry,
    fm: &mut FontManager,
    num_state: &mut NumberingState,
    diagnostics: &mut Vec<Diagnostic>,
    doc_grid: Option<&CT_DocGrid>,
) -> Result<ParagraphBlock> {
    layout_paragraph_with_source_and_table(
        para,
        available_width,
        styles,
        input,
        media,
        fm,
        num_state,
        diagnostics,
        None,
        None,
        None,
        None,
        None,
        None,
        doc_grid,
        false,
        None,
    )
    .map(|(block, _)| block)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn layout_paragraph_with_source_and_direction(
    para: &CT_P,
    available_width: f64,
    styles: &CT_Styles,
    input: &LayoutInput,
    media: &MediaRegistry,
    fm: &mut FontManager,
    num_state: &mut NumberingState,
    diagnostics: &mut Vec<Diagnostic>,
    source_node: Option<SourceNodeId>,
    navigation_node: Option<SourceNodeId>,
    doc_grid: Option<&CT_DocGrid>,
    form: Option<crate::forms::FormParagraph>,
) -> Result<(ParagraphBlock, TextDirection, WordParagraphPaint)> {
    let mut direction = TextDirection::Auto;
    let (block, paint) = layout_paragraph_with_source_and_table(
        para,
        available_width,
        styles,
        input,
        media,
        fm,
        num_state,
        diagnostics,
        source_node,
        navigation_node,
        None,
        None,
        None,
        Some(&mut direction),
        doc_grid,
        false,
        form,
    )?;
    Ok((block, direction, paint))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn layout_paragraph_with_source_in_table(
    para: &CT_P,
    available_width: f64,
    styles: &CT_Styles,
    input: &LayoutInput,
    media: &MediaRegistry,
    fm: &mut FontManager,
    num_state: &mut NumberingState,
    diagnostics: &mut Vec<Diagnostic>,
    source_node: Option<SourceNodeId>,
    table_properties: Option<&oxoffice_docx_oxml::properties::CT_PPr>,
    table_run_properties: Option<&oxoffice_docx_oxml::properties::CT_RPr>,
    cell_shading: Option<Color>,
    doc_grid: Option<&CT_DocGrid>,
    form: Option<crate::forms::FormParagraph>,
) -> Result<(ParagraphBlock, TextDirection, WordParagraphPaint)> {
    let mut direction = TextDirection::Auto;
    let (block, paint) = layout_paragraph_with_source_and_table(
        para,
        available_width,
        styles,
        input,
        media,
        fm,
        num_state,
        diagnostics,
        source_node,
        source_node,
        table_properties,
        table_run_properties,
        cell_shading,
        Some(&mut direction),
        doc_grid,
        true,
        form,
    )?;
    Ok((block, direction, paint))
}

#[allow(clippy::too_many_arguments)]
fn layout_paragraph_with_source_and_table(
    para: &CT_P,
    available_width: f64,
    styles: &CT_Styles,
    input: &LayoutInput,
    media: &MediaRegistry,
    fm: &mut FontManager,
    num_state: &mut NumberingState,
    diagnostics: &mut Vec<Diagnostic>,
    source_node: Option<SourceNodeId>,
    navigation_node: Option<SourceNodeId>,
    table_properties: Option<&oxoffice_docx_oxml::properties::CT_PPr>,
    table_run_properties: Option<&oxoffice_docx_oxml::properties::CT_RPr>,
    cell_shading: Option<Color>,
    reflow_direction_out: Option<&mut TextDirection>,
    doc_grid: Option<&CT_DocGrid>,
    in_table_cell: bool,
    // The main-story paragraph this is, from a caller that knows: other
    // stories, text boxes and cached copies draw no form marks.
    form: Option<crate::forms::FormParagraph>,
) -> Result<(ParagraphBlock, WordParagraphPaint)> {
    // Resolve paragraph properties
    let para_style_id = para.properties.as_ref().and_then(|p| p.style_id.as_deref());
    let properties = resolve_properties(
        para,
        para_style_id,
        styles,
        input,
        table_properties,
        cell_shading,
        doc_grid,
    );
    // Only a main-story or note paragraph draws form marks, named after its
    // own source node: a cached, header or text-box layout passes none.
    let form_paragraph = form.filter(|_| input.form_fields);
    let block_bookmarks = input.block_bookmarks();
    let (block_before, block_after) = block_bookmarks.markers(para);
    let ctx = ParagraphContext {
        para,
        available_width,
        styles,
        input,
        media,
        source_node,
        table_run_properties,
        in_table_cell,
        form_paragraph,
        // A paragraph inside a block control field: all it draws is the field's.
        form_block: form_paragraph.is_some_and(|paragraph| paragraph.block),
        current_bookmarks: block_bookmarks.paragraph_projection(para),
        block_before,
        block_after,
        para_style_id,
        direct_ppr: para.properties.as_deref(),
        properties,
    };
    let heading = record_heading(&ctx, navigation_node, num_state);
    record_bookmark_sources(&ctx, num_state);

    // Convert runs to inline items
    let mut items = ParagraphItems::default();
    push_numbering_marker(&ctx, &mut items, fm, num_state, diagnostics)?;

    // Process ordinary and revision-wrapped runs in their preserved order.
    let original_runs = project_paragraph_runs(para, input.revision_view);
    let mut field_indices = source_field_indices(&ctx);
    let (prepared_runs, original_indices) = prepare_runs(&original_runs, &field_indices)?;
    let projected_runs = bind_prepared_runs(
        &original_runs,
        &prepared_runs,
        &original_indices,
        &mut field_indices,
    );
    let computed_fields = compute_fields(
        &ctx,
        &projected_runs,
        &field_indices,
        num_state,
        diagnostics,
    );
    let stored = stored_displays(&ctx, &projected_runs, &field_indices, &computed_fields)?;
    let (display_runs, projection_char_offset) = expand_stored_displays(projected_runs, &stored);
    let tables = RunTables {
        original_runs: &original_runs,
        prepared_runs: &prepared_runs,
        field_indices: &field_indices,
        computed_fields: &computed_fields,
        paragraph_fields: if source_node.is_some() {
            source_fields(para)
        } else {
            Vec::new()
        },
        legacy_marks: &stored.legacy_marks,
        run_hyperlink_url: run_hyperlink_urls(para, input),
        inline_controls: form_paragraph
            .filter(|_| !para.content_controls.is_empty() || !para.revisions.is_empty())
            .map(|_| crate::forms::InlineControls::new(para)),
    };
    let (mut form_anchors, trailing_form_anchors) = empty_control_anchors(&ctx, &tables);
    for display in display_runs {
        layout_run(
            &ctx,
            &tables,
            display,
            &mut form_anchors,
            &mut items,
            fm,
            num_state,
            diagnostics,
        )?;
    }

    let equation_rpr = paragraph_mark_properties(&ctx);
    push_trailing_items(
        &ctx,
        &equation_rpr,
        original_runs.len(),
        projection_char_offset,
        trailing_form_anchors,
        &mut items,
        fm,
        diagnostics,
    )?;
    stand_on_paragraph_mark(&ctx, &mut items, fm)?;

    let setup = line_setup(&ctx, &equation_rpr, &items.inline_items, fm);
    if let Some(reflow_direction_out) = reflow_direction_out {
        *reflow_direction_out = setup.layout_direction;
    }
    let broken = break_lines(&ctx, &setup, items, fm)?;
    finish_block(ctx, heading, setup, broken, fm, num_state, diagnostics)
}
