//! A table part (`xl/tables/tableN.xml`, M8 of #724): its name, range,
//! columns with their formulas, totals row and style, and the structural
//! edits of a table: rename, resize, insert or drop a column. A part an
//! edit did not change is written as it was read; one it changed is written
//! with its elements as read, every attribute an edit did not set in its
//! own writing.

use std::sync::Arc;

use oxoffice_core::OxmlError;

use crate::reference::{CellRange, CellRef};
use crate::xml::{Element, Node, Result, XmlSource, qualified};

mod objects;
pub use objects::{NewTable, Total};

/// A column of a table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableColumn {
    pub id: u32,
    pub name: String,
    /// The formula every cell of the column holds, as stored.
    pub calculated_formula: Option<String>,
    /// The formula of the totals cell, when the column's total is a formula.
    pub totals_row_formula: Option<String>,
    /// `sum`, `average`, `count`, ... as written.
    pub totals_row_function: Option<String>,
    pub totals_row_label: Option<String>,
}

/// The `tableStyleInfo` of a table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableStyleInfo {
    pub name: String,
    pub first_column: bool,
    pub last_column: bool,
    pub row_stripes: bool,
    pub column_stripes: bool,
}

/// A table part. See the [module](self).
#[derive(Clone, Debug)]
pub struct Table {
    source: Arc<Vec<u8>>,
    /// The bytes before the root: the XML declaration.
    head: Vec<u8>,
    root: Element,
    changed: bool,
}

impl Table {
    pub fn parse(source: Arc<Vec<u8>>) -> Result<Self> {
        let mut reader = XmlSource::new(&source);
        let opened = reader.root()?;
        if !opened.is("table") {
            return Err(OxmlError::UnexpectedElement(format!(
                "{} where table was expected",
                String::from_utf8_lossy(opened.start.name().as_ref())
            )));
        }
        let start = opened.tag.start;
        let root = Element::parse(&source[start..])?;
        Ok(Table {
            head: source[..start].to_vec(),
            root,
            source,
            changed: false,
        })
    }

    pub fn name(&self) -> String {
        self.root.tag.get("name").unwrap_or_default()
    }

    /// `displayName`, the name formulas use (the same as `name` in files
    /// Excel writes).
    pub fn display_name(&self) -> String {
        self.root
            .tag
            .get("displayName")
            .unwrap_or_else(|| self.name())
    }

    pub fn id(&self) -> Option<u32> {
        self.root.tag.u32("id")
    }

    /// The cells of the table, header and totals rows included.
    pub fn range(&self) -> Option<CellRange> {
        self.root
            .tag
            .get("ref")
            .as_deref()
            .and_then(CellRange::parse)
    }

    /// 1 for a header row (the default), 0 for none.
    pub fn header_row_count(&self) -> u32 {
        self.root.tag.u32("headerRowCount").unwrap_or(1)
    }

    pub fn totals_row_count(&self) -> u32 {
        self.root.tag.u32("totalsRowCount").unwrap_or(0)
    }

    /// The range of the table's filter, when it has one.
    pub fn auto_filter_range(&self) -> Option<CellRange> {
        self.root
            .child("autoFilter")?
            .tag
            .get("ref")
            .as_deref()
            .and_then(CellRange::parse)
    }

    /// The table's `autoFilter` element, when it has one.
    pub fn auto_filter(&self) -> Option<&Element> {
        self.root.child("autoFilter")
    }

    /// Puts `filter` in place of the table's `autoFilter`, or takes the
    /// element away (`None`). It comes first, as the schema has it.
    pub fn set_auto_filter(&mut self, filter: Option<Element>) {
        let at = self.root.children.iter().position(
            |node| matches!(node, Node::Element(element) if element.tag.is("autoFilter")),
        );
        match (at, filter) {
            (Some(at), Some(filter)) => self.root.children[at] = Node::Element(filter),
            (Some(at), None) => {
                self.root.children.remove(at);
            }
            (None, Some(filter)) => self.root.children.insert(0, Node::Element(filter)),
            (None, None) => return,
        }
        self.changed = true;
    }

    /// The name of the table style, when it has one.
    pub fn style_name(&self) -> Option<String> {
        self.root.child("tableStyleInfo")?.tag.get("name")
    }

    /// `tableStyleInfo`: the style and which of its parts the table shows.
    pub fn style_info(&self) -> Option<TableStyleInfo> {
        let info = self.root.child("tableStyleInfo")?;
        let flag = |name: &str| info.tag.bool(name).unwrap_or(false);
        Some(TableStyleInfo {
            name: info.tag.get("name")?,
            first_column: flag("showFirstColumn"),
            last_column: flag("showLastColumn"),
            row_stripes: flag("showRowStripes"),
            column_stripes: flag("showColumnStripes"),
        })
    }

    pub fn columns(&self) -> Vec<TableColumn> {
        let Some(columns) = self.root.child("tableColumns") else {
            return Vec::new();
        };
        columns
            .elements_named("tableColumn")
            .map(|column| TableColumn {
                id: column.tag.u32("id").unwrap_or(0),
                name: column.tag.get("name").unwrap_or_default(),
                calculated_formula: column.child("calculatedColumnFormula").map(Element::text),
                totals_row_formula: column.child("totalsRowFormula").map(Element::text),
                totals_row_function: column.tag.get("totalsRowFunction"),
                totals_row_label: column.tag.get("totalsRowLabel"),
            })
            .collect()
    }

    /// Edits the root element (its attributes, its columns, its filter) with
    /// `edit`, and marks the part changed.
    pub fn edit<R>(&mut self, edit: impl FnOnce(&mut Element) -> R) -> R {
        self.changed = true;
        edit(&mut self.root)
    }

    /// Whether an edit changed the part.
    pub fn is_changed(&self) -> bool {
        self.changed
    }

    /// Renames the table: `name` and `displayName`.
    pub fn rename(&mut self, to: &str) {
        self.root.tag.set("name", Some(to));
        self.root.tag.set("displayName", Some(to));
        self.changed = true;
    }

    /// Renames the column `from` (the header cell is the sheet's).
    pub fn rename_column(&mut self, from: &str, to: &str) -> bool {
        let lower = from.to_lowercase();
        let Some(column) = self.column_mut(|column| {
            column
                .tag
                .get("name")
                .is_some_and(|name| name.to_lowercase() == lower)
        }) else {
            return false;
        };
        column.tag.set("name", Some(to));
        self.changed = true;
        true
    }

    fn column_mut(&mut self, matches: impl Fn(&Element) -> bool) -> Option<&mut Element> {
        self.root.children.iter_mut().find_map(|node| match node {
            Node::Element(columns) if columns.tag.is("tableColumns") => {
                columns.children.iter_mut().find_map(|node| match node {
                    Node::Element(column) if column.tag.is("tableColumn") && matches(column) => {
                        Some(column)
                    }
                    _ => None,
                })
            }
            _ => None,
        })
    }

    /// Gives the table the cells `range`: `ref`, and the filter's range
    /// (header and data rows) when it has one.
    pub fn set_range(&mut self, range: CellRange) {
        self.root.tag.set("ref", Some(&range.to_string()));
        let totals = self.totals_row_count();
        let header = self.header_row_count();
        if let Some(filter) = self.root.children.iter_mut().find_map(|node| match node {
            Node::Element(filter) if filter.tag.is("autoFilter") => Some(filter),
            _ => None,
        }) {
            let last_row = range.last.row.saturating_sub(totals);
            let first_row = range.first.row.min(last_row);
            let _ = header;
            let filtered = CellRange::new(
                CellRef::new(first_row, range.first.column),
                CellRef::new(last_row, range.last.column),
            );
            filter.tag.set("ref", Some(&filtered.to_string()));
        }
        self.changed = true;
    }

    /// Inserts a column `name` at the 0-based `index` of the columns, with
    /// the next free id. The range is the caller's ([`Table::set_range`]).
    pub fn insert_column(&mut self, index: usize, name: &str) {
        let next = self
            .columns()
            .iter()
            .map(|column| column.id)
            .max()
            .unwrap_or(0)
            + 1;
        let prefix = crate::xml::prefix_of_name(&self.root.tag.name()).to_owned();
        let mut column = Element::new(&qualified(&prefix, "tableColumn"));
        column.tag.set("id", Some(&next.to_string()));
        column.tag.set("name", Some(name));
        self.edit_columns(|columns| {
            let at = index.min(columns.len());
            columns.insert(at, column.clone());
        });
    }

    /// Drops the column `name`; whether the table had it.
    pub fn drop_column(&mut self, name: &str) -> bool {
        let lower = name.to_lowercase();
        let mut found = false;
        self.edit_columns(|columns| {
            let before = columns.len();
            columns.retain(|column| {
                !column
                    .tag
                    .get("name")
                    .is_some_and(|n| n.to_lowercase() == lower)
            });
            found = columns.len() != before;
        });
        found
    }

    fn edit_columns(&mut self, mut edit: impl FnMut(&mut Vec<Element>)) {
        for node in &mut self.root.children {
            let Node::Element(columns) = node else {
                continue;
            };
            if !columns.tag.is("tableColumns") {
                continue;
            }
            let mut list: Vec<Element> = columns
                .children
                .iter()
                .filter_map(|node| match node {
                    Node::Element(column) => Some(column.clone()),
                    _ => None,
                })
                .collect();
            edit(&mut list);
            columns.tag.set("count", Some(&list.len().to_string()));
            columns.children = list.into_iter().map(Node::Element).collect();
            self.changed = true;
        }
    }

    /// Rewrites each formula of the columns (`calculatedColumnFormula` and
    /// `totalsRowFormula`, as stored) with `rewrite`, which gives the new
    /// text or `None`. Gives whether a formula changed.
    pub fn rewrite_formulas<E>(
        &mut self,
        mut rewrite: impl FnMut(&str) -> std::result::Result<Option<String>, E>,
    ) -> std::result::Result<bool, E> {
        let mut any = false;
        for node in &mut self.root.children {
            let Node::Element(columns) = node else {
                continue;
            };
            if !columns.tag.is("tableColumns") {
                continue;
            }
            for column in columns.children.iter_mut() {
                let Node::Element(column) = column else {
                    continue;
                };
                for formula in column.children.iter_mut() {
                    let Node::Element(formula) = formula else {
                        continue;
                    };
                    if !formula.tag.is("calculatedColumnFormula")
                        && !formula.tag.is("totalsRowFormula")
                    {
                        continue;
                    }
                    if let Some(new) = rewrite(&formula.text())? {
                        formula.children = vec![Node::Text(new)];
                        any = true;
                    }
                }
            }
        }
        self.changed |= any;
        Ok(any)
    }

    /// The part as it stands: the bytes it was read from while no edit
    /// changed it.
    pub fn to_xml(&self) -> Vec<u8> {
        if !self.changed {
            return self.source.to_vec();
        }
        let mut out = self.head.clone();
        self.root.write(&mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
        "\n",
        r#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="Expenses" displayName="Expenses" ref="A4:F17" totalsRowCount="1">"#,
        r#"<autoFilter ref="A4:F16"/><tableColumns count="2"><tableColumn id="1" name="Qty" totalsRowFunction="sum"/>"#,
        r#"<tableColumn id="2" name="Amount"><calculatedColumnFormula>Expenses[[#This Row],[Qty]]*2</calculatedColumnFormula></tableColumn>"#,
        r#"</tableColumns><tableStyleInfo name="TableStyleMedium2" showRowStripes="1"/></table>"#
    );

    #[test]
    fn a_table_is_read_and_edited_with_the_rest_of_the_part_kept() {
        let mut table = Table::parse(Arc::new(TABLE.as_bytes().to_vec())).unwrap();
        assert_eq!(table.to_xml(), TABLE.as_bytes());
        assert_eq!(
            (
                table.name(),
                table.range().unwrap().to_string(),
                table.totals_row_count()
            ),
            ("Expenses".to_owned(), "A4:F17".to_owned(), 1)
        );
        assert_eq!(table.auto_filter_range().unwrap().to_string(), "A4:F16");
        let mut filter = table.auto_filter().unwrap().clone();
        filter.tag.set("ref", Some("A4:F20"));
        table.set_auto_filter(Some(filter));
        assert_eq!(table.auto_filter_range().unwrap().to_string(), "A4:F20");
        table.set_auto_filter(None);
        assert!(table.auto_filter().is_none());
        table.set_auto_filter(Some(Element::new("autoFilter")));
        assert!(matches!(&table.root.children[0], Node::Element(e) if e.tag.is("autoFilter")));
        table = Table::parse(Arc::new(TABLE.as_bytes().to_vec())).unwrap();
        let columns = table.columns();
        assert_eq!(columns[0].totals_row_function.as_deref(), Some("sum"));
        assert_eq!(
            columns[1].calculated_formula.as_deref(),
            Some("Expenses[[#This Row],[Qty]]*2")
        );
        table.rename("Costs");
        assert!(table.rename_column("amount", "Total"));
        table
            .rewrite_formulas::<OxmlError>(|text| {
                Ok(Some(
                    text.replace("Expenses", "Costs").replace("Qty", "Quantity"),
                ))
            })
            .unwrap();
        table.insert_column(1, "Tax");
        assert!(table.drop_column("Qty"));
        table.set_range(CellRange::parse("A4:G20").unwrap());
        let written = String::from_utf8(table.to_xml()).unwrap();
        assert_eq!(
            written,
            concat!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
                "\n",
                r#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="Costs" displayName="Costs" ref="A4:G20" totalsRowCount="1">"#,
                r#"<autoFilter ref="A4:G19"/><tableColumns count="2"><tableColumn id="3" name="Tax"/>"#,
                r#"<tableColumn id="2" name="Total"><calculatedColumnFormula>Costs[[#This Row],[Quantity]]*2</calculatedColumnFormula></tableColumn>"#,
                r#"</tableColumns><tableStyleInfo name="TableStyleMedium2" showRowStripes="1"/></table>"#
            )
        );
        assert!(!table.drop_column("missing"));
    }
}
