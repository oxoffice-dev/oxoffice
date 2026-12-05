//! `oxoffice docx diff --form` adds the changes of form where the text did
//! not change; without it the text, the JSON and the exit code are as before.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use oxoffice_docx::Document;
use serde_json::Value;

/// Two files with the same text, the second with a bold word.
fn files(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "oxoffice-cli-diff-form-{}-{name}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mut old = Document::new();
    old.add_paragraph("Hello brave world");
    let mut new = Document::new();
    let mut paragraph = new.add_paragraph("");
    paragraph.add_run("Hello ");
    paragraph.add_run("brave").set_bold(true);
    paragraph.add_run(" world");
    old.save(dir.join("old.docx")).unwrap();
    new.save(dir.join("new.docx")).unwrap();
    (dir.join("old.docx"), dir.join("new.docx"), dir)
}

fn diff(old: &PathBuf, new: &PathBuf, args: &[&str]) -> (Option<i32>, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args(["docx", "diff"])
        .arg(old)
        .arg(new)
        .args(args)
        .output()
        .expect("oxoffice runs");
    (
        output.status.code(),
        String::from_utf8(output.stdout).unwrap(),
    )
}

#[test]
fn form_is_opt_in_in_the_text_the_json_and_the_exit_code() {
    let (old, new, dir) = files("opt-in");

    let (code, text) = diff(&old, &new, &["--exit-code"]);
    assert_eq!(code, Some(0), "{text}");
    assert!(
        text.contains("(no differences in paragraph text)"),
        "{text}"
    );
    let (_, json) = diff(&old, &new, &["--json"]);
    let record: Value = serde_json::from_str(&json).unwrap();
    assert!(record.get("form").is_none() && record.get("form_changes").is_none());

    let (code, text) = diff(&old, &new, &["--form", "--exit-code"]);
    assert_eq!(code, Some(1), "{text}");
    assert!(
        text.contains("form:\n[1] chars 6-11  bold false -> true\n"),
        "{text}"
    );
    assert!(
        text.contains("0 paragraph(s) changed, 0 added, 0 removed, 1 form change(s)."),
        "{text}"
    );
    let (_, json) = diff(&old, &new, &["--form", "--json"]);
    let record: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(record["form_changes"], 1);
    let change = &record["form"][0];
    assert_eq!(
        (
            change["part"].as_str(),
            change["start"].as_u64(),
            change["end"].as_u64()
        ),
        (Some("run"), Some(6), Some(11))
    );
    assert_eq!(change["changes"]["bold"], serde_json::json!([false, true]));
    let _ = fs::remove_dir_all(dir);
}
