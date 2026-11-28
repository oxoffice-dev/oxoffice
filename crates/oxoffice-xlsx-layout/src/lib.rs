//! Worksheet layout for Excel-compatible workbooks.
//!
//! The facade builds a [`WorkbookInput`] (plain data: the printed sheets with
//! the cells of their printed ranges), and [`layout`] turns it into the
//! format-neutral result `oxoffice-pdf` writes: the geometry of each sheet
//! ([`SheetGeometry`]), the items of the sheet layer ([`SheetItem`]) cut into
//! pages by the paginator, one `PageFrame` for each page.
//!
//! The model is Excel for Mac's, which the spec decided: a pixel is a point,
//! and the digit of Calibri 11 is 6 of them.

// The modules of the layout, one block for each piece that adds some.
mod geometry;
mod ink;
mod input;
mod items;
mod metrics;
mod paginate;
mod paper;
mod registry;
mod text;
mod view;

use std::sync::Arc;

use oxoffice_layout::{
    DocumentMetadata, FontManager, LayoutResult, OutlineEntry, PageFrame, PositionedElement,
};
use oxoffice_xlsx_oxml::page_setup::{Orientation, PageOrder, PageSetup};
use oxoffice_xlsx_oxml::reference::{MAX_COLUMNS, MAX_ROWS, parse_column_span, parse_row_span};
use oxoffice_xlsx_oxml::resolved_style::ResolvedStyle;
use oxoffice_xlsx_oxml::{CellRange, CellRef};

pub use geometry::{MAX_ROW_HEIGHT, Runs, SheetGeometry, column_pixels, mac_row_height};
pub use ink::{BorderSource, FillSource};
pub use input::{
    CellInput, ColumnRecord, RowRecord, SheetFormat, SheetInput, SheetKind, ValueKind,
    WorkbookInput,
};
pub use items::{
    Diagnostics, ItemSource, PagePart, PageRegion, RowFitter, Services, SheetItem, StyleOverlay,
    clip_to_page,
};
pub use metrics::{Measured, Metrics, measured};
pub use paginate::{
    BreakRule, MAX_PAGES, PageBox, PageDecorator, PageInfo, PagePlan, PlanPart, SimpleBreaks,
    page_count_bound,
};
pub use paper::paper_points;
pub use registry::Pipeline;
pub use text::TextSource;
pub use view::{SheetView, kept_merges};

/// A render the layout refuses: the message names the way out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutError {
    pub message: String,
}

impl std::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for LayoutError {}

/// What the layout may add to the facade's wording of a refusal.
pub const MISSING_GLYPH_WAY_OUT: &str = "pass a font file for it (CLI --font-dir, Python fonts= or \
     font_dir=, Rust a caller font) or render on a machine with a font for it";

/// The ranges a print area names (`'Q1 data'!$A$1:$F$20,$H:$H`), whole rows
/// and columns reaching to the last row or column of the sheet. A part that
/// is no range is left out.
pub fn print_areas(text: &str) -> Vec<CellRange> {
    let mut parts = Vec::new();
    let (mut start, mut quoted) = (0, false);
    for (at, character) in text.char_indices() {
        match character {
            '\'' => quoted = !quoted,
            ',' if !quoted => {
                parts.push(&text[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
        .into_iter()
        .filter_map(|part| {
            let body = match part.rfind('!') {
                Some(at) => &part[at + 1..],
                None => part,
            }
            .trim()
            .replace('$', "");
            if let Some(range) = CellRange::parse(&body) {
                return Some(range);
            }
            if let Some((first, last)) = parse_column_span(&body) {
                return Some(CellRange::new(
                    CellRef::new(0, first),
                    CellRef::new(MAX_ROWS - 1, last),
                ));
            }
            let (first, last) = parse_row_span(&body)?;
            Some(CellRange::new(
                CellRef::new(first, 0),
                CellRef::new(last, MAX_COLUMNS - 1),
            ))
        })
        .collect()
}

/// The margins of a page setup in points, whole as Excel's export has them
/// (0.7 inch starts at 50), with the schema's defaults.
fn margins(setup: &PageSetup) -> (f64, f64, f64, f64) {
    let (left, right, top, bottom) = setup.margins.map_or((0.7, 0.7, 0.75, 0.75), |m| {
        (m.left, m.right, m.top, m.bottom)
    });
    let points = |inches: f64| (inches * 72.0).round();
    (points(left), points(right), points(top), points(bottom))
}

/// The paper and printable area of a sheet's pages.
pub fn page_box(setup: &PageSetup, sheet: &str, diagnostics: &mut Diagnostics) -> PageBox {
    let (width, height) = paper_points(setup.paper_size).unwrap_or_else(|| {
        paginate::unknown_paper(sheet, setup.paper_size, diagnostics);
        (612.0, 792.0)
    });
    let (width, height) = if setup.orientation == Orientation::Landscape {
        (height, width)
    } else {
        (width, height)
    };
    let (left, right, top, bottom) = margins(setup);
    // Excel lays a page out in whole points from the bottom edge.
    let top = height - (height - top).floor();
    PageBox {
        width,
        height,
        left,
        top,
        printable_width: width - left - right,
        printable_height: height - top - bottom,
    }
}

/// Whether a style draws anything of its own in an empty cell.
fn draws(style: &ResolvedStyle) -> bool {
    use oxoffice_xlsx_oxml::resolved_style::Fill;
    let filled = match &style.fill {
        Fill::Pattern { pattern, .. } => pattern != "none",
        Fill::Gradient { .. } => true,
    };
    let border = &style.border;
    filled
        || [
            &border.left,
            &border.right,
            &border.top,
            &border.bottom,
            &border.diagonal,
        ]
        .iter()
        .any(|side| side.style != "none")
}

/// What Excel prints of a sheet without a print area: from A1 to the last
/// cell that holds something to print (text, a fill or a border), whatever
/// is empty above and left of the first (`render-grid`'s Borders sheet starts
/// at row 2 and its export has the empty row above it).
fn used_range(sheet: &SheetInput) -> Option<CellRange> {
    let mut used: Option<CellRange> = None;
    for cell in &sheet.cells {
        if cell.text.is_empty() && !draws(&cell.style) {
            continue;
        }
        let at = CellRef::new(cell.row, cell.column);
        used = Some(match used {
            Some(range) => CellRange::new(
                range.first,
                CellRef::new(range.last.row.max(at.row), range.last.column.max(at.column)),
            ),
            None => CellRange::new(CellRef::new(0, 0), at),
        });
    }
    used
}

/// The ranges a sheet prints: its print area, ranges to the last row or
/// column cut at the used extent, or its used range.
pub fn printed_ranges(sheet: &SheetInput) -> Vec<CellRange> {
    let used = used_range(sheet);
    if sheet.print_ranges.is_empty() {
        return used.into_iter().collect();
    }
    sheet
        .print_ranges
        .iter()
        .filter_map(|range| {
            let mut range = *range;
            if range.last.row == MAX_ROWS - 1 {
                range.last.row = used?.last.row.max(range.first.row);
            }
            if range.last.column == MAX_COLUMNS - 1 {
                range.last.column = used?.last.column.max(range.first.column);
            }
            Some(range)
        })
        .collect()
}

/// A lower bound of the pages a sheet prints, from its column and row
/// records alone (no cell is read): the printed ranges' size in points over
/// the printable page.
pub fn page_estimate(
    sheet: &SheetInput,
    ranges: &[CellRange],
    page: &PageBox,
    digit_width: f64,
    default_row: f64,
) -> usize {
    let columns = SheetGeometry::columns(sheet, digit_width);
    let mut rows = std::collections::BTreeMap::new();
    for record in &sheet.rows {
        if record.hidden {
            rows.insert(record.row, 0.0);
        } else if let Some(height) = record.height {
            rows.insert(record.row, height.clamp(0.0, MAX_ROW_HEIGHT));
        }
    }
    let explicit: Vec<(u32, u32, f64)> = rows.into_iter().map(|(row, h)| (row, row, h)).collect();
    let rows = Runs::new(
        MAX_ROWS,
        if sheet.format.zero_height {
            0.0
        } else {
            default_row
        },
        &explicit,
    );
    ranges
        .iter()
        .map(|range| {
            let width = columns.start(range.last.column + 1) - columns.start(range.first.column);
            let height = rows.start(range.last.row + 1) - rows.start(range.first.row);
            page_count_bound(width, height, page)
        })
        .sum()
}

fn error(message: impl Into<String>) -> LayoutError {
    LayoutError {
        message: message.into(),
    }
}

/// The page settings of a sheet that this render does not apply yet (the
/// pages piece does): a diagnostic names them.
fn unapplied_settings(setup: &PageSetup) -> Vec<&'static str> {
    let flags = [
        (
            setup.scale != 100 || setup.fit_to_page,
            "its scale and fit to pages",
        ),
        (
            setup.page_order == PageOrder::OverThenDown,
            "the page order",
        ),
        (
            !setup.row_breaks.is_empty() || !setup.column_breaks.is_empty(),
            "its manual page breaks",
        ),
        (setup.print_titles.is_some(), "its print titles"),
        (
            setup.horizontal_centered || setup.vertical_centered,
            "its centring",
        ),
        (
            setup.grid_lines || setup.headings,
            "its gridlines and headings",
        ),
        (
            [
                &setup.header_footer.odd_header,
                &setup.header_footer.odd_footer,
                &setup.header_footer.even_header,
                &setup.header_footer.even_footer,
                &setup.header_footer.first_header,
                &setup.header_footer.first_footer,
            ]
            .iter()
            .any(|text| text.as_deref().is_some_and(|text| !text.is_empty())),
            "its header and footer",
        ),
    ];
    flags
        .into_iter()
        .filter_map(|(set, name)| set.then_some(name))
        .collect()
}

/// Lays the workbook out on pages, as the registry says.
pub fn layout(input: &WorkbookInput, fonts: &mut FontManager) -> Result<LayoutResult, LayoutError> {
    layout_with(input, fonts, Pipeline::standard())
}

/// Lays the workbook out on pages with the parts of `pipeline`.
pub fn layout_with(
    input: &WorkbookInput,
    fonts: &mut FontManager,
    pipeline: Pipeline,
) -> Result<LayoutResult, LayoutError> {
    let Pipeline {
        rule,
        mut overlays,
        mut fitters,
        mut sources,
        mut decorators,
    } = pipeline;
    let mut diagnostics = Diagnostics::default();
    let mut pages: Vec<Arc<PageFrame>> = Vec::new();
    let mut outlines = Vec::new();
    let mut metrics = Metrics::new(fonts);
    let normal = &*input.normal;
    let normal_name = normal.font.name.as_deref().unwrap_or("Calibri").to_owned();
    let normal_size = normal.font.size.unwrap_or(11.0);
    let digit = metrics.digit_width(&normal_name, normal_size);
    let mut first_page_box: Option<PageBox> = None;
    let mut stale = 0;
    for source in &mut sources {
        source.begin_workbook(input);
    }
    for (position, sheet) in input.sheets.iter().enumerate() {
        if sheet.kind == SheetKind::Chartsheet {
            diagnostics.push(format!(
                "sheet {}: a chartsheet is not drawn yet",
                sheet.name
            ));
            continue;
        }
        let page = page_box(&sheet.page_setup, &sheet.name, &mut diagnostics);
        first_page_box.get_or_insert(page);
        let ranges = printed_ranges(sheet);
        if ranges.is_empty() {
            diagnostics.push(format!("sheet {} has nothing to print", sheet.name));
            continue;
        }
        let unapplied = unapplied_settings(&sheet.page_setup);
        if !unapplied.is_empty() {
            diagnostics.push(format!(
                "sheet {}: {} are not applied yet",
                sheet.name,
                unapplied.join(", ")
            ));
        }
        stale += sheet.cells.iter().filter(|cell| cell.stale).count();
        let (merges, dropped) = kept_merges(&sheet.merges);
        if dropped > 0 {
            diagnostics.push(format!(
                "sheet {}: {dropped} overlapping merged ranges are left out",
                sheet.name
            ));
        }
        let geometry = SheetGeometry::new(
            SheetGeometry::columns(sheet, digit),
            SheetGeometry::rows(sheet, &mut metrics, normal, &merges, &mut fitters),
        );
        for overlay in &mut overlays {
            overlay.begin_sheet(sheet, &geometry);
        }
        let view = SheetView::new(sheet, &geometry, &merges, normal, &overlays);
        {
            let mut services = Services {
                metrics: &mut metrics,
                diagnostics: &mut diagnostics,
            };
            for source in &mut sources {
                source.begin_sheet(&view, &mut services);
            }
        }
        let sheet_pages: Vec<PagePlan> = ranges
            .iter()
            .flat_map(|range| rule.cut(&view, range, &page))
            .collect();
        if pages.len() + sheet_pages.len() > MAX_PAGES {
            return Err(error(format!(
                "more than {MAX_PAGES} pages to print: render fewer sheets (CLI --sheet) or set a print area"
            )));
        }
        outlines.push(OutlineEntry {
            title: sheet.name.clone(),
            level: 1,
            page_index: pages.len(),
            y_position: 0.0,
        });
        let pages_in_sheet = sheet_pages.len();
        for (page_in_sheet, plan) in sheet_pages.iter().enumerate() {
            let region = PageRegion {
                parts: plan
                    .parts
                    .iter()
                    .map(|part| {
                        let cells = part.cells;
                        let (x, y) = (geometry.x(cells.first.column), geometry.y(cells.first.row));
                        PagePart {
                            cells,
                            clip: oxoffice_layout::Rect {
                                x: x - 2.0,
                                y: y - 2.0,
                                width: geometry.x(cells.last.column + 1) - x + 5.0,
                                height: geometry.y(cells.last.row + 1) - y + 5.0,
                            },
                            offset: (
                                part.origin.0 - plan.scale * x,
                                part.origin.1 - plan.scale * y,
                            ),
                        }
                    })
                    .collect(),
                scale: plan.scale,
            };
            let mut services = Services {
                metrics: &mut metrics,
                diagnostics: &mut diagnostics,
            };
            let mut elements: Vec<PositionedElement> = Vec::new();
            let mut items = Vec::new();
            for source in &mut sources {
                for part in &plan.parts {
                    items.clear();
                    source.items(&view, &mut services, &part.cells, &mut items);
                    elements.extend(items.iter().flat_map(|item| clip_to_page(item, &region)));
                }
            }
            let info = PageInfo {
                sheet: position,
                sheet_name: &sheet.name,
                number: pages.len() + 1,
                page_in_sheet,
                pages_in_sheet,
                page,
                plan,
                region: &region,
                view: &view,
            };
            for decorator in &mut decorators {
                decorator.decorate(&info, &mut services, &mut elements);
            }
            pages.push(Arc::new(PageFrame::new(
                pages.len() + 1,
                page.width,
                page.height,
                elements,
            )));
        }
    }
    if pages.is_empty() {
        let page = first_page_box.unwrap_or(PageBox {
            width: 612.0,
            height: 792.0,
            left: 50.0,
            top: 54.0,
            printable_width: 512.0,
            printable_height: 684.0,
        });
        diagnostics.push("nothing to print: the export is one blank page");
        pages.push(Arc::new(PageFrame::new(
            1,
            page.width,
            page.height,
            Vec::new(),
        )));
    }
    if stale > 0 {
        diagnostics.push(format!(
            "{stale} formula cells are drawn with the value their producer cached, which may be out of date"
        ));
    }
    for message in metrics.diagnostics() {
        diagnostics.push(message);
    }
    drop(metrics);
    let metadata = DocumentMetadata {
        title: input.title.clone(),
        author: input.author.clone(),
        ..DocumentMetadata::default()
    };
    let mut result = LayoutResult::new(pages, fonts.all_font_data(), Some(metadata), outlines);
    let coverage =
        oxoffice_layout::glyph_coverage_diagnostics(&result.pages, fonts, MISSING_GLYPH_WAY_OUT);
    for diagnostic in coverage {
        diagnostics.push(diagnostic.message);
    }
    result.diagnostics = diagnostics
        .into_messages()
        .into_iter()
        .map(|message| oxoffice_layout::Diagnostic { message })
        .collect();
    Ok(result)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn blank_setup() -> PageSetup {
        PageSetup::default()
    }

    /// A style with a Calibri 11 font and nothing else.
    pub(crate) fn blank_style() -> ResolvedStyle {
        let mut style = ResolvedStyle::default();
        style.font.name = Some("Calibri".to_owned());
        style.font.size = Some(11.0);
        style
    }

    /// A piece registers what it adds in the pipeline and edits nothing else:
    /// a rule that gives a page two blocks at a scale, an overlay that gives a
    /// cell a fill, a row fitter, a source that keeps range-wide state from
    /// `begin_sheet`, and a decorator that reads the page's region and view.
    #[test]
    fn a_piece_registers_its_rule_overlay_fitter_source_and_decorator() {
        use std::cell::Cell;
        use std::rc::Rc;

        use oxoffice_layout::{Color, Rect};
        use oxoffice_xlsx_oxml::resolved_style::{Color as StyleColor, ColorSource, Fill};

        struct Titles;
        impl BreakRule for Titles {
            fn cut(&self, _: &SheetView<'_>, range: &CellRange, _: &PageBox) -> Vec<PagePlan> {
                let at = |row: u32| {
                    CellRange::new(CellRef::new(row, 0), CellRef::new(row, range.last.column))
                };
                vec![PagePlan {
                    parts: vec![
                        PlanPart {
                            cells: at(0),
                            origin: (10.0, 10.0),
                        },
                        PlanPart {
                            cells: at(2),
                            origin: (10.0, 100.0),
                        },
                    ],
                    scale: 0.5,
                }]
            }
        }
        struct Red;
        impl StyleOverlay for Red {
            fn apply(
                &self,
                row: u32,
                column: u32,
                base: Option<&ResolvedStyle>,
            ) -> Option<ResolvedStyle> {
                ((row, column) == (0, 0)).then(|| {
                    let mut style = base.cloned().unwrap_or_default();
                    style.fill = Fill::Pattern {
                        pattern: "solid".to_owned(),
                        foreground: Some(StyleColor {
                            rgb: Some("FF0000".to_owned()),
                            source: ColorSource::Rgb,
                            tint: 0.0,
                        }),
                        background: None,
                    };
                    style
                })
            }
        }
        struct Tall;
        impl RowFitter for Tall {
            fn fit(
                &mut self,
                _: &SheetInput,
                _: &mut Metrics<'_>,
                cells: &[&CellInput],
            ) -> Option<f64> {
                (cells[0].row == 1).then_some(40.0)
            }
        }
        struct Marker {
            sheets: Rc<Cell<usize>>,
            row_one: f64,
        }
        impl ItemSource for Marker {
            fn begin_sheet(&mut self, sheet: &SheetView<'_>, _: &mut Services<'_, '_>) {
                self.sheets.set(self.sheets.get() + 1);
                self.row_one = sheet.geometry.row_height(1);
            }
            fn items(
                &mut self,
                sheet: &SheetView<'_>,
                _: &mut Services<'_, '_>,
                cells: &CellRange,
                out: &mut Vec<SheetItem>,
            ) {
                let bounds = Rect {
                    x: sheet.geometry.x(cells.first.column),
                    y: sheet.geometry.y(cells.first.row),
                    width: self.row_one,
                    height: 1.0,
                };
                out.push(SheetItem {
                    bounds,
                    cells: *cells,
                    element: PositionedElement::FilledRect {
                        rect: bounds,
                        color: Color::BLACK,
                    },
                });
            }
        }
        struct Count;
        impl PageDecorator for Count {
            fn decorate(
                &mut self,
                info: &PageInfo<'_>,
                _: &mut Services<'_, '_>,
                out: &mut Vec<PositionedElement>,
            ) {
                let parts = info.region.parts.len() as f64;
                out.push(PositionedElement::FilledRect {
                    rect: Rect {
                        x: 0.0,
                        y: 0.0,
                        width: parts,
                        height: info.view.geometry.column_width(0),
                    },
                    color: Color::WHITE,
                });
            }
        }
        let cell = |row: u32, text: &str| CellInput {
            row,
            column: 0,
            text: text.to_owned(),
            kind: ValueKind::Text,
            style: Arc::new(blank_style()),
            stale: false,
        };
        let input = WorkbookInput {
            sheets: vec![SheetInput {
                name: "S".to_owned(),
                cells: vec![cell(0, "title"), cell(1, "x"), cell(2, "body")],
                ..SheetInput::default()
            }],
            normal: Arc::new(blank_style()),
            ..WorkbookInput::default()
        };
        let sheets = Rc::new(Cell::new(0));
        let pipeline = Pipeline {
            rule: Box::new(Titles),
            overlays: vec![Box::new(Red)],
            fitters: vec![Box::new(Tall)],
            sources: vec![
                Box::new(FillSource),
                Box::new(Marker {
                    sheets: sheets.clone(),
                    row_one: 0.0,
                }),
            ],
            decorators: vec![Box::new(Count)],
        };
        let mut fonts = FontManager::new_deterministic().unwrap();
        let result = layout_with(&input, &mut fonts, pipeline).unwrap();
        assert_eq!(result.pages.len(), 1);
        assert_eq!(sheets.get(), 1, "begin_sheet runs once for the sheet");
        let elements = &result.pages[0].elements;
        // Both parts are scaled: their items are scaled groups, none a bare rectangle.
        let groups: Vec<&oxoffice_layout::GroupElement> = elements
            .iter()
            .filter_map(|element| match element {
                PositionedElement::Group(group) => Some(group),
                _ => None,
            })
            .collect();
        // The overlay's red fill of A1 (title part), the marker of each part.
        assert_eq!(groups.len(), 3, "{elements:?}");
        assert!(groups.iter().all(|group| group.transform.a == 0.5));
        // The title part is at (10, 10), the body at (10, 100): offset = origin - 0.5 * sheet.
        let offsets: Vec<(f64, f64)> = groups
            .iter()
            .map(|g| (g.transform.e, g.transform.f))
            .collect();
        assert!(
            offsets.contains(&(10.0, 10.0)) && offsets.contains(&(10.0, 100.0 - 0.5 * 54.0)),
            "{offsets:?}"
        );
        // The marker read the row the fitter made 40 points tall; the
        // decorator saw two parts and the first column's width.
        let widths: Vec<f64> = groups
            .iter()
            .filter_map(|g| match g.children.first() {
                Some(PositionedElement::FilledRect { rect, color }) if *color == Color::BLACK => {
                    Some(rect.width)
                }
                _ => None,
            })
            .collect();
        assert_eq!(widths, [40.0, 40.0]);
        assert!(elements.iter().any(|element| matches!(
            element,
            PositionedElement::FilledRect { rect, color } if *color == Color::WHITE && rect.width == 2.0 && rect.height == 53.0
        )));
    }

    #[test]
    fn the_page_settings_the_render_does_not_apply_yet_are_named() {
        let mut setup = PageSetup::default();
        assert!(unapplied_settings(&setup).is_empty());
        setup.fit_to_page = true;
        setup.print_titles = Some("Budget!$3:$3".to_owned());
        setup.header_footer.odd_footer = Some("&P".to_owned());
        setup.grid_lines = true;
        assert_eq!(
            unapplied_settings(&setup),
            [
                "its scale and fit to pages",
                "its print titles",
                "its gridlines and headings",
                "its header and footer"
            ]
        );
    }

    #[test]
    fn a_print_area_names_ranges_whole_rows_and_whole_columns() {
        let area = |text: &str| {
            print_areas(text)
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        };
        assert_eq!(area("Budget!$A$1:$J$36"), ["A1:J36"]);
        assert_eq!(area("'Q1, data'!$A$1:$F$20,Sheet2!$H$3"), ["A1:F20", "H3"]);
        assert_eq!(area("Budget!$3:$3"), ["A3:XFD3"]);
        assert_eq!(area("Budget!$A:$B"), ["A1:B1048576"]);
        assert_eq!(area("Budget!Totals"), Vec::<String>::new());
    }

    #[test]
    fn a_page_is_the_paper_less_whole_point_margins_anchored_at_the_bottom() {
        let mut diagnostics = Diagnostics::default();
        let mut setup = blank_setup();
        let letter = page_box(&setup, "S", &mut diagnostics);
        assert_eq!(
            (letter.width, letter.height, letter.left, letter.top),
            (612.0, 792.0, 50.0, 54.0)
        );
        assert_eq!(
            (letter.printable_width, letter.printable_height),
            (512.0, 684.0)
        );
        setup.paper_size = 9;
        setup.orientation = Orientation::Landscape;
        let a4 = page_box(&setup, "S", &mut diagnostics);
        assert!((a4.width - 841.8898).abs() < 1e-3);
        assert!((a4.top - 54.2756).abs() < 1e-3);
        setup.paper_size = 999;
        assert_eq!(page_box(&setup, "S", &mut diagnostics).width, 792.0);
        assert_eq!(diagnostics.len(), 1);
    }
}
