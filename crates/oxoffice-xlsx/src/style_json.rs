//! The JSON records of a resolved style: the full one (`cells --json`) and the
//! compact one (`cells --json --compact`), one source for the CLI and for
//! Python's `Style.to_dict()`.
//!
//! The compact record is one flat object of the parts that differ from the
//! schema default, under the keyword names of `set_style`, so that for a
//! style made of writable parts `set_style(range, **record)` writes it back.
//! A part `set_style` cannot write is told under a key of its own
//! (`underline_style`, `fill_pattern`, `fill_gradient`, `style_name`).

use serde_json::{Map, Value, json};

use crate::{Border, BorderSide, Color, ColorSource, Fill, Font, ResolvedStyle};

fn color(color: &Option<Color>) -> Value {
    match color {
        Some(color) => json!({
            "rgb": color.rgb,
            "source": color.source.kind(),
            "index": color.source.index(),
            "tint": color.tint,
        }),
        None => Value::Null,
    }
}

fn side(side: &BorderSide) -> Value {
    json!({"style": side.style, "color": color(&side.color)})
}

fn border(border: &Border) -> Value {
    json!({
        "left": side(&border.left),
        "right": side(&border.right),
        "top": side(&border.top),
        "bottom": side(&border.bottom),
        "diagonal": side(&border.diagonal),
        "diagonal_up": border.diagonal_up,
        "diagonal_down": border.diagonal_down,
    })
}

fn fill(fill: &Fill) -> Value {
    match fill {
        Fill::Pattern {
            pattern,
            foreground,
            background,
        } => json!({
            "type": "pattern",
            "pattern": pattern,
            "foreground": color(foreground),
            "background": color(background),
        }),
        Fill::Gradient {
            kind,
            degree,
            left,
            right,
            top,
            bottom,
            stops,
        } => json!({
            "type": "gradient",
            "gradient": kind,
            "degree": degree,
            "left": left,
            "right": right,
            "top": top,
            "bottom": bottom,
            "stops": stops
                .iter()
                .map(|stop| json!({"position": stop.position, "color": color(&stop.color)}))
                .collect::<Vec<_>>(),
        }),
    }
}

/// The full record of a font, of a style or of a run.
pub fn font(font: &Font) -> Value {
    json!({
        "name": font.name,
        "size": font.size,
        "bold": font.bold,
        "italic": font.italic,
        "underline": font.underline,
        "strike": font.strike,
        "vertical_align": font.vertical_align,
        "color": color(&font.color),
    })
}

/// A resolved style: the record `cells --json` gives, or with `compact` the
/// flat one of `cells --json --compact`.
pub fn style(style: &ResolvedStyle, compact: bool) -> Value {
    if compact {
        return compact_style(style);
    }
    let alignment = &style.alignment;
    json!({
        "number_format": style.number_format,
        "font": font(&style.font),
        "font_size_inherited": style.font_size_inherited,
        "fill": fill(&style.fill),
        "border": border(&style.border),
        "alignment": {
            "horizontal": alignment.horizontal,
            "vertical": alignment.vertical,
            "wrap_text": alignment.wrap_text,
            "shrink_to_fit": alignment.shrink_to_fit,
            "indent": alignment.indent,
            "text_rotation": alignment.text_rotation,
            "reading_order": alignment.reading_order,
        },
        "protection": {
            "locked": style.protection.locked,
            "hidden": style.protection.hidden,
        },
        "style_name": style.style_name,
    })
}

/// `RRGGBB`, or `auto` for the application's own colour (`auto`, or the system
/// foreground `indexed` 64 that `set_style` writes for an automatic side) or one
/// that cannot be resolved; `None` for no colour.
fn rgb(color: &Option<Color>) -> Option<String> {
    color
        .as_ref()
        .map(|color| match (&color.source, &color.rgb) {
            (ColorSource::Auto | ColorSource::Indexed(64), _) | (_, None) => "auto".to_owned(),
            (_, Some(rgb)) => rgb.clone(),
        })
}

/// The font parts of a compact record, a run's keys when `run`. A style leaves
/// out the default text colour (the theme's, `theme` 1).
fn font_parts(font: &Font, record: &mut Map<String, Value>, run: bool) {
    let mut put = |key: &str, value: Value| {
        record.insert(key.to_owned(), value);
    };
    if let Some(name) = &font.name {
        put("font_name", json!(name));
    }
    if let Some(size) = font.size {
        put("font_size", json!(size));
    }
    for (set, key) in [(font.bold, "bold"), (font.italic, "italic")] {
        if set {
            put(key, json!(true));
        }
    }
    match font.underline.as_deref() {
        None | Some("none") => {}
        Some("single") => put("underline", json!(true)),
        // A run's `underline` takes the style itself, a style's takes a flag.
        Some(other) if run => put("underline", json!(other)),
        Some(other) => put("underline_style", json!(other)),
    }
    if font.strike {
        put("strike", json!(true));
    }
    if let Some(align @ ("superscript" | "subscript")) = font.vertical_align.as_deref() {
        put(
            if run {
                "vertical_align"
            } else {
                "font_vertical_align"
            },
            json!(align),
        );
    }
    let default_text = matches!(
        font.color,
        Some(Color {
            source: ColorSource::Theme(1),
            tint,
            ..
        }) if tint == 0.0
    );
    if (run || !default_text)
        && let Some(color) = rgb(&font.color)
    {
        put("font_color", json!(color));
    }
}

/// The compact record of a font run: the keys of a `rich_text` entry's run.
pub fn compact_run_font(font: &Font, record: &mut Map<String, Value>) {
    font_parts(font, record, true);
}

fn compact_style(style: &ResolvedStyle) -> Value {
    let mut record = Map::new();
    if style.number_format != "General" {
        record.insert("number_format".to_owned(), json!(style.number_format));
    }
    font_parts(&style.font, &mut record, false);
    match &style.fill {
        Fill::Pattern { pattern, .. } if pattern == "none" => {}
        Fill::Pattern {
            pattern,
            foreground: Some(Color { rgb: Some(rgb), .. }),
            ..
        } if pattern == "solid" => {
            record.insert("fill".to_owned(), json!(rgb));
        }
        Fill::Pattern {
            pattern,
            foreground,
            background,
        } => {
            record.insert("fill_pattern".to_owned(), json!(pattern));
            for (key, color) in [
                ("fill_pattern_color", foreground),
                ("fill_pattern_background", background),
            ] {
                if let Some(color) = rgb(color) {
                    record.insert(key.to_owned(), json!(color));
                }
            }
        }
        Fill::Gradient { .. } => {
            let Value::Object(mut gradient) = fill(&style.fill) else {
                unreachable!("a fill is an object");
            };
            gradient.remove("type");
            // Colours as in the rest of the record: `RRGGBB`.
            if let Fill::Gradient { stops, .. } = &style.fill {
                let stops: Vec<Value> = stops
                    .iter()
                    .map(|stop| json!({"position": stop.position, "color": rgb(&stop.color)}))
                    .collect();
                gradient.insert("stops".to_owned(), Value::Array(stops));
            }
            record.insert("fill_gradient".to_owned(), Value::Object(gradient));
        }
    }
    let alignment = &style.alignment;
    if alignment.horizontal != "general" {
        record.insert("horizontal".to_owned(), json!(alignment.horizontal));
    }
    if alignment.vertical != "bottom" {
        record.insert("vertical".to_owned(), json!(alignment.vertical));
    }
    for (value, key) in [
        (alignment.indent, "indent"),
        (alignment.text_rotation, "text_rotation"),
        (alignment.reading_order, "reading_order"),
    ] {
        if value != 0 {
            record.insert(key.to_owned(), json!(value));
        }
    }
    for (set, key) in [
        (alignment.wrap_text, "wrap_text"),
        (alignment.shrink_to_fit, "shrink_to_fit"),
    ] {
        if set {
            record.insert(key.to_owned(), json!(true));
        }
    }
    let border = &style.border;
    let (left, right, top, bottom) = (&border.left, &border.right, &border.top, &border.bottom);
    // A side in the automatic colour names none.
    let colour = |side: &BorderSide| rgb(&side.color).filter(|colour| colour != "auto");
    // Four equal sides are one `border`, as `set_style` writes them.
    let box_style = left.style != "none"
        && [right, top, bottom]
            .iter()
            .all(|side| side.style == left.style && colour(side) == colour(left));
    let mut sides = vec![(&border.diagonal, "diagonal")];
    if box_style {
        record.insert("border".to_owned(), json!(left.style));
        if let Some(rgb) = colour(left) {
            record.insert("border_color".to_owned(), json!(rgb));
        }
    } else {
        sides.extend([
            (left, "left"),
            (right, "right"),
            (top, "top"),
            (bottom, "bottom"),
        ]);
    }
    for (side, name) in sides {
        if side.style == "none" {
            continue;
        }
        record.insert(format!("border_{name}"), json!(side.style));
        if let Some(rgb) = colour(side) {
            record.insert(format!("border_{name}_color"), json!(rgb));
        }
    }
    for (set, key) in [
        (border.diagonal_up, "border_diagonal_up"),
        (border.diagonal_down, "border_diagonal_down"),
    ] {
        if set {
            record.insert(key.to_owned(), json!(true));
        }
    }
    if !style.protection.locked {
        record.insert("locked".to_owned(), json!(false));
    }
    if style.protection.hidden {
        record.insert("hidden".to_owned(), json!(true));
    }
    // The workbook's default cell style goes, whatever its name ("Standard").
    if let Some(name) = style
        .style_name
        .as_deref()
        .filter(|_| !style.style_name_is_default)
    {
        record.insert("style_name".to_owned(), json!(name));
    }
    Value::Object(record)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GradientStop;

    fn calibri() -> Font {
        Font {
            name: Some("Calibri".to_owned()),
            size: Some(11.0),
            ..Font::default()
        }
    }

    /// What `set_style` cannot write is told under a key of its own.
    #[test]
    fn parts_set_style_cannot_write_are_told_under_keys_of_their_own() {
        let theme = |index, tint| Color {
            rgb: Some("112233".to_owned()),
            source: ColorSource::Theme(index),
            tint,
        };
        let cases: Vec<(&str, ResolvedStyle, Value)> = vec![
            (
                "a pattern other than solid",
                ResolvedStyle {
                    fill: Fill::Pattern {
                        pattern: "gray125".to_owned(),
                        foreground: Some(Color::from_hex("ff0000")),
                        background: None,
                    },
                    ..ResolvedStyle::default()
                },
                json!({"fill_pattern": "gray125", "fill_pattern_color": "FF0000"}),
            ),
            (
                "a solid fill whose colour does not resolve",
                ResolvedStyle {
                    fill: Fill::Pattern {
                        pattern: "solid".to_owned(),
                        foreground: None,
                        background: None,
                    },
                    ..ResolvedStyle::default()
                },
                json!({"fill_pattern": "solid"}),
            ),
            (
                "a gradient",
                ResolvedStyle {
                    fill: Fill::Gradient {
                        kind: "linear".to_owned(),
                        degree: 90.0,
                        left: 0.0,
                        right: 0.0,
                        top: 0.0,
                        bottom: 0.0,
                        stops: vec![GradientStop {
                            position: 0.0,
                            color: Some(Color::from_hex("00FF00")),
                        }],
                    },
                    ..ResolvedStyle::default()
                },
                json!({"fill_gradient": {"gradient": "linear", "degree": 90.0, "left": 0.0,
                    "right": 0.0, "top": 0.0, "bottom": 0.0,
                    "stops": [{"position": 0.0, "color": "00FF00"}]}}),
            ),
            (
                "an underline other than single, a named style",
                ResolvedStyle {
                    font: Font {
                        underline: Some("double".to_owned()),
                        ..Font::default()
                    },
                    style_name: Some("Note".to_owned()),
                    ..ResolvedStyle::default()
                },
                json!({"underline_style": "double", "style_name": "Note"}),
            ),
            (
                "the default named style, by whatever name",
                ResolvedStyle {
                    style_name: Some("Standard".to_owned()),
                    style_name_is_default: true,
                    ..ResolvedStyle::default()
                },
                json!({}),
            ),
            (
                "a font colour of the theme: only the default text colour goes",
                ResolvedStyle {
                    font: Font {
                        color: Some(theme(4, 0.4)),
                        ..Font::default()
                    },
                    ..ResolvedStyle::default()
                },
                json!({"font_color": "112233"}),
            ),
            (
                "the default text colour",
                ResolvedStyle {
                    font: Font {
                        color: Some(theme(1, 0.0)),
                        ..Font::default()
                    },
                    ..ResolvedStyle::default()
                },
                json!({}),
            ),
        ];
        for (case, style, expected) in cases {
            assert_eq!(compact_style(&style), expected, "{case}");
        }
        let mut automatic = ResolvedStyle::default();
        automatic.font.color = Some(Color {
            rgb: None,
            source: ColorSource::Auto,
            tint: 0.0,
        });
        assert_eq!(compact_style(&automatic), json!({"font_color": "auto"}));
        let mut run = Map::new();
        compact_run_font(
            &Font {
                underline: Some("double".to_owned()),
                vertical_align: Some("subscript".to_owned()),
                color: Some(theme(1, 0.0)),
                ..calibri()
            },
            &mut run,
        );
        assert_eq!(
            Value::Object(run),
            json!({"font_name": "Calibri", "font_size": 11.0, "underline": "double",
                "vertical_align": "subscript", "font_color": "112233"})
        );
    }
}
