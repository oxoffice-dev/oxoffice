//! The autofilter of a sheet or of a table (piece 10a of #724): read with
//! its criteria, written for `Values`, `Custom` and `Blanks`, and applied
//! by hiding the body rows that do not match.
//!
//! `xml` reads and writes a `filterColumn`; `eval` tests a cell against a
//! criterion (the matcher of `COUNTIF` does the comparisons); `ops` holds
//! the calls of a sheet.

mod eval;
mod ops;
mod xml;

use oxoffice_xlsx_oxml::CellRange;

use crate::Value;

/// What a filter call is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target<'a> {
    /// A range: for the sort of piece 10b, a filter has none of its own.
    Range(&'a str),
    /// The sheet's autofilter.
    Sheet,
    /// The autofilter of the table of that name.
    Table(&'a str),
}

/// A column of a filter: its letter, or the text of its header cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Col<'a> {
    Letter(&'a str),
    /// The displayed text of a header cell, case does not matter; it must
    /// be in one column only.
    Header(&'a str),
}

/// How a comparison of a custom filter tests a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterOperator {
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    BeginsWith,
    EndsWith,
    Contains,
    NotContains,
}

/// One test of a custom filter.
#[derive(Clone, Debug, PartialEq)]
pub struct Comparison {
    pub operator: FilterOperator,
    /// A number or a text.
    pub operand: Value,
}

/// How the two comparisons of a custom filter combine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    And,
    Or,
}

/// What a column of a filter keeps.
#[derive(Clone, Debug, PartialEq)]
pub enum Criterion {
    /// The items of the dropdown that are checked: a cell is kept when its
    /// displayed text (ignoring case) is one of the texts, its number one
    /// of the numbers (a date by its day), or it is blank and `blanks`.
    Values { values: Vec<Value>, blanks: bool },
    /// One or two comparisons.
    Custom {
        first: Comparison,
        second: Option<(Join, Comparison)>,
    },
    /// Only the empty cells (and the empty texts).
    Blanks,
    /// Everything but the empty cells.
    NonBlanks,
    /// A filter this version reads and keeps, and does not write or apply:
    /// `top10`, `dynamicFilter` (averages, dates), `colorFilter`,
    /// `iconFilter`, `dateGroupItem` (above the day).
    Other { kind: String },
}

/// A column that has a criterion.
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnFilter {
    /// The 0-based column of the sheet.
    pub column: u32,
    /// The displayed text of its header cell, when there is one.
    pub header: Option<String>,
    pub criterion: Criterion,
}

/// An autofilter: the range (the first row is the header), the criteria
/// of its columns in column order, and its sort.
#[derive(Clone, Debug, PartialEq)]
pub struct AutoFilter {
    pub range: CellRange,
    pub columns: Vec<ColumnFilter>,
    /// The last sort of its rows (`sortState`), when the filter remembers
    /// one: see [`crate::WorksheetMut::sort`].
    pub sort: Option<crate::SortState>,
}

/// The body rows after a filter call, shown and hidden (for any reason).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FilterOutcome {
    pub shown: u32,
    pub hidden: u32,
}

/// How the workbook counts dates, as the formatting crate names it.
fn system_of(workbook: &crate::Workbook) -> oxoffice_numfmt::DateSystem {
    match workbook.date_system() {
        crate::DateSystem::Date1904 => oxoffice_numfmt::DateSystem::Date1904,
        crate::DateSystem::Date1900 => oxoffice_numfmt::DateSystem::Date1900,
    }
}
