//! The grid lines, the tab colour and the page setup (paper, orientation,
//! scale, fit to pages) a sheet is given reach the sheet and nothing else: a
//! table of sheets written as the producers write them, what reads back
//! before and after a save, and the refusals with their messages.

use oxoffice_xlsx::{Error, Orientation, PageSetupPatch, Workbook, WorksheetMut};

use crate::support::{part_text, workbook_with_sheet};

const MAIN: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;
const MARGINS: &str =
    r#"<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/>"#;

/// What a table row does to a sheet.
enum Op {
    Gridlines(bool),
    Tab(Option<&'static str>),
    Page(PageSetupPatch),
}

fn page(patch: PageSetupPatch) -> Op {
    Op::Page(patch)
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

#[test]
fn each_setter_writes_its_element_at_its_place_in_the_sheet_as_the_sheet_writes_its_own() {
    let a4_landscape_fit = PageSetupPatch {
        paper_size: Some(9),
        orientation: Some(Orientation::Landscape),
        fit_to_width: Some(1),
        fit_to_height: Some(0),
        ..PageSetupPatch::default()
    };
    let rels = r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
    let cases: Vec<(&str, String, Vec<Op>, String)> = vec![
        (
            "a sheet with only its data gets sheetPr, sheetViews and pageSetup each at its place",
            format!("<worksheet {MAIN}><sheetData/></worksheet>"),
            vec![
                Op::Gridlines(false),
                Op::Tab(Some("#1F77B4")),
                page(a4_landscape_fit.clone()),
            ],
            format!(
                r#"<worksheet {MAIN}><sheetPr><tabColor rgb="FF1F77B4"/><pageSetUpPr fitToPage="1"/></sheetPr><sheetViews><sheetView workbookViewId="0" showGridLines="0"/></sheetViews><sheetData/><pageSetup paperSize="9" orientation="landscape" fitToWidth="1" fitToHeight="0"/></worksheet>"#
            ),
        ),
        (
            "a sheet as Excel writes it: the page setup keeps its margins and printer settings, a scale ends the fit",
            format!(
                r#"<worksheet {MAIN} {rels}><sheetPr><pageSetUpPr fitToPage="1"/></sheetPr><sheetViews><sheetView tabSelected="1" workbookViewId="0"/></sheetViews><sheetData/>{MARGINS}<pageSetup paperSize="9" orientation="portrait" fitToHeight="0" r:id="rId1"/></worksheet>"#
            ),
            vec![page(PageSetupPatch { scale: Some(80), ..PageSetupPatch::default() })],
            format!(
                r#"<worksheet {MAIN} {rels}><sheetViews><sheetView tabSelected="1" workbookViewId="0"/></sheetViews><sheetData/>{MARGINS}<pageSetup paperSize="9" orientation="portrait" fitToHeight="0" r:id="rId1" scale="80"/></worksheet>"#
            ),
        ),
        (
            "a paper given by its width and height is replaced by the id, the orientation kept",
            format!(
                r#"<worksheet {MAIN}><sheetData/><pageSetup paperWidth="210mm" paperHeight="297mm" orientation="landscape"/></worksheet>"#
            ),
            vec![page(PageSetupPatch { paper_size: Some(8), ..PageSetupPatch::default() })],
            format!(
                r#"<worksheet {MAIN}><sheetData/><pageSetup orientation="landscape" paperSize="8"/></worksheet>"#
            ),
        ),
        (
            "LibreOffice's spellings: a false fit becomes 1 and hidden grid lines stay as written",
            format!(
                r#"<worksheet {MAIN}><sheetPr filterMode="false"><pageSetUpPr fitToPage="false"/></sheetPr><sheetViews><sheetView showGridLines="false" workbookViewId="0"/></sheetViews><sheetData/></worksheet>"#
            ),
            vec![Op::Tab(Some("FF0000")), Op::Gridlines(false), page(fit(2, 3))],
            format!(
                r#"<worksheet {MAIN}><sheetPr filterMode="false"><tabColor rgb="FFFF0000"/><pageSetUpPr fitToPage="1"/></sheetPr><sheetViews><sheetView showGridLines="false" workbookViewId="0"/></sheetViews><sheetData/><pageSetup fitToWidth="2" fitToHeight="3"/></worksheet>"#
            ),
        ),
        (
            "shown again and the tab colour cleared: what was written for them goes, sheetPr with it",
            format!(
                r#"<worksheet {MAIN}><sheetPr><tabColor theme="4" tint="0.4"/></sheetPr><sheetViews><sheetView showGridLines="0" workbookViewId="0"><selection activeCell="B2" sqref="B2"/></sheetView></sheetViews><sheetData/></worksheet>"#
            ),
            vec![Op::Gridlines(true), Op::Tab(None)],
            format!(
                r#"<worksheet {MAIN}><sheetViews><sheetView workbookViewId="0"><selection activeCell="B2" sqref="B2"/></sheetView></sheetViews><sheetData/></worksheet>"#
            ),
        ),
        (
            "a root that binds a prefix: every element written takes it",
            r#"<x:worksheet xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><x:sheetData/></x:worksheet>"#.to_owned(),
            vec![Op::Gridlines(false), Op::Tab(Some("00B050")), page(a4_landscape_fit)],
            r#"<x:worksheet xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><x:sheetPr><x:tabColor rgb="FF00B050"/><x:pageSetUpPr fitToPage="1"/></x:sheetPr><x:sheetViews><x:sheetView workbookViewId="0" showGridLines="0"/></x:sheetViews><x:sheetData/><x:pageSetup paperSize="9" orientation="landscape" fitToWidth="1" fitToHeight="0"/></x:worksheet>"#.to_owned(),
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
        // What was written reads back, and written again says the same.
        let again = Workbook::from_bytes(&saved).unwrap();
        assert_eq!(again.to_bytes().unwrap(), saved, "{case}");
    }
}

#[test]
fn what_is_set_reads_back_before_and_after_a_save() {
    let mut workbook = Workbook::new();
    let before = workbook.sheet_at(0).unwrap();
    assert!(before.show_gridlines().unwrap());
    assert_eq!(before.tab_color().unwrap(), None);
    let defaults = before.page_setup().unwrap();
    assert_eq!(
        (defaults.paper_size, defaults.scale, defaults.fit_to_page),
        (1, 100, false)
    );

    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet.set_show_gridlines(false).unwrap();
    sheet.set_tab_color(Some("#c00000")).unwrap();
    sheet
        .set_page_setup(&PageSetupPatch {
            paper_size: Some(9),
            orientation: Some(Orientation::Landscape),
            fit_to_width: Some(1),
            fit_to_height: Some(0),
            ..PageSetupPatch::default()
        })
        .unwrap();
    let saved = workbook.to_bytes().unwrap();
    let reopened = Workbook::from_bytes(&saved).unwrap();
    for (when, workbook) in [("staged", &workbook), ("saved", &reopened)] {
        let sheet = workbook.sheet_at(0).unwrap();
        assert!(!sheet.show_gridlines().unwrap(), "{when}");
        assert_eq!(
            sheet.tab_color().unwrap().as_deref(),
            Some("C00000"),
            "{when}"
        );
        let setup = sheet.page_setup().unwrap();
        assert_eq!(
            (
                setup.paper_size,
                setup.orientation,
                setup.fit_to_page,
                setup.fit_to_width,
                setup.fit_to_height,
                setup.scale
            ),
            (9, Orientation::Landscape, true, 1, 0, 100),
            "{when}"
        );
    }

    // A scale after a fit: the fit is off, the pages it named stay as written.
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet
        .set_page_setup(&PageSetupPatch {
            scale: Some(75),
            ..PageSetupPatch::default()
        })
        .unwrap();
    let setup = workbook.sheet_at(0).unwrap().page_setup().unwrap();
    assert_eq!((setup.scale, setup.fit_to_page), (75, false));
}

#[test]
fn a_setting_that_cannot_be_made_is_refused_with_the_way_out_and_changes_nothing() {
    let patch = |paper_size, scale, fit_to_width| PageSetupPatch {
        paper_size,
        scale,
        fit_to_width,
        ..PageSetupPatch::default()
    };
    let cases = [
        (
            Op::Page(patch(Some(0), None, None)),
            "paper id from 1 to 118",
        ),
        (
            Op::Page(patch(Some(119), None, None)),
            "paper id from 1 to 118",
        ),
        (
            Op::Page(patch(None, Some(9), None)),
            "percent from 10 to 400",
        ),
        (
            Op::Page(patch(None, Some(401), None)),
            "percent from 10 to 400",
        ),
        (
            Op::Page(patch(None, None, Some(32_768))),
            "from 0 (as many as it takes) to 32767",
        ),
        (
            Op::Page(patch(None, Some(80), Some(1))),
            "scaled (scale) or fitted to pages",
        ),
        (Op::Tab(Some("red")), "six hex digits"),
        (Op::Tab(Some("FF00")), "six hex digits"),
    ];
    let mut workbook = Workbook::new();
    let before = workbook.to_bytes().unwrap();
    for (op, message) in cases {
        let mut sheet = workbook.sheet_at_mut(0).unwrap();
        let error = apply(&mut sheet, std::slice::from_ref(&op)).unwrap_err();
        assert!(matches!(error, Error::InvalidArgument(_)));
        assert!(error.to_string().contains(message), "{message}: {error}");
    }
    assert_eq!(workbook.to_bytes().unwrap(), before);

    // A chartsheet has none of them to set.
    let mut package = oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(before)).unwrap();
    package
        .get_part_rels_mut("/xl/workbook.xml")
        .unwrap()
        .items
        .iter_mut()
        .find(|relationship| relationship.target == "worksheets/sheet1.xml")
        .unwrap()
        .rel_type =
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chartsheet".to_owned();
    let mut bytes = std::io::Cursor::new(Vec::new());
    package.write_to(&mut bytes).unwrap();
    let mut chartsheet = Workbook::from_bytes(bytes.get_ref()).unwrap();
    let mut sheet = chartsheet.sheet_at_mut(0).unwrap();
    for error in [
        sheet.set_show_gridlines(false).unwrap_err(),
        sheet.set_tab_color(Some("FF0000")).unwrap_err(),
        sheet.set_page_setup(&fit(1, 1)).unwrap_err(),
    ] {
        assert!(matches!(error, Error::Refused(_)));
        assert!(error.to_string().contains("is a chartsheet"), "{error}");
    }
}

#[test]
fn a_setting_that_changes_nothing_marks_nothing() {
    let source = format!(
        r#"<worksheet {MAIN}><sheetPr><tabColor rgb="FF0000FF"/><pageSetUpPr fitToPage="1"/></sheetPr><sheetViews><sheetView showGridLines="0" workbookViewId="0"/></sheetViews><sheetData/><pageSetup paperSize="9" orientation="landscape" fitToWidth="1" fitToHeight="0"/></worksheet>"#
    );
    let untouched = workbook_with_sheet(&source).to_bytes().unwrap();
    let mut workbook = workbook_with_sheet(&source);
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet.set_show_gridlines(false).unwrap();
    sheet.set_tab_color(Some("0000FF")).unwrap();
    sheet
        .set_page_setup(&PageSetupPatch {
            paper_size: Some(9),
            orientation: Some(Orientation::Landscape),
            fit_to_width: Some(1),
            fit_to_height: Some(0),
            ..PageSetupPatch::default()
        })
        .unwrap();
    sheet.set_page_setup(&PageSetupPatch::default()).unwrap();
    assert_eq!(workbook.to_bytes().unwrap(), untouched);
}
