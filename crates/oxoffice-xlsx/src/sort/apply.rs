//! A sort made: the key values read, the order found, the cells moved and
//! what belongs to them, the `sortState` written, the formulas calculated.

use std::collections::{BTreeSet, HashMap, HashSet};

use oxoffice_xlsx_formula::move_references;
use oxoffice_xlsx_oxml::worksheet::{
    CT_Cell, CellChild, PermuteError, SheetEdits, SheetIndex, splice, splice_ranges,
};
use oxoffice_xlsx_oxml::{CellRange, CellRef, Element, Node, vml};

use super::block::{Block, Place};
use super::order::{Keys, value_of};
use super::state::{put_sort_state, write_sort_state};
use super::{SortCondition, SortOutcome, SortSpec, SortState};
use crate::filter::Target;
use crate::sheet_ops::Plan;
use crate::{Error, HiddenBy, Result, WorksheetMut};

fn refused<T>(message: String) -> Result<T> {
    Err(Error::Refused(message))
}

fn malformed(part: &str, error: impl std::fmt::Display) -> Error {
    Error::MalformedPart {
        part: part.to_owned(),
        message: error.to_string(),
    }
}

impl WorksheetMut<'_> {
    /// Sorts the rows of a block by the keys of `spec`, stable, in the order
    /// Excel gives: numbers, text, `FALSE` then `TRUE`, errors, blanks last
    /// (the reverse but the blanks when descending); a text that looks like a
    /// number is text. `Target::Range` sorts exactly the range (with
    /// `header`, its first row stays); `Target::Sheet` the body of the sheet's
    /// filter and `Target::Table(name)` the body of a table, both with the
    /// header implied.
    ///
    /// The cells of each row inside the block move with their formulas
    /// written as if copied (relative references shift by the distance the
    /// row moved, absolute ones stay), their styles, hyperlinks, notes and
    /// threads; a row keeps its height, visibility, outline level and style.
    /// Rows a filter hides do not move. What lies outside the block, and
    /// every reference to a cell of it, stay as they are. A `sortState`
    /// records the sort, in the filter or the table of the block, else in the
    /// sheet.
    ///
    /// Refused, with nothing changed: a key outside the block or twice, none
    /// or more than 64, a merge, an array formula, a data table, a spill
    /// range or a pivot table in the block, a range that cuts a table, a
    /// formula key that is skipped (or not current in manual mode: an
    /// automatic workbook is calculated first).
    pub fn sort(&mut self, target: Target<'_>, spec: &SortSpec) -> Result<SortOutcome> {
        self.require_worksheet("sort")?;
        self.workbook.holds_formula();
        let sheet_part = self.read().entry().part.clone();
        let block = self.sort_block(target, spec)?;
        let key_columns = self.sort_columns(&block, spec)?;
        self.sort_refusals(&block, &sheet_part)?;

        let rows = (block.last - block.first + 1) as usize;
        self.workbook.calculate_for_values();
        let keys = self.sort_keys(&block, &key_columns, spec)?;

        // The rows a filter hides stay; the others are ordered among theirs.
        let filtered = self
            .read()
            .filtered_ranges()?
            .into_iter()
            .any(|(first, last)| first <= block.last && block.first <= last);
        let fixed: HashSet<u32> = if filtered {
            self.read()
                .row_dimensions_in(block.first, block.last, false)?
                .into_iter()
                .filter(|row| row.hidden_by == Some(HiddenBy::Filter))
                .map(|row| row.row)
                .collect()
        } else {
            HashSet::new()
        };
        let lines: Vec<usize> = (0..rows)
            .filter(|line| !fixed.contains(&(block.first + *line as u32)))
            .collect();
        let order = keys.order(&lines);
        let moves: Vec<(u32, u32)> = lines
            .iter()
            .zip(&order)
            .filter(|(to, from)| to != from)
            .map(|(to, from)| (block.first + *from as u32, block.first + *to as u32))
            .collect();

        let mut plan = Plan::default();
        // The sheet as it stands: its own index when nothing is staged.
        let staged;
        let (sheet_bytes, index): (&[u8], &SheetIndex) = if self.read().entry().edits.is_empty() {
            self.read().index()?
        } else {
            let bytes = self
                .workbook
                .current_bytes(&plan, &sheet_part)?
                .into_owned();
            let built = SheetIndex::build(&bytes).map_err(|error| malformed(&sheet_part, error))?;
            staged = (bytes, built);
            (&staged.0, &staged.1)
        };
        let mut edits = if moves.is_empty() {
            SheetEdits::default()
        } else {
            self.permute(&block, &sheet_part, sheet_bytes, index, &moves)?
        };
        let destination: HashMap<u32, u32> = moves.iter().copied().collect();
        // Checked whether or not a row moves, so that a call does not succeed
        // on sorted data and refuse on the next.
        self.plan_hyperlinks(&block, index, sheet_bytes, &destination, &mut edits)?;
        if !moves.is_empty() {
            self.plan_notes_of_sort(&mut plan, &block, &sheet_part, &destination)?;
        }

        // The sortState.
        let state = SortState {
            range: block.body(),
            conditions: key_columns
                .iter()
                .zip(&spec.keys)
                .map(|(column, key)| SortCondition {
                    column: *column,
                    descending: key.descending,
                })
                .collect(),
            case_sensitive: spec.case_sensitive,
        };
        self.plan_sort_state(&mut plan, &block, index, sheet_bytes, &state, &mut edits)?;

        if !edits.is_empty() {
            let bytes = splice(sheet_bytes, index, &edits)
                .map_err(|error| malformed(&sheet_part, error))?;
            plan.parts.insert(sheet_part, bytes);
        }
        self.workbook.calc.invalidate();
        self.workbook.calc.first_complete = true;
        self.workbook.commit(plan, None);
        if self.workbook.calc.mode == crate::Calculation::Automatic {
            if self
                .workbook
                .calculate(false, crate::CalcOptions::default())
                .is_err()
            {
                self.workbook.require_calculation();
            }
        } else {
            self.workbook.calc.pending = true;
        }
        Ok(SortOutcome {
            moved: moves.len() as u32,
            rows: rows as u32,
        })
    }

    /// The values of the key columns for each row of the body. A formula
    /// whose value is not current refuses the call.
    fn sort_keys(&self, block: &Block, columns: &[u32], spec: &SortSpec) -> Result<Keys> {
        let workbook = &*self.workbook;
        let current =
            !workbook.recalculation_needed() || (workbook.calculates && !workbook.calc.pending);
        let (values, formulas) = self.read().key_values(block.first, block.last, columns)?;
        if let Some(cell) = formulas
            .into_iter()
            .find(|cell| !current || workbook.is_skipped(self.position, *cell))
        {
            return refused(format!(
                "{}!{cell} holds a formula whose value is not current: calculate the workbook first",
                self.name(),
            ));
        }
        Ok(Keys {
            values: values
                .iter()
                .map(|column| column.iter().map(value_of).collect())
                .collect(),
            descending: spec.keys.iter().map(|key| key.descending).collect(),
            case_sensitive: spec.case_sensitive,
        })
    }

    /// The edits that move the cells of the rows `moves` names, and dissolve
    /// the shared formulas that have a cell in the block.
    fn permute(
        &self,
        block: &Block,
        sheet_part: &str,
        bytes: &[u8],
        index: &SheetIndex,
        moves: &[(u32, u32)],
    ) -> Result<SheetEdits> {
        let columns = block.columns;
        let whole = block.body();
        // The groups with a cell in the block are written as plain formulas,
        // every cell of them, the ones outside the block included.
        let mut dissolved: BTreeSet<u32> = BTreeSet::new();
        let mut places: Vec<(u32, u32)> = moves.to_vec();
        let mut moving: HashSet<u32> = moves.iter().map(|(from, _)| *from).collect();
        for (si, extent) in &index.shared_extents {
            let extent = index
                .shared_formulas
                .get(si)
                .and_then(|master| master.range)
                .map_or(*extent, |range| crate::write::union(*extent, range));
            if extent.intersects(&whole) {
                dissolved.insert(*si);
                for row in extent.first.row..=extent.last.row {
                    if moving.insert(row) {
                        places.push((row, row));
                    }
                }
            }
        }
        SheetEdits::permute_rows(
            bytes,
            index,
            columns,
            &places,
            |cell: &mut CT_Cell, from, column, to, moved| {
                let Some(formula) = cell.children.iter_mut().find_map(|child| match child {
                    CellChild::Formula(formula) => Some(formula),
                    _ => None,
                }) else {
                    return Ok(());
                };
                let unreadable = |error: oxoffice_xlsx_formula::SyntaxError, text: &str| {
                    Error::Refused(format!(
                        "cannot sort: the formula `{text}` of {} cannot be read ({error})",
                        CellRef::new(from, column)
                    ))
                };
                let mut text = formula.text.clone();
                if formula.t() == "shared" {
                    let Some(si) = formula.si().filter(|si| dissolved.contains(si)) else {
                        return Ok(());
                    };
                    if text.is_empty() {
                        let master = &index.shared_formulas[&si];
                        text = move_references(
                            &master.text,
                            i64::from(from) - i64::from(master.cell.row),
                            i64::from(column) - i64::from(master.cell.column),
                        )
                        .map_err(|error| unreadable(error, &master.text))?;
                    }
                    for attribute in ["t", "ref", "si"] {
                        formula.tag.set(attribute, None);
                    }
                }
                if moved && to != from && !text.is_empty() {
                    text = move_references(&text, i64::from(to) - i64::from(from), 0)
                        .map_err(|error| unreadable(error, &text))?;
                }
                formula.text = text;
                Ok(())
            },
        )
        .map_err(|error| match error {
            PermuteError::Xml(error) => malformed(sheet_part, error),
            PermuteError::Cell(error) => error,
        })
    }

    /// The links of the cells that move follow them.
    fn plan_hyperlinks(
        &self,
        block: &Block,
        index: &SheetIndex,
        bytes: &[u8],
        destination: &HashMap<u32, u32>,
        edits: &mut SheetEdits,
    ) -> Result<()> {
        let Some(child) = index.child("hyperlinks") else {
            return Ok(());
        };
        let part = self.read().entry().part.clone();
        let mut links =
            Element::parse(&bytes[child.range.clone()]).map_err(|error| malformed(&part, error))?;
        let body = block.body();
        let mut changed = false;
        for node in &mut links.children {
            let Node::Element(link) = node else { continue };
            let Some(range) = link.tag.get("ref").as_deref().and_then(CellRange::parse) else {
                continue;
            };
            if !range.intersects(&body) {
                continue;
            }
            let inside = range.first.column >= block.columns.0
                && range.last.column <= block.columns.1
                && range.first.row >= block.first
                && range.last.row <= block.last;
            if !inside || range.first.row != range.last.row {
                return refused(format!(
                    "the link {range} does not lie in one row of {body}: remove it, or sort a block it lies in or out of"
                ));
            }
            if let Some(to) = destination.get(&range.first.row) {
                let moved = CellRange::new(
                    CellRef::new(*to, range.first.column),
                    CellRef::new(*to, range.last.column),
                );
                link.tag.set("ref", Some(&moved.to_string()));
                changed = true;
            }
        }
        if changed {
            edits
                .children
                .insert("hyperlinks".to_owned(), Some(links.to_xml()));
        }
        Ok(())
    }

    /// The notes and threads of the cells that move, and the shapes of the
    /// notes.
    fn plan_notes_of_sort(
        &self,
        plan: &mut Plan,
        block: &Block,
        sheet_part: &str,
        destination: &HashMap<u32, u32>,
    ) -> Result<()> {
        let workbook = &*self.workbook;
        let columns = block.columns;
        let new_ref = |reference: &str| -> Option<String> {
            let cell = CellRef::parse(reference)?;
            if !(columns.0..=columns.1).contains(&cell.column) {
                return None;
            }
            destination
                .get(&cell.row)
                .map(|to| CellRef::new(*to, cell.column).to_string())
        };
        let mut lists: Vec<(String, &str, &str)> = Vec::new();
        for (_, part) in workbook.related_by(sheet_part, "/comments") {
            lists.push((part, "commentList", "comment"));
        }
        for (_, part) in workbook.related_by(sheet_part, "/threadedComment") {
            lists.push((part, "", "threadedComment"));
        }
        for (part, list, item) in lists {
            let bytes = workbook.current_bytes(plan, &part)?.into_owned();
            let mut root = Element::parse(&bytes).map_err(|error| malformed(&part, error))?;
            let before = root.clone();
            let holder = if list.is_empty() {
                Some(&mut root)
            } else {
                root.children.iter_mut().find_map(|node| match node {
                    Node::Element(child) if child.tag.is(list) => Some(child),
                    _ => None,
                })
            };
            if let Some(holder) = holder {
                for node in &mut holder.children {
                    if let Node::Element(entry) = node
                        && entry.tag.is(item)
                        && let Some(reference) = entry.tag.get("ref")
                        && let Some(new) = new_ref(&reference)
                    {
                        entry.tag.set("ref", Some(&new));
                    }
                }
                if item == "comment" {
                    // Excel writes the notes by row, then column.
                    let position = |node: &Node| match node {
                        Node::Element(entry) => entry
                            .tag
                            .get("ref")
                            .as_deref()
                            .and_then(CellRef::parse)
                            .map(|cell| (cell.row, cell.column)),
                        _ => None,
                    };
                    let slots: Vec<usize> = (0..holder.children.len())
                        .filter(|at| position(&holder.children[*at]).is_some())
                        .collect();
                    let mut entries: Vec<Node> = slots
                        .iter()
                        .map(|at| holder.children[*at].clone())
                        .collect();
                    entries.sort_by_key(|node| position(node));
                    for (slot, entry) in slots.into_iter().zip(entries) {
                        holder.children[slot] = entry;
                    }
                }
            }
            if root != before {
                let start = oxoffice_core::xml_element::root_element_span(&bytes)
                    .map_err(|error| malformed(&part, error))?
                    .start_tag
                    .start;
                let mut out = bytes[..start].to_vec();
                root.write(&mut out);
                plan.parts.insert(part, out);
            }
        }
        // The shapes of the notes.
        for (_, part) in workbook.related_by(sheet_part, "/vmlDrawing") {
            let bytes = workbook.current_bytes(plan, &part)?.into_owned();
            let mut spliced: Vec<(std::ops::Range<usize>, Vec<u8>)> = Vec::new();
            for shape in vml::shapes(&bytes) {
                let (true, Some((row_range, row)), Some((_, column))) =
                    (shape.is_note(), &shape.row, &shape.column)
                else {
                    continue;
                };
                if !(columns.0..=columns.1).contains(column) {
                    continue;
                }
                let Some(to) = destination.get(row) else {
                    continue;
                };
                spliced.push((row_range.clone(), to.to_string().into_bytes()));
                if let Some((anchor_range, anchor)) = &shape.anchor {
                    let delta = i64::from(*to) - i64::from(*row);
                    let mut moved = *anchor;
                    for slot in [2, 6] {
                        moved[slot] = (moved[slot] + delta).max(0);
                    }
                    spliced.push((anchor_range.clone(), vml::write_anchor(&moved).into_bytes()));
                }
            }
            if !spliced.is_empty() {
                plan.parts.insert(part, splice_ranges(&bytes, spliced));
            }
        }
        Ok(())
    }

    /// Writes `state` where the block keeps its sort.
    fn plan_sort_state(
        &self,
        plan: &mut Plan,
        block: &Block,
        index: &SheetIndex,
        bytes: &[u8],
        state: &SortState,
        edits: &mut SheetEdits,
    ) -> Result<()> {
        let part = self.read().entry().part.clone();
        let sheet_child = |name: &str| -> Result<Option<Element>> {
            index
                .child(name)
                .map(|child| Element::parse(&bytes[child.range.clone()]))
                .transpose()
                .map_err(|error| malformed(&part, error))
        };
        match &block.place {
            Place::Sheet => {
                let mut filter = sheet_child("autoFilter")?
                    .ok_or_else(|| Error::InvalidArgument("the sheet has no filter".to_owned()))?;
                let written = write_sort_state(state, &filter);
                put_sort_state(&mut filter, written);
                edits
                    .children
                    .insert("autoFilter".to_owned(), Some(filter.to_xml()));
            }
            Place::Free => {
                let prefix = index.prefix.clone().unwrap_or_default();
                let like = Element::new(&oxoffice_xlsx_oxml::qualified(&prefix, "sortState"));
                let written = write_sort_state(state, &like);
                edits
                    .children
                    .insert("sortState".to_owned(), Some(written.to_xml()));
            }
            Place::Table(found) => {
                let mut table = found.table.clone();
                table.edit(|root| {
                    let written = write_sort_state(state, root);
                    let filtered = root
                        .children
                        .iter()
                        .any(|node| matches!(node, Node::Element(child) if child.tag.is("autoFilter")));
                    // Excel keeps a table's sort inside its autoFilter and drops a
                    // `sortState` written straight in the table (oracle k12): a table
                    // without a filter keeps no sort, and no stale one.
                    root.children.retain(|node| {
                        !matches!(node, Node::Element(child) if child.tag.is("sortState"))
                    });
                    if filtered
                        && let Some(Node::Element(filter)) = root.children.iter_mut().find(
                            |node| matches!(node, Node::Element(child) if child.tag.is("autoFilter")),
                        )
                    {
                        put_sort_state(filter, written);
                    }
                });
                plan.parts.insert(found.part.clone(), table.to_xml());
            }
        }
        Ok(())
    }
}
