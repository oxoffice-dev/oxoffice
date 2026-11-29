//! Every workbook of the corpus rendered as `convert` and `render` do it,
//! with the bundled fonts: the checks a coherent render passes, the hashes
//! that say whether the render changed, and the comparison with the PDF Excel
//! exported from the same file. See `specs/2026-11-28-xlsx-render.md`; the
//! shared pieces live in `oxoffice-render-test`.
//!
//! `OXOFFICE_RENDER` chooses the files: `subset`, `full` (the same, the
//! corpus has no `long-*` workbook), or `off`. Unset means `off`, and fails
//! under CI. `OXOFFICE_RENDER_UPDATE="<reason>"` renders every file and
//! rewrites the baseline files that changed instead of checking them:
//!
//! ```text
//! OXOFFICE_RENDER_UPDATE="<reason>" cargo test --profile ci -p oxoffice-xlsx --test xlsx render
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use oxoffice_render_test::checks::{
    Check, Finding, KNOWN_XLSX, Rendered, assert_baselines, assert_check_in,
    assert_every_file_has_a_baseline, check_glyphs, check_off_page, render_set, report_page,
};
use oxoffice_render_test::fingerprint::{Pixels, fingerprint};
use oxoffice_render_test::pdf::{Drawn, Pdf};
use oxoffice_render_test::reference::{compare, reference_path};
use oxoffice_xlsx::{Error, PageModel, RenderOptions, Workbook};

use crate::support::{CorpusFile, corpus_workbooks, map_in_parallel};

/// Page images are rendered at this resolution, as small as still shows a
/// moved rule.
const DPI: f64 = 72.0;

/// The model of the Excel-for-Mac PDFs the corpus is read against, and of its baselines.
fn options() -> RenderOptions {
    RenderOptions::default()
        .with_bundled_fonts_only(true)
        .with_excel(PageModel::Mac)
}

fn corpus() -> BTreeSet<String> {
    corpus_workbooks()
        .into_iter()
        .map(|file| file.path)
        .collect()
}

// ---- Rendering ----

fn rendered() -> &'static [Result<Rendered, String>] {
    static RENDERED: OnceLock<Vec<Result<Rendered, String>>> = OnceLock::new();
    RENDERED.get_or_init(|| {
        if render_set().is_none() {
            return Vec::new();
        }
        let files = corpus_workbooks();
        map_in_parallel(&files, render)
            .into_iter()
            .zip(&files)
            .map(|(result, file)| {
                result.unwrap_or_else(|| Err(format!("{}: the render panicked", file.path)))
            })
            .collect()
    })
}

fn render(file: &CorpusFile) -> Result<Rendered, String> {
    let workbook =
        Workbook::from_bytes(&file.bytes()).map_err(|e| format!("{}: open: {e}", file.path))?;
    let layout = workbook
        .render_layout(&[], &options())
        .map_err(|e| format!("{}: layout: {e}", file.path))?;
    let pdf_bytes = oxoffice_pdf::render_to_pdf_checked(&layout)
        .map_err(|e| format!("{}: PDF: {e}", file.path))?;
    let pixels = (0..layout.pages.len())
        .map(|page| {
            oxoffice_pdf::render_page_to_png(&layout, page, DPI)
                .map(|image| Pixels::decode(&image))
                .ok_or_else(|| format!("{}: PNG: page {} has no image", file.path, page + 1))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let pdf = Pdf::read(&pdf_bytes);
    let drawn: Vec<Vec<Drawn>> = (0..pdf.page_count()).map(|page| pdf.drawn(page)).collect();
    let sizes: Vec<(f64, f64)> = (0..pdf.page_count())
        .map(|page| pdf.page_size(page))
        .collect();

    let mut findings: BTreeMap<Check, Vec<Finding>> = BTreeMap::new();
    let mut find = |check: Check, page: usize, why: String| {
        findings.entry(check).or_default().push((page, why));
    };
    if pdf.page_count() != pixels.len() {
        find(
            Check::Pages,
            0,
            format!("{} PDF pages, {} images", pdf.page_count(), pixels.len()),
        );
    }
    check_off_page(&sizes, &drawn, &mut find);
    check_glyphs(&drawn, &mut find);
    let mut dropped: Vec<String> = layout
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.message.clone())
        .filter(|message| message.contains("is not drawn") || message.contains("are left out"))
        .collect();
    dropped.sort();
    dropped.dedup();
    report_page(
        Check::Dropped,
        0,
        "diagnostics say content was not drawn",
        &dropped,
        &mut find,
    );
    // The comparison with Excel's own PDF of the same file.
    if let Ok(reference) = std::fs::read(reference_path(&file.path)) {
        let reference = Pdf::read(&reference);
        for (check, (page, why)) in compare(&pdf, &reference, true, true) {
            find(check, page, why);
        }
    }
    Ok(Rendered {
        path: file.path.clone(),
        fingerprint: fingerprint(&pdf, &pixels),
        findings,
    })
}

// ---- Tests of the corpus render ----

#[test]
fn every_corpus_render_matches_its_baseline() {
    assert_baselines(rendered(), "xlsx", &corpus());
}

#[test]
fn every_corpus_workbook_has_a_baseline_and_every_baseline_a_workbook() {
    assert_every_file_has_a_baseline("xlsx", &corpus());
}

#[test]
fn every_sheet_page_is_the_paper_of_its_sheet_and_has_an_image() {
    assert_check_in(KNOWN_XLSX, Check::Pages, rendered(), &corpus());
}

#[test]
fn no_text_of_a_workbook_crosses_the_edge_of_its_page() {
    assert_check_in(KNOWN_XLSX, Check::OffPage, rendered(), &corpus());
}

#[test]
fn no_text_of_a_workbook_is_an_empty_box() {
    assert_check_in(KNOWN_XLSX, Check::MissingGlyph, rendered(), &corpus());
}

#[test]
fn no_diagnostic_of_a_workbook_render_says_content_was_dropped() {
    assert_check_in(KNOWN_XLSX, Check::Dropped, rendered(), &corpus());
}

#[test]
fn a_render_has_the_pages_and_page_sizes_of_excels_export() {
    assert_check_in(KNOWN_XLSX, Check::ReferencePages, rendered(), &corpus());
}

#[test]
fn the_grid_of_a_render_is_the_grid_of_excels_export() {
    assert_check_in(KNOWN_XLSX, Check::ReferenceGrid, rendered(), &corpus());
}

#[test]
fn the_words_of_a_render_are_the_words_of_excels_export_where_excel_draws_them() {
    assert_check_in(KNOWN_XLSX, Check::ReferenceWords, rendered(), &corpus());
}

// ---- Behaviour of the render ----

fn corpus_workbook(path: &str) -> Workbook {
    Workbook::from_bytes(&crate::support::corpus_bytes(path)).expect("a corpus workbook opens")
}

/// A workbook of two sheets, the first empty, the second holding `B2`.
fn workbook_with_an_empty_sheet() -> Workbook {
    let mut workbook = Workbook::with_sheet_names(&["Empty", "Filled"]).unwrap();
    workbook
        .sheet_mut("Filled")
        .unwrap()
        .set_value("B2", "hello")
        .unwrap();
    workbook
}

fn messages(layout: &oxoffice_layout::LayoutResult) -> Vec<&str> {
    layout
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.message.as_str())
        .collect()
}

/// What a render refuses, one row each: the workbook, the options, the kind
/// of error and a part of its message.
#[test]
fn a_render_refuses_what_has_no_page_with_a_message_that_names_the_way_out() {
    let hidden = |names: &[&str]| {
        let mut parts = Vec::new();
        for name in names {
            parts.push((
                format!("name=\"{name}\""),
                format!("name=\"{name}\" state=\"hidden\""),
            ));
        }
        let edits: Vec<(&str, &str)> = parts
            .iter()
            .map(|(from, to)| (from.as_str(), to.as_str()))
            .collect();
        crate::support::edited("authored/multi.xlsx", "xl/workbook.xml", &edits)
    };
    let print_area = |area: &str| {
        crate::support::edited(
            "excel/review.xlsx",
            "xl/workbook.xml",
            &[(
                "</sheets>",
                &format!(
                    "</sheets><definedNames><definedName name=\"_xlnm.Print_Area\" localSheetId=\"0\">{area}</definedName></definedNames>"
                ),
            )],
        )
    };
    type Row = (
        &'static str,
        Workbook,
        RenderOptions,
        &'static str,
        &'static str,
    );
    let rows: Vec<Row> = vec![
        (
            "every sheet hidden",
            hidden(&["Summary", "Sales", "Q1 Forecast", "Values"]),
            options(),
            "refused",
            "no sheet to print: Summary (hidden), Sales (hidden)",
        ),
        (
            "--sheet names only a hidden sheet",
            corpus_workbook("authored/multi.xlsx"),
            options().with_sheets(vec!["Rates".into()]),
            "refused",
            "no sheet to print: Rates (hidden); unhide a sheet or name another with --sheet",
        ),
        (
            "--sheet names a sheet that does not exist",
            corpus_workbook("authored/multi.xlsx"),
            options().with_sheets(vec!["Nope".into()]),
            "invalid",
            "there is no sheet named Nope: the sheets are Summary, Sales, Q1 Forecast, Rates, Values",
        ),
        (
            "--sheet names a number past the last sheet",
            corpus_workbook("authored/multi.xlsx"),
            options().with_sheets(vec![9usize.into()]),
            "invalid",
            "there is no sheet 9: the workbook has 5 sheets",
        ),
        (
            "more than 10,000 pages, told before the cells are read",
            print_area("Orders!$A$1:$G$900000"),
            options(),
            "refused",
            "more than 10000 pages to print: render fewer sheets (--sheet) or set a smaller print area",
        ),
        (
            "a date that is not ISO 8601",
            corpus_workbook("excel/review.xlsx"),
            options().with_date("28/11/2026"),
            "invalid",
            "the date \"28/11/2026\" is not ISO 8601: write 2026-11-28 or 2026-11-28T15:27",
        ),
        (
            "system fonts first and bundled fonts only together",
            corpus_workbook("excel/review.xlsx"),
            options().with_system_fonts(true),
            "invalid",
            "exclude each other",
        ),
    ];
    for (case, workbook, options, kind, message) in rows {
        let error = workbook.to_pdf(&options).expect_err(case);
        let found = matches!(
            (&error, kind),
            (Error::Refused(_), "refused") | (Error::InvalidArgument(_), "invalid")
        );
        assert!(found, "{case}: {error:?}");
        assert!(error.to_string().contains(message), "{case}: {error}");
    }
}

#[test]
fn pages_out_of_range_are_refused_naming_the_page_count_before_any_image() {
    let workbook = corpus_workbook("excel/review.xlsx");
    let error = workbook
        .render_pages(&[0, 2], 72.0, &options())
        .expect_err("a page past the last");
    assert!(
        matches!(&error, Error::InvalidArgument(_))
            && error.to_string() == "page 3 does not exist: the render has 2 pages",
        "{error}"
    );
    assert_eq!(
        workbook.render_page_to_png(2, 72.0, &options()).unwrap(),
        None
    );
    assert!(workbook.render_pages(&[0], 0.0, &options()).is_err());
}

#[test]
fn a_sheet_with_nothing_to_print_is_left_out_and_a_workbook_of_nothing_is_one_blank_page() {
    let workbook = workbook_with_an_empty_sheet();
    let layout = workbook.render_layout(&[], &options()).unwrap();
    assert_eq!(layout.pages.len(), 1);
    assert!(messages(&layout).contains(&"sheet Empty has nothing to print"));
    let nothing = Workbook::new().render_layout(&[], &options()).unwrap();
    assert_eq!(nothing.pages.len(), 1);
    assert!(messages(&nothing).contains(&"nothing to print: the export is one blank page"));
}

#[test]
fn a_formula_without_a_cached_value_is_drawn_empty_and_counted() {
    let mut workbook = Workbook::new();
    // The evaluator would cache the result: a manual workbook does not.
    workbook
        .set_calculation(oxoffice_xlsx::Calculation::Manual)
        .unwrap();
    {
        let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
        sheet.set_value("A1", "total").unwrap();
        sheet
            .set_formula("B1", "1+2", oxoffice_xlsx::FormulaOptions::default())
            .unwrap();
    }
    let layout = workbook.render_layout(&[], &options()).unwrap();
    let pdf = Pdf::read(&oxoffice_pdf::render_to_pdf_checked(&layout).unwrap());
    let words: Vec<String> = pdf.drawn(0).into_iter().map(|piece| piece.text).collect();
    assert_eq!(words, ["total"]);
    assert!(
        messages(&layout)
            .iter()
            .any(|message| message.starts_with("1 formula cells are drawn with the value"))
    );
}

#[test]
fn a_sheet_is_printed_on_its_own_paper_and_a_hidden_sheet_not_at_all() {
    // `multi` has five sheets, the fourth hidden, all Letter; `budget` has
    // A4 landscape then portrait sheets.
    let multi = corpus_workbook("authored/multi.xlsx");
    let layout = multi.render_layout(&[], &options()).unwrap();
    assert!(
        layout
            .pages
            .iter()
            .all(|page| (page.width, page.height) == (612.0, 792.0))
    );
    assert_eq!(
        layout
            .outlines
            .iter()
            .map(|entry| entry.title.as_str())
            .collect::<Vec<_>>(),
        ["Summary", "Sales", "Q1 Forecast", "Values"]
    );
    let only = multi
        .render_layout(
            &[],
            &options().with_sheets(vec!["Sales".into(), 5usize.into()]),
        )
        .unwrap();
    assert_eq!(
        only.outlines
            .iter()
            .map(|entry| entry.title.as_str())
            .collect::<Vec<_>>(),
        ["Sales", "Values"]
    );
}

#[test]
fn a_page_image_is_the_size_of_its_paper_at_the_resolution_asked() {
    let workbook = corpus_workbook("excel/review.xlsx");
    let image = workbook
        .render_page_to_png(0, 72.0, &options())
        .unwrap()
        .unwrap();
    let pixels = Pixels::decode(&image);
    assert_eq!((pixels.width, pixels.height), (612, 792));
    assert_eq!(workbook.page_count(&options()).unwrap(), 2);
    assert_eq!(
        workbook.render_all_pages(36.0, &options()).unwrap().len(),
        2
    );
}

/// `Q03`, sheet "zeroheight": rows 1 to 3 and 11 are listed with a cell and
/// no `ht`, the sheet hides the rows it does not list, and Excel prints the
/// four rows one under the other, 14 points each.
#[test]
fn a_sheet_that_hides_the_rows_it_does_not_list_prints_the_rows_it_lists() {
    let row = |number: u32| {
        format!(
            r#"<row r="{number}"><c r="A{number}" t="inlineStr"><is><t>row {number}</t></is></c></row>"#
        )
    };
    let xml = format!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetFormatPr defaultRowHeight="15" zeroHeight="1"/><sheetData>{}{}{}<row r="4"/>{}</sheetData></worksheet>"#,
        row(1),
        row(2),
        row(3),
        row(11)
    );
    let workbook = crate::support::workbook_with_sheet(&xml);
    let layout = workbook.render_layout(&[], &options()).unwrap();
    let pdf = Pdf::read(&oxoffice_pdf::render_to_pdf_checked(&layout).unwrap());
    let rows: Vec<(String, f64)> = pdf
        .drawn(0)
        .into_iter()
        .map(|piece| (piece.text, pdf.page_size(0).1 - piece.y))
        .collect();
    assert_eq!(
        rows,
        [
            ("row 1", 65.0),
            ("row 2", 79.0),
            ("row 3", 93.0),
            // The empty row 4 is listed: it shows, as tall as the default.
            ("row 11", 121.0)
        ]
        .map(|(text, y)| (text.to_owned(), y))
    );
}

/// The page cap is checked from the rows a sheet lists before any of its
/// cells is read, with a print area or without one.
#[test]
fn a_sheet_without_a_print_area_that_would_pass_the_page_cap_is_refused_before_its_cells_are_read()
{
    let xml = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>first</t></is></c></row><row r="900000"><c r="A900000" t="inlineStr"><is><t>last</t></is></c></row></sheetData></worksheet>"#;
    let error = crate::support::workbook_with_sheet(xml)
        .to_pdf(&options())
        .expect_err("more than 10,000 pages");
    assert!(
        matches!(&error, Error::Refused(message) if message.starts_with("more than 10000 pages to print: render fewer sheets (--sheet)")),
        "{error}"
    );
}

/// Every workbook of the corpus has the Excel PDF it is compared with, and
/// each PDF names the workbook it was exported from: a stale reference shows.
#[test]
fn every_corpus_workbook_has_a_reference_exported_from_its_bytes() {
    let listed = std::fs::read_to_string(
        oxoffice_render_test::checks::render_root().join("references.toml"),
    )
    .expect("references.toml is readable");
    let mut sources: BTreeMap<String, String> = BTreeMap::new();
    let mut current = String::new();
    for line in listed.lines() {
        if let Some(name) = line
            .strip_prefix("[\"")
            .and_then(|rest| rest.strip_suffix("\"]"))
        {
            current = format!("{name}.xlsx");
        } else if let Some(hash) = line.strip_prefix("source_sha256 = \"") {
            sources.insert(current.clone(), hash.trim_end_matches('"').to_owned());
        }
    }
    for file in corpus_workbooks() {
        assert!(
            reference_path(&file.path).exists(),
            "{} has no reference PDF",
            file.path
        );
        let expected = sources
            .get(&file.path)
            .unwrap_or_else(|| panic!("{} is not in references.toml", file.path));
        assert_eq!(
            &oxoffice_render_test::fingerprint::sha256(&file.bytes()),
            expected,
            "{} changed since its reference was exported",
            file.path
        );
    }
}

/// A dialog sheet and a macro sheet are left out with a diagnostic that names
/// their kind; a workbook of nothing else has nothing to print.
#[test]
fn a_dialog_sheet_and_a_macro_sheet_are_skipped_with_their_kind_named() {
    const WORKSHEET: &str =
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet";
    let kinds = |sales: &str, values: &str| {
        crate::support::edited(
            "authored/multi.xlsx",
            "xl/_rels/workbook.xml.rels",
            &[
                (
                    &format!(r#"Type="{WORKSHEET}" Target="worksheets/sheet2.xml""#),
                    &format!(r#"Type="{sales}" Target="worksheets/sheet2.xml""#),
                ),
                (
                    &format!(r#"Type="{WORKSHEET}" Target="worksheets/sheet5.xml""#),
                    &format!(r#"Type="{values}" Target="worksheets/sheet5.xml""#),
                ),
            ],
        )
    };
    const DIALOG: &str =
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/dialogsheet";
    const MACRO: &str = "http://schemas.microsoft.com/office/2006/relationships/xlMacrosheet";
    let layout = kinds(DIALOG, MACRO).render_layout(&[], &options()).unwrap();
    let told = messages(&layout);
    assert!(
        told.contains(&"sheet Sales is a dialog sheet and is not printed"),
        "{told:?}"
    );
    assert!(
        told.contains(&"sheet Values is a macro sheet and is not printed"),
        "{told:?}"
    );
    assert_eq!(
        layout
            .outlines
            .iter()
            .map(|entry| entry.title.as_str())
            .collect::<Vec<_>>(),
        ["Summary", "Q1 Forecast"]
    );
    let error = kinds(DIALOG, MACRO)
        .to_pdf(&options().with_sheets(vec!["Sales".into(), "Values".into()]))
        .expect_err("only skipped sheets");
    assert!(
        error
            .to_string()
            .contains("no sheet to print: Sales (a dialog sheet), Values (a macro sheet)"),
        "{error}"
    );
}

/// The text a PDF draws on one page, as one string.
fn page_text(layout: &oxoffice_layout::LayoutResult, page: usize) -> String {
    let pdf = Pdf::read(&oxoffice_pdf::render_to_pdf_checked(layout).unwrap());
    pdf.drawn(page)
        .iter()
        .map(|piece| piece.text.as_str())
        .collect::<Vec<_>>()
        .join("|")
}

/// `review` with a header and footer written into its first sheet.
fn with_header_and_footer(header: &str, footer: &str) -> Workbook {
    crate::support::edited(
        "excel/review.xlsx",
        "xl/worksheets/sheet1.xml",
        &[(
            "<legacyDrawing",
            &format!(
                "<headerFooter><oddHeader>{header}</oddHeader><oddFooter>{footer}</oddFooter></headerFooter><legacyDrawing"
            ),
        )],
    )
}

#[test]
fn a_header_and_footer_print_the_export_page_the_file_date_and_the_sheet_name() {
    // `review` is two pages: the codes count over the export, the date is the
    // workbook's modified date unless the options give one.
    let workbook = with_header_and_footer(
        "&amp;L&amp;A&amp;R&amp;D &amp;T",
        "&amp;CPage &amp;P of &amp;N, next &amp;P+1",
    );
    let layout = workbook.render_layout(&[], &options()).unwrap();
    assert_eq!(layout.pages.len(), 2);
    let first = page_text(&layout, 0);
    let second = page_text(&layout, 1);
    assert!(first.contains("Page 1 of 2, next 2"), "{first}");
    assert!(second.contains("Page 2 of 2, next 3"), "{second}");
    assert!(first.contains("11/") && first.contains("/26"), "{first}");
    let given = workbook
        .render_layout(&[], &options().with_date("2027-03-04T08:09"))
        .unwrap();
    assert!(page_text(&given, 0).contains("3/4/27 8:09"));
}

#[test]
fn a_file_name_is_printed_when_the_workbook_comes_from_a_path_or_is_given() {
    let workbook = with_header_and_footer("&amp;L&amp;F|&amp;Z", "");
    let none = workbook.render_layout(&[], &options()).unwrap();
    assert!(
        messages(&none)
            .iter()
            .any(|m| m.contains("&F prints nothing"))
    );
    let given = workbook
        .render_layout(
            &[],
            &options()
                .with_file_name("plan.xlsx")
                .with_file_folder("/data/"),
        )
        .unwrap();
    assert!(page_text(&given, 0).contains("plan.xlsx|/data/"));
}

#[test]
fn a_chartsheet_is_left_out_of_a_workbook_export_and_printed_when_named() {
    let workbook = corpus_workbook("authored/render-anchors.xlsx");
    let whole = workbook.render_layout(&[], &options()).unwrap();
    assert_eq!(whole.pages.len(), 11);
    assert!(
        messages(&whole)
            .iter()
            .any(|m| m.contains("a chartsheet is not printed"))
    );
    let named = workbook
        .render_layout(&[], &options().with_sheets(vec!["Chart sheet".into()]))
        .unwrap();
    assert_eq!(named.pages.len(), 1);
    // Landscape A4, the sheet's own page.
    assert!(named.pages[0].width > named.pages[0].height);
}

#[test]
fn a_sheet_is_laid_out_on_its_own_paper_and_cut_to_the_first_sheets_page() {
    // `budget`: the first sheet is A4 landscape, the others Letter portrait:
    // every page of the export is A4, turned as its sheet is.
    let layout = corpus_workbook("authored/budget.xlsx")
        .render_layout(&[], &options())
        .unwrap();
    let sizes: Vec<(i32, i32)> = layout
        .pages
        .iter()
        .map(|page| (page.width.round() as i32, page.height.round() as i32))
        .collect();
    assert_eq!(sizes, [(842, 595), (595, 842), (595, 842), (595, 842)]);
}

/// 42 columns of 6 characters, one `x` in each: a sheet one page wide only in no model.
fn wide_sheet() -> Workbook {
    let mut workbook = Workbook::new();
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    for column in 0..42 {
        let letters = oxoffice_xlsx_oxml::reference::column_letters(column);
        sheet.set_value(&format!("{letters}1"), "x").unwrap();
    }
    sheet.set_column_width("A:AP", 6.0).unwrap();
    workbook
}

/// The render is Excel for Windows' unless the Mac is asked for: 6 characters are 47 pixels, 35.25
/// points on Windows (14 columns a page of the 511 points of a Letter page, so 3 pages) and 40 on the
/// Mac (12 a page, 4). LibreOffice 26.2.7.3, run once headless on this workbook (`soffice --convert-to
/// pdf`), prints 4 pages: its columns are 0.90 point a pixel of the format's formula, 5 % above the
/// Mac's 0.857 and 20 % above the Windows' 0.75 (measured on the borders of the four widths of #774).
#[test]
fn a_wide_sheet_is_cut_into_the_pages_of_the_excel_asked_and_windows_is_the_default() {
    let workbook = wide_sheet();
    let fonts_only = RenderOptions::default().with_bundled_fonts_only(true);
    let pages = |options: &RenderOptions| workbook.page_count(options).unwrap();
    assert_eq!(pages(&fonts_only), 3);
    assert_eq!(pages(&fonts_only.clone().with_excel(PageModel::Windows)), 3);
    assert_eq!(pages(&fonts_only.with_excel(PageModel::Mac)), 4);
}
