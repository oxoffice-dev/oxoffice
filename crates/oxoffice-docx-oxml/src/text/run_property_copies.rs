//! Which `w:rPr` of a run Word reads: every copy written before the run's
//! first content child, merged in order with a later copy winning per
//! property; a copy after that content is not read and stays where it is.
//! See `specs/2026-12-14-docx-repeated-run-properties.md`.
//!
//! The run reader and every walker that counts a run's children against its
//! model (field spans, field rewrites, comparison run sources) take the
//! roles from here, so they agree on which copy holds the property slot.

use std::ops::Range;

use oxoffice_core::xml_reader::Reader;
use quick_xml::Writer;
use quick_xml::events::{BytesEnd, BytesStart, Event};

use crate::error::{OxmlError, Result};
use crate::numbering::word_prefixes_at;
use crate::properties::is_word_element;

/// What one direct child of a `w:r` is to the run's properties.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunPropertyRole {
    /// A written `w:rPr` before any content: `index` counts these copies
    /// from 0. The run reads them merged; the first one holds the slot the
    /// model's raw positions count.
    Leading { index: usize },
    /// A `w:rPr` after the run's first content child: Word does not read
    /// it, and the run keeps it verbatim as an unmodelled child.
    Trailing,
    /// A self-closing `w:rPr`: no formatting, wherever it is.
    Empty,
    /// A child that starts or continues the run's content.
    Content,
    /// Any other child: an element of another namespace.
    Other,
}

/// Whether a run child ends the place where Word reads `w:rPr`: any Word
/// element or `mc:AlternateContent` other than `w:rPr`. An element of
/// another namespace opens in Word only when that namespace is ignorable,
/// and Word drops it before it reads the run.
pub(crate) fn ends_leading_properties(start: &BytesStart<'_>, prefixes: &[String]) -> bool {
    let name = start.name();
    let local = start.local_name();
    if is_word_element(name.as_ref(), b"rPr", prefixes) {
        return false;
    }
    is_word_element(name.as_ref(), local.as_ref(), prefixes)
        || super::paragraph_projection::is_element_in_namespace(
            name.as_ref(),
            b"AlternateContent",
            crate::namespace::MC_NS,
            prefixes,
        )
}

/// Tracks the roles of a run's children in reading order.
#[derive(Debug, Default)]
pub(crate) struct RunPropertyCursor {
    content_seen: bool,
    leading: usize,
}

impl RunPropertyCursor {
    /// The role of the next direct child, `empty` when it is self-closing.
    pub(crate) fn next(
        &mut self,
        start: &BytesStart<'_>,
        prefixes: &[String],
        empty: bool,
    ) -> RunPropertyRole {
        if is_word_element(start.name().as_ref(), b"rPr", prefixes) {
            return if empty {
                RunPropertyRole::Empty
            } else if self.content_seen {
                RunPropertyRole::Trailing
            } else {
                self.leading += 1;
                RunPropertyRole::Leading {
                    index: self.leading - 1,
                }
            };
        }
        if ends_leading_properties(start, prefixes) {
            self.content_seen = true;
            return RunPropertyRole::Content;
        }
        RunPropertyRole::Other
    }
}

/// The direct children of the run `run_xml` starts with, each with its
/// byte range in `run_xml` and its role. `word_prefixes` is the scope the
/// run is read in.
#[doc(hidden)]
pub fn run_property_roles(
    run_xml: &[u8],
    word_prefixes: &[String],
) -> Result<Vec<(Range<usize>, RunPropertyRole)>> {
    let mut reader = Reader::from_reader(run_xml);
    reader.config_mut().trim_text(false);
    let mut buffer = Vec::new();
    let run_prefixes = loop {
        match reader.read_event_into(&mut buffer)? {
            Event::Start(root) => break word_prefixes_at(&root, word_prefixes)?.into_owned(),
            Event::Empty(_) | Event::Eof => return Ok(Vec::new()),
            _ => {}
        }
        buffer.clear();
    };
    let mut cursor = RunPropertyCursor::default();
    let mut roles = Vec::new();
    loop {
        buffer.clear();
        let before = reader.buffer_position() as usize;
        let (start, empty) = match reader.read_event_into(&mut buffer)? {
            Event::Start(start) => (start.into_owned(), false),
            Event::Empty(start) => (start.into_owned(), true),
            Event::End(_) | Event::Eof => break,
            _ => continue,
        };
        let prefixes = word_prefixes_at(&start, &run_prefixes)?;
        let role = cursor.next(&start, &prefixes, empty);
        if !empty {
            reader.read_to_end_into(start.name(), &mut Vec::new())?;
        }
        roles.push((before..reader.buffer_position() as usize, role));
    }
    Ok(roles)
}

/// One `w:rPr` holding the leading copies merged as Word reads them: each
/// child element by its qualified name, a later copy's element replacing an
/// earlier one in its place, new ones appended in their order; comments and
/// processing instructions kept in order. The attributes of the copies'
/// start tags (namespace declarations included) are joined, a later copy
/// winning per attribute. Lossless for every child the copies hold.
pub(crate) fn merge_run_property_copies(copies: &[Vec<u8>]) -> Result<Vec<u8>> {
    let mut name = Vec::new();
    let mut attributes: Vec<(Vec<u8>, BytesStart<'static>)> = Vec::new();
    let mut children: Vec<(Option<Vec<u8>>, Vec<u8>)> = Vec::new();
    for copy in copies {
        let mut reader = Reader::from_reader(copy.as_slice());
        reader.config_mut().trim_text(false);
        let mut buffer = Vec::new();
        let start = loop {
            match reader.read_event_into(&mut buffer)? {
                Event::Start(start) => break start.into_owned(),
                Event::Empty(_) | Event::Eof => {
                    return Err(OxmlError::InvalidValue(
                        "a merged w:rPr copy has no content".into(),
                    ));
                }
                _ => {}
            }
            buffer.clear();
        };
        name = start.name().as_ref().to_vec();
        for attribute in start.attributes() {
            let attribute = attribute?;
            let key = attribute.key.as_ref().to_vec();
            let mut holder = BytesStart::new("a");
            oxoffice_core::xml::push_raw_attribute(&mut holder, attribute);
            attributes.retain(|(known, _)| *known != key);
            attributes.push((key, holder.into_owned()));
        }
        loop {
            buffer.clear();
            let before = reader.buffer_position() as usize;
            let key = match reader.read_event_into(&mut buffer)? {
                Event::Start(child) => {
                    let key = child.name().as_ref().to_vec();
                    reader.read_to_end_into(child.name(), &mut Vec::new())?;
                    Some(key)
                }
                Event::Empty(child) => Some(child.name().as_ref().to_vec()),
                Event::Comment(_) | Event::PI(_) => None,
                Event::End(_) | Event::Eof => break,
                _ => continue,
            };
            let bytes = copy[before..reader.buffer_position() as usize].to_vec();
            match key.as_ref().and_then(|key| {
                children
                    .iter()
                    .position(|(known, _)| known.as_ref() == Some(key))
            }) {
                Some(at) => children[at].1 = bytes,
                None => children.push((key, bytes)),
            }
        }
    }
    let name = std::str::from_utf8(&name)?;
    let mut start = BytesStart::new(name);
    for (_, holder) in &attributes {
        for attribute in holder.attributes() {
            oxoffice_core::xml::push_raw_attribute(&mut start, attribute?);
        }
    }
    let mut writer = Writer::new(Vec::new());
    writer.write_event(Event::Start(start))?;
    for (_, bytes) in &children {
        writer.get_mut().extend_from_slice(bytes);
    }
    writer.write_event(Event::End(BytesEnd::new(name)))?;
    Ok(writer.into_inner())
}
