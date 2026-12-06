//! Names, tables, data validations and conditional formats, read and
//! written (piece 7 of #724): each object a table of actions and what the
//! parts hold after them, the refusals with their messages, the reading of
//! every corpus workbook against its parts, and determinism.
//!
//! The rules marked `Q39` to `Q43` are the proposed ones of the spec,
//! implemented until Excel's answers land (`handoff/xlsx2/kits/n724`).

use std::collections::BTreeMap;

use oxoffice_xlsx::{
    CalcOptions, ConditionalFormatOptions, ErrorStyle, FormulaOptions, NameOptions, NameScope,
    Operator, Rule, StylePatch, TableOptions, TableTotal, TextMatch, Validation, ValidationKind,
    Workbook,
};

use crate::support::{corpus_bytes, corpus_workbooks, package_parts, workbook_with_sheet};

fn parts_of(workbook: &Workbook) -> BTreeMap<String, String> {
    package_parts(&workbook.to_bytes().unwrap())
        .into_iter()
        .map(|(name, bytes)| (name, String::from_utf8_lossy(&bytes).into_owned()))
        .collect()
}

/// The budget, a `Summary` sheet that reads a name and the `Expenses` table,
/// and a `Data` sheet of three columns to make tables of.
fn budget() -> Workbook {
    let mut workbook = Workbook::from_bytes(&corpus_bytes("excel/budget.xlsx")).unwrap();
    let mut summary = workbook.add_sheet("Summary").unwrap();
    for (cell, formula) in [
        ("A1", "TaxRate*2"),
        ("A2", "SUM(Expenses[Amount])"),
        ("A3", "SUM(Expenses[[#Totals],[Quantity]])"),
    ] {
        summary
            .set_formula(cell, formula, FormulaOptions::default())
            .unwrap();
    }
    let mut data = workbook.add_sheet("Data").unwrap();
    data.write(
        "A1",
        vec![
            vec!["Name".into(), "Qty".into(), "Price".into()],
            vec!["a".into(), 1.0.into(), 2.5.into()],
            vec!["b".into(), 3.0.into(), 4.5.into()],
            vec!["c".into(), 5.0.into(), 6.5.into()],
        ],
    )
    .unwrap();
    workbook
}

fn sheet_part(workbook: &Workbook, name: &str) -> String {
    let parts = parts_of(workbook);
    let position = workbook.sheet(name).unwrap().position() + 1;
    // The sheets are numbered in the order they were made.
    parts[&format!("xl/worksheets/sheet{position}.xml")].clone()
}

fn between(text: &str, from: &str, to: &str) -> String {
    let start = text
        .find(from)
        .unwrap_or_else(|| panic!("{from} is not in {text}"));
    let rest = &text[start..];
    let end = rest
        .find(to)
        .unwrap_or_else(|| panic!("{to} is not after {from}"))
        + to.len();
    rest[..end].to_owned()
}

type Action = fn(&mut Workbook);

#[test]
fn a_name_is_defined_changed_removed_and_renamed_in_the_order_excel_writes() {
    let cases: [(&str, Action, &str); 6] = [
        (
            "a workbook name goes before the names after it, in any case",
            |wb| {
                wb.define_name(
                    "rate",
                    "Budget!$B$16",
                    NameScope::Workbook,
                    NameOptions::default(),
                )
                .unwrap()
            },
            r#"<definedName name="rate">Budget!$B$16</definedName><definedName name="TaxRate">"#,
        ),
        (
            "a sheet's own name keeps the position of its sheet, with hidden and its comment",
            |wb| {
                wb.define_name(
                    "Local",
                    "0.2",
                    NameScope::Sheet("Ledger"),
                    NameOptions {
                        hidden: true,
                        comment: Some("a rate".to_owned()),
                    },
                )
                .unwrap()
            },
            r#"<definedName name="Local" comment="a rate" localSheetId="1" hidden="1">0.2</definedName><definedName name="_xlnm.Print_Titles""#,
        ),
        (
            "a name defined again changes in place",
            |wb| {
                wb.define_name(
                    "TaxRate",
                    "0.25",
                    NameScope::Workbook,
                    NameOptions::default(),
                )
                .unwrap()
            },
            r#"<definedName name="TaxRate">0.25</definedName>"#,
        ),
        (
            "a formula is stored as Excel stores it",
            |wb| {
                wb.define_name(
                    "Total",
                    "SUM(Budget!A:A)",
                    NameScope::Workbook,
                    NameOptions::default(),
                )
                .unwrap()
            },
            r#"<definedName name="Total">SUM(Budget!A:A)</definedName>"#,
        ),
        (
            "a removed name leaves the others",
            |wb| wb.remove_name("TaxRate", NameScope::Workbook).unwrap(),
            r#"<definedName name="_xlnm.Print_Titles" localSheetId="0">Budget!$3:$3</definedName><definedName name="Totals""#,
        ),
        (
            "a renamed name is renamed where it is used",
            |wb| {
                wb.rename_name("TaxRate", "Tax", NameScope::Workbook)
                    .unwrap()
            },
            r#"<definedName name="Tax">Budget!$B$15</definedName>"#,
        ),
    ];
    for (label, action, expected) in cases {
        let mut workbook = budget();
        action(&mut workbook);
        let book = parts_of(&workbook)["xl/workbook.xml"].clone();
        assert!(book.contains(expected), "{label}: {book}");
    }
    let mut workbook = budget();
    workbook
        .rename_name("TaxRate", "Tax", NameScope::Workbook)
        .unwrap();
    assert!(sheet_part(&workbook, "Summary").contains("<f>Tax*2</f>"));
    assert!(
        workbook
            .names()
            .iter()
            .any(|name| name.name == "Tax" && name.refers_to == "Budget!$B$15")
    );
}

#[test]
fn a_name_excel_would_not_take_is_refused_with_nothing_changed() {
    let long = "a".repeat(256);
    let cases = [
        ("A1", "reads as a cell reference"),
        ("r1c1", "reads as a cell reference"),
        ("R", "reads as a cell reference"),
        ("c", "reads as a cell reference"),
        ("1abc", "must start with a letter"),
        ("a b", "holds ' '"),
        (long.as_str(), "longer than 255"),
        ("", "is empty"),
        ("_xlnm.Print_Area", "built-in name"),
        ("Expenses", "name of a table"),
    ];
    for (name, message) in cases {
        let mut workbook = budget();
        let before = workbook.to_bytes().unwrap();
        let error = workbook
            .define_name(
                name,
                "Budget!$B$1",
                NameScope::Workbook,
                NameOptions::default(),
            )
            .unwrap_err()
            .to_string();
        assert!(error.contains(message), "{name:?}: {error}");
        assert_eq!(workbook.to_bytes().unwrap(), before, "{name:?}");
    }
    let mut workbook = budget();
    for (name, refers_to, scope, message) in [
        ("Ok", "Budget!A1+", NameScope::Workbook, "not a formula"),
        ("Ok", "Budget!A1", NameScope::Sheet("Missing"), "no sheet"),
    ] {
        let error = workbook
            .define_name(name, refers_to, scope, NameOptions::default())
            .unwrap_err()
            .to_string();
        assert!(error.contains(message), "{error}");
    }
    for ok in ["é", "a.b", "a\\b", "_x", "Rate2", &"a".repeat(255)] {
        workbook
            .define_name(ok, "0", NameScope::Workbook, NameOptions::default())
            .unwrap_or_else(|error| panic!("{ok:?}: {error}"));
    }
}

#[test]
fn a_table_is_made_with_its_part_relationship_filter_and_style() {
    let mut workbook = budget();
    workbook
        .sheet_mut("Data")
        .unwrap()
        .add_table("Sales", "A1:C4", TableOptions::default())
        .unwrap();
    let parts = parts_of(&workbook);
    assert_eq!(
        parts["xl/tables/table2.xml"],
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
            "\n",
            r#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="2" name="Sales" displayName="Sales" ref="A1:C4" totalsRowShown="0">"#,
            r#"<autoFilter ref="A1:C4"/><tableColumns count="3"><tableColumn id="1" name="Name"/><tableColumn id="2" name="Qty"/><tableColumn id="3" name="Price"/></tableColumns>"#,
            r#"<tableStyleInfo name="TableStyleMedium2" showFirstColumn="0" showLastColumn="0" showRowStripes="1" showColumnStripes="0"/></table>"#
        )
    );
    assert!(parts["xl/worksheets/_rels/sheet5.xml.rels"].contains(
        r#"Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/table" Target="../tables/table2.xml""#
    ));
    assert!(parts["[Content_Types].xml"].contains(
        r#"<Override PartName="/xl/tables/table2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml"/>"#
    ));
    assert!(
        parts["xl/worksheets/sheet5.xml"].ends_with(
            r#"<tableParts count="1"><tablePart r:id="rId1"/></tableParts></worksheet>"#
        ),
        "{}",
        parts["xl/worksheets/sheet5.xml"]
    );
    let tables = workbook.sheet("Data").unwrap().tables();
    assert_eq!(tables.len(), 1);
    assert_eq!(
        (
            tables[0].name.as_str(),
            tables[0].range.as_str(),
            tables[0].columns.len()
        ),
        ("Sales", "A1:C4", 3)
    );
}

/// A worksheet of three header cells, three rows under them, and `tail`.
fn headed_sheet(tail: &str) -> Workbook {
    let cell =
        |at: &str, text: &str| format!(r#"<c r="{at}" t="inlineStr"><is><t>{text}</t></is></c>"#);
    let number = |at: &str, value: u32| format!(r#"<c r="{at}"><v>{value}</v></c>"#);
    let mut rows = format!(
        r#"<row r="1">{}{}{}</row>"#,
        cell("A1", "Name"),
        cell("B1", "Qty"),
        cell("C1", "Price")
    );
    for row in 2..=4 {
        rows.push_str(&format!(
            r#"<row r="{row}">{}{}{}</row>"#,
            cell(&format!("A{row}"), "x"),
            number(&format!("B{row}"), row),
            number(&format!("C{row}"), row * 2)
        ));
    }
    workbook_with_sheet(&format!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData>{tail}</worksheet>"#
    ))
}

#[test]
fn a_table_that_excel_would_repair_is_refused_naming_the_cell() {
    let cases = [
        (
            "a merged cell",
            r#"<mergeCells count="1"><mergeCell ref="B3:C3"/></mergeCells>"#,
            "A1:C4",
            "merged range B3:C3",
        ),
        (
            "the sheet's own filter",
            r#"<autoFilter ref="A1:C4"/>"#,
            "A1:C4",
            "filter of the sheet",
        ),
        ("an array formula", "", "A1:C4", ""),
        ("one row", "", "A1:C1", "is one row"),
        ("a name that is a cell", "", "A1:C4", ""),
    ];
    for (label, tail, range, message) in cases {
        if message.is_empty() {
            continue;
        }
        let mut workbook = headed_sheet(tail);
        let before = workbook.to_bytes().unwrap();
        let error = workbook
            .sheet_mut("Sheet1")
            .unwrap()
            .add_table("T", range, TableOptions::default())
            .unwrap_err()
            .to_string();
        assert!(error.contains(message), "{label}: {error}");
        assert_eq!(workbook.to_bytes().unwrap(), before, "{label}");
    }
    // Headers that are not distinct text, names that are taken, tables that meet.
    let mut workbook = headed_sheet("");
    let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
    for (cell, value, message) in [
        (
            "C1",
            oxoffice_xlsx::Value::Text("QTY".to_owned()),
            "C1 repeats the column name",
        ),
        ("B1", oxoffice_xlsx::Value::Empty, "B1 is empty"),
        ("B1", oxoffice_xlsx::Value::Number(7.0), "B1 is a header"),
    ] {
        sheet.set_value(cell, value).unwrap();
        let error = sheet
            .add_table("T", "A1:C4", TableOptions::default())
            .unwrap_err()
            .to_string();
        assert!(error.contains(message), "{cell}: {error}");
        sheet.set_value("B1", "Qty").unwrap();
        sheet.set_value("C1", "Price").unwrap();
    }
    sheet
        .add_table("Sales", "A1:C4", TableOptions::default())
        .unwrap();
    for (name, range, message) in [
        ("Sales", "E1:F2", "already named"),
        ("sales", "E1:F2", "already named"),
        ("Other", "C1:C3", "overlaps the table Sales"),
        ("A1", "E1:F2", "reads as a cell reference"),
    ] {
        let error = sheet
            .add_table(name, range, TableOptions::default())
            .unwrap_err()
            .to_string();
        assert!(error.contains(message), "{name} {range}: {error}");
    }
}

/// The text of the formula of a cell, as the sheet part holds it.
fn formula_of(workbook: &Workbook, sheet: &str, cell: &str) -> String {
    workbook
        .sheet(sheet)
        .unwrap()
        .cell(cell)
        .unwrap()
        .stored_formula
        .unwrap_or_default()
}

#[test]
fn a_renamed_column_is_written_in_its_header_its_part_and_every_reference() {
    // The `Expenses` table of the budget: `F5:F16` read the column in the
    // table's own form, `D17` and `F17` the totals; Summary reads it too.
    let cases = [
        (
            "Quantity",
            "Expenses[Quantity]",
            "Expenses[[#This Row],[Quantity]]*",
        ),
        (
            "Qty (m)",
            "Expenses[Qty (m)]",
            "Expenses[[#This Row],[Qty (m)]]*",
        ),
        (
            "Qty [m]",
            "Expenses[[Qty '[m']]]",
            "Expenses[[#This Row],[Qty '[m']]]*",
        ),
        ("a,b", "Expenses[[a,b]]", "Expenses[[#This Row],[a,b]]*"),
        (
            "Qty#",
            "Expenses[[Qty'#]]",
            "Expenses[[#This Row],[Qty'#]]*",
        ),
        (
            "Qty'",
            "Expenses[[Qty'']]",
            "Expenses[[#This Row],[Qty'']]*",
        ),
    ];
    for (name, totals, row) in cases {
        let mut workbook = budget();
        workbook
            .sheet_mut("Ledger")
            .unwrap()
            .rename_table_column("Expenses", "quantity", name)
            .unwrap();
        assert_eq!(
            formula_of(&workbook, "Ledger", "D17"),
            format!("SUBTOTAL(109,{totals})"),
            "{name}"
        );
        assert!(
            formula_of(&workbook, "Ledger", "F5").starts_with(row),
            "{name}"
        );
        assert_eq!(
            workbook.sheet("Ledger").unwrap().cell("D4").unwrap().text,
            name
        );
        let parts = parts_of(&workbook);
        assert!(
            parts["xl/tables/table1.xml"].contains(&format!(
                r#"name="{}" totalsRowFunction="sum""#,
                name.replace('\'', "&apos;")
            )) || parts["xl/tables/table1.xml"]
                .contains(&format!(r#"name="{name}" totalsRowFunction="sum""#)),
            "{name}: {}",
            parts["xl/tables/table1.xml"]
        );
        assert!(
            parts["xl/tables/table1.xml"]
                .contains("<calculatedColumnFormula>Expenses[[#This Row],["),
            "{name}"
        );
        assert_eq!(
            formula_of(&workbook, "Summary", "A2"),
            "SUM(Expenses[Amount])"
        );
        assert!(
            formula_of(&workbook, "Summary", "A3").starts_with("SUM(Expenses[[#Totals],["),
            "{name}"
        );
    }
    // Refused: a name the table has, in any case; a header that is not the column's name.
    let mut workbook = budget();
    let mut ledger = workbook.sheet_mut("Ledger").unwrap();
    let error = ledger
        .rename_table_column("Expenses", "Quantity", "AMOUNT")
        .unwrap_err()
        .to_string();
    assert!(error.contains("already has a column"), "{error}");
    let error = ledger
        .rename_table_column("Expenses", "Nothing", "x")
        .unwrap_err()
        .to_string();
    assert!(error.contains("no column"), "{error}");
}

#[test]
fn a_table_is_renamed_restyled_given_a_totals_row_and_removed() {
    let mut workbook = budget();
    {
        let mut ledger = workbook.sheet_mut("Ledger").unwrap();
        ledger.rename_table("Expenses", "Costs").unwrap();
        ledger
            .set_table_style("Costs", Some("TableStyleLight1"))
            .unwrap();
        let error = ledger
            .set_table_style("Costs", Some("TableStyleNone9"))
            .unwrap_err()
            .to_string();
        assert!(error.contains("not a table style"), "{error}");
    }
    assert_eq!(formula_of(&workbook, "Summary", "A2"), "SUM(Costs[Amount])");
    assert_eq!(
        formula_of(&workbook, "Ledger", "D17"),
        "SUBTOTAL(109,Costs[Quantity])"
    );
    let table = parts_of(&workbook)["xl/tables/table1.xml"].clone();
    assert!(table.contains(r#"name="Costs" displayName="Costs""#));
    assert!(table.contains(r#"<tableStyleInfo name="TableStyleLight1""#));

    // Convert to range: the cells stay, the references read them.
    workbook
        .sheet_mut("Ledger")
        .unwrap()
        .remove_table("Costs")
        .unwrap();
    assert_eq!(
        formula_of(&workbook, "Summary", "A2"),
        "SUM(Ledger!$F$5:$F$16)"
    );
    assert_eq!(formula_of(&workbook, "Summary", "A3"), "SUM(Ledger!$D$17)");
    assert_eq!(
        formula_of(&workbook, "Ledger", "D17"),
        "SUBTOTAL(109,$D$5:$D$16)"
    );
    assert_eq!(formula_of(&workbook, "Ledger", "F5"), "D5*E5");
    assert_eq!(formula_of(&workbook, "Ledger", "F16"), "D16*E16");
    let parts = parts_of(&workbook);
    assert!(!parts.contains_key("xl/tables/table1.xml"));
    assert!(!parts["[Content_Types].xml"].contains("tables/table1.xml"));
    assert!(!parts["xl/worksheets/sheet2.xml"].contains("tableParts"));
    assert!(!parts.contains_key("xl/worksheets/_rels/sheet2.xml.rels"));
    assert!(workbook.sheet("Ledger").unwrap().tables().is_empty());

    // A totals row goes under the data and is cleared when it goes.
    {
        let mut data = workbook.sheet_mut("Data").unwrap();
        data.add_table("Sales", "A1:C4", TableOptions::default())
            .unwrap();
        data.set_totals_row("Sales", true).unwrap();
        let error = data.resize_table("Sales", "A1:C6").unwrap_err().to_string();
        assert!(error.contains("totals row"), "{error}");
    }
    let data = workbook.sheet("Data").unwrap();
    let table = &data.tables()[0];
    assert_eq!(table.range, "A1:C5");
    assert_eq!(
        table
            .columns
            .iter()
            .map(|c| c.total.clone())
            .collect::<Vec<_>>(),
        [None, None, Some("sum".to_owned())]
    );
    assert_eq!(data.cell("A5").unwrap().text, "Total");
    assert_eq!(
        data.cell("C5").unwrap().stored_formula.unwrap(),
        "SUBTOTAL(109,Sales[Price])"
    );
    workbook
        .sheet_mut("Data")
        .unwrap()
        .set_totals_row("Sales", false)
        .unwrap();
    let data = workbook.sheet("Data").unwrap();
    assert_eq!(data.tables()[0].range, "A1:C4");
    assert!(data.cell("A5").unwrap().value.is_empty());
}

#[test]
fn a_table_is_resized_keeping_its_header_and_its_calculated_columns() {
    // Grown by a row, the budget's table fills its calculated column; its
    // totals row is the table's, so it is turned off first.
    let mut workbook = budget();
    {
        let mut ledger = workbook.sheet_mut("Ledger").unwrap();
        let error = ledger
            .resize_table("Expenses", "A4:F19")
            .unwrap_err()
            .to_string();
        assert!(error.contains("totals row"), "{error}");
        ledger.set_totals_row("Expenses", false).unwrap();
        ledger.resize_table("Expenses", "A4:F17").unwrap();
    }
    let ledger = workbook.sheet("Ledger").unwrap();
    assert_eq!(ledger.tables()[0].range, "A4:F17");
    assert_eq!(
        formula_of(&workbook, "Ledger", "F17"),
        "Expenses[[#This Row],[Quantity]]*Expenses[[#This Row],[Unit price]]"
    );
    // Columns added take their header text, or ColumnN; the cells that leave keep their content.
    let mut workbook = budget();
    {
        let mut data = workbook.sheet_mut("Data").unwrap();
        data.add_table("Sales", "A1:C3", TableOptions::default())
            .unwrap();
        data.resize_table("Sales", "A1:D4").unwrap();
    }
    let data = workbook.sheet("Data").unwrap();
    let names: Vec<String> = data.tables()[0]
        .columns
        .iter()
        .map(|c| c.name.clone())
        .collect();
    assert_eq!(
        (data.tables()[0].range.as_str(), names),
        (
            "A1:D4",
            vec![
                "Name".to_owned(),
                "Qty".into(),
                "Price".into(),
                "Column1".into()
            ]
        )
    );
    assert_eq!(data.cell("D1").unwrap().text, "Column1");
    {
        let mut data = workbook.sheet_mut("Data").unwrap();
        data.resize_table("Sales", "A1:B3").unwrap();
        let error = data.resize_table("Sales", "B1:B3").unwrap_err().to_string();
        assert!(error.contains("top-left cell"), "{error}");
    }
    let data = workbook.sheet("Data").unwrap();
    assert_eq!(data.tables()[0].range, "A1:B3");
    assert_eq!(data.cell("C1").unwrap().text, "Price");
    assert_eq!(data.cell("C4").unwrap().text, "6.5");
}

#[test]
fn a_table_resized_writes_its_calculated_column_as_the_file_has_it_whatever_sheet_it_names() {
    // The file's formula names a sheet that is gone and another workbook's:
    // written into the rows the table gains, it is not checked.
    let calculated = "Expenses[[#This Row],[Quantity]]*Expenses[[#This Row],[Unit price]]";
    let kept = "Gone!$A$1*'[1]Q1 data'!$B$2*Expenses[[#This Row],[Quantity]]";
    let mut workbook = crate::support::edited(
        "excel/budget.xlsx",
        "xl/tables/table1.xml",
        &[(calculated, kept)],
    );
    let mut ledger = workbook.sheet_mut("Ledger").unwrap();
    ledger.set_totals_row("Expenses", false).unwrap();
    ledger.resize_table("Expenses", "A4:F17").unwrap();
    assert_eq!(formula_of(&workbook, "Ledger", "F17"), kept);
}

#[test]
fn a_rule_or_a_threshold_naming_a_sheet_the_workbook_lacks_is_refused() {
    let mut workbook = Workbook::new();
    let bold = crate::support::patch(|style| style.bold = Some(true));
    let scale = |first: &str, second: &str| Rule::ColorScale {
        colors: vec!["F8696B".to_owned(), "63BE7B".to_owned()],
        threshold_type: "formula".to_owned(),
        thresholds: vec![first.to_owned(), second.to_owned()],
    };
    let bar = Rule::DataBar {
        color: "638EC6".to_owned(),
        threshold_type: "formula".to_owned(),
        thresholds: vec!["=Sheet1!$A$1".to_owned(), "=Nope!$A$2".to_owned()],
    };
    let expression = Rule::Expression {
        formula: "Nope!$A$1>0".to_owned(),
    };
    let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
    let error = sheet
        .set_validation("B2:B5", rule(ValidationKind::List, "=Nope!$A$1:$A$3", None))
        .unwrap_err()
        .to_string();
    assert!(error.contains("Nope"), "{error}");
    for (rule, style) in [
        (expression, bold.clone()),
        (scale("=Nope!$A$1", "=Nope!$A$2"), StylePatch::default()),
        (bar, StylePatch::default()),
    ] {
        let error = sheet
            .add_conditional_format("F1:F5", rule.clone(), style)
            .unwrap_err()
            .to_string();
        assert!(error.contains("Nope"), "{rule:?}: {error}");
    }
    // On sheets that are there, the same rules are written.
    sheet
        .set_validation(
            "B2:B5",
            rule(ValidationKind::List, "=Sheet1!$A$1:$A$3", None),
        )
        .unwrap();
    sheet
        .add_conditional_format(
            "F1:F5",
            scale("=Sheet1!$A$1", "=Sheet1!$A$2"),
            StylePatch::default(),
        )
        .unwrap();
    let sheet = workbook.sheet("Sheet1").unwrap();
    assert_eq!(
        (sheet.validations().len(), sheet.conditional_formats().len()),
        (1, 1)
    );
}

fn rule(kind: ValidationKind, value1: &str, value2: Option<&str>) -> Validation {
    Validation {
        kind,
        value1: value1.to_owned(),
        value2: value2.map(str::to_owned),
        ..Validation::default()
    }
}

#[test]
fn a_validation_is_written_read_replaced_and_removed() {
    let cases: [(&str, &str, Validation, &str); 7] = [
        (
            "whole between",
            "B2:B10",
            rule(ValidationKind::Whole, "0", Some("500")),
            r#"<dataValidation type="whole" allowBlank="1" showInputMessage="1" showErrorMessage="1" sqref="B2:B10"><formula1>0</formula1><formula2>500</formula2></dataValidation>"#,
        ),
        (
            "decimal with an operator",
            "C2",
            Validation {
                operator: Operator::GreaterThanOrEqual,
                ..rule(ValidationKind::Decimal, "0.5", None)
            },
            r#"<dataValidation type="decimal" operator="greaterThanOrEqual" allowBlank="1" showInputMessage="1" showErrorMessage="1" sqref="C2"><formula1>0.5</formula1></dataValidation>"#,
        ),
        (
            "an inline list",
            "B2:B4 B8:B10",
            rule(ValidationKind::List, "a,b,c", None),
            r#"<dataValidation type="list" allowBlank="1" showInputMessage="1" showErrorMessage="1" sqref="B2:B4 B8:B10"><formula1>&quot;a,b,c&quot;</formula1></dataValidation>"#,
        ),
        (
            "a list from cells, without its arrow",
            "D2",
            Validation {
                show_dropdown: false,
                ..rule(ValidationKind::List, "=$A$1:$A$5", None)
            },
            r#"<dataValidation type="list" allowBlank="1" showDropDown="1" showInputMessage="1" showErrorMessage="1" sqref="D2"><formula1>$A$1:$A$5</formula1></dataValidation>"#,
        ),
        (
            "dates are serials, a formula stays a formula",
            "E2",
            rule(ValidationKind::Date, "2026-01-01", Some("=TODAY()")),
            r#"<dataValidation type="date" allowBlank="1" showInputMessage="1" showErrorMessage="1" sqref="E2"><formula1>46023</formula1><formula2>TODAY()</formula2></dataValidation>"#,
        ),
        (
            "a custom formula with messages and a warning",
            "F2",
            Validation {
                error_style: ErrorStyle::Warning,
                error_title: Some("Careful".to_owned()),
                error_message: Some("Numbers only".to_owned()),
                input_title: Some("Hint".to_owned()),
                input_message: Some("Type a number".to_owned()),
                allow_blank: false,
                ..rule(ValidationKind::Custom, "=ISNUMBER(F2)", None)
            },
            r#"<dataValidation type="custom" errorStyle="warning" showInputMessage="1" showErrorMessage="1" errorTitle="Careful" error="Numbers only" promptTitle="Hint" prompt="Type a number" sqref="F2"><formula1>ISNUMBER(F2)</formula1></dataValidation>"#,
        ),
        (
            "a text length",
            "G2:G9",
            Validation {
                operator: Operator::LessThanOrEqual,
                ..rule(ValidationKind::TextLength, "10", None)
            },
            r#"<dataValidation type="textLength" operator="lessThanOrEqual" allowBlank="1" showInputMessage="1" showErrorMessage="1" sqref="G2:G9"><formula1>10</formula1></dataValidation>"#,
        ),
    ];
    for (label, range, validation, expected) in cases {
        let mut workbook = budget();
        let mut sheet = workbook.sheet_mut("Data").unwrap();
        sheet.set_validation(range, validation.clone()).unwrap();
        let xml = sheet_part(&workbook, "Data");
        assert!(
            xml.contains(&format!(
                "<dataValidations count=\"1\">{expected}</dataValidations>"
            )),
            "{label}: {}",
            between(&xml, "</sheetData>", "</dataValidations>")
        );
        let read = workbook.sheet("Data").unwrap().validations();
        assert_eq!(read.len(), 1, "{label}");
        let mut written = validation;
        written.range = range.to_owned();
        if label.starts_with("dates") {
            // A date reads back as the serial it is stored as.
            written.value1 = "46023".to_owned();
        }
        assert_eq!(read[0], written, "{label}");
    }
    // A rule on exactly the range of one replaces it; a part of its range is refused.
    let mut workbook = budget();
    let mut sheet = workbook.sheet_mut("Data").unwrap();
    sheet
        .set_validation("B2:B10", rule(ValidationKind::Whole, "0", Some("5")))
        .unwrap();
    sheet
        .set_validation("B2:B10", rule(ValidationKind::Whole, "1", Some("9")))
        .unwrap();
    sheet
        .set_validation("D2", rule(ValidationKind::Whole, "1", Some("9")))
        .unwrap();
    assert_eq!(sheet.validations().len(), 2);
    assert_eq!(sheet.validations()[0].value1, "1");
    let error = sheet
        .set_validation("A1:C3", rule(ValidationKind::Whole, "1", Some("9")))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("shares cells with the validation of B2:B10"),
        "{error}"
    );
    let error = sheet.remove_validation("B5").unwrap_err().to_string();
    assert!(
        error.contains("part of the validation of B2:B10"),
        "{error}"
    );
    sheet.remove_validation("B2:B10").unwrap();
    sheet.remove_validation("D2").unwrap();
    assert!(!sheet_part(&workbook, "Data").contains("dataValidation"));
}

#[test]
fn a_validation_excel_would_repair_is_refused() {
    let long_list = "x,".repeat(128);
    let cases = [
        (
            "a list over 255 characters",
            rule(ValidationKind::List, &long_list, None),
            "at most 255 characters",
        ),
        (
            "a title over 32",
            Validation {
                error_title: Some("t".repeat(33)),
                ..rule(ValidationKind::Whole, "1", Some("2"))
            },
            "at most 32",
        ),
        (
            "a message over 255",
            Validation {
                input_message: Some("m".repeat(256)),
                ..rule(ValidationKind::Whole, "1", Some("2"))
            },
            "at most 255",
        ),
        (
            "a decimal for a whole number",
            rule(ValidationKind::Whole, "1.5", Some("2")),
            "whole number",
        ),
        (
            "a missing bound",
            rule(ValidationKind::Whole, "1", None),
            "needs two bounds",
        ),
        (
            "a formula Excel would not read",
            rule(ValidationKind::Custom, "=ISNUMBER(", None),
            "not a formula",
        ),
        (
            "a date that is not one",
            rule(ValidationKind::Date, "tomorrow", Some("=TODAY()")),
            "write a date",
        ),
    ];
    for (label, validation, message) in cases {
        let mut workbook = budget();
        let before = workbook.to_bytes().unwrap();
        let error = workbook
            .sheet_mut("Data")
            .unwrap()
            .set_validation("B2:B10", validation)
            .unwrap_err()
            .to_string();
        assert!(error.contains(message), "{label}: {error}");
        assert_eq!(workbook.to_bytes().unwrap(), before, "{label}");
    }
}

fn style(patch: impl FnOnce(&mut StylePatch)) -> StylePatch {
    let mut style = StylePatch::default();
    patch(&mut style);
    style
}

#[test]
fn a_conditional_format_is_written_with_its_rule_priority_and_format() {
    let red = style(|s| {
        s.bold = Some(true);
        s.font_color = Some("9C0006".to_owned());
        s.fill = Some("FFC7CE".to_owned());
    });
    let cases: [(&str, &str, Rule, StylePatch, &str); 18] = [
        (
            "a value against a bound",
            "B2:B10",
            Rule::CellIs {
                operator: Operator::LessThan,
                value1: "0".to_owned(),
                value2: None,
            },
            red.clone(),
            r#"<cfRule type="cellIs" dxfId="4" priority="4" operator="lessThan"><formula>0</formula></cfRule>"#,
        ),
        (
            "between two bounds",
            "B2:B10",
            Rule::CellIs {
                operator: Operator::Between,
                value1: "1".to_owned(),
                value2: Some("$A$1".to_owned()),
            },
            red.clone(),
            r#"<cfRule type="cellIs" dxfId="4" priority="4" operator="between"><formula>1</formula><formula>$A$1</formula></cfRule>"#,
        ),
        (
            // Read back as written, side by side with its colour: a rule rebuilt from what is read is the same.
            "a bottom border with its colour",
            "B2:B10",
            Rule::CellIs {
                operator: Operator::LessThan,
                value1: "0".to_owned(),
                value2: None,
            },
            style(|s| {
                s.bold = Some(true);
                s.border_bottom = Some("thin".to_owned());
                s.border_bottom_color = Some("C00000".to_owned());
            }),
            r#"<cfRule type="cellIs" dxfId="4" priority="4" operator="lessThan"><formula>0</formula></cfRule>"#,
        ),
        (
            "a formula relative to the first cell",
            "B2:B10",
            Rule::Expression {
                formula: "$A2>5".to_owned(),
            },
            red.clone(),
            r#"<cfRule type="expression" dxfId="4" priority="4"><formula>$A2&gt;5</formula></cfRule>"#,
        ),
        (
            "a text it holds",
            "B2:B10",
            Rule::Text {
                matching: TextMatch::Contains,
                text: "ab\"c".to_owned(),
            },
            red.clone(),
            r#"<cfRule type="containsText" dxfId="4" priority="4" operator="containsText" text="ab&quot;c"><formula>NOT(ISERROR(SEARCH(&quot;ab&quot;&quot;c&quot;,B2)))</formula></cfRule>"#,
        ),
        (
            // Two areas, the first one lower: the formula is written for the
            // top-left of both together, as Excel reads it.
            "a text over two areas, the first one lower",
            "B5:B6 D1:D2",
            Rule::Text {
                matching: TextMatch::Contains,
                text: "x".to_owned(),
            },
            red.clone(),
            r#"<cfRule type="containsText" dxfId="4" priority="4" operator="containsText" text="x"><formula>NOT(ISERROR(SEARCH(&quot;x&quot;,B1)))</formula></cfRule>"#,
        ),
        (
            "a text it begins with",
            "C3:C9",
            Rule::Text {
                matching: TextMatch::BeginsWith,
                text: "x".to_owned(),
            },
            red.clone(),
            r#"<cfRule type="beginsWith" dxfId="4" priority="4" operator="beginsWith" text="x"><formula>LEFT(C3,LEN(&quot;x&quot;))=&quot;x&quot;</formula></cfRule>"#,
        ),
        (
            "duplicates",
            "B2:B10",
            Rule::Duplicates,
            red.clone(),
            r#"<cfRule type="duplicateValues" dxfId="4" priority="4"/>"#,
        ),
        (
            "the bottom ten percent",
            "B2:B10",
            Rule::Top {
                rank: 10,
                percent: true,
                bottom: true,
            },
            red.clone(),
            r#"<cfRule type="top10" dxfId="4" priority="4" percent="1" bottom="1" rank="10"/>"#,
        ),
        (
            "below the average",
            "B2:B10",
            Rule::Average {
                below: true,
                equal: false,
            },
            red,
            r#"<cfRule type="aboveAverage" dxfId="4" priority="4" aboveAverage="0"/>"#,
        ),
        (
            "a two colour scale takes no format",
            "B2:B10",
            Rule::ColorScale {
                colors: vec!["F8696B".to_owned(), "63BE7B".to_owned()],
                threshold_type: "percent".to_owned(),
                thresholds: Vec::new(),
            },
            StylePatch::default(),
            r#"<cfRule type="colorScale" priority="4"><colorScale><cfvo type="min"/><cfvo type="max"/><color rgb="FFF8696B"/><color rgb="FF63BE7B"/></colorScale></cfRule>"#,
        ),
        (
            "a three colour scale anchored on numbers",
            "B2:B10",
            Rule::ColorScale {
                colors: vec![
                    "63BE7B".to_owned(),
                    "FFFFFF".to_owned(),
                    "F8696B".to_owned(),
                ],
                threshold_type: "num".to_owned(),
                thresholds: vec!["-3".to_owned(), "0".to_owned(), "3".to_owned()],
            },
            StylePatch::default(),
            r#"<colorScale><cfvo type="num" val="-3"/><cfvo type="num" val="0"/><cfvo type="num" val="3"/><color rgb="FF63BE7B"/>"#,
        ),
        (
            "a colour scale white at 0 between the lowest and highest values",
            "B2:B10",
            Rule::ColorScale {
                colors: vec![
                    "63BE7B".to_owned(),
                    "FFFFFF".to_owned(),
                    "F8696B".to_owned(),
                ],
                threshold_type: "num".to_owned(),
                thresholds: vec!["min".to_owned(), "0".to_owned(), "max".to_owned()],
            },
            StylePatch::default(),
            r#"<colorScale><cfvo type="min"/><cfvo type="num" val="0"/><cfvo type="max"/>"#,
        ),
        (
            "a data bar from 0 to 1",
            "B2:B10",
            Rule::DataBar {
                color: "8EA9DB".to_owned(),
                threshold_type: "num".to_owned(),
                thresholds: vec!["0".to_owned(), "1".to_owned()],
            },
            StylePatch::default(),
            r#"<dataBar><cfvo type="num" val="0"/><cfvo type="num" val="1"/><color rgb="FF8EA9DB"/></dataBar>"#,
        ),
        (
            "a data bar from 0 to the highest value",
            "B2:B10",
            Rule::DataBar {
                color: "8EA9DB".to_owned(),
                threshold_type: "num".to_owned(),
                thresholds: vec!["0".to_owned(), "max".to_owned()],
            },
            StylePatch::default(),
            r#"<dataBar><cfvo type="num" val="0"/><cfvo type="max"/><color rgb="FF8EA9DB"/></dataBar>"#,
        ),
        (
            "a data bar from a formula to a cell Excel writes under num",
            "B2:B10",
            Rule::DataBar {
                color: "8EA9DB".to_owned(),
                threshold_type: "formula".to_owned(),
                thresholds: vec!["MIN($B$2:$B$10)/2".to_owned(), "max".to_owned()],
            },
            StylePatch::default(),
            r#"<dataBar><cfvo type="formula" val="MIN($B$2:$B$10)/2"/><cfvo type="max"/>"#,
        ),
        (
            "a colour scale whose middle is the value of a cell",
            "B2:B10",
            Rule::ColorScale {
                colors: vec![
                    "63BE7B".to_owned(),
                    "FFFFFF".to_owned(),
                    "F8696B".to_owned(),
                ],
                threshold_type: "num".to_owned(),
                thresholds: vec!["min".to_owned(), "=$C$1".to_owned(), "max".to_owned()],
            },
            StylePatch::default(),
            r#"<colorScale><cfvo type="min"/><cfvo type="num" val="$C$1"/><cfvo type="max"/>"#,
        ),
        (
            "a data bar with Excel's default anchors",
            "B2:B10",
            Rule::DataBar {
                color: "8EA9DB".to_owned(),
                threshold_type: "percent".to_owned(),
                thresholds: Vec::new(),
            },
            StylePatch::default(),
            r#"<dataBar><cfvo type="min"/><cfvo type="max"/><color rgb="FF8EA9DB"/></dataBar>"#,
        ),
    ];
    for (label, range, rule, style, expected) in cases {
        let mut workbook = budget();
        workbook
            .sheet_mut("Budget")
            .unwrap()
            .add_conditional_format(range, rule.clone(), style.clone())
            .unwrap();
        let xml = sheet_part(&workbook, "Budget");
        assert!(
            xml.contains(expected),
            "{label}: {}",
            between(&xml, "</mergeCells>", "<dataValidations")
        );
        let read = workbook.sheet("Budget").unwrap().conditional_formats();
        let added = read.last().unwrap();
        assert_eq!(
            (added.range.as_str(), &added.rule),
            (range, &rule),
            "{label}"
        );
        assert_eq!(added.priority, 4, "{label}");
        assert_eq!(added.style, style, "{label}");
    }
    // The format is a dxf, reused when identical; rules over one range share its element.
    let mut workbook = budget();
    let mut sheet = workbook.sheet_mut("Budget").unwrap();
    let flag = style(|s| s.italic = Some(true));
    for kind in [Rule::Duplicates, Rule::Unique] {
        sheet
            .add_conditional_format("K2:K9", kind, flag.clone())
            .unwrap();
    }
    let xml = sheet_part(&workbook, "Budget");
    assert_eq!(xml.matches(r#"sqref="K2:K9""#).count(), 1);
    assert_eq!(
        between(
            &xml,
            r#"<conditionalFormatting sqref="K2:K9">"#,
            "</conditionalFormatting>"
        ),
        r#"<conditionalFormatting sqref="K2:K9"><cfRule type="duplicateValues" dxfId="4" priority="4"/><cfRule type="uniqueValues" dxfId="4" priority="5"/></conditionalFormatting>"#
    );
    let styles = parts_of(&workbook)["xl/styles.xml"].clone();
    assert!(
        styles.contains(r#"<dxfs count="5">"#)
            && styles.contains("<dxf><font><i/></font></dxf></dxfs>")
    );
    // A rule is removed by its range and priority; its format stays.
    let mut sheet = workbook.sheet_mut("Budget").unwrap();
    sheet.remove_conditional_format("K2:K9", Some(4)).unwrap();
    assert_eq!(sheet.conditional_formats().len(), 4);
    sheet.remove_conditional_format("K2:K9", None).unwrap();
    assert!(!sheet_part(&workbook, "Budget").contains("K2:K9"));
    let error = workbook
        .sheet_mut("Budget")
        .unwrap()
        .remove_conditional_format("K2:K9", None)
        .unwrap_err()
        .to_string();
    assert!(error.contains("no conditional format"), "{error}");
}

#[test]
fn a_conditional_format_excel_would_repair_is_refused_with_nothing_changed() {
    let bold = style(|s| s.bold = Some(true));
    let cases = [
        (
            "a font name",
            Rule::Duplicates,
            style(|s| s.font_name = Some("Arial".to_owned())),
            "not the font",
        ),
        (
            "a style on a colour scale",
            Rule::ColorScale {
                colors: vec!["FF0000".to_owned(), "00FF00".to_owned()],
                threshold_type: "percent".to_owned(),
                thresholds: Vec::new(),
            },
            bold.clone(),
            "take no style",
        ),
        (
            "one colour",
            Rule::ColorScale {
                colors: vec!["FF0000".to_owned()],
                threshold_type: "percent".to_owned(),
                thresholds: Vec::new(),
            },
            StylePatch::default(),
            "two or three colours",
        ),
        (
            "two thresholds for three colours",
            Rule::ColorScale {
                colors: vec![
                    "FF0000".to_owned(),
                    "FFFFFF".to_owned(),
                    "00FF00".to_owned(),
                ],
                threshold_type: "num".to_owned(),
                thresholds: vec!["0".to_owned(), "1".to_owned()],
            },
            StylePatch::default(),
            "takes 3 thresholds, not 2",
        ),
        (
            "a threshold type with no thresholds",
            Rule::DataBar {
                color: "FF0000".to_owned(),
                threshold_type: "num".to_owned(),
                thresholds: Vec::new(),
            },
            StylePatch::default(),
            "needs 2 thresholds",
        ),
        (
            "max before the last threshold",
            Rule::DataBar {
                color: "FF0000".to_owned(),
                threshold_type: "num".to_owned(),
                thresholds: vec!["max".to_owned(), "1".to_owned()],
            },
            StylePatch::default(),
            "max is the last threshold",
        ),
        (
            "a number threshold that is text",
            Rule::DataBar {
                color: "FF0000".to_owned(),
                threshold_type: "num".to_owned(),
                thresholds: vec!["0".to_owned(), "one".to_owned()],
            },
            StylePatch::default(),
            "a num threshold is a finite number",
        ),
        (
            "a number threshold that is not finite",
            Rule::DataBar {
                color: "FF0000".to_owned(),
                threshold_type: "num".to_owned(),
                thresholds: vec!["NaN".to_owned(), "1e400".to_owned()],
            },
            StylePatch::default(),
            "a num threshold is a finite number",
        ),
        (
            "an empty formula threshold",
            Rule::DataBar {
                color: "FF0000".to_owned(),
                threshold_type: "formula".to_owned(),
                thresholds: vec!["=".to_owned(), "max".to_owned()],
            },
            StylePatch::default(),
            "needs a formula",
        ),
        (
            "a formula threshold Excel would not read",
            Rule::ColorScale {
                colors: vec!["FF0000".to_owned(), "00FF00".to_owned()],
                threshold_type: "formula".to_owned(),
                thresholds: vec!["=SUM(".to_owned(), "max".to_owned()],
            },
            StylePatch::default(),
            "is not a formula Excel reads",
        ),
        (
            "a formula Excel would not read",
            Rule::Expression {
                formula: "=A1+".to_owned(),
            },
            bold.clone(),
            "not a formula",
        ),
        (
            "a rank of zero",
            Rule::Top {
                rank: 0,
                percent: false,
                bottom: false,
            },
            bold.clone(),
            "rank is from 1",
        ),
        (
            "one bound for between",
            Rule::CellIs {
                operator: Operator::Between,
                value1: "1".to_owned(),
                value2: None,
            },
            bold.clone(),
            "needs two values",
        ),
        (
            "a rule read only",
            Rule::Other {
                kind: "iconSet".to_owned(),
            },
            bold,
            "read, not written",
        ),
    ];
    for (label, rule, style, message) in cases {
        let mut workbook = budget();
        let before = workbook.to_bytes().unwrap();
        let error = workbook
            .sheet_mut("Budget")
            .unwrap()
            .add_conditional_format("B2:B10", rule, style)
            .unwrap_err()
            .to_string();
        assert!(error.contains(message), "{label}: {error}");
        assert_eq!(workbook.to_bytes().unwrap(), before, "{label}");
    }
}

#[test]
fn stop_if_true_is_written_after_the_priority_and_refused_where_excel_greys_it_out() {
    let bold = style(|s| s.bold = Some(true));
    let mut workbook = budget();
    let mut sheet = workbook.sheet_mut("Budget").unwrap();
    let stop = ConditionalFormatOptions { stop_if_true: true };
    sheet
        .add_conditional_format_with("B2:B10", Rule::Duplicates, bold.clone(), stop)
        .unwrap();
    sheet
        .add_conditional_format("B2:B10", Rule::Unique, bold.clone())
        .unwrap();
    // Read back: the first stops the next, the second is as before.
    let formats = sheet.conditional_formats();
    let [.., stopping, plain] = formats.as_slice() else {
        panic!("{formats:?}")
    };
    assert_eq!((stopping.stop_if_true, plain.stop_if_true), (true, false));
    // As Excel writes it, right after the priority, and only for the rule that asks.
    let text = sheet_part(&workbook, "Budget");
    let at = text.find(r#"stopIfTrue="1""#).expect("a stopping rule");
    assert!(text[..at].ends_with(&format!(r#"priority="{}" "#, stopping.priority)));
    assert_eq!(text.matches("stopIfTrue").count(), 1, "{text}");

    for (label, rule) in [
        (
            "a colour scale",
            Rule::ColorScale {
                colors: vec!["FF0000".to_owned(), "00FF00".to_owned()],
                threshold_type: "percent".to_owned(),
                thresholds: Vec::new(),
            },
        ),
        (
            "a data bar",
            Rule::DataBar {
                color: "638EC6".to_owned(),
                threshold_type: "percent".to_owned(),
                thresholds: Vec::new(),
            },
        ),
        (
            "an icon set",
            Rule::IconSet {
                icons: "3Arrows".to_owned(),
                threshold_type: "percent".to_owned(),
                thresholds: Vec::new(),
                reverse: false,
                show_value: true,
            },
        ),
    ] {
        let mut workbook = budget();
        let before = workbook.to_bytes().unwrap();
        let error = workbook
            .sheet_mut("Budget")
            .unwrap()
            .add_conditional_format_with("B2:B10", rule, StylePatch::default(), stop)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("cannot stop the rules after them"),
            "{label}: {error}"
        );
        assert_eq!(workbook.to_bytes().unwrap(), before, "{label}");
    }
}

#[test]
fn the_objects_of_every_corpus_workbook_read_as_their_parts_hold_them() {
    let count = |text: &str, tag: &str| {
        text.matches(&format!("<{tag} ")).count() + text.matches(&format!("<{tag}>")).count()
    };
    let mut tables = 0;
    for file in corpus_workbooks() {
        let Ok(workbook) = Workbook::from_bytes(&file.bytes()) else {
            continue;
        };
        let parts = parts_of(&workbook);
        let book = &parts["xl/workbook.xml"];
        assert_eq!(
            workbook.names().len(),
            count(book, "definedName"),
            "{}",
            file.path
        );
        for sheet in workbook.sheets() {
            if sheet.kind() != oxoffice_xlsx::SheetKind::Worksheet {
                continue;
            }
            let xml = sheet_part(&workbook, sheet.name());
            let validations = count(&xml, "dataValidation");
            assert_eq!(sheet.validations().len(), validations, "{}", file.path);
            assert_eq!(
                sheet.conditional_formats().len(),
                count(&xml, "cfRule"),
                "{} {}",
                file.path,
                sheet.name()
            );
            tables += sheet.tables().len();
        }
        let table_parts = parts
            .keys()
            .filter(|name| name.starts_with("xl/tables/table"))
            .count();
        let read: usize = workbook.sheets().map(|sheet| sheet.tables().len()).sum();
        assert_eq!(read, table_parts, "{}", file.path);
    }
    assert!(tables >= 1);
}

#[test]
fn the_same_edits_give_the_same_bytes() {
    let make = || {
        let mut workbook = budget();
        workbook
            .define_name(
                "Rate",
                "Budget!$B$16",
                NameScope::Workbook,
                NameOptions::default(),
            )
            .unwrap();
        let mut data = workbook.sheet_mut("Data").unwrap();
        data.add_table("Sales", "A1:C4", TableOptions::default())
            .unwrap();
        data.set_validation("E2:E9", rule(ValidationKind::List, "a,b", None))
            .unwrap();
        data.add_conditional_format("B2:B4", Rule::Unique, style(|s| s.bold = Some(true)))
            .unwrap();
        workbook.to_bytes().unwrap()
    };
    assert_eq!(make(), make());
}

#[test]
fn a_table_refused_leaves_the_workbook_as_it_was() {
    // The totals row of a new table is checked before anything is written.
    let mut workbook = budget();
    workbook
        .sheet_mut("Data")
        .unwrap()
        .set_value("A5", "x")
        .unwrap();
    let before = workbook.to_bytes().unwrap();
    let mut data = workbook.sheet_mut("Data").unwrap();
    let options = TableOptions {
        totals_row: true,
        ..TableOptions::default()
    };
    let error = data
        .add_table("T", "A1:C4", options)
        .unwrap_err()
        .to_string();
    assert!(error.contains("A5 is not empty"), "{error}");
    assert!(data.tables().is_empty());
    assert_eq!(workbook.to_bytes().unwrap(), before);
    let error = workbook
        .sheet_mut("Data")
        .unwrap()
        .add_table(
            "T",
            "A1:C4",
            TableOptions {
                style: Some("Nope".to_owned()),
                ..TableOptions::default()
            },
        )
        .unwrap_err()
        .to_string();
    assert!(error.contains("not a table style"), "{error}");
    assert_eq!(workbook.to_bytes().unwrap(), before);
}

#[test]
fn the_rules_of_a_table_edit_each_refuse_or_rewrite() {
    let mut workbook = budget();
    {
        let mut data = workbook.sheet_mut("Data").unwrap();
        data.add_table("Sales", "A1:C4", TableOptions::default())
            .unwrap();
    }
    workbook
        .sheet_mut("Summary")
        .unwrap()
        .set_formula(
            "A9",
            "SUM(Sales[Price])+SUM(Sales[Qty])",
            FormulaOptions::default(),
        )
        .unwrap();
    // A table is edited from its own sheet.
    let error = workbook
        .sheet_mut("Ledger")
        .unwrap()
        .rename_table("Sales", "Other")
        .unwrap_err()
        .to_string();
    assert!(error.contains("is on sheet \"Data\""), "{error}");
    // A style that is not Excel's, or the workbook's, is refused.
    let error = workbook
        .sheet_mut("Data")
        .unwrap()
        .set_table_style("Sales", Some("TableStyleMedium99"))
        .unwrap_err()
        .to_string();
    assert!(error.contains("not a table style"), "{error}");
    // The row under the table must be free.
    workbook
        .sheet_mut("Data")
        .unwrap()
        .set_value("B5", 1.0)
        .unwrap();
    let error = workbook
        .sheet_mut("Data")
        .unwrap()
        .set_totals_row("Sales", true)
        .unwrap_err()
        .to_string();
    assert!(error.contains("B5 is not empty"), "{error}");
    workbook
        .sheet_mut("Data")
        .unwrap()
        .clear("B5", oxoffice_xlsx::Clear::All)
        .unwrap();
    // A last column of numbers totals with a sum, a column of texts with a count.
    workbook
        .sheet_mut("Data")
        .unwrap()
        .set_totals_row("Sales", true)
        .unwrap();
    assert_eq!(
        workbook.sheet("Data").unwrap().tables()[0].columns[2]
            .total
            .as_deref(),
        Some("sum")
    );
    workbook
        .sheet_mut("Data")
        .unwrap()
        .set_totals_row("Sales", false)
        .unwrap();
    {
        let mut data = workbook.sheet_mut("Data").unwrap();
        data.set_value("C2", "t").unwrap();
        data.set_totals_row("Sales", true).unwrap();
    }
    let data = workbook.sheet("Data").unwrap();
    assert_eq!(data.tables()[0].columns[2].total.as_deref(), Some("count"));
    assert_eq!(
        data.cell("C5").unwrap().stored_formula.unwrap(),
        "SUBTOTAL(103,Sales[Price])"
    );
    workbook
        .sheet_mut("Data")
        .unwrap()
        .set_totals_row("Sales", false)
        .unwrap();
    // A column the table loses is lost to the formulas that name it.
    workbook
        .sheet_mut("Data")
        .unwrap()
        .resize_table("Sales", "A1:B4")
        .unwrap();
    assert_eq!(
        formula_of(&workbook, "Summary", "A9"),
        "SUM(#REF!)+SUM(Sales[Qty])"
    );
}

#[test]
fn a_name_defined_again_keeps_what_the_library_does_not_model() {
    let mut workbook = crate::support::edited(
        "excel/budget.xlsx",
        "xl/workbook.xml",
        &[(
            r#"<definedName name="TaxRate">"#,
            r#"<definedName name="TaxRate" description="the tax" xr:x="1">"#,
        )],
    );
    workbook
        .define_name(
            "TaxRate",
            "0.3",
            NameScope::Workbook,
            NameOptions::default(),
        )
        .unwrap();
    let book = parts_of(&workbook)["xl/workbook.xml"].clone();
    assert!(
        book.contains(
            r#"<definedName name="TaxRate" description="the tax" xr:x="1">0.3</definedName>"#
        ),
        "{book}"
    );
}

#[test]
fn a_new_priority_counts_the_rules_of_the_extension_list_and_a_format_adds_no_cell_format() {
    let sheet = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/><extLst><ext uri="{78C0D931-6437-407d-A8EE-F0AAD7539E65}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:conditionalFormattings><x14:conditionalFormatting><x14:cfRule type="dataBar" priority="7" id="{A}"/></x14:conditionalFormatting></x14:conditionalFormattings></ext></extLst></worksheet>"#;
    let mut workbook = workbook_with_sheet(sheet);
    workbook
        .sheet_mut("Sheet1")
        .unwrap()
        .add_conditional_format(
            "A1:A3",
            Rule::Unique,
            style(|s| s.number_format = Some("0.000%".to_owned())),
        )
        .unwrap();
    assert_eq!(
        workbook.sheet("Sheet1").unwrap().conditional_formats()[0].priority,
        8
    );
    let styles = parts_of(&workbook)["xl/styles.xml"].clone();
    assert!(
        styles.contains(r#"<dxf><numFmt numFmtId="164" formatCode="0.000%"/></dxf>"#),
        "{styles}"
    );
    assert!(!styles.contains("<numFmts"), "{styles}");
}

#[test]
fn defined_names_are_listed_in_the_order_excel_wrote_them() {
    // Rows of answers-724/k7/q39: case and accents ignored, a sheet's own name before the workbook's.
    let mut workbook =
        Workbook::with_sheet_names(&["Sheet1".to_owned(), "Sheet2".to_owned()]).unwrap();
    for (name, scope) in [
        ("zeta", NameScope::Workbook),
        ("Rate", NameScope::Workbook),
        ("Rate", NameScope::Sheet("Sheet2")),
        ("\u{e9}", NameScope::Workbook),
        ("Formula", NameScope::Workbook),
        ("Rate", NameScope::Sheet("Sheet1")),
        ("a\\b", NameScope::Workbook),
        ("Constant", NameScope::Workbook),
        ("_x", NameScope::Workbook),
        ("a.b", NameScope::Workbook),
        ("Alias", NameScope::Workbook),
    ] {
        workbook
            .define_name(name, "0", scope, NameOptions::default())
            .unwrap();
    }
    let order: Vec<String> = workbook
        .names()
        .iter()
        .map(|n| {
            format!(
                "{}{}",
                n.name,
                n.scope
                    .as_deref()
                    .map_or(String::new(), |s| format!("@{s}"))
            )
        })
        .collect();
    assert_eq!(
        order,
        [
            "_x",
            "a.b",
            "a\\b",
            "Alias",
            "Constant",
            "\u{e9}",
            "Formula",
            "Rate@Sheet1",
            "Rate@Sheet2",
            "Rate",
            "zeta"
        ]
    );
}

/// The value of a cell as a number, after the calculation of everything.
fn number_at(workbook: &Workbook, sheet: &str, cell: &str) -> f64 {
    match workbook.sheet(sheet).unwrap().cell(cell).unwrap().value {
        oxoffice_xlsx::Value::Number(n) => n,
        ref other => panic!("{sheet}!{cell} holds {other:?}"),
    }
}

#[test]
fn a_table_made_after_a_formula_is_read_by_the_formulas_that_name_it() {
    let mut workbook = budget();
    {
        let mut data = workbook.sheet_mut("Data").unwrap();
        for (cell, formula) in [
            ("E1", "SUM(Sales[Qty])"),
            ("E2", "SUBTOTAL(109,Sales[Price])"),
        ] {
            data.set_formula(cell, formula, FormulaOptions::default())
                .unwrap();
        }
        data.add_table("Sales", "A1:C4", TableOptions::default())
            .unwrap();
        // A table that grows a totals row is read again too.
        data.set_formula(
            "E3",
            "SUM(Sales[[#Totals],[Qty]])",
            FormulaOptions::default(),
        )
        .unwrap();
        data.set_totals_row("Sales", true).unwrap();
    }
    workbook
        .recalculate_with(CalcOptions {
            everything: true,
            ..CalcOptions::default()
        })
        .unwrap();
    // The rows of the table, then the sum its totals row wrote (13.5).
    assert_eq!(number_at(&workbook, "Data", "E1"), 9.0);
    assert_eq!(number_at(&workbook, "Data", "E2"), 13.5);
    assert_eq!(number_at(&workbook, "Data", "E3"), 0.0);
}

#[test]
fn the_totals_row_shows_the_function_each_column_chooses() {
    // (column, what it chooses, the cell it writes, its value, the function of the part)
    let cases = [
        ("Qty", "sum", "SUBTOTAL(109,Sales[Qty])", 9.0, "sum"),
        ("Qty", "average", "SUBTOTAL(101,Sales[Qty])", 3.0, "average"),
        (
            "Qty",
            "countNums",
            "SUBTOTAL(102,Sales[Qty])",
            3.0,
            "countNums",
        ),
        ("Qty", "count", "SUBTOTAL(103,Sales[Qty])", 3.0, "count"),
        ("Qty", "max", "SUBTOTAL(104,Sales[Qty])", 5.0, "max"),
        ("Qty", "min", "SUBTOTAL(105,Sales[Qty])", 1.0, "min"),
        ("Qty", "stdDev", "SUBTOTAL(107,Sales[Qty])", 2.0, "stdDev"),
        ("Qty", "var", "SUBTOTAL(110,Sales[Qty])", 4.0, "var"),
        (
            "Qty",
            "=MAX(Sales[Qty])*2",
            "MAX(Sales[Qty])*2",
            10.0,
            "custom",
        ),
    ];
    for (column, chosen, formula, value, function) in cases {
        let mut workbook = budget();
        {
            let mut data = workbook.sheet_mut("Data").unwrap();
            data.add_table(
                "Sales",
                "A1:C4",
                TableOptions {
                    totals_row: true,
                    ..TableOptions::default()
                },
            )
            .unwrap();
            data.set_table_total("Sales", column, &TableTotal::parse(chosen).unwrap())
                .unwrap();
        }
        workbook
            .recalculate_with(CalcOptions {
                everything: true,
                ..CalcOptions::default()
            })
            .unwrap();
        let cell = workbook.sheet("Data").unwrap().cell("B5").unwrap();
        assert_eq!(cell.formula.as_deref(), Some(formula), "{chosen}");
        assert_eq!(number_at(&workbook, "Data", "B5"), value, "{chosen}");
        let part = parts_of(&workbook)["xl/tables/table2.xml"].clone();
        assert!(
            part.contains(&format!(r#"name="Qty" totalsRowFunction="{function}""#)),
            "{chosen}: {part}"
        );
        assert_eq!(
            part.contains("<totalsRowFormula>MAX(Sales[Qty])*2</totalsRowFormula>"),
            function == "custom",
            "{chosen}: {part}"
        );
    }
    // None empties the cell and drops the function; a table without a row refuses.
    let mut workbook = budget();
    let mut data = workbook.sheet_mut("Data").unwrap();
    data.add_table("Sales", "A1:C4", TableOptions::default())
        .unwrap();
    assert!(
        data.set_table_total("Sales", "Qty", &TableTotal::Sum)
            .unwrap_err()
            .to_string()
            .contains("no totals row")
    );
    data.set_totals_row("Sales", true).unwrap();
    assert!(
        workbook
            .sheet("Data")
            .unwrap()
            .cell("C5")
            .unwrap()
            .formula
            .is_some()
    );
    workbook
        .sheet_mut("Data")
        .unwrap()
        .set_table_total("Sales", "Price", &TableTotal::None)
        .unwrap();
    assert!(
        workbook
            .sheet("Data")
            .unwrap()
            .cell("C5")
            .unwrap()
            .formula
            .is_none()
    );
}

#[test]
fn writing_a_header_of_a_table_renames_its_column_and_the_formulas_follow() {
    let mut workbook = budget();
    {
        let mut data = workbook.sheet_mut("Data").unwrap();
        data.add_table("Sales", "A1:C4", TableOptions::default())
            .unwrap();
        data.set_formula("E1", "SUM(Sales[Qty])", FormulaOptions::default())
            .unwrap();
        data.write("B1", vec![vec!["Quantity".into()]]).unwrap();
        // A header is plain text: a number is still refused.
        assert!(
            data.write("C1", vec![vec![1.0.into()]])
                .unwrap_err()
                .to_string()
                .contains("a header is plain text")
        );
    }
    assert_eq!(
        workbook
            .sheet("Data")
            .unwrap()
            .cell("E1")
            .unwrap()
            .formula
            .as_deref(),
        Some("SUM(Sales[Quantity])")
    );
    let names: Vec<String> = workbook.sheet("Data").unwrap().tables()[0]
        .columns
        .iter()
        .map(|column| column.name.clone())
        .collect();
    assert_eq!(names, ["Name", "Quantity", "Price"]);
}

#[test]
fn an_icon_set_is_written_with_its_thresholds_and_read_back() {
    // (the rule, the iconSet element the sheet holds)
    let cases = [
        (
            Rule::IconSet {
                icons: "3Arrows".into(),
                threshold_type: "percent".into(),
                thresholds: vec![],
                reverse: false,
                show_value: true,
            },
            r#"<iconSet iconSet="3Arrows"><cfvo type="percent" val="0"/><cfvo type="percent" val="33"/><cfvo type="percent" val="67"/></iconSet>"#,
        ),
        (
            Rule::IconSet {
                icons: "4Rating".into(),
                threshold_type: "num".into(),
                thresholds: vec!["10".into(), "20".into(), "30".into()],
                reverse: true,
                show_value: false,
            },
            r#"<iconSet iconSet="4Rating" showValue="0" reverse="1"><cfvo type="percent" val="0"/><cfvo type="num" val="10"/><cfvo type="num" val="20"/><cfvo type="num" val="30"/></iconSet>"#,
        ),
        (
            Rule::IconSet {
                icons: "5Quarters".into(),
                threshold_type: "percent".into(),
                thresholds: vec![],
                reverse: false,
                show_value: true,
            },
            r#"<iconSet iconSet="5Quarters"><cfvo type="percent" val="0"/><cfvo type="percent" val="20"/><cfvo type="percent" val="40"/><cfvo type="percent" val="60"/><cfvo type="percent" val="80"/></iconSet>"#,
        ),
    ];
    for (rule, element) in cases {
        let mut workbook = budget();
        workbook
            .sheet_mut("Data")
            .unwrap()
            .add_conditional_format("B2:B4", rule.clone(), StylePatch::default())
            .unwrap();
        assert!(sheet_part(&workbook, "Data").contains(element), "{element}");
        let read = workbook.sheet("Data").unwrap().conditional_formats();
        let expected = match rule {
            Rule::IconSet {
                thresholds,
                threshold_type,
                ..
            } if thresholds.is_empty() => {
                assert_eq!(threshold_type, "percent");
                None
            }
            other => Some(other),
        };
        if let Some(expected) = expected {
            assert_eq!(read[0].rule, expected);
        }
    }
    // The refusals: an unknown set, a wrong count, a style.
    let mut workbook = budget();
    let mut data = workbook.sheet_mut("Data").unwrap();
    for (icons, thresholds, message) in [
        ("3Stars", vec![], "not an icon set"),
        ("3Arrows", vec!["50".to_owned()], "give 2 thresholds"),
    ] {
        let rule = Rule::IconSet {
            icons: icons.into(),
            threshold_type: "percent".into(),
            thresholds,
            reverse: false,
            show_value: true,
        };
        let error = data
            .add_conditional_format("B2:B4", rule, StylePatch::default())
            .unwrap_err();
        assert!(error.to_string().contains(message), "{error}");
    }
}

#[test]
fn a_formula_column_is_read_by_every_form_of_structured_reference() {
    let mut workbook = budget();
    {
        let mut data = workbook.sheet_mut("Data").unwrap();
        data.write("D1", vec![vec!["Dbl".into()]]).unwrap();
        for row in 2..=4 {
            data.set_formula(&format!("D{row}"), "[@Qty]*2", FormulaOptions::default())
                .unwrap();
        }
        data.add_table(
            "Sales",
            "A1:D4",
            TableOptions {
                totals_row: true,
                ..TableOptions::default()
            },
        )
        .unwrap();
        data.set_table_total("Sales", "Dbl", &TableTotal::Sum)
            .unwrap();
        // (the cell, its formula, the value Excel gives)
        for (cell, formula) in [
            ("F1", "SUM(Sales[Dbl])"),
            ("F2", "SUM(Sales[[#Data],[Dbl]])"),
            ("F3", "SUM(Sales[[#Totals],[Dbl]])"),
            ("F4", "SUBTOTAL(109,Sales[Dbl])"),
            ("F5", "SUM(Sales[[#All],[Dbl]])"),
            ("F6", "MAX(Sales[Dbl])"),
        ] {
            data.set_formula(cell, formula, FormulaOptions::default())
                .unwrap();
        }
    }
    workbook
        .recalculate_with(CalcOptions {
            everything: true,
            ..CalcOptions::default()
        })
        .unwrap();
    for (cell, value) in [
        ("F1", 18.0),
        ("F2", 18.0),
        ("F3", 18.0),
        ("F4", 18.0),
        ("F5", 36.0),
        ("F6", 10.0),
        ("D3", 6.0),
    ] {
        assert_eq!(number_at(&workbook, "Data", cell), value, "{cell}");
    }
}

#[test]
fn a_write_that_renames_headers_and_is_refused_changes_nothing() {
    let mut workbook = budget();
    {
        let mut data = workbook.sheet_mut("Data").unwrap();
        data.add_table("Sales", "A1:C4", TableOptions::default())
            .unwrap();
        data.set_formula("E1", "SUM(Sales[Qty])", FormulaOptions::default())
            .unwrap();
    }
    let before = workbook.to_bytes().unwrap();
    let error = workbook
        .sheet_mut("Data")
        .unwrap()
        .write("A1", vec![vec!["N2".into(), "Q2".into(), 5.0.into()]])
        .unwrap_err();
    assert!(
        error.to_string().contains("a header is plain text"),
        "{error}"
    );
    assert_eq!(workbook.to_bytes().unwrap(), before);
}

#[test]
fn an_icon_set_threshold_that_is_no_number_is_refused() {
    let mut workbook = budget();
    let mut data = workbook.sheet_mut("Data").unwrap();
    let rule = Rule::IconSet {
        icons: "3Arrows".into(),
        threshold_type: "num".into(),
        thresholds: vec!["abc".into(), "2".into()],
        reverse: false,
        show_value: true,
    };
    assert!(
        data.add_conditional_format("B2:B4", rule, StylePatch::default())
            .unwrap_err()
            .to_string()
            .contains("is a finite number")
    );
}
