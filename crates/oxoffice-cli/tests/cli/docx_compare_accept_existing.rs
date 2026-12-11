//! `oxoffice docx compare` of a file that already holds tracked changes: the
//! refusal names `--accept-existing`, and with it the result says what it
//! accepted, on stderr and in the JSON record.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn oxoffice(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args(["docx", "compare"])
        .args(args)
        .args([
            "--author",
            "Reviewer",
            "--timestamp",
            "2026-12-11T09:00:00Z",
        ])
        .output()
        .unwrap()
}

fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let mut doc = oxoffice_docx::Document::new();
    doc.add_paragraph(text);
    let path = dir.join(name);
    doc.save(&path).unwrap();
    path
}

#[test]
fn a_reviewed_original_is_refused_naming_the_option_and_compared_with_it() {
    let dir = std::env::temp_dir().join(format!(
        "oxoffice-cli-accept-existing-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let v1 = write(&dir, "v1.docx", "Kept clause.");
    let v2 = write(&dir, "v2.docx", "Kept clause amended.");
    let v3 = write(&dir, "v3.docx", "Kept clause amended twice.");
    let reviewed = path("reviewed.docx");
    let first = oxoffice(&[
        v1.to_str().unwrap(),
        v2.to_str().unwrap(),
        "--granularity",
        "word",
        "-o",
        &reviewed,
    ]);
    assert!(first.status.success(), "{first:?}");

    let refused = oxoffice(&[&reviewed, v3.to_str().unwrap(), "-o", &path("refused.docx")]);
    assert!(!refused.status.success());
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(stderr.contains("--accept-existing"), "{stderr}");
    assert!(!dir.join("refused.docx").exists());

    let output = oxoffice(&[
        &reviewed,
        v3.to_str().unwrap(),
        "--accept-existing",
        "--granularity",
        "word",
        "--json",
        "-o",
        &path("out.docx"),
    ]);
    assert!(output.status.success(), "{output:?}");
    let record: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(record["options"]["accept_existing"], true);
    let messages: Vec<_> = record["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|note| note["message"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(
        messages[0].starts_with("accepted ")
            && messages[0].ends_with("of the original before comparing"),
        "{messages:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}
