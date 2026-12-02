//! The form marks of a paragraph's runs and the anchors of empty controls.

use super::*;

/// The anchors of the controls that draw no run: those that start before a
/// projected run, by run, and those after the last one.
pub(super) fn empty_control_anchors(
    ctx: &ParagraphContext<'_>,
    tables: &RunTables<'_>,
) -> (
    HashMap<usize, Vec<oxoffice_layout::FormMark>>,
    Vec<oxoffice_layout::FormMark>,
) {
    let &ParagraphContext {
        para,
        form_paragraph,
        ..
    } = ctx;
    let &RunTables {
        original_runs,
        ref inline_controls,
        ..
    } = tables;

    // An empty control draws no run: an anchor where it starts, in the
    // paragraph mark's font, gives its field a place on the line.
    let mut form_anchors: HashMap<usize, Vec<oxoffice_layout::FormMark>> = HashMap::new();
    let mut trailing_form_anchors = Vec::new();
    if let (Some(controls), Some(form)) = (inline_controls, form_paragraph) {
        let runs = para.source_runs();
        // By the source run, not the prepared one: a run holding a field is
        // laid out from a prepared copy.
        let mut projected_at: HashMap<*const CT_R, usize> = HashMap::new();
        for (index, projected) in original_runs.iter().enumerate() {
            projected_at
                .entry(std::ptr::from_ref(projected.run))
                .or_insert(index);
        }
        for (control, start) in para.source_control_starts() {
            let Some(field) = controls.empty_field(control) else {
                continue;
            };
            let mark = oxoffice_layout::FormMark {
                node: form.node,
                field,
            };
            match runs
                .get(start..)
                .unwrap_or_default()
                .iter()
                .find_map(|run| projected_at.get(&std::ptr::from_ref(*run)))
            {
                Some(index) => form_anchors.entry(*index).or_default().push(mark),
                None => trailing_form_anchors.push(mark),
            }
        }
    }
    (form_anchors, trailing_form_anchors)
}

/// The form field that draws a run, if one does.
pub(super) fn form_mark_of_run(
    ctx: &ParagraphContext<'_>,
    tables: &RunTables<'_>,
    display: &DisplayRun<'_>,
) -> Option<oxoffice_layout::FormMark> {
    let &ParagraphContext {
        form_paragraph,
        form_block,
        ..
    } = ctx;
    let &RunTables {
        legacy_marks,
        ref inline_controls,
        ..
    } = tables;
    let &DisplayRun {
        projected_index,
        projected,
        ..
    } = display;

    inline_controls
        .as_ref()
        .zip(projected.control)
        .and_then(|(controls, control)| controls.mark_of(control))
        .or(form_block.then_some(crate::forms::BLOCK_FIELD))
        .zip(form_paragraph)
        .map(|(field, paragraph)| oxoffice_layout::FormMark {
            node: paragraph.node,
            field,
        })
        .or_else(|| legacy_marks.get(&projected_index).copied())
}

/// Push the anchor of an empty control: the paragraph mark's segment, with
/// no height.
pub(super) fn push_form_anchor(
    ctx: &ParagraphContext<'_>,
    mark: oxoffice_layout::FormMark,
    items: &mut ParagraphItems,
    fm: &mut FontManager,
) -> Result<()> {
    let ParagraphItems {
        inline_items,
        multilingual_styles,
        ..
    } = items;

    let (anchor, kern) = paragraph_mark_segment(ctx, fm, Some(mark))?;
    let anchor = TextSegment {
        ascent: 0.0,
        descent: 0.0,
        ..anchor
    };
    multilingual_styles.insert(
        inline_items.len(),
        WordMultilingualStyle {
            kern,
            ..Default::default()
        },
    );
    inline_items.push(InlineItem::Text(anchor));
    Ok(())
}
