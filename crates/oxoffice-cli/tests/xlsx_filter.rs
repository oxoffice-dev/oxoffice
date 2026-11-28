//! `oxoffice xlsx filter` puts an autofilter, filters a column and hides the
//! rows that do not pass, and `filter show` reads it back.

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

#[test]
fn filter_commands_hide_rows_and_show_reads_the_criteria_back() {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-xlsx-filter-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let (book, filtered, narrowed, cleared) = (
        path("a.xlsx"),
        path("b.xlsx"),
        path("c.xlsx"),
        path("d.xlsx"),
    );
    run(&["new", "-o", &book]);
    let map = path("edits.json");
    fs::write(
        &map,
        r#"[{"cell": "A1", "value": "Name"}, {"cell": "B1", "value": "Qty"},
            {"cell": "A2", "value": "apple"}, {"cell": "B2", "value": 10},
            {"cell": "A3", "value": "pear"}, {"cell": "B3", "value": 25},
            {"cell": "A4", "value": "apricot"}, {"cell": "B4", "value": 40},
            {"autofilter": "A1:B4"},
            {"filter": "A", "begins": "a"}]"#,
    )
    .unwrap();
    run(&["edit", &book, "--map", &map, "-o", &filtered]);
    let shown: Value =
        serde_json::from_slice(&run(&["filter", &filtered, "show", "--json"]).stdout).unwrap();
    assert_eq!(shown["filter"]["range"], "A1:B4");
    assert_eq!(shown["filter"]["hidden_rows"], serde_json::json!([3]));
    assert_eq!(
        shown["filter"]["columns"][0]["criterion"]["first"]["operator"],
        "BeginsWith"
    );

    // Heading by its text, two comparisons joined; the rows are counted.
    let output = run(&[
        "filter", &filtered, "where", "--header", "qty", "--gt", "15", "--or", "--lt", "11", "-o",
        &narrowed, "--json",
    ]);
    let written: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        (written["shown"].as_u64(), written["hidden"].as_u64()),
        (Some(2), Some(1))
    );
    run(&["filter", &narrowed, "clear", "-o", &cleared]);
    let text = String::from_utf8(run(&["filter", &cleared, "show"]).stdout).unwrap();
    assert!(
        text.contains("A1:B4") && text.contains("hidden rows: "),
        "{text}"
    );

    let refused = oxoffice(&["filter", &cleared, "set", "A1:B4", "-o", &path("e.xlsx")]);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("has a filter: remove it first"));
}
