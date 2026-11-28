//! The width each column needs for its cells: the widest displayed text of
//! the column in its own font, with the padding of a cell and what an
//! indent or a filter button takes. The facade turns points into the stored
//! width (`autofit_columns`), so a width is measured by the model the render
//! draws with.
//!
//! Counted as Excel autofits: the displayed text of a number (its format,
//! General at the most Excel shows, never `#`), rich runs summed, a wrapped
//! text at its longest explicit line (not folded), a rotated one by the
//! width it takes. Not counted: an empty cell, a cell of a hidden row, a
//! cell of a merge that spans several columns.

use std::collections::{BTreeMap, BTreeSet};

use oxoffice_layout::FontManager;
use oxoffice_xlsx_oxml::CellRange;

use crate::cell_text::lines;
use crate::input::{SheetInput, ValueKind, WorkbookInput};
use crate::items::Diagnostics;
use crate::metrics::Metrics;
use crate::text::{Display, Side, side_of};
use crate::view::kept_merges;

/// What a text takes beyond its own width: 3 points before it, 2 after.
const PADDING: f64 = 5.0;
/// The room of the button of a filter in its header cell, in points (L28).
const FILTER_BUTTON: f64 = 16.0;
/// The most characters General shows, however wide the column.
const GENERAL_CHARACTERS: f64 = 11.0;

/// What to fit: the columns (0-based, both ends included), the rows to read
/// (all when `None`) and the header rows that carry a filter button.
#[derive(Clone, Debug, Default)]
pub struct FitRequest {
    pub columns: (u32, u32),
    pub rows: Option<(u32, u32)>,
    pub filter_headers: Vec<CellRange>,
}

/// The width each column needs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColumnFit {
    /// For each column that holds something to measure: the width of its
    /// widest cell in points, padding and indent included.
    pub widths: Vec<(u32, f64)>,
    /// The width of a digit of the Normal font, in points.
    pub digit_width: f64,
    /// The fonts whose family the metrics do not hold: their widths are the
    /// bundled face's, an estimate.
    pub substituted: Vec<String>,
}

/// Measures the columns of `request` from the cells of `sheet`.
pub fn fit_columns(
    workbook: &WorkbookInput,
    sheet: &SheetInput,
    request: &FitRequest,
    fonts: &mut FontManager,
) -> ColumnFit {
    let mut metrics = Metrics::new(fonts);
    let normal = &*workbook.normal;
    let normal_name = normal.font.name.as_deref().unwrap_or("Calibri");
    let digit = metrics.digit_width(normal_name, normal.font.size.unwrap_or(11.0));
    let (merges, _) = kept_merges(&sheet.merges);
    let hidden_rows: BTreeSet<u32> = sheet
        .rows
        .iter()
        .filter(|row| row.hidden)
        .map(|row| row.row)
        .collect();
    let mut display = Display::from_workbook(workbook);
    let mut diagnostics = Diagnostics::default();
    let mut widest: BTreeMap<u32, f64> = BTreeMap::new();
    let mut families: BTreeSet<String> = BTreeSet::new();
    let (first, last) = request.columns;
    for cell in &sheet.cells {
        if !(first..=last).contains(&cell.column)
            || request
                .rows
                .is_some_and(|(from, to)| !(from..=to).contains(&cell.row))
            || (cell.kind == ValueKind::Empty && cell.runs.is_empty())
            || hidden_rows.contains(&cell.row)
            || merges.iter().any(|merge| {
                merge.first.column != merge.last.column
                    && merge.first.row <= cell.row
                    && cell.row <= merge.last.row
                    && merge.first.column <= cell.column
                    && cell.column <= merge.last.column
            })
        {
            continue;
        }
        let style = &*cell.style;
        let general = cell.kind == ValueKind::Number
            && style.number_format.trim().eq_ignore_ascii_case("general");
        let room = if general {
            PADDING + GENERAL_CHARACTERS * digit
        } else {
            1e9
        };
        let Some(shown) = display.shown(
            &mut metrics,
            normal,
            cell,
            style,
            room,
            digit,
            &mut diagnostics,
        ) else {
            continue;
        };
        let alignment = &style.alignment;
        let wrap = alignment.wrap_text && alignment.text_rotation == 0;
        let all = lines(&shown.pieces, 1e9, wrap);
        let widest_line = all.iter().map(|line| line.width()).fold(0.0, f64::max);
        let tallest = all.iter().map(|line| line.height).fold(0.0, f64::max);
        let mut width = match alignment.text_rotation {
            0 => widest_line,
            255 => tallest,
            rotation => {
                let turn = if rotation <= 90 {
                    rotation
                } else {
                    rotation - 90
                };
                let (sin, cos) = f64::from(turn).to_radians().sin_cos();
                (widest_line * cos + tallest * sin).round()
            }
        };
        if alignment.text_rotation == 0
            && matches!(
                side_of(style, cell.kind),
                Side::Left | Side::Right | Side::Distributed
            )
        {
            width += f64::from(alignment.indent) * digit;
        }
        width += PADDING;
        if request.filter_headers.iter().any(|header| {
            header.first.row == cell.row
                && (header.first.column..=header.last.column).contains(&cell.column)
        }) {
            width += FILTER_BUTTON;
        }
        let (family, _) = crate::cell_text::resolved(&style.font, normal);
        families.insert(family.to_owned());
        for run in &cell.runs {
            families.insert(crate::cell_text::resolved(&run.font, normal).0.to_owned());
        }
        let slot = widest.entry(cell.column).or_insert(0.0);
        *slot = slot.max(width);
    }
    ColumnFit {
        widths: widest.into_iter().collect(),
        digit_width: digit,
        substituted: families
            .into_iter()
            .filter(|family| !metrics.knows_family(family))
            .collect(),
    }
}
