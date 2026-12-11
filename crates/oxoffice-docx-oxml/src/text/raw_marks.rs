//! Range marks and Word attributes read from and written as raw XML.

use super::*;

pub(super) fn push_comment_marker(
    markers: &mut Vec<CommentRangeMarker>,
    extra_xml: &[(usize, Vec<u8>)],
    run_index: usize,
    id: i32,
    start: bool,
    has_child_content: bool,
) {
    let raw_before = raw_xml_count_at(extra_xml, run_index);
    let marker = if start {
        CommentRangeMarker::Start {
            id,
            run_index,
            raw_before,
            has_child_content,
        }
    } else {
        CommentRangeMarker::End {
            id,
            run_index,
            raw_before,
            has_child_content,
        }
    };
    markers.push(marker);
}

/// Serialize one canonical comment or bookmark range marker.
pub(super) fn range_marker_xml(anchor: RangeAnchor<'_>, start: bool) -> Option<Vec<u8>> {
    let tag = match anchor {
        RangeAnchor::Comment(_) if start => "w:commentRangeStart",
        RangeAnchor::Comment(_) => "w:commentRangeEnd",
        RangeAnchor::Bookmark { .. } if start => "w:bookmarkStart",
        RangeAnchor::Bookmark { .. } => "w:bookmarkEnd",
        RangeAnchor::Permission { .. } if start => "w:permStart",
        RangeAnchor::Permission { .. } => "w:permEnd",
        RangeAnchor::Proofing { .. } => "w:proofErr",
    };
    let mut value = itoa::Buffer::new();
    let mut element = BytesStart::new(tag);
    match anchor {
        RangeAnchor::Comment(id)
        | RangeAnchor::Bookmark { id, .. }
        | RangeAnchor::Permission { id, .. } => {
            element.push_attribute(("w:id", value.format(id)));
        }
        RangeAnchor::Proofing { kind } => {
            let value = match (kind, start) {
                ("spell", true) => "spellStart",
                ("spell", false) => "spellEnd",
                ("gram", true) => "gramStart",
                ("gram", false) => "gramEnd",
                _ => return None,
            };
            element.push_attribute(("w:type", value));
        }
    }
    if let RangeAnchor::Bookmark { name, .. } = anchor
        && start
    {
        element.push_attribute(("w:name", name));
    }
    if let RangeAnchor::Permission { editor, group, .. } = anchor
        && start
    {
        if let Some(editor) = editor {
            element.push_attribute(("w:ed", editor));
        }
        if let Some(group) = group {
            element.push_attribute(("w:edGrp", group));
        }
    }
    let mut raw = Vec::new();
    Writer::new(&mut raw)
        .write_event(Event::Empty(element))
        .ok()?;
    Some(raw)
}

/// Rewrite the id of one facade-authored bookmark marker through `remap`,
/// leaving any other raw child unchanged.
pub(crate) fn remap_authored_bookmark_marker(
    raw: &mut Vec<u8>,
    remap: &std::collections::HashMap<i32, i32>,
) {
    let Ok(text) = std::str::from_utf8(raw) else {
        return;
    };
    if !(text.starts_with("<w:bookmarkStart ") || text.starts_with("<w:bookmarkEnd ")) {
        return;
    }
    let Some(attribute) = text.find("w:id=\"") else {
        return;
    };
    let value_start = attribute + "w:id=\"".len();
    let Some(value_end) = text[value_start..].find('"').map(|end| value_start + end) else {
        return;
    };
    let Ok(old) = text[value_start..value_end].parse::<i32>() else {
        return;
    };
    let Some(updated) = remap.get(&old) else {
        return;
    };
    let mut replaced = Vec::with_capacity(raw.len());
    replaced.extend_from_slice(&raw[..value_start]);
    replaced.extend_from_slice(updated.to_string().as_bytes());
    replaced.extend_from_slice(&raw[value_end..]);
    *raw = replaced;
}

/// Whether a preserved run child is a field character or field code, which
/// a run keeps as raw XML when the rest of its complex field lies in other
/// runs.
pub(super) fn raw_is_complex_field_part(raw: &[u8]) -> bool {
    let mut reader = Reader::from_reader(raw);
    let mut buffer = Vec::new();
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(element) | Event::Empty(element)) => {
                return [b"fldChar".as_slice(), b"instrText", b"delInstrText"]
                    .iter()
                    .any(|local| matches_local_name(element.name().as_ref(), local));
            }
            Ok(Event::Eof) | Err(_) => return false,
            _ => {}
        }
        buffer.clear();
    }
}

/// Return the id of a preserved comment range marker, or `None` for any
/// other raw child.
pub(crate) fn raw_comment_marker_id(raw: &[u8], word_prefixes: &[String]) -> Option<i32> {
    match raw_comment_range_marker(raw, word_prefixes, 0)? {
        CommentRangeMarker::Start { id, .. } | CommentRangeMarker::End { id, .. } => Some(id),
    }
}

pub(crate) fn raw_comment_range_marker(
    raw: &[u8],
    word_prefixes: &[String],
    boundary: usize,
) -> Option<CommentRangeMarker> {
    let mut reader = Reader::from_reader(raw);
    let mut buffer = Vec::new();
    loop {
        let event = reader.read_event_into(&mut buffer).ok()?;
        let has_child_content = matches!(event, Event::Start(_));
        match event {
            Event::Start(element) | Event::Empty(element) => {
                let prefixes = word_prefixes_at(&element, word_prefixes).ok()?;
                let name = element.name();
                if !is_word_element(name.as_ref(), b"commentRangeStart", &prefixes)
                    && !is_word_element(name.as_ref(), b"commentRangeEnd", &prefixes)
                {
                    return None;
                }
                let id = required_word_i32_attribute(&element, b"id", &prefixes).ok()?;
                return Some(
                    if is_word_element(name.as_ref(), b"commentRangeStart", &prefixes) {
                        CommentRangeMarker::Start {
                            id,
                            run_index: boundary,
                            raw_before: 0,
                            has_child_content,
                        }
                    } else {
                        CommentRangeMarker::End {
                            id,
                            run_index: boundary,
                            raw_before: 0,
                            has_child_content,
                        }
                    },
                );
            }
            Event::Eof => return None,
            _ => {}
        }
        buffer.clear();
    }
}

pub(crate) fn required_word_i32_attribute(
    element: &BytesStart<'_>,
    local: &[u8],
    word_prefixes: &[String],
) -> Result<i32> {
    for attribute in element.attributes() {
        let attribute = attribute?;
        let key = attribute.key.as_ref();
        let Some(separator) = key.iter().position(|byte| *byte == b':') else {
            continue;
        };
        if key.get(separator + 1..) == Some(local)
            && word_prefixes
                .iter()
                .any(|prefix| prefix.as_bytes() == &key[..separator])
        {
            let value = attribute
                .decoded_and_normalized_value(XmlVersion::Implicit1_0, element.decoder())?;
            return crate::shared::whole_number(
                element,
                &format!("w:{}", String::from_utf8_lossy(local)),
                &value,
            );
        }
    }
    Err(OxmlError::MissingElement(format!(
        "{} attribute",
        String::from_utf8_lossy(local)
    )))
}

pub(crate) fn optional_word_attribute(
    element: &BytesStart<'_>,
    local: &[u8],
    word_prefixes: &[String],
) -> Option<String> {
    for attribute in element.attributes().flatten() {
        let key = attribute.key.as_ref();
        let Some(separator) = key.iter().position(|byte| *byte == b':') else {
            continue;
        };
        if key.get(separator + 1..) == Some(local)
            && word_prefixes
                .iter()
                .any(|prefix| prefix.as_bytes() == &key[..separator])
        {
            return oxoffice_core::xml::attribute_text(&attribute)
                .ok()
                .map(std::borrow::Cow::into_owned);
        }
    }
    None
}

/// Source attribute ownership of modeled Word content leaves.
pub(crate) fn source_modeled_attributes(
    parent: &[u8],
    local: &[u8],
) -> Option<&'static [&'static [u8]]> {
    Some(match (parent, local) {
        (
            b"r",
            b"t"
            | b"delText"
            | b"instrText"
            | b"delInstrText"
            | b"tab"
            | b"noBreakHyphen"
            | b"softHyphen"
            | b"lastRenderedPageBreak",
        ) => &[],
        (b"r", b"br") => &[b"type", b"clear"],
        (b"r", b"footnoteReference" | b"endnoteReference") => &[b"id", b"customMarkFollows"],
        (b"r", b"commentReference") => &[b"id"],
        (b"r", b"fldChar") => &[b"fldCharType", b"fldLock", b"dirty"],
        (b"p" | b"hyperlink" | b"sdtContent", b"commentRangeStart" | b"commentRangeEnd") => {
            &[b"id"]
        }
        (b"p" | b"hyperlink" | b"sdtContent", b"bookmarkStart") => &[b"id", b"name"],
        (b"p" | b"hyperlink" | b"sdtContent", b"bookmarkEnd") => &[b"id"],
        (b"p", b"hyperlink") => &[b"anchor", b"tooltip", b"docLocation"],
        (b"p" | b"hyperlink" | b"sdtContent" | b"r", b"fldSimple") => {
            &[b"instr", b"fldLock", b"dirty"]
        }
        _ => return None,
    })
}

/// Values count as modeled only when the source reader actually retains their meaning.
pub(crate) fn source_value_is_modeled(
    parent: &[u8],
    local: &[u8],
    key: &[u8],
    value: &str,
) -> bool {
    if parent == b"r" && local == b"br" && key == b"type" {
        return matches!(value, "textWrapping" | "page" | "column");
    }
    if parent == b"r" && local == b"br" && key == b"clear" {
        return matches!(value, "none" | "left" | "right" | "all");
    }
    if parent == b"r" && matches!(local, b"footnoteReference" | b"endnoteReference") {
        if key == b"id" {
            return value.parse::<i32>().is_ok();
        }
        if key == b"customMarkFollows" {
            // The reader takes every on/off spelling; an off one is absent.
            return crate::shared::ST_OnOff::parse(value).is_some();
        }
    }
    if matches!(local, b"fldSimple" | b"fldChar") {
        if matches!(key, b"dirty" | b"fldLock") {
            return crate::shared::ST_OnOff::parse(value).is_some();
        }
        if key == b"fldCharType" {
            return matches!(value, "begin" | "separate" | "end");
        }
    }
    true
}
