//! The paint of a shape's gradient fill and outline, which VML shapes and
//! DrawingML shapes share.

use crate::block::{LookGradient, LookOutline, ShapeLook};
use oxoffice_docx_oxml::drawing::{CT_Shape, ShapeColor, ShapeGradient, ShapeGradientKind};
use oxoffice_docx_oxml::theme::Theme;
use oxoffice_drawing::color::{ColorChoice, ColorMap, RgbColor, resolve_color};
use oxoffice_layout::{Color, GradientStop, Paint, Point, Rect, Stroke};

/// What resolves a theme colour of a shape: the theme, and the document's
/// colour map (`bg1`, `tx1`... to theme slots).
#[derive(Clone, Copy)]
pub(crate) struct Palette<'a> {
    pub theme: Option<&'a Theme>,
    pub map: &'a ColorMap,
}

/// A shape colour as a layout colour: a theme colour from the palette, its
/// transforms and transparency applied. `None` for one that does not resolve
/// (no theme, a placeholder colour): the part it paints is left out.
pub(crate) fn color_of(color: &ShapeColor, palette: Palette<'_>) -> Option<Color> {
    match color {
        ShapeColor::Rgb(hex) => Some(Color::from_hex(hex)),
        ShapeColor::Themed(choice) => themed_color(choice, palette),
    }
}

fn themed_color(choice: &ColorChoice, palette: Palette<'_>) -> Option<Color> {
    let slots = palette.theme.map(|theme| &theme.colors);
    let lookup: Vec<(&str, RgbColor)> = [
        "dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5",
        "accent6", "hlink", "folHlink",
    ]
    .into_iter()
    .filter_map(|name| {
        let hex = slots?.get(name)?;
        Some((name, RgbColor::parse(hex).ok()?))
    })
    .chain([
        ("black", RgbColor::new(0, 0, 0)),
        ("white", RgbColor::new(255, 255, 255)),
    ])
    .collect();
    let color = resolve_color(choice, palette.map, &lookup).ok()?;
    Some(Color {
        r: f64::from(color.red) / 255.0,
        g: f64::from(color.green) / 255.0,
        b: f64::from(color.blue) / 255.0,
        a: f64::from(color.alpha) / 255.0,
    })
}

/// The resolved gradient of a shape; `None` when a stop does not resolve.
pub(crate) fn look_gradient(
    gradient: &ShapeGradient,
    palette: Palette<'_>,
) -> Option<LookGradient> {
    Some(LookGradient {
        kind: gradient.kind.clone(),
        stops: gradient
            .stops
            .iter()
            .map(|(offset, color)| {
                Some(GradientStop {
                    offset: *offset,
                    color: color_of(color, palette)?,
                })
            })
            .collect::<Option<_>>()?,
    })
}

/// The colour fill and the look of a DrawingML shape: its solid colour (the
/// themed or transformed one first), then its gradient and outline.
pub(crate) fn shape_look(shape: &CT_Shape, palette: Palette<'_>) -> (Option<Color>, ShapeLook) {
    let fill = shape
        .themed_fill
        .as_ref()
        .and_then(|choice| themed_color(choice, palette))
        .or_else(|| shape.solid_fill.as_deref().map(Color::from_hex));
    let look = ShapeLook {
        gradient: shape
            .gradient
            .as_ref()
            .and_then(|gradient| look_gradient(gradient, palette)),
        outline: shape.outline.as_ref().and_then(|outline| {
            Some(LookOutline {
                color: color_of(&outline.color, palette)?,
                width: outline.width.to_pt(),
                dash: outline.dash.clone(),
            })
        }),
    };
    (fill, look)
}

/// The paint of `gradient` over `rect`, its colours at `opacity`.
pub(crate) fn gradient_paint(gradient: &LookGradient, opacity: f64, rect: Rect) -> Paint {
    let stops: Vec<GradientStop> = gradient
        .stops
        .iter()
        .map(|stop| GradientStop {
            offset: stop.offset,
            color: Color {
                a: opacity * stop.color.a,
                ..stop.color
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
pub(crate) fn outline_stroke(outline: &LookOutline) -> Stroke {
    let mut stroke = Stroke::new(Paint::Solid(outline.color), outline.width);
    stroke.dash = dash_lengths(&outline.dash, outline.width);
    stroke
}

/// `paint` blended towards white (`shade` > 0) or black (`shade` < 0) by the
/// fraction `shade`, as a preset's `lighten` and `darken` paths are.
pub(crate) fn shaded(paint: &Paint, shade: f64) -> Paint {
    let blend = |color: Color| {
        let channel = |value: f64| {
            if shade >= 0.0 {
                value * (1.0 - shade) + shade
            } else {
                value * (1.0 + shade)
            }
        };
        Color {
            r: channel(color.r),
            g: channel(color.g),
            b: channel(color.b),
            a: color.a,
        }
    };
    let stops = |stops: &[GradientStop]| {
        stops
            .iter()
            .map(|stop| GradientStop {
                color: blend(stop.color),
                ..*stop
            })
            .collect()
    };
    match paint {
        Paint::Solid(color) => Paint::Solid(blend(*color)),
        Paint::Linear {
            start,
            end,
            stops: s,
            extend,
        } => Paint::Linear {
            start: *start,
            end: *end,
            stops: stops(s),
            extend: *extend,
        },
        Paint::Radial {
            center,
            radius,
            focal,
            stops: s,
            extend,
        } => Paint::Radial {
            center: *center,
            radius: *radius,
            focal: *focal,
            stops: stops(s),
            extend: *extend,
        },
        other => other.clone(),
    }
}
