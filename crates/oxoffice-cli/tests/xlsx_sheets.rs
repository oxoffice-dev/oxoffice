//! `oxoffice xlsx sheet` adds, renames, removes, moves, hides and shows
//! sheets, every reference following, and `oxoffice xlsx edit` does the same
//! from its map; a refusal writes nothing.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "oxoffice-cli-xlsx-sheets-{}-{name}",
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

/// The sheets of a workbook as `name` or `name (state)`, in tab order.
fn sheets(workbook: &Path) -> Vec<String> {
    let output = oxoffice(&["inspect", "--json", workbook.to_str().unwrap()]);
    assert!(output.status.success(), "{}", stderr(&output));
    let record: Value = serde_json::from_slice(&output.stdout).unwrap();
    record["sheets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|sheet| {
            let name = sheet["name"].as_str().unwrap();
            match sheet["state"].as_str() {
                Some("visible") | None => name.to_owned(),
                Some(state) => format!("{name} ({state})"),
            }
        })
        .collect()
}

#[test]
fn sheets_are_added_renamed_moved_hidden_shown_and_removed_with_a_refusal_writing_nothing() {
    let dir = scratch("sheet");
    let path = |name: &str| dir.join(name);
    let run = |input: &str, args: &[&str], output: &str| {
        let file = path(input);
        let mut all = vec!["sheet", file.to_str().unwrap()];
        all.extend_from_slice(args);
        let out = path(output);
        all.extend(["-o", out.to_str().unwrap()]);
        oxoffice(&all)
    };
    let new = oxoffice(&[
        "new",
        "--sheet",
        "Data",
        "--sheet",
        "Other",
        "-o",
        path("0.xlsx").to_str().unwrap(),
    ]);
    assert!(new.status.success(), "{}", stderr(&new));
    let set = oxoffice(&[
        "set",
        path("0.xlsx").to_str().unwrap(),
        "A1",
        "Other!B2*2",
        "--formula",
        "-o",
        path("1.xlsx").to_str().unwrap(),
    ]);
    assert!(set.status.success(), "{}", stderr(&set));

    let steps: [(&str, &[&str], &[&str]); 6] = [
        (
            "add",
            &["add", "Summary", "--at", "1"],
            &["Summary", "Data", "Other"],
        ),
        (
            "rename",
            &["rename", "Other", "Q1 data"],
            &["Summary", "Data", "Q1 data"],
        ),
        (
            "move",
            &["move", "Q1 data", "--to", "1"],
            &["Q1 data", "Summary", "Data"],
        ),
        (
            "hide",
            &["hide", "2"],
            &["Q1 data", "Summary (hidden)", "Data"],
        ),
        (
            "show",
            &["show", "Summary"],
            &["Q1 data", "Summary", "Data"],
        ),
        ("remove", &["remove", "Summary"], &["Q1 data", "Data"]),
    ];
    for (index, (case, args, expected)) in steps.iter().enumerate() {
        let (input, output) = (format!("{}.xlsx", index + 1), format!("{}.xlsx", index + 2));
        let out = run(&input, args, &output);
        assert!(out.status.success(), "{case}: {}", stderr(&out));
        assert_eq!(sheets(&path(&output)), *expected, "{case}");
    }
    // The formula followed the rename.
    let cells = oxoffice(&[
        "cells",
        path("7.xlsx").to_str().unwrap(),
        "A1",
        "--sheet",
        "Data",
        "--json",
    ]);
    assert!(cells.status.success(), "{}", stderr(&cells));
    assert!(String::from_utf8_lossy(&cells.stdout).contains("'Q1 data'!B2*2"));

    // A position past the end is told as the command line counts, from 1.
    let past = run("7.xlsx", &["add", "X", "--at", "9"], "refused.xlsx");
    assert!(
        stderr(&past)
            .contains("--at 9 is past the end: the workbook has 2 sheets, numbered from 1"),
        "{}",
        stderr(&past)
    );
    let past = run("7.xlsx", &["move", "Data", "--to", "3"], "refused.xlsx");
    assert!(
        stderr(&past).contains("--to 3 is past the end"),
        "{}",
        stderr(&past)
    );
    // A refusal says why and writes nothing.
    let last = run("7.xlsx", &["remove", "Data"], "8.xlsx");
    assert!(last.status.success(), "{}", stderr(&last));
    let refused = run("8.xlsx", &["remove", "Q1 data"], "refused.xlsx");
    assert!(!refused.status.success());
    assert!(
        stderr(&refused).contains("cannot remove the last sheet"),
        "{}",
        stderr(&refused)
    );
    assert!(!path("refused.xlsx").exists());
}

#[test]
fn an_edit_map_names_sheets_to_rename_remove_move_hide_and_add_at_a_position() {
    let dir = scratch("edit");
    let input = dir.join("in.xlsx");
    let new = oxoffice(&[
        "new",
        "--sheet",
        "A",
        "--sheet",
        "B",
        "--sheet",
        "C",
        "-o",
        input.to_str().unwrap(),
    ]);
    assert!(new.status.success(), "{}", stderr(&new));
    let map = dir.join("map.json");
    let write = |edits: Value| fs::write(&map, edits.to_string()).unwrap();
    let edit = |output: &str| {
        oxoffice(&[
            "edit",
            input.to_str().unwrap(),
            "--map",
            map.to_str().unwrap(),
            "-o",
            dir.join(output).to_str().unwrap(),
        ])
    };
    write(json!([
        {"rename_sheet": {"from": "A", "to": "First"}},
        {"add_sheet": "New", "at": 1},
        {"value": "x", "cell": "A1"},
        {"move_sheet": "C", "to": 1},
        {"sheet_state": 4, "state": "hidden"},
        {"remove_sheet": "New"},
    ]));
    let out = edit("out.xlsx");
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(sheets(&dir.join("out.xlsx")), ["C", "First", "B (hidden)"]);

    write(json!([{"rename_sheet": {"from": "A", "to": "B"}}]));
    let refused = edit("refused.xlsx");
    assert!(!refused.status.success());
    assert!(
        stderr(&refused).contains("entry 0:"),
        "{}",
        stderr(&refused)
    );
    write(json!([{"add_sheet": "X", "at": 9}]));
    let refused = edit("refused.xlsx");
    assert!(
        stderr(&refused)
            .contains("at 9 is past the end: the workbook has 3 sheets, numbered from 1"),
        "{}",
        stderr(&refused)
    );
    write(json!([{"add_sheet": "X", "at": 0}]));
    let refused = edit("refused.xlsx");
    assert!(
        stderr(&refused).contains("at is a position, a number from 1"),
        "{}",
        stderr(&refused)
    );
}
