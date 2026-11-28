//! Sorting a range, a sheet's filter or a table (piece 10b of #724): the
//! rows of the block are permuted by one or more keys, as Excel orders them,
//! stable; the cells move (formulas as if copied), the rows keep their
//! height, visibility and outline, and a `sortState` says what was done.
//!
//! `block` finds the rows and columns a call sorts and refuses what cannot
//! be sorted; `order` orders the key values; `apply` moves the cells and
//! everything that belongs to them (hyperlinks, notes, threads) and writes
//! the `sortState`.

mod apply;
mod block;
mod order;
mod state;

use oxoffice_xlsx_oxml::CellRange;

pub(crate) use state::read_sort_state;

/// A column to sort by: its letter, or the text of its header cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColumnKey {
    /// `"C"`: a column inside the block.
    Letter(String),
    /// The displayed text of a header cell (case does not matter, the text
    /// must be in one column only).
    Header(String),
}

/// One key of a sort.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SortKey {
    pub column: ColumnKey,
    pub descending: bool,
}

/// What a sort does: its keys (1 to 64, the first is the main one), whether
/// the first row of a range is a header, and whether case counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SortSpec {
    pub keys: Vec<SortKey>,
    /// The first row of the range is a header and does not move. A sheet's
    /// filter and a table always have one (`false` is refused for them).
    pub header: bool,
    /// Texts equal but for case put the lower case first.
    pub case_sensitive: bool,
}

/// What a sort did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortOutcome {
    /// The rows that changed place.
    pub moved: u32,
    /// The rows that were sorted (the body of the block).
    pub rows: u32,
}

/// The sort a filter or a table remembers (`sortState`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SortState {
    /// The rows sorted, header excluded.
    pub range: CellRange,
    /// The keys, the main one first.
    pub conditions: Vec<SortCondition>,
    pub case_sensitive: bool,
}

/// A key of a [`SortState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortCondition {
    /// The 0-based column of the sheet.
    pub column: u32,
    pub descending: bool,
}

/// The most keys a sort has, as in Excel.
pub(crate) const MAX_KEYS: usize = 64;
