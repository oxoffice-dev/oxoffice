//! WebAssembly bindings for oxoffice-docx.
//!
//! Provides JavaScript-friendly API for creating, opening, and converting
//! DOCX documents entirely in the browser or Node.js — no server needed.
//!
//! Rendering uses the bundled fonts only: a browser has no system fonts, and
//! the same document gives the same PDF and images everywhere.

use js_sys::{Array, Uint8Array};
use oxoffice_wasm_support::chart_series;
use wasm_bindgen::prelude::*;

/// A Word document (.docx) that can be created, modified, and exported.
#[wasm_bindgen]
pub struct WasmDocument {
    inner: oxoffice_docx::Document,
    /// How the render calls show tracked changes: the same defaults as the Rust, command line and Python renders
    /// (the accepted view, the plain style), changed by `setRevisionView` and `setRevisionStyle`.
    view: oxoffice_docx::RevisionView,
    style: oxoffice_docx::RevisionStyle,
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
            view: Default::default(),
            style: Default::default(),
        }
    }

    /// Open a document from DOCX bytes.
    #[wasm_bindgen(js_name = "fromBytes")]
    pub fn from_bytes(data: &[u8]) -> Result<WasmDocument, JsValue> {
        let inner = oxoffice_docx::Document::from_bytes(data).map_err(to_js_error)?;
        Ok(Self {
            inner,
            view: Default::default(),
            style: Default::default(),
        })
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

    /// Replace all occurrences of a placeholder with a value. A match across
    /// the edge of a content control, a tracked insertion, a smart tag, a
    /// custom XML element or a field, or in the result of a complex field,
    /// cannot be edited and throws, leaving the document unchanged.
    #[wasm_bindgen(js_name = "replacePlaceholder")]
    pub fn replace_placeholder(&mut self, placeholder: &str, value: &str) -> Result<u32, JsValue> {
        self.inner
            .replace_text(placeholder, value)
            .map(|count| count as u32)
            .map_err(|error| js_error(error.to_string()))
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

    /// Redline this document against `edited`: the differences, word by word,
    /// become tracked changes by `author`, dated `timestamp` (an RFC 3339 date and time, from
    /// the caller: a module has no clock). Returns the number of notes the
    /// comparison made about what it could not carry over exactly.
    pub fn compare(
        &mut self,
        edited: &WasmDocument,
        author: &str,
        timestamp: &str,
    ) -> Result<u32, JsValue> {
        check_review_text("the author", author, MAX_REVIEW_TEXT)?;
        check_review_text("the timestamp", timestamp, MAX_REVIEW_TEXT)?;
        let options = oxoffice_docx::ComparisonOptions {
            granularity: oxoffice_docx::ComparisonGranularity::Word,
            ..Default::default()
        };
        let notes = self
            .inner
            .compare_with_options(&edited.inner, author, timestamp, &options)
            .map_err(to_js_error)?;
        Ok(notes.len() as u32)
    }

    /// How the render calls (`toPdf`, `pageCount`, `renderPage`, `renderAllPages`) show tracked changes:
    /// `"accepted"` (the default, as every other surface of the library renders: the document as if every change
    /// were accepted) or `"tracked"` (insertions and deletions drawn). A tracked view lays the document out again for
    /// every call, so it costs more on a long document than the accepted one, which is cached.
    #[wasm_bindgen(js_name = "setRevisionView")]
    pub fn set_revision_view(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "'accepted' | 'tracked'")] view: &str,
    ) -> Result<(), JsValue> {
        self.view = match view {
            "accepted" => oxoffice_docx::RevisionView::Accepted,
            "tracked" => oxoffice_docx::RevisionView::Tracked,
            other => {
                return Err(js_error(format!(
                    "a revision view is \"accepted\" or \"tracked\", not \"{other}\""
                )));
            }
        };
        Ok(())
    }

    /// The view the render calls use, `"accepted"` or `"tracked"`.
    #[wasm_bindgen(
        js_name = "revisionView",
        unchecked_return_type = "'accepted' | 'tracked'"
    )]
    pub fn revision_view(&self) -> String {
        match self.view {
            oxoffice_docx::RevisionView::Tracked => "tracked",
            _ => "accepted",
        }
        .to_owned()
    }

    /// How a tracked view marks the changes: `"plain"` (the default: insertions underlined, deletions struck through,
    /// in the colour of the text) or `"legal"` (insertions blue and double underlined, deletions red and struck
    /// through, a change bar in each one's colour). The accepted view shows none.
    #[wasm_bindgen(js_name = "setRevisionStyle")]
    pub fn set_revision_style(
        &mut self,
        #[wasm_bindgen(unchecked_param_type = "'plain' | 'legal'")] style: &str,
    ) -> Result<(), JsValue> {
        self.style = match style {
            "plain" => oxoffice_docx::RevisionStyle::Plain,
            "legal" => oxoffice_docx::RevisionStyle::Legal,
            other => {
                return Err(js_error(format!(
                    "a revision style is \"plain\" or \"legal\", not \"{other}\""
                )));
            }
        };
        Ok(())
    }

    /// The style a tracked view uses, `"plain"` or `"legal"`.
    #[wasm_bindgen(js_name = "revisionStyle", unchecked_return_type = "'plain' | 'legal'")]
    pub fn revision_style(&self) -> String {
        match self.style {
            oxoffice_docx::RevisionStyle::Legal => "legal",
            _ => "plain",
        }
        .to_owned()
    }

    /// The tracked changes, in document order.
    #[wasm_bindgen(
        unchecked_return_type = "{ id: number, author: string, kind: string, text: string }[]"
    )]
    pub fn revisions(&self) -> Result<Array, JsValue> {
        Ok(self
            .inner
            .story_revisions()
            .map_err(to_js_error)?
            .iter()
            .map(|revision| {
                let item = js_sys::Object::new();
                // A JavaScript number holds a whole id exactly up to 2^53, as the ids producers write are.
                set(&item, "id", revision.id() as f64);
                set(&item, "author", revision.author());
                // The name the command line and Python give the kind: `insertion`, `deletion`, `move_from`... `cell_deletion`.
                set(&item, "kind", revision.kind().name());
                set(&item, "text", revision.text());
                JsValue::from(item)
            })
            .collect())
    }

    /// Accept every tracked change; returns how many were accepted.
    #[wasm_bindgen(js_name = "acceptAll")]
    pub fn accept_all(&mut self) -> Result<u32, JsValue> {
        Ok(self.inner.accept_all().map_err(to_js_error)? as u32)
    }

    /// Reject every tracked change; returns how many were rejected.
    #[wasm_bindgen(js_name = "rejectAll")]
    pub fn reject_all(&mut self) -> Result<u32, JsValue> {
        Ok(self.inner.reject_all().map_err(to_js_error)? as u32)
    }

    /// The comments, with the text each one sits on (`null` when it sits on
    /// none).
    #[wasm_bindgen(
        unchecked_return_type = "{ id: number, author: string, text: string, anchor: string | null }[]"
    )]
    pub fn comments(&self) -> Array {
        self.inner
            .comments()
            .iter()
            .map(|comment| {
                let item = js_sys::Object::new();
                set(&item, "id", comment.id());
                set(&item, "author", comment.author().unwrap_or(""));
                set(&item, "text", comment.text());
                let anchor = match comment.anchor_text() {
                    Ok(Some(text)) => JsValue::from_str(&text),
                    _ => JsValue::NULL,
                };
                let _ = js_sys::Reflect::set(&item, &"anchor".into(), &anchor);
                JsValue::from(item)
            })
            .collect()
    }

    /// Add a comment by `author` on the first occurrence of the text
    /// `anchor`, dated `timestamp` (RFC 3339, from the caller); returns its
    /// id. A text that is not in the document is an error.
    #[wasm_bindgen(js_name = "addComment")]
    pub fn add_comment(
        &mut self,
        anchor: &str,
        text: &str,
        author: &str,
        timestamp: &str,
    ) -> Result<i32, JsValue> {
        check_review_text("the anchor text", anchor, MAX_REVIEW_TEXT)?;
        check_review_text("the comment", text, MAX_COMMENT_TEXT)?;
        check_review_text("the author", author, MAX_REVIEW_TEXT)?;
        let options = oxoffice_docx::TextCommentOptions {
            date: oxoffice_docx::RevisionDate::At(timestamp),
            ..Default::default()
        };
        self.inner
            .add_comment_on_text(anchor, author, text, options)
            .map_err(to_js_error)
    }

    /// The charts of the document, in order: their categories and series.
    #[wasm_bindgen(
        unchecked_return_type = "{ categories: string[], series: { name: string, values: number[] }[] }[]"
    )]
    pub fn charts(&self) -> Result<Array, JsValue> {
        Ok(self
            .inner
            .charts()
            .map_err(to_js_error)?
            .into_iter()
            .map(|(_, data)| {
                let item = js_sys::Object::new();
                set(
                    &item,
                    "categories",
                    data.categories
                        .iter()
                        .map(|c| JsValue::from_str(c))
                        .collect::<Array>(),
                );
                let series: Array = data
                    .series
                    .iter()
                    .map(|(name, values)| {
                        let line = js_sys::Object::new();
                        set(&line, "name", name.as_str());
                        set(
                            &line,
                            "values",
                            values
                                .iter()
                                .map(|v| JsValue::from_f64(*v))
                                .collect::<Array>(),
                        );
                        JsValue::from(line)
                    })
                    .collect();
                set(&item, "series", series);
                JsValue::from(item)
            })
            .collect())
    }

    /// Replace the data of chart number `chart` (0-based, as `charts()` lists
    /// them): the categories and, for each series, its name and its values
    /// (`values[series][category]`). The chart keeps its formatting.
    #[wasm_bindgen(js_name = "replaceChartData")]
    pub fn replace_chart_data(
        &mut self,
        chart: u32,
        categories: Vec<String>,
        names: Vec<String>,
        #[wasm_bindgen(unchecked_param_type = "number[][]")] values: &Array,
    ) -> Result<(), JsValue> {
        let series = chart_series(&categories, names, values)?;
        // The facade addresses a chart by the index of its paragraph.
        let mut seen = 0;
        let mut found = None;
        for paragraph in 0..self.inner.paragraph_count() {
            if self.inner.chart_data(paragraph).is_ok() {
                if seen == chart {
                    found = Some(paragraph);
                    break;
                }
                seen += 1;
            }
        }
        let paragraph =
            found.ok_or_else(|| js_error(format!("the document has no chart {chart}")))?;
        let (_, mut data) = self.inner.chart_data(paragraph).map_err(to_js_error)?;
        data.categories = categories;
        data.series = series;
        self.inner
            .replace_chart_data(paragraph, &data)
            .map_err(to_js_error)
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
        self.inner
            .to_pdf_deterministic_with_options(self.render_options())
            .map_err(to_js_error)
    }

    /// The number of pages the document lays out to.
    #[wasm_bindgen(js_name = "pageCount")]
    pub fn page_count(&self) -> Result<u32, JsValue> {
        need_fonts()?;
        let layout = self
            .inner
            .layout_with_options(self.render_options())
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
            .render_page_to_png_deterministic_with_options(
                index as usize,
                dpi,
                self.render_options(),
            )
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
                .render_page_to_png_deterministic_with_options(index, dpi, self.render_options())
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
    /// The render options of every render call: the bundled fonts only (a browser has no system fonts), and the
    /// revision view and style this document was given (`setRevisionView`, `setRevisionStyle`).
    fn render_options(&self) -> oxoffice_docx::RenderOptions {
        oxoffice_docx::RenderOptions::default()
            .with_bundled_fonts_only(true)
            .with_revision_view(self.view)
            // The style is how a tracked view marks the changes: the accepted view has none, and refuses a style.
            .with_revision_style(match self.view {
                oxoffice_docx::RevisionView::Tracked => self.style,
                _ => oxoffice_docx::RevisionStyle::Plain,
            })
    }

    /// The size in points of each page, once the resolution is a valid one.
    fn checked_page_sizes(&self, dpi: f64) -> Result<Vec<(f64, f64)>, JsValue> {
        oxoffice_pdf::check_image_dpi(dpi).map_err(js_error)?;
        need_fonts()?;
        let layout = self
            .inner
            .layout_with_options(self.render_options())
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

/// The longest author, timestamp or anchor text, and the longest comment, in characters.
const MAX_REVIEW_TEXT: usize = 1_000;
const MAX_COMMENT_TEXT: usize = 100_000;

fn check_review_text(what: &str, text: &str, max: usize) -> Result<(), JsValue> {
    if text.is_empty() || text.chars().count() > max {
        return Err(js_error(format!(
            "{what} is at least one character and at most {max}, not {}",
            text.chars().count()
        )));
    }
    Ok(())
}

fn set(object: &js_sys::Object, key: &str, value: impl Into<JsValue>) {
    let _ = js_sys::Reflect::set(object, &key.into(), &value.into());
}

fn js_error(message: String) -> JsValue {
    js_sys::Error::new(&message).into()
}

fn to_js_error(error: oxoffice_docx::Error) -> JsValue {
    js_error(error.to_string())
}
