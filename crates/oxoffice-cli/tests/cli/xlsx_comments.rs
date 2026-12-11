//! `oxoffice xlsx comment` and the comment entries of `edit` write notes
//! and threads, which `comments --json` reads back.

use std::fs;
use std::process::{Command, Output};

use serde_json::Value;

fn oxoffice(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .arg("xlsx")
        .args(args)
        .output()
        .expect("oxoffice runs")
}

fn comments(file: &std::path::Path) -> Vec<Value> {
    let output = oxoffice(&["comments", file.to_str().unwrap(), "--json"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let record: Value = serde_json::from_slice(&output.stdout).unwrap();
    record["sheets"][0]["comments"].as_array().unwrap().clone()
}

#[test]
fn a_note_and_a_thread_are_written_by_the_command_and_by_the_edit_map() {
    let dir =
        std::env::temp_dir().join(format!("oxoffice-cli-xlsx-comments-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let run = |args: &[&str]| {
        let output = oxoffice(args);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    run(&["new", "-o", &path("0.xlsx")]);
    run(&[
        "comment",
        &path("0.xlsx"),
        "add",
        "B2",
        "Check",
        "--author",
        "Ann",
        "--width",
        "300",
        "--height",
        "150",
        "-o",
        &path("1.xlsx"),
    ]);
    run(&[
        "comment",
        &path("1.xlsx"),
        "thread",
        "C3",
        "Why?",
        "--author",
        "Ann",
        "--at",
        "2026-11-24 09:10",
        "-o",
        &path("2.xlsx"),
    ]);
    fs::write(
        path("map.json"),
        r#"[{"reply": "C3", "text": "Because", "author": "Bob", "at": "2026-11-24 09:20"},
            {"resolve": "C3"}, {"edit_comment": "B2", "text": "Checked"},
            {"comment": "D4", "text": "More", "thread": true, "at": "2026-11-24T10:00:00",
             "width": 96, "height": 45.5}]"#,
    )
    .unwrap();
    run(&[
        "edit",
        &path("2.xlsx"),
        "--map",
        &path("map.json"),
        "-o",
        &path("3.xlsx"),
    ]);
    let found = comments(std::path::Path::new(&path("3.xlsx")));
    let summary: Vec<String> = found
        .iter()
        .map(|c| format!("{} {} {} {}", c["ref"], c["kind"], c["text"], c["resolved"]))
        .collect();
    assert_eq!(
        summary,
        [
            "\"B2\" \"note\" \"Checked\" false",
            "\"C3\" \"thread\" \"Why?\" true",
            "\"D4\" \"thread\" \"More\" false"
        ]
    );
    assert_eq!(found[1]["replies"][0]["text"], "Because");
    // The boxes of the note and of the thread's copy have their size.
    let mut zip =
        zip::ZipArchive::new(std::io::Cursor::new(fs::read(path("3.xlsx")).unwrap())).unwrap();
    let mut vml = String::new();
    std::io::Read::read_to_string(
        &mut zip.by_name("xl/drawings/vmlDrawing1.vml").unwrap(),
        &mut vml,
    )
    .unwrap();
    assert!(vml.contains("width:300pt;height:150pt"), "{vml}");
    assert!(vml.contains("width:96pt;height:45.5pt"), "{vml}");
    // A box takes a width and a height, on add and thread only.
    let half = oxoffice(&[
        "comment",
        &path("0.xlsx"),
        "add",
        "B2",
        "Check",
        "--width",
        "300",
        "-o",
        &path("6.xlsx"),
    ]);
    assert!(!half.status.success());
    assert!(String::from_utf8_lossy(&half.stderr).contains("a width and a height"));
    assert!(!dir.join("6.xlsx").exists());
    // A comment on a cell that has none is refused, nothing written.
    let refused = oxoffice(&[
        "comment",
        &path("3.xlsx"),
        "remove",
        "Z9",
        "-o",
        &path("4.xlsx"),
    ]);
    assert!(!refused.status.success());
    assert!(!dir.join("4.xlsx").exists());
    // A date goes with a thread or a reply only; resolve takes no text.
    let at = oxoffice(&[
        "comment",
        &path("3.xlsx"),
        "resolve",
        "C3",
        "--at",
        "2026-11-24 09:00",
        "-o",
        &path("5.xlsx"),
    ]);
    let text = oxoffice(&[
        "comment",
        &path("3.xlsx"),
        "remove",
        "B2",
        "words",
        "-o",
        &path("5.xlsx"),
    ]);
    assert!(!at.status.success() && !text.status.success());
    assert!(!dir.join("5.xlsx").exists());
}

#[test]
fn a_thread_google_sheets_saved_as_a_note_is_listed_and_answered() {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-xlsx-google-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let run = |args: &[&str]| {
        let output = oxoffice(args);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    // The text Google writes, in a note.
    let saved = "======\nID#doco.A\nJane Doe    (2026-12-02 15:15:40)\nWhy?\n------\nID#doco.B\nJohn Roe    (2026-12-02 15:21:55)\nBecause";
    run(&["new", "-o", &path("0.xlsx")]);
    run(&[
        "comment",
        &path("0.xlsx"),
        "add",
        "B2",
        saved,
        "-o",
        &path("1.xlsx"),
    ]);
    let listed = "Sheet1!B2 (thread) Jane Doe: Why?\n  reply John Roe: Because\n";
    assert_eq!(run(&["comments", &path("1.xlsx")]), listed);
    let repair = |from: &str, to: &str| {
        let output = run(&["repair-threads", &path(from), "-o", &path(to), "--json"]);
        let output: serde_json::Value = serde_json::from_str(&output).unwrap();
        output["repaired"].clone()
    };
    assert_eq!(repair("1.xlsx", "repaired.xlsx"), 1);
    assert_eq!(repair("repaired.xlsx", "again.xlsx"), 0);
    assert_eq!(run(&["comments", &path("repaired.xlsx")]), listed);
    run(&[
        "comment",
        &path("1.xlsx"),
        "reply",
        "B2",
        "Thanks",
        "--author",
        "Ann",
        "-o",
        &path("2.xlsx"),
    ]);
    assert_eq!(
        run(&["comments", &path("2.xlsx")]),
        format!("{listed}  reply Ann: Thanks\n")
    );
    let found = comments(std::path::Path::new(&path("2.xlsx")));
    assert_eq!(found[0]["date"], "2026-12-02T15:15:40.00");
    let mut zip =
        zip::ZipArchive::new(std::io::Cursor::new(fs::read(path("2.xlsx")).unwrap())).unwrap();
    assert!(
        zip.by_name("xl/threadedComments/threadedComment1.xml")
            .is_ok()
    );
}
