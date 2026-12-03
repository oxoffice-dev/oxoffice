//! The form of the sheets two versions share (`diff --form`): the resolved
//! styles of cells, columns and rows, column widths and row heights, hidden
//! and outlined columns and rows, the sheet's default sizes, data
//! validations, conditional formats and the boxes of notes.
//!
//! Rows follow the alignment of the values: the form of a row that moved
//! with an insertion is compared with the row it was, and the rows inserted
//! or deleted are the row change, not changes of form. Columns are compared
//! at their address. A style is compared resolved, through its compact
//! record ([`style_json::style`]), never by its `cellXfs` index: the reader
//! shares one resolved style per index, so each pair of styles met is
//! compared once, whatever the number of cells.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;

use oxoffice_xlsx_oxml::reference::column_letters;
use oxoffice_xlsx_oxml::resolved_style::ResolvedStyle;
use oxoffice_xlsx_oxml::{CellRef, vml};
use serde_json::{Value as Json, json};

use crate::comments_write::VML_REL;
use crate::diff::{
    FormChange, FormChangeKind, FormPart, Out, formula_key, moved_area, old_formula,
};
use crate::diff_align::{Alignment, RowOp};
use crate::read::related_parts;
use crate::style::StyleTable;
use crate::{ConditionalFormat, Result, SheetFormat, Validation, Worksheet, style_json};

/// Each key that differs, with its old and its new value.
type Changes = BTreeMap<String, (Json, Json)>;

/// A run of columns or rows: the first, the last, and what they share.
type Run<T> = (u32, u32, T);

/// The style changes met so far, by the pair of styles compared.
#[derive(Default)]
pub(crate) struct Styles {
    /// The id of the changes between two styles, `None` when they look the
    /// same, by the addresses of the two resolved styles.
    pairs: HashMap<(usize, usize), Option<usize>>,
    changes: Vec<Changes>,
    ids: HashMap<String, usize>,
}

impl Styles {
    /// The id of the changes from `old` to `new`; `None` when they look the
    /// same.
    fn between(&mut self, old: &Arc<ResolvedStyle>, new: &Arc<ResolvedStyle>) -> Option<usize> {
        let key = (Arc::as_ptr(old) as usize, Arc::as_ptr(new) as usize);
        if let Some(id) = self.pairs.get(&key) {
            return *id;
        }
        let changes = style_changes(old, new);
        let id = (!changes.is_empty()).then(|| {
            let text = serde_json::to_string(&changes).expect("JSON of strings and numbers");
            let next = self.changes.len();
            let id = *self.ids.entry(text).or_insert(next);
            if id == next {
                self.changes.push(changes);
            }
            id
        });
        self.pairs.insert(key, id);
        id
    }
}

/// The keys of the compact records of two styles that differ; a key a
/// record leaves out is at its default.
fn style_changes(old: &ResolvedStyle, new: &ResolvedStyle) -> Changes {
    let record = |style| match style_json::style(style, true) {
        Json::Object(record) => record,
        _ => unreachable!("a style record is an object"),
    };
    let (old, new) = (record(old), record(new));
    let mut changes = Changes::new();
    for key in old.keys().chain(new.keys()) {
        let side = |record: &serde_json::Map<String, Json>| {
            record.get(key).cloned().unwrap_or_else(|| unset(key))
        };
        let (before, after) = (side(&old), side(&new));
        if before != after {
            changes.insert(key.clone(), (before, after));
        }
    }
    changes
}

/// The value of a key the compact style record leaves out.
fn unset(key: &str) -> Json {
    match key {
        "number_format" => json!("General"),
        "horizontal" => json!("general"),
        "vertical" => json!("bottom"),
        "locked" => json!(true),
        "bold"
        | "italic"
        | "underline"
        | "strike"
        | "wrap_text"
        | "shrink_to_fit"
        | "hidden"
        | "border_diagonal_up"
        | "border_diagonal_down" => json!(false),
        "indent" | "text_rotation" | "reading_order" => json!(0),
        _ => Json::Null,
    }
}

/// The form of a column or a row: its width in characters or its height in
/// points (`None` when it writes none), its state and outline, its own
/// style record (`None`: the cells it does not write take the column's, or
/// the default one).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Line {
    size: Option<f64>,
    hidden: bool,
    outline_level: u32,
    collapsed: bool,
    style: Option<u32>,
}

/// The form of one version of a sheet: its styles, default sizes, columns
/// and rows (at their own addresses).
struct Side<'a> {
    table: &'a StyleTable,
    format: SheetFormat,
    columns: BTreeMap<u32, Line>,
    rows: BTreeMap<u32, Line>,
}

impl<'a> Side<'a> {
    fn read(sheet: Worksheet<'a>) -> Result<Self> {
        let mut columns = BTreeMap::new();
        for dimension in sheet.column_dimensions()? {
            let line = Line {
                size: dimension.width,
                hidden: dimension.hidden,
                outline_level: dimension.outline_level,
                collapsed: dimension.collapsed,
                style: (dimension.style != 0).then_some(dimension.style),
            };
            columns.extend((dimension.first..=dimension.last).map(|column| (column, line)));
        }
        let mut rows = BTreeMap::new();
        for dimension in sheet.row_dimensions()? {
            let line = Line {
                size: dimension.height,
                hidden: dimension.hidden,
                outline_level: dimension.outline_level,
                collapsed: dimension.collapsed,
                style: dimension.style,
            };
            rows.extend((dimension.row..=dimension.last).map(|row| (row, line)));
        }
        Ok(Side {
            table: sheet.workbook.style_table()?,
            format: sheet.sheet_format()?,
            columns,
            rows,
        })
    }

    fn style(&self, index: u32) -> &Arc<ResolvedStyle> {
        &self.table.get(index).style
    }

    /// The style of a cell the sheet does not write: its row's own, else
    /// its column's (`row`: `None` for a row the sheet does not have).
    fn unwritten(&self, row: Option<u32>, column: u32) -> &Arc<ResolvedStyle> {
        let own = |lines: &BTreeMap<u32, Line>, at: Option<u32>| {
            at.and_then(|at| lines.get(&at)).and_then(|line| line.style)
        };
        let index = own(&self.rows, row)
            .or_else(|| own(&self.columns, Some(column)))
            .unwrap_or(0);
        self.style(index)
    }
}

/// The rows of the old sheet the rows of the new one are: the inverse of
/// [`Alignment::new_row`].
struct OldRows {
    rows: Vec<Option<u32>>,
    shift: i64,
}

impl OldRows {
    fn new(alignment: &Alignment) -> Self {
        let mut rows = vec![None; alignment.inserted_rows.len()];
        for (old, new) in alignment.to_new.iter().enumerate() {
            if let Some(row) = new.and_then(|new| rows.get_mut(new as usize)) {
                *row = Some(old as u32);
            }
        }
        // A row past the ones listed keeps its distance from the end.
        let shift = alignment.to_new.last().copied().flatten().map_or(0, |new| {
            i64::from(new) - (alignment.to_new.len() as i64 - 1)
        });
        OldRows { rows, shift }
    }

    fn get(&self, new: u32) -> Option<u32> {
        match self.rows.get(new as usize) {
            Some(old) => *old,
            None => u32::try_from(i64::from(new) - self.shift).ok(),
        }
    }
}

/// The changes of form of a pair of sheets, rows aligned by `alignment`.
pub(crate) fn form_changes(
    old: Worksheet<'_>,
    new: Worksheet<'_>,
    alignment: &Alignment,
    row_ops: &[(String, RowOp)],
    styles: &mut Styles,
    out: &mut Out,
) -> Result<()> {
    let (before, after) = (Side::read(old)?, Side::read(new)?);
    let mut found: Vec<(FormPart, FormChangeKind, Option<String>, Changes)> = Vec::new();
    let changed = FormChangeKind::Changed;

    let format = format_changes(&before.format, &after.format);
    if !format.is_empty() {
        found.push((FormPart::Format, changed, None, format));
    }

    // Columns at their address, rows aligned: those of the old sheet at the
    // row they are now, none of a row inserted or deleted.
    let columns = paired(&before.columns, &after.columns, Some, |_| true);
    let rows = paired(
        &before.rows,
        &after.rows,
        |row| alignment.new_row(row),
        |row| !alignment.row_was_inserted(row),
    );
    let defaults = |format: &SheetFormat| (format.default_column_width, format.default_row_height);
    let (old_default, new_default) = (defaults(&before.format), defaults(&after.format));
    let sides = (&before, &after);
    let (column_sizes, column_styles) = line_changes(
        columns,
        "width",
        (old_default.0, new_default.0),
        sides,
        styles,
    );
    let (row_sizes, row_styles) = line_changes(
        rows,
        "height",
        (old_default.1, new_default.1),
        sides,
        styles,
    );
    let row_name = |row: u32| (row + 1).to_string();
    for (first, last, changes) in column_sizes {
        let range = span(first, last, false, column_letters);
        found.push((FormPart::Column, changed, Some(range), changes));
    }
    for (first, last, changes) in row_sizes {
        let range = span(first, last, false, row_name);
        found.push((FormPart::Row, changed, Some(range), changes));
    }
    let mut restyled: Vec<(String, usize)> = Vec::new();
    for (first, last, id) in column_styles {
        restyled.push((span(first, last, true, column_letters), id));
    }
    for (first, last, id) in row_styles {
        restyled.push((span(first, last, true, row_name), id));
    }
    restyled.extend(cell_style_changes(old, new, sides, alignment, styles)?);
    for (range, id) in restyled {
        let changes = styles.changes[id].clone();
        found.push((FormPart::Style, changed, Some(range), changes));
    }

    let at_old = Some((old.name(), row_ops));
    for (part, before, after) in [
        (
            FormPart::Validation,
            old.validations()
                .iter()
                .filter_map(|rule| validation(rule, at_old))
                .collect(),
            new.validations()
                .iter()
                .filter_map(|rule| validation(rule, None))
                .collect(),
        ),
        (
            FormPart::ConditionalFormat,
            old.conditional_formats()
                .iter()
                .filter_map(|format| conditional_format(format, at_old))
                .collect(),
            new.conditional_formats()
                .iter()
                .filter_map(|format| conditional_format(format, None))
                .collect(),
        ),
    ] {
        for (kind, range, changes) in rule_changes(part, before, after) {
            found.push((part, kind, Some(range), changes));
        }
    }

    for (cell, changes) in note_changes(old, new, alignment)? {
        found.push((FormPart::Note, changed, Some(cell), changes));
    }

    for (part, kind, range, changes) in found {
        out.form(FormChange {
            sheet: new.name().to_owned(),
            part,
            kind,
            range,
            changes,
        });
    }
    Ok(())
}

/// The sheet's default column width and row height.
fn format_changes(old: &SheetFormat, new: &SheetFormat) -> Changes {
    let mut changes = Changes::new();
    for (key, a, b) in [
        (
            "default_column_width",
            old.default_column_width,
            new.default_column_width,
        ),
        (
            "default_row_height",
            old.default_row_height,
            new.default_row_height,
        ),
    ] {
        let (a, b) = (rounded(a), rounded(b));
        if a != b {
            changes.insert(key.to_owned(), (json!(a), json!(b)));
        }
    }
    changes
}

/// The columns or rows of both versions by their index in the new sheet:
/// `moved` gives an old one's (`None`: deleted), `kept` says whether a new
/// one is compared (not when inserted).
fn paired(
    old: &BTreeMap<u32, Line>,
    new: &BTreeMap<u32, Line>,
    moved: impl Fn(u32) -> Option<u32>,
    kept: impl Fn(u32) -> bool,
) -> BTreeMap<u32, (Line, Line)> {
    let mut pairs: BTreeMap<u32, (Line, Line)> = BTreeMap::new();
    for (index, line) in old {
        if let Some(now) = moved(*index) {
            pairs.entry(now).or_default().0 = *line;
        }
    }
    for (index, line) in new.iter().filter(|(index, _)| kept(**index)) {
        pairs.entry(*index).or_default().1 = *line;
    }
    pairs
}

/// The changes of columns or rows as runs: their size (`key`, each side's
/// default when it writes none), state and outline; then their own style.
fn line_changes(
    pairs: BTreeMap<u32, (Line, Line)>,
    key: &str,
    defaults: (f64, f64),
    (before, after): (&Side<'_>, &Side<'_>),
    styles: &mut Styles,
) -> (Vec<Run<Changes>>, Vec<Run<usize>>) {
    let mut sizes = Vec::new();
    let mut styled = Vec::new();
    for (index, (a, b)) in pairs {
        let mut changes = Changes::new();
        // Not compared when neither writes one: the default is the format's.
        if a.size.is_some() || b.size.is_some() {
            let (x, y) = (
                rounded(a.size.unwrap_or(defaults.0)),
                rounded(b.size.unwrap_or(defaults.1)),
            );
            if x != y {
                changes.insert(key.to_owned(), (json!(x), json!(y)));
            }
        }
        for (name, x, y) in [
            ("hidden", json!(a.hidden), json!(b.hidden)),
            (
                "outline_level",
                json!(a.outline_level),
                json!(b.outline_level),
            ),
            ("collapsed", json!(a.collapsed), json!(b.collapsed)),
        ] {
            if x != y {
                changes.insert(name.to_owned(), (x, y));
            }
        }
        sizes.push((index, changes));
        let id = (a.style.is_some() || b.style.is_some())
            .then(|| {
                styles.between(
                    before.style(a.style.unwrap_or(0)),
                    after.style(b.style.unwrap_or(0)),
                )
            })
            .flatten();
        styled.push((index, id));
    }
    let styled = runs(styled)
        .into_iter()
        .filter_map(|(first, last, id)| Some((first, last, id?)))
        .collect();
    (runs(sizes), styled)
}

/// The cells whose style changed, in rectangles of the same change: those
/// either version writes, by their address in the new sheet, a side that
/// does not write one giving it its row's or column's style.
fn cell_style_changes(
    old: Worksheet<'_>,
    new: Worksheet<'_>,
    (before, after): (&Side<'_>, &Side<'_>),
    alignment: &Alignment,
    styles: &mut Styles,
) -> Result<Vec<(String, usize)>> {
    type Both = (Option<Arc<ResolvedStyle>>, Option<Arc<ResolvedStyle>>);
    let mut cells: BTreeMap<(u32, u32), Both> = BTreeMap::new();
    for cell in old.styled_cells()? {
        if let Some(row) = alignment.new_row(cell.address.row) {
            cells.entry((row, cell.address.column)).or_default().0 = Some(cell.style);
        }
    }
    for cell in new.styled_cells()? {
        if !alignment.row_was_inserted(cell.address.row) {
            let at = (cell.address.row, cell.address.column);
            cells.entry(at).or_default().1 = Some(cell.style);
        }
    }
    let old_rows = OldRows::new(alignment);
    let mut changed = Vec::new();
    for ((row, column), (a, b)) in &cells {
        let a = a
            .as_ref()
            .unwrap_or_else(|| before.unwritten(old_rows.get(*row), *column));
        let b = b
            .as_ref()
            .unwrap_or_else(|| after.unwritten(Some(*row), *column));
        if let Some(id) = styles.between(a, b) {
            changed.push((*row, *column, id));
        }
    }
    Ok(rectangles(&changed)
        .into_iter()
        .map(|(first, last, id)| {
            let range = if first == last {
                first.to_string()
            } else {
                format!("{first}:{last}")
            };
            (range, id)
        })
        .collect())
}

/// The boxes of the notes both versions have that differ, by the cell in
/// the new sheet.
fn note_changes(
    old: Worksheet<'_>,
    new: Worksheet<'_>,
    alignment: &Alignment,
) -> Result<Vec<(String, Changes)>> {
    let (before, after) = (note_boxes(old)?, note_boxes(new)?);
    let mut found = Vec::new();
    for ((row, column), a) in &before {
        let Some(now) = alignment.new_row(*row) else {
            continue;
        };
        let Some(b) = after.get(&(now, *column)) else {
            continue;
        };
        let mut changes = Changes::new();
        for (key, x, y) in [("width", a.width, b.width), ("height", a.height, b.height)] {
            let (x, y) = (x.map(rounded), y.map(rounded));
            if x != y {
                changes.insert(key.to_owned(), (json!(x), json!(y)));
            }
        }
        // The anchor from the note's cell: it moves with the rows.
        let from = |anchor: Option<[i64; 8]>, row: u32| {
            anchor.map(|mut numbers| {
                for at in [0, 4] {
                    numbers[at] -= i64::from(*column);
                }
                for at in [2, 6] {
                    numbers[at] -= i64::from(row);
                }
                numbers
            })
        };
        if from(a.anchor, *row) != from(b.anchor, now) {
            changes.insert("anchor".to_owned(), (json!(a.anchor), json!(b.anchor)));
        }
        if !changes.is_empty() {
            found.push((CellRef::new(now, *column).to_string(), changes));
        }
    }
    Ok(found)
}

/// A width or a height to the hundredth.
fn rounded(size: f64) -> f64 {
    (size * 100.0).round() / 100.0
}

/// The runs of consecutive indices with the same non-empty value.
fn runs<T: PartialEq + Default>(items: Vec<(u32, T)>) -> Vec<Run<T>> {
    let mut runs: Vec<Run<T>> = Vec::new();
    for (index, value) in items {
        if value == T::default() {
            continue;
        }
        match runs.last_mut() {
            Some((_, last, same)) if *last + 1 == index && *same == value => *last = index,
            _ => runs.push((index, index, value)),
        }
    }
    runs
}

/// Columns `C:E` or rows `5:7`; one alone is `C` or `5`, or `C:C` and
/// `5:5` as a range of cells (`whole`).
fn span(first: u32, last: u32, whole: bool, name: impl Fn(u32) -> String) -> String {
    if first == last && !whole {
        name(first)
    } else {
        format!("{}:{}", name(first), name(last))
    }
}

/// Cells with the same change, `(row, column, change)` row by row, as
/// rectangles: the runs of a row, extended down while the rows below have
/// the same run.
fn rectangles(cells: &[(u32, u32, usize)]) -> Vec<(CellRef, CellRef, usize)> {
    // (first row, first column, last row, last column, change)
    let mut done: Vec<(u32, u32, u32, u32, usize)> = Vec::new();
    // The rectangles that reach the row above, by their columns and change.
    let mut open: HashMap<(u32, u32, usize), usize> = HashMap::new();
    let mut at = 0;
    while at < cells.len() {
        let row = cells[at].0;
        let mut reaching = HashMap::new();
        while at < cells.len() && cells[at].0 == row {
            let (_, first, id) = cells[at];
            let mut last = first;
            at += 1;
            while at < cells.len()
                && cells[at].0 == row
                && cells[at].1 == last + 1
                && cells[at].2 == id
            {
                last += 1;
                at += 1;
            }
            let key = (first, last, id);
            let index = match open.get(&key) {
                Some(&index) if done[index].2 + 1 == row => {
                    done[index].2 = row;
                    index
                }
                _ => {
                    done.push((row, first, row, last, id));
                    done.len() - 1
                }
            };
            reaching.insert(key, index);
        }
        open = reaching;
    }
    done.sort_by_key(|&(row, column, ..)| (row, column));
    done.into_iter()
        .map(|(top, left, bottom, right, id)| {
            (CellRef::new(top, left), CellRef::new(bottom, right), id)
        })
        .collect()
}

/// A validation or a conditional format, ready to be matched.
struct Item {
    /// The range, the old one with the rows inserted and deleted.
    range: String,
    /// The range in upper case, without `$`.
    key: String,
    /// The keys of its record, but the range (and a format's priority).
    fields: BTreeMap<String, Json>,
    /// The same, formulas as keys equal when they mean the same (the old
    /// ones with the rows moved).
    compared: BTreeMap<String, Json>,
    /// The values of the keys a rule added or removed does not list.
    neutral: BTreeMap<String, Json>,
    /// The key that names its kind (`type`, `rule`).
    kind: &'static str,
}

impl Item {
    fn new(
        range: &str,
        record: Json,
        neutral: BTreeMap<String, Json>,
        kind: &'static str,
        formulas: &[&str],
        old: Option<(&str, &[(String, RowOp)])>,
    ) -> Option<Self> {
        let range = match old {
            Some((home, row_ops)) => {
                let areas: Vec<String> = range
                    .split_whitespace()
                    .filter_map(|area| moved_area(area, home, row_ops))
                    .collect();
                if areas.is_empty() {
                    return None;
                }
                areas.join(" ")
            }
            None => range.to_owned(),
        };
        let fields = record_fields(record);
        let mut compared = fields.clone();
        for key in formulas {
            let Some(Json::String(text)) = fields.get(*key) else {
                continue;
            };
            let formula = text.strip_prefix('=').unwrap_or(text);
            let formula = match old {
                Some((home, row_ops)) => old_formula(home, formula, row_ops),
                None => formula.to_owned(),
            };
            compared.insert((*key).to_owned(), json!(formula_key(&formula)));
        }
        Some(Item {
            key: range.to_uppercase().replace('$', ""),
            range,
            fields,
            compared,
            neutral,
            kind,
        })
    }

    fn compared_text(&self) -> String {
        serde_json::to_string(&self.compared).expect("JSON of strings and numbers")
    }

    /// The keys an added or removed rule lists: its kind, and those not at
    /// their neutral value.
    fn listed(&self) -> BTreeMap<String, Json> {
        self.fields
            .iter()
            .filter(|(key, value)| {
                let neutral = self.neutral.get(*key).cloned().unwrap_or(Json::Null);
                *key == self.kind
                    || !(**value == neutral || (neutral.is_null() && **value == json!(false)))
            })
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    }
}

/// The keys of a record but its range, a nested `style` laid flat.
fn record_fields(record: Json) -> BTreeMap<String, Json> {
    let Json::Object(record) = record else {
        unreachable!("a rule record is an object");
    };
    let mut fields = BTreeMap::new();
    for (key, value) in record {
        match (key.as_str(), value) {
            ("range" | "priority", _) => {}
            ("style", Json::Object(style)) => fields.extend(style),
            (_, value) => {
                fields.insert(key, value);
            }
        }
    }
    fields
}

fn validation(rule: &Validation, old: Option<(&str, &[(String, RowOp)])>) -> Option<Item> {
    let neutral = Validation {
        kind: rule.kind,
        ..Validation::default()
    };
    // A value is a formula after `=`, else a constant or the list's items.
    let mut formulas = Vec::new();
    if rule.value1.starts_with('=') {
        formulas.push("value");
    }
    if rule
        .value2
        .as_deref()
        .is_some_and(|value| value.starts_with('='))
    {
        formulas.push("value2");
    }
    Item::new(
        &rule.range,
        rule.to_json(),
        record_fields(neutral.to_json()),
        "type",
        &formulas,
        old,
    )
}

fn conditional_format(
    format: &ConditionalFormat,
    old: Option<(&str, &[(String, RowOp)])>,
) -> Option<Item> {
    Item::new(
        &format.range,
        format.to_json(),
        BTreeMap::new(),
        "rule",
        &["value", "value2", "formula"],
        old,
    )
}

/// The rules of two versions matched: the same range and rule, then the
/// same range (and kind, for a conditional format, where a range holds
/// several), then the same rule on another range; the others are added or
/// removed. In the new sheet's order, the removed ones after.
fn rule_changes(
    part: FormPart,
    before: Vec<Item>,
    after: Vec<Item>,
) -> Vec<(FormChangeKind, String, Changes)> {
    let same_rule = |item: &Item| format!("{}\u{0}{}", item.key, item.compared_text());
    let same_range = |item: &Item| match part {
        FormPart::ConditionalFormat => {
            format!(
                "{}\u{0}{}",
                item.key,
                item.compared.get(item.kind).cloned().unwrap_or_default()
            )
        }
        _ => item.key.clone(),
    };
    let moved = |item: &Item| item.compared_text();
    let passes: [&dyn Fn(&Item) -> String; 3] = [&same_rule, &same_range, &moved];
    let mut partner: Vec<Option<usize>> = vec![None; after.len()];
    let mut taken = vec![false; before.len()];
    for pass in passes {
        let mut waiting: HashMap<String, VecDeque<usize>> = HashMap::new();
        for (at, item) in after.iter().enumerate() {
            if partner[at].is_none() {
                waiting.entry(pass(item)).or_default().push_back(at);
            }
        }
        for (at, item) in before.iter().enumerate() {
            if taken[at] {
                continue;
            }
            if let Some(found) = waiting.get_mut(&pass(item)).and_then(VecDeque::pop_front) {
                partner[found] = Some(at);
                taken[at] = true;
            }
        }
    }
    let mut changes = Vec::new();
    for (item, partner) in after.iter().zip(&partner) {
        match partner {
            Some(at) => {
                let old = &before[*at];
                let mut found = Changes::new();
                for key in old.compared.keys().chain(item.compared.keys()) {
                    if old.compared.get(key) != item.compared.get(key) {
                        let side = |fields: &BTreeMap<String, Json>| {
                            fields.get(key).cloned().unwrap_or(Json::Null)
                        };
                        found.insert(key.clone(), (side(&old.fields), side(&item.fields)));
                    }
                }
                if old.key != item.key {
                    found.insert("ref".to_owned(), (json!(old.range), json!(item.range)));
                }
                if !found.is_empty() {
                    changes.push((FormChangeKind::Changed, item.range.clone(), found));
                }
            }
            None => {
                let listed = item.listed();
                let added = listed
                    .into_iter()
                    .map(|(key, value)| (key, (Json::Null, value)))
                    .collect();
                changes.push((FormChangeKind::Added, item.range.clone(), added));
            }
        }
    }
    for (item, taken) in before.iter().zip(&taken) {
        if !taken {
            let removed = item
                .listed()
                .into_iter()
                .map(|(key, value)| (key, (value, Json::Null)))
                .collect();
            changes.push((FormChangeKind::Removed, item.range.clone(), removed));
        }
    }
    changes
}

/// The box of a note: the size its shape's style gives, in points, and its
/// anchor (columns, rows and pixel offsets of its corners).
struct NoteBox {
    width: Option<f64>,
    height: Option<f64>,
    anchor: Option<[i64; 8]>,
}

/// The boxes of the sheet's notes (and of the copies of its threads), by
/// cell.
fn note_boxes(sheet: Worksheet<'_>) -> Result<BTreeMap<(u32, u32), NoteBox>> {
    let workbook = sheet.workbook;
    let mut boxes = BTreeMap::new();
    for part in related_parts(&workbook.package, &sheet.entry().part, VML_REL) {
        let bytes = workbook.part_bytes(&part)?;
        for shape in vml::shapes(bytes) {
            let (true, Some((_, row)), Some((_, column))) =
                (shape.is_note(), &shape.row, &shape.column)
            else {
                continue;
            };
            let style = vml::shape_style(bytes, &shape).map(|(_, style)| style);
            let length = |name: &str| style.as_deref().and_then(|style| points(style, name));
            boxes.insert(
                (*row, *column),
                NoteBox {
                    width: length("width"),
                    height: length("height"),
                    anchor: shape.anchor.as_ref().map(|(_, numbers)| *numbers),
                },
            );
        }
    }
    Ok(boxes)
}

/// The length `name` of a VML style (`width:96pt;height:55.5pt`), in points.
fn points(style: &str, name: &str) -> Option<f64> {
    let value = style.split(';').find_map(|declaration| {
        let (key, value) = declaration.split_once(':')?;
        (key.trim().eq_ignore_ascii_case(name)).then(|| value.trim())
    })?;
    let split = value
        .find(|c: char| c.is_ascii_alphabetic())
        .unwrap_or(value.len());
    let number: f64 = value[..split].trim().parse().ok()?;
    let factor = match value[split..].trim().to_ascii_lowercase().as_str() {
        "" | "px" => 0.75,
        "pt" => 1.0,
        "in" => 72.0,
        "cm" => 72.0 / 2.54,
        "mm" => 72.0 / 25.4,
        "pc" => 12.0,
        _ => return None,
    };
    Some(number * factor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_with_the_same_change_are_rectangles() {
        let cells = [
            (1, 1, 0),
            (1, 2, 0),
            (1, 3, 1),
            (2, 1, 0),
            (2, 2, 0),
            (2, 3, 1),
            (4, 1, 0),
            (4, 2, 0),
        ];
        let found: Vec<String> = rectangles(&cells)
            .into_iter()
            .map(|(first, last, id)| format!("{first}:{last} {id}"))
            .collect();
        assert_eq!(found, ["B2:C3 0", "D2:D3 1", "B5:C5 0"]);
    }

    #[test]
    fn a_vml_length_reads_in_points() {
        let style = "position:absolute; width:108pt;height:80px;margin-left:1in";
        assert_eq!(points(style, "width"), Some(108.0));
        assert_eq!(points(style, "height"), Some(60.0));
        assert_eq!(points(style, "margin-left"), Some(72.0));
        assert_eq!(points(style, "top"), None);
    }
}
