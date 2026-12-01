//! What the facade hands the layout: plain data, one `SheetInput` for each
//! sheet it prints, holding only the cells of the printed ranges.

use std::sync::Arc;

use oxoffice_xlsx_oxml::CellRange;
use oxoffice_xlsx_oxml::conditional::{ConditionalFormat, TableInput, TableStyleDef};
use oxoffice_xlsx_oxml::drawing::Anchor;
use oxoffice_xlsx_oxml::page_setup::PageSetup;
use oxoffice_xlsx_oxml::resolved_style::{Font, ResolvedStyle};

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

/// A run of a rich text: its text and the whole font it is drawn in (what the
/// run leaves out comes from the cell's font, resolved by the facade).
#[derive(Clone, Debug, PartialEq)]
pub struct TextRun {
    pub text: String,
    pub font: Font,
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
    /// The value of a number cell: the layout formats it for the width of its
    /// column, as Excel does, with the number format its style says.
    pub number: Option<f64>,
    /// The runs of a rich text, none for a plain one.
    pub runs: Vec<TextRun>,
}

/// What a hyperlink points to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    /// An address outside the workbook (a URL, `mailto:`, a file).
    External(String),
    /// A place of the workbook, as `Sheet1!A1`.
    Location(String),
}

/// A `hyperlink` of a sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HyperlinkInput {
    pub range: CellRange,
    pub target: LinkTarget,
}

/// A note or comment thread of a sheet, as the notes pages list it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NoteInput {
    /// The cell it is on, 0-based.
    pub row: u32,
    pub column: u32,
    /// The name of whoever wrote it, `None` when the file names nobody.
    pub author: Option<String>,
    pub text: String,
    /// The replies of a thread, each with its author and text.
    pub replies: Vec<(Option<String>, String)>,
    /// The note is shown on the sheet (a visible shape of its legacy
    /// drawing): the notes `asDisplayed` prints.
    pub shown: bool,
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
    /// `customHeight`: the default row height is the one the sheet states,
    /// not what the text of a row needs.
    pub custom_height: bool,
    /// Rows the sheet does not list are hidden.
    pub zero_height: bool,
}

/// What an anchor of a drawing holds, read from the parts it names.
#[derive(Clone, Debug)]
pub enum DrawingContent {
    /// A picture: the bytes of its image and their content type.
    Picture {
        data: Arc<Vec<u8>>,
        content_type: String,
    },
    /// A chart, from its cached values.
    Chart(Arc<oxoffice_chart::CT_ChartSpace>),
    /// A picture or chart that could not be read: why, for the diagnostic.
    Unavailable(String),
    /// Not drawn: a shape, a group, a connector, SmartArt (what it is).
    Other(String),
}

/// An anchored object of a sheet's drawing.
#[derive(Clone, Debug)]
pub struct DrawingInput {
    pub anchor: Anchor,
    pub content: DrawingContent,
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
    /// The anchored pictures, charts and shapes, in the order of the drawing
    /// part. A chartsheet holds its chart here.
    pub drawings: Vec<DrawingInput>,
    /// Whether the sheet was named by the caller (`--sheet`): Excel's export of
    /// a whole workbook leaves a chartsheet out, a named one is printed.
    pub chosen: bool,
    pub hyperlinks: Vec<HyperlinkInput>,
    /// The conditional formats, the rules that need no formula read.
    pub conditional_formats: Vec<ConditionalFormat>,
    /// The tables with a style.
    pub tables: Vec<TableInput>,
    /// The notes and comment threads, in reading order: read only when the
    /// page setup prints comments (`cellComments`).
    pub notes: Vec<NoteInput>,
    /// The sheet is set right to left (`sheetView rightToLeft`): it prints
    /// with column A on the right.
    pub right_to_left: bool,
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
    /// The date `&D` and `&T` of a header or footer print, as ISO 8601
    /// (`2026-11-28T15:27:00Z`, or a date alone): the caller's, else the
    /// workbook's last-modified date. The render never reads the clock.
    pub date: Option<String>,
    /// The file name `&F` prints, and the folder `&Z` prints.
    pub file_name: Option<String>,
    pub file_folder: Option<String>,
    /// The theme of the workbook, for its charts; Office's when absent.
    pub theme: Option<Arc<oxoffice_drawing::theme::CT_OfficeStyleSheet>>,
    /// `workbookPr date1904`.
    pub date_1904: bool,
    /// The 64 indexed colours as `RRGGBB` (a number format's `[Red]` is one).
    pub indexed_colors: Vec<String>,
    /// The table styles the workbook defines.
    pub table_styles: Vec<TableStyleDef>,
    /// The locale the numbers and dates are written in: its separators, the
    /// short date of the built-in formats that follow the system and the
    /// names of an untagged date code. en-US by default.
    pub locale: oxoffice_numfmt::Locale,
}
