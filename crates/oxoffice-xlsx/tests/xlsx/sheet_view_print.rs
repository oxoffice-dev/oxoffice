//! The grid lines, the tab colour and the page setup a sheet is given reach the sheet and nothing else: a table of
//! sheets written as the producers write them, what reads back, and the edges of each range.

use oxoffice_xlsx::{Error, Orientation, PageSetupPatch, Workbook, WorksheetMut};

use crate::support::{part_text, workbook_with_sheet};

const MAIN: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;

enum Op {
    Gridlines(bool),
    Tab(Option<&'static str>),
    Page(PageSetupPatch),
}

fn apply(sheet: &mut WorksheetMut<'_>, ops: &[Op]) -> Result<(), Error> {
    for op in ops {
        match op {
            Op::Gridlines(show) => sheet.set_show_gridlines(*show)?,
            Op::Tab(color) => sheet.set_tab_color(*color)?,
            Op::Page(patch) => sheet.set_page_setup(patch)?,
        }
    }
    Ok(())
}

fn fit(width: u32, height: u32) -> PageSetupPatch {
    PageSetupPatch {
        fit_to_width: Some(width),
        fit_to_height: Some(height),
        ..PageSetupPatch::default()
    }
}

fn a4_landscape_fit() -> PageSetupPatch {
    PageSetupPatch {
        paper_size: Some(9),
        orientation: Some(Orientation::Landscape),
        ..fit(1, 0)
    }
}

/// A worksheet whose children are `body`.
fn sheet(body: &str) -> String {
    format!(
        r#"<worksheet {MAIN} xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">{body}</worksheet>"#
    )
}

#[test]
fn each_setter_writes_its_element_at_its_place_in_the_sheet_as_the_sheet_writes_its_own() {
    let margins = r#"<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/>"#;
    let all = r#"<sheetPr><tabColor rgb="FF0000FF"/><pageSetUpPr fitToPage="1"/></sheetPr><sheetViews><sheetView showGridLines="0" workbookViewId="0"/></sheetViews><sheetData/><pageSetup paperSize="9" orientation="landscape" fitToWidth="1" fitToHeight="0"/>"#;
    let at_excel = PageSetupPatch {
        paper_size: Some(8),
        scale: Some(80),
        ..PageSetupPatch::default()
    };
    let cases: Vec<(&str, String, Vec<Op>, String)> = vec![
        (
            "a sheet with only its data gets sheetPr, sheetViews and pageSetup each at its place",
            sheet("<sheetData/>"),
            vec![Op::Gridlines(false), Op::Tab(Some("#1F77B4")), Op::Page(a4_landscape_fit())],
            sheet(r#"<sheetPr><tabColor rgb="FF1F77B4"/><pageSetUpPr fitToPage="1"/></sheetPr><sheetViews><sheetView workbookViewId="0" showGridLines="0"/></sheetViews><sheetData/><pageSetup paperSize="9" orientation="landscape" fitToWidth="1" fitToHeight="0"/>"#),
        ),
        (
            "as Excel writes it: a scale ends the fit, a paper id replaces width and height, margins and printer settings stay",
            sheet(&format!(r#"<sheetPr><pageSetUpPr fitToPage="1"/></sheetPr><sheetData/>{margins}<pageSetup paperWidth="210mm" paperHeight="297mm" orientation="portrait" fitToHeight="0" r:id="rId1"/>"#)),
            vec![Op::Page(at_excel)],
            sheet(&format!(r#"<sheetData/>{margins}<pageSetup orientation="portrait" fitToHeight="0" r:id="rId1" paperSize="8" scale="80"/>"#)),
        ),
        (
            "a root that binds a prefix: every element written takes it",
            r#"<x:worksheet xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><x:sheetData/></x:worksheet>"#.to_owned(),
            vec![Op::Gridlines(false), Op::Tab(Some("00B050")), Op::Page(a4_landscape_fit())],
            r#"<x:worksheet xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><x:sheetPr><x:tabColor rgb="FF00B050"/><x:pageSetUpPr fitToPage="1"/></x:sheetPr><x:sheetViews><x:sheetView workbookViewId="0" showGridLines="0"/></x:sheetViews><x:sheetData/><x:pageSetup paperSize="9" orientation="landscape" fitToWidth="1" fitToHeight="0"/></x:worksheet>"#.to_owned(),
        ),
        (
            "a sheet that already says it: nothing changes, not a byte",
            sheet(all),
            vec![Op::Gridlines(false), Op::Tab(Some("0000FF")), Op::Page(a4_landscape_fit()), Op::Page(PageSetupPatch::default())],
            sheet(all),
        ),
    ];
    for (case, source, ops, expected) in cases {
        let mut workbook = workbook_with_sheet(&source);
        apply(&mut workbook.sheet_at_mut(0).unwrap(), &ops)
            .unwrap_or_else(|e| panic!("{case}: {e}"));
        let saved = workbook.to_bytes().unwrap();
        assert_eq!(
            part_text(&saved, "xl/worksheets/sheet1.xml"),
            expected,
            "{case}"
        );
        if source == expected {
            assert_eq!(
                saved,
                workbook_with_sheet(&source).to_bytes().unwrap(),
                "{case}"
            );
        }
        // What was written reads back, and written again says the same.
        assert_eq!(
            Workbook::from_bytes(&saved).unwrap().to_bytes().unwrap(),
            saved,
            "{case}"
        );
    }
}

#[test]
fn what_is_set_reads_back_before_and_after_a_save_and_a_tab_colour_reads_as_it_shows() {
    let mut workbook = Workbook::new();
    let mut target = workbook.sheet_at_mut(0).unwrap();
    target.set_show_gridlines(false).unwrap();
    target.set_tab_color(Some("#c00000")).unwrap();
    target.set_page_setup(&fit(1, 0)).unwrap();
    let reopened = Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap();
    let read = |workbook: &Workbook| {
        let sheet = workbook.sheet_at(0).unwrap();
        let setup = sheet.page_setup().unwrap();
        let (width, height) = (setup.fit_to_width, setup.fit_to_height);
        let view = (sheet.show_gridlines().unwrap(), sheet.tab_color().unwrap());
        (view, (setup.fit_to_page, width, height, setup.scale))
    };
    let expected = ((false, Some("C00000".to_owned())), (true, 1, 0, 100));
    assert_eq!(read(&workbook), expected, "staged");
    assert_eq!(read(&reopened), expected, "saved");
    // A scale after a fit: the fit is off, the pages it named stay as written.
    let scale = PageSetupPatch {
        scale: Some(75),
        ..PageSetupPatch::default()
    };
    workbook
        .sheet_at_mut(0)
        .unwrap()
        .set_page_setup(&scale)
        .unwrap();
    assert_eq!(read(&workbook).1, (false, 1, 0, 75));

    // A tab colour a theme, a palette index or the application gives reads as it shows, or none.
    for (tab, shown) in [
        (r#"<tabColor theme="4" tint="0.4"/>"#, Some("8FAADC")),
        (r#"<tabColor indexed="13"/>"#, Some("FFFF00")),
        (r#"<tabColor auto="1"/>"#, None),
    ] {
        let workbook =
            workbook_with_sheet(&sheet(&format!("<sheetPr>{tab}</sheetPr><sheetData/>")));
        assert_eq!(read(&workbook).0.1.as_deref(), shown, "{tab}");
    }
}

#[test]
fn the_edges_of_each_range_are_accepted_and_a_value_past_them_is_refused_with_the_way_out() {
    // (paper_size, scale, fit_to_width, fit_to_height), and what the refusal says when there is one.
    let cases = [
        ((Some(1), None, Some(0), Some(32_767)), None),
        ((Some(118), Some(10), None, None), None),
        ((None, Some(400), None, None), None),
        ((Some(0), None, None, None), Some("paper id")),
        ((Some(119), None, None, None), Some("paper id")),
        ((None, Some(9), None, None), Some("percent")),
        ((None, Some(401), None, None), Some("percent")),
        (
            (None, None, None, Some(32_768)),
            Some("as many as it takes"),
        ),
        ((None, Some(80), Some(1), None), Some("not both")),
    ];
    for ((paper_size, scale, fit_to_width, fit_to_height), refusal) in cases {
        let patch = PageSetupPatch {
            paper_size,
            scale,
            fit_to_width,
            fit_to_height,
            ..PageSetupPatch::default()
        };
        let mut workbook = Workbook::new();
        let before = workbook.to_bytes().unwrap();
        let made = workbook.sheet_at_mut(0).unwrap().set_page_setup(&patch);
        let Some(message) = refusal else {
            made.expect("an edge of its range is accepted");
            continue;
        };
        let error = made.unwrap_err();
        assert!(matches!(error, Error::InvalidArgument(_)));
        assert!(error.to_string().contains(message), "{message}: {error}");
        assert_eq!(workbook.to_bytes().unwrap(), before, "{message}");
    }

    // A tab colour that is not six hex digits, and a chartsheet, which has none of them to set.
    let mut workbook = crate::sheet_ops::with_a_chartsheet();
    let error = workbook
        .sheet_at_mut(0)
        .unwrap()
        .set_tab_color(Some("red"))
        .unwrap_err();
    assert!(error.to_string().contains("six hex digits"), "{error}");
    let mut chart = workbook.sheet_mut("Chart").unwrap();
    for op in [
        Op::Gridlines(false),
        Op::Tab(Some("FF0000")),
        Op::Page(fit(1, 1)),
    ] {
        let error = apply(&mut chart, &[op]).unwrap_err();
        assert!(matches!(error, Error::Refused(_)));
        assert!(error.to_string().contains("is a chartsheet"), "{error}");
    }
}
