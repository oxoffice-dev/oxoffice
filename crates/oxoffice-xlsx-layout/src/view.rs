//! What the sources of items read of a sheet: its input, its geometry, its
//! merges and a way to find the cell, and the style, at a position.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use oxoffice_xlsx_oxml::resolved_style::ResolvedStyle;
use oxoffice_xlsx_oxml::{CellRange, CellRef};

use crate::geometry::SheetGeometry;
use crate::input::{CellInput, SheetInput};
use crate::items::{StyleOverlay, overlaid};

pub struct SheetView<'a> {
    pub input: &'a SheetInput,
    pub geometry: &'a SheetGeometry,
    /// The merged ranges that remain after overlapping ones are dropped.
    pub merges: &'a [CellRange],
    pub normal: &'a ResolvedStyle,
    /// The overlays that change a cell's style (conditional formats, table
    /// styles), applied in order by [`SheetView::style_at`].
    overlays: &'a [Box<dyn StyleOverlay>],
    row_styles: HashMap<u32, &'a Arc<ResolvedStyle>>,
}

impl<'a> SheetView<'a> {
    pub fn new(
        input: &'a SheetInput,
        geometry: &'a SheetGeometry,
        merges: &'a [CellRange],
        normal: &'a ResolvedStyle,
        overlays: &'a [Box<dyn StyleOverlay>],
    ) -> Self {
        let row_styles = input
            .rows
            .iter()
            .filter_map(|record| record.style.as_ref().map(|style| (record.row, style)))
            .collect();
        SheetView {
            input,
            geometry,
            merges,
            normal,
            overlays,
            row_styles,
        }
    }

    /// The cell the sheet writes at a position.
    pub fn cell(&self, row: u32, column: u32) -> Option<&'a CellInput> {
        self.input
            .cells
            .binary_search_by_key(&(row, column), |cell| (cell.row, cell.column))
            .ok()
            .map(|at| &self.input.cells[at])
    }

    /// The cells the sheet writes in rows `first..=last`, in order.
    pub fn cells_in_rows(&self, first: u32, last: u32) -> &'a [CellInput] {
        let cells = &self.input.cells;
        let from = cells.partition_point(|cell| cell.row < first);
        let to = cells.partition_point(|cell| cell.row <= last);
        &cells[from..to]
    }

    /// The style a cell has before any overlay: its own, else its row's, else
    /// its column's.
    pub fn base_style_at(&self, row: u32, column: u32) -> Option<&'a ResolvedStyle> {
        if let Some(cell) = self.cell(row, column) {
            return Some(&cell.style);
        }
        if let Some(style) = self.row_styles.get(&row) {
            return Some(style);
        }
        self.input
            .columns
            .iter()
            .find(|record| (record.first..=record.last).contains(&column))
            .and_then(|record| record.style.as_deref())
    }

    /// The style a cell is drawn with: its base style, changed by the
    /// overlays. Everything that draws a cell reads its style here.
    pub fn style_at(&self, row: u32, column: u32) -> Option<Cow<'a, ResolvedStyle>> {
        let style = overlaid(self.overlays, row, column, self.base_style_at(row, column));
        if !self.input.right_to_left {
            return style;
        }
        // The layout of a sheet set right to left runs its columns the other
        // way and is mirrored whole at the end, so a border the file puts on
        // the left of a cell (as the page shows it) is laid on its right.
        style.map(|style| {
            let mut mirrored = style.into_owned();
            std::mem::swap(&mut mirrored.border.left, &mut mirrored.border.right);
            Cow::Owned(mirrored)
        })
    }

    /// The visible rows of `cells`, in order.
    pub fn visible_rows(&self, cells: &CellRange) -> Vec<u32> {
        (cells.first.row..=cells.last.row)
            .filter(|row| self.geometry.row_height(*row) > 0.0)
            .collect()
    }

    /// The visible columns of `cells`, in order.
    pub fn visible_columns(&self, cells: &CellRange) -> Vec<u32> {
        (cells.first.column..=cells.last.column)
            .filter(|column| self.geometry.column_width(*column) > 0.0)
            .collect()
    }

    /// The merged ranges that meet `cells`.
    pub fn merges_in(&self, cells: &CellRange) -> Vec<CellRange> {
        self.merges
            .iter()
            .filter(|merge| merge.intersects(cells))
            .copied()
            .collect()
    }

    /// The merged range that holds a cell, from `merges` (those that meet
    /// the region being drawn).
    pub fn merge_of(merges: &[CellRange], row: u32, column: u32) -> Option<CellRange> {
        let at = CellRef::new(row, column);
        merges.iter().find(|merge| merge.contains(at)).copied()
    }
}

/// The merged ranges of a sheet with the overlapping ones dropped, the first
/// written kept: Excel repairs such a file. Ranges of one cell are dropped.
pub fn kept_merges(merges: &[CellRange]) -> (Vec<CellRange>, usize) {
    let mut order: Vec<usize> = (0..merges.len())
        .filter(|at| merges[*at].first != merges[*at].last)
        .collect();
    order.sort_by_key(|at| (merges[*at].first.row, merges[*at].first.column, *at));
    let mut kept: Vec<usize> = Vec::new();
    let mut active: Vec<usize> = Vec::new();
    for at in order {
        active.retain(|other| merges[*other].last.row >= merges[at].first.row);
        let clash = active
            .iter()
            .copied()
            .find(|other| merges[*other].intersects(&merges[at]));
        match clash {
            None => {
                active.push(at);
                kept.push(at);
            }
            Some(other) if other > at => {
                active.retain(|value| *value != other);
                kept.retain(|value| *value != other);
                active.push(at);
                kept.push(at);
            }
            Some(_) => {}
        }
    }
    kept.sort_unstable();
    // A range of one cell is no merge and loses nothing; only the ones that
    // clashed are counted.
    let singles = merges
        .iter()
        .filter(|merge| merge.first == merge.last)
        .count();
    let dropped = merges.len() - singles - kept.len();
    (kept.into_iter().map(|at| merges[at]).collect(), dropped)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(text: &str) -> CellRange {
        CellRange::parse(text).unwrap()
    }

    #[test]
    fn overlapping_merges_keep_the_first_written() {
        let merges = [
            range("A1:B2"),
            range("B2:C3"),
            range("D1:E1"),
            range("A1:A1"),
            range("A2:A4"),
        ];
        let (kept, dropped) = kept_merges(&merges);
        assert_eq!(kept, vec![range("A1:B2"), range("D1:E1")]);
        // B2:C3 and A2:A4 clash with A1:B2; A1 alone is no merge and is not counted.
        assert_eq!(dropped, 2);
    }
}
