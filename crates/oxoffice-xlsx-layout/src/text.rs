//! Cell text as Excel for Mac draws it: alignment (with indent and the
//! centring of `centerContinuous`), wrapped lines, text that overflows into
//! empty neighbours, rotation, shrink to fit, `#` for a number too wide,
//! General shortened to the column, number format colours, rich text and
//! hyperlinks. `fit.rs` is its row fitter: the rows these texts make taller.
//!
//! Excel's glyphs advance by whole points (the advance of the face at the
//! size, rounded, no kerning), a text starts 3 points inside its cell and a
//! right aligned one ends 2 before the edge.

use std::collections::HashMap;

use oxoffice_layout::{
    Color, GroupElement, Path, Point, PositionedElement, Rect, TextDirection, Transform,
};
use oxoffice_numfmt::{DateSystem, FormatOptions, Locale, NumberFormat, builtin_code};
use oxoffice_xlsx_oxml::resolved_style::{Font, ResolvedStyle};
use oxoffice_xlsx_oxml::{CellRange, CellRef};

use crate::cell_text::{Line, Piece, glyph_run, lines, resolved, shape, visual};
use crate::input::{CellInput, LinkTarget, ValueKind, WorkbookInput};
use crate::items::{Diagnostics, ItemSource, Services, SheetItem};
use crate::metrics::Metrics;
use crate::view::SheetView;

/// The distance between the left edge of a cell and its text, and between its
/// text and the right edge, in points.
const INSET: f64 = 3.0;
const RIGHT_INSET: f64 = 2.0;
/// What the insets take of a cell's width.
const PADDING: f64 = INSET + RIGHT_INSET;

/// How the text of a cell is placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Left,
    Center,
    Right,
    Fill,
    Justify,
    Distributed,
}

/// Which way the text of a cell reads: its `readingOrder` (1 left to right, 2
/// right to left), else, for the context order, the direction of its first
/// character that has one, else the sheet's.
pub(crate) fn direction_of(
    style: &ResolvedStyle,
    text: &str,
    sheet_right_to_left: bool,
) -> TextDirection {
    match style.alignment.reading_order {
        1 => TextDirection::LeftToRight,
        2 => TextDirection::RightToLeft,
        _ => oxoffice_layout::first_strong_direction(text).unwrap_or(if sheet_right_to_left {
            TextDirection::RightToLeft
        } else {
            TextDirection::LeftToRight
        }),
    }
}

/// `rtl`: the text reads right to left, so a General text starts at the right.
pub(crate) fn side_of(style: &ResolvedStyle, kind: ValueKind, rtl: bool) -> Side {
    match style.alignment.horizontal.as_str() {
        "right" => Side::Right,
        "center" | "centerContinuous" => Side::Center,
        "fill" => Side::Fill,
        "justify" => Side::Justify,
        "distributed" => Side::Distributed,
        "general" => match kind {
            // A number in a text format (`@`) lines up as text does.
            ValueKind::Number if style.number_format.trim() == "@" => Side::Left,
            ValueKind::Number => Side::Right,
            ValueKind::Boolean | ValueKind::Error => Side::Center,
            _ if rtl => Side::Right,
            _ => Side::Left,
        },
        _ => Side::Left,
    }
}

/// The x where a text of width `width` starts in a box from `x` to `end`
/// (`indent` points in from the aligned edge).
pub(crate) fn text_x(side: Side, x: f64, end: f64, width: f64, indent: f64) -> f64 {
    match side {
        Side::Right => end - RIGHT_INSET - indent - width,
        Side::Center => x + INSET + ((end - x - PADDING - width) / 2.0 + 0.5).floor(),
        _ => x + INSET + indent,
    }
}

/// The text a cell shows and how: the pieces, in the number format's colour.
pub(crate) struct Shown {
    pub pieces: Vec<Piece>,
    /// A number too wide for its cell: `#` fills it.
    pub hashes: bool,
}

/// The formats and colours a render reads once.
#[derive(Default)]
pub(crate) struct Display {
    formats: HashMap<String, NumberFormat>,
    date_system: DateSystem,
    locale: Locale,
    indexed: Vec<Color>,
}

impl Display {
    pub fn from_workbook(input: &WorkbookInput) -> Self {
        Display {
            formats: HashMap::new(),
            date_system: if input.date_1904 {
                DateSystem::Date1904
            } else {
                DateSystem::Date1900
            },
            locale: input.locale,
            indexed: input
                .indexed_colors
                .iter()
                .map(|hex| Color::from_hex(hex))
                .collect(),
        }
    }

    fn format(&mut self, code: &str) -> &NumberFormat {
        self.formats.entry(code.to_owned()).or_insert_with(|| {
            NumberFormat::parse(code).unwrap_or_else(|_| NumberFormat::general())
        })
    }

    /// The pieces of a cell for a box `width` points wide (`None`: nothing to
    /// draw). `wrap` is whether the cell's text may wrap.
    #[allow(clippy::too_many_arguments)]
    pub fn shown(
        &mut self,
        metrics: &mut Metrics<'_>,
        normal: &ResolvedStyle,
        cell: &CellInput,
        style: &ResolvedStyle,
        width: f64,
        digit: f64,
        diagnostics: &mut Diagnostics,
    ) -> Option<Shown> {
        let available = width - PADDING;
        let numeric = matches!(
            cell.kind,
            ValueKind::Number | ValueKind::Boolean | ValueKind::Error
        );
        if !numeric {
            let runs: Vec<(&str, Font)> = if cell.runs.is_empty() || style_changed(cell, style) {
                vec![(cell.text.as_str(), style.font.clone())]
            } else {
                cell.runs
                    .iter()
                    .map(|run| (run.text.as_str(), run.font.clone()))
                    .collect()
            };
            let mut pieces = Vec::new();
            for (text, font) in runs {
                if text.is_empty() {
                    continue;
                }
                pieces.push(shape(metrics, normal, &font, None, text, diagnostics)?);
            }
            return Some(Shown {
                pieces,
                hashes: false,
            });
        }
        // A number, a boolean or an error: the text for the width.
        let mut color = None;
        let mut fill: Option<(char, usize)> = None;
        let mut spaces: Vec<(usize, char)> = Vec::new();
        let mut text = cell.text.clone();
        let mut hashes = false;
        let mut gaps = 0.0;
        let (name, size) = resolved(&style.font, normal);
        let width_of = |metrics: &mut Metrics<'_>, text: &str| -> f64 {
            let probe = Font {
                name: Some(name.to_owned()),
                size: Some(size),
                bold: style.font.bold,
                italic: style.font.italic,
                ..Font::default()
            };
            shape(
                metrics,
                normal,
                &probe,
                None,
                text,
                &mut Diagnostics::default(),
            )
            .map_or(0.0, |piece| piece.width())
        };
        if let (ValueKind::Number, Some(number)) = (cell.kind, cell.number) {
            let options = FormatOptions::default()
                .with_date_system(self.date_system)
                .with_locale(self.locale);
            // A built-in format that follows the system shows the locale's code.
            let code = style
                .built_in_format
                .and_then(|id| builtin_code(id, self.locale))
                .unwrap_or(&style.number_format);
            let format = self.format(code).clone();
            let general = style.number_format.trim().eq_ignore_ascii_case("general");
            let characters = (available / digit).floor().max(1.0) as usize;
            // A number that shrinks to fit is not cut to the width.
            let shrinks = style.alignment.shrink_to_fit && !style.alignment.wrap_text;
            let formatted = format.format_number_fitting(number, &options, |candidate| {
                if shrinks {
                    true
                } else if general {
                    candidate.text.chars().count() <= characters
                } else {
                    spaced_width(&width_of, metrics, &candidate.text, &candidate.spaces)
                        <= available
                }
            });
            color = formatted
                .color
                .and_then(|color| self.indexed.get(usize::from(color.indexed())).copied());
            hashes = formatted.overflow;
            // What the `_x` spaces of the format take, whatever fills the rest.
            let wide = format.format_number(number, &options);
            gaps = wide
                .spaces
                .iter()
                .map(|space| width_of(metrics, &space.width_of.to_string()))
                .sum();
            if !hashes {
                text = formatted.text;
                fill = formatted.fill.map(|fill| (fill.character, fill.at));
                spaces = formatted
                    .spaces
                    .iter()
                    .map(|space| (space.at, space.width_of))
                    .collect();
            }
        } else if width_of(metrics, &text) > available
            && !(style.alignment.shrink_to_fit && !style.alignment.wrap_text)
        {
            hashes = true;
        }
        if hashes {
            let hash = width_of(metrics, "#").max(1.0);
            let count = ((available - gaps) / hash).floor().max(0.0) as usize;
            text = "#".repeat(count);
            fill = None;
            spaces.clear();
        }
        // `*x` repeats x to fill the free width.
        if let Some((character, at)) = fill {
            let free = available - width_of(metrics, &text);
            let one = width_of(metrics, &character.to_string());
            if one > 0.0 && free >= one {
                let count = (free / one).floor() as usize;
                text.insert_str(at, &character.to_string().repeat(count));
                for space in &mut spaces {
                    if space.0 >= at {
                        space.0 += count * character.len_utf8();
                    }
                }
            }
        }
        let font = Font {
            color: None,
            ..style.font.clone()
        };
        let mut piece = shape(metrics, normal, &font, color, &text, diagnostics)?;
        // `_x`: a space as wide as x.
        for (at, character) in spaces {
            let index = text[..at.min(text.len())].chars().count();
            if let Some(advance) = piece.advances.get_mut(index) {
                let probe = Font {
                    color: None,
                    ..style.font.clone()
                };
                if let Some(wide) = shape(
                    metrics,
                    normal,
                    &probe,
                    None,
                    &character.to_string(),
                    &mut Diagnostics::default(),
                ) {
                    *advance = wide.width();
                }
            }
        }
        Some(Shown {
            pieces: vec![piece],
            hashes,
        })
    }
}

/// The width of a text whose `_x` spaces are as wide as the character they
/// name.
fn spaced_width(
    width_of: &impl Fn(&mut Metrics<'_>, &str) -> f64,
    metrics: &mut Metrics<'_>,
    text: &str,
    spaces: &[oxoffice_numfmt::Space],
) -> f64 {
    let space = width_of(metrics, " ");
    let mut total = width_of(metrics, text);
    for gap in spaces {
        total += width_of(metrics, &gap.width_of.to_string()) - space;
    }
    total
}

/// Whether an overlay changed the font the rich runs were written for.
fn style_changed(cell: &CellInput, style: &ResolvedStyle) -> bool {
    cell.style.font != style.font
}

/// Whether a neighbour lets a text spill over it: it holds nothing and is not
/// part of a merged range.
fn is_free(sheet: &SheetView<'_>, merges: &[CellRange], row: u32, column: u32) -> bool {
    sheet
        .cell(row, column)
        .is_none_or(|cell| cell.kind == ValueKind::Empty && cell.runs.is_empty())
        && SheetView::merge_of(merges, row, column).is_none()
}

/// The cell text of a page, and the links over it.
#[derive(Default)]
pub struct TextSource {
    display: Display,
    digit: f64,
    /// The ranges the sheet prints: text never spills past them.
    ranges: Vec<CellRange>,
    /// The targets of the internal links of the workbook, by sheet name:
    /// where each lands, as a destination name.
    targets: HashMap<String, Vec<(CellRef, String)>>,
    sheet_name: String,
    /// The deepest descent among the fonts of each row's cells: Excel puts
    /// the bottom aligned text of a row on one baseline.
    row_descent: HashMap<u32, f64>,
    /// Text may spill past the printed range (its extent is being measured).
    unbounded: bool,
    /// The last column each sheet's texts spill into past its used range.
    extension: HashMap<String, u32>,
}

/// A text laid out on a box: its elements in sheet coordinates.
struct Laid {
    elements: Vec<PositionedElement>,
    /// Where the text and its clip lie.
    clip: Rect,
    clipped: bool,
}

impl TextSource {
    /// What a sheet's texts read of it, once: the digit width, the printed
    /// ranges, the deepest descent of each row.
    fn prepare(&mut self, sheet: &SheetView<'_>, services: &mut Services<'_, '_>) {
        let normal = sheet.normal;
        let (name, size) = resolved(&normal.font, normal);
        self.digit = services.metrics.digit_width(name, size);
        self.ranges = crate::printed_ranges(sheet.input);
        self.sheet_name = sheet.input.name.clone();
        self.row_descent.clear();
        for cell in &sheet.input.cells {
            if cell.text.is_empty() && cell.runs.is_empty() {
                continue;
            }
            let fonts: Vec<&Font> = if cell.runs.is_empty() {
                vec![&cell.style.font]
            } else {
                cell.runs.iter().map(|run| &run.font).collect()
            };
            for font in fonts {
                let (name, size) = resolved(font, normal);
                let rise = services
                    .metrics
                    .baseline_rise(name, size, font.bold, font.italic);
                let slot = self.row_descent.entry(cell.row).or_insert(0.0);
                *slot = slot.max(rise);
            }
        }
    }

    pub fn new() -> Self {
        TextSource::default()
    }

    /// The range of cells (up to the print range) a text over `cell` may
    /// spill into on a side: as many free visible neighbours as it needs.
    fn spill(
        sheet: &SheetView<'_>,
        merges: &[CellRange],
        limit: &CellRange,
        row: u32,
        column: u32,
        need: f64,
        rightwards: bool,
    ) -> (u32, f64) {
        let g = sheet.geometry;
        let mut reached = column;
        let mut room = 0.0;
        let mut next = column;
        while room < need {
            let candidate = if rightwards {
                next.checked_add(1).filter(|c| *c <= limit.last.column)
            } else {
                next.checked_sub(1).filter(|c| *c >= limit.first.column)
            };
            let Some(candidate) = candidate else { break };
            next = candidate;
            let width = g.column_width(candidate);
            if width <= 0.0 {
                continue;
            }
            if !is_free(sheet, merges, row, candidate) {
                break;
            }
            room += width;
            reached = candidate;
        }
        (reached, room)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw(
        &mut self,
        sheet: &SheetView<'_>,
        services: &mut Services<'_, '_>,
        merges: &[CellRange],
        cell: &CellInput,
        range: CellRange,
        out: &mut Vec<SheetItem>,
    ) {
        let g = sheet.geometry;
        let style = sheet
            .style_at(cell.row, cell.column)
            .unwrap_or(std::borrow::Cow::Borrowed(&*cell.style));
        let style: &ResolvedStyle = &style;
        let mut range = range;
        let mut boxed = |range: &CellRange| Rect {
            x: g.x(range.first.column),
            y: g.y(range.first.row),
            width: g.x(range.last.column + 1) - g.x(range.first.column),
            height: g.y(range.last.row + 1) - g.y(range.first.row),
        };
        // centerContinuous: the cell and the empty ones after it that say so.
        if style.alignment.horizontal == "centerContinuous" && range.first == range.last {
            let mut last = range.last.column;
            while let Some(next) = last.checked_add(1) {
                let continues = sheet.cell(cell.row, next).is_some_and(|other| {
                    other.kind == ValueKind::Empty
                        && other.style.alignment.horizontal == "centerContinuous"
                });
                if !continues || self.limit_of(cell.row, cell.column).last.column < next {
                    break;
                }
                last = next;
            }
            range.last.column = last;
        }
        let mut bounds = boxed(&range);
        let place = bounds;
        let alignment = &style.alignment;
        let Some(shown) = self.display.shown(
            services.metrics,
            sheet.normal,
            cell,
            style,
            bounds.width,
            self.digit,
            services.diagnostics,
        ) else {
            return;
        };
        if shown.pieces.is_empty() {
            return;
        }
        let textual = !matches!(
            cell.kind,
            ValueKind::Number | ValueKind::Boolean | ValueKind::Error
        );
        let direction = direction_of(style, &cell.text, sheet.input.right_to_left);
        let right_to_left = textual && direction == TextDirection::RightToLeft;
        let mut side = side_of(style, cell.kind, right_to_left);
        let wrap = alignment.wrap_text && textual && alignment.text_rotation == 0;
        let indent = f64::from(alignment.indent) * self.digit;
        let inner = bounds.width - PADDING - if wrap { indent } else { 0.0 };
        let mut pieces = shown.pieces.clone();
        // Shrink to fit: the largest whole size at which the text fits.
        let mut shrunk = false;
        let mut text_lines = lines(&pieces, inner, wrap);
        if alignment.shrink_to_fit
            && !wrap
            && alignment.text_rotation == 0
            && text_lines.first().is_some_and(|l| l.width() > inner)
            && let Some(smaller) = self.shrink(sheet, services, &pieces, style, inner)
        {
            pieces = smaller;
            text_lines = lines(&pieces, inner, false);
            shrunk = true;
        }
        // Right-to-left text, and text with some in it, is drawn in visual
        // order with joined letters (not a stacked one: it stands upright).
        if textual
            && alignment.text_rotation != 255
            && (right_to_left
                || pieces
                    .iter()
                    .any(|piece| oxoffice_layout::has_right_to_left(&piece.text())))
        {
            text_lines = text_lines
                .into_iter()
                .map(|line| visual(services.metrics, &line, direction, wrap).unwrap_or(line))
                .collect();
        }
        // `#`, and a number that fits no column, are centred.
        if !textual
            && (shown.hashes
                || text_lines.iter().map(Line::width).fold(0.0, f64::max) > bounds.width - PADDING)
        {
            side = Side::Center;
        }
        let widest = text_lines
            .iter()
            .map(Line::trimmed_width)
            .fold(0.0, f64::max);
        // Spill over empty neighbours: text that does not wrap, shrink,
        // turn, fill or justify, in a cell that is not merged.
        let spills = textual
            && !wrap
            && !shown.hashes
            && !shrunk
            && alignment.text_rotation == 0
            && matches!(side, Side::Left | Side::Right | Side::Center)
            && range.first.row == range.last.row
            && SheetView::merge_of(merges, cell.row, cell.column).is_none();
        if spills && widest + PADDING > bounds.width {
            let limit = self.limit_of(cell.row, range.first.column);
            let extra = widest + PADDING + indent - bounds.width;
            let (left_need, right_need) = match side {
                Side::Left => (0.0, extra),
                Side::Right => (extra, 0.0),
                _ => (extra / 2.0 + 1.0, extra / 2.0 + 1.0),
            };
            // On a sheet set right to left the sides are what the page shows,
            // and the columns run the other way: a left text spills into the
            // columns before its own.
            let (left_need, right_need) = if sheet.input.right_to_left {
                (right_need, left_need)
            } else {
                (left_need, right_need)
            };
            if right_need > 0.0 {
                let (reached, _) = Self::spill(
                    sheet,
                    merges,
                    &limit,
                    cell.row,
                    range.last.column,
                    right_need,
                    true,
                );
                range.last.column = reached;
            }
            if left_need > 0.0 {
                let (reached, _) = Self::spill(
                    sheet,
                    merges,
                    &limit,
                    cell.row,
                    range.first.column,
                    left_need,
                    false,
                );
                range.first.column = reached;
            }
            bounds = boxed(&range);
        }
        let _ = &mut boxed;
        let laid = if alignment.text_rotation != 0 {
            self.rotated(&text_lines, side, bounds, alignment.text_rotation, indent)
        } else {
            self.placed(
                &text_lines,
                side,
                wrap,
                // On a sheet set right to left the box is mirrored whole, so
                // the text is placed in the box it spilled into, from the
                // side its cell is on.
                if sheet.input.right_to_left {
                    bounds
                } else {
                    place
                },
                bounds,
                cell.row,
                style,
                indent,
                shrunk,
                &shown,
            )
        };
        let Some(laid) = laid else { return };
        let mut elements = laid.elements;
        if laid.clipped {
            let clip = laid.clip;
            elements = vec![PositionedElement::Group(GroupElement {
                transform: Transform::IDENTITY,
                clip: Some(Path::rect(clip)),
                opacity: 1.0,
                effects: Vec::new(),
                children: elements,
            })];
        }
        for element in elements {
            out.push(SheetItem {
                bounds,
                cells: range,
                element,
            });
        }
    }

    /// The largest whole size at which the text of a cell (its first font)
    /// fits.
    fn shrink(
        &mut self,
        sheet: &SheetView<'_>,
        services: &mut Services<'_, '_>,
        pieces: &[Piece],
        style: &ResolvedStyle,
        inner: f64,
    ) -> Option<Vec<Piece>> {
        let text: String = pieces.iter().map(Piece::text).collect();
        let color = pieces.first().map(|piece| piece.color);
        let (_, size) = resolved(&style.font, sheet.normal);
        let mut size = size.floor();
        while size >= 1.0 {
            let font = Font {
                size: Some(size),
                color: None,
                ..style.font.clone()
            };
            let piece = shape(
                services.metrics,
                sheet.normal,
                &font,
                color,
                &text,
                services.diagnostics,
            )?;
            if piece.width() <= inner || size <= 1.0 {
                return Some(vec![piece]);
            }
            size -= 1.0;
        }
        None
    }

    fn limit_of(&self, row: u32, column: u32) -> CellRange {
        if self.unbounded {
            return CellRange::new(
                CellRef::new(row, 0),
                CellRef::new(row, oxoffice_xlsx_oxml::reference::MAX_COLUMNS - 1),
            );
        }
        let at = CellRef::new(row, column);
        self.ranges
            .iter()
            .find(|range| range.contains(at))
            .copied()
            .unwrap_or(CellRange::new(
                CellRef::new(row, column),
                CellRef::new(row, column),
            ))
    }

    /// The lines of a text on a box, unrotated.
    #[allow(clippy::too_many_arguments)]
    fn placed(
        &self,
        text_lines: &[Line],
        side: Side,
        wrap: bool,
        bounds: Rect,
        clip_to: Rect,
        row: u32,
        style: &ResolvedStyle,
        indent: f64,
        shrunk: bool,
        shown: &Shown,
    ) -> Option<Laid> {
        let total: f64 = text_lines.iter().map(|line| line.height).sum();
        let multi = text_lines.len() > 1;
        let top = match style.alignment.vertical.as_str() {
            "top" => bounds.y,
            "center" => bounds.y + ((bounds.height - total) / 2.0).floor(),
            "justify" if !multi => bounds.y,
            "distributed" if !multi => bounds.y + ((bounds.height - total) / 2.0).floor(),
            "justify" | "distributed" => bounds.y,
            _ => bounds.y + bounds.height - total,
        };
        let mut elements = Vec::new();
        let mut clipped = false;
        let (mut line_top, last) = (top, text_lines.len() - 1);
        let inner = bounds.width - PADDING - if wrap { indent } else { 0.0 };
        for (index, line) in text_lines.iter().enumerate() {
            let line_bottom = line_top + line.height;
            let visible = line_bottom > bounds.y && line_top < bounds.y + bounds.height;
            if !visible {
                line_top = line_bottom;
                continue;
            }
            let width = if wrap {
                line.trimmed_width()
            } else {
                line.width()
            };
            let descent = if matches!(style.alignment.vertical.as_str(), "bottom") && !multi {
                self.row_descent
                    .get(&row)
                    .copied()
                    .unwrap_or(0.0)
                    .max(line.descent)
            } else {
                line.descent
            };
            let baseline = line_top + line.height - descent;
            let mut x = text_x(side, bounds.x, bounds.x + bounds.width, width, indent);
            if shrunk {
                x -= 1.0;
            }
            // Where the pieces of the line start along it, with the gap that
            // spreads justified and distributed text.
            let mut gaps: Option<f64> = None;
            let words = line
                .pieces
                .iter()
                .map(|p| p.chars.iter().filter(|c| **c == ' ').count())
                .sum::<usize>();
            if (matches!(side, Side::Distributed)
                || (matches!(side, Side::Justify) && index < last))
                && words > 0
                && line.pieces.len() == 1
                && line.pieces[0].visual.is_none()
            {
                gaps = Some((inner - width) / words as f64);
            }
            if let (Some(gap), 1) = (gaps, line.pieces.len()) {
                self.spread(&line.pieces[0], x, baseline, gap, &mut elements);
            } else if matches!(side, Side::Fill) && line.pieces.len() == 1 && width > 0.0 {
                let count = ((inner / width).floor() as usize).max(1);
                let mut at = x;
                for _ in 0..count {
                    self.emit(&line.pieces[0], at, baseline, &mut elements);
                    at += width;
                }
            } else {
                let mut at = x;
                for piece in &line.pieces {
                    self.emit(piece, at, baseline, &mut elements);
                    at += piece.width();
                }
            }
            if x < clip_to.x + 1.0
                || x + width > clip_to.x + clip_to.width - 1.0
                || line_top < clip_to.y
                || line_bottom > clip_to.y + clip_to.height
            {
                clipped = true;
            }
            line_top = line_bottom;
        }
        let _ = shown;
        if elements.is_empty() {
            return None;
        }
        Some(Laid {
            elements,
            clip: Rect {
                x: clip_to.x + 1.0,
                y: clip_to.y,
                width: clip_to.width - 2.0,
                height: clip_to.height - 1.0,
            },
            clipped,
        })
    }

    /// A line of words spread over the width: each gap grows by `gap`.
    fn spread(
        &self,
        piece: &Piece,
        x: f64,
        baseline: f64,
        gap: f64,
        out: &mut Vec<PositionedElement>,
    ) {
        let mut at = x;
        let mut start = 0;
        for (index, c) in piece.chars.iter().enumerate() {
            if *c == ' ' || index + 1 == piece.chars.len() {
                let end = if *c == ' ' { index } else { index + 1 };
                if end > start {
                    let word = piece.slice(start, end);
                    self.emit(&word, at, baseline, out);
                    at += word.width();
                }
                at += piece.advances[index.min(piece.advances.len() - 1)]
                    * f64::from(u8::from(*c == ' '))
                    + gap;
                start = index + 1;
            }
        }
    }

    /// One piece, drawn with its underline and strike.
    fn emit(&self, piece: &Piece, x: f64, baseline: f64, out: &mut Vec<PositionedElement>) {
        if piece.chars.is_empty() {
            return;
        }
        let baseline = baseline + piece.shift;
        let width = piece.width();
        out.push(glyph_run(piece, x, baseline));
        let mut line = |y: f64| {
            out.push(PositionedElement::FilledRect {
                rect: Rect {
                    x,
                    y,
                    width: width + 1.0,
                    height: 1.0,
                },
                color: piece.color,
            });
        };
        match piece.underline.as_deref() {
            Some("double" | "doubleAccounting") => {
                line(baseline + 1.0);
                line(baseline + 3.0);
            }
            Some(_) => line(baseline + 1.0),
            None => {}
        }
        if piece.strike {
            line((baseline - piece.size * 0.3).round());
        }
    }

    /// A text turned by `degrees` (1 to 90 up, 91 to 180 down, 255 stacked):
    /// its lines laid along the turned axis, the block against the edge the
    /// alignment names.
    fn rotated(
        &self,
        text_lines: &[Line],
        side: Side,
        bounds: Rect,
        degrees: u32,
        _indent: f64,
    ) -> Option<Laid> {
        let line = text_lines.first()?;
        if line.pieces.is_empty() {
            return None;
        }
        let width = line.trimmed_width();
        let height = line.height;
        let mut elements = Vec::new();
        if degrees == 255 {
            // Stacked: one character under the other, upright.
            let mut y = bounds.y + bounds.height
                - height * line.pieces.iter().map(|p| p.chars.len()).sum::<usize>() as f64;
            for piece in &line.pieces {
                for index in 0..piece.chars.len() {
                    let one = piece.slice(index, index + 1);
                    let x = bounds.x + ((bounds.width - one.width()) / 2.0).floor();
                    self.emit(&one, x, y + height - line.descent, &mut elements);
                    y += height;
                }
            }
        } else {
            let turn = if degrees <= 90 {
                f64::from(degrees)
            } else {
                -f64::from(degrees - 90)
            };
            let (sin, cos) = turn.to_radians().sin_cos();
            // The turned box: its width and height.
            let box_width = width * cos.abs() + height * sin.abs();
            let box_height = width * sin.abs() + height * cos.abs();
            let x0 = match side {
                Side::Right => bounds.x + bounds.width - RIGHT_INSET - box_width,
                Side::Center => bounds.x + ((bounds.width - box_width) / 2.0).floor(),
                _ => bounds.x + INSET,
            };
            // Rising text sits on the bottom of the cell, falling text hangs
            // from the top.
            let y0 = if turn >= 0.0 {
                bounds.y + bounds.height - box_height
            } else {
                bounds.y
            };
            // The text's own origin (left end of its baseline), in the box.
            let (ox, oy) = if turn >= 0.0 {
                (
                    x0 + height * sin.abs() - line.descent * sin.abs() * 0.0,
                    y0 + box_height - line.descent * cos,
                )
            } else {
                (x0, y0 + height * cos.abs() - line.descent)
            };
            let mut inner = Vec::new();
            let mut at = 0.0;
            for piece in &line.pieces {
                self.emit(piece, at, 0.0, &mut inner);
                at += piece.width();
            }
            elements.push(PositionedElement::Group(GroupElement {
                transform: Transform::rotate_about(-turn, 0.0, 0.0).then(Transform {
                    e: ox,
                    f: oy,
                    ..Transform::IDENTITY
                }),
                clip: None,
                opacity: 1.0,
                effects: Vec::new(),
                children: inner,
            }));
        }
        Some(Laid {
            elements,
            clip: Rect {
                x: bounds.x + 1.0,
                y: bounds.y,
                width: bounds.width - 2.0,
                height: bounds.height - 1.0,
            },
            clipped: true,
        })
    }
}

impl ItemSource for TextSource {
    fn begin_workbook(&mut self, input: &WorkbookInput) {
        self.display = Display::from_workbook(input);
        self.targets.clear();
        for (position, sheet) in input.sheets.iter().enumerate() {
            for link in &sheet.hyperlinks {
                let LinkTarget::Location(location) = &link.target else {
                    continue;
                };
                let Some((name, at)) = split_location(location, &sheet.name) else {
                    continue;
                };
                let Some(target) = input.sheets.iter().find(|other| other.name == name) else {
                    continue;
                };
                let destination = destination_name(&target.name, at);
                let entry = self.targets.entry(target.name.clone()).or_default();
                if !entry.iter().any(|(cell, _)| *cell == at) {
                    entry.push((at, destination));
                }
            }
            let _ = position;
        }
    }

    fn begin_sheet(&mut self, sheet: &SheetView<'_>, services: &mut Services<'_, '_>) {
        self.prepare(sheet, services);
        // The columns the text of this sheet spills into, measured before its pages.
        if let Some(last) = self.extension.get(&sheet.input.name) {
            for range in &mut self.ranges {
                range.last.column = range.last.column.max(*last);
            }
        }
    }

    fn extent(
        &mut self,
        sheet: &SheetView<'_>,
        services: &mut Services<'_, '_>,
    ) -> Option<CellRange> {
        self.prepare(sheet, services);
        // Only the last cell of a row has free neighbours to its right.
        let mut last: Option<CellRange> = None;
        self.unbounded = true;
        let cells = &sheet.input.cells;
        for (at, cell) in cells.iter().enumerate() {
            let is_last = cells
                .get(at + 1)
                .is_none_or(|next| next.row != cell.row || next.kind == ValueKind::Empty);
            if !is_last
                || cell.text.is_empty()
                || sheet.geometry.column_width(cell.column) <= 0.0
                || sheet.geometry.row_height(cell.row) <= 0.0
            {
                continue;
            }
            let range = CellRange::new(
                CellRef::new(cell.row, cell.column),
                CellRef::new(cell.row, cell.column),
            );
            let mut drawn = Vec::new();
            self.draw(sheet, services, sheet.merges, cell, range, &mut drawn);
            for item in drawn {
                if item.cells.last.column > cell.column {
                    let end = item.cells.last;
                    last = Some(match last {
                        Some(range) => CellRange::new(
                            range.first,
                            CellRef::new(
                                range.last.row.max(end.row),
                                range.last.column.max(end.column),
                            ),
                        ),
                        None => CellRange::new(CellRef::new(0, 0), end),
                    });
                }
            }
        }
        self.unbounded = false;
        if let Some(extent) = last {
            self.extension
                .insert(sheet.input.name.clone(), extent.last.column);
        }
        last
    }

    fn items(
        &mut self,
        sheet: &SheetView<'_>,
        services: &mut Services<'_, '_>,
        cells: &CellRange,
        out: &mut Vec<SheetItem>,
    ) {
        let g = sheet.geometry;
        let merges = sheet.merges_in(cells);
        let all_merges = sheet.merges;
        let single = |cell: &CellInput| {
            CellRange::new(
                CellRef::new(cell.row, cell.column),
                CellRef::new(cell.row, cell.column),
            )
        };
        let mut done = 0;
        let before = out.len();
        let _ = (before, &mut done);
        for cell in sheet.cells_in_rows(cells.first.row, cells.last.row) {
            if cell.column < cells.first.column
                || cell.column > cells.last.column
                || g.row_height(cell.row) <= 0.0
                || g.column_width(cell.column) <= 0.0
            {
                continue;
            }
            if cell.text.is_empty() && cell.runs.is_empty() {
                continue;
            }
            let range = match SheetView::merge_of(&merges, cell.row, cell.column) {
                Some(merge) if merge.first.row == cell.row && merge.first.column == cell.column => {
                    merge
                }
                Some(_) => continue,
                None => single(cell),
            };
            self.draw(sheet, services, all_merges, cell, range, out);
        }
        // A merged range whose first cell is on an earlier page.
        for merge in &merges {
            if cells.contains(merge.first) {
                continue;
            }
            if let Some(cell) = sheet.cell(merge.first.row, merge.first.column)
                && !(cell.text.is_empty() && cell.runs.is_empty())
            {
                self.draw(sheet, services, all_merges, cell, *merge, out);
            }
        }
        self.links(sheet, cells, out);
    }
}

/// `Sheet1!A1`, `'My sheet'!A1:B2` or a bare `A1`, as the sheet and the cell.
fn split_location(location: &str, own: &str) -> Option<(String, CellRef)> {
    let (sheet, cell) = match location.rsplit_once('!') {
        Some((sheet, cell)) => (sheet.trim_matches('\'').replace("''", "'"), cell),
        None => (own.to_owned(), location),
    };
    let first = CellRange::parse(&cell.replace('$', "")).map(|range| range.first)?;
    Some((sheet, first))
}

fn destination_name(sheet: &str, at: CellRef) -> String {
    format!("{sheet}!{at}")
}

impl TextSource {
    /// The link annotations over the cells of a block, and the destinations
    /// internal links of the workbook land on.
    fn links(&self, sheet: &SheetView<'_>, cells: &CellRange, out: &mut Vec<SheetItem>) {
        let g = sheet.geometry;
        let rect_of = |range: &CellRange| Rect {
            x: g.x(range.first.column),
            y: g.y(range.first.row),
            width: g.x(range.last.column + 1) - g.x(range.first.column),
            height: g.y(range.last.row + 1) - g.y(range.first.row),
        };
        for link in &sheet.input.hyperlinks {
            let mut range = link.range;
            if let Some(merge) =
                SheetView::merge_of(sheet.merges, range.first.row, range.first.column)
            {
                range = merge;
            }
            if !range.intersects(cells) {
                continue;
            }
            let url = match &link.target {
                LinkTarget::External(url) => url.clone(),
                LinkTarget::Location(location) => {
                    let Some((name, at)) = split_location(location, &self.sheet_name) else {
                        continue;
                    };
                    format!("#{}", destination_name(&name, at))
                }
            };
            let rect = rect_of(&range);
            out.push(SheetItem {
                bounds: rect,
                cells: range,
                element: PositionedElement::LinkAnnotation { rect, url },
            });
        }
        for (cell, name) in self.targets.get(&self.sheet_name).into_iter().flatten() {
            if cells.contains(*cell) {
                let point = Point {
                    x: g.x(cell.column),
                    y: g.y(cell.row),
                };
                out.push(SheetItem {
                    bounds: Rect {
                        x: point.x,
                        y: point.y,
                        width: 0.0,
                        height: 0.0,
                    },
                    cells: CellRange::new(*cell, *cell),
                    element: PositionedElement::Destination {
                        name: name.clone(),
                        point,
                    },
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_starts_three_points_in_and_a_right_aligned_one_ends_two_points_before_the_edge() {
        // `excel/review`: "Unit price" values end 2 points before the end of
        // a column that ends at 550 (their glyphs are 6 and 3 points wide).
        assert_eq!(text_x(Side::Left, 462.0, 550.0, 20.0, 0.0), 465.0);
        assert_eq!(text_x(Side::Right, 462.0, 550.0, 33.0, 0.0), 515.0);
        assert_eq!(text_x(Side::Right, 398.0, 462.0, 6.0, 0.0), 454.0);
        assert_eq!(text_x(Side::Right, 398.0, 462.0, 12.0, 0.0), 448.0);
        // `render-text`: 73 points of text centred in a column from 338 to 438
        // start at 352; four `#` (20 points) in one from 66 to 94 at 71.
        assert_eq!(text_x(Side::Center, 338.0, 438.0, 73.0, 0.0), 352.0);
        assert_eq!(text_x(Side::Center, 66.0, 94.0, 20.0, 0.0), 71.0);
        // An indent moves a left text right and a right one left, 6 points a unit.
        assert_eq!(text_x(Side::Left, 138.0, 238.0, 40.0, 12.0), 153.0);
        assert_eq!(text_x(Side::Right, 238.0, 338.0, 40.0, 12.0), 284.0);
    }

    // ---- What a text does on a page, through the whole layout ----

    use crate::input::{ColumnRecord, SheetInput};
    use crate::{WorkbookInput, layout};
    use oxoffice_layout::{FontManager, GroupElement};
    use std::sync::Arc;

    /// A text a page draws: where it starts, its size, and the clip it is under.
    #[derive(Debug)]
    struct Shown {
        text: String,
        x: f64,
        y: f64,
        size: f64,
        clip: Option<Rect>,
    }

    /// The texts of some elements in page coordinates (the groups' offsets added).
    fn collect(
        elements: &[PositionedElement],
        clip: Option<Rect>,
        offset: (f64, f64),
        out: &mut Vec<Shown>,
    ) {
        for element in elements {
            match element {
                PositionedElement::Text(run) => out.push(Shown {
                    text: run.text.clone(),
                    x: run.origin.x + offset.0,
                    y: run.origin.y + offset.1,
                    size: run.font_size,
                    clip,
                }),
                PositionedElement::Group(GroupElement {
                    clip: path,
                    children,
                    transform,
                    ..
                }) => {
                    let offset = (offset.0 + transform.e, offset.1 + transform.f);
                    let own = path.as_ref().and_then(Path::bounds).map(|bounds| Rect {
                        x: bounds.x + offset.0,
                        y: bounds.y + offset.1,
                        ..bounds
                    });
                    collect(children, own.or(clip), offset, out);
                }
                _ => {}
            }
        }
    }

    fn style(configure: impl Fn(&mut ResolvedStyle)) -> Arc<ResolvedStyle> {
        let mut style = crate::tests::blank_style();
        configure(&mut style);
        Arc::new(style)
    }

    fn cell(at: &str, text: &str, style: &Arc<ResolvedStyle>, kind: ValueKind) -> CellInput {
        let at = CellRef::parse(at).unwrap();
        CellInput {
            row: at.row,
            column: at.column,
            text: text.to_owned(),
            kind,
            style: style.clone(),
            ..CellInput::default()
        }
    }

    /// The texts of a sheet whose columns are 64 points wide (A starts at 0),
    /// as a page draws them.
    fn drawn(cells: Vec<CellInput>, merges: &[&str]) -> Vec<Shown> {
        let input = WorkbookInput {
            sheets: vec![SheetInput {
                name: "S".to_owned(),
                columns: vec![ColumnRecord {
                    first: 0,
                    last: 7,
                    width: Some(10.7109375),
                    ..ColumnRecord::default()
                }],
                cells,
                merges: merges
                    .iter()
                    .map(|m| CellRange::parse(m).unwrap())
                    .collect(),
                ..SheetInput::default()
            }],
            normal: Arc::new(crate::tests::blank_style()),
            ..WorkbookInput::default()
        };
        let mut fonts = FontManager::new_deterministic().unwrap();
        let result = layout(&input, &mut fonts).unwrap();
        let mut out = Vec::new();
        collect(&result.pages[0].elements, None, (0.0, 0.0), &mut out);
        out
    }

    const LONG: &str = "A long text that overflows its cell";

    /// Text spills over a neighbour that holds nothing, and is clipped at one that holds
    /// something or is part of a merged range (`Overflow`, Q13); `x` of the clip's far edge.
    #[test]
    fn a_text_spills_over_free_neighbours_only() {
        let plain = style(|_| {});
        let text = |at, value| cell(at, value, &plain, ValueKind::Text);
        let empty = |at| cell(at, "", &plain, ValueKind::Empty);
        for (name, neighbour, merges, clipped) in [
            ("an empty neighbour", vec![empty("B1")], vec![], false),
            ("no neighbour cell", vec![], vec![], false),
            ("a text", vec![text("B1", "next")], vec![], true),
            ("a space", vec![text("B1", " ")], vec![], true),
            (
                "an empty merged range",
                vec![empty("B1")],
                vec!["B1:C1"],
                true,
            ),
        ] {
            let mut cells = vec![text("A1", LONG)];
            cells.extend(neighbour);
            let texts = drawn(cells, &merges);
            let long = texts.iter().find(|shown| shown.text == LONG).unwrap();
            assert_eq!(long.x, 53.0, "{name}");
            assert_eq!(long.clip.is_some(), clipped, "{name}: {long:?}");
            if let Some(clip) = long.clip {
                assert_eq!(clip.x + clip.width, 113.0, "{name}");
            }
        }
    }

    /// A centred text spills both ways around its cell, and is clipped on the side that is blocked.
    #[test]
    fn a_centred_text_spills_on_both_sides_and_stops_at_a_blocked_one() {
        let centre = style(|style| style.alignment.horizontal = "center".to_owned());
        let plain = style(|_| {});
        let at_c = |blocked_right: bool| {
            let mut cells = vec![cell("C1", LONG, &centre, ValueKind::Text)];
            if blocked_right {
                cells.push(cell("D1", "r", &plain, ValueKind::Text));
            }
            let texts = drawn(cells, &[]);
            texts.into_iter().find(|shown| shown.text == LONG).unwrap()
        };
        let free = at_c(false);
        // C starts at 128 (page 178): the text is centred on its 64 points, so it starts left of it.
        assert!(free.x < 178.0 && free.clip.is_none(), "{free:?}");
        // Excel's own start for this text in a centred cell of this width (`render-text`).
        assert_eq!(free.x, 138.0);
        let blocked = at_c(true);
        assert_eq!(blocked.x, free.x, "it stays centred");
        assert_eq!(blocked.clip.map(|clip| clip.x + clip.width), Some(241.0));
    }

    /// A text that shrinks is a smaller text that fits its cell and does not spill;
    /// a number shrinks too instead of becoming `#`.
    #[test]
    fn a_text_or_a_number_that_shrinks_fits_its_cell_at_a_smaller_whole_size() {
        let shrink = style(|style| style.alignment.shrink_to_fit = true);
        let number = style(|style| {
            style.alignment.shrink_to_fit = true;
            style.number_format = "#,##0.00".to_owned();
        });
        let mut digits = cell("B1", "1,234,567.89", &number, ValueKind::Number);
        digits.number = Some(1_234_567.89);
        let texts = drawn(
            vec![
                cell(
                    "A1",
                    "Shrink this long text and more",
                    &shrink,
                    ValueKind::Text,
                ),
                digits,
            ],
            &[],
        );
        let a = texts
            .iter()
            .find(|shown| shown.text.starts_with("Shrink"))
            .unwrap();
        assert!(
            a.size < 11.0 && a.size.fract() == 0.0 && a.clip.is_none(),
            "{a:?}"
        );
        // 2 points in, not 3.
        assert_eq!(a.x, 52.0);
        let b = texts
            .iter()
            .find(|shown| shown.text.contains("234"))
            .unwrap();
        assert_eq!(b.text, "1,234,567.89");
        assert!(b.size <= 11.0);
    }

    /// The bottom aligned texts of a row sit on one baseline, the deepest font's.
    #[test]
    fn the_texts_of_a_row_share_the_baseline_of_the_deepest_font() {
        let big = style(|style| style.font.size = Some(24.0));
        let plain = style(|_| {});
        let alone = drawn(vec![cell("A1", "small", &plain, ValueKind::Text)], &[]);
        let with = drawn(
            vec![
                cell("A1", "small", &plain, ValueKind::Text),
                cell("B1", "big", &big, ValueKind::Text),
            ],
            &[],
        );
        let baseline =
            |texts: &[Shown], word: &str| texts.iter().find(|s| s.text == word).unwrap().y;
        assert_eq!(baseline(&with, "small"), baseline(&with, "big"));
        // The row is taller for the big font, and the small text rides with it.
        assert!(baseline(&with, "small") > baseline(&alone, "small"));
    }

    /// The texts of page `page` of a workbook of `sheets` (a paper and its cells; columns 64
    /// points wide except those `widths` says), as the page draws them.
    fn drawn_on(
        sheets: Vec<(u32, Vec<CellInput>)>,
        widths: &[(u32, f64)],
        page: usize,
    ) -> Vec<Shown> {
        let input = WorkbookInput {
            sheets: sheets
                .into_iter()
                .enumerate()
                .map(|(at, (paper, cells))| {
                    let setup = oxoffice_xlsx_oxml::page_setup::PageSetup {
                        paper_size: paper,
                        ..Default::default()
                    };
                    let width_of = |column| {
                        widths
                            .iter()
                            .find(|(wide, _)| *wide == column)
                            .map_or(10.7109375, |(_, width)| *width)
                    };
                    let columns = (0..16)
                        .map(|column| ColumnRecord {
                            first: column,
                            last: column,
                            width: Some(width_of(column)),
                            ..ColumnRecord::default()
                        })
                        .collect();
                    SheetInput {
                        name: format!("S{at}"),
                        page_setup: setup,
                        columns,
                        rows: vec![crate::input::RowRecord {
                            row: 0,
                            height: Some(120.0),
                            custom_height: true,
                            ..crate::input::RowRecord::default()
                        }],
                        cells,
                        ..SheetInput::default()
                    }
                })
                .collect(),
            normal: Arc::new(crate::tests::blank_style()),
            ..WorkbookInput::default()
        };
        let mut fonts = FontManager::new_deterministic().unwrap();
        let result = layout(&input, &mut fonts).unwrap();
        let mut out = Vec::new();
        collect(&result.pages[page].elements, None, (0.0, 0.0), &mut out);
        out
    }

    /// A line wider than the printable width of a column wider than the page is drawn, clipped
    /// at the edge of the page part, wrapped or not.
    #[test]
    fn a_line_wider_than_the_page_is_drawn_and_clipped_at_the_page_edge() {
        let plain = style(|_| {});
        let wrapped = style(|style| style.alignment.wrap_text = true);
        let words = "alpha beta gamma delta ".repeat(9);
        let wrapped_text = format!("FIRSTLINE {words}ENDOFFIRST SECONDLINE short tail");
        let title = format!("TITLE {words}{words}");
        let text =
            |at, value: &str, style: &Arc<ResolvedStyle>| cell(at, value, style, ValueKind::Text);
        for (name, cells, first_word) in [
            (
                "a wrapped line of a column wider than the page",
                vec![text("B1", &wrapped_text, &wrapped)],
                "FIRSTLINE",
            ),
            (
                "an unwrapped title of a column wider than the page",
                vec![text("B2", &title, &plain)],
                "TITLE",
            ),
        ] {
            let texts = drawn_on(vec![(1, cells)], &[(1, 160.0)], 1);
            let line = texts
                .iter()
                .find(|shown| shown.text.starts_with(first_word))
                .unwrap_or_else(|| panic!("{name}: {texts:?}"));
            let clip = line.clip.unwrap_or_else(|| panic!("{name}: not clipped"));
            assert!(clip.x + clip.width <= 612.0, "{name}: {clip:?}");
        }
    }

    /// An export page smaller than the sheet's paper shows a text only whole (Q27), a text
    /// cut by the cell of a neighbour as much as one that spills: what its own clip hides
    /// does not make it fit.
    #[test]
    fn a_text_across_the_edge_of_a_smaller_export_page_is_left_out() {
        let plain = style(|_| {});
        let text = |at, value: &str| cell(at, value, &plain, ValueKind::Text);
        let blocked = format!("{LONG} {LONG} {LONG}");
        let first = vec![text("A1", "x")];
        for (name, cells, shown, drawn) in [
            ("a text that fits", vec![text("A40", LONG)], LONG, true),
            (
                "a text across the edge",
                vec![text("H40", LONG)],
                LONG,
                false,
            ),
            (
                "a text cut by a neighbour, across the edge",
                vec![text("F40", &blocked), text("H40", "n")],
                &blocked,
                false,
            ),
        ] {
            let texts = drawn_on(vec![(1, first.clone()), (8, cells)], &[], 1);
            assert_eq!(texts.iter().any(|t| t.text == shown), drawn, "{name}");
        }
    }
}
