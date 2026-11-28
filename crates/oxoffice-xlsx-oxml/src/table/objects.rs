//! What piece 7 of #724 adds to a table part: building one, its style and
//! its totals row.

use super::*;

/// What a new table is made of.
#[derive(Clone, Debug)]
pub struct NewTable<'a> {
    pub id: u32,
    pub name: &'a str,
    /// The cells of the table, header and totals row included.
    pub range: CellRange,
    /// The column names as stored.
    pub columns: &'a [String],
    pub style: Option<&'a str>,
    pub show_first_column: bool,
    pub show_last_column: bool,
    pub show_row_stripes: bool,
    pub show_column_stripes: bool,
    /// The SpreadsheetML main namespace to write the part in.
    pub namespace: &'a str,
}

/// What a column of a new totals row holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Total {
    /// `sum`, `count`, ... for a column that totals, else `None`.
    pub function: Option<String>,
    pub label: Option<String>,
}

impl Table {
    /// A table part as Excel writes one: the root, its `autoFilter` over the
    /// header and body, the columns and the style.
    pub fn create(new: &NewTable<'_>) -> Result<Self> {
        let mut root = Element::new("table");
        root.tag.set("xmlns", Some(new.namespace));
        root.tag.set("id", Some(&new.id.to_string()));
        root.tag.set("name", Some(new.name));
        root.tag.set("displayName", Some(new.name));
        root.tag.set("ref", Some(&new.range.to_string()));
        root.tag.set("totalsRowShown", Some("0"));
        let mut filter = Element::new("autoFilter");
        filter.tag.set("ref", Some(&new.range.to_string()));
        let mut columns = Element::new("tableColumns");
        columns
            .tag
            .set("count", Some(&new.columns.len().to_string()));
        for (index, name) in new.columns.iter().enumerate() {
            let mut column = Element::new("tableColumn");
            column.tag.set("id", Some(&(index + 1).to_string()));
            column.tag.set("name", Some(name));
            columns.children.push(Node::Element(column));
        }
        let mut style = Element::new("tableStyleInfo");
        style.tag.set("name", new.style);
        for (attribute, on) in [
            ("showFirstColumn", new.show_first_column),
            ("showLastColumn", new.show_last_column),
            ("showRowStripes", new.show_row_stripes),
            ("showColumnStripes", new.show_column_stripes),
        ] {
            style.tag.set(attribute, Some(if on { "1" } else { "0" }));
        }
        root.children = vec![
            Node::Element(filter),
            Node::Element(columns),
            Node::Element(style),
        ];
        let mut bytes = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#.to_vec();
        bytes.push(b'\n');
        root.write(&mut bytes);
        let mut table = Table::parse(Arc::new(bytes))?;
        table.changed = true;
        Ok(table)
    }

    /// Gives the table the style `name`, or none.
    pub fn set_style(&mut self, name: Option<&str>) {
        if self.root.child("tableStyleInfo").is_none() {
            self.root
                .children
                .push(Node::Element(Element::new("tableStyleInfo")));
        }
        for node in &mut self.root.children {
            if let Node::Element(style) = node
                && style.tag.is("tableStyleInfo")
            {
                style.tag.set("name", name);
            }
        }
        self.changed = true;
    }

    /// Turns the totals row on, with what each column holds in it, or off.
    /// The range is the caller's ([`Table::set_range`], after this).
    pub fn set_totals(&mut self, totals: Option<&[Total]>) {
        self.root.tag.set("totalsRowCount", totals.map(|_| "1"));
        self.root
            .tag
            .set("totalsRowShown", totals.is_none().then_some("0"));
        for node in &mut self.root.children {
            let Node::Element(columns) = node else {
                continue;
            };
            if !columns.tag.is("tableColumns") {
                continue;
            }
            let mut position = 0;
            for column in &mut columns.children {
                let Node::Element(column) = column else {
                    continue;
                };
                for attribute in ["totalsRowFunction", "totalsRowLabel"] {
                    column.tag.set(attribute, None);
                }
                column.children.retain(|child| {
                    !matches!(child, Node::Element(child) if child.tag.is("totalsRowFormula"))
                });
                if let Some(total) = totals.and_then(|totals| totals.get(position)) {
                    column
                        .tag
                        .set("totalsRowFunction", total.function.as_deref());
                    column.tag.set("totalsRowLabel", total.label.as_deref());
                }
                position += 1;
            }
        }
        self.changed = true;
    }

    /// Sets what the totals row holds under the column `name`: a function
    /// (`sum`, `average`, `count`, `countNums`, `max`, `min`, `stdDev`, `var`),
    /// `custom` with its `formula` (stored without the `=`), or nothing. The
    /// label the column held is dropped. Returns whether the column exists.
    pub fn set_column_total(
        &mut self,
        name: &str,
        function: Option<&str>,
        formula: Option<&str>,
    ) -> bool {
        let lower = name.to_lowercase();
        let prefix = crate::xml::prefix_of_name(&self.root.tag.name()).to_owned();
        let Some(column) = self.column_mut(|column| {
            column
                .tag
                .get("name")
                .is_some_and(|n| n.to_lowercase() == lower)
        }) else {
            return false;
        };
        column.tag.set("totalsRowFunction", function);
        column.tag.set("totalsRowLabel", None);
        column.children.retain(
            |child| !matches!(child, Node::Element(child) if child.tag.is("totalsRowFormula")),
        );
        if let Some(formula) = formula {
            let mut element = Element::new(&qualified(&prefix, "totalsRowFormula"));
            element.children.push(Node::Text(formula.to_owned()));
            // After `calculatedColumnFormula`, before the rest.
            let at = column
                .children
                .iter()
                .position(|child| {
                    !matches!(child, Node::Element(child) if child.tag.is("calculatedColumnFormula"))
                })
                .unwrap_or(column.children.len());
            column.children.insert(at, Node::Element(element));
        }
        self.changed = true;
        true
    }

    /// Writes `formula` as the column's `calculatedColumnFormula`, or
    /// removes it.
    pub fn set_calculated_formula(&mut self, name: &str, formula: Option<&str>) {
        let lower = name.to_lowercase();
        let prefix = crate::xml::prefix_of_name(&self.root.tag.name()).to_owned();
        if let Some(column) = self.column_mut(|column| {
            column
                .tag
                .get("name")
                .is_some_and(|n| n.to_lowercase() == lower)
        }) {
            column.children.retain(|child| {
                !matches!(child, Node::Element(child) if child.tag.is("calculatedColumnFormula"))
            });
            if let Some(formula) = formula {
                let mut element = Element::new(&qualified(&prefix, "calculatedColumnFormula"));
                element.children.push(Node::Text(formula.to_owned()));
                column.children.insert(0, Node::Element(element));
            }
            self.changed = true;
        }
    }

    /// The `id` the table was given.
    pub fn set_id(&mut self, id: u32) {
        self.root.tag.set("id", Some(&id.to_string()));
        self.changed = true;
    }
}
