//! The resolved properties of a paragraph, and the heading it is.

use super::*;

/// Resolve the paragraph's properties from its style, its list level and
/// its own, and read the values the other stages use from them.
pub(super) fn resolve_properties(
    para: &CT_P,
    para_style_id: Option<&str>,
    styles: &CT_Styles,
    input: &LayoutInput,
    table_properties: Option<&oxoffice_docx_oxml::properties::CT_PPr>,
    cell_shading: Option<Color>,
    doc_grid: Option<&CT_DocGrid>,
) -> ParagraphProperties {
    let resolved_ppr = style_resolver::resolve_paragraph_properties_in_table(
        para_style_id,
        styles,
        table_properties,
    );

    let mut effective_ppr = resolved_ppr;

    // A numbering level carries paragraph properties of its own, mainly the
    // indentation for that level. They sit between the style and direct
    // formatting, so merge them before the direct properties rather than
    // after. Without this every level of a list draws at the same indent.
    let direct_ppr = para.properties.as_ref();
    let list_num_id = direct_ppr.and_then(|p| p.num_id).or(effective_ppr.num_id);
    let list_ilvl = direct_ppr
        .and_then(|p| p.num_ilvl)
        .or(effective_ppr.num_ilvl)
        .unwrap_or(0);
    if let (Some(num_id), Some(numbering)) = (list_num_id, input.numbering.as_ref())
        && let Some(lvl_ppr) =
            style_resolver::level_paragraph_properties(num_id, list_ilvl, numbering)
    {
        merge_direct_ppr(&mut effective_ppr, lvl_ppr);
        // A list the style declares keeps that style's own indentation.
        if direct_ppr.is_none_or(|direct| direct.num_id.is_none())
            && let Some(over) = style_resolver::style_indent_over_level(para_style_id, styles)
        {
            merge_direct_ppr(&mut effective_ppr, &over);
        }
    }

    // Merge direct paragraph properties
    if let Some(direct_ppr) = direct_ppr {
        merge_direct_ppr(&mut effective_ppr, direct_ppr);
    }

    let base_direction = match effective_ppr.bidi {
        Some(true) => TextDirection::RightToLeft,
        Some(false) => TextDirection::LeftToRight,
        None => TextDirection::Auto,
    };
    let automatic_hyphenation =
        input.automatic_hyphenation && effective_ppr.suppress_auto_hyphens != Some(true);

    // The section character grid, gated by the paragraph's own `w:snapToGrid`.
    // A `default` grid, and an absent one, leave both values at their
    // ungridded form, so an ungridded paragraph takes the branch it always
    // took with no new arithmetic on it.
    let doc_grid = doc_grid.filter(|_| effective_ppr.snap_to_grid != Some(false));
    let grid_char_space_pt = doc_grid
        .filter(|grid| grid.grid_type.is_some_and(ST_DocGrid::snaps_characters))
        .and_then(|grid| grid.char_space)
        .map_or(0.0, |space| oxoffice_docx_oxml::units::Twips(space).to_pt());
    let section_line_pitch_pt = doc_grid
        .filter(|grid| grid.grid_type.is_some_and(ST_DocGrid::snaps_lines))
        .and_then(|grid| grid.line_pitch)
        .map(|pitch| pitch.to_pt())
        .filter(|pitch| *pitch > 0.0);

    let shading = effective_ppr.shading.as_deref().and_then(shading_color);
    // Text in the automatic colour contrasts with the fill behind it, the
    // paragraph's own or else the cell's.
    let automatic_color = automatic_text_color(shading.or(cell_shading));
    let toc_paragraph =
        para_style_id.is_some_and(|style_id| is_toc_paragraph_style(style_id, styles));

    ParagraphProperties {
        effective_ppr,
        list_num_id,
        list_ilvl,
        base_direction,
        automatic_hyphenation,
        grid_char_space_pt,
        section_line_pitch_pt,
        shading,
        automatic_color,
        toc_paragraph,
    }
}

/// Find the paragraph's heading level and text, and record them for
/// navigation under `navigation_node`.
pub(super) fn record_heading(
    ctx: &ParagraphContext<'_>,
    navigation_node: Option<SourceNodeId>,
    num_state: &mut NumberingState,
) -> ParagraphHeading {
    let &ParagraphContext {
        para,
        styles,
        input,
        para_style_id,
        ..
    } = ctx;
    let effective_ppr = &ctx.properties.effective_ppr;

    let exclusions = navigation_node.and_then(|node| {
        let snapshot = input.sequence_snapshot.as_ref()?;
        snapshot
            .navigation_exclusions
            .get(snapshot.source_node(node)?)
    });
    let projected = project_paragraph_runs(para, input.revision_view);
    let heading_text = projected.iter().enumerate().filter(|(index, _)| exclusions.is_none_or(|runs| runs.binary_search(index).is_err()))
        .map(|(_, projected)| {
            let mut run = projected.run.clone();
            if exclusions.is_some() {
                run.content.retain(|content| !matches!(content, RunContent::Field(field) if matches!(field.effective_instruction().name.as_str(), "TOC" | "INDEX" | "TOA" | "BIBLIOGRAPHY")));
            }
            run.text()
        }).collect::<String>();
    let cache_only = exclusions.is_some() && heading_text.is_empty();
    let heading_level = effective_ppr
        .outline_lvl
        .or_else(|| detect_heading_level(para, styles).map(|level| level - 1))
        .filter(|level| *level < 9 && !cache_only)
        .map(|level| level + 1);
    if let Some(source) = navigation_node {
        num_state.record_navigation(
            source,
            crate::ParagraphNavigation {
                omitted_by_table: false,
                level: heading_level,
                text: heading_text.clone(),
                style: (!cache_only)
                    .then(|| para_style_id.map(str::to_owned))
                    .flatten(),
                suppressed_numbering: effective_ppr.num_id == Some(0),
                accepted_runs: projected.len(),
            },
        );
    }
    ParagraphHeading {
        heading_level,
        heading_text,
    }
}
