//! `SheetGeometry`: where each column and row of a sheet starts, in points
//! from the top-left of A1, and which column or row a point falls in.
//!
//! Widths and heights are runs of equal size, so a million rows cost their
//! runs; `x`, `y`, `column_at`, `row_at` and `anchor_rect` are logarithmic.
//! It is built in two phases because a row's height can depend on its text:
//! the columns first, then the rows once the cells are measured.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use oxoffice_layout::Rect;
use oxoffice_xlsx_oxml::CellRange;
use oxoffice_xlsx_oxml::reference::{MAX_COLUMNS, MAX_ROWS};
use oxoffice_xlsx_oxml::resolved_style::ResolvedStyle;

use crate::input::SheetInput;
#[cfg(test)]
use crate::input::{ColumnRecord, RowRecord, SheetFormat};
use crate::items::{FitContext, RowFitter};
use crate::metrics::Metrics;

/// The tallest a row is, in points.
pub const MAX_ROW_HEIGHT: f64 = 409.5;
/// The padding of a column, in pixels (ECMA-376 18.3.1.13).
const PADDING: f64 = 5.0;

/// A span of units (columns or rows) of one size.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    first: u32,
    count: u32,
    size: f64,
    /// Where the run starts, in points.
    start: f64,
}

/// The sizes of `count` units numbered from 0, as runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Runs {
    runs: Vec<Run>,
    count: u32,
}

impl Runs {
    /// `count` units of `default` size, with each `(first, last, size)` of
    /// `explicit` (sorted, not overlapping) in place of the default.
    pub fn new(count: u32, default: f64, explicit: &[(u32, u32, f64)]) -> Self {
        let mut runs: Vec<Run> = Vec::new();
        let mut start = 0.0;
        let mut push = |first: u32, last: u32, size: f64, runs: &mut Vec<Run>| {
            if first > last {
                return;
            }
            let units = last - first + 1;
            if let Some(previous) = runs.last_mut()
                && previous.size == size
                && previous.first + previous.count == first
            {
                previous.count += units;
            } else {
                runs.push(Run {
                    first,
                    count: units,
                    size,
                    start,
                });
            }
            start += f64::from(units) * size;
        };
        let mut next = 0;
        for &(first, last, size) in explicit {
            let first = first.max(next);
            if first >= count || last < first {
                continue;
            }
            let last = last.min(count - 1);
            if first > next {
                push(next, first - 1, default, &mut runs);
            }
            push(first, last, size, &mut runs);
            next = last + 1;
        }
        if next < count {
            push(next, count - 1, default, &mut runs);
        }
        Runs { runs, count }
    }

    /// Where unit `index` starts; past the last unit, where the last ends.
    pub fn start(&self, index: u32) -> f64 {
        let index = index.min(self.count);
        let at = self.runs.partition_point(|run| run.first <= index);
        match at.checked_sub(1).map(|at| &self.runs[at]) {
            Some(run) if index < run.first + run.count => {
                run.start + f64::from(index - run.first) * run.size
            }
            Some(run) => run.start + f64::from(run.count) * run.size,
            None => 0.0,
        }
    }

    /// The size of unit `index`, 0 past the last.
    pub fn size(&self, index: u32) -> f64 {
        let at = self.runs.partition_point(|run| run.first <= index);
        match at.checked_sub(1).map(|at| &self.runs[at]) {
            Some(run) if index < run.first + run.count => run.size,
            _ => 0.0,
        }
    }

    /// The unit that holds the point `position`: the last of those that
    /// start at or before it (a unit of size 0 holds nothing).
    pub fn unit_at(&self, position: f64) -> Option<u32> {
        if position < 0.0 {
            return None;
        }
        let at = self
            .runs
            .partition_point(|run| run.start <= position)
            .checked_sub(1)?;
        // Runs of size 0 start where the next run does: look forward past them.
        let mut at = at;
        while self.runs[at].size == 0.0 {
            at += 1;
            if at == self.runs.len() {
                return None;
            }
        }
        let run = &self.runs[at];
        let unit = ((position - run.start) / run.size).floor();
        (unit < f64::from(run.count)).then(|| run.first + unit as u32)
    }

    /// The end of the last unit, in points.
    pub fn total(&self) -> f64 {
        self.start(self.count)
    }
}

/// The columns and rows of a sheet in points.
#[derive(Clone, Debug)]
pub struct SheetGeometry {
    columns: Runs,
    rows: Runs,
}

/// The height Excel for Mac draws for a stored row height in points: the
/// height in pixels of a 96 dpi screen, times 0.7, whole.
pub fn mac_row_height(stored: f64) -> f64 {
    ((stored * 4.0 / 3.0).round() * 0.7).floor()
}

/// The pixels of a column from its stored width: `trunc(((256 w +
/// trunc(128 / mdw)) / 256) mdw)` (ECMA-376 18.3.1.13), a point each.
pub fn column_pixels(stored_width: f64, digit_width: f64) -> f64 {
    (((256.0 * stored_width + (128.0 / digit_width).trunc()) / 256.0) * digit_width).trunc()
}

impl SheetGeometry {
    /// A geometry from its two sets of runs.
    pub fn new(columns: Runs, rows: Runs) -> Self {
        SheetGeometry { columns, rows }
    }

    /// The columns of `sheet`, widths measured with the digit width `digit`.
    pub fn columns(sheet: &SheetInput, digit: f64) -> Runs {
        let default = match (
            sheet.format.default_column_width,
            sheet.format.base_column_width,
        ) {
            (Some(width), _) => column_pixels(width, digit),
            (None, base) => (f64::from(base.unwrap_or(8)) * digit + PADDING).trunc(),
        };
        let explicit: Vec<(u32, u32, f64)> = sheet
            .columns
            .iter()
            .map(|record| {
                let width = match record.width {
                    Some(width) if !record.hidden => column_pixels(width, digit),
                    Some(_) => 0.0,
                    None => default,
                };
                (
                    record.first,
                    record.last.min(MAX_COLUMNS - 1),
                    if record.hidden { 0.0 } else { width },
                )
            })
            .collect();
        Runs::new(MAX_COLUMNS, default, &explicit)
    }

    /// The rows of `sheet`: the height each row states, else the line height
    /// of the tallest text it holds, else that of the Normal font.
    pub fn rows(
        sheet: &SheetInput,
        metrics: &mut Metrics<'_>,
        normal: &ResolvedStyle,
        merges: &[CellRange],
        columns: &Runs,
        digit_width: f64,
        fitters: &mut [Box<dyn RowFitter>],
    ) -> Runs {
        let normal_name = normal.font.name.as_deref().unwrap_or("Calibri");
        let normal_size = normal.font.size.unwrap_or(11.0);
        let line = |metrics: &mut Metrics<'_>, style: &ResolvedStyle| {
            let name = style.font.name.as_deref().unwrap_or(normal_name);
            let size = style.font.size.unwrap_or(normal_size);
            if name.eq_ignore_ascii_case(normal_name) && size == normal_size {
                metrics.default_row(name, size)
            } else {
                metrics.line_height(name, size, style.font.bold, style.font.italic)
            }
        };
        // A row the sheet lists is as tall as the default; one it does not
        // list is too, unless `zeroHeight` hides the rows the file leaves out.
        // The default is the one the sheet states when `customHeight` says it
        // is its own; that flag decides nothing else (see below).
        let stated = sheet
            .format
            .default_row_height
            .filter(|_| sheet.format.custom_height)
            .map(|height| mac_row_height(height.clamp(0.0, MAX_ROW_HEIGHT)));
        let listed = stated.unwrap_or_else(|| metrics.default_row(normal_name, normal_size));
        let default = if sheet.format.zero_height {
            0.0
        } else {
            listed
        };
        // The tallest text of each row that has no height of its own.
        let mut tallest: BTreeMap<u32, f64> = BTreeMap::new();
        let mut memo: HashMap<*const ResolvedStyle, f64> = HashMap::new();
        // Excel does not fit a row to the text of a merge over several rows.
        let tall_merges: HashSet<(u32, u32)> = merges
            .iter()
            .filter(|merge| merge.last.row > merge.first.row)
            .map(|merge| (merge.first.row, merge.first.column))
            .collect();
        for cell in &sheet.cells {
            if cell.text.is_empty() || tall_merges.contains(&(cell.row, cell.column)) {
                continue;
            }
            let height = *memo
                .entry(Arc::as_ptr(&cell.style))
                .or_insert_with(|| line(metrics, &cell.style));
            let slot = tallest.entry(cell.row).or_insert(0.0);
            *slot = slot.max(height);
        }
        // What the fitters need (wrapped lines, rotated text, rich runs)
        // joins the height of the fonts.
        if !fitters.is_empty() {
            let context = FitContext {
                sheet,
                columns,
                merges,
                normal,
                digit_width,
            };
            for row_cells in sheet.cells.chunk_by(|a, b| a.row == b.row) {
                let cells: Vec<&crate::input::CellInput> = row_cells
                    .iter()
                    .filter(|cell| !tall_merges.contains(&(cell.row, cell.column)))
                    .collect();
                for fitter in fitters.iter_mut() {
                    if let Some(height) = fitter.fit(&context, metrics, &cells) {
                        let slot = tallest.entry(row_cells[0].row).or_insert(0.0);
                        *slot = slot.max(height);
                    }
                }
            }
        }
        // A row with no height of its own is fitted to its text, whatever
        // `customHeight` says of the sheet's default: Excel's export of a
        // Google file (`google/multi`, which writes `customHeight="1"` on
        // every sheet) draws a 14 point title 19 tall and the wrapped cell of
        // `Values` as tall as its text, as it does the files of the other
        // producers. A row that holds nothing keeps the default. Excel stops
        // fitting a row at 409.5 points.
        let cap = mac_row_height(MAX_ROW_HEIGHT);
        let mut heights: BTreeMap<u32, f64> = tallest
            .into_iter()
            .map(|(row, height)| (row, height.min(cap)))
            .collect();
        for record in &sheet.rows {
            // Excel keeps the height of a row it was told (`customHeight`)
            // and fits the others to their text, whatever `ht` says
            // (`libreoffice/review` stores 16.4 for a row drawn 14 tall). A
            // stored height is in the points Excel writes for Windows: the
            // Mac draws 0.7 of its 96 dpi pixels (`google/review` stores
            // 15.75 for rows drawn 14).
            let stored = record.height.filter(|_| record.custom_height);
            let height = match stored {
                _ if record.hidden => 0.0,
                Some(height) => mac_row_height(height.clamp(0.0, MAX_ROW_HEIGHT)),
                None => heights.get(&record.row).copied().unwrap_or(listed),
            };
            heights.insert(record.row, height);
        }
        let explicit: Vec<(u32, u32, f64)> = heights
            .into_iter()
            .filter(|(row, _)| *row < MAX_ROWS)
            .map(|(row, height)| (row, row, height))
            .collect();
        Runs::new(MAX_ROWS, default, &explicit)
    }

    /// Where column `column` starts.
    pub fn x(&self, column: u32) -> f64 {
        self.columns.start(column)
    }

    /// Where row `row` starts.
    pub fn y(&self, row: u32) -> f64 {
        self.rows.start(row)
    }

    pub fn column_width(&self, column: u32) -> f64 {
        self.columns.size(column)
    }

    pub fn row_height(&self, row: u32) -> f64 {
        self.rows.size(row)
    }

    pub fn column_at(&self, x: f64) -> Option<u32> {
        self.columns.unit_at(x)
    }

    pub fn row_at(&self, y: f64) -> Option<u32> {
        self.rows.unit_at(y)
    }

    /// The rectangle of a cell range, in points from the top-left of A1.
    pub fn anchor_rect(&self, range: &CellRange) -> Rect {
        let (x, y) = (self.x(range.first.column), self.y(range.first.row));
        Rect {
            x,
            y,
            width: self.x(range.last.column + 1) - x,
            height: self.y(range.last.row + 1) - y,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_is_whole_pixels_from_its_stored_width() {
        for (stored, digit, pixels) in [
            (22.6640625, 6.0, 136.0),
            (12.6640625, 6.0, 76.0),
            (10.6640625, 6.0, 64.0),
            (14.6640625, 6.0, 88.0),
            (8.83203125, 6.0, 53.0),
            // A Windows file read on the Mac model: the same pixels.
            (24.7109375, 6.0, 148.0),
            (24.6640625, 6.0, 148.0),
        ] {
            assert_eq!(column_pixels(stored, digit), pixels, "{stored}");
        }
    }

    #[test]
    fn a_stored_row_height_is_drawn_at_seven_tenths_of_its_pixels() {
        for (stored, drawn) in [
            (15.0, 14.0),
            (15.75, 14.0),
            (30.0, 28.0),
            (32.25, 30.0),
            (19.0, 17.0),
            (409.5, 382.0),
        ] {
            assert_eq!(mac_row_height(stored), drawn, "{stored}");
        }
    }

    fn sheet(format: SheetFormat, columns: Vec<ColumnRecord>, rows: Vec<RowRecord>) -> SheetInput {
        SheetInput {
            name: "S".to_owned(),
            kind: crate::input::SheetKind::Worksheet,
            page_setup: crate::tests::blank_setup(),
            format,
            columns,
            rows,
            cells: Vec::new(),
            merges: Vec::new(),
            print_ranges: Vec::new(),
            ..SheetInput::default()
        }
    }

    #[test]
    fn a_column_the_sheet_does_not_size_takes_the_default_and_a_hidden_one_none() {
        let column = |first, last, width: Option<f64>, hidden| ColumnRecord {
            first,
            last,
            width,
            hidden,
            style: None,
        };
        let widths = |format: SheetFormat, columns: Vec<ColumnRecord>| {
            let runs = SheetGeometry::columns(&sheet(format, columns, Vec::new()), 6.0);
            (0..4).map(|index| runs.size(index)).collect::<Vec<_>>()
        };
        // No width at all: 8 characters of 6 points and the padding.
        assert_eq!(widths(SheetFormat::default(), Vec::new()), [53.0; 4]);
        // `baseColWidth` counts characters, `defaultColWidth` is a stored width.
        let base = SheetFormat {
            base_column_width: Some(10),
            ..SheetFormat::default()
        };
        assert_eq!(widths(base, Vec::new()), [65.0; 4]);
        let stored = SheetFormat {
            default_column_width: Some(12.5),
            base_column_width: Some(10),
            ..SheetFormat::default()
        };
        assert_eq!(widths(stored, Vec::new()), [75.0; 4]);
        let records = vec![
            column(1, 2, Some(22.6640625), false),
            column(3, 3, Some(9.0), true),
        ];
        assert_eq!(
            widths(SheetFormat::default(), records),
            [53.0, 136.0, 136.0, 0.0]
        );
    }

    #[test]
    fn a_row_takes_its_custom_height_else_the_height_of_its_text_else_the_default() {
        let record = |row, height, custom_height, hidden| RowRecord {
            row,
            height,
            custom_height,
            hidden,
            style: None,
        };
        let rows = |format: SheetFormat, records: Vec<RowRecord>| {
            let mut fonts = oxoffice_layout::FontManager::new_deterministic().unwrap();
            let mut metrics = Metrics::new(&mut fonts);
            let normal = crate::tests::blank_style();
            let runs = SheetGeometry::rows(
                &sheet(format, Vec::new(), records),
                &mut metrics,
                &normal,
                &[],
                &Runs::new(MAX_COLUMNS, 64.0, &[]),
                6.0,
                &mut [],
            );
            (0..5).map(|index| runs.size(index)).collect::<Vec<_>>()
        };
        let records = vec![
            record(0, Some(30.0), true, false),
            // Not custom: Excel fits it to its text, whatever `ht` says.
            record(1, Some(16.4), false, false),
            record(3, None, false, true),
        ];
        assert_eq!(
            rows(SheetFormat::default(), records),
            [28.0, 14.0, 14.0, 0.0, 14.0]
        );
        // `zeroHeight` hides the rows the sheet does not list, and shows the
        // ones it lists, with a height or without (`Q03`, sheet "zeroheight":
        // rows 1 to 3 and 11 print, 14 points each).
        let hidden = SheetFormat {
            zero_height: true,
            ..SheetFormat::default()
        };
        assert_eq!(
            rows(
                hidden,
                vec![
                    record(0, None, false, false),
                    record(1, Some(15.0), true, false),
                    record(3, None, false, true),
                ]
            ),
            [14.0, 14.0, 0.0, 0.0, 0.0]
        );
    }

    /// `customHeight` on `sheetFormatPr` says the default height is the
    /// sheet's own, nothing more: the rows with no height of their own are
    /// fitted to their text as on any sheet, the rows that hold nothing take
    /// the stated default, a stored `ht` with `customHeight` is kept, a hidden
    /// row stays hidden and `zeroHeight` still hides the rows the file leaves
    /// empty (`google/multi`: Excel draws the 14 point title of a Google sheet
    /// 19 tall and its wrapped cell as tall as its text).
    #[test]
    fn a_default_height_of_the_sheets_own_does_not_stop_the_rows_fitting_their_text() {
        /// What a wrapped cell makes of its row: three lines of 14 points.
        struct Wrapped;
        impl RowFitter for Wrapped {
            fn fit(
                &mut self,
                _: &crate::items::FitContext<'_>,
                _: &mut Metrics<'_>,
                cells: &[&crate::input::CellInput],
            ) -> Option<f64> {
                cells
                    .iter()
                    .any(|cell| cell.text == "wrapped")
                    .then_some(42.0)
            }
        }
        let cell = |row: u32, text: &str, size: f64| {
            let mut style = crate::tests::blank_style();
            style.font.size = Some(size);
            crate::input::CellInput {
                row,
                column: 0,
                text: text.to_owned(),
                kind: crate::input::ValueKind::Text,
                style: std::sync::Arc::new(style),
                ..Default::default()
            }
        };
        let record = |row, height, custom_height, hidden| RowRecord {
            row,
            height,
            custom_height,
            hidden,
            style: None,
        };
        let rows = |format: SheetFormat| {
            let mut input = sheet(
                format,
                Vec::new(),
                vec![
                    record(0, None, false, false),
                    record(1, None, false, false),
                    record(2, Some(40.0), true, false),
                    record(3, None, false, false),
                    record(4, None, false, true),
                ],
            );
            input.cells = vec![
                cell(0, "title", 24.0),
                cell(1, "wrapped", 11.0),
                cell(2, "kept", 24.0),
                cell(4, "hidden", 24.0),
                cell(5, "unlisted", 24.0),
            ];
            let mut fonts = oxoffice_layout::FontManager::new_deterministic().unwrap();
            let mut metrics = Metrics::new(&mut fonts);
            let mut fitters: Vec<Box<dyn RowFitter>> = vec![Box::new(Wrapped)];
            let runs = SheetGeometry::rows(
                &input,
                &mut metrics,
                &crate::tests::blank_style(),
                &[],
                &Runs::new(MAX_COLUMNS, 64.0, &[]),
                6.0,
                &mut fitters,
            );
            (0..7).map(|index| runs.size(index)).collect::<Vec<_>>()
        };
        // Title, wrapped text, a stored height (40 -> 37), a listed row with
        // nothing in it, a hidden row with text, a row with text the sheet
        // does not list, a row with nothing the sheet does not list.
        // Calibri 24: the line height of the 24 point title.
        const TITLE: f64 = 29.0;
        let own = |height| SheetFormat {
            default_row_height: Some(height),
            custom_height: true,
            ..SheetFormat::default()
        };
        let zero = |format: SheetFormat| SheetFormat {
            zero_height: true,
            ..format
        };
        for (format, expected) in [
            (
                SheetFormat::default(),
                [TITLE, 42.0, 37.0, 14.0, 0.0, TITLE, 14.0],
            ),
            (own(15.0), [TITLE, 42.0, 37.0, 14.0, 0.0, TITLE, 14.0]),
            (own(30.0), [TITLE, 42.0, 37.0, 28.0, 0.0, TITLE, 28.0]),
            (zero(own(30.0)), [TITLE, 42.0, 37.0, 28.0, 0.0, TITLE, 0.0]),
        ] {
            assert_eq!(rows(format.clone()), expected, "{format:?}");
        }
    }

    /// `Q02`: in a workbook whose Normal font is Arial 10 a row of text in Arial
    /// 10 is 13 points, as the default row; Arial 11 and Cambria 11 are 14.
    #[test]
    fn a_row_of_text_in_the_normal_font_is_the_default_row_of_that_font() {
        for (family, size, height) in [
            ("Arial", 10.0, 13.0),
            ("Arial", 11.0, 14.0),
            ("Cambria", 11.0, 14.0),
        ] {
            let mut style = crate::tests::blank_style();
            style.font.name = Some(family.to_owned());
            style.font.size = Some(size);
            let style = std::sync::Arc::new(style);
            let mut input = sheet(SheetFormat::default(), Vec::new(), Vec::new());
            input.cells.push(crate::input::CellInput {
                row: 1,
                column: 0,
                text: "text".to_owned(),
                kind: crate::input::ValueKind::Text,
                style: style.clone(),
                ..Default::default()
            });
            let mut fonts = oxoffice_layout::FontManager::new_deterministic().unwrap();
            let mut metrics = Metrics::new(&mut fonts);
            let runs = SheetGeometry::rows(
                &input,
                &mut metrics,
                &style,
                &[],
                &Runs::new(MAX_COLUMNS, 64.0, &[]),
                6.0,
                &mut [],
            );
            assert_eq!(
                (runs.size(0), runs.size(1)),
                (height, height),
                "{family} {size}"
            );
        }
    }

    #[test]
    fn runs_find_a_position_and_a_unit_in_logarithmic_time() {
        let runs = Runs::new(
            1_000_000,
            14.0,
            &[(2, 2, 19.0), (5, 6, 0.0), (10, 10, 30.0)],
        );
        assert_eq!(runs.start(0), 0.0);
        assert_eq!(runs.start(3), 28.0 + 19.0);
        assert_eq!(runs.start(5), runs.start(7));
        assert_eq!(runs.start(11), 28.0 + 19.0 + 28.0 + 42.0 + 30.0);
        assert_eq!(runs.size(2), 19.0);
        assert_eq!(runs.size(6), 0.0);
        for position in [0.0, 13.9, 14.0, 28.0, 46.9, 47.0, 60.9, 61.0] {
            let unit = runs.unit_at(position).unwrap();
            assert!(runs.start(unit) <= position && position < runs.start(unit + 1));
        }
        // A hidden unit holds no point: the next one does.
        assert_eq!(runs.unit_at(runs.start(5)), Some(7));
        assert_eq!(runs.unit_at(-1.0), None);
        assert_eq!(runs.unit_at(runs.total()), None);
        assert!(runs.runs.len() <= 7);
    }
}
