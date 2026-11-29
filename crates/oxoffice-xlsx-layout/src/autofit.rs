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
use crate::fit::TextFitter;
use crate::geometry::SheetGeometry;
use crate::input::{SheetInput, ValueKind, WorkbookInput};
use crate::items::{Diagnostics, RowFitter};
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
    /// The width of a digit of the Normal font, in points (7 pixels of
    /// 0.75 point for Calibri 11 on Windows, 6 on the Mac).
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
    let normal = &*workbook.normal;
    let normal_name = normal.font.name.as_deref().unwrap_or("Calibri");
    let normal_size = normal.font.size.unwrap_or(11.0);
    let mut metrics = Metrics::new(fonts)
        .with_normal(normal_name, normal_size)
        .with_model(workbook.model);
    let digit = metrics.digit_width(normal_name, normal_size);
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
        // The render fits a General number by a count of digits, and a point
        // is narrower than a digit: the width is a whole number of them.
        let widest_line = if general {
            let characters: usize = shown.pieces.iter().map(|piece| piece.chars.len()).sum();
            widest_line.max(characters as f64 * digit)
        } else {
            widest_line
        };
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

/// The heights the rows of a range need.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowFit {
    /// Each visible row of the range and the height its cells need, in the
    /// points the render draws (the page model's).
    pub heights: Vec<(u32, f64)>,
    /// The height of a row with nothing taller than the Normal font.
    pub default: f64,
}

/// Measures the rows `rows` (0-based, both ends included) of `sheet`, whose
/// cells are those of whole rows: what a row states (`ht`, a default
/// height) is ignored, the row is fitted to its text as Excel does when it
/// opens a row with none (`TextFitter`: fonts, wrapped lines against the
/// column's width, rotation; a merge is not fitted). Hidden rows are left out.
pub fn fit_rows(
    workbook: &WorkbookInput,
    mut sheet: SheetInput,
    rows: (u32, u32),
    fonts: &mut FontManager,
) -> RowFit {
    let normal = &*workbook.normal;
    let normal_name = normal.font.name.as_deref().unwrap_or("Calibri");
    let normal_size = normal.font.size.unwrap_or(11.0);
    let mut metrics = Metrics::new(fonts)
        .with_normal(normal_name, normal_size)
        .with_model(workbook.model);
    let digit = metrics.digit_width(normal_name, normal_size);
    sheet.format.default_row_height = None;
    sheet.format.custom_height = false;
    for record in &mut sheet.rows {
        record.height = None;
        record.custom_height = false;
    }
    let (merges, _) = kept_merges(&sheet.merges);
    let columns = SheetGeometry::columns(&sheet, digit, workbook.model);
    let mut fitters: Vec<Box<dyn RowFitter>> = vec![Box::new(TextFitter)];
    let fitted = SheetGeometry::rows(
        &sheet,
        &mut metrics,
        normal,
        &merges,
        &columns,
        digit,
        &mut fitters,
    );
    RowFit {
        heights: (rows.0..=rows.1)
            .map(|row| (row, fitted.size(row)))
            .filter(|(_, height)| *height > 0.0)
            .collect(),
        default: metrics.default_row(normal_name, normal_size),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use oxoffice_xlsx_oxml::resolved_style::{Font, ResolvedStyle};

    use super::*;
    use crate::input::{CellInput, TextRun};

    fn style(edit: impl FnOnce(&mut ResolvedStyle)) -> Arc<ResolvedStyle> {
        let mut style = crate::tests::blank_style();
        edit(&mut style);
        Arc::new(style)
    }

    fn text(text: &str, style: Arc<ResolvedStyle>) -> CellInput {
        CellInput {
            text: text.to_owned(),
            kind: ValueKind::Text,
            style,
            ..CellInput::default()
        }
    }

    /// The width in points the one cell needs in column A (Calibri 11: a digit is 6).
    fn width(cell: CellInput) -> Option<f64> {
        let sheet = SheetInput {
            cells: vec![cell],
            ..SheetInput::default()
        };
        let workbook = WorkbookInput {
            normal: Arc::new(crate::tests::blank_style()),
            ..crate::tests::mac_workbook()
        };
        let mut fonts = FontManager::new_deterministic().unwrap();
        let request = FitRequest::default();
        fit_columns(&workbook, &sheet, &request, &mut fonts)
            .widths
            .first()
            .map(|(_, width)| *width)
    }

    /// One row for each rule: the cell, and the width it makes (the text, then 5 of padding).
    #[test]
    fn indent_rotation_rich_runs_and_the_general_cap_make_the_width_they_say() {
        let plain = style(|_| {});
        let aligned = |horizontal: &str, indent: u32| {
            style(|style| {
                style.alignment.horizontal = horizontal.to_owned();
                style.alignment.indent = indent;
            })
        };
        let turned = |degrees: u32| style(|style| style.alignment.text_rotation = degrees);
        let number = |value: f64| CellInput {
            kind: ValueKind::Number,
            number: Some(value),
            text: value.to_string(),
            style: plain.clone(),
            ..CellInput::default()
        };
        let runs = |texts: &[(&str, bool)]| CellInput {
            runs: texts
                .iter()
                .map(|(text, bold)| TextRun {
                    text: (*text).to_owned(),
                    font: Font {
                        bold: *bold,
                        ..plain.font.clone()
                    },
                })
                .collect(),
            ..text("000000", plain.clone())
        };
        let empty = CellInput {
            style: plain.clone(),
            ..CellInput::default()
        };
        let cases: Vec<(&str, CellInput, Option<f64>)> = vec![
            ("eight digits", text("00000000", plain.clone()), Some(53.0)),
            (
                "a left indent of 2 adds 2 digits",
                text("00000000", aligned("left", 2)),
                Some(65.0),
            ),
            (
                "a right indent counts too",
                text("00000000", aligned("right", 2)),
                Some(65.0),
            ),
            (
                "a centred text has no indent",
                text("00000000", aligned("center", 2)),
                Some(53.0),
            ),
            (
                "vertical text is one line wide",
                text("00000000", turned(255)),
                Some(19.0),
            ),
            (
                "90 degrees is one line wide",
                text("00000000", turned(90)),
                Some(19.0),
            ),
            (
                "45 degrees takes both sides",
                text("00000000", turned(45)),
                Some(49.0),
            ),
            (
                "135 degrees is 45 the other way",
                text("00000000", turned(135)),
                Some(49.0),
            ),
            (
                "rich runs are summed",
                runs(&[("000", false), ("000", true)]),
                Some(41.0),
            ),
            ("an empty cell measures nothing", empty, None),
            (
                "General stops at 11 characters",
                number(123_456_789_012_345.0),
                Some(71.0),
            ),
            (
                "General with a point is a whole number of digits",
                number(0.123_456_789_012_3),
                Some(71.0),
            ),
        ];
        for (name, cell, expected) in cases {
            assert_eq!(width(cell), expected, "{name}");
        }
    }

    /// A row with one wrapped cell of three lines in a narrow column is three lines tall; the
    /// text of a merge and a hidden row are left alone.
    #[test]
    fn a_wrapped_text_grows_its_row_a_bigger_font_too_and_a_merge_or_hidden_row_not() {
        use crate::input::{ColumnRecord, RowRecord};
        let wrapped = style(|style| style.alignment.wrap_text = true);
        let big = style(|style| style.font.size = Some(20.0));
        let cell = |row: u32, text_of: &str, style: &Arc<ResolvedStyle>| CellInput {
            row,
            column: 0,
            ..text(text_of, style.clone())
        };
        let sheet = SheetInput {
            columns: vec![ColumnRecord {
                first: 0,
                last: 0,
                width: Some(10.7109375),
                ..ColumnRecord::default()
            }],
            rows: vec![RowRecord {
                row: 4,
                hidden: true,
                ..RowRecord::default()
            }],
            cells: vec![
                cell(0, "a\nb\nc", &wrapped),
                cell(1, "big", &big),
                cell(2, "plain", &style(|_| {})),
                cell(3, "merged\nmerged\nmerged", &wrapped),
                cell(4, "hidden\nhidden", &wrapped),
            ],
            merges: vec![oxoffice_xlsx_oxml::CellRange::parse("A4:B4").unwrap()],
            ..SheetInput::default()
        };
        let workbook = WorkbookInput {
            normal: Arc::new(crate::tests::blank_style()),
            ..crate::tests::mac_workbook()
        };
        let mut fonts = FontManager::new_deterministic().unwrap();
        let fit = fit_rows(&workbook, sheet, (0, 4), &mut fonts);
        assert_eq!(fit.default, 14.0);
        assert_eq!(fit.heights, [(0, 44.0), (1, 24.0), (2, 14.0), (3, 14.0)]);
    }
}
