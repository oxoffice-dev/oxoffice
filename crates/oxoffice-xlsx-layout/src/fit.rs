//! The rows cell text makes taller: wrapped lines, rotated text and the
//! largest font of a rich text. A row that states its height keeps it; the
//! others take the tallest of what their cells need.

use oxoffice_xlsx_oxml::resolved_style::Font;

use crate::cell_text::{lines, shape};
use crate::input::{CellInput, ValueKind};
use crate::items::{Diagnostics, FitContext, RowFitter};
use crate::metrics::Metrics;

/// Fits a row to its wrapped, rotated and rich text.
pub struct TextFitter;

impl RowFitter for TextFitter {
    fn fit(
        &mut self,
        context: &FitContext<'_>,
        metrics: &mut Metrics<'_>,
        cells: &[&CellInput],
    ) -> Option<f64> {
        let mut tallest: Option<f64> = None;
        for cell in cells {
            let textual = !matches!(
                cell.kind,
                ValueKind::Number | ValueKind::Boolean | ValueKind::Error | ValueKind::Empty
            );
            if !textual || context.is_merged(cell.row, cell.column) {
                continue;
            }
            let alignment = &cell.style.alignment;
            let wrap = alignment.wrap_text && alignment.text_rotation == 0;
            if !wrap && alignment.text_rotation == 0 && cell.runs.is_empty() {
                continue;
            }
            let runs: Vec<(&str, Font)> = if cell.runs.is_empty() {
                vec![(cell.text.as_str(), cell.style.font.clone())]
            } else {
                cell.runs
                    .iter()
                    .map(|run| (run.text.as_str(), run.font.clone()))
                    .collect()
            };
            let mut sink = Diagnostics::default();
            let mut pieces = Vec::new();
            for (text, font) in runs {
                if let Some(piece) = shape(metrics, context.normal, &font, None, text, &mut sink)
                    && !text.is_empty()
                {
                    pieces.push(piece);
                }
            }
            if pieces.is_empty() {
                continue;
            }
            let width = context.cell_width(cell.row, cell.column)
                - 5.0
                - f64::from(alignment.indent) * context.digit_width * f64::from(u8::from(wrap));
            let height = if alignment.text_rotation != 0 {
                let one = lines(&pieces, width, false);
                let line = &one[0];
                if alignment.text_rotation == 255 {
                    let characters: usize = pieces.iter().map(|piece| piece.chars.len()).sum();
                    line.height * characters as f64
                } else {
                    let turn = if alignment.text_rotation <= 90 {
                        f64::from(alignment.text_rotation)
                    } else {
                        f64::from(alignment.text_rotation - 90)
                    };
                    let (sin, cos) = turn.to_radians().sin_cos();
                    (line.trimmed_width() * sin + line.height * cos).round()
                }
            } else {
                let all = lines(&pieces, width, wrap);
                let sum: f64 = all.iter().map(|line| line.height).sum();
                // Each line after the first adds the model's extra to its height
                // (the Mac's rows: 14, 29, 44, 59 for Calibri 11).
                sum + (all.len() - 1) as f64 * metrics.model().extra_line()
            };
            tallest = Some(tallest.map_or(height, |other| other.max(height)));
        }
        tallest
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::SheetGeometry;
    use crate::input::{ColumnRecord, SheetInput};
    use oxoffice_layout::FontManager;
    use std::sync::Arc;

    /// Excel's rows for Calibri 11: 14 for a line, then 15 more for each
    /// line that wraps (`render-text`, `Overflow`: four lines are 59), and a
    /// merged cell does not fit its row.
    #[test]
    fn a_wrapped_text_makes_its_row_as_tall_as_its_lines_and_a_merged_one_none() {
        let mut style = crate::tests::blank_style();
        style.alignment.wrap_text = true;
        let style = Arc::new(style);
        let cell = |row: u32, text: &str| CellInput {
            row,
            column: 0,
            text: text.to_owned(),
            kind: ValueKind::Text,
            style: style.clone(),
            ..CellInput::default()
        };
        let sheet = SheetInput {
            name: "S".to_owned(),
            columns: vec![ColumnRecord {
                first: 0,
                last: 0,
                width: Some(10.7109375),
                ..ColumnRecord::default()
            }],
            cells: vec![
                cell(0, "short"),
                cell(1, "line one\nline two"),
                cell(2, "a\nb\nc"),
                cell(3, "A long text that overflows its cell"),
                cell(4, "merged merged merged merged merged"),
            ],
            merges: vec![oxoffice_xlsx_oxml::CellRange::parse("A5:B5").unwrap()],
            ..SheetInput::default()
        };
        let mut fonts = FontManager::new_deterministic().unwrap();
        let mut metrics = Metrics::new(&mut fonts).with_model(crate::PageModel::Mac);
        let normal = crate::tests::blank_style();
        let columns = SheetGeometry::columns(&sheet, 6.0, crate::PageModel::Mac);
        assert_eq!(columns.size(0), 64.0);
        let (merges, _) = crate::kept_merges(&sheet.merges);
        let mut fitters: Vec<Box<dyn RowFitter>> = vec![Box::new(TextFitter)];
        let rows = SheetGeometry::rows(
            &sheet,
            &mut metrics,
            &normal,
            &merges,
            &columns,
            6.0,
            &mut fitters,
        );
        assert_eq!(
            (0..5).map(|row| rows.size(row)).collect::<Vec<_>>(),
            [14.0, 29.0, 44.0, 59.0, 14.0]
        );
    }
}
