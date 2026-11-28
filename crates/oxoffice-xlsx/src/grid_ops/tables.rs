//! What the tables, notes and shapes of the changed sheet need, read before
//! the change is planned (they decide its refusals and the changes a table
//! adds to the chain of rewrites), and the table parts themselves (M8).
//!
//! Tables, from the answers of Excel (Q30): rows inserted inside the body or
//! just above the totals grow the table, above the header move it, below
//! the table leave it; a deleted header, or a deletion that leaves a table
//! no data row, is refused; the totals row alone can be deleted (the table
//! loses its totals); a table all of whose cells go goes with its part.
//! Columns inserted inside add `tableColumn`s named `Column1`..., with a
//! header cell of that name; columns deleted drop theirs.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use oxoffice_xlsx_formula::{AreaRule, Axis, Change, GridChange};
use oxoffice_xlsx_oxml::reference::{CellRange, CellRef};
use oxoffice_xlsx_oxml::table::Table;
use oxoffice_xlsx_oxml::{Element, Node, vml};

use super::Ctx;
use crate::Workbook;
use crate::sheet_ops::{Plan, Stop};

/// `(part, element, attribute)` of the holders of `holders.toml` the table
/// parts handle.
#[cfg(test)]
pub(super) const HOLDERS: [(&str, &str, Option<&str>); 7] = [
    ("table", "calculatedColumnFormula", None),
    ("table", "totalsRowFormula", None),
    ("table", "table", Some("ref")),
    ("table", "autoFilter", Some("ref")),
    ("table", "sortState", Some("ref")),
    ("table", "sortCondition", Some("ref")),
    ("table", "tableColumn", Some("name")),
];

/// What a table of the sheet becomes.
pub(super) struct TablePlan {
    pub(super) part: String,
    pub(super) relationship_id: String,
    pub(super) name: String,
    /// The cells of the table before.
    pub(super) range: CellRange,
    /// The header row, when it has one.
    pub(super) header_row: Option<u32>,
    /// The cells of the table after: `None` when it goes.
    pub(super) new_range: Option<CellRange>,
    /// The totals row goes (it alone was deleted).
    pub(super) totals_removed: bool,
    /// Columns dropped, by name.
    pub(super) dropped: Vec<String>,
    /// Columns added: the index among the table's columns and the name.
    pub(super) added: Vec<(usize, String)>,
    /// The formula each new body cell takes: `(column, text)`, for rows
    /// inserted inside the body.
    pub(super) fills: Vec<(u32, String)>,
}

/// The notes of the sheet: which go, and the parts they live in.
#[derive(Default)]
pub(super) struct Notes {
    pub(super) comments: Option<(String, String)>,
    pub(super) vml: Option<(String, String)>,
    pub(super) threaded: Vec<(String, String)>,
    /// Every note and thread of the sheet goes: so do their parts.
    pub(super) all_removed: bool,
    /// The legacy drawing goes too: it held nothing else.
    pub(super) vml_removed: bool,
}

/// A pivot table of the sheet.
pub(super) struct Pivot {
    pub(super) part: String,
    pub(super) range: CellRange,
}

#[derive(Default)]
pub(super) struct Related {
    pub(super) tables: Vec<TablePlan>,
    pub(super) notes: Notes,
    pub(super) pivots: Vec<Pivot>,
    /// The drawing part of the sheet, with its relationship.
    pub(super) drawing: Option<(String, String)>,
}

fn element_of(workbook: &Workbook, part: &str) -> Result<Element, Stop> {
    let bytes = workbook
        .package
        .get_part(part)
        .ok_or_else(|| Stop::Refused(format!("package part is missing: {part}")))?;
    Ok(Element::parse(bytes)?)
}

fn cell_of(text: &str) -> Option<(u32, u32)> {
    CellRef::parse(text).map(|cell| (cell.row, cell.column))
}

impl Related {
    pub(super) fn read(
        workbook: &Workbook,
        sheet_part: &str,
        sheet: &str,
        grid: &GridChange<'_>,
    ) -> Result<Related, Stop> {
        let refuse = |why: String| {
            Stop::Refused(format!(
                "cannot {} in {sheet:?}: {why}",
                match (grid.insert, grid.axis) {
                    (true, Axis::Rows) => "insert rows",
                    (false, Axis::Rows) => "delete rows",
                    (true, Axis::Columns) => "insert columns",
                    (false, Axis::Columns) => "delete columns",
                }
            ))
        };
        let mut related = Related::default();
        let rows = grid.axis == Axis::Rows;
        let axis_of = |cell: CellRef| if rows { cell.row } else { cell.column };
        let (at, count) = (grid.at, grid.count);
        let end = at + count - 1;

        for (relationship_id, part) in workbook.related_by(sheet_part, "/table") {
            let bytes = workbook
                .package
                .get_part_shared(&part)
                .ok_or_else(|| Stop::Refused(format!("package part is missing: {part}")))?;
            let table = Table::parse(Arc::clone(bytes))?;
            let Some(range) = table.range() else { continue };
            let name = table.display_name();
            let header = (table.header_row_count() > 0).then_some(range.first.row);
            let totals = table.totals_row_count() > 0;
            let mut plan = TablePlan {
                part,
                relationship_id,
                name: name.clone(),
                range,
                header_row: header,
                new_range: Some(range),
                totals_removed: false,
                dropped: Vec::new(),
                added: Vec::new(),
                fills: Vec::new(),
            };
            let (first, last) = (axis_of(range.first), axis_of(range.last));
            let covered = !grid.insert && at <= first && last <= end;
            if covered {
                plan.new_range = None;
            } else if rows {
                if !grid.insert {
                    if let Some(header_row) = header
                        && (at..=end).contains(&header_row)
                    {
                        return Err(refuse(format!(
                            "the table {name} has its header in row {}: delete its rows from the table instead",
                            header_row + 1
                        )));
                    }
                    let body_first = first + u32::from(header.is_some());
                    let body_last = last.saturating_sub(u32::from(totals));
                    let totals_gone = totals && (at..=end).contains(&last);
                    if at <= body_first && body_last <= end && body_first <= body_last {
                        return Err(refuse(format!(
                            "the table {name} would have no data row: leave one of them"
                        )));
                    }
                    plan.totals_removed = totals_gone;
                }
                if let Some((new_first, new_last)) = grid.span(first, last) {
                    plan.new_range = Some(CellRange::new(
                        CellRef::new(new_first, range.first.column),
                        CellRef::new(new_last, range.last.column),
                    ));
                }
                // Rows inserted inside the body take the column formulas.
                if grid.insert && first < at && at <= last {
                    for (index, column) in table.columns().iter().enumerate() {
                        if let Some(formula) = &column.calculated_formula {
                            plan.fills
                                .push((range.first.column + index as u32, formula.clone()));
                        }
                    }
                }
            } else {
                let columns = table.columns();
                if grid.insert {
                    if first < at && at <= last {
                        let mut taken: HashSet<String> = columns
                            .iter()
                            .map(|column| column.name.to_lowercase())
                            .collect();
                        let mut number = 1;
                        for offset in 0..count {
                            let name = loop {
                                let candidate = format!("Column{number}");
                                number += 1;
                                if taken.insert(candidate.to_lowercase()) {
                                    break candidate;
                                }
                            };
                            plan.added.push(((at - first + offset) as usize, name));
                        }
                    }
                } else {
                    for (index, column) in columns.iter().enumerate() {
                        let position = first + index as u32;
                        if (at..=end).contains(&position) {
                            plan.dropped.push(column.name.clone());
                        }
                    }
                }
                if let Some((new_first, new_last)) = grid.span(first, last) {
                    plan.new_range = Some(CellRange::new(
                        CellRef::new(range.first.row, new_first),
                        CellRef::new(range.last.row, new_last),
                    ));
                }
            }
            related.tables.push(plan);
        }

        // Notes and threads, and the shapes of the legacy drawing.
        let comments = workbook
            .related_by(sheet_part, "/comments")
            .into_iter()
            .next();
        let vml = workbook
            .related_by(sheet_part, "/vmlDrawing")
            .into_iter()
            .next();
        let threaded = workbook.related_by(sheet_part, "/threadedComment");
        let mut refs: Vec<(u32, u32)> = Vec::new();
        let mut note_count = 0;
        if let Some((_, part)) = &comments {
            for comment in element_of(workbook, part)?
                .child("commentList")
                .into_iter()
                .flat_map(|list| list.elements_named("comment"))
            {
                if let Some(cell) = comment.tag.get("ref").as_deref().and_then(cell_of) {
                    refs.push(cell);
                    note_count += 1;
                }
            }
        }
        let mut thread_count = 0;
        for (_, part) in &threaded {
            for thread in element_of(workbook, part)?.elements_named("threadedComment") {
                if let Some(cell) = thread.tag.get("ref").as_deref().and_then(cell_of) {
                    refs.push(cell);
                    thread_count += 1;
                }
            }
        }
        let deleted_cell =
            |(row, column): (u32, u32)| grid.point(if rows { row } else { column }).is_none();
        let mut notes = Notes {
            comments,
            vml,
            threaded,
            all_removed: note_count + thread_count > 0
                && refs.iter().all(|cell| deleted_cell(*cell)),
            vml_removed: false,
        };
        if let Some((_, part)) = &notes.vml {
            let bytes = workbook.package.get_part(part).unwrap_or_default();
            if std::str::from_utf8(bytes).is_err() {
                return Err(refuse(
                    "the legacy drawing of its notes is not UTF-8 text, which this library does not read".to_owned(),
                ));
            }
            let shapes = vml::shapes(bytes);
            let mut only_notes = true;
            for shape in &shapes {
                if shape.is_note() {
                    continue;
                }
                only_notes = false;
                // A control moves or stretches with the cells: refused when
                // the change reaches it.
                let reach = shape.anchor.as_ref().map_or(u32::MAX, |(_, anchor)| {
                    let (low, high) = if rows { (2, 6) } else { (0, 4) };
                    anchor[low].max(anchor[high]).max(0) as u32
                });
                if reach >= at {
                    return Err(refuse(format!(
                        "the sheet holds a form control ({}) at or below that place, which this library does not move",
                        shape.kind.as_deref().unwrap_or("shape")
                    )));
                }
            }
            notes.vml_removed = notes.all_removed && only_notes;
        }
        related.notes = notes;

        // Pivot tables: one the change cuts is refused, one it moves is moved.
        for (_, part) in workbook.related_by(sheet_part, "/pivotTable") {
            let pivot = element_of(workbook, &part)?;
            let range = pivot
                .child("location")
                .and_then(|location| location.tag.get("ref"))
                .as_deref()
                .and_then(CellRange::parse);
            let Some(range) = range else { continue };
            let (first, last) = (axis_of(range.first), axis_of(range.last));
            let cuts = if grid.insert {
                first < at && at <= last
            } else {
                at <= last && first <= end
            };
            if cuts {
                return Err(refuse(format!(
                    "the pivot table {} is cut: move it away first",
                    pivot.tag.get("name").unwrap_or_default()
                )));
            }
            related.pivots.push(Pivot { part, range });
        }
        related.drawing = workbook
            .related_by(sheet_part, "/drawing")
            .into_iter()
            .next();
        Ok(related)
    }

    /// The changes the tables add to the chain, and the names a part must
    /// mention to be read for them.
    pub(super) fn extra_changes<'a>(
        &'a self,
        changes: &mut Vec<Change<'a>>,
        needles: &mut Vec<String>,
    ) {
        for table in &self.tables {
            if table.new_range.is_none() {
                changes.push(Change::RemoveTable { name: &table.name });
                needles.push(table.name.clone());
            }
            if table.totals_removed && table.new_range.is_some() {
                changes.push(Change::RemoveTableTotals { table: &table.name });
                needles.push(table.name.clone());
            }
            for column in &table.dropped {
                if table.new_range.is_some() {
                    changes.push(Change::DeleteTableColumn {
                        table: &table.name,
                        column,
                    });
                    needles.push(table.name.clone());
                }
            }
        }
    }
}

/// The table `plan` after the change: its range, columns, filter and
/// formulas.
pub(super) fn rewrite_table(
    table: &mut Table,
    plan: &TablePlan,
    ctx: &Ctx<'_>,
    home: &str,
) -> Result<(), Stop> {
    let grid = &ctx.grid;
    let rows = grid.axis == Axis::Rows;
    if plan.totals_removed {
        table.edit(|root| {
            root.tag.set("totalsRowCount", None);
            root.tag.set("totalsRowShown", Some("0"));
            for node in &mut root.children {
                let Node::Element(columns) = node else {
                    continue;
                };
                if !columns.tag.is("tableColumns") {
                    continue;
                }
                for column in &mut columns.children {
                    let Node::Element(column) = column else {
                        continue;
                    };
                    for attribute in ["totalsRowFunction", "totalsRowLabel", "totalsRowDxfId"] {
                        column.tag.set(attribute, None);
                    }
                    column.children.retain(
                        |child| !matches!(child, Node::Element(c) if c.tag.is("totalsRowFormula")),
                    );
                }
            }
        });
    }
    for name in &plan.dropped {
        table.drop_column(name);
    }
    for (index, name) in &plan.added {
        table.insert_column(*index, name);
    }
    if let Some(range) = plan.new_range
        && range != plan.range
    {
        // The filter of a table covers its header and body; a producer that
        // wrote it otherwise keeps its way.
        let old_filter = table.auto_filter_range();
        let expected = |range: CellRange, totals: u32| {
            let last = range.last.row.saturating_sub(totals);
            CellRange::new(
                CellRef::new(range.first.row.min(last), range.first.column),
                CellRef::new(last, range.last.column),
            )
        };
        let own_filter = old_filter.is_none_or(|filter| {
            filter
                == expected(
                    plan.range,
                    u32::from(!plan.totals_removed && table.totals_row_count() > 0),
                )
        });
        let moved_filter =
            old_filter.map(|filter| ctx.area(home, &filter.to_string(), AreaRule::Plain));
        table.set_range(range);
        if !own_filter
            && let Some(moved) = moved_filter
            && !moved.text.is_empty()
        {
            table.edit(|root| {
                for node in &mut root.children {
                    if let Node::Element(filter) = node
                        && filter.tag.is("autoFilter")
                    {
                        filter.tag.set("ref", Some(&moved.text));
                    }
                }
            });
        }
        if !rows {
            // The filter's columns are indexes inside it.
            let old_first = plan.range.first.column;
            let new_first = range.first.column;
            table.edit(|root| remap_filter_columns(root, grid, old_first, new_first));
        }
    }
    let rewritten = table.rewrite_formulas::<Stop>(|text| ctx.formula(home, text));
    rewritten?;
    // A sort recorded inside the table follows its cells.
    let mut stop = None;
    table.edit(|root| {
        for node in &mut root.children {
            let Node::Element(sort) = node else { continue };
            if sort.tag.is("autoFilter") {
                for inner in &mut sort.children {
                    if let Node::Element(inner) = inner
                        && inner.tag.is("sortState")
                    {
                        sort_state(inner, ctx, home);
                    }
                }
            } else if sort.tag.is("sortState") {
                sort_state(sort, ctx, home);
            }
        }
        stop = None::<Stop>;
    });
    match stop {
        Some(stop) => Err(stop),
        None => Ok(()),
    }
}

/// `filterColumn@colId` after columns changed: an index inside the filter.
pub(super) fn remap_filter_columns(
    filter: &mut Element,
    grid: &GridChange<'_>,
    old_first: u32,
    new_first: u32,
) {
    let filters = if filter.tag.is("autoFilter") {
        Some(&mut *filter)
    } else {
        filter.children.iter_mut().find_map(|node| match node {
            Node::Element(inner) if inner.tag.is("autoFilter") => Some(inner),
            _ => None,
        })
    };
    let Some(filters) = filters else { return };
    filters.children.retain_mut(|node| {
        let Node::Element(column) = node else {
            return true;
        };
        if !column.tag.is("filterColumn") {
            return true;
        }
        let Some(id) = column.tag.u32("colId") else {
            return true;
        };
        match grid.point(old_first + id) {
            Some(new) => {
                column
                    .tag
                    .set("colId", Some(&new.saturating_sub(new_first).to_string()));
                true
            }
            None => false,
        }
    });
}

/// A `sortState`: its `ref` is the data (an insertion at its first row
/// grows it), each condition's `ref` follows its cells; a condition whose
/// cells go goes, and the state with the last one.
pub(super) fn sort_state(state: &mut Element, ctx: &Ctx<'_>, home: &str) -> bool {
    if let Some(reference) = state.tag.get("ref") {
        let new = ctx.area(home, &reference, AreaRule::DataRange);
        if new.text.is_empty() {
            return false;
        }
        if new.changed {
            state.tag.set("ref", Some(&new.text));
        }
    }
    state.children.retain_mut(|node| {
        let Node::Element(condition) = node else {
            return true;
        };
        if !condition.tag.is("sortCondition") {
            return true;
        }
        let Some(reference) = condition.tag.get("ref") else {
            return true;
        };
        let new = ctx.area(home, &reference, AreaRule::Plain);
        if new.text.is_empty() {
            return false;
        }
        if new.changed {
            condition.tag.set("ref", Some(&new.text));
        }
        true
    });
    state.elements().any(|node| node.tag.is("sortCondition"))
}

impl Workbook {
    /// The parts that belong to the changed sheet and are not its cells:
    /// tables, pivot tables, notes, threads, the legacy drawing and the
    /// drawing; and, anywhere, the parts that hold a formula reading it.
    pub(super) fn plan_related_parts(
        &self,
        plan: &mut Plan,
        ctx: &Ctx<'_>,
        position: usize,
        related: &Related,
    ) -> crate::Result<()> {
        let sheet_part = self.sheets[position].part.clone();
        let home = ctx.sheet().to_owned();
        // Tables.
        for table in &related.tables {
            if table.new_range.is_none() {
                plan.removed.insert(table.part.clone());
                plan.unrelated
                    .push((sheet_part.clone(), table.relationship_id.clone()));
                continue;
            }
            let bytes = self.package.get_part_shared(&table.part).ok_or_else(|| {
                crate::Error::MissingPart {
                    part: table.part.clone(),
                }
            })?;
            let mut parsed =
                Table::parse(Arc::clone(bytes)).map_err(|error| crate::Error::MalformedPart {
                    part: table.part.clone(),
                    message: error.to_string(),
                })?;
            rewrite_table(&mut parsed, table, ctx, &home)
                .map_err(|stop| stop.into_error(&table.part))?;
            if parsed.is_changed() {
                plan.parts.insert(table.part.clone(), parsed.to_xml());
            }
        }
        self.plan_notes(plan, ctx, &sheet_part, related)?;
        self.plan_pivots(plan, ctx, related)?;
        self.plan_drawing(plan, ctx, &sheet_part, related)?;
        self.plan_formula_parts(plan, ctx, position, related)?;
        Ok(())
    }
}

/// Rows inserted at `first..end` fill `(column, formula)`.
pub(super) type Fill = (u32, u32, Vec<(u32, String)>);

/// The tables the sheet pass inserts into: for each header row of a table
/// that gets columns, the cells to write; for each row inserted inside a
/// table's body, the formulas to fill.
#[derive(Default)]
pub(super) struct Inserts {
    /// Header row (0-based) -> new header cells `(new column, name)`.
    pub(super) headers: HashMap<u32, Vec<(u32, String)>>,
    /// Row inserted at `first..first + count` fills `(column, formula)`.
    pub(super) fills: Vec<Fill>,
}

impl Inserts {
    pub(super) fn of(related: &Related, grid: &GridChange<'_>) -> Inserts {
        let mut inserts = Inserts::default();
        for table in &related.tables {
            if table.new_range.is_none() {
                continue;
            }
            if grid.axis == Axis::Columns {
                if let Some(header) = table.header_row {
                    for (index, name) in &table.added {
                        let column = table.range.first.column + *index as u32;
                        inserts
                            .headers
                            .entry(header)
                            .or_default()
                            .push((column, name.clone()));
                    }
                }
            } else if !table.fills.is_empty() {
                inserts
                    .fills
                    .push((grid.at, grid.at + grid.count, table.fills.clone()));
            }
        }
        inserts
    }
}
