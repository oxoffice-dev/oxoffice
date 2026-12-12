//! The shapes of a VML `w:pict` that is no lone picture: rectangles, ovals,
//! lines and pictures, each turned and flipped as its style says, drawn in
//! one group at the size and place of the outermost shape.

use super::*;
use oxoffice_docx_oxml::vml_shapes::{
    VmlFill, VmlGeometry, VmlGradient, VmlGradientKind, VmlItem, VmlPathCommand, VmlShapes,
};
use oxoffice_layout::{
    FillRule, GradientStop, Paint, Path, PathCommand, PathElement, Point, Stroke,
};

/// What laying out the text of a shape needs.
pub(super) struct TextContext<'a> {
    pub styles: &'a CT_Styles,
    pub input: &'a LayoutInput,
    pub fm: &'a mut FontManager,
    pub num_state: &'a mut NumberingState,
}

/// The group that draws `vml`, in the drawing's own coordinates: its origin
/// is the drawing's top-left corner.
pub(super) fn vml_group(
    vml: &VmlShapes,
    media: &MediaRegistry,
    diagnostics: &mut Vec<Diagnostic>,
    mut text: TextContext<'_>,
) -> Result<GroupElement> {
    if let Some((subject, reason)) = &vml.left_out {
        diagnostics.push(Diagnostic::left_out(subject, reason));
    }
    let mut children = Vec::new();
    for item in &vml.items {
        children.extend(item_elements(item, media, diagnostics, &mut text)?);
    }
    Ok(GroupElement {
        transform: Transform::IDENTITY,
        clip: None,
        opacity: 1.0,
        effects: Vec::new(),
        children,
    })
}

/// The elements of one shape: what it draws, and its text.
fn item_elements(
    item: &VmlItem,
    media: &MediaRegistry,
    diagnostics: &mut Vec<Diagnostic>,
    text: &mut TextContext<'_>,
) -> Result<Vec<PositionedElement>> {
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
    let stroke = item.stroke.as_ref().map(|stroke| {
        let mut paint = Stroke::new(Paint::Solid(color(&stroke.color, 1.0)), stroke.weight);
        paint.dash = dash_lengths(&stroke.dash, stroke.weight);
        paint
    });
    let fill = item.fill.as_ref().map(|fill| fill_paint(fill, rect));
    let path = |path| {
        (fill.is_some() || stroke.is_some()).then(|| {
            PositionedElement::Path(PathElement {
                path,
                fill: fill.clone(),
                stroke: stroke.clone(),
            })
        })
    };
    let mut elements: Vec<PositionedElement> = Vec::new();
    match &item.geometry {
        VmlGeometry::Rect => elements.extend(path(Path::rect(rect))),
        VmlGeometry::RoundRect { corner } => {
            elements.extend(path(Path::round_rect(rect, corner * width.min(height))))
        }
        VmlGeometry::Oval => elements.extend(path(Path::ellipse(rect))),
        VmlGeometry::Freeform { commands } => elements.extend(path(freeform_path(commands, x, y))),
        VmlGeometry::Line => {
            if let Some(stroke) = item.stroke.as_ref() {
                // From the top-left to the bottom-right corner; a flip says
                // the other diagonal.
                elements.push(PositionedElement::Line {
                    start: Point { x, y },
                    end: Point {
                        x: x + width,
                        y: y + height,
                    },
                    width: stroke.weight,
                    color: color(&stroke.color, 1.0),
                    dash_pattern: dash_lengths(&stroke.dash, stroke.weight)
                        .and_then(|dash| Some((*dash.first()?, *dash.get(1)?))),
                });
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
            elements.push(if let Some(mut group) = cropped {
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
            });
        }
    }
    if let Some(shape) = &item.text {
        // The text is laid out as a text box in line is, in the shape's own
        // box, and moved to where the shape is.
        let mut group = super::inline_drawings::inline_shape_group(
            shape,
            (width, height),
            text.styles,
            text.input,
            media,
            text.fm,
            text.num_state,
            diagnostics,
            None,
        )?;
        group.transform = Transform {
            e: x,
            f: y,
            ..Transform::IDENTITY
        };
        elements.push(PositionedElement::Group(group));
    }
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
    Ok(if transform.is_identity() || elements.is_empty() {
        elements
    } else {
        vec![PositionedElement::Group(GroupElement {
            transform,
            clip: None,
            opacity: 1.0,
            effects: Vec::new(),
            children: elements,
        })]
    })
}

/// The dash of a stroke `weight` wide whose pattern is in widths: lengths in
/// points. `None` for a solid one, and for one with no width to scale by.
fn dash_lengths(dash: &[f64], weight: f64) -> Option<Vec<f64>> {
    (!dash.is_empty() && weight > 0.0).then(|| dash.iter().map(|length| length * weight).collect())
}

/// The path of a freeform whose box has its top-left corner at (`x`, `y`).
fn freeform_path(commands: &[VmlPathCommand], x: f64, y: f64) -> Path {
    let point = |(px, py): (f64, f64)| Point {
        x: x + px,
        y: y + py,
    };
    Path {
        commands: commands
            .iter()
            .map(|command| match *command {
                VmlPathCommand::MoveTo(to) => PathCommand::MoveTo(point(to)),
                VmlPathCommand::LineTo(to) => PathCommand::LineTo(point(to)),
                VmlPathCommand::CurveTo { c1, c2, to } => PathCommand::CurveTo {
                    c1: point(c1),
                    c2: point(c2),
                    to: point(to),
                },
                VmlPathCommand::Close => PathCommand::Close,
            })
            .collect(),
        fill_rule: FillRule::EvenOdd,
    }
}

/// The paint of a fill in `rect`: its flat colour, or its gradient.
fn fill_paint(fill: &VmlFill, rect: Rect) -> Paint {
    let color = |hex: &str| Color {
        a: fill.opacity,
        ..Color::from_hex(hex)
    };
    let Some(VmlGradient { kind, stops }) = &fill.gradient else {
        return Paint::Solid(color(&fill.color));
    };
    let stops: Vec<GradientStop> = stops
        .iter()
        .map(|(offset, hex)| GradientStop {
            offset: *offset,
            color: color(hex),
        })
        .collect();
    match kind {
        VmlGradientKind::Linear { degrees } => {
            let (sin, cos) = degrees.to_radians().sin_cos();
            // The line through the centre that reaches the corners.
            let half = (rect.width * cos.abs() + rect.height * sin.abs()) / 2.0;
            let centre = Point {
                x: rect.x + rect.width / 2.0,
                y: rect.y + rect.height / 2.0,
            };
            Paint::Linear {
                start: Point {
                    x: centre.x - cos * half,
                    y: centre.y - sin * half,
                },
                end: Point {
                    x: centre.x + cos * half,
                    y: centre.y + sin * half,
                },
                stops,
                extend: (true, true),
            }
        }
        VmlGradientKind::Radial { centre } => {
            let at = Point {
                x: rect.x + centre.0 * rect.width,
                y: rect.y + centre.1 * rect.height,
            };
            let far = |from: f64, low: f64, high: f64| (from - low).abs().max((from - high).abs());
            let radius = far(at.x, rect.x, rect.x + rect.width).hypot(far(
                at.y,
                rect.y,
                rect.y + rect.height,
            ));
            Paint::Radial {
                center: at,
                radius,
                focal: at,
                stops,
                extend: (true, true),
            }
        }
    }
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
