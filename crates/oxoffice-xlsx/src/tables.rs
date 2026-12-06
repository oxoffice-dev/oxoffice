//! Tables, read and written (piece 7 of #724): a range whose first row is
//! its header, with the filter buttons Excel shows on it. The part model and
//! its structural edits are `oxoffice_xlsx_oxml::table`; what a rename or a
//! removal makes of the formulas that use the table is in `sheet_ops`.

use oxoffice_xlsx_formula::column_reference;
use oxoffice_xlsx_oxml::namespaces::{rel_types, strict};
use oxoffice_xlsx_oxml::table::{NewTable, Table as PartTable, Total};
use oxoffice_xlsx_oxml::worksheet::{SheetIndex, children_named, replace_children};
use oxoffice_xlsx_oxml::{CellRange, CellRef, Element, Node, qualified, xstring};

use crate::names::check_name;
use crate::read::related_parts;
use crate::sheet_ops::TableChange;
use crate::write::{CellInput, FormulaOptions};
use crate::{Clear, Error, Result, Value, Workbook, WorksheetMut};

/// The style a new table takes.
const DEFAULT_STYLE: &str = "TableStyleMedium2";

/// The longest text a header cell holds in a table.
const MAX_HEADER: usize = 255;

/// How a table is made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableOptions {
    /// A table style (`TableStyleMedium2`, `TableStyleLight1`...); the
    /// default is `TableStyleMedium2`.
    pub style: Option<String>,
    /// Add the totals row under the range, as [`WorksheetMut::set_totals_row`].
    pub totals_row: bool,
    pub show_first_column: bool,
    pub show_last_column: bool,
    pub show_row_stripes: bool,
    pub show_column_stripes: bool,
}

impl Default for TableOptions {
    fn default() -> Self {
        TableOptions {
            style: None,
            totals_row: false,
            show_first_column: false,
            show_last_column: false,
            show_row_stripes: true,
            show_column_stripes: false,
        }
    }
}

/// What a column of a table shows in its totals row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableTotal {
    /// The cell is empty.
    None,
    Sum,
    Average,
    Count,
    CountNums,
    Max,
    Min,
    StdDev,
    Var,
    /// A formula of the sheet's own (`SUM(Sales[Qty])*2`), with or without
    /// the leading `=`.
    Custom(String),
}

impl TableTotal {
    /// Reads `none`, `sum`, `average`, `count`, `countNums`, `max`, `min`,
    /// `stdDev`, `var` (whatever the case), or a formula that starts with `=`.
    pub fn parse(text: &str) -> Result<Self> {
        if text.starts_with('=') {
            return Ok(TableTotal::Custom(text.to_owned()));
        }
        Ok(match text.to_lowercase().as_str() {
            "none" => TableTotal::None,
            "sum" => TableTotal::Sum,
            "average" => TableTotal::Average,
            "count" => TableTotal::Count,
            "countnums" => TableTotal::CountNums,
            "max" => TableTotal::Max,
            "min" => TableTotal::Min,
            "stddev" => TableTotal::StdDev,
            "var" => TableTotal::Var,
            _ => {
                return Err(Error::InvalidArgument(format!(
                    "{text:?} is not a totals function: none, sum, average, count, countNums, max, min, stdDev, var, or a formula that starts with ="
                )));
            }
        })
    }

    fn function(&self) -> Option<&'static str> {
        Some(match self {
            TableTotal::None => return None,
            TableTotal::Sum => "sum",
            TableTotal::Average => "average",
            TableTotal::Count => "count",
            TableTotal::CountNums => "countNums",
            TableTotal::Max => "max",
            TableTotal::Min => "min",
            TableTotal::StdDev => "stdDev",
            TableTotal::Var => "var",
            TableTotal::Custom(_) => "custom",
        })
    }
}

/// A column of a table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableColumn {
    pub name: String,
    /// The formula every cell of the column holds (a calculated column), as
    /// stored.
    pub formula: Option<String>,
    /// What the totals row shows: `sum`, `average`, `count`...
    pub total: Option<String>,
}

/// A table, as the workbook holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub name: String,
    pub sheet: String,
    /// The cells of the table, header and totals row included (`A4:F17`).
    pub range: String,
    pub header_row: bool,
    pub totals_row: bool,
    /// The style, `None` for a table without one.
    pub style: Option<String>,
    pub columns: Vec<TableColumn>,
}

/// A table part and the sheet it is on.
pub(crate) struct TablePart {
    pub position: usize,
    pub part: String,
    pub table: PartTable,
}

fn same(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

/// The `SUBTOTAL` code of a totals function, as Excel writes the cell.
fn subtotal_code(function: &str) -> Option<u32> {
    Some(match function {
        "average" => 101,
        "countNums" => 102,
        "count" => 103,
        "max" => 104,
        "min" => 105,
        "stdDev" => 107,
        "sum" => 109,
        "var" => 110,
        _ => return None,
    })
}

impl Workbook {
    /// Every table part of the workbook with its sheet.
    pub(crate) fn table_parts(&self) -> Vec<TablePart> {
        let mut found = Vec::new();
        for (position, entry) in self.sheets.iter().enumerate() {
            if entry.kind != crate::SheetKind::Worksheet {
                continue;
            }
            for part in related_parts(&self.package, &entry.part, rel_types::TABLE) {
                if let Some(bytes) = self.package.get_part_shared(&part)
                    && let Ok(table) = PartTable::parse(bytes.clone())
                {
                    found.push(TablePart {
                        position,
                        part,
                        table,
                    });
                }
            }
        }
        found
    }

    pub(crate) fn table_named(&self, name: &str) -> Option<TablePart> {
        self.table_parts()
            .into_iter()
            .find(|found| same(&found.table.display_name(), name))
    }

    /// Refuses a table name Excel would not take, or one already used by a
    /// table or a defined name.
    fn check_table_name(&self, name: &str, except: Option<&str>) -> Result<()> {
        check_name(name, "the table name")?;
        if self
            .table_parts()
            .iter()
            .any(|found| same(&found.table.display_name(), name) && except != Some(&found.part))
        {
            return Err(Error::Refused(format!(
                "a table is already named {name:?}: table names are unique in a workbook"
            )));
        }
        if self
            .workbook
            .defined_names()
            .any(|defined| same(&xstring::decode(&defined.name()), name))
        {
            return Err(Error::Refused(format!(
                "{name:?} is a defined name: names are unique among tables and defined names"
            )));
        }
        Ok(())
    }
}

impl crate::Worksheet<'_> {
    /// The tables of the sheet, in the order of the file.
    pub fn tables(&self) -> Vec<Table> {
        let sheet = self.name().to_owned();
        self.workbook
            .table_parts()
            .into_iter()
            .filter(|found| found.position == self.position)
            .map(|found| snapshot(&sheet, &found.table))
            .collect()
    }
}

fn snapshot(sheet: &str, table: &PartTable) -> Table {
    Table {
        name: xstring::decode(&table.display_name()).into_owned(),
        sheet: sheet.to_owned(),
        range: table
            .range()
            .map(|range| range.to_string())
            .unwrap_or_default(),
        header_row: table.header_row_count() > 0,
        totals_row: table.totals_row_count() > 0,
        style: table.style_name(),
        columns: table
            .columns()
            .into_iter()
            .map(|column| TableColumn {
                name: xstring::decode(&column.name).into_owned(),
                formula: column.calculated_formula,
                total: column.totals_row_function,
            })
            .collect(),
    }
}

/// What a sheet has in the way of a new area: merges, array formulas, the
/// sheet's own filter, other tables.
struct Occupied {
    others: Vec<(String, CellRange)>,
    merges: Vec<CellRange>,
    arrays: Vec<CellRange>,
    filter: Option<CellRange>,
}

impl WorksheetMut<'_> {
    /// The tables of the sheet, in the order of the file.
    pub fn tables(&self) -> Vec<Table> {
        self.read().tables()
    }

    fn table_here(&self, name: &str) -> Result<TablePart> {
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
        Ok(found)
    }

    fn occupied(&self, bytes: &[u8], index: &SheetIndex, except: Option<&str>) -> Result<Occupied> {
        let others = self
            .workbook
            .table_parts()
            .into_iter()
            .filter(|found| found.position == self.position)
            .filter(|found| except.is_none_or(|name| !same(&found.table.display_name(), name)))
            .filter_map(|found| Some((found.table.display_name(), found.table.range()?)))
            .collect();
        let filter = children_named(bytes, index, "autoFilter")
            .first()
            .and_then(|block| Element::parse(block).ok())
            .and_then(|element| element.tag.get("ref"))
            .and_then(|reference| CellRange::parse(&reference));
        Ok(Occupied {
            others,
            merges: self.read().merged_ranges()?,
            arrays: index
                .range_formulas
                .iter()
                .map(|array| array.range)
                .collect(),
            filter,
        })
    }

    fn check_free(&self, area: CellRange, occupied: &Occupied) -> Result<()> {
        if let Some((name, _)) = occupied
            .others
            .iter()
            .find(|(_, other)| other.intersects(&area))
        {
            return Err(Error::Refused(format!(
                "{area} overlaps the table {name}: tables do not overlap"
            )));
        }
        if let Some(merge) = occupied.merges.iter().find(|merge| merge.intersects(&area)) {
            return Err(Error::Refused(format!(
                "{area} meets the merged range {merge}: unmerge it first"
            )));
        }
        if let Some(array) = occupied.arrays.iter().find(|array| array.intersects(&area)) {
            return Err(Error::Refused(format!(
                "{area} meets the array formula or data table over {array}"
            )));
        }
        if let Some(filter) = occupied.filter.filter(|filter| filter.intersects(&area)) {
            return Err(Error::Refused(format!(
                "{area} meets the filter of the sheet over {filter}: a sheet's own filter and a table's cannot overlap"
            )));
        }
        Ok(())
    }

    /// The text of the header cell `at`, refused when it is not a text of
    /// its own (Excel would repair the table).
    fn header_text(&self, at: CellRef) -> Result<Option<String>> {
        let cell = self.read().cell_at(at.row, at.column)?;
        match cell.value {
            Value::Empty if cell.formula.is_none() => Ok(None),
            Value::Text(text) if cell.formula.is_none() => Ok(Some(text)),
            _ => Err(Error::Refused(format!(
                "{at} is a header of the table and holds a number, a boolean, an error or a formula: a header is plain text"
            ))),
        }
    }

    /// The names of a table's columns read from its header cells, each
    /// unique and not empty.
    fn headers(&self, range: CellRange) -> Result<Vec<String>> {
        let mut names: Vec<String> = Vec::new();
        for column in range.first.column..=range.last.column {
            let at = CellRef::new(range.first.row, column);
            let Some(text) = self.header_text(at)?.filter(|text| !text.is_empty()) else {
                return Err(Error::Refused(format!(
                    "{at} is empty: the first row of a table holds the name of each column"
                )));
            };
            if text.chars().count() > MAX_HEADER {
                return Err(Error::Refused(format!(
                    "{at} holds more than {MAX_HEADER} characters: a column name is shorter"
                )));
            }
            if names.iter().any(|name| same(name, &text)) {
                return Err(Error::Refused(format!(
                    "{at} repeats the column name {text:?}: the names of a table's columns are unique, whatever the case"
                )));
            }
            names.push(text);
        }
        Ok(names)
    }

    /// Makes a table of `range`, whose first row names its columns: each cell
    /// of it holds a text of its own. A table part, its relationship, its
    /// content type, its entry in the sheet's `tableParts` and its filter
    /// are written; the cells are not changed.
    ///
    /// Refused, with nothing changed: a name Excel would not take or one a
    /// table or a defined name has; a header cell that is empty, not text
    /// or repeated; a range of one row; a range that meets another table,
    /// a merged range, an array formula or the sheet's own filter.
    pub fn add_table(&mut self, name: &str, range: &str, options: TableOptions) -> Result<()> {
        self.require_worksheet("tables")?;
        self.workbook.check_table_name(name, None)?;
        let area = CellRange::parse(range).ok_or_else(|| Error::InvalidReference {
            reference: range.to_owned(),
        })?;
        if area.last.row == area.first.row {
            return Err(Error::Refused(format!(
                "{area} is one row: a table is a header row and at least one row under it"
            )));
        }
        if let Some(style) = &options.style {
            self.check_style(style)?;
        }
        let names = self.headers(area)?;
        let bytes = self.workbook.sheet_bytes(self.position)?;
        let index = self.index_of(&bytes)?;
        let occupied = self.occupied(&bytes, &index, None)?;
        self.check_free(area, &occupied)?;
        if options.totals_row {
            // The totals row is checked now, as nothing may be written when it refuses.
            let (row, totals) = self.totals_area(area)?;
            self.check_totals_free(row, totals, &occupied)?;
        }

        // Every refusal is behind: the parts are written.
        let tables = self.workbook.table_parts();
        let id = tables
            .iter()
            .filter_map(|found| found.table.id())
            .max()
            .unwrap_or(0)
            + 1;
        let directory = self.workbook.part_directory().to_owned();
        let number = (1..)
            .find(|number| {
                !self
                    .workbook
                    .package
                    .contains_part(&format!("{directory}/tables/table{number}.xml"))
            })
            .expect("a free table number");
        let part = format!("{directory}/tables/table{number}.xml");
        let is_strict = self.workbook.workbook.is_strict();
        let stored: Vec<String> = names
            .iter()
            .map(|name| xstring::encode(name).into_owned())
            .collect();
        let table = PartTable::create(&NewTable {
            id,
            name: &xstring::encode(name),
            range: area,
            columns: &stored,
            style: Some(options.style.as_deref().unwrap_or(DEFAULT_STYLE)),
            show_first_column: options.show_first_column,
            show_last_column: options.show_last_column,
            show_row_stripes: options.show_row_stripes,
            show_column_stripes: options.show_column_stripes,
            namespace: self.workbook.main_namespace(),
        })
        .map_err(|error| Error::MalformedPart {
            part: part.clone(),
            message: error.to_string(),
        })?;
        let sheet_part = self.workbook.sheets[self.position].part.clone();
        let rel_type = if is_strict {
            strict(rel_types::TABLE)
        } else {
            rel_types::TABLE
        };
        let target = format!("../tables/table{number}.xml");
        let relationships = self.workbook.package.get_or_create_part_rels(&sheet_part);
        // A relationships part made now starts its ids at `rId0`.
        let relationship_id = if relationships.items.is_empty() {
            relationships.add_with_id("rId1", rel_type, &target);
            "rId1".to_owned()
        } else {
            relationships.add(rel_type, &target)
        };
        self.workbook.package.set_part(&part, table.to_xml());
        self.workbook.package.content_types.add_override(
            &part,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml",
        );
        let updated = with_table_part(&bytes, &index, &relationship_id)?;
        self.workbook.put_sheet_bytes(self.position, updated);
        self.workbook.forget_guards();
        if options.totals_row {
            self.set_totals_row(name, true)?;
        }
        Ok(())
    }

    /// The row under `range` and the cells of a totals row there.
    fn totals_area(&self, range: CellRange) -> Result<(u32, CellRange)> {
        let row = range.last.row + 1;
        if row >= oxoffice_xlsx_oxml::reference::MAX_ROWS {
            return Err(Error::Refused(
                "the table ends on the last row: there is no row under it for the totals"
                    .to_owned(),
            ));
        }
        Ok((
            row,
            CellRange::new(
                CellRef::new(row, range.first.column),
                CellRef::new(row, range.last.column),
            ),
        ))
    }

    /// Refuses a totals row over what is not free: a merge, an array formula,
    /// another table, or a cell that holds something.
    fn check_totals_free(&self, row: u32, totals: CellRange, occupied: &Occupied) -> Result<()> {
        self.check_free(totals, occupied)?;
        for column in totals.first.column..=totals.last.column {
            let cell = self.read().cell_at(row, column)?;
            if !cell.value.is_empty() || cell.formula.is_some() {
                return Err(Error::Refused(format!(
                    "{} is not empty: the totals row goes under the table, which must be free",
                    CellRef::new(row, column)
                )));
            }
        }
        Ok(())
    }

    fn index_of(&self, bytes: &[u8]) -> Result<SheetIndex> {
        SheetIndex::build(bytes).map_err(|error| Error::MalformedPart {
            part: self.read().entry().part.clone(),
            message: error.to_string(),
        })
    }

    /// Refuses a style that is neither one of Excel's nor one the workbook
    /// defines.
    fn check_style(&self, style: &str) -> Result<()> {
        let builtin = ["Light", "Medium", "Dark"].iter().any(|family| {
            style
                .strip_prefix("TableStyle")
                .and_then(|rest| rest.strip_prefix(family))
                .is_some_and(|number| {
                    number.parse::<u32>().is_ok_and(|number| {
                        let most = match *family {
                            "Light" => 21,
                            "Medium" => 28,
                            _ => 11,
                        };
                        (1..=most).contains(&number)
                    })
                })
        });
        if builtin {
            return Ok(());
        }
        let defined = self
            .workbook
            .styles_xml()?
            .and_then(|styles| styles.part().located_singles().next().map(|_| styles))
            .is_some_and(|styles| {
                let needle = format!("<tableStyle name=\"{style}\"");
                String::from_utf8_lossy(&styles.to_xml()).contains(&needle)
            });
        if defined {
            Ok(())
        } else {
            Err(Error::InvalidArgument(format!(
                "{style:?} is not a table style: write TableStyleLight1 to 21, TableStyleMedium1 to 28, TableStyleDark1 to 11, or the name of a style the workbook defines"
            )))
        }
    }

    /// Changes the style of the table, `None` for no style.
    pub fn set_table_style(&mut self, name: &str, style: Option<&str>) -> Result<()> {
        let found = self.table_here(name)?;
        if let Some(style) = style {
            self.check_style(style)?;
        }
        if found.table.style_name().as_deref() == style {
            return Ok(());
        }
        let mut table = found.table;
        table.set_style(style);
        self.workbook.package.set_part(&found.part, table.to_xml());
        self.workbook.mark_edited();
        Ok(())
    }

    /// Renames the table; every formula that names it follows.
    pub fn rename_table(&mut self, from: &str, to: &str) -> Result<()> {
        let found = self.table_here(from)?;
        if from == to {
            return Ok(());
        }
        self.workbook.check_table_name(to, Some(&found.part))?;
        let current = found.table.display_name();
        let encoded = xstring::encode(to);
        self.workbook.change_table(
            &found.part,
            TableChange::Rename {
                from: &current,
                to: &encoded,
            },
            |table| table.rename(&encoded),
        )
    }

    /// Renames the column `from` of the table: its header cell, the column,
    /// and every formula that names it (cells, calculated columns, names,
    /// conditional formats, validations, charts).
    pub fn rename_table_column(&mut self, table: &str, from: &str, to: &str) -> Result<()> {
        let found = self.table_here(table)?;
        let columns = found.table.columns();
        let Some(index) = columns
            .iter()
            .position(|column| same(&xstring::decode(&column.name), from))
        else {
            return Err(Error::InvalidArgument(format!(
                "table {table:?} has no column {from:?}"
            )));
        };
        let current = xstring::decode(&columns[index].name).into_owned();
        if to.is_empty() || to.chars().count() > MAX_HEADER {
            return Err(Error::InvalidArgument(format!(
                "a column name has 1 to {MAX_HEADER} characters"
            )));
        }
        if to == current {
            return Ok(());
        }
        if columns
            .iter()
            .enumerate()
            .any(|(other, column)| other != index && same(&xstring::decode(&column.name), to))
        {
            return Err(Error::Refused(format!(
                "table {table:?} already has a column {to:?}: the names of a table's columns are unique, whatever the case"
            )));
        }
        let range = found.table.range().ok_or_else(|| Error::MalformedPart {
            part: found.part.clone(),
            message: "the table has no range".to_owned(),
        })?;
        let header = (found.table.header_row_count() > 0)
            .then(|| CellRef::new(range.first.row, range.first.column + index as u32));
        if let Some(at) = header {
            let text = self.header_text(at)?;
            if text.as_deref() != Some(current.as_str()) {
                return Err(Error::Refused(format!(
                    "{at} holds {text:?}, not the column's name {current:?}: write the header as the column is named first"
                )));
            }
        }
        let display = found.table.display_name();
        let (stored_from, stored_to) = (columns[index].name.clone(), xstring::encode(to));
        self.workbook.change_table(
            &found.part,
            TableChange::RenameColumn {
                table: &display,
                from: &current,
                to,
            },
            |part| {
                part.rename_column(&stored_from, &stored_to);
            },
        )?;
        if let Some(at) = header {
            self.write_inputs(vec![(at, CellInput::Value(Value::Text(to.to_owned())))])?;
        }
        Ok(())
    }

    /// Removes the table; its cells stay, and the formulas that named it
    /// read the cells (`Sales[Qty]` is `$B$2:$B$4`), as Convert to Range
    /// does. Unlike Excel's, it does not bake the table's banding and header
    /// look into the cells: the range turns plain.
    pub fn remove_table(&mut self, name: &str) -> Result<()> {
        let found = self.table_here(name)?;
        self.workbook
            .table_to_range(found.position, &found.part, &found.table)
    }

    /// Whether the table has a totals row under its data, written as Excel
    /// writes one: the first column's label `Total`, the last column's
    /// `SUBTOTAL` (a sum when the column holds numbers, else a count).
    /// Turning it on writes the row under the range, which must be free;
    /// turning it off clears that row.
    pub fn set_totals_row(&mut self, name: &str, on: bool) -> Result<()> {
        let found = self.table_here(name)?;
        let has = found.table.totals_row_count() > 0;
        if has == on {
            return Ok(());
        }
        let range = found.table.range().ok_or_else(|| Error::MalformedPart {
            part: found.part.clone(),
            message: "the table has no range".to_owned(),
        })?;
        let columns = found.table.columns();
        let display = found.table.display_name();
        let mut table = found.table;
        if !on {
            let row = range.last.row;
            let cells = CellRange::new(
                CellRef::new(row, range.first.column),
                CellRef::new(row, range.last.column),
            );
            self.clear(&cells.to_string(), Clear::Contents)?;
            table.set_totals(None);
            table.set_range(CellRange::new(
                range.first,
                CellRef::new(row - 1, range.last.column),
            ));
            self.workbook.package.set_part(&found.part, table.to_xml());
            self.workbook.forget_guards();
            self.workbook.mark_edited();
            return Ok(());
        }
        let (row, totals) = self.totals_area(range)?;
        let bytes = self.workbook.sheet_bytes(self.position)?;
        let index = self.index_of(&bytes)?;
        let occupied = self.occupied(&bytes, &index, Some(&display))?;
        self.check_totals_free(row, totals, &occupied)?;
        let last = columns.len() - 1;
        let numbers = {
            let mut numeric = false;
            let mut other = false;
            for body in range.first.row + 1..=range.last.row {
                match self.read().cell_at(body, range.last.column)?.value {
                    Value::Number(_) => numeric = true,
                    Value::Empty => {}
                    _ => other = true,
                }
            }
            numeric && !other
        };
        let function = if numbers { "sum" } else { "count" };
        let totals_row: Vec<Total> = (0..columns.len())
            .map(|position| Total {
                function: (position == last).then(|| function.to_owned()),
                label: (position == 0 && last > 0).then(|| "Total".to_owned()),
            })
            .collect();
        let mut writes = Vec::new();
        for (position, total) in totals_row.iter().enumerate() {
            let at = CellRef::new(row, range.first.column + position as u32);
            if let Some(label) = &total.label {
                writes.push((at, CellInput::Value(Value::Text(label.clone()))));
            }
            if let Some(function) = &total.function {
                let code = subtotal_code(function).expect("a function of the totals row");
                let column = xstring::decode(&columns[position].name).into_owned();
                writes.push((
                    at,
                    CellInput::Formula(
                        format!(
                            "SUBTOTAL({code},{})",
                            column_reference(&xstring::decode(&display), &column)
                        ),
                        FormulaOptions {
                            stored: true,
                            ..Default::default()
                        },
                    ),
                ));
            }
        }
        self.write_inputs(writes)?;
        table.set_totals(Some(&totals_row));
        table.set_range(CellRange::new(range.first, totals.last));
        self.workbook.package.set_part(&found.part, table.to_xml());
        self.workbook.forget_guards();
        self.workbook.mark_edited();
        Ok(())
    }

    /// Chooses what the totals row of `table` shows under `column`: a
    /// function (the `SUBTOTAL` cell Excel writes, and the column's
    /// `totalsRowFunction`), a formula of its own (`totalsRowFunction` set
    /// to `custom` and its `totalsRowFormula`), or nothing. The column's
    /// label goes. The table must have a totals row.
    pub fn set_table_total(&mut self, table: &str, column: &str, total: &TableTotal) -> Result<()> {
        let found = self.table_here(table)?;
        let range = found.table.range().ok_or_else(|| Error::MalformedPart {
            part: found.part.clone(),
            message: "the table has no range".to_owned(),
        })?;
        if found.table.totals_row_count() == 0 {
            return Err(Error::Refused(format!(
                "table {table:?} has no totals row: turn it on first"
            )));
        }
        let columns = found.table.columns();
        let Some(index) = columns
            .iter()
            .position(|candidate| same(&xstring::decode(&candidate.name), column))
        else {
            return Err(Error::InvalidArgument(format!(
                "table {table:?} has no column {column:?}"
            )));
        };
        let name = xstring::decode(&columns[index].name).into_owned();
        let display = xstring::decode(&found.table.display_name()).into_owned();
        let at = CellRef::new(range.last.row, range.first.column + index as u32);
        let formula = match total {
            TableTotal::Custom(text) => {
                let text = text.strip_prefix('=').unwrap_or(text).trim();
                if text.is_empty() {
                    return Err(Error::InvalidArgument(
                        "a custom total is a formula, not an empty text".to_owned(),
                    ));
                }
                Some(text.to_owned())
            }
            _ => None,
        };
        let write = match (total.function(), &formula) {
            (_, Some(text)) => Some(text.clone()),
            (Some(function), None) => Some(format!(
                "SUBTOTAL({},{})",
                subtotal_code(function).expect("a function of the totals row"),
                column_reference(&display, &name)
            )),
            (None, None) => None,
        };
        match write {
            Some(text) => self.write_inputs(vec![(
                at,
                CellInput::Formula(
                    text,
                    FormulaOptions {
                        stored: true,
                        ..Default::default()
                    },
                ),
            )])?,
            None => self.clear(&at.to_string(), Clear::Contents)?,
        }
        let mut part = found.table;
        part.set_column_total(
            &xstring::encode(&name),
            total.function(),
            formula.as_deref(),
        );
        self.workbook.package.set_part(&found.part, part.to_xml());
        self.workbook.forget_guards();
        self.workbook.mark_edited();
        Ok(())
    }

    /// Gives the table the cells of `range`. The top-left cell stays (the
    /// header row is where it was); a column added takes the text of its
    /// header cell, or `Column1`... when it has none, and a row added takes
    /// the formula of each calculated column; a column taken off drops its
    /// column, and the formulas that named it read `#REF!`; the cells that
    /// leave the table keep their content. A table with a totals row is
    /// refused: turn the row off first.
    pub fn resize_table(&mut self, name: &str, range: &str) -> Result<()> {
        let found = self.table_here(name)?;
        let old = found.table.range().ok_or_else(|| Error::MalformedPart {
            part: found.part.clone(),
            message: "the table has no range".to_owned(),
        })?;
        let new = CellRange::parse(range).ok_or_else(|| Error::InvalidReference {
            reference: range.to_owned(),
        })?;
        if new.first != old.first {
            return Err(Error::Refused(format!(
                "{new} starts at {}, not where the table starts ({}): a table keeps its top-left cell",
                new.first, old.first
            )));
        }
        if found.table.totals_row_count() > 0 {
            return Err(Error::Refused(
                "the table has a totals row: turn it off, resize, and turn it on again".to_owned(),
            ));
        }
        if new.last.row == new.first.row {
            return Err(Error::Refused(format!(
                "{new} is one row: a table is a header row and at least one row under it"
            )));
        }
        if new == old {
            return Ok(());
        }
        let display = found.table.display_name();
        let bytes = self.workbook.sheet_bytes(self.position)?;
        let index = self.index_of(&bytes)?;
        let occupied = self.occupied(&bytes, &index, Some(&display))?;
        self.check_free(new, &occupied)?;
        let columns = found.table.columns();
        let (old_width, new_width) = (
            old.last.column - old.first.column + 1,
            new.last.column - new.first.column + 1,
        );
        // The names of the columns the table gains.
        let mut taken: Vec<String> = columns
            .iter()
            .map(|column| xstring::decode(&column.name).into_owned())
            .collect();
        let mut gained: Vec<(CellRef, String, bool)> = Vec::new();
        for offset in old_width..new_width {
            let at = CellRef::new(new.first.row, new.first.column + offset);
            let (text, write) = match self.header_text(at)?.filter(|text| !text.is_empty()) {
                Some(text) => {
                    if taken.iter().any(|name| same(name, &text)) {
                        return Err(Error::Refused(format!(
                            "{at} repeats the column name {text:?}: the names of a table's columns are unique"
                        )));
                    }
                    (text, false)
                }
                None => {
                    let text = (1..)
                        .map(|number| format!("Column{number}"))
                        .find(|text| !taken.iter().any(|name| same(name, text)))
                        .expect("a free column name");
                    (text, true)
                }
            };
            taken.push(text.clone());
            gained.push((at, text, write));
        }
        let dropped: Vec<String> = columns
            .iter()
            .skip(new_width as usize)
            .map(|column| xstring::decode(&column.name).into_owned())
            .collect();
        let keep: Vec<String> = columns
            .iter()
            .skip(new_width as usize)
            .map(|column| column.name.clone())
            .collect();
        let gained_names: Vec<String> = gained
            .iter()
            .map(|(_, text, _)| xstring::encode(text).into_owned())
            .collect();
        let edit = |table: &mut PartTable| {
            for name in &keep {
                table.drop_column(name);
            }
            for (offset, name) in gained_names.iter().enumerate() {
                table.insert_column(old_width as usize + offset, name);
            }
            table.set_range(new);
        };
        if dropped.is_empty() {
            let mut table = found.table.clone();
            edit(&mut table);
            self.workbook.package.set_part(&found.part, table.to_xml());
            self.workbook.forget_guards();
            self.workbook.mark_edited();
        } else {
            self.workbook.change_table(
                &found.part,
                TableChange::DropColumns {
                    table: &display,
                    columns: &dropped,
                },
                edit,
            )?;
        }
        let mut writes = Vec::new();
        for (at, text, write) in gained {
            if write {
                writes.push((at, CellInput::Value(Value::Text(text))));
            }
        }
        // The rows the table gains hold the formula of each calculated column.
        if new.last.row > old.last.row {
            for (offset, column) in columns.iter().take(new_width as usize).enumerate() {
                let Some(formula) = &column.calculated_formula else {
                    continue;
                };
                for row in old.last.row + 1..=new.last.row {
                    let at = CellRef::new(row, new.first.column + offset as u32);
                    let cell = self.read().cell_at(at.row, at.column)?;
                    if cell.value.is_empty() && cell.formula.is_none() {
                        writes.push((
                            at,
                            CellInput::Formula(
                                formula.clone(),
                                FormulaOptions {
                                    stored: true,
                                    ..Default::default()
                                },
                            ),
                        ));
                    }
                }
            }
        }
        if !writes.is_empty() {
            // The formulas are the file's: written as they are, whatever
            // sheet they name.
            self.write_file_formulas(writes)?;
        }
        Ok(())
    }
}

/// `xml`, a sheet part, with a `tablePart` of the relationship `id` in its
/// `tableParts`, made when the sheet has none.
fn with_table_part(xml: &[u8], index: &SheetIndex, id: &str) -> Result<Vec<u8>> {
    let malformed = |error: oxoffice_xlsx_oxml::OxmlError| Error::MalformedPart {
        part: "a worksheet".to_owned(),
        message: error.to_string(),
    };
    let prefix = index.prefix.clone().unwrap_or_default();
    let relationships = index
        .root_tag
        .namespace_declarations()
        .into_iter()
        .find(|(_, uri)| oxoffice_xlsx_oxml::namespaces::is_relationships_namespace(uri))
        .map(|(declared, _)| declared);
    let r = relationships.clone().unwrap_or_else(|| "r".to_owned());
    let mut element = match children_named(xml, index, "tableParts").first() {
        Some(block) => Element::parse(block).map_err(malformed)?,
        None => Element::new(&qualified(&prefix, "tableParts")),
    };
    if relationships.is_none() {
        element.tag.set(
            "xmlns:r",
            Some(oxoffice_xlsx_oxml::namespaces::RELATIONSHIPS),
        );
    }
    let mut part = Element::new(&qualified(&prefix, "tablePart"));
    part.tag.set(&format!("{r}:id"), Some(id));
    element.children.push(Node::Element(part));
    element
        .tag
        .set("count", Some(&element.elements().count().to_string()));
    replace_children(xml, index, "tableParts", &[element.to_xml()]).map_err(malformed)
}
