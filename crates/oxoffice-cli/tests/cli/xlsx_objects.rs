//! `oxoffice xlsx names` and `tables`, and the edit map that writes names,
//! tables, validations and conditional formats; a refusal writes nothing.

use std::fs;
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::{Value, json};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "oxoffice-cli-xlsx-objects-{}-{name}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch folder");
    dir
}

fn oxoffice(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .arg("xlsx")
        .args(args)
        .output()
        .expect("oxoffice runs")
}

fn styles_of(workbook: &PathBuf) -> String {
    let mut zip = zip::ZipArchive::new(Cursor::new(fs::read(workbook).unwrap())).unwrap();
    let mut text = String::new();
    zip.by_name("xl/styles.xml")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

fn json_of(args: &[&str]) -> Value {
    let output = oxoffice(args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn names_tables_validations_and_formats_are_written_from_the_edit_map_and_listed() {
    let dir = scratch("map");
    let book = dir.join("book.xlsx");
    let edited = dir.join("edited.xlsx");
    let new = oxoffice(&["new", "--sheet", "Data", "-o", book.to_str().unwrap()]);
    assert!(new.status.success());
    let map = dir.join("edits.json");
    fs::write(
        &map,
        r#"[
          {"cell": "A1", "value": "Name"}, {"cell": "B1", "value": "Qty"},
          {"cell": "A2", "value": "a"}, {"cell": "B2", "value": 3},
          {"cell": "A3", "value": "b"}, {"cell": "B3", "value": -1},
          {"define_name": "Rate", "refers_to": "Data!$B$2"},
          {"add_table": "Sales", "range": "A1:B3", "totals_row": true},
          {"rename_table_column": "Sales", "from": "Qty", "to": "Quantity"},
          {"table_total": "Sales", "column": "Quantity", "function": "average"},
          {"validation": "D2:D9", "type": "whole", "between": [0, 500], "error_title": "Range"},
          {"conditional_format": "B2:B3", "rule": "cellIs", "operator": "lessThan",
           "value": "0", "stop_if_true": true, "style": {"bold": true, "fill": "FFC7CE",
                                   "border_bottom": "thin", "border_bottom_color": "C00000"}},
          {"conditional_format": "B2:B3", "rule": "iconSet", "icons": "3Arrows", "thresholds": [40, 70]},
          {"conditional_format": "B2:B3", "rule": "colorScale", "colors": ["63BE7B", "FFFFFF", "F8696B"],
           "thresholds": ["min", 0, 3], "threshold_type": "num"},
          {"conditional_format": "B2:B3", "rule": "dataBar", "color": "8EA9DB", "thresholds": [0, 1],
           "threshold_type": "num"}
        ]"#,
    )
    .unwrap();
    let run = oxoffice(&[
        "edit",
        book.to_str().unwrap(),
        "--map",
        map.to_str().unwrap(),
        "-o",
        edited.to_str().unwrap(),
    ]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );

    let names = json_of(&["names", "--json", edited.to_str().unwrap()]);
    assert_eq!(names["names"][0]["name"], "Rate");
    assert_eq!(names["names"][0]["refers_to"], "Data!$B$2");
    let tables = json_of(&["tables", "--json", edited.to_str().unwrap()]);
    let table = &tables["tables"][0];
    assert_eq!(
        (table["name"].as_str(), table["range"].as_str()),
        (Some("Sales"), Some("A1:B4"))
    );
    assert_eq!(table["columns"][1]["name"], "Quantity");
    assert_eq!(table["columns"][1]["total"], "average");
    let inspect = json_of(&["inspect", "--json", edited.to_str().unwrap()]);
    let objects = &inspect["sheets"][0]["objects"];
    assert_eq!(objects["validations"][0]["range"], "D2:D9");
    assert_eq!(objects["conditional_formats"][0]["rule"], "cellIs");
    assert_eq!(objects["conditional_formats"][1]["icons"], "3Arrows");
    assert_eq!(objects["conditional_formats"][1]["thresholds"][1], "70");
    assert_eq!(objects["conditional_formats"][0]["style"]["fill"], "FFC7CE");
    assert_eq!(objects["conditional_formats"][0]["stop_if_true"], true);
    assert_eq!(objects["conditional_formats"][1]["stop_if_true"], false);
    let scale = &objects["conditional_formats"][2];
    assert_eq!(
        (&scale["threshold_type"], &scale["thresholds"]),
        (&json!("num"), &json!(["min", "0", "3"]))
    );
    assert_eq!(
        objects["conditional_formats"][3]["thresholds"],
        json!(["0", "1"])
    );
    // One side of the border, as a cell's style takes it.
    assert!(
        styles_of(&edited)
            .contains(r#"<border><bottom style="thin"><color rgb="FFC00000"/></bottom></border>"#)
    );
    let text = oxoffice(&["tables", edited.to_str().unwrap()]);
    assert!(String::from_utf8_lossy(&text.stdout).starts_with("Sales (Data!A1:B4, totals row)"));

    // A refused entry is named, and nothing is written.
    let refused = dir.join("refused.xlsx");
    fs::write(&map, r#"[{"define_name": "A1", "refers_to": "Data!$B$2"}]"#).unwrap();
    let run = oxoffice(&[
        "edit",
        book.to_str().unwrap(),
        "--map",
        map.to_str().unwrap(),
        "-o",
        refused.to_str().unwrap(),
    ]);
    assert!(!run.status.success());
    let message = String::from_utf8_lossy(&run.stderr);
    assert!(
        message.contains("entry 0") && message.contains("cell reference"),
        "{message}"
    );
    assert!(!refused.exists());
}
