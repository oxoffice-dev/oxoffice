//! The content of a run, one function for each kind.

use super::*;

/// Push the content of a run in order, the note events between its items
/// included.
pub(super) fn push_run_content(
    ctx: &ParagraphContext<'_>,
    tables: &RunTables<'_>,
    current: &CurrentRun<'_>,
    items: &mut ParagraphItems,
    fm: &mut FontManager,
    num_state: &mut NumberingState,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<()> {
    let run = current.display.projected.run;
    let projected_run_start = current.display.projected_run_start;
    let highlight = current.format.highlight;

    let content_char_starts = projected_content_char_starts(run);
    let note_events = if num_state.note_body_context.is_some() {
        crate::notes::run_note_events(run)?
    } else {
        Vec::new()
    };
    for (content_index, content) in run
        .content
        .iter()
        .map(Some)
        .chain(std::iter::once(None))
        .enumerate()
    {
        push_note_events(
            ctx,
            current,
            &note_events,
            content_index,
            items,
            fm,
            num_state,
        )?;
        let Some(content) = content else {
            push_alternate_drawings(ctx, current, items, fm, num_state, diagnostics)?;
            break;
        };
        let content_char_start = projected_run_start + content_char_starts[content_index];
        match content {
            RunContent::Text(ct_text) | RunContent::DeletedText(ct_text) => {
                push_text(
                    ctx,
                    current,
                    ct_text,
                    content_char_start,
                    items,
                    fm,
                    diagnostics,
                )?;
            }
            // A tab in a filled run is filled across its width.
            RunContent::Tab => {
                items.inline_items.push(InlineItem::Tab {
                    fill: highlight,
                    positional: None,
                });
            }
            // Word drops a page or column break inside a table cell, so
            // the text on either side of it joins on one line.
            RunContent::Break(bt, clear) => match bt {
                BreakType::Line => {
                    items
                        .inline_items
                        .push(InlineItem::LineBreak(line_clear(*clear)));
                }
                BreakType::Page | BreakType::Column if ctx.in_table_cell => {}
                BreakType::Page => items.inline_items.push(InlineItem::PageBreak),
                BreakType::Column => items.inline_items.push(InlineItem::ColumnBreak),
            },
            RunContent::Drawing(drawing) => {
                push_drawing(
                    ctx,
                    current,
                    drawing,
                    content_index,
                    items,
                    fm,
                    num_state,
                    diagnostics,
                )?;
            }
            RunContent::Field(field) => {
                push_field(ctx, tables, current, field, content_char_start, items, fm)?;
            }
            RunContent::FootnoteRef { id, .. } | RunContent::EndnoteRef { id, .. } => {
                push_note_reference(
                    ctx,
                    current,
                    content,
                    *id,
                    content_char_start,
                    items,
                    fm,
                    num_state,
                )?;
            }
            RunContent::Symbol { font, char_code } => {
                push_symbol(current, font, *char_code, items, fm, diagnostics)?;
            }
            RunContent::SpecialCharacter(character) => {
                push_special_character(current, character, items, fm)?;
            }
            RunContent::CommentReference { .. } => {}
        }
    }
    Ok(())
}

/// Push what the note events before the content item `content_index` draw:
/// a separator line, or the number of the note being laid out.
fn push_note_events(
    ctx: &ParagraphContext<'_>,
    current: &CurrentRun<'_>,
    note_events: &[(usize, String)],
    content_index: usize,
    items: &mut ParagraphItems,
    fm: &mut FontManager,
    num_state: &NumberingState,
) -> Result<()> {
    let available_width = ctx.available_width;
    let current_hyperlink_url = &current.current_hyperlink_url;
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
        measure_font,
        ..
    } = &current.format;
    let inline_items = &mut items.inline_items;

    for (_, event) in note_events
        .iter()
        .filter(|(position, _)| *position == content_index)
    {
        if matches!(event.as_str(), "separator" | "continuationSeparator") {
            let width = available_width
                * if event == "continuationSeparator" {
                    1.0
                } else {
                    crate::notes::SEPARATOR_WIDTH_FRACTION
                };
            inline_items.push(InlineItem::Group {
                width,
                height: 0.0,
                baseline: None,
                math: false,
                group: GroupElement {
                    transform: Transform::IDENTITY,
                    clip: None,
                    opacity: 1.0,
                    effects: Vec::new(),
                    children: vec![PositionedElement::Line {
                        start: Point { x: 0.0, y: 0.0 },
                        end: Point { x: width, y: 0.0 },
                        width: 0.5,
                        color,
                        dash_pattern: None,
                    }],
                },
            });
        } else if let Some(note) = num_state.note_body_context
            && ((note.stream == NoteStream::Footnote && event == "footnoteRef")
                || (note.stream == NoteStream::Endnote && event == "endnoteRef"))
        {
            let text = num_state.note_label(note);
            let (size, rise) = if matches!(
                effective_rpr.vert_align.as_deref(),
                Some("superscript" | "subscript")
            ) {
                (font_size, baseline_offset)
            } else {
                (font_size * 0.58, font_size * 0.33 + baseline_offset)
            };
            let marker_font =
                fm.resolve_font_for_text(font_family.as_deref(), bold, italic, &text)?;
            let shaped = fm.shape_text_with_kerning(
                marker_font,
                &text,
                size,
                style_resolver::word_kerning_enabled(effective_rpr),
            )?;
            let marker_metrics = fm.metrics(measure_font, size)?;
            // The note's own number stays on the page, as a list
            // number does: a field's value never holds it.
            inline_items.push(InlineItem::Text(TextSegment {
                form_mark: None,
                text,
                direction: TextDirection::Auto,
                source: None,
                font_id: marker_font,
                measure_font: Some(measure_font),
                font_size: size,
                glyph_ids: shaped.glyph_ids,
                advances: shaped.advances,
                width: shaped.width,
                ascent: marker_metrics.ascent,
                descent: marker_metrics.descent,
                line_gap: 0.0,
                color,
                bold,
                italic,
                underline,
                strike,
                dstrike,
                highlight,
                baseline_offset: rise,
                hyperlink_url: current_hyperlink_url.clone(),
                field_kind: None,
                field_source: None,
                note: None,
                note_reference_source: None,
            }));
        }
    }
    Ok(())
}

/// Push the drawings in line that the run holds in `mc:AlternateContent`.
fn push_alternate_drawings(
    ctx: &ParagraphContext<'_>,
    current: &CurrentRun<'_>,
    items: &mut ParagraphItems,
    fm: &mut FontManager,
    num_state: &mut NumberingState,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<()> {
    let &ParagraphContext {
        styles,
        input,
        media,
        form_paragraph,
        ..
    } = ctx;
    let projected_index = current.display.projected_index;
    let run = current.display.projected.run;
    let current_form_mark = current.current_form_mark;

    // A drawing Word writes in `mc:AlternateContent`, as it does
    // every text box, is its run's only content.
    let plain = run
        .content
        .iter()
        .filter(|content| matches!(content, RunContent::Drawing(_)))
        .count();
    for (index, inline) in run
        .alt_drawings
        .iter()
        .enumerate()
        .filter_map(|(index, d)| Some((index, d.inline.as_ref()?)))
    {
        super::inline_drawings::push_inline_drawing(
            inline,
            current_form_mark,
            form_paragraph.map(|form| {
                (
                    form,
                    crate::forms::BoxKey::Inline(projected_index, plain + index),
                )
            }),
            &mut items.inline_items,
            styles,
            input,
            media,
            fm,
            num_state,
            diagnostics,
        )?;
    }
    Ok(())
}

/// Push a drawing placed in line, the content item `content_index`.
fn push_drawing(
    ctx: &ParagraphContext<'_>,
    current: &CurrentRun<'_>,
    drawing: &oxoffice_docx_oxml::drawing::CT_Drawing,
    content_index: usize,
    items: &mut ParagraphItems,
    fm: &mut FontManager,
    num_state: &mut NumberingState,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<()> {
    let &ParagraphContext {
        styles,
        input,
        media,
        form_paragraph,
        ..
    } = ctx;
    let projected_index = current.display.projected_index;
    let run = current.display.projected.run;
    let current_form_mark = current.current_form_mark;

    if let Some(ref inline) = drawing.inline {
        let index = run.content[..content_index]
            .iter()
            .filter(|content| matches!(content, RunContent::Drawing(_)))
            .count();
        super::inline_drawings::push_inline_drawing(
            inline,
            current_form_mark,
            form_paragraph.map(|form| (form, crate::forms::BoxKey::Inline(projected_index, index))),
            &mut items.inline_items,
            styles,
            input,
            media,
            fm,
            num_state,
            diagnostics,
        )?;
    }
    Ok(())
}

/// Push the number of a footnote or endnote reference, raised.
fn push_note_reference(
    ctx: &ParagraphContext<'_>,
    current: &CurrentRun<'_>,
    content: &RunContent,
    id: i32,
    content_char_start: usize,
    items: &mut ParagraphItems,
    fm: &mut FontManager,
    num_state: &NumberingState,
) -> Result<()> {
    let &ParagraphContext {
        input, source_node, ..
    } = ctx;
    let &DisplayRun {
        projected,
        projected_run_start,
        stored_cache,
        ..
    } = &current.display;
    let &RunFormat {
        ref effective_rpr,
        font_size,
        bold,
        italic,
        highlight,
        color,
        underline,
        strike,
        dstrike,
        baseline_offset,
        font_id,
        measure_font,
        ..
    } = &current.format;
    let inline_items = &mut items.inline_items;

    // The two streams number independently, so the marker has
    // to carry which one it came from.
    let stream = match content {
        RunContent::EndnoteRef { .. } => NoteStream::Endnote,
        _ => NoteStream::Footnote,
    };
    // Render as superscript number
    let marker = num_state.note_label(NoteRef { stream, id }).to_string();
    // Explicit vertical alignment has already resolved size and
    // rise above. Default note superscripting must happen once,
    // while retaining an explicit half-point position shift.
    let (sup_size, sup_offset) = if matches!(
        effective_rpr.vert_align.as_deref(),
        Some("superscript" | "subscript")
    ) {
        (font_size, baseline_offset)
    } else {
        (font_size * 0.58, font_size * 0.33 + baseline_offset)
    };
    let shaped = fm.shape_text_with_kerning(
        font_id,
        &marker,
        sup_size,
        style_resolver::word_kerning_enabled(effective_rpr),
    )?;
    let sup_metrics = fm.metrics(measure_font, sup_size)?;
    let revision_marker =
        input.revision_view == RevisionView::Tracked && projected.ordinary_run_index.is_none();
    inline_items.push(InlineItem::Text(TextSegment {
        form_mark: None,
        text: marker,
        direction: TextDirection::Auto,
        source: None,
        font_id,
        measure_font: Some(measure_font),
        font_size: sup_size,
        glyph_ids: shaped.glyph_ids,
        advances: shaped.advances,
        width: shaped.width,
        ascent: sup_metrics.ascent,
        descent: sup_metrics.descent,
        line_gap: 0.0,
        color,
        bold,
        italic,
        underline: revision_marker.then_some(underline).flatten(),
        strike: revision_marker && strike,
        dstrike: revision_marker && dstrike,
        highlight: revision_marker.then_some(highlight).flatten(),
        baseline_offset: sup_offset,
        hyperlink_url: None,
        field_kind: None,
        field_source: None,
        note: Some(NoteRef { stream, id }),
        note_reference_source: source_node.and_then(|node| {
            let offset = u32::try_from(if stored_cache {
                projected_run_start
            } else {
                content_char_start
            })
            .ok()?;
            Some(SourceSpan {
                node,
                char_start: offset,
                char_end: offset,
            })
        }),
    }));
    Ok(())
}

/// Push a symbol, drawn from its own font.
fn push_symbol(
    current: &CurrentRun<'_>,
    font: &str,
    char_code: u16,
    items: &mut ParagraphItems,
    fm: &mut FontManager,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<()> {
    let &DisplayRun {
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
        highlight,
        color,
        underline,
        strike,
        dstrike,
        baseline_offset,
        ..
    } = &current.format;
    let ParagraphItems {
        inline_items,
        multilingual_styles,
        requested_context_bytes,
        requested_context_entries,
        ..
    } = items;

    // The code point is the symbol font's own, typically in
    // the F020 to F0FF private-use block Word writes. Font
    // resolution runs against that text so a family without
    // the glyph is replaced by one that has it.
    let Some(symbol) = char::from_u32(u32::from(char_code)) else {
        return Ok(());
    };
    let (text, symbol_font_id) =
        fm.resolve_word_symbol_text(Some(font), bold, italic, &symbol.to_string(), false)?;
    let symbol_measure_font = fm.resolve_font_for_metrics(Some(font), bold, italic)?;
    let symbol_metrics = fm.metrics(symbol_measure_font, font_size)?;
    let shaped = fm.shape_text_with_kerning(
        symbol_font_id,
        &text,
        font_size,
        style_resolver::word_kerning_enabled(effective_rpr),
    )?;
    for message in
        fm.unknown_word_symbol_diagnostics(symbol_font_id, Some(font), &symbol.to_string(), &text)
    {
        push_unique_diagnostic(diagnostics, message);
    }
    multilingual_styles.insert(
        inline_items.len(),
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
                Some(font),
                requested_context_bytes,
                requested_context_entries,
            ),
            ..Default::default()
        },
    );
    inline_items.push(InlineItem::Text(TextSegment {
        form_mark: current_form_mark,
        text,
        direction: TextDirection::Auto,
        source: None,
        font_id: symbol_font_id,
        measure_font: Some(symbol_measure_font),
        font_size,
        glyph_ids: shaped.glyph_ids,
        advances: shaped.advances,
        width: shaped.width,
        ascent: symbol_metrics.ascent,
        descent: symbol_metrics.descent,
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
        field_kind: None,
        field_source: None,
        note: None,
        note_reference_source: None,
    }));
    Ok(())
}

/// Push a carriage return, a no-break hyphen or an alignment tab.
fn push_special_character(
    current: &CurrentRun<'_>,
    character: &SpecialCharacter,
    items: &mut ParagraphItems,
    fm: &mut FontManager,
) -> Result<()> {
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
        highlight,
        color,
        underline,
        strike,
        dstrike,
        baseline_offset,
        font_id,
        measure_font,
        metrics,
        ..
    } = &current.format;
    let inline_items = &mut items.inline_items;

    match character {
        SpecialCharacter::CarriageReturn => {
            inline_items.push(InlineItem::LineBreak(LineClear::None));
        }
        SpecialCharacter::NoBreakHyphen => {
            // U+2011 carries Unicode line-break class GL, so the
            // hyphen is drawn without becoming a break
            // opportunity. A plain U+002D would become one.
            let text = "\u{2011}".to_owned();
            let shaped = fm.shape_text_with_kerning(
                font_id,
                &text,
                font_size,
                style_resolver::word_kerning_enabled(effective_rpr),
            )?;
            inline_items.push(InlineItem::Text(TextSegment {
                form_mark: current_form_mark,
                text,
                direction: TextDirection::Auto,
                source: None,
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
                field_kind: None,
                field_source: None,
                note: None,
                note_reference_source: None,
            }));
        }
        // A soft hyphen is drawn only on the line it breaks, and
        // the line breaker has no discretionary-break input, so it
        // is round-tripped without a render projection.
        SpecialCharacter::SoftHyphen => {}
        // Word's alignment tab: a stop of its own on the margins or
        // the indents, whatever the paragraph's stops.
        SpecialCharacter::PositionalTab {
            alignment,
            relative_to,
            leader,
        } => {
            inline_items.push(InlineItem::Tab {
                fill: highlight,
                positional: Some(positional_tab(*alignment, *relative_to, *leader)),
            });
        }
    }
    Ok(())
}

/// The layout's clear for a line break's `w:clear`.
fn line_clear(clear: BreakClear) -> LineClear {
    match clear {
        BreakClear::None => LineClear::None,
        BreakClear::Left => LineClear::Left,
        BreakClear::Right => LineClear::Right,
        BreakClear::All => LineClear::All,
    }
}

/// A `w:ptab` as the line breaker's positional tab.
fn positional_tab(
    alignment: oxoffice_docx_oxml::text::ST_PTabAlignment,
    relative_to: oxoffice_docx_oxml::text::ST_PTabRelativeTo,
    leader: oxoffice_docx_oxml::text::ST_PTabLeader,
) -> oxoffice_layout::PositionalTab {
    use oxoffice_docx_oxml::text::{ST_PTabAlignment, ST_PTabLeader, ST_PTabRelativeTo};
    use oxoffice_layout::{TabAlign, TabLeader};
    oxoffice_layout::PositionalTab {
        align: match alignment {
            ST_PTabAlignment::Left => TabAlign::Left,
            ST_PTabAlignment::Center => TabAlign::Center,
            ST_PTabAlignment::Right => TabAlign::Right,
        },
        relative_to_indent: relative_to == ST_PTabRelativeTo::Indent,
        leader: match leader {
            ST_PTabLeader::None => None,
            ST_PTabLeader::Dot => Some(TabLeader::Dot),
            ST_PTabLeader::Hyphen => Some(TabLeader::Hyphen),
            ST_PTabLeader::Underscore => Some(TabLeader::Underscore),
            ST_PTabLeader::MiddleDot => Some(TabLeader::MiddleDot),
        },
    }
}
