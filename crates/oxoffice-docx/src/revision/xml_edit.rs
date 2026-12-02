//! Small edits of XML text: children added, names changed, declarations added.

use super::*;

/// Insert children at the actual direct Word property owner, keeping its QName.
pub(super) fn insert_first_children(
    xml: &[u8],
    local: &str,
    children: &[u8],
    destination: &[(String, String)],
) -> Result<Vec<u8>> {
    let tree = XmlTree::parse_in_scope(xml, &destination.iter().cloned().collect())?;
    let index = tree.direct_word_child(tree.root, local)?;
    let element = &tree.elements[index];
    let mut output = Vec::with_capacity(xml.len() + children.len() + element.name.len() + 3);
    if element.empty {
        let tag = oxoffice_core::xml_element::start_tag(&xml[element.start..])?;
        output.extend_from_slice(&xml[..element.start + tag.attributes_end]);
        output.push(b'>');
        output.extend_from_slice(children);
        output.extend_from_slice(format!("</{}>", element.name).as_bytes());
    } else {
        output.extend_from_slice(&xml[..element.open_end]);
        output.extend_from_slice(children);
    }
    output.extend_from_slice(&xml[element.open_end..]);
    Ok(output)
}

/// `children` written first in the root element of `element_xml`.
pub(super) fn prepend_children_to_element(element_xml: &[u8], children: &[u8]) -> Result<Vec<u8>> {
    let tag = oxoffice_core::xml_element::start_tag(element_xml)?;
    let close = element_xml[tag.attributes_end..]
        .iter()
        .position(|byte| *byte == b'>')
        .map(|at| tag.attributes_end + at)
        .ok_or_else(|| Error::Other("property owner XML has no start tag end".to_owned()))?;
    let mut output = Vec::with_capacity(element_xml.len() + children.len() + tag.name.len() + 3);
    if tag.self_closing {
        output.extend_from_slice(&element_xml[..tag.attributes_end]);
        output.push(b'>');
        output.extend_from_slice(children);
        output.extend_from_slice(format!("</{}>", tag.name).as_bytes());
    } else {
        output.extend_from_slice(&element_xml[..=close]);
        output.extend_from_slice(children);
    }
    output.extend_from_slice(&element_xml[close + 1..]);
    Ok(output)
}

pub(super) fn append_children_to_element(element_xml: &[u8], children: &[u8]) -> Result<Vec<u8>> {
    if children.is_empty() {
        return Ok(element_xml.to_vec());
    }

    let mut reader = Reader::from_reader(element_xml);
    reader.config_mut().trim_text(false);
    let mut buffer = Vec::new();
    let mut depth = 0usize;
    loop {
        let before = reader.buffer_position() as usize;
        match reader.read_event_into(&mut buffer).map_err(xml_error)? {
            Event::Start(_) => {
                depth += 1;
            }
            Event::Empty(_) if depth == 0 => {
                let mut output = element_xml[..before].to_vec();
                output.extend(
                    oxoffice_core::xml_element::replace_content(&element_xml[before..], children)?
                        .0,
                );
                return Ok(output);
            }
            Event::End(_) => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    let mut output = element_xml[..before].to_vec();
                    output.extend_from_slice(children);
                    output.extend_from_slice(&element_xml[before..]);
                    return Ok(output);
                }
            }
            Event::Eof => {
                return Err(Error::Other(
                    "property XML ended before its root element closed".to_owned(),
                ));
            }
            _ => {}
        }
        buffer.clear();
    }
}

pub(super) fn inject_namespace_declarations(
    open: &[u8],
    local: &[(String, String)],
    promoted: &[(String, String)],
) -> Vec<u8> {
    let missing = promoted
        .iter()
        .filter(|(prefix, _)| !local.iter().any(|(name, _)| name == prefix))
        .collect::<Vec<_>>();
    if missing.is_empty() {
        return open.to_vec();
    }

    let insertion =
        oxoffice_core::xml_element::start_tag(open).map_or(open.len(), |tag| tag.attributes_end);
    let mut output = Vec::with_capacity(open.len() + missing.len() * 24);
    output.extend_from_slice(&open[..insertion]);
    for (prefix, value) in missing {
        if prefix.is_empty() {
            output.extend_from_slice(b" xmlns=\"");
        } else {
            output.extend_from_slice(b" xmlns:");
            output.extend_from_slice(prefix.as_bytes());
            output.extend_from_slice(b"=\"");
        }
        write_xml_attribute_value(&mut output, value);
        output.push(b'"');
    }
    output.extend_from_slice(&open[insertion..]);
    output
}

fn write_xml_attribute_value(output: &mut Vec<u8>, value: &str) {
    for byte in value.bytes() {
        match byte {
            b'&' => output.extend_from_slice(b"&amp;"),
            b'<' => output.extend_from_slice(b"&lt;"),
            b'"' => output.extend_from_slice(b"&quot;"),
            b'\r' => output.extend_from_slice(b"&#xD;"),
            b'\n' => output.extend_from_slice(b"&#xA;"),
            b'\t' => output.extend_from_slice(b"&#x9;"),
            _ => output.push(byte),
        }
    }
}

pub(super) fn rename_element(raw: &[u8], qualified_name: &str, local: &str) -> Vec<u8> {
    let replacement = qualified_name
        .split_once(':')
        .map(|(prefix, _)| format!("{prefix}:{local}"))
        .unwrap_or_else(|| local.to_owned());
    let mut output = raw.to_vec();
    let Some(position) = raw
        .windows(qualified_name.len())
        .position(|window| window == qualified_name.as_bytes())
    else {
        return output;
    };
    // An element read empty may be written `<w:t></w:t>`: its raw then ends
    // with its own end tag, renamed with its start tag.
    if let Some(close) = raw.iter().rposition(|byte| *byte == b'<')
        && close > position
        && raw[close..].starts_with(b"</")
        && raw[close + 2..].starts_with(qualified_name.as_bytes())
        && raw[close + 2 + qualified_name.len()..]
            .iter()
            .all(|byte| byte.is_ascii_whitespace() || *byte == b'>')
    {
        output.splice(
            close + 2..close + 2 + qualified_name.len(),
            replacement.as_bytes().iter().copied(),
        );
    }
    output.splice(
        position..position + qualified_name.len(),
        replacement.as_bytes().iter().copied(),
    );
    output
}
