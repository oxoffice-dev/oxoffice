//! Inserting and deleting rows and columns: the rules of piece 5 of #724.
//! Until they are written, a grid change is refused here, never applied by
//! half.

use super::{Change, Order, Rewritten};
use crate::SyntaxError;

pub(super) fn is_grid_change(change: &Change<'_>) -> bool {
    matches!(
        change,
        Change::InsertRows { .. }
            | Change::DeleteRows { .. }
            | Change::InsertColumns { .. }
            | Change::DeleteColumns { .. }
    )
}

fn not_yet(text: &str) -> SyntaxError {
    SyntaxError::new(
        text,
        0,
        "inserting and deleting rows and columns is not built yet",
    )
}

pub(super) fn rewrite_formula(
    formula: &str,
    _home: &str,
    _order: &Order<'_>,
    _change: &Change<'_>,
) -> Result<Rewritten, SyntaxError> {
    Err(not_yet(formula))
}

pub(super) fn rewrite_area(
    sqref: &str,
    _home: &str,
    _change: &Change<'_>,
) -> Result<Rewritten, SyntaxError> {
    Err(not_yet(sqref))
}
