//! What a sheet shows around its cells: the grid lines of its view and the
//! colour of its tab.

use oxoffice_xlsx_oxml::worksheet::{read_show_gridlines, set_show_gridlines, set_tab_color};

use crate::format::argb;
use crate::{Error, Result, SheetKind, Worksheet, WorksheetMut};

impl Worksheet<'_> {
    /// Whether the first view shows the grid lines (`sheetView
    /// showGridLines`): true unless the sheet says otherwise, and for a sheet
    /// that holds no cells.
    pub fn show_gridlines(&self) -> Result<bool> {
        if self.require_cells().is_err() {
            return Ok(true);
        }
        Ok(self
            .root_child("sheetViews")?
            .is_none_or(|views| read_show_gridlines(&views)))
    }

    /// The colour of the sheet's tab as it shows, `RRGGBB` (a theme colour
    /// with its tint is resolved), or `None` for a tab with no colour of its
    /// own.
    pub fn tab_color(&self) -> Result<Option<String>> {
        if self.require_cells().is_err() {
            return Ok(None);
        }
        let color = self
            .root_child("sheetPr")?
            .and_then(|sheet_pr| sheet_pr.child("tabColor").cloned());
        let Some(color) = color else {
            return Ok(None);
        };
        Ok(self
            .workbook
            .style_table()?
            .color(Some(&color))
            .and_then(|color| color.rgb))
    }
}

impl WorksheetMut<'_> {
    /// Shows or hides the grid lines of the sheet's views.
    ///
    /// Written as Excel writes it: `showGridLines="0"` on every view to hide
    /// them, no attribute to show them (the default). What a view says
    /// otherwise (zoom, panes, selection) stays.
    pub fn set_show_gridlines(&mut self, show: bool) -> Result<()> {
        self.require_worksheet("grid lines")?;
        let prefix = self.prefix()?;
        let before = self.child("sheetViews")?;
        let after = set_show_gridlines(before.clone(), &prefix, show);
        self.stage_child("sheetViews", &before, after);
        Ok(())
    }

    /// Gives the sheet's tab a colour, `RRGGBB` with a leading `#` or not, or
    /// removes it (`None`).
    ///
    /// Written as `sheetPr/tabColor rgb`, `FF` and the six hex digits; a
    /// colour the tab had by theme, index or tint is replaced whole.
    pub fn set_tab_color(&mut self, color: Option<&str>) -> Result<()> {
        let color = color.map(|color| argb(color, "tab_color")).transpose()?;
        let kind = self.read().kind();
        if kind != SheetKind::Worksheet {
            return Err(Error::Refused(format!(
                "{:?} is a {}: a tab colour is written on worksheets only",
                self.name(),
                kind.as_str()
            )));
        }
        let prefix = self.prefix()?;
        let before = self.child("sheetPr")?;
        let after = set_tab_color(before.clone(), &prefix, color.as_deref());
        self.stage_child("sheetPr", &before, after);
        Ok(())
    }
}
