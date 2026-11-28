//! Column widths and row heights as a sheet stores them: the reading side
//! of [`WorksheetMut::set_column_width`](crate::WorksheetMut) and
//! `set_row_height`, with the sheet's defaults and the rows a filter hides.
//!
//! Nothing here measures: a width is the number of characters the file
//! says, a height the points it says. Pixels and points on a page are the
//! render model's.

use std::collections::BTreeMap;

use oxoffice_xlsx_oxml::namespaces::rel_types;
use oxoffice_xlsx_oxml::reference::{MAX_COLUMNS, MAX_ROWS, parse_column_span, parse_row_span};
use oxoffice_xlsx_oxml::worksheet::CT_Row;
use oxoffice_xlsx_oxml::{CellRange, Element};

use crate::grid::{characters_of_stored_width, default_column_width};
use crate::read::related_parts;
use crate::{Error, Result, Worksheet};

/// Excel's default row height, in points, when a sheet says none.
const DEFAULT_ROW_HEIGHT: f64 = 15.0;

/// What a sheet says about the columns and rows it does not name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SheetFormat {
    /// The width of a column no `col` gives a width, in characters:
    /// `defaultColWidth` when the sheet writes it, else `baseColWidth` (8 by
    /// default) with the padding Excel adds, which is the 8.43 of a new
    /// sheet.
    pub default_column_width: f64,
    /// The height of a row that writes no `ht`, in points
    /// (`defaultRowHeight`, 15 when absent).
    pub default_row_height: f64,
    /// `customHeight`: the default row height was set by hand, not by the
    /// default font.
    pub custom_height: bool,
    /// `zeroHeight`: rows the sheet does not write are hidden.
    pub zero_height: bool,
    /// `outlineLevelCol`: the deepest outline level of the columns.
    pub outline_level_column: u32,
    /// `outlineLevelRow`: the deepest outline level of the rows.
    pub outline_level_row: u32,
}

/// A run of columns that share a `col`, as the sheet writes it.
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnDimension {
    /// The first column of the run, 0-based.
    pub first: u32,
    /// The last column of the run, 0-based.
    pub last: u32,
    /// The width in characters (what `set_column_width` takes), `None` when
    /// the `col` writes none and the columns take
    /// [`SheetFormat::default_column_width`]. A width written without
    /// `customWidth` (an automatic fit, a column Excel gave a style) is
    /// given, with `custom_width` false.
    pub width: Option<f64>,
    /// The width as the file stores it, with the padding and in 256ths of a
    /// digit, for what needs the exact value.
    pub stored_width: Option<f64>,
    /// `customWidth`: the width was set by hand.
    pub custom_width: bool,
    /// `bestFit`: the width was fitted to the content.
    pub best_fit: bool,
    pub hidden: bool,
    /// The outline level, 0 for none.
    pub outline_level: u32,
    /// The group that ends at this run is collapsed.
    pub collapsed: bool,
    /// The style record of the cells the sheet does not write (see
    /// [`Cell::style`](crate::Cell)), 0 for none.
    pub style: u32,
}

impl ColumnDimension {
    fn unwritten(first: u32, last: u32) -> Self {
        ColumnDimension {
            first,
            last,
            width: None,
            stored_width: None,
            custom_width: false,
            best_fit: false,
            hidden: false,
            outline_level: 0,
            collapsed: false,
            style: 0,
        }
    }
}

/// Why a row is hidden.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HiddenBy {
    /// Hidden by hand or by a collapsed group: `SUBTOTAL` 1 to 11 count it,
    /// 101 to 111 do not.
    Manual,
    /// Hidden under a filter that has a criterion: no `SUBTOTAL` counts it.
    Filter,
}

impl HiddenBy {
    /// `manual` or `filter`.
    pub fn as_str(self) -> &'static str {
        match self {
            HiddenBy::Manual => "manual",
            HiddenBy::Filter => "filter",
        }
    }
}

/// A row the sheet writes with something to say about its size or state.
#[derive(Clone, Debug, PartialEq)]
pub struct RowDimension {
    /// The row, 0-based.
    pub row: u32,
    /// The height in points (what `set_row_height` takes), `None` when the
    /// row writes none and takes [`SheetFormat::default_row_height`]. A
    /// height written without `customHeight` (the font made the row taller)
    /// is given, with `custom_height` false.
    pub height: Option<f64>,
    /// `customHeight`: the height was set by hand.
    pub custom_height: bool,
    pub hidden: bool,
    /// Why the row is hidden, `None` for a row that is not.
    pub hidden_by: Option<HiddenBy>,
    /// The outline level, 0 for none.
    pub outline_level: u32,
    /// The group above this row is collapsed.
    pub collapsed: bool,
    /// The style record of the cells the row does not write, when the row
    /// has its own (`customFormat`).
    pub style: Option<u32>,
}

impl RowDimension {
    fn unwritten(row: u32) -> Self {
        RowDimension {
            row,
            height: None,
            custom_height: false,
            hidden: false,
            hidden_by: None,
            outline_level: 0,
            collapsed: false,
            style: None,
        }
    }

    /// Whether the row says anything a row that is not written does not.
    fn is_default(&self) -> bool {
        self.height.is_none()
            && !self.custom_height
            && !self.hidden
            && self.outline_level == 0
            && !self.collapsed
            && self.style.is_none()
    }
}

/// A row that is hidden, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HiddenRow {
    /// The row, 0-based.
    pub row: u32,
    pub by: HiddenBy,
}

/// The tag of the row that opens `bytes`, without its cells.
fn row_tag(bytes: &[u8]) -> Option<CT_Row> {
    let mut quote = None;
    let end = bytes.iter().position(|&byte| match (quote, byte) {
        (None, b'"' | b'\'') => {
            quote = Some(byte);
            false
        }
        (Some(open), _) if open == byte => {
            quote = None;
            false
        }
        (None, b'>') => true,
        _ => false,
    })?;
    let mut tag = bytes[..end].to_vec();
    if tag.last() == Some(&b'/') {
        tag.pop();
    }
    tag.extend_from_slice(b"/>");
    CT_Row::parse(&tag).ok()
}

impl Worksheet<'_> {
    /// The child `name` of the sheet as edits staged it or as written.
    fn root_child(&self, name: &str) -> Result<Option<Element>> {
        let (xml, index) = self.index()?;
        let malformed = |error: oxoffice_xlsx_oxml::OxmlError| Error::MalformedPart {
            part: self.entry().part.clone(),
            message: error.to_string(),
        };
        match self.entry().edits.children.get(name) {
            Some(staged) => staged.as_deref().map(Element::parse).transpose(),
            None => index
                .child(name)
                .map(|child| Element::parse(&xml[child.range.clone()]))
                .transpose(),
        }
        .map_err(malformed)
    }

    /// What the sheet says about the columns and rows it does not name: the
    /// default width and height, whether unwritten rows are hidden, and the
    /// deepest outline levels. A sheet that holds no cells gives the
    /// defaults of a new one.
    pub fn sheet_format(&self) -> Result<SheetFormat> {
        let format = if self.require_cells().is_ok() {
            self.root_child("sheetFormatPr")?
        } else {
            None
        };
        let tag = format.as_ref().map(|format| &format.tag);
        Ok(SheetFormat {
            default_column_width: characters_of_stored_width(default_column_width(format.as_ref())),
            default_row_height: tag
                .and_then(|tag| tag.f64("defaultRowHeight"))
                .unwrap_or(DEFAULT_ROW_HEIGHT),
            custom_height: tag
                .and_then(|tag| tag.bool("customHeight"))
                .unwrap_or(false),
            zero_height: tag.and_then(|tag| tag.bool("zeroHeight")).unwrap_or(false),
            outline_level_column: tag.and_then(|tag| tag.u32("outlineLevelCol")).unwrap_or(0),
            outline_level_row: tag.and_then(|tag| tag.u32("outlineLevelRow")).unwrap_or(0),
        })
    }

    /// The `col` runs the sheet writes, in the order written: widths,
    /// hidden columns, outline levels and styles. A column no run names
    /// takes the sheet's defaults ([`Worksheet::sheet_format`]); none for a
    /// sheet that holds no cells.
    pub fn column_dimensions(&self) -> Result<Vec<ColumnDimension>> {
        if self.require_cells().is_err() {
            return Ok(Vec::new());
        }
        let Some(cols) = self.root_child("cols")? else {
            return Ok(Vec::new());
        };
        Ok(cols
            .elements_named("col")
            .filter_map(|col| {
                let (min, max) = (col.tag.u32("min")?, col.tag.u32("max")?);
                if !(1..=MAX_COLUMNS).contains(&min) || !(min..=MAX_COLUMNS).contains(&max) {
                    return None;
                }
                let stored = col.tag.f64("width");
                Some(ColumnDimension {
                    first: min - 1,
                    last: max - 1,
                    width: stored.map(characters_of_stored_width),
                    stored_width: stored,
                    custom_width: col.tag.bool("customWidth").unwrap_or(false),
                    best_fit: col.tag.bool("bestFit").unwrap_or(false),
                    hidden: col.tag.bool("hidden").unwrap_or(false),
                    outline_level: col.tag.u32("outlineLevel").unwrap_or(0),
                    collapsed: col.tag.bool("collapsed").unwrap_or(false),
                    style: col.tag.u32("style").unwrap_or(0),
                })
            })
            .collect())
    }

    /// The columns `columns` names (`"B"`, or `"A:C"`): what the runs say
    /// of them, or, for a column no run names, the unwritten column (no
    /// width, not hidden). Several columns that do not read alike are
    /// refused.
    pub fn column_dimension(&self, columns: &str) -> Result<ColumnDimension> {
        let (first, last) = parse_column_span(columns).ok_or_else(|| {
            Error::InvalidArgument(format!(
                "{columns:?} is not a column or columns such as B or A:C"
            ))
        })?;
        self.require_cells()?;
        let runs = self.column_dimensions()?;
        let at = |column: u32| {
            runs.iter()
                .find(|run| (run.first..=run.last).contains(&column))
                .map_or_else(
                    || ColumnDimension::unwritten(column, column),
                    |run| ColumnDimension {
                        first: column,
                        last: column,
                        ..run.clone()
                    },
                )
        };
        let found = at(first);
        if (first..=last).any(|column| {
            at(column)
                != ColumnDimension {
                    first: column,
                    last: column,
                    ..found.clone()
                }
        }) {
            return Err(Error::Refused(format!(
                "the columns {columns:?} do not share their width and state: ask for one column at a time"
            )));
        }
        Ok(ColumnDimension { last, ..found })
    }

    /// The ranges a filter with a criterion hides rows in: the data rows of
    /// the sheet's autofilter and of each table's.
    fn filtered_ranges(&self) -> Result<Vec<(u32, u32)>> {
        let has_criterion = |filter: &Element| {
            filter
                .elements_named("filterColumn")
                .any(|column| column.elements().next().is_some())
        };
        let data_rows = |filter: &Element| -> Option<(u32, u32)> {
            let range = CellRange::parse(&filter.tag.get("ref")?)?;
            (has_criterion(filter) && range.last.row > range.first.row)
                .then_some((range.first.row + 1, range.last.row))
        };
        let mut ranges = Vec::new();
        if let Some(filter) = self.root_child("autoFilter")? {
            ranges.extend(data_rows(&filter));
        }
        let workbook = self.workbook;
        for part in related_parts(&workbook.package, &self.entry().part, rel_types::TABLE) {
            let bytes = workbook.part_bytes(&part)?;
            let table = Element::parse(bytes).map_err(|error| Error::MalformedPart {
                part: part.clone(),
                message: error.to_string(),
            })?;
            if let Some(filter) = table.child("autoFilter") {
                ranges.extend(data_rows(filter));
            }
        }
        Ok(ranges)
    }

    /// The rows the sheet writes with a height, a state, an outline level
    /// or a style of their own, by row, as edits staged them or as written.
    /// A row that is not listed has the default height and is neither
    /// hidden nor grouped (unless [`SheetFormat::zero_height`] hides it).
    /// None for a sheet that holds no cells.
    pub fn row_dimensions(&self) -> Result<Vec<RowDimension>> {
        self.row_dimensions_in(0, MAX_ROWS - 1)
    }

    fn row_dimensions_in(&self, first: u32, last: u32) -> Result<Vec<RowDimension>> {
        if self.require_cells().is_err() {
            return Ok(Vec::new());
        }
        let (xml, index) = self.index()?;
        let staged = &self.entry().edits.rows;
        let malformed = |number: u32| Error::MalformedPart {
            part: self.entry().part.clone(),
            message: format!("row {} is not a row", number + 1),
        };
        let mut rows: BTreeMap<u32, CT_Row> = BTreeMap::new();
        for span in index.rows_in(first, last).iter() {
            if !rows.contains_key(&span.row) && !staged.contains_key(&span.row) {
                let row = row_tag(&xml[span.range.clone()]).ok_or_else(|| malformed(span.row))?;
                rows.insert(span.row, row);
            }
        }
        for (&number, row) in staged.range(first..=last) {
            if let Some(row) = row {
                rows.insert(number, row.clone());
            }
        }
        let filtered = self.filtered_ranges()?;
        Ok(rows
            .into_iter()
            .map(|(number, row)| {
                let hidden = row.tag.bool("hidden").unwrap_or(false);
                RowDimension {
                    row: number,
                    height: row.tag.f64("ht"),
                    custom_height: row.tag.bool("customHeight").unwrap_or(false),
                    hidden,
                    hidden_by: hidden.then(|| {
                        if filtered
                            .iter()
                            .any(|&(first, last)| (first..=last).contains(&number))
                        {
                            HiddenBy::Filter
                        } else {
                            HiddenBy::Manual
                        }
                    }),
                    outline_level: row.outline_level(),
                    collapsed: row.tag.bool("collapsed").unwrap_or(false),
                    style: row.custom_format().then(|| row.s()).flatten(),
                }
            })
            .filter(|row| !row.is_default())
            .collect())
    }

    /// The rows `rows` names (`"3"`, or `"2:5"`): what the sheet writes of
    /// them; a row it does not write reads as unwritten (no height, not
    /// hidden). Several rows that do not read alike are refused.
    pub fn row_dimension(&self, rows: &str) -> Result<RowDimension> {
        let (first, last) = parse_row_span(rows).ok_or_else(|| {
            Error::InvalidArgument(format!("{rows:?} is not a row or rows such as 3 or 2:5"))
        })?;
        self.require_cells()?;
        let written = self.row_dimensions_in(first, last)?;
        let at = |row: u32| {
            written
                .iter()
                .find(|written| written.row == row)
                .cloned()
                .unwrap_or_else(|| RowDimension::unwritten(row))
        };
        let found = at(first);
        if (first..=last).any(|row| {
            at(row)
                != RowDimension {
                    row,
                    ..found.clone()
                }
        }) {
            return Err(Error::Refused(format!(
                "the rows {rows:?} do not share their height and state: ask for one row at a time"
            )));
        }
        Ok(found)
    }

    /// The rows the sheet hides, in order, each with why: by hand or a
    /// collapsed group, or under a filter. What a `SUBTOTAL` needs: 1 to 11
    /// leave out the filtered rows, 101 to 111 leave out every hidden row.
    ///
    /// A row is filtered when it is a data row of an autofilter, the
    /// sheet's or a table's, that has a criterion; a row hidden by hand
    /// inside such a range reads as filtered too, as the file does not tell
    /// them apart. Rows of a sheet whose `zeroHeight` hides every row it
    /// does not write are not listed ([`SheetFormat::zero_height`]).
    pub fn hidden_rows(&self) -> Result<Vec<HiddenRow>> {
        Ok(self
            .row_dimensions()?
            .into_iter()
            .filter_map(|row| row.hidden_by.map(|by| HiddenRow { row: row.row, by }))
            .collect())
    }
}
