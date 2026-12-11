//! `oxoffice xlsx calc` checks the cached values of a workbook or writes the
//! computed ones, and `set`, `edit` and `import-csv` calculate what they
//! change unless `--no-calc`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "oxoffice-cli-xlsx-calc-{}-{name}",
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

fn ok(args: &[&str]) -> Output {
    let output = oxoffice(args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn cell(workbook: &Path, reference: &str) -> String {
    let output = ok(&["cells", workbook.to_str().unwrap(), reference, "--json"]);
    let record: Value = serde_json::from_slice(&output.stdout).unwrap();
    record["cells"][0]["text"].as_str().unwrap().to_owned()
}

#[test]
fn a_text_that_reads_as_a_formula_and_a_spill_without_a_range_are_noted_on_stderr() {
    let dir = scratch("notes");
    let book = dir.join("book.xlsx");
    ok(&["new", "-o", book.to_str().unwrap()]);
    let set = |args: &[&str], out: &str| {
        let out = dir.join(out);
        let mut all = vec!["set", book.to_str().unwrap()];
        all.extend_from_slice(args);
        all.extend_from_slice(&["-o", out.to_str().unwrap()]);
        String::from_utf8_lossy(&ok(&all).stderr).into_owned()
    };
    let note = set(&["A1", "=SUM(B1:B3)"], "a.xlsx");
    assert!(
        note.contains("Sheet1!A1") && note.contains("--formula"),
        "{note}"
    );
    // `--text` says the text is meant, and a formula is not a text.
    assert_eq!(set(&["A1", "=SUM(B1:B3)", "--text"], "b.xlsx"), "");
    assert_eq!(set(&["A1", "SUM(B1:B3)", "--formula"], "c.xlsx"), "");
    // A spill that gives no size and is not calculated stays on its cell.
    let note = set(
        &["D1", "SEQUENCE(B1)", "--formula", "--spill", "--no-calc"],
        "d.xlsx",
    );
    assert!(
        note.contains("Sheet1!D1") && note.contains("--spill-range"),
        "{note}"
    );
    assert_eq!(
        set(
            &[
                "D1",
                "SEQUENCE(B1)",
                "--formula",
                "--spill-range",
                "D1:D3",
                "--no-calc"
            ],
            "e.xlsx"
        ),
        ""
    );
}

mod system {
    use super::*;

    #[test]
    fn a_workbook_is_checked_then_written_with_its_computed_values_and_an_edit_follows_them() {
        let dir = scratch("calc");
        let (input, calculated, edited) =
            (dir.join("a.xlsx"), dir.join("b.xlsx"), dir.join("c.xlsx"));
        let map = dir.join("map.json");
        fs::write(
        &map,
        r#"[{"cell": "A1", "value": 2}, {"cell": "B1", "formula": "A1*3"}, {"cell": "C1", "formula": "MYFUNCTION(A1)"}]"#,
    )
    .unwrap();
        ok(&["new", "-o", input.to_str().unwrap()]);
        let written = dir.join("d.xlsx");
        ok(&[
            "edit",
            input.to_str().unwrap(),
            "--map",
            map.to_str().unwrap(),
            "--no-calc",
            "-o",
            written.to_str().unwrap(),
        ]);
        // Not calculated: the check lists the formula, exit status on request.
        let check = oxoffice(&["calc", written.to_str().unwrap(), "--exit-code", "--json"]);
        assert_eq!(check.status.code(), Some(1));
        let record: Value = serde_json::from_slice(&check.stdout).unwrap();
        assert_eq!(record["differences"][0]["cell"], "B1");
        assert_eq!(record["differences"][0]["computed"], "6");
        assert_eq!(record["skipped"][0]["cell"], "C1");
        // Written with the computed values, the workbook checks clean.
        ok(&[
            "calc",
            written.to_str().unwrap(),
            "-o",
            calculated.to_str().unwrap(),
        ]);
        assert_eq!(cell(&calculated, "B1"), "6");
        ok(&["calc", calculated.to_str().unwrap(), "--exit-code"]);
        // An edit calculates what reads the cell, and tells what it cannot.
        let set = ok(&[
            "set",
            calculated.to_str().unwrap(),
            "A1",
            "10",
            "-o",
            edited.to_str().unwrap(),
        ]);
        assert_eq!(cell(&edited, "B1"), "30");
        assert!(
            String::from_utf8_lossy(&set.stderr)
                .contains("1 formula keeps its old value (MYFUNCTION is not computed yet)")
        );
    }
}
