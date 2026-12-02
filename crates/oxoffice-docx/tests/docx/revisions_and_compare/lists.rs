//! List items without a level in tracked property and mark changes.

use super::*;

/// Two numbered items and a third in a table cell, saved with each one's
/// `w:ilvl` element replaced by `level` (empty: none), as producers write it.
fn numbered_items(level: &str) -> Document {
    let mut doc = Document::new();
    doc.add_numbered_list_item("one", 0);
    doc.add_numbered_list_item("two", 0);
    let list = doc.paragraph(0).unwrap().numbering().unwrap().0;
    doc.add_table(1, 1)
        .cell(0, 0)
        .unwrap()
        .add_paragraph("three")
        .numbering(list, 0);
    let mut package =
        oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(doc.to_bytes().unwrap()))
            .unwrap();
    let main = package.main_document_part().unwrap();
    let xml = String::from_utf8(package.get_part(&main).unwrap().to_vec()).unwrap();
    assert!(xml.contains(r#"<w:ilvl w:val="0"/>"#), "{xml}");
    package.set_part(
        &main,
        xml.replace(r#"<w:ilvl w:val="0"/>"#, level).into_bytes(),
    );
    let mut out = std::io::Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    Document::from_bytes(&out.into_inner()).unwrap()
}

/// The main part of `doc` as saved.
fn saved_main_xml(doc: &mut Document) -> String {
    let package =
        oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(doc.to_bytes().unwrap()))
            .unwrap();
    let main = package.main_document_part().unwrap();
    String::from_utf8(package.get_part(&main).unwrap().to_vec()).unwrap()
}

#[test]
fn a_list_item_without_a_level_keeps_that_form_through_a_tracked_property_change() {
    // The edited copy writes the level and centres the first item: rejecting
    // the change gives back the original, still without a `w:ilvl`.
    let mut edited = numbered_items(r#"<w:ilvl w:val="0"/>"#);
    edited
        .paragraph_mut(0)
        .unwrap()
        .set_alignment(Alignment::Center);
    // Both routes: compared by word, and run by run.
    for granularity in [ComparisonGranularity::Word, ComparisonGranularity::Run] {
        let mut doc = numbered_items("");
        let options = ComparisonOptions {
            granularity,
            ..Default::default()
        };
        let diagnostics = doc
            .compare_with_options(&edited, AUTHOR, DATE, &options)
            .unwrap();
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let mut doc = reopen(&mut doc);
        assert_eq!(kinds(&doc), [RevisionKind::ParagraphPropertyChange]);
        let mut back = rejected(&mut doc);
        assert!(
            !saved_main_xml(&mut back).contains("<w:ilvl"),
            "{granularity:?}"
        );
        assert_eq!(
            accepted(&mut doc).paragraph(0).unwrap().alignment(),
            Some(Alignment::Center)
        );
    }
}

#[test]
fn a_list_item_without_a_level_keeps_that_form_through_a_tracked_mark_change() {
    // The edited copy writes the level and makes the first item's mark bold:
    // rejecting the change gives back the original, still without a `w:ilvl`.
    let mut edited = numbered_items(r#"<w:ilvl w:val="0"/>"#);
    let mut package =
        oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(edited.to_bytes().unwrap()))
            .unwrap();
    let main = package.main_document_part().unwrap();
    let xml = String::from_utf8(package.get_part(&main).unwrap().to_vec()).unwrap();
    package.set_part(
        &main,
        xml.replacen("</w:numPr>", "</w:numPr><w:rPr><w:b/></w:rPr>", 1)
            .into_bytes(),
    );
    let mut out = std::io::Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    let edited = Document::from_bytes(&out.into_inner()).unwrap();
    for granularity in [ComparisonGranularity::Word, ComparisonGranularity::Run] {
        let mut doc = numbered_items("");
        let options = ComparisonOptions {
            granularity,
            ..Default::default()
        };
        let diagnostics = doc
            .compare_with_options(&edited, AUTHOR, DATE, &options)
            .unwrap();
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let mut doc = reopen(&mut doc);
        assert!(!kinds(&doc).is_empty(), "{granularity:?}");
        let mut back = rejected(&mut doc);
        assert!(
            !saved_main_xml(&mut back).contains("<w:ilvl"),
            "{granularity:?}"
        );
    }
}
