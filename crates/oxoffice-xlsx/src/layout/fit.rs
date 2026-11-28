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
    /// Each column written (0-based) and its width in characters.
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
    /// read are the cached ones. Fonts the metrics do not hold are listed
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
            let records = read.render_records()?;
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
        let default_width = default_column_width(self.format_element()?.as_ref());
        let mut done = Vec::new();
        for (column, points) in fit.widths {
            if hidden(column) {
                continue;
            }
            // Whole pixels: the text and its padding, clamped to the range
            // the caller and Excel allow.
            let lowest = options.min.map_or(0.0, |min| pixels_of(min, digit));
            let highest = pixels_of(
                options.max.unwrap_or(MAX_CHARACTERS).min(MAX_CHARACTERS),
                digit,
            );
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
