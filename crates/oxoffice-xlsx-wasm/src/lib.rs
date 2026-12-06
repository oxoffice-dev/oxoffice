//! WebAssembly bindings for oxoffice-xlsx.
//!
//! Workbooks are opened or made, read and written cell by cell, calculated,
//! rendered to PDF and images, and saved, all in the browser or Node.js.
//!
//! Rendering uses the bundled fonts only: a browser has no system fonts, and
//! the same workbook gives the same PDF and images everywhere.

use js_sys::{Array, Uint8Array};
use oxoffice_xlsx::{
    Calculation, CellInput, CsvOptions, FormulaOptions, RenderOptions, Value, Workbook,
};
use wasm_bindgen::prelude::*;

/// A browser has no system clock for `SystemTime`: the calculation reads the
/// page's, for `TODAY`, `NOW` and `RAND`, and for the recalculation that
/// follows each edit.
#[wasm_bindgen(start)]
fn start() {
    oxoffice_xlsx::set_clock(|| js_sys::Date::now() / 1000.0);
}

/// An Excel workbook (.xlsx) that can be created, read, edited, calculated and exported.
#[wasm_bindgen]
pub struct WasmWorkbook {
    inner: Workbook,
}

impl Default for WasmWorkbook {
    fn default() -> Self {
        Self::new()
    }
}

#[wasm_bindgen]
impl WasmWorkbook {
    /// Create a new workbook with one empty sheet, `Sheet1`.
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self {
            inner: Workbook::new(),
        }
    }

    /// Open a workbook from XLSX bytes.
    #[wasm_bindgen(js_name = "fromBytes")]
    pub fn from_bytes(data: &[u8]) -> Result<WasmWorkbook, JsValue> {
        let inner = Workbook::from_bytes(data).map_err(to_js_error)?;
        Ok(Self { inner })
    }

    /// Export as XLSX bytes.
    #[wasm_bindgen(js_name = "toBytes")]
    pub fn to_bytes(&self) -> Result<Vec<u8>, JsValue> {
        self.inner.to_bytes().map_err(to_js_error)
    }

    /// The names of the sheets, in order.
    #[wasm_bindgen(js_name = "sheetNames", unchecked_return_type = "string[]")]
    pub fn sheet_names(&self) -> Array {
        self.inner
            .sheets()
            .map(|sheet| JsValue::from_str(sheet.name()))
            .collect()
    }

    /// Add an empty sheet after the others.
    #[wasm_bindgen(js_name = "addSheet")]
    pub fn add_sheet(&mut self, name: &str) -> Result<(), JsValue> {
        self.inner.add_sheet(name).map(|_| ()).map_err(to_js_error)
    }

    /// Write a value into a cell (`"B3"`): a number, a text, a boolean, or
    /// `null` to empty the cell. A text is never read as a formula.
    #[wasm_bindgen(js_name = "setValue")]
    pub fn set_value(
        &mut self,
        sheet: &str,
        cell: &str,
        #[wasm_bindgen(unchecked_param_type = "number | string | boolean | null")] value: JsValue,
    ) -> Result<(), JsValue> {
        let value = if let Some(number) = value.as_f64() {
            Value::Number(number)
        } else if let Some(text) = value.as_string() {
            Value::Text(text)
        } else if let Some(boolean) = value.as_bool() {
            Value::Boolean(boolean)
        } else if value.is_null() || value.is_undefined() {
            Value::Empty
        } else {
            return Err(js_error(
                "a cell holds a number, a text, a boolean or null".to_owned(),
            ));
        };
        self.sheet_mut(sheet)?
            .set_value(cell, CellInput::Value(value))
            .map_err(to_js_error)
    }

    /// Write a formula into a cell, as Excel shows it after its `=` (an `=`
    /// is accepted): `"SUM(A1:A3)"`. A formula Excel would repair is refused.
    #[wasm_bindgen(js_name = "setFormula")]
    pub fn set_formula(&mut self, sheet: &str, cell: &str, formula: &str) -> Result<(), JsValue> {
        self.sheet_mut(sheet)?
            .set_formula(cell, formula, FormulaOptions::default())
            .map_err(to_js_error)
    }

    /// Write a dynamic array formula that spills from a cell, as Excel 365
    /// writes `SORT`, `FILTER`, `UNIQUE` or `GROUPBY`: `"SORT(A2:A10)"`. The
    /// cells it spills over must be empty; `recalculate` fills them.
    #[wasm_bindgen(js_name = "setSpillFormula")]
    pub fn set_spill_formula(
        &mut self,
        sheet: &str,
        cell: &str,
        formula: &str,
    ) -> Result<(), JsValue> {
        let options = FormulaOptions {
            spill: Some(oxoffice_xlsx::Spill::Anchor),
            ..FormulaOptions::default()
        };
        self.sheet_mut(sheet)?
            .set_formula(cell, formula, options)
            .map_err(to_js_error)
    }

    /// Read the value of a cell: a number, a text, a boolean, or `null` when
    /// it is empty. A formula gives its last calculated value (see
    /// `recalculate`); an error value gives its code, such as `"#DIV/0!"`.
    #[wasm_bindgen(
        js_name = "getValue",
        unchecked_return_type = "number | string | boolean | null"
    )]
    pub fn get_value(&self, sheet: &str, cell: &str) -> Result<JsValue, JsValue> {
        Ok(match self.read(sheet, cell)?.value {
            Value::Empty => JsValue::NULL,
            Value::Number(number) => JsValue::from_f64(number),
            Value::Text(text) => JsValue::from_str(&text),
            Value::Boolean(boolean) => JsValue::from_bool(boolean),
            Value::Error(error) => JsValue::from_str(error.code()),
        })
    }

    /// Read the formula of a cell, as Excel shows it after its `=`, or
    /// `undefined` when the cell holds none.
    #[wasm_bindgen(js_name = "getFormula")]
    pub fn get_formula(&self, sheet: &str, cell: &str) -> Result<Option<String>, JsValue> {
        Ok(self.read(sheet, cell)?.formula)
    }

    /// Read a cell as Excel displays it, with its number format applied.
    #[wasm_bindgen(js_name = "getDisplayText")]
    pub fn get_display_text(&self, sheet: &str, cell: &str) -> Result<String, JsValue> {
        Ok(self.read(sheet, cell)?.text)
    }

    /// The range of a sheet that holds something (`"A1:C10"`), or
    /// `undefined` for an empty sheet.
    #[wasm_bindgen(js_name = "usedRange")]
    pub fn used_range(&self, sheet: &str) -> Result<Option<String>, JsValue> {
        let sheet = self.sheet(sheet)?;
        Ok(sheet
            .used_range()
            .map_err(to_js_error)?
            .map(|range| range.to_string()))
    }

    /// A sheet as CSV, the displayed texts, from A1 to the end of its used range.
    #[wasm_bindgen(js_name = "toCsv")]
    pub fn to_csv(&self, sheet: &str) -> Result<String, JsValue> {
        self.sheet(sheet)?
            .to_csv(&CsvOptions::default())
            .map_err(to_js_error)
    }

    /// Calculate the formulas an edit left out of date and the volatile ones,
    /// and return how many were calculated.
    #[wasm_bindgen]
    pub fn recalculate(&mut self) -> Result<u32, JsValue> {
        let done = self.inner.recalculate().map_err(to_js_error)?;
        Ok(done.computed as u32)
    }

    /// When the formulas are calculated: `"automatic"` (after each edit) or
    /// `"manual"` (when `recalculate` is called). A new workbook is
    /// automatic, an opened one has the mode its file has.
    #[wasm_bindgen]
    pub fn calculation(&self) -> String {
        match self.inner.calculation() {
            Calculation::Automatic => "automatic",
            Calculation::Manual => "manual",
        }
        .to_owned()
    }

    /// Set when the formulas are calculated, `"automatic"` or `"manual"`; the
    /// mode is saved with the workbook. Setting `"automatic"` calculates what
    /// manual edits changed, and the whole workbook when its file was saved
    /// manual without a calculation.
    #[wasm_bindgen(js_name = "setCalculation")]
    pub fn set_calculation(&mut self, mode: &str) -> Result<(), JsValue> {
        let mode = match mode {
            "automatic" => Calculation::Automatic,
            "manual" => Calculation::Manual,
            other => {
                return Err(js_error(format!(
                    "calculation is \"automatic\" or \"manual\", not {other:?}"
                )));
            }
        };
        self.inner.set_calculation(mode).map_err(to_js_error)
    }

    /// The number of pages a render makes.
    #[wasm_bindgen(js_name = "pageCount")]
    pub fn page_count(&self) -> Result<u32, JsValue> {
        need_fonts()?;
        let count = self
            .inner
            .page_count(&bundled_fonts())
            .map_err(to_js_error)?;
        Ok(count as u32)
    }

    /// Render the workbook as PDF bytes, with the bundled fonts.
    #[wasm_bindgen(js_name = "toPdf")]
    pub fn to_pdf(&self) -> Result<Vec<u8>, JsValue> {
        need_fonts()?;
        self.inner.to_pdf(&bundled_fonts()).map_err(to_js_error)
    }

    /// Render one page, 0-based, as PNG bytes at `dpi`: above 0 and at most
    /// 600 (72 is one pixel per point, 150 is a good screen size).
    #[wasm_bindgen(js_name = "renderPage")]
    pub fn render_page(&self, index: u32, dpi: f64) -> Result<Vec<u8>, JsValue> {
        oxoffice_pdf::check_image_dpi(dpi).map_err(js_error)?;
        need_fonts()?;
        let layout = self
            .inner
            .render_layout(&[], &bundled_fonts())
            .map_err(to_js_error)?;
        let page = layout
            .pages
            .get(index as usize)
            .ok_or_else(|| js_error(format!("the workbook has no page {index}")))?;
        oxoffice_pdf::check_image_budget([(index as usize, page.width, page.height)], dpi)
            .map_err(js_error)?;
        oxoffice_pdf::render_page_to_png(&layout, index as usize, dpi)
            .ok_or_else(|| js_error(format!("page {index} could not be drawn")))
    }

    /// Render every page as PNG bytes at `dpi` (above 0, at most 600): an
    /// array of `Uint8Array`. The pages are drawn one at a time.
    #[wasm_bindgen(js_name = "renderAllPages", unchecked_return_type = "Uint8Array[]")]
    pub fn render_all_pages(&self, dpi: f64) -> Result<Array, JsValue> {
        oxoffice_pdf::check_image_dpi(dpi).map_err(js_error)?;
        need_fonts()?;
        let layout = self
            .inner
            .render_layout(&[], &bundled_fonts())
            .map_err(to_js_error)?;
        oxoffice_pdf::check_image_budget(
            layout
                .pages
                .iter()
                .enumerate()
                .map(|(index, page)| (index, page.width, page.height)),
            dpi,
        )
        .map_err(js_error)?;
        let pages = Array::new();
        for index in 0..layout.pages.len() {
            let png = oxoffice_pdf::render_page_to_png(&layout, index, dpi)
                .ok_or_else(|| js_error(format!("page {index} could not be drawn")))?;
            pages.push(&Uint8Array::from(png.as_slice()));
        }
        Ok(pages)
    }
}

impl WasmWorkbook {
    fn sheet(&self, name: &str) -> Result<oxoffice_xlsx::Worksheet<'_>, JsValue> {
        self.inner
            .sheet(name)
            .ok_or_else(|| js_error(format!("the workbook has no sheet {name:?}")))
    }

    fn sheet_mut(&mut self, name: &str) -> Result<oxoffice_xlsx::WorksheetMut<'_>, JsValue> {
        self.inner
            .sheet_mut(name)
            .ok_or_else(|| js_error(format!("the workbook has no sheet {name:?}")))
    }

    fn read(&self, sheet: &str, cell: &str) -> Result<oxoffice_xlsx::Cell, JsValue> {
        self.sheet(sheet)?.cell(cell).map_err(to_js_error)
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

fn bundled_fonts() -> RenderOptions {
    RenderOptions::default().with_bundled_fonts_only(true)
}

fn js_error(message: String) -> JsValue {
    js_sys::Error::new(&message).into()
}

fn to_js_error(error: oxoffice_xlsx::Error) -> JsValue {
    js_error(error.to_string())
}
