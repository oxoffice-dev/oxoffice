//! Render a workbook to PDF and PNG.
//!
//! The facade builds a plain `WorkbookInput` for the sheets it prints (the
//! cells of their printed ranges only) and `oxoffice-xlsx-layout` lays it out
//! on pages; `oxoffice-pdf` writes the PDF or rasterises a page. Fonts are
//! the embedded-free set docx has: caller fonts over the bundled ones, a
//! system font only for characters they lack, unless the options say
//! otherwise. The values drawn are the cached ones the file holds, unless they
//! are not known current: the render then calculates a copy first.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use oxoffice_layout::{Diagnostic, FontFile, FontManager, LayoutResult};
use oxoffice_numfmt::Locale;
use oxoffice_pdf::{RasterFormat, RasterOptions, RasterOutput};
use oxoffice_xlsx_calc::CalcOptions;
use oxoffice_xlsx_layout::{
    MAX_PAGES, Metrics, SheetInput, SheetKind as LayoutKind, WorkbookInput, page_box,
    page_estimate, printed_ranges,
};
use oxoffice_xlsx_oxml::resolved_style::ResolvedStyle;

use crate::DateSystem;
use crate::render_rules;
use crate::sheet::{SheetKind, SheetState};
use crate::{Error, Result, Workbook};

/// The most cells the printed ranges of one render may hold.
const MAX_PRINTED_CELLS: u64 = 10_000_000;
const MAX_DPI: f64 = 600.0;
/// What `RAND` is seeded with when a render calculates: a render of the same
/// file is the same every time. The generator wants a seed with bits set.
const RENDER_SEED: u64 = 0x9E37_79B9_7F4A_7C15;
const MAX_RASTER_BYTES: u64 = 256 * 1024 * 1024;

/// A sheet named by its name or its number from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SheetSelector {
    Name(String),
    Number(usize),
}

impl From<&str> for SheetSelector {
    fn from(name: &str) -> Self {
        SheetSelector::Name(name.to_owned())
    }
}

impl From<usize> for SheetSelector {
    fn from(number: usize) -> Self {
        SheetSelector::Number(number)
    }
}

/// Options of a render: the sheets and the fonts it may use.
///
/// Built from [`Default`] and set field by field, so that new options break
/// no caller.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct RenderOptions {
    /// The sheets to print, in the workbook's order; every visible sheet
    /// when empty.
    pub sheets: Vec<SheetSelector>,
    /// Resolve font families in the system fonts first, the bundled fonts as
    /// fallback. Exclusive with `bundled_fonts_only`.
    pub use_system_fonts: bool,
    /// Use the caller and bundled fonts only, never a system font: the
    /// render is the same on every machine, and characters they lack are
    /// drawn as empty boxes, which a diagnostic names.
    pub bundled_fonts_only: bool,
    /// The date `&D` and `&T` print in a header or footer, ISO 8601 (`2026-11-28`
    /// or `2026-11-28T15:27:00`). By default the workbook's last-modified date:
    /// the render never reads the clock, so the same file gives the same PDF.
    pub date: Option<String>,
    /// The file name `&F` prints, and the folder `&Z` prints. By default those
    /// of the path the workbook was opened from; nothing (and a diagnostic)
    /// when it was opened from bytes.
    pub file_name: Option<String>,
    pub file_folder: Option<String>,
    /// The locale the numbers and dates are written in, as a machine set to
    /// it shows them: its decimal and group separators, the short date of
    /// the built-in formats that follow the system (14, 22) and of
    /// `[$-F800]` and `[$-F400]`, and the month and day names of a date
    /// code that names no language. en-US by default; the format codes are
    /// read as always in their en-US form. `text`, `csv` and the cell texts
    /// stay en-US.
    pub locale: Locale,
}

impl RenderOptions {
    /// These options with `date` set.
    pub fn with_date(mut self, date: impl Into<String>) -> Self {
        self.date = Some(date.into());
        self
    }

    /// These options with `file_name` set.
    pub fn with_file_name(mut self, name: impl Into<String>) -> Self {
        self.file_name = Some(name.into());
        self
    }

    /// These options with `file_folder` set.
    pub fn with_file_folder(mut self, folder: impl Into<String>) -> Self {
        self.file_folder = Some(folder.into());
        self
    }

    /// These options with `locale` set.
    pub const fn with_locale(mut self, locale: Locale) -> Self {
        self.locale = locale;
        self
    }

    /// These options with `sheets` set.
    pub fn with_sheets(mut self, sheets: Vec<SheetSelector>) -> Self {
        self.sheets = sheets;
        self
    }

    /// These options with `use_system_fonts` set.
    pub const fn with_system_fonts(mut self, use_system_fonts: bool) -> Self {
        self.use_system_fonts = use_system_fonts;
        self
    }

    /// These options with `bundled_fonts_only` set.
    pub const fn with_bundled_fonts_only(mut self, bundled_fonts_only: bool) -> Self {
        self.bundled_fonts_only = bundled_fonts_only;
        self
    }
}

fn refused(message: impl Into<String>) -> Error {
    Error::Refused(message.into())
}

pub(crate) fn font_manager(files: &[FontFile], options: &RenderOptions) -> Result<FontManager> {
    if options.use_system_fonts && options.bundled_fonts_only {
        return Err(Error::InvalidArgument(
            "system fonts first and bundled fonts only exclude each other".to_owned(),
        ));
    }
    if options.use_system_fonts && !cfg!(feature = "system-fonts") {
        return Err(Error::InvalidArgument(
            "system fonts are not available in this build (the system-fonts feature is disabled)"
                .to_owned(),
        ));
    }
    let mut fonts = if options.use_system_fonts {
        FontManager::new()
    } else if options.bundled_fonts_only {
        FontManager::new_deterministic().map_err(|error| refused(format!("fonts: {error}")))?
    } else {
        FontManager::new_with_system_fallback()
            .map_err(|error| refused(format!("fonts: {error}")))?
    };
    fonts.load_additional_fonts(files);
    Ok(fonts)
}

/// The width of a digit of a font in whole pixels at 96 dpi
/// (`Metrics::digit_pixels`): what a column width is counted in. Measured
/// on the bundled faces, so that a width is the same on every machine, and
/// remembered for each font and size, as a workbook sets many widths and the
/// fonts load once. 7 (Calibri 11) for a size no font has.
pub(crate) fn digit_pixels(family: &str, size: f64) -> f64 {
    static DIGITS: LazyLock<Mutex<HashMap<(String, u64), f64>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    const DEFAULT: f64 = 7.0;
    if size <= 0.0 || !size.is_finite() {
        return DEFAULT;
    }
    let key = (family.to_ascii_lowercase(), size.to_bits());
    let mut known = DIGITS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(digit) = known.get(&key) {
        return *digit;
    }
    let options = RenderOptions::default().with_bundled_fonts_only(true);
    let Ok(mut fonts) = font_manager(&[], &options) else {
        return DEFAULT;
    };
    let digit = Metrics::new(&mut fonts).digit_pixels(family, size);
    known.insert(key, digit);
    digit
}

pub(crate) fn caller_font_files(fonts: &[(&str, &[u8])]) -> Vec<FontFile> {
    fonts
        .iter()
        .map(|(family, data)| FontFile {
            family: (*family).to_owned(),
            data: data.to_vec(),
        })
        .collect()
}

fn why_not_printed(kind: SheetKind, state: SheetState) -> Option<&'static str> {
    match (kind, state) {
        (_, SheetState::Hidden) => Some("hidden"),
        (_, SheetState::VeryHidden) => Some("very hidden"),
        (SheetKind::Dialogsheet, _) => Some("a dialog sheet"),
        (SheetKind::Macrosheet, _) => Some("a macro sheet"),
        _ => None,
    }
}

impl Workbook {
    /// The positions of the sheets to print, and the diagnostics about the
    /// ones left out.
    fn sheets_to_print(&self, options: &RenderOptions) -> Result<(Vec<usize>, Vec<String>)> {
        let names = || {
            self.sheets()
                .map(|sheet| sheet.name().to_owned())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut chosen: Vec<usize> = Vec::new();
        if options.sheets.is_empty() {
            chosen.extend(0..self.sheets.len());
        }
        for selector in &options.sheets {
            let position = match selector {
                SheetSelector::Number(number) => number
                    .checked_sub(1)
                    .filter(|position| *position < self.sheets.len())
                    .ok_or_else(|| {
                        Error::InvalidArgument(format!(
                            "there is no sheet {number}: the workbook has {} sheets ({})",
                            self.sheets.len(),
                            names()
                        ))
                    })?,
                SheetSelector::Name(name) => self
                    .sheet(name)
                    .map(|sheet| sheet.position())
                    .ok_or_else(|| {
                        Error::InvalidArgument(format!(
                            "there is no sheet named {name}: the sheets are {}",
                            names()
                        ))
                    })?,
            };
            if !chosen.contains(&position) {
                chosen.push(position);
            }
        }
        chosen.sort_unstable();
        let mut printed = Vec::new();
        let mut diagnostics = Vec::new();
        let mut left_out = Vec::new();
        for position in chosen {
            let sheet = &self.sheets[position];
            match why_not_printed(sheet.kind, sheet.state) {
                None => printed.push(position),
                Some(why) => {
                    left_out.push(format!("{} ({why})", sheet.name));
                    if matches!(sheet.kind, SheetKind::Dialogsheet | SheetKind::Macrosheet) {
                        diagnostics
                            .push(format!("sheet {} is {why} and is not printed", sheet.name));
                    }
                }
            }
        }
        if printed.is_empty() {
            return Err(refused(format!(
                "no sheet to print: {}; unhide a sheet or name another with --sheet",
                if left_out.is_empty() {
                    "the workbook has no sheet".to_owned()
                } else {
                    left_out.join(", ")
                }
            )));
        }
        Ok((printed, diagnostics))
    }

    /// The workbook's theme, for its charts.
    fn render_theme(&self) -> Option<Arc<oxoffice_drawing::theme::CT_OfficeStyleSheet>> {
        let part = self.related_part(oxoffice_opc::relationship::rel_types::THEME)?;
        let xml = self.package.get_part(&part)?;
        oxoffice_drawing::theme::CT_OfficeStyleSheet::from_xml(xml)
            .ok()
            .map(Arc::new)
    }

    /// The file name and folder `&F` and `&Z` print: the options', else those
    /// of the path the workbook was opened from.
    fn file_identity(&self, options: &RenderOptions) -> (Option<String>, Option<String>) {
        let from_path = self.source.as_ref().map(oxoffice_opc::OpenedSource::path);
        let name = options.file_name.clone().or_else(|| {
            from_path
                .and_then(|path| path.file_name())
                .map(|name| name.to_string_lossy().into_owned())
        });
        let folder = options.file_folder.clone().or_else(|| {
            from_path.and_then(|path| path.parent()).map(|folder| {
                let mut text = folder.to_string_lossy().into_owned();
                if !text.ends_with(std::path::MAIN_SEPARATOR) {
                    text.push(std::path::MAIN_SEPARATOR);
                }
                text
            })
        });
        (name, folder)
    }

    /// How a render calculates: `TODAY` and `NOW` read the date the render
    /// prints (`date`, else the file's last-modified date; a file with neither
    /// reads the system clock, as `calculate()` does), and `RAND` has a fixed
    /// seed.
    fn render_calc_options(&self, options: &RenderOptions) -> CalcOptions {
        let date = options.date.clone().or_else(|| {
            self.core_properties()
                .and_then(|core| core.modified.clone())
        });
        let now = date
            .as_deref()
            .and_then(oxoffice_xlsx_layout::parse_date)
            .map(|date| oxoffice_xlsx_calc::DateTime {
                year: date.year,
                month: date.month,
                day: date.day,
                hour: date.hour,
                minute: date.minute,
                second: 0,
                millisecond: 0,
            });
        CalcOptions {
            now,
            seed: Some(RENDER_SEED),
            ..CalcOptions::default()
        }
    }

    /// Lays the selected sheets out on pages, with caller fonts.
    ///
    /// The values drawn are the cached ones, except when they are not known
    /// current (the file asks for a calculation on open, or a formula holds
    /// no cached value): the render then calculates a copy of the workbook,
    /// and the workbook itself is left as it is. Only a formula that cannot
    /// be calculated is drawn with its producer's value, and counted.
    pub fn render_layout(
        &self,
        fonts: &[(&str, &[u8])],
        options: &RenderOptions,
    ) -> Result<LayoutResult> {
        if let Some(date) = &options.date
            && oxoffice_xlsx_layout::parse_date(date).is_none()
        {
            return Err(Error::InvalidArgument(format!(
                "the date {date:?} is not ISO 8601: write 2026-11-28 or 2026-11-28T15:27"
            )));
        }
        if self.render_needs_calculation() {
            let mut copy = self.clone();
            copy.calculate_for_render(self.render_calc_options(options));
            return copy.layout_of_values(fonts, options);
        }
        self.layout_of_values(fonts, options)
    }

    /// The layout of the values the workbook holds now.
    fn layout_of_values(
        &self,
        fonts: &[(&str, &[u8])],
        options: &RenderOptions,
    ) -> Result<LayoutResult> {
        let (positions, mut told) = self.sheets_to_print(options)?;
        let mut manager = font_manager(&caller_font_files(fonts), options)?;
        let normal: Arc<ResolvedStyle> = Arc::clone(&self.style_table()?.get(0).style);
        let (normal_name, normal_size) = (
            normal
                .font
                .name
                .clone()
                .unwrap_or_else(|| "Calibri".to_owned()),
            normal.font.size.unwrap_or(11.0),
        );
        let (digit, line) = {
            let mut metrics = Metrics::new(&mut manager);
            (
                metrics.digit_width(&normal_name, normal_size),
                metrics.line_height(&normal_name, normal_size, false, false),
            )
        };
        let mut sheets: Vec<SheetInput> = Vec::new();
        let mut estimate = 0usize;
        for position in &positions {
            let sheet = self.sheet_at(*position).expect("a sheet of the workbook");
            if sheet.kind() == SheetKind::Chartsheet {
                sheets.push(SheetInput {
                    name: sheet.name().to_owned(),
                    kind: LayoutKind::Chartsheet,
                    page_setup: sheet.page_setup()?,
                    drawings: sheet.render_drawings(true, options.locale)?,
                    chosen: !options.sheets.is_empty(),
                    ..SheetInput::default()
                });
                continue;
            }
            let input = sheet.render_records(options.locale)?;
            // A print area says what is printed; without one the rows the
            // sheet lists do, as far as they can be told before its cells.
            let ranges = if input.print_ranges.is_empty() {
                sheet.render_extent()?.into_iter().collect()
            } else {
                printed_ranges(&input)
            };
            if !ranges.is_empty() {
                let mut ignored = oxoffice_xlsx_layout::Diagnostics::default();
                let page = page_box(&input.page_setup, &input.name, &mut ignored);
                estimate += page_estimate(&input, &ranges, &page, digit, line);
                if estimate > MAX_PAGES {
                    return Err(refused(format!(
                        "more than {MAX_PAGES} pages to print: render fewer sheets (--sheet) or set a smaller print area"
                    )));
                }
            }
            sheets.push(input);
        }
        let mut budget = MAX_PRINTED_CELLS;
        let mut evaluator = None;
        for input in &mut sheets {
            if input.kind == LayoutKind::Worksheet {
                let sheet = self.sheet(&input.name).expect("a sheet of the workbook");
                input.cells = sheet.render_cells(&input.print_ranges, &mut budget)?;
                if !render_rules::needs_calculation(&input.conditional_formats) {
                    continue;
                }
                // The rules a formula decides, calculated for the cells the
                // sheet prints.
                if evaluator.is_none() {
                    evaluator = Some(self.evaluator(self.render_calc_options(options)));
                }
                let bounds = printed_ranges(input);
                match evaluator.as_ref().expect("an evaluator") {
                    Ok(evaluator) => render_rules::calculate_rules(
                        evaluator,
                        sheet.position(),
                        &mut input.conditional_formats,
                        &bounds,
                    ),
                    Err(error) => {
                        render_rules::leave_out(&mut input.conditional_formats, &error.to_string())
                    }
                }
            }
        }
        let core = self.core_properties();
        let (file_name, file_folder) = self.file_identity(options);
        // The styles the file defines, and the built-in ones its tables use.
        let styles = self.style_table()?;
        let mut table_styles = styles.table_styles().to_vec();
        for input in &sheets {
            for table in &input.tables {
                let name = &table.style.name;
                if !table_styles.iter().any(|style| style.name == *name)
                    && let Some(style) = crate::table_styles::builtin(name, styles)
                {
                    table_styles.push(style);
                }
            }
        }
        let input = WorkbookInput {
            sheets,
            normal,
            title: core
                .as_ref()
                .and_then(|core| core.title.clone())
                .filter(|title| !title.is_empty()),
            author: None,
            date: options
                .date
                .clone()
                .or_else(|| core.and_then(|core| core.modified.clone())),
            file_name,
            file_folder,
            theme: self.render_theme(),
            date_1904: self.date_system() == DateSystem::Date1904,
            indexed_colors: self.style_table()?.indexed_colors(),
            table_styles,
            locale: options.locale,
        };
        let mut result = oxoffice_xlsx_layout::layout(&input, &mut manager)
            .map_err(|error| refused(error.message))?;
        told.extend(
            result
                .diagnostics
                .drain(..)
                .map(|diagnostic| diagnostic.message),
        );
        result.diagnostics = told
            .into_iter()
            .map(|message| Diagnostic { message })
            .collect();
        // Each picture is named as the drawing names it.
        let mut names = std::collections::HashMap::new();
        for sheet in &input.sheets {
            for drawing in &sheet.drawings {
                if let oxoffice_xlsx_layout::DrawingContent::Picture { data, .. } = &drawing.content
                    && !drawing.anchor.name.is_empty()
                {
                    names
                        .entry(oxoffice_layout::MediaId::from_bytes(data))
                        .or_insert_with(|| drawing.anchor.name.clone());
                }
            }
        }
        let undrawn =
            oxoffice_pdf::undrawn_image_diagnostics_named(&result, &|id| names.get(&id).cloned());
        result.diagnostics.extend(undrawn);
        Ok(result)
    }

    /// The workbook as a PDF, and what the render approximated or left out.
    pub fn to_pdf_with_diagnostics(
        &self,
        fonts: &[(&str, &[u8])],
        options: &RenderOptions,
    ) -> Result<(Vec<u8>, Vec<Diagnostic>)> {
        let layout = self.render_layout(fonts, options)?;
        let bytes = oxoffice_pdf::render_to_pdf_checked(&layout)
            .map_err(|error| refused(error.to_string()))?;
        Ok((bytes, layout.diagnostics))
    }

    /// The workbook as a PDF.
    pub fn to_pdf(&self, options: &RenderOptions) -> Result<Vec<u8>> {
        self.to_pdf_with_diagnostics(&[], options)
            .map(|(bytes, _)| bytes)
    }

    /// How many pages the render has.
    pub fn page_count(&self, options: &RenderOptions) -> Result<usize> {
        Ok(self.render_layout(&[], options)?.pages.len())
    }

    /// The pages at the 0-based `pages`, as PNG images at `dpi`, with the
    /// render's diagnostics. A page past the last is refused, naming the
    /// page count, before any image is made.
    pub fn render_pages_with_diagnostics(
        &self,
        pages: &[usize],
        dpi: f64,
        fonts: &[(&str, &[u8])],
        options: &RenderOptions,
    ) -> Result<(Vec<Vec<u8>>, Vec<Diagnostic>)> {
        let layout = self.render_layout(fonts, options)?;
        let images = layout_pages_to_png(&layout, pages, dpi)?;
        let mut diagnostics = layout.diagnostics.clone();
        diagnostics.extend(oxoffice_pdf::raster_left_out_diagnostics(&layout, pages));
        Ok((images, diagnostics))
    }

    /// The page at the 0-based `page` as a PNG image, `None` past the last
    /// page.
    pub fn render_page_to_png(
        &self,
        page: usize,
        dpi: f64,
        options: &RenderOptions,
    ) -> Result<Option<Vec<u8>>> {
        let layout = self.render_layout(&[], options)?;
        if page >= layout.pages.len() {
            return Ok(None);
        }
        Ok(layout_pages_to_png(&layout, &[page], dpi)?.pop())
    }

    /// Every page as a PNG image at `dpi`.
    pub fn render_all_pages(&self, dpi: f64, options: &RenderOptions) -> Result<Vec<Vec<u8>>> {
        let layout = self.render_layout(&[], options)?;
        let all: Vec<usize> = (0..layout.pages.len()).collect();
        layout_pages_to_png(&layout, &all, dpi)
    }

    /// The pages at the 0-based `pages` as PNG images at `dpi`.
    pub fn render_pages(
        &self,
        pages: &[usize],
        dpi: f64,
        options: &RenderOptions,
    ) -> Result<Vec<Vec<u8>>> {
        self.render_pages_with_diagnostics(pages, dpi, &[], options)
            .map(|(images, _)| images)
    }
}

/// The resolution and the size of the images a render may make.
pub fn check_raster(layout: &LayoutResult, pages: &[usize], dpi: f64) -> Result<()> {
    if !dpi.is_finite() || dpi <= 0.0 || dpi > MAX_DPI {
        return Err(Error::InvalidArgument(format!(
            "the resolution is a number of dots per inch from above 0 to {MAX_DPI}, not {dpi}"
        )));
    }
    if let Some(page) = pages.iter().find(|page| **page >= layout.pages.len()) {
        return Err(Error::InvalidArgument(format!(
            "page {} does not exist: the render has {} pages",
            page + 1,
            layout.pages.len()
        )));
    }
    let scale = dpi / 72.0;
    let bytes = pages.iter().try_fold(0u64, |total, page| {
        let page = &layout.pages[*page];
        let size = (page.width * scale).ceil() as u64 * (page.height * scale).ceil() as u64 * 4;
        total.checked_add(size)
    });
    if bytes.is_none_or(|bytes| bytes > MAX_RASTER_BYTES) {
        return Err(refused(format!(
            "the images would exceed {MAX_RASTER_BYTES} bytes: lower the resolution or choose fewer pages"
        )));
    }
    Ok(())
}

/// The pages at the 0-based `pages` of a layout already made, as PNG images at
/// `dpi`: what `render_pages` and the bindings that hold the layout draw from,
/// so that a render is laid out once, with the fonts it was asked for.
pub fn layout_pages_to_png(
    layout: &LayoutResult,
    pages: &[usize],
    dpi: f64,
) -> Result<Vec<Vec<u8>>> {
    check_raster(layout, pages, dpi)?;
    pages
        .iter()
        .map(|page| {
            let options = RasterOptions {
                dpi,
                format: RasterFormat::Png {
                    transparent_background: false,
                },
            };
            match oxoffice_pdf::render_pages(layout, &[*page], options)
                .map_err(|error| refused(error.to_string()))?
            {
                RasterOutput::SeparatePages(mut images) if images.len() == 1 => {
                    Ok(images.remove(0))
                }
                _ => Err(refused(format!("page {} could not be drawn", page + 1))),
            }
        })
        .collect()
}
