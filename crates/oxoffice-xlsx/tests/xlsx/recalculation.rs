//! Calculation: the corpus recomputed against what Excel cached, and an edit
//! calculating what reads it, on real workbooks and on small ones.

use std::collections::BTreeMap;

use oxoffice_xlsx::{
    CalcOptions, Calculation, Cell, CellInput, FormulaOptions, SkipReason, Spill, Value, Workbook,
};

use crate::support::{corpus_bytes, corpus_workbooks, workbook_with_sheet as workbook_of};

fn workbook_with_sheet(data: &str) -> Workbook {
    workbook_of(&format!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{data}</worksheet>"#
    ))
}

/// The formula cells of a workbook by sheet and reference.
fn formula_cells(workbook: &Workbook) -> BTreeMap<(String, String), Cell> {
    let mut found = BTreeMap::new();
    for sheet in workbook.sheets() {
        let Ok(Some(used)) = sheet.used_range() else {
            continue;
        };
        for cell in sheet.cells(&used.to_string()).unwrap() {
            if cell.formula.is_some() {
                found.insert((sheet.name().to_owned(), cell.address.to_string()), cell);
            }
        }
    }
    found
}

/// Whether two values are the same to `tolerance` (relative for numbers).
fn same(a: &Value, b: &Value, tolerance: f64) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => {
            (a - b).abs() <= tolerance * a.abs().max(b.abs()).max(f64::MIN_POSITIVE)
        }
        (a, b) => a == b,
    }
}

fn everything() -> CalcOptions {
    CalcOptions {
        everything: true,
        ..CalcOptions::default()
    }
}

/// Recomputes `path` and compares every formula the evaluator calculated
/// with `reference`: the cached values of Excel's copy, or of the file itself.
/// `excel/multi.xlsx` was saved by a French Excel: its `TEXT(C4,"#,##0")`
/// reads the format code with the comma as the decimal mark ("45796,150"),
/// where the evaluator formats in en-US.
fn french_text_format(path: &str, cell: &Cell) -> bool {
    path.ends_with("multi.xlsx") && cell.formula.as_deref().is_some_and(|f| f.contains("TEXT("))
}

fn recompute(path: &str, reference: &BTreeMap<(String, String), Cell>, tolerance: f64) -> usize {
    let mut workbook = Workbook::from_bytes(&corpus_bytes(path)).unwrap();
    let before = formula_cells(&workbook);
    let result = workbook.recalculate_with(everything()).unwrap();
    let skipped: Vec<_> = result
        .skipped
        .iter()
        .map(|s| (s.sheet.clone(), s.cell.to_string()))
        .collect();
    let after = formula_cells(&workbook);
    let mut compared = 0;
    for (key, cell) in &after {
        let Some(old) = reference.get(key) else {
            continue;
        };
        // Volatile formulas (`ca`) differ by nature, skipped ones are not calculated.
        // A producer's copy whose own value differs holds other data (a
        // 1904 workbook Google stores in the 1900 system).
        if before[key].stale
            || old.stale
            || skipped.contains(key)
            || french_text_format(path, &before[key])
            || !same(&before[key].value, &old.value, tolerance)
        {
            continue;
        }
        assert!(
            same(&cell.value, &old.value, tolerance),
            "{path} {}!{}: {} is {:?}, Excel cached {:?}",
            key.0,
            key.1,
            cell.formula.as_deref().unwrap_or_default(),
            cell.value,
            old.value
        );
        compared += 1;
    }
    compared
}

#[test]
fn every_formula_the_evaluator_calculates_equals_what_excel_cached() {
    let mut compared = 0;
    for file in corpus_workbooks()
        .iter()
        .filter(|f| f.path.starts_with("excel/"))
    {
        let own = formula_cells(&Workbook::from_bytes(&file.bytes()).unwrap());
        compared += recompute(&file.path, &own, 1e-15);
    }
    // The other producers' copies of a workbook hold Excel's values, up to
    // their own rounding.
    for file in corpus_workbooks()
        .iter()
        .filter(|f| !f.path.starts_with("excel/"))
    {
        let name = file.path.rsplit('/').next().unwrap();
        let excel = format!("excel/{name}");
        if corpus_workbooks().iter().any(|f| f.path == excel) {
            let reference = formula_cells(&Workbook::from_bytes(&corpus_bytes(&excel)).unwrap());
            compared += recompute(&file.path, &reference, 1e-12);
        }
    }
    assert!(compared >= 300, "only {compared} formulas were compared");
}

/// `budget`: B6 totals B2:B5 on the sheet this workbook is read from.
#[test]
fn an_edit_calculates_what_reads_the_cell_and_the_file_reopens_with_it() {
    let mut workbook = Workbook::from_bytes(&corpus_bytes("excel/budget.xlsx")).unwrap();
    let formulas = formula_cells(&workbook);
    let (sheet, total) = formulas
        .iter()
        .find(|(_, cell)| {
            cell.formula
                .as_deref()
                .is_some_and(|f| f.starts_with("SUM("))
        })
        .map(|(key, cell)| (key.0.clone(), cell.clone()))
        .expect("a SUM");
    let formula = total.formula.clone().unwrap();
    // The first cell the SUM reads.
    let first = formula
        .trim_start_matches("SUM(")
        .split([':', ')', ','])
        .next()
        .unwrap()
        .to_owned();
    let read = workbook.sheet(&sheet).unwrap().cell(&first).unwrap();
    let Value::Number(old) = read.value else {
        panic!("{first} is not a number");
    };
    let before = total.value.clone();
    workbook
        .sheet_mut(&sheet)
        .unwrap()
        .set_value(&first, old + 1000.0)
        .unwrap();
    let Value::Number(before) = before else {
        panic!("the total is not a number");
    };
    let now = workbook
        .sheet(&sheet)
        .unwrap()
        .cell(&total.address.to_string())
        .unwrap();
    assert!(
        matches!(now.value, Value::Number(n) if (n - before - 1000.0).abs() < 1e-9),
        "{:?} after {before}",
        now.value
    );
    // The file holds the new value, and asks Excel to calculate it on open.
    let saved = workbook.to_bytes().unwrap();
    let reread = Workbook::from_bytes(&saved).unwrap();
    let again = reread
        .sheet(&sheet)
        .unwrap()
        .cell(&total.address.to_string())
        .unwrap();
    assert_eq!(again.value, now.value);
    assert!(!reread.recalculation_needed(), "marked fresh");
    assert!(crate::support::part_text(&saved, "xl/workbook.xml").contains("fullCalcOnLoad"));
}

#[test]
fn a_manual_workbook_notes_edits_until_it_is_asked_to_calculate() {
    let mut workbook = workbook_with_sheet(
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><f>A1*2</f><v>2</v></c></row></sheetData>"#,
    );
    workbook.set_calculation(Calculation::Manual).unwrap();
    workbook
        .sheet_mut("Sheet1")
        .unwrap()
        .set_value("A1", 5.0)
        .unwrap();
    let cell = workbook.sheet("Sheet1").unwrap().cell("B1").unwrap();
    assert_eq!((cell.value, cell.stale), (Value::Number(2.0), true));
    assert!(workbook.recalculation_needed());
    let result = workbook.recalculate().unwrap();
    assert_eq!((result.computed, result.changed), (1, 1));
    assert_eq!(
        workbook.sheet("Sheet1").unwrap().cell("B1").unwrap().value,
        Value::Number(10.0)
    );
}

#[test]
fn a_formula_the_evaluator_lacks_keeps_its_value_and_what_reads_it_too() {
    let mut workbook = workbook_with_sheet(concat!(
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><f>MYFUNCTION(A1)</f><v>7</v></c>"#,
        r#"<c r="C1"><f>B1+1</f><v>8</v></c><c r="D1"><f>A1+1</f><v>2</v></c></row></sheetData>"#,
    ));
    workbook
        .sheet_mut("Sheet1")
        .unwrap()
        .set_value("A1", 5.0)
        .unwrap();
    let sheet = workbook.sheet("Sheet1").unwrap();
    let values: Vec<Value> = ["B1", "C1", "D1"]
        .iter()
        .map(|c| sheet.cell(c).unwrap().value)
        .collect();
    assert_eq!(
        values,
        [Value::Number(7.0), Value::Number(8.0), Value::Number(6.0)]
    );
    assert!(sheet.cell("B1").unwrap().stale && sheet.cell("C1").unwrap().stale);
    let result = workbook.recalculate().unwrap();
    let reasons: Vec<_> = result
        .skipped
        .iter()
        .map(|s| (s.cell.to_string(), s.reason.clone()))
        .collect();
    assert_eq!(
        reasons,
        [
            (
                "B1".to_owned(),
                SkipReason::UnknownFunction("MYFUNCTION".to_owned())
            ),
            ("C1".to_owned(), SkipReason::DependsOnSkipped),
        ]
    );
}

#[test]
fn the_formula_text_of_a_protected_sheet_keeps_its_old_value() {
    // Excel shows #N/A for a formula the cell's protection hides, and the
    // calculation does not know which cells hide theirs: it leaves the text out.
    let cells = concat!(
        r#"<sheetData><row r="1"><c r="A1"><f>1+1</f><v>2</v></c>"#,
        r#"<c r="B1" t="str"><f>_xlfn.FORMULATEXT(A1)</f><v>old</v></c></row></sheetData>"#,
    );
    let shown = |protection: &str| {
        let mut workbook = workbook_with_sheet(&format!("{cells}{protection}"));
        let result = workbook.recalculate_with(everything()).unwrap();
        let value = workbook.sheet("Sheet1").unwrap().cell("B1").unwrap().value;
        (value, result.skipped.len())
    };
    assert_eq!(
        shown(""),
        (Value::Text("=1+1".to_owned()), 0),
        "an open sheet shows its formulas"
    );
    assert_eq!(
        shown(r#"<sheetProtection sheet="1" objects="1"/>"#),
        (Value::Text("old".to_owned()), 1),
        "a protected one keeps what Excel cached"
    );
    assert_eq!(
        shown(r#"<sheetProtection sheet="0"/>"#),
        (Value::Text("=1+1".to_owned()), 0),
        "protection that is off protects nothing"
    );
}

#[test]
fn a_dynamic_array_writes_its_spill_and_follows_the_data() {
    let mut workbook = workbook_with_sheet(
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="2"><c r="A2"><v>2</v></c></row><row r="3"><c r="A3"><v>3</v></c></row></sheetData>"#,
    );
    let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
    sheet
        .set_formula(
            "C1",
            "A1:A3*10",
            FormulaOptions {
                stored: false,
                spill: Some(Spill::Range(
                    oxoffice_xlsx::CellRange::parse("C1:C3").unwrap(),
                )),
            },
        )
        .unwrap();
    sheet
        .set_value(
            "E1",
            CellInput::Formula("SUM(C1#)".to_owned(), FormulaOptions::default()),
        )
        .unwrap();
    let column = |workbook: &Workbook, cell: &str| {
        workbook.sheet("Sheet1").unwrap().cell(cell).unwrap().value
    };
    let spilled: Vec<Value> = ["C1", "C2", "C3", "E1"]
        .iter()
        .map(|c| column(&workbook, c))
        .collect();
    assert_eq!(spilled, [10.0, 20.0, 30.0, 60.0].map(Value::Number));
    // The written cells hold plain values, the anchor its range.
    let saved = workbook.to_bytes().unwrap();
    let xml = crate::support::part_text(&saved, "xl/worksheets/sheet1.xml");
    assert!(xml.contains(r#"<f t="array" ref="C1:C3">"#), "{xml}");
    assert!(xml.contains(r#"<c r="C3"><v>30</v></c>"#), "{xml}");
    workbook
        .sheet_mut("Sheet1")
        .unwrap()
        .set_value("A2", 5.0)
        .unwrap();
    assert_eq!(column(&workbook, "C2"), Value::Number(50.0));
    assert_eq!(column(&workbook, "E1"), Value::Number(90.0));
}

/// What a spill's calculation cached is its own: the anchor rewritten,
/// replaced by a value or cleared takes its cells with it, and the cells
/// are no obstacle to the spill that replaces it.
#[test]
fn a_dynamic_array_rewritten_replaces_the_spill_it_cached() {
    let spill = |range: &str| FormulaOptions {
        stored: false,
        spill: Some(Spill::Range(
            oxoffice_xlsx::CellRange::parse(range).unwrap(),
        )),
    };
    let column = |workbook: &Workbook| -> Vec<Value> {
        ["C1", "C2", "C3", "C4"]
            .iter()
            .map(|c| workbook.sheet("Sheet1").unwrap().cell(c).unwrap().value)
            .collect()
    };
    let mut workbook = workbook_with_sheet(
        r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="2"><c r="A2"><v>2</v></c></row><row r="3"><c r="A3"><v>3</v></c></row></sheetData>"#,
    );
    let numbers = |values: &[f64]| -> Vec<Value> {
        (0..4)
            .map(|i| values.get(i).map_or(Value::Empty, |n| Value::Number(*n)))
            .collect()
    };
    let formula = |workbook: &mut Workbook, text: &str, options: FormulaOptions| {
        workbook
            .sheet_mut("Sheet1")
            .unwrap()
            .set_formula("C1", text, options)
    };
    formula(&mut workbook, "A1:A3*10", spill("C1:C3")).unwrap();
    assert_eq!(column(&workbook), numbers(&[10.0, 20.0, 30.0]));
    // Shorter, by range and by the result's own.
    formula(&mut workbook, "A1:A2*10", spill("C1:C2")).unwrap();
    assert_eq!(column(&workbook), numbers(&[10.0, 20.0]));
    formula(
        &mut workbook,
        "A1:A3*10",
        FormulaOptions {
            stored: false,
            spill: Some(Spill::Anchor),
        },
    )
    .unwrap();
    assert_eq!(column(&workbook), numbers(&[10.0, 20.0, 30.0]));
    // A value over the anchor, then the cells it filled are free.
    workbook
        .sheet_mut("Sheet1")
        .unwrap()
        .set_value("C1", 5.0)
        .unwrap();
    assert_eq!(column(&workbook), numbers(&[5.0]));
    formula(&mut workbook, "A1:A3*10", spill("C1:C3")).unwrap();
    workbook
        .sheet_mut("Sheet1")
        .unwrap()
        .clear("C1", oxoffice_xlsx::Clear::Contents)
        .unwrap();
    assert_eq!(column(&workbook), numbers(&[]));
}

/// With the answer to Q10 in, a workbook calculated whole is not asked to be
/// calculated again; one with a formula Excel must calculate still is.
#[test]
fn a_workbook_excel_keeps_the_values_of_is_not_asked_to_calculate_on_open() {
    let source = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><f>A1*2</f><v>2</v></c><c r="C1"><f>MYFUNCTION(A1)</f><v>7</v></c></row></sheetData>"#;
    let mut whole = workbook_with_sheet(&source.replace("MYFUNCTION(A1)", "A1+1"));
    whole.trust_computed_values(true);
    whole
        .sheet_mut("Sheet1")
        .unwrap()
        .set_value("A1", 5.0)
        .unwrap();
    let saved = whole.to_bytes().unwrap();
    assert!(!crate::support::part_text(&saved, "xl/workbook.xml").contains("fullCalcOnLoad"));
    let read = Workbook::from_bytes(&saved).unwrap();
    assert!(!read.recalculation_needed());
    assert!(!read.sheet("Sheet1").unwrap().cell("B1").unwrap().stale);
    assert_eq!(
        read.sheet("Sheet1").unwrap().cell("B1").unwrap().value,
        Value::Number(10.0)
    );
    let mut skipped = workbook_with_sheet(source);
    skipped.trust_computed_values(true);
    skipped
        .sheet_mut("Sheet1")
        .unwrap()
        .set_value("A1", 5.0)
        .unwrap();
    let saved = skipped.to_bytes().unwrap();
    assert!(crate::support::part_text(&saved, "xl/workbook.xml").contains("fullCalcOnLoad"));
    let read = Workbook::from_bytes(&saved).unwrap();
    assert!(read.sheet("Sheet1").unwrap().cell("C1").unwrap().stale);
}

#[test]
fn a_sheet_renamed_or_moved_leaves_the_calculation_following_the_new_names() {
    let wrap = |data: &str| {
        format!(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{data}</worksheet>"#
        )
    };
    let first =
        wrap(r#"<sheetData><row r="1"><c r="B1"><f>Sheet2!A1+1</f><v>2</v></c></row></sheetData>"#);
    let second = wrap(r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData>"#);
    let mut workbook = crate::support::workbook_with_sheets(&[&first, &second], false);
    workbook
        .sheet_mut("Sheet2")
        .unwrap()
        .set_value("A1", 5.0)
        .unwrap();
    assert_eq!(
        workbook.sheet("Sheet1").unwrap().cell("B1").unwrap().value,
        Value::Number(6.0)
    );
    workbook.rename_sheet("Sheet2", "Data").unwrap();
    workbook
        .sheet_mut("Data")
        .unwrap()
        .set_value("A1", 7.0)
        .unwrap();
    assert_eq!(
        workbook.sheet("Sheet1").unwrap().cell("B1").unwrap().value,
        Value::Number(8.0)
    );
    workbook.move_sheet("Data", 0).unwrap();
    workbook
        .sheet_mut("Data")
        .unwrap()
        .set_value("A1", 9.0)
        .unwrap();
    assert_eq!(
        workbook.sheet("Sheet1").unwrap().cell("B1").unwrap().value,
        Value::Number(10.0)
    );
}

/// `budget` hides rows 6, 7, 8 and 10 with an autofilter, in every producer's
/// copy: `SUBTOTAL` leaves them out for 1-11 as for 101-111, and is
/// calculated, not kept.
#[test]
fn a_subtotal_over_a_filtered_table_leaves_out_the_filtered_rows() {
    let mut checked = 0;
    for file in corpus_workbooks()
        .iter()
        .filter(|f| f.path.ends_with("budget.xlsx"))
    {
        let mut workbook = Workbook::from_bytes(&file.bytes()).unwrap();
        let cached = formula_cells(&workbook);
        let subtotals: Vec<_> = cached
            .iter()
            .filter(|(_, cell)| {
                cell.formula
                    .as_deref()
                    .is_some_and(|f| f.contains("SUBTOTAL(109,"))
            })
            .map(|(key, cell)| (key.clone(), cell.clone()))
            .collect();
        for ((sheet, address), cell) in subtotals {
            let Value::Number(expected) = cell.value else {
                continue;
            };
            for code in ["109", "9"] {
                let formula = cell
                    .formula
                    .as_deref()
                    .unwrap()
                    .replace("SUBTOTAL(109,", &format!("SUBTOTAL({code},"));
                workbook
                    .sheet_mut(&sheet)
                    .unwrap()
                    .set_formula(&address, &formula, FormulaOptions::default())
                    .unwrap();
                let result = workbook.recalculate_with(everything()).unwrap();
                assert!(
                    result.skipped.is_empty(),
                    "{}: {:?}",
                    file.path,
                    result.skipped
                );
                let now = workbook.sheet(&sheet).unwrap().cell(&address).unwrap();
                assert!(
                    matches!(now.value, Value::Number(n) if (n - expected).abs() < 1e-9),
                    "{} {code}: {:?}, Excel cached {expected}",
                    file.path,
                    now.value
                );
                checked += 1;
            }
        }
    }
    assert!(checked >= 8, "only {checked} subtotals were checked");
}
/// `Budget` of every producer's copy hides rows 6, 7, 8 and 10 with an
/// autofilter: `SUBTOTAL` adds the four rows that show, with 9 as with 109,
/// where `SUM` adds all eight.
#[test]
fn a_subtotal_over_filtered_rows_adds_the_rows_that_show() {
    for file in corpus_workbooks()
        .iter()
        .filter(|f| f.path.ends_with("budget.xlsx"))
    {
        let mut workbook = Workbook::from_bytes(&file.bytes()).unwrap();
        let amount = |workbook: &Workbook, row: u32| match workbook
            .sheet("Budget")
            .unwrap()
            .cell(&format!("B{row}"))
            .unwrap()
            .value
        {
            Value::Number(n) => n,
            other => panic!("B{row} is {other:?}"),
        };
        let shown: f64 = [4, 5, 9, 11]
            .iter()
            .map(|row| amount(&workbook, *row))
            .sum();
        let all: f64 = (4..=11).map(|row| amount(&workbook, row)).sum();
        for (cell, formula, expected) in [
            ("M1", "SUBTOTAL(9,B4:B11)", shown),
            ("M2", "SUBTOTAL(109,B4:B11)", shown),
            ("M3", "SUM(B4:B11)", all),
        ] {
            workbook
                .sheet_mut("Budget")
                .unwrap()
                .set_formula(cell, formula, FormulaOptions::default())
                .unwrap();
            let value = workbook.sheet("Budget").unwrap().cell(cell).unwrap().value;
            assert!(
                matches!(value, Value::Number(n) if (n - expected).abs() < 1e-6),
                "{} {formula}: {value:?}, expected {expected}",
                file.path
            );
        }
    }
}

/// What a reopened file says about its formulas: the values the evaluator
/// computed and saved are fresh although the file asks Excel to calculate on
/// open; a skipped formula, a manual workbook not calculated and a file
/// another producer asked to calculate stay stale.
#[test]
fn values_computed_before_a_save_are_fresh_after_reopening() {
    use oxoffice_xlsx::{ColumnKey, SortKey, SortSpec, Target};
    let rows = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="2"><c r="A2"><v>3</v></c></row><row r="3"><c r="A3"><v>2</v></c></row></sheetData>"#;
    let write = |formula: &str, manual: bool| {
        let mut workbook = workbook_with_sheet(rows);
        if manual {
            workbook.set_calculation(Calculation::Manual).unwrap();
        }
        let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
        for row in 1..=3 {
            let text = formula.replace('#', &row.to_string());
            sheet
                .set_formula(&format!("B{row}"), &text, FormulaOptions::default())
                .unwrap();
        }
        workbook.to_bytes().unwrap()
    };
    let sorted_by_formula = |bytes: &[u8]| {
        let mut workbook = Workbook::from_bytes(bytes).unwrap();
        let spec = SortSpec {
            keys: vec![SortKey {
                column: ColumnKey::Letter("B".to_owned()),
                descending: true,
            }],
            header: false,
            case_sensitive: false,
        };
        let result = workbook
            .sheet_mut("Sheet1")
            .unwrap()
            .sort(Target::Range("A1:B3"), &spec);
        (workbook.recalculation_needed(), result.is_ok())
    };
    for (case, saved, needed, sorts) in [
        ("computed and saved", write("A#*2", false), false, true),
        (
            "a skipped formula",
            write("MYFUNCTION(A#)", false),
            true,
            false,
        ),
        // Reopened it is manual: the sort does not calculate, and is refused.
        ("manual, not calculated", write("A#*2", true), true, false),
    ] {
        assert_eq!(sorted_by_formula(&saved).1, sorts, "{case}");
        let reread = Workbook::from_bytes(&saved).unwrap();
        assert_eq!(reread.recalculation_needed(), needed, "{case}");
        assert!(
            crate::support::part_text(&saved, "xl/workbook.xml").contains("fullCalcOnLoad"),
            "{case}: Excel is still asked to calculate"
        );
    }
}

/// A sheet removed leaves its readers calculated: `#REF!` as their value,
/// not the old one until the next calculation.
#[test]
fn a_formula_reading_a_removed_sheet_shows_ref_at_once() {
    for (mode, calculated) in [(Calculation::Automatic, true), (Calculation::Manual, false)] {
        let mut workbook = workbook_with_sheet(
            r#"<sheetData><row r="1"><c r="A1"><f>Sheet2!A1+1</f><v>5</v></c></row></sheetData>"#,
        );
        workbook.add_sheet("Sheet2").unwrap();
        workbook
            .sheet_mut("Sheet2")
            .unwrap()
            .set_value("A1", 4.0)
            .unwrap();
        workbook.set_calculation(mode).unwrap();
        workbook.remove_sheet("Sheet2").unwrap();
        let cell = workbook.sheet("Sheet1").unwrap().cell("A1").unwrap();
        let shown = if calculated { "#REF!" } else { "5" };
        assert_eq!(cell.text, shown, "{mode:?}");
    }
}

/// A file oxoffice calculated keeps its values fresh through a save that
/// changes no value (a filter, a rename, a write nothing reads) and loses
/// them when the save leaves a value pending, unknown or dropped.
#[test]
fn a_save_that_changes_no_value_keeps_the_values_fresh() {
    use oxoffice_xlsx::{CsvImport, SaveOptions, TableOptions};
    let rows = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c></row><row r="2"><c r="A2"><v>3</v></c></row></sheetData>"#;
    let mut first = workbook_with_sheet(rows);
    let mut sheet = first.sheet_mut("Sheet1").unwrap();
    sheet
        .set_formula("B1", "A1*2", FormulaOptions::default())
        .unwrap();
    sheet
        .set_formula("B2", "A2*2", FormulaOptions::default())
        .unwrap();
    let fresh = first.to_bytes().unwrap();
    assert!(!Workbook::from_bytes(&fresh).unwrap().recalculation_needed());

    type Edit = fn(&mut Workbook);
    let cases: [(&str, Edit, bool, bool); 10] = [
        (
            "hide rows",
            |w| w.sheet_mut("Sheet1").unwrap().hide_rows("2:2").unwrap(),
            false,
            false,
        ),
        (
            "rename sheet",
            |w| w.rename_sheet("Sheet1", "Data").unwrap(),
            false,
            false,
        ),
        (
            "write nothing reads",
            |w| w.sheet_mut("Sheet1").unwrap().set_value("D1", 9.0).unwrap(),
            false,
            false,
        ),
        (
            "write an input, automatic",
            |w| w.sheet_mut("Sheet1").unwrap().set_value("A1", 9.0).unwrap(),
            false,
            false,
        ),
        (
            "write an input, manual",
            |w| {
                w.set_calculation(Calculation::Manual).unwrap();
                w.sheet_mut("Sheet1").unwrap().set_value("A1", 9.0).unwrap();
            },
            true,
            false,
        ),
        (
            "csv over the inputs, manual",
            |w| {
                w.set_calculation(Calculation::Manual).unwrap();
                w.sheet_mut("Sheet1")
                    .unwrap()
                    .import_csv("A1", b"5\n6\n", CsvImport::default())
                    .unwrap();
            },
            true,
            false,
        ),
        (
            "insert rows",
            |w| w.sheet_mut("Sheet1").unwrap().insert_rows("1:1").unwrap(),
            false,
            false,
        ),
        (
            "add a table",
            |w| {
                let mut sheet = w.sheet_mut("Sheet1").unwrap();
                sheet.set_value("D1", "H").unwrap();
                sheet
                    .add_table("T", "D1:D2", TableOptions::default())
                    .unwrap();
            },
            true,
            false,
        ),
        (
            "define a name",
            |w| {
                w.define_name(
                    "N",
                    "Sheet1!$A$1",
                    oxoffice_xlsx::NameScope::Workbook,
                    Default::default(),
                )
                .unwrap();
            },
            true,
            false,
        ),
        ("drop cached values", |_| {}, true, true),
    ];
    for (case, edit, needed, drop_cached_values) in cases {
        let mut workbook = Workbook::from_bytes(&fresh).unwrap();
        edit(&mut workbook);
        let saved = workbook
            .to_bytes_with_options(SaveOptions {
                drop_cached_values,
                ..SaveOptions::default()
            })
            .unwrap();
        let reread = Workbook::from_bytes(&saved).unwrap();
        assert_eq!(reread.recalculation_needed(), needed, "{case}");
    }
}

#[test]
fn a_new_workbook_is_not_left_asking_for_a_calculation_after_a_calculated_edit() {
    let mut workbook = Workbook::new();
    let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
    sheet.set_value("A1", 3.0).unwrap();
    sheet
        .set_formula("B1", "=A1*2", Default::default())
        .unwrap();
    sheet.set_value("A1", 4.0).unwrap();
    let cell = workbook.sheet("Sheet1").unwrap().cell("B1").unwrap();
    assert_eq!((cell.value, cell.stale), (Value::Number(8.0), false));
    assert!(!workbook.recalculation_needed());
}

#[test]
fn a_new_workbook_set_to_manual_reopens_manual() {
    let mut workbook = Workbook::new();
    workbook.set_calculation(Calculation::Manual).unwrap();
    let reopened = Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap();
    assert_eq!(reopened.calculation(), Calculation::Manual);
    let mut back = reopened;
    back.set_calculation(Calculation::Automatic).unwrap();
    let again = Workbook::from_bytes(&back.to_bytes().unwrap()).unwrap();
    assert_eq!(again.calculation(), Calculation::Automatic);
}

#[test]
fn a_formula_naming_a_sheet_the_workbook_lacks_is_refused_where_it_is_set() {
    let mut workbook = Workbook::with_sheet_names(&["Sheet1", "Q1 data", "data"]).unwrap();
    let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
    let stored = FormulaOptions {
        stored: true,
        ..Default::default()
    };
    // A missing sheet, and a spaced name without its quotes, even where the
    // text reads as the intersection of `Q1` and the sheet `data`.
    for (formula, says) in [
        ("=SUM(Nope!B2)", "Nope"),
        ("=Q1 data!A1", "'Q1 data'"),
        ("=SUM(q1 data!A1:A2)*2", "'Q1 data'"),
    ] {
        let error = sheet
            .set_formula("A1", formula, Default::default())
            .unwrap_err()
            .to_string();
        assert!(error.contains(says), "{formula}: {error}");
    }
    // A real intersection, a text, a broken reference and another
    // workbook's sheets, as Excel displays and stores them, are written.
    for (formula, options) in [
        ("='Q1 data'!A1+#REF!", FormulaOptions::default()),
        ("=SUM(A1:B2 B1:C3)", FormulaOptions::default()),
        ("=\"Q1 data!A1\"&data!A1", FormulaOptions::default()),
        ("'[1]Q1 data'!A1", stored),
        ("='[1]Q1 data'!A1", FormulaOptions::default()),
        ("[1]Sheet1!A1+[1]Nope!A1", stored),
        (r"'C:\dir\[Book.xlsx]Sheet1'!A1", stored),
        (r"'C:\dir\Book.xlsx'!Rate*2", stored),
        (r"='C:\dir\[Book.xlsx]Nope'!A1", FormulaOptions::default()),
    ] {
        sheet
            .set_formula("A2", formula, options)
            .unwrap_or_else(|error| panic!("{formula}: {error}"));
    }
    assert!(
        workbook
            .define_name(
                "Gone",
                "Nope!$A$1",
                oxoffice_xlsx::NameScope::Workbook,
                Default::default()
            )
            .is_err()
    );
    workbook.add_sheet("Later").unwrap();
    workbook
        .sheet_mut("Sheet1")
        .unwrap()
        .set_formula("A2", "=Later!A1", Default::default())
        .unwrap();
}

/// `workbook` saved with its `calcPr` written as `calc_pr`, none when empty.
fn with_calc_pr(workbook: &Workbook, calc_pr: &str) -> Vec<u8> {
    let mut parts = crate::support::package_parts(&workbook.to_bytes().unwrap());
    let text = String::from_utf8(parts["xl/workbook.xml"].clone()).unwrap();
    let start = text.find("<calcPr").expect("a calcPr");
    let end = start + text[start..].find("/>").unwrap() + 2;
    let text = format!("{}{calc_pr}{}", &text[..start], &text[end..]);
    parts.insert("xl/workbook.xml".to_owned(), text.into_bytes());
    let entries: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    crate::support::zip_of(&entries)
}

#[test]
fn a_file_saved_manual_and_not_calculated_is_calculated_when_set_to_automatic() {
    // Excel writes `calcOnSave="0"` when it saves a manual workbook without
    // calculating it: B1 caches 2 for A1*2 with A1 at 5.
    for (case, skipped, needed) in [
        ("every formula computed", "", false),
        (
            "one formula skipped",
            r#"<c r="C1"><f>STDEV(A1:B1)</f><v>0</v></c>"#,
            true,
        ),
    ] {
        let sheet = format!(
            r#"<sheetData><row r="1"><c r="A1"><v>5</v></c><c r="B1"><f>A1*2</f><v>2</v></c>{skipped}</row></sheetData>"#
        );
        let saved = with_calc_pr(
            &workbook_with_sheet(&sheet),
            r#"<calcPr calcId="191029" calcMode="manual" calcOnSave="0"/>"#,
        );
        let mut workbook = Workbook::from_bytes(&saved).unwrap();
        let cell = |workbook: &Workbook, at: &str| {
            let cell = workbook.sheet("Sheet1").unwrap().cell(at).unwrap();
            (cell.value, cell.stale)
        };
        assert_eq!(workbook.calculation(), Calculation::Manual, "{case}");
        assert!(workbook.recalculation_needed(), "{case}");
        assert_eq!(cell(&workbook, "B1"), (Value::Number(2.0), true), "{case}");
        workbook.set_calculation(Calculation::Automatic).unwrap();
        assert_eq!(workbook.recalculation_needed(), needed, "{case}");
        assert_eq!(cell(&workbook, "B1").0, Value::Number(10.0), "{case}");
        let stale_at = if needed { "C1" } else { "B1" };
        assert_eq!(cell(&workbook, stale_at).1, needed, "{case}");
        let reopened = Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap();
        assert_eq!(reopened.calculation(), Calculation::Automatic, "{case}");
        assert_eq!(reopened.recalculation_needed(), needed, "{case}");
        assert_eq!(cell(&reopened, "B1").0, Value::Number(10.0), "{case}");
    }
}

#[test]
fn a_switch_to_manual_and_back_leaves_the_calculation_properties_as_the_file_has_them() {
    let new = Workbook::new();
    for (case, calc_pr) in [
        ("no calcPr", ""),
        (
            "autoNoTable",
            r#"<calcPr calcId="191029" calcMode="autoNoTable"/>"#,
        ),
        ("manual", r#"<calcPr calcId="191029" calcMode="manual"/>"#),
    ] {
        let original = with_calc_pr(&new, calc_pr);
        let mut workbook = Workbook::from_bytes(&original).unwrap();
        let first = workbook.calculation();
        let other = match first {
            Calculation::Manual => Calculation::Automatic,
            Calculation::Automatic => Calculation::Manual,
        };
        workbook.set_calculation(other).unwrap();
        workbook.set_calculation(first).unwrap();
        let saved = workbook.to_bytes().unwrap();
        let diff = crate::support::parts_diff(&original, &saved);
        assert!(
            diff.changed.is_empty() && diff.added.is_empty(),
            "{case}: {:?}",
            diff.changed
        );
    }
    // The request for a calculation an edit wrote while manual stays.
    let mut workbook = workbook_with_sheet(
        r#"<sheetData><row r="1"><c r="A1"><v>5</v></c><c r="B1"><f>A1*2</f><v>10</v></c></row></sheetData>"#,
    );
    workbook.set_calculation(Calculation::Manual).unwrap();
    workbook
        .sheet_mut("Sheet1")
        .unwrap()
        .set_value("A1", 6.0)
        .unwrap();
    workbook.set_calculation(Calculation::Automatic).unwrap();
    let part = crate::support::part_text(&workbook.to_bytes().unwrap(), "xl/workbook.xml");
    assert!(
        part.contains(r#"fullCalcOnLoad="1""#) && !part.contains("calcMode"),
        "{part}"
    );
}
