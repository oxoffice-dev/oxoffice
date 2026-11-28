//! What the facade hands the layout: plain data, one `SheetInput` for each
//! sheet it prints, holding only the cells of the printed ranges.

use std::sync::Arc;

use oxoffice_xlsx_oxml::CellRange;
use oxoffice_xlsx_oxml::page_setup::PageSetup;
use oxoffice_xlsx_oxml::resolved_style::ResolvedStyle;

/// What kind of sheet is printed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SheetKind {
    #[default]
    Worksheet,
    Chartsheet,
}

/// What a cell holds, which decides the alignment `general` takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ValueKind {
    #[default]
    Empty,
    Number,
    Text,
    Boolean,
    Error,
}

/// A cell the sheet writes: its displayed text and its resolved style.
#[derive(Clone, Debug, Default)]
pub struct CellInput {
    /// 0-based.
    pub row: u32,
    pub column: u32,
    /// The text Excel displays for the value, in a column wide enough.
    pub text: String,
    pub kind: ValueKind,
    pub style: Arc<ResolvedStyle>,
    /// The cached value of a formula that may be out of date.
    pub stale: bool,
}

/// A `col` record: a span of columns (0-based, both ends included).
#[derive(Clone, Debug, Default)]
pub struct ColumnRecord {
    pub first: u32,
    pub last: u32,
    /// The stored `width`, in characters with the padding.
    pub width: Option<f64>,
    pub hidden: bool,
    pub style: Option<Arc<ResolvedStyle>>,
}

/// A `row` record that says something about the row's size or style.
#[derive(Clone, Debug, Default)]
pub struct RowRecord {
    pub row: u32,
    /// `ht`, in points.
    pub height: Option<f64>,
    pub custom_height: bool,
    pub hidden: bool,
    /// The row's style when it has `customFormat`.
    pub style: Option<Arc<ResolvedStyle>>,
}

/// `sheetFormatPr`.
#[derive(Clone, Debug, Default)]
pub struct SheetFormat {
    pub default_column_width: Option<f64>,
    pub base_column_width: Option<u32>,
    pub default_row_height: Option<f64>,
    /// Rows the sheet does not list are hidden.
    pub zero_height: bool,
}

/// A sheet to print.
#[derive(Clone, Debug, Default)]
pub struct SheetInput {
    pub name: String,
    pub kind: SheetKind,
    pub page_setup: PageSetup,
    pub format: SheetFormat,
    pub columns: Vec<ColumnRecord>,
    /// Sorted by row.
    pub rows: Vec<RowRecord>,
    /// The cells of the printed ranges, sorted by row then column.
    pub cells: Vec<CellInput>,
    pub merges: Vec<CellRange>,
    /// The printed ranges when the sheet names a print area, else empty (the
    /// used range). A range to the last row or column is cut at the used
    /// extent.
    pub print_ranges: Vec<CellRange>,
}

/// The workbook, as far as the layout reads it.
#[derive(Clone, Debug, Default)]
pub struct WorkbookInput {
    /// The printed sheets in workbook order.
    pub sheets: Vec<SheetInput>,
    /// The style of the Normal cell style: its font sets the digit width and
    /// the height of a row.
    pub normal: Arc<ResolvedStyle>,
    pub title: Option<String>,
    pub author: Option<String>,
}
