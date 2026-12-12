//! The paint of a shape's gradient fill and outline, which VML shapes and
//! DrawingML shapes share.

use oxoffice_docx_oxml::drawing::{ShapeGradient, ShapeGradientKind, ShapeOutline};
use oxoffice_layout::{Color, GradientStop, Paint, Point, Rect, Stroke};

/// The paint of `gradient` over `rect`, its colours at `opacity`.
pub(crate) fn gradient_paint(gradient: &ShapeGradient, opacity: f64, rect: Rect) -> Paint {
    let stops: Vec<GradientStop> = gradient
        .stops
        .iter()
        .map(|(offset, hex)| GradientStop {
            offset: *offset,
            color: Color {
                a: opacity,
                ..Color::from_hex(hex)
            },
        })
        .collect();
    match gradient.kind {
        ShapeGradientKind::Linear { degrees } => {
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
        ShapeGradientKind::Radial { centre } => {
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

/// The dash of a stroke `weight` wide whose pattern is in widths: lengths in
/// points. `None` for a solid one, and for one with no width to scale by.
pub(crate) fn dash_lengths(dash: &[f64], weight: f64) -> Option<Vec<f64>> {
    (!dash.is_empty() && weight > 0.0).then(|| dash.iter().map(|length| length * weight).collect())
}

/// The stroke of a shape's outline.
pub(crate) fn outline_stroke(outline: &ShapeOutline) -> Stroke {
    let weight = outline.width.to_pt();
    let mut stroke = Stroke::new(Paint::Solid(Color::from_hex(&outline.color)), weight);
    stroke.dash = dash_lengths(&outline.dash, weight);
    stroke
}
