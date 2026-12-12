//! Drawings placed in line with text: pictures, charts and text boxes.

use super::*;

/// Push the inline item of a drawing placed in line with text: a chart, a
/// text box with its text, or a picture.
#[allow(clippy::too_many_arguments)]
pub(super) fn push_inline_drawing(
    inline: &oxoffice_docx_oxml::drawing::CT_Inline,
    form_mark: Option<oxoffice_layout::FormMark>,
    // The paragraph holding the drawing, and the drawing's place in it.
    form_box: Option<(crate::forms::FormParagraph, crate::forms::BoxKey)>,
    inline_items: &mut Vec<InlineItem>,
    styles: &CT_Styles,
    input: &LayoutInput,
    media: &MediaRegistry,
    fm: &mut FontManager,
    num_state: &mut NumberingState,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<()> {
    let width = inline.extent_cx.to_pt();
    let height = inline.extent_cy.to_pt();
    // A picture also carries a `pic:spPr`, so a parsed shape alone does not
    // make a text box: an embed id makes a picture, and that wins.
    let shape = inline.shape.as_ref().filter(|_| {
        inline.embed_id.is_empty() && inline.chart_rel_id.is_none() && inline.vml.is_none()
    });
    let item = if let Some(vml) = inline.vml.as_deref() {
        InlineItem::Group {
            width,
            height,
            // Like a picture, it stands on the baseline.
            baseline: Some(height),
            math: false,
            group: super::vml_shapes::vml_group(
                vml,
                media,
                diagnostics,
                super::vml_shapes::TextContext {
                    styles,
                    input,
                    fm,
                    num_state,
                },
            )?,
        }
    } else if let Some(relationship_id) = inline.chart_rel_id.as_deref() {
        InlineItem::Group {
            width,
            height,
            baseline: None,
            math: false,
            group: render_word_chart(relationship_id, width, height, input, fm, diagnostics)?,
        }
    } else if let Some(shape) = shape {
        InlineItem::Group {
            width,
            height,
            baseline: None,
            math: false,
            group: inline_shape_group(
                shape,
                (width, height),
                styles,
                input,
                media,
                fm,
                num_state,
                diagnostics,
                form_box,
            )?,
        }
    } else {
        media.record_picture_draw_owner(&inline.embed_id);
        let media_id = media.id_for_relationship_with_diagnostic(&inline.embed_id, diagnostics);
        match inline.source_rect.and_then(|crop| {
            super::cropped_picture::cropped_picture(&crop, width, height, media_id, media)
        }) {
            Some(group) => InlineItem::Group {
                width,
                height,
                baseline: None,
                math: false,
                group,
            },
            None => InlineItem::Image {
                form_mark,
                width,
                height,
                media_id,
            },
        }
    };
    if let Some(alternate_text) = inline
        .description
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        inline_items.push(InlineItem::Figure {
            item: Box::new(item),
            alternate_text: alternate_text.to_owned(),
            structure_id: None,
        });
    } else {
        inline_items.push(item);
    }
    Ok(())
}

/// A text box placed in line with text, `width` by `height`: its fill, and
/// its paragraphs and tables laid out at its width less its insets, drawn as
/// a floating text box draws them.
#[allow(clippy::too_many_arguments)]
pub(super) fn inline_shape_group(
    shape: &oxoffice_docx_oxml::drawing::CT_Shape,
    (width, height): (f64, f64),
    styles: &CT_Styles,
    input: &LayoutInput,
    media: &MediaRegistry,
    fm: &mut FontManager,
    num_state: &mut NumberingState,
    diagnostics: &mut Vec<Diagnostic>,
    form_box: Option<(crate::forms::FormParagraph, crate::forms::BoxKey)>,
) -> Result<GroupElement> {
    let insets = shape.text_insets;
    let (text_width, text_height) = paginator::shape_text_extent(
        (width, height),
        [
            insets.left.to_pt(),
            insets.top.to_pt(),
            insets.right.to_pt(),
            insets.bottom.to_pt(),
        ],
        shape.text_rotation,
    );
    let mut text = Vec::new();
    if let Some(body) = &shape.text_body {
        // The paragraphs of a box the form inventory walks draw marks, under
        // a registry of the box's own that names them to the inventory.
        let sources = form_box
            .and_then(|(owner, key)| {
                crate::forms::text_box_scope(input, Some(owner), key, true, false)
            })
            .map(|scope| SourceRegistry::for_body(input, body).map(|s| s.with_form_box(scope)))
            .transpose()?;
        // A table's rows carry the box's local nodes as the sources of their
        // text, which the marks are gathered by: they name the main nodes, as
        // the marks of its cells do.
        let to_main = sources
            .as_ref()
            .and_then(|sources| sources.form_box())
            .and_then(crate::forms::FormBox::local_to_main);
        for item in body_layout_items(body) {
            match item {
                MainStoryLayoutItem::Paragraph(paragraph, path) => {
                    let form = sources.as_ref().and_then(|sources| {
                        let scope = sources.form_box()?;
                        let node = sources.id(&WordStory::Document, &path);
                        crate::forms::text_box_form_paragraph(input, scope, node)
                    });
                    let (block, _, _) = layout_paragraph_with_source_and_direction(
                        paragraph,
                        text_width,
                        styles,
                        input,
                        media,
                        fm,
                        num_state,
                        diagnostics,
                        None,
                        None,
                        None,
                        form,
                    )?;
                    text.push(block);
                }
                MainStoryLayoutItem::Table(table, path) => {
                    let (table, semantics) = table::layout_table_with_provenance(
                        table,
                        text_width,
                        styles,
                        input,
                        media,
                        fm,
                        num_state,
                        diagnostics,
                        sources.as_ref(),
                        &WordStory::Document,
                        &path,
                        None,
                    )?;
                    let geometry = PageGeometry {
                        page_width: text_width,
                        page_height: text_height,
                        ..PageGeometry::default()
                    };
                    for (mut block, _) in
                        paginator::story_table_rows(&table, &semantics, &geometry, media.media())?
                    {
                        if let Some(map) = &to_main {
                            remap_text_box_sources(&mut block, map)?;
                        }
                        text.push(block);
                    }
                }
            }
        }
    } else {
        for paragraph in &shape.text {
            let (block, _, _) = layout_paragraph_with_source_and_direction(
                paragraph,
                text_width,
                styles,
                input,
                media,
                fm,
                num_state,
                diagnostics,
                None,
                None,
                None,
                None,
            )?;
            text.push(block);
        }
    }
    let geometry = PageGeometry {
        do_not_use_html_paragraph_auto_spacing: input.do_not_use_html_paragraph_auto_spacing,
        ..PageGeometry::default()
    };
    let (fill, look) = crate::shape_paint::shape_look(
        shape,
        crate::shape_paint::Palette {
            theme: input.theme.as_ref(),
            map: &input.chart_color_map,
        },
    );
    let children = paginator::inline_shape_elements(
        block::ShapePreset::from_prst(shape.preset.as_deref()),
        fill,
        &look,
        &text,
        (width, height),
        [
            insets.left.to_pt(),
            insets.top.to_pt(),
            insets.right.to_pt(),
            insets.bottom.to_pt(),
        ],
        // Text turned by a right angle is measured against the box in its
        // own frame; the other vertical forms are still laid out across the
        // box, so their lines are not measured against its height.
        !shape.grows_to_fit_text && (shape.text_rotation.is_some() || !shape.vertical_text),
        shape.text_rotation,
        &geometry,
        media.media(),
    )?;
    Ok(GroupElement {
        transform: Transform::IDENTITY,
        clip: None,
        opacity: 1.0,
        effects: Vec::new(),
        children,
    })
}
