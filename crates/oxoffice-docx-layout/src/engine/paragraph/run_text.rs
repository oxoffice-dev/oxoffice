//! The text of a run.

use super::*;

/// The longest run of spaces laid out. Spaces that end a line hang past it
/// and never wrap, so a run wider than a line only has to be wider than the
/// widest page (22 inches, 1 584 points) at the narrowest space a font size
/// of half a point gives, which 65 536 spaces are many times over. A longer
/// run is laid out at this length, so that a line of millions of spaces is
/// not millions of glyphs.
const MAX_SPACE_RUN: usize = 65_536;

/// `text` with each run of spaces cut to [`MAX_SPACE_RUN`], a note in
/// `diagnostics` saying so.
fn bound_space_runs(text: String, diagnostics: &mut Vec<Diagnostic>) -> String {
    if text.len() <= MAX_SPACE_RUN {
        return text;
    }
    let mut bounded = String::new();
    let mut run = 0usize;
    let mut cut = 0usize;
    for (index, character) in text.char_indices() {
        if character == ' ' {
            run += 1;
            if run > MAX_SPACE_RUN {
                if cut == 0 {
                    bounded.reserve(text.len().min(2 * MAX_SPACE_RUN));
                    bounded.push_str(&text[..index]);
                }
                cut += 1;
                continue;
            }
        } else {
            run = 0;
        }
        if cut > 0 {
            bounded.push(character);
        }
    }
    if cut == 0 {
        return text;
    }
    diagnostics.push(Diagnostic {
        message: format!(
            "{cut} spaces beyond the first {MAX_SPACE_RUN} of a run of spaces are not laid out: \
             spaces that end a line hang past it, and a run that long is wider than any page"
        ),
    });
    bounded
}

/// Push one text of a run: annotated, when its formatting asks for it, else
/// shaped as one segment.
pub(super) fn push_text(
    ctx: &ParagraphContext<'_>,
    current: &CurrentRun<'_>,
    ct_text: &oxoffice_docx_oxml::text::CT_Text,
    content_char_start: usize,
    items: &mut ParagraphItems,
    fm: &mut FontManager,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<()> {
    let &ParagraphContext {
        input, source_node, ..
    } = ctx;
    let &ParagraphProperties {
        automatic_hyphenation,
        grid_char_space_pt,
        ..
    } = &ctx.properties;
    let &DisplayRun {
        stored_cache,
        stored_source,
        stored_field_kind,
        stored_occurrence,
        ..
    } = &current.display;
    let &CurrentRun {
        current_form_mark,
        ref current_hyperlink_url,
        ..
    } = current;
    let &RunFormat {
        ref effective_rpr,
        font_size,
        bold,
        italic,
        ref font_family,
        highlight,
        color,
        underline,
        strike,
        dstrike,
        baseline_offset,
        font_id,
        measure_font,
        metrics,
    } = &current.format;

    let text = if effective_rpr.caps == Some(true) {
        ct_text.text.to_uppercase()
    } else {
        ct_text.text.clone()
    };
    let text = bound_space_runs(text, diagnostics);

    if text.is_empty() && stored_source.is_none() && stored_field_kind.is_none() {
        return Ok(());
    }

    let source = if !stored_cache && text == ct_text.text {
        source_node.and_then(|node| {
            let char_start = u32::try_from(content_char_start).ok()?;
            let char_end = u32::try_from(content_char_start + ct_text.text.chars().count()).ok()?;
            Some(SourceSpan {
                node,
                char_start,
                char_end,
            })
        })
    } else {
        None
    };

    if push_annotated_text(ctx, current, &text, source, items, fm, diagnostics)? {
        return Ok(());
    }
    let ParagraphItems {
        inline_items,
        multilingual_styles,
        requested_context_bytes,
        requested_context_entries,
        ..
    } = items;

    let mut shaped = fm.shape_text_with_kerning(
        font_id,
        &text,
        font_size,
        style_resolver::word_kerning_enabled(effective_rpr),
    )?;

    // Apply character spacing from run properties, plus the
    // section character grid when one is in force.
    let extra = word_character_advance_pt(effective_rpr, grid_char_space_pt);
    if extra != 0.0 {
        for advance in &mut shaped.advances {
            *advance += extra;
        }
        shaped.width += extra * shaped.advances.len() as f64;
    }

    let segment = TextSegment {
        form_mark: current_form_mark,
        text,
        direction: TextDirection::Auto,
        source,
        font_id,
        measure_font: Some(measure_font),
        font_size,
        glyph_ids: shaped.glyph_ids,
        advances: shaped.advances,
        width: shaped.width,
        ascent: metrics.ascent,
        descent: metrics.descent,
        line_gap: 0.0,
        color,
        bold,
        italic,
        underline,
        strike,
        dstrike,
        highlight,
        baseline_offset,
        hyperlink_url: current_hyperlink_url.clone(),
        field_kind: stored_field_kind,
        field_source: stored_source,
        note: None,
        note_reference_source: None,
    };
    let item_index = inline_items.len();
    multilingual_styles.insert(
        item_index,
        WordMultilingualStyle {
            occurrence: stored_occurrence,
            annotation: None,
            kern: style_resolver::word_kerning_enabled(effective_rpr),
            origin: if stored_field_kind.is_some() {
                WordInputOrigin::PlainField
            } else {
                WordInputOrigin::Text
            },
            requested_family: fm.copy_font_request_context(
                font_family.as_deref(),
                requested_context_bytes,
                requested_context_entries,
            ),
            east_asian_measure_font: east_asian_measure_font(
                fm,
                effective_rpr,
                input.theme.as_ref(),
                &segment.text,
            )?,
            language: effective_rpr.language.clone(),
            language_east_asia: effective_rpr.language_east_asia.clone(),
            language_bidi: effective_rpr.language_bidi.clone(),
            direction: word_text_direction(effective_rpr.rtl),
            spacing: word_character_advance_pt(effective_rpr, grid_char_space_pt),
        },
    );
    if automatic_hyphenation
        && !stored_cache
        && let Some(language) = effective_rpr.language.as_ref()
    {
        inline_items.push(InlineItem::HyphenatedText {
            segment,
            language: language.clone(),
        });
    } else {
        inline_items.push(InlineItem::Text(segment));
    }
    Ok(())
}

/// Push a text as an annotation: an empty field result that stands for one,
/// East Asian combined or vertical text, or emphasis marks. Returns whether
/// it did.
fn push_annotated_text(
    ctx: &ParagraphContext<'_>,
    current: &CurrentRun<'_>,
    text: &str,
    source: Option<SourceSpan>,
    items: &mut ParagraphItems,
    fm: &mut FontManager,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<bool> {
    let grid_char_space_pt = ctx.properties.grid_char_space_pt;
    let &DisplayRun {
        stored_field_kind,
        stored_occurrence,
        ..
    } = &current.display;
    let &RunFormat {
        ref effective_rpr,
        font_size,
        bold,
        italic,
        ref font_family,
        highlight,
        color,
        underline,
        strike,
        dstrike,
        baseline_offset,
        font_id,
        ..
    } = &current.format;
    let ParagraphItems {
        inline_items,
        multilingual_styles,
        ..
    } = items;

    let annotation_base = AnnotationBase {
        fallback_emphasis: effective_rpr.emphasis_mark.as_ref(),
        occurrence: stored_occurrence,
        field_kind: stored_field_kind,
        kern: style_resolver::word_kerning_enabled(effective_rpr),
        font_id,
        font_size,
        color,
        bold,
        italic,
        baseline_offset,
        spacing: word_character_advance_pt(effective_rpr, grid_char_space_pt),
        underline,
        strike,
        dstrike,
        highlight,
        font_family: font_family.as_deref(),
    };

    if text.is_empty() && stored_occurrence.is_some() {
        let kind = effective_rpr
            .east_asian_layout
            .as_deref()
            .filter(|layout| layout.combine == Some(true) || layout.vert == Some(true))
            .map(|layout| WordAnnotationKind::EastAsian(layout.clone()))
            .or_else(|| {
                effective_rpr
                    .emphasis_mark
                    .as_ref()
                    .filter(|mark| emphasis_mark_glyph(mark).is_some())
                    .map(|mark| WordAnnotationKind::Emphasis(mark.clone()))
            });
        if let Some(kind) = kind {
            push_empty_field_annotation(
                inline_items,
                multilingual_styles,
                kind,
                &annotation_base,
                source,
            )?;
            return Ok(true);
        }
    }

    if let Some(layout) = effective_rpr.east_asian_layout.as_deref()
        && push_east_asian_layout_text(
            inline_items,
            multilingual_styles,
            fm,
            layout,
            text,
            &annotation_base,
            source,
        )?
    {
        return Ok(true);
    }

    if let Some(ref mark) = effective_rpr.emphasis_mark
        && push_emphasis_marked_text(
            inline_items,
            multilingual_styles,
            fm,
            diagnostics,
            mark,
            text,
            &annotation_base,
        )?
    {
        return Ok(true);
    }
    Ok(false)
}

/// The face the East Asian characters of `text` measure on, `None` when it
/// has none. Word draws them from the run's `w:eastAsia` family even when the
/// run's other text gives it another slot, so a mixed run's Han measures on
/// that family's face and its Latin on the run's.
pub(super) fn east_asian_measure_font(
    fm: &mut FontManager,
    rpr: &CT_RPr,
    theme: Option<&oxoffice_docx_oxml::theme::Theme>,
    text: &str,
) -> Result<Option<oxoffice_layout::FontId>> {
    if !text
        .chars()
        .any(|character| is_east_asian(character as u32))
    {
        return Ok(None);
    }
    let family = resolve_font_family(rpr, theme, WordFontSlot::EastAsia);
    fm.resolve_font(
        family.as_deref(),
        rpr.bold.unwrap_or(false),
        rpr.italic.unwrap_or(false),
    )
    .map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_of_spaces_past_the_bound_is_cut_and_other_text_is_kept() {
        let spaces = |count: usize| " ".repeat(count);
        let cases = [
            // (text, laid out text, note)
            (
                format!("a{}b", spaces(3)),
                format!("a{}b", spaces(3)),
                false,
            ),
            (spaces(MAX_SPACE_RUN), spaces(MAX_SPACE_RUN), false),
            (spaces(MAX_SPACE_RUN + 9), spaces(MAX_SPACE_RUN), true),
            (
                format!("a{}b{} c", spaces(MAX_SPACE_RUN + 1), spaces(5)),
                format!("a{}b{} c", spaces(MAX_SPACE_RUN), spaces(5)),
                true,
            ),
        ];
        for (text, expected, note) in cases {
            let mut diagnostics = Vec::new();
            assert_eq!(bound_space_runs(text, &mut diagnostics), expected);
            assert_eq!(!diagnostics.is_empty(), note);
        }
    }
}
