//! Merges, hidden rows and columns, outlines, default sizes and panes
//! (piece 9 of #724). One table for each family: a sheet, a script of calls,
//! and the sheet part after it, or the refusal.
//!
//! Rows marked `L<n>` follow a rule the spec proposes for the Excel
//! question of that number (`handoff/xlsx2/kits/layout-questions.md`): the
//! Excel answer replaces the expected text if it differs.

use oxoffice_xlsx::{Panes, Workbook};

use oxoffice_xlsx_oxml::namespaces::rel_types;

use crate::support::{corpus_workbooks, package_parts, part_text, workbook_with_sheet};

const MAIN: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;

fn doc(inner: &str) -> String {
    format!(r#"<worksheet {MAIN}>{inner}</worksheet>"#)
}

/// Runs a script, one call a line (`hide_rows 3:5`), and gives the sheet part
/// as saved, or the text of the first refusal.
fn run(xml: &str, script: &str) -> Result<String, String> {
    let mut workbook = workbook_with_sheet(xml);
    {
        let mut sheet = workbook.sheet_at_mut(0).unwrap();
        for line in script
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
        {
            let (verb, argument) = line.split_once(' ').unwrap_or((line, ""));
            let mut arguments = argument.split(' ');
            let first = arguments.next().unwrap_or("");
            let number = |text: Option<&str>| text.and_then(|text| text.parse::<f64>().ok());
            let result = match verb {
                "hide_rows" => sheet.hide_rows(first),
                "show_rows" => sheet.show_rows(first),
                "hide_columns" => sheet.hide_columns(first),
                "show_columns" => sheet.show_columns(first),
                "group_rows" => sheet.group_rows(first),
                "ungroup_rows" => sheet.ungroup_rows(first),
                "group_columns" => sheet.group_columns(first),
                "ungroup_columns" => sheet.ungroup_columns(first),
                "collapse_rows" => sheet.collapse_rows(first),
                "expand_rows" => sheet.expand_rows(first),
                "collapse_columns" => sheet.collapse_columns(first),
                "expand_columns" => sheet.expand_columns(first),
                "row_level" => {
                    sheet.set_row_outline_level(first, number(arguments.next()).unwrap() as u8)
                }
                "summary" => {
                    sheet.set_outline_summary(first == "below", arguments.next() == Some("right"))
                }
                "reset_column_width" => sheet.reset_column_width(first),
                "reset_row_height" => sheet.reset_row_height(first),
                "default_column_width" => {
                    sheet.set_default_column_width(number(Some(first)).unwrap())
                }
                "default_row_height" => sheet.set_default_row_height(number(Some(first)).unwrap()),
                "set_row_height" => sheet.set_row_height(first, number(arguments.next()).unwrap()),
                "split" => sheet.split_panes(
                    number(Some(first)).unwrap(),
                    number(arguments.next()).unwrap(),
                ),
                "remove_panes" => sheet.remove_panes(),
                "freeze" => sheet.freeze_panes(Some(first)),
                "merge" => sheet.merge_cells(first, false).map(|_| ()),
                "merge_across" => sheet.merge_cells(first, true).map(|_| ()),
                "unmerge" => sheet.unmerge_cells(first).map(|_| ()),
                other => panic!("no call {other}"),
            };
            result.map_err(|error| error.to_string())?;
        }
    }
    let bytes = workbook.to_bytes().unwrap();
    Ok(part_text(&bytes, "xl/worksheets/sheet1.xml"))
}

fn open(xml: &str) -> Workbook {
    workbook_with_sheet(xml)
}

#[test]
fn hiding_and_showing_write_the_attribute_and_give_back_the_original_bytes() {
    let base = doc(
        r#"<sheetData><row r="3" ht="30" customHeight="1"><c r="A3"><v>1</v></c></row></sheetData>"#,
    );
    // (case, script, what the middle state holds)
    let cases = [
        (
            "a default column (L6)",
            "hide_columns F\nshow_columns F",
            r#"<cols><col min="6" max="6" width="9.140625" hidden="1" customWidth="1"/></cols>"#,
        ),
        (
            "a row with a height keeps it (L6)",
            "hide_rows 3\nshow_rows 3",
            r#"<row r="3" ht="30" customHeight="1" hidden="1">"#,
        ),
        (
            "rows that are not written are written and go again (L6)",
            "hide_rows 4:5\nshow_rows 4:5",
            r#"<row r="4" hidden="1"/><row r="5" hidden="1"/>"#,
        ),
    ];
    for (case, script, middle) in cases {
        let hidden = run(&base, script.split_once('\n').unwrap().0).unwrap();
        assert!(hidden.contains(middle), "{case}: {hidden}");
        let back = run(&base, script).unwrap();
        let untouched = open(&base).to_bytes().unwrap();
        assert_eq!(
            back,
            part_text(&untouched, "xl/worksheets/sheet1.xml"),
            "{case}"
        );
    }
}

#[test]
fn a_column_two_col_elements_name_is_shown_as_the_first_one_reads() {
    // Written by a third-party tool: A:Z hidden, then G again, visible. G
    // reads hidden (the first `col`), so showing it writes it shown, once.
    let base = doc(concat!(
        r#"<cols><col min="1" max="26" width="14" hidden="1" customWidth="1"/>"#,
        r#"<col min="7" max="7" width="12" customWidth="1"/></cols>"#,
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData>"#
    ));
    assert!(
        open(&base)
            .sheet_at(0)
            .unwrap()
            .column_dimension("G")
            .unwrap()
            .hidden
    );
    let shown = run(&base, "show_columns G").unwrap();
    assert_eq!(
        shown.matches(r#"<col min="7" max="7""#).count(),
        1,
        "{shown}"
    );
    let column = open(&shown)
        .sheet_at(0)
        .unwrap()
        .column_dimension("G")
        .unwrap();
    assert!(!column.hidden, "{shown}");
}

#[test]
fn a_sheet_that_hides_the_rows_it_does_not_write_shows_a_row_by_writing_it() {
    let base = doc(
        r#"<sheetFormatPr defaultRowHeight="15" zeroHeight="1"/><sheetData><row r="1"/><row r="2"/><row r="3"/></sheetData>"#,
    );
    let shown = run(&base, "show_rows 7").unwrap();
    assert!(shown.contains(r#"<row r="7"/>"#), "{shown}");
    let hidden = run(&base, "hide_rows 3").unwrap();
    assert!(!hidden.contains(r#"<row r="3""#), "{hidden}");
}

#[test]
fn a_row_the_filter_hides_is_not_shown_by_hand() {
    let filtered = doc(
        r#"<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>h</t></is></c></row><row r="3" hidden="1"><c r="A3"><v>1</v></c></row></sheetData><autoFilter ref="A1:A4"><filterColumn colId="0"><filters><filter val="2"/></filters></filterColumn></autoFilter>"#,
    );
    let error = run(&filtered, "show_rows 3").unwrap_err();
    assert!(error.contains("row 3 is hidden by the filter"), "{error}");
}

#[test]
fn outlines_group_collapse_and_expand_with_the_summary_flag_and_the_depth_counter() {
    let base = doc(
        r#"<sheetFormatPr defaultRowHeight="15"/><sheetData><row r="3"><c r="A3"><v>1</v></c></row></sheetData>"#,
    );
    let level1 = r#"<row r="3" outlineLevel="1">"#;
    let cases = [
        (
            "group (L8)",
            "group_rows 3:4",
            vec![
                level1,
                r#"<row r="4" outlineLevel="1"/>"#,
                r#"outlineLevelRow="1""#,
            ],
        ),
        (
            "collapse hides the run and flags the row after it (L8)",
            "group_rows 3:4\ncollapse_rows 3:4",
            vec![
                r#"<row r="3" outlineLevel="1" hidden="1">"#,
                r#"<row r="4" outlineLevel="1" hidden="1"/>"#,
                r#"<row r="5" collapsed="1"/>"#,
            ],
        ),
        (
            "the summary above flags the row before (L8)",
            "summary above right\ngroup_rows 3:4\ncollapse_rows 3",
            vec![
                r#"<row r="2" collapsed="1"/>"#,
                r#"<outlinePr summaryBelow="0"/>"#,
            ],
        ),
        (
            "nested: the inner group collapses alone, the outer expands around it (L8)",
            "group_rows 3:5\ngroup_rows 3:4\ncollapse_rows 3:4\ncollapse_rows 3:5\nexpand_rows 3:5",
            vec![
                r#"<row r="3" outlineLevel="2" hidden="1">"#,
                r#"<row r="4" outlineLevel="2" hidden="1"/>"#,
                r#"<row r="5" outlineLevel="1" collapsed="1"/>"#,
                r#"outlineLevelRow="2""#,
            ],
        ),
        (
            "ungroup back to level 0 shows the rows, drops the flag and the depth (L8)",
            "group_rows 3:4\ncollapse_rows 3:4\nungroup_rows 3:4",
            vec![
                r#"<row r="3"><c"#,
                r#"<sheetFormatPr defaultRowHeight="15"/>"#,
            ],
        ),
        (
            "columns group with their summary right (L9)",
            "group_columns B:C\ncollapse_columns B:C",
            vec![
                r#"<col min="2" max="3" width="9.140625" outlineLevel="1" customWidth="1" hidden="1"/>"#,
                r#"<col min="4" max="4" width="9.140625" collapsed="1" customWidth="1"/>"#,
                r#"outlineLevelCol="1""#,
            ],
        ),
    ];
    for (case, script, expected) in cases {
        let written = run(&base, script).unwrap();
        for piece in expected {
            assert!(written.contains(piece), "{case}: {piece} not in {written}");
        }
    }
}

#[test]
fn an_outline_that_cannot_be_made_is_refused_with_nothing_changed() {
    let base = doc(r#"<sheetData><row r="3" outlineLevel="7"/></sheetData>"#);
    for (script, message) in [
        ("group_rows 3", "at level 7, the deepest Excel groups"),
        ("collapse_rows 10:12", "hold no group"),
        ("row_level 3 8", "from 0 to 7"),
        ("hide_rows 0", "not a row or rows"),
        ("hide_columns A1", "not a column or columns"),
        ("hide_rows 1:200000", "at most 100000"),
    ] {
        let error = run(&base, script).unwrap_err();
        assert!(error.contains(message), "{script}: {error}");
    }
}

#[test]
fn sizes_go_back_to_the_default_and_the_default_is_written() {
    let base = doc(
        r#"<cols><col min="2" max="2" width="20.7109375" customWidth="1"/><col min="3" max="3" width="20.7109375" style="4" bestFit="1" customWidth="1"/></cols><sheetData><row r="2" ht="30" customHeight="1"/><row r="3" ht="30" customHeight="1"><c r="A3"><v>1</v></c></row></sheetData>"#,
    );
    let reset = run(&base, "reset_column_width B:C\nreset_row_height 2:3").unwrap();
    assert!(
        reset.contains(r#"<cols><col min="3" max="3" style="4"/></cols>"#),
        "{reset}"
    );
    assert!(!reset.contains(r#"r="2""#), "an emptied row goes: {reset}");
    assert!(reset.contains(r#"<row r="3"><c r="A3">"#), "{reset}");
    let defaults = run(&base, "default_column_width 12\ndefault_row_height 20").unwrap();
    assert!(
        defaults.contains(r#"<sheetFormatPr defaultRowHeight="20" defaultColWidth="12.7109375" customHeight="1"/>"#),
        "{defaults}"
    );
    for (script, message) in [
        ("default_column_width 0", "above 0"),
        ("default_row_height 500", "at most 409.5"),
    ] {
        assert!(
            run(&base, script).unwrap_err().contains(message),
            "{script}"
        );
    }
}

#[test]
fn a_merge_keeps_the_top_left_content_reports_the_rest_and_a_refused_one_changes_nothing() {
    let base = doc(
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1" s="2"><v>2</v></c><c r="C1"><f>1+1</f><v>2</v></c></row><row r="2"><c r="A2"><v>5</v></c></row></sheetData><autoFilter ref="A5:C9"/>"#,
    );
    let mut workbook = open(&base);
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    let merged = sheet.merge_cells("A1:C2", false).unwrap();
    let cells: Vec<String> = merged.cleared.iter().map(ToString::to_string).collect();
    assert_eq!(cells, ["B1", "C1", "A2"], "L1");
    let sheet = workbook.sheet_at(0).unwrap();
    assert_eq!(sheet.merged_ranges().unwrap()[0].to_string(), "A1:C2");
    let saved = part_text(&workbook.to_bytes().unwrap(), "xl/worksheets/sheet1.xml");
    assert!(
        saved.contains(r#"<mergeCells count="1"><mergeCell ref="A1:C2"/></mergeCells>"#),
        "{saved}"
    );
    assert!(
        saved.contains(r#"<c r="B1" s="2"/>"#),
        "the style stays (L1): {saved}"
    );
    assert!(saved.contains(r#"<c r="A1"><v>1</v></c>"#), "{saved}");

    // The same merge again, one absorbing it, and unmerging.
    assert!(run(&saved, "merge A1:C2").unwrap() == saved);
    let wider = run(&saved, "merge A1:D3").unwrap();
    assert!(
        wider.contains(r#"<mergeCells count="1"><mergeCell ref="A1:D3"/></mergeCells>"#),
        "{wider}"
    );
    let gone = run(&saved, "unmerge B2").unwrap();
    assert!(
        !gone.contains("mergeCell"),
        "an emptied mergeCells goes: {gone}"
    );
    let across = run(&base, "merge_across A3:C4").unwrap();
    assert!(
        across
            .contains(r#"<mergeCells count="2"><mergeCell ref="A3:C3"/><mergeCell ref="A4:C4"/>"#),
        "{across}"
    );

    let held = sheet_with_array();
    let links = doc(
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>2</v></c></row></sheetData><hyperlinks><hyperlink ref="B1" location="A1"/></hyperlinks>"#,
    );
    for (case, xml, script, message) in [
        ("one cell (L3)", &base, "merge A1", "at least two cells"),
        (
            "cutting a merge (L3)",
            &saved,
            "merge C2:D3",
            "C2:D3 cuts it: merge A1:D3 or unmerge A1:C2 first",
        ),
        (
            "an array formula (L4)",
            &held,
            "merge B1:C1",
            "meets an array formula over C1:C3",
        ),
        (
            "the body of a filter over two rows (L4)",
            &base,
            "merge A6:B7",
            "spans rows of the filter on A5:C9",
        ),
        (
            "a hyperlink that loses its cell (L5)",
            &links,
            "merge A1:B1",
            "B1 holds a hyperlink",
        ),
    ] {
        let error = run(xml, script).unwrap_err();
        assert!(error.contains(message), "{case}: {error}");
    }
    // A merge on the header row of the filter, and one outside its columns, are allowed.
    assert!(run(&base, "merge A5:B5\nmerge E6:F8").is_ok(), "L4, L17");
}

fn sheet_with_array() -> String {
    doc(
        r#"<sheetData><row r="1"><c r="C1"><f t="array" ref="C1:C3">A1:A3*2</f><v>2</v></c></row></sheetData>"#,
    )
}

#[test]
fn panes_split_freeze_remove_and_read() {
    let base = doc(
        r#"<sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData>"#,
    );
    let written = run(&base, "split 60 30").unwrap();
    assert!(
        written.contains(
            r#"<pane xSplit="1200" ySplit="600" topLeftCell="B3" activePane="bottomRight"/>"#
        ),
        "L11: {written}"
    );
    assert!(!written.contains("state="), "a split writes no state (L11)");
    assert!(
        run(&written, "remove_panes")
            .unwrap()
            .contains(r#"<sheetView workbookViewId="0"/>"#)
    );
    let mut workbook = open(&base);
    assert_eq!(workbook.sheet_at(0).unwrap().panes().unwrap(), None);
    let mut view = workbook.sheet_at_mut(0).unwrap();
    view.split_panes(60.0, 0.0).unwrap();
    assert_eq!(
        workbook.sheet_at(0).unwrap().panes().unwrap(),
        Some(Panes::Split { x: 60.0, y: 0.0 })
    );
    workbook
        .sheet_at_mut(0)
        .unwrap()
        .freeze_panes(Some("B2"))
        .unwrap();
    let frozen = workbook.sheet_at(0).unwrap().panes().unwrap();
    assert!(matches!(
        frozen,
        Some(Panes::Frozen {
            rows: 1,
            columns: 1,
            ..
        })
    ));
    assert!(
        run(&base, "split 0 0")
            .unwrap_err()
            .contains("an x or a y above 0")
    );
}

#[test]
fn the_summary_side_and_the_defaults_read_back() {
    let mut workbook = open(&doc(r#"<sheetData/>"#));
    let sheet = workbook.sheet_at(0).unwrap();
    assert!(
        sheet.sheet_format().unwrap().summary_below && sheet.sheet_format().unwrap().summary_right
    );
    workbook
        .sheet_at_mut(0)
        .unwrap()
        .set_outline_summary(false, false)
        .unwrap();
    let format = workbook.sheet_at(0).unwrap().sheet_format().unwrap();
    assert!(!format.summary_below && !format.summary_right);
}

#[test]
fn hiding_then_showing_a_far_row_and_column_changes_no_byte_of_any_corpus_workbook() {
    for file in corpus_workbooks() {
        let original = file.bytes();
        let mut workbook = Workbook::from_bytes(&original).unwrap();
        let name = workbook
            .sheets()
            .find(|s| s.kind() == oxoffice_xlsx::SheetKind::Worksheet)
            .unwrap()
            .name()
            .to_owned();
        let mut sheet = workbook.sheet_mut(&name).unwrap();
        sheet.hide_rows("1048000").unwrap();
        sheet.hide_columns("XFD").unwrap();
        let middle = String::from_utf8_lossy(&workbook.to_bytes().unwrap()).into_owned();
        let _ = middle;
        let hidden = package_parts(&workbook.to_bytes().unwrap());
        assert!(
            hidden
                .values()
                .any(|part| String::from_utf8_lossy(part).contains(r#"r="1048000" hidden="1""#)),
            "{}: the middle state hides the row",
            file.path
        );
        let mut sheet = workbook.sheet_mut(&name).unwrap();
        sheet.show_rows("1048000").unwrap();
        sheet.show_columns("XFD").unwrap();
        let after = package_parts(&workbook.to_bytes().unwrap());
        let before = package_parts(&original);
        let changed: Vec<_> = after
            .iter()
            .filter(|(part, bytes)| {
                before.get(*part) != Some(*bytes) && part.starts_with("xl/worksheets/")
            })
            .map(|(part, _)| part.clone())
            .collect();
        assert!(changed.is_empty(), "{}: {changed:?}", file.path);
    }
}

/// The first sheet of a workbook that also has one related part.
pub(crate) fn with_related(
    xml: &str,
    rel_type: &str,
    target: &str,
    part: &str,
    bytes: &str,
) -> Workbook {
    let saved = workbook_with_sheet(xml).to_bytes().unwrap();
    let mut package = oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(saved)).unwrap();
    package.set_part(part, bytes.as_bytes().to_vec());
    package
        .get_or_create_part_rels("/xl/worksheets/sheet1.xml")
        .add(rel_type, target);
    let mut out = std::io::Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    Workbook::from_bytes(out.get_ref()).unwrap()
}

#[test]
fn a_merge_that_would_break_what_the_sheet_keeps_elsewhere_is_refused() {
    let cells =
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>2</v></c></row></sheetData>"#;
    let table = r#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" name="T" displayName="T" ref="A1:B3"/>"#;
    let pivot = r#"<pivotTableDefinition xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" name="P"><location ref="A1:B3"/></pivotTableDefinition>"#;
    let notes = r#"<comments xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><authors><author>a</author></authors><commentList><comment ref="B1" authorId="0"><text><r><t>n</t></r></text></comment></commentList></comments>"#;
    let cases = [
        (
            "a table (L4)",
            with_related(
                &doc(cells),
                rel_types::TABLE,
                "../tables/table1.xml",
                "/xl/tables/table1.xml",
                table,
            ),
            "meets table T (A1:B3)",
        ),
        (
            "a pivot table",
            with_related(
                &doc(cells),
                rel_types::PIVOT_TABLE,
                "../pivotTables/pivotTable1.xml",
                "/xl/pivotTables/pivotTable1.xml",
                pivot,
            ),
            "meets pivot table P (A1:B3)",
        ),
        (
            "a note in a cell that loses its content (L5)",
            with_related(
                &doc(cells),
                rel_types::COMMENTS,
                "../comments1.xml",
                "/xl/comments1.xml",
                notes,
            ),
            "B1 holds a note",
        ),
        (
            "custom views",
            workbook_with_sheet(&doc(&format!(
                r#"{cells}<customSheetViews><customSheetView guid="{{00000000-0000-0000-0000-000000000000}}"/></customSheetViews>"#
            ))),
            "has custom views",
        ),
    ];
    for (case, mut workbook, message) in cases {
        let before = workbook.to_bytes().unwrap();
        let error = workbook
            .sheet_at_mut(0)
            .unwrap()
            .merge_cells("A1:B1", false)
            .unwrap_err();
        assert!(error.to_string().contains(message), "{case}: {error}");
        assert_eq!(
            workbook.to_bytes().unwrap(),
            before,
            "{case}: nothing changed"
        );
    }
}

#[test]
fn a_merge_clears_every_row_below_the_top_one() {
    let base = doc(
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>2</v></c></row><row r="2"><c r="A2"><v>3</v></c><c r="B2"><v>4</v></c></row><row r="3"><c r="A3"><v>5</v></c><c r="B3"><v>6</v></c></row></sheetData>"#,
    );
    let mut workbook = open(&base);
    let merged = workbook
        .sheet_at_mut(0)
        .unwrap()
        .merge_cells("A1:B3", false)
        .unwrap();
    assert_eq!(merged.cleared.len(), 5);
    let sheet = workbook.sheet_at(0).unwrap();
    for (cell, kept) in [
        ("A1", true),
        ("B1", false),
        ("A2", false),
        ("B2", false),
        ("A3", false),
        ("B3", false),
    ] {
        assert_eq!(
            !matches!(sheet.cell(cell).unwrap().value, oxoffice_xlsx::Value::Empty),
            kept,
            "{cell}"
        );
    }
}

#[test]
fn subtotal_follows_the_rows_that_are_hidden_grouped_and_shown() {
    let base = doc(
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><f>SUBTOTAL(109,A1:A3)</f><v>6</v></c><c r="C1"><f>SUBTOTAL(9,A1:A3)</f><v>6</v></c></row><row r="2"><c r="A2"><v>2</v></c></row><row r="3"><c r="A3"><v>3</v></c></row></sheetData>"#,
    );
    // (script, SUBTOTAL(109) over the rows, SUBTOTAL(9))
    for (script, hidden_ignored, hidden_counted) in [
        ("hide_rows 2", 4.0, 6.0),
        ("hide_rows 2\nshow_rows 2", 6.0, 6.0),
        ("group_rows 2\ncollapse_rows 2", 4.0, 6.0),
        ("group_rows 2\ncollapse_rows 2\nexpand_rows 2", 6.0, 6.0),
    ] {
        let mut workbook = open(&base);
        {
            let mut sheet = workbook.sheet_at_mut(0).unwrap();
            for line in script.lines() {
                let (verb, span) = line.split_once(' ').unwrap();
                match verb {
                    "hide_rows" => sheet.hide_rows(span).unwrap(),
                    "show_rows" => sheet.show_rows(span).unwrap(),
                    "group_rows" => sheet.group_rows(span).unwrap(),
                    "collapse_rows" => sheet.collapse_rows(span).unwrap(),
                    _ => sheet.expand_rows(span).unwrap(),
                }
            }
        }
        let sheet = workbook.sheet_at(0).unwrap();
        let number = |cell: &str| match sheet.cell(cell).unwrap().value {
            oxoffice_xlsx::Value::Number(number) => number,
            other => panic!("{cell}: {other:?}"),
        };
        assert_eq!(
            (number("B1"), number("C1")),
            (hidden_ignored, hidden_counted),
            "{script}"
        );
    }
}
