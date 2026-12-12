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
        VmlGeometry::Picture {
            relationship_id,
            crop,
        } => {
            media.record_picture_draw_owner(relationship_id);
            let media_id = media.id_for_relationship_with_diagnostic(relationship_id, diagnostics);
            let image = media.media().get(&media_id);
            let cropped = crop.and_then(|crop| {
                super::cropped_picture::cropped_picture(&crop, width, height, media_id, media)
            });
            if let Some(mut group) = cropped {
                // The group draws in its own box, whose top-left corner is
                // the picture's.
                group.transform = Transform {
                    e: x,
                    f: y,
                    ..Transform::IDENTITY
                };
                PositionedElement::Group(group)
            } else {
                PositionedElement::Image {
                    rect,
                    data: image.map_or_else(Vec::new, |image| image.data.clone()),
                    content_type: image
                        .map_or_else(String::new, |image| image.content_type.clone()),
                    media_id,
                }
            }
        }
    };
    let own = turn_transform(
        (x + width / 2.0, y + height / 2.0),
        item.degrees,
        item.flip_horizontal,
        item.flip_vertical,
    );
    let transform = item.turns.iter().fold(own, |transform, turn| {
        transform.then(turn_transform(
            turn.centre,
            turn.degrees,
            turn.flip_horizontal,
            turn.flip_vertical,
        ))
    });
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

/// A flip, then a clockwise turn, about `centre`.
fn turn_transform(
    centre: (f64, f64),
    degrees: f64,
    flip_horizontal: bool,
    flip_vertical: bool,
) -> Transform {
    let flip = Transform {
        a: if flip_horizontal { -1.0 } else { 1.0 },
        d: if flip_vertical { -1.0 } else { 1.0 },
        e: if flip_horizontal { 2.0 * centre.0 } else { 0.0 },
        f: if flip_vertical { 2.0 * centre.1 } else { 0.0 },
        ..Transform::IDENTITY
    };
    flip.then(Transform::rotate_about(degrees, centre.0, centre.1))
}
