//! A field in a run: its markers and its result.

use super::*;

/// One segment of a field's result.
struct FieldSegment<'a> {
    value: &'a str,
    field_form_mark: Option<oxoffice_layout::FormMark>,
    segment_hyperlink_url: Option<String>,
    segment_field_source: Option<FieldSource>,
    segment_field_kind: Option<FieldKind>,
    format: RunFormat,
}

/// Push the sequence markers of a field, then its computed value or its
/// stored result, segment by segment.
pub(super) fn push_field(
    ctx: &ParagraphContext<'_>,
    tables: &RunTables<'_>,
    current: &CurrentRun<'_>,
    field: &oxoffice_docx_oxml::text::Field,
    content_char_start: usize,
    items: &mut ParagraphItems,
    fm: &mut FontManager,
) -> Result<()> {
    let &ParagraphContext {
        input,
        source_node,
        form_paragraph,
        ..
    } = ctx;
    let &RunTables {
        field_indices,
        computed_fields,
        ..
    } = tables;
    let &CurrentRun {
        current_form_mark,
        ref current_hyperlink_url,
        ..
    } = current;
    let font_id = current.format.font_id;

    push_sequence_context_markers(
        field,
        input.sequence_snapshot.as_deref().zip(source_node),
        field_indices,
        font_id,
        &mut items.inline_items,
        &mut items.multilingual_styles,
        content_char_start,
    );
    let (computed_value, field_kind) = computed_fields
        .get(&std::ptr::from_ref(field))
        .cloned()
        .unwrap_or((None, None));
    // A legacy form field outside any control field is a
    // field of its own.
    let field_form_mark = current_form_mark.or_else(|| {
        let form = form_paragraph?;
        if !crate::forms::is_mapped_legacy(field) {
            return None;
        }
        let index = field_indices.get(&std::ptr::from_ref(field)).copied()?;
        Some(oxoffice_layout::FormMark {
            node: form.node,
            field: crate::forms::legacy_mark(index),
        })
    });
    let stored_segments = field.effective_display_field_segments();
    // A legacy checkbox, or a drop-down that stores no result,
    // takes the formatting of the run that opens it when it has
    // no formatted result runs.
    let drawn_form_properties = (drawn_legacy_checkbox(field).is_some()
        || drawn_legacy_dropdown(field).is_some())
    .then(|| field.begin_run_properties())
    .flatten();
    let segments: Vec<(
        Cow<'_, str>,
        Option<&CT_RPr>,
        &oxoffice_docx_oxml::text::Field,
    )> = if let Some(value) = computed_value.as_deref() {
        let stored_properties = stored_segments
            .first()
            .and_then(|(_, properties, _)| *properties)
            .or(drawn_form_properties.as_ref());
        vec![(Cow::Borrowed(value), stored_properties, field)]
    } else {
        stored_segments
    };
    for (value, stored_properties, display_owner) in segments {
        let value = value.as_ref();
        // A cross-reference or a hyperlink field links its
        // result, unless a hyperlink around the run does.
        let segment_hyperlink_url = current_hyperlink_url.clone().or_else(|| {
            field_link(&display_owner.effective_instruction())
                .or_else(|| field_link(&field.effective_instruction()))
                .and_then(|link| hyperlink_url_of_field(&link, input))
        });
        let segment_field_source = source_node
            .zip(
                field_indices
                    .get(&std::ptr::from_ref(display_owner))
                    .copied(),
            )
            .map(|(node, index)| FieldSource { node, index });
        let segment_field_kind = if std::ptr::eq(display_owner, field) {
            field_kind
        } else if field.cached_display_owner_is_locked(display_owner) {
            None
        } else {
            match display_owner.instruction.name.as_str() {
                "PAGE" => Some(FieldKind::Page),
                "NUMPAGES" => Some(FieldKind::NumPages),
                "SECTION" => Some(FieldKind::Section),
                "SECTIONPAGES" => Some(FieldKind::SectionPages),
                "PAGEREF" if !page_reference_keeps_stored_display(&display_owner.cached_result) => {
                    field_text_argument(&display_owner.instruction, 0)
                        .and_then(|name| page_ref_id(input, name))
                        .map(FieldKind::TargetPage)
                }
                _ => None,
            }
        };
        let Some(format) = field_segment_format(
            ctx,
            current,
            field,
            value,
            computed_value.as_deref(),
            stored_properties,
            fm,
        )?
        else {
            continue;
        };
        push_field_segment(
            ctx,
            &FieldSegment {
                value,
                field_form_mark,
                segment_hyperlink_url,
                segment_field_source,
                segment_field_kind,
                format,
            },
            items,
            fm,
        )?;
    }
    Ok(())
}

/// Resolve what a segment of a field's result draws with: its stored
/// properties, else the run's. `None` when it is hidden.
fn field_segment_format(
    ctx: &ParagraphContext<'_>,
    current: &CurrentRun<'_>,
    field: &oxoffice_docx_oxml::text::Field,
    value: &str,
    computed_value: Option<&str>,
    stored_properties: Option<&CT_RPr>,
    fm: &mut FontManager,
) -> Result<Option<RunFormat>> {
    let &ParagraphContext {
        styles,
        input,
        table_run_properties,
        para_style_id,
        ..
    } = ctx;
    let automatic_color = ctx.properties.automatic_color;
    let projected = current.display.projected;
    let toc_entry = current.toc_entry;
    let effective_rpr = &current.format.effective_rpr;

    let segment_style_id = stored_properties
        .and_then(|properties| properties.style_id.as_deref())
        .filter(|style_id| !(toc_entry && is_hyperlink_character_style(style_id, styles)));
    let mut segment_rpr = if stored_properties.is_some() {
        style_resolver::resolve_run_properties(
            para_style_id,
            segment_style_id,
            styles,
            table_run_properties,
        )
    } else {
        effective_rpr.clone()
    };
    if let Some(properties) = stored_properties {
        segment_rpr.merge_from(properties);
    }
    if computed_value.is_some() && drawn_legacy_checkbox(field).is_some() {
        // The box's own size, unless automatic.
        if let Some(oxoffice_docx_oxml::text::LegacyCheckBoxSize::HalfPoints(size)) = field
            .legacy_form
            .as_ref()
            .and_then(|data| data.checkbox_size)
        {
            let size = oxoffice_docx_oxml::HalfPoint(u32::try_from(size).unwrap_or(u32::MAX));
            segment_rpr.sz = Some(size);
            segment_rpr.sz_cs = Some(size);
        }
    }
    if segment_rpr.vanish == Some(true) {
        return Ok(None);
    }
    let mut segment_font_size = segment_rpr.sz.map(|hp| hp.to_pt()).unwrap_or(11.0);
    let segment_bold = segment_rpr.bold.unwrap_or(false);
    let segment_italic = segment_rpr.italic.unwrap_or(false);
    let segment_font_family = resolve_font_family(
        &segment_rpr,
        input.theme.as_ref(),
        word_font_slot_for_text(value, segment_rpr.font_hint.as_deref()),
    );
    let segment_highlight = run_fill(&segment_rpr);
    let segment_automatic_color =
        segment_highlight.map_or(automatic_color, |fill| automatic_text_color(Some(fill)));
    let (segment_color, segment_underline) = tracked_marks(
        &projected,
        input.revision_style,
        resolve_run_color(&segment_rpr, input.theme.as_ref(), segment_automatic_color),
        convert::underline(segment_rpr.underline),
    );
    let segment_strike = projected.force_strike || segment_rpr.strike.unwrap_or(false);
    let segment_dstrike = segment_rpr.dstrike.unwrap_or(false);
    let mut segment_baseline_offset = 0.0;
    if let Some(vertical) = segment_rpr.vert_align.as_deref() {
        match vertical {
            "superscript" => {
                let original_size = segment_font_size;
                segment_font_size *= 0.58;
                segment_baseline_offset = original_size * 0.33;
            }
            "subscript" => {
                let original_size = segment_font_size;
                segment_font_size *= 0.58;
                segment_baseline_offset = -(original_size * 0.14);
            }
            _ => {}
        }
    }
    if let Some(position) = segment_rpr.position {
        segment_baseline_offset += position as f64 / 2.0;
    }
    let segment_font_id = fm.resolve_font_for_split_text(
        segment_font_family.as_deref(),
        segment_bold,
        segment_italic,
        value,
    )?;
    let segment_measure_font =
        fm.resolve_font_for_metrics(segment_font_family.as_deref(), segment_bold, segment_italic)?;
    let segment_metrics = fm.metrics(segment_measure_font, segment_font_size)?;
    Ok(Some(RunFormat {
        effective_rpr: segment_rpr,
        font_size: segment_font_size,
        bold: segment_bold,
        italic: segment_italic,
        font_family: segment_font_family,
        highlight: segment_highlight,
        color: segment_color,
        underline: segment_underline,
        strike: segment_strike,
        dstrike: segment_dstrike,
        baseline_offset: segment_baseline_offset,
        font_id: segment_font_id,
        measure_font: segment_measure_font,
        metrics: segment_metrics,
    }))
}

/// Push a segment of a field's result, cut at its tabs and breaks.
fn push_field_segment(
    ctx: &ParagraphContext<'_>,
    segment: &FieldSegment<'_>,
    items: &mut ParagraphItems,
    fm: &mut FontManager,
) -> Result<()> {
    let &ParagraphContext {
        input,
        in_table_cell,
        ..
    } = ctx;
    let grid_char_space_pt = ctx.properties.grid_char_space_pt;
    let &FieldSegment {
        value,
        field_form_mark,
        ref segment_hyperlink_url,
        segment_field_source,
        segment_field_kind,
        ref format,
    } = segment;
    let ParagraphItems {
        inline_items,
        multilingual_styles,
        requested_context_bytes,
        requested_context_entries,
        ..
    } = items;

    let mut start = 0usize;
    for (index, character) in value
        .char_indices()
        .chain(std::iter::once((value.len(), '\0')))
    {
        let control = match character {
            '\t' => Some(InlineItem::Tab {
                fill: format.highlight,
                positional: None,
            }),
            '\n' => Some(InlineItem::LineBreak(LineClear::None)),
            '\u{000c}' => Some(InlineItem::PageBreak),
            '\u{000b}' => Some(InlineItem::ColumnBreak),
            '\0' if index == value.len() => None,
            _ => continue,
        };
        if start < index
            || (value.is_empty() && segment_field_kind == Some(FieldKind::SequenceRepeat))
        {
            let mut text = value[start..index].to_owned();
            if format.effective_rpr.caps == Some(true) {
                text = text.to_uppercase();
            }
            let mut shaped = fm.shape_text_with_kerning(
                format.font_id,
                &text,
                format.font_size,
                style_resolver::word_kerning_enabled(&format.effective_rpr),
            )?;
            let extra = word_character_advance_pt(&format.effective_rpr, grid_char_space_pt);
            if extra != 0.0 {
                for advance in &mut shaped.advances {
                    *advance += extra;
                }
                shaped.width += extra * shaped.advances.len() as f64;
            }
            let item_index = inline_items.len();
            multilingual_styles.insert(
                item_index,
                WordMultilingualStyle {
                    occurrence: None,
                    annotation: None,
                    kern: style_resolver::word_kerning_enabled(&format.effective_rpr),
                    origin: if segment_field_kind.is_some() {
                        WordInputOrigin::PlainField
                    } else {
                        WordInputOrigin::Text
                    },
                    requested_family: fm.copy_font_request_context(
                        format.font_family.as_deref(),
                        requested_context_bytes,
                        requested_context_entries,
                    ),
                    east_asian_measure_font: east_asian_measure_font(
                        fm,
                        &format.effective_rpr,
                        input.theme.as_ref(),
                        value,
                    )?,
                    language: format.effective_rpr.language.clone(),
                    language_east_asia: format.effective_rpr.language_east_asia.clone(),
                    language_bidi: format.effective_rpr.language_bidi.clone(),
                    direction: word_text_direction(format.effective_rpr.rtl),
                    spacing: word_character_advance_pt(&format.effective_rpr, grid_char_space_pt),
                },
            );
            inline_items.push(InlineItem::Text(TextSegment {
                form_mark: field_form_mark,
                text,
                direction: word_text_direction(format.effective_rpr.rtl),
                source: None,
                font_id: format.font_id,
                measure_font: Some(format.measure_font),
                font_size: format.font_size,
                glyph_ids: shaped.glyph_ids,
                advances: shaped.advances,
                width: shaped.width,
                ascent: format.metrics.ascent,
                descent: format.metrics.descent,
                line_gap: 0.0,
                color: format.color,
                bold: format.bold,
                italic: format.italic,
                underline: format.underline,
                strike: format.strike,
                dstrike: format.dstrike,
                highlight: format.highlight,
                baseline_offset: format.baseline_offset,
                hyperlink_url: segment_hyperlink_url.clone(),
                field_kind: segment_field_kind,
                field_source: segment_field_source,
                note: None,
                note_reference_source: None,
            }));
        }
        if let Some(control) = control {
            let dropped =
                in_table_cell && matches!(control, InlineItem::PageBreak | InlineItem::ColumnBreak);
            if !dropped {
                inline_items.push(control);
            }
            start = index + character.len_utf8();
        }
    }
    Ok(())
}

/// Push a marker for each sequence event of a field and of the fields
/// nested in it.
pub(super) fn push_sequence_context_markers(
    field: &oxoffice_docx_oxml::text::Field,
    source: Option<(&crate::WordSequenceSnapshot, SourceNodeId)>,
    field_indices: &HashMap<*const oxoffice_docx_oxml::text::Field, u32>,
    font_id: oxoffice_layout::FontId,
    items: &mut Vec<InlineItem>,
    styles: &mut HashMap<usize, WordMultilingualStyle>,
    char_offset: usize,
) {
    let Some((snapshot, node)) = source else {
        return;
    };
    let mut pending = vec![field];
    while let Some(owner) = pending.pop() {
        if let Some(index) = field_indices.get(&std::ptr::from_ref(owner)).copied() {
            let source = FieldSource { node, index };
            if let Some(event) = snapshot.event_sources.get(&source) {
                push_structural_field_marker(
                    items,
                    styles,
                    FieldKind::SequenceContext(*event),
                    font_id,
                    Some(node),
                    Some(source),
                    char_offset,
                );
            }
        }
        pending.extend(owner.nested_fields_in_source_order().into_iter().rev());
    }
}

/// Push a zero-width marker recording a structural field event at
/// `char_offset`, the paragraph character the text after it starts at. Its
/// source is an empty span there, so the paint keeps it, and any field
/// result drawn after it, in reading order behind the text before it.
pub(super) fn push_structural_field_marker(
    items: &mut Vec<InlineItem>,
    styles: &mut HashMap<usize, WordMultilingualStyle>,
    kind: FieldKind,
    font_id: oxoffice_layout::FontId,
    source_node: Option<SourceNodeId>,
    field_source: Option<FieldSource>,
    char_offset: usize,
) {
    styles.insert(
        items.len(),
        WordMultilingualStyle {
            origin: WordInputOrigin::Structural,
            ..Default::default()
        },
    );
    let segment = TextSegment {
        form_mark: None,
        text: "\u{2060}".to_owned(),
        direction: TextDirection::Auto,
        source: source_node
            .zip(u32::try_from(char_offset).ok())
            .map(|(node, offset)| oxoffice_layout::SourceSpan {
                node,
                char_start: offset,
                char_end: offset,
            }),
        font_id,
        measure_font: None,
        font_size: 1.0,
        glyph_ids: vec![0],
        advances: vec![0.0],
        width: 0.0,
        ascent: 0.0,
        descent: 0.0,
        line_gap: 0.0,
        color: Color::BLACK,
        bold: false,
        italic: false,
        underline: None,
        strike: false,
        dstrike: false,
        highlight: None,
        baseline_offset: 0.0,
        hyperlink_url: None,
        field_kind: Some(kind),
        field_source,
        note: None,
        note_reference_source: None,
    };
    items.push(if matches!(kind, FieldKind::SequenceContext(_)) {
        InlineItem::Marker(segment)
    } else {
        InlineItem::Text(segment)
    });
}
