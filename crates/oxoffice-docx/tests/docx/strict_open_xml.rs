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
        let all = std::iter::once(&mut package.package_rels).chain(package.part_rels.values_mut());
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
