//! The page setup of a sheet, as a frozen snapshot.

use pyo3::prelude::*;

use oxoffice_xlsx::{PageBreak, PageSetup};

/// The margins of the printed page, in inches.
#[pyclass(
    name = "PageMargins",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyPageMargins {
    /// The left margin in inches.
    left: f64,
    /// The right margin in inches.
    right: f64,
    /// The top margin in inches.
    top: f64,
    /// The bottom margin in inches.
    bottom: f64,
    /// The distance of the header from the top edge, in inches.
    header: f64,
    /// The distance of the footer from the bottom edge, in inches.
    footer: f64,
}

/// The headers and footers, each with its `&` codes.
#[pyclass(
    name = "HeaderFooter",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyHeaderFooter {
    /// The header of odd pages, or of every page, with its ``&`` codes; ``None`` when unset.
    odd_header: Option<String>,
    /// The footer of odd pages, or of every page, with its ``&`` codes; ``None`` when unset.
    odd_footer: Option<String>,
    /// The header of even pages (used when ``different_odd_even``); ``None`` when unset.
    even_header: Option<String>,
    /// The footer of even pages (used when ``different_odd_even``); ``None`` when unset.
    even_footer: Option<String>,
    /// The header of the first page (used when ``different_first``); ``None`` when unset.
    first_header: Option<String>,
    /// The footer of the first page (used when ``different_first``); ``None`` when unset.
    first_footer: Option<String>,
    /// Whether even pages have their own header and footer.
    different_odd_even: bool,
    /// Whether the first page has its own header and footer.
    different_first: bool,
    /// Whether the header and footer scale with the page scaling.
    scale_with_doc: bool,
    /// Whether the header and footer align with the page margins.
    align_with_margins: bool,
}

/// A manual or automatic page break.
#[pyclass(
    name = "PageBreak",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyPageBreak {
    /// The row or column number (from 1) the break follows.
    id: u32,
    /// The first column (or row) the break spans, 0 when unset.
    min: u32,
    /// The last column (or row) the break spans, 0 when unset.
    max: u32,
    /// Whether the user set the break, rather than the page layout.
    manual: bool,
}

fn breaks(breaks: &[PageBreak]) -> Vec<PyPageBreak> {
    breaks
        .iter()
        .map(|brk| PyPageBreak {
            id: brk.id,
            min: brk.min,
            max: brk.max,
            manual: brk.manual,
        })
        .collect()
}

/// The page setup of a sheet, schema defaults filled.
#[pyclass(
    name = "PageSetup",
    module = "oxoffice.xlsx",
    frozen,
    get_all,
    eq,
    skip_from_py_object
)]
#[derive(Clone, PartialEq)]
pub struct PyPageSetup {
    /// The margins, ``None`` when the sheet writes none.
    margins: Option<PyPageMargins>,
    /// The paper as an Excel code (1 Letter, 9 A4...).
    paper_size: u32,
    /// The paper width with its unit (``"210mm"``) when the sheet gives it instead of a size, else ``None``.
    paper_width: Option<String>,
    /// The paper height with its unit (``"297mm"``) when the sheet gives it instead of a size, else ``None``.
    paper_height: Option<String>,
    /// ``"default"`` (the printer's), ``"portrait"`` or ``"landscape"``.
    orientation: &'static str,
    /// The print scale in percent, 100 by default; ignored when ``fit_to_page``.
    scale: u32,
    /// Whether the sheet is fitted to ``fit_to_width`` by ``fit_to_height`` pages rather than scaled.
    fit_to_page: bool,
    /// The pages to fit across, 0 for no limit.
    fit_to_width: u32,
    /// The pages to fit down, 0 for no limit.
    fit_to_height: u32,
    /// The number of the first page, used when ``use_first_page_number``.
    first_page_number: u32,
    /// Whether the first page takes ``first_page_number`` rather than 1.
    use_first_page_number: bool,
    /// ``"downThenOver"`` or ``"overThenDown"``: how pages follow each other.
    page_order: &'static str,
    /// Whether the sheet prints in black and white.
    black_and_white: bool,
    /// Whether the sheet prints in draft quality, without graphics.
    draft: bool,
    /// How comments print: ``"none"``, ``"asDisplayed"`` or ``"atEnd"``.
    cell_comments: &'static str,
    /// How cell errors print: ``"displayed"``, ``"blank"``, ``"dash"`` or ``"NA"``.
    errors: &'static str,
    /// The horizontal print resolution in dots per inch.
    horizontal_dpi: u32,
    /// The vertical print resolution in dots per inch.
    vertical_dpi: u32,
    /// The number of copies to print.
    copies: u32,
    /// Whether the content is centred between the left and right margins.
    horizontal_centered: bool,
    /// Whether the content is centred between the top and bottom margins.
    vertical_centered: bool,
    /// Whether the row and column headings print.
    headings: bool,
    /// Whether the gridlines print.
    grid_lines: bool,
    /// The headers and footers.
    header_footer: PyHeaderFooter,
    /// The page breaks between rows, as ``PageBreak``.
    row_breaks: Vec<PyPageBreak>,
    /// The page breaks between columns, as ``PageBreak``.
    column_breaks: Vec<PyPageBreak>,
    /// What the sheet's print area name refers to, as stored (``Budget!$A$1:$J$36``).
    print_area: Option<String>,
    /// What the sheet's print titles name refers to, as stored (``Budget!$1:$2``), ``None`` when unset.
    print_titles: Option<String>,
}

#[pymethods]
impl PyPageSetup {
    fn __repr__(&self) -> String {
        format!("<PageSetup paper {} {}>", self.paper_size, self.orientation)
    }
}

impl From<&PageSetup> for PyPageSetup {
    fn from(setup: &PageSetup) -> Self {
        let header_footer = &setup.header_footer;
        PyPageSetup {
            margins: setup.margins.map(|margins| PyPageMargins {
                left: margins.left,
                right: margins.right,
                top: margins.top,
                bottom: margins.bottom,
                header: margins.header,
                footer: margins.footer,
            }),
            paper_size: setup.paper_size,
            paper_width: setup.paper_width.clone(),
            paper_height: setup.paper_height.clone(),
            orientation: setup.orientation.as_str(),
            scale: setup.scale,
            fit_to_page: setup.fit_to_page,
            fit_to_width: setup.fit_to_width,
            fit_to_height: setup.fit_to_height,
            first_page_number: setup.first_page_number,
            use_first_page_number: setup.use_first_page_number,
            page_order: setup.page_order.as_str(),
            black_and_white: setup.black_and_white,
            draft: setup.draft,
            cell_comments: setup.cell_comments.as_str(),
            errors: setup.errors.as_str(),
            horizontal_dpi: setup.horizontal_dpi,
            vertical_dpi: setup.vertical_dpi,
            copies: setup.copies,
            horizontal_centered: setup.horizontal_centered,
            vertical_centered: setup.vertical_centered,
            headings: setup.headings,
            grid_lines: setup.grid_lines,
            header_footer: PyHeaderFooter {
                odd_header: header_footer.odd_header.clone(),
                odd_footer: header_footer.odd_footer.clone(),
                even_header: header_footer.even_header.clone(),
                even_footer: header_footer.even_footer.clone(),
                first_header: header_footer.first_header.clone(),
                first_footer: header_footer.first_footer.clone(),
                different_odd_even: header_footer.different_odd_even,
                different_first: header_footer.different_first,
                scale_with_doc: header_footer.scale_with_doc,
                align_with_margins: header_footer.align_with_margins,
            },
            row_breaks: breaks(&setup.row_breaks),
            column_breaks: breaks(&setup.column_breaks),
            print_area: setup.print_area.clone(),
            print_titles: setup.print_titles.clone(),
        }
    }
}

pub fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<PyPageMargins>()?;
    module.add_class::<PyHeaderFooter>()?;
    module.add_class::<PyPageBreak>()?;
    module.add_class::<PyPageSetup>()?;
    Ok(())
}
