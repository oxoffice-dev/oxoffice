//! The order of the key values: the comparer of the `SORT` function.

use std::cmp::Ordering;

use oxoffice_xlsx_calc::{self as calc, sort_order};

use crate::recalc::from_cell;

/// The values of the key columns of a block, row by row, and how each key
/// orders.
pub(super) struct Keys {
    /// One column of values per key, a value per body row.
    pub(super) values: Vec<Vec<calc::Value>>,
    pub(super) descending: Vec<bool>,
    pub(super) case_sensitive: bool,
}

impl Keys {
    pub(super) fn compare(&self, a: usize, b: usize) -> Ordering {
        self.values
            .iter()
            .zip(&self.descending)
            .map(|(values, descending)| {
                sort_order(&values[a], &values[b], *descending, self.case_sensitive)
            })
            .find(|order| order.is_ne())
            .unwrap_or(Ordering::Equal)
    }

    /// The order of `lines` (indices of the body rows), stable.
    pub(super) fn order(&self, lines: &[usize]) -> Vec<usize> {
        let mut sorted = lines.to_vec();
        sorted.sort_by(|a, b| self.compare(*a, *b));
        sorted
    }
}

pub(super) fn value_of(value: &crate::Value) -> calc::Value {
    from_cell(value)
}
