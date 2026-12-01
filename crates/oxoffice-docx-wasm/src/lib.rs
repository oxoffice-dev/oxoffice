//! WebAssembly bindings for oxoffice-docx.
//!
//! Provides JavaScript-friendly API for creating, opening, and converting
//! DOCX documents entirely in the browser or Node.js — no server needed.
//!
//! Rendering uses the bundled fonts only: a browser has no system fonts, and
//! the same document gives the same PDF and images everywhere.

use js_sys::{Array, Uint8Array};
use wasm_bindgen::prelude::*;

/// A Word document (.docx) that can be created, modified, and exported.
#[wasm_bindgen]
pub struct WasmDocument {
    inner: oxoffice_docx::Document,
}

impl Default for WasmDocument {
    fn default() -> Self {
        Self::new()
    }
}

#[wasm_bindgen]
impl WasmDocument {
    /// Create a new, empty document.
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self {
            inner: oxoffice_docx::Document::new(),
        }
    }

    /// Open a document from DOCX bytes.
    #[wasm_bindgen(js_name = "fromBytes")]
    pub fn from_bytes(data: &[u8]) -> Result<WasmDocument, JsValue> {
        let inner = oxoffice_docx::Document::from_bytes(data).map_err(to_js_error)?;
        Ok(Self { inner })
    }

    /// Add a paragraph with the given text.
    #[wasm_bindgen(js_name = "addParagraph")]
    pub fn add_paragraph(&mut self, text: &str) {
        self.inner.add_paragraph(text);
    }

    /// Add a heading paragraph (level 1-6).
    #[wasm_bindgen(js_name = "addHeading")]
    pub fn add_heading(&mut self, text: &str, level: u32) {
        let level = level.clamp(1, 6);
        self.inner
            .add_paragraph(text)
            .set_style(&format!("Heading{level}"));
    }

    /// Add a paragraph with bold text.
    #[wasm_bindgen(js_name = "addBoldParagraph")]
    pub fn add_bold_paragraph(&mut self, text: &str) {
        self.inner.add_paragraph("").add_run(text).set_bold(true);
    }

    /// Add a simple table with the given number of rows and columns: at least
    /// one of each, and no more than 100,000 cells.
    #[wasm_bindgen(js_name = "addTable")]
    pub fn add_table(&mut self, rows: u32, cols: u32) -> Result<(), JsValue> {
        if rows == 0 || cols == 0 || u64::from(rows) * u64::from(cols) > MAX_TABLE_CELLS {
            return Err(js_error(format!(
                "a table has at least one row and one column and at most {MAX_TABLE_CELLS} cells, not {rows} by {cols}"
            )));
        }
        self.inner.add_table(rows as usize, cols as usize);
        Ok(())
    }

    /// Replace all occurrences of a placeholder with a value.
    #[wasm_bindgen(js_name = "replacePlaceholder")]
    pub fn replace_placeholder(&mut self, placeholder: &str, value: &str) -> u32 {
        self.inner.replace_text(placeholder, value) as u32
    }

    /// Set the text of one table cell. Table, row and column are 0-based.
    #[wasm_bindgen(js_name = "setTableCellText")]
    pub fn set_table_cell_text(
        &mut self,
        table: u32,
        row: u32,
        column: u32,
        text: &str,
    ) -> Result<(), JsValue> {
        let mut table = self
            .inner
            .table_mut(table as usize)
            .ok_or_else(|| js_error(format!("the document has no table {table}")))?;
        let mut cell = table.cell(row as usize, column as usize).ok_or_else(|| {
            js_error(format!(
                "the table has no cell at row {row}, column {column}"
            ))
        })?;
        cell.set_text(text);
        Ok(())
    }

    /// Get the text content of the entire document.
    #[wasm_bindgen(js_name = "getText")]
    pub fn get_text(&self) -> String {
        self.inner.text()
    }

    /// Get the number of paragraphs in the document.
    #[wasm_bindgen(js_name = "paragraphCount")]
    pub fn paragraph_count(&self) -> u32 {
        self.inner.paragraph_count() as u32
    }

    /// Get the text of one paragraph, 0-based, as the paragraph count counts.
    #[wasm_bindgen(js_name = "paragraphText")]
    pub fn paragraph_text(&self, index: u32) -> Result<String, JsValue> {
        self.inner
            .paragraph(index as usize)
            .map(|paragraph| paragraph.text())
            .ok_or_else(|| js_error(format!("the document has no paragraph {index}")))
    }

    /// Get the number of tables in the document.
    #[wasm_bindgen(js_name = "tableCount")]
    pub fn table_count(&self) -> u32 {
        self.inner.table_count() as u32
    }

    /// Get the text of one table cell. Table, row and column are 0-based.
    #[wasm_bindgen(js_name = "tableCellText")]
    pub fn table_cell_text(&self, table: u32, row: u32, column: u32) -> Result<String, JsValue> {
        let table = self
            .inner
            .table(table as usize)
            .ok_or_else(|| js_error(format!("the document has no table {table}")))?;
        table
            .cell(row as usize, column as usize)
            .map(|cell| cell.text())
            .ok_or_else(|| {
                js_error(format!(
                    "the table has no cell at row {row}, column {column}"
                ))
            })
    }

    /// Export as DOCX bytes.
    #[wasm_bindgen(js_name = "toBytes")]
    pub fn to_bytes(&mut self) -> Result<Vec<u8>, JsValue> {
        self.inner.to_bytes().map_err(to_js_error)
    }

    /// Export as DOCX bytes. The same as `toBytes`, under its earlier name.
    #[wasm_bindgen(js_name = "toDocxBytes")]
    pub fn to_docx_bytes(&mut self) -> Result<Vec<u8>, JsValue> {
        self.to_bytes()
    }

    /// Render the document as PDF bytes, with the bundled fonts.
    #[wasm_bindgen(js_name = "toPdf")]
    pub fn to_pdf(&self) -> Result<Vec<u8>, JsValue> {
        need_fonts()?;
        self.inner.to_pdf_deterministic().map_err(to_js_error)
    }

    /// The number of pages the document lays out to.
    #[wasm_bindgen(js_name = "pageCount")]
    pub fn page_count(&self) -> Result<u32, JsValue> {
        need_fonts()?;
        let layout = self
            .inner
            .layout_with_options(bundled_fonts())
            .map_err(to_js_error)?;
        Ok(layout.layout.pages.len() as u32)
    }

    /// Render one page, 0-based, as PNG bytes at `dpi`: above 0 and at most
    /// 600 (72 is one pixel per point, 150 is a good screen size).
    #[wasm_bindgen(js_name = "renderPage")]
    pub fn render_page(&self, index: u32, dpi: f64) -> Result<Vec<u8>, JsValue> {
        let pages = self.checked_page_sizes(dpi)?;
        let Some(size) = pages.get(index as usize) else {
            return Err(js_error(format!("the document has no page {index}")));
        };
        oxoffice_pdf::check_image_budget([(index as usize, size.0, size.1)], dpi)
            .map_err(js_error)?;
        self.inner
            .render_page_to_png_deterministic(index as usize, dpi)
            .map_err(to_js_error)?
            .ok_or_else(|| js_error(format!("page {index} could not be drawn")))
    }

    /// Render every page as PNG bytes at `dpi` (above 0, at most 600): an
    /// array of `Uint8Array`.
    #[wasm_bindgen(js_name = "renderAllPages", unchecked_return_type = "Uint8Array[]")]
    pub fn render_all_pages(&self, dpi: f64) -> Result<Array, JsValue> {
        let sizes = self.checked_page_sizes(dpi)?;
        oxoffice_pdf::check_image_budget(
            sizes
                .iter()
                .enumerate()
                .map(|(index, size)| (index, size.0, size.1)),
            dpi,
        )
        .map_err(js_error)?;
        let pages = Array::new();
        for index in 0..sizes.len() {
            let png = self
                .inner
                .render_page_to_png_deterministic(index, dpi)
                .map_err(to_js_error)?
                .ok_or_else(|| js_error(format!("page {index} could not be drawn")))?;
            pages.push(&Uint8Array::from(png.as_slice()));
        }
        Ok(pages)
    }

    /// Convert to a complete HTML document string.
    #[wasm_bindgen(js_name = "toHtml")]
    pub fn to_html(&self) -> String {
        self.inner.to_html()
    }

    /// Convert to an HTML fragment (body content only).
    #[wasm_bindgen(js_name = "toHtmlFragment")]
    pub fn to_html_fragment(&self) -> String {
        self.inner.to_html_fragment()
    }

    /// Convert to Markdown.
    #[wasm_bindgen(js_name = "toMarkdown")]
    pub fn to_markdown(&self) -> String {
        self.inner.to_markdown()
    }
}

impl WasmDocument {
    /// The size in points of each page, once the resolution is a valid one.
    fn checked_page_sizes(&self, dpi: f64) -> Result<Vec<(f64, f64)>, JsValue> {
        oxoffice_pdf::check_image_dpi(dpi).map_err(js_error)?;
        need_fonts()?;
        let layout = self
            .inner
            .layout_with_options(bundled_fonts())
            .map_err(to_js_error)?;
        Ok(layout
            .layout
            .pages
            .iter()
            .map(|page| (page.width, page.height))
            .collect())
    }
}

/// Gives the module the bundled fonts, which are not compiled into it: the
/// `families` and the font files `fonts` (`Uint8Array`s) in the order of the
/// package's `fonts/manifest.json`. The `oxoffice/fonts` module calls it; the
/// render functions need it.
#[wasm_bindgen(js_name = "registerFonts")]
pub fn register_fonts(families: &Array, fonts: &Array) -> Result<(), JsValue> {
    if families.length() != fonts.length() {
        return Err(js_error(
            "registerFonts takes one font file for each family".to_owned(),
        ));
    }
    let fonts = families
        .iter()
        .zip(fonts.iter())
        .map(|(family, data)| {
            (
                family.as_string().unwrap_or_default(),
                Uint8Array::new(&data).to_vec(),
            )
        })
        .collect();
    oxoffice_layout::bundled_fonts::register_bundled_fonts(fonts).map_err(js_error)
}

/// Whether the fonts a render needs were given to the module.
#[wasm_bindgen(js_name = "fontsLoaded")]
pub fn fonts_loaded() -> bool {
    oxoffice_layout::bundled_fonts::bundled_fonts_available()
}

/// A render needs the fonts, which come from `oxoffice/fonts`.
fn need_fonts() -> Result<(), JsValue> {
    if fonts_loaded() {
        Ok(())
    } else {
        Err(js_error(
            "the fonts are not loaded: call `await loadFonts()` from \"oxoffice/fonts\" before the first render"
                .to_owned(),
        ))
    }
}

/// The most cells a table made from JavaScript may have.
const MAX_TABLE_CELLS: u64 = 100_000;

fn bundled_fonts() -> oxoffice_docx::RenderOptions {
    oxoffice_docx::RenderOptions::default().with_bundled_fonts_only(true)
}

fn js_error(message: String) -> JsValue {
    js_sys::Error::new(&message).into()
}

fn to_js_error(error: oxoffice_docx::Error) -> JsValue {
    js_error(error.to_string())
}
