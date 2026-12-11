//! Strict Open XML read as Transitional.
//!
//! A Strict package (Word's "Strict Open XML Document") names its
//! namespaces and relationship types under `http://purl.oclc.org/ooxml/`,
//! each Transitional one (`http://schemas.openxmlformats.org/<family>/2006/…`)
//! having a Strict twin of the same name. Some producers write a package with
//! only some of its parts Strict. [`strict_to_transitional`] rewrites every
//! such value in a package that was read, so a reader written for the
//! Transitional names reads either.

use crate::error::Result;
use crate::package::OpcPackage;
use crate::relationship::{Relationships, rel_types};

const STRICT_PREFIX: &str = "http://purl.oclc.org/ooxml/";
const FAMILIES: [&str; 5] = [
    "wordprocessingml",
    "spreadsheetml",
    "presentationml",
    "drawingml",
    "officeDocument",
];

/// The Transitional twin of a Strict namespace or relationship type, or
/// `None` for any other string.
pub fn transitional_twin(value: &str) -> Option<String> {
    let rest = value.strip_prefix(STRICT_PREFIX)?;
    let (family, tail) = rest.split_once('/')?;
    if !FAMILIES.contains(&family) {
        return None;
    }
    // The two property parts hyphenate their names in Transitional.
    let tail = match (family, tail) {
        ("officeDocument", "extendedProperties") => "extended-properties",
        ("officeDocument", "customProperties") => "custom-properties",
        ("officeDocument", "relationships/extendedProperties") => {
            "relationships/extended-properties"
        }
        ("officeDocument", "relationships/customProperties") => "relationships/custom-properties",
        _ => tail,
    };
    Some(format!(
        "http://schemas.openxmlformats.org/{family}/2006/{tail}"
    ))
}

/// Whether `attribute` of `element` names a Transitional-or-Strict namespace
/// in an XML part: a namespace declaration, or the `uri` of `a:graphicData`
/// (Strict gives it the namespace of the content it holds).
fn names_a_namespace(element: &[u8], attribute: &[u8]) -> bool {
    attribute == b"xmlns"
        || attribute.starts_with(b"xmlns:")
        || (attribute == b"uri" && element.ends_with(b"graphicData"))
}

/// Whether `attribute` of a relationship names its type (never its target).
fn names_a_relationship_type(_element: &[u8], attribute: &[u8]) -> bool {
    attribute == b"Type"
}

/// The tag `tag` (`<name a="v" …>`) with each value of an attribute `wanted`
/// accepts that is a Strict name replaced by its Transitional twin, or
/// `None` when it changes none.
fn rewrite_tag(tag: &[u8], wanted: fn(&[u8], &[u8]) -> bool) -> Option<Vec<u8>> {
    let name_end = tag
        .iter()
        .position(|byte| byte.is_ascii_whitespace())
        .unwrap_or(tag.len());
    let element = &tag[1..name_end];
    let mut out: Option<Vec<u8>> = None;
    let mut copied = 0;
    let mut index = name_end;
    while index < tag.len() {
        // An attribute name starts after white space and runs to `=`.
        if !tag[index].is_ascii_whitespace() {
            index += 1;
            continue;
        }
        let name_start = index + 1;
        let Some(equals) = tag[name_start..].iter().position(|byte| *byte == b'=') else {
            break;
        };
        let name = tag[name_start..name_start + equals].trim_ascii();
        let mut quote_at = name_start + equals + 1;
        while tag.get(quote_at).is_some_and(u8::is_ascii_whitespace) {
            quote_at += 1;
        }
        let Some(&quote) = tag.get(quote_at).filter(|q| **q == b'"' || **q == b'\'') else {
            break;
        };
        let start = quote_at + 1;
        let Some(length) = tag[start..].iter().position(|byte| *byte == quote) else {
            break;
        };
        if wanted(element, name)
            && let Ok(value) = std::str::from_utf8(&tag[start..start + length])
            && let Some(twin) = transitional_twin(value)
        {
            let out = out.get_or_insert_with(|| Vec::with_capacity(tag.len()));
            out.extend_from_slice(&tag[copied..start]);
            out.extend_from_slice(twin.as_bytes());
            copied = start + length;
        }
        index = start + length + 1;
    }
    let mut out = out?;
    out.extend_from_slice(&tag[copied..]);
    Some(out)
}

/// `xml` with, in each start tag, the Strict names `wanted` picks replaced by
/// their Transitional twins, or `None` when it holds none. Text, comments,
/// CDATA and every other attribute (a hyperlink target, a field instruction)
/// stay as they are.
fn rewrite_names(xml: &[u8], wanted: fn(&[u8], &[u8]) -> bool) -> Option<Vec<u8>> {
    let marker = STRICT_PREFIX.as_bytes();
    if !xml.windows(marker.len()).any(|window| window == marker) {
        return None;
    }
    let mut reader = quick_xml::Reader::from_reader(xml);
    let mut buffer = Vec::new();
    let mut out: Option<Vec<u8>> = None;
    let mut copied = 0;
    loop {
        let before = reader.buffer_position() as usize;
        let event = reader.read_event_into(&mut buffer).ok()?;
        let after = reader.buffer_position() as usize;
        match event {
            quick_xml::events::Event::Start(_) | quick_xml::events::Event::Empty(_) => {
                if let Some(tag) = rewrite_tag(&xml[before..after], wanted) {
                    let out = out.get_or_insert_with(|| Vec::with_capacity(xml.len()));
                    out.extend_from_slice(&xml[copied..before]);
                    out.extend_from_slice(&tag);
                    copied = after;
                }
            }
            quick_xml::events::Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    let mut out = out?;
    out.extend_from_slice(&xml[copied..]);
    Some(out)
}

fn rewrite_relationships(relationships: &mut Relationships) -> Result<bool> {
    let Some(rewritten) = rewrite_names(&relationships.to_xml()?, names_a_relationship_type) else {
        return Ok(false);
    };
    *relationships = Relationships::from_xml(&rewritten)?;
    Ok(true)
}

/// Rewrite the Strict namespaces and relationship types of `package` to
/// their Transitional twins, in its XML parts and relationships. Returns
/// whether it changed anything. A package with a digital signature is left
/// as it is: the rewrite would break what the signature covers.
pub fn strict_to_transitional(package: &mut OpcPackage) -> Result<bool> {
    if package
        .package_rels
        .get_by_type(rel_types::DIGITAL_SIGNATURE_ORIGIN)
        .is_some()
    {
        return Ok(false);
    }
    let mut changed = rewrite_relationships(&mut package.package_rels)?;
    for relationships in package.part_rels.values_mut() {
        changed |= rewrite_relationships(relationships)?;
    }
    let names: Vec<String> = package
        .parts
        .iter()
        .filter(|(name, _)| name.to_ascii_lowercase().ends_with(".xml"))
        .map(|(name, _)| name.clone())
        .collect();
    for name in names {
        let Some(rewritten) = package
            .get_part(&name)
            .and_then(|xml| rewrite_names(xml, names_a_namespace))
        else {
            continue;
        };
        package.set_part(&name, rewritten);
        changed = true;
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twins_follow_the_family_and_hyphenate_the_property_parts() {
        for (strict, transitional) in [
            (
                "http://purl.oclc.org/ooxml/wordprocessingml/main",
                "http://schemas.openxmlformats.org/wordprocessingml/2006/main",
            ),
            (
                "http://purl.oclc.org/ooxml/officeDocument/relationships/styles",
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles",
            ),
            (
                "http://purl.oclc.org/ooxml/drawingml/wordprocessingDrawing",
                "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
            ),
            (
                "http://purl.oclc.org/ooxml/officeDocument/extendedProperties",
                "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties",
            ),
            (
                "http://purl.oclc.org/ooxml/officeDocument/relationships/extendedProperties",
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties",
            ),
        ] {
            assert_eq!(transitional_twin(strict).as_deref(), Some(transitional));
        }
        assert_eq!(
            transitional_twin("http://purl.oclc.org/ooxml/other/x"),
            None
        );
        assert_eq!(transitional_twin("urn:x"), None);
    }

    #[test]
    fn only_namespace_declarations_and_graphic_uris_are_rewritten() {
        let xml = br#"<a xmlns:w="http://purl.oclc.org/ooxml/wordprocessingml/main" x='http://purl.oclc.org/ooxml/officeDocument/math'><a:graphicData uri="http://purl.oclc.org/ooxml/drawingml/chart"/>http://purl.oclc.org/ooxml/drawingml/main <b href="http://purl.oclc.org/ooxml/nothing/x"/></a>"#;
        let rewritten = String::from_utf8(rewrite_names(xml, names_a_namespace).unwrap()).unwrap();
        assert_eq!(
            rewritten,
            r#"<a xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" x='http://purl.oclc.org/ooxml/officeDocument/math'><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"/>http://purl.oclc.org/ooxml/drawingml/main <b href="http://purl.oclc.org/ooxml/nothing/x"/></a>"#
        );
        assert!(rewrite_names(b"<a/>", names_a_namespace).is_none());
    }

    #[test]
    fn a_relationship_target_is_never_rewritten() {
        let xml = br#"<Relationships><Relationship Id="rId1" Type="http://purl.oclc.org/ooxml/officeDocument/relationships/hyperlink" Target="http://purl.oclc.org/ooxml/wordprocessingml/main" TargetMode="External"/></Relationships>"#;
        let rewritten =
            String::from_utf8(rewrite_names(xml, names_a_relationship_type).unwrap()).unwrap();
        assert!(rewritten.contains(
            r#"Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="http://purl.oclc.org/ooxml/wordprocessingml/main""#
        ));
    }
}
