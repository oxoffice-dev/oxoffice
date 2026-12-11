//! `oxoffice docx fill` reaches the content controls of every story, a
//! header's as the body's, by `--tag` and by `--values`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use oxoffice_docx::{
    ContentControlPlacement, ContentControlSpec, ContentLocation, Document, HdrFtrType,
    HeaderFooterKind, StoryItemKind, StoryKind,
};
use oxoffice_docx_oxml::content_control::SdtType;

/// A scratch folder of its own for `name`.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-fill-{name}-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("scratch folder");
    dir
}

/// A document with a plain text control tagged `title` in its header and a
/// rich text one tagged `summary` in its body, saved in `dir`.
fn form_with_a_header_control(dir: &Path) -> PathBuf {
    let mut doc = Document::new();
    doc.add_paragraph("Body");
    let header = doc
        .create_section_story(0, HeaderFooterKind::Header, HdrFtrType::Default)
        .expect("a header story is created");
    let control = |kind, tag: &str| ContentControlSpec {
        placement: ContentControlPlacement::Block,
        kind,
        tag: Some(tag.to_owned()),
        alias: None,
        lock: None,
        appearance: None,
        placeholder: None,
    };
    doc.insert_content_control(
        &ContentLocation::end(header),
        control(SdtType::PlainText, "title"),
    )
    .expect("a header control is inserted");
    let body = doc
        .stories()
        .unwrap()
        .into_iter()
        .find(|story| story.kind() == StoryKind::Body)
        .unwrap();
    doc.insert_content_control(
        &ContentLocation::end(body),
        control(SdtType::RichText, "summary"),
    )
    .expect("a body control is inserted");
    let path = dir.join("form.docx");
    doc.save(&path).expect("the form saves");
    path
}

fn fill(input: &Path, args: &[&str], output: &Path) {
    let run = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args(["docx", "fill"])
        .arg(input)
        .args(args)
        .arg("-o")
        .arg(output)
        .output()
        .expect("oxoffice runs");
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}

/// The text of the header's control, as its story item reads.
fn header_value(path: &Path) -> String {
    let doc = Document::open(path).expect("the filled form opens");
    let header = doc
        .stories()
        .unwrap()
        .into_iter()
        .find(|story| story.kind() == StoryKind::Header)
        .expect("the header story");
    let item = doc
        .story_items(&header)
        .unwrap()
        .into_iter()
        .find(|item| item.kind() == StoryItemKind::ContentControl)
        .expect("the header control");
    item.text()
        .expect("the control's text reads")
        .unwrap_or_default()
}

#[test]
fn fill_shows_a_date_in_the_long_format_of_the_control() {
    let dir = scratch("long-date");
    let form =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files/word/form.docx");
    let filled = dir.join("filled.docx");
    fill(
        &form,
        &["--tag", "date_of_incorporation=2015-01-02"],
        &filled,
    );
    let doc = Document::open(&filled).expect("the filled form opens");
    let controls = doc.content_controls_by_tag("date_of_incorporation");
    assert_eq!(controls.len(), 1);
    assert_eq!(controls[0].text(), "2 January 2015");
    let _ = fs::remove_dir_all(&dir);
}

/// The corpus form with every date control in Polish, a language oxoffice has
/// no month names for.
fn polish_date_form(dir: &Path) -> PathBuf {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files/word/form.docx");
    let mut package =
        oxoffice_opc::OpcPackage::from_reader(fs::File::open(source).unwrap()).unwrap();
    let part = package.main_document_part().unwrap();
    let xml = String::from_utf8(package.get_part(&part).unwrap().to_vec()).unwrap();
    assert!(xml.contains(r#"<w:lid w:val="en-GB"/>"#));
    package.set_part(
        &part,
        xml.replace(r#"<w:lid w:val="en-GB"/>"#, r#"<w:lid w:val="pl-PL"/>"#)
            .into_bytes(),
    );
    let path = dir.join("polish.docx");
    package
        .write_to(&mut fs::File::create(&path).unwrap())
        .unwrap();
    path
}

#[test]
fn fill_writes_a_date_in_an_unshipped_language_with_the_names_of_the_fallback_language() {
    let dir = scratch("date-names-fallback");
    let form = polish_date_form(&dir);
    let values = dir.join("values.json");
    fs::write(&values, r#"{"date_of_incorporation": "2015-01-02"}"#).unwrap();
    let filled = dir.join("filled.docx");
    let command = |extra: &[&str], by_values: bool| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_oxoffice"));
        command.args(["docx", "fill"]).arg(&form);
        if by_values {
            command.arg("--values").arg(&values);
        } else {
            command.args(["--tag", "date_of_incorporation=2015-01-02"]);
        }
        command.args(extra).arg("-o").arg(&filled);
        command.output().expect("oxoffice runs")
    };
    for by_values in [false, true] {
        // Without the flag the refusal stays.
        let run = command(&[], by_values);
        assert!(!run.status.success());
        assert!(
            String::from_utf8_lossy(&run.stderr).contains("unsupported date format"),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        // A language that is not shipped is refused too.
        let run = command(&["--date-names-fallback", "pl"], by_values);
        assert!(!run.status.success());
        assert!(String::from_utf8_lossy(&run.stderr).contains("not a shipped language"));
        // A shipped one gives its names.
        let run = command(&["--date-names-fallback", "fr"], by_values);
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        let doc = Document::open(&filled).expect("the filled form opens");
        let controls = doc.content_controls_by_tag("date_of_incorporation");
        assert_eq!(controls[0].text(), "2 janvier 2015", "values: {by_values}");
        let _ = fs::remove_file(&filled);
    }
    // A language that is not shipped is refused before any control is looked
    // for, whichever way the values come.
    let unknown = dir.join("unknown.json");
    fs::write(&unknown, r#"{"nothing_has_this_tag": "x"}"#).unwrap();
    for args in [
        vec!["--tag", "nothing_has_this_tag=x"],
        vec!["--values", unknown.to_str().unwrap()],
    ] {
        let run = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
            .args(["docx", "fill"])
            .arg(&form)
            .args(&args)
            .args(["--date-names-fallback", "pl", "-o"])
            .arg(&filled)
            .output()
            .expect("oxoffice runs");
        assert!(!run.status.success());
        assert!(
            String::from_utf8_lossy(&run.stderr).contains("not a shipped language"),
            "{args:?}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

mod system {
    use super::*;

    #[test]
    fn fill_by_tag_and_by_values_reaches_a_control_in_a_header() {
        let dir = scratch("header");
        let form = form_with_a_header_control(&dir);

        let by_tag = dir.join("by-tag.docx");
        fill(
            &form,
            &["--tag", "title=Annual report", "--tag", "summary=Done"],
            &by_tag,
        );
        assert_eq!(header_value(&by_tag), "Annual report");

        let values = dir.join("values.json");
        fs::write(&values, r#"{"title": "Quarterly report"}"#).unwrap();
        let by_values = dir.join("by-values.docx");
        fill(&form, &["--values", values.to_str().unwrap()], &by_values);
        assert_eq!(header_value(&by_values), "Quarterly report");

        let _ = fs::remove_dir_all(&dir);
    }
}
