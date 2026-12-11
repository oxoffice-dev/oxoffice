//! A UTF-8 byte order mark is no part of an XML part: readers that locate
//! elements by offset would land three bytes early. A signed package keeps the
//! bytes its digests were made over.

use std::io::{Cursor, Write};

use oxoffice_opc::OpcPackage;

const PART: &[u8] = b"\xEF\xBB\xBF<?xml version=\"1.0\"?><root/>";

fn package(extra_part: &str) -> OpcPackage {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::DEFAULT;
    zip.start_file("[Content_Types].xml", options).unwrap();
    zip.write_all(
        br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/data/part.xml" ContentType="application/xml"/><Override PartName="/_xmlsignatures/sig1.xml" ContentType="application/xml"/><Default Extension="bin" ContentType="application/octet-stream"/></Types>"#,
    )
    .unwrap();
    for name in ["data/part.xml", "data/raw.bin"] {
        zip.start_file(name, options).unwrap();
        zip.write_all(PART).unwrap();
    }
    if !extra_part.is_empty() {
        zip.start_file(extra_part, options).unwrap();
        zip.write_all(b"<signature/>").unwrap();
    }
    OpcPackage::from_reader(Cursor::new(zip.finish().unwrap().into_inner())).unwrap()
}

#[test]
fn an_xml_part_is_read_without_its_byte_order_mark() {
    let package = package("");
    assert_eq!(
        package.get_part("/data/part.xml").unwrap(),
        &PART[3..],
        "the XML part loses its mark"
    );
    assert_eq!(
        package.get_part("/data/raw.bin").unwrap(),
        PART,
        "a part that is not XML is not touched"
    );
}

#[test]
fn a_signed_package_keeps_the_bytes_it_was_signed_over() {
    let package = package("_xmlsignatures/sig1.xml");
    assert_eq!(package.get_part("/data/part.xml").unwrap(), PART);
}
