//! The areas of a `sqref`: cells, ranges, whole columns and rows, written
//! as Excel writes them and compared as sets.

use oxoffice_xlsx_oxml::CellRef;
use oxoffice_xlsx_oxml::reference::column_letters;

use crate::cell::Reference;
use crate::{Error, Result};

/// The areas of a `sqref`, in the order written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Areas(Vec<Reference>);

impl Areas {
    /// `B2`, `B2:B10`, `B:B`, `2:5` and several of them separated by spaces
    /// (a `$` is allowed and dropped).
    pub(crate) fn parse(text: &str) -> Result<Self> {
        let areas: Vec<Reference> = text
            .split_whitespace()
            .map(Reference::parse)
            .collect::<Result<_>>()?;
        if areas.is_empty() {
            return Err(Error::InvalidReference {
                reference: text.to_owned(),
            });
        }
        Ok(Areas(areas))
    }

    /// The areas, each written as Excel writes it, one space apart.
    pub(crate) fn text(&self) -> String {
        self.0
            .iter()
            .map(|area| match *area {
                Reference::Cell(cell) => cell.to_string(),
                Reference::Range(range) => range.to_string(),
                Reference::Columns(first, last) => {
                    format!("{}:{}", column_letters(first), column_letters(last))
                }
                Reference::Rows(first, last) => format!("{}:{}", first + 1, last + 1),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The areas as a set: sorted, each written as Excel writes it.
    fn key(&self) -> Vec<String> {
        let mut keys: Vec<String> = Areas(self.0.clone())
            .text()
            .split(' ')
            .map(str::to_owned)
            .collect();
        keys.sort();
        keys.dedup();
        keys
    }

    pub(crate) fn same_set(&self, other: &Areas) -> bool {
        self.key() == other.key()
    }

    fn bounds(area: &Reference) -> (u32, u32, u32, u32) {
        match *area {
            Reference::Cell(cell) => (cell.row, cell.row, cell.column, cell.column),
            Reference::Range(range) => (
                range.first.row,
                range.last.row,
                range.first.column,
                range.last.column,
            ),
            Reference::Columns(first, last) => (0, u32::MAX, first, last),
            Reference::Rows(first, last) => (first, last, 0, u32::MAX),
        }
    }

    pub(crate) fn overlaps(&self, other: &Areas) -> bool {
        self.0.iter().any(|a| {
            let (ar0, ar1, ac0, ac1) = Areas::bounds(a);
            other.0.iter().any(|b| {
                let (br0, br1, bc0, bc1) = Areas::bounds(b);
                ar0 <= br1 && br0 <= ar1 && ac0 <= bc1 && bc0 <= ac1
            })
        })
    }

    /// The top-left cell of all the areas together (the smallest row, the
    /// smallest column, a cell of no area when they do not line up): what a
    /// relative reference of a rule's formula is relative to, as Excel reads
    /// it whatever the order of the areas.
    pub(crate) fn anchor(&self) -> CellRef {
        let (row, column) = self
            .0
            .iter()
            .fold((u32::MAX, u32::MAX), |(row, column), area| {
                let (r0, _, c0, _) = Areas::bounds(area);
                (row.min(r0), column.min(c0))
            });
        CellRef::new(row, column)
    }
}
