//! Shaping and breaking the text of a cell: runs of one font each, shaped with
//! whole-point advances (Excel's glyphs advance by the face's advance at the
//! size, rounded, no kerning), cut into lines where the Unicode line-break
//! rules allow when the cell wraps.

use oxoffice_layout::{
    Color, FontId, FontManager, GlyphCluster, GlyphRun, MultilingualGlyphRun, Point,
    PositionedElement, TextDirection, TextScript, TextSegment,
};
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

/// What a piece shaped as a right-to-left or mixed span carries beyond its
/// glyphs: the positions and the clusters that tie them to the characters.
#[derive(Clone, Debug)]
pub(crate) struct Visual {
    pub y_advances: Vec<f64>,
    pub x_offsets: Vec<f64>,
    pub y_offsets: Vec<f64>,
    pub clusters: Vec<GlyphCluster>,
    pub script: TextScript,
    pub language: Option<String>,
    pub direction: TextDirection,
    pub bidi_level: u8,
    pub logical_index: usize,
}

/// A run of text in one font, shaped: one glyph and one advance for each
/// character. The pieces of a line that [`visual`] has put in visual order
/// are spans instead: their glyphs are joined and ordered as drawn, and
/// `visual` holds what ties them to their characters.
#[derive(Clone, Debug)]
pub(crate) struct Piece {
    /// The family the run asked for (its glyphs may come from another font).
    pub family: String,
    pub visual: Option<Box<Visual>>,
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
        debug_assert!(self.visual.is_none(), "a visual span is not cut");
        Piece {
            chars: self.chars[from..to].to_vec(),
            glyphs: self.glyphs[from..to].to_vec(),
            advances: self.advances[from..to].to_vec(),
            ..self.clone()
        }
    }

    /// The width without the spaces that end the text.
    pub fn trimmed_width(&self) -> f64 {
        if self.visual.is_some() {
            return self.width();
        }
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
    let fonts: &mut FontManager = metrics.fonts();
    let Ok(font_id) = fonts.resolve_font_for_text(Some(family), font.bold, font.italic, text)
    else {
        diagnostics.push(format!("no font could be found for {family}"));
        return None;
    };
    let chars: Vec<char> = text.chars().collect();
    let mut glyphs = Vec::with_capacity(chars.len());
    let mut advances = Vec::with_capacity(chars.len());
    let joined = if oxoffice_layout::has_right_to_left(text) {
        joined_advances(fonts, family, font, size, text, chars.len())
    } else {
        None
    };
    match fonts.shape_text_with_kerning(font_id, text, size, false) {
        // A right-to-left run measures by its joined forms: the advance of
        // each cluster goes to its characters.
        Ok(shaped) if joined.is_some() => {
            advances = joined.unwrap_or_default();
            glyphs = shaped.glyph_ids;
            glyphs.resize(chars.len(), 0);
        }
        Ok(shaped) if shaped.glyph_ids.len() == chars.len() => {
            glyphs = shaped.glyph_ids;
            advances = shaped
                .advances
                .iter()
                .map(|advance| advance.round())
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
                advances.push(one.advances.first().copied().unwrap_or(0.0).round());
            }
        }
    }
    Some(Piece {
        family: family.to_owned(),
        visual: None,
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

/// A piece as drawn from `(x, baseline)`: a glyph run, or for a span of a line
/// in visual order a run that keeps its clusters and positions.
pub(crate) fn glyph_run(piece: &Piece, x: f64, baseline: f64) -> PositionedElement {
    let origin = Point { x, y: baseline };
    let Some(visual) = &piece.visual else {
        return PositionedElement::Text(GlyphRun {
            origin,
            font_id: piece.font_id,
            font_size: piece.size,
            glyph_ids: piece.glyphs.clone(),
            advances: piece.advances.clone(),
            text: piece.text(),
            source: None,
            color: piece.color,
            bold: piece.bold,
            italic: piece.italic,
            field_kind: None,
            field_source: None,
            note: None,
            note_reference_source: None,
            tab_aligned: None,
        });
    };
    PositionedElement::MultilingualText(MultilingualGlyphRun {
        origin,
        font_id: piece.font_id,
        font_size: piece.size,
        glyph_ids: piece.glyphs.clone(),
        x_advances: piece.advances.clone(),
        y_advances: visual.y_advances.clone(),
        x_offsets: visual.x_offsets.clone(),
        y_offsets: visual.y_offsets.clone(),
        clusters: visual.clusters.clone(),
        logical_text: piece.text(),
        logical_index: visual.logical_index,
        source: None,
        script: visual.script,
        language: visual.language.clone(),
        direction: visual.direction,
        bidi_level: visual.bidi_level,
        color: piece.color,
        bold: piece.bold,
        italic: piece.italic,
        field_kind: None,
        field_source: None,
        note: None,
        note_reference_source: None,
    })
}

/// A segment of `text` for the shared bidi shaping: the run's own font, size
/// and colour, no glyphs yet.
fn segment(
    text: String,
    font_id: FontId,
    size: f64,
    color: Color,
    bold: bool,
    italic: bool,
) -> TextSegment {
    TextSegment {
        text,
        direction: TextDirection::Auto,
        source: None,
        font_id,
        measure_font: None,
        font_size: size,
        glyph_ids: Vec::new(),
        advances: Vec::new(),
        width: 0.0,
        ascent: 0.0,
        descent: 0.0,
        line_gap: 0.0,
        color,
        bold,
        italic,
        underline: None,
        strike: false,
        dstrike: false,
        highlight: None,
        baseline_offset: 0.0,
        hyperlink_url: None,
        field_kind: None,
        field_source: None,
        note: None,
        note_reference_source: None,
        form_mark: None,
    }
}

/// The advance of each character of a right-to-left `text`, from its joined
/// shaping: a cluster's advance goes to its first character, the rest take 0.
/// `None` when the text cannot be shaped.
fn joined_advances(
    fonts: &mut FontManager,
    family: &str,
    font: &Font,
    size: f64,
    text: &str,
    count: usize,
) -> Option<Vec<f64>> {
    let font_id = fonts
        .resolve_font_for_split_text(Some(family), font.bold, font.italic, text)
        .ok()?;
    let spans = oxoffice_layout::shape_visual_line(
        fonts,
        vec![(
            segment(
                text.to_owned(),
                font_id,
                size,
                Color::BLACK,
                font.bold,
                font.italic,
            ),
            None,
        )],
        TextDirection::Auto,
    )
    .ok()?;
    let mut advances = vec![0.0; count];
    let mut start = 0usize;
    let mut logical: Vec<_> = spans.iter().collect();
    logical.sort_by_key(|span| span.logical_index());
    for span in logical {
        for cluster in span.clusters() {
            let glyphs = cluster.glyph_start as usize..cluster.glyph_end as usize;
            let advance: f64 = span.x_advances().get(glyphs)?.iter().sum();
            *advances.get_mut(start + cluster.char_start as usize)? += advance;
        }
        start += span.text().chars().count();
    }
    Some(advances)
}

/// A line in the order it is drawn: its text is one bidi paragraph of the
/// given `direction`, shaped with joined letters, and each of its spans is
/// a piece of its own, from left to right. Spaces that end the line are left
/// off when `trim` (a wrapped line's end hangs). `None` when the line has
/// nothing to reorder or a font cannot shape it: it is then drawn in
/// logical order.
pub(crate) fn visual(
    metrics: &mut Metrics<'_>,
    line: &Line,
    direction: TextDirection,
    trim: bool,
) -> Option<Line> {
    let mut pieces: Vec<&Piece> = line
        .pieces
        .iter()
        .filter(|piece| !piece.chars.is_empty())
        .collect();
    let mut texts: Vec<String> = pieces.iter().map(|piece| piece.text()).collect();
    if trim {
        while let Some(last) = texts.last_mut() {
            let kept = last.trim_end_matches(char::is_whitespace).len();
            last.truncate(kept);
            if !last.is_empty() {
                break;
            }
            texts.pop();
            pieces.pop();
        }
    }
    if pieces.is_empty() {
        return None;
    }
    let fonts = metrics.fonts();
    let mut segments = Vec::with_capacity(pieces.len());
    let mut starts = Vec::with_capacity(pieces.len());
    let mut offset = 0usize;
    for (piece, text) in pieces.iter().zip(&texts) {
        let font_id = fonts
            .resolve_font_for_split_text(Some(&piece.family), piece.bold, piece.italic, text)
            .ok()?;
        starts.push(offset);
        offset += text.chars().count();
        segments.push((
            segment(
                text.clone(),
                font_id,
                piece.size,
                piece.color,
                piece.bold,
                piece.italic,
            ),
            None,
        ));
    }
    let spans = oxoffice_layout::shape_visual_line(fonts, segments, direction).ok()?;
    // Where each span starts in the logical text, to find the run it came from.
    let mut logical: Vec<(usize, usize)> = spans
        .iter()
        .enumerate()
        .map(|(at, span)| (span.logical_index(), at))
        .collect();
    logical.sort_unstable();
    let mut owner_of = vec![0usize; spans.len()];
    let mut at = 0usize;
    for (_, span) in &logical {
        owner_of[*span] = starts.iter().rposition(|start| *start <= at).unwrap_or(0);
        at += spans[*span].text().chars().count();
    }
    let mut out = Line {
        pieces: Vec::with_capacity(spans.len()),
        height: line.height,
        descent: line.descent,
    };
    for (span, owner) in spans.iter().zip(owner_of) {
        let from = pieces[owner];
        // A right-to-left span keeps the advances the shaping gave, so the
        // joined forms meet; a left-to-right one advances by whole points.
        let advances = if span.bidi_level() % 2 == 1 {
            span.x_advances().to_vec()
        } else {
            span.x_advances().iter().map(|a| a.round()).collect()
        };
        out.pieces.push(Piece {
            chars: span.text().chars().collect(),
            glyphs: span.glyph_ids().to_vec(),
            advances,
            font_id: span.font_id(),
            visual: Some(Box::new(Visual {
                y_advances: span.y_advances().to_vec(),
                x_offsets: span.x_offsets().to_vec(),
                y_offsets: span.y_offsets().to_vec(),
                clusters: span.clusters().to_vec(),
                script: span.script(),
                language: span.language().map(str::to_owned),
                direction: span.direction(),
                bidi_level: span.bidi_level(),
                logical_index: span.logical_index(),
            })),
            ..from.clone()
        });
    }
    Some(out)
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
        let mut metrics = Metrics::new(&mut fonts);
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
