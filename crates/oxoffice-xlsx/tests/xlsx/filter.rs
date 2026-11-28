//! The autofilter of a sheet or a table (piece 10a of #724): read with its
//! criteria, written for values, custom comparisons and blanks, and applied
//! by hiding rows. One table of scripts over a sheet of data, the refusals,
//! the reading of every kind of criterion, a table target, and the corpus.
//!
//! Rows marked `L<n>` follow a rule the spec proposes for the Excel question
//! of that number: the Excel answer replaces the expected text if it differs.

use oxoffice_xlsx::{
    Calculation, Col, Comparison, Criterion, FilterOperator, FormulaOptions, HiddenBy, Join,
    TableOptions, Target, Value, Workbook,
};

use crate::support::{
    corpus_bytes, corpus_workbooks, package_parts, part_text, workbook_with_sheet,
};

const MAIN: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#;

fn text(at: &str, text: &str) -> String {
    format!(r#"<c r="{at}" t="inlineStr"><is><t>{text}</t></is></c>"#)
}

fn number(at: &str, number: f64) -> String {
    format!(r#"<c r="{at}"><v>{number}</v></c>"#)
}

/// Two columns, a header and six rows; A5 and B6 are empty.
///
/// ```text
/// 1 Name     Qty
/// 2 apple    10
/// 3 Banana   25
/// 4 cherry   7
/// 5 -        40
/// 6 apricot  -
/// 7 date     100
/// ```
fn data(rows: &str, after: &str) -> String {
    let cell = |at: &str, name: Option<&str>, qty: Option<f64>| {
        let mut out = String::new();
        if let Some(name) = name {
            out += &text(&format!("A{at}"), name);
        }
        if let Some(qty) = qty {
            out += &number(&format!("B{at}"), qty);
        }
        out
    };
    let lines = [
        ("1", Some("Name"), None),
        ("2", Some("apple"), Some(10.0)),
        ("3", Some("Banana"), Some(25.0)),
        ("4", Some("cherry"), Some(7.0)),
        ("5", None, Some(40.0)),
        ("6", Some("apricot"), None),
        ("7", Some("date"), Some(100.0)),
    ];
    let mut sheet = String::new();
    for (row, name, qty) in lines {
        let attributes = if rows.split(',').any(|hidden| hidden == format!("h{row}")) {
            r#" hidden="1""#
        } else {
            ""
        };
        let mut content = cell(row, name, qty);
        if row == "1" {
            content += &text("B1", "Qty");
        }
        sheet += &format!(r#"<row r="{row}"{attributes}>{content}</row>"#);
    }
    format!(r#"<worksheet {MAIN}><sheetData>{sheet}</sheetData>{after}</worksheet>"#)
}

fn operator(word: &str) -> FilterOperator {
    match word {
        "eq" => FilterOperator::Equal,
        "ne" => FilterOperator::NotEqual,
        "gt" => FilterOperator::Greater,
        "ge" => FilterOperator::GreaterEqual,
        "lt" => FilterOperator::Less,
        "le" => FilterOperator::LessEqual,
        "begins" => FilterOperator::BeginsWith,
        "ends" => FilterOperator::EndsWith,
        "contains" => FilterOperator::Contains,
        "notcontains" => FilterOperator::NotContains,
        other => panic!("no operator {other}"),
    }
}

fn operand(word: &str) -> Value {
    word.parse::<f64>()
        .map_or_else(|_| Value::Text(word.to_owned()), Value::Number)
}

fn criterion(words: &[&str]) -> Criterion {
    match words {
        ["blanks"] => Criterion::Blanks,
        ["nonblanks"] => Criterion::NonBlanks,
        ["values", list, rest @ ..] => Criterion::Values {
            values: list.split(',').map(operand).collect(),
            blanks: rest == ["blanks"],
        },
        [op, value, rest @ ..] => {
            let comparison = |op: &str, value: &str| Comparison {
                operator: operator(op),
                operand: operand(value),
            };
            Criterion::Custom {
                first: comparison(op, value),
                second: match rest {
                    [join, op, value] => Some((
                        if *join == "and" { Join::And } else { Join::Or },
                        comparison(op, value),
                    )),
                    _ => None,
                },
            }
        }
        other => panic!("no criterion {other:?}"),
    }
}

/// What a script leaves: the sheet part, the workbook part, the rows hidden
/// (1-based) and the first refusal.
#[derive(Debug)]
struct Ran {
    sheet: String,
    workbook: String,
    hidden: Vec<u32>,
}

fn run_on(mut workbook: Workbook, script: &str) -> Result<Ran, String> {
    {
        let mut sheet = workbook.sheet_at_mut(0).unwrap();
        for line in script.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let words: Vec<&str> = line.split(' ').collect();
            let result = match words.as_slice() {
                ["autofilter", range] => sheet.set_autofilter(range),
                ["set", column, rest @ ..] => sheet
                    .set_filter(Target::Sheet, Col::Letter(column), criterion(rest))
                    .map(|_| ()),
                ["header", header, rest @ ..] => sheet
                    .set_filter(Target::Sheet, Col::Header(header), criterion(rest))
                    .map(|_| ()),
                ["clear"] => sheet.clear_filter(Target::Sheet, None).map(|_| ()),
                ["clear", column] => sheet
                    .clear_filter(Target::Sheet, Some(Col::Letter(column)))
                    .map(|_| ()),
                ["reapply"] => sheet.reapply_filter(Target::Sheet).map(|_| ()),
                ["remove"] => sheet.remove_autofilter(Target::Sheet).map(|_| ()),
                ["hide", rows] => sheet.hide_rows(rows),
                ["expand", rows] => sheet.expand_rows(rows),
                ["ungroup", rows] => sheet.ungroup_rows(rows),
                other => panic!("no call {other:?}"),
            };
            result.map_err(|error| error.to_string())?;
        }
    }
    let hidden = workbook
        .sheet_at(0)
        .unwrap()
        .row_dimensions()
        .unwrap()
        .iter()
        .filter(|row| row.hidden)
        .map(|row| row.row + 1)
        .collect();
    let bytes = workbook.to_bytes().unwrap();
    Ok(Ran {
        sheet: part_text(&bytes, "xl/worksheets/sheet1.xml"),
        workbook: part_text(&bytes, "xl/workbook.xml"),
        hidden,
    })
}

fn run(xml: &str, script: &str) -> Result<Ran, String> {
    run_on(workbook_with_sheet(xml), script)
}

#[test]
fn a_criterion_hides_the_rows_that_do_not_pass_and_writes_what_excel_writes() {
    let base = data("", "");
    // (case, script, rows hidden, a piece of the sheet part)
    let cases: [(&str, &str, Vec<u32>, &str); 15] = [
        (
            "values compare the displayed text, ignoring case (L12)",
            "autofilter A1:B7\nset A values apple,BANANA",
            vec![4, 5, 6, 7],
            r#"<filters><filter val="apple"/><filter val="BANANA"/></filters>"#,
        ),
        (
            "values and blanks (L12)",
            "autofilter A1:B7\nset A values apple blanks",
            vec![3, 4, 6, 7],
            r#"<filters blank="1"><filter val="apple"/></filters>"#,
        ),
        (
            "numbers are values by the text a cell shows (L12)",
            "autofilter A1:B7\nset B values 10,25",
            vec![4, 5, 6, 7],
            r#"<filter val="10"/><filter val="25"/>"#,
        ),
        (
            "begins with is equal to x* (L13)",
            "autofilter A1:B7\nset A begins a",
            vec![3, 4, 5, 7],
            r#"<customFilters><customFilter val="a*"/></customFilters>"#,
        ),
        (
            "ends with is equal to *x (L13)",
            "autofilter A1:B7\nset A ends y",
            vec![2, 3, 5, 6, 7],
            r#"<customFilter val="*y"/>"#,
        ),
        (
            "contains is equal to *x* (L13)",
            "autofilter A1:B7\nset A contains an",
            vec![2, 4, 5, 6, 7],
            r#"<customFilter val="*an*"/>"#,
        ),
        (
            "not contains is not equal to *x*, the empty cell passes (L13)",
            "autofilter A1:B7\nset A notcontains a",
            vec![2, 3, 6, 7],
            r#"<customFilter operator="notEqual" val="*a*"/>"#,
        ),
        (
            "two comparisons joined by and (L13)",
            "autofilter A1:B7\nset B gt 9 and lt 50",
            vec![4, 6, 7],
            r#"<customFilters and="1"><customFilter operator="greaterThan" val="9"/><customFilter operator="lessThan" val="50"/>"#,
        ),
        (
            "or, and a number never satisfies a text and an empty cell no number (L13)",
            "autofilter A1:B7\nset B lt 8 or gt 50",
            vec![2, 3, 5, 6],
            r#"<customFilters><customFilter operator="lessThan" val="8"/><customFilter operator="greaterThan" val="50"/>"#,
        ),
        (
            "equal to a number is the number, not the text (L13)",
            "autofilter A1:B7\nset B eq 25",
            vec![2, 4, 5, 6, 7],
            r#"<customFilter val="25"/>"#,
        ),
        (
            "less or equal keeps the equal (L13)",
            "autofilter A1:B7\nset B le 10",
            vec![3, 5, 6, 7],
            r#"operator="lessThanOrEqual" val="10""#,
        ),
        (
            "blanks (L13)",
            "autofilter A1:B7\nset B blanks",
            vec![2, 3, 4, 5, 7],
            r#"<filterColumn colId="1"><filters blank="1"/></filterColumn>"#,
        ),
        (
            "non-blanks is not equal to a space, as Excel writes it (L13)",
            "autofilter A1:B7\nset A nonblanks",
            vec![5],
            r#"<customFilter operator="notEqual" val=" "/>"#,
        ),
        (
            "every column must pass, columns in order (L16)",
            "autofilter A1:B7\nset B gt 9\nset A begins a",
            vec![3, 4, 5, 6, 7],
            r#"<filterColumn colId="0"><customFilters><customFilter val="a*"/></customFilters></filterColumn><filterColumn colId="1">"#,
        ),
        (
            "a header names the column (L17)",
            "autofilter A1:B7\nheader qty gt 30",
            vec![2, 3, 4, 6],
            r#"<filterColumn colId="1"><customFilters><customFilter operator="greaterThan" val="30"/>"#,
        ),
    ];
    for (case, script, hidden, piece) in cases {
        let ran = run(&base, script).unwrap_or_else(|error| panic!("{case}: {error}"));
        assert_eq!(ran.hidden, hidden, "{case}: {}", ran.sheet);
        assert!(ran.sheet.contains(piece), "{case}: {}", ran.sheet);
        assert!(ran.sheet.contains(r#"filterMode="1""#), "{case}");
        assert!(
            ran.workbook.contains(
                r#"<definedName name="_xlnm._FilterDatabase" localSheetId="0" hidden="1">Sheet1!$A$1:$B$7</definedName>"#
            ),
            "{case}: {}",
            ran.workbook
        );
    }
}

#[test]
fn clearing_reapplying_and_removing_show_the_rows_and_give_back_the_original_bytes() {
    let base = data("", "");
    let original = workbook_with_sheet(&base).to_bytes().unwrap();
    let parts = |bytes: &[u8]| {
        let mut parts = package_parts(bytes);
        (
            parts.remove("xl/worksheets/sheet1.xml").unwrap(),
            parts.remove("xl/workbook.xml").unwrap(),
        )
    };
    // (case, script, rows hidden in the end)
    let cases: [(&str, &str, Vec<u32>); 2] = [
        (
            "removing the filter shows every row, the name and the mode go (L18)",
            "autofilter A1:B7\nset A begins a\nset B gt 9\nremove",
            vec![],
        ),
        (
            "removing shows what was hidden by hand inside the range too (L18)",
            "hide 3\nautofilter A1:B7\nremove",
            vec![],
        ),
    ];
    for (case, script, hidden) in cases {
        let ran = run(&base, script).unwrap_or_else(|error| panic!("{case}: {error}"));
        assert_eq!(ran.hidden, hidden, "{case}");
        let (sheet, workbook) = parts(&original);
        assert_eq!(ran.sheet.as_bytes(), sheet.as_slice(), "{case}");
        assert_eq!(ran.workbook.as_bytes(), workbook.as_slice(), "{case}");
    }
    let cleared = run(
        &base,
        "autofilter A1:B7\nset A begins a\nset B gt 9\nclear B",
    )
    .unwrap();
    assert_eq!(cleared.hidden, vec![3, 4, 5, 7]);
    let all = run(&base, "autofilter A1:B7\nset A begins a\nclear").unwrap();
    assert_eq!(all.hidden, Vec::<u32>::new());
    assert!(!all.sheet.contains("filterColumn") && !all.sheet.contains("filterMode"));
    // A row hidden by hand that passes comes back on Reapply (L16); a cell
    // edit alone hides nothing until then.
    let again = run(&base, "autofilter A1:B7\nset A begins a\nhide 2\nreapply").unwrap();
    assert_eq!(again.hidden, vec![3, 4, 5, 7]);
}

#[test]
fn the_rows_a_filter_hides_read_as_filtered_and_subtotal_follows_them() {
    let mut workbook = workbook_with_sheet(&data("", ""));
    {
        let mut sheet = workbook.sheet_at_mut(0).unwrap();
        sheet
            .set_formula("B9", "SUBTOTAL(109,B2:B7)", FormulaOptions::default())
            .unwrap();
        sheet.set_autofilter("A1:B7").unwrap();
    }
    assert_eq!(
        workbook.sheet_at(0).unwrap().cell("B9").unwrap().value,
        Value::Number(182.0)
    );
    {
        let mut sheet = workbook.sheet_at_mut(0).unwrap();
        let outcome = sheet
            .set_filter(
                Target::Sheet,
                Col::Letter("B"),
                criterion(&["gt", "9", "and", "lt", "50"]),
            )
            .unwrap();
        assert_eq!((outcome.shown, outcome.hidden), (3, 3));
    }
    let sheet = workbook.sheet_at(0).unwrap();
    assert_eq!(sheet.cell("B9").unwrap().value, Value::Number(75.0));
    let hidden: Vec<_> = sheet
        .hidden_rows()
        .unwrap()
        .into_iter()
        .map(|row| (row.row + 1, row.by))
        .collect();
    assert_eq!(
        hidden,
        vec![
            (4, HiddenBy::Filter),
            (6, HiddenBy::Filter),
            (7, HiddenBy::Filter)
        ]
    );
}

#[test]
fn a_collapsed_group_keeps_its_rows_hidden_and_nothing_of_the_outline_changes() {
    // Rows 3 and 4 are a collapsed group (summary row 5).
    let xml = format!(
        r#"<worksheet {MAIN}><sheetFormatPr defaultRowHeight="15" outlineLevelRow="1"/><sheetData><row r="1">{}</row><row r="2">{}</row><row r="3" outlineLevel="1" hidden="1">{}</row><row r="4" outlineLevel="1" hidden="1">{}</row><row r="5" collapsed="1">{}</row></sheetData></worksheet>"#,
        text("A1", "Name"),
        text("A2", "apple"),
        text("A3", "apple"),
        text("A4", "pear"),
        text("A5", "apple"),
    );
    let ran = run(&xml, "autofilter A1:A5\nset A values apple").unwrap();
    assert_eq!(ran.hidden, vec![3, 4], "{}", ran.sheet);
    for kept in [
        r#"<row r="3" outlineLevel="1" hidden="1">"#,
        r#"<row r="4" outlineLevel="1" hidden="1">"#,
        r#"<row r="5" collapsed="1">"#,
    ] {
        assert!(ran.sheet.contains(kept), "{kept}: {}", ran.sheet);
    }
    let removed = run(&xml, "autofilter A1:A5\nset A values pear\nremove").unwrap();
    assert_eq!(removed.hidden, vec![3, 4], "{}", removed.sheet);
    // So does ungrouping it: row 4 fails the criterion and stays hidden (L8).
    let ungrouped = run(&xml, "autofilter A1:A5\nset A values apple\nungroup 3:4").unwrap();
    assert_eq!(ungrouped.hidden, vec![4], "{}", ungrouped.sheet);
    // Expanding the group shows what the filter lets through only (L8).
    let expanded = run(&xml, "autofilter A1:A5\nset A values apple\nexpand 3:4").unwrap();
    assert_eq!(expanded.hidden, vec![4], "{}", expanded.sheet);
}

#[test]
fn a_filter_is_read_with_every_kind_of_criterion() {
    let filters = |inner: &str| {
        run(
            &data(
                "",
                &format!(r#"<autoFilter ref="A1:B7">{inner}</autoFilter>"#),
            ),
            "",
        )
        .map(|_| ())
        .unwrap();
        let workbook = workbook_with_sheet(&data(
            "",
            &format!(r#"<autoFilter ref="A1:B7">{inner}</autoFilter>"#),
        ));
        workbook
            .sheet_at(0)
            .unwrap()
            .autofilter(Target::Sheet)
            .unwrap()
            .unwrap()
            .columns
            .into_iter()
            .map(|column| format!("{} {:?}", column.column, column.criterion))
            .collect::<Vec<_>>()
            .join("; ")
    };
    // (case, filter columns, what is read)
    let cases = [
        (
            "values and blank",
            r#"<filterColumn colId="0"><filters blank="1"><filter val="a"/></filters></filterColumn>"#,
            r#"0 Values { values: [Text("a")], blanks: true }"#,
        ),
        (
            "a day of a date column is a number",
            r#"<filterColumn colId="0"><filters><dateGroupItem year="1900" month="1" day="2" dateTimeGrouping="day"/></filters></filterColumn>"#,
            "0 Values { values: [Number(2.0)], blanks: false }",
        ),
        (
            "a month is another kind of filter",
            r#"<filterColumn colId="0"><filters><dateGroupItem year="2026" month="3" dateTimeGrouping="month"/></filters></filterColumn>"#,
            r#"0 Other { kind: "dateGroupItem" }"#,
        ),
        (
            "blanks",
            r#"<filterColumn colId="1"><filters blank="1"/></filterColumn>"#,
            "1 Blanks",
        ),
        (
            "non-blanks",
            r#"<filterColumn colId="1"><customFilters><customFilter operator="notEqual" val=" "/></customFilters></filterColumn>"#,
            "1 NonBlanks",
        ),
        (
            "begins with and a number joined by or",
            r#"<filterColumn colId="0"><customFilters><customFilter val="a*"/><customFilter operator="lessThan" val="5"/></customFilters></filterColumn>"#,
            r#"0 Custom { first: Comparison { operator: BeginsWith, operand: Text("a") }, second: Some((Or, Comparison { operator: Less, operand: Number(5.0) })) }"#,
        ),
        (
            "contains and not contains",
            r#"<filterColumn colId="0"><customFilters and="1"><customFilter val="*x*"/><customFilter operator="notEqual" val="*y*"/></customFilters></filterColumn>"#,
            r#"0 Custom { first: Comparison { operator: Contains, operand: Text("x") }, second: Some((And, Comparison { operator: NotContains, operand: Text("y") })) }"#,
        ),
        (
            "top 10",
            r#"<filterColumn colId="1"><top10 val="3"/></filterColumn>"#,
            r#"1 Other { kind: "top10" }"#,
        ),
        (
            "average, colour and icon",
            r#"<filterColumn colId="0"><dynamicFilter type="aboveAverage"/></filterColumn><filterColumn colId="1"><colorFilter dxfId="0"/></filterColumn>"#,
            r#"0 Other { kind: "dynamicFilter" }; 1 Other { kind: "colorFilter" }"#,
        ),
        (
            "a column that holds only its buttons has no criterion",
            r#"<filterColumn colId="0" hiddenButton="1"/>"#,
            "",
        ),
    ];
    for (case, inner, expected) in cases {
        assert_eq!(filters(inner), expected, "{case}");
    }
}

#[test]
fn a_filter_of_another_kind_is_kept_and_refuses_what_would_apply_it() {
    let xml = data(
        "",
        r#"<autoFilter ref="A1:B7"><filterColumn colId="1"><top10 val="3"/></filterColumn></autoFilter>"#,
    );
    let error = run(&xml, "set A values apple").unwrap_err();
    assert_eq!(
        error,
        "column B has a top 10 filter: clear it from Excel, or clear_filter(B)"
    );
    let error = run(&xml, "reapply").unwrap_err();
    assert!(error.contains("column B has a top 10 filter"), "{error}");
    let cleared = run(&xml, "clear B").unwrap();
    assert!(!cleared.sheet.contains("top10"), "{}", cleared.sheet);
    let error = {
        let mut workbook = workbook_with_sheet(&data("", ""));
        let mut sheet = workbook.sheet_at_mut(0).unwrap();
        sheet.set_autofilter("A1:B7").unwrap();
        sheet
            .set_filter(
                Target::Sheet,
                Col::Letter("A"),
                Criterion::Other {
                    kind: "top10".to_owned(),
                },
            )
            .unwrap_err()
            .to_string()
    };
    assert!(error.contains("read from a file, not written"), "{error}");
}

#[test]
fn what_cannot_be_filtered_is_refused_with_nothing_changed() {
    let base = data("", "");
    let cases = [
        (
            "a second filter",
            "autofilter A1:B7\nautofilter A1:B7",
            "Sheet1!A1:B7 has a filter: remove it first",
        ),
        (
            "a column outside the range",
            "autofilter A1:A7\nset B gt 1",
            "column B is outside A1:A7",
        ),
        (
            "a header that is not there",
            "autofilter A1:B7\nheader Price gt 1",
            r#"no column of A1:B7 has the header "Price""#,
        ),
        ("no filter to apply", "reapply", r#""Sheet1" has no filter"#),
    ];
    for (case, script, message) in cases {
        let error = run(&base, script).err().unwrap_or_default();
        assert!(error.contains(message), "{case}: {error}");
    }
    // A merge over several rows of the body, a table, a chart sheet.
    let merged = data(
        "",
        "<mergeCells count=\"1\"><mergeCell ref=\"A2:A3\"/></mergeCells>",
    );
    let error = run(&merged, "autofilter A1:B7").err().unwrap();
    assert!(
        error.contains("A2:A3 spans several rows of A1:B7"),
        "{error}"
    );
    let mut workbook = workbook_with_sheet(&base);
    {
        let mut sheet = workbook.sheet_at_mut(0).unwrap();
        sheet
            .add_table("T", "A1:B7", TableOptions::default())
            .unwrap();
        let error = sheet.set_autofilter("A1:B7").unwrap_err().to_string();
        assert!(
            error.contains("meets table T") && error.contains("use the table"),
            "{error}"
        );
    }
}

#[test]
fn a_formula_whose_value_is_not_current_is_refused_naming_the_cell() {
    let mut workbook = workbook_with_sheet(&data("", ""));
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet
        .set_formula("C2", "B2*2", FormulaOptions::default())
        .unwrap();
    sheet.set_autofilter("A1:C7").unwrap();
    workbook.set_calculation(Calculation::Manual).unwrap();
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet.set_value("B2", 11.0).unwrap();
    let error = sheet
        .set_filter(Target::Sheet, Col::Letter("C"), criterion(&["gt", "5"]))
        .unwrap_err()
        .to_string();
    assert!(
        error.starts_with("Sheet1!C2 holds a formula whose value is not current"),
        "{error}"
    );
    // Nothing was written.
    assert!(
        sheet
            .autofilter(Target::Sheet)
            .unwrap()
            .unwrap()
            .columns
            .is_empty()
    );
}

#[test]
fn a_table_has_its_own_filter_that_is_turned_on_by_setting_a_criterion() {
    let mut workbook = workbook_with_sheet(&data("", ""));
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet
        .add_table("T", "A1:B7", TableOptions::default())
        .unwrap();
    let table = Target::Table("T");
    let outcome = sheet
        .set_filter(table, Col::Header("name"), criterion(&["begins", "a"]))
        .unwrap();
    assert_eq!((outcome.shown, outcome.hidden), (2, 4));
    let read = sheet.autofilter(table).unwrap().unwrap();
    assert_eq!(read.range.to_string(), "A1:B7");
    assert_eq!(read.columns[0].header.as_deref(), Some("Name"));
    // A sheet filter does not see the table's.
    assert!(sheet.autofilter(Target::Sheet).unwrap().is_none());
    sheet.remove_autofilter(table).unwrap();
    assert!(sheet.autofilter(table).unwrap().is_none());
    // The filter buttons are on again with the next criterion (L19).
    sheet
        .set_filter(table, Col::Letter("B"), criterion(&["gt", "50"]))
        .unwrap();
    assert_eq!(sheet.autofilter(table).unwrap().unwrap().columns.len(), 1);
    let bytes = workbook.to_bytes().unwrap();
    let parts = package_parts(&bytes);
    let table_part = String::from_utf8_lossy(&parts["xl/tables/table1.xml"]).into_owned();
    assert!(
        table_part.contains(r#"<autoFilter ref="A1:B7"><filterColumn colId="1"><customFilters><customFilter operator="greaterThan" val="50"/>"#),
        "{table_part}"
    );
}

#[test]
fn a_filter_in_the_corpus_reapplies_to_the_rows_its_producer_hid() {
    let mut seen = 0;
    for file in corpus_workbooks() {
        let bytes = corpus_bytes(&file.path);
        let workbook = Workbook::from_bytes(&bytes).unwrap();
        for sheet in workbook.sheets() {
            let Ok(Some(filter)) = sheet.autofilter(Target::Sheet) else {
                continue;
            };
            if filter.columns.is_empty()
                || filter
                    .columns
                    .iter()
                    .any(|column| matches!(column.criterion, Criterion::Other { .. }))
            {
                continue;
            }
            let hidden = |workbook: &Workbook| -> Vec<u32> {
                workbook
                    .sheet_at(sheet.position())
                    .unwrap()
                    .hidden_rows()
                    .unwrap()
                    .into_iter()
                    .map(|row| row.row)
                    .collect()
            };
            let before = hidden(&workbook);
            let mut again = Workbook::from_bytes(&bytes).unwrap();
            again
                .sheet_at_mut(sheet.position())
                .unwrap()
                .reapply_filter(Target::Sheet)
                .unwrap();
            assert_eq!(hidden(&again), before, "{} {}", file.path, sheet.name());
            seen += 1;
        }
    }
    assert!(seen >= 3, "the corpus has filters: {seen}");
}

#[test]
fn a_column_of_dates_is_filtered_by_day_as_excel_writes_it() {
    use oxoffice_xlsx::{CellInput, DateValue};
    let mut workbook = Workbook::with_sheet_names(&["Days".to_owned()]).unwrap();
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet.set_value("A1", "When").unwrap();
    for (row, day) in [(2, 5), (3, 6), (4, 5)] {
        let date = DateValue::Date {
            year: 2026,
            month: 1,
            day,
        };
        sheet
            .set_value(&format!("A{row}"), CellInput::Date(date))
            .unwrap();
    }
    sheet.set_autofilter("A1:A4").unwrap();
    // 2026-01-05 is the serial 46027.
    let criterion = Criterion::Values {
        values: vec![Value::Number(46027.0)],
        blanks: false,
    };
    let outcome = sheet
        .set_filter(Target::Sheet, Col::Letter("A"), criterion.clone())
        .unwrap();
    assert_eq!((outcome.shown, outcome.hidden), (2, 1));
    assert_eq!(
        sheet.autofilter(Target::Sheet).unwrap().unwrap().columns[0].criterion,
        criterion
    );
    let bytes = workbook.to_bytes().unwrap();
    let part = part_text(&bytes, "xl/worksheets/sheet1.xml");
    assert!(
        part.contains(r#"<dateGroupItem year="2026" month="1" day="5" dateTimeGrouping="day"/>"#),
        "{part}"
    );
}

#[test]
fn a_comparison_to_a_number_never_matches_a_text_and_a_wildcard_in_an_operand_is_literal() {
    let xml = format!(
        r#"<worksheet {MAIN}><sheetData><row r="1">{}</row><row r="2">{}{}</row><row r="3">{}{}</row><row r="4">{}</row></sheetData></worksheet>"#,
        text("A1", "H"),
        text("A2", "a*b"),
        number("B2", 5.0),
        text("A3", "axb"),
        text("B3", "5"),
        text("A4", "a?b"),
    );
    let numbers = run(&xml, "autofilter A1:B4\nset B eq 5").unwrap();
    assert_eq!(numbers.hidden, vec![3, 4], "{}", numbers.sheet);
    let literal = run(&xml, "autofilter A1:B4\nset A contains a*b").unwrap();
    assert_eq!(literal.hidden, vec![3, 4], "{}", literal.sheet);
    assert!(
        literal.sheet.contains(r#"val="*a~*b*""#),
        "{}",
        literal.sheet
    );
    let mut workbook = workbook_with_sheet(&xml);
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet.set_autofilter("A1:B4").unwrap();
    let criterion = criterion(&["contains", "a?b"]);
    sheet
        .set_filter(Target::Sheet, Col::Letter("A"), criterion.clone())
        .unwrap();
    let read = sheet.autofilter(Target::Sheet).unwrap().unwrap();
    assert_eq!(read.columns[0].criterion, criterion);
}

#[test]
fn values_follow_what_a_cell_shows_and_blanks_include_an_empty_text() {
    use oxoffice_xlsx::{CellInput, DateTime, DateValue};
    let mut workbook = Workbook::with_sheet_names(&["S".to_owned()]).unwrap();
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet
        .write(
            "A1",
            vec![vec!["H".into()], vec![10.4.into()], vec![11.0.into()]],
        )
        .unwrap();
    sheet.set_number_format("A2", "0").unwrap();
    sheet.set_autofilter("A1:A3").unwrap();
    let values = |list: Vec<Value>, blanks| Criterion::Values {
        values: list,
        blanks,
    };
    // A number chosen as the text it shows: 10.4 shows 10.
    let outcome = sheet
        .set_filter(
            Target::Sheet,
            Col::Letter("A"),
            values(vec![Value::Number(10.0)], false),
        )
        .unwrap();
    assert_eq!((outcome.shown, outcome.hidden), (1, 1));
    sheet.remove_autofilter(Target::Sheet).unwrap();

    // A date with a time of day is the day.
    let at = |hour| DateTime {
        year: 2026,
        month: 1,
        day: 5,
        hour,
        minute: 0,
        second: 0,
        millisecond: 0,
    };
    sheet
        .set_value("A2", CellInput::Date(DateValue::DateTime(at(18))))
        .unwrap();
    sheet
        .set_value(
            "A3",
            CellInput::Date(DateValue::DateTime(DateTime { day: 6, ..at(1) })),
        )
        .unwrap();
    sheet
        .set_number_format("A2:A3", "yyyy-mm-dd hh:mm")
        .unwrap();
    sheet.set_autofilter("A1:A3").unwrap();
    let outcome = sheet
        .set_filter(
            Target::Sheet,
            Col::Letter("A"),
            values(vec![Value::Number(46027.0)], false),
        )
        .unwrap();
    assert_eq!((outcome.shown, outcome.hidden), (1, 1));
    sheet.remove_autofilter(Target::Sheet).unwrap();

    // A boolean, and an empty text from a formula that counts as blank.
    sheet.set_value("A2", true).unwrap();
    sheet
        .set_formula("A3", "LEFT(\"a\",0)", FormulaOptions::default())
        .unwrap();
    sheet.set_autofilter("A1:A3").unwrap();
    let outcome = sheet
        .set_filter(
            Target::Sheet,
            Col::Letter("A"),
            values(vec![Value::Boolean(true)], false),
        )
        .unwrap();
    assert_eq!((outcome.shown, outcome.hidden), (1, 1));
    let outcome = sheet
        .set_filter(Target::Sheet, Col::Letter("A"), Criterion::Blanks)
        .unwrap();
    assert_eq!((outcome.shown, outcome.hidden), (1, 1));
}

#[test]
fn a_formula_the_evaluator_skipped_refuses_the_filter_and_an_extlst_column_is_no_criterion() {
    let mut workbook = workbook_with_sheet(&data("", ""));
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet
        .set_formula("C2", "MYFUNCTION(B2)", FormulaOptions::default())
        .unwrap();
    sheet.set_autofilter("A1:C7").unwrap();
    let error = sheet
        .set_filter(Target::Sheet, Col::Letter("C"), criterion(&["gt", "5"]))
        .unwrap_err()
        .to_string();
    assert!(
        error.starts_with("Sheet1!C2 holds a formula whose value is not current"),
        "{error}"
    );

    let xml = data(
        "",
        r#"<autoFilter ref="A1:B7"><filterColumn colId="1"><extLst><ext uri="x"/></extLst></filterColumn></autoFilter>"#,
    );
    let ran = run(&xml, "set A begins a").unwrap();
    assert_eq!(ran.hidden, vec![3, 4, 5, 7]);
    let plain = run(&xml, "").unwrap();
    assert!(!plain.sheet.contains("filterMode"), "{}", plain.sheet);
}

/// A filter on a formula column of a file nothing flags stale reads the
/// computed values, whatever the file cached: the workbook is calculated
/// first (automatic mode); a skipped formula, and manual mode, refuse.
#[test]
fn a_filter_calculates_a_stale_formula_column_first() {
    let sheet = |b2: &str, formula: &str| {
        format!(
            r#"<worksheet {MAIN}><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Qty</t></is></c><c r="B1" t="inlineStr"><is><t>Dbl</t></is></c></row><row r="2"><c r="A2"><v>1</v></c><c r="B2"><f>{formula}</f>{b2}</c></row><row r="3"><c r="A3"><v>5</v></c><c r="B3"><f>A3*10</f><v>1</v></c></row><row r="4"><c r="A4"><v>9</v></c><c r="B4"><f>A4*10</f></c></row></sheetData><autoFilter ref="A1:B4"/></worksheet>"#
        )
    };
    // (case, sheet, manual, expected shown/hidden or the refused cell)
    let cases = [
        ("no cached value", sheet("", "A2*10"), false, Ok((2, 1))),
        (
            "stale cached value",
            sheet("<v>99</v>", "A2*10"),
            false,
            Ok((2, 1)),
        ),
        (
            "skipped formula",
            sheet("", "MYFUNCTION(A2)"),
            false,
            Err("Sheet1!B2"),
        ),
        (
            "manual mode",
            sheet("<v>99</v>", "A2*10"),
            true,
            Err("Sheet1!B2"),
        ),
    ];
    for (case, xml, manual, expected) in cases {
        let mut workbook = workbook_with_sheet(&xml);
        assert!(!workbook.recalculation_needed(), "{case}: flagless");
        if manual {
            workbook.set_calculation(Calculation::Manual).unwrap();
            workbook
                .sheet_at_mut(0)
                .unwrap()
                .set_value("A2", 2.0)
                .unwrap();
        }
        let result = workbook
            .sheet_at_mut(0)
            .unwrap()
            .set_filter(Target::Sheet, Col::Letter("B"), criterion(&["gt", "20"]))
            .map(|outcome| (outcome.shown, outcome.hidden));
        match expected {
            Ok(counts) => assert_eq!(result.unwrap(), counts, "{case}"),
            Err(cell) => {
                let error = result.expect_err(case).to_string();
                assert!(error.starts_with(cell), "{case}: {error}");
            }
        }
    }
}
