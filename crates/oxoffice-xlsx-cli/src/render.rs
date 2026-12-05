//! `convert` and `render`: a workbook as PDF or page images.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use oxoffice_cli_support::{
    StagedOutputSet, default_output_path, ensure_output_paths_allowed, json_envelope, parse_range,
};
use oxoffice_layout::FontFile;
use oxoffice_pdf::{RasterFormat, RasterOptions, RasterOutput};
use oxoffice_xlsx::{Locale, RenderOptions, SheetSelector, Workbook, check_raster};

use crate::Result;

/// What the commands share: the fonts and the sheets.
pub struct Render<'a> {
    pub sheets: &'a [String],
    pub font_dir: Option<&'a Path>,
    pub bundled_fonts_only: bool,
    pub system_fonts: bool,
    /// ISO 8601: what `&D` and `&T` print.
    pub date: Option<&'a str>,
    /// The tag of the locale the numbers and dates are written in.
    pub locale: Option<&'a str>,
    /// Fail with exit code 3 when the render left content out.
    pub strict: bool,
    /// Write the files made as JSON instead of "Written to" lines.
    pub json: bool,
}

/// What an image command asks for.
pub struct Images<'a> {
    pub dpi: f64,
    pub pages: Option<&'a str>,
    pub quality: u8,
    pub transparent: bool,
}

fn selector(workbook: &Workbook, spec: &str) -> SheetSelector {
    if workbook.sheet(spec).is_some() {
        return SheetSelector::Name(spec.to_owned());
    }
    match spec.parse::<usize>() {
        Ok(number) => SheetSelector::Number(number),
        Err(_) => SheetSelector::Name(spec.to_owned()),
    }
}

fn options(workbook: &Workbook, render: &Render<'_>) -> Result<RenderOptions> {
    let options = RenderOptions::default()
        .with_sheets(
            render
                .sheets
                .iter()
                .map(|spec| selector(workbook, spec))
                .collect(),
        )
        .with_bundled_fonts_only(render.bundled_fonts_only)
        .with_system_fonts(render.system_fonts)
        .with_locale(
            render
                .locale
                .map(Locale::parse)
                .transpose()
                .map_err(|error| error.to_string())?
                .unwrap_or_default(),
        );
    Ok(match render.date {
        Some(date) => options.with_date(date),
        None => options,
    })
}

/// `--strict`: an error, after the output is written, when a note says the
/// render left content out. A font substitution is not one.
fn check_strict(render: &Render<'_>, diagnostics: &[oxoffice_layout::Diagnostic]) -> Result<()> {
    Ok(oxoffice_cli_support::check_strict(
        render.strict,
        diagnostics
            .iter()
            .map(|diagnostic| diagnostic.message.as_str()),
    )?)
}

fn write_diagnostics(diagnostics: &[oxoffice_layout::Diagnostic]) -> Result<()> {
    let mut stderr = io::stderr().lock();
    for diagnostic in diagnostics {
        writeln!(stderr, "{}", diagnostic.message)?;
    }
    Ok(())
}

fn image_format(format: &str, images: &Images<'_>) -> Result<(RasterFormat, &'static str)> {
    match format {
        "png" => Ok((
            RasterFormat::Png {
                transparent_background: images.transparent,
            },
            "png",
        )),
        "jpg" | "jpeg" => {
            if !(1..=100).contains(&images.quality) {
                return Err(
                    format!("JPEG quality must be 1 through 100, got {}", images.quality).into(),
                );
            }
            Ok((
                RasterFormat::Jpeg {
                    quality: images.quality,
                },
                "jpg",
            ))
        }
        "tif" | "tiff" => Ok((RasterFormat::Tiff, "tiff")),
        other => Err(format!("Unknown format: {other}. Supported: pdf, png, jpeg, tiff").into()),
    }
}

fn layout(file: &Path, render: &Render<'_>) -> Result<(Workbook, oxoffice_layout::LayoutResult)> {
    let workbook = crate::open_workbook(file)?;
    let fonts = render
        .font_dir
        .map(FontFile::from_dir)
        .transpose()?
        .unwrap_or_default();
    let refs: Vec<(&str, &[u8])> = fonts
        .iter()
        .map(|font| (font.family.as_str(), font.data.as_slice()))
        .collect();
    let layout = workbook.render_layout(&refs, &options(&workbook, render)?)?;
    Ok((workbook, layout))
}

/// The 0-based pages `--pages` selects, every page by default.
fn selected_pages(count: usize, range: Option<&str>) -> Result<Vec<usize>> {
    let selected = match range {
        Some(range) => parse_range(range)?,
        None => (1..=count).collect(),
    };
    if let Some(page) = selected.iter().find(|page| **page > count) {
        return Err(format!("page {page} does not exist: the render has {count} pages").into());
    }
    Ok(selected.into_iter().map(|page| page - 1).collect())
}

fn publish(outputs: &[(PathBuf, Vec<u8>)], file: &Path, force: bool) -> Result<()> {
    let paths: Vec<PathBuf> = outputs.iter().map(|(path, _)| path.clone()).collect();
    ensure_output_paths_allowed(&paths, file, force)?;
    let mut staged = StagedOutputSet::with_replace_existing(force);
    for (path, bytes) in outputs {
        staged.stage_bytes(path, bytes)?;
    }
    staged.publish()?;
    Ok(())
}

/// The images of `pages` as the files to write: TIFF is one file, the others
/// one for each page, named by `name(page_number)`.
fn images_of(
    layout: &oxoffice_layout::LayoutResult,
    pages: &[usize],
    format: RasterFormat,
    dpi: f64,
    tiff_path: PathBuf,
    name: impl Fn(usize) -> PathBuf,
) -> Result<Vec<(PathBuf, Vec<u8>)>> {
    check_raster(layout, pages, dpi)?;
    if let RasterFormat::Tiff = format {
        let RasterOutput::MultiPageTiff(tiff) =
            oxoffice_pdf::render_pages(layout, pages, RasterOptions { dpi, format })?
        else {
            return Err("TIFF render did not produce one stream".into());
        };
        return Ok(vec![(tiff_path, tiff)]);
    }
    pages
        .iter()
        .map(|page| {
            let RasterOutput::SeparatePages(mut images) =
                oxoffice_pdf::render_pages(layout, &[*page], RasterOptions { dpi, format })?
            else {
                return Err("a page render did not produce an image".into());
            };
            Ok((name(page + 1), images.remove(0)))
        })
        .collect()
}

/// The `--json` record of `convert` and `render`, as docx and pptx write it:
/// the input, the format, the resolution of an image output and the files
/// made, each with its size and the one-based pages it holds.
fn print_report(
    file: &Path,
    format: &str,
    dpi: Option<f64>,
    files: &[(PathBuf, Vec<u8>)],
    pages: &[Vec<usize>],
    diagnostics: &[oxoffice_layout::Diagnostic],
) -> Result<()> {
    let outputs: Vec<serde_json::Value> = files
        .iter()
        .zip(pages)
        .map(|((path, bytes), pages)| {
            serde_json::json!({
                "path": path.display().to_string(),
                "bytes": bytes.len(),
                "pages": pages,
            })
        })
        .collect();
    let mut record = serde_json::json!({
        "file": file.display().to_string(),
        "format": format,
        "outputs": outputs,
        "diagnostics": diagnostics
            .iter()
            .map(|diagnostic| diagnostic.message.as_str())
            .collect::<Vec<_>>(),
    });
    if let Some(dpi) = dpi {
        record["dpi"] = serde_json::json!(dpi);
    }
    let record = json_envelope(record)?;
    writeln!(
        io::stdout().lock(),
        "{}",
        serde_json::to_string_pretty(&record)?
    )?;
    Ok(())
}

/// The one-based pages each file of an image output holds.
fn pages_of_files(pages: &[usize], files: usize, tiff: bool) -> Vec<Vec<usize>> {
    let numbers: Vec<usize> = pages.iter().map(|page| page + 1).collect();
    if tiff || files == 1 {
        vec![numbers; files]
    } else {
        numbers.into_iter().map(|page| vec![page]).collect()
    }
}

pub fn convert(
    file: &Path,
    to: &str,
    output: Option<&Path>,
    force: bool,
    render: &Render<'_>,
    images: &Images<'_>,
) -> Result<()> {
    let to = to.to_ascii_lowercase();
    let mut stdout = io::stdout().lock();
    if to == "pdf" {
        let output = output
            .map(Path::to_path_buf)
            .unwrap_or_else(|| default_output_path(file, "pdf"));
        ensure_output_paths_allowed(std::slice::from_ref(&output), file, force)?;
        let (_, layout) = layout(file, render)?;
        let bytes = oxoffice_pdf::render_to_pdf_checked(&layout)?;
        let made = vec![(output.clone(), bytes)];
        publish(&made, file, force)?;
        write_diagnostics(&layout.diagnostics)?;
        if render.json {
            let pages: Vec<usize> = (1..=layout.pages.len()).collect();
            print_report(file, "pdf", None, &made, &[pages], &layout.diagnostics)?;
        } else {
            writeln!(stdout, "Written to {}", output.display())?;
        }
        return check_strict(render, &layout.diagnostics);
    }
    let (format, extension) = image_format(&to, images)?;
    let output = output
        .map(Path::to_path_buf)
        .unwrap_or_else(|| default_output_path(file, extension));
    let (_, mut layout) = layout(file, render)?;
    let pages = selected_pages(layout.pages.len(), images.pages)?;
    let raster_notes = oxoffice_pdf::raster_left_out_diagnostics(&layout, &pages);
    layout.diagnostics.extend(raster_notes);
    let parent = output.parent().unwrap_or_else(|| Path::new(".")).to_owned();
    let stem = output
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let single = pages.len() == 1;
    let files = images_of(
        &layout,
        &pages,
        format,
        images.dpi,
        output.clone(),
        |page| {
            if single {
                output.clone()
            } else {
                parent.join(format!("{stem}_{page:03}.{extension}"))
            }
        },
    )?;
    publish(&files, file, force)?;
    write_diagnostics(&layout.diagnostics)?;
    if render.json {
        let tiff = matches!(format, RasterFormat::Tiff);
        let held = pages_of_files(&pages, files.len(), tiff);
        let name = if extension == "jpg" {
            "jpeg"
        } else {
            extension
        };
        print_report(
            file,
            name,
            Some(images.dpi),
            &files,
            &held,
            &layout.diagnostics,
        )?;
        return check_strict(render, &layout.diagnostics);
    }
    for (path, _) in &files {
        writeln!(stdout, "Written to {}", path.display())?;
    }
    check_strict(render, &layout.diagnostics)
}

pub fn render_pages(
    file: &Path,
    output: Option<&Path>,
    force: bool,
    format: &str,
    render: &Render<'_>,
    images: &Images<'_>,
) -> Result<()> {
    let (format, extension) = image_format(&format.to_ascii_lowercase(), images)?;
    let (_, mut layout) = layout(file, render)?;
    let pages = selected_pages(layout.pages.len(), images.pages)?;
    let raster_notes = oxoffice_pdf::raster_left_out_diagnostics(&layout, &pages);
    layout.diagnostics.extend(raster_notes);
    let folder = output.unwrap_or_else(|| Path::new("."));
    let stem = file
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let files = images_of(
        &layout,
        &pages,
        format,
        images.dpi,
        folder.join(format!("{stem}.tiff")),
        |page| folder.join(format!("{stem}_page{page}.{extension}")),
    )?;
    std::fs::create_dir_all(folder)?;
    publish(&files, file, force)?;
    write_diagnostics(&layout.diagnostics)?;
    if render.json {
        let tiff = matches!(format, RasterFormat::Tiff);
        let held = pages_of_files(&pages, files.len(), tiff);
        let name = if extension == "jpg" {
            "jpeg"
        } else {
            extension
        };
        print_report(
            file,
            name,
            Some(images.dpi),
            &files,
            &held,
            &layout.diagnostics,
        )?;
        return check_strict(render, &layout.diagnostics);
    }
    let mut stdout = io::stdout().lock();
    for (path, _) in &files {
        writeln!(stdout, "Written to {}", path.display())?;
    }
    check_strict(render, &layout.diagnostics)
}
