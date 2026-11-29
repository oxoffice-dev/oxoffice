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

fn text(value: &str) -> Option<String> {
    Some(value.to_owned())
}

#[test]
fn headers_and_footers_are_written_in_header_footer_at_its_place_in_the_sheet() {
    let margins = r#"<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/>"#;
    let setup = r#"<pageSetup paperSize="9" r:id="rId1"/>"#;
    let tail =
        r#"<drawing r:id="rId2"/><tableParts count="1"><tablePart r:id="rId3"/></tableParts>"#;
    let title = HeaderFooterPatch {
        odd_header: text("&CReport"),
        odd_footer: text("&LPrinted &D&RPage &P of &N"),
        ..HeaderFooterPatch::default()
    };
    let flags = HeaderFooterPatch {
        different_odd_even: Some(true),
        different_first: Some(true),
        scale_with_doc: Some(false),
        align_with_margins: Some(false),
        even_footer: text("&CEven"),
        first_header: text("&CFirst"),
        ..HeaderFooterPatch::default()
    };
    let cases: Vec<(&str, String, HeaderFooterPatch, String)> = vec![
        (
            "between the page setup and the drawing, the codes as given",
            sheet(&format!("<sheetData/>{margins}{setup}{tail}")),
            title.clone(),
            sheet(&format!(
                r#"<sheetData/>{margins}{setup}<headerFooter><oddHeader>&amp;CReport</oddHeader><oddFooter>&amp;LPrinted &amp;D&amp;RPage &amp;P of &amp;N</oddFooter></headerFooter>{tail}"#
            )),
        ),
        (
            "a sheet with only its data: after the data",
            sheet("<sheetData/>"),
            title.clone(),
            sheet(
                r#"<sheetData/><headerFooter><oddHeader>&amp;CReport</oddHeader><oddFooter>&amp;LPrinted &amp;D&amp;RPage &amp;P of &amp;N</oddFooter></headerFooter>"#,
            ),
        ),
        (
            "the flags as Excel writes them, the texts in schema order",
            sheet(&format!(
                r#"<sheetData/>{setup}<headerFooter><oddHeader>&amp;CA</oddHeader></headerFooter>"#
            )),
            flags,
            sheet(&format!(
                r#"<sheetData/>{setup}<headerFooter differentOddEven="1" differentFirst="1" scaleWithDoc="0" alignWithMargins="0"><oddHeader>&amp;CA</oddHeader><evenFooter>&amp;CEven</evenFooter><firstHeader>&amp;CFirst</firstHeader></headerFooter>"#
            )),
        ),
        (
            "empty texts remove the header and the footer, and the element with them",
            sheet(&format!(
                r#"<sheetData/>{setup}<headerFooter><oddHeader>&amp;CA</oddHeader><oddFooter>&amp;CB</oddFooter></headerFooter>"#
            )),
            HeaderFooterPatch {
                odd_header: text(""),
                odd_footer: text(""),
                ..HeaderFooterPatch::default()
            },
            sheet(&format!("<sheetData/>{setup}")),
        ),
        (
            "a root that binds a prefix: every element written takes it",
            r#"<x:worksheet xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><x:sheetData/></x:worksheet>"#.to_owned(),
            title.clone(),
            r#"<x:worksheet xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><x:sheetData/><x:headerFooter><x:oddHeader>&amp;CReport</x:oddHeader><x:oddFooter>&amp;LPrinted &amp;D&amp;RPage &amp;P of &amp;N</x:oddFooter></x:headerFooter></x:worksheet>"#.to_owned(),
        ),
        (
            "what the sheet already says: not a byte changes",
            sheet(
                r#"<sheetData/><headerFooter><oddHeader>&amp;CReport</oddHeader><oddFooter>&amp;LPrinted &amp;D&amp;RPage &amp;P of &amp;N</oddFooter></headerFooter>"#,
            ),
            title,
            sheet(
                r#"<sheetData/><headerFooter><oddHeader>&amp;CReport</oddHeader><oddFooter>&amp;LPrinted &amp;D&amp;RPage &amp;P of &amp;N</oddFooter></headerFooter>"#,
            ),
        ),
    ];
    for (case, source, patch, expected) in cases {
        let mut workbook = workbook_with_sheet(&source);
        workbook
            .sheet_at_mut(0)
            .unwrap()
            .set_page_setup(&headers(patch))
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
    }
}

#[test]
fn headers_and_footers_read_back_before_and_after_a_save_with_a_line_break_and_an_ampersand_kept() {
    let mut workbook = Workbook::new();
    let patch = HeaderFooterPatch {
        odd_header: text("&LQ1 && Q2\n&CReport\u{1}&R&D"),
        first_footer: text("&CFirst"),
        different_first: Some(true),
        scale_with_doc: Some(false),
        ..HeaderFooterPatch::default()
    };
    workbook
        .sheet_at_mut(0)
        .unwrap()
        .set_page_setup(&headers(patch))
        .unwrap();
    let reopened = Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap();
    for (case, book) in [("staged", &workbook), ("saved", &reopened)] {
        let read = book
            .sheet_at(0)
            .unwrap()
            .page_setup()
            .unwrap()
            .header_footer;
        assert_eq!(
            (
                read.odd_header.as_deref(),
                read.odd_footer.as_deref(),
                read.first_footer.as_deref(),
                (
                    read.different_odd_even,
                    read.different_first,
                    read.scale_with_doc,
                    read.align_with_margins
                )
            ),
            (
                Some("&LQ1 && Q2\n&CReport\u{1}&R&D"),
                None,
                Some("&CFirst"),
                (false, true, false, true)
            ),
            "{case}"
        );
    }
}

#[test]
fn a_header_over_255_characters_is_refused_naming_the_text_and_nothing_is_written() {
    let long = |count: usize| "x".repeat(count);
    // An emoji counts for two in Excel (UTF-16), so 128 of them are over.
    let cases: [(&str, HeaderFooterPatch, Option<&str>); 5] = [
        (
            "255 characters",
            HeaderFooterPatch {
                odd_header: text(&long(255)),
                even_footer: text(&long(255)),
                ..HeaderFooterPatch::default()
            },
            None,
        ),
        (
            "256 characters of a footer",
            HeaderFooterPatch {
                odd_footer: text(&long(256)),
                ..HeaderFooterPatch::default()
            },
            Some("odd_footer is at most 255 characters"),
        ),
        (
            "one text over among texts that fit",
            HeaderFooterPatch {
                odd_header: text("&CReport"),
                first_header: text(&long(300)),
                ..HeaderFooterPatch::default()
            },
            Some("first_header is at most 255 characters"),
        ),
        (
            "128 emoji, 256 UTF-16 units",
            HeaderFooterPatch {
                even_header: text(&"\u{1F600}".repeat(128)),
                ..HeaderFooterPatch::default()
            },
            Some("even_header is at most 255 characters"),
        ),
        (
            "127 emoji, 254 units",
            HeaderFooterPatch {
                even_header: text(&"\u{1F600}".repeat(127)),
                ..HeaderFooterPatch::default()
            },
            None,
        ),
    ];
    for (case, patch, refusal) in cases {
        let mut workbook = Workbook::new();
        let before = workbook.to_bytes().unwrap();
        let made = workbook
            .sheet_at_mut(0)
            .unwrap()
            .set_page_setup(&headers(patch));
        match refusal {
            None => made.unwrap_or_else(|e| panic!("{case}: {e}")),
            Some(message) => {
                let error = made.unwrap_err();
                assert!(matches!(error, Error::InvalidArgument(_)), "{case}");
                assert!(error.to_string().contains(message), "{case}: {error}");
                assert_eq!(workbook.to_bytes().unwrap(), before, "{case}");
            }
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
            "one range, absolute, the sheet name bare",
            "Data",
            vec![Print::Area(Some("a1:b10"))],
            area(0, "Data!$A$1:$B$10"),
        ),
        (
            "ranges, a cell, rows and columns; a sheet name that needs quotes, once on each",
            "Q1 data",
            vec![Print::Area(Some("A1:B10, $D$1, 3:4, F:G"))],
            area(
                1,
                "'Q1 data'!$A$1:$B$10,'Q1 data'!$D$1,'Q1 data'!$3:$4,'Q1 data'!$F:$G",
            ),
        ),
        (
            "what the print area reads back is taken back, the sheet's own name in any case",
            "Q1 data",
            vec![Print::Area(Some("'q1 DATA'!$A$1:$B$2,'Q1 data'!$D$4"))],
            area(1, "'Q1 data'!$A$1:$B$2,'Q1 data'!$D$4"),
        ),
        (
            "rows and columns repeated: the columns first, as Excel writes them",
            "Q1 data",
            vec![Print::Titles(Some("1:2"), Some("A:B"))],
            titles(1, "'Q1 data'!$A:$B,'Q1 data'!$1:$2"),
        ),
        (
            "one row, one column",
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
            "set again, the record is changed where it is",
            "Data",
            vec![Print::Area(Some("A1:C9")), Print::Area(Some("A1:D9"))],
            area(0, "Data!$A$1:$D$9"),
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
        let mut workbook = Workbook::with_sheet_names(&["Data", "Q1 data"]).unwrap();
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
        // It reads back as the sheet's print area, and written again says the same.
        let reopened = Workbook::from_bytes(&saved).unwrap();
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
fn the_print_names_follow_the_sheet_through_a_rename_a_move_a_removal_and_new_rows() {
    let mut workbook = Workbook::with_sheet_names(&["Data", "Q1 data", "Other"]).unwrap();
    {
        let mut sheet = workbook.sheet_mut("Q1 data").unwrap();
        sheet.set_print_area(Some("A2:B10")).unwrap();
        sheet.set_print_titles(Some("1:1"), Some("A:A")).unwrap();
    }
    let read = |workbook: &Workbook| defined_names(&workbook.to_bytes().unwrap());
    let both = |local: u32, sheet: &str, area: &str, titles: &str| {
        format!(
            r#"<definedName name="_xlnm.Print_Area" localSheetId="{local}">{sheet}!{area}</definedName><definedName name="_xlnm.Print_Titles" localSheetId="{local}">{sheet}!{}</definedName>"#,
            titles.replace(',', &format!(",{sheet}!"))
        )
    };
    assert_eq!(
        read(&workbook),
        both(1, "'Q1 data'", "$A$2:$B$10", "$A:$A,$1:$1")
    );

    workbook.rename_sheet("Q1 data", "Totals").unwrap();
    assert_eq!(
        read(&workbook),
        both(1, "Totals", "$A$2:$B$10", "$A:$A,$1:$1")
    );
    workbook
        .sheet_mut("Totals")
        .unwrap()
        .insert_rows("1:2")
        .unwrap();
    assert_eq!(
        read(&workbook),
        both(1, "Totals", "$A$4:$B$12", "$A:$A,$3:$3")
    );
    workbook.move_sheet("Totals", 0).unwrap();
    assert_eq!(
        read(&workbook),
        both(0, "Totals", "$A$4:$B$12", "$A:$A,$3:$3")
    );
    workbook.remove_sheet("Other").unwrap();
    assert_eq!(
        read(&workbook),
        both(0, "Totals", "$A$4:$B$12", "$A:$A,$3:$3")
    );
    assert_eq!(
        print_area(&workbook, "Totals").as_deref(),
        Some("Totals!$A$4:$B$12")
    );
    workbook.remove_sheet("Totals").unwrap();
    assert_eq!(read(&workbook), "");
}

#[test]
fn a_print_area_is_a_range_of_the_sheet_and_a_defined_name_for_it_is_refused_with_the_setter_to_use()
 {
    let mut workbook = Workbook::with_sheet_names(&["Data", "Other"]).unwrap();
    let before = workbook.to_bytes().unwrap();
    let cases = [
        ("Other!A1:B2", "names the sheet \"Other\""),
        ("Totals", "is not a range it takes"),
        ("A1:XFE5", "is not a range it takes"),
        ("A1:B2,", "is not a range it takes"),
        ("", "is not a range it takes"),
    ];
    for (area, message) in cases {
        let error = workbook
            .sheet_mut("Data")
            .unwrap()
            .set_print_area(Some(area))
            .unwrap_err();
        assert!(matches!(error, Error::InvalidArgument(_)), "{area}");
        assert!(error.to_string().contains(message), "{area}: {error}");
    }
    let titles = [
        (Some("A:B"), None, "the title rows"),
        (None, Some("1:2"), "the title columns"),
        (Some("1:2,5:6"), None, "one span of whole rows"),
        (Some("A1"), None, "the title rows"),
    ];
    for (rows, columns, message) in titles {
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
    ] {
        let refs = "Data!$A$1:$B$2";
        let made = workbook
            .define_name(name, refs, NameScope::Sheet("Data"), NameOptions::default())
            .unwrap_err();
        let removed = workbook
            .remove_name(name, NameScope::Sheet("Data"))
            .unwrap_err();
        let renamed = workbook
            .rename_name(name, "Mine", NameScope::Sheet("Data"))
            .unwrap_err();
        for error in [made, removed, renamed] {
            assert!(matches!(error, Error::Refused(_)), "{name}");
            assert!(error.to_string().contains(setter), "{name}: {error}");
        }
    }
    let filter = workbook
        .define_name(
            "_xlnm._FilterDatabase",
            "Data!$A$1:$B$2",
            NameScope::Workbook,
            NameOptions::default(),
        )
        .unwrap_err();
    assert!(filter.to_string().contains("autofilter"), "{filter}");

    // A chartsheet has no cells to print.
    let mut workbook = crate::sheet_ops::with_a_chartsheet();
    let mut chart = workbook.sheet_mut("Chart").unwrap();
    for error in [
        chart.set_print_area(Some("A1:B2")).unwrap_err(),
        chart.set_print_titles(Some("1:1"), None).unwrap_err(),
    ] {
        assert!(matches!(error, Error::Refused(_)));
        assert!(error.to_string().contains("is a chartsheet"), "{error}");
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
    type Case = (
        &'static str,
        Workbook,
        &'static str,
        &'static str,
        Vec<usize>,
    );
    let grouped = made(&["A", "B", "C"], |parts| {
        replace_in(
            parts,
            "xl/worksheets/sheet2.xml",
            r#"<sheetView "#,
            r#"<sheetView tabSelected="1" "#,
        );
    });
    let scrolled = made(&["A", "B", "C"], |parts| {
        replace_in(
            parts,
            "xl/workbook.xml",
            "<workbookView ",
            r#"<workbookView activeTab="2" firstSheet="2" "#,
        );
    });
    let no_views = made(&["A", "B", "C"], |parts| {
        let xml = String::from_utf8(parts["xl/workbook.xml"].clone()).unwrap();
        let start = xml.find("<bookViews>").unwrap();
        let end = xml.find("</bookViews>").unwrap() + "</bookViews>".len();
        parts.insert(
            "xl/workbook.xml".to_owned(),
            format!("{}{}", &xml[..start], &xml[end..]).into_bytes(),
        );
        parts.insert(
            "xl/worksheets/sheet3.xml".to_owned(),
            sheet("<sheetData/>").into_bytes(),
        );
    });
    let cases: Vec<Case> = vec![
        (
            "the last tab: activeTab, and its view selected alone",
            Workbook::with_sheet_names(&["A", "B", "C"]).unwrap(),
            "C",
            r#"activeTab="2""#,
            vec![3],
        ),
        (
            "a selection of several tabs ends in the one",
            grouped,
            "B",
            r#"activeTab="1""#,
            vec![2],
        ),
        (
            "the tab bar scrolled past the tab: it opens at the tab",
            scrolled,
            "A",
            r#"activeTab="0" firstSheet="0""#,
            vec![1],
        ),
        (
            "a workbook with no bookViews, a sheet with no sheetViews",
            no_views,
            "C",
            r#"activeTab="2""#,
            vec![3],
        ),
    ];
    for (case, mut workbook, name, attributes, selection) in cases {
        workbook
            .set_active_sheet(name)
            .unwrap_or_else(|e| panic!("{case}: {e}"));
        assert_eq!(workbook.active_sheet().name(), name, "{case}");
        let saved = workbook.to_bytes().unwrap();
        let view = book_view(&saved);
        assert!(view.contains(attributes), "{case}: {view}");
        assert_eq!(selected(&saved, 3), selection, "{case}");
        let reopened = Workbook::from_bytes(&saved).unwrap();
        assert_eq!(reopened.active_sheet().name(), name, "{case}: saved");
        assert_eq!(reopened.to_bytes().unwrap(), saved, "{case}");
    }

    // The tab it is on already, and a workbook that opens on its first tab: not a byte changes.
    let mut workbook = Workbook::with_sheet_names(&["A", "B"]).unwrap();
    let before = workbook.to_bytes().unwrap();
    assert_eq!(workbook.active_sheet().name(), "A");
    workbook.set_active_sheet("A").unwrap();
    assert_eq!(workbook.to_bytes().unwrap(), before);
}

#[test]
fn a_hidden_sheet_or_an_unknown_one_cannot_be_the_active_sheet_and_nothing_changes() {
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
    // Shown again, it can be.
    workbook.set_sheet_state("B", SheetState::Visible).unwrap();
    workbook.set_active_sheet("B").unwrap();
    assert_eq!(workbook.active_sheet().name(), "B");

    // A chartsheet can: the tab it opens on is a chart.
    let mut workbook = crate::sheet_ops::with_a_chartsheet();
    workbook.set_active_sheet("Chart").unwrap();
    let saved = workbook.to_bytes().unwrap();
    assert!(book_view(&saved).contains(r#"activeTab="3""#));
    assert_eq!(selected(&saved, 3), Vec::<usize>::new());
}
