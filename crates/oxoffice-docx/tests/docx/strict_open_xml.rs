//! Strict Open XML documents (Word's "Strict Open XML Document") are read as
//! the Transitional documents they twin, and saved as Transitional.

use std::io::Cursor;

use crate::support::{docx_with_body, texts};
use oxoffice_docx::Document;
use oxoffice_opc::OpcPackage;
/// The Strict name of a Transitional namespace or relationship type.
fn strict_name(value: &str) -> String {
    value
        .replace(
            "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties",
            "http://purl.oclc.org/ooxml/officeDocument/extendedProperties",
        )
        .replace(
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties",
            "http://purl.oclc.org/ooxml/officeDocument/relationships/extendedProperties",
        )
        .replace(
            "http://schemas.openxmlformats.org/officeDocument/2006/",
            "http://purl.oclc.org/ooxml/officeDocument/",
        )
        .replace(
            "http://schemas.openxmlformats.org/wordprocessingml/2006/",
            "http://purl.oclc.org/ooxml/wordprocessingml/",
        )
        .replace(
            "http://schemas.openxmlformats.org/drawingml/2006/",
            "http://purl.oclc.org/ooxml/drawingml/",
        )
}

/// This package as Word's Strict Open XML writes it: the namespaces of the
/// XML parts named by `parts` (all of them when `None`) and the relationship
/// types of `strict_relationships` are the Strict ones.
fn made_strict(bytes: Vec<u8>, parts: Option<&[&str]>, strict_relationships: bool) -> Vec<u8> {
    let mut package = OpcPackage::from_reader(Cursor::new(bytes)).expect("package opens");
    let names: Vec<String> = package
        .parts
        .keys()
        .filter(|name| name.ends_with(".xml"))
        .filter(|name| parts.is_none_or(|parts| parts.contains(&name.as_str())))
        .cloned()
        .collect();
    for name in names {
        let xml = String::from_utf8(package.get_part(&name).unwrap().to_vec()).unwrap();
        package.set_part(&name, strict_name(&xml).into_bytes());
    }
    if strict_relationships {
        let all = std::iter::once(&mut package.package_rels).chain(
            package
                .part_rels
                .values_mut()
                .map(|relationships| &mut **relationships),
        );
        for relationships in all {
            for item in &mut relationships.items {
                item.rel_type = strict_name(&item.rel_type);
            }
        }
    }
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).expect("package writes");
    out.into_inner()
}

fn main_part_xml(bytes: &[u8]) -> String {
    let package = OpcPackage::from_reader(Cursor::new(bytes)).expect("package opens");
    String::from_utf8(package.get_part("/word/document.xml").unwrap().to_vec()).unwrap()
}

#[test]
fn a_strict_document_is_read_and_saved_as_transitional() {
    let transitional = docx_with_body("<w:p><w:r><w:t>strict text</w:t></w:r></w:p>");
    let strict = made_strict(transitional, None, true);
    assert!(main_part_xml(&strict).contains("http://purl.oclc.org/ooxml/wordprocessingml/main"));
    let mut doc = Document::from_bytes(&strict).expect("a Strict document opens");
    assert_eq!(texts(&doc), ["strict text"]);
    doc.to_pdf_deterministic().expect("converts to PDF");
    let saved = doc.to_bytes().expect("saves");
    assert!(
        main_part_xml(&saved)
            .contains("http://schemas.openxmlformats.org/wordprocessingml/2006/main")
    );
    assert_eq!(
        texts(&Document::from_bytes(&saved).unwrap()),
        ["strict text"]
    );
}

#[test]
fn a_document_with_some_parts_strict_is_read() {
    // Some producers write a Transitional package whose settings and
    // numbering parts are Strict.
    let transitional = docx_with_body("<w:p><w:r><w:t>mixed</w:t></w:r></w:p>");
    let mixed = made_strict(transitional, Some(&["/word/settings.xml"]), false);
    let doc = Document::from_bytes(&mixed).expect("a mixed package opens");
    assert_eq!(texts(&doc), ["mixed"]);
}

const URL: &str = "http://purl.oclc.org/ooxml/wordprocessingml/main";

/// A document that cites a `purl.oclc.org` address three ways: as the target
/// of an external hyperlink, in a HYPERLINK field and in its text.
fn citing_the_address() -> Vec<u8> {
    let body = format!(
        "<w:p><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r>\
         <w:r><w:instrText xml:space=\"preserve\"> HYPERLINK \"{URL}\" </w:instrText></w:r>\
         <w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>link</w:t></w:r>\
         <w:r><w:fldChar w:fldCharType=\"end\"/></w:r>\
         <w:r><w:t>see \"{URL}\"</w:t></w:r></w:p>"
    );
    let mut package =
        OpcPackage::from_reader(Cursor::new(docx_with_body(&body))).expect("package opens");
    package
        .part_rels
        .get_mut("/word/document.xml")
        .expect("main part relationships")
        .add_external(
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink",
            URL,
        );
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).expect("package writes");
    out.into_inner()
}

#[test]
fn an_address_in_a_target_a_field_or_the_text_is_never_rewritten() {
    for (kind, bytes) in [
        ("Transitional", citing_the_address()),
        ("Strict", made_strict(citing_the_address(), None, true)),
    ] {
        let mut doc = Document::from_bytes(&bytes).expect("opens");
        assert!(
            texts(&doc)[0].ends_with(&format!("see \"{URL}\"")),
            "{kind}"
        );
        let saved = doc.to_bytes().expect("saves");
        let package = OpcPackage::from_reader(Cursor::new(saved)).expect("package opens");
        let main =
            String::from_utf8(package.get_part("/word/document.xml").unwrap().to_vec()).unwrap();
        assert_eq!(main.matches(URL).count(), 2, "{kind}: field and text");
        let relationships = &package.part_rels["/word/document.xml"];
        assert!(
            relationships
                .items
                .iter()
                .any(|item| item.target == URL && item.target_mode.as_deref() == Some("External")),
            "{kind}: target"
        );
    }
}
