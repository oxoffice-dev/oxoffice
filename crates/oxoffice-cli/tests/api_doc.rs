//! `oxoffice <format> api`: a name typed exactly, a single hit and `--doc`
//! print the whole docstring; the default output stays one line per hit.

use std::process::Command;

fn api(format: &str, args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .arg(format)
        .arg("api")
        .args(args)
        .output()
        .expect("the binary runs");
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).expect("utf-8 output")
}

const LATER_PARAGRAPH: &str =
    "\n    Under a tracked changes session, ``index`` must be a direct body index";

#[test]
fn an_exact_name_prints_its_whole_docstring_with_every_paragraph() {
    let text = api("docx", &["Document.pop_content"]);
    assert!(text.starts_with("Document.pop_content("), "{text}");
    assert!(text.contains(LATER_PARAGRAPH), "{text}");
    assert!(!text.lines().next().unwrap().contains(" -- "), "{text}");
}

#[test]
fn doc_prints_the_whole_docstring_of_every_hit_shown_and_the_default_does_not() {
    let plain = api("docx", &["pop content"]);
    assert!(
        !plain.contains("Under a tracked changes session"),
        "{plain}"
    );
    let full = api("docx", &["pop content", "--doc"]);
    assert!(full.contains("Under a tracked changes session"), "{full}");
}

#[test]
fn doc_shows_as_many_hits_as_the_default_does() {
    for format in ["docx", "pptx", "xlsx"] {
        let heads = |text: &str| {
            text.lines()
                .filter(|l| !l.is_empty() && !l.starts_with(' '))
                .count()
        };
        let plain = api(format, &["text"]);
        let full = api(format, &["text", "--doc"]);
        assert_eq!(heads(&plain), heads(&full), "{format}");
        assert!(full.len() > plain.len(), "{format}");
    }
}

#[test]
fn json_tells_which_entries_printed_in_full() {
    let record: serde_json::Value =
        serde_json::from_str(&api("docx", &["Document.pop_content", "--json"])).unwrap();
    let entry = &record["entries"][0];
    assert_eq!(entry["full"], true);
    assert!(
        entry["doc"]
            .as_str()
            .unwrap()
            .contains("Under a tracked changes session")
    );
    assert_eq!(record["schema"], 1);
}
