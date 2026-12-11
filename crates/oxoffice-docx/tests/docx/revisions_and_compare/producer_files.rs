//! Files that Word opens and that a producer wrote with a harmless quirk: a
//! byte order mark, a numbering id written twice, a cell spanning no column.
//! A file compares with itself.

use std::io::Cursor;

use oxoffice_docx::ListLevel;
use oxoffice_opc::OpcPackage;

use super::*;

fn with_parts(doc: &mut Document, edit: impl FnOnce(&mut OpcPackage)) -> Document {
    let mut package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    edit(&mut package);
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    Document::from_bytes(&out.into_inner()).unwrap()
}

#[test]
fn a_file_whose_parts_start_with_a_byte_order_mark_compares_with_itself() {
    let mut doc = doc_with(&["one", "two"]);
    doc.set_header("head");
    let mut bom_parts = || {
        with_parts(&mut doc, |package| {
            let names = package
                .parts
                .keys()
                .filter(|name| name.starts_with("/word/") && name.ends_with(".xml"))
                .cloned()
                .collect::<Vec<_>>();
            for name in names {
                let mut bytes = b"\xEF\xBB\xBF".to_vec();
                bytes.extend_from_slice(package.get_part(&name).unwrap());
                package.set_part(&name, bytes);
            }
        })
    };
    let mut original = bom_parts();
    let edited = bom_parts();
    original.compare(&edited, AUTHOR, DATE).unwrap();
    assert_eq!(texts(&original), ["one", "two"]);
}

#[test]
fn a_numbering_part_repeating_an_instance_id_compares_and_is_kept() {
    let mut doc = Document::new();
    let definition = doc
        .add_numbering_definition(&[ListLevel::decimal().level_text("%1.")])
        .unwrap();
    let list = doc.add_numbering_instance(definition, &[]).unwrap();
    doc.add_paragraph("item").numbering(list, 0);
    let repeat = |doc: &mut Document| {
        with_parts(doc, |package| {
            let xml = String::from_utf8(package.get_part("/word/numbering.xml").unwrap().to_vec())
                .unwrap();
            let start = xml.find("<w:num ").unwrap();
            let end = start + xml[start..].find("</w:num>").unwrap() + "</w:num>".len();
            let instance = xml[start..end].to_owned();
            let repeated = format!("{}{instance}{}", &xml[..end], &xml[end..]);
            package.set_part("/word/numbering.xml", repeated.into_bytes());
        })
    };
    let mut original = repeat(&mut doc);
    let edited = repeat(&mut doc);
    let before =
        crate::support::package_parts(&original.to_bytes().unwrap())["word/numbering.xml"].clone();
    original.compare(&edited, AUTHOR, DATE).unwrap();
    let after =
        crate::support::package_parts(&original.to_bytes().unwrap())["word/numbering.xml"].clone();
    assert_eq!(after, before);
    assert_eq!(
        String::from_utf8_lossy(&after).matches("<w:num ").count(),
        2
    );
}

#[test]
fn a_cell_spanning_no_column_reads_as_one_column_wide() {
    let body = r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:gridSpan w:val="0"/></w:tcPr><w:p><w:r><w:t>a</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>b</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#;
    let mut original = doc_with_body(body);
    let edited = doc_with_body(body);
    original.compare(&edited, AUTHOR, DATE).unwrap();
    assert_eq!(original.tables()[0].row(0).unwrap().cell_count(), 2);
}
