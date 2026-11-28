//! The pages of a printed range: automatic and manual breaks, scale and fit,
//! print titles, the order the pages follow each other, headings and
//! centring. This is piece 4's [`BreakRule`], registered in place of
//! `SimpleBreaks` (`registry.rs`).
//!
//! What it knows of Excel's export comes from its PDFs (`render-pages`,
//! `budget`): a scale shrinks every size, so breaks fall by the scaled
//! sizes; a fit takes the largest whole percent that holds the range in the
//! pages asked for; manual breaks hold on an axis whose fit is automatic
//! (`fitToHeight="0"`); print titles are printed on every page that starts
//! after them and take the room they need; the block of a centred page sits
//! in the middle of the printable area, its last gridline's pixel included.
//! Rules the PDFs do not settle are marked *proposed* with their question.

use oxoffice_xlsx_oxml::page_setup::{PageOrder, PageSetup};
use oxoffice_xlsx_oxml::reference::{MAX_COLUMNS, MAX_ROWS, parse_column_span, parse_row_span};
use oxoffice_xlsx_oxml::{CellRange, CellRef};

use crate::paginate::{BreakRule, MAX_PAGES, PageBox, PagePlan, PlanPart};
use crate::view::SheetView;

/// The rows and the columns a sheet repeats on every page (`Print_Titles`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Titles {
    /// First and last row, 0-based.
    pub rows: Option<(u32, u32)>,
    /// First and last column, 0-based.
    pub columns: Option<(u32, u32)>,
}

/// The parts of a defined name's reference, split at the commas that are not
/// inside quotes, each without its sheet name.
fn reference_parts(text: &str) -> Vec<String> {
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
        .map(|part| {
            match part.rfind('!') {
                Some(at) => &part[at + 1..],
                None => part,
            }
            .trim()
            .replace('$', "")
        })
        .collect()
}

/// The rows and columns of a `Print_Titles` reference (`Budget!$1:$2`,
/// `Budget!$A:$B,Budget!$1:$1`).
pub fn print_titles(text: &str) -> Titles {
    let mut titles = Titles::default();
    for part in reference_parts(text) {
        if let Some((first, last)) = parse_row_span(&part) {
            titles.rows = Some((first, last.min(MAX_ROWS - 1)));
        } else if let Some((first, last)) = parse_column_span(&part) {
            titles.columns = Some((first, last.min(MAX_COLUMNS - 1)));
        }
    }
    titles
}

/// The size of the row and column headings of a sheet that prints them, in
/// points: the width holds the digits of the last row number, the height is
/// a row's (proposed, Q30: 23 for two digits is what the export shows).
pub fn heading_size(setup: &PageSetup, last_row: u32, row_height: f64) -> (f64, f64) {
    if !setup.headings {
        return (0.0, 0.0);
    }
    let digits = (last_row + 1).to_string().len() as f64;
    (6.0 * digits + 11.0, row_height)
}

/// The headings of a sheet, from the rows it prints: the same on every page.
pub(crate) fn headings_of(sheet: &SheetView<'_>, first_row: u32) -> (f64, f64) {
    // The last row of the print area, or of the cells when it runs to the end
    // of the sheet or there is none: a heading column is as wide as the digits
    // of the last row printed, filled or not.
    let cells_last = sheet.input.cells.last().map_or(first_row, |cell| cell.row);
    let last_row = sheet
        .input
        .print_ranges
        .iter()
        .map(|range| {
            if range.last.row >= MAX_ROWS - 1 {
                cells_last
            } else {
                range.last.row
            }
        })
        .max()
        .unwrap_or(cells_last);
    let row = sheet.geometry.row_height(first_row).max(14.0);
    heading_size(&sheet.input.page_setup, last_row, row)
}

/// One band of an axis: its first and last unit, and whether the print
/// titles of that axis are repeated before it.
type Band = (u32, u32, bool);

/// The last unit of a band that starts at `first` and fits `room` points, at
/// least `first` itself: the unit whose start is past the room (less the
/// pixel of the last gridline) begins the next band.
fn band_end(
    unit_at: impl Fn(f64) -> Option<u32>,
    start: impl Fn(u32) -> f64,
    first: u32,
    last: u32,
    room: f64,
    scale: f64,
) -> u32 {
    // Excel rounds the scaled extent to whole points: 52 rows of 13.16 points
    // (684.3) fit a 684-point page, `render-pages` "Fit 3 wide". The pixel of
    // the last gridline is one of them at 100 %.
    let paper = (room * scale).round() - GRIDLINE_PIXEL * scale.min(1.0).floor();
    let limit = start(first) + (paper + 0.5) / scale;
    let end = match unit_at(limit) {
        Some(unit) if unit > first => unit - 1,
        Some(_) => first,
        None => last,
    };
    end.clamp(first, last)
}

/// What the last gridline of a band takes of the room at 100 %, in points.
const GRIDLINE_PIXEL: f64 = 1.0;

/// How an axis is cut: its units' positions and the breaks that hold.
struct Axis<'a> {
    start: &'a dyn Fn(u32) -> f64,
    unit_at: &'a dyn Fn(f64) -> Option<u32>,
    first: u32,
    last: u32,
    /// Where the printable room is, in sheet points, and what the titles take.
    room: f64,
    scale: f64,
    titles: Option<(u32, u32)>,
    /// The first unit of each page a manual break begins, ascending.
    manual: Vec<u32>,
}

impl Axis<'_> {
    fn title_size(&self) -> f64 {
        self.titles
            .map_or(0.0, |(a, b)| (self.start)(b + 1) - (self.start)(a))
    }

    /// The bands from `first` to `last`; at most `cap` of them.
    fn bands(&self, cap: usize) -> Vec<Band> {
        let mut bands: Vec<Band> = Vec::new();
        let mut at = self.first;
        while at <= self.last && bands.len() < cap {
            let repeat = self.titles.is_some_and(|(_, last)| at > last);
            let room = self.room - if repeat { self.title_size() } else { 0.0 };
            let mut end = band_end(self.unit_at, self.start, at, self.last, room, self.scale);
            if let Some(manual) = self.manual.iter().find(|m| **m > at && **m <= end) {
                end = *manual - 1;
            }
            bands.push((at, end, repeat));
            at = end + 1;
        }
        bands
    }
}

/// How many bands a fit counts at the scale `s` along one axis: a single
/// page is the plain ratio; several are counted by whole units, each column
/// rounded up to a whole point with its gridline (proposed, Q23: the export
/// fits `render-pages` 2 wide to 65 % and 3 wide to 94 %, not the 67 % and
/// 96 % an exact count gives).
fn pages_at(
    axis: &Axis<'_>,
    printable: f64,
    s: f64,
    pages: u32,
    quantised: bool,
    heading: f64,
) -> bool {
    let total = (axis.start)(axis.last + 1) - (axis.start)(axis.first);
    if pages == 1 {
        return (total + heading) * s <= printable + 1e-9;
    }
    let room = printable / s - heading;
    if !quantised {
        let scaled = Axis {
            room,
            scale: s,
            manual: Vec::new(),
            ..*axis
        };
        return scaled.bands(pages as usize + 1).len() <= pages as usize;
    }
    // Columns: a unit costs its scaled width rounded up, plus one. The title
    // columns are printed again on every page that starts after them.
    let capacity = printable - heading * s;
    let cost_of = |unit: u32| {
        let width = (axis.start)(unit + 1) - (axis.start)(unit);
        if width <= 0.0 {
            0.0
        } else {
            (width * s).ceil() + 1.0
        }
    };
    let title_cost: f64 = axis.titles.map_or(0.0, |(a, b)| (a..=b).map(cost_of).sum());
    let (mut pages_used, mut filled) = (1u32, 0.0);
    for unit in axis.first..=axis.last {
        let cost = cost_of(unit);
        if cost == 0.0 {
            continue;
        }
        if filled > 0.0 && filled + cost > capacity {
            pages_used += 1;
            if pages_used > pages {
                return false;
            }
            let repeats = axis.titles.is_some_and(|(_, last)| unit > last);
            filled = if repeats { title_cost } else { 0.0 };
        }
        filled += cost;
    }
    true
}

/// The scale of a sheet fitted to pages: the largest whole percent, 100 at
/// most, that holds the range in `fitToWidth` x `fitToHeight` pages (0 is as
/// many as it needs).
fn fit_scale(
    columns: &Axis<'_>,
    rows: &Axis<'_>,
    page: &PageBox,
    setup: &PageSetup,
    heading: (f64, f64),
) -> f64 {
    let (wide, tall) = (setup.fit_to_width, setup.fit_to_height);
    if wide == 0 && tall == 0 {
        return 1.0;
    }
    for percent in (10..=100u32).rev() {
        let s = f64::from(percent) / 100.0;
        let across =
            wide == 0 || pages_at(columns, page.printable_width, s, wide, wide > 1, heading.0);
        let down = tall == 0 || pages_at(rows, page.printable_height, s, tall, false, heading.1);
        if across && down {
            return s;
        }
    }
    0.1
}

/// The scale a sheet prints at, as a fraction.
pub fn scale_of(setup: &PageSetup) -> f64 {
    if setup.scale == 0 {
        1.0
    } else {
        f64::from(setup.scale.clamp(10, 400)) / 100.0
    }
}

/// Manual breaks as the index of the first unit of the page each begins,
/// ascending. Non-manual breaks are Excel's own and are ignored.
fn manual_breaks(breaks: &[oxoffice_xlsx_oxml::page_setup::PageBreak], last: u32) -> Vec<u32> {
    let mut starts: Vec<u32> = breaks
        .iter()
        .filter(|brk| brk.manual && brk.id > 0 && brk.id <= last)
        .map(|brk| brk.id)
        .collect();
    starts.sort_unstable();
    starts.dedup();
    starts
}

/// Cuts a printed range into pages as Excel does.
pub struct PageBreaks;

impl BreakRule for PageBreaks {
    fn cut(&self, sheet: &SheetView<'_>, range: &CellRange, page: &PageBox) -> Vec<PagePlan> {
        let setup = &sheet.input.page_setup;
        let g = sheet.geometry;
        let titles = setup
            .print_titles
            .as_deref()
            .map(print_titles)
            .unwrap_or_default();
        let heading = headings_of(sheet, range.first.row);
        let start_x = |c: u32| g.x(c);
        let start_y = |r: u32| g.y(r);
        let at_x = |x: f64| g.column_at(x);
        let at_y = |y: f64| g.row_at(y);
        let column_axis =
            |room: f64, scale: f64, manual: Vec<u32>, titles: Option<(u32, u32)>| Axis {
                start: &start_x,
                unit_at: &at_x,
                first: range.first.column,
                last: range.last.column,
                room,
                scale,
                titles,
                manual,
            };
        let row_axis = |room: f64, scale: f64, manual: Vec<u32>, titles: Option<(u32, u32)>| Axis {
            start: &start_y,
            unit_at: &at_y,
            first: range.first.row,
            last: range.last.row,
            room,
            scale,
            titles,
            manual,
        };
        let scale = if setup.fit_to_page {
            fit_scale(
                &column_axis(0.0, 1.0, Vec::new(), titles.columns),
                &row_axis(0.0, 1.0, Vec::new(), titles.rows),
                page,
                setup,
                heading,
            )
        } else {
            scale_of(setup)
        };
        let room_w = page.printable_width / scale - heading.0;
        let room_h = page.printable_height / scale - heading.1;
        // Manual breaks hold on an axis whose fit is automatic.
        let breaks_hold = |pages: u32| !setup.fit_to_page || pages == 0;
        let column_breaks = if breaks_hold(setup.fit_to_width) {
            manual_breaks(&setup.column_breaks, range.last.column)
        } else {
            Vec::new()
        };
        let row_breaks = if breaks_hold(setup.fit_to_height) {
            manual_breaks(&setup.row_breaks, range.last.row)
        } else {
            Vec::new()
        };
        let column_bands =
            column_axis(room_w, scale, column_breaks, titles.columns).bands(MAX_COLUMNS as usize);
        let row_bands = row_axis(room_h, scale, row_breaks, titles.rows).bands(MAX_PAGES + 1);
        if row_bands.len() * column_bands.len() > MAX_PAGES {
            // The caller refuses past the cap; keep the work bounded.
            let keep = (MAX_PAGES / column_bands.len().max(1)).max(1) + 1;
            return self.assemble(
                setup,
                page,
                &titles,
                scale,
                heading,
                g,
                (room_w, room_h),
                &column_bands,
                &row_bands[..keep.min(row_bands.len())],
            );
        }
        self.assemble(
            setup,
            page,
            &titles,
            scale,
            heading,
            g,
            (room_w, room_h),
            &column_bands,
            &row_bands,
        )
    }
}

impl PageBreaks {
    #[allow(clippy::too_many_arguments)]
    fn assemble(
        &self,
        setup: &PageSetup,
        page: &PageBox,
        titles: &Titles,
        scale: f64,
        heading: (f64, f64),
        g: &crate::geometry::SheetGeometry,
        room: (f64, f64),
        column_bands: &[Band],
        row_bands: &[Band],
    ) -> Vec<PagePlan> {
        let block =
            |first: u32, last: u32, start: &dyn Fn(u32) -> f64| start(last + 1) - start(first);
        let plan_of = |(c0, c1, repeat_columns): Band, (r0, r1, repeat_rows): Band| {
            let body = CellRange::new(CellRef::new(r0, c0), CellRef::new(r1, c1));
            let title_rows = titles
                .rows
                .filter(|_| repeat_rows)
                .map(|(a, b)| (a, b, block(a, b, &|r| g.y(r))));
            let title_columns = titles
                .columns
                .filter(|_| repeat_columns)
                .map(|(a, b)| (a, b, block(a, b, &|c| g.x(c))));
            let width = block(c0, c1, &|c| g.x(c)) + title_columns.map_or(0.0, |t| t.2) + heading.0;
            let height = block(r0, r1, &|r| g.y(r)) + title_rows.map_or(0.0, |t| t.2) + heading.1;
            // Excel places a page in the units of the sheet: a centred block
            // starts at the whole unit nearest the middle (its last gridline's
            // pixel, and one more, kept out), and the top margin of a shrunk
            // page is a whole number of units (`budget`: 62 units of 0.86 at
            // the 54 points of 0.75 inch). Proposed rule, Q28.
            let mut left = page.left;
            let mut top = if scale < 1.0 {
                (page.top.floor() / scale).floor() * scale
            } else {
                page.top
            };
            if setup.horizontal_centered {
                let units = left / scale + (page.printable_width / scale - width - 2.0) / 2.0;
                left = if scale != 1.0 {
                    units.round() * scale
                } else {
                    units.floor()
                };
            }
            if setup.vertical_centered {
                let units = top / scale + (page.printable_height / scale - height - 2.0) / 2.0;
                top = if scale == 1.0 {
                    units.floor()
                } else {
                    units.round() * scale
                };
            }
            let body_x = left + (heading.0 + title_columns.map_or(0.0, |t| t.2)) * scale;
            let body_y = top + (heading.1 + title_rows.map_or(0.0, |t| t.2)) * scale;
            let limit = Some(room);
            let mut parts = Vec::new();
            if let (Some(rows), Some(columns)) = (title_rows, title_columns) {
                parts.push(PlanPart {
                    cells: CellRange::new(
                        CellRef::new(rows.0, columns.0),
                        CellRef::new(rows.1, columns.1),
                    ),
                    origin: (left + heading.0 * scale, top + heading.1 * scale),
                    limit,
                    repeated: true,
                });
            }
            if let Some(rows) = title_rows {
                parts.push(PlanPart {
                    cells: CellRange::new(CellRef::new(rows.0, c0), CellRef::new(rows.1, c1)),
                    origin: (body_x, top + heading.1 * scale),
                    limit,
                    repeated: true,
                });
            }
            if let Some(columns) = title_columns {
                parts.push(PlanPart {
                    cells: CellRange::new(CellRef::new(r0, columns.0), CellRef::new(r1, columns.1)),
                    origin: (left + heading.0 * scale, body_y),
                    limit,
                    repeated: true,
                });
            }
            parts.push(PlanPart {
                cells: body,
                origin: (body_x, body_y),
                limit,
                repeated: false,
            });
            PagePlan { parts, scale }
        };
        let mut pages = Vec::new();
        match setup.page_order {
            PageOrder::DownThenOver => {
                for column in column_bands {
                    for row in row_bands {
                        pages.push(plan_of(*column, *row));
                    }
                }
            }
            PageOrder::OverThenDown => {
                for row in row_bands {
                    for column in column_bands {
                        pages.push(plan_of(*column, *row));
                    }
                }
            }
        }
        pages
    }
}

/// A lower bound of the pages of a rectangle of `width` by `height` points at
/// `scale`: what is printed over what a page holds, at least one.
pub fn pages_bound(width: f64, height: f64, page: &PageBox, scale: f64) -> usize {
    let across = (width * scale / page.printable_width).ceil().max(1.0);
    let down = (height * scale / page.printable_height).ceil().max(1.0);
    (across * down) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Runs, SheetGeometry};
    use crate::input::SheetInput;
    use oxoffice_xlsx_oxml::page_setup::PageBreak;
    use oxoffice_xlsx_oxml::resolved_style::ResolvedStyle;

    fn letter() -> PageBox {
        PageBox {
            width: 612.0,
            height: 792.0,
            left: 50.0,
            top: 54.0,
            printable_width: 512.0,
            printable_height: 684.0,
        }
    }

    /// The plans of `range` on a sheet of columns of 76 points and rows of 14,
    /// with `edit` changing the sheet's input (its page setup, its cells).
    fn plans(range: &str, edit: impl Fn(&mut SheetInput)) -> Vec<PagePlan> {
        let mut input = SheetInput {
            name: "S".into(),
            ..SheetInput::default()
        };
        edit(&mut input);
        let geometry = SheetGeometry::new(
            Runs::new(MAX_COLUMNS, 76.0, &[]),
            Runs::new(MAX_ROWS, 14.0, &[]),
        );
        let normal = ResolvedStyle::default();
        let view = SheetView::new(&input, &geometry, &[], &normal, &[]);
        PageBreaks.cut(&view, &CellRange::parse(range).unwrap(), &letter())
    }

    /// The pages of `range` as their cells, a page's repeated titles after `+`.
    fn cut(columns: u32, rows: u32, range: &str, edit: impl Fn(&mut PageSetup)) -> Vec<String> {
        let _ = (columns, rows);
        plans(range, |input| edit(&mut input.page_setup))
            .iter()
            .map(|plan| {
                let body = plan.parts.last().unwrap().cells;
                let titles: Vec<String> = plan.parts[..plan.parts.len() - 1]
                    .iter()
                    .map(|part| part.cells.to_string())
                    .collect();
                if titles.is_empty() {
                    format!("{body}")
                } else {
                    format!("{body}+{}", titles.join("+"))
                }
            })
            .collect()
    }

    fn brk(id: u32) -> PageBreak {
        PageBreak {
            id,
            min: 0,
            max: 0,
            manual: true,
        }
    }

    #[test]
    fn automatic_breaks_fall_by_the_scaled_sizes_down_then_over() {
        // 16 columns of 76 and 150 rows of 14 on Letter: 6 columns by 48 rows
        // a page (`render-pages` "Automatic breaks" has 16 pages).
        let pages = cut(16, 150, "A1:P150", |_| {});
        assert_eq!(pages.len(), 3 * 4);
        assert_eq!(&pages[..4], ["A1:F48", "A49:F96", "A97:F144", "A145:F150"]);
        // 75 %: 8 columns by 65 rows; 150 %: 4 by 32; 200 %: 3 by 24.
        for (scale, first) in [(75, "A1:H65"), (150, "A1:D32"), (200, "A1:C24")] {
            assert_eq!(
                cut(12, 80, "A1:L80", |s| s.scale = scale)[0],
                first,
                "{scale} %"
            );
        }
        // Over then down walks the columns of a row of pages first.
        let over = cut(24, 120, "A1:X120", |s| {
            s.page_order = PageOrder::OverThenDown
        });
        assert_eq!(&over[..3], ["A1:F48", "G1:L48", "M1:R48"]);
    }

    #[test]
    fn manual_breaks_begin_pages_and_hold_unless_the_axis_is_fitted() {
        let set = |s: &mut PageSetup| {
            s.row_breaks = vec![brk(10), brk(25), brk(26)];
            s.column_breaks = vec![brk(3), brk(7)];
        };
        let pages = cut(12, 60, "A1:L60", set);
        assert_eq!(
            &pages[..4],
            ["A1:C10", "A11:C25", "A26:C26", "A27:C60"],
            "{pages:?}"
        );
        assert_eq!(pages.len(), 12);
        // Fitted to 1 page wide and as many tall as needed: row breaks hold,
        // column breaks do not.
        let fitted = cut(10, 40, "A1:J40", |s| {
            set(s);
            s.fit_to_page = true;
            s.fit_to_width = 1;
            s.fit_to_height = 0;
        });
        assert_eq!(fitted, ["A1:J10", "A11:J25", "A26:J26", "A27:J40"]);
        // A break that Excel made itself is not a page.
        let own = cut(3, 40, "A1:C40", |s| {
            s.row_breaks = vec![PageBreak {
                manual: false,
                ..brk(10)
            }]
        });
        assert_eq!(own, ["A1:C40"]);
    }

    #[test]
    fn print_titles_repeat_on_the_pages_after_them_and_take_their_room() {
        let rows = |s: &mut PageSetup| s.print_titles = Some("S!$1:$2".into());
        assert_eq!(
            cut(6, 120, "A1:F120", rows),
            ["A1:F48", "A49:F94+A1:F2", "A95:F120+A1:F2"]
        );
        // Titles in the middle appear only on the pages after them.
        let middle = |s: &mut PageSetup| s.print_titles = Some("S!$61:$62".into());
        assert_eq!(
            cut(6, 120, "A1:F120", middle),
            ["A1:F48", "A49:F96", "A97:F120+A61:F62"]
        );
        // Columns and rows together add a corner.
        let both = cut(12, 60, "A1:L60", |s| {
            s.print_titles = Some("S!$A:$A,S!$1:$1".into())
        });
        assert!(
            both.iter().any(|page| page.contains("+A1+G1:K1+A49:A60")),
            "{both:?}"
        );
    }

    #[test]
    fn a_fit_takes_the_largest_whole_percent_that_holds_the_range() {
        let scale_of_fit = |wide, tall, rows: u32, columns: u32| {
            let setup = PageSetup {
                fit_to_page: true,
                fit_to_width: wide,
                fit_to_height: tall,
                ..PageSetup::default()
            };
            let input = SheetInput {
                page_setup: setup,
                ..SheetInput::default()
            };
            let geometry = SheetGeometry::new(
                Runs::new(MAX_COLUMNS, 76.0, &[]),
                Runs::new(MAX_ROWS, 14.0, &[]),
            );
            let normal = ResolvedStyle::default();
            let view = SheetView::new(&input, &geometry, &[], &normal, &[]);
            let range = CellRange::new(CellRef::new(0, 0), CellRef::new(rows - 1, columns - 1));
            let plans = PageBreaks.cut(&view, &range, &letter());
            ((plans[0].scale * 100.0).round() as u32, plans.len())
        };
        // `render-pages`: 150 rows by 20 columns.
        assert_eq!(scale_of_fit(1, 1, 150, 20), (32, 1));
        assert_eq!(scale_of_fit(2, 3, 150, 20), (65, 4));
        assert_eq!(scale_of_fit(3, 0, 150, 20), (94, 9));
    }

    #[test]
    fn a_column_wider_than_the_page_is_one_page_cut_at_the_page() {
        let setup = PageSetup::default();
        let input = SheetInput {
            page_setup: setup,
            ..SheetInput::default()
        };
        let geometry = SheetGeometry::new(
            Runs::new(MAX_COLUMNS, 76.0, &[(1, 1, 900.0)]),
            Runs::new(MAX_ROWS, 14.0, &[]),
        );
        let normal = ResolvedStyle::default();
        let view = SheetView::new(&input, &geometry, &[], &normal, &[]);
        let plans = PageBreaks.cut(&view, &CellRange::parse("A1:C2").unwrap(), &letter());
        assert_eq!(plans.len(), 3);
        assert_eq!(plans[1].parts[0].limit.unwrap().0, 512.0);
    }

    #[test]
    fn a_centred_block_sits_in_the_middle_with_its_last_gridline() {
        let setup = |s: &mut PageSetup| {
            s.horizontal_centered = true;
            s.vertical_centered = true;
        };
        let mut page = PageSetup::default();
        setup(&mut page);
        let input = SheetInput {
            page_setup: page,
            ..SheetInput::default()
        };
        let geometry = SheetGeometry::new(
            Runs::new(MAX_COLUMNS, 76.0, &[]),
            Runs::new(MAX_ROWS, 14.0, &[]),
        );
        let normal = ResolvedStyle::default();
        let view = SheetView::new(&input, &geometry, &[], &normal, &[]);
        let plans = PageBreaks.cut(&view, &CellRange::parse("A1:D20").unwrap(), &letter());
        // `render-pages` "Centred": the first cell starts at (153, 255).
        assert_eq!(plans[0].parts[0].origin, (153.0, 255.0));
    }

    #[test]
    fn titles_read_rows_columns_or_both() {
        assert_eq!(
            print_titles("'Q1 data'!$A:$B,'Q1 data'!$3:$4"),
            Titles {
                rows: Some((2, 3)),
                columns: Some((0, 1))
            }
        );
        assert_eq!(print_titles("Budget!$3:$3").rows, Some((2, 2)));
    }

    #[test]
    fn a_fit_counts_the_room_the_print_titles_take() {
        // 150 rows 3 pages tall with rows 1 and 2 repeated: the pages that
        // follow the first hold two rows less, so the fit goes below the 97 %
        // that holds 150 rows without them.
        let fitted = |edit: fn(&mut PageSetup)| cut(6, 150, "A1:F150", edit);
        let tall = fitted(|s| {
            s.fit_to_page = true;
            s.fit_to_width = 1;
            s.fit_to_height = 3;
            s.print_titles = Some("S!$1:$2".into());
        });
        assert_eq!(tall.len(), 3, "{tall:?}");
        // Columns: 20 columns 2 pages wide with column A repeated.
        let wide = cut(20, 1, "A1:T1", |s| {
            s.fit_to_page = true;
            s.fit_to_width = 2;
            s.fit_to_height = 1;
            s.print_titles = Some("S!$A:$A".into());
        });
        assert_eq!(wide.len(), 2, "{wide:?}");
        // The same fit without titles is a larger scale.
        let scale = |titles: bool| {
            plans("A1:F150", |input| {
                input.page_setup.fit_to_page = true;
                input.page_setup.fit_to_width = 1;
                input.page_setup.fit_to_height = 3;
                if titles {
                    input.page_setup.print_titles = Some("S!$1:$2".into());
                }
            })[0]
                .scale
        };
        assert!(scale(true) < scale(false));
    }

    #[test]
    fn a_sheet_that_fits_is_not_shrunk_and_a_fit_of_nothing_is_no_fit() {
        let scale = |edit: fn(&mut PageSetup)| plans("A1:C3", |i| edit(&mut i.page_setup))[0].scale;
        assert_eq!(
            scale(|s| {
                s.fit_to_page = true;
            }),
            1.0
        );
        assert_eq!(
            scale(|s| {
                s.fit_to_page = true;
                s.fit_to_width = 0;
                s.fit_to_height = 0;
            }),
            1.0
        );
        // Over a big sheet too: both automatic leaves the scale at 100 %.
        let big = plans("A1:T150", |i| {
            i.page_setup.fit_to_page = true;
            i.page_setup.fit_to_width = 0;
            i.page_setup.fit_to_height = 0;
        });
        assert_eq!(big[0].scale, 1.0);
        assert_eq!(big.len(), 4 * 4);
    }

    #[test]
    fn rows_that_round_to_the_room_fit_and_the_scale_is_kept_between_10_and_400() {
        // 52 rows of 13.16 points are 684.3: they fit a 684-point page.
        let pages = cut(6, 150, "A1:F150", |s| s.scale = 94);
        assert_eq!(pages[0], "A1:F52");
        assert_eq!(
            scale_of(&PageSetup {
                scale: 5,
                ..PageSetup::default()
            }),
            0.1
        );
        assert_eq!(
            scale_of(&PageSetup {
                scale: 900,
                ..PageSetup::default()
            }),
            4.0
        );
        assert_eq!(
            scale_of(&PageSetup {
                scale: 0,
                ..PageSetup::default()
            }),
            1.0
        );
    }

    #[test]
    fn a_centred_block_at_a_scale_starts_at_the_whole_unit_nearest_the_middle() {
        // 20 rows at 50 %: 54 points are 108 units, the room is 1368 units,
        // the block 280 and its two last points: 108 + 543 units, 325.5 points.
        let plan = &plans("A1:D20", |i| {
            i.page_setup.vertical_centered = true;
            i.page_setup.scale = 50;
        })[0];
        assert_eq!(plan.parts[0].origin.1, 325.5);
    }

    #[test]
    fn headings_and_titles_both_push_the_body_down_and_the_heading_follows_the_last_row_printed() {
        let plans = plans("A1:C120", |i| {
            i.page_setup.headings = true;
            i.page_setup.print_titles = Some("S!$1:$2".into());
        });
        // The heading row (14) and the two title rows (28) sit over the body.
        let second = plans[1].parts.last().unwrap();
        assert_eq!(second.origin.1, 54.0 + 14.0 + 28.0);
        // The heading column is as wide as the digits of the last row of the
        // print area (3), though the cells end at row 3.
        let area = super::tests::plans("A1:C120", |i| {
            i.page_setup.headings = true;
            i.print_ranges = vec![CellRange::parse("A1:C120").unwrap()];
            i.cells = vec![crate::input::CellInput {
                row: 2,
                column: 0,
                ..Default::default()
            }];
        });
        assert_eq!(area[0].parts[0].origin.0, 50.0 + 29.0);
    }
}
