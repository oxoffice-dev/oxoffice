//! What ends a paragraph: the items after its last run, and its mark.

use super::*;

/// The run properties of the paragraph mark.
pub(super) fn paragraph_mark_properties(ctx: &ParagraphContext<'_>) -> CT_RPr {
    let &ParagraphContext {
        styles,
        table_run_properties,
        para_style_id,
        direct_ppr,
        ..
    } = ctx;

    let mut equation_rpr =
        style_resolver::resolve_run_properties(para_style_id, None, styles, table_run_properties);
    if let Some(paragraph_mark_rpr) = direct_ppr.and_then(|ppr| ppr.rpr.as_ref()) {
        equation_rpr.merge_from(paragraph_mark_rpr);
    }
    equation_rpr
}

/// Push what follows the last run: the equations, bookmark markers and form
/// anchors left. Drops the line break of a last display equation.
pub(super) fn push_trailing_items(
    ctx: &ParagraphContext<'_>,
    equation_rpr: &CT_RPr,
    projected_run_count: usize,
    projection_char_offset: usize,
    trailing_form_anchors: Vec<oxoffice_layout::FormMark>,
    items: &mut ParagraphItems,
    fm: &mut FontManager,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<()> {
    let &ParagraphContext {
        para,
        available_width,
        input,
        source_node,
        ref current_bookmarks,
        ..
    } = ctx;
    let automatic_color = ctx.properties.automatic_color;
    let ParagraphItems {
        inline_items,
        multilingual_styles,
        equation_cursor,
        display_break,
        ..
    } = items;

    push_equations_before_order(
        para,
        usize::MAX,
        RawOrder::AfterRaw,
        equation_cursor,
        inline_items,
        fm,
        equation_rpr.sz.map(|hp| hp.to_pt()).unwrap_or(11.0),
        resolve_run_color(equation_rpr, input.theme.as_ref(), automatic_color),
        crate::math::RunFormatting {
            theme: input.theme.as_ref(),
            automatic: automatic_color,
        },
        available_width,
        input.math_properties.as_ref(),
        display_break,
        diagnostics,
    )?;

    push_targeted_bookmark_markers(
        inline_items,
        multilingual_styles,
        current_bookmarks,
        projected_run_count,
        input,
        fm,
        source_node,
        projection_char_offset,
    )?;
    drop_trailing_display_break(inline_items, multilingual_styles, *display_break);
    for mark in trailing_form_anchors {
        push_form_anchor(ctx, mark, items, fm)?;
    }
    Ok(())
}

/// Give the height of the paragraph mark to a paragraph that draws nothing:
/// to its anchors or its empty annotations, else to a caret pushed here.
pub(super) fn stand_on_paragraph_mark(
    ctx: &ParagraphContext<'_>,
    items: &mut ParagraphItems,
    fm: &mut FontManager,
) -> Result<()> {
    let &ParagraphContext {
        form_paragraph,
        form_block,
        ..
    } = ctx;
    let effective_ppr = &ctx.properties.effective_ppr;
    let ParagraphItems {
        inline_items,
        multilingual_styles,
        ..
    } = items;

    // An anchor takes no height beside other items, so the line is the one
    // the static export draws; a paragraph of empty controls only stands,
    // as an empty paragraph's caret does, on its mark's metrics.
    let is_anchor = |item: &InlineItem| {
        matches!(item, InlineItem::Text(segment)
            if segment.form_mark.is_some()
                && segment.text.is_empty()
                && segment.field_kind.is_none()
                && segment.field_source.is_none())
    };
    let only_anchors = !inline_items.is_empty() && inline_items.iter().all(is_anchor);
    if only_anchors {
        let (mark, _) = paragraph_mark_segment(ctx, fm, None)?;
        for item in inline_items.iter_mut() {
            if let InlineItem::Text(segment) = item {
                segment.ascent = mark.ascent;
                segment.descent = mark.descent;
            }
        }
    }
    // Empty annotated spans stand on the caret's metrics, an empty
    // control's anchor among them or not: it draws nothing and takes no
    // height, so the line is the one the static export draws.
    let attributed_empty_paragraph = inline_items.is_empty()
        || !only_anchors
            && inline_items.iter().enumerate().all(|(index, item)| {
                is_anchor(item)
                    || multilingual_styles
                        .get(&index)
                        .and_then(|style| style.annotation.as_ref())
                        .is_some_and(|annotation| {
                            annotation.kind == WordAnnotationRootKind::EmptySpan
                        })
            });
    if attributed_empty_paragraph {
        // A block form field holding only empty paragraphs has their caret
        // to stand on.
        let caret_mark = form_block
            .then_some(crate::forms::BLOCK_FIELD)
            .zip(form_paragraph)
            .map(|(field, paragraph)| oxoffice_layout::FormMark {
                node: paragraph.node,
                field,
            });
        let (caret, kern) = paragraph_mark_segment(ctx, fm, caret_mark)?;
        let (font_id, font_size) = (caret.font_id, caret.font_size);
        let metrics = fm.metrics(font_id, font_size)?;
        if inline_items.is_empty() {
            multilingual_styles.insert(
                inline_items.len(),
                WordMultilingualStyle {
                    kern,
                    ..Default::default()
                },
            );
            inline_items.push(InlineItem::Text(caret));
        } else {
            // These atomic roots stand in for the ordinary empty caret. A
            // baseline-bearing Group retains its supplied metrics during Word
            // restoration, so include the same external leading here. Exact
            // spacing retains the line breaker's original font metrics.
            let (ascent, descent) = if matches!(
                convert::line_spacing(effective_ppr),
                oxoffice_layout::LineSpacing::Exact(_)
            ) {
                (metrics.ascent, metrics.descent)
            } else {
                let word = fm.word_line_metrics(font_id, font_size)?;
                (word.ascent + word.line_gap, word.descent)
            };
            for item in inline_items.iter_mut() {
                if is_anchor(item) {
                    continue;
                }
                let InlineItem::Group {
                    height,
                    baseline,
                    group,
                    ..
                } = item
                else {
                    return Err(LayoutError::Layout(
                        "empty annotation lost its atomic root".into(),
                    ));
                };
                *height = ascent + descent;
                *baseline = Some(ascent);
                let [PositionedElement::Text(base)] = group.children.as_mut_slice() else {
                    return Err(LayoutError::Layout(
                        "empty annotation lost its base leaf".into(),
                    ));
                };
                base.origin.y = ascent;
            }
        }
    }
    Ok(())
}

/// Remove the line break that closes a display equation when nothing that
/// draws follows it in the paragraph.
///
/// A display equation stands on a line of its own, so it ends the line it is
/// on. At the end of the paragraph Word opens no further line: the paragraph
/// ends on the equation's line. Kept, the break would give the paragraph an
/// empty last line, measured like the equation line before it.
fn drop_trailing_display_break(
    items: &mut Vec<InlineItem>,
    styles: &mut HashMap<usize, WordMultilingualStyle>,
    display_break: Option<usize>,
) {
    let Some(index) = display_break else {
        return;
    };
    if !matches!(items.get(index), Some(InlineItem::LineBreak(_))) {
        return;
    }
    if !items[index + 1..].iter().all(draws_nothing) {
        return;
    }
    items.remove(index);
    styles.remove(&index);
    // Styles are keyed by item index: the markers after the break move down
    // one place, in ascending order so that each lands on a freed key.
    let mut keys = styles
        .keys()
        .copied()
        .filter(|key| *key > index)
        .collect::<Vec<_>>();
    keys.sort_unstable();
    for key in keys {
        if let Some(style) = styles.remove(&key) {
            styles.insert(key - 1, style);
        }
    }
}

/// What a paragraph mark draws: an empty segment in the mark's font, the
/// caret of an empty paragraph and the anchor of an empty form control.
/// The flag is whether the mark's font kerns.
pub(super) fn paragraph_mark_segment(
    ctx: &ParagraphContext<'_>,
    fm: &mut FontManager,
    form_mark: Option<oxoffice_layout::FormMark>,
) -> Result<(TextSegment, bool)> {
    let &ParagraphContext {
        input, source_node, ..
    } = ctx;
    let automatic_color = ctx.properties.automatic_color;

    let caret_rpr = paragraph_mark_properties(ctx);
    let font_size = caret_rpr.sz.map(|hp| hp.to_pt()).unwrap_or(11.0);
    let bold = caret_rpr.bold.unwrap_or(false);
    let italic = caret_rpr.italic.unwrap_or(false);
    // The caret of an empty paragraph draws no character, so it has no
    // slot of its own and keeps the ASCII one it has always used.
    let font_family = resolve_font_family(&caret_rpr, input.theme.as_ref(), WordFontSlot::Ascii);
    let font_id = fm.resolve_font_for_metrics(font_family.as_deref(), bold, italic)?;
    let metrics = fm.metrics(font_id, font_size)?;
    let segment = TextSegment {
        form_mark,
        text: String::new(),
        direction: TextDirection::Auto,
        source: source_node.map(|node| SourceSpan {
            node,
            char_start: 0,
            char_end: 0,
        }),
        font_id,
        measure_font: None,
        font_size,
        glyph_ids: Vec::new(),
        advances: Vec::new(),
        width: 0.0,
        ascent: metrics.ascent,
        descent: metrics.descent,
        line_gap: 0.0,
        color: resolve_run_color(&caret_rpr, input.theme.as_ref(), automatic_color),
        bold,
        italic,
        underline: None,
        strike: false,
        dstrike: false,
        highlight: None,
        baseline_offset: 0.0,
        hyperlink_url: None,
        field_kind: None,
        field_source: None,
        note: None,
        note_reference_source: None,
    };
    Ok((segment, style_resolver::word_kerning_enabled(&caret_rpr)))
}
