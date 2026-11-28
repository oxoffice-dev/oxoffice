//! The block a sort works on: what `Target` and the spec make of it, and
//! the cases a sort refuses.

use oxoffice_xlsx_oxml::reference::{column_letters, parse_column_span};
use oxoffice_xlsx_oxml::{CellRange, CellRef, Element};

use super::{ColumnKey, MAX_KEYS, SortSpec};
use crate::filter::Target;
use crate::tables::TablePart;
use crate::{Error, Result, SheetKind, WorksheetMut};

/// Where the sort is remembered.
pub(super) enum Place {
    /// The `autoFilter` of the sheet.
    Sheet,
    /// A table (its `autoFilter` when it has one, else the part).
    Table(TablePart),
    /// The sheet's own `sortState`.
    Free,
}

/// The rows and columns a sort works on.
pub(super) struct Block {
    pub(super) place: Place,
    /// The header row, 0-based, when the block has one.
    pub(super) header: Option<u32>,
    /// The body rows, 0-based, both included.
    pub(super) first: u32,
    pub(super) last: u32,
    /// The columns, 0-based, both included.
    pub(super) columns: (u32, u32),
}

impl Block {
    /// The body, every column of the block.
    pub(super) fn body(&self) -> CellRange {
        CellRange::new(
            CellRef::new(self.first, self.columns.0),
            CellRef::new(self.last, self.columns.1),
        )
    }

    /// The block with its header row.
    pub(super) fn whole(&self) -> CellRange {
        let mut range = self.body();
        if let Some(header) = self.header {
            range.first.row = header;
        }
        range
    }
}

fn refused<T>(message: String) -> Result<T> {
    Err(Error::Refused(message))
}

/// The body of a table: under its header, over its totals row.
fn table_body(found: &TablePart) -> Result<(CellRange, CellRange)> {
    let table = &found.table;
    let range = table.range().ok_or_else(|| Error::MalformedPart {
        part: found.part.clone(),
        message: "the table has no range".to_owned(),
    })?;
    if table.header_row_count() == 0 {
        return refused(format!(
            "table {} has no header row: a sort needs one",
            table.display_name()
        ));
    }
    let end = range.last.row.saturating_sub(table.totals_row_count());
    if end <= range.first.row {
        return refused(format!("table {} has no row to sort", table.display_name()));
    }
    Ok((
        range,
        CellRange::new(
            CellRef::new(range.first.row + 1, range.first.column),
            CellRef::new(end, range.last.column),
        ),
    ))
}

impl WorksheetMut<'_> {
    /// The block `target` and `spec` name; the keys are resolved apart.
    pub(super) fn sort_block(&self, target: Target<'_>, spec: &SortSpec) -> Result<Block> {
        if self.read().kind() != SheetKind::Worksheet {
            return refused(format!(
                "{:?} is a {}, which has no rows to sort",
                self.name(),
                self.read().kind().as_str()
            ));
        }
        let tables: Vec<TablePart> = self
            .workbook
            .table_parts()
            .into_iter()
            .filter(|found| found.position == self.position)
            .collect();
        match target {
            Target::Table(name) => {
                let found = self
                    .workbook
                    .table_named(name)
                    .ok_or_else(|| Error::InvalidArgument(format!("no table is named {name:?}")))?;
                if found.position != self.position {
                    return Err(Error::InvalidArgument(format!(
                        "table {name:?} is on sheet {:?}, not on {:?}",
                        self.workbook.sheets[found.position].name,
                        self.name()
                    )));
                }
                if !spec.header {
                    return refused(format!(
                        "the first row of table {name} is its header: set header to true"
                    ));
                }
                let (range, body) = table_body(&found)?;
                Ok(Block {
                    place: Place::Table(found),
                    header: Some(range.first.row),
                    first: body.first.row,
                    last: body.last.row,
                    columns: (body.first.column, body.last.column),
                })
            }
            Target::Sheet => {
                let Some(filter) = self.child("autoFilter")? else {
                    return refused(format!(
                        "{:?} has no filter: sort a range, or set_autofilter first",
                        self.name()
                    ));
                };
                if !spec.header {
                    return refused(
                        "the first row of a filter is its header: set header to true".to_owned(),
                    );
                }
                let range = filter_range(&filter)?;
                if range.last.row == range.first.row {
                    return refused(format!("the filter {range} has no row to sort"));
                }
                Ok(Block {
                    place: Place::Sheet,
                    header: Some(range.first.row),
                    first: range.first.row + 1,
                    last: range.last.row,
                    columns: (range.first.column, range.last.column),
                })
            }
            Target::Range(text) => {
                let range = CellRange::parse(text).ok_or_else(|| Error::InvalidReference {
                    reference: text.to_owned(),
                })?;
                let (header, first) = if spec.header {
                    (Some(range.first.row), range.first.row + 1)
                } else {
                    (None, range.first.row)
                };
                if first > range.last.row {
                    return refused(format!("{range} has no row to sort under its header"));
                }
                let mut block = Block {
                    place: Place::Free,
                    header,
                    first,
                    last: range.last.row,
                    columns: (range.first.column, range.last.column),
                };
                for found in tables {
                    let Some(table) = found.table.range() else {
                        continue;
                    };
                    if !table.intersects(&range) {
                        continue;
                    }
                    let (whole, body) = table_body(&found)?;
                    let same = if spec.header {
                        range == CellRange::new(whole.first, body.last)
                    } else {
                        range == body
                    };
                    if !same {
                        return refused(format!(
                            "{range} cuts table {}: sort the table as a whole (Target::Table), or a range outside it",
                            found.table.display_name()
                        ));
                    }
                    block.place = Place::Table(found);
                }
                if matches!(block.place, Place::Free)
                    && let Some(filter) = self.child("autoFilter")?
                {
                    let whole = filter_range(&filter)?;
                    let body = CellRange::new(
                        CellRef::new(whole.first.row + 1, whole.first.column),
                        whole.last,
                    );
                    if (spec.header && range == whole) || (!spec.header && range == body) {
                        block.place = Place::Sheet;
                    }
                }
                Ok(block)
            }
        }
    }

    /// The columns of the keys, in order, refused when there is none, too
    /// many, one outside the block or one twice.
    pub(super) fn sort_columns(&self, block: &Block, spec: &SortSpec) -> Result<Vec<u32>> {
        if spec.keys.is_empty() {
            return refused("a sort needs at least one key".to_owned());
        }
        if spec.keys.len() > MAX_KEYS {
            return refused(format!(
                "a sort has at most {MAX_KEYS} keys, not {}",
                spec.keys.len()
            ));
        }
        let whole = block.whole();
        let mut columns: Vec<u32> = Vec::new();
        for key in &spec.keys {
            let column = match &key.column {
                ColumnKey::Letter(letter) => {
                    let found = parse_column_span(letter)
                        .filter(|(a, b)| a == b)
                        .map(|(a, _)| a)
                        .ok_or_else(|| {
                            Error::InvalidArgument(format!("{letter:?} is not a column such as C"))
                        })?;
                    if !(block.columns.0..=block.columns.1).contains(&found) {
                        return refused(format!(
                            "column {} is outside the block {whole}: a key is a column of the rows sorted",
                            column_letters(found)
                        ));
                    }
                    found
                }
                ColumnKey::Header(text) => {
                    if block.header.is_none() {
                        return refused(format!(
                            "{text:?} names a header and {whole} has none: set header to true, or name the column by its letter"
                        ));
                    }
                    self.column_of(whole, crate::filter::Col::Header(text))?
                }
            };
            if columns.contains(&column) {
                return refused(format!("column {} is a key twice", column_letters(column)));
            }
            columns.push(column);
        }
        Ok(columns)
    }

    /// Refuses what a sort cannot move: a merge, an array formula or a data
    /// table, a pivot table in the block.
    pub(super) fn sort_refusals(&self, block: &Block, sheet_part: &str) -> Result<()> {
        let whole = block.whole();
        for merge in self.read().merged_ranges()? {
            if merge.intersects(&whole) {
                return refused(format!(
                    "the merge {merge} touches {whole}: unmerge it first, a sort cannot move it"
                ));
            }
        }
        if let Some(entry) = self.read().range_lookup()?.meeting(whole).first() {
            return refused(format!(
                "the {} {} touches {whole}: clear it first",
                if entry.kind == crate::FormulaKind::DataTable {
                    "data table"
                } else {
                    "array formula or spill range"
                },
                entry.range
            ));
        }
        for (_, part) in self.workbook.related_by(sheet_part, "/pivotTable") {
            let Some(bytes) = self.workbook.package.get_part(&part) else {
                continue;
            };
            let pivot = Element::parse(bytes).map_err(|error| Error::MalformedPart {
                part: part.clone(),
                message: error.to_string(),
            })?;
            let location = pivot
                .child("location")
                .and_then(|location| location.tag.get("ref"))
                .as_deref()
                .and_then(CellRange::parse);
            if location.is_some_and(|location| location.intersects(&whole)) {
                return refused(format!(
                    "a pivot table ({}) is in {whole}: move it away first",
                    pivot.tag.get("name").unwrap_or_default()
                ));
            }
        }
        Ok(())
    }
}

fn filter_range(filter: &Element) -> Result<CellRange> {
    filter
        .tag
        .get("ref")
        .as_deref()
        .and_then(CellRange::parse)
        .ok_or_else(|| Error::InvalidArgument("the filter has no range".to_owned()))
}
