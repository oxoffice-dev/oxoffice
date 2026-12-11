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

/// Copy `source` to `target`, with `edit` applied to the text of `part`.
fn patched(
    source: &std::path::Path,
    target: &std::path::Path,
    part: &str,
    edit: &dyn Fn(&str) -> String,
) {
    use std::io::{Read, Write};
    let mut archive = zip::ZipArchive::new(fs::File::open(source).unwrap()).unwrap();
    let mut writer = zip::ZipWriter::new(fs::File::create(target).unwrap());
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).unwrap();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        let name = file.name().unwrap().into_owned();
        if name == part {
            bytes = edit(&String::from_utf8(bytes).unwrap()).into_bytes();
        }
        writer
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(&bytes).unwrap();
    }
    writer.finish().unwrap();
}

fn form_json(old: &std::path::Path, new: &std::path::Path) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args(["docx", "diff", "--form", "--json"])
        .arg(old)
        .arg(new)
        .output()
        .unwrap();
    serde_json::from_slice(&output.stdout).unwrap()
}

fn corpus(name: &str) -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus/files")
        .join(name)
}

#[test]
fn form_is_compared_in_every_story_and_an_unreadable_one_is_not_silent() {
    let dir = std::env::temp_dir().join(format!(
        "oxoffice-cli-diff-form-{}-stories",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let contract = corpus("word/contract.docx");
    // Every run of the part turns bold.
    let bold = |text: &str| text.replace("<w:r>", "<w:r><w:rPr><w:b/></w:rPr>");
    for (part, story) in [
        ("word/header1.xml", "header"),
        ("word/footer1.xml", "footer"),
        ("word/footnotes.xml", "footnote"),
        ("word/comments.xml", "comment"),
    ] {
        let new = dir.join("new.docx");
        patched(&contract, &new, part, &bold);
        let record = form_json(&contract, &new);
        assert_eq!(record["not_compared"], serde_json::json!([]), "{part}");
        let forms = record["form"].as_array().unwrap();
        assert!(
            !forms.is_empty() && forms.iter().all(|change| change["story"] == story),
            "{part}: {record}"
        );
        assert_eq!(
            forms[0]["changes"]["bold"],
            serde_json::json!([false, true]),
            "{part}"
        );
    }
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn the_look_of_a_field_result_and_of_a_table_style_is_resolved() {
    let dir = std::env::temp_dir().join(format!(
        "oxoffice-cli-diff-form-{}-resolved",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    // Bold on the result of a complex and of a simple field.
    let mut doc = Document::new();
    let mut paragraph = doc.add_paragraph("Page ");
    paragraph
        .add_run("")
        .add_complex_field("PAGE", "3")
        .unwrap();
    let mut paragraph = doc.add_paragraph("Total ");
    paragraph.add_run("").add_field("NUMPAGES", "9").unwrap();
    let (old, new) = (dir.join("old.docx"), dir.join("new.docx"));
    doc.save(&old).unwrap();
    patched(&old, &new, "word/document.xml", &|text| {
        text.replace(
            "<w:r><w:t>3</w:t>",
            "<w:r><w:rPr><w:b/></w:rPr><w:t>3</w:t>",
        )
        .replace(
            "<w:r><w:t>9</w:t>",
            "<w:r><w:rPr><w:b/></w:rPr><w:t>9</w:t>",
        )
    });
    let record = form_json(&old, &new);
    let places: Vec<(String, u64, u64)> = record["form"]
        .as_array()
        .unwrap()
        .iter()
        .map(|change| {
            (
                change["location_a"].as_str().unwrap().to_owned(),
                change["start"].as_u64().unwrap(),
                change["end"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        places,
        [("1".to_owned(), 5, 6), ("2".to_owned(), 6, 7)],
        "{record}"
    );

    // Word writes a field as begin, instruction, separate, result and end
    // runs: bold on the result run alone.
    let thesis = corpus("word/thesis.docx");
    patched(&thesis, &new, "word/document.xml", &|text| {
        text.replace(
            "<w:r><w:t>Figure 1</w:t></w:r>",
            "<w:r><w:rPr><w:b/></w:rPr><w:t>Figure 1</w:t></w:r>",
        )
    });
    let record = form_json(&thesis, &new);
    let forms = record["form"].as_array().unwrap();
    assert_eq!(forms.len(), 1, "{record}");
    assert_eq!(
        (forms[0]["start"].as_u64(), forms[0]["end"].as_u64()),
        (Some(3), Some(11)),
        "{record}"
    );

    // A body cell of a table, beyond the header row: bold on its second cell.
    let report = corpus("word/report.docx");
    patched(&report, &new, "word/document.xml", &|text| {
        let second_row = text.match_indices("<w:tr ").nth(1).expect("a second row").0;
        let (head, tail) = text.split_at(second_row);
        // The second run: the first column is bold by the table style already.
        let run = tail.match_indices("<w:r>").nth(1).expect("a second run").0;
        let (before, after) = tail.split_at(run);
        format!("{head}{before}<w:r><w:rPr><w:b/></w:rPr>{}", &after[5..])
    });
    let record = form_json(&report, &new);
    let forms = record["form"].as_array().unwrap();
    assert!(
        forms.iter().any(|change| change["location_a"]
            .as_str()
            .unwrap()
            .starts_with("table 1, row 2,")
            && change["changes"]["bold"] == serde_json::json!([false, true])),
        "{record}"
    );

    // Word's header row is bold and spaced by its table style, LibreOffice
    // wrote both directly: the same look.
    let record = form_json(
        &corpus("word/report.docx"),
        &corpus("libreoffice/report.docx"),
    );
    let table_changes: Vec<&Value> = record["form"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|change| {
            change["location_a"]
                .as_str()
                .unwrap()
                .starts_with("table 1,")
        })
        .collect();
    assert!(table_changes.is_empty(), "{table_changes:?}");
    let _ = fs::remove_dir_all(dir);
}
