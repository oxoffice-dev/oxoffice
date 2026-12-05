//! `oxoffice docx layout --find` and `--body-index` give only the blocks
//! they name, a paragraph of a table of contents control included, with
//! their text and pages, on the Google Docs table of contents of the corpus.

use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::{Value, json};

/// `(body_index, path indexes, kind, text, physical pages)` of a block.
type Block = (u64, Vec<u64>, String, Value, Vec<u64>);

fn layout(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args(["docx", "layout"])
        .arg(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/corpus/files/google-docs/toc.docx"),
        )
        .args(args)
        .output()
        .expect("oxoffice runs")
}

fn blocks(args: &[&str]) -> Vec<Block> {
    let output = layout(&[args, &["--json"]].concat());
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: Value = serde_json::from_slice(&output.stdout).unwrap();
    json["body_items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            let indexes = |values: &Value, key: &str| {
                values
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|value| value[key].as_u64().unwrap())
                    .collect::<Vec<_>>()
            };
            (
                item["body_index"].as_u64().unwrap(),
                indexes(&item["path"], "index"),
                item["kind"].as_str().unwrap().to_owned(),
                item["text"].clone(),
                indexes(&item["fragments"], "physical_page"),
            )
        })
        .collect()
}

#[test]
fn layout_finds_a_text_and_names_a_paragraph_of_a_block_control() {
    // The last entry of the table of contents (body item 1, a block
    // control), and the paragraphs of the body with the same word.
    let found = blocks(&["--find", "Appendix"]);
    let entry = (
        1,
        vec![6],
        "paragraph".to_owned(),
        json!("Appendix\t3"),
        vec![1],
    );
    assert_eq!(found[0], entry);
    assert!(found.len() > 1 && found[1..].iter().all(|block| block.1.is_empty()));
    assert_eq!(blocks(&["--body-index", "1", "--path", "6"]), [entry]);
    // A control comes with each paragraph it holds.
    let control = blocks(&["--body-index", "1"]);
    assert_eq!(
        (control[0].2.as_str(), &control[0].3),
        ("content-control", &Value::Null)
    );
    assert_eq!(
        control[1..]
            .iter()
            .map(|block| block.1.clone())
            .collect::<Vec<_>>(),
        (0..7).map(|index| vec![index]).collect::<Vec<_>>()
    );
    assert!(blocks(&["--find", "no such words"]).is_empty());
    for refused in [
        &["--body-index", "999"][..],
        &["--body-index", "1", "--path", "40"],
        &["--find", ""],
    ] {
        let output = layout(refused);
        assert!(!output.status.success(), "{refused:?}");
    }
}
