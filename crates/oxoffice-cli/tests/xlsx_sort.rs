//! `oxoffice xlsx sort` orders the rows of a range, a table or the sheet's
//! filter by columns, and so does `edit`; a refusal writes nothing.

use std::fs;
use std::process::Command;

use serde_json::Value;

fn oxoffice(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .arg("xlsx")
        .args(args)
        .output()
        .expect("oxoffice runs")
}

fn run(args: &[&str]) -> std::process::Output {
    let output = oxoffice(args);
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

/// `ref=formula-or-value` of the cells of a workbook, as `text --json` gives them.
fn cells(file: &str) -> Vec<String> {
    let record: Value = serde_json::from_slice(&run(&["text", file, "--json"]).stdout).unwrap();
    record["sheets"][0]["cells"]
        .as_array()
        .unwrap()
        .iter()
        .map(|cell| {
            let content = cell["formula"]
                .as_str()
                .map(|formula| format!("={formula}"))
                .unwrap_or_else(|| cell["value"].to_string());
            format!("{}{}", cell["ref"].as_str().unwrap(), content)
        })
        .collect()
}

#[test]
fn sort_orders_the_rows_by_a_column_or_a_header_and_edit_does_the_same() {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-xlsx-sort-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    run(&["new", "-o", &path("a.xlsx")]);
    let map = path("edits.json");
    fs::write(
        &map,
        r#"[{"cell": "A1", "value": "Name"}, {"cell": "B1", "value": "Qty"}, {"cell": "C1", "value": "Double"},
            {"cell": "A2", "value": "pear"}, {"cell": "B2", "value": 25}, {"cell": "C2", "formula": "B2*2"},
            {"cell": "A3", "value": "apple"}, {"cell": "B3", "value": 40}, {"cell": "C3", "formula": "B3*2"},
            {"cell": "A4", "value": "fig"}, {"cell": "B4", "value": 7}, {"cell": "C4", "formula": "B4*2"}]"#,
    )
    .unwrap();
    run(&[
        "edit",
        &path("a.xlsx"),
        "--map",
        &map,
        "-o",
        &path("b.xlsx"),
    ]);
    let before = cells(&path("b.xlsx"));
    assert_eq!(
        before.iter().filter(|cell| cell.starts_with('A')).count(),
        4
    );

    let output = run(&[
        "sort",
        &path("b.xlsx"),
        "A1:C4",
        "--header",
        "--by",
        "name=qty:desc",
        "-o",
        &path("c.xlsx"),
        "--json",
    ]);
    let written: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        (written["moved"].as_u64(), written["rows"].as_u64()),
        (Some(2), Some(3))
    );
    let sorted = cells(&path("c.xlsx"));
    assert_ne!(sorted, before);
    // Qty from the largest: apple 40, pear 25, fig 7; the formulas read their own row.
    assert!(
        sorted
            .iter()
            .any(|cell| cell.starts_with("A2") && cell.contains("apple")),
        "{sorted:?}"
    );
    assert!(
        sorted
            .iter()
            .any(|cell| cell.starts_with("A4") && cell.contains("fig")),
        "{sorted:?}"
    );
    assert!(
        sorted.contains(&"C2=B2*2".to_owned()) && sorted.contains(&"C4=B4*2".to_owned()),
        "{sorted:?}"
    );

    // The edit map sorts the same way, the other way round.
    fs::write(
        &map,
        r#"[{"sort": "A1:C4", "by": [{"column": "A"}], "header": true}]"#,
    )
    .unwrap();
    run(&[
        "edit",
        &path("c.xlsx"),
        "--map",
        &map,
        "-o",
        &path("d.xlsx"),
    ]);
    let by_name = cells(&path("d.xlsx"));
    assert!(
        by_name
            .iter()
            .any(|cell| cell.starts_with("A2") && cell.contains("apple"))
    );
    assert!(
        by_name
            .iter()
            .any(|cell| cell.starts_with("A3") && cell.contains("fig"))
    );

    // A key outside the range is refused and nothing is written.
    let refused = oxoffice(&[
        "sort",
        &path("b.xlsx"),
        "A1:B4",
        "--header",
        "--by",
        "D",
        "-o",
        &path("e.xlsx"),
    ]);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("column D is outside the block"));
    assert!(!dir.join("e.xlsx").exists());
}

/// A formula column written by oxoffice is current when the file is opened
/// again: `sort` and `filter where` read it without a `calc` in between.
#[test]
fn a_saved_formula_column_sorts_and_filters_after_reopening() {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-xlsx-fresh-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    run(&["new", "-o", &path("a.xlsx")]);
    let map = path("edits.json");
    fs::write(
        &map,
        r#"[{"cell": "A1", "value": "Qty"}, {"cell": "B1", "value": "Double"},
            {"cell": "A2", "value": 25}, {"cell": "B2", "formula": "A2*2"},
            {"cell": "A3", "value": 40}, {"cell": "B3", "formula": "A3*2"},
            {"cell": "A4", "value": 7}, {"cell": "B4", "formula": "A4*2"}]"#,
    )
    .unwrap();
    run(&[
        "edit",
        &path("a.xlsx"),
        "--map",
        &map,
        "-o",
        &path("b.xlsx"),
    ]);
    // A save that calculates nothing in between keeps the values fresh.
    run(&[
        "filter",
        &path("b.xlsx"),
        "set",
        "A1:B4",
        "-o",
        &path("b2.xlsx"),
    ]);
    let filtered = run(&[
        "filter",
        &path("b2.xlsx"),
        "where",
        "--header",
        "double",
        "--gt",
        "20",
        "-o",
        &path("c.xlsx"),
        "--json",
    ]);
    let written: Value = serde_json::from_slice(&filtered.stdout).unwrap();
    assert_eq!(written["shown"].as_u64(), Some(2));
    run(&[
        "sort",
        &path("c.xlsx"),
        "A1:B4",
        "--header",
        "--by",
        "name=double:desc",
        "-o",
        &path("d.xlsx"),
    ]);
    let sorted = cells(&path("d.xlsx"));
    assert!(sorted.iter().any(|cell| cell == "A240.0"), "{sorted:?}");
}

/// A workbook whose values are current when opened (calculated by `calc`, or
/// straight from Excel) stays current through a save that changes none.
#[test]
fn values_current_at_open_stay_current_through_a_save_that_changes_none() {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-xlsx-open-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let excel = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/corpus/files/excel/budget.xlsx"
    );
    run(&["calc", excel, "-o", &path("calculated.xlsx")]);
    for (start, from) in [
        ("calculated", path("calculated.xlsx")),
        ("excel", excel.to_owned()),
    ] {
        let set = path(&format!("{start}-set.xlsx"));
        run(&["sheet", &from, "add", "Notes", "-o", &set]);
        let out = oxoffice(&[
            "filter",
            &set,
            "where",
            "F",
            "--gt",
            "50000",
            "-o",
            &path(&format!("{start}-where.xlsx")),
        ]);
        assert!(
            out.status.success(),
            "{start}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
