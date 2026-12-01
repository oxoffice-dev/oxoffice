//! A cell's whole style given to other cells: the target cells point at the
//! same cell format record (`s`), so the number format, font, fill, border,
//! alignment, protection, `quotePrefix` and the named cell style come along
//! and no record is written. Values, merged ranges and conditional formats
//! are not part of a cell's style and stay as they are.

use std::collections::HashMap;

use oxoffice_xlsx_oxml::CellRange;
use oxoffice_xlsx_oxml::styles::StyleList;

use crate::cell::Reference;
use crate::format::{Restyle, check_styled_count, style_writes, style_writes_by};
use crate::read::{absent_style_in, columns};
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
    /// The cell format record of every cell of `range`, row by row: the one
    /// a cell writes, else its row's or its column's, else record 0.
    fn style_records(&self, range: CellRange) -> Result<Vec<u32>> {
        let rows = self.rows_in(range.first.row, range.last.row)?;
        // Read once: every absent cell asks for them.
        let column_styles = self.column_styles()?;
        let mut records = Vec::new();
        for row in range.first.row..=range.last.row {
            let held = rows.get(&row);
            let written: HashMap<u32, u32> = held
                .map(|held| {
                    columns(held)
                        .into_iter()
                        .map(|(column, cell)| (column, cell.s()))
                        .collect()
                })
                .unwrap_or_default();
            for column in range.first.column..=range.last.column {
                records.push(match written.get(&column) {
                    Some(&s) => s,
                    None => absent_style_in(held, column, &column_styles),
                });
            }
        }
        Ok(records)
    }
}

/// How many rows and columns a rectangle has.
fn shape(range: CellRange) -> (u32, u32) {
    (
        range.last.row - range.first.row + 1,
        range.last.column - range.first.column + 1,
    )
}

fn plural(count: u32, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}

fn describe(range: CellRange) -> String {
    let (rows, columns) = shape(range);
    format!(
        "{range} ({} by {})",
        plural(rows, "row"),
        plural(columns, "column")
    )
}

impl WorksheetMut<'_> {
    /// Gives every cell of `to` the whole style of `from`: one cell (`A1`, or
    /// `Sheet2!A1` and `'My Sheet'!A1` for a cell of another sheet of this
    /// workbook) for every cell of `to`, whole columns (`A:C`) or rows
    /// (`2:5`) as [`WorksheetMut::set_style`] writes them, or a rectangle
    /// (`A5:H5`, `Template!A5:H9`) for a rectangle of the same shape or a
    /// whole multiple of it in each direction (`A20:H22` from `A5:H5`): each
    /// target cell takes the style of the source cell at the same offset
    /// modulo the source's shape, so the pattern tiles as Excel's paste of
    /// formats does. Any other shape, and whole rows or columns beside a
    /// rectangle, are refused. At most 1,000,000 cells at once.
    ///
    /// The cells point at the source's cell format record: its number format,
    /// font, fill, border, alignment, protection, `quotePrefix` and named
    /// cell style all come along, and no record is added. A source cell the
    /// sheet does not write gives its row's or its column's style. Source
    /// and target may overlap: every source record is read before one is
    /// written. Values are not touched, and neither are merged ranges and
    /// conditional formats, which are not part of a cell's style. A cell of
    /// another workbook is refused.
    pub fn copy_style(&mut self, from: &str, to: &str) -> Result<()> {
        self.require_worksheet("cells")?;
        let (sheet, source) = split_source(from)?;
        let source = Reference::parse(source)?;
        let target = Reference::parse(to)?;
        let source = match source {
            Reference::Cell(cell) => CellRange::new(cell, cell),
            Reference::Range(range) => range,
            Reference::Columns(..) | Reference::Rows(..) => {
                return Err(Error::InvalidArgument(format!(
                    "copy_style copies the style of cells such as \"A5\" or \"A5:H5\", not of whole rows or columns ({from:?})"
                )));
            }
        };
        let single = source.first == source.last;
        let tiles = if single {
            None
        } else {
            match target {
                Reference::Range(range) => {
                    let (rows, columns) = (shape(source), shape(range));
                    if columns.0 % rows.0 != 0 || columns.1 % rows.1 != 0 {
                        return Err(Error::InvalidArgument(format!(
                            "copy_style gives {} a target of the same shape or a whole multiple of it, not {}",
                            describe(source),
                            describe(range)
                        )));
                    }
                    Some(range)
                }
                Reference::Cell(_) => {
                    return Err(Error::InvalidArgument(format!(
                        "copy_style gives {} a target of the same shape or a whole multiple of it, not {to:?} (one cell): name the whole target range",
                        describe(source)
                    )));
                }
                Reference::Columns(..) | Reference::Rows(..) => {
                    return Err(Error::InvalidArgument(format!(
                        "copy_style gives the cells {from:?} to cells, not to whole rows or columns ({to:?}): name the target cells"
                    )));
                }
            }
        };
        let (records, held) = {
            let sheet_read = match &sheet {
                Some(name) => self
                    .workbook
                    .sheet(name)
                    .ok_or_else(|| Error::InvalidArgument(format!("no sheet is named {name:?}")))?,
                None => self.read(),
            };
            sheet_read.require_cells()?;
            check_styled_count(source)?;
            let held = self
                .workbook
                .styles_xml()?
                .map_or(0, |styles| styles.list(StyleList::CellXfs).len());
            (sheet_read.style_records(source)?, held)
        };
        // A record the cell formats do not have reads as the first one.
        let known = |s: u32| if (s as usize) < held { s } else { 0 };
        if single {
            let s = known(records[0]);
            if target.is_whole() {
                return self.restyle_whole(target, Restyle::Set(s));
            }
            let Some(rectangle) = target.clipped(None) else {
                return Ok(());
            };
            let writes = style_writes(rectangle, StyleChange::Set(s))?;
            return self.apply(writes, Region::Cells, None);
        }
        let Some(rectangle) = tiles else {
            return Ok(());
        };
        let (rows, columns) = shape(source);
        let writes = style_writes_by(rectangle, |at| {
            let row = (at.row - rectangle.first.row) % rows;
            let column = (at.column - rectangle.first.column) % columns;
            StyleChange::Set(known(records[(row * columns + column) as usize]))
        })?;
        self.apply(writes, Region::Cells, None)
    }
}
