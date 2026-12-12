//! Rereading an edited package gives what writing it and reading it back
//! gives: the same package, or the same error, whichever path it takes.

use oxoffice_opc::{OpcError, OpcPackage, Relationships};
use std::io::Cursor;
use std::sync::Arc;

const LINK: &str = "urn:test:link";
const PACKAGE_RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

fn written(package: &OpcPackage) -> Result<Vec<u8>, OpcError> {
    let mut bytes = Cursor::new(Vec::new());
    package.write_to(&mut bytes)?;
    Ok(bytes.into_inner())
}

fn through_zip(package: &OpcPackage) -> Result<OpcPackage, OpcError> {
    OpcPackage::from_reader(Cursor::new(written(package)?))
}

/// A package as a read makes it: two parts, one relating to the other in
/// XML no write of oxoffice gives (single quotes, one line), an override
/// for each.
fn read_package() -> OpcPackage {
    let mut package = OpcPackage::new();
    package.content_types.add_default("xml", "application/xml");
    for name in ["/a.xml", "/b.xml"] {
        package.set_part(name, b"<x/>".to_vec());
        package
            .content_types
            .add_override(name, "application/test+xml");
    }
    let relationships = Relationships::from_xml(
        format!(
            "<Relationships xmlns='{PACKAGE_RELATIONSHIPS}'>\
             <Relationship Id='rId1' Type='{LINK}' Target='b.xml'/></Relationships>"
        )
        .as_bytes(),
    )
    .expect("the relationships read");
    package.set_part_rels("/a.xml", relationships);
    through_zip(&package).expect("the package reads back")
}

/// An edit of a package.
type Edit = fn(&mut OpcPackage);

#[test]
fn a_reread_matches_a_write_and_a_read() {
    let rows: &[(&str, Edit)] = &[
        ("a part rewritten", |p| {
            p.set_part("/b.xml", b"<y/>".to_vec())
        }),
        ("a part added with its override and relationship", |p| {
            p.set_part("/c.xml", b"<c/>".to_vec());
            p.content_types
                .add_override("/c.xml", "application/test+xml");
            p.get_or_create_part_rels("/a.xml").add(LINK, "c.xml");
        }),
        ("a part removed with its override and relationship", |p| {
            p.remove_part("/b.xml");
            p.remove_content_type_override("/b.xml");
            p.remove_relationships_where("/a.xml", |r| r.id == "rId1");
        }),
        ("a relationship set added to a part", |p| {
            p.get_or_create_part_rels("/b.xml").add(LINK, "a.xml");
        }),
        ("a package relationship added", |p| {
            p.package_rels.add(LINK, "a.xml");
        }),
        ("a default added", |p| {
            p.content_types
                .add_default("bin", "application/octet-stream");
        }),
        ("an override retyped", |p| {
            p.content_types
                .add_override("/b.xml", "application/other+xml");
        }),
        ("a forbidden character in a rewritten part", |p| {
            p.set_part("/b.xml", b"<y>\x01</y>".to_vec());
        }),
        ("a forbidden character in a relationship target", |p| {
            p.get_or_create_part_rels("/a.xml").add(LINK, "c\u{1}.xml");
        }),
        ("a relationship id given twice", |p| {
            let rels = p.get_part_rels_mut("/a.xml").expect("read");
            let twin = rels.items[0].clone();
            rels.items.push(twin);
        }),
        // The maps are written directly: the setters store a name under the
        // entry that already has its identity.
        ("a part named as another one in another case", |p| {
            p.parts
                .insert("/A.xml".to_string(), Arc::new(b"<x/>".to_vec()));
        }),
        ("an override named as another one in another case", |p| {
            p.content_types
                .overrides
                .insert("/B.xml".to_string(), "application/test+xml".to_string());
        }),
        (
            "a relationship owner named as another one in another case",
            |p| {
                let twin = p.get_part_rels("/a.xml").expect("read").clone();
                p.part_rels.insert("/A.xml".to_string(), twin.into());
            },
        ),
    ];
    for (case, edit) in rows {
        let read = read_package();
        let mut edited = read.clone();
        edit(&mut edited);
        let expected = through_zip(&edited).map_err(|error| error.to_string());
        let reread = edited.reread(&read).map_err(|error| error.to_string());
        match (reread, expected) {
            (Ok(mut reread), Ok(mut expected)) => {
                assert!(reread.same_package_as(&expected), "{case}");
                assert_eq!(written(&reread).ok(), written(&expected).ok(), "{case}");
                // Relationships that come back to the items read write what
                // the bytes written last give, not the bytes once read.
                let (mut back, mut expected_back) = (reread.clone(), expected.clone());
                for package in [&mut back, &mut expected_back] {
                    if let Some(relationships) = package.get_part_rels_mut("/a.xml") {
                        relationships.items =
                            read.get_part_rels("/a.xml").expect("read").items.clone();
                    }
                }
                assert_eq!(
                    written(&back).ok(),
                    written(&expected_back).ok(),
                    "{case}: back"
                );
                // The identifier counters stand as a read sets them.
                for package in [&mut reread, &mut expected] {
                    package.get_or_create_part_rels("/a.xml").add(LINK, "d.xml");
                }
                assert!(reread.same_package_as(&expected), "{case}: next id");
            }
            (reread, expected) => assert_eq!(reread.err(), expected.err(), "{case}"),
        }
    }
}
