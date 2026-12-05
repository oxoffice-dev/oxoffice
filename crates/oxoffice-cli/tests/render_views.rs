//! `docx render --around`, `--body-index`, `--changed-from` and
//! `--contact-sheet`, and the `pptx render` twins: which pages are drawn
//! and how big the sheet is, on a document of several pages and the corpus
//! deck, with the bundled fonts.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use oxoffice_docx::Document;
use serde_json::Value;

const SENTENCE: &str =
    "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor. ";

fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-views-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("scratch folder");
    dir
}

/// A document of several pages whose paragraph 60 holds `middle`.
fn document(name: &str, middle: &str) -> PathBuf {
    let mut doc = Document::new();
    for index in 0..120 {
        let text = format!("Paragraph {index}. {}", SENTENCE.repeat(5));
        let mut paragraph = doc.add_paragraph(&text);
        if index == 60 {
            paragraph.add_run(middle);
        }
    }
    let path = scratch().join(name);
    doc.save(&path).unwrap();
    path
}

fn out_dir(file: &Path) -> PathBuf {
    scratch().join(format!(
        "out-{}",
        file.file_stem().unwrap().to_string_lossy()
    ))
}

/// Runs `oxoffice <format> render <file> <args> --json` into a fresh folder,
/// returns the record and the files written.
fn render(format: &str, file: &Path, args: &[&str]) -> (Value, Vec<String>) {
    let out = scratch().join(format!(
        "out-{}",
        file.file_stem().unwrap().to_string_lossy()
    ));
    let _ = fs::remove_dir_all(&out);
    let output = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args([format, "render"])
        .arg(file)
        .args(["--bundled-fonts-only", "--dpi", "30", "--json"])
        .args(["--force", if format == "docx" { "-o" } else { "--output" }])
        .arg(&out)
        .args(args)
        .output()
        .expect("oxoffice runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let record: Value = serde_json::from_slice(&output.stdout).unwrap();
    let mut files = fs::read_dir(&out)
        .map(|entries| {
            entries
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    files.sort();
    (record, files)
}

fn pages(record: &Value, key: &str) -> Vec<u64> {
    record["selection"][key]
        .as_array()
        .unwrap()
        .iter()
        .map(|page| page.as_u64().unwrap())
        .collect()
}

#[test]
fn docx_render_draws_only_the_pages_around_a_text_or_a_body_index() {
    let file = document("around.docx", "needle");
    let (record, files) = render("docx", &file, &["--around", "needle"]);
    let found = pages(&record, "pages");
    assert_eq!(record["selection"]["mode"], "around");
    assert_eq!(files.len(), found.len(), "{files:?}");
    let (by_index, _) = render("docx", &file, &["--body-index", "60"]);
    assert_eq!(pages(&by_index, "pages"), found);
    // Every match is found, the cap drawing the first pages and saying so.
    let (capped, files) = render(
        "docx",
        &file,
        &["--around", "Paragraph 1", "--max-pages", "2"],
    );
    assert!(pages(&capped, "pages").len() > 2);
    assert_eq!(
        (files.len(), capped["selection"]["capped_to"].as_u64()),
        (2, Some(2))
    );
    // A text found nowhere is an error, not an empty render.
    let missing = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args(["docx", "render"])
        .arg(&file)
        .args(["--around", "absent"])
        .output()
        .unwrap();
    assert!(!missing.status.success());
}

#[test]
fn docx_render_draws_only_the_pages_that_differ_from_another_version() {
    let before = document("before.docx", "needle");
    let after = document("after.docx", "noodle");
    let (record, files) = render(
        "docx",
        &after,
        &["--changed-from", before.to_str().unwrap()],
    );
    let (around, _) = render("docx", &before, &["--body-index", "60"]);
    assert_eq!(pages(&record, "changed"), pages(&around, "pages"));
    assert_eq!(files.len(), pages(&record, "changed").len());
    let (same, files) = render("docx", &after, &["--changed-from", after.to_str().unwrap()]);
    assert!(pages(&same, "changed").is_empty() && files.is_empty());
}

#[test]
fn contact_sheets_are_one_image_of_the_selected_pages_and_slides() {
    let file = document("sheet.docx", "needle");
    let (record, files) = render("docx", &file, &["--contact-sheet", "--max-size", "800"]);
    assert_eq!(files, ["sheet_contact.png"]);
    let output = &record["outputs"][0];
    assert!(output["width"].as_u64().unwrap() <= 800 && output["height"].as_u64().unwrap() <= 800);
    let (some, _) = render(
        "docx",
        &file,
        &["--contact-sheet", "--pages", "1,3", "--columns", "2"],
    );
    assert_eq!(some["outputs"][0]["pages"], serde_json::json!([1, 3]));
    assert_eq!(some["outputs"][0]["columns"], 2);

    let deck =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files/powerpoint/deck.pptx");
    let (record, files) = render("pptx", &deck, &["--contact-sheet"]);
    assert_eq!(files, ["deck_contact.png"]);
    assert!(record["outputs"][0]["slides"].as_array().unwrap().len() >= 2);
}

#[test]
fn pptx_render_draws_only_the_slides_that_differ_from_another_version() {
    let deck =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files/powerpoint/deck.pptx");
    let mut presentation = oxoffice_pptx::Presentation::open(&deck).unwrap();
    assert!(presentation.replace_text("Lyon warehouse open", "Paris warehouse open") > 0);
    let edited = scratch().join("edited.pptx");
    presentation.save(&edited).unwrap();
    let (record, files) = render("pptx", &edited, &["--changed-from", deck.to_str().unwrap()]);
    let changed = pages(&record, "changed");
    assert_eq!(changed.len(), 1, "{record}");
    assert_eq!(files, [format!("edited_slide{}.png", changed[0])]);
    // The image written is the changed slide's own.
    let name = &files[0];
    let drawn = fs::read(out_dir(&edited).join(name)).unwrap();
    render("pptx", &edited, &["--slide", &changed[0].to_string()]);
    assert_eq!(drawn, fs::read(out_dir(&edited).join(name)).unwrap());
    let (same, files) = render("pptx", &deck, &["--changed-from", deck.to_str().unwrap()]);
    assert!(pages(&same, "changed").is_empty() && files.is_empty());
}
