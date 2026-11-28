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
use oxoffice_xlsx::{Error, RenderOptions, Workbook};

use crate::support::{CorpusFile, corpus_workbooks, map_in_parallel};

/// Page images are rendered at this resolution, as small as still shows a
/// moved rule.
const DPI: f64 = 72.0;

fn options() -> RenderOptions {
    RenderOptions::default().with_bundled_fonts_only(true)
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

/// Whether the sheets of a workbook declare one paper size only: Excel gives
/// every page of the others the first sheet's.
fn one_paper(workbook: &Workbook) -> bool {
    let papers: BTreeSet<(u32, String)> = workbook
        .sheets()
        .filter_map(|sheet| sheet.page_setup().ok())
        .map(|setup| (setup.paper_size, format!("{:?}", setup.paper_width)))
        .collect();
    papers.len() <= 1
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
        for (check, (page, why)) in compare(&pdf, &reference, one_paper(&workbook), false) {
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
