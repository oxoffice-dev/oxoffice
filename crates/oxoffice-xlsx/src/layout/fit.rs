//! Fitting columns to their content: `autofit_columns`.
//!
//! The measure is the render's (`oxoffice-xlsx-layout::fit_columns`: the
//! displayed text in its own font, the Mac's metrics), the width written is
//! the form Excel for Mac stores: whole pixels, five of padding, the digit
//! of the Normal font (6 points for Calibri 11).

use crate::{Result, WorksheetMut};

/// The widest column Excel makes, in characters.
#[cfg(feature = "render")]
const MAX_CHARACTERS: f64 = 255.0;
/// The widest `width` Excel stores.
#[cfg(feature = "render")]
const MAX_STORED_WIDTH: f64 = 255.710_937_5;

/// How `autofit_columns` clamps and what it reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AutofitOptions {
    /// The narrowest width, in characters.
    pub min: Option<f64>,
    /// The widest width, in characters (255 at most).
    pub max: Option<f64>,
    /// The rows to read, such as `2:100`; every row when `None`.
    pub rows: Option<String>,
}

/// What `autofit_columns` wrote.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Autofit {
    /// Each column written (0-based) and its width in characters of the
    /// Normal font's digit as Excel for Mac counts it (6 pixels for Calibri
    /// 11). `column_dimension` reads the same file by the digit of Windows
    /// (7 pixels for Calibri 11), so it reports a larger number for the same
    /// column.
    pub widths: Vec<(u32, f64)>,
    /// The fonts the metrics do not hold: their widths are an estimate.
    pub substituted: Vec<String>,
}

#[cfg(not(feature = "render"))]
impl WorksheetMut<'_> {
    /// Needs the `render` feature (the measures of the layout crate).
    pub fn autofit_columns(&mut self, _columns: &str, _options: AutofitOptions) -> Result<Autofit> {
        Err(crate::Error::Refused(
            "autofit needs the render feature".to_owned(),
        ))
    }
}

#[cfg(feature = "render")]
impl WorksheetMut<'_> {
    /// Sets each column of `columns` (`B`, or `A:D`) to the width its cells
    /// need, in characters of the Normal font, written as `width`,
    /// `customWidth="1"` and `bestFit="1"`.
    ///
    /// Measured: the displayed text of each cell (number format, rich runs,
    /// the font, bold and italic, indent, rotation, the room of a filter
    /// button), the widest wins; a wrapped text counts at its longest line.
    /// Not measured: empty cells, cells of hidden rows, cells of a merge
    /// that spans columns. A column with nothing to measure, and a hidden
    /// one, is left as it is. `min` and `max` clamp (0 to 255). The values
    /// read are the cached ones. The widths returned are in the Mac's
    /// characters (see [`Autofit::widths`]). Fonts the metrics do not hold are listed
    /// in `substituted`.
    pub fn autofit_columns(&mut self, columns: &str, options: AutofitOptions) -> Result<Autofit> {
        use oxoffice_xlsx_layout::{FitRequest, WorkbookInput, fit_columns};
        use oxoffice_xlsx_oxml::reference::{parse_column_span, parse_row_span};
        use oxoffice_xlsx_oxml::worksheet::patch_columns;

        use crate::grid::default_column_width;
        use crate::render::{RenderOptions, font_manager};
        use crate::{DateSystem, Error};

        let invalid = |message: String| Error::InvalidArgument(message);
        let (first, last) = parse_column_span(columns).ok_or_else(|| {
            invalid(format!(
                "{columns:?} is not a column or columns such as B or A:D"
            ))
        })?;
        let rows = options
            .rows
            .as_deref()
            .map(|text| {
                parse_row_span(text)
                    .ok_or_else(|| invalid(format!("{text:?} is not a row or rows such as 2:100")))
            })
            .transpose()?;
        for (name, value) in [("min", options.min), ("max", options.max)] {
            if let Some(value) = value
                && (!value.is_finite() || !(0.0..=MAX_CHARACTERS).contains(&value))
            {
                return Err(invalid(format!(
                    "the {name} of a width is a number of characters from 0 to {MAX_CHARACTERS}, not {value}"
                )));
            }
        }
        if let (Some(min), Some(max)) = (options.min, options.max)
            && min > max
        {
            return Err(invalid(format!("min {min} is above max {max}")));
        }
        self.require_worksheet("columns")?;
        let (sheet, input, hidden_columns) = {
            let read = self.read();
            let records = read.render_records(oxoffice_numfmt::Locale::default())?;
            let hidden_columns: Vec<(u32, u32)> = records
                .columns
                .iter()
                .filter(|record| record.hidden)
                .map(|record| (record.first, record.last))
                .collect();
            let mut headers = Vec::new();
            if let Some(filter) = read.autofilter(crate::Target::Sheet)? {
                headers.push(header_of(filter.range));
            }
            for table in read.tables() {
                if let Some(filter) = read.autofilter(crate::Target::Table(&table.name))? {
                    headers.push(header_of(filter.range));
                }
            }
            let range = oxoffice_xlsx_oxml::CellRange::new(
                oxoffice_xlsx_oxml::CellRef::new(rows.map_or(0, |rows| rows.0), first),
                oxoffice_xlsx_oxml::CellRef::new(
                    rows.map_or(oxoffice_xlsx_oxml::reference::MAX_ROWS - 1, |rows| rows.1),
                    last,
                ),
            );
            let mut budget = MAX_CELLS;
            let mut sheet = records;
            sheet.cells = read.render_cells(&[range], &mut budget)?;
            let workbook = read.workbook;
            let input = WorkbookInput {
                normal: std::sync::Arc::clone(&workbook.style_table()?.get(0).style),
                date_1904: workbook.date_system() == DateSystem::Date1904,
                indexed_colors: workbook.style_table()?.indexed_colors(),
                ..WorkbookInput::default()
            };
            (sheet, input, (headers, hidden_columns))
        };
        let (headers, hidden_columns) = hidden_columns;
        let hidden = |column: u32| {
            hidden_columns
                .iter()
                .any(|(from, to)| (*from..=*to).contains(&column))
        };
        let mut fonts = font_manager(&[], &RenderOptions::default().with_bundled_fonts_only(true))?;
        let request = FitRequest {
            columns: (first, last),
            rows,
            filter_headers: headers,
        };
        let fit = fit_columns(&input, &sheet, &request, &mut fonts);
        let digit = fit.digit_width.max(1.0);
        let prefix = self.prefix()?;
        let default_width = default_column_width(
            self.format_element()?.as_ref(),
            self.workbook.digit_pixels(),
        );
        let mut done = Vec::new();
        for (column, points) in fit.widths {
            if hidden(column) {
                continue;
            }
            // Whole pixels: the text and its padding, clamped to the range
            // the caller and Excel allow.
            let lowest = options.min.map_or(0.0, |min| pixels_of(min, digit));
            // Excel stores 255.7109375 at most (255 characters of a 7-pixel digit).
            let highest = pixels_of(
                options.max.unwrap_or(MAX_CHARACTERS).min(MAX_CHARACTERS),
                digit,
            )
            .min((MAX_STORED_WIDTH * digit).trunc());
            let pixels = points.ceil().clamp(lowest, highest.max(lowest));
            let stored = (pixels / digit * 256.0).trunc() / 256.0;
            let before = self.child("cols")?;
            let write = |tag: &mut oxoffice_xlsx_oxml::Tag| {
                tag.set_f64("width", Some(stored));
                tag.set("customWidth", Some("1"));
                tag.set("bestFit", Some("1"));
            };
            let after = patch_columns(
                before.clone(),
                &prefix,
                column,
                column,
                default_width,
                &mut |tag| write(tag),
                &mut |tag| {
                    write(tag);
                    true
                },
            );
            self.stage_child("cols", &before, after);
            let characters = ((pixels - 5.0).max(0.0) / digit * 100.0).round() / 100.0;
            done.push((column, characters));
        }
        Ok(Autofit {
            widths: done,
            substituted: fit.substituted,
        })
    }
}

/// The most cells one call reads.
#[cfg(feature = "render")]
const MAX_CELLS: u64 = 10_000_000;

/// The width in whole pixels of `characters` of the Normal font, padding
/// included (a width under one character is the padding's share, as
/// `stored_column_width` writes it).
#[cfg(feature = "render")]
fn pixels_of(characters: f64, digit: f64) -> f64 {
    (characters * digit).round() + 5.0
}

/// The header row of a filter's range, as the range of its cells.
#[cfg(feature = "render")]
fn header_of(range: oxoffice_xlsx_oxml::CellRange) -> oxoffice_xlsx_oxml::CellRange {
    oxoffice_xlsx_oxml::CellRange::new(
        range.first,
        oxoffice_xlsx_oxml::CellRef::new(range.first.row, range.last.column),
    )
}

/// What `autofit_rows` wrote.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AutofitRows {
    /// Each row (0-based) given the height its cells need, in points as `ht`
    /// stores it (Excel for Windows' points).
    pub heights: Vec<(u32, f64)>,
    /// The rows that fell back to the Normal font's height: their `ht` and
    /// `customHeight` were removed.
    pub reset: Vec<u32>,
}

#[cfg(not(feature = "render"))]
impl WorksheetMut<'_> {
    /// Needs the `render` feature (the measures of the layout crate).
    pub fn autofit_rows(&mut self, _rows: &str) -> Result<AutofitRows> {
        Err(crate::Error::Refused(
            "autofit needs the render feature".to_owned(),
        ))
    }
}

#[cfg(feature = "render")]
impl WorksheetMut<'_> {
    /// Fits rows (`"2:40"`) to their cells as Excel's AutoFit does: each
    /// row's text in its fonts, wrapped against its column's width, rotated
    /// text, rich runs; a merged cell is not fitted, a hidden row is left
    /// alone. A row that needs more than the Normal font's height gets an
    /// `ht` without `customHeight`, so Excel keeps fitting it; a row that
    /// needs no more has its `ht` and `customHeight` removed
    /// ([`WorksheetMut::reset_row_height`]). The heights are the render's:
    /// the Mac's whole points, written as the pixels of a 96 dpi screen.
    pub fn autofit_rows(&mut self, rows: &str) -> Result<AutofitRows> {
        use oxoffice_xlsx_layout::{WorkbookInput, fit_rows};
        use oxoffice_xlsx_oxml::reference::{MAX_COLUMNS, parse_row_span};

        use crate::grid::MAX_ROWS_AT_ONCE;
        use crate::render::{RenderOptions, font_manager};
        use crate::{DateSystem, Error};

        let (first, last) = parse_row_span(rows).ok_or_else(|| {
            Error::InvalidArgument(format!("{rows:?} is not a row or rows such as 3 or 2:40"))
        })?;
        if last - first >= MAX_ROWS_AT_ONCE {
            return Err(Error::Refused(format!(
                "{rows:?} names {} rows, and at most {MAX_ROWS_AT_ONCE} are written at once",
                last - first + 1
            )));
        }
        self.require_worksheet("rows")?;
        let (sheet, input) = {
            let read = self.read();
            let mut sheet = read.render_records(oxoffice_numfmt::Locale::default())?;
            let range = oxoffice_xlsx_oxml::CellRange::new(
                oxoffice_xlsx_oxml::CellRef::new(first, 0),
                oxoffice_xlsx_oxml::CellRef::new(last, MAX_COLUMNS - 1),
            );
            let mut budget = MAX_CELLS;
            sheet.cells = read.render_cells(&[range], &mut budget)?;
            let workbook = read.workbook;
            let input = WorkbookInput {
                normal: std::sync::Arc::clone(&workbook.style_table()?.get(0).style),
                date_1904: workbook.date_system() == DateSystem::Date1904,
                indexed_colors: workbook.style_table()?.indexed_colors(),
                ..WorkbookInput::default()
            };
            (sheet, input)
        };
        let mut fonts = font_manager(&[], &RenderOptions::default().with_bundled_fonts_only(true))?;
        let fit = fit_rows(&input, sheet, (first, last), &mut fonts);
        let existing = self.rows_in(first, last)?;
        let mut done = AutofitRows::default();
        for (row, mac) in fit.heights {
            let Some(before) = existing.get(&row) else {
                continue;
            };
            if mac > fit.default {
                let mut after = before.clone();
                after.tag.set_f64("ht", Some(stored_height(mac)));
                after.tag.set("customHeight", None);
                if self.stage_rows(vec![(row, Some(before.clone()), after)]) {
                    done.heights.push((row, stored_height(mac)));
                }
            } else if before.ht().is_some() || before.custom_height() {
                self.reset_row_height(&(row + 1).to_string())?;
                done.reset.push(row);
            }
        }
        Ok(done)
    }
}

/// The `ht` that draws as `mac` points on the Mac: the pixels of a 96 dpi
/// screen that make it (`mac_row_height`'s inverse), at 0.75 points each.
#[cfg(feature = "render")]
fn stored_height(mac: f64) -> f64 {
    ((mac / 0.7 - 1e-9).ceil()) * 0.75
}

#[cfg(all(test, not(feature = "render")))]
mod tests {
    use crate::{AutofitOptions, Workbook};

    #[test]
    fn without_the_render_feature_a_fit_is_refused_naming_it() {
        let mut workbook = Workbook::new();
        let mut sheet = workbook.sheet_at_mut(0).unwrap();
        for message in [
            sheet
                .autofit_columns("A", AutofitOptions::default())
                .unwrap_err()
                .to_string(),
            sheet.autofit_rows("1").unwrap_err().to_string(),
        ] {
            assert!(
                message.contains("autofit needs the render feature"),
                "{message}"
            );
        }
    }
}

#[cfg(feature = "render")]
impl WorksheetMut<'_> {
    /// Widens the column of each of `cells`, which just took a date, so that
    /// the date shows: Excel does it when a date is typed, and a file cannot
    /// say it, so a date in a column of the default width would show `#####`.
    ///
    /// A column with an explicit width (`customWidth` without `bestFit`) is
    /// never touched; one that fits is left as it is; one widened here or by
    /// `autofit_columns` (`bestFit`) widens again when a later date needs
    /// more. The width comes from the displayed text alone, by a static table
    /// of advances (see [`text_characters`]), never from a font: the same
    /// width on every machine and in every build, and a write that cannot
    /// fail for want of fonts. The cost is constant for each cell, and the
    /// column is patched once for all the dates it received.
    pub(crate) fn widen_for_dates(&mut self, cells: &[crate::CellRef]) -> Result<()> {
        use oxoffice_xlsx_oxml::worksheet::patch_columns;

        use crate::grid::default_column_width;

        if cells.is_empty() {
            return Ok(());
        }
        let normal = self.read().workbook.style_table()?.get(0).style.font.size;
        let normal = normal.filter(|size| *size > 0.0).unwrap_or(11.0);
        let mut needs: std::collections::BTreeMap<u32, f64> = std::collections::BTreeMap::new();
        for at in cells {
            let Some(cell) = self.read().render_cell_at(*at)? else {
                continue;
            };
            let font = &cell.style.font;
            let scale = font.size.filter(|size| *size > 0.0).unwrap_or(normal) / normal
                * if font.bold { 1.1 } else { 1.0 };
            let need = text_characters(&cell.text) * scale;
            let entry = needs.entry(at.column).or_insert(0.0);
            *entry = entry.max(need);
        }
        for (column, need) in needs {
            if need <= 0.0 {
                continue;
            }
            let current = self.child("cols")?;
            let mut stored_now = None;
            if let Some(cols) = &current {
                for col in cols.elements_named("col") {
                    let covers = match (col.tag.u32("min"), col.tag.u32("max")) {
                        (Some(min), Some(max)) => min - 1 <= column && column < max,
                        _ => false,
                    };
                    if !covers {
                        continue;
                    }
                    let custom = col.tag.bool("customWidth").unwrap_or(false);
                    if custom && !col.tag.bool("bestFit").unwrap_or(false) {
                        stored_now = Some(f64::INFINITY);
                    } else if custom {
                        stored_now = col.tag.f64("width");
                    }
                }
            }
            if stored_now == Some(f64::INFINITY) {
                continue;
            }
            let stored = (((need + CELL_PADDING) * 256.0).ceil() / 256.0).min(MAX_STORED_WIDTH);
            let default_width = default_column_width(
                self.format_element()?.as_ref(),
                self.workbook.digit_pixels(),
            );
            if stored <= stored_now.unwrap_or(default_width) {
                continue;
            }
            let prefix = self.prefix()?;
            let write = |tag: &mut oxoffice_xlsx_oxml::Tag| {
                tag.set_f64("width", Some(stored));
                tag.set("customWidth", Some("1"));
                tag.set("bestFit", Some("1"));
            };
            let after = patch_columns(
                current.clone(),
                &prefix,
                column,
                column,
                default_width,
                &mut |tag| write(tag),
                &mut |tag| {
                    write(tag);
                    true
                },
            );
            self.stage_child("cols", &current, after);
        }
        Ok(())
    }
}

/// Excel's padding of a column (5 px of a 7 px digit) and a flat margin of
/// half a digit: a column a little too wide is harmless, `#####` is the trap.
#[cfg(feature = "render")]
const CELL_PADDING: f64 = 5.0 / 7.0 + 0.5;

/// The width of `text` in the column unit (a 7 px digit of the default font at
/// 11 pt), from a static table taken from Carlito, the metric twin of Calibri,
/// rounded up: a digit is 7.43 px, so 1.07 units, not 1. Other fonts are not
/// measured: a table for a font family would need the font, so a default font
/// wider than Calibri can still show `#####` (the limit, see the spec); the
/// font size scales the width. A date shows digits, separators and month or
/// day names, which this covers.
#[cfg(feature = "render")]
fn text_characters(text: &str) -> f64 {
    text.chars()
        .map(|c| match c {
            '0'..='9' => 1.07,
            '/' => 0.85,
            '-' => 0.7,
            ' ' => 0.5,
            '.' | ',' | ':' | ';' | '\'' | '(' | ')' => 0.6,
            'M' | 'W' | 'm' | 'w' => 1.9,
            'A'..='Z' => 1.35,
            'a'..='z' => 1.05,
            _ => 1.9,
        })
        .sum()
}

#[cfg(not(feature = "render"))]
impl WorksheetMut<'_> {
    /// Without the render feature there is no measure: a date widens nothing.
    pub(crate) fn widen_for_dates(&mut self, _cells: &[crate::CellRef]) -> Result<()> {
        Ok(())
    }
}
