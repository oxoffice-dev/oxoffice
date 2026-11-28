//! The paginator: the printed ranges of a sheet cut into pages, and each
//! page's items placed on its paper.
//!
//! The simplest rule is here: automatic breaks only, whole columns left to
//! right and whole rows top to bottom while they fit the printable area (a unit and the pixel of its gridline), at
//! 100 %, pages down then over. Piece 4 replaces [`SimpleBreaks`] behind the
//! same [`BreakRule`] and registers [`PageDecorator`]s for the header, the
//! footer, the headings and the gridlines.

use oxoffice_layout::PositionedElement;
use oxoffice_xlsx_oxml::reference::{MAX_COLUMNS, MAX_ROWS};
use oxoffice_xlsx_oxml::{CellRange, CellRef};

use crate::input::WorkbookInput;
use crate::items::{Diagnostics, PageRegion, Services};
use crate::view::SheetView;

/// The cap of pages of one render.
pub const MAX_PAGES: usize = 10_000;

/// The paper and what is left of it inside the margins, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageBox {
    pub width: f64,
    pub height: f64,
    /// Where the printable area starts, from the left and the top.
    pub left: f64,
    pub top: f64,
    /// Its size.
    pub printable_width: f64,
    pub printable_height: f64,
}

/// One block of a page, before it is placed: its cells and where its first
/// cell lands on the paper.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanPart {
    pub cells: CellRange,
    /// The paper point, in points from the top-left of the page, where the top-left
    /// of the block's first cell goes.
    pub origin: (f64, f64),
    /// The most of the block, in sheet points from its first cell's top-left,
    /// the page shows: a column wider than the page, or a row taller than it,
    /// is cut there. `None` shows the cells whole.
    pub limit: Option<(f64, f64)>,
    /// A block of print titles repeated on a page that starts after them: what
    /// is drawn where it lies (pictures, charts) is not drawn in it again.
    pub repeated: bool,
}

/// A page: the blocks it holds (the body, the print titles repeated before
/// it) and its scale.
#[derive(Clone, Debug, PartialEq)]
pub struct PagePlan {
    pub parts: Vec<PlanPart>,
    /// 1.0 at 100 %.
    pub scale: f64,
}

/// Cuts a printed range into pages, in the order they print.
pub trait BreakRule {
    fn cut(&self, sheet: &SheetView<'_>, range: &CellRange, page: &PageBox) -> Vec<PagePlan>;
}

/// What a page decorator knows of the page it draws on.
pub struct PageInfo<'a> {
    pub sheet: usize,
    pub sheet_name: &'a str,
    /// 1-based, over the whole render.
    pub number: usize,
    /// 0-based, in its sheet.
    pub page_in_sheet: usize,
    pub pages_in_sheet: usize,
    pub page: PageBox,
    pub plan: &'a PagePlan,
    /// Where each block of the page is and what moves it to the paper.
    pub region: &'a PageRegion,
    pub view: &'a SheetView<'a>,
    /// The pages of the whole render: `&N` and the odd and even pages count
    /// over the export, as Excel's export of a workbook does.
    pub total_pages: usize,
    /// The workbook: its modified date and file name.
    pub workbook: &'a WorkbookInput,
}

/// Draws on a page what belongs to the page, not to a cell: header, footer,
/// headings. Its elements are in paper coordinates, drawn over everything the
/// sources drew; what must sit under the cells (gridlines) is a source placed
/// first.
pub trait PageDecorator {
    fn decorate(
        &mut self,
        info: &PageInfo<'_>,
        services: &mut Services<'_, '_>,
        out: &mut Vec<PositionedElement>,
    );
}

/// The last unit (column or row) of a band that starts at `first` and fits
/// `room` points, at least `first` itself.
fn band_end(
    unit_at: impl Fn(f64) -> Option<u32>,
    start: impl Fn(u32) -> f64,
    first: u32,
    last: u32,
    room: f64,
) -> u32 {
    // The last unit's gridline takes one more pixel after it.
    let limit = start(first) + room - 1.0;
    let end = match unit_at(limit) {
        Some(unit) if unit > first => unit - 1,
        Some(_) => first,
        None => last,
    };
    end.clamp(first, last)
}

/// Automatic breaks only: pages down, then over.
pub struct SimpleBreaks;

impl BreakRule for SimpleBreaks {
    fn cut(&self, sheet: &SheetView<'_>, range: &CellRange, page: &PageBox) -> Vec<PagePlan> {
        let g = sheet.geometry;
        let mut column_bands = Vec::new();
        let mut column = range.first.column;
        while column <= range.last.column {
            let end = band_end(
                |x| g.column_at(x),
                |c| g.x(c),
                column,
                range.last.column,
                page.printable_width,
            );
            column_bands.push((column, end));
            column = end + 1;
            if column_bands.len() > MAX_COLUMNS as usize {
                break;
            }
        }
        let mut row_bands = Vec::new();
        let mut row = range.first.row;
        while row <= range.last.row {
            let end = band_end(
                |y| g.row_at(y),
                |r| g.y(r),
                row,
                range.last.row,
                page.printable_height,
            );
            row_bands.push((row, end));
            row = end + 1;
            if row_bands.len() > MAX_ROWS as usize
                || row_bands.len() * column_bands.len() > MAX_PAGES
            {
                break;
            }
        }
        let mut pages = Vec::new();
        for &(c0, c1) in &column_bands {
            for &(r0, r1) in &row_bands {
                pages.push(PagePlan {
                    parts: vec![PlanPart {
                        cells: CellRange::new(CellRef::new(r0, c0), CellRef::new(r1, c1)),
                        origin: (page.left, page.top),
                        limit: None,
                        repeated: false,
                    }],
                    scale: 1.0,
                });
            }
        }
        pages
    }
}

/// A lower bound of the pages of a rectangle of `width` by `height` points on
/// pages that hold `page_width` by `page_height`.
pub fn page_count_bound(width: f64, height: f64, page: &PageBox) -> usize {
    let across = (width / page.printable_width).ceil().max(1.0);
    let down = (height / page.printable_height).ceil().max(1.0);
    (across * down) as usize
}

/// A diagnostic when the page is a paper the table lacks.
pub(crate) fn unknown_paper(sheet: &str, id: u32, diagnostics: &mut Diagnostics) {
    diagnostics.push(format!(
        "sheet {sheet}: paper size {id} is not known, Letter is used"
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Runs, SheetGeometry};
    use crate::input::{SheetFormat, SheetInput, SheetKind};
    use oxoffice_xlsx_oxml::page_setup::PageSetup;
    use oxoffice_xlsx_oxml::resolved_style::ResolvedStyle;

    fn page_box(printable_width: f64, printable_height: f64) -> PageBox {
        PageBox {
            width: 612.0,
            height: 792.0,
            left: 50.0,
            top: 54.0,
            printable_width,
            printable_height,
        }
    }

    fn cut(
        columns: &[(u32, u32, f64)],
        default_width: f64,
        rows: &[(u32, u32, f64)],
        range: &str,
        page: PageBox,
    ) -> Vec<String> {
        let input = SheetInput {
            name: "S".into(),
            kind: SheetKind::Worksheet,
            page_setup: oxoffice_xlsx_oxml::page_setup::PageSetup::clone(&blank_setup()),
            format: SheetFormat::default(),
            columns: Vec::new(),
            rows: Vec::new(),
            cells: Vec::new(),
            merges: Vec::new(),
            print_ranges: Vec::new(),
            ..SheetInput::default()
        };
        let geometry = SheetGeometry::new(
            Runs::new(MAX_COLUMNS, default_width, columns),
            Runs::new(MAX_ROWS, 14.0, rows),
        );
        let normal = blank_style();
        let view = SheetView::new(&input, &geometry, &[], &normal, &[]);
        SimpleBreaks
            .cut(&view, &CellRange::parse(range).unwrap(), &page)
            .iter()
            .map(|plan| plan.parts[0].cells.to_string())
            .collect()
    }

    fn blank_setup() -> PageSetup {
        crate::tests::blank_setup()
    }

    fn blank_style() -> ResolvedStyle {
        crate::tests::blank_style()
    }

    #[test]
    fn whole_columns_and_rows_fill_a_page_down_then_over() {
        let page = page_box(512.0, 684.0);
        // `review`: columns of 136, 136, 76, 64, 88, 88, 88 points; 40 rows of 14.
        let columns = [(0, 1, 136.0), (2, 2, 76.0), (3, 3, 64.0), (4, 6, 88.0)];
        assert_eq!(
            cut(&columns, 53.0, &[], "A1:G40", page),
            ["A1:E40", "F1:G40"]
        );
        // Rows that do not fit go to the next page, after the columns down.
        assert_eq!(
            cut(&columns, 53.0, &[], "A1:G100", page),
            [
                "A1:E48", "A49:E96", "A97:E100", "F1:G48", "F49:G96", "F97:G100"
            ]
        );
        // A column wider than the page is a page of its own.
        assert_eq!(
            cut(&[(1, 1, 900.0)], 53.0, &[], "A1:C2", page),
            ["A1:A2", "B1:B2", "C1:C2"]
        );
        // Hidden columns ride with the band they are in.
        assert_eq!(
            cut(&[(1, 1, 0.0)], 250.0, &[], "A1:D1", page),
            ["A1:C1", "D1"]
        );
    }
}
