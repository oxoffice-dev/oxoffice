//! A Strict Open XML presentation is read as the Transitional one it twins.

use std::io::Cursor;

use oxoffice_opc::OpcPackage;
use oxoffice_pptx::Presentation;

/// The Strict name of a Transitional PresentationML or DrawingML name.
fn strict_name(value: &str) -> String {
    value
        .replace(
            "http://schemas.openxmlformats.org/officeDocument/2006/",
            "http://purl.oclc.org/ooxml/officeDocument/",
        )
        .replace(
            "http://schemas.openxmlformats.org/presentationml/2006/",
            "http://purl.oclc.org/ooxml/presentationml/",
        )
        .replace(
            "http://schemas.openxmlformats.org/drawingml/2006/",
            "http://purl.oclc.org/ooxml/drawingml/",
        )
}

#[test]
fn a_strict_presentation_is_read() {
    let transitional = Presentation::new().unwrap().to_bytes().unwrap();
    let slides = Presentation::from_bytes(&transitional)
        .unwrap()
        .slides()
        .len();
    let mut package = OpcPackage::from_reader(Cursor::new(transitional)).unwrap();
    let names: Vec<String> = package
        .parts
        .keys()
        .filter(|name| name.ends_with(".xml"))
        .cloned()
        .collect();
    for name in names {
        let xml = String::from_utf8(package.get_part(&name).unwrap().to_vec()).unwrap();
        package.set_part(&name, strict_name(&xml).into_bytes());
    }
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
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    let strict = out.into_inner();
    let presentation = Presentation::from_bytes(&strict).expect("a Strict presentation opens");
    assert_eq!(presentation.slides().len(), slides);
}
