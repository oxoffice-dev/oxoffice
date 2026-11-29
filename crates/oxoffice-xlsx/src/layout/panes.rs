//! Panes: the freeze set 1 writes, and the split that is not frozen.

use oxoffice_xlsx_oxml::worksheet::{read_pane, remove_panes, split_panes};
use oxoffice_xlsx_oxml::{CellRef, reference::MAX_COLUMNS, reference::MAX_ROWS};

use crate::grid::default_column_width;
use crate::{Error, Result, Worksheet, WorksheetMut};

/// The most points of a split from the top-left of the window.
const MAX_SPLIT: f64 = 100_000.0;

/// How a sheet's first view is divided.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Panes {
    /// Rows and columns kept in view, and the first cell that scrolls.
    Frozen {
        rows: u32,
        columns: u32,
        top_left: CellRef,
    },
    /// A split that scrolls: points from the top-left of the window.
    Split { x: f64, y: f64 },
}

impl Worksheet<'_> {
    /// The panes of the first view, `None` for a view that has none.
    pub fn panes(&self) -> Result<Option<Panes>> {
        if self.require_cells().is_err() {
            return Ok(None);
        }
        let Some(views) = self.root_child("sheetViews")? else {
            return Ok(None);
        };
        Ok(read_pane(&views).map(|pane| {
            if pane.frozen {
                let (rows, columns) = (pane.y as u32, pane.x as u32);
                Panes::Frozen {
                    rows,
                    columns,
                    top_left: pane.top_left.unwrap_or(CellRef::new(rows, columns)),
                }
            } else {
                Panes::Split {
                    x: pane.x / 20.0,
                    y: pane.y / 20.0,
                }
            }
        }))
    }

    /// The cell under a point `x`, `y` points from the top-left of the grid,
    /// as the sheet's widths (in pixels of the Normal font's digit) and
    /// heights say.
    fn cell_at_point(&self, x: f64, y: f64) -> Result<CellRef> {
        let format = self.sheet_format()?;
        let digit = self.workbook.digit_pixels();
        let default_width = default_column_width(self.root_child("sheetFormatPr")?.as_ref(), digit);
        let points = |stored: f64| (stored * digit).round() * 0.75;
        let runs = self.column_dimensions()?;
        let mut edge = 0.0;
        let mut column = 0;
        while column + 1 < MAX_COLUMNS {
            let run = runs
                .iter()
                .find(|run| (run.first..=run.last).contains(&column));
            let width = match run {
                Some(run) if run.hidden => 0.0,
                Some(run) => points(run.stored_width.unwrap_or(default_width)),
                None => points(default_width),
            };
            edge += width;
            if edge > x {
                break;
            }
            column += 1;
        }
        let rows = self.row_dimensions()?;
        let (mut edge, mut row, mut at) = (0.0, 0u32, 0usize);
        while row + 1 < MAX_ROWS {
            while at < rows.len() && rows[at].row < row {
                at += 1;
            }
            let height = match rows.get(at).filter(|dimension| dimension.row == row) {
                Some(dimension) if dimension.hidden => 0.0,
                Some(dimension) => dimension.height.unwrap_or(format.default_row_height),
                None => format.default_row_height,
            };
            edge += height;
            if edge > y {
                break;
            }
            row += 1;
        }
        Ok(CellRef::new(row, column))
    }
}

impl WorksheetMut<'_> {
    /// Splits the view in panes that scroll, `x` and `y` points from the
    /// top-left of the window (0 for no split on that axis, not both). A
    /// freeze or a split the view had is replaced. The pane at the bottom
    /// right starts at the cell under the split, the view not scrolled.
    pub fn split_panes(&mut self, x: f64, y: f64) -> Result<()> {
        for (name, value) in [("x", x), ("y", y)] {
            if !value.is_finite() || !(0.0..=MAX_SPLIT).contains(&value) {
                return Err(Error::InvalidArgument(format!(
                    "a split {name} is a number of points from 0 to {MAX_SPLIT}, not {value}"
                )));
            }
        }
        if x == 0.0 && y == 0.0 {
            return Err(Error::InvalidArgument(
                "a split needs an x or a y above 0; remove_panes removes the panes".to_owned(),
            ));
        }
        self.require_worksheet("panes")?;
        let at = self.read().cell_at_point(x, y)?;
        let at = CellRef::new(
            if y > 0.0 { at.row } else { 0 },
            if x > 0.0 { at.column } else { 0 },
        );
        let prefix = self.prefix()?;
        let before = self.child("sheetViews")?;
        let after = split_panes(
            before.clone(),
            &prefix,
            (x * 20.0).round() as u32,
            (y * 20.0).round() as u32,
            at,
        );
        self.stage_child("sheetViews", &before, Some(after));
        Ok(())
    }

    /// Removes the panes of every view, frozen or split.
    pub fn remove_panes(&mut self) -> Result<()> {
        self.require_worksheet("panes")?;
        let before = self.child("sheetViews")?;
        let after = remove_panes(before.clone());
        self.stage_child("sheetViews", &before, after);
        Ok(())
    }
}
