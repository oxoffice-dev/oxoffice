//! The shapes of a VML `w:pict` that is no lone picture: rectangles, ovals,
//! lines and pictures, each turned and flipped as its style says, drawn in
//! one group at the size and place of the outermost shape.

use super::*;
use oxoffice_docx_oxml::vml_shapes::{VmlGeometry, VmlItem, VmlShapes};
use oxoffice_layout::{Paint, Path, PathElement, Point, Stroke};

/// The group that draws `vml`, in the drawing's own coordinates: its origin
/// is the drawing's top-left corner.
pub(super) fn vml_group(
    vml: &VmlShapes,
    media: &MediaRegistry,
    diagnostics: &mut Vec<Diagnostic>,
) -> GroupElement {
    if let Some((subject, reason)) = &vml.left_out {
        diagnostics.push(Diagnostic::left_out(subject, reason));
    }
    let children = vml
        .items
        .iter()
        .filter_map(|item| item_element(item, media, diagnostics))
        .collect();
    GroupElement {
        transform: Transform::IDENTITY,
        clip: None,
        opacity: 1.0,
        effects: Vec::new(),
        children,
    }
}

fn item_element(
    item: &VmlItem,
    media: &MediaRegistry,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<PositionedElement> {
    let [x, y, width, height] = item.rect;
    let rect = Rect {
        x,
        y,
        width,
        height,
    };
    let color = |hex: &str, opacity: f64| Color {
        a: opacity,
        ..Color::from_hex(hex)
    };
    let stroke = item
        .stroke
        .as_ref()
        .map(|stroke| Stroke::new(Paint::Solid(color(&stroke.color, 1.0)), stroke.weight));
    let fill = item
        .fill
        .as_ref()
        .map(|fill| Paint::Solid(color(&fill.color, fill.opacity)));
    let path = |path| {
        PositionedElement::Path(PathElement {
            path,
            fill: fill.clone(),
            stroke: stroke.clone(),
        })
    };
    let element = match &item.geometry {
        VmlGeometry::Rect => path(Path::rect(rect)),
        VmlGeometry::RoundRect { corner } => {
            path(Path::round_rect(rect, corner * width.min(height)))
        }
        VmlGeometry::Oval => path(Path::ellipse(rect)),
        VmlGeometry::Line => {
            let stroke = item.stroke.as_ref()?;
            // From the top-left to the bottom-right corner; a flip says the
            // other diagonal.
            PositionedElement::Line {
                start: Point { x, y },
                end: Point {
                    x: x + width,
                    y: y + height,
                },
                width: stroke.weight,
                color: color(&stroke.color, 1.0),
                dash_pattern: None,
            }
        }
        VmlGeometry::Picture { relationship_id } => {
            media.record_picture_draw_owner(relationship_id);
            let media_id = media.id_for_relationship_with_diagnostic(relationship_id, diagnostics);
            let image = media.media().get(&media_id);
            PositionedElement::Image {
                rect,
                data: image.map_or_else(Vec::new, |image| image.data.clone()),
                content_type: image.map_or_else(String::new, |image| image.content_type.clone()),
                media_id,
            }
        }
    };
    let (centre_x, centre_y) = (x + width / 2.0, y + height / 2.0);
    let flip = Transform {
        a: if item.flip_horizontal { -1.0 } else { 1.0 },
        d: if item.flip_vertical { -1.0 } else { 1.0 },
        e: if item.flip_horizontal {
            2.0 * centre_x
        } else {
            0.0
        },
        f: if item.flip_vertical {
            2.0 * centre_y
        } else {
            0.0
        },
        ..Transform::IDENTITY
    };
    let transform = flip.then(Transform::rotate_about(item.degrees, centre_x, centre_y));
    Some(if transform.is_identity() {
        element
    } else {
        PositionedElement::Group(GroupElement {
            transform,
            clip: None,
            opacity: 1.0,
            effects: Vec::new(),
            children: vec![element],
        })
    })
}
