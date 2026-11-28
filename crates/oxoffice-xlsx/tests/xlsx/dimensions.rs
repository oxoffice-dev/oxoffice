//! Column widths and row heights read as the sheet stores them: what the
//! setters write reads back, what producers write reads as they meant it,
//! and a filter's hidden rows are told from the ones hidden by hand.

use oxoffice_xlsx::{
    ColumnDimension, HiddenBy, HiddenRow, RowDimension, SheetFormat, Workbook, WorksheetMut,
};

use crate::support::{corpus_bytes, workbook_with_sheet};

const MAIN: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;

fn sheet_xml(before_data: &str, rows: &str) -> String {
    format!(r#"<worksheet {MAIN}>{before_data}<sheetData>{rows}</sheetData></worksheet>"#)
}

fn widths(sheet: &oxoffice_xlsx::Worksheet<'_>, columns: &str) -> Option<f64> {
    sheet.column_dimension(columns).unwrap().width
}

#[test]
fn a_width_or_height_the_setters_write_reads_back_as_set() {
    let mut workbook = Workbook::new();
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    let write = |sheet: &mut WorksheetMut<'_>| {
        for (columns, width) in [
            ("A", 20.0),
            ("B:C", 8.43),
            ("D", 0.5),
            ("E", 255.0),
            ("F", 1.0),
        ] {
            sheet.set_column_width(columns, width).unwrap();
        }
        for (rows, height) in [("1", 30.0), ("3:4", 12.75), ("6", 409.5), ("9", 0.25)] {
            sheet.set_row_height(rows, height).unwrap();
        }
    };
    write(&mut sheet);
    // Before a save, and after one.
    let saved = Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap();
    for workbook in [&workbook, &saved] {
        let sheet = workbook.sheet_at(0).unwrap();
        for (columns, width) in [
            ("A", 20.0),
            ("B:C", 8.43),
            ("D", 0.5),
            ("E", 255.0),
            ("F", 1.0),
        ] {
            let dimension = sheet.column_dimension(columns).unwrap();
            assert_eq!(dimension.width, Some(width), "{columns}");
            assert!(dimension.custom_width && !dimension.hidden, "{columns}");
        }
        for (rows, height) in [("1", 30.0), ("3:4", 12.75), ("6", 409.5), ("9", 0.25)] {
            let dimension = sheet.row_dimension(rows).unwrap();
            assert_eq!(dimension.height, Some(height), "{rows}");
            assert!(dimension.custom_height, "{rows}");
        }
        // A width between two pixels reads as the pixel Excel stores.
        assert_eq!(widths(&sheet, "G"), None);
    }
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet.set_column_width("G", 12.3).unwrap();
    assert_eq!(widths(&workbook.sheet_at(0).unwrap(), "G"), Some(12.29));
}

#[test]
fn what_a_sheet_writes_reads_as_the_producer_meant_it() {
    let xml = sheet_xml(
        r#"<sheetFormatPr baseColWidth="10" defaultRowHeight="15" outlineLevelRow="2" zeroHeight="1"/><cols><col min="1" max="2" width="14.6640625" customWidth="1"/><col min="3" max="3" width="9.140625" style="4"/><col min="5" max="6" width="0" hidden="1" outlineLevel="1" collapsed="1" bestFit="1"/></cols>"#,
        r#"<row r="1" ht="30" customHeight="1"/><row r="2" ht="17.35"/><row r="3" hidden="true" outlineLevel="1"/><row r="4" collapsed="1" s="7" customFormat="1"/><row r="5"><c r="A5"><v>1</v></c></row><row r="6" s="7"/>"#,
    );
    let workbook = workbook_with_sheet(&xml);
    let sheet = workbook.sheet_at(0).unwrap();
    assert_eq!(
        sheet.sheet_format().unwrap(),
        SheetFormat {
            default_column_width: 10.71,
            default_row_height: 15.0,
            custom_height: false,
            zero_height: true,
            outline_level_column: 0,
            outline_level_row: 2,
            summary_below: true,
            summary_right: true,
        }
    );
    let column =
        |first, last, width, stored, custom, hidden, outline, collapsed, best_fit, style| {
            ColumnDimension {
                first,
                last,
                width,
                stored_width: stored,
                custom_width: custom,
                best_fit,
                hidden,
                outline_level: outline,
                collapsed,
                style,
            }
        };
    assert_eq!(
        sheet.column_dimensions().unwrap(),
        [
            column(
                0,
                1,
                Some(14.0),
                Some(14.6640625),
                true,
                false,
                0,
                false,
                false,
                0
            ),
            column(
                2,
                2,
                Some(8.43),
                Some(9.140625),
                false,
                false,
                0,
                false,
                false,
                4
            ),
            column(4, 5, Some(0.0), Some(0.0), false, true, 1, true, true, 0),
        ]
    );
    let row = |row, height: Option<f64>, custom, hidden, outline, collapsed, style| RowDimension {
        row,
        last: row,
        height,
        custom_height: custom,
        hidden,
        hidden_by: hidden.then_some(HiddenBy::Manual),
        outline_level: outline,
        collapsed,
        style,
    };
    assert_eq!(
        sheet.row_dimensions().unwrap(),
        [
            row(0, Some(30.0), true, false, 0, false, None),
            row(1, Some(17.35), false, false, 0, false, None),
            row(2, None, false, true, 1, false, None),
            row(3, None, false, false, 0, true, Some(7)),
        ],
        "row 5 says nothing and row 6 has a style without customFormat"
    );
    // A column or row no element names, and a run read one column at a time.
    assert_eq!(sheet.column_dimension("D").unwrap().width, None);
    assert_eq!(sheet.column_dimension("B").unwrap().first, 1);
    assert_eq!(sheet.row_dimension("5").unwrap().height, None);
    for refusal in [
        sheet.column_dimension("B:C").unwrap_err().to_string(),
        sheet.row_dimension("1:2").unwrap_err().to_string(),
    ] {
        assert!(refusal.contains("do not share"), "{refusal}");
    }
}

#[test]
fn a_filter_with_a_criterion_hides_rows_that_hand_hidden_rows_are_told_from() {
    let rows = r#"<row r="1" hidden="1"/><row r="2" hidden="1"/><row r="3"/><row r="4" hidden="1"/><row r="5" hidden="1"/>"#;
    let group = r#"<row r="1" hidden="1"/><row r="2" hidden="1" outlineLevel="1"/><row r="3" hidden="1" outlineLevel="1" collapsed="1"/><row r="4" hidden="1"/>"#;
    let criterion = r#"<autoFilter ref="A1:C4"><filterColumn colId="0"><filters><filter val="x"/></filters></filterColumn></autoFilter>"#;
    let buttons =
        r#"<autoFilter ref="A1:C4"><filterColumn colId="0" hiddenButton="1"/></autoFilter>"#;
    let applied = r#"<sheetPr filterMode="1"/>"#;
    // (case, sheetPr, rows, autoFilter, defined name, manual rows, filtered rows)
    let cases = [
        ("no filter", "", rows, "", false, vec![0, 1, 3, 4], vec![]),
        (
            "a criterion: the header row stays manual, outside rows too",
            "",
            rows,
            criterion,
            false,
            vec![0, 4],
            vec![1, 3],
        ),
        (
            "buttons only hide nothing by themselves",
            "",
            rows,
            buttons,
            false,
            vec![0, 1, 3, 4],
            vec![],
        ),
        (
            "a collapsed group inside a filtered range is the group's",
            "",
            group,
            criterion,
            false,
            vec![0, 1, 2],
            vec![3],
        ),
        (
            "filterMode makes a filter without a criterion count",
            applied,
            rows,
            buttons,
            false,
            vec![0, 4],
            vec![1, 3],
        ),
        (
            "an advanced filter keeps its range in _FilterDatabase",
            applied,
            rows,
            "",
            true,
            vec![0, 4],
            vec![1, 3],
        ),
    ];
    for (case, pr, rows, filter, name, manual, filtered) in cases {
        let xml =
            format!(r#"<worksheet {MAIN}>{pr}<sheetData>{rows}</sheetData>{filter}</worksheet>"#);
        let mut workbook = workbook_with_sheet(&xml);
        if name {
            let mut parts = crate::support::package_parts(&workbook.to_bytes().unwrap());
            let text = String::from_utf8(parts["xl/workbook.xml"].clone()).unwrap();
            let names = r#"<definedNames><definedName name="_xlnm._FilterDatabase" localSheetId="0" hidden="1">Sheet1!$A$1:$C$4</definedName></definedNames>"#;
            let at = text
                .find("<calcPr")
                .unwrap_or_else(|| text.find("</workbook>").unwrap());
            let text = format!("{}{names}{}", &text[..at], &text[at..]);
            parts.insert("xl/workbook.xml".to_owned(), text.into_bytes());
            let entries: Vec<(&str, &[u8])> = parts
                .iter()
                .map(|(name, data)| (name.as_str(), data.as_slice()))
                .collect();
            workbook = Workbook::from_bytes(&crate::support::zip_of(&entries)).unwrap();
        }
        let hidden = workbook.sheet_at(0).unwrap().hidden_rows().unwrap();
        let expected: Vec<HiddenRow> = (0..5)
            .filter_map(|row| {
                let by = if manual.contains(&row) {
                    HiddenBy::Manual
                } else if filtered.contains(&row) {
                    HiddenBy::Filter
                } else {
                    return None;
                };
                Some(HiddenRow { row, by })
            })
            .collect();
        assert_eq!(hidden, expected, "{case}");
    }
}

#[test]
fn a_sheet_that_hides_its_unwritten_rows_says_so_for_one_row_and_for_many() {
    let xml = sheet_xml(
        r#"<sheetFormatPr defaultRowHeight="15" zeroHeight="1"/>"#,
        r#"<row r="2" ht="20" customHeight="1"/><row r="3" ht="20" customHeight="1"/>"#,
    );
    let workbook = workbook_with_sheet(&xml);
    let sheet = workbook.sheet_at(0).unwrap();
    let far = sheet.row_dimension("30000").unwrap();
    assert_eq!((far.hidden, far.hidden_by), (true, Some(HiddenBy::Manual)));
    let both = sheet.row_dimension("2:3").unwrap();
    assert_eq!((both.row, both.last, both.height), (1, 2, Some(20.0)));
    assert!(sheet.row_dimension("1:2").is_err());
    // The whole sheet in one call is answered from the written rows.
    assert!(sheet.row_dimension("1:1048576").is_err());
    let plain = workbook_with_sheet(&sheet_xml("", ""));
    let all = plain
        .sheet_at(0)
        .unwrap()
        .row_dimension("1:1048576")
        .unwrap();
    assert_eq!((all.row, all.last, all.hidden), (0, 1_048_575, false));
}

#[test]
fn a_width_under_another_digit_width_reads_off_by_the_documented_amount() {
    // Excel for Mac: 148 px of a 6 px digit is 23.83 digits; the 7 px rule
    // reads the stored value as 24, and `stored_width` stays exact.
    let xml = sheet_xml(
        r#"<cols><col min="1" max="1" width="24.6640625" customWidth="1"/></cols>"#,
        "",
    );
    let workbook = workbook_with_sheet(&xml);
    let column = workbook.sheet_at(0).unwrap().column_dimension("A").unwrap();
    assert_eq!(
        (column.width, column.stored_width),
        (Some(24.0), Some(24.6640625))
    );
}

#[test]
fn what_each_producer_wrote_reads_alike() {
    // The same budget, saved by Excel, LibreOffice and Google: the same
    // widths in characters (to the pixel), the same custom heights, the
    // same hidden rows, which the sheet's own filter hides.
    for producer in ["excel", "libreoffice", "google", "authored"] {
        let bytes = corpus_bytes(&format!("{producer}/budget.xlsx"));
        let workbook = Workbook::from_bytes(&bytes).unwrap();
        let sheet = workbook.sheet_at(0).unwrap();
        for (column, width) in [("A", 24.0), ("B", 14.0), ("G", 10.0)] {
            assert_eq!(widths(&sheet, column), Some(width), "{producer} {column}");
        }
        let custom: Vec<(u32, f64)> = sheet
            .row_dimensions()
            .unwrap()
            .iter()
            .filter(|row| row.custom_height && row.row < 10)
            .map(|row| (row.row, row.height.unwrap()))
            .collect();
        assert_eq!(custom, [(0, 30.0), (2, 32.25)], "{producer}");
        let hidden: Vec<(u32, HiddenBy)> = sheet
            .hidden_rows()
            .unwrap()
            .iter()
            .map(|hidden| (hidden.row, hidden.by))
            .collect();
        assert_eq!(
            hidden,
            [5, 6, 7, 9].map(|row| (row, HiddenBy::Filter)),
            "{producer}"
        );
    }
    // Excel stores the default as baseColWidth and defaultColWidth.
    let workbook = Workbook::from_bytes(&corpus_bytes("excel/budget.xlsx")).unwrap();
    let format = workbook.sheet_at(0).unwrap().sheet_format().unwrap();
    assert_eq!(
        (format.default_column_width, format.default_row_height),
        (8.14, 15.0)
    );
}

#[test]
fn a_table_filter_with_a_criterion_hides_its_rows_like_the_sheets_does() {
    // Row 5 of the second sheet is hidden, under the header of its table
    // (A4:F16); whether it is the filter's depends on a criterion.
    let filter = r#"xr:uid="{00000000-0009-0000-0100-000001000000}"/>"#;
    let with_criterion = format!(
        r#"{}><filterColumn colId="0"><filters><filter val="x"/></filters></filterColumn></autoFilter>"#,
        filter.trim_end_matches("/>")
    );
    for (case, table_edit, by) in [
        ("a criterion", with_criterion.as_str(), HiddenBy::Filter),
        ("buttons only", filter, HiddenBy::Manual),
    ] {
        let mut parts = crate::support::package_parts(&corpus_bytes("excel/budget.xlsx"));
        for (part, from, to) in [
            ("xl/tables/table1.xml", filter, table_edit),
            (
                "xl/worksheets/sheet2.xml",
                r#"<row r="5" spans="1:6""#,
                r#"<row r="5" hidden="1" spans="1:6""#,
            ),
        ] {
            let text = String::from_utf8(parts[part].clone()).unwrap();
            assert!(text.contains(from), "{part}");
            parts.insert(part.to_owned(), text.replace(from, to).into_bytes());
        }
        let entries: Vec<(&str, &[u8])> = parts
            .iter()
            .map(|(name, data)| (name.as_str(), data.as_slice()))
            .collect();
        let workbook = Workbook::from_bytes(&crate::support::zip_of(&entries)).unwrap();
        let hidden = workbook.sheet_at(1).unwrap().hidden_rows().unwrap();
        assert_eq!(hidden, [HiddenRow { row: 4, by }], "{case}");
    }
}

#[test]
fn an_edit_not_yet_saved_reads_and_a_sheet_without_cells_reads_empty() {
    let mut workbook =
        workbook_with_sheet(&sheet_xml("", r#"<row r="1" ht="20" customHeight="1"/>"#));
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet.set_row_height("1", 22.5).unwrap();
    sheet.set_row_height("3", 11.0).unwrap();
    sheet.set_column_width("B", 9.0).unwrap();
    let sheet = workbook.sheet_at(0).unwrap();
    let heights: Vec<(u32, Option<f64>)> = sheet
        .row_dimensions()
        .unwrap()
        .iter()
        .map(|row| (row.row, row.height))
        .collect();
    assert_eq!(heights, [(0, Some(22.5)), (2, Some(11.0))]);
    assert_eq!(widths(&sheet, "B"), Some(9.0));
    assert_eq!(sheet.sheet_format().unwrap().default_column_width, 8.43);
}
