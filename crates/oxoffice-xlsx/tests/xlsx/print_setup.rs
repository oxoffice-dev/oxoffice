//! The headers and footers, the print area, the print titles and the tab a workbook opens on are set where Excel
//! writes them and nothing else is touched: tables of what is written, what reads back, what is refused.

use std::collections::BTreeMap;

use oxoffice_xlsx::{
    Error, HeaderFooterPatch, NameOptions, NameScope, PageSetupPatch, RenderOptions, SheetState,
    Workbook,
};

use crate::support::{package_parts, part_text, workbook_with_sheet, zip_of};

const MAIN: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;

fn sheet(body: &str) -> String {
    format!(
        r#"<worksheet {MAIN} xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">{body}</worksheet>"#
    )
}

fn headers(patch: HeaderFooterPatch) -> PageSetupPatch {
    PageSetupPatch {
        header_footer: patch,
        ..PageSetupPatch::default()
    }
}

#[test]
fn headers_and_footers_are_written_in_header_footer_at_its_place_in_the_sheet() {
    // What the element holds is the oxml table's; here, where it lands among the other children.
    let setup = r#"<pageSetup paperSize="9"/>"#;
    let tail = r#"<drawing r:id="rId2"/>"#;
    let written = r#"<headerFooter><oddHeader>&amp;CReport</oddHeader></headerFooter>"#;
    for (before, after) in [
        (
            format!("<sheetData/>{setup}{tail}"),
            format!("<sheetData/>{setup}{written}{tail}"),
        ),
        ("<sheetData/>".to_owned(), format!("<sheetData/>{written}")),
    ] {
        let mut workbook = workbook_with_sheet(&sheet(&before));
        let patch = HeaderFooterPatch {
            odd_header: Some("&CReport".to_owned()),
            ..HeaderFooterPatch::default()
        };
        workbook
            .sheet_at_mut(0)
            .unwrap()
            .set_page_setup(&headers(patch))
            .unwrap();
        let saved = workbook.to_bytes().unwrap();
        assert_eq!(part_text(&saved, "xl/worksheets/sheet1.xml"), sheet(&after));
    }
}

#[test]
fn a_header_over_255_characters_is_refused_in_utf16_units_and_nothing_is_written() {
    // (the text, refused): 255 fits, 256 does not, and an emoji counts for two as in Excel.
    for (text, refused) in [
        ("x".repeat(255), false),
        ("x".repeat(256), true),
        ("\u{1F600}".repeat(128), true),
    ] {
        let mut workbook = Workbook::new();
        let before = workbook.to_bytes().unwrap();
        let patch = HeaderFooterPatch {
            odd_header: Some(text),
            ..HeaderFooterPatch::default()
        };
        let made = workbook
            .sheet_at_mut(0)
            .unwrap()
            .set_page_setup(&headers(patch));
        if refused {
            let error = made.unwrap_err();
            assert!(matches!(error, Error::InvalidArgument(_)));
            assert!(
                error
                    .to_string()
                    .contains("odd_header is at most 255 characters"),
                "{error}"
            );
            assert_eq!(workbook.to_bytes().unwrap(), before);
        } else {
            made.unwrap();
        }
    }
}

/// The text of `definedNames` in a saved workbook, without the `definedNames` tags and with the
/// quote of a sheet name as Excel writes it (the writer escapes it, `&apos;`, which reads the same).
fn defined_names(saved: &[u8]) -> String {
    let xml = part_text(saved, "xl/workbook.xml");
    match xml.split_once("<definedNames>") {
        Some((_, rest)) => rest
            .split("</definedNames>")
            .next()
            .unwrap()
            .replace("&apos;", "'"),
        None => String::new(),
    }
}

fn print_area(workbook: &Workbook, sheet: &str) -> Option<String> {
    workbook
        .sheet(sheet)
        .unwrap()
        .page_setup()
        .unwrap()
        .print_area
}

enum Print {
    Area(Option<&'static str>),
    Titles(Option<&'static str>, Option<&'static str>),
}

#[test]
fn the_print_area_and_the_titles_are_built_in_names_of_the_sheet_written_as_excel_writes_them() {
    let name = |name: &str, local: u32, refers: &str| {
        format!(r#"<definedName name="{name}" localSheetId="{local}">{refers}</definedName>"#)
    };
    let area = |local: u32, refers: &str| name("_xlnm.Print_Area", local, refers);
    let titles = |local: u32, refers: &str| name("_xlnm.Print_Titles", local, refers);
    let cases: Vec<(&str, &str, Vec<Print>, String)> = vec![
        (
            "ranges, a cell, rows and columns; a name that needs quotes, once on each",
            "Q1 data",
            vec![Print::Area(Some("A1:B10, $D$1, 3:4, F:G"))],
            area(
                1,
                "'Q1 data'!$A$1:$B$10,'Q1 data'!$D$1,'Q1 data'!$3:$4,'Q1 data'!$F:$G",
            ),
        ),
        (
            "an apostrophe in the name is doubled between its quotes",
            "O'Brien",
            vec![Print::Area(Some("A1:B2, D1"))],
            area(2, "'O''Brien'!$A$1:$B$2,'O''Brien'!$D$1"),
        ),
        (
            "a comma in the name is no cut between two ranges",
            "Q1, 2024",
            vec![Print::Area(Some("A1:B2,D1:E2"))],
            area(3, "'Q1, 2024'!$A$1:$B$2,'Q1, 2024'!$D$1:$E$2"),
        ),
        (
            "rows and columns repeated: the columns first, as Excel writes them",
            "Q1, 2024",
            vec![Print::Titles(Some("1:2"), Some("A:B"))],
            titles(3, "'Q1, 2024'!$A:$B,'Q1, 2024'!$1:$2"),
        ),
        (
            "one row, one column; set again, the titles are the last given",
            "Data",
            vec![
                Print::Titles(Some("$1"), None),
                Print::Titles(Some("3"), Some("c")),
            ],
            titles(0, "Data!$C:$C,Data!$3:$3"),
        ),
        (
            "the area then the titles: in the order Excel sorts the names",
            "Data",
            vec![Print::Titles(Some("1:1"), None), Print::Area(Some("A1:C9"))],
            format!("{}{}", area(0, "Data!$A$1:$C$9"), titles(0, "Data!$1:$1")),
        ),
        (
            "cleared: the names go, and the element with them",
            "Data",
            vec![
                Print::Area(Some("A1:C9")),
                Print::Titles(Some("1:1"), None),
                Print::Area(None),
                Print::Titles(None, None),
            ],
            String::new(),
        ),
    ];
    for (case, on, ops, expected) in cases {
        let mut workbook =
            Workbook::with_sheet_names(&["Data", "Q1 data", "O'Brien", "Q1, 2024"]).unwrap();
        for op in &ops {
            let mut sheet = workbook.sheet_mut(on).unwrap();
            match op {
                Print::Area(ranges) => sheet.set_print_area(*ranges),
                Print::Titles(rows, columns) => sheet.set_print_titles(*rows, *columns),
            }
            .unwrap_or_else(|e| panic!("{case}: {e}"));
        }
        let saved = workbook.to_bytes().unwrap();
        assert_eq!(defined_names(&saved), expected, "{case}");
        // The area a saved sheet reads is taken back as it is, whatever the name holds.
        let mut reopened = Workbook::from_bytes(&saved).unwrap();
        if let Some(read) = print_area(&reopened, on) {
            let mut sheet = reopened.sheet_mut(on).unwrap();
            sheet
                .set_print_area(Some(&read))
                .unwrap_or_else(|e| panic!("{case}: {read}: {e}"));
        }
        assert_eq!(reopened.to_bytes().unwrap(), saved, "{case}");
    }
}

#[test]
fn a_print_name_the_sheet_has_keeps_its_place_and_attributes_and_the_other_names_stay_in_order() {
    let mut workbook = Workbook::with_sheet_names(&["Data"]).unwrap();
    let mut parts = package_parts(&workbook.to_bytes().unwrap());
    let xml = String::from_utf8(parts["xl/workbook.xml"].clone()).unwrap();
    let xml = xml.replacen(
        "</sheets>",
        r#"</sheets><definedNames><definedName name="Alpha">Data!$B$1</definedName><definedName name="_xlnm.Print_Area" localSheetId="0" comment="kept">Data!$A$1</definedName><definedName name="_xlnm.Print_Area" localSheetId="0">Data!$A$2</definedName><definedName name="Zeta">1</definedName></definedNames>"#,
        1,
    );
    parts.insert("xl/workbook.xml".to_owned(), xml.into_bytes());
    workbook = reopened(&parts);
    assert_eq!(print_area(&workbook, "Data").as_deref(), Some("Data!$A$2"));
    let mut sheet = workbook.sheet_mut("Data").unwrap();
    sheet.set_print_area(Some("A1:B2")).unwrap();
    sheet.set_print_titles(Some("1:1"), None).unwrap();
    assert_eq!(
        defined_names(&workbook.to_bytes().unwrap()),
        concat!(
            r#"<definedName name="Alpha">Data!$B$1</definedName>"#,
            r#"<definedName name="_xlnm.Print_Area" localSheetId="0" comment="kept">Data!$A$1:$B$2</definedName>"#,
            r#"<definedName name="_xlnm.Print_Titles" localSheetId="0">Data!$1:$1</definedName>"#,
            r#"<definedName name="Zeta">1</definedName>"#,
        )
    );
}

fn reopened(parts: &BTreeMap<String, Vec<u8>>) -> Workbook {
    let entries: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    Workbook::from_bytes(&zip_of(&entries)).unwrap()
}

#[test]
fn the_print_names_follow_the_sheet_through_new_rows_and_a_rename_that_needs_quotes() {
    // The sheet operations keep them (sheet-ops.tsv); here the rows, and an apostrophe in a new name.
    let mut workbook = Workbook::with_sheet_names(&["Data", "Q1 data"]).unwrap();
    let mut sheet = workbook.sheet_mut("Q1 data").unwrap();
    sheet.set_print_area(Some("A2:B10")).unwrap();
    sheet.set_print_titles(Some("1:1"), Some("A:A")).unwrap();
    workbook.rename_sheet("Q1 data", "O'Hara").unwrap();
    workbook
        .sheet_mut("O'Hara")
        .unwrap()
        .insert_rows("1:2")
        .unwrap();
    let saved = workbook.to_bytes().unwrap();
    assert_eq!(
        defined_names(&saved),
        concat!(
            r#"<definedName name="_xlnm.Print_Area" localSheetId="1">'O''Hara'!$A$4:$B$12</definedName>"#,
            r#"<definedName name="_xlnm.Print_Titles" localSheetId="1">'O''Hara'!$A:$A,'O''Hara'!$3:$3</definedName>"#,
        )
    );
    assert_eq!(
        print_area(&workbook, "O'Hara").as_deref(),
        Some("'O''Hara'!$A$4:$B$12")
    );
}

#[test]
fn a_print_area_is_a_range_of_the_sheet_and_a_defined_name_for_it_is_refused_with_the_setter_to_use()
 {
    let mut workbook = Workbook::with_sheet_names(&["Data", "Other"]).unwrap();
    let before = workbook.to_bytes().unwrap();
    for (area, message) in [
        ("Other!A1:B2", "names the sheet \"Other\""),
        ("'O''Brien'!A1", "names the sheet \"O'Brien\""),
        ("Totals", "is not a range it takes"),
    ] {
        let error = workbook
            .sheet_mut("Data")
            .unwrap()
            .set_print_area(Some(area))
            .unwrap_err();
        assert!(matches!(error, Error::InvalidArgument(_)), "{area}");
        assert!(error.to_string().contains(message), "{area}: {error}");
    }
    for (rows, columns, message) in [
        (Some("A:B"), None, "the title rows"),
        (Some("1:2,5:6"), None, "one span of whole rows"),
    ] {
        let error = workbook
            .sheet_mut("Data")
            .unwrap()
            .set_print_titles(rows, columns)
            .unwrap_err();
        assert!(error.to_string().contains(message), "{rows:?}: {error}");
    }
    assert_eq!(workbook.to_bytes().unwrap(), before, "nothing was written");

    for (name, setter) in [
        ("_xlnm.Print_Area", "set_print_area"),
        ("_xlnm.print_titles", "set_print_titles"),
        ("_xlnm._FilterDatabase", "autofilter"),
    ] {
        let scope = NameScope::Sheet("Data");
        for error in [
            workbook
                .define_name(name, "Data!$A$1", scope, NameOptions::default())
                .unwrap_err(),
            workbook.remove_name(name, scope).unwrap_err(),
            workbook.rename_name(name, "Mine", scope).unwrap_err(),
        ] {
            assert!(matches!(error, Error::Refused(_)), "{name}");
            assert!(error.to_string().contains(setter), "{name}: {error}");
        }
    }
}

#[test]
fn the_render_prints_the_print_area_that_was_set() {
    let options = RenderOptions::default().with_bundled_fonts_only(true);
    let mut workbook = Workbook::new();
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet.set_value("A1", "top").unwrap();
    sheet.set_value("A400", "bottom").unwrap();
    let pages = |workbook: &Workbook| workbook.page_count(&options).unwrap();
    let all = pages(&workbook);
    assert!(all > 1, "{all} pages");
    workbook
        .sheet_at_mut(0)
        .unwrap()
        .set_print_area(Some("A1:B5"))
        .unwrap();
    assert_eq!(pages(&workbook), 1);
    workbook
        .sheet_at_mut(0)
        .unwrap()
        .set_print_area(None)
        .unwrap();
    assert_eq!(pages(&workbook), all);
}

/// A workbook of sheets named `names` whose `xl/workbook.xml` and sheet parts are edited by `edit`.
fn made(names: &[&str], edit: impl FnOnce(&mut BTreeMap<String, Vec<u8>>)) -> Workbook {
    let workbook = Workbook::with_sheet_names(names).unwrap();
    let mut parts = package_parts(&workbook.to_bytes().unwrap());
    edit(&mut parts);
    reopened(&parts)
}

fn replace_in(parts: &mut BTreeMap<String, Vec<u8>>, part: &str, from: &str, to: &str) {
    let xml = String::from_utf8(parts[part].clone()).unwrap();
    assert!(xml.contains(from), "{part} holds {from}");
    parts.insert(part.to_owned(), xml.replacen(from, to, 1).into_bytes());
}

/// `xl/workbook.xml` with what lies from `ends.0` to `ends.1` replaced by `with`.
fn cut(parts: &mut BTreeMap<String, Vec<u8>>, ends: (&str, &str), with: &str) {
    let xml = String::from_utf8(parts["xl/workbook.xml"].clone()).unwrap();
    let (start, end) = (
        xml.find(ends.0).unwrap(),
        xml.find(ends.1).unwrap() + ends.1.len(),
    );
    let edited = format!("{}{with}{}", &xml[..start], &xml[end..]);
    parts.insert("xl/workbook.xml".to_owned(), edited.into_bytes());
}

fn book_view(saved: &[u8]) -> String {
    let xml = part_text(saved, "xl/workbook.xml");
    xml.find("<workbookView").map_or(String::new(), |at| {
        xml[at..].split("/>").next().unwrap().to_owned() + "/>"
    })
}

/// The sheets, by number from 1, whose view says they are selected.
fn selected(saved: &[u8], count: usize) -> Vec<usize> {
    (1..=count)
        .filter(|number| {
            part_text(saved, &format!("xl/worksheets/sheet{number}.xml"))
                .contains("tabSelected=\"1\"")
        })
        .collect()
}

#[test]
fn the_active_sheet_is_the_tab_the_workbook_opens_on_and_the_only_one_selected() {
    // What a view says is the oxml table's; here, the workbook's view and every sheet of it.
    let scrolled = made(&["A", "B", "C"], |parts| {
        replace_in(
            parts,
            "xl/workbook.xml",
            "<workbookView ",
            r#"<workbookView activeTab="2" firstSheet="2" "#,
        );
    });
    let no_book_views = made(&["A", "B", "C"], |parts| {
        cut(parts, ("<bookViews>", "</bookViews>"), "");
    });
    let new = || Workbook::with_sheet_names(&["A", "B", "C"]).unwrap();
    let cases: Vec<(&str, Workbook, &str, &str, Vec<usize>)> = vec![
        ("the last tab", new(), "C", r#"activeTab="2""#, vec![3]),
        (
            "the tab bar scrolled past the tab: it opens at the tab",
            scrolled,
            "A",
            r#"activeTab="0" firstSheet="0""#,
            vec![1],
        ),
        (
            "a workbook with no bookViews",
            no_book_views,
            "C",
            r#"activeTab="2""#,
            vec![3],
        ),
    ];
    for (case, mut workbook, name, attributes, selection) in cases {
        workbook
            .set_active_sheet(name)
            .unwrap_or_else(|e| panic!("{case}: {e}"));
        assert_eq!(workbook.active_sheet().unwrap().name(), name, "{case}");
        let saved = workbook.to_bytes().unwrap();
        assert!(
            book_view(&saved).contains(attributes),
            "{case}: {}",
            book_view(&saved)
        );
        assert_eq!(selected(&saved, 3), selection, "{case}");
        let reopened = Workbook::from_bytes(&saved).unwrap();
        assert_eq!(
            reopened.active_sheet().unwrap().name(),
            name,
            "{case}: saved"
        );
        assert_eq!(reopened.to_bytes().unwrap(), saved, "{case}");
    }

    // The tab it is on already: not a byte changes.
    let mut workbook = new();
    let before = workbook.to_bytes().unwrap();
    workbook.set_active_sheet("A").unwrap();
    assert_eq!(workbook.to_bytes().unwrap(), before);

    // A workbook that lists no sheet has none to open on, and none to name.
    let empty = made(&["A"], |parts| {
        cut(parts, ("<sheets>", "</sheets>"), "<sheets/>");
    });
    assert!(empty.active_sheet().is_none());
}

#[test]
fn a_hidden_or_unknown_sheet_cannot_be_the_active_sheet_and_a_chartsheet_is_selected_with_the_rest()
{
    let mut workbook = Workbook::with_sheet_names(&["A", "B", "C"]).unwrap();
    workbook.set_sheet_state("B", SheetState::Hidden).unwrap();
    workbook
        .set_sheet_state("C", SheetState::VeryHidden)
        .unwrap();
    let before = workbook.to_bytes().unwrap();
    for (name, message) in [
        ("B", "is hidden"),
        ("C", "is veryHidden"),
        ("Nope", "no sheet is named"),
    ] {
        let error = workbook.set_active_sheet(name).unwrap_err();
        assert!(error.to_string().contains(message), "{name}: {error}");
    }
    assert_eq!(workbook.to_bytes().unwrap(), before);

    // A chartsheet can be the tab it opens on, and loses its selection when another sheet takes it.
    let mut parts = package_parts(&crate::sheet_ops::with_a_chartsheet().to_bytes().unwrap());
    parts.insert(
        "xl/chartsheets/sheet1.xml".to_owned(),
        format!(
            r#"<chartsheet {MAIN}><chartsheetViews><chartsheetView tabSelected="1" workbookViewId="0"/></chartsheetViews></chartsheet>"#
        )
        .into_bytes(),
    );
    let mut workbook = reopened(&parts);
    let chart_selected = |workbook: &Workbook| {
        let saved = workbook.to_bytes().unwrap();
        part_text(&saved, "xl/chartsheets/sheet1.xml").contains("tabSelected")
    };
    workbook.set_active_sheet("Data").unwrap();
    let saved = workbook.to_bytes().unwrap();
    assert!(!chart_selected(&workbook));
    assert_eq!(selected(&saved, 3), vec![1]);
    workbook.set_active_sheet("Chart").unwrap();
    let saved = workbook.to_bytes().unwrap();
    assert!(chart_selected(&workbook) && book_view(&saved).contains(r#"activeTab="3""#));
    assert_eq!(selected(&saved, 3), Vec::<usize>::new());
}
