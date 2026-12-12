//! The text of a run.

use super::*;

/// The longest run of spaces laid out on one line, across runs. Spaces that
/// end a line hang past it and never wrap, so a run wider than a line only
/// has to be wider than the widest page (22 inches, 1 584 points) at the
/// narrowest space a font size of half a point gives, which 65 536 spaces are
/// many times over. A longer run is laid out at this length, so that a line
/// of millions of spaces, in one run or in many, is not millions of glyphs.
const MAX_SPACE_RUN: usize = 65_536;

/// The note a cut run leaves, once per layout.
const SPACE_RUN_NOTE: &str = "spaces beyond the first 65536 of a run of spaces are not laid out: \
     spaces that end a line hang past it, and a run that long is wider than any page";

/// `text` with the spaces past [`MAX_SPACE_RUN`] of a run cut, `carried`
/// being the spaces the run already has from the texts before it on the line,
/// and the length of the run it ends with. Every character the layout treats
/// as a space counts, the no-break space and the wide ones too.
fn bound_space_runs(
    text: String,
    carried: usize,
    diagnostics: &mut Vec<Diagnostic>,
) -> (String, usize) {
    let trailing = |text: &str| {
        let spaces = text
            .chars()
            .rev()
            .take_while(|character| character.is_whitespace())
            .count();
        if spaces == text.chars().count() {
            carried.saturating_add(spaces)
        } else {
            spaces
        }
    };
    if text.len().saturating_add(carried) <= MAX_SPACE_RUN {
        let run = trailing(&text);
        return (text, run);
    }
    let mut bounded = String::new();
    let mut run = carried;
    let mut cut = false;
    for (index, character) in text.char_indices() {
        if character.is_whitespace() {
            run += 1;
            if run > MAX_SPACE_RUN {
                if !cut {
                    bounded.reserve(text.len().min(2 * MAX_SPACE_RUN));
                    bounded.push_str(&text[..index]);
                    cut = true;
                }
                run = MAX_SPACE_RUN;
                continue;
            }
        } else {
            run = 0;
        }
        if cut {
            bounded.push(character);
        }
    }
    if !cut {
        return (text, run);
    }
    push_unique_diagnostic(diagnostics, SPACE_RUN_NOTE.to_owned());
    (bounded, run)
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
    let pushed = push_run_text(
        ctx,
        current,
        ct_text,
        content_char_start,
        items,
        fm,
        diagnostics,
    );
    // The run of spaces goes on into the next text only when nothing else, a
    // break, a tab, a field, was pushed between them.
    items.space_run_end = items.inline_items.len();
    pushed
}

fn push_run_text(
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
    let carried = if items.space_run_end == items.inline_items.len() {
        items.space_run
    } else {
        0
    };
    let (text, space_run) = bound_space_runs(text, carried, diagnostics);
    items.space_run = space_run;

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

    /// The texts of a line, one run each, laid out; and how many notes.
    fn laid_out(texts: &[String]) -> (Vec<String>, usize) {
        let mut diagnostics = Vec::new();
        let mut carried = 0;
        let mut out = Vec::new();
        for text in texts {
            let (text, run) = bound_space_runs(text.clone(), carried, &mut diagnostics);
            carried = run;
            out.push(text);
        }
        (out, diagnostics.len())
    }

    #[test]
    fn the_spaces_of_a_line_are_bounded_across_runs_and_whatever_their_kind() {
        let spaces = |count: usize| " ".repeat(count);
        let nbsp = |count: usize| "\u{a0}".repeat(count);
        let almost = MAX_SPACE_RUN - 1;
        let cases = [
            // (the runs of a line, what is laid out, notes)
            (
                vec![format!("a{}b", spaces(3))],
                vec![format!("a{}b", spaces(3))],
                0,
            ),
            (vec![spaces(MAX_SPACE_RUN)], vec![spaces(MAX_SPACE_RUN)], 0),
            (
                vec![spaces(MAX_SPACE_RUN + 9)],
                vec![spaces(MAX_SPACE_RUN)],
                1,
            ),
            (
                vec![format!("a{}b{} c", spaces(MAX_SPACE_RUN + 1), spaces(5))],
                vec![format!("a{}b{} c", spaces(MAX_SPACE_RUN), spaces(5))],
                1,
            ),
            // Many runs, each just under the bound: the line holds the bound.
            (
                vec![spaces(almost), spaces(almost), spaces(almost)],
                vec![spaces(almost), spaces(1), String::new()],
                1,
            ),
            // A letter ends the run of spaces, and so does a run of letters.
            (
                vec![spaces(almost), "a".to_owned(), spaces(almost)],
                vec![spaces(almost), "a".to_owned(), spaces(almost)],
                0,
            ),
            // The no-break space and the wide ones are spaces too, and kinds
            // add up.
            (vec![nbsp(MAX_SPACE_RUN + 4)], vec![nbsp(MAX_SPACE_RUN)], 1),
            (
                vec![nbsp(almost), spaces(almost), "\u{3000}".repeat(9)],
                vec![nbsp(almost), spaces(1), String::new()],
                1,
            ),
            // Two cut runs leave one note.
            (
                vec![
                    spaces(MAX_SPACE_RUN + 1),
                    "a".to_owned(),
                    spaces(MAX_SPACE_RUN + 1),
                ],
                vec![spaces(MAX_SPACE_RUN), "a".to_owned(), spaces(MAX_SPACE_RUN)],
                1,
            ),
        ];
        for (texts, expected, notes) in cases {
            assert_eq!(laid_out(&texts), (expected, notes), "{}", texts.len());
        }
    }
}
