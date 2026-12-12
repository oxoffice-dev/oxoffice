//! A part holding a character XML 1.0 cannot carry is refused, read or
//! written, with where the character is and what to remove.

use std::io::{Cursor, Write};

use oxoffice_opc::OpcPackage;

const PART: &str = "<?xml version=\"1.0\"?>\r\n<root>a\u{1}b</root>";
const REFUSAL: &str = "/data/part.xml holds U+0001 at line 2, column 8, a character XML 1.0 cannot carry, so no XML reader accepts that part: remove the character from the part, or from the text written into it";

#[test]
fn a_part_to_be_written_with_a_forbidden_character_is_refused() {
    let mut package = OpcPackage::new();
    package
        .content_types
        .add_override("/data/part.xml", "application/xml");
    package.set_part("/data/part.xml", PART.as_bytes().to_vec());
    let error = package.write_to(Cursor::new(Vec::new())).unwrap_err();
    assert_eq!(error.to_string(), REFUSAL);
}

#[test]
fn a_part_read_with_a_forbidden_character_is_refused() {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::DEFAULT;
    zip.start_file("[Content_Types].xml", options).unwrap();
    zip.write_all(
        br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/data/part.xml" ContentType="application/xml"/></Types>"#,
    )
    .unwrap();
    zip.start_file("data/part.xml", options).unwrap();
    zip.write_all(PART.as_bytes()).unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    let error = OpcPackage::from_reader(Cursor::new(bytes)).err().unwrap();
    assert_eq!(error.to_string(), REFUSAL);
}

/// The scan skips the blocks that are clean: a forbidden character is found
/// wherever it sits against a block edge, and a valid character that starts
/// with the byte of U+FFFE and U+FFFF is accepted.
#[test]
fn a_forbidden_character_is_found_at_any_offset_and_a_valid_one_with_the_same_lead_byte_is_not() {
    for padding in [0, 1, 63, 64, 65, 127, 128, 1000] {
        for (character, code_point) in [("\u{1}", 1), ("\u{FFFE}", 0xFFFE), ("\u{FFFF}", 0xFFFF)] {
            let xml = format!(
                "{}{character}",
                "a\t\r\n".repeat(padding / 4) + &" ".repeat(padding % 4)
            );
            let error = OpcPackage::reject_part_xml_characters("/data/part.xml", xml.as_bytes())
                .expect_err("the character is refused");
            assert!(
                error.to_string().contains(&format!("U+{code_point:04X}")),
                "{padding} {code_point}: {error}"
            );
            // A byte order mark or a valid character before it do not hide it.
            let after_valid = format!("\u{FEFF}\u{FF21}{xml}");
            assert!(
                OpcPackage::reject_part_xml_characters("/data/part.xml", after_valid.as_bytes())
                    .is_err(),
                "{padding} {code_point}"
            );
        }
        let valid = format!("{}\u{FF21}\u{20AC}", " ".repeat(padding));
        OpcPackage::reject_part_xml_characters("/data/part.xml", valid.as_bytes())
            .expect("a valid character is accepted");
    }
}
