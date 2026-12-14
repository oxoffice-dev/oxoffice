//! CLI command implementations.

use std::collections::HashSet;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use oxoffice_cli_support::{
    ReplacementPair, StagedOutputSet, default_output_path, ensure_output_paths_allowed,
    ensure_output_paths_allowed_without_force, ensure_output_paths_available, json_envelope,
    parse_range, parse_replacement_map,
};
use oxoffice_pdf::{RasterFormat, RasterOptions, RasterOutput};
use oxoffice_pptx::{
    AutofitMode, Comment, CommentAuthor, CommentReply, CompatibilityTarget, HeaderFooter,
    HeaderFooterDate, HeaderFooterFlags, PptxRenderOptions, Presentation, ShapeKind, ShapeRef,
    SlideRef, TextFrameRef, TextParagraphRef, TextRunRef, Theme, ThemeFonts,
};
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Opens a presentation, with the password of `OXOFFICE_PASSWORD` when the
/// file is password-protected.
pub(crate) fn open_presentation<P: AsRef<Path>>(path: P) -> Result<Presentation> {
    match oxoffice_cli_support::input_password(path.as_ref())? {
        Some(password) => Ok(Presentation::open_encrypted(path, &password)?),
        None => Ok(Presentation::open(path)?),
    }
}

/// The bytes of `presentation` to write, saved for the class of `output` (or as
/// opened when `None`): password-protected when `--encrypt` is given, or when
/// it was opened with a password and `--decrypt` is not.
fn output_bytes(presentation: &Presentation, output: Option<&Path>) -> Result<Vec<u8>> {
    let plain = match output {
        Some(output) => presentation.to_bytes_for_path(output)?,
        None => presentation.to_bytes()?,
    };
    match oxoffice_cli_support::output_password(presentation.is_password_protected())? {
        Some(password) => Ok(oxoffice_opc::OpcPackage::encrypt_bytes(&plain, &password)?),
        None => Ok(plain),
    }
}

const MAX_RASTER_PIXELS: u64 = 8_000_000;
const MAX_LCS_CELLS: usize = 1_000_000;
const THUMBNAIL_WIDTH: f64 = 320.0;

pub struct ImageOptions<'a> {
    pub font_dir: Option<&'a Path>,
    /// Never a system font, as `PptxRenderOptions::bundled_fonts_only`.
    pub bundled_fonts_only: bool,
    pub slides: Option<&'a str>,
    pub quality: u8,
    pub transparent: bool,
    /// Fail with exit code 3 when the render left content out.
    pub strict: bool,
}

/// Which slides `render` draws and how, beyond `--slide`.
#[derive(Default)]
pub struct SlideView<'a> {
    /// `--changed-from`: the slides that differ from this version.
    pub changed_from: Option<&'a Path>,
    /// `--max-slides`: the most slides `--changed-from` draws as separate
    /// images.
    pub max_slides: usize,
    /// `--contact-sheet`: one image of the selected slides.
    pub contact_sheet: bool,
    /// `--columns` of the contact sheet, 0 to choose.
    pub columns: usize,
    /// `--max-size` of the contact sheet, in pixels.
    pub max_size: u32,
}

/// The render options the image and PDF commands ask for.
fn render_options(image: &ImageOptions<'_>) -> PptxRenderOptions {
    PptxRenderOptions::default().with_bundled_fonts_only(image.bundled_fonts_only)
}

pub fn inspect(file: &Path, as_json: bool) -> Result<()> {
    let presentation = open_presentation(file)?;
    let size = presentation.slide_size();
    let core = presentation.core_properties();

    if as_json {
        let slides = presentation
            .slides()
            .map(|slide| {
                json!({
                    "id": slide.id(),
                    "name": slide.name(),
                    "hidden": slide.hidden(),
                    "shapes": slide.shapes().len(),
                    "shape_details": slide
                        .shapes()
                        .enumerate()
                        .map(|(index, shape)| shape_json(index, shape))
                        .collect::<Vec<_>>(),
                })
            })
            .collect::<Vec<_>>();
        let value = json_envelope(json!({
            "file": file.display().to_string(),
            "slides": presentation.len(),
            "layouts": presentation.layout_count(),
            "slide_number_start": presentation.slide_number_start()?,
            "masters": masters_json(&presentation)?,
            "slide_size": size.map(|(width, height)| json!({
                "width_emu": width.0,
                "height_emu": height.0,
            })),
            "metadata": {
                "title": core.and_then(|value| value.title.as_deref()),
                "creator": core.and_then(|value| value.creator.as_deref()),
                "subject": core.and_then(|value| value.subject.as_deref()),
                "description": core.and_then(|value| value.description.as_deref()),
                "keywords": core.and_then(|value| value.keywords.as_deref()),
                "last_modified_by": core.and_then(|value| value.last_modified_by.as_deref()),
                "created": core.and_then(|value| value.created.as_deref()),
                "modified": core.and_then(|value| value.modified.as_deref()),
                "category": core.and_then(|value| value.category.as_deref()),
                "content_status": core.and_then(|value| value.content_status.as_deref()),
                "identifier": core.and_then(|value| value.identifier.as_deref()),
                "language": core.and_then(|value| value.language.as_deref()),
                "last_printed": core.and_then(|value| value.last_printed.as_deref()),
                "revision": core.and_then(|value| value.revision.as_deref()),
                "version": core.and_then(|value| value.version.as_deref()),
            },
            "slide_details": slides,
        }))?;
        writeln!(io::stdout(), "{}", serde_json::to_string_pretty(&value)?)?;
        return Ok(());
    }

    let mut stdout = io::stdout().lock();
    writeln!(stdout, "File: {}", file.display())?;
    print_masters(&mut stdout, &presentation)?;
    writeln!(stdout, "Slides: {}", presentation.len())?;
    writeln!(stdout, "Layouts: {}", presentation.layout_count())?;
    if let Some((width, height)) = size {
        writeln!(stdout, "Slide size: {} x {} EMU", width.0, height.0)?;
    }
    writeln!(stdout)?;
    writeln!(stdout, "Metadata:")?;
    if let Some(core) = core {
        if let Some(value) = core.title.as_deref() {
            writeln!(stdout, "  Title: {value}")?;
        }
        if let Some(value) = core.creator.as_deref() {
            writeln!(stdout, "  Creator: {value}")?;
        }
        if let Some(value) = core.subject.as_deref() {
            writeln!(stdout, "  Subject: {value}")?;
        }
        if let Some(value) = core.description.as_deref() {
            writeln!(stdout, "  Description: {value}")?;
        }
        if let Some(value) = core.keywords.as_deref() {
            writeln!(stdout, "  Keywords: {value}")?;
        }
        if let Some(value) = core.last_modified_by.as_deref() {
            writeln!(stdout, "  Last modified by: {value}")?;
        }
        if let Some(value) = core.created.as_deref() {
            writeln!(stdout, "  Created: {value}")?;
        }
        if let Some(value) = core.modified.as_deref() {
            writeln!(stdout, "  Modified: {value}")?;
        }
        if let Some(value) = core.category.as_deref() {
            println!("  Category: {value}");
        }
        if let Some(value) = core.content_status.as_deref() {
            println!("  Content status: {value}");
        }
        if let Some(value) = core.identifier.as_deref() {
            println!("  Identifier: {value}");
        }
        if let Some(value) = core.language.as_deref() {
            println!("  Language: {value}");
        }
        if let Some(value) = core.last_printed.as_deref() {
            println!("  Last printed: {value}");
        }
        if let Some(value) = core.revision.as_deref() {
            println!("  Revision: {value}");
        }
        if let Some(value) = core.version.as_deref() {
            println!("  Version: {value}");
        }
        if core == &oxoffice_pptx::CoreProperties::default() {
            writeln!(stdout, "  (none)")?;
        }
    } else {
        writeln!(stdout, "  (none)")?;
    }
    writeln!(stdout)?;
    for (index, slide) in presentation.slides().enumerate() {
        writeln!(
            stdout,
            "Slide {}: id={}, name={}, hidden={}, shapes={}",
            index + 1,
            slide.id(),
            slide.name().unwrap_or(""),
            slide.hidden(),
            slide.shapes().len()
        )?;
    }
    Ok(())
}

pub fn text(file: &Path, as_json: bool, notes: bool) -> Result<()> {
    let presentation = open_presentation(file)?;
    if as_json {
        let slides = presentation
            .slides()
            .enumerate()
            .map(|(index, slide)| {
                let mut paragraphs = Vec::new();
                for (shape_index, shape) in slide.shapes().enumerate() {
                    let path = [path_segment("shape", shape_index)];
                    collect_shape_paragraphs(shape, &path, &mut paragraphs);
                }
                json!({
                    "slide": index + 1,
                    "id": slide.id(),
                    "paragraphs": paragraphs,
                    "notes": slide.notes_text(),
                })
            })
            .collect::<Vec<_>>();
        return print_json(json!({ "slides": slides }));
    }
    let mut stdout = io::stdout().lock();
    for slide in presentation.slides() {
        writeln!(stdout, "{}", slide.text())?;
        if notes {
            print_notes(slide)?;
        }
    }
    Ok(())
}

fn path_segment(kind: &str, index: usize) -> Value {
    json!({ "kind": kind, "index": index })
}

fn collect_shape_paragraphs(shape: ShapeRef<'_>, path: &[Value], output: &mut Vec<Value>) {
    if let Some(frame) = shape.text_frame() {
        collect_frame_paragraphs(shape, frame, path, output);
    }
    if let Some(table) = shape.table() {
        for row in 0..table.row_count() {
            for column in 0..table.column_count() {
                let Some(cell) = table.cell(row, column) else {
                    continue;
                };
                if let Some(frame) = cell.text_frame() {
                    let mut cell_path = path.to_vec();
                    cell_path.push(path_segment("row", row));
                    cell_path.push(path_segment("cell", column));
                    collect_frame_paragraphs(shape, frame, &cell_path, output);
                }
            }
        }
    }
    for (index, child) in shape.children().enumerate() {
        let mut child_path = path.to_vec();
        child_path.push(path_segment("shape", index));
        collect_shape_paragraphs(child, &child_path, output);
    }
}

fn collect_frame_paragraphs(
    shape: ShapeRef<'_>,
    frame: TextFrameRef<'_>,
    path: &[Value],
    output: &mut Vec<Value>,
) {
    for index in 0..frame.paragraph_count() {
        let Some(paragraph) = frame.paragraph(index) else {
            continue;
        };
        let mut paragraph_path = path.to_vec();
        paragraph_path.push(path_segment("paragraph", index));
        let mut value = paragraph_json(paragraph);
        value["path"] = Value::from(paragraph_path);
        value["shape_id"] = json!(shape.non_visual_id());
        output.push(value);
    }
}

fn shape_json(index: usize, shape: ShapeRef<'_>) -> Value {
    let frame = shape.text_frame();
    json!({
        "index": index,
        "id": shape.non_visual_id(),
        "name": shape.non_visual_name(),
        "kind": shape_kind_label(shape.kind()),
        "placeholder": shape.placeholder_idx().map(|idx| json!({
            "type": shape.placeholder_type(),
            "idx": idx,
        })),
        "position": shape.position().map(|(left, top)| json!({
            "left_emu": left.0,
            "top_emu": top.0,
        })),
        "size": shape.size().map(|(width, height)| json!({
            "width_emu": width.0,
            "height_emu": height.0,
        })),
        "rotation_degrees": shape.rotation().map(|rotation| rotation.to_degrees()),
        "autofit": frame.and_then(|frame| frame.autofit_mode()).map(autofit_label),
        "paragraphs": frame.map(|frame| {
            (0..frame.paragraph_count())
                .filter_map(|index| {
                    let mut value = paragraph_json(frame.paragraph(index)?);
                    value["index"] = json!(index);
                    Some(value)
                })
                .collect::<Vec<_>>()
        }),
        "table": shape.table().map(|table| json!({
            "rows": table.row_count(),
            "columns": table.column_count(),
        })),
        "children": shape
            .children()
            .enumerate()
            .map(|(index, child)| shape_json(index, child))
            .collect::<Vec<_>>(),
    })
}

fn paragraph_json(paragraph: TextParagraphRef<'_>) -> Value {
    let runs = (0..paragraph.run_count())
        .filter_map(|index| {
            let run = paragraph.run(index)?;
            Some(json!({
                "index": index,
                "text": run.text(),
                "formatting": run_formatting_json(run),
            }))
        })
        .collect::<Vec<_>>();
    json!({
        "level": paragraph.level(),
        "text": paragraph.text(),
        "runs": runs,
    })
}

fn run_formatting_json(run: TextRunRef<'_>) -> Value {
    let Some(properties) = run.properties() else {
        return Value::Null;
    };
    json!({
        "bold": properties.bold,
        "italic": properties.italic,
        "underline": properties.underline.map(|underline| underline.as_str()),
        "font": run.font_name(),
        "size_points": run.font_size().map(|size| f64::from(size) / 100.0),
        "color": run.font_color(),
    })
}

fn shape_kind_label(kind: ShapeKind) -> &'static str {
    match kind {
        ShapeKind::Shape => "shape",
        ShapeKind::Picture => "picture",
        ShapeKind::GraphicFrame => "graphic-frame",
        ShapeKind::Group => "group",
        ShapeKind::Connector => "connector",
        ShapeKind::AlternateContent => "alternate-content",
    }
}

fn autofit_label(mode: AutofitMode) -> &'static str {
    match mode {
        AutofitMode::None => "none",
        AutofitMode::Normal => "normal",
        AutofitMode::Shape => "shape",
    }
}

fn print_notes(slide: SlideRef<'_>) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    for line in slide.notes_text().unwrap_or_default().lines() {
        let line = normalize_outline_text(line);
        if !line.is_empty() {
            writeln!(stdout, "Notes: {line}")?;
        }
    }
    Ok(())
}

fn print_json(payload: Value) -> Result<()> {
    writeln!(
        io::stdout(),
        "{}",
        serde_json::to_string_pretty(&json_envelope(payload)?)?
    )?;
    Ok(())
}

/// One file `convert`, `render` or `thumbnail` wrote, for their `--json`
/// records: its path, the one-based slides it holds when it holds slides, and
/// its size.
fn written_json(path: &Path, slides: Option<&[usize]>, bytes: usize) -> Value {
    let mut record = json!({"path": path.display().to_string(), "bytes": bytes});
    if let Some(slides) = slides {
        record["slides"] = json!(slides);
    }
    record
}

/// The `--json` record of `convert`, `render` and `thumbnail`: the input, the
/// output format, the resolution of a raster output, and the files written.
fn converted_json(file: &Path, format: &str, dpi: Option<f64>, outputs: Vec<Value>) -> Value {
    let mut record = json!({
        "file": file.display().to_string(),
        "format": format,
        "outputs": outputs,
    });
    if let Some(dpi) = dpi {
        record["dpi"] = json!(dpi);
    }
    record
}

/// Puts the render's notes in a `--json` record, as `diagnostics`: the lines
/// printed on standard error.
fn with_diagnostics(mut record: Value, diagnostics: &[oxoffice_layout::Diagnostic]) -> Value {
    record["diagnostics"] = json!(
        diagnostics
            .iter()
            .map(|diagnostic| diagnostic.message.as_str())
            .collect::<Vec<_>>()
    );
    record
}

/// `--strict`: an error, after the output is written, when a note says the
/// render left content out.
fn check_strict(strict: bool, diagnostics: &[oxoffice_layout::Diagnostic]) -> Result<()> {
    Ok(oxoffice_cli_support::check_strict(
        strict,
        diagnostics
            .iter()
            .map(|diagnostic| diagnostic.message.as_str()),
    )?)
}

/// The name a record gives an image format, one spelling for each.
fn format_name(extension: &str) -> &str {
    match extension {
        "jpg" => "jpeg",
        other => other,
    }
}

fn write_render_diagnostics(diagnostics: &[oxoffice_layout::Diagnostic]) -> Result<()> {
    let mut stderr = io::stderr().lock();
    for diagnostic in diagnostics {
        let message = &diagnostic.message;
        if message.starts_with("unresolved member ")
            || (message.starts_with("slide ") && message.contains(" incomplete: "))
        {
            writeln!(stderr, "Warning: {message}")?;
        } else {
            writeln!(stderr, "{message}")?;
        }
    }
    Ok(())
}

pub fn convert_semantic(
    file: &Path,
    format: &str,
    output: Option<&Path>,
    force: bool,
    options: oxoffice_pptx::PresentationTextExportOptions,
    as_json: bool,
) -> Result<()> {
    let presentation = open_presentation(file)?;
    let result = match format {
        "html" => presentation.to_html_with_options(&options)?,
        "md" => presentation.to_markdown_with_options(&options)?,
        _ => return Err("semantic export requires html or md".into()),
    };
    let output = output
        .map(Path::to_path_buf)
        .unwrap_or_else(|| default_output_path(file, format));
    let directory = output
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut outputs = result
        .assets
        .into_iter()
        .map(|(name, bytes)| (directory.join(name), bytes))
        .collect::<Vec<_>>();
    outputs.push((output.clone(), result.text.into_bytes()));
    let paths = outputs
        .iter()
        .map(|(path, _)| path.clone())
        .collect::<Vec<_>>();
    ensure_output_paths_allowed(&paths, file, force)?;
    // The document is the last output, after the images it refers to.
    let mut written = outputs
        .iter()
        .map(|(path, bytes)| written_json(path, None, bytes.len()))
        .collect::<Vec<_>>();
    let document = written.pop().expect("the document is an output");
    stage_and_publish(&outputs, force)?;
    for diagnostic in result.diagnostics {
        eprintln!("Semantic export: {diagnostic}");
    }
    if as_json {
        let mut record = converted_json(file, format, None, vec![document]);
        record["assets"] = json!(written);
        return print_json(record);
    }
    println!("Written to {}", output.display());
    Ok(())
}

pub fn convert(
    file: &Path,
    format: &str,
    output: Option<&Path>,
    force: bool,
    dpi: f64,
    image: ImageOptions<'_>,
    as_json: bool,
) -> Result<()> {
    validate_dpi(dpi)?;
    let presentation = open_presentation(file)?;
    let fonts = image
        .font_dir
        .map(oxoffice_layout::FontFile::from_dir)
        .transpose()?
        .unwrap_or_default();
    let font_refs = fonts
        .iter()
        .map(|font| (font.family.as_str(), font.data.as_slice()))
        .collect::<Vec<_>>();
    let image_format = parse_image_format(format, image.quality, image.transparent);
    let extension = match (format, image_format.as_ref()) {
        ("pdf", _) => "pdf",
        (_, Ok((_, extension))) => extension,
        (other, Err(_)) => {
            return Err(format!(
                "Unknown format: {other}. Supported: pdf, png, jpeg, tiff, html, md"
            )
            .into());
        }
    };
    let output = output
        .map(Path::to_path_buf)
        .unwrap_or_else(|| default_output_path(file, extension));
    // Several PNG or JPEG slides are written under numbered names, so those
    // outputs are checked once the slides are selected.
    if !matches!(format, "png" | "jpg" | "jpeg") {
        ensure_output_paths_allowed(std::slice::from_ref(&output), file, force)?;
    }
    let mut written = Vec::new();
    let mut stdout = io::stdout().lock();
    match format {
        "pdf" => {
            let (bytes, diagnostics) =
                presentation.to_pdf_with_diagnostics(&font_refs, render_options(&image))?;
            let slides = (1..=presentation.len()).collect::<Vec<_>>();
            written.push(written_json(&output, Some(&slides), bytes.len()));
            stage_and_publish(&[(output.clone(), bytes)], force)?;
            write_render_diagnostics(&diagnostics)?;
            if as_json {
                drop(stdout);
                print_json(with_diagnostics(
                    converted_json(file, "pdf", None, written),
                    &diagnostics,
                ))?;
            } else {
                writeln!(stdout, "Written to {}", output.display())?;
            }
            check_strict(image.strict, &diagnostics)?;
        }
        "png" | "jpg" | "jpeg" | "tif" | "tiff" => {
            if presentation.is_empty() {
                return Err("cannot convert a presentation with no slides to an image".into());
            }
            let selected = selected_zero_based_slides(presentation.len(), image.slides)?;
            // Only the selected slides are laid out: page k is slide selected[k].
            let mut layout = presentation.render_slides_layout_with_options(
                &selected,
                &font_refs,
                render_options(&image),
            )?;
            if layout.pages.len() != selected.len() {
                return Err(format!(
                    "rendered {} image pages for {} slides",
                    layout.pages.len(),
                    selected.len()
                )
                .into());
            }
            for page in &layout.pages {
                validate_raster_dimensions(page.width, page.height, dpi)?;
            }
            let positions = (0..selected.len()).collect::<Vec<_>>();
            let raster_notes = oxoffice_pdf::raster_left_out_diagnostics(&layout, &positions);
            layout.diagnostics.extend(raster_notes);
            let (format, extension) = image_format?;
            match format {
                RasterFormat::Tiff => {
                    let output_bytes = oxoffice_pdf::render_pages(
                        &layout,
                        &positions,
                        RasterOptions { dpi, format },
                    )?;
                    let RasterOutput::MultiPageTiff(tiff) = output_bytes else {
                        return Err("TIFF render did not produce one stream".into());
                    };
                    let slides = selected.iter().map(|index| index + 1).collect::<Vec<_>>();
                    written.push(written_json(&output, Some(&slides), tiff.len()));
                    stage_and_publish(&[(output.clone(), tiff)], force)?;
                    if !as_json {
                        writeln!(stdout, "Written to {}", output.display())?;
                    }
                }
                RasterFormat::Png { .. } | RasterFormat::Jpeg { .. } => {
                    let output_paths =
                        convert_separate_output_paths(&output, extension, selected.len());
                    ensure_output_paths_allowed(&output_paths, file, force)?;
                    let mut staged = StagedOutputSet::with_replace_existing(force);
                    // The files are numbered in the order of the selection,
                    // as `docx convert` numbers pages; each line names the
                    // slide its file holds.
                    let mut rendered = Vec::with_capacity(selected.len());
                    for ((position, index), path) in
                        positions.iter().zip(&selected).zip(output_paths.iter())
                    {
                        let image = render_one_raster_page(
                            &layout,
                            *position,
                            RasterOptions { dpi, format },
                        )?;
                        staged.stage_bytes(path, &image)?;
                        written.push(written_json(path, Some(&[index + 1]), image.len()));
                        rendered.push((index + 1, path.clone()));
                    }
                    staged.publish()?;
                    if !as_json {
                        for (slide, path) in rendered {
                            writeln!(stdout, "Slide {slide} -> {}", path.display())?;
                        }
                    }
                }
            }
            write_render_diagnostics(&layout.diagnostics)?;
            if as_json {
                drop(stdout);
                print_json(with_diagnostics(
                    converted_json(file, format_name(extension), Some(dpi), written),
                    &layout.diagnostics,
                ))?;
            }
            check_strict(image.strict, &layout.diagnostics)?;
        }
        _ => unreachable!(),
    }
    Ok(())
}

/// Compare the text of each slide of two presentations. Between two slides
/// the longest common subsequence matches, the slides of the first file are
/// removed and those of the second added; `--json` pairs them in order as
/// changed slides, as `docx diff --json` pairs paragraphs.
pub fn diff(file_a: &Path, file_b: &Path, as_json: bool) -> Result<()> {
    let presentation_a = open_presentation(file_a)?;
    let presentation_b = open_presentation(file_b)?;
    let text_a = presentation_a
        .slides()
        .map(|slide| slide.text())
        .collect::<Vec<_>>();
    let text_b = presentation_b
        .slides()
        .map(|slide| slide.text())
        .collect::<Vec<_>>();
    let common = longest_common_subsequence(&text_a, &text_b)?;
    // Each gap between two matched slides: the zero-based slides of the
    // first file it removes, then those of the second it adds.
    let mut gaps: Vec<(Vec<usize>, Vec<usize>)> = Vec::new();
    let mut a = 0;
    let mut b = 0;
    for value in &common {
        let mut gap = (Vec::new(), Vec::new());
        while text_a.get(a) != Some(value) {
            gap.0.push(a);
            a += 1;
        }
        while text_b.get(b) != Some(value) {
            gap.1.push(b);
            b += 1;
        }
        gaps.push(gap);
        a += 1;
        b += 1;
    }
    gaps.push(((a..text_a.len()).collect(), (b..text_b.len()).collect()));

    if as_json {
        let side = |slide: Option<&usize>, text: &[String]| {
            slide.map_or((Value::Null, Value::Null), |slide| {
                (json!((slide + 1).to_string()), json!(text[*slide]))
            })
        };
        let (mut changed, mut added, mut removed) = (0, 0, 0);
        let mut differences = Vec::new();
        for (gone, new) in &gaps {
            for index in 0..gone.len().max(new.len()) {
                let (old, new) = (gone.get(index), new.get(index));
                let change = match (old, new) {
                    (Some(_), Some(_)) => {
                        changed += 1;
                        "changed"
                    }
                    (None, Some(_)) => {
                        added += 1;
                        "added"
                    }
                    (Some(_), None) => {
                        removed += 1;
                        "removed"
                    }
                    (None, None) => unreachable!("a change has at least one side"),
                };
                let (location_a, text_a) = side(old, &text_a);
                let (location_b, text_b) = side(new, &text_b);
                differences.push(json!({
                    "change": change,
                    "story": "slide",
                    "location_a": location_a,
                    "text_a": text_a,
                    "location_b": location_b,
                    "text_b": text_b,
                }));
            }
        }
        return print_json(json!({
            "file_a": file_a.display().to_string(),
            "file_b": file_b.display().to_string(),
            "scope": "slide-text",
            "changed": changed,
            "added": added,
            "removed": removed,
            "differences": differences,
            "not_compared": Vec::<String>::new(),
        }));
    }

    let mut stdout = io::stdout().lock();
    for (gone, new) in &gaps {
        for slide in gone {
            writeln!(stdout, "- [{}] {}", slide + 1, text_a[*slide])?;
        }
        for slide in new {
            writeln!(stdout, "+ [{}] {}", slide + 1, text_b[*slide])?;
        }
    }
    Ok(())
}

fn longest_common_subsequence(a: &[String], b: &[String]) -> Result<Vec<String>> {
    let rows = a
        .len()
        .checked_add(1)
        .ok_or("first slide count is too large to diff")?;
    let columns = b
        .len()
        .checked_add(1)
        .ok_or("second slide count is too large to diff")?;
    let cells = rows
        .checked_mul(columns)
        .ok_or("slide diff LCS matrix size overflowed")?;
    if cells > MAX_LCS_CELLS {
        return Err(format!(
            "slide diff requires {cells} LCS cells, which exceeds the 1,000,000 LCS cell limit"
        )
        .into());
    }
    let mut lengths = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for a_index in 1..=a.len() {
        for b_index in 1..=b.len() {
            lengths[a_index][b_index] = if a[a_index - 1] == b[b_index - 1] {
                lengths[a_index - 1][b_index - 1] + 1
            } else {
                lengths[a_index - 1][b_index].max(lengths[a_index][b_index - 1])
            };
        }
    }
    let mut result = Vec::new();
    let mut a_index = a.len();
    let mut b_index = b.len();
    while a_index > 0 && b_index > 0 {
        if a[a_index - 1] == b[b_index - 1] {
            result.push(a[a_index - 1].clone());
            a_index -= 1;
            b_index -= 1;
        } else if lengths[a_index - 1][b_index] >= lengths[a_index][b_index - 1] {
            a_index -= 1;
        } else {
            b_index -= 1;
        }
    }
    result.reverse();
    Ok(result)
}

pub fn replace(
    file: &Path,
    pair: Option<(String, String)>,
    map: Option<&Path>,
    expect: Option<usize>,
    output: &Path,
    as_json: bool,
) -> Result<()> {
    ensure_output_paths_available(&[output.to_path_buf()])?;
    ensure_output_paths_allowed_without_force(&[output.to_path_buf()], file)?;
    let pairs = match (pair, map) {
        (Some((placeholder, value)), None) => vec![ReplacementPair {
            placeholder,
            value,
            expect,
        }],
        (None, Some(map)) if expect.is_none() => parse_replacement_map(
            &std::fs::read_to_string(map).map_err(oxoffice_cli_support::io_at(map))?,
        )?,
        _ => return Err("give -p and -v, or --map without --expect".into()),
    };
    let refs = pairs
        .iter()
        .map(|p| (p.placeholder.as_str(), p.value.as_str(), p.expect))
        .collect::<Vec<_>>();
    let mut presentation = open_presentation(file)?;
    let counts = presentation.try_replace_all_expected(&refs)?.map_err(|m| {
        format!(
            "pair {}: expected {} replacement(s) of \"{}\", found {}{}, nothing written",
            m.index + 1,
            m.expected,
            m.placeholder,
            m.found,
            m.near_miss_note()
        )
    })?;
    for (index, (pair, count)) in pairs.iter().zip(&counts).enumerate() {
        if *count == 0 && pair.expect.is_none() {
            return Err(format!(
                "pair {}: no replacements found for \"{}\", nothing written; say that none is expected with \"expect\": 0 (--expect 0)",
                index + 1,
                pair.placeholder
            )
            .into());
        }
    }
    let total = counts
        .iter()
        .try_fold(0usize, |sum, count| sum.checked_add(*count))
        .ok_or("replacement total overflows")?;
    let entries = pairs.iter().zip(&counts).enumerate().map(|(index,(p,count))|json!({"index":index,"placeholder":p.placeholder,"value":p.value,"count":count,"expected":p.expect})).collect::<Vec<_>>();
    publish_presentation(&presentation, output)?;
    if as_json {
        return mutation_record(
            true,
            "replace",
            json!({"mode":"literal","pairs":entries,"total_count":total}),
            output,
        );
    }
    let mut stdout = io::stdout().lock();
    for (pair, count) in pairs.iter().zip(&counts) {
        writeln!(
            stdout,
            "Replaced {count} occurrence(s) of \"{}\" -> \"{}\"",
            pair.placeholder, pair.value
        )?;
    }
    writeln!(stdout, "Written to {}", output.display())?;
    Ok(())
}

pub fn validate(file: &Path, as_json: bool) -> Result<bool> {
    let issues = oxoffice_pptx::validate_presentation_file(file)?;
    if as_json {
        // Every issue fails the validation: they are the errors, and a
        // presentation has no warnings, as `docx validate --json` words it.
        let errors = issues.iter().map(ToString::to_string).collect::<Vec<_>>();
        let record = json_envelope(json!({
            "file": file.display().to_string(),
            "valid": issues.is_empty(),
            "errors": errors,
            "warnings": Vec::<String>::new(),
        }))?;
        if let Err(error) = writeln!(io::stdout(), "{}", serde_json::to_string_pretty(&record)?)
            && error.kind() != io::ErrorKind::BrokenPipe
        {
            return Err(error.into());
        }
        return Ok(issues.is_empty());
    }
    for issue in &issues {
        eprintln!("{issue}");
    }
    if issues.is_empty() {
        // A reader that closes standard output early, as `| head` does, does
        // not change the verdict.
        if let Err(error) = writeln!(io::stdout(), "Validation passed: {}", file.display())
            && error.kind() != io::ErrorKind::BrokenPipe
        {
            return Err(error.into());
        }
    } else {
        eprintln!("Validation failed with {} issue(s)", issues.len());
    }
    Ok(issues.is_empty())
}

/// `validate --fix -o OUT`: writes the fixed deck and prints what was fixed
/// and what was left; true when nothing is left.
pub fn validate_fix(file: &Path, output: &Path, as_json: bool) -> Result<bool> {
    let report = oxoffice_pptx::fix_presentation_file(file, output)?;
    Ok(oxoffice_cli_support::print_fix_report(
        file,
        output,
        &report,
        as_json,
        &mut io::stdout(),
        &mut io::stderr(),
    )?)
}

#[allow(clippy::too_many_arguments)]
pub fn render(
    file: &Path,
    output: Option<&Path>,
    force: bool,
    dpi: f64,
    format: &str,
    image: ImageOptions<'_>,
    view: SlideView<'_>,
    as_json: bool,
) -> Result<()> {
    validate_dpi(dpi)?;
    let presentation = open_presentation(file)?;
    let fonts = image
        .font_dir
        .map(oxoffice_layout::FontFile::from_dir)
        .transpose()?
        .unwrap_or_default();
    let font_refs = fonts
        .iter()
        .map(|font| (font.family.as_str(), font.data.as_slice()))
        .collect::<Vec<_>>();
    let (format, extension) = parse_image_format(format, image.quality, image.transparent)?;
    let mut selected = selected_zero_based_slides(presentation.len(), image.slides)?;
    let output = output.unwrap_or_else(|| Path::new("."));
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    // Comparing and labelling need every slide laid out, so that page k is
    // slide k; otherwise only the selected slides are laid out and page k is
    // slide selected[k].
    let whole = view.changed_from.is_some() || view.contact_sheet;
    let all = (0..presentation.len()).collect::<Vec<_>>();
    let mut layout = presentation.render_slides_layout_with_options(
        if whole { &all } else { &selected },
        &font_refs,
        render_options(&image),
    )?;
    let mut selection_record = None;
    if let Some(from) = view.changed_from {
        let other = open_presentation(from)?;
        let other_layout = if other.is_empty() {
            oxoffice_layout::LayoutResult::new(Vec::new(), Vec::new(), None, Vec::new())
        } else {
            let others = (0..other.len()).collect::<Vec<_>>();
            other.render_slides_layout_with_options(&others, &font_refs, render_options(&image))?
        };
        let changes = oxoffice_pdf::changed_pages(&other_layout, &layout);
        let mut notes = Vec::new();
        if changes.old_page_count != changes.page_count {
            notes.push(format!(
                "{} has {} slides, this deck {}: slides are compared by position",
                from.display(),
                changes.old_page_count,
                changes.page_count
            ));
        }
        let list = |slides: &[usize]| {
            slides
                .iter()
                .map(|slide| (slide + 1).to_string())
                .collect::<Vec<_>>()
                .join(", ")
        };
        notes.push(if changes.changed.is_empty() {
            format!("No slide differs ({} slides)", changes.page_count)
        } else {
            format!(
                "{} of {} slides differ: {}",
                changes.changed.len(),
                changes.page_count,
                list(&changes.changed)
            )
        });
        if changes.old_page_count > changes.page_count {
            let removed = (changes.page_count..changes.old_page_count).collect::<Vec<_>>();
            notes.push(format!(
                "{} slide(s) of the other version are removed: {}",
                removed.len(),
                list(&removed)
            ));
        }
        let mut record = json!({
            "removed": (changes.page_count..changes.old_page_count).map(|s| s + 1).collect::<Vec<_>>(),
            "mode": "changed-from", "from": from.display().to_string(),
            "slide_count": changes.page_count, "from_slide_count": changes.old_page_count,
            "changed": changes.changed.iter().map(|s| s + 1).collect::<Vec<_>>(),
        });
        selected = changes.changed;
        let cap = view.max_slides.max(1);
        if !view.contact_sheet && selected.len() > cap {
            notes.push(format!(
                "Drawing the first {cap} of {} slides (--max-slides raises it)",
                selected.len()
            ));
            record["capped_to"] = json!(cap);
            selected.truncate(cap);
        }
        if !as_json {
            for note in &notes {
                println!("{note}");
            }
        }
        selection_record = Some(record);
    }
    let positions = if whole {
        selected.clone()
    } else {
        (0..selected.len()).collect::<Vec<_>>()
    };
    for (position, index) in positions.iter().zip(&selected) {
        let page = layout
            .pages
            .get(*position)
            .ok_or_else(|| format!("slide {} has no rendered page", index + 1))?;
        validate_raster_dimensions(page.width, page.height, dpi)?;
    }
    let raster_notes = oxoffice_pdf::raster_left_out_diagnostics(&layout, &positions);
    layout.diagnostics.extend(raster_notes);
    let with_selection = |mut record: Value| {
        if let Some(selection) = &selection_record {
            record["selection"] = selection.clone();
        }
        record
    };
    if selected.is_empty() {
        // `--changed-from` found no slide that differs: nothing to draw.
        if as_json {
            return print_json(with_selection(converted_json(
                file,
                format_name(extension),
                Some(dpi),
                Vec::new(),
            )));
        }
        return Ok(());
    }
    if view.contact_sheet {
        if !matches!(format, RasterFormat::Png { .. }) {
            return Err("--contact-sheet writes a PNG".into());
        }
        let sheet = oxoffice_pdf::render_contact_sheet(
            &layout,
            &positions,
            oxoffice_pdf::ContactSheetOptions {
                dpi,
                columns: view.columns,
                max_width: view.max_size,
                max_height: view.max_size,
            },
        )?;
        let path = output.join(format!("{stem}_contact.png"));
        ensure_output_paths_allowed(std::slice::from_ref(&path), file, force)?;
        std::fs::create_dir_all(output)?;
        let slides = selected.iter().map(|index| index + 1).collect::<Vec<_>>();
        let mut record = written_json(&path, Some(&slides), sheet.png.len());
        record["width"] = json!(sheet.width);
        record["height"] = json!(sheet.height);
        record["columns"] = json!(sheet.columns);
        stage_and_publish(&[(path.clone(), sheet.png)], force)?;
        if !as_json {
            println!(
                "Contact sheet of {} slide(s), {} x {} px, {} column(s) -> {}",
                slides.len(),
                sheet.width,
                sheet.height,
                sheet.columns,
                path.display()
            );
        }
        write_render_diagnostics(&layout.diagnostics)?;
        if as_json {
            print_json(with_diagnostics(
                with_selection(converted_json(file, "png", Some(dpi), vec![record])),
                &layout.diagnostics,
            ))?;
        }
        return check_strict(image.strict, &layout.diagnostics);
    }
    let mut written = Vec::new();
    let mut stdout = io::stdout().lock();
    match format {
        RasterFormat::Tiff => {
            let path = output.join(format!("{stem}.tiff"));
            ensure_output_paths_allowed(std::slice::from_ref(&path), file, force)?;
            let output_bytes =
                oxoffice_pdf::render_pages(&layout, &positions, RasterOptions { dpi, format })?;
            let RasterOutput::MultiPageTiff(tiff) = output_bytes else {
                return Err("TIFF render did not produce one stream".into());
            };
            std::fs::create_dir_all(output)?;
            let slides = selected.iter().map(|index| index + 1).collect::<Vec<_>>();
            written.push(written_json(&path, Some(&slides), tiff.len()));
            stage_and_publish(&[(path.clone(), tiff)], force)?;
            if !as_json {
                writeln!(stdout, "Written to {}", path.display())?;
            }
        }
        RasterFormat::Png { .. } | RasterFormat::Jpeg { .. } => {
            let output_paths = selected
                .iter()
                .map(|index| {
                    let one_based = index + 1;
                    output.join(format!("{stem}_slide{one_based}.{extension}"))
                })
                .collect::<Vec<_>>();
            std::fs::create_dir_all(output)?;
            ensure_output_paths_allowed(&output_paths, file, force)?;
            let mut staged = StagedOutputSet::with_replace_existing(force);
            let mut rendered = Vec::with_capacity(selected.len());
            for ((position, index), path) in
                positions.iter().zip(&selected).zip(output_paths.iter())
            {
                let one_based = index + 1;
                let image =
                    render_one_raster_page(&layout, *position, RasterOptions { dpi, format })?;
                staged.stage_bytes(path, &image)?;
                written.push(written_json(path, Some(&[one_based]), image.len()));
                rendered.push((one_based, path.clone()));
            }
            staged.publish()?;
            if !as_json {
                for (one_based, path) in rendered {
                    writeln!(stdout, "Slide {one_based} -> {}", path.display())?;
                }
            }
        }
    }
    write_render_diagnostics(&layout.diagnostics)?;
    if as_json {
        drop(stdout);
        print_json(with_diagnostics(
            with_selection(converted_json(
                file,
                format_name(extension),
                Some(dpi),
                written,
            )),
            &layout.diagnostics,
        ))?;
    }
    check_strict(image.strict, &layout.diagnostics)
}

pub fn thumbnail(
    file: &Path,
    output: Option<&Path>,
    force: bool,
    font_dir: Option<&Path>,
    bundled_fonts_only: bool,
    as_json: bool,
) -> Result<()> {
    let fonts = font_dir
        .map(oxoffice_layout::FontFile::from_dir)
        .transpose()?
        .unwrap_or_default();
    let font_refs = fonts
        .iter()
        .map(|font| (font.family.as_str(), font.data.as_slice()))
        .collect::<Vec<_>>();
    let presentation = open_presentation(file)?;
    if presentation.is_empty() {
        return Err("cannot thumbnail a presentation with no slides".into());
    }
    let output = output
        .map(Path::to_path_buf)
        .unwrap_or_else(|| default_output_path(file, "png"));
    ensure_output_paths_allowed(std::slice::from_ref(&output), file, force)?;
    let layout = presentation.render_slides_layout_with_options(
        &[0],
        &font_refs,
        PptxRenderOptions::default().with_bundled_fonts_only(bundled_fonts_only),
    )?;
    let page = layout
        .pages
        .first()
        .ok_or("slide one has no rendered page")?;
    if !page.width.is_finite() || page.width <= 0.0 {
        return Err("slide one has an invalid rendered width".into());
    }
    let dpi = (THUMBNAIL_WIDTH - 1e-9) * 72.0 / page.width;
    validate_raster_dimensions(page.width, page.height, dpi)?;
    let png = oxoffice_pdf::render_page_to_png(&layout, 0, dpi)
        .ok_or("slide one did not rasterize for thumbnail")?;
    let written = written_json(&output, Some(&[1]), png.len());
    stage_and_publish(&[(output.clone(), png)], force)?;
    write_render_diagnostics(&layout.diagnostics)?;
    if as_json {
        return print_json(converted_json(file, "png", Some(dpi), vec![written]));
    }
    writeln!(io::stdout(), "Written to {}", output.display())?;
    Ok(())
}

/// Lists every shape of one slide or of all, depth first in z-order, a group
/// before the shapes inside it.
pub fn shapes(file: &Path, slide: Option<usize>, as_json: bool) -> Result<()> {
    let presentation = open_presentation(file)?;
    let only = slide
        .map(|slide| slide_index(&presentation, slide))
        .transpose()?;
    let mut slides = Vec::new();
    let mut stdout = io::stdout().lock();
    for (index, slide) in presentation.slides().enumerate() {
        if only.is_some_and(|only| only != index) {
            continue;
        }
        if !as_json {
            writeln!(stdout, "Slide {}", index + 1)?;
        }
        let mut shapes = Vec::new();
        for (path, shape) in slide.shapes().walk() {
            if as_json {
                shapes.push(json!({
                    "path": path,
                    "depth": path.len() - 1,
                    "id": shape.non_visual_id(),
                    "name": shape.non_visual_name(),
                    "kind": shape_kind_label(shape.kind()),
                    "position": shape.position().map(|(left, top)| json!({
                        "left_emu": left.0,
                        "top_emu": top.0,
                    })),
                    "size": shape.size().map(|(width, height)| json!({
                        "width_emu": width.0,
                        "height_emu": height.0,
                    })),
                    "text": shape.text(),
                }));
                continue;
            }
            write!(
                stdout,
                "{}{} {} {:?}",
                "  ".repeat(path.len()),
                shape
                    .non_visual_id()
                    .map_or_else(|| "-".to_owned(), |id| id.to_string()),
                shape_kind_label(shape.kind()),
                shape.non_visual_name().unwrap_or_default(),
            )?;
            if let (Some((left, top)), Some((width, height))) = (shape.position(), shape.size()) {
                write!(
                    stdout,
                    " at {},{} size {}x{}",
                    left.0, top.0, width.0, height.0
                )?;
            }
            match shape.text().filter(|text| !text.is_empty()) {
                Some(text) if text.chars().count() > 50 => {
                    let start: String = text.chars().take(50).collect();
                    writeln!(stdout, " {:?}", format!("{start}..."))?;
                }
                Some(text) => writeln!(stdout, " {text:?}")?,
                None => writeln!(stdout)?,
            }
        }
        if as_json {
            slides.push(json!({ "slide": index + 1, "id": slide.id(), "shapes": shapes }));
        }
    }
    if as_json {
        print_json(json!({ "slides": slides }))?;
    }
    Ok(())
}

pub fn outline(file: &Path, as_json: bool, notes: bool) -> Result<()> {
    let presentation = open_presentation(file)?;
    let mut slides = Vec::new();
    let mut stdout = io::stdout().lock();
    for (index, slide) in presentation.slides().enumerate() {
        let title_shape = slide.title();
        let title = normalize_outline_text(
            &title_shape
                .and_then(|shape| shape.text())
                .unwrap_or_default(),
        );
        let mut items = Vec::new();
        for shape in slide.shapes() {
            if title_shape == Some(shape) {
                continue;
            }
            collect_shape_outline(shape, &mut items);
        }
        if as_json {
            slides.push(json!({
                "slide": index + 1,
                "id": slide.id(),
                "title": (!title.is_empty()).then_some(title),
                "items": items
                    .into_iter()
                    .map(|(level, text)| json!({ "level": level, "text": text }))
                    .collect::<Vec<_>>(),
                "notes": slide.notes_text(),
            }));
            continue;
        }
        if title.is_empty() {
            writeln!(stdout, "Slide {}", index + 1)?;
        } else {
            writeln!(stdout, "Slide {}: {title}", index + 1)?;
        }
        for (level, text) in items {
            writeln!(stdout, "{}- {text}", "  ".repeat(level as usize))?;
        }
        if notes {
            print_notes(slide)?;
        }
    }
    if as_json {
        print_json(json!({ "slides": slides }))?;
    }
    Ok(())
}

fn collect_shape_outline(shape: ShapeRef<'_>, items: &mut Vec<(u8, String)>) {
    if let Some(frame) = shape.text_frame() {
        collect_frame_outline(frame, items);
    }
    if let Some(table) = shape.table() {
        for row in 0..table.row_count() {
            for column in 0..table.column_count() {
                let Some(cell) = table.cell(row, column) else {
                    continue;
                };
                if cell.is_spanned() {
                    continue;
                }
                if let Some(frame) = cell.text_frame() {
                    collect_frame_outline(frame, items);
                }
            }
        }
    }
    for child in shape.children() {
        collect_shape_outline(child, items);
    }
}

fn collect_frame_outline(frame: TextFrameRef<'_>, items: &mut Vec<(u8, String)>) {
    for index in 0..frame.paragraph_count() {
        let Some(paragraph) = frame.paragraph(index) else {
            continue;
        };
        let text = normalize_outline_text(&paragraph.text());
        if !text.is_empty() {
            items.push((paragraph.level(), text));
        }
    }
}

fn normalize_outline_text(text: &str) -> String {
    text.trim().replace(['\r', '\n', '\u{000b}'], " ")
}

/// Author, text, and creation time of a new comment or reply.
pub struct CommentInput<'a> {
    pub author: &'a str,
    pub initials: Option<&'a str>,
    pub text: &'a str,
    pub date: &'a str,
}

/// One modern comment or reply, flattened in slide and thread order.
struct CommentEntry<'a> {
    slide: usize,
    id: &'a str,
    parent_id: Option<&'a str>,
    author_id: &'a str,
    date: &'a str,
    status: Option<&'a str>,
    text: String,
}

/// Lists modern comments, each followed by its replies, in slide order,
/// then classic ones.
pub fn comment_list(file: &Path, as_json: bool) -> Result<()> {
    let presentation = open_presentation(file)?;
    let entries = comment_entries(&presentation);
    let classic = classic_comment_entries(&presentation)?;
    if as_json {
        let mut records = entries
            .iter()
            .map(|entry| {
                let author = comment_author(&presentation, entry.author_id);
                json!({
                    "slide": entry.slide,
                    "id": entry.id,
                    "format": "modern",
                    "author": author.map(|author| author.name.as_str()),
                    "initials": author.and_then(|author| author.initials.as_deref()),
                    "date": entry.date,
                    "text": entry.text,
                    "parent_id": entry.parent_id,
                    "resolved": entry.status == Some("resolved"),
                    "status": entry.status,
                })
            })
            .collect::<Vec<_>>();
        records.extend(classic.iter().map(|entry| {
            json!({
                "slide": entry.slide,
                "id": entry.id,
                "format": "classic",
                "author": entry.author,
                "initials": entry.initials,
                "date": entry.date,
                "text": entry.text,
                "parent_id": entry.parent_id,
                "resolved": false,
                "status": null,
                "position": [entry.position.0, entry.position.1],
            })
        }));
        return print_json(json!({ "comments": records }));
    }
    let mut stdout = io::stdout().lock();
    if entries.is_empty() && classic.is_empty() {
        writeln!(stdout, "(no comments)")?;
    }
    for entry in &entries {
        writeln!(
            stdout,
            "{}\t{}\t{}\t{}\t{}",
            entry.slide,
            entry.id,
            comment_author(&presentation, entry.author_id).map_or("", |author| &author.name),
            entry
                .status
                .filter(|status| *status != "active")
                .unwrap_or("open"),
            entry.text.replace('\n', " ")
        )?;
    }
    for entry in &classic {
        writeln!(
            stdout,
            "{}\t{}\t{}\tclassic\t{}",
            entry.slide,
            entry.id,
            entry.author,
            entry.text.replace('\n', " ")
        )?;
    }
    Ok(())
}

struct ClassicEntry {
    slide: usize,
    id: String,
    parent_id: Option<String>,
    author: String,
    initials: String,
    date: Option<String>,
    text: String,
    position: (i64, i64),
}

/// The id a classic comment is listed by: `classic:<author id>:<idx>`.
fn classic_id(author_id: u32, idx: u32) -> String {
    format!("classic:{author_id}:{idx}")
}

fn classic_comment_entries(presentation: &Presentation) -> Result<Vec<ClassicEntry>> {
    let authors = presentation.classic_comment_authors()?;
    let mut entries = Vec::new();
    for slide in 0..presentation.len() {
        for comment in presentation.classic_comments(slide)? {
            let author = authors.iter().find(|author| author.id == comment.author_id);
            entries.push(ClassicEntry {
                slide: slide + 1,
                id: classic_id(comment.author_id, comment.idx),
                parent_id: comment
                    .parent
                    .map(|(author_id, idx)| classic_id(author_id, idx)),
                author: author.map_or_else(String::new, |author| author.name.clone()),
                initials: author.map_or_else(String::new, |author| author.initials.clone()),
                date: comment.date,
                text: comment.text,
                position: comment.position,
            });
        }
    }
    Ok(entries)
}

/// Converts every modern comment to a classic one and publishes the
/// complete presentation atomically.
pub fn comment_convert_classic(file: &Path, output: &Path, as_json: bool) -> Result<()> {
    ensure_output_paths_available(&[output.to_path_buf()])?;
    let mut presentation = open_presentation(file)?;
    let converted = presentation.convert_comments_to_classic()?;
    publish_presentation(&presentation, output)?;
    if as_json {
        let records = converted
            .iter()
            .map(|comment| {
                json!({
                    "slide": comment.slide + 1,
                    "id": comment.id,
                    "parent_id": comment.parent_id,
                    "classic_id": classic_id(comment.author_id, comment.idx),
                    "losses": comment.losses.iter().map(|loss| json!({
                        "kind": loss.kind(),
                        "message": loss.to_string(),
                    })).collect::<Vec<_>>(),
                })
            })
            .collect::<Vec<_>>();
        return mutation_record(true, "convert", json!({ "converted": records }), output);
    }
    let mut stdout = io::stdout().lock();
    writeln!(
        stdout,
        "Converted {} comment(s) to classic",
        converted.len()
    )?;
    for comment in &converted {
        for loss in &comment.losses {
            writeln!(
                stdout,
                "slide {}: {}: {loss}",
                comment.slide + 1,
                comment.id
            )?;
        }
    }
    writeln!(stdout, "Written to {}", output.display())?;
    Ok(())
}

/// Lists what the target application drops or shows differently.
pub fn check(file: &Path, target: &str, as_json: bool) -> Result<()> {
    let target =
        CompatibilityTarget::from_name(target).ok_or_else(|| format!("unknown target {target}"))?;
    let presentation = open_presentation(file)?;
    let items = presentation.compatibility_report(target)?;
    if as_json {
        let records = items
            .iter()
            .map(|item| {
                json!({
                    "kind": item.kind.name(),
                    "slide": item.slide.map(|slide| slide + 1),
                    "part": item.part,
                    "shape_id": item.shape_id,
                    "shape_name": item.shape_name,
                    "count": item.count,
                    "message": item.message(),
                    "hint": item.hint(),
                })
            })
            .collect::<Vec<_>>();
        return print_json(json!({
            "file": file.display().to_string(),
            "target": target.name(),
            "items": records,
        }));
    }
    let mut stdout = io::stdout().lock();
    if items.is_empty() {
        writeln!(stdout, "(nothing {} shows differently)", target.name())?;
    }
    for item in &items {
        writeln!(stdout, "{item}")?;
    }
    Ok(())
}

/// Adds one modern comment and publishes the complete presentation atomically.
pub fn comment_add(
    file: &Path,
    slide: usize,
    input: CommentInput<'_>,
    output: &Path,
    as_json: bool,
) -> Result<()> {
    ensure_output_paths_available(&[output.to_path_buf()])?;
    let mut presentation = open_presentation(file)?;
    if slide == 0 || slide > presentation.len() {
        return Err(format!(
            "slide {slide} is out of range for {} slides",
            presentation.len()
        )
        .into());
    }
    let author_id = comment_author_id(&mut presentation, input.author, input.initials)?;
    let id = next_comment_guid(&presentation);
    let comment = Comment::new(id.as_str(), author_id, input.date, input.text)?;
    presentation.add_comment(slide - 1, comment)?;
    publish_presentation(&presentation, output)?;
    mutation_record(
        as_json,
        "add",
        json!({ "comment_id": id, "slide": slide }),
        output,
    )
}

/// Adds one reply to a thread and publishes the complete presentation atomically.
pub fn comment_reply(
    file: &Path,
    parent_id: &str,
    input: CommentInput<'_>,
    output: &Path,
    as_json: bool,
) -> Result<()> {
    ensure_output_paths_available(&[output.to_path_buf()])?;
    let mut presentation = open_presentation(file)?;
    let slide = thread_slide(&presentation, parent_id)?;
    let author_id = comment_author_id(&mut presentation, input.author, input.initials)?;
    let id = next_comment_guid(&presentation);
    let reply = CommentReply::new(id.as_str(), author_id, input.date, input.text)?;
    presentation.reply_to_comment(slide - 1, parent_id, reply)?;
    publish_presentation(&presentation, output)?;
    mutation_record(
        as_json,
        "reply",
        json!({ "comment_id": id, "parent_id": parent_id, "slide": slide }),
        output,
    )
}

/// Resolves one comment thread and publishes the complete presentation atomically.
pub fn comment_resolve(file: &Path, id: &str, output: &Path, as_json: bool) -> Result<()> {
    ensure_output_paths_available(&[output.to_path_buf()])?;
    let mut presentation = open_presentation(file)?;
    let slide = thread_slide(&presentation, id)?;
    presentation.resolve_comment(slide - 1, id)?;
    publish_presentation(&presentation, output)?;
    mutation_record(
        as_json,
        "resolve",
        json!({ "comment_id": id, "slide": slide }),
        output,
    )
}

/// Removes one thread or reply and publishes the complete presentation atomically.
pub fn comment_remove(file: &Path, id: &str, output: &Path, as_json: bool) -> Result<()> {
    ensure_output_paths_available(&[output.to_path_buf()])?;
    let mut presentation = open_presentation(file)?;
    let (slide, _) = locate_comment(&presentation, id)?;
    presentation.remove_comment(slide - 1, id)?;
    publish_presentation(&presentation, output)?;
    mutation_record(
        as_json,
        "remove",
        json!({ "comment_id": id, "slide": slide }),
        output,
    )
}

fn comment_entries(presentation: &Presentation) -> Vec<CommentEntry<'_>> {
    let mut entries = Vec::new();
    for slide_index in 0..presentation.len() {
        for comment in presentation.comments(slide_index).unwrap_or_default() {
            entries.push(CommentEntry {
                slide: slide_index + 1,
                id: &comment.id,
                parent_id: None,
                author_id: &comment.author_id,
                date: &comment.created,
                status: comment.status.as_deref(),
                text: comment.text(),
            });
            for reply in comment.replies() {
                entries.push(CommentEntry {
                    slide: slide_index + 1,
                    id: &reply.id,
                    parent_id: Some(&comment.id),
                    author_id: &reply.author_id,
                    date: &reply.created,
                    status: reply.status.as_deref(),
                    text: reply.text(),
                });
            }
        }
    }
    entries
}

fn comment_author<'a>(
    presentation: &'a Presentation,
    author_id: &str,
) -> Option<&'a CommentAuthor> {
    presentation
        .comment_authors()
        .iter()
        .find(|author| author.id == author_id)
}

/// Returns the one-based slide and the thread id of the comment or reply `id`.
fn locate_comment<'a>(
    presentation: &'a Presentation,
    id: &str,
) -> Result<(usize, Option<&'a str>)> {
    comment_entries(presentation)
        .into_iter()
        .find(|entry| entry.id == id)
        .map(|entry| (entry.slide, entry.parent_id))
        .ok_or_else(|| format!("comment id {id} does not exist").into())
}

/// Returns the one-based slide of the thread whose top-level comment is `id`.
fn thread_slide(presentation: &Presentation, id: &str) -> Result<usize> {
    match locate_comment(presentation, id)? {
        (slide, None) => Ok(slide),
        (_, Some(thread)) => Err(format!("comment id {id} is a reply in thread {thread}").into()),
    }
}

/// Returns the id of the author named `name`, adding that author when absent.
///
/// A new author records the display name as `userId` and `None` as
/// `providerId`, as PowerPoint does for an author without an online account.
fn comment_author_id(
    presentation: &mut Presentation,
    name: &str,
    initials: Option<&str>,
) -> Result<String> {
    if let Some(author) = presentation
        .comment_authors()
        .iter()
        .find(|author| author.name == name)
    {
        return Ok(author.id.clone());
    }
    let id = next_comment_guid(presentation);
    presentation.add_comment_author(CommentAuthor::new(
        id.as_str(),
        name,
        initials,
        name,
        "None",
    )?)?;
    Ok(id)
}

/// Returns the first sequential GUID no comment author, comment, or reply uses.
///
/// Sequential ids keep command output reproducible without a clock or a
/// random source.
fn next_comment_guid(presentation: &Presentation) -> String {
    let used = presentation
        .comment_authors()
        .iter()
        .map(|author| author.id.to_ascii_uppercase())
        .chain(
            comment_entries(presentation)
                .into_iter()
                .map(|entry| entry.id.to_ascii_uppercase()),
        )
        .collect::<HashSet<_>>();
    (1_u64..)
        .map(|index| format!("{{00000000-0000-4000-8000-{index:012X}}}"))
        .find(|id| !used.contains(id))
        .expect("a finite set of used ids leaves a sequential id free")
}

fn publish_presentation(presentation: &Presentation, output: &Path) -> Result<()> {
    stage_and_publish(
        &[(
            output.to_path_buf(),
            output_bytes(presentation, Some(output))?,
        )],
        false,
    )
}

/// Prints a schema-1 operation record, or the action and the output path.
fn mutation_record(as_json: bool, action: &str, mut record: Value, output: &Path) -> Result<()> {
    if !as_json {
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "{action}")?;
        writeln!(stdout, "Written to {}", output.display())?;
        return Ok(());
    }
    record["action"] = json!(action);
    record["output"] = json!(output.display().to_string());
    print_json(record)
}

fn validate_dpi(dpi: f64) -> Result<()> {
    if !dpi.is_finite() || dpi <= 0.0 {
        return Err("DPI must be a positive finite number".into());
    }
    Ok(())
}

fn parse_image_format(
    format: &str,
    quality: u8,
    transparent: bool,
) -> Result<(RasterFormat, &'static str)> {
    match format {
        "png" => Ok((
            RasterFormat::Png {
                transparent_background: transparent,
            },
            "png",
        )),
        "jpg" | "jpeg" => {
            if !(1..=100).contains(&quality) {
                return Err(format!("JPEG quality must be 1 through 100, got {quality}").into());
            }
            Ok((RasterFormat::Jpeg { quality }, "jpg"))
        }
        "tif" | "tiff" => Ok((RasterFormat::Tiff, "tiff")),
        other => Err(format!("Unknown image format: {other}. Supported: png, jpeg, tiff").into()),
    }
}

fn selected_zero_based_slides(slide_count: usize, range: Option<&str>) -> Result<Vec<usize>> {
    let selected = match range {
        Some(range) => parse_range(range)?,
        None => (1..=slide_count).collect(),
    };
    if selected.is_empty() {
        return Err("no slides selected".into());
    }
    if let Some(index) = selected.iter().copied().find(|index| *index > slide_count) {
        return Err(format!("slide {index} is out of range for {slide_count} slides").into());
    }
    Ok(selected.into_iter().map(|index| index - 1).collect())
}

fn convert_separate_output_paths(
    output: &Path,
    extension: &str,
    page_count: usize,
) -> Vec<PathBuf> {
    if page_count == 1 {
        return vec![output.to_path_buf()];
    }
    let parent = output.parent().unwrap_or_else(|| Path::new("."));
    let stem = output.file_stem().unwrap_or_default().to_string_lossy();
    (1..=page_count)
        .map(|index| parent.join(format!("{stem}_{index:03}.{extension}")))
        .collect()
}

fn render_one_raster_page(
    layout: &oxoffice_layout::LayoutResult,
    page_index: usize,
    options: RasterOptions,
) -> Result<Vec<u8>> {
    let output = oxoffice_pdf::render_pages(layout, &[page_index], options)?;
    let RasterOutput::SeparatePages(mut pages) = output else {
        return Err("single-slide render did not produce a separate image".into());
    };
    if pages.len() != 1 {
        return Err("single-slide render returned the wrong page count".into());
    }
    Ok(pages.remove(0))
}

/// Publishes complete outputs, replacing existing files only with `force`.
fn stage_and_publish(outputs: &[(PathBuf, Vec<u8>)], force: bool) -> Result<()> {
    if !force {
        let paths = outputs
            .iter()
            .map(|(path, _)| path.clone())
            .collect::<Vec<_>>();
        ensure_output_paths_available(&paths)?;
    }
    let mut staged = StagedOutputSet::with_replace_existing(force);
    for (path, bytes) in outputs {
        staged.stage_bytes(path, bytes)?;
    }
    staged.publish()?;
    Ok(())
}

fn validate_raster_dimensions(width_points: f64, height_points: f64, dpi: f64) -> Result<()> {
    let scale = dpi / 72.0;
    let width = (width_points * scale).ceil();
    let height = (height_points * scale).ceil();
    if !width.is_finite()
        || !height.is_finite()
        || width < 1.0
        || height < 1.0
        || width > u32::MAX as f64
        || height > u32::MAX as f64
    {
        return Err(format!("DPI {dpi} produces invalid raster dimensions").into());
    }
    let width = width as u64;
    let height = height as u64;
    let pixels = width
        .checked_mul(height)
        .ok_or("raster pixel count overflowed")?;
    if pixels > MAX_RASTER_PIXELS {
        return Err(format!(
            "DPI {dpi} produces a {width} x {height} raster, which exceeds the 8,000,000 pixel limit"
        )
        .into());
    }
    Ok(())
}

fn header_footer_json(flags: Option<HeaderFooterFlags>) -> Value {
    flags.map_or(Value::Null, |flags| {
        json!({
            "date": flags.date,
            "footer": flags.footer,
            "slide_number": flags.slide_number,
        })
    })
}

fn header_footer_label(flags: Option<HeaderFooterFlags>) -> String {
    let Some(flags) = flags else {
        return "no p:hf".to_owned();
    };
    let enabled = [
        (flags.slide_number, "slide number"),
        (flags.footer, "footer"),
        (flags.date, "date"),
    ]
    .into_iter()
    .map(|(enabled, name)| {
        format!(
            "{name}={}",
            enabled.map_or("absent", |enabled| if enabled { "true" } else { "false" })
        )
    })
    .collect::<Vec<_>>();
    if enabled.is_empty() {
        "p:hf none".to_owned()
    } else {
        format!("p:hf {}", enabled.join(", "))
    }
}

fn theme_fonts_json(fonts: &ThemeFonts) -> Value {
    json!({
        "latin": fonts.latin,
        "east_asian": fonts.east_asian,
        "complex_script": fonts.complex_script,
    })
}

fn theme_json(theme: &Theme) -> Value {
    let colors = theme
        .colors
        .iter()
        .map(|(slot, color)| {
            (
                (*slot).to_owned(),
                color.map_or(Value::Null, |color| json!(color.to_string())),
            )
        })
        .collect::<serde_json::Map<_, _>>();
    json!({
        "name": theme.name,
        "colors": colors,
        "fonts": {
            "major": theme_fonts_json(&theme.major_font),
            "minor": theme_fonts_json(&theme.minor_font),
        },
    })
}

/// Masters with their theme, `p:hf` flags and layouts, for `inspect --json`.
fn masters_json(presentation: &Presentation) -> Result<Vec<Value>> {
    (0..presentation.slide_master_count())
        .map(|master| {
            let layouts = presentation
                .master_layouts(master)
                .unwrap_or_default()
                .into_iter()
                .map(|layout| {
                    json!({
                        "index": layout + 1,
                        "name": presentation.layout_name(layout),
                        "header_footer": header_footer_json(presentation.layout_header_footer(layout)),
                    })
                })
                .collect::<Vec<_>>();
            Ok(json!({
                "index": master + 1,
                "theme": presentation.theme(master)?.as_ref().map(theme_json),
                "header_footer": header_footer_json(presentation.master_header_footer(master)?),
                "layouts": layouts,
            }))
        })
        .collect()
}

fn print_masters(stdout: &mut impl Write, presentation: &Presentation) -> Result<()> {
    writeln!(stdout, "Masters: {}", presentation.slide_master_count())?;
    for master in 0..presentation.slide_master_count() {
        let theme = presentation.theme(master)?;
        writeln!(
            stdout,
            "Master {}: theme={}, {}",
            master + 1,
            theme
                .as_ref()
                .and_then(|theme| theme.name.as_deref())
                .unwrap_or(""),
            header_footer_label(presentation.master_header_footer(master)?)
        )?;
        if let Some(theme) = theme {
            let colors = theme
                .colors
                .iter()
                .map(|(slot, color)| {
                    format!(
                        "{slot}={}",
                        color.map_or_else(|| "?".to_owned(), |color| color.to_string())
                    )
                })
                .collect::<Vec<_>>();
            writeln!(stdout, "  Colors: {}", colors.join(" "))?;
            for (label, fonts) in [("Major", &theme.major_font), ("Minor", &theme.minor_font)] {
                writeln!(
                    stdout,
                    "  {label} font: latin={}, east_asian={}, complex_script={}",
                    fonts.latin, fonts.east_asian, fonts.complex_script
                )?;
            }
        }
        for layout in presentation.master_layouts(master).unwrap_or_default() {
            writeln!(
                stdout,
                "  Layout {}: {}, {}",
                layout + 1,
                presentation.layout_name(layout).unwrap_or(""),
                header_footer_label(presentation.layout_header_footer(layout))
            )?;
        }
    }
    Ok(())
}

pub struct FooterInput<'a> {
    pub slide_number: bool,
    pub footer: Option<&'a str>,
    pub date: &'a str,
    pub date_format: &'a str,
    pub date_cache: Option<&'a str>,
    pub skip_title: bool,
}

pub fn footer(
    file: &Path,
    input: FooterInput<'_>,
    output: Option<&Path>,
    force: bool,
    as_json: bool,
) -> Result<()> {
    let output = output
        .map(Path::to_path_buf)
        .unwrap_or_else(|| default_output_path(file, "footer.pptx"));
    ensure_output_paths_allowed(std::slice::from_ref(&output), file, force)?;
    let date = match input.date {
        "off" => HeaderFooterDate::Off,
        "auto" => HeaderFooterDate::Automatic {
            field_type: input.date_format.to_owned(),
            text: input.date_cache.map(str::to_owned),
        },
        text => HeaderFooterDate::Fixed(text.to_owned()),
    };
    if input.date != "auto" && input.date_cache.is_some() {
        return Err("--date-cache requires --date auto".into());
    }
    let settings = HeaderFooter {
        slide_number: input.slide_number,
        footer: input.footer.map(str::to_owned),
        date,
    };
    let mut presentation = open_presentation(file)?;
    presentation.set_header_footer(&settings, input.skip_title)?;
    stage_and_publish(
        &[(output.clone(), output_bytes(&presentation, Some(&output))?)],
        force,
    )?;
    mutation_record(
        as_json,
        "footer",
        json!({ "slides": presentation.len(), "slide_number_start": presentation.slide_number_start()? }),
        &output,
    )
}

/// Returns the zero-based index of one-based slide `slide`, or an error that
/// names the slide count.
fn slide_index(presentation: &Presentation, slide: usize) -> Result<usize> {
    if slide == 0 || slide > presentation.len() {
        return Err(format!(
            "slide {slide} is out of range for {} slides",
            presentation.len()
        )
        .into());
    }
    Ok(slide - 1)
}

/// Lists the layouts as `N "name"` for an error message.
fn layout_list(presentation: &Presentation) -> String {
    (0..presentation.layout_count())
        .map(|index| {
            format!(
                "{} \"{}\"",
                index + 1,
                presentation.layout_name(index).unwrap_or_default()
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Resolves a checked one-based decimal index or exact unique layout name.
fn resolve_layout(presentation: &Presentation, layout: &str) -> Result<usize> {
    if !layout.is_empty() && layout.bytes().all(|b| b.is_ascii_digit()) {
        return layout
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=presentation.layout_count()).contains(n))
            .map(|n| n - 1)
            .ok_or_else(|| {
                format!(
                    "layout index {layout} is out of range (layouts: {})",
                    layout_list(presentation)
                )
                .into()
            });
    }
    let found = (0..presentation.layout_count())
        .filter(|i| presentation.layout_name(*i) == Some(layout))
        .collect::<Vec<_>>();
    match found.as_slice() {
        [index] => Ok(*index),
        [] => Err(format!(
            "unknown layout name \"{layout}\" (layouts: {})",
            layout_list(presentation)
        )
        .into()),
        _ => Err(format!("ambiguous layout name \"{layout}\", use its one-based index").into()),
    }
}

/// Imports a selected source batch and publishes one complete new file.
#[allow(clippy::too_many_arguments)]
pub fn slide_import(
    destination: &Path,
    source: &Path,
    slides: Option<&str>,
    at: Option<usize>,
    layout: Option<&str>,
    keep_source_formatting: bool,
    output: &Path,
    as_json: bool,
) -> Result<()> {
    let outputs = [output.to_path_buf()];
    ensure_output_paths_allowed_without_force(&outputs, destination)?;
    ensure_output_paths_allowed_without_force(&outputs, source)?;
    ensure_output_paths_available(&outputs)?;
    let mut presentation = open_presentation(destination)?;
    let source_presentation = open_presentation(source)?;
    let indexes = match slides {
        None => (0..source_presentation.len()).collect(),
        Some(selection) => {
            let mut indexes = Vec::new();
            let mut selected = HashSet::new();
            for component in selection.split(',') {
                for one_based in parse_range(component)? {
                    if one_based > source_presentation.len() {
                        return Err(format!(
                            "source slide {one_based} is out of range for {} slides",
                            source_presentation.len()
                        )
                        .into());
                    }
                    if !selected.insert(one_based) {
                        return Err(format!("duplicate source slide {one_based}").into());
                    }
                    indexes.push(one_based - 1);
                }
            }
            indexes
        }
    };
    let insert_index = at
        .map(|at| at.checked_sub(1).ok_or("insertion position is one-based"))
        .transpose()?;
    let layout_index = layout
        .map(|layout| resolve_layout(&presentation, layout))
        .transpose()?;
    let options = oxoffice_pptx::ImportSlideOptions {
        layout_index,
        insert_index,
        keep_source_formatting,
        ..Default::default()
    };
    let (inserted, diagnostics) =
        presentation.import_slides(&source_presentation, &indexes, &options, &[])?;
    let bytes = output_bytes(&presentation, Some(output))?;
    let record = json!({ "source": source, "destination": destination, "selected_slides": indexes.iter().map(|index| index + 1).collect::<Vec<_>>(), "inserted_slides": inserted.iter().map(|index| index + 1).collect::<Vec<_>>(), "diagnostics": diagnostics });
    stage_and_publish(&[(output.to_path_buf(), bytes)], false)?;
    if !as_json {
        for diagnostic in &diagnostics {
            writeln!(io::stderr().lock(), "{diagnostic}")?;
        }
    }
    mutation_record(as_json, "import", record, output)
}

/// Adds one slide from a layout, then moves it to `at` when given.
pub fn slide_add(
    file: &Path,
    layout: &str,
    at: Option<usize>,
    output: &Path,
    as_json: bool,
) -> Result<()> {
    ensure_output_paths_allowed_without_force(&[output.to_path_buf()], file)?;
    ensure_output_paths_available(&[output.to_path_buf()])?;
    let mut presentation = open_presentation(file)?;
    let layout_index = resolve_layout(&presentation, layout)?;
    let final_count = presentation
        .len()
        .checked_add(1)
        .ok_or("slide count overflows")?;
    let position = at.unwrap_or(final_count);
    if position == 0 || position > final_count {
        return Err(format!(
            "--at {position} is out of range, the new slide can go at 1 to {final_count}"
        )
        .into());
    }
    presentation.add_slide_at(layout_index, position - 1)?;
    publish_presentation(&presentation, output)?;
    mutation_record(
        as_json,
        "add",
        json!({
            "slide": position,
            "slides": presentation.len(),
            "layout": layout_index + 1,
            "layout_name": presentation.layout_name(layout_index),
        }),
        output,
    )
}

/// One slide edit, with one-based slide numbers.
pub enum SlideEdit {
    Duplicate(usize),
    Remove(usize),
    Move(usize, usize),
    Hidden(usize, bool),
}

/// Applies one slide edit and publishes the complete presentation.
pub fn slide_edit(file: &Path, edit: SlideEdit, output: &Path, as_json: bool) -> Result<()> {
    ensure_output_paths_allowed_without_force(&[output.to_path_buf()], file)?;
    ensure_output_paths_available(&[output.to_path_buf()])?;
    let mut presentation = open_presentation(file)?;
    // `changed` is false for an edit that leaves the deck as it was, such as
    // moving a slide to its own position or hiding a hidden slide.
    let (action, slide, changed) = match edit {
        SlideEdit::Duplicate(slide) => {
            let index = slide_index(&presentation, slide)?;
            presentation.duplicate_slide(index)?;
            ("duplicate", slide + 1, true)
        }
        SlideEdit::Remove(slide) => {
            let index = slide_index(&presentation, slide)?;
            presentation.remove_slide(index)?;
            ("remove", slide, true)
        }
        SlideEdit::Move(slide, to) => {
            let index = slide_index(&presentation, slide)?;
            let to_index = slide_index(&presentation, to).map_err(|_| {
                format!(
                    "--to {to} is out of range for {} slides",
                    presentation.len()
                )
            })?;
            presentation.move_slide(index, to_index)?;
            ("move", to, index != to_index)
        }
        SlideEdit::Hidden(slide, hidden) => {
            let index = slide_index(&presentation, slide)?;
            let was_hidden = presentation
                .slide(index)
                .ok_or("slide index was checked")?
                .hidden();
            presentation
                .slide_mut(index)
                .ok_or("slide index was checked")?
                .set_hidden(hidden);
            (
                if hidden { "hide" } else { "show" },
                slide,
                was_hidden != hidden,
            )
        }
    };
    if !changed && !as_json {
        eprintln!("Note: {action} left slide {slide} as it was");
    }
    publish_presentation(&presentation, output)?;
    mutation_record(
        as_json,
        action,
        json!({ "slide": slide, "slides": presentation.len(), "changed": changed }),
        output,
    )
}

/// Replaces one slide's speaker notes.
pub fn notes_set(
    file: &Path,
    slide: usize,
    text: Option<&str>,
    from_file: Option<&Path>,
    output: &Path,
    as_json: bool,
) -> Result<()> {
    ensure_output_paths_allowed_without_force(&[output.to_path_buf()], file)?;
    ensure_output_paths_available(&[output.to_path_buf()])?;
    let text = match (text, from_file) {
        (Some(text), None) => text.to_owned(),
        (None, Some(path)) => std::fs::read_to_string(path)
            .map_err(|error| format!("cannot read --from-file {}: {error}", path.display()))?,
        _ => return Err("give --text or --from-file".into()),
    };
    let mut presentation = open_presentation(file)?;
    let index = slide_index(&presentation, slide)?;
    presentation.set_notes_text(index, &text)?;
    publish_presentation(&presentation, output)?;
    mutation_record(
        as_json,
        "set",
        json!({ "slide": slide, "character_count": text.chars().count() }),
        output,
    )
}

fn core_json(core: Option<&oxoffice_pptx::CoreProperties>) -> Value {
    let field = |value: fn(&oxoffice_pptx::CoreProperties) -> &Option<String>| {
        core.and_then(|core| value(core).as_deref())
    };
    json!({
        "title": field(|core| &core.title),
        "author": field(|core| &core.creator),
        "subject": field(|core| &core.subject),
        "keywords": field(|core| &core.keywords),
        "description": field(|core| &core.description),
        "category": field(|core| &core.category),
        "last_modified_by": field(|core| &core.last_modified_by),
        "created": field(|core| &core.created),
        "modified": field(|core| &core.modified),
        "content_status": field(|core| &core.content_status),
        "identifier": field(|core| &core.identifier),
        "language": field(|core| &core.language),
        "last_printed": field(|core| &core.last_printed),
        "revision": field(|core| &core.revision),
        "version": field(|core| &core.version),
    })
}

/// Prints the core properties.
pub fn meta_get(file: &Path, as_json: bool) -> Result<()> {
    let presentation = open_presentation(file)?;
    let core = core_json(presentation.core_properties());
    if as_json {
        return print_json(json!({ "core": core }));
    }
    let mut stdout = io::stdout().lock();
    if let Value::Object(fields) = &core {
        for (name, value) in fields {
            if let Some(value) = value.as_str() {
                writeln!(stdout, "{name}: {value}")?;
            }
        }
    }
    Ok(())
}

/// Sets the given core properties: title, author, subject, keywords,
/// description and category, in that order.
pub fn meta_set(
    file: &Path,
    values: [Option<String>; 6],
    output: &Path,
    as_json: bool,
) -> Result<()> {
    ensure_output_paths_allowed_without_force(&[output.to_path_buf()], file)?;
    ensure_output_paths_available(&[output.to_path_buf()])?;
    if values.iter().all(Option::is_none) {
        return Err(
            "meta set needs at least one of --title, --author, --subject, --keywords, \
                    --description or --category"
                .into(),
        );
    }
    let mut presentation = open_presentation(file)?;
    let mut core = presentation.core_properties().cloned().unwrap_or_default();
    let slots = [
        &mut core.title,
        &mut core.creator,
        &mut core.subject,
        &mut core.keywords,
        &mut core.description,
        &mut core.category,
    ];
    for (value, slot) in values.into_iter().zip(slots) {
        if value.is_some() {
            *slot = value.filter(|value| !value.is_empty());
        }
    }
    presentation.set_core_properties(core)?;
    publish_presentation(&presentation, output)?;
    mutation_record(
        as_json,
        "set",
        json!({ "core": core_json(presentation.core_properties()) }),
        output,
    )
}

/// Read-only fit report, returning whether any assessed owner overflows.
pub fn fit(file: &Path, as_json: bool, font_dir: Option<&Path>) -> Result<bool> {
    let fonts = font_dir
        .map(oxoffice_layout::FontFile::from_dir)
        .transpose()?
        .unwrap_or_default();
    let refs = fonts
        .iter()
        .map(|f| (f.family.as_str(), f.data.as_slice()))
        .collect::<Vec<_>>();
    let presentation = open_presentation(file)?;
    let report = presentation.fit_report(&refs)?;
    // A frame the provider cannot assess is reported with its reason and
    // counts as an overflow, so exit 0 still means every frame was assessed.
    let overflow = report
        .frames
        .iter()
        .any(|frame| frame.overflow || frame.update.status == "unsupported");
    let frames=report.frames.iter().map(|f| {
        let u=&f.update;
        json!({
            "owner_part":u.location.owner_part,"child_path":u.location.child_path,"cell":u.location.cell,
            "owner_kind":u.owner_kind,"slide":u.slide_index.map(|i|i+1),"shape_id":u.shape_id,"name":u.name,"context":f.context,
            "mode":match u.mode {AutofitMode::None=>"none",AutofitMode::Normal=>"normal",AutofitMode::Shape=>"shape"},
            "status":u.status,"overflow":f.overflow,"needed_scale":f.needed_scale,"needed_reduction":f.needed_reduction,
            "reason":if u.status=="unsupported"{Some("cannot-assess")}else if f.overflow && f.needed_scale.is_none(){Some("unfit-at-floor")}else{None},
            "measured_font_scale":f.measured_font_scale,"current_line_spacing_reduction":f.current_line_spacing_reduction,
            "stored_font_scale":u.font_scale,"stored_line_spacing_reduction":u.line_spacing_reduction,"point_size":u.point_size,
            "old_bounds_emu":u.old_bounds,"new_bounds_emu":u.new_bounds,"changed":u.changed,
            "quantized_trial":f.quantized_trial.as_ref().map(|t|json!({"usable_points":{"x":t.usable.x,"y":t.usable.y,"width":t.usable.width,"height":t.usable.height},"physical_height_points":t.physical_height,"line_advance_height_points":t.line_advance_height,"font_scale":t.font_scale,"width_fits":t.width_fits,"fits":t.fits})),
            "persisted_trial":f.persisted_trial.as_ref().map(|t|json!({"usable_points":{"x":t.usable.x,"y":t.usable.y,"width":t.usable.width,"height":t.usable.height},"physical_height_points":t.physical_height,"line_advance_height_points":t.line_advance_height,"font_scale":t.font_scale,"width_fits":t.width_fits,"fits":t.fits})),
            "diagnostics":u.diagnostics.iter().map(|d|d.message.as_str()).collect::<Vec<_>>(),
        })
    }).collect::<Vec<_>>();
    let diagnostics = report
        .diagnostics
        .iter()
        .map(|d| d.message.as_str())
        .collect::<Vec<_>>();
    if as_json {
        print_json(
            json!({"frames":frames,"diagnostics":diagnostics,"overflow":overflow,"scale_units":"hundred-thousandths","measurement_units":"points","bounds_units":"EMU"}),
        )?;
    } else {
        let mut stdout = io::stdout().lock();
        for frame in &report.frames {
            writeln!(stdout, "{}", fit_text_line(frame))?;
        }
        for diagnostic in diagnostics {
            writeln!(stdout, "Diagnostic: {diagnostic}")?;
        }
    }
    io::stdout().flush()?;
    Ok(overflow)
}

/// One frame of the plain-text fit report: owner part, plain child path, shape
/// name, table cell and, for a shared frame, the slide it is measured on.
fn fit_text_line(frame: &oxoffice_pptx::FitFrameReport) -> String {
    let update = &frame.update;
    let location = &update.location;
    let mut line = format!(
        "{} {}",
        location.owner_part,
        location
            .child_path
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join("/")
    );
    if let Some(name) = &update.name {
        line.push_str(&format!(" {name:?}"));
    }
    if let Some((row, column)) = location.cell {
        line.push_str(&format!(" cell {row},{column}"));
    }
    if frame.context != location.owner_part {
        line.push_str(&format!(" in {}", frame.context));
    }
    let needed_scale = frame
        .needed_scale
        .map_or_else(|| "none".to_owned(), |scale| scale.to_string());
    line.push_str(&format!(
        ": status={}, overflow={}, needed_scale={needed_scale}",
        update.status, frame.overflow
    ));
    if update.status == "unsupported" {
        let reasons = update
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.message.as_str())
            .collect::<Vec<_>>();
        line.push_str(&format!(", cannot assess: {}", reasons.join("; ")));
    }
    line
}

/// Inputs for one explicitly licensed embedded font face.
pub struct FontEmbedOptions<'a> {
    pub name: &'a str,
    pub font: &'a Path,
    pub kind: &'a str,
    pub license_authorized: bool,
    pub license_overrides_font_restriction: bool,
    pub license_identity: &'a str,
    pub output: &'a Path,
    pub json: bool,
}

fn font_kind(value: &str) -> Result<oxoffice_pptx::EmbeddedFontKind> {
    match value {
        "regular" => Ok(oxoffice_pptx::EmbeddedFontKind::Regular),
        "bold" => Ok(oxoffice_pptx::EmbeddedFontKind::Bold),
        "italic" => Ok(oxoffice_pptx::EmbeddedFontKind::Italic),
        "bold-italic" => Ok(oxoffice_pptx::EmbeddedFontKind::BoldItalic),
        _ => Err("font kind must be regular, bold, italic or bold-italic".into()),
    }
}
fn font_kind_name(kind: oxoffice_pptx::EmbeddedFontKind) -> &'static str {
    match kind {
        oxoffice_pptx::EmbeddedFontKind::Regular => "regular",
        oxoffice_pptx::EmbeddedFontKind::Bold => "bold",
        oxoffice_pptx::EmbeddedFontKind::Italic => "italic",
        oxoffice_pptx::EmbeddedFontKind::BoldItalic => "bold-italic",
    }
}
fn font_setting(value: Option<&str>) -> Result<Option<Option<bool>>> {
    value
        .map(|value| match value {
            "true" => Ok(Some(true)),
            "false" => Ok(Some(false)),
            "none" => Ok(None),
            _ => Err("font setting must be true, false or none".into()),
        })
        .transpose()
}
fn read_font_file(path: &Path) -> Result<Vec<u8>> {
    use std::io::Read;
    const LIMIT: usize = 64 * 1024 * 1024;
    if !std::fs::metadata(path)
        .map_err(oxoffice_cli_support::io_at(path))?
        .is_file()
    {
        return Err("font input must be a local regular file".into());
    }
    let mut file = std::fs::File::open(path).map_err(oxoffice_cli_support::io_at(path))?;
    if !file.metadata()?.is_file() {
        return Err("font input must be a local regular file".into());
    }
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let request = chunk.len().min(LIMIT - bytes.len() + 1);
        let count = file.read(&mut chunk[..request])?;
        if count == 0 {
            return Ok(bytes);
        }
        if count > LIMIT - bytes.len() {
            return Err("font input exceeds 64 MiB".into());
        }
        bytes.try_reserve(count)?;
        bytes.extend_from_slice(&chunk[..count]);
    }
}
/// The licence the options state.
fn license(options: &FontEmbedOptions<'_>) -> oxoffice_pptx::FontEmbeddingLicense {
    oxoffice_pptx::FontEmbeddingLicense::new(options.license_authorized, options.license_identity)
}
pub fn font_embed(file: &Path, options: &FontEmbedOptions<'_>) -> Result<()> {
    ensure_output_paths_allowed(&[options.output.to_path_buf()], file, true)?;
    ensure_output_paths_allowed(&[options.output.to_path_buf()], options.font, true)?;
    ensure_output_paths_available(&[options.output.to_path_buf()])?;
    if !options.license_authorized || options.license_identity.trim().is_empty() {
        return Err(
            "font embedding needs explicit authorization and a nonempty license identity".into(),
        );
    }
    let data = read_font_file(options.font)?;
    let kind = font_kind(options.kind)?;
    let mut document = open_presentation(file)?;
    let face = oxoffice_pptx::EmbeddedFont::new(kind, data, license(options));
    if options.license_overrides_font_restriction {
        document.embed_font_overriding_restriction(options.name, face)?;
    } else {
        document.embed_font(options.name, face)?;
    }
    let bytes = output_bytes(&document, Some(options.output))?;
    stage_and_publish(&[(options.output.to_path_buf(), bytes)], false)?;
    font_mutation_record("embed", options.name, options.output, options.json)
}
pub fn font_remove(
    file: &Path,
    name: &str,
    kind: Option<&str>,
    output: &Path,
    as_json: bool,
) -> Result<()> {
    ensure_output_paths_allowed(&[output.to_path_buf()], file, true)?;
    ensure_output_paths_available(&[output.to_path_buf()])?;
    let mut document = open_presentation(file)?;
    let removed = if let Some(kind) = kind {
        document
            .remove_embedded_font(name, font_kind(kind)?)?
            .is_some()
    } else {
        document.remove_font(name)?.is_some()
    };
    if !removed {
        return Err(
            format!("font {name:?} with the selected kind was not found, nothing written").into(),
        );
    }
    let bytes = output_bytes(&document, Some(output))?;
    stage_and_publish(&[(output.to_path_buf(), bytes)], false)?;
    if as_json {
        print_json(json!({"scope": "font", "action": "remove", "name": name,
        "kind": kind, "removed": removed, "output": output.display().to_string()}))
    } else {
        writeln!(io::stdout(), "Removed: {removed}")?;
        Ok(())
    }
}
fn font_mutation_record(action: &str, name: &str, output: &Path, as_json: bool) -> Result<()> {
    if as_json {
        print_json(json!({"scope": "font", "action": action, "name": name,
        "output": output.display().to_string()}))
    } else {
        writeln!(
            io::stdout(),
            "{action}: {name}\nWritten to {}",
            output.display()
        )?;
        Ok(())
    }
}
pub fn font_settings(
    file: &Path,
    embed: Option<&str>,
    subset: Option<&str>,
    output: Option<&Path>,
    as_json: bool,
) -> Result<()> {
    let embed = font_setting(embed)?;
    let subset = font_setting(subset)?;
    let changed = embed.is_some() || subset.is_some();
    if changed != output.is_some() {
        return Err(
            "font settings mutations require --output and at least one explicit setting".into(),
        );
    }
    if let Some(output) = output {
        ensure_output_paths_allowed(&[output.to_path_buf()], file, true)?;
        ensure_output_paths_available(&[output.to_path_buf()])?;
    }
    let mut document = open_presentation(file)?;
    if let Some(value) = embed {
        document.set_embed_true_type_fonts(value)?;
    }
    if let Some(value) = subset {
        document.set_save_subset_fonts(value)?;
    }
    let flags = json!({"embed_true_type_fonts": document.embed_true_type_fonts()?,
        "save_subset_fonts": document.save_subset_fonts()?});
    if let Some(output) = output {
        let bytes = output_bytes(&document, Some(output))?;
        stage_and_publish(&[(output.to_path_buf(), bytes)], false)?;
    }
    if as_json {
        print_json(json!({"scope": "font", "settings": flags,
        "output": output.map(|path| path.display().to_string())}))
    } else {
        writeln!(io::stdout(), "{}", serde_json::to_string_pretty(&flags)?)?;
        Ok(())
    }
}

pub fn font_list(file: &Path, as_json: bool) -> Result<()> {
    let presentation = open_presentation(file)?;
    let fonts = presentation.embedded_fonts()?.iter().map(|font| {
        let faces = font.faces.iter().map(|face| {
            let format = match face.format {
                oxoffice_pptx::EmbeddedFontFormat::Eot => "eot", oxoffice_pptx::EmbeddedFontFormat::CompressedEot => "compressed-eot",
                oxoffice_pptx::EmbeddedFontFormat::Sfnt => "sfnt", oxoffice_pptx::EmbeddedFontFormat::Unknown => "unknown",
            };
            json!({"kind": font_kind_name(face.kind), "format": format,
                "relationship_id": face.relationship_id, "part_name": face.part_name,
                "stored_len": face.stored_len, "decoded_len": face.data.as_ref().map(|data| data.len())})
        }).collect::<Vec<_>>();
        json!({"name": font.typeface, "panose": font.panose, "pitch_family": font.pitch_family,
            "charset": font.charset, "faces": faces})
    }).collect::<Vec<_>>();
    if as_json {
        print_json(json!({"fonts": fonts}))
    } else {
        for font in fonts {
            writeln!(
                io::stdout(),
                "{}: {} face(s)",
                font["name"].as_str().unwrap_or(""),
                font["faces"].as_array().map_or(0, Vec::len)
            )?;
        }
        Ok(())
    }
}

// Bound file reads before allocation, independently of the native material parser.
fn signing_material_file(path: &Path) -> Result<Vec<u8>> {
    use std::io::Read;
    const LIMIT: u64 = 1024 * 1024;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(oxoffice_cli_support::io_at(path))?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.is_empty() || bytes.len() as u64 > LIMIT {
        return Err("signing material must contain between 1 byte and 1 MiB".into());
    }
    Ok(bytes)
}

/// Sign a private candidate, then publish one complete new output with no replacement.
pub fn sign(file: &Path, key: &Path, cert: &Path, output: &Path, as_json: bool) -> Result<()> {
    oxoffice_cli_support::ensure_output_paths_allowed_without_force(&[output.to_owned()], file)?;
    let key = signing_material_file(key)?;
    let cert = signing_material_file(cert)?;
    let mut candidate = open_presentation(file)?;
    let report = candidate.sign(&key, &cert)?;
    if !report.cryptographically_valid || !report.coverage_complete {
        return Err("new signature did not authenticate complete current content".into());
    }
    let record = oxoffice_cli_support::signature_report_json(&report);
    let bytes = output_bytes(&candidate, None)?;
    let mut staged = oxoffice_cli_support::StagedOutputSet::new();
    staged.stage_bytes(output, &bytes)?;
    staged.publish()?;
    if as_json {
        print_json(serde_json::json!({"signature": record}))?;
    } else {
        writeln!(
            io::stdout(),
            "Signed {} with complete package coverage (certificate trust not evaluated)",
            output.display()
        )?;
    }
    Ok(())
}

/// Return true only for at least one signature, all valid with complete coverage.
pub fn verify_signatures(file: &Path, as_json: bool) -> Result<bool> {
    // The signatures cover the bytes on disk: verify the package as opened.
    let reports = open_presentation(file)?.verify_signatures()?;
    Ok(oxoffice_cli_support::print_signature_verification(
        &reports,
        as_json,
        &mut io::stdout(),
    )?)
}
