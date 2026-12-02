//! The block of a laid-out paragraph.

use super::*;

/// Build the paragraph's block from its lines: spacing and breaks, heading,
/// bookmarks, anchored drawings and what a reflow needs.
pub(super) fn finish_block(
    ctx: ParagraphContext<'_>,
    heading: ParagraphHeading,
    setup: LineSetup,
    broken: BrokenLines,
    fm: &mut FontManager,
    num_state: &mut NumberingState,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<(ParagraphBlock, WordParagraphPaint)> {
    let ParagraphContext {
        para,
        styles,
        input,
        media,
        source_node,
        form_paragraph,
        block_before,
        block_after,
        properties,
        ..
    } = ctx;
    let ParagraphProperties {
        effective_ppr,
        list_num_id,
        list_ilvl,
        shading,
        ..
    } = properties;
    let ParagraphHeading {
        heading_level,
        heading_text,
    } = heading;
    let LineSetup {
        right_to_left,
        ind_left,
        ind_right,
        jc,
        line_params,
        paragraph_mark,
        grid_line_pitch_pt,
        ..
    } = setup;
    let BrokenLines {
        lines,
        inline_items,
        mut paint,
    } = broken;

    // Convert paragraph properties to layout values
    let space_before = effective_ppr.space_before.map(|t| t.to_pt()).unwrap_or(0.0);
    let space_after = effective_ppr.space_after.map(|t| t.to_pt()).unwrap_or(0.0);
    let keep_next = effective_ppr.keep_next.unwrap_or(false);
    let keep_lines = effective_ppr.keep_lines.unwrap_or(false);
    let page_break_before = effective_ppr.page_break_before.unwrap_or(false);
    let widow_control = effective_ppr.widow_control.unwrap_or(true);

    let mut result = block::build_paragraph_block(
        lines,
        space_before,
        space_after,
        effective_ppr.borders.map(|borders| *borders),
        shading,
        ind_left,
        ind_right,
        jc,
        keep_next,
        keep_lines,
        page_break_before,
        widow_control,
    );
    result.right_to_left = right_to_left;
    result.heading_level = heading_level;
    result.heading_text = heading_level.map(|_| heading_text);
    place_bookmarks(para, input, block_before, block_after, &mut result);
    result.change_bar = change_bar_color(para, input);
    result.list = list_num_id.map(|num_id| (num_id, list_ilvl.min(8) as u8));
    let (anchored, anchors) = collect_anchored_drawings(
        para,
        styles,
        input,
        media,
        fm,
        num_state,
        diagnostics,
        source_node,
        form_paragraph,
    )?;
    result.anchored = anchored;
    paint.anchors = anchors;
    // `inline_items` is finished with here and would otherwise be dropped, so
    // handing it to the reflow costs nothing but the memory it already holds.
    // `Engine::layout` frees it again unless the document wraps.
    result.reflow = Some(Box::new(block::ParagraphReflow {
        items: inline_items,
        params: line_params,
        grid_line_pitch_pt,
        paragraph_mark,
    }));
    Ok((result, paint))
}
