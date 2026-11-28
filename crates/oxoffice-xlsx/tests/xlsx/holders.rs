//! The registry of holders (`holders.toml`) against the corpus: every part
//! of every workbook is of a kind the registry knows, and every value that
//! reads as a reference is an entry of it, so that no change leaves a
//! reference in a place nobody decided about.

use std::collections::BTreeSet;

use oxoffice_opc::OpcPackage;
use oxoffice_xlsx::holders::registry;
use oxoffice_xlsx_formula::{TokenKind, tokenize};
use quick_xml::events::Event;

use crate::support::{corpus_bytes, corpus_workbooks};

/// Whether a value is, or may be, a reference: it reads as a formula that
/// holds a cell, an area, rows, columns or a table reference.
fn reads_as_reference(value: &str) -> bool {
    // A GUID is not a reference; neither is a relationship id.
    value.len() < 4000
        && !value.starts_with('{')
        && !(value.starts_with("rId") && value[3..].bytes().all(|byte| byte.is_ascii_digit()))
        && tokenize(value).is_ok_and(|tokens| {
            tokens.iter().any(|token| {
                matches!(
                    token.kind,
                    TokenKind::Reference | TokenKind::StructuredReference
                )
            })
        })
}

/// The `(part kind, element, attribute)` of every value of a part that reads
/// as a reference.
fn candidates(xml: &[u8], kind: &str) -> BTreeSet<(String, String, Option<String>)> {
    let mut found = BTreeSet::new();
    let mut reader = quick_xml::Reader::from_reader(xml);
    let mut open: Vec<(String, String)> = Vec::new();
    loop {
        match reader.read_event().unwrap() {
            Event::Start(tag) | Event::Empty(tag) => {
                let local = String::from_utf8_lossy(tag.local_name().as_ref()).into_owned();
                for attribute in tag.attributes().flatten() {
                    let key = String::from_utf8_lossy(attribute.key.as_ref()).into_owned();
                    // A namespaced attribute is a relationship id, a revision id or
                    // an Ignorable list, never a cell or a formula.
                    if key.contains(':') {
                        continue;
                    }
                    let value = attribute
                        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        .unwrap();
                    if reads_as_reference(&value) {
                        found.insert((kind.to_owned(), local.clone(), Some(key)));
                    }
                }
                open.push((local, String::new()));
            }
            Event::Text(text) => {
                if let Some((_, buffer)) = open.last_mut() {
                    buffer.push_str(&text.decode().unwrap());
                }
            }
            Event::End(_) => {
                let (local, text) = open.pop().unwrap();
                if reads_as_reference(text.trim()) && !text.trim().is_empty() {
                    found.insert((kind.to_owned(), local, None));
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    found
}

#[test]
fn every_reference_of_the_corpus_is_a_known_holder() {
    let registry = registry();
    let mut unknown_parts = BTreeSet::new();
    let mut missing = BTreeSet::new();
    let mut walked = 0;
    for file in corpus_workbooks() {
        let package =
            OpcPackage::from_reader(std::io::Cursor::new(corpus_bytes(&file.path))).unwrap();
        for (name, bytes) in &package.parts {
            let Some(content_type) = package.content_types.content_type_for(name) else {
                continue;
            };
            if !(name.ends_with(".xml") || name.ends_with(".vml")) {
                continue;
            }
            let Some(kind) = registry.kind_of(content_type) else {
                unknown_parts.insert(format!("{content_type} ({})", file.path));
                continue;
            };
            if kind == "none" {
                continue;
            }
            // VML is not always well-formed XML: its formulas are read by
            // the sheet operations leniently, and listed by name here.
            if kind == "vmlDrawing" {
                continue;
            }
            walked += 1;
            for (kind, element, attribute) in candidates(bytes, kind) {
                let known = registry
                    .holders_of(&kind)
                    .any(|holder| holder.element == element && holder.attribute == attribute);
                if !known {
                    missing.insert(format!(
                        "part = \"{kind}\"  element = \"{element}\"  attr = {attribute:?}"
                    ));
                }
            }
        }
    }
    assert!(walked > 50, "the walk read {walked} parts");
    assert!(
        unknown_parts.is_empty(),
        "parts of a kind holders.toml does not know:\n{}",
        unknown_parts.into_iter().collect::<Vec<_>>().join("\n")
    );
    assert!(
        missing.is_empty(),
        "values that read as a reference and are no holder of holders.toml:\n{}",
        missing.into_iter().collect::<Vec<_>>().join("\n")
    );
}
