//! The grid of a sheet: column widths, row heights and frozen panes.

use oxoffice_xlsx_oxml::reference::{parse_column_span, parse_row_span};
use oxoffice_xlsx_oxml::worksheet::{CT_Row, set_column_width, set_frozen_panes};
use oxoffice_xlsx_oxml::{CellRef, Tag, qualified};

use crate::{Error, Result, Workbook, WorksheetMut};

/// The widest column Excel makes, in characters.
const MAX_COLUMN_WIDTH: f64 = 255.0;
/// The tallest row Excel makes, in points.
const MAX_ROW_HEIGHT: f64 = 409.5;
/// The most rows a call writes: a row an edit names is written even when it
/// holds nothing, so a span of the whole sheet is refused.
pub(crate) const MAX_ROWS_AT_ONCE: u32 = 100_000;

/// The width of a digit of the default font, in pixels: Calibri 11 and
/// Arial 10 at 96 dpi, Excel's usual, and what a workbook whose Normal font
/// cannot be measured takes. A column width counts characters of the Normal
/// font's digit, and the file stores them with the padding of five pixels.
const DEFAULT_DIGIT_WIDTH: f64 = 7.0;
const PADDING: f64 = 5.0;

impl Workbook {
    /// The width of a digit of the Normal font, in whole pixels at 96 dpi:
    /// the maximum digit width Excel stores column widths on (ECMA-376
    /// 18.3.1.13), 7 for Calibri 11, 9 for Arial 12. Measured as the render
    /// measures a digit, on the bundled faces so that it is the same on every
    /// machine (`Metrics::digit_pixels`); 7 when the Normal font cannot be
    /// read, and in a build without the `render` feature.
    pub(crate) fn digit_pixels(&self) -> f64 {
        #[cfg(feature = "render")]
        if let Ok(table) = self.style_table() {
            let font = &table.get(0).style.font;
            return crate::render::digit_pixels(
                font.name.as_deref().unwrap_or("Calibri"),
                font.size.unwrap_or(11.0),
            );
        }
        DEFAULT_DIGIT_WIDTH
    }
}

/// The `width` of a `col` that shows `characters` of a Normal font whose
/// digit is `digit` pixels wide (`Workbook::digit_pixels`), as Excel stores
/// it: whole pixels, five of padding, in 256ths of a digit. With a 7-pixel
/// digit 20 characters are `20.7109375`, the 8.43 of a new sheet `9.140625`;
/// with a 9-pixel one 20 characters are `20.5546875`.
pub(crate) fn stored_column_width(characters: f64, digit: f64) -> f64 {
    let pixels = if characters < 1.0 {
        (characters * (digit + PADDING) + 0.5).trunc()
    } else {
        (characters * digit + 0.5).trunc() + PADDING
    };
    (pixels / digit * 256.0).trunc() / 256.0
}

/// The characters a stored width shows, the inverse of
/// [`stored_column_width`]: the whole pixels the width is, less the padding,
/// in digits of the Normal font, to the two decimals Excel's Column Width
/// box shows. A width set in characters reads back as set when it was a
/// whole number of pixels (`20`, `8.43`); one between two pixels reads as
/// the pixel Excel stored (`12.3` as `12.29`).
pub(crate) fn characters_of_stored_width(stored: f64, digit: f64) -> f64 {
    let pixels = (stored * digit).round();
    let characters = if pixels < digit + PADDING {
        pixels / (digit + PADDING)
    } else {
        (pixels - PADDING) / digit
    };
    (characters * 100.0).round() / 100.0
}

/// The stored width of a column no `col` names: the sheet's
/// `defaultColWidth`, else its `baseColWidth` (8 by default) characters with
/// the padding, rounded up to a multiple of 8 pixels as Excel does: 8 gives
/// `9.140625` for a 7-pixel digit, the 8.43 of a new sheet.
pub(crate) fn default_column_width(
    format: Option<&oxoffice_xlsx_oxml::Element>,
    digit: f64,
) -> f64 {
    if let Some(width) = format.and_then(|format| format.tag.f64("defaultColWidth")) {
        return width;
    }
    let base = format
        .and_then(|format| format.tag.u32("baseColWidth"))
        .unwrap_or(8);
    let pixels = ((f64::from(base) * digit + PADDING) / 8.0).ceil() * 8.0;
    (pixels / digit * 256.0).trunc() / 256.0
}

fn invalid(message: String) -> Error {
    Error::InvalidArgument(message)
}

impl WorksheetMut<'_> {
    /// Sets the width of columns, in characters: `"A"`, or `"A:C"` for
    /// several.
    ///
    /// The width is what Excel's Column Width box shows for the workbook's
    /// Normal font (a digit of Calibri 11 or Arial 10 is 7 pixels wide, of
    /// Arial 12 9), from just above 0 to 255. The file stores it on whole
    /// pixels of that digit with the padding Excel adds (`20` is written
    /// `20.7109375` for a 7-pixel digit) and `customWidth`, so every pixel
    /// width can be written. The digit is measured on the bundled twin of
    /// the Normal font that has the font's metrics (Calibri, Cambria, Arial,
    /// Times New Roman and Courier New have one); any other Normal font takes
    /// the digit of the fallback face, an estimate, and a build without the
    /// `render` feature counts every font as 7 pixels. The `col` spans the
    /// columns cross are cut and keep their style and what else they say,
    /// except `bestFit`, which a width set by hand ends. A width of 0 hides
    /// a column, which is not written yet, and is refused.
    pub fn set_column_width(&mut self, columns: &str, width: f64) -> Result<()> {
        let (first, last) = parse_column_span(columns).ok_or_else(|| {
            invalid(format!(
                "{columns:?} is not a column or columns such as B or A:C"
            ))
        })?;
        if !width.is_finite() || !(0.0..=MAX_COLUMN_WIDTH).contains(&width) {
            return Err(invalid(format!(
                "a column width is a number of characters from 0 to {MAX_COLUMN_WIDTH}, not {width}"
            )));
        }
        if width == 0.0 {
            return Err(invalid(
                "a width of 0 would hide the columns, which is not written yet: give a width above 0"
                    .to_owned(),
            ));
        }
        self.require_worksheet("columns")?;
        let digit = self.workbook.digit_pixels();
        let prefix = self.prefix()?;
        let before = self.child("cols")?;
        let after = set_column_width(
            before.clone(),
            &prefix,
            first,
            last,
            stored_column_width(width, digit),
        );
        self.stage_child("cols", &before, Some(after));
        Ok(())
    }

    /// Sets the height of rows, in points: `"3"`, or `"2:5"` for several.
    ///
    /// From just above 0 to 409.5, with `customHeight`; a row the sheet
    /// does not hold is written, with nothing in it. At most 100,000 rows
    /// at once. A height of 0 hides a row, which is not written yet, and is
    /// refused.
    pub fn set_row_height(&mut self, rows: &str, height: f64) -> Result<()> {
        let (first, last) = parse_row_span(rows)
            .ok_or_else(|| invalid(format!("{rows:?} is not a row or rows such as 3 or 2:5")))?;
        if !height.is_finite() || !(0.0..=MAX_ROW_HEIGHT).contains(&height) {
            return Err(invalid(format!(
                "a row height is a number of points from 0 to {MAX_ROW_HEIGHT}, not {height}"
            )));
        }
        if height == 0.0 {
            return Err(invalid(
                "a height of 0 would hide the rows, which is not written yet: give a height above 0"
                    .to_owned(),
            ));
        }
        if last - first >= MAX_ROWS_AT_ONCE {
            return Err(Error::Refused(format!(
                "{rows:?} names {} rows, and at most {MAX_ROWS_AT_ONCE} are written at once",
                last - first + 1
            )));
        }
        self.require_worksheet("rows")?;
        let prefix = self.prefix()?;
        let existing = self.rows_in(first, last)?;
        let changes = (first..=last)
            .map(|number| {
                let before = existing.get(&number).cloned();
                let mut after = before.clone().unwrap_or_else(|| {
                    let mut tag = Tag::new(&qualified(&prefix, "row"));
                    tag.set("r", Some(&(number + 1).to_string()));
                    CT_Row {
                        tag,
                        children: Vec::new(),
                    }
                });
                after.tag.set_f64("ht", Some(height));
                after.tag.set_bool("customHeight", Some(true));
                (number, before, after)
            })
            .collect();
        self.stage_rows(changes);
        Ok(())
    }

    /// Freezes the panes above and left of `cell` (`"B2"` keeps row 1 and
    /// column A in view), or removes the frozen panes (`None`).
    ///
    /// Written as Excel writes a freeze at the cursor: the split, the first
    /// cell that scrolls, the active pane, and the cursor in it. Any pane
    /// and selection the view had is replaced; a split that is not frozen
    /// is left alone when removing. `A1` has nothing above or left of it
    /// and is refused.
    pub fn freeze_panes(&mut self, cell: Option<&str>) -> Result<()> {
        let at = cell
            .map(|text| {
                let at = CellRef::parse(text)
                    .ok_or_else(|| invalid(format!("{text:?} is not a cell such as B2")))?;
                if at == CellRef::new(0, 0) {
                    return Err(invalid(
                        "A1 has no rows above it and no columns left of it to freeze: give a cell below or right of it, or None to remove the panes"
                            .to_owned(),
                    ));
                }
                Ok(at)
            })
            .transpose()?;
        self.require_worksheet("panes")?;
        let prefix = self.prefix()?;
        let before = self.child("sheetViews")?;
        let after = set_frozen_panes(before.clone(), &prefix, at);
        self.stage_child("sheetViews", &before, after);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_width_in_characters_is_stored_as_excel_stores_it() {
        for (characters, stored) in [
            (8.43, 9.140625),
            (10.0, 10.7109375),
            (20.0, 20.7109375),
            (12.3, 13.0),
            (255.0, 255.7109375),
            (0.5, 0.85546875),
        ] {
            assert_eq!(stored_column_width(characters, 7.0), stored, "{characters}");
        }
        let format = |xml: &str| oxoffice_xlsx_oxml::Element::parse(xml.as_bytes()).unwrap();
        for (format, width) in [
            (None, 9.140625),
            (
                Some(format(r#"<sheetFormatPr baseColWidth="10"/>"#)),
                11.42578125,
            ),
            (
                Some(format(r#"<sheetFormatPr defaultColWidth="12.5"/>"#)),
                12.5,
            ),
        ] {
            assert_eq!(
                default_column_width(format.as_ref(), 7.0),
                width,
                "{format:?}"
            );
        }
    }
}
