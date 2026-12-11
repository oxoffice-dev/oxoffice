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

/// `xml` with each quoted attribute value that is a Strict name replaced by
/// its Transitional twin, or `None` when it holds none.
fn rewrite_quoted_names(xml: &[u8]) -> Option<Vec<u8>> {
    let prefix = STRICT_PREFIX.as_bytes();
    let mut out: Option<Vec<u8>> = None;
    let mut copied = 0;
    let mut index = 0;
    while index + 1 + prefix.len() <= xml.len() {
        let quote = xml[index];
        if (quote == b'"' || quote == b'\'') && xml[index + 1..].starts_with(prefix) {
            let start = index + 1;
            if let Some(length) = xml[start..].iter().position(|byte| *byte == quote)
                && let Ok(value) = std::str::from_utf8(&xml[start..start + length])
                && let Some(twin) = transitional_twin(value)
            {
                let out = out.get_or_insert_with(|| Vec::with_capacity(xml.len()));
                out.extend_from_slice(&xml[copied..start]);
                out.extend_from_slice(twin.as_bytes());
                copied = start + length;
                index = copied;
                continue;
            }
        }
        index += 1;
    }
    let mut out = out?;
    out.extend_from_slice(&xml[copied..]);
    Some(out)
}

fn rewrite_relationships(relationships: &mut Relationships) -> Result<bool> {
    let Some(rewritten) = rewrite_quoted_names(&relationships.to_xml()?) else {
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
        let Some(rewritten) = package.get_part(&name).and_then(rewrite_quoted_names) else {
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
    fn only_quoted_values_that_are_strict_names_are_rewritten() {
        let xml = br#"<a xmlns:w="http://purl.oclc.org/ooxml/wordprocessingml/main" x='http://purl.oclc.org/ooxml/officeDocument/math'>http://purl.oclc.org/ooxml/drawingml/main <b href="http://purl.oclc.org/ooxml/nothing/x"/></a>"#;
        let rewritten = String::from_utf8(rewrite_quoted_names(xml).unwrap()).unwrap();
        assert_eq!(
            rewritten,
            r#"<a xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" x='http://schemas.openxmlformats.org/officeDocument/2006/math'>http://purl.oclc.org/ooxml/drawingml/main <b href="http://purl.oclc.org/ooxml/nothing/x"/></a>"#
        );
        assert!(rewrite_quoted_names(b"<a/>").is_none());
    }
}
