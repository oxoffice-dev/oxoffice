//! The cells of a sheet when rows or columns change (M5 of #724): the rows
//! renumbered, the cells moved, the formulas and shared formulas rewritten.
//!
//! One pass over the rows the sheet index lists. A row that holds no
//! formula is renumbered at the byte level (a row's number and its cells'),
//! a row above the change that holds none is not read at all, a row with a
//! formula is read as a model and written again only when something in it
//! changed. The same pass serves the other sheets, which only have their
//! formulas rewritten.

use std::collections::{BTreeMap, HashMap};

use oxoffice_xlsx_formula::{AreaRule, Change, formula_follows, move_references};
use oxoffice_xlsx_oxml::reference::{CellRange, CellRef, MAX_COLUMNS};
use oxoffice_xlsx_oxml::worksheet::{
    CT_Cell, CT_CellFormula, CT_Row, CellChild, RowChild, SheetIndex, holds_formula, renumber_row,
    splice_ranges,
};
use oxoffice_xlsx_oxml::{Element, Node, Tag, qualified};

use super::tables::{Fill, Inserts, Related};
use super::{Ctx, Out};
use crate::Workbook;
use crate::read::holds_content;
use crate::sheet_ops::{Plan, Stop};

/// `(part, element, attribute)` of the holders of `holders.toml` the pass
/// over the cells handles.
#[cfg(test)]
pub(super) const HOLDERS: [(&str, &str, Option<&str>); 7] = [
    ("worksheet", "f", None),
    ("worksheet", "f", Some("ref")),
    ("worksheet", "f", Some("r1")),
    ("worksheet", "f", Some("r2")),
    ("worksheet", "c", Some("r")),
    ("worksheet", "row", Some("spans")),
    ("worksheet", "row", Some("r")),
];

/// What the pass over the changed sheet needs from the rest of the package.
#[derive(Default)]
pub(super) struct Extra {
    pub(super) inserts: Inserts,
    /// The relationship of the legacy drawing, when it goes with the sheet's
    /// notes.
    pub(super) legacy_removed: bool,
    /// The relationship ids of the tables that go.
    pub(super) removed_tables: Vec<String>,
}

/// What shared formula group `si` becomes.
enum Group {
    /// It stays one: the master's new text and `ref`.
    Keep {
        text: Option<String>,
        reference: Option<String>,
    },
    /// Its members become plain formulas.
    Dissolve,
}

/// The row above an insertion: what the new rows copy.
#[derive(Default)]
struct Source {
    attributes: Vec<(&'static str, String)>,
    /// `(column, style)` of the cells whose style differs from what their
    /// place would have anyway.
    cells: Vec<(u32, u32)>,
}

pub(super) struct Pass<'a> {
    ctx: &'a Ctx<'a>,
    home: &'a str,
    target: bool,
    index: &'a SheetIndex,
    groups: HashMap<u32, Group>,
    /// `(first, last, style)` of the column spans that have a style.
    column_styles: Vec<(u32, u32, u32)>,
    prefix: String,
    /// Rows a removed filter shows again.
    pub(super) unhide: Option<(u32, u32)>,
    source: Source,
    extra: &'a Extra,
    /// The cells the pass adds.
    pub(super) added: Option<CellRange>,
    /// The highest outline level among the rows it removes.
    pub(super) removed_level: u32,
}

pub(super) fn level_of_row(row: &[u8]) -> u32 {
    let head = &row[..row
        .iter()
        .position(|&byte| byte == b'>')
        .unwrap_or(row.len())];
    let text = String::from_utf8_lossy(head);
    text.split("outlineLevel=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .and_then(|level| level.parse().ok())
        .unwrap_or(0)
}

impl<'a> Pass<'a> {
    pub(super) fn new(
        ctx: &'a Ctx<'a>,
        home: &'a str,
        target: bool,
        index: &'a SheetIndex,
        column_styles: Vec<(u32, u32, u32)>,
        extra: &'a Extra,
    ) -> Self {
        Pass {
            ctx,
            home,
            target,
            index,
            groups: HashMap::new(),
            column_styles,
            prefix: index.prefix.clone().unwrap_or_default(),
            unhide: None,
            source: Source::default(),
            extra,
            added: None,
            removed_level: 0,
        }
    }

    fn column_style(&self, column: u32) -> u32 {
        self.column_styles
            .iter()
            .find(|(first, last, _)| (*first..=*last).contains(&column))
            .map_or(0, |(_, _, style)| *style)
    }

    /// The style a cell has anyway: its row's when the row has one, else
    /// its column's.
    fn default_style(&self, row: &CT_Row, column: u32) -> u32 {
        if row.custom_format() {
            row.s().unwrap_or(0)
        } else {
            self.column_style(column)
        }
    }

    fn remember(&mut self, cells: CellRange) {
        self.added = Some(match self.added {
            Some(known) => crate::write::union(known, cells),
            None => cells,
        });
    }

    /// Reads the row above an insertion (rows) for the rows it adds.
    pub(super) fn capture(&mut self, bytes: &[u8]) -> Result<(), Stop> {
        let row = CT_Row::parse(bytes)?;
        let mut source = Source::default();
        for (name, value) in [
            ("s", row.tag.get("s")),
            ("customFormat", row.tag.get("customFormat")),
            ("ht", row.tag.get("ht")),
            ("customHeight", row.tag.get("customHeight")),
            ("outlineLevel", row.tag.get("outlineLevel")),
        ] {
            if let Some(value) = value {
                source.attributes.push((name, value));
            }
        }
        let mut next = 0;
        for cell in row.cells() {
            let column = cell.r().map_or(next, |r| r.column);
            next = column + 1;
            let style = cell.s();
            if style != self.default_style(&row, column) {
                source.cells.push((column, style));
            }
        }
        self.source = source;
        Ok(())
    }

    /// The rows an insertion adds, written.
    pub(super) fn new_rows(&mut self) -> Vec<u8> {
        let grid = &self.ctx.grid;
        let mut out = Vec::new();
        let fills: Vec<&Fill> = self
            .extra
            .inserts
            .fills
            .iter()
            .filter(|(first, end, _)| *first == grid.at && *end == grid.at + grid.count)
            .collect();
        for offset in 0..grid.count {
            let number = grid.at + offset;
            let mut tag = Tag::new(&qualified(&self.prefix, "row"));
            tag.set("r", Some(&(number + 1).to_string()));
            for (name, value) in &self.source.attributes {
                tag.set(name, Some(value));
            }
            let mut cells: BTreeMap<u32, CT_Cell> = BTreeMap::new();
            for (column, style) in &self.source.cells {
                let mut cell = CT_Cell {
                    tag: Tag::new(&qualified(&self.prefix, "c")),
                    children: Vec::new(),
                };
                cell.tag
                    .set("r", Some(&CellRef::new(number, *column).to_string()));
                cell.tag.set("s", Some(&style.to_string()));
                cells.insert(*column, cell);
            }
            for (_, _, formulas) in &fills {
                for (column, text) in formulas {
                    let cell = cells.entry(*column).or_insert_with(|| {
                        let mut cell = CT_Cell {
                            tag: Tag::new(&qualified(&self.prefix, "c")),
                            children: Vec::new(),
                        };
                        cell.tag
                            .set("r", Some(&CellRef::new(number, *column).to_string()));
                        cell
                    });
                    cell.children.push(CellChild::Formula(CT_CellFormula {
                        tag: Tag::new(&qualified(&self.prefix, "f")),
                        text: text.clone(),
                    }));
                }
            }
            if tag.get("s").is_none() && source_is_plain(&self.source) && cells.is_empty() {
                continue;
            }
            if let (Some(first), Some(last)) = (cells.keys().next(), cells.keys().next_back()) {
                self.remember(CellRange::new(
                    CellRef::new(number, *first),
                    CellRef::new(number, *last),
                ));
            }
            let row = CT_Row {
                tag,
                children: cells.into_values().map(RowChild::Cell).collect(),
            };
            row.write(&mut out);
        }
        out
    }

    /// The decision for shared formula group `si`.
    fn group(&mut self, si: u32) -> Result<&Group, Stop> {
        if !self.groups.contains_key(&si) {
            let decided = self.decide(si)?;
            self.groups.insert(si, decided);
        }
        Ok(&self.groups[&si])
    }

    fn decide(&self, si: u32) -> Result<Group, Stop> {
        let ctx = self.ctx;
        let Some(master) = self.index.shared_formulas.get(&si) else {
            return Err(ctx.refusal(format_args!(
                "a shared formula (group {si}) has members and no master"
            )));
        };
        let extent = self
            .index
            .shared_extents
            .get(&si)
            .copied()
            .into_iter()
            .chain(master.range)
            .reduce(crate::write::union)
            .unwrap_or(CellRange::new(master.cell, master.cell));
        let rows = ctx.rows();
        let pick = |cell: CellRef| if rows { cell.row } else { cell.column };
        let (low, high) = (pick(extent.first), pick(extent.last));
        let grid = &ctx.grid;
        let master_goes = self.target && !grid.insert && grid.point(pick(master.cell)).is_none();
        let follows = !master_goes
            && formula_follows(
                &master.text,
                (master.cell.row, master.cell.column),
                self.home,
                &ctx.changes[0],
                low,
                high,
                self.target,
            );
        if !follows {
            return Ok(Group::Dissolve);
        }
        let text = ctx.formula(self.home, &master.text)?;
        let reference = match (self.target, master.range) {
            (true, Some(range)) => {
                let new = ctx.area(self.home, &range.to_string(), AreaRule::Plain);
                (new.changed && !new.text.is_empty()).then_some(new.text)
            }
            _ => None,
        };
        Ok(Group::Keep { text, reference })
    }

    /// Rewrites the formula `f` of the cell at the old position `at`.
    fn formula(
        &mut self,
        f: &mut CT_CellFormula,
        at: (u32, u32),
        dynamic: bool,
    ) -> Result<(), Stop> {
        let ctx = self.ctx;
        let grid = &ctx.grid;
        let rows = ctx.rows();
        match f.t().as_str() {
            "shared" => {
                let Some(si) = f.si() else { return Ok(()) };
                match self.group(si)? {
                    Group::Keep { text, reference } => {
                        if !f.text.is_empty() {
                            if let Some(text) = text.clone() {
                                f.text = text;
                            }
                            if let Some(reference) = reference.clone() {
                                f.tag.set("ref", Some(&reference));
                            }
                        }
                    }
                    Group::Dissolve => {
                        let plain = if f.text.is_empty() {
                            let master = &self.index.shared_formulas[&si];
                            move_references(
                                &master.text,
                                i64::from(at.0) - i64::from(master.cell.row),
                                i64::from(at.1) - i64::from(master.cell.column),
                            )
                            .map_err(|error| {
                                ctx.refusal(format_args!(
                                    "a shared formula cannot be read ({error})"
                                ))
                            })?
                        } else {
                            f.text.clone()
                        };
                        f.text = ctx.formula(self.home, &plain)?.unwrap_or(plain);
                        for attribute in ["t", "ref", "si"] {
                            f.tag.set(attribute, None);
                        }
                    }
                }
            }
            kind @ ("array" | "dataTable") => {
                if self.target
                    && let Some(range) = f.reference()
                {
                    let (first, last) = if rows {
                        (range.first.row, range.last.row)
                    } else {
                        (range.first.column, range.last.column)
                    };
                    let (change_first, change_last) = (grid.at, grid.at + grid.count - 1);
                    let cut = if grid.insert {
                        first < grid.at && grid.at <= last
                    } else {
                        change_first <= last
                            && first <= change_last
                            && !(change_first <= first && last <= change_last)
                    };
                    if cut && (kind == "dataTable" || !dynamic) {
                        let what = if kind == "array" {
                            "array formula"
                        } else {
                            "data table"
                        };
                        let name = |index: u32| {
                            if rows {
                                (index + 1).to_string()
                            } else {
                                oxoffice_xlsx_oxml::reference::column_letters(index)
                            }
                        };
                        return Err(ctx.refusal(format_args!(
                            "{} {}:{} cut the {what} in {range}: clear it first",
                            if rows { "rows" } else { "columns" },
                            name(change_first),
                            name(change_last)
                        )));
                    }
                    let new = ctx.area(self.home, &range.to_string(), AreaRule::Plain);
                    if new.changed && !new.text.is_empty() {
                        f.tag.set("ref", Some(&new.text));
                    }
                    if kind == "dataTable" {
                        for input in ["r1", "r2"] {
                            if let Some(cell) = f.tag.get(input) {
                                let new = ctx.area(self.home, &cell, AreaRule::Plain);
                                if new.text.is_empty() {
                                    return Err(ctx.refusal(format_args!(
                                        "it deletes {cell}, an input cell of the data table at {range}"
                                    )));
                                }
                                if new.changed {
                                    f.tag.set(input, Some(&new.text));
                                }
                            }
                        }
                    }
                }
                if !f.text.is_empty()
                    && let Some(text) = ctx.formula(self.home, &f.text)?
                {
                    f.text = text;
                }
            }
            _ => {
                if !f.text.is_empty()
                    && let Some(text) = ctx.formula(self.home, &f.text)?
                {
                    f.text = text;
                }
            }
        }
        Ok(())
    }

    /// One row: what it becomes.
    pub(super) fn row(&mut self, bytes: &[u8], number: u32) -> Result<Out, Stop> {
        let ctx = self.ctx;
        let grid = &ctx.grid;
        let rows = ctx.rows();
        let formulas = holds_formula(bytes);
        let moves = self.target && rows;
        let new_number = if moves {
            grid.point(number)
        } else {
            Some(number)
        };
        // A row the change takes away goes, once what it holds is checked.
        let Some(new_number) = new_number else {
            if formulas || grid.insert {
                self.model(bytes, number, None)?;
            }
            self.removed_level = self.removed_level.max(level_of_row(bytes));
            return Ok(Out::Remove);
        };
        let unhidden = self
            .unhide
            .is_some_and(|(first, last)| (first..=last).contains(&number));
        if !formulas && !unhidden && (!self.target || (rows && new_number == number)) {
            return Ok(Out::Keep);
        }
        if !formulas && !unhidden && rows {
            let written = renumber_row(bytes, new_number + 1)?;
            return Ok(Out::Replace(written));
        }
        self.model(bytes, number, Some(new_number))
    }

    /// The model path: the row read, its cells moved and formulas rewritten.
    fn model(&mut self, bytes: &[u8], number: u32, new_number: Option<u32>) -> Result<Out, Stop> {
        let ctx = self.ctx;
        let grid = &ctx.grid;
        let rows = ctx.rows();
        let mut row = CT_Row::parse(bytes)?;
        let before = row.clone();
        let Some(new_number) = new_number else {
            // Deleted or pushed off the sheet: only what it holds is checked.
            let mut next = 0;
            for child in &mut row.children {
                let RowChild::Cell(cell) = child else {
                    continue;
                };
                let column = cell.r().map_or(next, |r| r.column);
                next = column + 1;
                if let Some(formula) = cell.formula().cloned() {
                    let mut formula = formula;
                    let dynamic = cell.tag.get("cm").is_some();
                    self.formula(&mut formula, (number, column), dynamic)?;
                }
            }
            if grid.insert && row.cells().any(holds_content) {
                // A cell without `r` is the one after the cell before it.
                let mut next = 0;
                let mut at = String::new();
                for cell in row.cells() {
                    let column = cell.r().map_or(next, |r| r.column);
                    next = column + 1;
                    if holds_content(cell) {
                        at = CellRef::new(number, column).to_string();
                        break;
                    }
                }
                return Err(ctx.refusal(format_args!(
                    "the last rows hold content ({at}): Excel does not push content off the sheet"
                )));
            }
            return Ok(Out::Remove);
        };
        if new_number != number {
            row.tag.set("r", Some(&(new_number + 1).to_string()));
        }
        if self
            .unhide
            .is_some_and(|(first, last)| (first..=last).contains(&number))
        {
            row.tag.set("hidden", None);
        }
        let columns_move = self.target && !rows;
        let mut cells: Vec<(u32, CT_Cell)> = Vec::new();
        let mut others: Vec<RowChild> = Vec::new();
        let mut next = 0;
        let mut left: Option<CT_Cell> = None;
        let mut left_column = None;
        for child in std::mem::take(&mut row.children) {
            let RowChild::Cell(mut cell) = child else {
                others.push(child);
                continue;
            };
            let old = cell.r().map_or(next, |r| r.column);
            next = old + 1;
            if let Some(mut formula) = cell.formula().cloned() {
                let dynamic = cell.tag.get("cm").is_some();
                self.formula(&mut formula, (number, old), dynamic)?;
                for child in &mut cell.children {
                    if let CellChild::Formula(slot) = child {
                        *slot = formula.clone();
                    }
                }
            }
            let new = if columns_move {
                match grid.point(old) {
                    Some(new) => new,
                    None => {
                        if grid.insert && holds_content(&cell) {
                            return Err(ctx.refusal(format_args!(
                                "the last columns hold content ({}): Excel does not push content off the sheet",
                                CellRef::new(number, old)
                            )));
                        }
                        continue;
                    }
                }
            } else {
                old
            };
            if new != old || new_number != number {
                cell.tag
                    .set("r", Some(&CellRef::new(new_number, new).to_string()));
            }
            if columns_move && grid.insert && old + 1 == grid.at {
                left = Some(cell.clone());
                left_column = Some(old);
            }
            cells.push((new, cell));
        }
        // New cells of an insertion of columns take the format of the left one.
        if columns_move && grid.insert {
            let mut added = Vec::new();
            if let (Some(cell), Some(_)) = (&left, left_column) {
                let style = cell.s();
                if style != self.column_style(grid.at - 1) {
                    for column in grid.at..grid.at + grid.count {
                        if column >= MAX_COLUMNS {
                            break;
                        }
                        let mut new = CT_Cell {
                            tag: Tag::new(&qualified(&self.prefix, "c")),
                            children: Vec::new(),
                        };
                        new.tag
                            .set("r", Some(&CellRef::new(new_number, column).to_string()));
                        new.tag.set("s", Some(&style.to_string()));
                        added.push((column, new));
                    }
                }
            }
            if let Some(headers) = self.extra.inserts.headers.get(&number) {
                for (column, name) in headers {
                    let mut new = CT_Cell {
                        tag: Tag::new(&qualified(&self.prefix, "c")),
                        children: Vec::new(),
                    };
                    new.tag
                        .set("r", Some(&CellRef::new(new_number, *column).to_string()));
                    new.tag.set("t", Some("inlineStr"));
                    new.children.push(CellChild::Other(
                        format!(
                            "<{p}is><{p}t>{name}</{p}t></{p}is>",
                            p = if self.prefix.is_empty() {
                                String::new()
                            } else {
                                format!("{}:", self.prefix)
                            }
                        )
                        .into_bytes(),
                    ));
                    added.retain(|(existing, _)| existing != column);
                    added.push((*column, new));
                }
            }
            for (column, cell) in added {
                self.remember(CellRange::new(
                    CellRef::new(new_number, column),
                    CellRef::new(new_number, column),
                ));
                cells.push((column, cell));
            }
            cells.sort_by_key(|(column, _)| *column);
        }
        row.children = cells
            .iter()
            .map(|(_, cell)| RowChild::Cell(cell.clone()))
            .chain(others)
            .collect();
        if columns_move && row.tag.get("spans").is_some() {
            match (cells.first(), cells.last()) {
                (Some((first, _)), Some((last, _))) => {
                    row.tag
                        .set("spans", Some(&format!("{}:{}", first + 1, last + 1)));
                }
                _ => row.tag.set("spans", None),
            }
        }
        if row == before {
            return Ok(Out::Keep);
        }
        let mut written = Vec::new();
        row.write(&mut written);
        Ok(Out::Replace(written))
    }
}

fn source_is_plain(source: &Source) -> bool {
    source.attributes.is_empty()
}

impl Workbook {
    /// The changed sheet: its part rewritten, whether the sheet's filter
    /// went with a deleted header row.
    pub(super) fn plan_changed_sheet(
        &self,
        plan: &mut Plan,
        ctx: &Ctx<'_>,
        position: usize,
        related: &Related,
    ) -> Result<bool, Stop> {
        let entry = &self.sheets[position];
        let bytes = self
            .current_bytes(plan, &entry.part)
            .map_err(|error| Stop::Refused(error.to_string()))?;
        if let Some(relationships) = self.package.get_part_rels(&entry.part)
            && relationships.items.iter().any(|relationship| {
                let kind = oxoffice_xlsx_oxml::namespaces::transitional_relationship_type(
                    &relationship.rel_type,
                );
                kind.ends_with("/slicer") || kind.ends_with("/timeline")
            })
        {
            return Err(ctx.refusal(
                "the sheet holds a slicer or a timeline, which this library does not move",
            ));
        }
        let extra = Extra {
            inserts: Inserts::of(related, &ctx.grid),
            legacy_removed: related.notes.vml_removed,
            removed_tables: related
                .tables
                .iter()
                .filter(|table| table.new_range.is_none())
                .map(|table| table.relationship_id.clone())
                .collect(),
        };
        let (out, filter_removed) =
            self.rewrite_sheet_with(&bytes, ctx, &entry.name, true, &extra)?;
        if let Out::Replace(new) = out {
            plan.parts.insert(entry.part.clone(), new);
        }
        // The relationships of what went with the sheet's notes and tables.
        if related.notes.vml_removed
            && let Some((id, part)) = &related.notes.vml
        {
            plan.removed.insert(part.clone());
            plan.unrelated.push((entry.part.clone(), id.clone()));
        }
        Ok(filter_removed)
    }

    /// The sheet `bytes` (the part of the sheet named `home`) after the
    /// change: the changed sheet's cells and children, or another sheet's
    /// formulas.
    pub(super) fn rewrite_sheet(
        &self,
        bytes: &[u8],
        ctx: &Ctx<'_>,
        home: &str,
        target: bool,
        extra: &Extra,
    ) -> Result<Out, Stop> {
        self.rewrite_sheet_with(bytes, ctx, home, target, extra)
            .map(|(out, _)| out)
    }

    fn rewrite_sheet_with(
        &self,
        bytes: &[u8],
        ctx: &Ctx<'_>,
        home: &str,
        target: bool,
        extra: &Extra,
    ) -> Result<(Out, bool), Stop> {
        let index = SheetIndex::build(bytes)?;
        let kids = super::children::Kids::new(ctx, home, target, bytes, &index, extra)?;
        let mut pass = Pass::new(ctx, home, target, &index, kids.column_styles(), extra);
        pass.unhide = kids.unhide();
        let mut edits: Vec<(std::ops::Range<usize>, Vec<u8>)> = Vec::new();
        let grid = &ctx.grid;
        let insert_rows = target && ctx.rows() && grid.insert;
        let mut new_rows_at: Option<usize> = None;
        for span in &index.rows {
            let row = &bytes[span.range.clone()];
            if insert_rows && new_rows_at.is_none() && span.row >= grid.at {
                new_rows_at = Some(span.range.start);
            }
            if insert_rows && span.row + 1 == grid.at {
                pass.capture(row)?;
            }
            // Rows a change cannot reach and that hold no formula are not read.
            if !target && !holds_formula(row) {
                continue;
            }
            if target && ctx.rows() && !grid.insert && span.row < grid.at && !holds_formula(row) {
                continue;
            }
            if insert_rows && span.row < grid.at && !holds_formula(row) {
                continue;
            }
            match pass.row(row, span.row)? {
                Out::Keep => {}
                Out::Replace(new) => edits.push((span.range.clone(), new)),
                Out::Remove => edits.push((span.range.clone(), Vec::new())),
            }
        }
        if insert_rows {
            let new = pass.new_rows();
            if !new.is_empty()
                && let Some(data) = &index.sheet_data
            {
                let at = new_rows_at.unwrap_or(data.content.end);
                edits.push((at..at, new));
            }
        }
        let (added, removed_level) = (pass.added, pass.removed_level);
        let filter_removed = kids.filter_removed();
        kids.apply(&mut edits, added, removed_level)?;
        if edits.is_empty() {
            return Ok((Out::Keep, filter_removed));
        }
        Ok((Out::Replace(splice_ranges(bytes, edits)), filter_removed))
    }
}

/// Keeps the compiler honest about the helpers only this module uses.
#[allow(dead_code)]
fn _unused(_: &Element, _: &Node, _: &Change<'_>) {}
