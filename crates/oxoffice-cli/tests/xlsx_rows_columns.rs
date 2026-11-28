//! `oxoffice xlsx insert-rows`, `delete-rows`, `insert-columns` and
//! `delete-columns` change the grid of a sheet, every reference following,
//! and so does `edit`; a refusal writes nothing.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::{Value, json};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "oxoffice-cli-xlsx-rows-{}-{name}",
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

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// The formulas of a workbook's cells as `text --json` gives them.
fn formulas(file: &std::path::Path) -> Vec<String> {
    let output = oxoffice(&["text", file.to_str().unwrap(), "--json"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let record: Value = serde_json::from_slice(&output.stdout).unwrap();
    record["sheets"][0]["cells"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|cell| {
            Some(format!(
                "{}={}",
                cell["ref"].as_str()?,
                cell["formula"].as_str()?
            ))
        })
        .collect()
}

#[test]
fn rows_and_columns_are_inserted_and_deleted_with_their_references_and_a_refusal_writes_nothing() {
    let dir = scratch("grid");
    let path = |name: &str| dir.join(name);
    let set = |from: &str, to: &str, cell: &str, formula: &str| {
        let out = oxoffice(&[
            "set",
            path(from).to_str().unwrap(),
            cell,
            formula,
            "--formula",
            "-o",
            path(to).to_str().unwrap(),
        ]);
        assert!(out.status.success(), "{}", stderr(&out));
    };
    let new = oxoffice(&["new", "-o", path("0.xlsx").to_str().unwrap()]);
    assert!(new.status.success(), "{}", stderr(&new));
    set("0.xlsx", "1.xlsx", "A1", "SUM(B3:B5)+C3");
    let run = |input: &str, command: &str, span: &str, output: &str| {
        oxoffice(&[
            command,
            path(input).to_str().unwrap(),
            span,
            "-o",
            path(output).to_str().unwrap(),
        ])
    };
    let inserted = run("1.xlsx", "insert-rows", "4:5", "2.xlsx");
    assert!(inserted.status.success(), "{}", stderr(&inserted));
    assert_eq!(formulas(&path("2.xlsx")), ["A1=SUM(B3:B7)+C3"]);
    let columns = run("2.xlsx", "insert-columns", "B", "3.xlsx");
    assert!(columns.status.success(), "{}", stderr(&columns));
    assert_eq!(formulas(&path("3.xlsx")), ["A1=SUM(C3:C7)+D3"]);
    let deleted = run("3.xlsx", "delete-rows", "3", "4.xlsx");
    assert!(deleted.status.success(), "{}", stderr(&deleted));
    assert_eq!(formulas(&path("4.xlsx")), ["A1=SUM(C3:C6)+#REF!"]);
    let removed = run("4.xlsx", "delete-columns", "C:D", "5.xlsx");
    assert!(removed.status.success(), "{}", stderr(&removed));
    assert_eq!(formulas(&path("5.xlsx")), ["A1=SUM(#REF!)+#REF!"]);
    // Refused: a span that is not rows, and nothing is written.
    let refused = run("1.xlsx", "insert-rows", "C", "6.xlsx");
    assert!(!refused.status.success());
    assert!(!path("6.xlsx").exists(), "{}", stderr(&refused));
}

#[test]
fn an_edit_map_inserts_and_deletes_rows_and_columns() {
    let dir = scratch("edit");
    let input = dir.join("in.xlsx");
    let new = oxoffice(&["new", "-o", input.to_str().unwrap()]);
    assert!(new.status.success(), "{}", stderr(&new));
    let map = dir.join("map.json");
    fs::write(
        &map,
        json!([
            {"cell": "A1", "formula": "B2+C3"},
            {"insert_rows": "2"},
            {"insert_columns": "C:C"},
            {"delete_rows": "1"},
        ])
        .to_string(),
    )
    .unwrap();
    let out = dir.join("out.xlsx");
    let edited = oxoffice(&[
        "edit",
        input.to_str().unwrap(),
        "--map",
        map.to_str().unwrap(),
        "-o",
        out.to_str().unwrap(),
    ]);
    assert!(edited.status.success(), "{}", stderr(&edited));
    // The cell with the formula went with the first row.
    assert!(formulas(&out).is_empty());
}

#[test]
fn diff_aligns_the_rows_inserted_between_two_versions_unless_told_not_to() {
    let dir = scratch("diff");
    let path = |name: &str| dir.join(name);
    let run = |args: &[&str]| {
        let out = oxoffice(args);
        assert!(
            out.status.success() || out.status.code() == Some(1),
            "{}",
            stderr(&out)
        );
        out
    };
    run(&["new", "-o", path("old.xlsx").to_str().unwrap()]);
    for (n, (cell, value)) in [("A1", "1"), ("A2", "2"), ("A3", "3"), ("A4", "4")]
        .into_iter()
        .enumerate()
    {
        let (from, to) = (
            if n == 0 {
                "old.xlsx".to_owned()
            } else {
                format!("s{n}.xlsx")
            },
            format!("s{}.xlsx", n + 1),
        );
        run(&[
            "set",
            path(&from).to_str().unwrap(),
            cell,
            value,
            "-o",
            path(&to).to_str().unwrap(),
        ]);
    }
    run(&[
        "insert-rows",
        path("s4.xlsx").to_str().unwrap(),
        "3",
        "-o",
        path("new.xlsx").to_str().unwrap(),
    ]);
    let shown = |args: &[&str]| {
        let (old, new) = (path("s4.xlsx"), path("new.xlsx"));
        let mut all = vec!["diff", old.to_str().unwrap(), new.to_str().unwrap()];
        all.extend_from_slice(args);
        String::from_utf8(run(&all).stdout).unwrap()
    };
    let aligned = shown(&[]);
    assert!(aligned.contains("3  rows_inserted"), "{aligned}");
    assert!(aligned.contains("0 cell"), "{aligned}");
    let plain = shown(&["--align", "none"]);
    assert!(
        !plain.contains("rows_inserted") && plain.contains("A4"),
        "{plain}"
    );
}
