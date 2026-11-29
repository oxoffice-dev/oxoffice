//! A cell's whole style given to other cells: the target cells point at the
//! same cell format record (`s`), so the number format, font, fill, border,
//! alignment, protection, `quotePrefix` and the named cell style come along
//! and no record is written. Values, merged ranges and conditional formats
//! are not part of a cell's style and stay as they are.

use oxoffice_xlsx_oxml::styles::StyleList;

use crate::cell::Reference;
use crate::format::{Restyle, style_writes};
use crate::read::columns;
use crate::sheet::Worksheet;
use crate::write::{Region, StyleChange};
use crate::{Error, Result, WorksheetMut};

/// The sheet and the cell of a source: `A1` (this sheet), `Sheet2!A1`,
/// `'My Sheet'!$A$1`. A workbook named in brackets is refused.
fn split_source(from: &str) -> Result<(Option<String>, &str)> {
    let other_workbook = || {
        Error::Refused(format!(
            "{from:?} names another workbook: a style is copied from a cell of this workbook, open both and copy the parts with set_style"
        ))
    };
    if from.starts_with('[') {
        return Err(other_workbook());
    }
    let Some(quoted) = from.strip_prefix('\'') else {
        return Ok(match from.rsplit_once('!') {
            Some((sheet, cell)) => (Some(sheet.to_owned()), cell),
            None => (None, from),
        });
    };
    let mut name = String::new();
    let mut chars = quoted.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if c != '\'' {
            name.push(c);
        } else if matches!(chars.peek(), Some((_, '\''))) {
            name.push('\'');
            chars.next();
        } else if let Some(cell) = quoted[at + 1..].strip_prefix('!') {
            if name.starts_with('[') {
                return Err(other_workbook());
            }
            return Ok((Some(name), cell));
        } else {
            break;
        }
    }
    Err(Error::InvalidReference {
        reference: from.to_owned(),
    })
}

impl Worksheet<'_> {
    /// The cell format record of a cell: the one it writes, else its row's
    /// or its column's, else record 0.
    fn style_record(&self, row: u32, column: u32) -> Result<u32> {
        let rows = self.rows_in(row, row)?;
        let row = rows.get(&row);
        let written = row.and_then(|row| {
            columns(row)
                .into_iter()
                .find(|(own, _)| *own == column)
                .map(|(_, cell)| cell.s())
        });
        match written {
            Some(s) => Ok(s),
            None => self.absent_style(row, column),
        }
    }
}

impl WorksheetMut<'_> {
    /// Gives every cell of `to` the whole style of the cell `from` (`A1`, or
    /// `Sheet2!A1` and `'My Sheet'!A1` for a cell of another sheet of this
    /// workbook), at most 1,000,000 cells at once, whole columns (`A:C`) or
    /// rows (`2:5`) as [`WorksheetMut::set_style`] writes them.
    ///
    /// The cells point at the source's cell format record: its number format,
    /// font, fill, border, alignment, protection, `quotePrefix` and named
    /// cell style all come along, and no record is added. A source cell the
    /// sheet does not write gives its row's or its column's style. Values are
    /// not touched, and neither are merged ranges and conditional formats,
    /// which are not part of a cell's style. A cell of another workbook is
    /// refused.
    pub fn copy_style(&mut self, from: &str, to: &str) -> Result<()> {
        self.require_worksheet("cells")?;
        let (sheet, cell) = split_source(from)?;
        let Reference::Cell(cell) = Reference::parse(cell)? else {
            return Err(Error::InvalidArgument(format!(
                "copy_style copies the style of one cell such as \"A1\", not {from:?}"
            )));
        };
        let target = Reference::parse(to)?;
        let s = {
            let source = match &sheet {
                Some(name) => self
                    .workbook
                    .sheet(name)
                    .ok_or_else(|| Error::InvalidArgument(format!("no sheet is named {name:?}")))?,
                None => self.read(),
            };
            source.require_cells()?;
            source.style_record(cell.row, cell.column)?
        };
        // A record the cell formats do not have reads as the first one.
        let held = self
            .workbook
            .styles_xml()?
            .map_or(0, |styles| styles.list(StyleList::CellXfs).len());
        let s = if (s as usize) < held { s } else { 0 };
        if target.is_whole() {
            return self.restyle_whole(target, Restyle::Set(s));
        }
        let Some(rectangle) = target.clipped(None) else {
            return Ok(());
        };
        let writes = style_writes(rectangle, StyleChange::Set(s))?;
        self.apply(writes, Region::Cells, None)
    }
}
