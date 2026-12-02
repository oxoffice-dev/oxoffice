//! The bookmarks of a paragraph: sources, markers and places on the block.

use super::*;

/// Record the paragraph as the source of each bookmark that opens in it.
pub(super) fn record_bookmark_sources(ctx: &ParagraphContext<'_>, num_state: &mut NumberingState) {
    let &ParagraphContext {
        para,
        input,
        source_node,
        block_before,
        block_after,
        ..
    } = ctx;

    if let Some(source_node) = source_node {
        for name in para
            .bookmark_markers
            .iter()
            .chain(block_before)
            .chain(block_after)
            .filter(|bookmark| opens_bookmark(input, bookmark))
            .filter_map(|bookmark| bookmark.name())
        {
            num_state.record_bookmark_source(name, source_node);
        }
    }
}

/// Push a marker for each bookmark a page reference targets that starts
/// before the projected run `projected_run_index`.
pub(super) fn push_targeted_bookmark_markers(
    items: &mut Vec<InlineItem>,
    styles: &mut HashMap<usize, WordMultilingualStyle>,
    markers: &[oxoffice_docx_oxml::text::BookmarkMarker],
    projected_run_index: usize,
    input: &LayoutInput,
    fm: &mut FontManager,
    source_node: Option<SourceNodeId>,
    char_offset: usize,
) -> Result<()> {
    let mut font_id = None;
    for marker in markers.iter().filter(|marker| {
        let marker_run_index = match input.revision_view {
            RevisionView::Accepted => marker.projected_run_index(),
            RevisionView::Tracked => marker.tracked_run_index(),
        };
        opens_bookmark(input, marker)
            && marker_run_index == projected_run_index
            && marker.name().is_some_and(|name| {
                document_has_page_ref(input, name) && bookmark_exists(input, name)
            })
    }) {
        if let Some(target) = marker.name().and_then(|name| page_ref_id(input, name)) {
            let resolved_font = match font_id {
                Some(font_id) => font_id,
                None => {
                    let resolved = fm.resolve_font_for_text(None, false, false, " ")?;
                    font_id = Some(resolved);
                    resolved
                }
            };
            push_structural_field_marker(
                items,
                styles,
                FieldKind::Target(target),
                resolved_font,
                source_node,
                None,
                char_offset,
            );
        }
    }
    Ok(())
}

/// Set the bookmarks of the finished block, with a marker or without.
pub(super) fn place_bookmarks(
    para: &CT_P,
    input: &LayoutInput,
    block_before: &[BookmarkMarker],
    block_after: &[BookmarkMarker],
    result: &mut ParagraphBlock,
) {
    // A bookmark that starts inside the paragraph and that a field or a link
    // targets has a marker there: it lands where the marker is drawn. The
    // others land at the top of the paragraph. A start with no end is no
    // bookmark and lands nowhere.
    result.bookmark_targets = para
        .bookmark_markers
        .iter()
        .filter(|bookmark| opens_bookmark(input, bookmark))
        .filter_map(|bookmark| bookmark.name())
        .filter_map(|name| page_ref_id(input, name).map(|target| (target, name)))
        .filter(|(_, name)| bookmark_exists(input, name))
        .map(|(target, name)| (target, name.to_owned()))
        .collect();
    result.bookmarks = para
        .bookmark_markers
        .iter()
        .chain(block_before)
        .chain(block_after)
        .filter(|bookmark| opens_bookmark(input, bookmark))
        .filter_map(|bookmark| bookmark.name())
        .filter(|name| {
            !result
                .bookmark_targets
                .iter()
                .any(|(_, marked)| marked.as_str() == *name)
        })
        .map(str::to_owned)
        .collect();
}
