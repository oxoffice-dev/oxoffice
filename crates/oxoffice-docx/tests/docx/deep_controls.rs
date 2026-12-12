//! Block content controls nested far below the nesting limit compare in
//! time and memory that grow with the depth, not with its power of two.

use std::io::Cursor;

use oxoffice_docx::{Document, StoryKind};
use oxoffice_opc::OpcPackage;

use crate::support::{doc_with, doc_with_body, docx_with_body, texts};

const AUTHOR: &str = "Author";
const DATE: &str = "2026-01-01T00:00:00Z";

/// `depth` block content controls, one inside the other, around a paragraph.
fn nested_controls(depth: usize, text: &str) -> String {
    around_controls(depth, &format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>"))
}

/// `content` inside `depth` block content controls, one inside the other.
fn around_controls(depth: usize, content: &str) -> String {
    let open: String = (1..=depth)
        .map(|id| format!("<w:sdt><w:sdtPr><w:id w:val=\"{id}\"/></w:sdtPr><w:sdtContent>"))
        .collect();
    format!("{open}{content}{}", "</w:sdtContent></w:sdt>".repeat(depth))
}

/// The signature a nested control hands to the one around it was escaped
/// again at each level, so its size doubled with the depth: 20 levels took
/// over a hundred megabytes, 30 levels aborted the process.
#[test]
fn a_comparison_through_deeply_nested_controls_stays_small() {
    let mut original = doc_with_body(&nested_controls(32, "alpha beta"));
    let edited = doc_with_body(&nested_controls(32, "alpha gamma"));
    original
        .compare(&edited, AUTHOR, DATE)
        .expect("the nested controls compare");
    assert!(texts(&original).concat().contains("gamma"));
}

/// Controls nested to the limit, as the hostile catalogue has them, read, compare and save within the stack of a test
/// thread (8 MiB, `.cargo/config.toml`) at opt-level 0. Each level keeps in its frames only what the walk needs once
/// it has gone down: the work that settles a comparison, or that reads the control, is done in functions of their own
/// that return first.
#[test]
fn controls_nested_to_the_limit_read_compare_and_save_at_opt_level_0() {
    let mut original = doc_with_body(&nested_controls(64, "alpha beta"));
    let edited = doc_with_body(&nested_controls(64, "alpha gamma"));
    assert!(texts(&original).concat().contains("beta"));
    original
        .compare(&edited, AUTHOR, DATE)
        .expect("the nested controls compare");
    assert!(texts(&original).concat().contains("gamma"));
    let saved = original.to_bytes().expect("the compared document saves");
    assert!(!saved.is_empty());
}

/// The nesting of the controls is bounded by a refusal at the read: 64 levels open, one more does not, so a file
/// nested ten thousand deep never reaches the recursive walks.
#[test]
fn controls_nested_past_the_limit_are_refused_at_read() {
    let opens = |depth| Document::from_bytes(&docx_with_body(&nested_controls(depth, "alpha")));
    assert!(opens(64).is_ok(), "64 levels open");
    let refused = opens(65).err().expect("65 levels are refused");
    assert!(
        refused.to_string().contains("content-control nesting"),
        "the refusal names the nesting: {refused}"
    );
    assert!(opens(10_000).is_err(), "ten thousand levels are refused");
}

/// `depth` tables, each in the only cell of the one around it, around a paragraph.
fn nested_tables(depth: usize) -> String {
    (0..depth).fold("<w:p><w:r><w:t>core</w:t></w:r></w:p>".to_owned(), |inner, _| {
        format!(
            "<w:tbl><w:tblGrid><w:gridCol w:w=\"5000\"/></w:tblGrid><w:tr><w:tc>{inner}<w:p/></w:tc></w:tr></w:tbl>"
        )
    }) + "<w:p/>"
}

/// `depth` inline text boxes, each in the paragraph of the one around it.
fn nested_text_boxes(depth: usize) -> String {
    (1..=depth).fold("<w:p><w:r><w:t>core</w:t></w:r></w:p>".to_owned(), |inner, id| {
        format!(
            concat!(
                r#"<w:p><w:r><w:drawing xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing">"#,
                r#"<wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="914400" cy="914400"/>"#,
                r#"<wp:docPr id="{id}" name="Box {id}"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">"#,
                r#"<a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">"#,
                r#"<wps:wsp xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:cNvSpPr txBox="1"/>"#,
                r#"<wps:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></wps:spPr>"#,
                r#"<wps:txbx><w:txbxContent>{inner}</w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp>"#,
                r#"</a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#,
            ),
            id = id,
            inner = inner
        )
    })
}

/// Tables and text boxes nested to their limits read, compare and save within the stack of a test thread at opt-level
/// 0 (a release build needs 590 KiB of the 1 MiB budget of the wheel for either), and one level more is refused at the
/// read.
#[test]
fn tables_and_text_boxes_nested_to_their_limits_read_compare_and_save_and_one_more_is_refused() {
    type Nest = fn(usize) -> String;
    let cases: [(&str, Nest, usize); 2] = [
        ("tables", nested_tables, 20),
        ("text boxes", nested_text_boxes, 8),
    ];
    for (what, nest, limit) in cases {
        let mut original = doc_with_body(&nest(limit));
        let edited = doc_with_body("<w:p><w:r><w:t>one</w:t></w:r></w:p>");
        original
            .compare(&edited, AUTHOR, DATE)
            .unwrap_or_else(|error| panic!("{limit} {what} compare: {error}"));
        assert!(
            !original
                .to_bytes()
                .expect("the compared document saves")
                .is_empty(),
            "{what}"
        );
        assert!(
            Document::from_bytes(&docx_with_body(&nest(limit + 1))).is_err(),
            "{} {what} are refused",
            limit + 1
        );
    }
}

/// A paragraph that reads `AB` once its deleted run is left out: that run holds text, a tab and a break.
const DELETED_RUN_BETWEEN: &str = concat!(
    "<w:p><w:r><w:t>A</w:t></w:r>",
    "<w:del w:id=\"900\" w:author=\"Ana\" w:date=\"2026-01-01T00:00:00Z\">",
    "<w:r><w:delText>x</w:delText><w:tab/><w:br/><w:tab/></w:r></w:del>",
    "<w:r><w:t>B</w:t></w:r></w:p>"
);

/// `doc` saved with `edit` applied to the XML of its part `name`, and read again.
fn with_part(doc: &mut Document, name: &str, edit: impl FnOnce(&str) -> String) -> Document {
    let mut package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    let xml = String::from_utf8(package.get_part(name).unwrap().to_vec()).unwrap();
    package.set_part(name, edit(&xml).into_bytes());
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    Document::from_bytes(&out.into_inner()).unwrap()
}

/// The text of the items (paragraphs and controls) of the stories of `kind`.
fn item_texts(doc: &Document, kind: StoryKind) -> Vec<String> {
    let mut texts = Vec::new();
    for story in doc.stories().unwrap() {
        if story.kind() == kind {
            for item in doc.story_items(&story).unwrap() {
                texts.extend(item.text().unwrap());
            }
        }
    }
    texts
}

/// The text a deleted run hides, tabs and breaks too, stays hidden from the paragraphs of a header and of a note
/// that sit in controls: each frame of the scan keeps whether a deleted ancestor hides what is under it.
#[test]
fn deleted_tabs_and_breaks_under_nested_controls_stay_out_of_header_and_note_text() {
    let mut doc = doc_with(&["Marked"]);
    doc.set_header("Head");
    let header = doc
        .stories()
        .unwrap()
        .into_iter()
        .find(|story| story.kind() == StoryKind::Header)
        .expect("a header story")
        .part_name()
        .to_owned();
    let wrap = |xml: &str, text: &str| {
        let at = xml.find(text).expect("the paragraph text");
        let start = xml[..at]
            .rfind("<w:p>")
            .max(xml[..at].rfind("<w:p "))
            .expect("its start");
        let end = at + xml[at..].find("</w:p>").expect("its end") + "</w:p>".len();
        format!(
            "{}{}{}",
            &xml[..start],
            around_controls(3, DELETED_RUN_BETWEEN),
            &xml[end..]
        )
    };
    let mut doc = with_part(&mut doc, &header, |xml| wrap(xml, "Head"));
    let texts = item_texts(&doc, StoryKind::Header);
    assert!(
        !texts.is_empty() && texts.iter().all(|text| text == "AB"),
        "{texts:?}"
    );

    let location = doc.paragraph_story_location(0).unwrap().expect("paragraph");
    doc.create_footnote(&location, "NOTE").expect("note");
    let doc = with_part(&mut doc, "/word/footnotes.xml", |xml| wrap(xml, "NOTE"));
    let notes = item_texts(&doc, StoryKind::Footnote);
    assert!(
        notes.iter().any(|text| text.ends_with("AB"))
            && !notes.iter().any(|text| text.contains(['\t', '\n'])),
        "{notes:?}"
    );
}
