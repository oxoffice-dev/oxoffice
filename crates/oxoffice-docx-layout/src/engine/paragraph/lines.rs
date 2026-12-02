//! The lines of a paragraph: how they are set, their shaping and breaking.

use super::*;

/// Find the direction, indents, alignment and line parameters of the
/// paragraph, and the metrics of its mark.
pub(super) fn line_setup(
    ctx: &ParagraphContext<'_>,
    equation_rpr: &CT_RPr,
    inline_items: &[InlineItem],
    fm: &mut FontManager,
) -> LineSetup {
    let &ParagraphContext {
        available_width,
        input,
        ..
    } = ctx;
    let &ParagraphProperties {
        ref effective_ppr,
        base_direction,
        section_line_pitch_pt,
        ..
    } = &ctx.properties;

    let layout_direction = match base_direction {
        TextDirection::Auto => inferred_word_base_direction(inline_items),
        direction => direction,
    };
    // A right-to-left (`w:bidi`) paragraph starts on the right: Word reads
    // its left and right indents and alignments as start and end, so
    // `w:ind w:left` indents it from the right margin and `w:jc="left"`
    // aligns it on the right. Without `w:bidi`, they keep their plain sides,
    // whatever the script of the text.
    let right_to_left = effective_ppr.bidi == Some(true);
    let start_indent = effective_ppr.ind_left.or(effective_ppr.ind_start);
    let end_indent = effective_ppr.ind_right.or(effective_ppr.ind_end);
    let (left_indent, right_indent) = if right_to_left {
        (end_indent, start_indent)
    } else {
        (start_indent, end_indent)
    };
    let ind_left = left_indent.map(|t| t.to_pt()).unwrap_or(0.0);
    let ind_right = right_indent.map(|t| t.to_pt()).unwrap_or(0.0);
    let jc = convert::paragraph_alignment(effective_ppr.jc, right_to_left);

    // Line breaking
    let mut line_params =
        convert::line_break_params(effective_ppr, available_width, input.default_tab_stop);
    line_params.clamp_tabs_past_margin = input.clamp_tabs_past_margin;
    line_params.ind_left = ind_left;
    line_params.ind_right = ind_right;
    line_params.jc = jc;
    line_params.first_line_at_right = right_to_left;

    // A line holding only inline objects takes its proportional spacing from
    // the paragraph mark, whose run properties `equation_rpr` already are. A
    // mark whose font does not resolve adds none rather than failing a
    // paragraph whose runs all resolved.
    let paragraph_mark = {
        let family = resolve_font_family(equation_rpr, input.theme.as_ref(), WordFontSlot::Ascii);
        fm.resolve_font_for_metrics(
            family.as_deref(),
            equation_rpr.bold.unwrap_or(false),
            equation_rpr.italic.unwrap_or(false),
        )
        .and_then(|font_id| {
            fm.word_line_metrics(font_id, equation_rpr.sz.map_or(11.0, |hp| hp.to_pt()))
        })
        .ok()
    };
    // An exact `w:lineRule` is an author's absolute height and stays off the
    // grid, which is what Word does with the two together.
    let grid_line_pitch_pt =
        section_line_pitch_pt.filter(|_| effective_ppr.line_rule.as_deref() != Some("exact"));
    LineSetup {
        layout_direction,
        right_to_left,
        ind_left,
        ind_right,
        jc,
        line_params,
        paragraph_mark,
        grid_line_pitch_pt,
    }
}

/// Shape the items that need Word's multilingual layout and break them all
/// into lines of Word's height.
pub(super) fn break_lines(
    ctx: &ParagraphContext<'_>,
    setup: &LineSetup,
    items: ParagraphItems,
    fm: &mut FontManager,
) -> Result<BrokenLines> {
    let &ParagraphProperties {
        ref effective_ppr,
        base_direction,
        ..
    } = &ctx.properties;
    let &LineSetup {
        layout_direction,
        ref line_params,
        paragraph_mark,
        grid_line_pitch_pt,
        ..
    } = setup;
    let ParagraphItems {
        mut inline_items,
        multilingual_styles,
        ..
    } = items;

    let uses_multilingual_layout = base_direction != TextDirection::Auto
        || multilingual_styles
            .values()
            .any(|style| style.direction != TextDirection::Auto)
        || inline_items.iter().any(|item| {
            multilingual_candidate(item)
                .is_some_and(|segment| needs_word_multilingual_layout(&segment.text))
        });
    let uses_exact_word_baseline = uses_multilingual_layout
        && effective_ppr.line_rule.as_deref() == Some("exact")
        && effective_ppr.line_spacing.is_some();
    let structural_count = multilingual_styles
        .values()
        .filter(|style| style.origin == WordInputOrigin::Structural)
        .count();
    let mut producers = Vec::new();
    let mut language_bytes = None;
    let mut uniform_language_bytes = true;
    for (index, item) in inline_items.iter().enumerate() {
        if let InlineItem::Text(_) | InlineItem::Marker(_) | InlineItem::HyphenatedText { .. } =
            item
        {
            let style = multilingual_styles
                .get(&index)
                .ok_or_else(|| LayoutError::Layout("Word text lacks producer proof".into()))?;
            let language = match item {
                InlineItem::HyphenatedText { language, .. } => Some(language.clone()),
                _ => None,
            };
            let bytes = language.as_ref().map_or(0, String::len);
            if language_bytes.is_some_and(|previous| previous != bytes) {
                uniform_language_bytes = false;
            }
            language_bytes = Some(bytes);
            producers.push(WordLegacyProducer {
                kern: style.kern,
                language,
                structural: style.origin == WordInputOrigin::Structural,
                atomic_marker: style.origin == WordInputOrigin::AtomicMarker,
            });
        }
    }
    let mut paint = WordParagraphPaint {
        rich_layout: uses_multilingual_layout,
        plain_field_policy: Some((false, true)),
        structural_count,
        legacy_cache: (!uses_multilingual_layout && uniform_language_bytes).then_some(
            WordLegacyCache {
                language_bytes_per_span: language_bytes.unwrap_or(0),
                producers,
            },
        ),
        ..Default::default()
    };
    let shaped = shape_word_multilingual_items(
        fm,
        inline_items,
        &multilingual_styles,
        layout_direction,
        !line_params.wrap,
        uses_exact_word_baseline,
        !uses_multilingual_layout,
    )?;
    inline_items = shaped.items;
    paint.input_annotations = shaped.annotations;
    paint.field_occurrences = shaped.occurrences;
    let (mut lines, origins) = oxoffice_layout::line::break_into_lines_with_opaque_origins(
        &inline_items,
        line_params,
        fm,
        uses_multilingual_layout.then_some(layout_direction),
    )?;
    paint.bind_annotation_origins(&lines, &origins)?;
    let actual_structural = lines
        .iter()
        .flat_map(|line| &line.items)
        .filter(|item| match item {
            LineItem::Text(base) | LineItem::Marker(base) => {
                base.field_kind.is_some() || base.field_source.is_some()
            }
            _ => false,
        })
        .count();
    if actual_structural != paint.structural_count {
        return Err(LayoutError::Layout(
            "Word structural producer count changed in line breaking".into(),
        ));
    }
    convert::restore_word_line_heights(
        &mut lines,
        line_params.line_spacing,
        grid_line_pitch_pt,
        fm,
        paragraph_mark,
    );
    Ok(BrokenLines {
        lines,
        inline_items,
        paint,
    })
}
