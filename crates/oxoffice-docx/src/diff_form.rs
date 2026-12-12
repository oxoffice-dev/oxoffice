//! The form of two paragraphs whose text did not change: resolved run
//! formatting, paragraph style, numbering, alignment, indentation and
//! spacing. See `specs/2026-12-05-docx-diff-form.md`.

use oxoffice_docx_oxml::properties::{CT_PPr, CT_RPr};
use oxoffice_docx_oxml::shared::{ST_Jc, ST_Underline};
use oxoffice_docx_oxml::text::{CT_P, CT_R, RunContent};
use serde_json::{Value, json};

use crate::Document;
use crate::paragraph::ParagraphRef;

/// The keys compared on a run, in the order a change lists them.
const RUN_KEYS: [&str; 20] = [
    "bold",
    "italic",
    "underline",
    "strike",
    "double_strike",
    "highlight",
    "color",
    "size",
    "font",
    "vertical_align",
    "all_caps",
    "small_caps",
    "hidden",
    "outline",
    "shadow",
    "emboss",
    "imprint",
    "shading",
    "spacing",
    "language",
];

/// The keys compared on a paragraph, in the order a change lists them.
const PARAGRAPH_KEYS: [&str; 10] = [
    "style",
    "list_format",
    "list_text",
    "list_level",
    "alignment",
    "indent_left",
    "indent_right",
    "indent_first_line",
    "space_before",
    "space_after",
];

/// One paragraph's resolved form: the values of [`PARAGRAPH_KEYS`], and the
/// runs as character ranges of its text, adjacent runs of the same look
/// merged, with the values of [`RUN_KEYS`].
pub(crate) struct ParagraphForm {
    text: String,
    paragraph: Vec<Value>,
    runs: Vec<RunSpan>,
}

struct RunSpan {
    end: usize,
    values: Vec<Value>,
}

/// One change of form of a pair of paragraphs: `range` is `None` for the
/// paragraph's own properties, else the characters `start..end` of its text;
/// `changes` lists the keys that differ with their old and new values.
pub(crate) struct ParagraphChange {
    pub range: Option<(usize, usize)>,
    pub changes: Vec<(&'static str, Value, Value)>,
}

/// A theme colour as Word shows it: shade and tint act on the lightness of
/// the colour in HSL (`themeShade` multiplies it by `shade / 255`, `themeTint`
/// moves it toward white, `L * tint / 255 + (255 - tint) / 255`), hue and
/// saturation kept.
pub(crate) fn shaded_hex(rgb: [u8; 3], tint: Option<u8>, shade: Option<u8>) -> String {
    let [red, green, blue] = rgb.map(|channel| f64::from(channel) / 255.0);
    let (max, min) = (red.max(green).max(blue), red.min(green).min(blue));
    let mut lightness = (max + min) / 2.0;
    let delta = max - min;
    let saturation = if delta == 0.0 {
        0.0
    } else {
        delta / (1.0 - (2.0 * lightness - 1.0).abs())
    };
    let hue = if delta == 0.0 {
        0.0
    } else if max == red {
        ((green - blue) / delta).rem_euclid(6.0)
    } else if max == green {
        (blue - red) / delta + 2.0
    } else {
        (red - green) / delta + 4.0
    };
    if let Some(shade) = shade {
        lightness *= f64::from(shade) / 255.0;
    }
    if let Some(tint) = tint {
        let tint = f64::from(tint) / 255.0;
        lightness = lightness * tint + (1.0 - tint);
    }
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let second = chroma * (1.0 - (hue.rem_euclid(2.0) - 1.0).abs());
    let offset = lightness - chroma / 2.0;
    let (r, g, b) = match hue as u32 {
        0 => (chroma, second, 0.0),
        1 => (second, chroma, 0.0),
        2 => (0.0, chroma, second),
        3 => (0.0, second, chroma),
        4 => (second, 0.0, chroma),
        _ => (chroma, 0.0, second),
    };
    let channel = |value: f64| ((value + offset) * 255.0 + 1e-9).floor().clamp(0.0, 255.0) as u8;
    format!("{:02X}{:02X}{:02X}", channel(r), channel(g), channel(b))
}

/// A number as JSON: whole values without a fraction.
fn number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 1e12 {
        json!(value as i64)
    } else {
        json!(value)
    }
}

fn points(twips: Option<oxoffice_core::Twips>) -> Value {
    number(f64::from(twips.map_or(0, |value| value.0)) / 20.0)
}

impl Document {
    /// The resolved form of a paragraph: style and direct formatting merged,
    /// never the style or numbering ids of the file.
    /// `cell` is, for a paragraph of a table cell, its effective paragraph
    /// properties as layout resolves them (table style, style and direct) and
    /// the run layer of the table style; both are merged under the paragraph's
    /// own style and direct formatting. Outside a table `None`.
    pub(crate) fn paragraph_form(
        &self,
        paragraph: &CT_P,
        cell: Option<(&CT_PPr, Option<&CT_RPr>)>,
    ) -> ParagraphForm {
        let reference = ParagraphRef { inner: paragraph };
        let table_paragraph = cell.map(|(paragraph, _)| paragraph);
        let table_run = cell.and_then(|(_, run)| run);
        let effective = self.effective_paragraph_properties_in_table(&reference, table_paragraph);
        let style_id = paragraph
            .properties
            .as_ref()
            .and_then(|properties| properties.style_id.as_deref())
            .or_else(|| {
                self.styles
                    .get_default(oxoffice_docx_oxml::styles::StyleType::Paragraph)
                    .map(|style| style.style_id.as_str())
            });
        let style = style_id.map(|id| {
            self.styles
                .get_by_id(id)
                .and_then(|style| style.name.clone())
                .unwrap_or_else(|| id.to_owned())
                // Word writes `heading 1`, Google `Heading 1`.
                .to_lowercase()
        });
        let level = effective
            .num_id
            .filter(|id| *id != 0)
            .map(|id| (id, effective.num_ilvl.unwrap_or(0)));
        let numbering = level.and_then(|(id, level)| self.numbering_level(id, level));
        let alignment = match effective.jc {
            None | Some(ST_Jc::Start) => "left",
            Some(ST_Jc::End) => "right",
            Some(other) => other.to_str(),
        };
        let first_line = match (effective.ind_first_line, effective.ind_hanging) {
            (_, Some(hanging)) => Some(oxoffice_core::Twips(-hanging.0)),
            (first, None) => first,
        };
        let paragraph_values = vec![
            json!(style),
            json!(numbering.as_ref().map(|level| level.format_name)),
            json!(numbering.as_ref().and_then(|level| level.level_text)),
            json!(level.map(|(_, level)| level)),
            json!(alignment),
            points(effective.ind_left.or(effective.ind_start)),
            points(effective.ind_right.or(effective.ind_end)),
            points(first_line),
            points(effective.space_before),
            points(effective.space_after),
        ];

        let mut text = String::new();
        let mut runs: Vec<RunSpan> = Vec::new();
        let mut position = 0;
        for run in paragraph.accepted_bookmark_runs() {
            for (run_text, values) in self.run_pieces(&reference, run, table_run) {
                let length = run_text.chars().count();
                if length == 0 {
                    continue;
                }
                text.push_str(&run_text);
                match runs.last_mut() {
                    Some(last) if last.values == values => last.end += length,
                    _ => runs.push(RunSpan {
                        end: position + length,
                        values,
                    }),
                }
                position += length;
            }
        }
        ParagraphForm {
            text,
            paragraph: paragraph_values,
            runs,
        }
    }

    /// The text of a run with the values of its look. A run holding a field
    /// reads in pieces: what the field displays has the look of its own
    /// result runs, the rest the run's.
    fn run_pieces(
        &self,
        paragraph: &ParagraphRef<'_>,
        run: &CT_R,
        table: Option<&CT_RPr>,
    ) -> Vec<(String, Vec<Value>)> {
        let whole = || {
            vec![(
                run.accepted_text(),
                self.run_values(paragraph, run.properties.as_deref(), table),
            )]
        };
        if !run
            .content
            .iter()
            .any(|content| matches!(content, RunContent::Field(_)))
        {
            return whole();
        }
        let mut pieces = Vec::new();
        for content in &run.content {
            let result_runs = match content {
                RunContent::Field(field) => field.cached_result_runs().filter(|runs| {
                    runs.iter().map(CT_R::accepted_text).collect::<String>() == field.cached_result
                }),
                _ => None,
            };
            match result_runs {
                Some(results) => pieces.extend(results.iter().map(|result| {
                    (
                        result.accepted_text(),
                        self.run_values(paragraph, result.properties.as_deref(), table),
                    )
                })),
                None => {
                    let mut one = CT_R::new("");
                    one.content = vec![content.clone()];
                    pieces.push((
                        one.accepted_text(),
                        self.run_values(paragraph, run.properties.as_deref(), table),
                    ));
                }
            }
        }
        // The pieces must read what the run does, else keep it whole.
        let joined: String = pieces.iter().map(|(text, _)| text.as_str()).collect();
        if joined == run.accepted_text() {
            pieces
        } else {
            whole()
        }
    }

    fn run_values(
        &self,
        paragraph: &ParagraphRef<'_>,
        direct: Option<&CT_RPr>,
        table: Option<&CT_RPr>,
    ) -> Vec<Value> {
        let effective = self.effective_run_properties_in_table(paragraph, direct, table);
        let flag = |value: Option<bool>| json!(value.unwrap_or(false));
        let named = |value: Option<&'static str>| match value {
            None | Some("none") => Value::Null,
            Some(name) => json!(name),
        };
        let color = match (&effective.color_theme, &effective.color) {
            (Some(theme), _) => match self.theme_slot_rgb(theme) {
                Some(rgb) => json!(shaded_hex(
                    rgb,
                    effective.color_theme_tint,
                    effective.color_theme_shade
                )),
                None => {
                    let mut name = theme.clone();
                    if let Some(tint) = effective.color_theme_tint {
                        name.push_str(&format!("+tint{tint}"));
                    }
                    if let Some(shade) = effective.color_theme_shade {
                        name.push_str(&format!("+shade{shade}"));
                    }
                    json!(name)
                }
            },
            (None, Some(hex)) if !hex.eq_ignore_ascii_case("auto") => json!(hex.to_uppercase()),
            _ => Value::Null,
        };
        // A slot's theme font wins over the family beside it, as in the render.
        let font = effective
            .font_ascii_theme
            .as_ref()
            .or(effective.font_ascii.as_ref())
            .or(effective.font_hansi_theme.as_ref())
            .or(effective.font_hansi.as_ref());
        let vertical_align = match effective.vert_align.as_deref() {
            Some(side @ ("superscript" | "subscript")) => json!(side),
            _ => Value::Null,
        };
        let shading = effective
            .shading
            .as_ref()
            .and_then(|shading| shading.fill.as_ref())
            .filter(|fill| !fill.eq_ignore_ascii_case("auto"))
            .map(|fill| json!(fill.to_uppercase()))
            .unwrap_or(Value::Null);
        vec![
            flag(effective.bold),
            flag(effective.italic),
            named(effective.underline.map(ST_Underline::to_str)),
            flag(effective.strike),
            flag(effective.dstrike),
            named(effective.highlight.map(|value| value.to_str())),
            color,
            effective
                .sz
                .map_or(Value::Null, |size| number(size.to_pt())),
            json!(font),
            vertical_align,
            flag(effective.caps),
            flag(effective.small_caps),
            flag(effective.vanish),
            flag(effective.outline),
            flag(effective.shadow),
            flag(effective.emboss),
            flag(effective.imprint),
            shading,
            effective
                .spacing
                .map_or(Value::Null, |value| number(f64::from(value.0) / 20.0)),
            json!(effective.language),
        ]
    }
}

/// The changes of form between two paragraphs of the same text, the
/// paragraph's own first, then the runs' by character range. Adjacent
/// characters with the same change are one range.
pub(crate) fn compare(old: &ParagraphForm, new: &ParagraphForm) -> Vec<ParagraphChange> {
    let mut changes = Vec::new();
    let paragraph = keyed(&PARAGRAPH_KEYS, &old.paragraph, &new.paragraph);
    if !paragraph.is_empty() {
        changes.push(ParagraphChange {
            range: None,
            changes: paragraph,
        });
    }
    // Runs only compare where both sides read the same characters.
    if old.text != new.text {
        return changes;
    }
    let (mut i, mut j, mut at) = (0, 0, 0);
    let mut pending: Option<ParagraphChange> = None;
    while i < old.runs.len() && j < new.runs.len() {
        let (a, b) = (&old.runs[i], &new.runs[j]);
        let end = a.end.min(b.end);
        let difference = keyed(&RUN_KEYS, &a.values, &b.values);
        match (&mut pending, difference.is_empty()) {
            (Some(open), false)
                if open.changes == difference && open.range.is_some_and(|(_, to)| to == at) =>
            {
                open.range = open.range.map(|(from, _)| (from, end));
            }
            (_, false) => {
                changes.extend(pending.take());
                pending = Some(ParagraphChange {
                    range: Some((at, end)),
                    changes: difference,
                });
            }
            (_, true) => changes.extend(pending.take()),
        }
        at = end;
        if a.end == end {
            i += 1;
        }
        if b.end == end {
            j += 1;
        }
    }
    changes.extend(pending);
    changes
}

/// Whether two values of a key are the same look. Colours (`color`,
/// `shading`) are the same when every channel is within one step: a colour
/// computed from a theme shade or tint can be one step off the value Word
/// cached for it.
fn same_value(key: &str, old: &Value, new: &Value) -> bool {
    if old == new {
        return true;
    }
    if !matches!(key, "color" | "shading") {
        return false;
    }
    let channels = |value: &Value| -> Option<Vec<i32>> {
        let hex = value.as_str().filter(|hex| hex.len() == 6)?;
        (0..3)
            .map(|at| i32::from_str_radix(hex.get(2 * at..2 * at + 2)?, 16).ok())
            .collect()
    };
    match (channels(old), channels(new)) {
        (Some(a), Some(b)) => a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= 1),
        _ => false,
    }
}

fn keyed(keys: &[&'static str], old: &[Value], new: &[Value]) -> Vec<(&'static str, Value, Value)> {
    keys.iter()
        .zip(old.iter().zip(new))
        .filter(|(key, (a, b))| !same_value(key, a, b))
        .map(|(key, (a, b))| (*key, a.clone(), b.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::shaded_hex;

    /// A theme colour, its tint and shade, and the colour Word shows.
    type Case = ([u8; 3], Option<u8>, Option<u8>, &'static str);

    /// Word's own cached values of shaded and tinted theme colours (the
    /// corpus `w:shd` fills with `themeFillShade` and `themeFillTint`). The
    /// lightness arithmetic is Word's; its last rounding is not known, so three
    /// values come out one step off in one channel (`E36C09` for `E36C0A`,
    /// `943734` for `943634`, `A7C0DE` for `A7BFDE`); per-channel arithmetic
    /// was off by up to 38 steps.
    #[test]
    fn shade_and_tint_work_on_lightness_as_word_computes_them() {
        let cases: [Case; 7] = [
            ([0xF7, 0x96, 0x46], None, Some(0xBF), "E36C0A"),
            ([0xC0, 0x50, 0x4D], None, Some(0xBF), "943634"),
            ([0x9B, 0xBB, 0x59], None, Some(0xBF), "76923C"),
            ([0x1F, 0x49, 0x7D], None, Some(0xBF), "17365D"),
            ([0x4F, 0x81, 0xBD], Some(0x3F), None, "D3DFEE"),
            ([0x4F, 0x81, 0xBD], Some(0x7F), None, "A7BFDE"),
            ([0xFF, 0xFF, 0xFF], None, Some(0xD8), "D8D8D8"),
        ];
        let channels = |hex: &str| {
            (0..3)
                .map(|at| i32::from_str_radix(&hex[2 * at..2 * at + 2], 16).unwrap())
                .collect::<Vec<_>>()
        };
        let mut exact = 0;
        for (rgb, tint, shade, expected) in cases {
            let got = shaded_hex(rgb, tint, shade);
            let off = channels(&got)
                .iter()
                .zip(channels(expected))
                .map(|(a, b)| (a - b).abs())
                .max()
                .unwrap();
            assert!(off <= 1, "{rgb:?} {tint:?} {shade:?}: {got} for {expected}");
            exact += usize::from(got == expected);
        }
        assert_eq!(exact, 4);
    }

    /// A shaded theme colour is the literal value Word cached when it is one
    /// step off in a channel, and a different colour when it is further.
    #[test]
    fn colours_within_one_step_are_the_same_look() {
        use super::{RUN_KEYS, keyed};
        use serde_json::{Value, json};
        let values = |color: &str| {
            let mut values = vec![Value::Null; RUN_KEYS.len()];
            values[6] = json!(color);
            values
        };
        assert_eq!(RUN_KEYS[6], "color");
        let differ =
            |old: &str, new: &str| !keyed(&RUN_KEYS, &values(old), &values(new)).is_empty();
        assert!(!differ("E36C09", "E36C0A"));
        assert!(!differ("943734", "943634"));
        assert!(differ("E36C0A", "E36C0C"));
        assert!(differ("E36C0A", "17365D"));
    }
}
