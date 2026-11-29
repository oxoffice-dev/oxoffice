//! Shaping and breaking the text of a cell: runs of one font each, shaped with
//! whole-pixel advances of the page model (Excel's glyphs advance by the
//! face's advance at the size, rounded, no kerning: whole points on the Mac,
//! whole 96 dpi pixels on Windows), cut into lines where the Unicode
//! line-break rules allow when the cell wraps.

use oxoffice_layout::{Color, FontId, FontManager};
use oxoffice_xlsx_oxml::resolved_style::{Font, ResolvedStyle};

use crate::ink::color_of;
use crate::metrics::Metrics;

/// How much a run is raised or lowered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Script {
    Normal,
    Super,
    Sub,
}

/// A run of text in one font, shaped: one glyph and one advance for each
/// character.
#[derive(Clone, Debug)]
pub(crate) struct Piece {
    pub chars: Vec<char>,
    pub glyphs: Vec<u16>,
    pub advances: Vec<f64>,
    pub font_id: FontId,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub color: Color,
    pub underline: Option<String>,
    pub strike: bool,
    /// How far the baseline of the run moves down from the line's (negative:
    /// up, for a superscript).
    pub shift: f64,
    /// The height of a line of this font (the row height it makes).
    pub height: f64,
    /// What the baseline sits above the bottom of a line of this font.
    pub rise: f64,
}

impl Piece {
    pub fn width(&self) -> f64 {
        self.advances.iter().sum()
    }

    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn slice(&self, from: usize, to: usize) -> Piece {
        Piece {
            chars: self.chars[from..to].to_vec(),
            glyphs: self.glyphs[from..to].to_vec(),
            advances: self.advances[from..to].to_vec(),
            ..self.clone()
        }
    }

    /// The width without the spaces that end the text.
    pub fn trimmed_width(&self) -> f64 {
        let end = self
            .chars
            .iter()
            .rposition(|c| !c.is_whitespace())
            .map_or(0, |at| at + 1);
        self.advances[..end].iter().sum()
    }
}

/// A line: pieces in order, with the height and descent the tallest of them
/// gives.
#[derive(Clone, Debug, Default)]
pub(crate) struct Line {
    pub pieces: Vec<Piece>,
    pub height: f64,
    pub descent: f64,
}

impl Line {
    pub fn width(&self) -> f64 {
        self.pieces.iter().map(Piece::width).sum()
    }

    /// The width without the spaces that end the line.
    pub fn trimmed_width(&self) -> f64 {
        let Some((last, rest)) = self.pieces.split_last() else {
            return 0.0;
        };
        let trailing_only = last.chars.iter().all(|c| c.is_whitespace());
        if trailing_only {
            Line {
                pieces: rest.to_vec(),
                ..Line::default()
            }
            .trimmed_width()
        } else {
            rest.iter().map(Piece::width).sum::<f64>() + last.trimmed_width()
        }
    }

    fn close(&mut self) {
        self.height = self
            .pieces
            .iter()
            .map(|piece| piece.height)
            .fold(0.0, f64::max);
        self.descent = self
            .pieces
            .iter()
            .map(|piece| piece.rise)
            .fold(0.0, f64::max);
    }
}

/// The height of a line of text in `font` in a workbook whose Normal font is
/// `normal`: the default row of the Normal font itself, else the measured
/// height of the font.
pub(crate) fn line_of(metrics: &mut Metrics<'_>, normal: &ResolvedStyle, font: &Font) -> f64 {
    let normal_name = normal.font.name.as_deref().unwrap_or("Calibri");
    let normal_size = normal.font.size.unwrap_or(11.0);
    let name = font.name.as_deref().unwrap_or(normal_name);
    let size = font.size.unwrap_or(normal_size);
    if name.eq_ignore_ascii_case(normal_name) && size == normal_size {
        metrics.default_row(name, size)
    } else {
        metrics.line_height(name, size, font.bold, font.italic)
    }
}

/// A font, with what a run omits taken from the Normal font.
pub(crate) fn resolved<'a>(font: &'a Font, normal: &'a ResolvedStyle) -> (&'a str, f64) {
    (
        font.name
            .as_deref()
            .or(normal.font.name.as_deref())
            .unwrap_or("Calibri"),
        font.size.or(normal.font.size).unwrap_or(11.0),
    )
}

/// What the super and subscript of a run change: its size and how far the
/// baseline moves (Excel's: 65 % of the size, 45 % up or 18 % down).
pub(crate) fn script_of(font: &Font) -> Script {
    match font.vertical_align.as_deref() {
        Some("superscript") => Script::Super,
        Some("subscript") => Script::Sub,
        _ => Script::Normal,
    }
}

/// Shapes `text` in `font`. `None` when no font could be found.
pub(crate) fn shape(
    metrics: &mut Metrics<'_>,
    normal: &ResolvedStyle,
    font: &Font,
    color: Option<Color>,
    text: &str,
    diagnostics: &mut crate::items::Diagnostics,
) -> Option<Piece> {
    let (family, base_size) = resolved(font, normal);
    let script = script_of(font);
    let size = match script {
        Script::Normal => base_size,
        _ => (base_size * 0.65).round(),
    };
    let (height, rise) = (
        line_of(metrics, normal, font),
        metrics.baseline_rise(family, base_size, font.bold, font.italic),
    );
    let model = metrics.model();
    let fonts: &mut FontManager = metrics.fonts();
    let Ok(font_id) = fonts.resolve_font_for_text(Some(family), font.bold, font.italic, text)
    else {
        diagnostics.push(format!("no font could be found for {family}"));
        return None;
    };
    let chars: Vec<char> = text.chars().collect();
    let mut glyphs = Vec::with_capacity(chars.len());
    let mut advances = Vec::with_capacity(chars.len());
    match fonts.shape_text_with_kerning(font_id, text, size, false) {
        Ok(shaped) if shaped.glyph_ids.len() == chars.len() => {
            glyphs = shaped.glyph_ids;
            advances = shaped
                .advances
                .iter()
                .map(|advance| model.glyph_advance(*advance))
                .collect();
        }
        _ => {
            // Ligatures or clusters: one glyph for each character.
            for c in &chars {
                let one = fonts.shape_text_with_kerning(font_id, &c.to_string(), size, false);
                let Ok(one) = one else {
                    diagnostics.push(format!("a text in {family} could not be shaped"));
                    return None;
                };
                glyphs.push(one.glyph_ids.first().copied().unwrap_or(0));
                advances.push(model.glyph_advance(one.advances.first().copied().unwrap_or(0.0)));
            }
        }
    }
    Some(Piece {
        chars,
        glyphs,
        advances,
        font_id,
        size,
        bold: font.bold,
        italic: font.italic,
        color: color
            .or_else(|| color_of(font.color.as_ref()))
            .unwrap_or(Color::BLACK),
        underline: font.underline.clone(),
        strike: font.strike,
        shift: match script {
            Script::Normal => 0.0,
            Script::Super => -(base_size * 0.45).round(),
            Script::Sub => (base_size * 0.18).round(),
        },
        height,
        rise,
    })
}

/// The pieces of a text as lines: the whole text on one line when it does
/// not wrap (line feeds dropped), else cut at the line feeds and at the
/// break opportunities that fit `width`; a word wider than `width` is cut
/// where the line is full.
pub(crate) fn lines(pieces: &[Piece], width: f64, wrap: bool) -> Vec<Line> {
    if !wrap {
        let mut line = Line::default();
        for piece in pieces {
            let keep: Vec<usize> = (0..piece.chars.len())
                .filter(|at| !matches!(piece.chars[*at], '\n' | '\r'))
                .collect();
            if keep.len() == piece.chars.len() {
                line.pieces.push(piece.clone());
            } else if !keep.is_empty() {
                let mut kept = piece.clone();
                kept.chars = keep.iter().map(|at| piece.chars[*at]).collect();
                kept.glyphs = keep.iter().map(|at| piece.glyphs[*at]).collect();
                kept.advances = keep.iter().map(|at| piece.advances[*at]).collect();
                line.pieces.push(kept);
            }
        }
        line.close();
        return vec![line];
    }
    // The characters of every piece in order, with where each came from.
    struct Unit {
        piece: usize,
        at: usize,
        advance: f64,
    }
    let mut text = String::new();
    let mut units: Vec<Unit> = Vec::new();
    for (index, piece) in pieces.iter().enumerate() {
        for (at, c) in piece.chars.iter().enumerate() {
            text.push(*c);
            units.push(Unit {
                piece: index,
                at,
                advance: piece.advances[at],
            });
        }
    }
    // Break opportunities as indexes into `units`.
    let mut byte_to_unit = std::collections::HashMap::new();
    let mut offset = 0;
    for (unit, c) in text.chars().enumerate() {
        byte_to_unit.insert(offset, unit);
        offset += c.len_utf8();
    }
    byte_to_unit.insert(offset, units.len());
    let mut breaks: Vec<(usize, bool)> = unicode_linebreak::linebreaks(&text)
        .map(|(byte, kind)| {
            (
                byte_to_unit[&byte],
                matches!(kind, unicode_linebreak::BreakOpportunity::Mandatory),
            )
        })
        .collect();
    if breaks.last().is_none_or(|(at, _)| *at != units.len()) {
        breaks.push((units.len(), true));
    }
    // Line spans as unit ranges.
    let chars: Vec<char> = text.chars().collect();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let (mut line_start, mut line_width) = (0usize, 0.0f64);
    let mut word_start = 0usize;
    for (end, mandatory) in breaks {
        // The word units[word_start..end], trailing spaces and the line
        // feed that ends it not counted.
        let mut visible = end;
        while visible > word_start && (chars[visible - 1].is_whitespace()) {
            visible -= 1;
        }
        let word_width: f64 = units[word_start..visible].iter().map(|u| u.advance).sum();
        let full_width: f64 = units[word_start..end].iter().map(|u| u.advance).sum();
        if line_width + word_width > width && line_width > 0.0 && visible > word_start {
            spans.push((line_start, word_start));
            line_start = word_start;
            line_width = 0.0;
        }
        if word_width > width {
            // Cut the word where the line is full.
            let mut at = word_start;
            while at < visible {
                let mut used = line_width;
                let mut stop = at;
                while stop < visible && (used + units[stop].advance <= width || stop == at) {
                    used += units[stop].advance;
                    stop += 1;
                }
                if stop < visible {
                    spans.push((line_start, stop));
                    line_start = stop;
                    line_width = 0.0;
                } else {
                    line_width = used;
                }
                at = stop;
            }
            line_width += units[visible..end].iter().map(|u| u.advance).sum::<f64>();
        } else {
            line_width += full_width;
        }
        word_start = end;
        if mandatory && end > line_start {
            // A line feed: the line ends here (the feed itself is dropped).
            let mut stop = end;
            if stop > line_start && matches!(chars[stop - 1], '\n' | '\r') {
                stop -= 1;
                while stop > line_start && matches!(chars[stop - 1], '\r') {
                    stop -= 1;
                }
            }
            if matches!(chars.get(end.wrapping_sub(1)), Some('\n' | '\r')) || end == units.len() {
                spans.push((line_start, stop));
                line_start = end;
                line_width = 0.0;
            }
        }
    }
    if spans.is_empty() {
        spans.push((0, 0));
    }
    spans
        .into_iter()
        .map(|(from, to)| {
            let mut line = Line::default();
            let mut at = from;
            while at < to {
                let index = units[at].piece;
                let first = units[at].at;
                let mut stop = at;
                while stop < to && units[stop].piece == index {
                    stop += 1;
                }
                let last = units[stop - 1].at + 1;
                line.pieces.push(pieces[index].slice(first, last));
                at = stop;
            }
            if line.pieces.is_empty() {
                // An empty line still has the height of the font before it.
                let reference = pieces.first();
                if let Some(piece) = reference {
                    line.pieces.push(piece.slice(0, 0));
                }
            }
            line.close();
            line
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::Diagnostics;
    use oxoffice_layout::FontManager;

    fn lines_of(text: &str, width: f64, wrap: bool) -> Vec<String> {
        let mut fonts = FontManager::new_deterministic().unwrap();
        let mut metrics = Metrics::new(&mut fonts).with_model(crate::PageModel::Mac);
        let style = crate::tests::blank_style();
        let piece = shape(
            &mut metrics,
            &style,
            &style.font,
            None,
            text,
            &mut Diagnostics::default(),
        )
        .unwrap();
        lines(&[piece], width, wrap)
            .iter()
            .map(|line| line.pieces.iter().map(Piece::text).collect::<String>())
            .collect()
    }

    #[test]
    fn a_text_breaks_where_the_line_is_full_at_a_space_a_feed_or_inside_a_long_word() {
        // `render-text`: column B is 96 points of text, Excel's lines.
        let sentence = lines_of(
            "A long sentence that must wrap onto several lines inside its cell",
            96.0,
            true,
        );
        assert_eq!(sentence[..2], ["A long sentence that ", "must wrap onto "]);
        assert_eq!(sentence.concat().len(), 65);
        assert_eq!(
            lines_of("line one\nline two\nline three", 96.0, true),
            ["line one", "line two", "line three"]
        );
        let long = format!("Unbroken{}", "x".repeat(40));
        let cut = lines_of(&long, 96.0, true);
        assert_eq!(cut[0], "Unbrokenxxxxxxxxxx");
        assert_eq!(cut.concat(), long);
        // Without wrap a line feed is dropped, not a space.
        assert_eq!(lines_of("no wrap\nwith", 96.0, false), ["no wrapwith"]);
    }
}
