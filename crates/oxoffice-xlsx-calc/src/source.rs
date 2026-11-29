//! What the evaluator reads of a workbook: the facade implements [`Source`]
//! over its staged sheets, a test over a map.

use std::sync::Arc;

pub use oxoffice_numfmt::DateSystem;
pub use oxoffice_xlsx_formula::Rect as Area;

use crate::Value;

/// A cell: its sheet (the position in tab order), 0-based row and column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CellAddress {
    pub sheet: u32,
    pub row: u32,
    pub column: u32,
}

impl CellAddress {
    pub fn new(sheet: usize, row: u32, column: u32) -> Self {
        CellAddress {
            sheet: sheet as u32,
            row,
            column,
        }
    }
}

/// How a cell holds its formula.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormulaKind {
    Plain,
    /// A member or the master of a shared group: `text` is the master's.
    Shared {
        master: CellAddress,
    },
    /// An array formula over a fixed range.
    Array {
        range: Area,
    },
    /// A dynamic array formula and the range it spilled over when saved.
    Dynamic {
        range: Option<Area>,
    },
    DataTable,
}

/// A formula as the file holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormulaSource {
    /// The stored text, without `=`.
    pub text: Arc<str>,
    pub kind: FormulaKind,
}

/// Whose names a name is looked up in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameScope<'a> {
    /// In a formula on this sheet: its own names first, then the workbook's.
    Cell(usize),
    /// Written after a sheet (`Data!Sales`): that sheet's own names.
    Sheet(&'a str),
    /// The workbook's names.
    Workbook,
}

/// A defined name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefinedName {
    /// What it refers to, as stored.
    pub formula: String,
}

/// The ranges of a table, on its sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableInfo {
    pub sheet: usize,
    pub header: Option<Area>,
    pub data: Area,
    pub totals: Option<Area>,
    /// The column names, left to right: the column `i` is at
    /// `data.first_column + i`.
    pub columns: Vec<String>,
}

/// Whether a row shows, and if not what hides it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hiding {
    Shown,
    /// Hidden by hand.
    Manual,
    /// Left out by an autofilter.
    Filter,
}

/// The workbook an evaluator reads, never changed by a calculation: the
/// results come back as an [`crate::Outcome`].
pub trait Source {
    /// The sheet names, in tab order (what decides 3D membership).
    fn sheet_names(&self) -> &[String];
    /// The cells the sheet stores in `area`, row-major, with their value (for
    /// a formula, the cached one; an empty cell with a formula or a style
    /// may be reported with [`Value::Empty`]).
    fn cells(&self, sheet: usize, area: Area, f: &mut dyn FnMut(CellAddress, &Value));
    /// Every cell that holds a formula, in any order.
    fn formulas(&self, f: &mut dyn FnMut(CellAddress, FormulaSource));
    /// The formula of one cell.
    fn formula(&self, at: CellAddress) -> Option<FormulaSource>;
    fn name(&self, scope: NameScope<'_>, name: &str) -> Option<DefinedName>;
    fn table(&self, name: &str) -> Option<TableInfo>;
    /// The table whose cells (header and totals rows included) hold this
    /// cell: what a reference written without a table name (`[Qty]`) means.
    fn table_at(&self, _sheet: usize, _row: u32, _column: u32) -> Option<TableInfo> {
        None
    }
    fn date_system(&self) -> DateSystem;
    /// Whether the row is hidden and why, `None` when the source does not
    /// know: `SUBTOTAL` leaves out the filtered rows, and from 101 on every
    /// hidden row; it keeps its old value when it cannot tell.
    fn row_hidden(&self, _sheet: usize, _row: u32) -> Option<Hiding> {
        None
    }
    /// Whether a merged range meets `area` (a spill cannot).
    fn merged(&self, _sheet: usize, _area: Area) -> bool {
        false
    }
    /// Whether the sheet is protected: its cells' protection may hide their
    /// formulas, which `FORMULATEXT` does not show. A source that cannot tell
    /// says no.
    fn protected(&self, _sheet: usize) -> bool {
        false
    }
}
