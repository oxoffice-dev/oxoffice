//! One reference-rewrite module: what a formula becomes when a sheet, a
//! table or a name changes, at the token level, so that a reference the
//! change leaves alone keeps its spelling.
//!
//! [`rewrite`] takes a formula as stored (without its `=`), the sheet it
//! sits on (`home`), the sheets in tab order (for 3D references) and a
//! [`Change`]. [`rewrite_area`] does the same for a `sqref` or a `ref`.
//! Every part that holds a reference goes through here: cell formulas,
//! names, conditional format and validation formulas, table formulas,
//! chart references, and, for rows and columns, areas.
//!
//! Where a rule lives:
//!
//! - `sheets`: renaming and removing a sheet (3D spans included);
//! - `tables`: renaming and removing a table, renaming and dropping one of
//!   its columns;
//! - `names`: renaming a defined name;
//! - `grid`: inserting and deleting rows and columns, and the shift of
//!   relative references (`move_references` is its thin case).
//!
//! ```
//! use oxoffice_xlsx_formula::{Change, Order, rewrite};
//!
//! let order = Order(&["Data", "Other"]);
//! let renamed = rewrite(
//!     "SUM(Other!A1:B2)+A1",
//!     "Data",
//!     &order,
//!     &Change::RenameSheet { from: "Other", to: "Q1 data" },
//! )?;
//! assert_eq!(renamed.text, "SUM('Q1 data'!A1:B2)+A1");
//! let removed = rewrite("Other!A1", "Data", &order, &Change::RemoveSheet { name: "Other" })?;
//! assert_eq!((removed.text.as_str(), removed.lost), ("#REF!", 1));
//! # Ok::<(), oxoffice_xlsx_formula::SyntaxError>(())
//! ```

mod grid;
mod names;
mod prefix;
mod sheets;
mod tables;

use crate::SyntaxError;
use crate::lexer::{TokenKind, tokenize};

pub use grid::{AreaRule, Axis, GridChange, ReadGroup, formula_follows, read_groups};
pub use prefix::{needs_quotes, quote_sheet_name, sheet_names, sheet_spans, unquoted_sheet};
pub use tables::{TableShape, column_reference};

/// What changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Change<'a> {
    RenameSheet {
        from: &'a str,
        to: &'a str,
    },
    RemoveSheet {
        name: &'a str,
    },
    /// The sheet `name` is moved to the 0-based position `to` it has once
    /// moved; the [`Order`] is the one from before. Only a 3D span with the
    /// sheet at one end can change.
    MoveSheet {
        name: &'a str,
        to: usize,
    },
    /// Rows `at..at + count` (0-based) of `sheet` are inserted, or deleted.
    InsertRows {
        sheet: &'a str,
        at: u32,
        count: u32,
    },
    DeleteRows {
        sheet: &'a str,
        at: u32,
        count: u32,
    },
    InsertColumns {
        sheet: &'a str,
        at: u32,
        count: u32,
    },
    DeleteColumns {
        sheet: &'a str,
        at: u32,
        count: u32,
    },
    RenameTable {
        from: &'a str,
        to: &'a str,
    },
    RenameTableColumn {
        table: &'a str,
        from: &'a str,
        to: &'a str,
    },
    RemoveTable {
        name: &'a str,
    },
    DeleteTableColumn {
        table: &'a str,
        column: &'a str,
    },
    /// The totals row of a table is deleted: references to it are `#REF!`.
    RemoveTableTotals {
        table: &'a str,
    },
    /// The table is converted to a range (Convert to Range): its structured
    /// references read the cells they named.
    TableToRange(&'a TableShape<'a>),
    /// Every relative reference moves `rows` down and `columns` to the right
    /// (negative: up, to the left), the way the members of a shared formula
    /// read their master's, and a conditional format or a validation reads
    /// its formula in each cell of its range. Absolute parts stay; what
    /// leaves the grid is `#REF!`.
    MoveRelative {
        rows: i64,
        columns: i64,
    },
    /// A defined name is renamed; `scope` is the sheet it belongs to, `None`
    /// for a workbook name.
    RenameName {
        from: &'a str,
        to: &'a str,
        scope: Option<&'a str>,
    },
}

/// The sheets of the workbook in tab order, before the change: what a 3D
/// reference (`Jan:Dec!B2`) spans.
#[derive(Clone, Copy, Debug)]
pub struct Order<'a>(pub &'a [&'a str]);

impl Order<'_> {
    /// The position of the sheet `name`, compared in any case as Excel does.
    pub fn position(&self, name: &str) -> Option<usize> {
        let lower = name.to_lowercase();
        self.0
            .iter()
            .position(|sheet| sheet.to_lowercase() == lower)
    }
}

/// A formula after a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rewritten {
    pub text: String,
    /// Whether the text differs from the formula given.
    pub changed: bool,
    /// How many references became `#REF!`.
    pub lost: usize,
}

/// The formula `formula`, written on the sheet `home`, after `change`. A
/// reference the change does not touch keeps its spelling.
pub fn rewrite(
    formula: &str,
    home: &str,
    order: &Order<'_>,
    change: &Change<'_>,
) -> Result<Rewritten, SyntaxError> {
    if grid::is_grid_change(change) {
        return grid::rewrite_formula(formula, home, order, change, false);
    }
    if let Change::MoveRelative { rows, columns } = *change {
        return grid::shift_formula(formula, rows, columns);
    }
    let tokens = tokenize(formula)?;
    let mut text = String::with_capacity(formula.len());
    let mut result = Rewritten {
        text: String::new(),
        changed: false,
        lost: 0,
    };
    for token in &tokens {
        let source = &formula[token.span.clone()];
        let replaced = match token.kind {
            TokenKind::Reference | TokenKind::Name | TokenKind::StructuredReference => {
                rewrite_token(source, token.kind, home, order, change, &mut result.lost)
            }
            _ => None,
        };
        match replaced {
            Some(new) => {
                result.changed |= new != source;
                text.push_str(&new);
            }
            None => text.push_str(source),
        }
    }
    result.text = text;
    Ok(result)
}

fn same_name(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

/// [`rewrite`] for a defined name: a name's relative references are offsets
/// from the cell that uses it (oracle Q32: Excel leaves them as they are
/// when rows or columns change), so only its absolute parts follow an
/// insertion or a deletion. Any other change is [`rewrite`]'s.
pub fn rewrite_name(
    formula: &str,
    home: &str,
    order: &Order<'_>,
    change: &Change<'_>,
) -> Result<Rewritten, SyntaxError> {
    if grid::is_grid_change(change) {
        return grid::rewrite_formula(formula, home, order, change, true);
    }
    rewrite(formula, home, order, change)
}

fn rewrite_token(
    source: &str,
    kind: TokenKind,
    home: &str,
    order: &Order<'_>,
    change: &Change<'_>,
    lost: &mut usize,
) -> Option<String> {
    match *change {
        Change::RenameSheet { from, to } => sheets::rename(source, from, to),
        Change::RemoveSheet { name } => sheets::remove(source, kind, name, order, lost),
        Change::MoveSheet { name, to } => {
            (kind == TokenKind::Reference).then(|| sheets::move_sheet(source, name, to, order))?
        }
        Change::RenameTable { from, to } => match kind {
            TokenKind::StructuredReference => tables::rename(source, from, to),
            TokenKind::Name => same_name(source, from).then(|| to.to_owned()),
            _ => None,
        },
        Change::RemoveTable { name } => match kind {
            TokenKind::StructuredReference => tables::remove(source, name, lost),
            TokenKind::Name if same_name(source, name) => {
                *lost += 1;
                Some("#REF!".to_owned())
            }
            _ => None,
        },
        Change::TableToRange(shape) => match kind {
            TokenKind::StructuredReference => tables::to_range(source, false, home, shape, lost),
            TokenKind::Name => tables::to_range(source, true, home, shape, lost),
            _ => None,
        },
        Change::RenameTableColumn { table, from, to } => {
            (kind == TokenKind::StructuredReference)
                .then(|| tables::rename_column(source, table, from, to))?
        }
        Change::RemoveTableTotals { table } => (kind == TokenKind::StructuredReference)
            .then(|| tables::remove_totals(source, table, lost))?,
        Change::DeleteTableColumn { table, column } => (kind == TokenKind::StructuredReference)
            .then(|| tables::delete_column(source, table, column, lost))?,
        Change::RenameName { from, to, scope } => {
            (kind == TokenKind::Name).then(|| names::rename(source, home, from, to, scope))?
        }
        _ => None,
    }
}

/// A `sqref` or `ref` (areas separated by spaces) on the sheet `home` after
/// `change`. A sheet or table change leaves an area as it is, an area has no
/// sheet name; the rules of rows and columns are in `grid`. An empty text
/// means every area went (`lost` counts them).
pub fn rewrite_area(
    sqref: &str,
    home: &str,
    change: &Change<'_>,
) -> Result<Rewritten, SyntaxError> {
    rewrite_area_by(sqref, home, change, AreaRule::Plain)
}

/// [`rewrite_area`] with the way an insertion at an edge is read: see
/// [`AreaRule`].
pub fn rewrite_area_by(
    sqref: &str,
    home: &str,
    change: &Change<'_>,
    rule: AreaRule,
) -> Result<Rewritten, SyntaxError> {
    if grid::is_grid_change(change) {
        return grid::rewrite_area(sqref, home, change, rule);
    }
    Ok(Rewritten {
        text: sqref.to_owned(),
        changed: false,
        lost: 0,
    })
}
