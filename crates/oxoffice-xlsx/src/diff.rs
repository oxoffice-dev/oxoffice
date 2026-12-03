//! What changed between two versions of a workbook: sheets, cells (values and
//! formulas), comments, merged ranges and the rows inserted or deleted
//! between them, and on request the form of the sheets (`diff_form`).
//!
//! Everything is read through the facade as it stands: a cell's cached value
//! is never recomputed, so a copy saved by another producer differs where its
//! producer cached another value (`recalculated`).

use std::collections::{BTreeMap, BTreeSet};

use oxoffice_xlsx_formula::{Change, Order, rewrite, rewrite_area};
use oxoffice_xlsx_oxml::{CellRange, CellRef};
use serde_json::{Map, Value as Json, json};

use crate::comments_google::{to_the_second, unix_lines};
use crate::diff_align::{self, Alignment, RowOp};
use crate::diff_form;
use crate::{Cell, Error, Reply, Result, SheetKind, SheetState, Value, Workbook, Worksheet};

/// The most changes a [`Diff`] lists; its [`Summary`] counts all.
pub const MAX_LISTED_CHANGES: usize = 100_000;

/// What [`diff`] compares.
#[derive(Clone, Debug, Default)]
pub struct DiffOptions {
    /// Compare only the sheets with these names (in either workbook, in any
    /// case); every sheet when `None` or empty.
    pub sheets: Option<Vec<String>>,
    /// How rows inserted or deleted between the versions are read.
    pub align: Align,
    /// Also compare the form of the sheets both workbooks have: the
    /// resolved styles of cells, columns and rows, column widths and row
    /// heights, hidden and outlined columns and rows, the default sizes,
    /// data validations, conditional formats and the boxes of notes
    /// ([`Diff::form`]).
    pub form: bool,
}

/// How [`diff`] reads rows inserted or deleted between two versions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    /// Rows are aligned (a longest common subsequence over a hash of what
    /// each holds): a row inserted or deleted is one change, the cells below
    /// it do not all read as changed, and the old formulas are read with the
    /// rows moved.
    #[default]
    Auto,
    /// A cell is compared with the cell at its address.
    None,
}

/// Rows inserted into, or deleted from, a sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowChangeKind {
    Inserted,
    Removed,
}

impl RowChangeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            RowChangeKind::Inserted => "rows_inserted",
            RowChangeKind::Removed => "rows_removed",
        }
    }
}

/// A run of rows inserted (in the new sheet) or removed (in the old one).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowChange {
    pub sheet: String,
    pub kind: RowChangeKind,
    /// The first row of the run, 0-based.
    pub first: u32,
    pub count: u32,
}

/// A change to the sheets of a workbook.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SheetChangeKind {
    Added,
    Removed,
    /// `old` and `new` are the names.
    Renamed,
    /// `old` and `new` are the positions, from 1.
    Moved,
    /// `old` and `new` are the states: `visible`, `hidden` or `veryHidden`.
    State,
}

impl SheetChangeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SheetChangeKind::Added => "added",
            SheetChangeKind::Removed => "removed",
            SheetChangeKind::Renamed => "renamed",
            SheetChangeKind::Moved => "moved",
            SheetChangeKind::State => "state",
        }
    }
}

/// A change to a sheet as a whole. A sheet's other changes follow
/// [`SheetChange::sheet`], its name in the new workbook (in the old one when
/// it was removed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetChange {
    pub sheet: String,
    pub kind: SheetChangeKind,
    pub old: Option<String>,
    pub new: Option<String>,
}

/// What changed in a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CellChangeKind {
    /// The cell holds a value or a formula it did not.
    Added,
    Removed,
    /// The value differs, the formula (if any) is equal.
    Value,
    /// The formula differs, or one is added or removed.
    Formula,
}

impl CellChangeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            CellChangeKind::Added => "added",
            CellChangeKind::Removed => "removed",
            CellChangeKind::Value => "value",
            CellChangeKind::Formula => "formula",
        }
    }
}

/// A change to a cell of a sheet both workbooks have.
#[derive(Clone, Debug, PartialEq)]
pub struct CellChange {
    pub sheet: String,
    pub address: CellRef,
    pub kind: CellChangeKind,
    /// The cached values, `None` where the cell had no content or the change
    /// is not of a value (`Formula`).
    pub old: Option<Value>,
    pub new: Option<Value>,
    /// The formulas as Excel displays them: the ones compared by `Formula`,
    /// the ones a cell added or removed holds.
    pub old_formula: Option<String>,
    pub new_formula: Option<String>,
    /// A `Value` change of a cell whose formula is equal: another producer
    /// cached another value, or the cache is stale.
    pub recalculated: bool,
}

/// What changed in a note or a thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommentChangeKind {
    Added,
    Removed,
    /// The text of the note, or of the thread's root.
    Text,
    ReplyAdded,
    ReplyRemoved,
    Resolved,
    Reopened,
}

impl CommentChangeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            CommentChangeKind::Added => "added",
            CommentChangeKind::Removed => "removed",
            CommentChangeKind::Text => "text",
            CommentChangeKind::ReplyAdded => "reply_added",
            CommentChangeKind::ReplyRemoved => "reply_removed",
            CommentChangeKind::Resolved => "resolved",
            CommentChangeKind::Reopened => "reopened",
        }
    }
}

/// A change to a comment of a cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommentChange {
    pub sheet: String,
    pub address: CellRef,
    pub kind: CommentChangeKind,
    pub old: Option<String>,
    pub new: Option<String>,
    /// Who wrote and when, of the comment or reply the change is about (the
    /// new one for a `Text`, `Resolved` or `Reopened`).
    pub author: Option<String>,
    pub date: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MergeChangeKind {
    Added,
    Removed,
}

impl MergeChangeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            MergeChangeKind::Added => "added",
            MergeChangeKind::Removed => "removed",
        }
    }
}

/// A merged range added or removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeChange {
    pub sheet: String,
    pub range: CellRange,
    pub kind: MergeChangeKind,
}

/// What part of a sheet's form a [`FormChange`] is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FormPart {
    /// The sheet's default column width and row height; no range.
    Format,
    /// The width, hidden state and outline of columns.
    Column,
    /// The height, hidden state and outline of rows.
    Row,
    /// The resolved style of cells (`B2:D6`), or of whole columns (`C:E`)
    /// or rows (`5:7`): the style the cells they do not write take.
    Style,
    Validation,
    ConditionalFormat,
    /// The box of a note: its size in points and its anchor.
    Note,
}

impl FormPart {
    pub fn as_str(self) -> &'static str {
        match self {
            FormPart::Format => "format",
            FormPart::Column => "column",
            FormPart::Row => "row",
            FormPart::Style => "style",
            FormPart::Validation => "validation",
            FormPart::ConditionalFormat => "conditional_format",
            FormPart::Note => "note",
        }
    }
}

/// A part of the form added, removed or changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FormChangeKind {
    /// A validation or a conditional format the old sheet does not have.
    Added,
    Removed,
    Changed,
}

impl FormChangeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            FormChangeKind::Added => "added",
            FormChangeKind::Removed => "removed",
            FormChangeKind::Changed => "changed",
        }
    }
}

/// A change to the form of a sheet both workbooks have ([`DiffOptions::form`]).
#[derive(Clone, Debug, PartialEq)]
pub struct FormChange {
    pub sheet: String,
    pub part: FormPart,
    pub kind: FormChangeKind,
    /// Where, in the new sheet (a removed rule: its old range, with the rows
    /// inserted and deleted between the versions): cells `B2:D6`, columns
    /// `C:E` (`C` alone for one column), rows `5:7` (`5` alone for one row;
    /// whole columns and rows of a style are `C:C` and `5:5`), the range of a
    /// rule, the cell of a note; `None` for [`FormPart::Format`].
    pub range: Option<String>,
    /// Each key that differs, with its old and its new value; `null` on the
    /// missing side of a rule added or removed, which lists the keys it sets.
    /// A style's keys are those of the compact style record
    /// ([`style_json::style`](crate::style_json::style)), a key a side does
    /// not set at its default (`bold` false, `fill` null); a rule's those of
    /// [`Validation::to_json_value`](crate::Validation::to_json_value) and
    /// [`ConditionalFormat::to_json_value`](crate::ConditionalFormat::to_json_value),
    /// its style's keys among them, and `ref` when its range changed.
    pub changes: BTreeMap<String, (Json, Json)>,
}

/// How many changes there are, those beyond [`MAX_LISTED_CHANGES`] included.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub sheets: usize,
    pub cells: usize,
    pub comments: usize,
    pub merges: usize,
    pub rows: usize,
    /// Of `cells`, those that are `recalculated`.
    pub recalculated: usize,
    /// Some changes are counted and not listed.
    pub truncated: bool,
    /// The changes of form; `None` when the form was not compared
    /// ([`DiffOptions::form`]).
    pub form: Option<usize>,
}

impl Summary {
    /// Every change counted.
    pub fn total(&self) -> usize {
        self.sheets + self.cells + self.comments + self.merges + self.rows + self.form.unwrap_or(0)
    }
}

/// The differences between two workbooks: [`diff`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Diff {
    pub sheets: Vec<SheetChange>,
    pub cells: Vec<CellChange>,
    pub comments: Vec<CommentChange>,
    pub merges: Vec<MergeChange>,
    pub rows: Vec<RowChange>,
    /// The changes of form, when they were compared ([`DiffOptions::form`]):
    /// a sheet's format, then its columns, rows, styles, validations,
    /// conditional formats and notes.
    pub form: Vec<FormChange>,
    pub summary: Summary,
}

impl Diff {
    /// Whether the workbooks do not differ.
    pub fn is_empty(&self) -> bool {
        self.summary.total() == 0
    }

    /// The diff as schema-1 JSON, pretty-printed. The form, when it was
    /// compared, adds `summary.form` and a `form` list.
    pub fn to_json(&self) -> String {
        let value = |value: &Option<Value>| match value {
            None | Some(Value::Empty) => Json::Null,
            Some(Value::Number(number)) => json!(number),
            Some(Value::Text(text)) => json!(text),
            Some(Value::Boolean(boolean)) => json!(boolean),
            Some(Value::Error(error)) => json!({ "error": error.code() }),
        };
        let cells: Vec<Json> = self
            .cells
            .iter()
            .map(|change| {
                let mut record = Map::new();
                record.insert("sheet".into(), json!(change.sheet));
                record.insert("ref".into(), json!(change.address.to_string()));
                record.insert("kind".into(), json!(change.kind.as_str()));
                let formulas = change.kind == CellChangeKind::Formula;
                if formulas {
                    record.insert("old".into(), json!(change.old_formula));
                    record.insert("new".into(), json!(change.new_formula));
                } else {
                    record.insert("old".into(), value(&change.old));
                    record.insert("new".into(), value(&change.new));
                    if matches!(change.kind, CellChangeKind::Added | CellChangeKind::Removed) {
                        if let Some(formula) = &change.old_formula {
                            record.insert("old_formula".into(), json!(formula));
                        }
                        if let Some(formula) = &change.new_formula {
                            record.insert("new_formula".into(), json!(formula));
                        }
                    }
                }
                record.insert("recalculated".into(), json!(change.recalculated));
                Json::Object(record)
            })
            .collect();
        let mut record = json!({
            "schema": 1,
            "summary": {
                "sheets": self.summary.sheets,
                "cells": self.summary.cells,
                "comments": self.summary.comments,
                "merges": self.summary.merges,
                "rows": self.summary.rows,
                "recalculated": self.summary.recalculated,
                "truncated": self.summary.truncated,
            },
            "sheets": self.sheets.iter().map(|change| json!({
                "sheet": change.sheet,
                "kind": change.kind.as_str(),
                "old": change.old,
                "new": change.new,
            })).collect::<Vec<_>>(),
            "cells": cells,
            "comments": self.comments.iter().map(|change| json!({
                "sheet": change.sheet,
                "ref": change.address.to_string(),
                "kind": change.kind.as_str(),
                "old": change.old,
                "new": change.new,
                "author": change.author,
                "date": change.date,
            })).collect::<Vec<_>>(),
            "merges": self.merges.iter().map(|change| json!({
                "sheet": change.sheet,
                "range": change.range.to_string(),
                "kind": change.kind.as_str(),
            })).collect::<Vec<_>>(),
            "rows": self.rows.iter().map(|change| json!({
                "sheet": change.sheet,
                "kind": change.kind.as_str(),
                "first": change.first + 1,
                "count": change.count,
            })).collect::<Vec<_>>(),
        });
        if let Some(count) = self.summary.form {
            record["summary"]["form"] = json!(count);
            record["form"] = self
                .form
                .iter()
                .map(|change| {
                    let changes: Map<String, Json> = change
                        .changes
                        .iter()
                        .map(|(key, (old, new))| (key.clone(), json!([old, new])))
                        .collect();
                    json!({
                        "sheet": change.sheet,
                        "part": change.part.as_str(),
                        "kind": change.kind.as_str(),
                        "ref": change.range,
                        "changes": changes,
                    })
                })
                .collect();
        }
        serde_json::to_string_pretty(&record).expect("JSON of strings and numbers")
    }
}

/// What changed between `old` and `new`.
///
/// Sheets are matched by name, then by `sheetId` (a rename keeps the id); the
/// cells, comments and merged ranges of matched sheets by address. A chartsheet
/// and the other sheets without cells are listed as sheets only. A cell that
/// holds neither a value nor a formula is the same as one the sheet does not
/// write. The date system (1900 or 1904) is not compared: values are
/// compared as stored. With [`DiffOptions::form`], the form of the
/// worksheets both have too ([`FormChange`]), rows aligned as the values.
pub fn diff(old: &Workbook, new: &Workbook, options: &DiffOptions) -> Result<Diff> {
    diff_capped(old, new, options, MAX_LISTED_CHANGES)
}

fn diff_capped(old: &Workbook, new: &Workbook, options: &DiffOptions, cap: usize) -> Result<Diff> {
    let filter = match &options.sheets {
        None => None,
        Some(names) if names.is_empty() => None,
        Some(names) => {
            let mut wanted = BTreeSet::new();
            for name in names {
                if old.sheet(name).is_none() && new.sheet(name).is_none() {
                    return Err(Error::InvalidArgument(format!(
                        "no sheet is named {name} in either workbook"
                    )));
                }
                wanted.insert(name.to_lowercase());
            }
            Some(wanted)
        }
    };
    let selected = |pair: &Pair<'_>| {
        filter.as_ref().is_none_or(|wanted| {
            [pair.old, pair.new]
                .into_iter()
                .flatten()
                .any(|sheet| wanted.contains(&sheet.name().to_lowercase()))
        })
    };

    let mut out = Out {
        cap,
        ..Out::default()
    };
    if options.form {
        out.diff.summary.form = Some(0);
    }
    let mut styles = diff_form::Styles::default();
    let pairs = match_sheets(old, new);
    let moved = moved_sheets(&pairs);
    // The cells of each matched pair, and the rows the two versions share.
    let mut matched: BTreeMap<usize, Alignment> = BTreeMap::new();
    let mut row_ops: Vec<(String, RowOp)> = Vec::new();
    for (index, pair) in pairs.iter().enumerate() {
        let (Some(before), Some(after)) = (pair.old, pair.new) else {
            continue;
        };
        if !selected(pair)
            || before.kind() != SheetKind::Worksheet
            || after.kind() != SheetKind::Worksheet
        {
            continue;
        }
        let (cells_before, cells_after) = (read_cells(before)?, read_cells(after)?);
        let rows = |cells: &BTreeMap<CellRef, Cell>| {
            cells.keys().next_back().map_or(0, |at| at.row as usize + 1)
        };
        let (rows_before, rows_after) = (rows(&cells_before), rows(&cells_after));
        let alignment = match options.align {
            Align::Auto => diff_align::align(&cells_before, &cells_after, rows_before, rows_after),
            Align::None => Alignment::none(rows_before),
        };
        row_ops.extend(
            alignment
                .ops
                .iter()
                .map(|op| (before.name().to_owned(), *op)),
        );
        // Only the alignment is kept: the cells are read again, a sheet at
        // a time, so that the memory stays that of one sheet.
        matched.insert(index, alignment);
    }
    for (index, pair) in pairs.iter().enumerate() {
        if !selected(pair) {
            continue;
        }
        sheet_changes(pair, moved.contains(&index), &mut out);
        let (Some(before), Some(after)) = (pair.old, pair.new) else {
            continue;
        };
        let Some(alignment) = matched.get(&index) else {
            continue;
        };
        for (kind, runs) in [
            (RowChangeKind::Removed, &alignment.removed),
            (RowChangeKind::Inserted, &alignment.inserted),
        ] {
            for &(first, count) in runs {
                out.rows(RowChange {
                    sheet: after.name().to_owned(),
                    kind,
                    first,
                    count,
                });
            }
        }
        let (cells_before, cells_after) = (read_cells(before)?, read_cells(after)?);
        cell_changes(
            before,
            after,
            &Matched {
                before: cells_before,
                after: cells_after,
                alignment,
            },
            &row_ops,
            &mut out,
        );
        comment_changes(before, after, alignment, &mut out)?;
        merge_changes(before, after, &row_ops, &mut out)?;
        if options.form {
            diff_form::form_changes(before, after, alignment, &row_ops, &mut styles, &mut out)?;
        }
    }
    Ok(out.diff)
}

/// The cells of a matched pair of sheets and the rows they share.
struct Matched<'a> {
    before: BTreeMap<CellRef, Cell>,
    after: BTreeMap<CellRef, Cell>,
    alignment: &'a Alignment,
}

fn read_cells(sheet: Worksheet<'_>) -> Result<BTreeMap<CellRef, Cell>> {
    Ok(match sheet.used_range()? {
        Some(used) => sheet
            .cells_in(used)?
            .into_iter()
            .map(|cell| (cell.address, cell))
            .collect(),
        None => BTreeMap::new(),
    })
}

/// A formula of the old workbook, written on `home`, as the rows inserted
/// and deleted between the versions leave it.
pub(crate) fn old_formula(home: &str, formula: &str, row_ops: &[(String, RowOp)]) -> String {
    let mut text = formula.to_owned();
    for (sheet, (insert, at, count)) in row_ops {
        let (at, count) = (*at, *count);
        let change = if *insert {
            Change::InsertRows { sheet, at, count }
        } else {
            Change::DeleteRows { sheet, at, count }
        };
        if let Ok(rewritten) = rewrite(&text, home, &Order(&[]), &change) {
            text = rewritten.text;
        }
    }
    text
}

/// A sheet of the old workbook and the one of the new workbook it is.
struct Pair<'a> {
    old: Option<Worksheet<'a>>,
    new: Option<Worksheet<'a>>,
}

/// The sheets matched by name, in any case, then by `sheetId` alone (a
/// rename). Producers that number sheets by
/// position (Google, LibreOffice) give another id to a sheet after an
/// insertion; a name that is still there is the stronger sign. The new
/// workbook's order, its removed sheets after.
fn match_sheets<'a>(old: &'a Workbook, new: &'a Workbook) -> Vec<Pair<'a>> {
    let before: Vec<Worksheet<'a>> = old.sheets().collect();
    let after: Vec<Worksheet<'a>> = new.sheets().collect();
    let mut taken = vec![false; before.len()];
    let mut matched: Vec<Option<usize>> = vec![None; after.len()];
    let same_name =
        |a: &Worksheet<'_>, b: &Worksheet<'_>| a.name().to_lowercase() == b.name().to_lowercase();
    type Test<'t> = &'t dyn Fn(&Worksheet<'_>, &Worksheet<'_>) -> bool;
    let same_id = |a: &Worksheet<'_>, b: &Worksheet<'_>| {
        a.sheet_id().is_some() && a.sheet_id() == b.sheet_id()
    };
    let passes: [Test<'_>; 2] = [&same_name, &same_id];
    for test in passes {
        for (i, sheet) in after.iter().enumerate() {
            if matched[i].is_some() {
                continue;
            }
            if let Some(j) = (0..before.len()).find(|&j| !taken[j] && test(&before[j], sheet)) {
                taken[j] = true;
                matched[i] = Some(j);
            }
        }
    }
    let mut pairs: Vec<Pair<'a>> = after
        .iter()
        .zip(&matched)
        .map(|(sheet, j)| Pair {
            old: j.map(|j| before[j]),
            new: Some(*sheet),
        })
        .collect();
    pairs.extend(
        before
            .iter()
            .enumerate()
            .filter(|(j, _)| !taken[*j])
            .map(|(_, sheet)| Pair {
                old: Some(*sheet),
                new: None,
            }),
    );
    pairs
}

/// The matched sheets that left their place among the others: those outside
/// the longest run that kept its order.
fn moved_sheets(pairs: &[Pair<'_>]) -> BTreeSet<usize> {
    let order: Vec<(usize, usize)> = pairs
        .iter()
        .enumerate()
        .filter_map(|(index, pair)| pair.new.is_some().then_some((index, pair.old?.position())))
        .collect();
    // Longest increasing subsequence of the old positions, by dynamic
    // programming: sheets are few.
    let mut length = vec![1usize; order.len()];
    let mut from = vec![None; order.len()];
    for i in 0..order.len() {
        for j in 0..i {
            if order[j].1 < order[i].1 && length[j] + 1 > length[i] {
                length[i] = length[j] + 1;
                from[i] = Some(j);
            }
        }
    }
    let mut kept = BTreeSet::new();
    let mut at = (0..order.len()).max_by_key(|&i| (length[i], std::cmp::Reverse(i)));
    while let Some(i) = at {
        kept.insert(order[i].0);
        at = from[i];
    }
    order
        .iter()
        .map(|(index, _)| *index)
        .filter(|index| !kept.contains(index))
        .collect()
}

fn sheet_changes(pair: &Pair<'_>, moved: bool, out: &mut Out) {
    let change = |sheet: &str, kind, old: Option<String>, new: Option<String>| SheetChange {
        sheet: sheet.to_owned(),
        kind,
        old,
        new,
    };
    match (pair.old, pair.new) {
        (None, Some(new)) => out.sheet(change(new.name(), SheetChangeKind::Added, None, None)),
        (Some(old), None) => out.sheet(change(old.name(), SheetChangeKind::Removed, None, None)),
        (Some(old), Some(new)) => {
            if old.name() != new.name() {
                out.sheet(change(
                    new.name(),
                    SheetChangeKind::Renamed,
                    Some(old.name().to_owned()),
                    Some(new.name().to_owned()),
                ));
            }
            if moved {
                out.sheet(change(
                    new.name(),
                    SheetChangeKind::Moved,
                    Some((old.position() + 1).to_string()),
                    Some((new.position() + 1).to_string()),
                ));
            }
            if old.state() != new.state() {
                let state = |state: SheetState| Some(state.as_str().to_owned());
                out.sheet(change(
                    new.name(),
                    SheetChangeKind::State,
                    state(old.state()),
                    state(new.state()),
                ));
            }
        }
        (None, None) => {}
    }
}

/// Two numbers are equal to 15 significant digits.
fn same_number(a: f64, b: f64) -> bool {
    a == b || format!("{:.14e}", a + 0.0) == format!("{:.14e}", b + 0.0)
}

/// Two formulas of the same address mean the same when their tokens are
/// equal, whatever the spacing and the case of their references: the
/// relative parts of the same address are then the same in R1C1. A shared
/// formula's member is read already moved to its own cell.
fn same_formula(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            a == b
                || formula_tokens(a)
                    .zip(formula_tokens(b))
                    .is_some_and(|(a, b)| a == b)
        }
        (a, b) => a == b,
    }
}

/// The tokens of a formula without its spacing, its references, functions
/// and names in upper case; `None` for one that does not read.
fn formula_tokens(formula: &str) -> Option<Vec<String>> {
    Some(
        oxoffice_xlsx_formula::tokenize(formula)
            .ok()?
            .iter()
            .filter(|token| token.kind != oxoffice_xlsx_formula::TokenKind::Whitespace)
            .map(|token| {
                let text = &formula[token.span.clone()];
                match token.kind {
                    oxoffice_xlsx_formula::TokenKind::Reference
                    | oxoffice_xlsx_formula::TokenKind::Function
                    | oxoffice_xlsx_formula::TokenKind::Name => text.to_uppercase(),
                    _ => text.to_owned(),
                }
            })
            .collect(),
    )
}

/// A key equal for two formulas exactly when [`same_formula`] reads them
/// the same.
pub(crate) fn formula_key(formula: &str) -> String {
    formula_tokens(formula).map_or_else(|| formula.to_owned(), |tokens| tokens.join("\u{1f}"))
}

fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => same_number(*a, *b),
        _ => a == b,
    }
}

fn cell_changes(
    old: Worksheet<'_>,
    new: Worksheet<'_>,
    matched: &Matched<'_>,
    row_ops: &[(String, RowOp)],
    out: &mut Out,
) {
    // The cells of both versions by their address in the new sheet; those of
    // a row inserted or deleted are the row's change, not their own.
    let mut cells: BTreeMap<CellRef, (Option<&Cell>, Option<&Cell>)> = BTreeMap::new();
    for (address, cell) in &matched.before {
        if let Some(row) = matched.alignment.new_row(address.row) {
            cells
                .entry(CellRef::new(row, address.column))
                .or_default()
                .0 = Some(cell);
        }
    }
    for (address, cell) in &matched.after {
        if !matched.alignment.row_was_inserted(address.row) {
            cells.entry(*address).or_default().1 = Some(cell);
        }
    }
    let sheet = new.name();
    let change = |address: CellRef, kind| CellChange {
        sheet: sheet.to_owned(),
        address,
        kind,
        old: None,
        new: None,
        old_formula: None,
        new_formula: None,
        recalculated: false,
    };
    for (address, pair) in cells {
        match pair {
            (Some(old_cell), None) => out.cell(CellChange {
                old: Some(old_cell.value.clone()),
                old_formula: old_cell.formula.clone(),
                ..change(address, CellChangeKind::Removed)
            }),
            (None, Some(new_cell)) => out.cell(CellChange {
                new: Some(new_cell.value.clone()),
                new_formula: new_cell.formula.clone(),
                ..change(address, CellChangeKind::Added)
            }),
            (Some(old_cell), Some(new_cell)) => {
                let moved_formula = old_cell
                    .formula
                    .as_deref()
                    .map(|formula| old_formula(old.name(), formula, row_ops));
                if !same_formula(moved_formula.as_deref(), new_cell.formula.as_deref()) {
                    out.cell(CellChange {
                        old_formula: old_cell.formula.clone(),
                        new_formula: new_cell.formula.clone(),
                        ..change(address, CellChangeKind::Formula)
                    });
                } else if !same_value(&old_cell.value, &new_cell.value) {
                    out.cell(CellChange {
                        old: Some(old_cell.value.clone()),
                        new: Some(new_cell.value.clone()),
                        recalculated: old_cell.formula.is_some(),
                        ..change(address, CellChangeKind::Value)
                    });
                }
            }
            (None, None) => {}
        }
    }
}

/// The replies of one version the other one does not have: those of `old`,
/// then those of `new`. Google Sheets keeps a date to the second and a text
/// without its carriage returns, and loses the author and the date of a reply
/// typed in Excel: what one side does not say is no difference. A reply is the
/// same as one other at most, the one that says the most of it.
fn other_replies<'a>(old: &'a [Reply], new: &'a [Reply]) -> (Vec<&'a Reply>, Vec<&'a Reply>) {
    let said = |reply: &'a Reply| {
        (
            reply,
            unix_lines(&reply.text),
            reply.author.as_deref(),
            reply.date.as_deref().map(to_the_second),
        )
    };
    let mut old: Vec<_> = old.iter().map(said).collect();
    let mut new: Vec<_> = new.iter().map(said).collect();
    // Whether the author, then the date, may be missing on one side.
    for (any_author, any_date) in [(false, false), (false, true), (true, false), (true, true)] {
        let agree = |a: Option<&str>, b: Option<&str>, missing: bool| {
            a == b || (missing && (a.is_none() || b.is_none()))
        };
        old.retain(|(_, text, author, date)| {
            let same = new
                .iter()
                .position(|(_, other_text, other_author, other_date)| {
                    text == other_text
                        && agree(*author, *other_author, any_author)
                        && agree(*date, *other_date, any_date)
                });
            if let Some(at) = same {
                new.remove(at);
            }
            same.is_none()
        });
    }
    let replies = |left: Vec<(&'a Reply, _, _, _)>| left.into_iter().map(|said| said.0).collect();
    (replies(old), replies(new))
}

fn comment_changes(
    old: Worksheet<'_>,
    new: Worksheet<'_>,
    alignment: &Alignment,
    out: &mut Out,
) -> Result<()> {
    // A comment is on a cell: of the old sheet, at the row it is now; those
    // of a row that was inserted or deleted are the row's change.
    let before: BTreeMap<_, _> = old
        .comments()?
        .into_iter()
        .filter_map(|mut comment| {
            comment.address.row = alignment.new_row(comment.address.row)?;
            Some(((comment.address, comment.kind.as_str()), comment))
        })
        .collect();
    let after: BTreeMap<_, _> = new
        .comments()?
        .into_iter()
        .filter(|comment| !alignment.row_was_inserted(comment.address.row))
        .map(|comment| ((comment.address, comment.kind.as_str()), comment))
        .collect();
    let sheet = new.name();
    let change = |address: CellRef,
                  kind,
                  old: Option<&str>,
                  new: Option<&str>,
                  by: (&Option<String>, &Option<String>)| {
        CommentChange {
            sheet: sheet.to_owned(),
            address,
            kind,
            old: old.map(str::to_owned),
            new: new.map(str::to_owned),
            author: by.0.clone(),
            date: by.1.clone(),
        }
    };
    let keys: BTreeSet<_> = before.keys().chain(after.keys()).copied().collect();
    for key in keys {
        let address = key.0;
        match (before.get(&key), after.get(&key)) {
            (Some(old), None) => out.comment(change(
                address,
                CommentChangeKind::Removed,
                Some(&old.text),
                None,
                (&old.author, &old.date),
            )),
            (None, Some(new)) => out.comment(change(
                address,
                CommentChangeKind::Added,
                None,
                Some(&new.text),
                (&new.author, &new.date),
            )),
            (Some(old), Some(new)) => {
                let by = (&new.author, &new.date);
                if unix_lines(&old.text) != unix_lines(&new.text) {
                    out.comment(change(
                        address,
                        CommentChangeKind::Text,
                        Some(&old.text),
                        Some(&new.text),
                        by,
                    ));
                }
                let (removed, added) = other_replies(&old.replies, &new.replies);
                for (kind, replies) in [
                    (CommentChangeKind::ReplyRemoved, removed),
                    (CommentChangeKind::ReplyAdded, added),
                ] {
                    for reply in replies {
                        let text = Some(reply.text.as_str());
                        let (old_text, new_text) = if kind == CommentChangeKind::ReplyAdded {
                            (None, text)
                        } else {
                            (text, None)
                        };
                        out.comment(change(
                            address,
                            kind,
                            old_text,
                            new_text,
                            (&reply.author, &reply.date),
                        ));
                    }
                }
                if old.resolved != new.resolved {
                    let kind = if new.resolved {
                        CommentChangeKind::Resolved
                    } else {
                        CommentChangeKind::Reopened
                    };
                    out.comment(change(address, kind, None, None, by));
                }
            }
            (None, None) => {}
        }
    }
    Ok(())
}

fn merge_changes(
    old: Worksheet<'_>,
    new: Worksheet<'_>,
    row_ops: &[(String, RowOp)],
    out: &mut Out,
) -> Result<()> {
    let key = |range: &CellRange| (range.first, range.last);
    // The old merges with the rows inserted and deleted between the versions.
    let moved = |range: CellRange| -> Option<CellRange> {
        CellRange::parse(&moved_area(&range.to_string(), old.name(), row_ops)?)
    };
    let before: BTreeMap<_, _> = old
        .merged_ranges()?
        .into_iter()
        .filter_map(moved)
        .map(|r| (key(&r), r))
        .collect();
    let after: BTreeMap<_, _> = new
        .merged_ranges()?
        .into_iter()
        .map(|r| (key(&r), r))
        .collect();
    let mut changes: Vec<(CellRef, MergeChange)> = Vec::new();
    for (kind, from, to) in [
        (MergeChangeKind::Removed, &before, &after),
        (MergeChangeKind::Added, &after, &before),
    ] {
        for (key, range) in from.iter().filter(|(key, _)| !to.contains_key(key)) {
            changes.push((
                key.0,
                MergeChange {
                    sheet: new.name().to_owned(),
                    range: *range,
                    kind,
                },
            ));
        }
    }
    changes.sort_by_key(|(first, _)| *first);
    for (_, change) in changes {
        out.merge(change);
    }
    Ok(())
}

/// An area of the old sheet `home` (`B2:D4`), as the rows inserted and
/// deleted between the versions leave it; `None` when they deleted all its
/// rows.
pub(crate) fn moved_area(area: &str, home: &str, row_ops: &[(String, RowOp)]) -> Option<String> {
    let mut text = area.to_owned();
    for (sheet, (insert, at, count)) in row_ops {
        if !sheet.eq_ignore_ascii_case(home) {
            continue;
        }
        let (at, count) = (*at, *count);
        let change = if *insert {
            Change::InsertRows { sheet, at, count }
        } else {
            Change::DeleteRows { sheet, at, count }
        };
        let rewritten = rewrite_area(&text, sheet, &change).ok()?;
        if rewritten.text.is_empty() {
            return None;
        }
        text = rewritten.text;
    }
    Some(text)
}

/// The diff under construction: lists capped, counts not.
#[derive(Default)]
pub(crate) struct Out {
    cap: usize,
    diff: Diff,
}

impl Out {
    fn listed(&self) -> usize {
        let diff = &self.diff;
        diff.sheets.len()
            + diff.cells.len()
            + diff.comments.len()
            + diff.merges.len()
            + diff.rows.len()
            + diff.form.len()
    }

    /// Whether one more change may be listed; counts it as truncated if not.
    fn room(&mut self) -> bool {
        let room = self.listed() < self.cap;
        self.diff.summary.truncated |= !room;
        room
    }

    fn sheet(&mut self, change: SheetChange) {
        self.diff.summary.sheets += 1;
        if self.room() {
            self.diff.sheets.push(change);
        }
    }

    fn cell(&mut self, change: CellChange) {
        self.diff.summary.cells += 1;
        self.diff.summary.recalculated += usize::from(change.recalculated);
        if self.room() {
            self.diff.cells.push(change);
        }
    }

    fn comment(&mut self, change: CommentChange) {
        self.diff.summary.comments += 1;
        if self.room() {
            self.diff.comments.push(change);
        }
    }

    fn rows(&mut self, change: RowChange) {
        self.diff.summary.rows += 1;
        if self.room() {
            self.diff.rows.push(change);
        }
    }

    fn merge(&mut self, change: MergeChange) {
        self.diff.summary.merges += 1;
        if self.room() {
            self.diff.merges.push(change);
        }
    }

    pub(crate) fn form(&mut self, change: FormChange) {
        *self.diff.summary.form.get_or_insert(0) += 1;
        if self.room() {
            self.diff.form.push(change);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_mean_the_same_when_their_tokens_do() {
        for (a, b, same) in [
            ("SUM(A1)", "SUM(A1)", true),
            ("sumif(a1,B1)", "SUMIF(A1,b1)", true),
            ("SUM(A1, B1)", "SUM(A1,B1)", true),
            ("SUM(A1)", "SUM(A2)", false),
            ("SUM(A1)", "AVERAGE(A1)", false),
            ("\"a\"&A1", "\"A\"&A1", false),
            ("Rate*2", "RATE*2", true),
        ] {
            assert_eq!(same_formula(Some(a), Some(b)), same, "{a} / {b}");
        }
        assert!(!same_formula(Some("A1"), None));
        assert!(same_formula(None, None));
    }

    #[test]
    fn the_list_is_cut_at_the_cap_and_the_summary_counts_all() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/corpus/files/excel/multi.xlsx");
        let old = Workbook::open(&path).unwrap();
        let mut new = Workbook::open(&path).unwrap();
        let mut summary = new.sheet_mut("Summary").unwrap();
        for cell in ["K40", "K41", "K42"] {
            summary
                .set_value(cell, crate::CellInput::Value(Value::Number(1.0)))
                .unwrap();
        }
        for (cap, listed, truncated) in [(2, 2, true), (3, 3, false), (4, 3, false)] {
            let found = diff_capped(&old, &new, &DiffOptions::default(), cap).unwrap();
            assert_eq!(
                (
                    found.cells.len(),
                    found.summary.cells,
                    found.summary.truncated
                ),
                (listed, 3, truncated),
                "cap {cap}"
            );
        }
    }
}
