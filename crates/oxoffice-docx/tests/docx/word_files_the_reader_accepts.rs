//! Files Word opens that came back refused: a main part typed by a
//! `<Default>`, the empty revision wrappers Word's Compare writes and the
//! comment companion entries Word leaves when it deletes comments.

use std::io::Cursor;

use crate::support::{doc_with, doc_with_body, docx_with_body, texts};
use oxoffice_docx::{
    Document, RenderOptions, RevisionView, TextCommentOptions, validate_document_bytes,
};
use oxoffice_opc::OpcPackage;

/// These document bytes with the main part typed by the `xml` Default only,
/// as a generator that writes no Override for it does.
fn with_default_typed_main_part(bytes: Vec<u8>) -> Vec<u8> {
    with_default_typed_main_part_as(bytes, None)
}

/// The same, the Default giving the main part `content_type` instead of its
/// own when one is given.
fn with_default_typed_main_part_as(bytes: Vec<u8>, content_type: Option<&str>) -> Vec<u8> {
    let mut package = OpcPackage::from_reader(Cursor::new(bytes)).expect("package opens");
    let part = package.main_document_part().expect("main part");
    let content_type_of_main = package
        .content_types
        .remove_override(&part)
        .expect("the new document types its main part by an Override");
    package.content_types.defaults.clear();
    package
        .content_types
        .add_default("xml", content_type.unwrap_or(&content_type_of_main));
    package.content_types.add_default(
        "rels",
        "application/vnd.openxmlformats-package.relationships+xml",
    );
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).expect("package writes");
    out.into_inner()
}

#[test]
fn a_main_part_typed_by_a_default_opens_and_saves() {
    let bytes =
        with_default_typed_main_part(docx_with_body("<w:p><w:r><w:t>kept</w:t></w:r></w:p>"));
    let mut doc = Document::from_bytes(&bytes).expect("a Default-typed main part opens");
    assert_eq!(texts(&doc), ["kept"]);
    doc.add_paragraph("added");
    let reopened = Document::from_bytes(&doc.to_bytes().expect("saves")).expect("reopens");
    assert_eq!(texts(&reopened), ["kept", "added"]);
    doc.to_pdf_deterministic().expect("converts to PDF");
}

#[test]
fn a_default_that_types_the_main_part_as_a_foreign_type_is_refused() {
    for foreign in [
        "application/xml",
        "application/vnd.ms-excel.sheet.macroEnabled.main+xml",
    ] {
        let bytes = with_default_typed_main_part_as(docx_with_body("<w:p/>"), Some(foreign));
        assert!(Document::from_bytes(&bytes).is_err(), "{foreign}");
    }
}

#[test]
fn an_empty_revision_wrapper_converts_to_pdf_in_both_views() {
    // Word's Compare writes the wrapper with no run, in the paragraph.
    for wrapper in ["w:del", "w:ins"] {
        let doc = doc_with_body(&format!(
            "<w:p><w:r><w:t>kept</w:t></w:r><{wrapper} w:id=\"52\" w:author=\"Comparison\" \
             w:date=\"2024-01-01T00:00:00Z\"/></w:p>"
        ));
        assert_eq!(texts(&doc), ["kept"], "{wrapper}");
        for view in [RevisionView::Accepted, RevisionView::Tracked] {
            doc.to_pdf_with_options(RenderOptions::default().with_revision_view(view))
                .unwrap_or_else(|error| panic!("{wrapper} {view:?}: {error}"));
        }
    }
}

/// The ids of `attribute` in `xml`, as written.
fn attribute_values(xml: &str, attribute: &str) -> Vec<String> {
    xml.split(&format!(":{attribute}=\""))
        .skip(1)
        .map(|rest| rest[..rest.find('"').expect("quoted")].to_owned())
        .collect()
}

/// `xml` with `entries` before its closing root tag, written with the
/// prefix the part gives its root.
fn with_entries(xml: &str, entries: &[String]) -> String {
    let close = xml.rfind("</").expect("a closing root tag");
    let prefix = &xml[close + 2..xml[close..].find(':').expect("prefixed root") + close];
    let entries = entries.join("").replace("p:", &format!("{prefix}:"));
    format!("{}{entries}{}", &xml[..close], &xml[close..])
}

/// A document whose comment companions also hold what Word leaves behind:
/// entries for a paragraph no comment has, or for one that is not the last
/// of its comment. With `live`, its comment and reply stay; without, every
/// comment was deleted and the comments part is gone. Its stale entries as
/// (part, attribute, value).
fn with_stale_comment_companions(
    live: bool,
) -> (Vec<u8>, Vec<(&'static str, &'static str, String)>) {
    let mut doc = doc_with(&["one two"]);
    let id = doc
        .add_comment_on_text("one", "Ada", "first\nsecond", TextCommentOptions::default())
        .unwrap();
    doc.reply_to(id, "Bo", "reply").unwrap();
    let bytes = doc.to_bytes().unwrap();
    let mut package = OpcPackage::from_reader(Cursor::new(bytes)).unwrap();
    let text = |package: &OpcPackage, part: &str| {
        String::from_utf8(package.get_part(part).expect(part).to_vec()).unwrap()
    };
    let hex = |values: Vec<String>, step: u32| {
        let max = values
            .iter()
            .map(|value| u32::from_str_radix(value, 16).unwrap())
            .max();
        format!("{:08X}", max.unwrap() + step)
    };
    let paragraphs = attribute_values(&text(&package, "/word/comments.xml"), "paraId");
    let durables = attribute_values(&text(&package, "/word/commentsIds.xml"), "durableId");
    // The next ids a writer counting only the comments and commentsExtended
    // would take.
    let (gone, next, durable) = (
        hex(paragraphs.clone(), 1),
        hex(paragraphs.clone(), 2),
        hex(durables, 1),
    );
    let not_last = paragraphs[0].clone();
    let stale = vec![
        ("/word/commentsExtended.xml", "paraId", gone.clone()),
        ("/word/commentsIds.xml", "paraId", next.clone()),
        ("/word/commentsIds.xml", "paraId", not_last.clone()),
        ("/word/commentsExtensible.xml", "durableId", durable.clone()),
    ];
    for (part, entries) in [
        (
            "/word/commentsExtended.xml",
            vec![format!(r#"<p:commentEx p:paraId="{gone}" p:done="1"/>"#)],
        ),
        (
            "/word/commentsIds.xml",
            vec![
                format!(r#"<p:commentId p:paraId="{next}" p:durableId="{durable}"/>"#),
                format!(r#"<p:commentId p:paraId="{not_last}" p:durableId="7FFFFFF0"/>"#),
            ],
        ),
        (
            "/word/commentsExtensible.xml",
            vec![format!(
                r#"<p:commentExtensible p:durableId="{durable}" p:dateUtc="2024-01-01T00:00:00Z"/>"#
            )],
        ),
    ] {
        let xml = with_entries(&text(&package, part), &entries);
        package.set_part(part, xml.into_bytes());
    }
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    let mut bytes = out.into_inner();
    if !live {
        let mut doc = Document::from_bytes(&bytes).unwrap();
        assert!(doc.remove_comment(id).unwrap());
        let mut package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
        package.remove_part("/word/comments.xml");
        package.content_types.remove_override("/word/comments.xml");
        package
            .get_part_rels_mut("/word/document.xml")
            .unwrap()
            .items
            .retain(|relationship| !relationship.target.ends_with("comments.xml"));
        let mut out = Cursor::new(Vec::new());
        package.write_to(&mut out).unwrap();
        bytes = out.into_inner();
    }
    (bytes, stale)
}

#[test]
fn comment_companion_entries_word_left_behind_belong_to_no_comment() {
    type Edit = fn(&mut Document);
    let edits: [(&str, bool, Edit); 6] = [
        ("read", false, |_| {}),
        ("add", false, |doc| {
            doc.add_comment_on_text("two", "Cy", "new", TextCommentOptions::default())
                .unwrap();
        }),
        ("reply", true, |doc| {
            doc.reply_to(0, "Cy", "again").unwrap();
        }),
        ("resolve", true, |doc| {
            assert!(doc.resolve_comment(0, true).unwrap())
        }),
        ("remove", true, |doc| {
            assert!(doc.remove_comment(0).unwrap())
        }),
        ("compare and accept", false, |doc| {
            let mut edited = Document::from_bytes(&doc.to_bytes().unwrap()).unwrap();
            edited.add_paragraph("three");
            doc.compare(&edited, "Cy", "2024-01-02T00:00:00Z").unwrap();
            assert!(doc.accept_all().unwrap() > 0);
        }),
    ];
    for live in [true, false] {
        let (bytes, stale) = with_stale_comment_companions(live);
        for (name, needs_live, edit) in edits {
            if needs_live && !live {
                continue;
            }
            let mut doc = Document::from_bytes(&bytes).unwrap();
            edit(&mut doc);
            let saved = doc.to_bytes().unwrap();
            let report = validate_document_bytes(&saved).unwrap();
            assert!(report.is_valid(), "{name} {live}: {:?}", report.findings);
            let doc = Document::from_bytes(&saved).unwrap();
            doc.comment_anchor_snapshot_results()
                .unwrap_or_else(|error| panic!("{name} {live}: {error}"));
            let expected = match (live, name) {
                (false, "add") => 1,
                (false, _) | (true, "remove") => 0,
                (true, "add" | "reply") => 3,
                (true, _) => 2,
            };
            assert_eq!(doc.comments().len(), expected, "{name} {live}");
            // Kept as written, and no new comment takes their ids.
            let package = OpcPackage::from_reader(Cursor::new(saved)).unwrap();
            for (part, attribute, value) in &stale {
                let xml = String::from_utf8(package.get_part(part).unwrap().to_vec()).unwrap();
                let taken = attribute_values(&xml, attribute)
                    .iter()
                    .filter(|written| *written == value)
                    .count();
                assert_eq!(taken, 1, "{name} {live}: {part} {value}");
            }
        }
    }
}
