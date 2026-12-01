//! Inserting and deleting rows and columns (piece 5 of #724), with every
//! reference that follows: formulas and shared formulas, merges, validations
//! and conditional formats (their formulas re-based where Excel splits
//! them), names, tables, hyperlinks, drawing anchors, notes and their
//! shapes, the filter, panes and breaks, row and column properties.
//!
//! A change is planned before it is made, as the sheet changes of piece 4
//! are: every part it touches is read and rewritten into a [`Plan`], the
//! refusals come out of that pass, and only a plan that passed is written,
//! so a refused change changes nothing. What the rewrite makes of a
//! reference is the formula crate's (`rewrite`, `GridChange`); what each
//! place that holds one does is `holders.toml` (rows and columns columns),
//! written down in the code of this module and checked against it by
//! `the_registry_and_the_rows_and_columns_agree`.
//!
//! Where it lives: `sheet` is the changed sheet's cells (a byte pass: a
//! row that holds no formula is only renumbered), `children` the other
//! children of its root (merges, validations, filter, panes...), `parts`
//! the other parts of the package, `tables` the table parts.

mod children;
mod copy_rows;
mod parts;
mod sheet;
mod tables;

use oxoffice_xlsx_formula::{
    AreaRule, Axis, Change, GridChange, Order, Rewritten, rewrite, rewrite_area_by, rewrite_name,
};
use oxoffice_xlsx_oxml::namespaces::transitional_relationship_type;
use oxoffice_xlsx_oxml::reference::{MAX_COLUMNS, MAX_ROWS, parse_column_span, parse_row_span};
use std::borrow::Cow;

pub use copy_rows::CopyRowsOptions;

use crate::sheet_ops::{Plan, Stop, bytes_mention, text_mentions};
use crate::{Error, Result, SheetKind, Workbook, WorksheetMut};

/// What a change makes of a reference: the changes in order (the rows or
/// columns first, then those of the tables it removes or cuts), the sheets
/// in tab order as they were, the sheet it is about.
pub(crate) struct Ctx<'a> {
    pub(crate) grid: GridChange<'a>,
    pub(crate) changes: Vec<Change<'a>>,
    pub(crate) order: Order<'a>,
    /// `insert rows`, `delete columns`: for the messages.
    pub(crate) what: &'static str,
    /// Texts a part must mention to be read: the sheet's name, and the
    /// names of the tables whose columns go.
    pub(crate) needles: Vec<String>,
}

impl Ctx<'_> {
    pub(crate) fn sheet(&self) -> &str {
        self.grid.sheet
    }

    pub(crate) fn rows(&self) -> bool {
        self.grid.axis == Axis::Rows
    }

    /// Whether the sheet `home` is the one that changes.
    pub(crate) fn on_sheet(&self, home: &str) -> bool {
        self.grid.names(home)
    }

    pub(crate) fn refusal(&self, why: impl std::fmt::Display) -> Stop {
        Stop::Refused(format!("cannot {} in {:?}: {why}", self.what, self.sheet()))
    }

    /// `text`, a formula written on the sheet `home`, after every change;
    /// `None` when it is as it was. A formula that cannot be read stops the
    /// change when it may refer to the sheet.
    pub(crate) fn formula(
        &self,
        home: &str,
        text: &str,
    ) -> std::result::Result<Option<String>, Stop> {
        self.rewritten(home, text, false)
    }

    /// The formula of a defined name after the change: its relative
    /// references stay (they are offsets), see `rewrite_name`.
    pub(crate) fn name_formula(
        &self,
        home: &str,
        text: &str,
    ) -> std::result::Result<Option<String>, Stop> {
        self.rewritten(home, text, true)
    }

    fn rewritten(
        &self,
        home: &str,
        text: &str,
        name: bool,
    ) -> std::result::Result<Option<String>, Stop> {
        let mut current: Cow<'_, str> = Cow::Borrowed(text);
        let mut changed = false;
        for change in &self.changes {
            let done = if name {
                rewrite_name(&current, home, &self.order, change)
            } else {
                rewrite(&current, home, &self.order, change)
            };
            match done {
                Ok(rewritten) => {
                    if rewritten.changed {
                        current = Cow::Owned(rewritten.text);
                        changed = true;
                    }
                }
                Err(error) => {
                    return if self.on_sheet(home) || text_mentions(text, &self.needles) {
                        Err(self.refusal(format_args!("`{text}` cannot be read ({error})")))
                    } else {
                        Ok(None)
                    };
                }
            }
        }
        Ok(changed.then(|| current.into_owned()))
    }

    /// The areas `text` (a `sqref`, a `ref`) after the change, on the sheet
    /// `home`.
    pub(crate) fn area(&self, home: &str, text: &str, rule: AreaRule) -> Rewritten {
        rewrite_area_by(text, home, &self.changes[0], rule).unwrap_or(Rewritten {
            text: text.to_owned(),
            changed: false,
            lost: 0,
        })
    }
}

/// What a pass over one part gives back.
pub(crate) enum Out {
    Keep,
    Replace(Vec<u8>),
    Remove,
}

/// The rows or columns an Excel selection names: `5:6`, `7`, `C:D`.
fn parse_span(text: &str, rows: bool) -> Result<(u32, u32)> {
    let parsed = if rows {
        parse_row_span(text.trim())
    } else {
        parse_column_span(text.trim())
    };
    parsed.ok_or_else(|| Error::InvalidReference {
        reference: text.to_owned(),
    })
}

impl Workbook {
    /// The parts `owner` relates to by a relationship whose type ends with
    /// `suffix`: `(relationship id, part)`.
    pub(crate) fn related_by(&self, owner: &str, suffix: &str) -> Vec<(String, String)> {
        let Some(relationships) = self.package.get_part_rels(owner) else {
            return Vec::new();
        };
        relationships
            .items
            .iter()
            .filter(|relationship| {
                !crate::open::is_external(relationship)
                    && transitional_relationship_type(&relationship.rel_type).ends_with(suffix)
            })
            .map(|relationship| {
                (
                    relationship.id.clone(),
                    oxoffice_opc::OpcPackage::resolve_rel_target(owner, &relationship.target),
                )
            })
            .collect()
    }

    /// Inserts or deletes the rows or columns `at..at + count` (0-based) of
    /// the sheet at `position`. See the [module](self).
    pub(crate) fn change_grid(
        &mut self,
        position: usize,
        axis: Axis,
        insert: bool,
        at: u32,
        count: u32,
    ) -> Result<()> {
        let what = match (insert, axis == Axis::Rows) {
            (true, true) => "insert rows",
            (false, true) => "delete rows",
            (true, false) => "insert columns",
            (false, false) => "delete columns",
        };
        let plan = self.plan_grid(position, axis, insert, at, count, what)?;
        self.finish_grid(plan);
        Ok(())
    }

    /// The plan of a change of the grid, every refusal made and nothing
    /// written; `what` (`insert rows`, `copy rows`) is how its refusals name
    /// the change.
    pub(crate) fn plan_grid(
        &self,
        position: usize,
        axis: Axis,
        insert: bool,
        at: u32,
        count: u32,
        what: &'static str,
    ) -> Result<Plan> {
        // Whether the workbook holds a formula is read before the change: a
        // change that deletes the last one would otherwise leave a calculation
        // chain that names cells that are gone.
        self.holds_formula();
        let entry = &self.sheets[position];
        let sheet_name = entry.name.clone();
        let sheet_part = entry.part.clone();
        let rows = axis == Axis::Rows;
        let (noun, limit) = if rows {
            ("rows", MAX_ROWS)
        } else {
            ("columns", MAX_COLUMNS)
        };
        if entry.kind != SheetKind::Worksheet {
            return Err(Error::Refused(format!(
                "{sheet_name:?} is a {}, which has no {noun}",
                entry.kind.as_str()
            )));
        }
        if count == 0
            || at >= limit
            || (!insert && u64::from(at) + u64::from(count) > u64::from(limit))
        {
            return Err(Error::InvalidArgument(format!(
                "{noun} {}..{} are outside the sheet",
                at + 1,
                u64::from(at) + u64::from(count)
            )));
        }
        let names = self.sheet_names();
        let order: Vec<&str> = names.iter().map(String::as_str).collect();
        let first_change = match (insert, rows) {
            (true, true) => Change::InsertRows {
                sheet: &sheet_name,
                at,
                count,
            },
            (false, true) => Change::DeleteRows {
                sheet: &sheet_name,
                at,
                count,
            },
            (true, false) => Change::InsertColumns {
                sheet: &sheet_name,
                at,
                count,
            },
            (false, false) => Change::DeleteColumns {
                sheet: &sheet_name,
                at,
                count,
            },
        };
        let grid = first_change.grid().expect("a grid change");

        // What the tables, notes and shapes of the sheet need, read first:
        // it decides refusals and the changes a table adds to the chain.
        let related = tables::Related::read(self, &sheet_part, &sheet_name, &grid, what)
            .map_err(|stop| stop.into_error(&sheet_part))?;
        let mut changes = vec![first_change];
        let mut needles = vec![sheet_name.clone()];
        related.extra_changes(&mut changes, &mut needles);
        let ctx = Ctx {
            grid,
            changes,
            order: Order(&order),
            what,
            needles,
        };

        let mut plan = Plan::default();
        let removed_filter = self
            .plan_changed_sheet(&mut plan, &ctx, position, &related)
            .map_err(|stop| stop.into_error(&sheet_part))?;
        self.plan_other_sheets(&mut plan, &ctx, position)?;
        self.plan_related_parts(&mut plan, &ctx, position, &related)?;
        self.plan_grid_names(&mut plan, &ctx, position, removed_filter)?;
        Ok(plan)
    }

    /// Writes the plan of a change of the grid and calculates what it moved.
    pub(crate) fn finish_grid(&mut self, plan: Plan) {
        // The graph reads the cells where they were: forgotten, and the next
        // calculation reads the workbook again and calculates it whole (a
        // formula that read a deleted row now reads `#REF!`, one that read
        // across an insertion reads more cells).
        self.calc.invalidate();
        self.calc.first_complete = true;
        let app = None;
        self.commit(plan, app);
        if self.calc.mode == crate::Calculation::Automatic {
            // A change is made: a calculation that cannot be made leaves
            // the save to ask Excel for it.
            if self
                .calculate(false, crate::CalcOptions::default())
                .is_err()
            {
                self.require_calculation();
            }
        } else {
            self.calc.pending = true;
        }
    }

    /// The names of the workbook after the change. A name of the sheet's
    /// filter goes with the filter.
    fn plan_grid_names(
        &self,
        plan: &mut Plan,
        ctx: &Ctx<'_>,
        position: usize,
        removed_filter: bool,
    ) -> Result<()> {
        let mut changed = false;
        let mut names = Vec::new();
        for mut name in self.workbook.defined_name_elements() {
            let local = name.tag.u32("localSheetId");
            let home = local
                .and_then(|local| self.sheets.get(local as usize))
                .map_or("", |sheet| sheet.name.as_str());
            let own = local == Some(position as u32);
            if removed_filter
                && own
                && name.tag.get("name").as_deref() == Some("_xlnm._FilterDatabase")
            {
                changed = true;
                continue;
            }
            let text = name.text();
            if !text.is_empty()
                && let Some(new) = parts::name_text(ctx, home, own, &text)
                    .map_err(|stop| stop.into_error(&self.workbook_part))?
            {
                name.children = vec![oxoffice_xlsx_oxml::Node::Text(new)];
                changed = true;
            }
            names.push(name);
        }
        if changed {
            plan.names = Some(names);
        }
        Ok(())
    }

    /// The other sheets: their formulas, validations, conditional formats
    /// and links that read the changed sheet. A sheet whose bytes do not
    /// mention it is never read.
    fn plan_other_sheets(&self, plan: &mut Plan, ctx: &Ctx<'_>, position: usize) -> Result<()> {
        for other in 0..self.sheets.len() {
            let entry = &self.sheets[other];
            if other == position || entry.kind != SheetKind::Worksheet {
                continue;
            }
            let bytes = self.current_bytes(plan, &entry.part)?;
            if !ctx
                .needles
                .iter()
                .any(|needle| bytes_mention(&bytes, needle))
            {
                continue;
            }
            let rewritten = self
                .rewrite_sheet(&bytes, ctx, &entry.name, false, &Default::default())
                .map_err(|stop| stop.into_error(&entry.part))?;
            if let Out::Replace(new) = rewritten {
                plan.parts.insert(entry.part.clone(), new);
            }
        }
        Ok(())
    }
}

impl WorksheetMut<'_> {
    /// Inserts `rows` (`5:6`, as Excel's selection reads: two rows, the old
    /// rows 5 and below move down) before the rows they name. Every
    /// reference follows: formulas, merges, validations and conditional
    /// formats, names, tables, links, shapes, notes, the filter, panes and
    /// breaks; the new rows take the formats of the row above.
    ///
    /// Refused, with nothing changed: rows through an array formula or a
    /// data table, a table header cut, content pushed off the sheet, a pivot
    /// table cut, form controls and a sheet an unread part would leave
    /// stale. See `docs/` and the spec of #724.
    pub fn insert_rows(&mut self, rows: &str) -> Result<()> {
        let (first, last) = parse_span(rows, true)?;
        self.workbook
            .change_grid(self.position, Axis::Rows, true, first, last - first + 1)
    }

    /// Deletes `rows` (`5:6`): the rows below move up and every reference
    /// follows, a reference to a deleted row becoming `#REF!`.
    pub fn delete_rows(&mut self, rows: &str) -> Result<()> {
        let (first, last) = parse_span(rows, true)?;
        let linked = self.linked_relationships();
        self.workbook
            .change_grid(self.position, Axis::Rows, false, first, last - first + 1)?;
        self.release_relationships(linked);
        Ok(())
    }

    /// Inserts `columns` (`C:D`) before the columns they name: see
    /// [`WorksheetMut::insert_rows`]; the new columns take the width, format
    /// and outline of the column to their left.
    pub fn insert_columns(&mut self, columns: &str) -> Result<()> {
        let (first, last) = parse_span(columns, false)?;
        self.workbook
            .change_grid(self.position, Axis::Columns, true, first, last - first + 1)
    }

    /// Deletes `columns` (`C:D`): see [`WorksheetMut::delete_rows`].
    pub fn delete_columns(&mut self, columns: &str) -> Result<()> {
        let (first, last) = parse_span(columns, false)?;
        let linked = self.linked_relationships();
        self.workbook
            .change_grid(self.position, Axis::Columns, false, first, last - first + 1)?;
        self.release_relationships(linked);
        Ok(())
    }
}

/// The holders a rows or columns change handles, `(part, element, attribute)`
/// as `holders.toml` names them, for the test that the registry and the code
/// agree.
#[cfg(test)]
pub(crate) fn handled_holders()
-> std::collections::HashSet<(&'static str, &'static str, Option<&'static str>)> {
    let mut handled = std::collections::HashSet::new();
    handled.extend(sheet::HOLDERS);
    handled.extend(children::HOLDERS);
    handled.extend(parts::HOLDERS);
    handled.extend(tables::HOLDERS);
    handled
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::holders::{Action, registry};

    /// Every holder the registry says a rows or columns change rewrites,
    /// removes or refuses is one the code handles, and the code handles no
    /// holder the registry does not list.
    #[test]
    fn the_registry_and_the_rows_and_columns_agree() {
        let handled = handled_holders();
        let mut listed = HashSet::new();
        let mut missing = Vec::new();
        for holder in &registry().holders {
            let key = (
                holder.part.as_str(),
                holder.element.as_str(),
                holder.attribute.as_deref(),
            );
            let acts = |action: Action| {
                matches!(
                    action,
                    Action::Rewritten | Action::Removed | Action::Refuses
                )
            };
            if acts(holder.rows) || acts(holder.columns) {
                listed.insert(key);
                if !handled
                    .iter()
                    .any(|(part, element, attribute)| (*part, *element, *attribute) == key)
                {
                    missing.push(key);
                }
            }
        }
        assert!(
            missing.is_empty(),
            "holders of rows and columns that nothing handles: {missing:?}"
        );
        for (part, element, attribute) in &handled {
            assert!(
                registry().holders.iter().any(|holder| holder.part == *part
                    && holder.element == *element
                    && holder.attribute.as_deref() == *attribute),
                "{part} {element} {attribute:?} is handled and not in holders.toml"
            );
        }
        assert!(listed.len() > 50);
    }
}
