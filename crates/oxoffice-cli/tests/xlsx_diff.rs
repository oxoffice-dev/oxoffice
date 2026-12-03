//! `oxoffice xlsx diff` prints the changes between two workbooks as text or
//! schema-1 JSON, and with `--exit-code` says whether they differ.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

fn corpus(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus/files")
        .join(name)
}

fn diff(old: &str, new: &str, args: &[&str]) -> (Option<i32>, String) {
    let (old, new) = (corpus(old), corpus(new));
    let paths = [old.to_str().unwrap(), new.to_str().unwrap()];
    xlsx(&[&["diff"], &paths[..], args].concat())
}

/// `oxoffice xlsx` with these arguments: its exit code and its output.
fn xlsx(args: &[&str]) -> (Option<i32>, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .arg("xlsx")
        .args(args)
        .output()
        .expect("oxoffice runs");
    (
        output.status.code(),
        String::from_utf8(output.stdout).expect("UTF-8"),
    )
}

#[test]
fn diff_lists_the_changes_and_its_exit_code_says_whether_they_differ() {
    let (code, text) = diff(
        "excel/budget.xlsx",
        "libreoffice/budget.xlsx",
        &["--exit-code"],
    );
    assert_eq!(code, Some(1));
    assert!(text.starts_with("## Budget\nG9  value  "), "{text}");
    assert!(text.contains("F13  value  949531.332 -> 949531.33  (recalculated)"));

    let (code, json) = diff("excel/budget.xlsx", "libreoffice/budget.xlsx", &["--json"]);
    assert_eq!(code, Some(0));
    let record: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(record["schema"], 1);
    assert_eq!(record["summary"]["cells"], 4);
    assert_eq!(record["cells"][1]["ref"], "F13");
    assert_eq!(record["cells"][1]["recalculated"], true);

    let (code, text) = diff(
        "excel/budget.xlsx",
        "excel/budget.xlsx",
        &["--exit-code", "--sheet", "2"],
    );
    assert_eq!(code, Some(0));
    assert!(text.starts_with("0 sheet, 0 cell"), "{text}");
}

#[test]
fn diff_form_adds_the_changes_of_form_to_the_text_and_the_json() {
    let (old, new) = ("excel/budget.xlsx", "libreoffice/budget.xlsx");
    let (code, text) = diff(old, new, &["--form", "--sheet", "Budget"]);
    assert_eq!(code, Some(0));
    for line in [
        "sheet  format changed  default_column_width 8.14 -> 7.86\n",
        "4:11  row changed  height 15.0 -> 16.4\n",
        "J4:J11  validation changed  value2 null -> \"0\"\n",
    ] {
        assert!(text.contains(line), "{line}in\n{text}");
    }

    let (_, json) = diff(old, new, &["--form", "--json"]);
    let record: Value = serde_json::from_str(&json).unwrap();
    let listed = record["form"].as_array().unwrap().len();
    assert!(listed > 0 && record["summary"]["form"] == listed);
    let first = &record["form"][0];
    let keys: Vec<&str> = first
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys, ["changes", "kind", "part", "ref", "sheet"]);
    assert_eq!(
        first["changes"]["default_column_width"],
        serde_json::json!([8.14, 7.86])
    );

    // Without --form, the form is neither listed nor counted.
    let (_, json) = diff(old, new, &["--json"]);
    let record: Value = serde_json::from_str(&json).unwrap();
    assert!(record.get("form").is_none() && record["summary"].get("form").is_none());
    let (code, _) = diff(old, old, &["--form", "--exit-code"]);
    assert_eq!(code, Some(0));
}

#[test]
fn a_change_of_form_alone_counts_in_the_exit_code_only_under_form() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("xlsx-diff-form");
    std::fs::create_dir_all(&dir).unwrap();
    let (old, new) = (dir.join("old.xlsx"), dir.join("new.xlsx"));
    let (old, new) = (old.to_str().unwrap(), new.to_str().unwrap());
    assert_eq!(xlsx(&["new", "-o", old, "--force"]).0, Some(0));
    let hide = ["columns", old, "C", "hide", "-o", new, "--force"];
    assert_eq!(xlsx(&hide).0, Some(0));

    let compare = |args: &[&str]| xlsx(&[&["diff", old, new], args].concat());
    let (code, text) = compare(&["--form", "--exit-code"]);
    assert_eq!(code, Some(1), "{text}");
    assert_eq!(
        text,
        "## Sheet1\nC  column changed  hidden false -> true\n\
         0 sheet, 0 cell, 0 comment, 0 merge, 0 row and 1 form changes\n"
    );
    assert_eq!(compare(&["--exit-code"]).0, Some(0));
}
