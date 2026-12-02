//! One run: what goes before it, its formatting, then its content.

use super::*;

/// Lay out one run: push the bookmark markers, form anchors and equations
/// before it, then its content. A hidden run, or one a ruby annotation
/// draws, pushes no content.
pub(super) fn layout_run(
    ctx: &ParagraphContext<'_>,
    tables: &RunTables<'_>,
    display: DisplayRun<'_>,
    form_anchors: &mut HashMap<usize, Vec<oxoffice_layout::FormMark>>,
    items: &mut ParagraphItems,
    fm: &mut FontManager,
    num_state: &mut NumberingState,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<()> {
    let &ParagraphContext {
        para,
        available_width,
        styles,
        input,
        source_node,
        table_run_properties,
        ref current_bookmarks,
        para_style_id,
        ..
    } = ctx;
    let automatic_color = ctx.properties.automatic_color;
    let DisplayRun {
        projected_index,
        projected,
        projected_run_start,
        stored_cache,
        first,
        ..
    } = display;

    let run = projected.run;
    if first {
        push_targeted_bookmark_markers(
            &mut items.inline_items,
            &mut items.multilingual_styles,
            current_bookmarks,
            projected_index,
            input,
            fm,
            source_node,
            projected_run_start,
        )?;
        for mark in form_anchors.remove(&projected_index).unwrap_or_default() {
            push_form_anchor(ctx, mark, items, fm)?;
        }
    }

    let current_form_mark = form_mark_of_run(ctx, tables, &display);
    let current_hyperlink_url = hyperlink_url_of_run(ctx, tables, &display);
    let toc_entry = is_toc_entry(ctx, &projected);
    let run_style_id = run
        .properties
        .as_ref()
        .and_then(|p| p.style_id.as_deref())
        .filter(|style_id| !(toc_entry && is_hyperlink_character_style(style_id, styles)));

    let resolved_rpr = style_resolver::resolve_run_properties(
        para_style_id,
        run_style_id,
        styles,
        table_run_properties,
    );

    // Merge direct run properties
    let mut effective_rpr = resolved_rpr;
    if let Some(ref direct_rpr) = run.properties {
        effective_rpr.merge_from(direct_rpr);
    }

    push_equations_before_order(
        para,
        projected.boundary,
        projected.raw_order,
        &mut items.equation_cursor,
        &mut items.inline_items,
        fm,
        effective_rpr.sz.map(|hp| hp.to_pt()).unwrap_or(11.0),
        resolve_run_color(&effective_rpr, input.theme.as_ref(), automatic_color),
        crate::math::RunFormatting {
            theme: input.theme.as_ref(),
            automatic: automatic_color,
        },
        available_width,
        input.math_properties.as_ref(),
        &mut items.display_break,
        diagnostics,
    )?;

    if push_ruby(ctx, &projected, items, fm)? {
        return Ok(());
    }

    // Skip hidden text
    if effective_rpr.vanish == Some(true) {
        return Ok(());
    }

    let format = run_format(ctx, &projected, effective_rpr, fm)?;
    let current = CurrentRun {
        display,
        current_form_mark,
        current_hyperlink_url,
        toc_entry,
        format,
    };
    let &RunFormat {
        ref effective_rpr,
        ref font_family,
        font_id,
        ..
    } = &current.format;

    // Stored-display expansion replaces the sole Field run with its
    // cache runs. Its instruction events still belong before that display.
    if stored_cache && first {
        let owner_run = tables.prepared_runs[projected_index]
            .as_ref()
            .unwrap_or(tables.original_runs[projected_index].run);
        if let [RunContent::Field(field)] = owner_run.content.as_slice() {
            push_sequence_context_markers(
                field,
                input.sequence_snapshot.as_deref().zip(source_node),
                tables.field_indices,
                font_id,
                &mut items.inline_items,
                &mut items.multilingual_styles,
                projected_run_start,
            );
        }
    }
    let run_inline_start = items.inline_items.len();
    push_run_content(ctx, tables, &current, items, fm, num_state, diagnostics)?;
    for index in run_inline_start..items.inline_items.len() {
        items
            .multilingual_styles
            .entry(index)
            .or_insert_with(|| WordMultilingualStyle {
                kern: style_resolver::word_kerning_enabled(effective_rpr),
                requested_family: fm.copy_font_request_context(
                    font_family.as_deref(),
                    &mut items.requested_context_bytes,
                    &mut items.requested_context_entries,
                ),
                ..Default::default()
            });
    }
    Ok(())
}

/// Push the ruby annotation around a run at its first run. Returns whether
/// the run belongs to one.
fn push_ruby(
    ctx: &ParagraphContext<'_>,
    projected: &ProjectedRun<'_>,
    items: &mut ParagraphItems,
    fm: &mut FontManager,
) -> Result<bool> {
    let &ParagraphContext {
        para,
        styles,
        input,
        table_run_properties,
        para_style_id,
        ..
    } = ctx;
    let automatic_color = ctx.properties.automatic_color;

    // A ruby annotation owns its base runs, so the span is laid out once
    // at its first run and the rest of the span is skipped rather than
    // painted a second time on the ordinary run path.
    if let Some(run_index) = projected.ordinary_run_index
        && let Some(ruby) = para
            .rubies
            .iter()
            .find(|ruby| ruby.base_range().contains(&run_index))
    {
        if ruby.base_start == run_index
            && let Some(base_runs) = para.runs.get(ruby.base_range())
            && let Some(item) = ruby_inline_item(
                ruby,
                base_runs,
                &AnnotationContext {
                    styles,
                    input,
                    para_style_id,
                    table_run_properties,
                    automatic_color,
                },
                fm,
            )?
        {
            items.inline_items.push(item);
        }
        return Ok(true);
    }
    Ok(false)
}

/// Resolve what a run draws with from its effective properties: size and
/// rise, colours and lines, fonts.
fn run_format(
    ctx: &ParagraphContext<'_>,
    projected: &ProjectedRun<'_>,
    effective_rpr: CT_RPr,
    fm: &mut FontManager,
) -> Result<RunFormat> {
    let input = ctx.input;
    let automatic_color = ctx.properties.automatic_color;
    let run = projected.run;

    let mut font_size = effective_rpr.sz.map(|hp| hp.to_pt()).unwrap_or(11.0);
    let bold = effective_rpr.bold.unwrap_or(false);
    let italic = effective_rpr.italic.unwrap_or(false);

    // Resolve font family: theme font takes priority when no explicit font is set
    let run_text = run.text();
    let font_family = resolve_font_family(
        &effective_rpr,
        input.theme.as_ref(),
        word_font_slot_for_text(&run_text, effective_rpr.font_hint.as_deref()),
    );

    // The run's own fill, drawn behind its text, and the automatic
    // colour that contrasts with it.
    let highlight = run_fill(&effective_rpr);
    let run_automatic_color =
        highlight.map_or(automatic_color, |fill| automatic_text_color(Some(fill)));
    // Resolve color: theme color takes priority over literal color value
    let (color, underline) = tracked_marks(
        projected,
        input.revision_style,
        resolve_run_color(&effective_rpr, input.theme.as_ref(), run_automatic_color),
        convert::underline(effective_rpr.underline),
    );
    let strike = projected.force_strike || effective_rpr.strike.unwrap_or(false);
    let dstrike = effective_rpr.dstrike.unwrap_or(false);

    // Superscript/subscript handling
    let mut baseline_offset = 0.0;
    if let Some(ref va) = effective_rpr.vert_align {
        match va.as_str() {
            "superscript" => {
                // Reduce font size to ~58% and raise baseline
                let original_size = font_size;
                font_size *= 0.58;
                baseline_offset = original_size * 0.33; // raise by 1/3 of original size
            }
            "subscript" => {
                // Reduce font size to ~58% and lower baseline
                let original_size = font_size;
                font_size *= 0.58;
                baseline_offset = -(original_size * 0.14); // lower
            }
            _ => {}
        }
    }

    // Position offset (in half-points, positive=raise)
    if let Some(pos) = effective_rpr.position {
        baseline_offset += pos as f64 / 2.0; // half-points to points
    }

    // Resolved against the run's own text, so a family without glyphs for
    // this script is replaced by one that has them.
    let font_id =
        fm.resolve_font_for_split_text(font_family.as_deref(), bold, italic, &run_text)?;
    // The face of the requested family measures the run, also where a
    // face picked for glyphs it lacks draws it: Word measures the line on
    // the run's font, not on the font that rescued a glyph.
    let measure_font = fm.resolve_font_for_metrics(font_family.as_deref(), bold, italic)?;
    let metrics = fm.metrics(measure_font, font_size)?;
    Ok(RunFormat {
        effective_rpr,
        font_size,
        bold,
        italic,
        font_family,
        highlight,
        color,
        underline,
        strike,
        dstrike,
        baseline_offset,
        font_id,
        measure_font,
        metrics,
    })
}
