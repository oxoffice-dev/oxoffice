//! The element budget a Word package must fit to be read into the model.
//!
//! The model costs far more than the XML it comes from: an empty `<w:p/>` is
//! six bytes and about three kilobytes once read. Without a bound, a small
//! hostile package makes the reader exhaust memory and abort. The budget is
//! counted on the bytes of every XML part before any model is built, as one
//! total for the package, and refused by name.

use super::*;
use oxoffice_docx_oxml::namespace::W_NS;
use quick_xml::events::Event;
use quick_xml::name::ResolveResult;

/// What one package may hold when it is read, summed over its XML parts.
#[derive(Clone, Copy)]
pub(crate) struct ReadBudget {
    /// Word paragraphs, tables, rows and cells (`w:p`, `w:tbl`, `w:tr`,
    /// `w:tc`). Each costs about three kilobytes once read, so the budget
    /// keeps a package near three gigabytes at worst; a real document holds
    /// a few tens of thousands.
    pub(crate) blocks: usize,
    /// XML elements of any name.
    pub(crate) elements: usize,
}

pub(crate) const READ_BUDGET: ReadBudget = ReadBudget {
    blocks: 1_000_000,
    elements: 4_000_000,
};

/// Refuse a package whose XML parts hold, together, more than the read
/// budget allows. Every XML part counts: the reader models the main part,
/// the parts it relates to, the package-level parts (properties, custom
/// properties) and the relationship parts.
pub(super) fn check_read_budget(package: &OpcPackage) -> Result<()> {
    check_package_budget(package, READ_BUDGET)
}

fn check_package_budget(package: &OpcPackage, budget: ReadBudget) -> Result<()> {
    let mut parts = package
        .parts
        .iter()
        .filter(|(name, _)| is_xml_part(package, name))
        .collect::<Vec<_>>();
    parts.sort_unstable_by(|left, right| left.0.cmp(right.0));
    let mut used = ReadBudget {
        blocks: 0,
        elements: 0,
    };
    for (name, bytes) in parts {
        count_elements(bytes, budget, &mut used);
        if used.blocks > budget.blocks {
            return Err(Error::Other(format!(
                "the document holds more than {} Word paragraphs, tables, rows and cells \
                 (passed in part {name}), the read limit for one document",
                budget.blocks
            )));
        }
        if used.elements > budget.elements {
            return Err(Error::Other(format!(
                "the document holds more than {} XML elements (passed in part {name}), \
                 the read limit for one document",
                budget.elements
            )));
        }
    }
    Ok(())
}

fn is_xml_part(package: &OpcPackage, name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".xml")
        || lower.ends_with(".rels")
        || package
            .content_types
            .content_type_for(name)
            .is_some_and(|kind| kind.ends_with("+xml") || kind.ends_with("/xml"))
}

/// Add the elements and Word block elements of `xml` to `used`, stopping
/// once `budget` is passed. Malformed XML stops the count: the reader then
/// names the error itself.
fn count_elements(xml: &[u8], budget: ReadBudget, used: &mut ReadBudget) {
    let mut reader = oxoffice_core::xml_reader::NsReader::from_reader(xml);
    reader.verbatim().config_mut().check_end_names = false;
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        let (namespace, start) = match reader.read_resolved_event_into(&mut buffer) {
            Ok((namespace, Event::Start(start) | Event::Empty(start))) => (namespace, start),
            Ok((_, Event::Eof)) | Err(_) => break,
            Ok(_) => continue,
        };
        used.elements += 1;
        if matches!(namespace, ResolveResult::Bound(ns) if ns.as_ref() == W_NS.as_bytes())
            && matches!(start.local_name().as_ref(), b"p" | b"tbl" | b"tr" | b"tc")
        {
            used.blocks += 1;
        }
        if used.elements > budget.elements || used.blocks > budget.blocks {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

    fn package(parts: &[(&str, String)]) -> OpcPackage {
        let mut package = OpcPackage::new();
        for (name, xml) in parts {
            package.set_part(name, xml.clone().into_bytes());
        }
        package
    }

    fn body(inner: &str) -> String {
        format!("<w:document {W}><w:body>{inner}</w:body></w:document>")
    }

    #[test]
    fn a_package_is_refused_once_its_parts_together_pass_the_budget() {
        let budget = ReadBudget {
            blocks: 4,
            elements: 12,
        };
        let blocks = "more than 4 Word paragraphs";
        let elements = "more than 12 XML elements";
        let paragraphs = |count: usize| body(&"<w:p/>".repeat(count));
        // (parts, the refusal, or None when the package is read). The
        // document and body elements count as elements, not as blocks.
        type Row<'a> = (Vec<(&'a str, String)>, Option<&'a str>);
        let rows: Vec<Row> = vec![
            (vec![("/word/document.xml", paragraphs(4))], None),
            (vec![("/word/document.xml", paragraphs(5))], Some(blocks)),
            // A table, its row and its cell are blocks.
            (
                vec![(
                    "/word/document.xml",
                    body("<w:tbl><w:tr><w:tc><w:p/><w:p/></w:tc></w:tr></w:tbl>"),
                )],
                Some(blocks),
            ),
            // A header alone over the budget.
            (
                vec![
                    ("/word/document.xml", paragraphs(1)),
                    ("/word/header1.xml", paragraphs(5)),
                ],
                Some(blocks),
            ),
            // Each part under the budget, the parts together over it.
            (
                vec![
                    ("/word/document.xml", paragraphs(2)),
                    ("/word/header1.xml", paragraphs(2)),
                    ("/word/footer1.xml", paragraphs(1)),
                ],
                Some(blocks),
            ),
            // A `p` outside the Word namespace is an element, not a block.
            (
                vec![(
                    "/word/document.xml",
                    body(&r#"<k:p xmlns:k="urn:x"/>"#.repeat(5)),
                )],
                None,
            ),
            // Elements: 12 read, 13 refused, a package-level part counted.
            (
                vec![("/word/document.xml", body(&"<w:r/>".repeat(10)))],
                None,
            ),
            (
                vec![
                    ("/word/document.xml", body(&"<w:r/>".repeat(10))),
                    ("/docProps/custom.xml", "<a/>".to_owned()),
                ],
                Some(elements),
            ),
            // Comments, CDATA and the declaration are no elements, and a
            // part that is not XML is not counted.
            (
                vec![
                    (
                        "/word/document.xml",
                        format!(
                            "<?xml version=\"1.0\"?><!-- <w:p/> -->{}",
                            body("<w:p><w:r><![CDATA[<w:p/>]]></w:r></w:p>")
                        ),
                    ),
                    ("/word/media/image1.png", "<w:p/>".repeat(20)),
                ],
                None,
            ),
        ];
        for (index, (parts, refusal)) in rows.into_iter().enumerate() {
            let result = check_package_budget(&package(&parts), budget);
            match refusal {
                None => assert!(result.is_ok(), "row {index}: {result:?}"),
                Some(expected) => {
                    let error = result.err().map(|error| error.to_string());
                    assert!(
                        error
                            .as_deref()
                            .is_some_and(|error| error.contains(expected)),
                        "row {index}: {error:?}"
                    );
                }
            }
        }
    }
}
