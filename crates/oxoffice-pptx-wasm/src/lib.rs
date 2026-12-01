//! WebAssembly bindings for oxoffice-pptx.
//!
//! Rendering uses the bundled fonts only: a browser has no system fonts, and
//! the same presentation gives the same PDF and images everywhere.

use js_sys::Array;
#[cfg(feature = "render")]
use js_sys::Uint8Array;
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
                    "the {name} of a text box is a number of inches between -{MAX_INCHES} and {MAX_INCHES}, not {}",
                    show_number(value)
                )));
            }
        }
        if width < 0.0 || height < 0.0 {
            return Err(js_error(format!(
                "the width and the height of a text box are not negative, not {} and {}",
                show_number(width),
                show_number(height)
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

    /// Adds a chart to a slide: `kind` is `"bar"`, `"line"`, `"pie"`,
    /// `"doughnut"`, `"area"` or `"radar"`, the data is the categories and,
    /// for each series, its name and its values (`values[series][category]`),
    /// and the position and size are in inches. The chart is a live one, with
    /// its data in an embedded workbook, as PowerPoint makes it.
    #[wasm_bindgen(js_name = "addChart")]
    #[allow(clippy::too_many_arguments)]
    pub fn add_chart(
        &mut self,
        slide_index: u32,
        kind: &str,
        categories: Vec<String>,
        names: Vec<String>,
        #[wasm_bindgen(unchecked_param_type = "number[][]")] values: &Array,
        left: f64,
        top: f64,
        width: f64,
        height: f64,
    ) -> Result<(), JsValue> {
        let kind = match kind {
            "bar" => oxoffice_pptx::ChartKind::Bar,
            "line" => oxoffice_pptx::ChartKind::Line,
            "pie" => oxoffice_pptx::ChartKind::Pie,
            "doughnut" => oxoffice_pptx::ChartKind::Doughnut,
            "area" => oxoffice_pptx::ChartKind::Area,
            "radar" => oxoffice_pptx::ChartKind::Radar,
            other => {
                return Err(js_error(format!(
                    "a chart is \"bar\", \"line\", \"pie\", \"doughnut\", \"area\" or \"radar\", not \"{other}\""
                )));
            }
        };
        let series = chart_series(&categories, names, values)?;
        check_box(left, top, width, height)?;
        let inches = oxoffice_pptx::Emu::from_inches;
        let data = oxoffice_pptx::ChartData {
            categories,
            series,
            ..Default::default()
        };
        self.inner
            .add_chart(
                slide_index as usize,
                kind,
                inches(left),
                inches(top),
                inches(width),
                inches(height),
                &data,
            )
            .map(|_| ())
            .map_err(to_js_error)
    }

    /// Replaces the data of the first chart of a slide (categories, and for
    /// each series its name and its values), keeping its formatting.
    #[wasm_bindgen(js_name = "replaceChartData")]
    pub fn replace_chart_data(
        &mut self,
        slide_index: u32,
        categories: Vec<String>,
        names: Vec<String>,
        #[wasm_bindgen(unchecked_param_type = "number[][]")] values: &Array,
    ) -> Result<(), JsValue> {
        let series = chart_series(&categories, names, values)?;
        let slide = self
            .inner
            .slide(slide_index as usize)
            .ok_or_else(|| js_error(format!("the presentation has no slide {slide_index}")))?;
        // The facade addresses a chart by the id of its shape: the first graphic frame that is a chart.
        let found = slide
            .shapes()
            .filter(|shape| shape.kind() == oxoffice_pptx::ShapeKind::GraphicFrame)
            .filter_map(|shape| shape.non_visual_id())
            .find(|id| self.inner.chart_data(slide_index as usize, *id).is_ok());
        let id = found.ok_or_else(|| js_error(format!("the slide {slide_index} has no chart")))?;
        let (_, mut data) = self
            .inner
            .chart_data(slide_index as usize, id)
            .map_err(to_js_error)?;
        data.categories = categories;
        data.series = series;
        self.inner
            .replace_chart_data(slide_index as usize, id, &data)
            .map_err(to_js_error)
    }

    /// Moves a slide to a new position, both 0-based.
    #[wasm_bindgen(js_name = "moveSlide")]
    pub fn move_slide(&mut self, from: u32, to: u32) -> Result<(), JsValue> {
        self.inner
            .move_slide(from as usize, to as usize)
            .map_err(to_js_error)
    }

    /// Hides a slide from the slideshow, or shows it again.
    #[wasm_bindgen(js_name = "setSlideHidden")]
    pub fn set_slide_hidden(&mut self, slide_index: u32, hidden: bool) -> Result<(), JsValue> {
        self.inner
            .slide_mut(slide_index as usize)
            .ok_or_else(|| js_error(format!("the presentation has no slide {slide_index}")))?
            .set_hidden(hidden);
        Ok(())
    }

    /// Whether a slide is hidden from the slideshow.
    #[wasm_bindgen(js_name = "slideHidden")]
    pub fn slide_hidden(&self, slide_index: u32) -> Result<bool, JsValue> {
        self.inner
            .slide(slide_index as usize)
            .map(|slide| slide.hidden())
            .ok_or_else(|| js_error(format!("the presentation has no slide {slide_index}")))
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
        need_fonts()?;
        self.inner.to_pdf_deterministic().map_err(to_js_error)
    }

    /// Renders one slide, 0-based, as PNG bytes at `dpi`: above 0 and at most
    /// 600 (72 is one pixel per point, 150 is a good screen size).
    #[cfg(feature = "render")]
    #[wasm_bindgen(js_name = "renderPage")]
    pub fn render_page(&self, slide_index: u32, dpi: f64) -> Result<Vec<u8>, JsValue> {
        oxoffice_pdf::check_image_dpi(dpi).map_err(js_error)?;
        need_fonts()?;
        let (_, layout) = self.inner.render_deterministic().map_err(to_js_error)?;
        let index = slide_index as usize;
        let page = layout
            .pages
            .get(index)
            .ok_or_else(|| js_error(format!("the presentation has no slide {slide_index}")))?;
        oxoffice_pdf::check_image_budget([(index, page.width, page.height)], dpi)
            .map_err(js_error)?;
        oxoffice_pdf::render_page_to_png(&layout, index, dpi)
            .ok_or_else(|| js_error(format!("slide {slide_index} could not be drawn")))
    }

    /// Renders every slide as PNG bytes at `dpi` (above 0, at most 600): an
    /// array of `Uint8Array`. The slides are drawn one at a time.
    #[cfg(feature = "render")]
    #[wasm_bindgen(js_name = "renderAllPages", unchecked_return_type = "Uint8Array[]")]
    pub fn render_all_pages(&self, dpi: f64) -> Result<Array, JsValue> {
        oxoffice_pdf::check_image_dpi(dpi).map_err(js_error)?;
        need_fonts()?;
        let (_, layout) = self.inner.render_deterministic().map_err(to_js_error)?;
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
                .ok_or_else(|| js_error(format!("slide {index} could not be drawn")))?;
            pages.push(&Uint8Array::from(png.as_slice()));
        }
        Ok(pages)
    }
}

/// Gives the module the bundled fonts, which are not compiled into it: the
/// `families` and the font files `fonts` (`Uint8Array`s) in the order of the
/// package's `fonts/manifest.json`. The `oxoffice/fonts` module calls it; the
/// render functions need it.
#[cfg(feature = "render")]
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
#[cfg(feature = "render")]
#[wasm_bindgen(js_name = "fontsLoaded")]
pub fn fonts_loaded() -> bool {
    oxoffice_layout::bundled_fonts::bundled_fonts_available()
}

/// A render needs the fonts, which come from `oxoffice/fonts`.
#[cfg(feature = "render")]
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

/// The farthest, in inches, a text box may be placed or sized.
const MAX_INCHES: f64 = 1000.0;

/// The most categories and series a chart made from JavaScript may have.
const MAX_CHART_CATEGORIES: usize = 1_000;
const MAX_CHART_SERIES: usize = 50;

/// A position and a size in inches that are finite, at most `MAX_INCHES` and not negative as a size.
fn check_box(left: f64, top: f64, width: f64, height: f64) -> Result<(), JsValue> {
    for (name, value) in [
        ("left", left),
        ("top", top),
        ("width", width),
        ("height", height),
    ] {
        if !value.is_finite() || value.abs() > MAX_INCHES {
            return Err(js_error(format!(
                "the {name} of a chart is a number of inches between -{MAX_INCHES} and {MAX_INCHES}, not {}",
                show_number(value)
            )));
        }
    }
    if width <= 0.0 || height <= 0.0 {
        return Err(js_error(format!(
            "the width and the height of a chart are above 0, not {} and {}",
            show_number(width),
            show_number(height)
        )));
    }
    Ok(())
}

/// The series of a chart from the names and the `values[series][category]` of a call.
fn chart_series(
    categories: &[String],
    names: Vec<String>,
    values: &Array,
) -> Result<Vec<(String, Vec<f64>)>, JsValue> {
    if categories.is_empty()
        || categories.len() > MAX_CHART_CATEGORIES
        || names.is_empty()
        || names.len() > MAX_CHART_SERIES
    {
        return Err(js_error(format!(
            "a chart has 1 to {MAX_CHART_CATEGORIES} categories and 1 to {MAX_CHART_SERIES} series, not {} and {}",
            categories.len(),
            names.len()
        )));
    }
    if values.length() as usize != names.len() {
        return Err(js_error(
            "chart values take one list of numbers for each series".to_owned(),
        ));
    }
    names
        .into_iter()
        .zip(values.iter())
        .map(|(name, row)| {
            let row: Array = row.dyn_into().map_err(|_| {
                js_error("chart values take one list of numbers for each series".to_owned())
            })?;
            if row.length() as usize != categories.len() {
                return Err(js_error(format!(
                    "the series {name} has {} values for {} categories",
                    row.length(),
                    categories.len()
                )));
            }
            let numbers = row
                .iter()
                .map(|value| {
                    value
                        .as_f64()
                        .filter(|number| number.is_finite())
                        .ok_or_else(|| {
                            js_error(format!(
                                "the series {name} has a value that is not a finite number"
                            ))
                        })
                })
                .collect::<Result<Vec<f64>, JsValue>>()?;
            Ok((name, numbers))
        })
        .collect()
}

/// A number as JavaScript writes it (`Infinity`, not `inf`).
fn show_number(value: f64) -> String {
    if value.is_nan() {
        "NaN".to_owned()
    } else if value.is_infinite() {
        if value > 0.0 { "Infinity" } else { "-Infinity" }.to_owned()
    } else {
        value.to_string()
    }
}

fn js_error(message: String) -> JsValue {
    js_sys::Error::new(&message).into()
}

fn to_js_error(error: oxoffice_pptx::Error) -> JsValue {
    js_error(error.to_string())
}
