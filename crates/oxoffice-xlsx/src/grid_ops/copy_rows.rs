//! Copying rows like a block (#846): the rows of a sheet inserted (or
//! written over) as a copy of other rows, as Excel's Copy and Insert Copied
//! Cells of whole rows gives.
//!
//! The insertion is `insert_rows` itself (its plan, every reference
//! following); the copy is planned on top of it, reading the sheet as that
//! plan leaves it: the target rows are built from the source rows (height,
//! style, outline, every cell with its style, values and formulas written as
//! copies, as `sort` writes them), the merges, validations and conditional
//! formats that cover the source rows are extended over the copy, and one
//! commit writes it all, so a refusal changes nothing.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::sync::Arc;

use oxoffice_xlsx_formula::{Axis, move_references};
use oxoffice_xlsx_oxml::reference::{CellRange, CellRef, MAX_COLUMNS, MAX_ROWS};
use oxoffice_xlsx_oxml::table::Table;
use oxoffice_xlsx_oxml::worksheet::{
    CT_Cell, CT_CellFormula, CT_Row, CellChild, RangeFormulaKind, RowChild, SheetEdits, SheetIndex,
    replace_children, splice,
};
use oxoffice_xlsx_oxml::{Element, Node, OxmlError, Tag, qualified};

use super::children::{Kids, styles_of};
use super::parse_span;
use crate::cell::Reference;
use crate::sheet_ops::{Plan, Stop};
use crate::{Error, Result, SheetKind, Workbook, WorksheetMut};

/// What [`WorksheetMut::copy_rows`] does besides copying.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CopyRowsOptions {
    /// Insert the rows of the copy before the row it goes to, as
    /// `insert_rows` does. Without it the copy is written over the rows it
    /// goes to.
    pub insert: bool,
    /// Copy values and formulas too. Without it only the formats are copied:
    /// inserted rows hold the styles of the cells, no value and no formula;
    /// rows written over keep their values and formulas and take the formats
    /// (Excel's Paste Formats).
    pub contents: bool,
}

impl Default for CopyRowsOptions {
    fn default() -> Self {
        CopyRowsOptions {
            insert: true,
            contents: true,
        }
    }
}

/// The rows of a copy, 0-based, as the sheet stands once any insertion is
/// planned.
struct Job {
    first: u32,
    last: u32,
    to: u32,
    insert: bool,
    contents: bool,
}

impl Job {
    fn count(&self) -> u32 {
        self.last - self.first + 1
    }

    fn target_last(&self) -> u32 {
        self.to + self.count() - 1
    }

    /// How far a source row moves to its copy.
    fn delta(&self) -> i64 {
        i64::from(self.to) - i64::from(self.first)
    }

    /// Written over rows, formats only: the target cells keep their values
    /// and formulas and take the formats of the source (Paste Formats).
    fn pastes_formats(&self) -> bool {
        !self.insert && !self.contents
    }

    fn source(&self) -> (u32, u32) {
        (self.first, self.last)
    }

    fn target(&self) -> (u32, u32) {
        (self.to, self.target_last())
    }

    /// The areas of a rule after the copy: what it had in the target rows cut
    /// out, what it has in the source rows added where the copy is, areas
    /// that touch in one rectangle. `None` when that is what it had.
    fn areas_after(&self, areas: &[CellRange]) -> Option<Vec<CellRange>> {
        let (source, target) = (self.source(), self.target());
        if !areas
            .iter()
            .any(|area| meets(*area, source) || meets(*area, target))
        {
            return None;
        }
        let mut kept: Vec<CellRange> = Vec::new();
        for &area in areas {
            if !meets(area, target) {
                kept.push(area);
                continue;
            }
            if area.first.row < target.0 {
                kept.push(CellRange::new(
                    area.first,
                    CellRef::new(target.0 - 1, area.last.column),
                ));
            }
            if area.last.row > target.1 {
                kept.push(CellRange::new(
                    CellRef::new(target.1 + 1, area.first.column),
                    area.last,
                ));
            }
        }
        for &area in areas {
            if !meets(area, source) {
                continue;
            }
            let moved = |row: u32| (i64::from(row) + self.delta()) as u32;
            let piece = CellRange::new(
                CellRef::new(moved(area.first.row.max(source.0)), area.first.column),
                CellRef::new(moved(area.last.row.min(source.1)), area.last.column),
            );
            add_area(&mut kept, piece);
        }
        if kept == areas {
            return None;
        }
        // A rule's relative references are read from the top-left cell of all
        // its areas together, whatever their order (Excel, and every reader
        // here): the areas are written in reading order when the copy would
        // come last, so that the first one shows that corner.
        let corner = top_left(&kept);
        if kept.first().map(|area| (area.first.row, area.first.column)) != Some(corner) {
            kept.sort_by_key(|area| (area.first.row, area.first.column));
        }
        Some(kept)
    }
}

/// Whether `range` has a cell in the rows `low..=high`.
fn meets(range: CellRange, (low, high): (u32, u32)) -> bool {
    range.first.row <= high && low <= range.last.row
}

/// Whether every row of `range` is in `low..=high`.
fn inside(range: CellRange, (low, high): (u32, u32)) -> bool {
    low <= range.first.row && range.last.row <= high
}

/// `5` or `5:9`, as a row span is written.
fn rows_text((low, high): (u32, u32)) -> String {
    if low == high {
        (low + 1).to_string()
    } else {
        format!("{}:{}", low + 1, high + 1)
    }
}

/// `area` joined with the area of `kept` it forms a rectangle with, again
/// with the next, else added at the end. An area already covered is not added.
fn add_area(kept: &mut Vec<CellRange>, area: CellRange) {
    let covers = |outer: &CellRange, inner: &CellRange| {
        outer.first.row <= inner.first.row
            && inner.last.row <= outer.last.row
            && outer.first.column <= inner.first.column
            && inner.last.column <= outer.last.column
    };
    if kept.iter().any(|existing| covers(existing, &area)) {
        return;
    }
    let touches = |a: &CellRange, b: &CellRange| {
        let same_columns = a.first.column == b.first.column && a.last.column == b.last.column;
        let same_rows = a.first.row == b.first.row && a.last.row == b.last.row;
        (same_columns && a.last.row + 1 >= b.first.row && b.last.row + 1 >= a.first.row)
            || (same_rows
                && a.last.column + 1 >= b.first.column
                && b.last.column + 1 >= a.first.column)
    };
    let mut area = area;
    let mut place = kept.len();
    while let Some(at) = kept.iter().position(|existing| touches(existing, &area)) {
        let joined = kept.remove(at);
        area = CellRange::new(
            CellRef::new(
                joined.first.row.min(area.first.row),
                joined.first.column.min(area.first.column),
            ),
            CellRef::new(
                joined.last.row.max(area.last.row),
                joined.last.column.max(area.last.column),
            ),
        );
        place = place.min(at);
    }
    kept.insert(place.min(kept.len()), area);
}

/// The areas of a `sqref`, whole columns and rows as rectangles; `None` when
/// one cannot be read.
fn read_areas(text: &str) -> Option<Vec<CellRange>> {
    let areas: Option<Vec<CellRange>> = text
        .split_whitespace()
        .map(|token| {
            Some(match Reference::parse(token).ok()? {
                Reference::Cell(cell) => CellRange::new(cell, cell),
                Reference::Range(range) => range,
                Reference::Columns(first, last) => {
                    CellRange::new(CellRef::new(0, first), CellRef::new(MAX_ROWS - 1, last))
                }
                Reference::Rows(first, last) => {
                    CellRange::new(CellRef::new(first, 0), CellRef::new(last, MAX_COLUMNS - 1))
                }
            })
        })
        .collect();
    areas.filter(|areas| !areas.is_empty())
}

/// An area as the file writes it: whole columns and whole rows as such.
fn write_area(area: &CellRange) -> String {
    let whole_height = area.first.row == 0 && area.last.row == MAX_ROWS - 1;
    let whole_width = area.first.column == 0 && area.last.column == MAX_COLUMNS - 1;
    match (whole_height, whole_width) {
        (true, false) => format!(
            "{}:{}",
            oxoffice_xlsx_oxml::reference::column_letters(area.first.column),
            oxoffice_xlsx_oxml::reference::column_letters(area.last.column)
        ),
        (false, true) => format!("{}:{}", area.first.row + 1, area.last.row + 1),
        _ => area.to_string(),
    }
}

/// The top-left cell of the areas together: what the relative references of
/// a rule's formulas are relative to (as `insert_rows` reads them).
fn top_left(areas: &[CellRange]) -> (u32, u32) {
    (
        areas.iter().map(|area| area.first.row).min().unwrap_or(0),
        areas
            .iter()
            .map(|area| area.first.column)
            .min()
            .unwrap_or(0),
    )
}

/// Where a rule keeps its `sqref`.
#[derive(Clone, Copy)]
enum Sqref {
    /// The attribute of the rule's element.
    Attribute,
    /// The `sqref` child of an extension's element.
    Child,
}

fn malformed(part: &str, error: OxmlError) -> Error {
    Error::MalformedPart {
        part: part.to_owned(),
        message: error.to_string(),
    }
}

impl WorksheetMut<'_> {
    /// Copies `rows` (`5:9`, or `5`) as a block to the row `to` (`"20"`):
    /// the copy takes their height, outline level and style, every cell
    /// with its style and, with `contents`, its value and formula, written
    /// as a copy (a relative reference shifts by the distance, an absolute
    /// one stays; a shared formula becomes ordinary formulas). Hidden state
    /// is not copied: the copies show (rows an autofilter hides are copied,
    /// and shown).
    ///
    /// With `insert` (the default) the copy is inserted before row `to`
    /// exactly as [`WorksheetMut::insert_rows`] inserts rows, every
    /// reference following, then the rows, where they are after that, are
    /// copied into the new rows; `to` strictly inside `rows` is refused.
    /// Without it the copy overwrites the rows from `to`, which must not
    /// overlap `rows`, whole rows replaced: what a source row does not write
    /// is emptied. With `contents: false` nothing is replaced: the cells keep
    /// their values and formulas and take the formats, the row takes the
    /// height, style and outline level, and whether it shows stays.
    ///
    /// A merge wholly inside the rows is copied; the data validations and
    /// conditional formats that cover cells of the rows (the extension
    /// list's too) cover the copies, the translated cells added to the
    /// same rule, its priority unchanged (the cells a rule had in the rows
    /// the copy takes are cut out first). Not copied: notes and threads,
    /// hyperlinks, pictures, shapes, charts, sparklines (those of cells
    /// overwritten stay where they are); a table is not duplicated (its
    /// cells copy as plain cells, and a copy inserted inside a table grows
    /// it as `insert_rows` does).
    ///
    /// Refused, with nothing changed: a merge that crosses the edge of the
    /// rows copied (or of the rows overwritten), an array formula that
    /// crosses the edge of the rows copied (or overwritten), a data table or
    /// a pivot table in the rows, the header of a table in the rows
    /// overwritten, a formula that cannot be read, and what `insert_rows`
    /// refuses.
    pub fn copy_rows(&mut self, rows: &str, to: &str, options: CopyRowsOptions) -> Result<()> {
        let (first, last) = parse_span(rows, true)?;
        let (at, at_last) = parse_span(to, true)?;
        if at != at_last {
            return Err(Error::InvalidArgument(format!(
                "to is the first row of the copy, one row such as \"20\", not {to:?}"
            )));
        }
        self.workbook
            .copy_rows_to(self.position, first, last, at, options)
    }
}

impl Workbook {
    /// Copies the rows `first..=last` (0-based) of the sheet at `position`
    /// to the rows from `to`. See [`WorksheetMut::copy_rows`].
    fn copy_rows_to(
        &mut self,
        position: usize,
        first: u32,
        last: u32,
        to: u32,
        options: CopyRowsOptions,
    ) -> Result<()> {
        self.holds_formula();
        let entry = &self.sheets[position];
        let sheet = entry.name.clone();
        if entry.kind != SheetKind::Worksheet {
            return Err(Error::Refused(format!(
                "{sheet:?} is a {}, which has no rows",
                entry.kind.as_str()
            )));
        }
        let count = last - first + 1;
        if u64::from(to) + u64::from(count) > u64::from(MAX_ROWS) {
            return Err(Error::InvalidArgument(format!(
                "rows {}..{} are outside the sheet",
                to + 1,
                u64::from(to) + u64::from(count)
            )));
        }
        let refused = |why: String| Error::Refused(format!("cannot copy rows in {sheet:?}: {why}"));
        let (mut plan, first) = if options.insert {
            if first < to && to <= last {
                return Err(refused(format!(
                    "row {} is inside the rows {} it copies: the copy cannot be inserted into what it copies",
                    to + 1,
                    rows_text((first, last))
                )));
            }
            if first >= to && u64::from(last) + u64::from(count) >= u64::from(MAX_ROWS) {
                return Err(refused(format!(
                    "the rows {} would move off the sheet when the copy is inserted before row {}",
                    rows_text((first, last)),
                    to + 1
                )));
            }
            let plan = self.plan_grid(position, Axis::Rows, true, to, count, "copy rows")?;
            // The rows below the insertion moved down.
            (plan, if first >= to { first + count } else { first })
        } else {
            if to <= last && first < to + count {
                return Err(refused(format!(
                    "the rows {} to overwrite overlap the rows {} it copies",
                    rows_text((to, to + count - 1)),
                    rows_text((first, last))
                )));
            }
            (Plan::default(), first)
        };
        let job = Job {
            first,
            last: first + count - 1,
            to,
            insert: options.insert,
            contents: options.contents,
        };
        if let Some(bytes) = self.plan_copy(&plan, position, &job)? {
            plan.parts.insert(self.sheets[position].part.clone(), bytes);
        }
        self.finish_grid(plan);
        Ok(())
    }

    /// The sheet's part after the copy, as the plan leaves the sheet; `None`
    /// when the copy changes nothing.
    fn plan_copy(&self, plan: &Plan, position: usize, job: &Job) -> Result<Option<Vec<u8>>> {
        let entry = &self.sheets[position];
        let (part, sheet) = (entry.part.clone(), entry.name.clone());
        let refused = |why: String| Error::Refused(format!("cannot copy rows in {sheet:?}: {why}"));
        let bytes = self.current_bytes(plan, &part)?;
        let index = SheetIndex::build(&bytes).map_err(|error| malformed(&part, error))?;
        let (source, target) = (job.source(), job.target());

        // What cannot be copied, before anything is built.
        for (_, pivot_part) in self.related_by(&part, "/pivotTable") {
            let xml = self.current_bytes(plan, &pivot_part)?;
            let pivot = Element::parse(&xml).map_err(|error| malformed(&pivot_part, error))?;
            let Some(range) = pivot
                .child("location")
                .and_then(|location| location.tag.get("ref"))
                .as_deref()
                .and_then(CellRange::parse)
            else {
                continue;
            };
            let name = pivot.tag.get("name").unwrap_or_default();
            if meets(range, source) {
                return Err(refused(format!(
                    "the rows {} meet the pivot table {name} ({range}), which this library does not copy",
                    rows_text(source)
                )));
            }
            if !job.insert && meets(range, target) {
                return Err(refused(format!(
                    "the rows {} to overwrite meet the pivot table {name} ({range})",
                    rows_text(target)
                )));
            }
        }
        if !job.insert && !job.pastes_formats() {
            for (_, table_part) in self.related_by(&part, "/table") {
                let xml = self.current_bytes(plan, &table_part)?.into_owned();
                let table =
                    Table::parse(Arc::new(xml)).map_err(|error| malformed(&table_part, error))?;
                if let Some(range) = table.range()
                    && table.header_row_count() > 0
                    && (target.0..=target.1).contains(&range.first.row)
                {
                    return Err(refused(format!(
                        "the rows {} to overwrite hold the header of the table {}",
                        rows_text(target),
                        table.display_name()
                    )));
                }
            }
        }
        for formula in &index.range_formulas {
            let what = match formula.kind {
                RangeFormulaKind::Array => "array formula",
                RangeFormulaKind::DataTable => "data table",
            };
            if meets(formula.range, source) {
                if formula.kind == RangeFormulaKind::DataTable {
                    return Err(refused(format!(
                        "the rows {} hold the data table of {} ({}), which this library does not copy",
                        rows_text(source),
                        formula.cell,
                        formula.range
                    )));
                }
                if !inside(formula.range, source) {
                    return Err(refused(format!(
                        "the array formula of {} ({}) crosses the edge of the rows {}: copy all of it, or clear it first",
                        formula.cell,
                        formula.range,
                        rows_text(source)
                    )));
                }
            }
            if !job.insert
                && !job.pastes_formats()
                && meets(formula.range, target)
                && !inside(formula.range, target)
            {
                return Err(refused(format!(
                    "the rows {} to overwrite cut the {what} of {} ({}): clear it first",
                    rows_text(target),
                    formula.cell,
                    formula.range
                )));
            }
        }

        let mut edits = SheetEdits::default();
        let mut written: Option<CellRange> = None;

        // The rows.
        let column_styles = match index.child("cols") {
            Some(child) if job.pastes_formats() => styles_of(
                &Element::parse(&bytes[child.range.clone()])
                    .map_err(|error| malformed(&part, error))?,
            ),
            _ => Vec::new(),
        };
        for offset in 0..job.count() {
            let (from, to) = (job.first + offset, job.to + offset);
            let read = |number: u32| {
                index
                    .row(number)
                    .map(|span| CT_Row::parse(&bytes[span.range.clone()]))
                    .transpose()
                    .map_err(|error| malformed(&part, error))
            };
            let source_row = read(from)?;
            let (row, cells) = if job.pastes_formats() {
                job.paste_formats(
                    source_row.as_ref(),
                    read(to)?,
                    to,
                    &column_styles,
                    index.prefix.as_deref().unwrap_or(""),
                )
            } else if let Some(source_row) = &source_row {
                let (row, cells) = job.copy_row(source_row, from, to, &index, &refused)?;
                (Some(row), cells)
            } else {
                // A source row the sheet does not hold: nothing there.
                (None, None)
            };
            if let Some(cells) = cells {
                written = Some(written.map_or(cells, |known| crate::write::union(known, cells)));
            }
            edits.rows.insert(to, row);
        }
        if !job.insert && !job.pastes_formats() {
            self.dissolve_groups_in_target(&bytes, &index, job, &mut edits, &part)?;
        }

        // The children of the root that cover the rows.
        let merges = self.copy_merges(&bytes, &index, job, &part, &refused)?;
        if let Some(merges) = merges {
            edits.children.insert("mergeCells".to_owned(), merges);
        }
        if let Some(child) = index.child("dimension")
            && let Some(written) = written
        {
            let mut element = Element::parse(&bytes[child.range.clone()])
                .map_err(|error| malformed(&part, error))?;
            if let Some(current) = element.tag.get("ref").as_deref().and_then(CellRange::parse) {
                let wide = crate::write::union(current, written);
                if wide != current {
                    element.tag.set("ref", Some(&wide.to_string()));
                    edits
                        .children
                        .insert("dimension".to_owned(), Some(element.to_xml()));
                }
            }
        }
        if let Some(child) = index.child("dataValidations") {
            let mut element = Element::parse(&bytes[child.range.clone()])
                .map_err(|error| malformed(&part, error))?;
            let before = element.clone();
            let kept = job
                .retarget_list(&mut element, "dataValidation", Sqref::Attribute, &sheet)
                .map_err(|stop| stop.into_error(&part))?;
            if element != before {
                edits
                    .children
                    .insert("dataValidations".to_owned(), kept.then(|| element.to_xml()));
            }
        }
        if let Some(child) = index.child("extLst") {
            let mut element = Element::parse(&bytes[child.range.clone()])
                .map_err(|error| malformed(&part, error))?;
            let before = element.clone();
            let kept = job
                .retarget_extensions(&mut element, &sheet)
                .map_err(|stop| stop.into_error(&part))?;
            if element != before {
                edits
                    .children
                    .insert("extLst".to_owned(), kept.then(|| element.to_xml()));
            }
        }
        let mut formats: Vec<Vec<u8>> = Vec::new();
        let mut formats_changed = false;
        for child in index
            .children
            .iter()
            .filter(|c| c.name == "conditionalFormatting")
        {
            let block = &bytes[child.range.clone()];
            let mut element = Element::parse(block).map_err(|error| malformed(&part, error))?;
            let before = element.clone();
            let kept = job
                .retarget(&mut element, Sqref::Attribute, &sheet)
                .map_err(|stop| stop.into_error(&part))?;
            if element != before || !kept {
                formats_changed = true;
            }
            if kept {
                formats.push(if element == before {
                    block.to_vec()
                } else {
                    element.to_xml()
                });
            }
        }

        if edits.is_empty() && !formats_changed {
            return Ok(None);
        }
        let mut out = splice(&bytes, &index, &edits).map_err(|error| malformed(&part, error))?;
        if formats_changed {
            // The conditional formats are several elements of one name: they
            // are replaced together, in a pass of their own.
            let index = SheetIndex::build(&out).map_err(|error| malformed(&part, error))?;
            out = replace_children(&out, &index, "conditionalFormatting", &formats)
                .map_err(|error| malformed(&part, error))?;
        }
        Ok(Some(out))
    }

    /// The merges after the copy: those wholly inside the source rows copied
    /// to the target rows, those wholly inside rows overwritten dropped. `Some`
    /// when the element changes (`None` inside: it goes).
    fn copy_merges(
        &self,
        bytes: &[u8],
        index: &SheetIndex,
        job: &Job,
        part: &str,
        refused: &dyn Fn(String) -> Error,
    ) -> Result<Option<Option<Vec<u8>>>> {
        let Some(child) = index.child("mergeCells") else {
            return Ok(None);
        };
        let original =
            Element::parse(&bytes[child.range.clone()]).map_err(|error| malformed(part, error))?;
        let (source, target) = (job.source(), job.target());
        let mut kept: Vec<Node> = Vec::new();
        let mut copies: Vec<Node> = Vec::new();
        for node in &original.children {
            let Node::Element(merge) = node else {
                kept.push(node.clone());
                continue;
            };
            let Some(range) = merge
                .tag
                .get("ref")
                .as_deref()
                .and_then(CellRange::parse)
                .filter(|_| merge.tag.is("mergeCell"))
            else {
                kept.push(node.clone());
                continue;
            };
            if meets(range, source) {
                if !inside(range, source) {
                    return Err(refused(format!(
                        "the merged range {range} crosses the edge of the rows {}",
                        rows_text(source)
                    )));
                }
                let moved = |row: u32| (i64::from(row) + job.delta()) as u32;
                let copy = CellRange::new(
                    CellRef::new(moved(range.first.row), range.first.column),
                    CellRef::new(moved(range.last.row), range.last.column),
                );
                let mut element = merge.clone();
                element.tag.set("ref", Some(&copy.to_string()));
                copies.push(Node::Element(element));
            }
            if meets(range, target) {
                if !inside(range, target) {
                    return Err(refused(format!(
                        "the merged range {range} crosses the edge of the rows {} the copy takes",
                        rows_text(target)
                    )));
                }
                // Merged cells the copy writes over.
                continue;
            }
            kept.push(node.clone());
        }
        let mut element = original.clone();
        element.children = kept;
        element.children.extend(copies);
        let count = element.elements_named("mergeCell").count();
        if count == 0 {
            return Ok(Some(None));
        }
        element.tag.set("count", Some(&count.to_string()));
        if element == original {
            return Ok(None);
        }
        Ok(Some(Some(element.to_xml())))
    }

    /// Overwriting rows: a shared formula group with a cell in them loses its
    /// master or a member there, so it is written as ordinary formulas, in
    /// the rows it has outside them.
    fn dissolve_groups_in_target(
        &self,
        bytes: &[u8],
        index: &SheetIndex,
        job: &Job,
        edits: &mut SheetEdits,
        part: &str,
    ) -> Result<()> {
        let target = job.target();
        let mut rows: BTreeMap<u32, CT_Row> = BTreeMap::new();
        for (si, extent) in &index.shared_extents {
            let master = index.shared_formulas.get(si);
            let extent = master
                .and_then(|master| master.range)
                .map_or(*extent, |range| crate::write::union(*extent, range));
            if !meets(extent, target) {
                continue;
            }
            for span in index.rows_in(extent.first.row, extent.last.row).iter() {
                if (target.0..=target.1).contains(&span.row) {
                    continue;
                }
                let row = match rows.entry(span.row) {
                    Entry::Occupied(held) => held.into_mut(),
                    Entry::Vacant(slot) => slot.insert(
                        CT_Row::parse(&bytes[span.range.clone()])
                            .map_err(|error| malformed(part, error))?,
                    ),
                };
                let mut next = 0;
                for child in &mut row.children {
                    let RowChild::Cell(cell) = child else {
                        continue;
                    };
                    let column = cell.r().map_or(next, |r| r.column);
                    next = column + 1;
                    for cell_child in &mut cell.children {
                        let CellChild::Formula(formula) = cell_child else {
                            continue;
                        };
                        if formula.t() != "shared" || formula.si() != Some(*si) {
                            continue;
                        }
                        if formula.text.is_empty() {
                            let master = master.ok_or_else(|| {
                                malformed(
                                    part,
                                    OxmlError::InvalidValue(format!(
                                        "cell {} is a member of a shared formula the sheet does not hold",
                                        CellRef::new(span.row, column)
                                    )),
                                )
                            })?;
                            formula.text = move_references(
                                &master.text,
                                i64::from(span.row) - i64::from(master.cell.row),
                                i64::from(column) - i64::from(master.cell.column),
                            )
                            .map_err(|error| {
                                Error::Refused(format!(
                                    "cannot copy rows: the shared formula of {} cannot be read ({error})",
                                    master.cell
                                ))
                            })?;
                        }
                        for attribute in ["t", "ref", "si"] {
                            formula.tag.set(attribute, None);
                        }
                    }
                }
            }
        }
        for (number, row) in rows {
            edits.rows.entry(number).or_insert(Some(row));
        }
        Ok(())
    }
}

impl Job {
    /// The target row `to` as a copy of `source`, the row `from`; and the
    /// cells it writes, as a range.
    fn copy_row(
        &self,
        source: &CT_Row,
        from: u32,
        to: u32,
        index: &SheetIndex,
        refused: &dyn Fn(String) -> Error,
    ) -> Result<(CT_Row, Option<CellRange>)> {
        let mut row = source.clone();
        row.tag.set("r", Some(&(to + 1).to_string()));
        // The copies show.
        row.tag.set("hidden", None);
        row.tag.set("collapsed", None);
        let mut next = 0;
        let mut columns: Option<(u32, u32)> = None;
        for child in &mut row.children {
            let RowChild::Cell(cell) = child else {
                continue;
            };
            let column = cell.r().map_or(next, |r| r.column);
            next = column + 1;
            columns = Some(columns.map_or((column, column), |(low, high)| {
                (low.min(column), high.max(column))
            }));
            cell.tag
                .set("r", Some(&CellRef::new(to, column).to_string()));
            if !self.contents {
                cell.children.clear();
                for attribute in ["t", "cm", "vm", "ph"] {
                    cell.tag.set(attribute, None);
                }
                continue;
            }
            for cell_child in &mut cell.children {
                if let CellChild::Formula(formula) = cell_child {
                    *formula = self.copy_formula(
                        formula,
                        CellRef::new(from, column),
                        CellRef::new(to, column),
                        index,
                        refused,
                    )?;
                }
            }
        }
        let cells = columns
            .map(|(low, high)| CellRange::new(CellRef::new(to, low), CellRef::new(to, high)));
        Ok((row, cells))
    }

    /// The target row `to` after the formats of `source` are written over it:
    /// the row's height, style, outline level and the like and the styles of
    /// its cells are the source's, what the target holds (values, formulas,
    /// whether the row shows, what the model does not know) stays. A target
    /// cell the source row has no cell for takes the style that gives, and an
    /// empty one goes; a source cell the target has none for makes an empty
    /// one. `None` when the row is left with nothing to say.
    fn paste_formats(
        &self,
        source: Option<&CT_Row>,
        target: Option<CT_Row>,
        to: u32,
        column_styles: &[(u32, u32, u32)],
        prefix: &str,
    ) -> (Option<CT_Row>, Option<CellRange>) {
        let mut row = match (target, source) {
            (Some(target), _) => target,
            (None, Some(source)) => {
                let mut row = source.clone();
                row.children.clear();
                for attribute in ["hidden", "collapsed"] {
                    row.tag.set(attribute, None);
                }
                row
            }
            (None, None) => return (None, None),
        };
        row.tag.set("r", Some(&(to + 1).to_string()));
        // The row's formatting is the source's, a row without any gives none.
        for attribute in [
            "ht",
            "customHeight",
            "s",
            "customFormat",
            "outlineLevel",
            "thickTop",
            "thickBot",
            "x14ac:dyDescent",
            "spans",
        ] {
            row.tag.set(attribute, None);
        }
        if let Some(source) = source {
            for (name, value) in
                source
                    .tag
                    .attributes_except(&["r", "hidden", "collapsed", "spans"])
            {
                row.tag.set(&name, Some(&value));
            }
        }
        // The cells the source writes, by column, with the style each has.
        let mut styles: BTreeMap<u32, Option<String>> = BTreeMap::new();
        let mut next = 0;
        for cell in source.iter().flat_map(|source| source.cells()) {
            let column = cell.r().map_or(next, |r| r.column);
            next = column + 1;
            styles.insert(column, cell.tag.get("s"));
        }
        let default_style = |column: u32| -> u32 {
            match source {
                Some(source) if source.custom_format() => source.s().unwrap_or(0),
                _ => column_styles
                    .iter()
                    .find(|(first, last, _)| (*first..=*last).contains(&column))
                    .map_or(0, |(_, _, style)| *style),
            }
        };
        let mut cells: BTreeMap<u32, CT_Cell> = BTreeMap::new();
        let mut others: Vec<RowChild> = Vec::new();
        let mut next = 0;
        for child in std::mem::take(&mut row.children) {
            let RowChild::Cell(mut cell) = child else {
                others.push(child);
                continue;
            };
            let column = cell.r().map_or(next, |r| r.column);
            next = column + 1;
            cell.tag
                .set("r", Some(&CellRef::new(to, column).to_string()));
            let style = match styles.get(&column) {
                Some(style) => style.clone(),
                None if cell.children.is_empty() => continue,
                None => Some(default_style(column).to_string()).filter(|style| style != "0"),
            };
            cell.tag.set("s", style.as_deref());
            cells.insert(column, cell);
        }
        for (&column, style) in &styles {
            cells.entry(column).or_insert_with(|| {
                let mut cell = CT_Cell {
                    tag: Tag::new(&qualified(prefix, "c")),
                    children: Vec::new(),
                };
                cell.tag
                    .set("r", Some(&CellRef::new(to, column).to_string()));
                cell.tag.set("s", style.as_deref());
                cell
            });
        }
        let touched = match (styles.keys().next(), styles.keys().next_back()) {
            (Some(&low), Some(&high)) => Some(CellRange::new(
                CellRef::new(to, low),
                CellRef::new(to, high),
            )),
            _ => None,
        };
        row.children = cells
            .into_values()
            .map(RowChild::Cell)
            .chain(others)
            .collect();
        if row.children.is_empty() && row.tag.attributes_except(&["r"]).is_empty() {
            return (None, touched);
        }
        (Some(row), touched)
    }

    /// The formula `formula` of the cell `from` as the cell `to` holds it: a
    /// copy, ordinary even when the source is a shared formula.
    fn copy_formula(
        &self,
        formula: &CT_CellFormula,
        from: CellRef,
        to: CellRef,
        index: &SheetIndex,
        refused: &dyn Fn(String) -> Error,
    ) -> Result<CT_CellFormula> {
        let mut copy = formula.clone();
        let unreadable = |text: &str, error: oxoffice_xlsx_formula::SyntaxError| {
            refused(format!(
                "the formula `{text}` of {from} cannot be read ({error})"
            ))
        };
        match formula.t().as_str() {
            "shared" => {
                let master = formula
                    .si()
                    .and_then(|si| index.shared_formulas.get(&si))
                    .ok_or_else(|| {
                        refused(format!(
                            "the shared formula of {from} has no master in the sheet"
                        ))
                    })?;
                copy.text = move_references(
                    &master.text,
                    i64::from(to.row) - i64::from(master.cell.row),
                    i64::from(to.column) - i64::from(master.cell.column),
                )
                .map_err(|error| unreadable(&master.text, error))?;
                for attribute in ["t", "ref", "si"] {
                    copy.tag.set(attribute, None);
                }
            }
            kind => {
                if !formula.text.is_empty() {
                    copy.text = move_references(&formula.text, self.delta(), 0)
                        .map_err(|error| unreadable(&formula.text, error))?;
                }
                if kind == "array"
                    && let Some(range) = formula.reference()
                {
                    let moved = |row: u32| (i64::from(row) + self.delta()) as u32;
                    let range = CellRange::new(
                        CellRef::new(moved(range.first.row), range.first.column),
                        CellRef::new(moved(range.last.row), range.last.column),
                    );
                    copy.tag.set("ref", Some(&range.to_string()));
                }
            }
        }
        Ok(copy)
    }

    /// The rules `name` among the children of `list` after the copy; whether
    /// any is left.
    fn retarget_list(
        &self,
        list: &mut Element,
        name: &str,
        place: Sqref,
        sheet: &str,
    ) -> std::result::Result<bool, Stop> {
        let mut changed = false;
        let mut out: Vec<Node> = Vec::new();
        for node in std::mem::take(&mut list.children) {
            let Node::Element(mut rule) = node else {
                out.push(node);
                continue;
            };
            if !rule.tag.is(name) {
                out.push(Node::Element(rule));
                continue;
            }
            if self.retarget(&mut rule, place, sheet)? {
                out.push(Node::Element(rule));
            } else {
                changed = true;
            }
        }
        list.children = out;
        let count = list.elements_named(name).count();
        if changed && list.tag.get("count").is_some() && count > 0 {
            list.tag.set("count", Some(&count.to_string()));
        }
        Ok(count > 0)
    }

    /// The rule `rule` (a validation, a conditional format) after the copy;
    /// `false` when it covers no cell any more.
    fn retarget(
        &self,
        rule: &mut Element,
        place: Sqref,
        sheet: &str,
    ) -> std::result::Result<bool, Stop> {
        let text = match place {
            Sqref::Attribute => rule.tag.get("sqref"),
            Sqref::Child => rule.child("sqref").map(Element::text),
        };
        let Some(areas) = text.as_deref().and_then(read_areas) else {
            return Ok(true);
        };
        let Some(after) = self.areas_after(&areas) else {
            return Ok(true);
        };
        if after.is_empty() {
            return Ok(false);
        }
        // The formulas are written for the top-left cell of the areas: when
        // the copy moves it, every cell must keep reading what it read.
        let (before, now) = (top_left(&areas), top_left(&after));
        if before != now {
            let (rows, columns) = (
                i64::from(now.0) - i64::from(before.0),
                i64::from(now.1) - i64::from(before.1),
            );
            Kids::visit_formulas(rule, &mut |formula| {
                move_references(formula, rows, columns)
                    .map(|moved| (moved != formula).then_some(moved))
                    .map_err(|error| {
                        Stop::Refused(format!(
                            "cannot copy rows in {sheet:?}: a conditional format or validation formula `{formula}` cannot be read ({error})"
                        ))
                    })
            })?;
        }
        let written = after.iter().map(write_area).collect::<Vec<_>>().join(" ");
        match place {
            Sqref::Attribute => rule.tag.set("sqref", Some(&written)),
            Sqref::Child => {
                for node in &mut rule.children {
                    if let Node::Element(child) = node
                        && child.tag.is("sqref")
                    {
                        child.children = vec![Node::Text(written.clone())];
                    }
                }
            }
        }
        Ok(true)
    }

    /// The extension list: the validations and conditional formats of the
    /// 2009 extensions (`xm:sqref`). Whether the element has anything left.
    fn retarget_extensions(
        &self,
        element: &mut Element,
        sheet: &str,
    ) -> std::result::Result<bool, Stop> {
        let mut out: Vec<Node> = Vec::new();
        for node in std::mem::take(&mut element.children) {
            let Node::Element(mut child) = node else {
                out.push(node);
                continue;
            };
            let name = child.tag.local_name();
            if matches!(name.as_str(), "conditionalFormatting" | "dataValidation")
                && child.child("sqref").is_some()
            {
                if self.retarget(&mut child, Sqref::Child, sheet)? {
                    out.push(Node::Element(child));
                }
                continue;
            }
            let before = child.clone();
            let kept = self.retarget_extensions(&mut child, sheet)?;
            if child != before && name == "dataValidations" && child.tag.get("count").is_some() {
                let count = child.elements_named("dataValidation").count();
                child.tag.set("count", Some(&count.to_string()));
            }
            // A list or an extension a rule of ours emptied goes with it.
            let emptied = child != before
                && !kept
                && matches!(
                    name.as_str(),
                    "conditionalFormattings" | "dataValidations" | "ext"
                );
            if !emptied {
                out.push(Node::Element(child));
            }
        }
        element.children = out;
        Ok(element.elements().next().is_some())
    }
}
