//! WebAssembly bindings for oxoffice-pptx.
//!
//! Rendering uses the bundled fonts only: a browser has no system fonts, and
//! the same presentation gives the same PDF and images everywhere.

#[cfg(feature = "render")]
use js_sys::{Array, Uint8Array};
use wasm_bindgen::prelude::*;

/// A PowerPoint-compatible presentation that can be opened, edited, and saved.
#[wasm_bindgen]
pub struct WasmPresentation {
    inner: oxoffice_pptx::Presentation,
}

#[wasm_bindgen]
impl WasmPresentation {
    /// Creates a new presentation from the bundled default template.
    #[wasm_bindgen(constructor)]
    pub fn new() -> Result<WasmPresentation, JsValue> {
        let inner = oxoffice_pptx::Presentation::new().map_err(to_js_error)?;
        Ok(Self { inner })
    }

    /// Opens a presentation from PPTX bytes.
    #[wasm_bindgen(js_name = "fromBytes")]
    pub fn from_bytes(data: &[u8]) -> Result<WasmPresentation, JsValue> {
        let inner = oxoffice_pptx::Presentation::from_bytes(data).map_err(to_js_error)?;
        Ok(Self { inner })
    }

    /// Serializes the complete presentation package.
    #[wasm_bindgen(js_name = "toBytes")]
    pub fn to_bytes(&self) -> Result<Vec<u8>, JsValue> {
        self.inner.to_bytes().map_err(to_js_error)
    }

    /// Returns the number of slides.
    #[wasm_bindgen(js_name = "slideCount")]
    pub fn slide_count(&self) -> u32 {
        self.inner.len() as u32
    }

    /// Returns the number of slide layouts the presentation offers.
    #[wasm_bindgen(js_name = "layoutCount")]
    pub fn layout_count(&self) -> u32 {
        self.inner.layout_count() as u32
    }

    /// Returns the name of a layout, 0-based, or an empty string when it has none.
    #[wasm_bindgen(js_name = "layoutName")]
    pub fn layout_name(&self, layout_index: u32) -> Result<String, JsValue> {
        if layout_index as usize >= self.inner.layout_count() {
            return Err(js_error(format!(
                "the presentation has no layout {layout_index}"
            )));
        }
        Ok(self
            .inner
            .layout_name(layout_index as usize)
            .unwrap_or_default()
            .to_owned())
    }

    /// Adds a slide from the zero-based layout index.
    #[wasm_bindgen(js_name = "addSlide")]
    pub fn add_slide(&mut self, layout_index: u32) -> Result<(), JsValue> {
        self.inner
            .add_slide(layout_index as usize)
            .map(|_| ())
            .map_err(to_js_error)
    }

    /// Adds a text box with `text` to a slide, 0-based. Position and size are
    /// in inches from the slide's top left corner.
    #[wasm_bindgen(js_name = "addTextBox")]
    pub fn add_text_box(
        &mut self,
        slide_index: u32,
        text: &str,
        left: f64,
        top: f64,
        width: f64,
        height: f64,
    ) -> Result<(), JsValue> {
        for (name, value) in [
            ("left", left),
            ("top", top),
            ("width", width),
            ("height", height),
        ] {
            if !value.is_finite() || value.abs() > MAX_INCHES {
                return Err(js_error(format!(
                    "the {name} of a text box is a number of inches between -{MAX_INCHES} and {MAX_INCHES}, not {value}"
                )));
            }
        }
        if width < 0.0 || height < 0.0 {
            return Err(js_error(format!(
                "the width and the height of a text box are not negative, not {width} and {height}"
            )));
        }
        let inches = oxoffice_pptx::Emu::from_inches;
        let mut slide = self
            .inner
            .slide_mut(slide_index as usize)
            .ok_or_else(|| js_error(format!("the presentation has no slide {slide_index}")))?;
        let mut shape = slide
            .add_textbox(inches(left), inches(top), inches(width), inches(height))
            .map_err(to_js_error)?;
        shape.set_text(text).map_err(to_js_error)
    }

    /// Replaces a literal text in every slide, keeping the formatting of the
    /// first run it starts in, and returns how many replacements were made.
    #[wasm_bindgen(js_name = "replaceText")]
    pub fn replace_text(&mut self, placeholder: &str, value: &str) -> u32 {
        self.inner.replace_text(placeholder, value) as u32
    }

    /// Returns the text of one slide, 0-based.
    #[wasm_bindgen(js_name = "slideText")]
    pub fn slide_text(&self, slide_index: u32) -> Result<String, JsValue> {
        self.inner
            .slide(slide_index as usize)
            .map(|slide| slide.text())
            .ok_or_else(|| js_error(format!("the presentation has no slide {slide_index}")))
    }

    /// Returns the text of every slide, one slide after the other, separated by a line break.
    #[wasm_bindgen(js_name = "getText")]
    pub fn get_text(&self) -> String {
        self.inner
            .slides()
            .map(|slide| slide.text())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The number of pages a render makes: one for each slide.
    #[wasm_bindgen(js_name = "pageCount")]
    pub fn page_count(&self) -> u32 {
        self.slide_count()
    }

    /// Renders the presentation to a deterministic PDF, with the bundled fonts.
    #[cfg(feature = "render")]
    #[wasm_bindgen(js_name = "toPdf")]
    pub fn to_pdf(&self) -> Result<Vec<u8>, JsValue> {
        self.inner.to_pdf_deterministic().map_err(to_js_error)
    }

    /// Renders one slide, 0-based, as PNG bytes at `dpi`: above 0 and at most
    /// 600 (72 is one pixel per point, 150 is a good screen size).
    #[cfg(feature = "render")]
    #[wasm_bindgen(js_name = "renderPage")]
    pub fn render_page(&self, slide_index: u32, dpi: f64) -> Result<Vec<u8>, JsValue> {
        oxoffice_pdf::check_image_dpi(dpi).map_err(js_error)?;
        self.inner
            .slide_png_deterministic(slide_index as usize, dpi)
            .map_err(to_js_error)?
            .ok_or_else(|| js_error(format!("the presentation has no slide {slide_index}")))
    }

    /// Renders every slide as PNG bytes at `dpi` (above 0, at most 600): an
    /// array of `Uint8Array`.
    #[cfg(feature = "render")]
    #[wasm_bindgen(js_name = "renderAllPages", unchecked_return_type = "Uint8Array[]")]
    pub fn render_all_pages(&self, dpi: f64) -> Result<Array, JsValue> {
        oxoffice_pdf::check_image_dpi(dpi).map_err(js_error)?;
        let pages = Array::new();
        for png in self
            .inner
            .slide_pngs_deterministic(dpi)
            .map_err(to_js_error)?
        {
            pages.push(&Uint8Array::from(png.as_slice()));
        }
        Ok(pages)
    }
}

/// The farthest, in inches, a text box may be placed or sized.
const MAX_INCHES: f64 = 1000.0;

fn js_error(message: String) -> JsValue {
    js_sys::Error::new(&message).into()
}

fn to_js_error(error: oxoffice_pptx::Error) -> JsValue {
    js_error(error.to_string())
}
