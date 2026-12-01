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
mod autofit;
mod cell_text;
mod cond;
mod drawings;
mod fit;
mod geometry;
mod headers;
mod icons;
mod ink;
mod input;
mod items;
mod metrics;
mod notes;
mod pages;
mod paginate;
mod paper;
mod printgrid;
mod registry;
#[cfg(test)]
mod right_to_left;
mod table_style;
mod text;
mod view;

use std::sync::Arc;

use oxoffice_layout::{
    DocumentMetadata, FontManager, LayoutResult, OutlineEntry, PageFrame, PositionedElement,
};
use oxoffice_xlsx_oxml::page_setup::{CellComments, Orientation, PageSetup};
use oxoffice_xlsx_oxml::reference::{MAX_COLUMNS, MAX_ROWS, parse_column_span, parse_row_span};
use oxoffice_xlsx_oxml::resolved_style::ResolvedStyle;
use oxoffice_xlsx_oxml::{CellRange, CellRef};

pub use autofit::{ColumnFit, FitRequest, RowFit, fit_columns, fit_rows};
pub use cond::{CondFormats, CondSource, conditional_formats};
pub use drawings::{DrawingSource, anchor_cells, anchor_rect, drawings_extent};
pub use fit::TextFitter;
pub use geometry::{MAX_ROW_HEIGHT, Runs, SheetGeometry, column_pixels, mac_row_height};
pub use headers::{HeaderFooterDecorator, PrintDate, parse_date};
pub use ink::{BorderSource, FillSource};
pub use input::{
    CellInput, ColumnRecord, DrawingContent, DrawingInput, HyperlinkInput, LinkTarget, NoteInput,
    RowRecord, SheetFormat, SheetInput, SheetKind, TextRun, ValueKind, WorkbookInput,
};
pub use items::{
    Diagnostics, FitContext, ItemSource, PagePart, PageRegion, RowFitter, Services, SheetItem,
    StyleOverlay, clip_to_page,
};
pub use metrics::{Measured, Metrics, measured};
pub use pages::{PageBreaks, Titles, heading_size, print_titles, scale_of};
pub use paginate::{
    BreakRule, MAX_PAGES, PageBox, PageDecorator, PageInfo, PagePlan, PlanPart, SimpleBreaks,
    page_count_bound,
};
pub use paper::paper_points;
pub use printgrid::{GridlineSource, HeadingsDecorator};
pub use registry::Pipeline;
pub use table_style::TableStyles;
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
    let custom = setup
        .paper_width
        .as_deref()
        .and_then(paper::dimension_points)
        .zip(
            setup
                .paper_height
                .as_deref()
                .and_then(paper::dimension_points),
        );
    let (width, height) = custom
        .or_else(|| paper_points(setup.paper_size))
        .unwrap_or_else(|| {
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
    // A fitted sheet prints in the pages it asks for; one of automatic height or
    // width at no less than 10 %.
    let setup = &sheet.page_setup;
    let scale = if setup.fit_to_page {
        if setup.fit_to_width > 0 && setup.fit_to_height > 0 {
            0.0
        } else {
            0.1
        }
    } else {
        pages::scale_of(setup)
    };
    ranges
        .iter()
        .map(|range| {
            let width = columns.start(range.last.column + 1) - columns.start(range.first.column);
            let height = rows.start(range.last.row + 1) - rows.start(range.first.row);
            if scale == 0.0 {
                1
            } else {
                pages::pages_bound(width, height, page, scale)
            }
        })
        .sum()
}

fn error(message: impl Into<String>) -> LayoutError {
    LayoutError {
        message: message.into(),
    }
}

/// Lays the workbook out on pages, as the registry says.
pub fn layout(input: &WorkbookInput, fonts: &mut FontManager) -> Result<LayoutResult, LayoutError> {
    layout_with(input, fonts, Pipeline::standard())
}

/// The box of an element where it is easy to tell (rectangles, text, lines,
/// images, and groups of those at a scale and offset), `None` otherwise.
///
/// With `own_clip`, the box is of what shows of it: the clip of
/// the element itself (the page part's, which `clip_to_page` puts on an item
/// that crosses it) cuts the boxes of its children; a clip further down (a
/// cell's, a text blocked by its neighbour) never does.
fn box_of(element: &PositionedElement, own_clip: bool) -> Option<oxoffice_layout::Rect> {
    use oxoffice_layout::Rect;
    match element {
        PositionedElement::FilledRect { rect, .. } | PositionedElement::Image { rect, .. } => {
            Some(*rect)
        }
        PositionedElement::Text(run) => {
            let width: f64 = run.advances.iter().sum();
            Some(Rect {
                x: run.origin.x,
                y: run.origin.y - run.font_size,
                width,
                height: run.font_size * 1.3,
            })
        }
        PositionedElement::MultilingualText(run) => {
            let width: f64 = run.x_advances.iter().sum();
            Some(Rect {
                x: run.origin.x,
                y: run.origin.y - run.font_size,
                width,
                height: run.font_size * 1.3,
            })
        }
        PositionedElement::Line { start, end, .. } => Some(Rect {
            x: start.x.min(end.x),
            y: start.y.min(end.y),
            width: (start.x - end.x).abs(),
            height: (start.y - end.y).abs(),
        }),
        PositionedElement::Group(group) => {
            let t = group.transform;
            if t.b != 0.0 || t.c != 0.0 {
                return None;
            }
            let (mut x0, mut y0, mut x1, mut y1) = (
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            );
            let clip = group
                .clip
                .as_ref()
                .and_then(oxoffice_layout::Path::bounds)
                .filter(|_| own_clip);
            for child in &group.children {
                let mut r = box_of(child, false)?;
                // What the page part's clip hides is not on the page: a line
                // wider than the part is judged by the piece that shows. A child
                // the clip hides altogether keeps its own box (the text is
                // there, in the page's content, and is left out when it crosses
                // the edge).
                if let Some(c) = clip {
                    let (left, top) = (r.x.max(c.x), r.y.max(c.y));
                    let right = (r.x + r.width).min(c.x + c.width);
                    let bottom = (r.y + r.height).min(c.y + c.height);
                    if left < right && top < bottom {
                        r = Rect {
                            x: left,
                            y: top,
                            width: right - left,
                            height: bottom - top,
                        };
                    }
                }
                x0 = x0.min(r.x);
                y0 = y0.min(r.y);
                x1 = x1.max(r.x + r.width);
                y1 = y1.max(r.y + r.height);
            }
            (x0 <= x1).then_some(Rect {
                x: t.a * x0 + t.e,
                y: t.d * y0 + t.f,
                width: t.a * (x1 - x0),
                height: t.d * (y1 - y0),
            })
        }
        _ => None,
    }
}

/// Whether an element holds text.
fn has_text(element: &PositionedElement) -> bool {
    match element {
        PositionedElement::Text(_) | PositionedElement::MultilingualText(_) => true,
        PositionedElement::Group(group) => group.children.iter().any(has_text),
        _ => false,
    }
}

/// Whether the page leaves an element out: Excel draws a rule or a fill that
/// reaches onto the page cut at its edge, and a text only when the whole
/// line lies on it (`render-pages`, the papers larger than the first sheet's).
/// A text the page part's clip cuts is judged by the piece that shows: a line
/// wider than the part is drawn, cut at the part's edge. A text cut by a clip
/// of its own (a neighbour's cell) is judged whole.
fn cut_off(element: &PositionedElement, window: oxoffice_layout::Rect) -> bool {
    let Some(r) = box_of(element, true) else {
        return false;
    };
    let wholly_out = r.x > window.x + window.width
        || r.x + r.width < window.x
        || r.y > window.y + window.height
        || r.y + r.height < window.y;
    if has_text(element) {
        let slack = 0.3 * r.height;
        wholly_out
            || r.x < window.x
            || r.x + r.width > window.x + window.width
            || r.y + slack < window.y
            || r.y + r.height - slack > window.y + window.height
    } else {
        wholly_out
    }
}

/// A sheet whose pages are cut, before any of them is drawn: the decorators
/// of every page need the number of pages of the whole render.
struct Prepared<'a> {
    position: usize,
    sheet: &'a SheetInput,
    geometry: SheetGeometry,
    merges: Vec<CellRange>,
    plans: Vec<PagePlan>,
    /// The pages that list the sheet's notes after its own
    /// (`cellComments="atEnd"`), as the elements of each.
    notes: Vec<Vec<PositionedElement>>,
    /// The sheet's own paper: what its pages are laid out on.
    page: PageBox,
    /// The size of its PDF pages: Excel's export gives every page the paper
    /// of the first sheet printed, turned as the sheet itself is, and lays the
    /// sheet's own paper on it from the bottom-left corner.
    frame: (f64, f64),
}

/// A page's elements on the export's paper: the sheet's own paper goes on it
/// from the bottom-left corner, cut at the edge of the frame.
fn on_frame(
    elements: Vec<PositionedElement>,
    frame: (f64, f64),
    page: &PageBox,
) -> Vec<PositionedElement> {
    if frame == (page.width, page.height) {
        return elements;
    }
    let dy = frame.1 - page.height;
    let window = oxoffice_layout::Rect {
        x: 0.0,
        y: -dy,
        width: frame.0,
        height: frame.1,
    };
    vec![PositionedElement::Group(oxoffice_layout::GroupElement {
        transform: oxoffice_layout::Transform {
            f: dy,
            ..oxoffice_layout::Transform::IDENTITY
        },
        clip: Some(oxoffice_layout::Path::rect(window)),
        opacity: 1.0,
        effects: Vec::new(),
        children: elements,
    })]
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
    let normal = &*input.normal;
    let normal_name = normal.font.name.as_deref().unwrap_or("Calibri").to_owned();
    let normal_size = normal.font.size.unwrap_or(11.0);
    let mut metrics = Metrics::new(fonts).with_normal(&normal_name, normal_size);
    let digit = metrics.digit_width(&normal_name, normal_size);
    // The paper of the first sheet, upright: the export's PDF pages.
    let mut export_paper: Option<(f64, f64)> = None;
    let mut first_page_box: Option<PageBox> = None;
    let mut stale = 0;
    for overlay in &mut overlays {
        overlay.begin_workbook(input);
    }
    for source in &mut sources {
        source.begin_workbook(input);
    }
    let mut prepared: Vec<Prepared<'_>> = Vec::new();
    let mut total_pages = 0usize;
    for (position, sheet) in input.sheets.iter().enumerate() {
        let chartsheet = sheet.kind == SheetKind::Chartsheet;
        if chartsheet && !sheet.chosen {
            diagnostics.push(format!(
                "sheet {}: a chartsheet is not printed, as Excel's export of a workbook leaves it out (name it, CLI --sheet, to print it)",
                sheet.name
            ));
            continue;
        }
        let page = page_box(&sheet.page_setup, &sheet.name, &mut diagnostics);
        first_page_box.get_or_insert(page);
        let (merges, dropped) = kept_merges(&sheet.merges);
        if dropped > 0 {
            diagnostics.push(format!(
                "sheet {}: {dropped} overlapping merged ranges are left out",
                sheet.name
            ));
        }
        let columns = SheetGeometry::columns(sheet, digit);
        let rows = SheetGeometry::rows(
            sheet,
            &mut metrics,
            normal,
            &merges,
            &columns,
            digit,
            &mut fitters,
        );
        let geometry = SheetGeometry::new(columns, rows);
        let mut ranges = printed_ranges(sheet);
        // Without a print area the used range takes in the drawings too.
        if sheet.print_ranges.is_empty()
            && let Some(extent) = drawings::drawings_extent(sheet, &geometry)
        {
            let joined = match ranges.pop() {
                Some(used) => CellRange::new(
                    used.first,
                    CellRef::new(
                        used.last.row.max(extent.last.row),
                        used.last.column.max(extent.last.column),
                    ),
                ),
                None => extent,
            };
            ranges.push(joined);
        }
        // ... and the columns a text spills into: the sources that draw beyond
        // the cells say so once they know the sheet.
        if sheet.print_ranges.is_empty() && !chartsheet && !ranges.is_empty() {
            for overlay in &mut overlays {
                overlay.begin_sheet(sheet, &geometry);
            }
            let view = SheetView::new(sheet, &geometry, &merges, normal, &overlays);
            let mut services = Services {
                metrics: &mut metrics,
                diagnostics: &mut diagnostics,
            };
            for source in &mut sources {
                if let Some(extent) = source.extent(&view, &mut services) {
                    for range in &mut ranges {
                        range.last.row = range.last.row.max(extent.last.row);
                        range.last.column = range.last.column.max(extent.last.column);
                    }
                }
            }
        }
        if chartsheet {
            ranges = vec![CellRange::new(CellRef::new(0, 0), CellRef::new(0, 0))];
        }
        // A sheet with no cell to print still prints its notes at the end:
        // they are all it holds.
        let notes_only = ranges.is_empty()
            && sheet.page_setup.cell_comments == CellComments::AtEnd
            && !sheet.notes.is_empty();
        if ranges.is_empty() && !notes_only {
            diagnostics.push(format!("sheet {} has nothing to print", sheet.name));
            continue;
        }
        let landscape = sheet.page_setup.orientation == Orientation::Landscape;
        let upright = if landscape {
            (page.height, page.width)
        } else {
            (page.width, page.height)
        };
        let paper = *export_paper.get_or_insert(upright);
        let frame = if landscape { (paper.1, paper.0) } else { paper };
        stale += sheet.cells.iter().filter(|cell| cell.stale).count();
        let sheet_pages: Vec<PagePlan> = if chartsheet {
            vec![PagePlan {
                parts: Vec::new(),
                scale: 1.0,
            }]
        } else {
            let view = SheetView::new(sheet, &geometry, &merges, normal, &[]);
            ranges
                .iter()
                .flat_map(|range| rule.cut(&view, range, &page))
                .collect()
        };
        let notes = match sheet.page_setup.cell_comments {
            CellComments::AtEnd if !chartsheet => {
                let printed: Vec<&NoteInput> = sheet
                    .notes
                    .iter()
                    .filter(|note| {
                        let cell = CellRef::new(note.row, note.column);
                        notes_only || ranges.iter().any(|range| range.contains(cell))
                    })
                    .collect();
                notes::pages(
                    &printed,
                    &page,
                    normal,
                    &mut metrics,
                    &mut diagnostics,
                    MAX_PAGES.saturating_sub(total_pages + sheet_pages.len()),
                )
            }
            CellComments::AsDisplayed if !chartsheet => {
                let shown = sheet
                    .notes
                    .iter()
                    .filter(|note| {
                        note.shown && {
                            let cell = CellRef::new(note.row, note.column);
                            ranges.iter().any(|range| range.contains(cell))
                        }
                    })
                    .count();
                if shown > 0 {
                    diagnostics.push(format!(
                        "sheet {}: the page setup prints notes as displayed and {shown} shown {} not drawn",
                        sheet.name,
                        if shown == 1 { "note is" } else { "notes are" }
                    ));
                }
                Vec::new()
            }
            _ => Vec::new(),
        };
        total_pages += sheet_pages.len() + notes.len();
        if total_pages > MAX_PAGES {
            return Err(error(format!(
                "more than {MAX_PAGES} pages to print: render fewer sheets (CLI --sheet) or set a print area"
            )));
        }
        prepared.push(Prepared {
            position,
            sheet,
            geometry,
            merges,
            plans: sheet_pages,
            notes,
            page,
            frame,
        });
    }
    for Prepared {
        position,
        sheet,
        geometry,
        merges,
        plans: sheet_pages,
        notes,
        page,
        frame,
    } in &prepared
    {
        let (position, page, frame) = (*position, *page, *frame);
        if sheet.kind == SheetKind::Chartsheet {
            // A chartsheet is its chart over the printable page.
            outlines.push(OutlineEntry {
                title: sheet.name.clone(),
                level: 1,
                page_index: pages.len(),
                y_position: 0.0,
            });
            let mut services = Services {
                metrics: &mut metrics,
                diagnostics: &mut diagnostics,
            };
            let elements = drawings::chartsheet_elements(sheet, &page, input, &mut services);
            pages.push(Arc::new(PageFrame::new(
                pages.len() + 1,
                frame.0,
                frame.1,
                elements,
            )));
            continue;
        }
        for overlay in &mut overlays {
            overlay.begin_sheet(sheet, geometry);
        }
        let view = SheetView::new(sheet, geometry, merges, normal, &overlays);
        {
            let mut services = Services {
                metrics: &mut metrics,
                diagnostics: &mut diagnostics,
            };
            for source in &mut sources {
                source.begin_sheet(&view, &mut services);
            }
        }
        outlines.push(OutlineEntry {
            title: sheet.name.clone(),
            level: 1,
            page_index: pages.len(),
            y_position: 0.0,
        });
        let pages_in_sheet = sheet_pages.len() + notes.len();
        for (page_in_sheet, plan) in sheet_pages.iter().enumerate() {
            let region = PageRegion {
                parts: plan
                    .parts
                    .iter()
                    .map(|part| {
                        let cells = part.cells;
                        let (x, y) = (geometry.x(cells.first.column), geometry.y(cells.first.row));
                        let (width, height) = (
                            geometry.x(cells.last.column + 1) - x,
                            geometry.y(cells.last.row + 1) - y,
                        );
                        let (width, height) = match part.limit {
                            Some((w, h)) => (width.min(w), height.min(h)),
                            None => (width, height),
                        };
                        let clip = oxoffice_layout::Rect {
                            x: x - 2.0,
                            y: y - 2.0,
                            width: width + 5.0,
                            height: height + 5.0,
                        };
                        if sheet.right_to_left {
                            // Column A on the right: the block goes where the
                            // page's middle mirrors it, and its sheet x runs
                            // from `-x`.
                            let middle = page.left + page.printable_width / 2.0;
                            let left = 2.0 * middle - part.origin.0 - plan.scale * width;
                            return PagePart {
                                cells,
                                clip: oxoffice_layout::Rect {
                                    x: -(clip.x + clip.width),
                                    ..clip
                                },
                                offset: (
                                    left + plan.scale * (x + width),
                                    part.origin.1 - plan.scale * y,
                                ),
                            };
                        }
                        PagePart {
                            cells,
                            clip,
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
            // What a source gives for a block is placed in that block only: an
            // item that spans two blocks (a picture over the print titles and
            // the rows after them) is asked for by each and is not drawn twice.
            let block_regions: Vec<PageRegion> = region
                .parts
                .iter()
                .map(|part| PageRegion {
                    parts: vec![part.clone()],
                    scale: region.scale,
                })
                .collect();
            for source in &mut sources {
                for (part, block) in plan.parts.iter().zip(&block_regions) {
                    if part.repeated && !source.draws_repeated_blocks() {
                        continue;
                    }
                    items.clear();
                    source.items(&view, &mut services, &part.cells, &mut items);
                    if sheet.right_to_left {
                        items.iter_mut().for_each(items::mirrored);
                    }
                    elements.extend(items.iter().flat_map(|item| clip_to_page(item, block)));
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
                total_pages,
                workbook: input,
            };
            for decorator in &mut decorators {
                decorator.decorate(&info, &mut services, &mut elements);
            }
            // The sheet's paper on the export's page: from the bottom-left
            // corner. Excel's page holds only what lies on it: a rule or a fill
            // reaching past the edge is cut there, a text only whole.
            let dy = frame.1 - page.height;
            let window = oxoffice_layout::Rect {
                x: 0.0,
                y: -dy,
                width: frame.0,
                height: frame.1,
            };
            let cropped = frame != (page.width, page.height)
                || plan.parts.iter().any(|part| {
                    part.limit.is_some_and(|(w, h)| {
                        let c = part.cells;
                        geometry.x(c.last.column + 1) - geometry.x(c.first.column) > w
                            || geometry.y(c.last.row + 1) - geometry.y(c.first.row) > h
                    })
                });
            let elements: Vec<PositionedElement> = if cropped {
                elements
                    .into_iter()
                    // Excel's rule that a text is drawn whole or not at all is
                    // read from left to right sheets: on a mirrored one a text
                    // is never left out, it is cut at the page's edge.
                    .filter(|element| {
                        !cut_off(element, window) || (sheet.right_to_left && has_text(element))
                    })
                    .collect()
            } else {
                elements
            };
            let elements = on_frame(elements, frame, &page);
            pages.push(Arc::new(PageFrame::new(
                pages.len() + 1,
                frame.0,
                frame.1,
                elements,
            )));
        }
        // The notes after the sheet's own pages: a page with no block, the
        // sheet's header and footer over its text, numbered on in the export.
        for (at, notes_page) in notes.iter().enumerate() {
            let plan = PagePlan {
                parts: Vec::new(),
                scale: 1.0,
            };
            let region = PageRegion {
                parts: Vec::new(),
                scale: 1.0,
            };
            let mut services = Services {
                metrics: &mut metrics,
                diagnostics: &mut diagnostics,
            };
            let mut elements = notes_page.clone();
            let info = PageInfo {
                sheet: position,
                sheet_name: &sheet.name,
                number: pages.len() + 1,
                page_in_sheet: sheet_pages.len() + at,
                pages_in_sheet,
                page,
                plan: &plan,
                region: &region,
                view: &view,
                total_pages,
                workbook: input,
            };
            for decorator in &mut decorators {
                decorator.decorate(&info, &mut services, &mut elements);
            }
            let window = oxoffice_layout::Rect {
                x: 0.0,
                y: page.height - frame.1,
                width: frame.0,
                height: frame.1,
            };
            if frame != (page.width, page.height) {
                elements.retain(|element| !cut_off(element, window));
            }
            let elements = on_frame(elements, frame, &page);
            pages.push(Arc::new(PageFrame::new(
                pages.len() + 1,
                frame.0,
                frame.1,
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
                            limit: None,
                            repeated: false,
                        },
                        PlanPart {
                            cells: at(2),
                            origin: (10.0, 100.0),
                            limit: None,
                            repeated: false,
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
                _: &FitContext<'_>,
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
            ..CellInput::default()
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

    /// A fitter reads the width of its cell's columns (the whole merged range
    /// for a merge) and the merges, and a row that stores a height without
    /// `customHeight` takes the fitter's answer over the stored one, wrapped
    /// text or not.
    #[test]
    fn a_row_fitter_reads_the_columns_and_overrides_a_stored_height_that_is_not_custom() {
        struct Width;
        impl RowFitter for Width {
            fn fit(
                &mut self,
                context: &FitContext<'_>,
                _: &mut Metrics<'_>,
                cells: &[&CellInput],
            ) -> Option<f64> {
                let cell = cells.first()?;
                assert_eq!(context.digit_width, 6.0);
                Some(if context.is_merged(cell.row, cell.column) {
                    context.cell_width(cell.row, cell.column)
                } else {
                    context.cell_width(cell.row, cell.column) / 2.0
                })
            }
        }
        let cell = |row: u32| {
            let mut style = blank_style();
            style.alignment.wrap_text = true;
            CellInput {
                row,
                column: 0,
                text: "x".to_owned(),
                kind: ValueKind::Text,
                style: Arc::new(style),
                ..CellInput::default()
            }
        };
        let row = |row: u32, custom_height: bool| crate::input::RowRecord {
            row,
            height: Some(30.0),
            custom_height,
            ..Default::default()
        };
        let sheet = SheetInput {
            name: "S".to_owned(),
            cells: vec![cell(0), cell(1), cell(2)],
            rows: vec![row(0, false), row(1, true), row(2, false)],
            columns: vec![crate::input::ColumnRecord {
                first: 0,
                last: 1,
                width: Some(10.0),
                ..Default::default()
            }],
            merges: vec![CellRange::parse("A3:B3").unwrap()],
            ..SheetInput::default()
        };
        let mut fonts = FontManager::new_deterministic().unwrap();
        let mut metrics = Metrics::new(&mut fonts);
        let columns = SheetGeometry::columns(&sheet, 6.0);
        let (merges, _) = kept_merges(&sheet.merges);
        let mut fitters: Vec<Box<dyn RowFitter>> = vec![Box::new(Width)];
        let rows = SheetGeometry::rows(
            &sheet,
            &mut metrics,
            &blank_style(),
            &merges,
            &columns,
            6.0,
            &mut fitters,
        );
        let width = columns.size(0);
        // Row 1: not custom, takes the fitter's half width over the stored 30.
        // Row 2: custom, keeps what it stores (30 -> 28 on the Mac).
        // Row 3: a merge across two columns is as wide as both.
        assert_eq!(
            (rows.size(0), rows.size(1), rows.size(2)),
            (width / 2.0, 28.0, 2.0 * width)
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
        setup.orientation = Orientation::Portrait;
        assert_eq!(page_box(&setup, "S", &mut diagnostics).width, 612.0);
        assert_eq!(diagnostics.len(), 1);
        // A custom paper (`paperWidth`, `paperHeight`) is read first.
        setup.paper_width = Some("200mm".into());
        setup.paper_height = Some("300mm".into());
        let custom = page_box(&setup, "S", &mut diagnostics);
        assert!((custom.width - 566.93).abs() < 0.01 && (custom.height - 850.39).abs() < 0.01);
        assert_eq!(diagnostics.len(), 1);
    }
}
