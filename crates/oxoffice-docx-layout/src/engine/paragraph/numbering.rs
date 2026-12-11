//! The number or bullet of a list paragraph.

use super::*;

/// Advance the paragraph's list, record its number, and push the number and
/// the suffix after it.
pub(super) fn push_numbering_marker(
    ctx: &ParagraphContext<'_>,
    items: &mut ParagraphItems,
    fm: &mut FontManager,
    num_state: &mut NumberingState,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<()> {
    let &ParagraphContext {
        para,
        styles,
        input,
        source_node,
        table_run_properties,
        block_before,
        block_after,
        para_style_id,
        ..
    } = ctx;
    let effective_ppr = &ctx.properties.effective_ppr;
    let automatic_color = ctx.properties.automatic_color;
    let ParagraphItems {
        inline_items,
        multilingual_styles,
        requested_context_bytes,
        requested_context_entries,
        ..
    } = items;

    // Handle numbering marker
    if let (Some(num_id), Some(numbering)) = (effective_ppr.num_id, input.numbering.as_ref()) {
        let ilvl = effective_ppr.num_ilvl.unwrap_or(0);
        if let Some(marker) = style_resolver::generate_marker(num_id, ilvl, numbering, num_state) {
            if let Some(source_node) = source_node {
                num_state.record(source_node, &marker);
                for name in para
                    .bookmark_markers
                    .iter()
                    .chain(block_before)
                    .chain(block_after)
                    .filter(|bookmark| opens_bookmark(input, bookmark))
                    .filter_map(|bookmark| bookmark.name())
                {
                    num_state.record_bookmark(name, source_node, &marker);
                }
            }
            // Shape the marker text
            let marker_rpr = marker.marker_rpr;
            let marker_font_size = marker_rpr.sz.map(|hp| hp.to_pt()).unwrap_or_else(|| {
                style_resolver::resolve_run_properties(
                    para_style_id,
                    None,
                    styles,
                    table_run_properties,
                )
                .sz
                .map(|hp| hp.to_pt())
                .unwrap_or(11.0)
            });
            let marker_bold = marker_rpr.bold.unwrap_or(false);
            let marker_italic = marker_rpr.italic.unwrap_or(false);
            let marker_font_name =
                resolve_font_family(&marker_rpr, input.theme.as_ref(), WordFontSlot::Ascii);
            let marker_font_family = marker_font_name.as_deref();

            // Bullet glyphs are not in every font either, so the marker gets
            // the same coverage check as body text.
            let display_selection = if marker
                .marker_text
                .chars()
                .any(|character| (0xf000..=0xf0ff).contains(&(character as u32)))
            {
                fm.resolve_word_symbol_text(
                    marker_font_family,
                    marker_bold,
                    marker_italic,
                    &marker.marker_text,
                    false,
                )
            } else {
                fm.resolve_font_for_text(
                    marker_font_family,
                    marker_bold,
                    marker_italic,
                    &marker.marker_text,
                )
                .map(|id| (marker.marker_text.clone(), id))
            };
            if let Ok((display_text, font_id)) = display_selection
                && let Ok(shaped) = fm.shape_text_with_kerning(
                    font_id,
                    &display_text,
                    marker_font_size,
                    marker_rpr
                        .kern
                        .is_some_and(|threshold| threshold.to_pt() <= marker_font_size),
                )
            {
                let marker_measure_font =
                    fm.resolve_font_for_metrics(marker_font_family, marker_bold, marker_italic)?;
                let metrics = fm.metrics(marker_measure_font, marker_font_size)?;
                for message in fm.unknown_word_symbol_diagnostics(
                    font_id,
                    marker_font_family,
                    &marker.marker_text,
                    &display_text,
                ) {
                    push_unique_diagnostic(diagnostics, message);
                }
                // The number takes the fill of its level's run properties,
                // as a run does, and automatic ink contrasts with it.
                let marker_fill = run_fill(&marker_rpr);
                let color = marker_rpr
                    .color
                    .as_ref()
                    .filter(|c| c.as_str() != "auto")
                    .map(|c| Color::from_hex(c))
                    .unwrap_or_else(|| {
                        marker_fill.map_or(automatic_color, |fill| automatic_text_color(Some(fill)))
                    });

                // The level's run properties affect numbering ink, not the
                // counter or paragraph heading. The suffix keeps its normal
                // layout policy independently of hidden marker glyphs.
                if marker_rpr.vanish != Some(true) {
                    multilingual_styles.insert(
                        inline_items.len(),
                        WordMultilingualStyle {
                            kern: marker_rpr
                                .kern
                                .is_some_and(|threshold| threshold.to_pt() <= marker_font_size),
                            origin: WordInputOrigin::AtomicMarker,
                            requested_family: fm.copy_font_request_context(
                                marker_font_family,
                                requested_context_bytes,
                                requested_context_entries,
                            ),
                            ..Default::default()
                        },
                    );
                    inline_items.push(InlineItem::Marker(TextSegment {
                        form_mark: None,
                        text: display_text,
                        direction: TextDirection::Auto,
                        source: None,
                        font_id,
                        measure_font: Some(marker_measure_font),
                        font_size: marker_font_size,
                        glyph_ids: shaped.glyph_ids,
                        advances: shaped.advances,
                        width: shaped.width,
                        ascent: metrics.ascent,
                        descent: metrics.descent,
                        line_gap: 0.0,
                        color,
                        bold: marker_bold,
                        italic: marker_italic,
                        underline: None,
                        strike: false,
                        dstrike: false,
                        highlight: marker_fill,
                        baseline_offset: 0.0,
                        hyperlink_url: None,
                        field_kind: None,
                        field_source: None,
                        note: None,
                        note_reference_source: None,
                    }));
                }

                match marker.suffix {
                    ST_LvlSuffix::Tab => inline_items.push(InlineItem::Tab {
                        fill: None,
                        positional: None,
                    }),
                    ST_LvlSuffix::Space => {
                        multilingual_styles.insert(
                            inline_items.len(),
                            WordMultilingualStyle {
                                kern: marker_rpr
                                    .kern
                                    .is_some_and(|threshold| threshold.to_pt() <= marker_font_size),
                                ..Default::default()
                            },
                        );
                        let shaped = fm.shape_text_with_kerning(
                            font_id,
                            " ",
                            marker_font_size,
                            marker_rpr
                                .kern
                                .is_some_and(|threshold| threshold.to_pt() <= marker_font_size),
                        )?;
                        inline_items.push(InlineItem::Text(TextSegment {
                            form_mark: None,
                            text: " ".to_owned(),
                            direction: TextDirection::Auto,
                            source: None,
                            font_id,
                            measure_font: Some(marker_measure_font),
                            font_size: marker_font_size,
                            glyph_ids: shaped.glyph_ids,
                            advances: shaped.advances,
                            width: shaped.width,
                            ascent: metrics.ascent,
                            descent: metrics.descent,
                            line_gap: 0.0,
                            color,
                            bold: marker_bold,
                            italic: marker_italic,
                            underline: None,
                            strike: false,
                            dstrike: false,
                            highlight: marker_fill,
                            baseline_offset: 0.0,
                            hyperlink_url: None,
                            field_kind: None,
                            field_source: None,
                            note: None,
                            note_reference_source: None,
                        }));
                    }
                    ST_LvlSuffix::Nothing => {}
                }
            }
        }
    }
    Ok(())
}
