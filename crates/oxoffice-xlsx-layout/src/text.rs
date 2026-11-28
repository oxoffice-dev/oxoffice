//! The simplest cell text: one line of the displayed text, in the font, size,
//! weight and colour of the cell's style, with its underline and strike,
//! aligned left, centred or right (`general` is left for text and right for
//! numbers), on the bottom of the cell, and clipped to the cell. Excel's
//! glyphs advance by whole points (the advance of the face at the size,
//! rounded), no kerning, so a text is as wide as the sum of those. No overflow, no wrap, no indent: those are
//! the text piece's.

use oxoffice_layout::{
    Color, GlyphRun, GroupElement, Path, Point, PositionedElement, Rect, Transform,
};
use oxoffice_xlsx_oxml::CellRange;
use oxoffice_xlsx_oxml::resolved_style::ResolvedStyle;

use crate::ink::color_of;
use crate::input::{CellInput, ValueKind};
use crate::items::{ItemSource, Services, SheetItem};
use crate::view::SheetView;

/// The distance between the left edge of a cell and its text, in points,
/// and between its text and the right edge (the gridline's pixel is the
/// other one).
const INSET: f64 = 3.0;
const RIGHT_INSET: f64 = 2.0;

/// How the text of a cell is placed: from the left edge, or against the
/// right edge, or centred.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Left,
    Center,
    Right,
}

pub(crate) fn side_of(style: &ResolvedStyle, kind: ValueKind) -> Side {
    match style.alignment.horizontal.as_str() {
        "right" => Side::Right,
        "center" => Side::Center,
        "general" => match kind {
            ValueKind::Number => Side::Right,
            ValueKind::Boolean | ValueKind::Error => Side::Center,
            _ => Side::Left,
        },
        _ => Side::Left,
    }
}

/// The x where a text of width `width` starts in a box from `x` to `end`.
pub(crate) fn text_x(side: Side, x: f64, end: f64, width: f64) -> f64 {
    match side {
        Side::Left => x + INSET,
        Side::Right => end - RIGHT_INSET - width,
        Side::Center => x + ((end - x - width) / 2.0).floor(),
    }
}

/// The cell text of a page.
pub struct TextSource;

impl TextSource {
    fn draw(
        sheet: &SheetView<'_>,
        services: &mut Services<'_, '_>,
        cell: &CellInput,
        bounds: Rect,
        range: CellRange,
        out: &mut Vec<SheetItem>,
    ) {
        let style = &*cell.style;
        let text: String = cell
            .text
            .chars()
            .map(|c| {
                if c == '\n' || c == '\r' || c == '\t' {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        if text.trim().is_empty() && text.is_empty() {
            return;
        }
        let family = style
            .font
            .name
            .as_deref()
            .or(sheet.normal.font.name.as_deref())
            .unwrap_or("Calibri");
        let size = style.font.size.or(sheet.normal.font.size).unwrap_or(11.0);
        let (bold, italic) = (style.font.bold, style.font.italic);
        let rise = services.metrics.baseline_rise(family, size, bold, italic);
        let fonts = services.metrics.fonts();
        let Ok(font_id) = fonts.resolve_font_for_text(Some(family), bold, italic, &text) else {
            services
                .diagnostics
                .push(format!("no font could be found for {family}"));
            return;
        };
        let Ok(mut shaped) = fonts.shape_text_with_kerning(font_id, &text, size, false) else {
            services
                .diagnostics
                .push(format!("a text in {family} could not be shaped"));
            return;
        };
        for advance in &mut shaped.advances {
            *advance = advance.round();
        }
        shaped.width = shaped.advances.iter().sum();
        let color = color_of(style.font.color.as_ref()).unwrap_or(Color::BLACK);
        let side = side_of(style, cell.kind);
        let x = text_x(side, bounds.x, bounds.x + bounds.width, shaped.width);
        let baseline = bounds.y + bounds.height - rise;
        let run = PositionedElement::Text(GlyphRun {
            origin: Point { x, y: baseline },
            font_id,
            font_size: size,
            glyph_ids: shaped.glyph_ids,
            advances: shaped.advances,
            text,
            source: None,
            color,
            bold,
            italic,
            field_kind: None,
            field_source: None,
            note: None,
            note_reference_source: None,
            tab_aligned: None,
        });
        let mut elements = vec![run];
        let mut line = |y: f64| {
            elements.push(PositionedElement::FilledRect {
                rect: Rect {
                    x,
                    y,
                    width: shaped.width + 1.0,
                    height: 1.0,
                },
                color,
            });
        };
        match style.font.underline.as_deref() {
            Some("double" | "doubleAccounting") => {
                line(baseline + 1.0);
                line(baseline + 3.0);
            }
            Some(_) => line(baseline + 1.0),
            None => {}
        }
        if style.font.strike {
            line((baseline - size * 0.3).round());
        }
        let overflows = shaped.width > bounds.width - 2.0 * INSET;
        for element in elements {
            let element = if overflows {
                PositionedElement::Group(GroupElement {
                    transform: Transform::IDENTITY,
                    clip: Some(Path::rect(bounds)),
                    opacity: 1.0,
                    effects: Vec::new(),
                    children: vec![element],
                })
            } else {
                element
            };
            out.push(SheetItem {
                bounds,
                cells: range,
                element,
            });
        }
    }
}

impl ItemSource for TextSource {
    fn items(
        &mut self,
        sheet: &SheetView<'_>,
        services: &mut Services<'_, '_>,
        cells: &CellRange,
        out: &mut Vec<SheetItem>,
    ) {
        let g = sheet.geometry;
        let merges = sheet.merges_in(cells);
        let box_of = |range: &CellRange| Rect {
            x: g.x(range.first.column),
            y: g.y(range.first.row),
            width: g.x(range.last.column + 1) - g.x(range.first.column),
            height: g.y(range.last.row + 1) - g.y(range.first.row),
        };
        for cell in sheet.cells_in_rows(cells.first.row, cells.last.row) {
            if cell.text.is_empty()
                || cell.column < cells.first.column
                || cell.column > cells.last.column
                || g.row_height(cell.row) <= 0.0
                || g.column_width(cell.column) <= 0.0
            {
                continue;
            }
            let range = match SheetView::merge_of(&merges, cell.row, cell.column) {
                Some(merge) if merge.first.row == cell.row && merge.first.column == cell.column => {
                    merge
                }
                Some(_) => continue,
                None => CellRange::new(
                    oxoffice_xlsx_oxml::CellRef::new(cell.row, cell.column),
                    oxoffice_xlsx_oxml::CellRef::new(cell.row, cell.column),
                ),
            };
            Self::draw(sheet, services, cell, box_of(&range), range, out);
        }
        // A merged range whose first cell is on an earlier page.
        for merge in &merges {
            if cells.contains(merge.first) {
                continue;
            }
            if let Some(cell) = sheet.cell(merge.first.row, merge.first.column)
                && !cell.text.is_empty()
            {
                Self::draw(sheet, services, cell, box_of(merge), *merge, out);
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
        assert_eq!(text_x(Side::Left, 462.0, 550.0, 20.0), 465.0);
        assert_eq!(text_x(Side::Right, 462.0, 550.0, 33.0), 515.0);
        assert_eq!(text_x(Side::Right, 398.0, 462.0, 6.0), 454.0);
        assert_eq!(text_x(Side::Right, 398.0, 462.0, 12.0), 448.0);
        assert_eq!(text_x(Side::Center, 0.0, 100.0, 41.0), 29.0);
    }
}
