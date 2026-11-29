//! The digit width and the line height of a font, in points, as the page
//! model has them (`PageModel`: a pixel is 0.75 point on Windows, a point on
//! the Mac).
//!
//! The Mac's table holds the (font, size) pairs the corpus and the probes
//! measured in Excel for Mac's own export (`metrics/measured.tsv`, one line
//! each with the PDF it was read from). Any other pair takes what the bundled
//! face gives at that size, rounded the way the measured pairs fit, and a
//! diagnostic names the pair: a table, not a formula that pretends to be
//! Excel's. Windows has no table: its digit is the face's at 96 dpi in whole
//! pixels and its row the line of the face with two pixels of padding, the
//! rules of the format and of Excel's own rows.

use std::collections::{BTreeSet, HashMap};

use oxoffice_layout::{FontId, FontManager};

use crate::model::PageModel;

/// `family<TAB>size<TAB>digit width<TAB>default row<TAB>text row<TAB>source`.
const MEASURED: &str = include_str!("../metrics/measured.tsv");

/// `normal family<TAB>normal size<TAB>text size<TAB>row<TAB>source`: the rows
/// of a text in the Normal font's own family, by Normal font (kit k11). The
/// probes were regular text: bold and italic take the same row until measured.
/// Calibri 12 and up equal `measured.tsv`; below the Normal size a row is the
/// Normal font's default (k11), where `measured.tsv` has the font's own.
const ROWS_BY_NORMAL: &str = include_str!("../metrics/rows-by-normal.tsv");

/// One measured pair.
#[derive(Clone, Debug, PartialEq)]
pub struct Measured {
    pub family: String,
    pub size: f64,
    /// The digit width when the font is the workbook's Normal font.
    pub digit_width: Option<f64>,
    /// The default row height when it is.
    pub default_row: Option<f64>,
    /// The height of a row whose tallest text is this font.
    pub text_row: Option<f64>,
}

/// The measured pairs of `metrics/measured.tsv`.
pub fn measured() -> Vec<Measured> {
    MEASURED
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .map(|line| {
            let mut fields = line.split('\t');
            let mut next = || fields.next().expect("a field of measured.tsv");
            Measured {
                family: next().to_owned(),
                size: next().parse().expect("a size"),
                digit_width: next().parse().ok(),
                default_row: next().parse().ok(),
                text_row: next().parse().ok(),
            }
        })
        .collect()
}

/// Measures fonts through the font manager and remembers each answer.
pub struct Metrics<'a> {
    pub(crate) fonts: &'a mut FontManager,
    table: Vec<Measured>,
    digits: HashMap<(String, u64), f64>,
    lines: HashMap<(String, u64, bool, bool), f64>,
    /// The workbook's Normal font, when known: its own family's rows are the
    /// ones measured in a workbook of that Normal font.
    normal: Option<(String, f64)>,
    by_normal: Vec<(String, f64, f64, f64)>,
    unmeasured: BTreeSet<String>,
    model: PageModel,
}

impl<'a> Metrics<'a> {
    pub fn new(fonts: &'a mut FontManager) -> Self {
        Metrics {
            fonts,
            table: measured(),
            digits: HashMap::new(),
            lines: HashMap::new(),
            normal: None,
            by_normal: ROWS_BY_NORMAL
                .lines()
                .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
                .map(|line| {
                    let mut fields = line.split('\t');
                    let mut next = || fields.next().expect("a field of rows-by-normal.tsv");
                    (
                        next().to_owned(),
                        next().parse().expect("a size"),
                        next().parse().expect("a size"),
                        next().parse().expect("a row"),
                    )
                })
                .collect(),
            unmeasured: BTreeSet::new(),
            model: PageModel::default(),
        }
    }

    /// Says whose Excel the measures are (Windows' unless told).
    #[must_use]
    pub fn with_model(mut self, model: PageModel) -> Self {
        self.model = model;
        self
    }

    /// Whose Excel the measures are.
    pub fn model(&self) -> PageModel {
        self.model
    }

    /// Says which font is the workbook's Normal font, so that a text in its
    /// family takes the row measured in a workbook of that Normal font.
    #[must_use]
    pub fn with_normal(mut self, family: &str, size: f64) -> Self {
        self.normal = Some((family.to_owned(), size));
        self
    }

    /// The font manager the measures are made with.
    pub fn fonts(&mut self) -> &mut FontManager {
        self.fonts
    }

    fn lookup(&self, family: &str, size: f64) -> Option<&Measured> {
        self.table.iter().find(|pair| {
            pair.family.eq_ignore_ascii_case(family) && (pair.size - size).abs() < 1e-6
        })
    }

    /// Whether the table holds any size of the family.
    pub(crate) fn knows_family(&self, family: &str) -> bool {
        self.table
            .iter()
            .any(|pair| pair.family.eq_ignore_ascii_case(family))
    }

    fn measured_digit(&self, family: &str, size: f64) -> Option<f64> {
        self.lookup(family, size)?.digit_width
    }

    fn measured_default_row(&self, family: &str, size: f64) -> Option<f64> {
        self.lookup(family, size)?.default_row
    }

    /// The height of a row of text in this font, measured or between two
    /// measured sizes of the family.
    fn measured_text_row(&self, family: &str, size: f64) -> Option<f64> {
        if let Some(height) = self.lookup(family, size).and_then(|pair| pair.text_row) {
            return Some(height);
        }
        let mut sizes: Vec<(f64, f64)> = self
            .table
            .iter()
            .filter(|pair| pair.family.eq_ignore_ascii_case(family))
            .filter_map(|pair| Some((pair.size, pair.text_row?)))
            .collect();
        sizes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let above = sizes.iter().position(|(measured, _)| *measured >= size)?;
        let below = above.checked_sub(1)?;
        let ((s0, h0), (s1, h1)) = (sizes[below], sizes[above]);
        Some((h0 + (h1 - h0) * (size - s0) / (s1 - s0)).round())
    }

    fn note(&mut self, what: &str, family: &str, size: f64) {
        self.unmeasured.insert(format!(
            "{what} of {family} {size} is not in the measured table: the width of the bundled face is used"
        ));
    }

    fn font(&mut self, family: &str, bold: bool, italic: bool) -> Option<FontId> {
        self.fonts
            .resolve_font_for_metrics(Some(family), bold, italic)
            .ok()
    }

    /// The width of a digit of the Normal font, in points: whole pixels of
    /// the model, the measured one on the Mac when the table holds the pair.
    pub fn digit_width(&mut self, family: &str, size: f64) -> f64 {
        if self.model == PageModel::Mac
            && let Some(width) = self.measured_digit(family, size)
        {
            return width;
        }
        let key = (family.to_ascii_lowercase(), size.to_bits());
        if let Some(width) = self.digits.get(&key) {
            return *width;
        }
        let advance = self
            .font(family, false, false)
            .map(|font| {
                ('0'..='9')
                    .filter_map(|digit| {
                        self.fonts
                            .shape_text(font, &digit.to_string(), size)
                            .ok()
                            .map(|shaped| shaped.width)
                    })
                    .fold(0.0, f64::max)
            })
            .unwrap_or(0.0);
        let width = self.model.digit_width(advance);
        self.digits.insert(key, width);
        if self.model == PageModel::Mac {
            self.note("the digit width", family, size);
        }
        width
    }

    /// The default height of a row of a workbook whose Normal font is this
    /// one, in points.
    pub fn default_row(&mut self, family: &str, size: f64) -> f64 {
        match self.measured_default_row(family, size) {
            Some(height) if self.model == PageModel::Mac => height,
            _ => self.line_height(family, size, false, false),
        }
    }

    /// The height of a row whose tallest text is this font, in points.
    pub fn line_height(&mut self, family: &str, size: f64, bold: bool, italic: bool) -> f64 {
        if self.model == PageModel::Mac
            && let Some((name, normal_size)) = &self.normal
            && name.eq_ignore_ascii_case(family)
            && let Some((_, _, _, row)) = self.by_normal.iter().find(|(normal, at, text, _)| {
                normal.eq_ignore_ascii_case(name)
                    && (at - normal_size).abs() < 1e-6
                    && (text - size).abs() < 1e-6
            })
        {
            return *row;
        }
        if self.model == PageModel::Mac
            && let Some(height) = self
                .measured_text_row(family, size)
                .or_else(|| self.measured_default_row(family, size))
        {
            return height;
        }
        let key = (family.to_ascii_lowercase(), size.to_bits(), bold, italic);
        if let Some(height) = self.lines.get(&key) {
            return *height;
        }
        // Excel fits a row on a 96 dpi screen: the line and two pixels of
        // padding, which the model draws (Windows 0.75 point a pixel, the Mac
        // 0.7 of it, whole).
        let line = self
            .font(family, bold, italic)
            .and_then(|font| self.fonts.word_line_metrics(font, size).ok())
            .map_or(size * 1.25, |metrics| {
                metrics.ascent + metrics.descent + metrics.line_gap
            });
        let height = self.model.fitted_row_height(line);
        self.lines.insert(key, height);
        if self.model == PageModel::Mac {
            self.note("the line height", family, size);
        }
        height
    }

    /// What the baseline sits above the bottom of a row for a font: its
    /// descent, rounded.
    pub fn baseline_rise(&mut self, family: &str, size: f64, bold: bool, italic: bool) -> f64 {
        self.font(family, bold, italic)
            .and_then(|font| self.fonts.word_line_metrics(font, size).ok())
            .map_or(size * 0.25, |metrics| metrics.descent)
            .round()
    }

    /// The diagnostics about pairs missing from the table, once each.
    pub fn diagnostics(&self) -> Vec<String> {
        self.unmeasured.iter().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_holds_the_measured_pairs_with_their_source() {
        let table = measured();
        assert!(table.iter().any(|pair| pair.family == "Calibri"
            && pair.size == 11.0
            && pair.digit_width == Some(6.0)
            && pair.default_row == Some(14.0)
            && pair.text_row.is_none()));
        assert!(table.iter().any(|pair| pair.family == "Calibri"
            && pair.size == 72.0
            && pair.text_row == Some(85.0)));
        assert!(
            MEASURED
                .lines()
                .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
                .all(|line| line.split('\t').count() == 6)
        );
    }

    /// The table is the Mac's reading of its own PDFs (`answers-Q02.md`,
    /// `answers-Q03.md`, kept beside it): every text row of Q03 and every digit
    /// width of Q02 is in `measured.tsv`.
    #[test]
    fn the_table_holds_what_the_answers_of_the_mac_say() {
        let table = measured();
        let cells = |line: &str| -> Vec<String> {
            line.trim_matches('|')
                .split('|')
                .map(|cell| cell.trim().to_owned())
                .collect()
        };
        // Q03, sheet "fonts": one row of heights for each size, a column for each font.
        let q03 = include_str!("../metrics/answers-Q03.md");
        let families: Vec<String> = q03
            .lines()
            .find(|line| line.starts_with("| size |"))
            .map(|line| cells(line)[1..].to_vec())
            .expect("the header of the fonts table");
        let mut checked = 0;
        for line in q03.lines().filter(|line| line.starts_with("| ")) {
            let fields = cells(line);
            let Ok(size) = fields[0].parse::<f64>() else {
                continue;
            };
            if fields.len() != families.len() + 1 || size <= 11.0 {
                // Up to 11 points a row prints at the 14 of the Normal font: no measure.
                continue;
            }
            for (family, height) in families.iter().zip(&fields[1..]) {
                let pair = table
                    .iter()
                    .find(|pair| pair.family == *family && pair.size == size)
                    .unwrap_or_else(|| panic!("{family} {size} is not in measured.tsv"));
                assert_eq!(
                    pair.text_row,
                    Some(height.parse().unwrap()),
                    "{family} {size}"
                );
                checked += 1;
            }
        }
        assert_eq!(checked, 6 * 22);
        // Q02: the digit is what the widths of 10 and 20 characters differ by.
        let q02 = include_str!("../metrics/answers-Q02.md");
        for line in q02
            .lines()
            .filter(|line| line.starts_with("| ") && line.contains("-"))
        {
            let fields = cells(line);
            if fields.len() < 10
                || !fields[0].starts_with(|c: char| c.is_ascii_lowercase())
                || fields[1] == "Normal font"
            {
                continue;
            }
            let (family, size) = fields[1].rsplit_once(' ').unwrap();
            let (c, d): (f64, f64) = (fields[4].parse().unwrap(), fields[5].parse().unwrap());
            let pair = table
                .iter()
                .find(|pair| pair.family == family && pair.size == size.parse::<f64>().unwrap())
                .unwrap_or_else(|| panic!("{family} {size} is not in measured.tsv"));
            assert_eq!(pair.digit_width, Some((d - c) / 10.0), "{family} {size}");
        }
    }

    /// Kit k11: the same Arial 12 is 15 in a Calibri workbook (`measured.tsv`) and 16 in one whose
    /// Normal font is Arial 10, and a text of another family keeps the Calibri-workbook rows.
    #[test]
    fn a_row_of_the_normal_fonts_own_family_takes_the_row_measured_in_that_normal_font() {
        let mut fonts = FontManager::new_deterministic().unwrap();
        let mut metrics = Metrics::new(&mut fonts)
            .with_normal("Arial", 10.0)
            .with_model(PageModel::Mac);
        assert_eq!(metrics.line_height("Arial", 12.0, false, false), 16.0);
        assert_eq!(metrics.line_height("Arial", 28.0, false, false), 35.0);
        assert_eq!(
            metrics.line_height("Aptos Narrow", 12.0, false, false),
            15.0
        );
        let mut metrics = Metrics::new(&mut fonts).with_model(PageModel::Mac);
        assert_eq!(metrics.line_height("Arial", 12.0, false, false), 15.0);
    }

    #[test]
    fn an_unmeasured_pair_takes_the_bundled_face_and_says_so() {
        let mut fonts = FontManager::new_deterministic().unwrap();
        let mut metrics = Metrics::new(&mut fonts).with_model(PageModel::Mac);
        assert_eq!(metrics.digit_width("Calibri", 11.0), 6.0);
        assert_eq!(metrics.default_row("Calibri", 11.0), 14.0);
        // `Q02`, row 1 of the probes (the label in the Normal font itself).
        for (family, size, row) in [
            ("Arial", 10.0, 13.0),
            ("Arial", 11.0, 14.0),
            ("Cambria", 11.0, 14.0),
            ("Calibri", 9.0, 12.0),
            ("Courier New", 10.0, 13.0),
        ] {
            assert_eq!(metrics.default_row(family, size), row, "{family} {size}");
            // A text of the Normal font's size, in a workbook of another Normal
            // font, takes the same row rather than the bundled face's.
            assert_eq!(metrics.line_height(family, size, false, false), row);
        }
        assert!(metrics.diagnostics().is_empty());
        // Measured, or between two measured sizes of the family.
        assert_eq!(metrics.line_height("Calibri", 14.0, true, false), 17.0);
        assert_eq!(metrics.line_height("Arial", 31.0, false, false), 35.0);
        assert!(metrics.diagnostics().is_empty());
        // Not measured: the bundled face, and a diagnostic.
        assert_eq!(metrics.line_height("Arial", 9.0, false, false), 11.0);
        assert_eq!(metrics.diagnostics().len(), 1);
        assert_eq!(metrics.digit_width("Segoe UI", 10.0), 5.0);
        assert_eq!(metrics.diagnostics().len(), 2);
    }

    /// Windows has no table: the digit is the face's at 96 dpi in whole pixels and a row
    /// is the line and two pixels, at 0.75 point each (what Excel for Windows shows: Calibri 11
    /// is 7 pixels and 15 points, Calibri 14 is 18.75, Arial 10 is 7 pixels and 12.75).
    #[test]
    fn windows_measures_a_digit_in_pixels_and_a_row_by_its_line_without_a_table() {
        let mut fonts = FontManager::new_deterministic().unwrap();
        let mut metrics = Metrics::new(&mut fonts).with_model(PageModel::Windows);
        for (family, size, digit, row) in [
            ("Calibri", 11.0, 7.0 * 0.75, 15.0),
            ("Calibri", 14.0, 9.0 * 0.75, 18.75),
            ("Arial", 10.0, 7.0 * 0.75, 12.75),
        ] {
            assert_eq!(metrics.digit_width(family, size), digit, "{family} {size}");
            assert_eq!(metrics.default_row(family, size), row, "{family} {size}");
            assert_eq!(metrics.line_height(family, size, false, false), row);
        }
        assert!(metrics.diagnostics().is_empty());
    }
}
