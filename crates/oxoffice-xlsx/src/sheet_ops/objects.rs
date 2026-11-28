//! What renaming a defined name or a table, renaming or dropping a column
//! of a table, and turning a table into a range make of the formulas that
//! name them (piece 7 of #724): the same plan as a sheet change, over the
//! same registry of holders, with the changes of the table and name rules
//! of the formula crate.

use std::sync::Arc;

use oxoffice_xlsx_formula::TableShape;
use oxoffice_xlsx_oxml::worksheet::{SheetIndex, children_named, replace_children};
use oxoffice_xlsx_oxml::{Element, Node};

use super::*;

/// What a table change rewrites.
pub(crate) enum TableChange<'a> {
    Rename {
        from: &'a str,
        to: &'a str,
    },
    RenameColumn {
        table: &'a str,
        from: &'a str,
        to: &'a str,
    },
    DropColumns {
        table: &'a str,
        columns: &'a [String],
    },
}

impl Workbook {
    /// The bytes of a sheet's part as they stand, staged edits included.
    pub(crate) fn sheet_bytes(&self, position: usize) -> Result<Vec<u8>> {
        let part = self.sheets[position].part.clone();
        Ok(self.current_bytes(&Plan::default(), &part)?.into_owned())
    }

    /// Gives a sheet's part these bytes: what was staged for it is in them.
    pub(crate) fn put_sheet_bytes(&mut self, position: usize, bytes: Vec<u8>) {
        let mut plan = Plan::default();
        plan.parts.insert(self.sheets[position].part.clone(), bytes);
        self.commit(plan, None);
    }

    /// The formulas of a sheet's tables read their columns' names again, and
    /// the graph reads the tables again (a table added, resized or given a
    /// totals row is one the evaluator must see).
    pub(crate) fn forget_guards(&mut self) {
        self.calc.invalidate();
        self.calc.values_changed();
        for sheet in &mut self.sheets {
            sheet.guards = Default::default();
        }
    }

    /// Renames the defined name `from`: its record and every formula that
    /// uses it.
    pub(crate) fn rename_name_everywhere(
        &mut self,
        from: &str,
        to: &str,
        sheet: Option<&str>,
        local: Option<u32>,
    ) -> Result<()> {
        let names = self.sheet_names();
        let order: Vec<&str> = names.iter().map(String::as_str).collect();
        let verb = format!("rename name {from:?}");
        let ctx = Context {
            class: Class::Rename,
            verb: &verb,
            changes: vec![Change::RenameName {
                from,
                to,
                scope: sheet,
            }],
            order: Order(&order),
            sheet: "",
            to: None,
            sheet_id: None,
            table_ids: Vec::new(),
            needles: vec![from.to_owned()],
        };
        let mut plan = Plan::default();
        self.plan_parts(&mut plan, &ctx, &HashSet::new())?;
        self.plan_link_targets(&mut plan, &ctx, &HashSet::new());
        self.plan_names(&mut plan, Some(&ctx), &Some)?;
        let mut records = plan
            .names
            .take()
            .unwrap_or_else(|| self.workbook.defined_name_elements());
        for record in &mut records {
            let name = xstring::decode(&record.tag.get("name").unwrap_or_default()).into_owned();
            if same(&name, from) && record.tag.u32("localSheetId") == local {
                record.tag.set("name", Some(&xstring::encode(to)));
            }
        }
        plan.names = Some(records);
        self.commit(plan, None);
        Ok(())
    }

    /// Changes a table: every formula that names it or one of its columns
    /// follows, `edit` changes its part, and what a sheet's table guards
    /// read is read again.
    pub(crate) fn change_table(
        &mut self,
        part: &str,
        change: TableChange<'_>,
        edit: impl FnOnce(&mut Table),
    ) -> Result<()> {
        let names = self.sheet_names();
        let order: Vec<&str> = names.iter().map(String::as_str).collect();
        let (verb, changes, class, needle) = match &change {
            TableChange::Rename { from, to } => (
                format!("rename table {from:?}"),
                vec![Change::RenameTable { from, to }],
                Class::Rename,
                *from,
            ),
            TableChange::RenameColumn { table, from, to } => (
                format!("rename column {from:?} of table {table:?}"),
                vec![Change::RenameTableColumn { table, from, to }],
                Class::Rename,
                *table,
            ),
            TableChange::DropColumns { table, columns } => (
                format!("drop columns of table {table:?}"),
                columns
                    .iter()
                    .map(|column| Change::DeleteTableColumn { table, column })
                    .collect(),
                Class::Remove,
                *table,
            ),
        };
        let ctx = Context {
            class,
            verb: &verb,
            changes,
            order: Order(&order),
            sheet: "",
            to: None,
            sheet_id: None,
            table_ids: Vec::new(),
            needles: vec![needle.to_owned()],
        };
        let mut plan = Plan::default();
        self.plan_parts(&mut plan, &ctx, &HashSet::new())?;
        self.plan_names(&mut plan, Some(&ctx), &Some)?;
        let bytes = self.current_bytes(&plan, part)?.into_owned();
        let mut table = Table::parse(Arc::new(bytes)).map_err(|error| Error::MalformedPart {
            part: part.to_owned(),
            message: error.to_string(),
        })?;
        edit(&mut table);
        plan.parts.insert(part.to_owned(), table.to_xml());
        self.commit(plan, None);
        self.forget_guards();
        Ok(())
    }

    /// Turns the table of `part` on the sheet at `position` into a range:
    /// its structured references read the cells they named, its part and
    /// the reference to it go, the cells stay. A `[#This Row]` reference of
    /// a cell of the table's rows becomes the cell of that row; one that
    /// is anywhere else becomes `#REF!`.
    pub(crate) fn table_to_range(
        &mut self,
        position: usize,
        part: &str,
        table: &Table,
    ) -> Result<()> {
        let names = self.sheet_names();
        let order: Vec<&str> = names.iter().map(String::as_str).collect();
        let sheet = self.sheets[position].name.clone();
        let sheet_part = self.sheets[position].part.clone();
        let name = table.display_name();
        let range = table.range().ok_or_else(|| Error::MalformedPart {
            part: part.to_owned(),
            message: "the table has no range".to_owned(),
        })?;
        let columns: Vec<String> = table
            .columns()
            .iter()
            .map(|column| xstring::decode(&column.name).into_owned())
            .collect();
        let shape = |row| TableShape {
            name: &name,
            sheet: &sheet,
            first_row: range.first.row,
            last_row: range.last.row,
            first_column: range.first.column,
            last_column: range.last.column,
            header: table.header_row_count() > 0,
            totals: table.totals_row_count() > 0,
            columns: &columns,
            row,
        };
        let verb = format!("remove table {name:?}");
        let mut plan = Plan::default();

        // The cells of the table's own rows read their row.
        let bytes = self.current_bytes(&plan, &sheet_part)?.into_owned();
        let index = SheetIndex::build(&bytes).map_err(|error| Error::MalformedPart {
            part: sheet_part.clone(),
            message: error.to_string(),
        })?;
        let mut spans: Vec<_> = index
            .rows
            .iter()
            .filter(|span| (range.first.row..=range.last.row).contains(&span.row))
            .filter(|span| {
                bytes[span.range.clone()]
                    .windows(8)
                    .any(|window| window.eq_ignore_ascii_case(b"this row"))
            })
            .collect();
        spans.sort_by_key(|span| span.range.start);
        let mut out = Vec::with_capacity(bytes.len());
        let mut at = 0;
        let mut changed = false;
        for span in spans {
            let row_shape = shape(Some(span.row));
            let row_ctx = Context {
                class: Class::Remove,
                verb: &verb,
                changes: vec![Change::TableToRange(&row_shape)],
                order: Order(&order),
                sheet: "",
                to: None,
                sheet_id: None,
                table_ids: Vec::new(),
                needles: vec![name.clone()],
            };
            let row = &bytes[span.range.clone()];
            let rewritten = rewrite_values::<Stop>(
                row,
                &[Target {
                    element: "f",
                    attribute: None,
                }],
                |_, text| {
                    Ok(match text {
                        Some(text) => row_ctx
                            .rewrite_text(&sheet, text)?
                            .map_or(Edit::Keep, Edit::Set),
                        None => Edit::Keep,
                    })
                },
            )
            .map_err(|stop| stop.into_error(&sheet_part))?;
            if let Some(rewritten) = rewritten {
                out.extend_from_slice(&bytes[at..span.range.start]);
                out.extend_from_slice(&rewritten);
                at = span.range.end;
                changed = true;
            }
        }
        if changed {
            out.extend_from_slice(&bytes[at..]);
            plan.parts.insert(sheet_part.clone(), out);
        }

        // Everything else, for the rest of the workbook.
        let general = shape(None);
        let ctx = Context {
            class: Class::Remove,
            verb: &verb,
            changes: vec![Change::TableToRange(&general)],
            order: Order(&order),
            sheet: "",
            to: None,
            sheet_id: None,
            table_ids: table.id().into_iter().collect(),
            needles: vec![name.clone()],
        };
        let skip: HashSet<String> = [part.to_lowercase()].into();
        self.plan_parts(&mut plan, &ctx, &skip)?;
        self.plan_names(&mut plan, Some(&ctx), &Some)?;

        // The reference of the sheet to the part goes with the part.
        let relationship_id = self
            .package
            .get_part_rels(&sheet_part)
            .and_then(|relationships| {
                relationships.items.iter().find(|relationship| {
                    !is_external(relationship)
                        && OpcPackage::resolve_rel_target(&sheet_part, &relationship.target)
                            .eq_ignore_ascii_case(part)
                })
            })
            .map(|relationship| relationship.id.clone());
        if let Some(id) = &relationship_id {
            let bytes = self.current_bytes(&plan, &sheet_part)?.into_owned();
            if let Some(without) =
                without_table_part(&bytes, id).map_err(|error| Error::MalformedPart {
                    part: sheet_part.clone(),
                    message: error.to_string(),
                })?
            {
                plan.parts.insert(sheet_part.clone(), without);
            }
        }
        plan.removed.insert(part.to_owned());
        self.commit(plan, None);
        if let Some(id) = relationship_id {
            self.package
                .remove_relationships_where(&sheet_part, |relationship| relationship.id == id);
            if self
                .package
                .get_part_rels(&sheet_part)
                .is_some_and(|relationships| relationships.items.is_empty())
            {
                self.package.remove_part_rels(&sheet_part);
            }
        }
        self.forget_guards();
        Ok(())
    }
}

/// `xml`, a sheet part, without the `tablePart` of relationship `id`, and
/// `tableParts` with it when it was the last: `None` when the sheet has no
/// such reference.
fn without_table_part(xml: &[u8], id: &str) -> std::result::Result<Option<Vec<u8>>, OxmlError> {
    let index = SheetIndex::build(xml)?;
    let Some(block) = children_named(xml, &index, "tableParts").into_iter().next() else {
        return Ok(None);
    };
    let mut element = Element::parse(block)?;
    let before = element.children.len();
    element.children.retain(|child| {
        !matches!(child, Node::Element(part)
            if part.tag.is("tablePart") && part.tag.get_prefixed("id").as_deref() == Some(id))
    });
    if element.children.len() == before {
        return Ok(None);
    }
    let remaining = element.elements().count();
    let blocks = if remaining == 0 {
        Vec::new()
    } else {
        element.tag.set("count", Some(&remaining.to_string()));
        vec![element.to_xml()]
    };
    Ok(Some(replace_children(xml, &index, "tableParts", &blocks)?))
}
