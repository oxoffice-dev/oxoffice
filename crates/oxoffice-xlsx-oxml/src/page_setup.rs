//! The page setup of a sheet, resolved: what the sheet writes, the schema
//! defaults (ECMA-376 Part 1, 18.3.1) for what it leaves out. The plain
//! data types only; `oxoffice-xlsx` fills them from the sheet's elements.

/// The margins of the printed page, in inches (`pageMargins`). An attribute
/// the schema requires and the sheet leaves out reads as 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageMargins {
    pub left: f64,
    pub right: f64,
    pub top: f64,
    pub bottom: f64,
    pub header: f64,
    pub footer: f64,
}

/// `pageSetup orientation`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Orientation {
    /// The printer's own.
    Default,
    Portrait,
    Landscape,
}

/// `pageSetup pageOrder`: how pages follow each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PageOrder {
    DownThenOver,
    OverThenDown,
}

impl Orientation {
    /// The name SpreadsheetML gives it: `default`, `portrait`, `landscape`.
    pub fn as_str(self) -> &'static str {
        match self {
            Orientation::Default => "default",
            Orientation::Portrait => "portrait",
            Orientation::Landscape => "landscape",
        }
    }

    /// The orientation [`as_str`](Self::as_str) names.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "default" => Some(Orientation::Default),
            "portrait" => Some(Orientation::Portrait),
            "landscape" => Some(Orientation::Landscape),
            _ => None,
        }
    }
}

impl PageOrder {
    /// `downThenOver` or `overThenDown`.
    pub fn as_str(self) -> &'static str {
        match self {
            PageOrder::DownThenOver => "downThenOver",
            PageOrder::OverThenDown => "overThenDown",
        }
    }
}

/// `pageSetup cellComments`: how comments print.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CellComments {
    None,
    AsDisplayed,
    AtEnd,
}

impl CellComments {
    /// `none`, `asDisplayed` or `atEnd`.
    pub fn as_str(self) -> &'static str {
        match self {
            CellComments::None => "none",
            CellComments::AsDisplayed => "asDisplayed",
            CellComments::AtEnd => "atEnd",
        }
    }
}

/// `pageSetup errors`: how cell errors print.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PrintErrors {
    Displayed,
    Blank,
    Dash,
    NotAvailable,
}

impl PrintErrors {
    /// `displayed`, `blank`, `dash` or `NA`.
    pub fn as_str(self) -> &'static str {
        match self {
            PrintErrors::Displayed => "displayed",
            PrintErrors::Blank => "blank",
            PrintErrors::Dash => "dash",
            PrintErrors::NotAvailable => "NA",
        }
    }
}

/// The headers and footers (`headerFooter`): each string with its `&`
/// codes, as stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeaderFooter {
    pub odd_header: Option<String>,
    pub odd_footer: Option<String>,
    pub even_header: Option<String>,
    pub even_footer: Option<String>,
    pub first_header: Option<String>,
    pub first_footer: Option<String>,
    pub different_odd_even: bool,
    pub different_first: bool,
    pub scale_with_doc: bool,
    pub align_with_margins: bool,
}

/// A page break (`brk` of `rowBreaks` or `colBreaks`), as stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PageBreak {
    /// The row or column number (1-based) the break follows.
    pub id: u32,
    /// The first and last column (or row) the break spans, 0 when unset.
    pub min: u32,
    pub max: u32,
    /// Set by the user, not by the page layout.
    pub manual: bool,
}

/// The page setup of a sheet. See the [module](self).
#[derive(Clone, Debug, PartialEq)]
pub struct PageSetup {
    /// `None` when the sheet has no `pageMargins`.
    pub margins: Option<PageMargins>,
    /// The paper (`paperSize`), 1 (Letter) by default.
    pub paper_size: u32,
    /// The paper's width and height with their unit (`210mm`), when the
    /// sheet gives them instead of a size.
    pub paper_width: Option<String>,
    pub paper_height: Option<String>,
    pub orientation: Orientation,
    /// In percent, 100 by default.
    pub scale: u32,
    /// Whether the sheet is fitted to pages (`sheetPr/pageSetUpPr
    /// fitToPage`) rather than scaled.
    pub fit_to_page: bool,
    /// The pages the sheet is fitted to across and down, 0 for no limit.
    pub fit_to_width: u32,
    pub fit_to_height: u32,
    pub first_page_number: u32,
    pub use_first_page_number: bool,
    pub page_order: PageOrder,
    pub black_and_white: bool,
    pub draft: bool,
    pub cell_comments: CellComments,
    pub errors: PrintErrors,
    pub horizontal_dpi: u32,
    pub vertical_dpi: u32,
    pub copies: u32,
    /// `printOptions`.
    pub horizontal_centered: bool,
    pub vertical_centered: bool,
    pub headings: bool,
    pub grid_lines: bool,
    pub header_footer: HeaderFooter,
    pub row_breaks: Vec<PageBreak>,
    pub column_breaks: Vec<PageBreak>,
    /// What the sheet's `_xlnm.Print_Area` name refers to, as stored
    /// (`'Q1 data'!$A$1:$F$20`).
    pub print_area: Option<String>,
    /// What the sheet's `_xlnm.Print_Titles` name refers to, as stored.
    pub print_titles: Option<String>,
}

impl Default for HeaderFooter {
    fn default() -> Self {
        HeaderFooter {
            odd_header: None,
            odd_footer: None,
            even_header: None,
            even_footer: None,
            first_header: None,
            first_footer: None,
            different_odd_even: false,
            different_first: false,
            scale_with_doc: true,
            align_with_margins: true,
        }
    }
}

impl Default for PageSetup {
    /// What a sheet that says nothing about its pages has: the schema
    /// defaults (Letter, portrait, 100 %, no margins element).
    fn default() -> Self {
        PageSetup {
            margins: None,
            paper_size: 1,
            paper_width: None,
            paper_height: None,
            orientation: Orientation::Default,
            scale: 100,
            fit_to_page: false,
            fit_to_width: 1,
            fit_to_height: 1,
            first_page_number: 1,
            use_first_page_number: false,
            page_order: PageOrder::DownThenOver,
            black_and_white: false,
            draft: false,
            cell_comments: CellComments::None,
            errors: PrintErrors::Displayed,
            horizontal_dpi: 600,
            vertical_dpi: 600,
            copies: 1,
            horizontal_centered: false,
            vertical_centered: false,
            headings: false,
            grid_lines: false,
            header_footer: HeaderFooter::default(),
            row_breaks: Vec::new(),
            column_breaks: Vec::new(),
            print_area: None,
            print_titles: None,
        }
    }
}
