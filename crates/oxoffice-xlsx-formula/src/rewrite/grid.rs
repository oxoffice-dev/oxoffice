//! Inserting and deleting rows and columns, and the shift of relative
//! references (piece 5 of #724): what a reference, an area or a `sqref`
//! becomes, at the token level, so that a reference the change leaves alone
//! keeps its spelling.
//!
//! The geometry is one [`GridChange`]: a point (a cell's row or column), an
//! area (a span of them) and the way back (the index a surviving row had
//! before the change) are its three questions; every holder of the facade
//! (merges, anchors, breaks, panes) asks them of the same value.

use super::prefix::{Prefix, parse_prefix};
use super::{Change, Order, Rewritten};
use crate::SyntaxError;
use crate::lexer::{TokenKind, tokenize};
use crate::mover::move_token;
use crate::reference::{
    MAX_COLUMNS, MAX_ROWS, Part, Target, column_letters, starts_with_ignore_case, target,
    target_at, target_start,
};

/// Rows or columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Rows,
    Columns,
}

/// How an area follows an insertion at its edge (oracle Q31, Q32).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AreaRule {
    /// An insertion inside grows it, one right below leaves it.
    Plain,
    /// A format (conditional format, validation): the inserted rows or
    /// columns copy the format of the one before them, so an insertion
    /// right after the area grows it too.
    Formats,
    /// The sorted data of a filter: an insertion at its first row or column
    /// grows it.
    DataRange,
}

/// Rows or columns `at..at + count` (0-based) of `sheet` inserted, or
/// deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridChange<'a> {
    pub sheet: &'a str,
    pub axis: Axis,
    pub at: u32,
    pub count: u32,
    pub insert: bool,
}

impl<'a> Change<'a> {
    /// The rows or columns this change inserts or deletes, `None` for any
    /// other change.
    pub fn grid(&self) -> Option<GridChange<'a>> {
        let (sheet, axis, at, count, insert) = match *self {
            Change::InsertRows { sheet, at, count } => (sheet, Axis::Rows, at, count, true),
            Change::DeleteRows { sheet, at, count } => (sheet, Axis::Rows, at, count, false),
            Change::InsertColumns { sheet, at, count } => (sheet, Axis::Columns, at, count, true),
            Change::DeleteColumns { sheet, at, count } => (sheet, Axis::Columns, at, count, false),
            _ => return None,
        };
        Some(GridChange {
            sheet,
            axis,
            at,
            count,
            insert,
        })
    }
}

impl GridChange<'_> {
    /// How many rows or columns a sheet has.
    pub fn limit(&self) -> u32 {
        match self.axis {
            Axis::Rows => MAX_ROWS,
            Axis::Columns => MAX_COLUMNS,
        }
    }

    /// Where the row or column `x` is after the change: `None` when it is
    /// deleted or pushed off the sheet.
    pub fn point(&self, x: u32) -> Option<u32> {
        let (at, count) = (u64::from(self.at), u64::from(self.count));
        let x = u64::from(x);
        let moved = if self.insert {
            if x >= at { x + count } else { x }
        } else if x < at {
            x
        } else if x < at + count {
            return None;
        } else {
            x - count
        };
        (moved < u64::from(self.limit())).then_some(moved as u32)
    }

    /// Where the span `first..=last` is after the change: an insertion
    /// inside it grows it, one just below it leaves it; a deletion cuts it
    /// to what is left; `None` when nothing is.
    pub fn span(&self, first: u32, last: u32) -> Option<(u32, u32)> {
        let (first, last) = (u64::from(first), u64::from(last));
        let (at, count) = (u64::from(self.at), u64::from(self.count));
        let limit = u64::from(self.limit());
        let (new_first, new_last) = if self.insert {
            if first >= at {
                (first + count, last + count)
            } else if last >= at {
                (first, last + count)
            } else {
                (first, last)
            }
        } else {
            let end = at + count - 1;
            if last < at {
                (first, last)
            } else if first > end {
                (first - count, last - count)
            } else if first >= at && last <= end {
                return None;
            } else if first >= at {
                (at, last - count)
            } else if last <= end {
                (first, at - 1)
            } else {
                (first, last - count)
            }
        };
        (new_first < limit).then(|| (new_first as u32, new_last.min(limit - 1) as u32))
    }

    /// [`GridChange::span`] by `rule`.
    pub fn span_by(&self, first: u32, last: u32, rule: AreaRule) -> Option<(u32, u32)> {
        if self.insert {
            let grows = match rule {
                AreaRule::Plain => false,
                AreaRule::Formats => self.at > 0 && last == self.at - 1,
                AreaRule::DataRange => first == self.at,
            };
            if grows {
                let new_last =
                    (u64::from(last) + u64::from(self.count)).min(u64::from(self.limit()) - 1);
                return Some((first, new_last as u32));
            }
        }
        self.span(first, last)
    }

    /// The index the row or column `x` of the sheet after the change had
    /// before it, `None` for a row or column the change inserted.
    pub fn preimage(&self, x: u32) -> Option<u32> {
        let (at, count) = (u64::from(self.at), u64::from(self.count));
        let x = u64::from(x);
        let before = if self.insert {
            if x < at {
                x
            } else if x < at + count {
                return None;
            } else {
                x - count
            }
        } else if x < at {
            x
        } else {
            x + count
        };
        (before < u64::from(self.limit())).then_some(before as u32)
    }

    /// Whether `sheet` is the one that changes, compared in any case.
    pub fn names(&self, sheet: &str) -> bool {
        self.sheet == sheet || self.sheet.to_lowercase() == sheet.to_lowercase()
    }
}

pub(super) fn is_grid_change(change: &Change<'_>) -> bool {
    change.grid().is_some()
}

/// What a target becomes: its new spelling by part, `None` when it is lost.
enum Mapped {
    Same,
    Parts(Vec<(std::ops::Range<usize>, String)>),
    Lost,
}

fn map_parts(
    target: &Target,
    grid: &GridChange<'_>,
    rule: AreaRule,
    absolute_only: bool,
) -> Mapped {
    let rows = grid.axis == Axis::Rows;
    let spelling = |index: u32| {
        if rows {
            (index + 1).to_string()
        } else {
            column_letters(index)
        }
    };
    // The part of the axis, in a cell, an area or a whole span.
    let two = |first: &Part, last: &Part| -> Mapped {
        if absolute_only && !(first.absolute && last.absolute) {
            return Mapped::Same;
        }
        let (low, high) = (first.index.min(last.index), first.index.max(last.index));
        let Some((new_low, new_high)) = grid.span_by(low, high, rule) else {
            return Mapped::Lost;
        };
        if (new_low, new_high) == (low, high) {
            return Mapped::Same;
        }
        let (new_first, new_last) = if first.index <= last.index {
            (new_low, new_high)
        } else {
            (new_high, new_low)
        };
        let mut parts = Vec::new();
        if new_first != first.index {
            parts.push((first.span.clone(), spelling(new_first)));
        }
        if new_last != last.index {
            parts.push((last.span.clone(), spelling(new_last)));
        }
        Mapped::Parts(parts)
    };
    let one = |part: &Part| -> Mapped {
        if absolute_only && !part.absolute {
            return Mapped::Same;
        }
        if rule != AreaRule::Plain {
            return two(part, part);
        }
        match grid.point(part.index) {
            None => Mapped::Lost,
            Some(new) if new == part.index => Mapped::Same,
            Some(new) => Mapped::Parts(vec![(part.span.clone(), spelling(new))]),
        }
    };
    match target {
        Target::Cell { column, row } => one(if rows { row } else { column }),
        Target::Area { first, last } => {
            if rows {
                two(&first.1, &last.1)
            } else {
                two(&first.0, &last.0)
            }
        }
        Target::Rows(first, last) if rows => two(first, last),
        Target::Columns(first, last) if !rows => two(first, last),
        Target::Rows(..) | Target::Columns(..) | Target::Deleted => Mapped::Same,
    }
}

/// Whether the reference token `source`, written on the sheet `home`,
/// names the sheet that changes. A 3D span keeps its text (oracle Q27,
/// proposed) and another workbook's sheet is not ours.
fn on_changed_sheet(source: &str, home: &str, grid: &GridChange<'_>) -> bool {
    if starts_with_ignore_case(source, "#REF!") {
        return false;
    }
    match parse_prefix(source) {
        None => grid.names(home),
        Some(Prefix::Sheets {
            first, last: None, ..
        }) => grid.names(&first),
        Some(_) => false,
    }
}

/// The token `source` after the change, `None` when it is as it was.
fn grid_token(
    source: &str,
    home: &str,
    grid: &GridChange<'_>,
    lost: &mut usize,
    absolute_only: bool,
) -> Option<String> {
    if !on_changed_sheet(source, home, grid) {
        return None;
    }
    let found = target(source)?;
    match map_parts(&found, grid, AreaRule::Plain, absolute_only) {
        Mapped::Same => None,
        Mapped::Lost => {
            *lost += 1;
            Some(format!("{}#REF!", &source[..target_start(source)]))
        }
        Mapped::Parts(mut parts) => {
            let mut text = source.to_owned();
            parts.sort_by_key(|(span, _)| std::cmp::Reverse(span.start));
            for (span, spelling) in parts {
                text.replace_range(span, &spelling);
            }
            Some(text)
        }
    }
}

pub(super) fn rewrite_formula(
    formula: &str,
    home: &str,
    _order: &Order<'_>,
    change: &Change<'_>,
    absolute_only: bool,
) -> Result<Rewritten, SyntaxError> {
    let grid = change.grid().expect("a grid change");
    let tokens = tokenize(formula)?;
    let mut result = Rewritten {
        text: String::with_capacity(formula.len()),
        changed: false,
        lost: 0,
    };
    for token in &tokens {
        let source = &formula[token.span.clone()];
        let new = (token.kind == TokenKind::Reference)
            .then(|| grid_token(source, home, &grid, &mut result.lost, absolute_only))
            .flatten();
        match new {
            Some(new) => {
                result.changed = true;
                result.text.push_str(&new);
            }
            None => result.text.push_str(source),
        }
    }
    Ok(result)
}

pub(super) fn rewrite_area(
    sqref: &str,
    home: &str,
    change: &Change<'_>,
    rule: AreaRule,
) -> Result<Rewritten, SyntaxError> {
    let grid = change.grid().expect("a grid change");
    let mut result = Rewritten {
        text: String::new(),
        changed: false,
        lost: 0,
    };
    if !grid.names(home) {
        result.text = sqref.to_owned();
        return Ok(result);
    }
    let mut kept: Vec<String> = Vec::new();
    for area in sqref.split_whitespace() {
        // An area that is not an A1 area is kept as it is.
        let parsed = target_at(area, 0).filter(|(end, _)| *end == area.len());
        let Some((_, found)) = parsed else {
            kept.push(area.to_owned());
            continue;
        };
        match map_parts(&found, &grid, rule, false) {
            Mapped::Same => kept.push(area.to_owned()),
            Mapped::Lost => {
                result.changed = true;
                result.lost += 1;
            }
            Mapped::Parts(mut parts) => {
                let mut text = area.to_owned();
                parts.sort_by_key(|(span, _)| std::cmp::Reverse(span.start));
                for (span, spelling) in parts {
                    text.replace_range(span, &spelling);
                }
                result.changed = true;
                kept.push(text);
            }
        }
    }
    result.text = if result.changed {
        kept.join(" ")
    } else {
        sqref.to_owned()
    };
    Ok(result)
}

/// A reference token moved by `rows` and `columns`: relative parts move,
/// absolute ones stay; what leaves the grid is `#REF!`.
pub(super) fn shift_formula(
    formula: &str,
    rows: i64,
    columns: i64,
) -> Result<Rewritten, SyntaxError> {
    let tokens = tokenize(formula)?;
    let mut result = Rewritten {
        text: String::with_capacity(formula.len()),
        changed: false,
        lost: 0,
    };
    for token in &tokens {
        let source = &formula[token.span.clone()];
        let moved = (token.kind == TokenKind::Reference)
            .then(|| move_token(source, rows, columns))
            .flatten();
        match moved {
            Some(new) if new != source => {
                result.lost += usize::from(new.ends_with("#REF!") && !source.ends_with("#REF!"));
                result.changed = true;
                result.text.push_str(&new);
            }
            _ => result.text.push_str(source),
        }
    }
    Ok(result)
}

/// The cells of a formula's range that read the same way after a change,
/// as spans of the changed axis (old positions, both ends included).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadGroup {
    /// What each reference of the changed sheet becomes for the cells of the
    /// group, relative to the cell for a relative part, as a number for an
    /// absolute one; `None` for a reference the change loses.
    signature: Vec<Option<i64>>,
    pub spans: Vec<(u32, u32)>,
}

/// One reference of the changed sheet, cut up by part.
struct Read {
    /// `(index, absolute)` of the one or two parts on the changed axis.
    parts: Vec<(i64, bool)>,
}

fn reads_of(formula: &str, home: &str, grid: &GridChange<'_>) -> Option<Vec<Read>> {
    let tokens = tokenize(formula).ok()?;
    let rows = grid.axis == Axis::Rows;
    let mut reads = Vec::new();
    for token in &tokens {
        if token.kind != TokenKind::Reference {
            continue;
        }
        let source = &formula[token.span.clone()];
        if !on_changed_sheet(source, home, grid) {
            continue;
        }
        let Some(found) = target(source) else {
            continue;
        };
        let parts: Vec<&Part> = match &found {
            Target::Cell { column, row } => vec![if rows { row } else { column }],
            Target::Area { first, last } => {
                if rows {
                    vec![&first.1, &last.1]
                } else {
                    vec![&first.0, &last.0]
                }
            }
            Target::Rows(first, last) if rows => vec![first, last],
            Target::Columns(first, last) if !rows => vec![first, last],
            _ => continue,
        };
        reads.push(Read {
            parts: parts
                .iter()
                .map(|part| (i64::from(part.index), part.absolute))
                .collect(),
        });
    }
    Some(reads)
}

/// The cells `lo..=hi` of the changed axis (the formulas are written for the
/// cell at `base`, `(row, column)`, and read relative to the cell they sit
/// in) grouped by how the change reads for them: cells in one group keep
/// reading what they read, with one rewritten formula text; `None` when a
/// formula cannot be read. `cell_moves` says whether the cells are on the
/// changed sheet (they move and may be deleted), else they stay.
///
/// This is what a shared formula needs to stay one, and what splits a
/// conditional format or validation into several rules (as Excel does).
pub fn read_groups(
    formulas: &[&str],
    base: (u32, u32),
    home: &str,
    change: &Change<'_>,
    lo: u32,
    hi: u32,
    cell_moves: bool,
) -> Option<Vec<ReadGroup>> {
    let Some(grid) = change.grid() else {
        return Some(vec![ReadGroup {
            signature: Vec::new(),
            spans: vec![(lo, hi)],
        }]);
    };
    let base_at = i64::from(if grid.axis == Axis::Rows {
        base.0
    } else {
        base.1
    });
    let mut reads = Vec::new();
    for formula in formulas {
        reads.extend(reads_of(formula, home, &grid)?);
    }
    let (at, count) = (i64::from(grid.at), i64::from(grid.count));
    let end = at + count - 1;
    // The places where the way a cell reads can change.
    let mut cuts: Vec<i64> = vec![i64::from(lo)];
    let mut cut = |k: i64| {
        if k > i64::from(lo) && k <= i64::from(hi) {
            cuts.push(k);
        }
    };
    if cell_moves {
        cut(at);
        if !grid.insert {
            cut(end + 1);
        }
    }
    for read in &reads {
        for &(index, absolute) in &read.parts {
            if absolute {
                continue;
            }
            let shift = index - base_at;
            cut(at - shift);
            if !grid.insert {
                cut(end + 1 - shift);
            }
        }
    }
    cuts.sort_unstable();
    cuts.dedup();
    let survives = |k: i64| !(cell_moves && !grid.insert && (at..=end).contains(&k));
    let new_position = |k: i64| -> i64 {
        if !cell_moves {
            k
        } else {
            grid.point(k as u32).map_or(k, i64::from)
        }
    };
    let signature = |k: i64| -> Vec<Option<i64>> {
        let mut signature = Vec::new();
        for read in &reads {
            let resolved: Vec<i64> = read
                .parts
                .iter()
                .map(|&(index, absolute)| if absolute { index } else { index + k - base_at })
                .collect();
            let valid = resolved
                .iter()
                .all(|&x| (0..i64::from(grid.limit())).contains(&x));
            let mapped = if !valid {
                None
            } else if let [only] = resolved[..] {
                grid.point(only as u32)
                    .map(|x| (i64::from(x), i64::from(x)))
            } else {
                let (low, high) = (resolved[0].min(resolved[1]), resolved[0].max(resolved[1]));
                grid.span(low as u32, high as u32).map(|(a, b)| {
                    if resolved[0] <= resolved[1] {
                        (i64::from(a), i64::from(b))
                    } else {
                        (i64::from(b), i64::from(a))
                    }
                })
            };
            match mapped {
                None => signature.extend(read.parts.iter().map(|_| None)),
                Some((first, last)) => {
                    let values = [first, last];
                    for (n, &(_, absolute)) in read.parts.iter().enumerate() {
                        signature.push(Some(if absolute {
                            values[n]
                        } else {
                            values[n] - new_position(k)
                        }));
                    }
                }
            }
        }
        signature
    };
    let mut groups: Vec<ReadGroup> = Vec::new();
    for (n, &first) in cuts.iter().enumerate() {
        let last = cuts.get(n + 1).map_or(i64::from(hi), |next| next - 1);
        if !survives(first) {
            continue;
        }
        let signature = signature(first);
        let span = (first as u32, last as u32);
        match groups.iter_mut().find(|group| group.signature == signature) {
            Some(group) => match group.spans.last_mut() {
                Some(previous) if previous.1 + 1 == span.0 => previous.1 = span.1,
                _ => group.spans.push(span),
            },
            None => groups.push(ReadGroup {
                signature,
                spans: vec![span],
            }),
        }
    }
    Some(groups)
}

/// Whether one rewritten text still reads, in every cell of `lo..=hi` that
/// survives, what the formula read: a shared formula group stays one then.
pub fn formula_follows(
    formula: &str,
    base: (u32, u32),
    home: &str,
    change: &Change<'_>,
    lo: u32,
    hi: u32,
    cell_moves: bool,
) -> bool {
    read_groups(&[formula], base, home, change, lo, hi, cell_moves)
        .is_some_and(|groups| groups.len() <= 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spans(groups: Option<Vec<ReadGroup>>) -> Vec<Vec<(u32, u32)>> {
        groups
            .unwrap()
            .into_iter()
            .map(|group| group.spans)
            .collect()
    }

    #[test]
    fn cells_split_where_a_relative_reference_stops_moving_with_them() {
        // A4:A11 holding `$B4>$C4` and `B12>0` (Excel's Q31): rows 4..=11 are 3..=10.
        let base = (3, 0);
        let formulas = ["$B4>$C4", "B12>0"];
        let insert = Change::InsertRows {
            sheet: "S",
            at: 7,
            count: 1,
        };
        let groups = read_groups(&formulas, base, "S", &insert, 3, 10, true);
        assert_eq!(spans(groups), [vec![(3, 6)], vec![(7, 10)]]);
        // The first rule alone moves in step with its cells: one group.
        let groups = read_groups(&formulas[..1], base, "S", &insert, 3, 10, true);
        assert_eq!(spans(groups), [vec![(3, 10)]]);
        // Rows 10:12 deleted: the first cell reads a deleted row, alone.
        let delete = Change::DeleteRows {
            sheet: "S",
            at: 9,
            count: 3,
        };
        let groups = read_groups(&formulas, base, "S", &delete, 3, 10, true);
        assert_eq!(spans(groups), [vec![(3, 3)], vec![(4, 8)]]);
        // Another sheet's cells do not move: a group of one.
        let groups = read_groups(&formulas[1..], base, "Other", &insert, 3, 10, false);
        assert_eq!(spans(groups), [vec![(3, 10)]]);
    }
}
