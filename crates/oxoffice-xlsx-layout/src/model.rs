//! The page model: whose pages the render lays out, Excel for Windows' or
//! Excel for Mac's.
//!
//! The two do not size a sheet alike. Windows draws a pixel of its 96 dpi
//! grid as 0.75 point, stores a row height in the points it draws, and the
//! digit of Calibri 11 is 7 pixels wide. The Mac exports a pixel as one
//! point, draws 0.7 of the height a row is stored with, and the digit of
//! Calibri 11 is 6 of those points (the table of `metrics/measured.tsv`, read
//! from its own PDFs). Every constant that tells them apart lives here; the
//! geometry, the metrics and the fit ask the model.
//!
//! The text insets (3 and 2 points), the thickness of a line and the pixel of
//! a gridline are the same in both: nothing says yet that Windows moves them.

use std::fmt;
use std::str::FromStr;

use crate::geometry::{MAX_ROW_HEIGHT, column_pixels, mac_row_height};

/// The padding of a column, in pixels (ECMA-376 18.3.1.13).
const PADDING: f64 = 5.0;

/// Whose Excel the pages are: Windows by default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PageModel {
    /// Excel for Windows: columns by the formula of the format at the digit
    /// of the default font at 96 dpi, a pixel is 0.75 point, a stored row
    /// height is the point it draws.
    #[default]
    Windows,
    /// Excel for Mac: a pixel is a point, a row is drawn at 0.7 of the
    /// pixels of its stored height.
    Mac,
}

impl PageModel {
    /// The name the options take: `windows` or `mac`.
    pub const fn name(self) -> &'static str {
        match self {
            PageModel::Windows => "windows",
            PageModel::Mac => "mac",
        }
    }

    /// The points a pixel of the grid is drawn at.
    pub const fn pixel(self) -> f64 {
        match self {
            PageModel::Windows => 0.75,
            PageModel::Mac => 1.0,
        }
    }

    /// The width of a digit in points from the advance of the widest digit of
    /// the face, in points: whole pixels, the way a screen at 96 dpi measures
    /// it on Windows (7 pixels for Calibri 11), whole points on the Mac.
    pub fn digit_width(self, advance: f64) -> f64 {
        self.glyph_advance(advance).max(self.pixel())
    }

    /// A glyph advance in points, whole pixels of the model (Excel advances a
    /// glyph by the face's advance at the size, rounded, no kerning): whole
    /// points on the Mac, whole 96 dpi pixels on Windows.
    pub fn glyph_advance(self, advance: f64) -> f64 {
        let pixel = self.pixel();
        (advance / pixel).round() * pixel
    }

    /// The width in points of a column stored with `stored` (ECMA-376
    /// 18.3.1.13), its digit being `digit` points wide: `trunc(((256 w +
    /// trunc(128 / mdw)) / 256) mdw)` pixels.
    pub fn column_width(self, stored: f64, digit: f64) -> f64 {
        column_pixels(stored, self.digit_pixels(digit)) * self.pixel()
    }

    /// The width in points of a column no width names: `baseColWidth`
    /// characters and the padding, which Excel for Windows rounds up to a
    /// multiple of 8 pixels (8 characters of a 7-pixel digit are the 64
    /// pixels, 8.43 characters, of a new sheet).
    pub fn default_column_width(self, base: u32, digit: f64) -> f64 {
        let pixels = f64::from(base) * self.digit_pixels(digit) + PADDING;
        match self {
            PageModel::Windows => (pixels / 8.0).ceil() * 8.0 * self.pixel(),
            PageModel::Mac => pixels.trunc(),
        }
    }

    /// The pixels a width in points takes, whole and upward.
    pub fn pixels_of(self, points: f64) -> f64 {
        (points / self.pixel()).ceil()
    }

    /// The height in points a row stored with `stored` is drawn at.
    pub fn drawn_row_height(self, stored: f64) -> f64 {
        match self {
            PageModel::Windows => stored,
            PageModel::Mac => mac_row_height(stored),
        }
    }

    /// The `ht` to store for a row that draws `drawn` points tall (the inverse
    /// of [`PageModel::drawn_row_height`], in the points Excel for Windows
    /// writes).
    pub fn written_row_height(self, drawn: f64) -> f64 {
        match self {
            PageModel::Windows => drawn,
            PageModel::Mac => ((drawn / 0.7 - 1e-9).ceil()) * 0.75,
        }
    }

    /// The height of a row fitted to a text whose line (ascent, descent and
    /// gap of its face) is `line` points: the line on a 96 dpi screen and two
    /// pixels of padding (Calibri 11 is 18 + 2 pixels, 15 points on Windows
    /// and 14 on the Mac; Calibri 14 is 23 + 2, 18.75 and 17).
    pub fn fitted_row_height(self, line: f64) -> f64 {
        let pixels = (line * 4.0 / 3.0).round() + 2.0;
        match self {
            PageModel::Windows => pixels * 0.75,
            PageModel::Mac => (pixels * 0.7).floor(),
        }
    }

    /// What each wrapped line after the first adds to the sum of the line
    /// heights of a fitted row: a point on the Mac (14, 29, 44, 59 for
    /// Calibri 11), nothing on Windows (15, 30, 45, 60).
    pub const fn extra_line(self) -> f64 {
        match self {
            PageModel::Windows => 0.0,
            PageModel::Mac => 1.0,
        }
    }

    /// The tallest a row is drawn.
    pub fn tallest_row(self) -> f64 {
        self.drawn_row_height(MAX_ROW_HEIGHT)
    }

    /// A digit of `digit` points in whole pixels.
    fn digit_pixels(self, digit: f64) -> f64 {
        (digit / self.pixel()).round().max(1.0)
    }
}

impl fmt::Display for PageModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for PageModel {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        match text.trim().to_ascii_lowercase().as_str() {
            "windows" => Ok(PageModel::Windows),
            "mac" => Ok(PageModel::Mac),
            other => Err(format!(
                "{other:?} is not an Excel to lay pages out as: windows or mac"
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_that_names_no_width_is_the_default_of_the_model() {
        // The widths of #774 are in `geometry.rs`; a new sheet's 8.43 characters are 64 pixels on Windows
        // (61 rounded up to a multiple of 8), 53 points on the Mac.
        assert_eq!(
            PageModel::Windows.default_column_width(8, 5.25),
            64.0 * 0.75
        );
        assert_eq!(PageModel::Windows.column_width(9.140625, 5.25), 64.0 * 0.75);
        assert_eq!(PageModel::Mac.default_column_width(8, 6.0), 53.0);
        assert_eq!(PageModel::Mac.column_width(9.140625, 6.0), 55.0);
    }

    #[test]
    fn a_row_is_drawn_as_stored_on_windows_and_at_seven_tenths_on_the_mac() {
        for (model, stored, drawn) in [
            (PageModel::Windows, 15.75, 15.75),
            (PageModel::Windows, 30.0, 30.0),
            (PageModel::Mac, 15.75, 14.0),
            (PageModel::Mac, 30.0, 28.0),
        ] {
            assert_eq!(model.drawn_row_height(stored), drawn, "{model} {stored}");
        }
        // Calibri 11 (line 13.43) and 14 (17.09) fitted.
        for (model, line, fitted) in [
            (PageModel::Windows, 13.43, 15.0),
            (PageModel::Windows, 17.09, 18.75),
            (PageModel::Mac, 13.43, 14.0),
            (PageModel::Mac, 17.09, 17.0),
        ] {
            assert_eq!(model.fitted_row_height(line), fitted, "{model} {line}");
        }
    }

    #[test]
    fn a_width_and_a_height_written_draw_as_they_were_fitted() {
        for model in [PageModel::Windows, PageModel::Mac] {
            for drawn in [14.0, 17.0, 28.0] {
                assert!(model.drawn_row_height(model.written_row_height(drawn)) >= drawn);
            }
            assert_eq!(model.pixels_of(model.pixel() * 64.0), 64.0);
        }
    }

    #[test]
    fn the_options_name_the_model() {
        assert_eq!("Windows".parse::<PageModel>(), Ok(PageModel::Windows));
        assert_eq!("mac".parse::<PageModel>(), Ok(PageModel::Mac));
        assert!("linux".parse::<PageModel>().is_err());
        assert_eq!(PageModel::default(), PageModel::Windows);
    }
}
