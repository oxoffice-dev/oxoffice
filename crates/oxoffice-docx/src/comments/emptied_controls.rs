//! The inline content controls Google Docs tags `goog_rdk_N` that removing or
//! moving a comment leaves empty: the control that held nothing but the
//! comment's marks.

use std::collections::HashSet;
use std::ops::Range;

use oxoffice_core::xml_reader::NsReader;
use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};
use quick_xml::name::{Namespace, ResolveResult};

use crate::{Error, Result};

struct Control {
    range: Range<usize>,
    /// Its `w:id` and `w:tag`, which tell it from the others.
    key: (String, String),
    google: bool,
    empty: bool,
}

struct Frame {
    word: bool,
    local: Vec<u8>,
    start: usize,
    id: String,
    tag: String,
    /// For its content: an element or text child was seen.
    filled: bool,
    /// For a control: whether its content holds anything.
    content_filled: bool,
}

fn word_value(
    reader: &NsReader<&[u8]>,
    element: &BytesStart<'_>,
    name: &[u8],
) -> Result<Option<String>> {
    for attribute in element.attributes() {
        let attribute = attribute.map_err(|error| Error::Other(error.to_string()))?;
        let (namespace, local) = reader.resolver().resolve_attribute(attribute.key);
        if local.as_ref() == name
            && matches!(namespace, ResolveResult::Bound(Namespace(uri)) if uri == oxoffice_docx_oxml::namespace::W_NS.as_bytes())
        {
            return Ok(Some(
                attribute
                    .decoded_and_normalized_value(XmlVersion::Implicit1_0, reader.decoder())
                    .map_err(|error| Error::Other(error.to_string()))?
                    .into_owned(),
            ));
        }
    }
    Ok(None)
}

fn controls(xml: &[u8]) -> Result<Vec<Control>> {
    let mut reader = NsReader::from_reader(xml);
    reader.config_mut().trim_text(false);
    let mut buffer = Vec::new();
    let mut stack: Vec<Frame> = Vec::new();
    let mut found = Vec::new();
    loop {
        let start = reader.buffer_position() as usize;
        let event = reader
            .read_event_into(&mut buffer)
            .map_err(|error| Error::Other(error.to_string()))?;
        match event {
            Event::Start(ref element) | Event::Empty(ref element) => {
                let (namespace, local) = reader.resolver().resolve_element(element.name());
                let word = matches!(namespace, ResolveResult::Bound(Namespace(uri)) if uri == oxoffice_docx_oxml::namespace::W_NS.as_bytes());
                let local = local.as_ref().to_vec();
                // The control's own children: its properties, its content.
                let mut id = String::new();
                let mut tag = String::new();
                if word && matches!(local.as_slice(), b"id" | b"tag") {
                    let value = word_value(&reader, element, b"val")?.unwrap_or_default();
                    if stack
                        .last()
                        .is_some_and(|parent| parent.word && parent.local == b"sdtPr")
                        && let Some(control) = stack.iter_mut().rev().nth(1)
                    {
                        if local == b"id" {
                            control.id = value;
                        } else {
                            control.tag = value;
                        }
                    }
                }
                if let Some(parent) = stack.last_mut()
                    && parent.word
                    && parent.local == b"sdtContent"
                {
                    parent.filled = true;
                }
                if !matches!(event, Event::Empty(_)) {
                    stack.push(Frame {
                        word,
                        local,
                        start,
                        id: std::mem::take(&mut id),
                        tag: std::mem::take(&mut tag),
                        filled: false,
                        content_filled: false,
                    });
                }
            }
            Event::Text(ref text) => {
                if let Some(parent) = stack.last_mut()
                    && parent.word
                    && parent.local == b"sdtContent"
                    && !text.iter().all(u8::is_ascii_whitespace)
                {
                    parent.filled = true;
                }
            }
            Event::End(_) => {
                let Some(frame) = stack.pop() else {
                    continue;
                };
                if frame.word && frame.local == b"sdtContent" {
                    if let Some(control) = stack.last_mut() {
                        control.content_filled |= frame.filled;
                    }
                } else if frame.word && frame.local == b"sdt" {
                    found.push(Control {
                        range: frame.start..reader.buffer_position() as usize,
                        google: frame.tag.starts_with("goog_rdk_"),
                        key: (frame.id, frame.tag),
                        empty: !frame.content_filled,
                    });
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    Ok(found)
}

/// `after`, a part as a removal of comment marks rewrote `before`, without
/// the Google control (tagged `goog_rdk_N`) that is empty in it and was not
/// before: the control held nothing but the marks. One that was already
/// empty, or still holds anything, stays.
pub(crate) fn without_newly_emptied_controls(before: &[u8], after: Vec<u8>) -> Result<Vec<u8>> {
    if !String::from_utf8_lossy(before).contains("goog_rdk_") {
        return Ok(after);
    }
    let was_empty = controls(before)?
        .into_iter()
        .filter(|control| control.google && control.empty)
        .map(|control| control.key)
        .collect::<HashSet<_>>();
    let mut gone = controls(&after)?
        .into_iter()
        .filter(|control| control.google && control.empty && !was_empty.contains(&control.key))
        .map(|control| control.range)
        .collect::<Vec<_>>();
    gone.sort_by_key(|range| range.start);
    let mut after = after;
    for range in gone.into_iter().rev() {
        after.drain(range);
    }
    Ok(after)
}
