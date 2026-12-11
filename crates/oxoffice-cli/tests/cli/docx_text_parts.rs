//! `oxoffice docx text` reads a range, a section or a search by body index and
//! lists the outline, in plain text and JSON, on the Word report of the corpus.

use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::Value;

fn text(args: &[&str]) -> Output {
    let file =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files/word/report.docx");
    Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args(["docx", "text"])
        .arg(file)
        .args(args)
        .output()
        .expect("oxoffice runs")
}

fn stdout(args: &[&str]) -> String {
    let output = text(args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn json(args: &[&str]) -> Value {
    serde_json::from_str(&stdout(&[args, &["--json"]].concat())).unwrap()
}

#[test]
fn numbered_lines_carry_the_body_index_and_the_style() {
    let lines = stdout(&["--range", "1-3", "--numbered"]);
    let lines = lines.lines().collect::<Vec<_>>();
    assert_eq!(lines.len(), 3);
    assert!(lines[0].starts_with("[1] Summary."), "{lines:?}");
    assert!(
        lines[1].starts_with("[2 Titre1] 1. Highlights"),
        "{lines:?}"
    );
    // A table is one index and each of its rows a line.
    let table = stdout(&["--range", "8", "--numbered"]);
    assert!(
        table.lines().count() > 1 && table.lines().all(|line| line.starts_with("[8 table] ")),
        "{table}"
    );
    // Without a filter the numbered body is followed by the other stories.
    let all = stdout(&["--numbered"]);
    assert!(
        all.starts_with("[0 Titre] ") && all.contains("--- footer"),
        "{all}"
    );
}

#[test]
fn a_section_and_a_search_are_the_same_in_plain_text_and_json() {
    let plain = stdout(&["--section", "3. operations"]);
    assert!(
        plain.starts_with("3. Operations\n") && !plain.contains("Appendix"),
        "{plain}"
    );
    let record = json(&["--section", "3. operations"]);
    assert_eq!(record["selection"]["section"]["body_index"], 12);
    assert_eq!(record["selection"]["range"], serde_json::json!([12, 21]));
    assert_eq!(record["stories"], serde_json::json!([]));
    let indexes = record["paragraphs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["body_index"].as_u64().unwrap())
        .collect::<Vec<_>>();
    assert!(
        indexes.iter().all(|index| (12..=21).contains(index)),
        "{indexes:?}"
    );
    assert!(plain.lines().count() >= 8, "{plain}");

    // grep: matches apart are separated by `--`, as grep does.
    let found = stdout(&["--grep", "Lyon", "--context", "0", "--numbered"]);
    assert!(found.contains("\n--\n"), "{found}");
    let starts = found
        .split("\n--\n")
        .map(|block| block.split(' ').next().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(starts, ["[1]", "[5", "[8"], "{found}");
    let record = json(&["--grep", "lyon", "--ignore-case", "--context", "0"]);
    assert_eq!(
        record["selection"]["matches"],
        serde_json::json!([1, 5, 8]),
        "{record}"
    );
}

#[test]
fn a_range_may_start_with_a_hyphen() {
    let lines = stdout(&["--range", "-1", "--numbered"]);
    assert_eq!(lines.lines().count(), 2, "{lines}");
    assert!(lines.starts_with("[0 Titre] "), "{lines}");
}

#[test]
fn bad_filters_are_refused_with_a_plain_message() {
    for (args, message) in [
        (vec!["--section", "Operation"], "headings that contain it"),
        (vec!["--range", "7-2"], "ends before it starts"),
        (vec!["--range", "9999"], "last body index"),
        (vec!["--range", "a-b"], "is not A-B"),
    ] {
        let output = text(&args);
        assert!(!output.status.success(), "{args:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(message), "{args:?}: {stderr}");
    }
    assert!(!text(&["--numbered", "--json"]).status.success());
    assert!(!text(&["--context", "2"]).status.success());
}

#[test]
fn the_outline_is_the_headings_with_index_level_style_and_page() {
    let plain = stdout(&["--outline"]);
    assert_eq!(plain.lines().count(), 6, "{plain}");
    assert!(
        plain.starts_with("[2 L1 Titre1 p1] 1. Highlights\n"),
        "{plain}"
    );
    assert!(
        plain.contains("  [13 L2 Titre2 p2] 3.1 Support\n"),
        "{plain}"
    );
    let record = json(&["--outline", "--section", "3. Operations"]);
    let headings = record["headings"].as_array().unwrap();
    assert_eq!(headings.len(), 3, "{record}");
    assert_eq!(headings[1]["body_index"], 13);
    assert_eq!(headings[1]["level"], 2);
    assert_eq!(headings[1]["style"], "Titre2");
    assert_eq!(headings[1]["page"], 2);
    assert_eq!(record["page_source"], "deterministic-layout");
}

#[test]
fn json_gives_one_entry_for_paragraphs_a_deleted_mark_joins_inside_a_block_control() {
    use std::io::Cursor;
    let pair = concat!(
        r#"<w:p><w:pPr><w:rPr><w:del w:id="1" w:author="A" w:date="2026-11-21T00:00:00Z"/></w:rPr></w:pPr><w:r><w:t>end</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t>start</w:t></w:r></w:p>"#,
    );
    let control = format!("<w:sdt><w:sdtContent>{pair}</w:sdtContent></w:sdt>");
    let source =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files/word/report.docx");
    let mut package =
        oxoffice_opc::OpcPackage::from_reader(Cursor::new(std::fs::read(source).unwrap())).unwrap();
    let main = String::from_utf8(package.get_part("/word/document.xml").unwrap().to_vec()).unwrap();
    let at = main.rfind("<w:sectPr").unwrap();
    package.set_part(
        "/word/document.xml",
        format!("{}{control}{}", &main[..at], &main[at..]).into_bytes(),
    );
    let path = std::env::temp_dir().join(format!(
        "oxoffice-cli-joined-control-{}.docx",
        std::process::id()
    ));
    package.save(&path).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args(["docx", "text", "--json"])
        .arg(&path)
        .output()
        .expect("oxoffice runs");
    let _ = std::fs::remove_file(&path);
    let record: Value = serde_json::from_slice(&output.stdout).unwrap();
    let entries: Vec<&Value> = record["paragraphs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["text"].as_str().is_some_and(|t| t.ends_with("start")))
        .collect();
    assert_eq!(entries.len(), 1, "{record}");
    assert_eq!(entries[0]["text"], "endstart");
    assert_eq!(
        entries[0]["path"][0]["index"], 1,
        "the last paragraph's path"
    );
    let ends = record["paragraphs"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["text"] == "end")
        .count();
    assert_eq!(ends, 0, "no entry of its own for the joined paragraph");
}
