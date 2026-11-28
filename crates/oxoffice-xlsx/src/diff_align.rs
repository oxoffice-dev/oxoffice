//! The rows two versions of a sheet share, when rows were inserted or deleted
//! between them (`diff --align`, piece 5 of #724).
//!
//! Rows are aligned by a longest common subsequence over a hash of each
//! row's constants and its formulas without their row numbers, after the
//! rows the versions share at the start and at the end are set aside, so
//! that a few inserted rows cost a few comparisons whatever the sheet's
//! size. Between two shared rows, the rows of one version and those of the
//! other are paired in order (an edited row is a row that changed, not a
//! row removed and a row inserted); those left over are inserted or removed.
//! The result is also a list of the insertions and deletions in the order a
//! reader would make them, which rewrites the old formulas into the new
//! rows.

use std::collections::BTreeMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use oxoffice_xlsx_formula::{TokenKind, tokenize};
use oxoffice_xlsx_oxml::CellRef;

use crate::{Cell, Value};

/// The most cells of the table a longest common subsequence fills; a gap
/// that needs more is paired in order.
const MAX_TABLE: usize = 4_000_000;

/// An insertion or a deletion of rows, in the coordinates of the sheet as
/// the changes before it left it: `(insert, first row, count)`, 0-based.
pub(crate) type RowOp = (bool, u32, u32);

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Alignment {
    /// For each row of the old sheet, the row of the new sheet it is, `None`
    /// when it was deleted.
    pub(crate) to_new: Vec<Option<u32>>,
    /// Whether each row of the new sheet was inserted.
    pub(crate) inserted_rows: Vec<bool>,
    /// The runs of inserted rows, `(first, count)` in the new sheet.
    pub(crate) inserted: Vec<(u32, u32)>,
    /// The runs of deleted rows, `(first, count)` in the old sheet.
    pub(crate) removed: Vec<(u32, u32)>,
    pub(crate) ops: Vec<RowOp>,
}

impl Alignment {
    /// The identity: nothing inserted, nothing deleted.
    pub(crate) fn none(rows: usize) -> Self {
        Alignment {
            to_new: (0..rows as u32).map(Some).collect(),
            inserted_rows: vec![false; rows],
            ..Alignment::default()
        }
    }

    pub(crate) fn new_row(&self, old: u32) -> Option<u32> {
        match self.to_new.get(old as usize) {
            Some(new) => *new,
            // A row past the ones listed keeps its distance from the end.
            None => {
                let shift = self
                    .to_new
                    .last()
                    .copied()
                    .flatten()
                    .map_or(0, |new| i64::from(new) - (self.to_new.len() as i64 - 1));
                u32::try_from(i64::from(old) + shift).ok()
            }
        }
    }

    pub(crate) fn row_was_inserted(&self, new: u32) -> bool {
        self.inserted_rows
            .get(new as usize)
            .copied()
            .unwrap_or(false)
    }
}

fn number_text(number: f64) -> String {
    format!("{:.14e}", number + 0.0)
}

/// A formula without the row numbers of its references: rows inserted above
/// or below it change them, and a formula that follows the rows is the same
/// formula. Whether it still reads the same cells is compared once rows are
/// paired, with the old formula read with the rows moved.
fn shape(formula: &str) -> String {
    let Ok(tokens) = tokenize(formula) else {
        return formula.to_owned();
    };
    let mut shape = String::with_capacity(formula.len());
    for token in tokens {
        let text = &formula[token.span.clone()];
        if token.kind == TokenKind::Reference {
            shape.extend(text.chars().filter(|c| !c.is_ascii_digit()));
        } else {
            shape.push_str(text);
        }
    }
    shape
}

/// A hash of what a row holds: its values and its formulas as offsets.
fn row_hashes(cells: &BTreeMap<CellRef, Cell>, rows: usize) -> Vec<u64> {
    let mut hashers: Vec<Option<DefaultHasher>> = (0..rows).map(|_| None).collect();
    for (at, cell) in cells {
        let empty = matches!(cell.value, Value::Empty) && cell.formula.is_none();
        if empty || at.row as usize >= rows {
            continue;
        }
        let hasher = hashers[at.row as usize].get_or_insert_with(DefaultHasher::new);
        at.column.hash(hasher);
        match &cell.formula {
            // A formula is what it says: its cached value follows what it
            // reads, which an edit elsewhere in the sheet changes.
            Some(formula) => (5u8, shape(formula)).hash(hasher),
            None => match &cell.value {
                Value::Empty => 0u8.hash(hasher),
                Value::Number(number) => (1u8, number_text(*number)).hash(hasher),
                Value::Text(text) => (2u8, text).hash(hasher),
                Value::Boolean(boolean) => (3u8, boolean).hash(hasher),
                Value::Error(error) => (4u8, error.code()).hash(hasher),
            },
        }
    }
    hashers
        .into_iter()
        .map(|hasher| hasher.map_or(0, |hasher| hasher.finish().max(1)))
        .collect()
}

/// A step of the alignment, in the order of the sheets.
enum Step {
    /// The row `old` is the row `new`, as it was or edited.
    Same(usize, usize),
    Removed(usize),
    Inserted(usize),
}

/// The longest common subsequence of `a` and `b`, as the pairs of indexes.
fn common(a: &[u64], b: &[u64]) -> Vec<(usize, usize)> {
    if a.is_empty() || b.is_empty() || a.len().saturating_mul(b.len()) > MAX_TABLE {
        return Vec::new();
    }
    let width = b.len() + 1;
    let mut table = vec![0u32; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            table[i * width + j] = if a[i] == b[j] {
                table[(i + 1) * width + j + 1] + 1
            } else {
                table[(i + 1) * width + j].max(table[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut pairs = Vec::new();
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            pairs.push((i, j));
            i += 1;
            j += 1;
        } else if table[(i + 1) * width + j] >= table[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    pairs
}

/// The rows of `before` and `after` aligned, `rows_before` and `rows_after`
/// rows long.
pub(crate) fn align(
    before: &BTreeMap<CellRef, Cell>,
    after: &BTreeMap<CellRef, Cell>,
    rows_before: usize,
    rows_after: usize,
) -> Alignment {
    align_hashes(
        &row_hashes(before, rows_before),
        &row_hashes(after, rows_after),
    )
}

/// The rows of two sheets aligned, by the hash of each row.
fn align_hashes(a: &[u64], b: &[u64]) -> Alignment {
    let (rows_before, rows_after) = (a.len(), b.len());
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (middle_a, middle_b) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    let mut steps: Vec<Step> = (0..prefix).map(|row| Step::Same(row, row)).collect();
    // Between the rows the versions share, rows are paired in order.
    let gap = |from_a: usize, to_a: usize, from_b: usize, to_b: usize, steps: &mut Vec<Step>| {
        let (old, new) = (to_a - from_a, to_b - from_b);
        for k in 0..old.min(new) {
            steps.push(Step::Same(prefix + from_a + k, prefix + from_b + k));
        }
        for k in old.min(new)..old {
            steps.push(Step::Removed(prefix + from_a + k));
        }
        for k in old.min(new)..new {
            steps.push(Step::Inserted(prefix + from_b + k));
        }
    };
    let (mut at_a, mut at_b) = (0, 0);
    for (i, j) in common(middle_a, middle_b) {
        gap(at_a, i, at_b, j, &mut steps);
        steps.push(Step::Same(prefix + i, prefix + j));
        (at_a, at_b) = (i + 1, j + 1);
    }
    gap(at_a, middle_a.len(), at_b, middle_b.len(), &mut steps);
    for k in 0..suffix {
        steps.push(Step::Same(a.len() - suffix + k, b.len() - suffix + k));
    }

    let mut alignment = Alignment {
        to_new: vec![None; rows_before],
        inserted_rows: vec![false; rows_after],
        ..Alignment::default()
    };
    let mut cursor = 0u32;
    let mut shift = 0i64;
    // Rows added or dropped after the last row the versions share move
    // nothing: their cells are added or removed, not their rows.
    let last_shared = steps
        .iter()
        .rposition(|step| matches!(step, Step::Same(..)));
    for (at, step) in steps.iter().enumerate() {
        if last_shared.is_none_or(|last| at > last) {
            if let Step::Removed(old) = *step {
                alignment.to_new[old] = u32::try_from(old as i64 + shift).ok();
            }
            continue;
        }
        match *step {
            Step::Same(old, new) => {
                alignment.to_new[old] = Some(new as u32);
                cursor += 1;
            }
            Step::Removed(old) => {
                match alignment.removed.last_mut() {
                    Some((first, count)) if *first + *count == old as u32 => *count += 1,
                    _ => alignment.removed.push((old as u32, 1)),
                }
                match alignment.ops.last_mut() {
                    Some((false, at, count)) if *at == cursor => *count += 1,
                    _ => alignment.ops.push((false, cursor, 1)),
                }
                shift -= 1;
            }
            Step::Inserted(new) => {
                alignment.inserted_rows[new] = true;
                match alignment.inserted.last_mut() {
                    Some((first, count)) if *first + *count == new as u32 => *count += 1,
                    _ => alignment.inserted.push((new as u32, 1)),
                }
                match alignment.ops.last_mut() {
                    Some((true, at, count)) if *at + *count == cursor => *count += 1,
                    _ => alignment.ops.push((true, cursor, 1)),
                }
                cursor += 1;
                shift += 1;
            }
        }
    }
    alignment
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hash for each text; an empty one is an empty row.
    fn hashes(values: &[&str]) -> Vec<u64> {
        values
            .iter()
            .map(|text| {
                if text.is_empty() {
                    return 0;
                }
                let mut hasher = DefaultHasher::new();
                text.hash(&mut hasher);
                hasher.finish().max(1)
            })
            .collect()
    }

    #[test]
    fn rows_are_matched_and_the_rest_is_inserted_deleted_or_edited() {
        let case = |before: &[&str], after: &[&str]| {
            let found = align_hashes(&hashes(before), &hashes(after));
            (found.inserted, found.removed, found.ops)
        };
        // Two rows inserted in the middle.
        assert_eq!(
            case(&["a", "b", "c", "d"], &["a", "b", "x", "y", "c", "d"]),
            (vec![(2, 2)], vec![], vec![(true, 2, 2)])
        );
        // A row deleted, one inserted further down: the cursor follows the sheet.
        assert_eq!(
            case(&["a", "b", "c", "d", "e"], &["a", "c", "d", "x", "e"]),
            (
                vec![(3, 1)],
                vec![(1, 1)],
                vec![(false, 1, 1), (true, 3, 1)]
            )
        );
        // A row edited in place is neither.
        assert_eq!(
            case(&["a", "b", "c"], &["a", "B", "c"]),
            (vec![], vec![], vec![])
        );
        // Rows added or dropped at the end move nothing.
        assert_eq!(
            case(&["a", "b"], &["a", "b", "c", "d"]),
            (vec![], vec![], vec![])
        );
        assert_eq!(case(&["a", "b", "c"], &["a"]), (vec![], vec![], vec![]));
        // An edit and an insertion in one gap: the first rows pair, the last is new.
        assert_eq!(
            case(&["a", "b", "c"], &["a", "B", "y", "c"]),
            (vec![(2, 1)], vec![], vec![(true, 2, 1)])
        );
    }
}
