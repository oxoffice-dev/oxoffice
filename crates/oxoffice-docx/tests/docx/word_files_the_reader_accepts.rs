//! Files Word opens that came back refused: a main part typed by a
//! `<Default>` and the empty revision wrappers Word's Compare writes.

use std::io::Cursor;

use crate::support::{doc_with_body, docx_with_body, texts};
use oxoffice_docx::{Document, RenderOptions, RevisionView};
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
