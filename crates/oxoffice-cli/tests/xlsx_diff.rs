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
    let output = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args(["xlsx", "diff"])
        .arg(corpus(old))
        .arg(corpus(new))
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
