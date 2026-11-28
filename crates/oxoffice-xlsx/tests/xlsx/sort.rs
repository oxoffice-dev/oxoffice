//! Sorting a range, a sheet's filter or a table (piece 10b of #724): the
//! order of the values, what moves with a row and what stays, formulas moved
//! as copies, the `sortState`, the refusals, and the corpus.
//!
//! Rows marked `L<n>` follow a rule the spec proposes for the Excel question
//! of that number: the Excel answer replaces the expected text if it differs.

use oxoffice_xlsx::{
    Calculation, ColumnKey, FormulaOptions, SortKey, SortSpec, TableOptions, Target, Value,
    Workbook,
};

use oxoffice_xlsx_oxml::namespaces::rel_types;

use crate::support::{corpus_bytes, package_parts, part_text, workbook_with_sheet};

const MAIN: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;

fn spec(keys: &str, header: bool, case_sensitive: bool) -> SortSpec {
    SortSpec {
        keys: keys
            .split_whitespace()
            .map(|key| {
                let (column, descending) = match key.strip_suffix(":desc") {
                    Some(column) => (column, true),
                    None => (key, false),
                };
                SortKey {
                    column: match column.strip_prefix('=') {
                        Some(header) => ColumnKey::Header(header.to_owned()),
                        None => ColumnKey::Letter(column.to_owned()),
                    },
                    descending,
                }
            })
            .collect(),
        header,
        case_sensitive,
    }
}

fn cell_xml(at: &str, token: &str) -> String {
    match token.split_at(1) {
        ("n", number) => format!(r#"<c r="{at}"><v>{number}</v></c>"#),
        ("t", text) => format!(r#"<c r="{at}" t="inlineStr"><is><t>{text}</t></is></c>"#),
        ("b", flag) => format!(r#"<c r="{at}" t="b"><v>{flag}</v></c>"#),
        ("e", code) => format!(r#"<c r="{at}" t="e"><v>{code}</v></c>"#),
        ("f", _) => format!(r#"<c r="{at}" t="str"><f>""</f><v></v></c>"#),
        ("_", _) => String::new(),
        _ => panic!("no token {token}"),
    }
}

/// A sheet of rows of tokens (`n3` a number, `tabc` a text, `b1` a boolean,
/// `e#N/A` an error, `f` a formula that gives `""`, `_` a blank); the last
/// column holds the row's original number, 1-based.
fn rows_xml(rows: &[&str], extra: &str) -> String {
    let mut sheet = String::new();
    for (index, row) in rows.iter().enumerate() {
        let number = index + 1;
        let tokens: Vec<&str> = row.split(' ').collect();
        let mut cells = String::new();
        for (column, token) in tokens.iter().enumerate() {
            cells += &cell_xml(&format!("{}{number}", (b'A' + column as u8) as char), token);
        }
        cells += &cell_xml(
            &format!("{}{number}", (b'A' + tokens.len() as u8) as char),
            &format!("n{number}"),
        );
        sheet += &format!(r#"<row r="{number}">{cells}</row>"#);
    }
    format!(r#"<worksheet {MAIN}><sheetData>{sheet}</sheetData>{extra}</worksheet>"#)
}

fn text_of(workbook: &Workbook, sheet: &str, at: &str) -> String {
    workbook.sheet(sheet).unwrap().cell(at).unwrap().text
}

fn column_of(workbook: &Workbook, range: &str) -> Vec<String> {
    workbook
        .sheet_at(0)
        .unwrap()
        .values(range)
        .unwrap()
        .into_iter()
        .map(|row| match &row[0] {
            Value::Number(number) => format!("{number}"),
            Value::Text(text) => text.clone(),
            other => format!("{other:?}"),
        })
        .collect()
}

fn ids(workbook: &Workbook, column: &str, rows: usize) -> Vec<u32> {
    column_of(workbook, &format!("{column}1:{column}{rows}"))
        .iter()
        .map(|id| id.parse().unwrap())
        .collect()
}

#[test]
fn values_come_in_excels_order_of_types_and_text_keeps_ties_stable() {
    // (case, rows, keys, case sensitive, the original rows in the new order)
    #[allow(clippy::type_complexity)]
    let table: Vec<(&str, Vec<&str>, &str, bool, Vec<u32>)> = vec![
        (
            "ascending: numbers, text, FALSE then TRUE, errors, blanks last (L20)",
            vec!["_", "e#N/A", "b1", "tb", "b0", "n5", "ta", "n-1"],
            "A",
            false,
            vec![8, 6, 7, 4, 5, 3, 2, 1],
        ),
        (
            "descending: errors, TRUE then FALSE, text from the largest, numbers, blanks still last (L20)",
            vec!["_", "e#N/A", "b1", "tb", "b0", "n5", "ta", "n-1"],
            "A:desc",
            false,
            vec![2, 3, 5, 4, 7, 6, 8, 1],
        ),
        (
            "a text that looks like a number is text, after the numbers; '10' before '9' (L20)",
            vec!["t10", "n9", "t9", "n100"],
            "A",
            false,
            vec![2, 4, 1, 3],
        ),
        (
            "case does not count and equal texts keep their order (L21)",
            vec!["tb", "tA", "ta", "tB"],
            "A",
            false,
            vec![2, 3, 1, 4],
        ),
        (
            "case sensitive puts lower case first at equal letters (L21)",
            vec!["tb", "tA", "ta", "tB"],
            "A",
            true,
            vec![3, 2, 1, 4],
        ),
        (
            "an accented letter sorts beside its letter (L20)",
            vec!["tf", "t\u{e9}", "te", "tE"],
            "A",
            false,
            vec![3, 4, 2, 1],
        ),
        (
            "all errors are equal: their order is kept, in both directions (L20)",
            vec!["e#N/A", "e#DIV/0!", "n1"],
            "A",
            false,
            vec![3, 1, 2],
        ),
        (
            "case sensitive is a total order even for a letter that folds to two (L21)",
            vec!["t\u{df}", "tss", "tSS"],
            "A",
            true,
            vec![2, 3, 1],
        ),
        (
            "descending keeps ties in their original order too (L21)",
            vec!["n1", "n2", "n1"],
            "A:desc",
            false,
            vec![2, 1, 3],
        ),
        (
            "the empty text of a formula is a text, first among the texts (L20)",
            vec!["ta", "f", "n1"],
            "A",
            false,
            vec![3, 2, 1],
        ),
        (
            "a second key breaks the ties of the first, each with its direction (L21)",
            vec!["n1 n1", "n2 n9", "n1 n3", "n2 n4"],
            "A B:desc",
            false,
            vec![3, 1, 2, 4],
        ),
    ];
    for (case, rows, keys, case_sensitive, expected) in table {
        let mut workbook = workbook_with_sheet(&rows_xml(&rows, ""));
        let width = rows[0].split(' ').count();
        let range = format!("A1:{}{}", (b'A' + width as u8) as char, rows.len());
        let outcome = workbook
            .sheet_at_mut(0)
            .unwrap()
            .sort(Target::Range(&range), &spec(keys, false, case_sensitive))
            .unwrap_or_else(|error| panic!("{case}: {error}"));
        let id_column = ((b'A' + width as u8) as char).to_string();
        assert_eq!(ids(&workbook, &id_column, rows.len()), expected, "{case}");
        let moved = expected
            .iter()
            .enumerate()
            .filter(|(at, id)| **id != *at as u32 + 1)
            .count() as u32;
        assert_eq!(
            (outcome.moved, outcome.rows),
            (moved, rows.len() as u32),
            "{case}"
        );
    }
}

fn formula_of(workbook: &Workbook, sheet: &str, at: &str) -> String {
    workbook
        .sheet(sheet)
        .unwrap()
        .cell(at)
        .unwrap()
        .formula
        .unwrap_or_default()
}

#[test]
fn a_moved_formula_is_written_as_if_copied_and_what_is_outside_keeps_its_text() {
    let mut workbook = crate::support::workbook_with_sheets(
        &[
            &rows_xml(&["tKey", "n3", "n1", "n2"], ""),
            &rows_xml(&["n0", "n10", "n20", "n30"], ""),
        ],
        false,
    );
    {
        let mut sheet = workbook.sheet_at_mut(0).unwrap();
        for row in 2..=4 {
            for (column, formula) in [
                ("B", format!("A{row}*2")),
                ("C", format!("A{}", row - 1)),
                ("D", format!("$A$2+A{row}")),
                ("E", format!("Sheet2!A{row}")),
            ] {
                sheet
                    .set_formula(
                        &format!("{column}{row}"),
                        &formula,
                        FormulaOptions::default(),
                    )
                    .unwrap();
            }
        }
        sheet
            .set_formula("G1", "SUM(A2:A4)", FormulaOptions::default())
            .unwrap();
        sheet
            .set_formula("G2", "A2", FormulaOptions::default())
            .unwrap();
    }
    // Before: row 2 holds 3, row 3 holds 1, row 4 holds 2.
    assert_eq!(text_of(&workbook, "Sheet1", "G2"), "3");
    let outcome = workbook
        .sheet_at_mut(0)
        .unwrap()
        .sort(Target::Range("A1:E4"), &spec("A", true, false))
        .unwrap();
    assert_eq!((outcome.moved, outcome.rows), (3, 3));
    // (cell, formula, value): the old row 3 is now row 2 and so on (L22).
    let expected = [
        ("B2", "A2*2", "2"),
        ("C2", "A1", "Key"),
        ("D2", "$A$2+A2", "2"),
        ("E2", "Sheet2!A2", "10"),
        ("B3", "A3*2", "4"),
        ("C3", "A2", "1"),
        ("D3", "$A$2+A3", "3"),
        ("E3", "Sheet2!A3", "20"),
        ("B4", "A4*2", "6"),
        ("C4", "A3", "2"),
        ("D4", "$A$2+A4", "4"),
        ("E4", "Sheet2!A4", "30"),
        // Outside the block: the text stays, the value follows the cells.
        ("G1", "SUM(A2:A4)", "6"),
        ("G2", "A2", "1"),
    ];
    for (at, formula, value) in expected {
        assert_eq!(formula_of(&workbook, "Sheet1", at), formula, "{at}");
        assert_eq!(text_of(&workbook, "Sheet1", at), value, "{at}");
    }
}

#[test]
fn a_shared_formula_with_a_cell_in_the_block_is_written_cell_by_cell() {
    // C2:C6 is one group, the block is rows 2 to 4: the members below the block
    // are written as plain formulas too, so that none loses its master.
    let xml = format!(
        r#"<worksheet {MAIN}><sheetData>
<row r="1"><c r="A1" t="inlineStr"><is><t>k</t></is></c></row>
<row r="2"><c r="A2"><v>3</v></c><c r="C2"><f t="shared" ref="C2:C6" si="0">A2*2</f><v>6</v></c></row>
<row r="3"><c r="A3"><v>1</v></c><c r="C3"><f t="shared" si="0"/><v>2</v></c></row>
<row r="4"><c r="A4"><v>2</v></c><c r="C4"><f t="shared" si="0"/><v>4</v></c></row>
<row r="5"><c r="A5"><v>9</v></c><c r="C5"><f t="shared" si="0"/><v>18</v></c></row>
<row r="6"><c r="A6"><v>8</v></c><c r="C6"><f t="shared" si="0"/><v>16</v></c></row>
</sheetData></worksheet>"#
    );
    let mut workbook = workbook_with_sheet(&xml);
    workbook
        .sheet_at_mut(0)
        .unwrap()
        .sort(Target::Range("A1:C4"), &spec("A", true, false))
        .unwrap();
    let sheet = part_text(&workbook.to_bytes().unwrap(), "xl/worksheets/sheet1.xml");
    assert!(!sheet.contains("t=\"shared\""), "{sheet}");
    for (at, formula, value) in [
        ("C2", "A2*2", "2"),
        ("C3", "A3*2", "4"),
        ("C4", "A4*2", "6"),
        ("C5", "A5*2", "18"),
        ("C6", "A6*2", "16"),
    ] {
        assert_eq!(formula_of(&workbook, "Sheet1", at), formula, "{at}");
        assert_eq!(text_of(&workbook, "Sheet1", at), value, "{at}");
    }
}

/// Rows 2 to 5 sorted by A: a height, a hidden row, an outline level, a style
/// on a cell, a link, and a column outside the range.
fn attributes() -> String {
    format!(
        r#"<worksheet {MAIN}><sheetData>
<row r="1"><c r="A1" t="inlineStr"><is><t>k</t></is></c></row>
<row r="2" ht="30" customHeight="1"><c r="A2" s="1"><v>4</v></c><c r="B2" t="inlineStr"><is><t>four</t></is></c><c r="D2"><v>100</v></c></row>
<row r="3" hidden="1"><c r="A3"><v>2</v></c><c r="B3" t="inlineStr"><is><t>two</t></is></c><c r="D3"><v>200</v></c></row>
<row r="4" outlineLevel="1"><c r="A4"><v>3</v></c><c r="B4" t="inlineStr"><is><t>three</t></is></c><c r="D4"><v>300</v></c></row>
<row r="5"><c r="A5"><v>1</v></c><c r="B5" t="inlineStr"><is><t>one</t></is></c><c r="D5"><v>400</v></c></row>
</sheetData><hyperlinks><hyperlink ref="B2" location="Sheet1!A1"/><hyperlink ref="B4" location="Sheet1!A1"/></hyperlinks></worksheet>"#
    )
}

#[test]
fn a_row_keeps_its_height_visibility_and_outline_and_the_cells_take_their_style_and_links() {
    let mut workbook = workbook_with_sheet(&attributes());
    workbook
        .sheet_at_mut(0)
        .unwrap()
        .sort(Target::Range("A1:B5"), &spec("A", true, false))
        .unwrap();
    let sheet = part_text(&workbook.to_bytes().unwrap(), "xl/worksheets/sheet1.xml");
    // The rows stay where they were with their attributes (L23)...
    for piece in [
        r#"<row r="2" ht="30" customHeight="1">"#,
        r#"<row r="3" hidden="1">"#,
        r#"<row r="4" outlineLevel="1">"#,
    ] {
        assert!(sheet.contains(piece), "{piece}: {sheet}");
    }
    // ...the cells go with their values, the style of A2 with the 4 (now in
    // row 5), the column D outside the range stays (L23).
    assert!(sheet.contains(r#"<c r="A5" s="1"><v>4</v></c>"#), "{sheet}");
    assert_eq!(
        column_of(&workbook, "B2:B5"),
        ["one", "two", "three", "four"]
    );
    assert_eq!(column_of(&workbook, "D2:D5"), ["100", "200", "300", "400"]);
    // The link of B2 went with "four" to B5, that of B4 with "three" to B4.
    assert!(sheet.contains(r#"<hyperlink ref="B5" location="Sheet1!A1"/>"#));
    assert!(sheet.contains(r#"<hyperlink ref="B4" location="Sheet1!A1"/>"#));
    assert!(!sheet.contains(r#"<hyperlink ref="B2""#), "{sheet}");
}

#[test]
fn notes_and_threads_follow_their_cells_in_a_corpus_sheet() {
    let mut workbook = Workbook::from_bytes(&corpus_bytes("excel/threads.xlsx")).unwrap();
    let before = workbook.sheet_at(0).unwrap().values("C2:C37").unwrap();
    workbook
        .sheet_at_mut(0)
        .unwrap()
        .sort(Target::Range("A1:G37"), &spec("A", true, false))
        .unwrap();
    // The new order of the original rows, by item, ties in their order.
    let order: [u32; 36] = [
        17, 19, 21, 32, 16, 26, 30, 8, 20, 22, 25, 36, 24, 7, 12, 2, 11, 3, 5, 10, 28, 31, 33, 14,
        34, 13, 15, 18, 4, 6, 9, 27, 29, 35, 23, 37,
    ];
    let after = workbook.sheet_at(0).unwrap().values("C2:C37").unwrap();
    for (at, source) in order.iter().enumerate() {
        assert_eq!(after[at], before[*source as usize - 2], "row {}", at + 2);
    }
    let bytes = workbook.to_bytes().unwrap();
    let parts = package_parts(&bytes);
    let text = |part: &str| String::from_utf8_lossy(&parts[part]).into_owned();
    // The notes of C3 E5 B6 G9 F10 A14 went where their cells went (L23), in
    // the order Excel writes them, with their shapes.
    let comments = text("xl/comments1.xml");
    let refs: Vec<&str> = comments
        .split("<comment ref=\"")
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap())
        .collect();
    assert_eq!(
        refs,
        ["C19", "E20", "F21", "A25", "B31", "G32"],
        "{comments}"
    );
    let threads = text("xl/threadedComments/threadedComment1.xml");
    assert!(
        threads.contains(r#"ref="C19""#) && !threads.contains(r#"ref="C3""#),
        "{threads}"
    );
    let shapes = text("xl/drawings/vmlDrawing1.vml");
    let mut shape_rows: Vec<u32> = shapes
        .split("<x:Row>")
        .skip(1)
        .map(|rest| rest.split('<').next().unwrap().parse().unwrap())
        .collect();
    shape_rows.sort_unstable();
    assert_eq!(shape_rows, [18, 19, 20, 24, 30, 31], "{shapes}");
    // The shared formula of the column F is written cell by cell, each of
    // them reading its own row.
    let sheet = text("xl/worksheets/sheet1.xml");
    assert!(!sheet.contains("t=\"shared\""), "{sheet}");
    assert_eq!(formula_of(&workbook, "Orders", "F2"), "D2*E2");
    assert_eq!(formula_of(&workbook, "Orders", "F37"), "D37*E37");
    // The totals row below the block and the link under it are not touched.
    assert_eq!(formula_of(&workbook, "Orders", "F38"), "SUM(F2:F37)");
    assert!(sheet.contains(r#"<hyperlink ref="A40""#));
}

/// The `sortState` the part holds, the text of the element.
fn sort_state_of(bytes: &[u8], part: &str) -> String {
    let text = part_text(bytes, part);
    let start = text.find("<sortState").expect("a sortState");
    let end = text[start..].find("</sortState>").expect("its end") + start;
    text[start..end + "</sortState>".len()].to_owned()
}

#[test]
fn a_filtered_block_sorts_the_rows_that_show_and_leaves_the_hidden_ones_and_the_filter() {
    // Budget: the filter A3:J11 hides the rows 6, 7, 8 and 10 (cost centres other
    // than Finance and Operations); the shared formulas of F and G are in the block.
    let mut workbook = Workbook::from_bytes(&corpus_bytes("excel/budget.xlsx")).unwrap();
    let before = workbook.sheet_at(0).unwrap().values("A4:A11").unwrap();
    let outcome = workbook
        .sheet_at_mut(0)
        .unwrap()
        .sort(Target::Sheet, &spec("A:desc", true, false))
        .unwrap();
    assert_eq!((outcome.moved, outcome.rows), (4, 8));
    // The visible rows 4, 5, 9 and 11 hold Salaries, Rent, Training, Utilities:
    // they take Utilities, Training, Salaries, Rent. The others stay (L24).
    let names = |rows: &[u32]| -> Vec<String> {
        rows.iter()
            .map(|row| text_of(&workbook, "Budget", &format!("A{row}")))
            .collect()
    };
    assert_eq!(
        names(&[4, 5, 9, 11]),
        ["Utilities", "Training", "Salaries", "Rent"]
    );
    for row in [6, 7, 8, 10] {
        assert_eq!(
            workbook
                .sheet_at(0)
                .unwrap()
                .values(&format!("A{row}"))
                .unwrap()[0][0],
            before[row as usize - 4][0],
            "row {row} did not move"
        );
    }
    // A column outside the block (K, the hidden code) stays with its row; a
    // moved row's formulas read their own row, and the total still reads the block.
    assert_eq!(text_of(&workbook, "Budget", "K4"), "GL-6010");
    assert_eq!(formula_of(&workbook, "Budget", "F4"), "SUM(B4:E4)");
    assert_eq!(formula_of(&workbook, "Budget", "G9"), "F9/$F$12");
    assert_eq!(text_of(&workbook, "Budget", "F4"), "$61,212.00");
    let bytes = workbook.to_bytes().unwrap();
    let sheet = part_text(&bytes, "xl/worksheets/sheet1.xml");
    // The criteria and the rows hidden are as they were; the sort is inside the filter.
    assert!(sheet.contains(r#"<filters><filter val="Finance"/><filter val="Operations"/></filters></filterColumn><sortState ref="A4:J11"><sortCondition ref="A4:A11" descending="1"/></sortState></autoFilter>"#), "{sheet}");
    for row in [6, 7, 8, 10] {
        assert!(
            sheet.contains(&format!(r#"<row r="{row}" spans="1:11" hidden="1""#)),
            "{row}"
        );
    }
    let read = workbook
        .sheet_at(0)
        .unwrap()
        .autofilter(Target::Sheet)
        .unwrap()
        .unwrap();
    let sort = read.sort.unwrap();
    assert_eq!(sort.range.to_string(), "A4:J11");
    assert_eq!(
        (sort.conditions[0].column, sort.conditions[0].descending),
        (0, true)
    );
}

#[test]
fn a_table_sorts_as_a_whole_by_two_keys_and_keeps_its_structured_references() {
    // Expenses, Ledger!A4:F17 (totals row 17): by category, then amount from the largest.
    let mut workbook = Workbook::from_bytes(&corpus_bytes("excel/budget.xlsx")).unwrap();
    let outcome = workbook
        .sheet_mut("Ledger")
        .unwrap()
        .sort(
            Target::Table("Expenses"),
            &spec("=category F:desc", true, false),
        )
        .unwrap();
    assert_eq!((outcome.moved, outcome.rows), (11, 12));
    let sheet = workbook.sheet("Ledger").unwrap();
    let names: Vec<String> = sheet
        .values("C5:C16")
        .unwrap()
        .into_iter()
        .map(|row| match &row[0] {
            Value::Text(text) => text.clone(),
            other => format!("{other:?}"),
        })
        .collect();
    assert_eq!(
        names,
        [
            "Laptop sleeves",
            "Printer toner",
            "Banner stand",
            "Flyers",
            "Cloud hosting",
            "Licence renewal",
            "Conference pass",
            "Language course",
            "Hotel nights",
            "Train tickets",
            "Electricity",
            "Office plants"
        ]
    );
    // The formulas are structured references to their own row, as they were.
    assert_eq!(
        formula_of(&workbook, "Ledger", "F5"),
        "Expenses[[#This Row],[Quantity]]*Expenses[[#This Row],[Unit price]]"
    );
    assert_eq!(text_of(&workbook, "Ledger", "F5"), "$374.40");
    assert_eq!(text_of(&workbook, "Ledger", "F17"), "$10,636.25");
    let bytes = workbook.to_bytes().unwrap();
    let table = part_text(&bytes, "xl/tables/table1.xml");
    assert!(table.contains(r#"<autoFilter ref="A4:F16" xr:uid="{00000000-0009-0000-0100-000001000000}"><sortState ref="A5:F16"><sortCondition ref="B5:B16"/><sortCondition ref="F5:F16" descending="1"/></sortState></autoFilter>"#), "{table}");
    assert!(table.contains("<calculatedColumnFormula>Expenses[[#This Row],[Quantity]]*Expenses[[#This Row],[Unit price]]</calculatedColumnFormula>"));
}

#[test]
fn the_sort_is_remembered_by_the_filter_the_table_or_the_sheet_and_one_of_another_block_stays() {
    let base = rows_xml(
        &["tk", "n2", "n1"],
        r#"<autoFilter ref="A1:B3"/><sortState ref="D2:E9"><sortCondition ref="D2:D9"/></sortState>"#,
    );
    // The sheet's filter: the sort goes inside it, the sheet-level sortState of
    // another block stays (L27).
    let mut workbook = workbook_with_sheet(&base);
    workbook
        .sheet_at_mut(0)
        .unwrap()
        .sort(Target::Range("A2:B3"), &spec("A:desc", false, true))
        .unwrap();
    let sheet = part_text(&workbook.to_bytes().unwrap(), "xl/worksheets/sheet1.xml");
    assert!(sheet.contains(r#"<autoFilter ref="A1:B3"><sortState ref="A2:B3" caseSensitive="1"><sortCondition ref="A2:A3" descending="1"/></sortState></autoFilter><sortState ref="D2:E9">"#), "{sheet}");
    // A range that is no filter's body: the sheet's own sortState is replaced.
    let free = rows_xml(
        &["tk", "n2", "n1"],
        r#"<sortState ref="D2:E9"><sortCondition ref="D2:D9"/></sortState>"#,
    );
    let mut workbook = workbook_with_sheet(&free);
    workbook
        .sheet_at_mut(0)
        .unwrap()
        .sort(Target::Range("A1:B3"), &spec("B", true, false))
        .unwrap();
    let bytes = workbook.to_bytes().unwrap();
    assert_eq!(
        sort_state_of(&bytes, "xl/worksheets/sheet1.xml"),
        r#"<sortState ref="A2:B3"><sortCondition ref="B2:B3"/></sortState>"#
    );
    // A table without filter buttons keeps it in the table part.
    let mut workbook = workbook_with_sheet(&rows_xml(&["tk tv", "n2 n5", "n1 n6"], ""));
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet
        .add_table("T", "A1:B3", TableOptions::default())
        .unwrap();
    sheet
        .sort(Target::Table("T"), &spec("B", true, false))
        .unwrap();
    let state = sort_state_of(&workbook.to_bytes().unwrap(), "xl/tables/table1.xml");
    assert_eq!(
        state,
        r#"<sortState ref="A2:B3"><sortCondition ref="B2:B3"/></sortState>"#
    );
}

/// The first sheet of a workbook that also has one related part.
fn with_related(xml: &str, rel_type: &str, target: &str, part: &str, bytes: &str) -> Workbook {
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
fn what_a_sort_cannot_do_is_refused_with_nothing_changed() {
    let plain = rows_xml(&["tk tv", "n2 n5", "n1 n6", "n3 n7"], "");
    let merged = rows_xml(
        &["tk tv", "n2 n5", "n1 n6", "n3 n7"],
        r#"<mergeCells count="1"><mergeCell ref="B2:C2"/></mergeCells>"#,
    );
    let array = format!(
        r#"<worksheet {MAIN}><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>k</t></is></c></row><row r="2"><c r="A2"><v>2</v></c><c r="B2"><f t="array" ref="B2:B3">A2:A3*2</f><v>4</v></c></row><row r="3"><c r="A3"><v>1</v></c><c r="B3"><v>2</v></c></row></sheetData></worksheet>"#
    );
    let pivot = r#"<pivotTableDefinition xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" name="P"><location ref="B2:C3"/></pivotTableDefinition>"#;
    let table = r#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="T" displayName="T" ref="A1:B4"><tableColumns count="2"><tableColumn id="1" name="k"/><tableColumn id="2" name="v"/></tableColumns></table>"#;
    let linked = |reference: &str| {
        rows_xml(
            &["tk tv", "n2 n5", "n1 n6", "n3 n7"],
            &format!(
                r#"<hyperlinks><hyperlink ref="{reference}" location="Sheet1!A1"/></hyperlinks>"#
            ),
        )
    };
    let linked_sorted = |reference: &str| {
        rows_xml(
            &["tk tv", "n1 n5", "n2 n6"],
            &format!(
                r#"<hyperlinks><hyperlink ref="{reference}" location="Sheet1!A1"/></hyperlinks>"#
            ),
        )
    };
    let many: String = (0..65)
        .map(oxoffice_xlsx_oxml::reference::column_letters)
        .collect::<Vec<_>>()
        .join(" ");
    // (case, workbook, target, keys, header, the words the refusal holds)
    #[allow(clippy::type_complexity)]
    let cases: Vec<(&str, Workbook, Target<'_>, String, bool, &str)> = vec![
        (
            "no key",
            workbook_with_sheet(&plain),
            Target::Range("A1:B4"),
            String::new(),
            true,
            "at least one key",
        ),
        (
            "65 keys",
            workbook_with_sheet(&plain),
            Target::Range("A1:BM4"),
            many,
            true,
            "at most 64 keys",
        ),
        (
            "a key outside the block",
            workbook_with_sheet(&plain),
            Target::Range("A1:B4"),
            "D".to_owned(),
            true,
            "column D is outside the block A1:B4",
        ),
        (
            "a key twice",
            workbook_with_sheet(&plain),
            Target::Range("A1:B4"),
            "A B A:desc".to_owned(),
            true,
            "column A is a key twice",
        ),
        (
            "a header key without a header",
            workbook_with_sheet(&plain),
            Target::Range("A1:B4"),
            "=tk".to_owned(),
            false,
            "set header to true",
        ),
        (
            "a header that is not there",
            workbook_with_sheet(&plain),
            Target::Range("A1:B4"),
            "=nope".to_owned(),
            true,
            r#"no column of A1:B4 has the header "nope""#,
        ),
        (
            "a merge",
            workbook_with_sheet(&merged),
            Target::Range("A1:C4"),
            "A".to_owned(),
            true,
            "the merge B2:C2 touches A1:C4",
        ),
        (
            "an array formula",
            workbook_with_sheet(&array),
            Target::Range("A1:B3"),
            "A".to_owned(),
            true,
            "array formula or spill range B2:B3",
        ),
        (
            "a pivot table",
            with_related(
                &plain,
                rel_types::PIVOT_TABLE,
                "../pivotTables/pivotTable1.xml",
                "/xl/pivotTables/pivotTable1.xml",
                pivot,
            ),
            Target::Range("A1:B4"),
            "A".to_owned(),
            true,
            "a pivot table (P) is in A1:B4",
        ),
        (
            "a range that cuts a table",
            with_related(
                &plain,
                rel_types::TABLE,
                "../tables/table1.xml",
                "/xl/tables/table1.xml",
                table,
            ),
            Target::Range("A1:B3"),
            "A".to_owned(),
            true,
            "cuts table T",
        ),
        (
            "no filter on the sheet",
            workbook_with_sheet(&plain),
            Target::Sheet,
            "A".to_owned(),
            true,
            "has no filter",
        ),
        (
            "a link over several rows of the block",
            workbook_with_sheet(&linked("B2:B3")),
            Target::Range("A1:B4"),
            "A".to_owned(),
            true,
            "the link B2:B3 does not lie in one row",
        ),
        (
            "a link that crosses the last column of the block",
            workbook_with_sheet(&linked("B2:C2")),
            Target::Range("A1:B4"),
            "A".to_owned(),
            true,
            "the link B2:C2 does not lie in one row",
        ),
        (
            "a link that starts in the header",
            workbook_with_sheet(&linked("A1:A2")),
            Target::Range("A1:B4"),
            "A".to_owned(),
            true,
            "the link A1:A2 does not lie in one row",
        ),
        (
            "a link over several rows when the rows are already in order",
            workbook_with_sheet(&linked_sorted("A2:A3")),
            Target::Range("A1:B3"),
            "A".to_owned(),
            true,
            "the link A2:A3 does not lie in one row",
        ),
        (
            "a table whose header is said not to be",
            with_related(
                &plain,
                rel_types::TABLE,
                "../tables/table1.xml",
                "/xl/tables/table1.xml",
                table,
            ),
            Target::Table("T"),
            "A".to_owned(),
            false,
            "is its header: set header to true",
        ),
        (
            "no such table",
            workbook_with_sheet(&plain),
            Target::Table("Nope"),
            "A".to_owned(),
            true,
            "no table is named",
        ),
    ];
    for (case, mut workbook, target, keys, header, message) in cases {
        let before = workbook.to_bytes().unwrap();
        let error = workbook
            .sheet_at_mut(0)
            .unwrap()
            .sort(target, &spec(&keys, header, false))
            .unwrap_err()
            .to_string();
        assert!(error.contains(message), "{case}: {error}");
        assert_eq!(
            workbook.to_bytes().unwrap(),
            before,
            "{case}: nothing changed"
        );
    }
    // A filter and a table have a header, whatever the call says (L26).
    let mut workbook = workbook_with_sheet(&rows_xml(
        &["tk tv", "n2 n5"],
        r#"<autoFilter ref="A1:B2"/>"#,
    ));
    let error = workbook
        .sheet_at_mut(0)
        .unwrap()
        .sort(Target::Sheet, &spec("A", false, false))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("is its header: set header to true"),
        "{error}"
    );
    // A chart sheet has no rows.
    let saved = workbook_with_sheet(&plain).to_bytes().unwrap();
    let mut package = oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(saved)).unwrap();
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
    let error = chartsheet
        .sheet_at_mut(0)
        .unwrap()
        .sort(Target::Range("A1:B4"), &spec("A", true, false))
        .unwrap_err()
        .to_string();
    assert!(error.contains("is a chartsheet"), "{error}");
}

#[test]
fn a_key_whose_value_is_not_current_is_refused_naming_the_cell() {
    let mut workbook = workbook_with_sheet(&rows_xml(&["tk", "n2", "n1"], ""));
    workbook
        .sheet_at_mut(0)
        .unwrap()
        .set_formula("C2", "A2*2", FormulaOptions::default())
        .unwrap();
    workbook.set_calculation(Calculation::Manual).unwrap();
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet.set_value("A2", 7.0).unwrap();
    let error = sheet
        .sort(Target::Range("A1:C3"), &spec("C", true, false))
        .unwrap_err()
        .to_string();
    assert!(
        error.starts_with("Sheet1!C2 holds a formula whose value is not current"),
        "{error}"
    );
    // A key that holds no formula sorts, the formulas move and wait for a calculation.
    sheet
        .sort(Target::Range("A1:C3"), &spec("A", true, false))
        .unwrap();
    assert_eq!(formula_of(&workbook, "Sheet1", "C3"), "A3*2");
}

#[test]
fn what_lies_outside_the_columns_of_the_block_stays_and_a_note_box_keeps_its_size() {
    // threads.xlsx: notes on C3, B6 and A14 are in the columns A:C, those on E5, G9
    // and F10 are not; the thread is on C3.
    let mut workbook = Workbook::from_bytes(&corpus_bytes("excel/threads.xlsx")).unwrap();
    let before = package_parts(&workbook.to_bytes().unwrap());
    let shapes_of = |parts: &std::collections::BTreeMap<String, Vec<u8>>| {
        let text = String::from_utf8_lossy(&parts["xl/drawings/vmlDrawing1.vml"]).into_owned();
        oxoffice_xlsx_oxml::vml::shapes(text.as_bytes())
            .into_iter()
            .filter(|shape| shape.is_note())
            .map(|shape| {
                (
                    (shape.row.unwrap().1, shape.column.unwrap().1),
                    shape.anchor.unwrap().1,
                )
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let old = shapes_of(&before);
    workbook
        .sheet_at_mut(0)
        .unwrap()
        .sort(Target::Range("A1:C37"), &spec("A", true, false))
        .unwrap();
    let after = package_parts(&workbook.to_bytes().unwrap());
    let new = shapes_of(&after);
    // The three notes outside the columns are where they were, box and all.
    for outside in [(4, 4), (8, 6), (9, 5)] {
        assert_eq!(new[&outside], old[&outside], "{outside:?}");
    }
    // Those inside went with their rows (the old row 3 is row 19...), the box with them.
    for (from, to) in [(2u32, 18u32), (5, 30), (13, 24)] {
        let column = if from == 2 {
            2
        } else if from == 5 {
            1
        } else {
            0
        };
        let mut expected = old[&(from, column)];
        for slot in [2, 6] {
            expected[slot] += i64::from(to) - i64::from(from);
        }
        assert_eq!(new[&(to, column)], expected, "row {from} to {to}");
    }
    let comments = String::from_utf8_lossy(&after["xl/comments1.xml"]).into_owned();
    for stays in ["E5", "G9", "F10"] {
        assert!(
            comments.contains(&format!(r#"<comment ref="{stays}""#)),
            "{stays}"
        );
    }
    for gone in ["C3", "B6", "A14"] {
        assert!(
            !comments.contains(&format!(r#"<comment ref="{gone}""#)),
            "{gone}"
        );
    }
    // A thread outside the columns stays: sorting A:B leaves the thread on C3.
    let mut workbook = Workbook::from_bytes(&corpus_bytes("excel/threads.xlsx")).unwrap();
    workbook
        .sheet_at_mut(0)
        .unwrap()
        .sort(Target::Range("A1:B37"), &spec("A", true, false))
        .unwrap();
    let parts = package_parts(&workbook.to_bytes().unwrap());
    let threads =
        String::from_utf8_lossy(&parts["xl/threadedComments/threadedComment1.xml"]).into_owned();
    assert!(
        threads.contains(r#"ref="C3""#) && !threads.contains(r#"ref="C19""#),
        "{threads}"
    );
    let comments = String::from_utf8_lossy(&parts["xl/comments1.xml"]).into_owned();
    assert!(
        comments.contains(r#"<comment ref="C3""#) && comments.contains(r#"<comment ref="A25""#)
    );
}

#[test]
fn spans_that_a_moved_cell_leaves_are_dropped_and_a_stale_table_sort_is_replaced() {
    let xml = format!(
        r#"<worksheet {MAIN}><sheetData>
<row r="1"><c r="A1" t="inlineStr"><is><t>k</t></is></c></row>
<row r="2" spans="1:1"><c r="A2"><v>3</v></c></row>
<row r="3" spans="1:2"><c r="A3"><v>1</v></c><c r="B3"><v>9</v></c></row>
</sheetData></worksheet>"#
    );
    let mut workbook = workbook_with_sheet(&xml);
    workbook
        .sheet_at_mut(0)
        .unwrap()
        .sort(Target::Range("A1:B3"), &spec("A", true, false))
        .unwrap();
    let sheet = part_text(&workbook.to_bytes().unwrap(), "xl/worksheets/sheet1.xml");
    assert!(
        sheet.contains(r#"<row r="2">"#) && sheet.contains(r#"<c r="B2">"#),
        "{sheet}"
    );
    assert!(sheet.contains(r#"<row r="3" spans="1:2">"#), "{sheet}");
    // A table that holds a sort next to its filter keeps only the new one, in the filter.
    let table = r#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="T" displayName="T" ref="A1:B3"><autoFilter ref="A1:B3"/><sortState ref="A2:B3"><sortCondition ref="A2:A3"/></sortState><tableColumns count="2"><tableColumn id="1" name="k"/><tableColumn id="2" name="v"/></tableColumns></table>"#;
    let mut workbook = with_related(
        &rows_xml(&["tk tv", "n2 n5", "n1 n6"], ""),
        rel_types::TABLE,
        "../tables/table1.xml",
        "/xl/tables/table1.xml",
        table,
    );
    workbook
        .sheet_at_mut(0)
        .unwrap()
        .sort(Target::Table("T"), &spec("B:desc", true, false))
        .unwrap();
    let part = part_text(&workbook.to_bytes().unwrap(), "xl/tables/table1.xml");
    assert_eq!(part.matches("<sortState").count(), 1, "{part}");
    assert!(part.contains(r#"<autoFilter ref="A1:B3"><sortState ref="A2:B3"><sortCondition ref="B2:B3" descending="1"/>"#), "{part}");
    // A table without a filter keeps no sortState (Excel drops one written in the table).
    let table = r#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="T" displayName="T" ref="A1:B3"><sortState ref="A2:B3"><sortCondition ref="A2:A3"/></sortState><tableColumns count="2"><tableColumn id="1" name="k"/><tableColumn id="2" name="v"/></tableColumns></table>"#;
    let mut workbook = with_related(
        &rows_xml(&["tk tv", "n2 n5", "n1 n6"], ""),
        rel_types::TABLE,
        "../tables/table1.xml",
        "/xl/tables/table1.xml",
        table,
    );
    workbook
        .sheet_at_mut(0)
        .unwrap()
        .sort(Target::Table("T"), &spec("B:desc", true, false))
        .unwrap();
    let part = part_text(&workbook.to_bytes().unwrap(), "xl/tables/table1.xml");
    assert!(!part.contains("sortState"), "{part}");
}
