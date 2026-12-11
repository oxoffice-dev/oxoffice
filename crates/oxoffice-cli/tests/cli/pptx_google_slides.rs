//! `oxoffice pptx check --target google-slides` lists what Google Slides
//! drops, and `oxoffice pptx comment convert --classic` turns the comments it
//! would drop into classic ones, which `comment list` then shows.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

/// A folder of its own under the system temporary folder, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let dir =
            std::env::temp_dir().join(format!("oxoffice-cli-google-slides-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch folder");
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn oxoffice(args: &[&str], paths: &[&Path]) -> Value {
    let mut command = Command::new(env!("CARGO_BIN_EXE_oxoffice"));
    command.args(args);
    command.args(paths);
    let output = command.output().expect("oxoffice runs");
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("the command prints JSON")
}

#[test]
fn comments_google_slides_would_drop_are_converted_to_classic_ones() {
    let scratch = Scratch::new();
    let dir = &scratch.0;
    let deck =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files/powerpoint/deck.pptx");
    let (commented, replied, converted) = (
        dir.join("commented.pptx"),
        dir.join("replied.pptx"),
        dir.join("converted.pptx"),
    );
    let added = oxoffice(
        &[
            "pptx",
            "comment",
            "add",
            "--slide",
            "2",
            "--author",
            "Ada Lovelace",
            "--initials",
            "AL",
            "--text",
            "Check the figures",
            "--date",
            "2026-11-21T10:00:00Z",
            "--json",
            "-o",
        ],
        &[&commented, &deck],
    );
    let thread = added["comment_id"].as_str().unwrap().to_owned();
    oxoffice(
        &[
            "pptx",
            "comment",
            "reply",
            "--id",
            &thread,
            "--author",
            "Grace Hopper",
            "--text",
            "Done",
            "--date",
            "2026-11-22T10:00:00Z",
            "--json",
            "-o",
        ],
        &[&replied, &commented],
    );

    let report = oxoffice(
        &["pptx", "check", "--target", "google-slides", "--json"],
        &[&replied],
    );
    assert_eq!(report["target"], "google-slides");
    let items = report["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{report}");
    assert_eq!(items[0]["kind"], "modern_comments");
    assert_eq!(items[0]["slide"], 2);
    assert_eq!(items[0]["count"], 2);

    let record = oxoffice(
        &["pptx", "comment", "convert", "--classic", "--json", "-o"],
        &[&converted, &replied],
    );
    assert_eq!(record["action"], "convert");
    let records = record["converted"].as_array().unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0]["classic_id"], "classic:1:1");
    assert_eq!(records[1]["parent_id"], json!(thread));
    assert_eq!(records[1]["classic_id"], "classic:2:1");

    let listed = oxoffice(&["pptx", "comment", "list", "--json"], &[&converted]);
    let comments = listed["comments"].as_array().unwrap();
    let summary = comments
        .iter()
        .map(|comment| {
            (
                comment["format"].as_str().unwrap(),
                comment["slide"].as_u64().unwrap(),
                comment["id"].as_str().unwrap(),
                comment["author"].as_str().unwrap(),
                comment["initials"].as_str().unwrap(),
                comment["text"].as_str().unwrap(),
                comment["parent_id"].as_str(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        summary,
        [
            (
                "classic",
                2,
                "classic:1:1",
                "Ada Lovelace",
                "AL",
                "Check the figures",
                None
            ),
            (
                "classic",
                2,
                "classic:2:1",
                "Grace Hopper",
                "GH",
                "Done",
                Some("classic:1:1")
            ),
        ]
    );
    let report = oxoffice(
        &["pptx", "check", "--target", "google-slides", "--json"],
        &[&converted],
    );
    assert_eq!(report["items"], json!([]));
}
