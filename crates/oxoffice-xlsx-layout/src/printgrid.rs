//! Printed gridlines and headings (`printOptions gridLines` and `headings`).
//!
//! The export draws a gridline as a black rectangle one point thick at every
//! boundary of the printed cells, starting at the boundary like a thin
//! border, under the cells' ink (a source registered first). The headings
//! are the column letters over the columns and the row numbers left of the
//! rows, centred, in a frame one point thick round headings and cells
//! (`render-pages`, "Gridlines and headings"). What the PDFs do not say
//! (whether a fill covers a gridline, the heading fonts of other Normal
//! fonts) is proposed (Q30).

use oxoffice_layout::{Color, GlyphRun, Point, PositionedElement, Rect};
use oxoffice_xlsx_oxml::{CellRange, CellRef};

use crate::items::{ItemSource, Services, SheetItem};
use crate::pages::headings_of;
use crate::paginate::{PageDecorator, PageInfo};
use crate::view::SheetView;

fn line(rect: Rect, cells: CellRange) -> SheetItem {
    SheetItem {
        bounds: rect,
        cells,
        element: PositionedElement::FilledRect {
            rect,
            color: Color::BLACK,
        },
    }
}

/// The gridlines of the printed cells, under everything else.
pub struct GridlineSource;

impl ItemSource for GridlineSource {
    fn items(
        &mut self,
        sheet: &SheetView<'_>,
        _services: &mut Services<'_, '_>,
        cells: &CellRange,
        out: &mut Vec<SheetItem>,
    ) {
        if !sheet.input.page_setup.grid_lines {
            return;
        }
        let g = sheet.geometry;
        let (x0, x1) = (g.x(cells.first.column), g.x(cells.last.column + 1));
        let (y0, y1) = (g.y(cells.first.row), g.y(cells.last.row + 1));
        // One line for each distinct boundary: a hidden unit adds none.
        let mut last = f64::NAN;
        for column in cells.first.column..=cells.last.column + 1 {
            let x = g.x(column);
            if x == last {
                continue;
            }
            last = x;
            out.push(line(
                Rect {
                    x,
                    y: y0,
                    width: 1.0,
                    height: y1 - y0 + 1.0,
                },
                *cells,
            ));
        }
        let mut last = f64::NAN;
        for row in cells.first.row..=cells.last.row + 1 {
            let y = g.y(row);
            if y == last {
                continue;
            }
            last = y;
            out.push(line(
                Rect {
                    x: x0,
                    y,
                    width: x1 - x0 + 1.0,
                    height: 1.0,
                },
                *cells,
            ));
        }
    }
}

/// The letters of column `column` (0-based): `A`, `AB`, `XFD`.
fn column_letters(column: u32) -> String {
    CellRef::new(0, column)
        .to_string()
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .to_owned()
}

/// The headings and their frame of a page, over the cells.
pub struct HeadingsDecorator;

impl HeadingsDecorator {
    #[allow(clippy::too_many_arguments)]
    fn label(
        info: &PageInfo<'_>,
        services: &mut Services<'_, '_>,
        text: &str,
        centre: f64,
        bottom: f64,
        out: &mut Vec<PositionedElement>,
    ) {
        let normal = &info.view.normal.font;
        let family = normal.name.clone().unwrap_or_else(|| "Calibri".into());
        let size = ((normal.size.unwrap_or(11.0) * info.plan.scale) * 100.0).round() / 100.0;
        let rise =
            services
                .metrics
                .baseline_rise(&family, normal.size.unwrap_or(11.0), false, false)
                * info.plan.scale;
        let fonts = services.metrics.fonts();
        let Ok(font_id) = fonts.resolve_font_for_text(Some(&family), false, false, text) else {
            return;
        };
        let Ok(mut shaped) = fonts.shape_text_with_kerning(font_id, text, size, false) else {
            return;
        };
        for advance in &mut shaped.advances {
            *advance = advance.round();
        }
        shaped.width = shaped.advances.iter().sum();
        out.push(PositionedElement::Text(GlyphRun {
            origin: Point {
                x: (centre - shaped.width / 2.0).round(),
                y: bottom - rise,
            },
            font_id,
            font_size: size,
            glyph_ids: shaped.glyph_ids,
            advances: shaped.advances,
            text: text.to_owned(),
            source: None,
            color: Color::BLACK,
            bold: false,
            italic: false,
            field_kind: None,
            field_source: None,
            note: None,
            note_reference_source: None,
            tab_aligned: None,
        }));
    }
}

impl PageDecorator for HeadingsDecorator {
    fn decorate(
        &mut self,
        info: &PageInfo<'_>,
        services: &mut Services<'_, '_>,
        out: &mut Vec<PositionedElement>,
    ) {
        let setup = &info.view.input.page_setup;
        if !setup.headings {
            return;
        }
        let g = info.view.geometry;
        let s = info.plan.scale;
        let Some(body) = info.plan.parts.last() else {
            return;
        };
        let (hw, hh) = headings_of(info.view, body.cells.first.row);
        let (hw, hh) = (hw * s, hh * s);
        // On a sheet set right to left, a block's sheet x runs from `-x` and
        // the row numbers stand on the right of the cells.
        let mirrored = info.view.input.right_to_left;
        // The paper position of a sheet x and y, in a part.
        let to_paper = |part: usize, x: f64, y: f64| {
            let (dx, dy) = info.region.parts[part].offset;
            let x = if mirrored { -x } else { x };
            (s * x + dx, s * y + dy)
        };
        // The block's paper extent across, from its parts.
        let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
        for (at, part) in info.plan.parts.iter().enumerate() {
            let a = to_paper(at, g.x(part.cells.first.column), 0.0).0;
            let b = to_paper(at, g.x(part.cells.last.column + 1), 0.0).0;
            min_x = min_x.min(a.min(b));
            max_x = max_x.max(a.max(b));
        }
        let min_y = info
            .plan
            .parts
            .iter()
            .map(|part| part.origin.1)
            .fold(f64::INFINITY, f64::min);
        let black = |x: f64, y: f64, width: f64, height: f64| PositionedElement::FilledRect {
            rect: Rect {
                x,
                y,
                width,
                height,
            },
            color: Color::BLACK,
        };
        // The block's extent on paper.
        let mut bottom = min_y;
        for (at, part) in info.plan.parts.iter().enumerate() {
            let (_, py1) = to_paper(at, 0.0, g.y(part.cells.last.row + 1));
            bottom = bottom.max(py1);
        }
        // The frame's sides: the heading column is on the left, or on the
        // right of a mirrored sheet.
        let (left, right) = if mirrored {
            (min_x, max_x + hw)
        } else {
            (min_x - hw, max_x)
        };
        // Where the heading column starts, and the line that closes it.
        let (heading_x, closing_x) = if mirrored {
            (max_x, max_x)
        } else {
            (left, min_x)
        };
        let top = min_y - hh;
        for (at, part) in info.plan.parts.iter().enumerate() {
            if part.origin.1 == min_y {
                for column in part.cells.first.column..=part.cells.last.column {
                    if g.column_width(column) <= 0.0 {
                        continue;
                    }
                    let (x0, _) = to_paper(at, g.x(column), 0.0);
                    let (x1, _) = to_paper(at, g.x(column + 1), 0.0);
                    let x0 = x0.min(x1);
                    out.push(black(x0, top, 1.0, hh + 1.0));
                    Self::label(
                        info,
                        services,
                        &column_letters(column),
                        (x0 + x1) / 2.0,
                        min_y,
                        out,
                    );
                }
            }
            // The parts on the heading column's side show the row numbers.
            let outer = to_paper(at, g.x(part.cells.first.column), 0.0).0;
            if (outer - if mirrored { max_x } else { min_x }).abs() < 1e-6 {
                for row in part.cells.first.row..=part.cells.last.row {
                    if g.row_height(row) <= 0.0 {
                        continue;
                    }
                    let (_, y0) = to_paper(at, 0.0, g.y(row));
                    let (_, y1) = to_paper(at, 0.0, g.y(row + 1));
                    out.push(black(heading_x, y0, hw + 1.0, 1.0));
                    Self::label(
                        info,
                        services,
                        &(row + 1).to_string(),
                        heading_x + hw / 2.0,
                        y1,
                        out,
                    );
                }
            }
        }
        // The frame, over headings and cells.
        out.push(black(left, top, right - left + 1.0, 1.0));
        out.push(black(left, top, 1.0, bottom - top + 1.0));
        out.push(black(left, bottom, right - left + 1.0, 1.0));
        out.push(black(right, top, 1.0, bottom - top + 1.0));
        // The heading row's and column's closing lines.
        out.push(black(left, min_y, right - left + 1.0, 1.0));
        out.push(black(closing_x, top, 1.0, bottom - top + 1.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_is_its_letters() {
        assert_eq!(column_letters(0), "A");
        assert_eq!(column_letters(27), "AB");
        assert_eq!(column_letters(16383), "XFD");
    }
}
