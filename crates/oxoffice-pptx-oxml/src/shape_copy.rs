//! The XML of a copy of one shape, edited byte by byte so that everything the
//! model does not know is kept.

use std::collections::HashMap;
use std::ops::Range;

use oxoffice_core::OxmlError;
use oxoffice_core::xml_reader::Reader;
use oxoffice_drawing::namespace::A_NS;
use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};

use crate::comments::local_name;
use crate::namespace::{MC_NS, NamespaceBindings, P_NS};
use crate::shape_tree::{Result, ShapeIdAllocator, shape_id_occurrences};

const A16_NS: &str = "http://schemas.microsoft.com/office/drawing/2014/main";

/// What changes in a copy besides its ids.
pub struct ShapeCopyOptions<'a> {
    /// EMU added to the position of the shape itself. The members of a group
    /// are placed in its own space and follow it.
    pub offset: (i64, i64),
    /// Make a placeholder an ordinary shape, a text box for a `p:sp`.
    pub detach_placeholder: bool,
    /// The next creation id, braces included.
    pub creation_id: &'a mut dyn FnMut() -> String,
}

/// The XML of a copy, and the ids of its shapes by the ids they are copied from.
pub struct ShapeCopy {
    pub xml: Vec<u8>,
    pub ids: HashMap<u32, u32>,
    /// Whether the shape holds a position, which an offset moves.
    pub positioned: bool,
}

/// Copies the namespace-complete XML of one shape-tree child.
///
/// Every shape in it takes a fresh id from `allocator`. Connectors stay glued
/// to the shapes copied with them and come off the others, as in PowerPoint.
/// Relationship ids are left to the caller.
pub fn copy_shape_xml(
    raw: &[u8],
    allocator: &mut ShapeIdAllocator,
    options: ShapeCopyOptions<'_>,
) -> Result<ShapeCopy> {
    let occurrences = shape_id_occurrences(raw, NamespaceBindings::default())?;
    let mut ids = HashMap::new();
    let mut edits: Vec<(Range<usize>, Vec<u8>)> = Vec::new();
    // The picture inside an embedded object has the id 0, which names nothing.
    for occurrence in occurrences
        .iter()
        .filter(|occurrence| occurrence.defines_shape && occurrence.id != 0)
    {
        ids.entry(occurrence.id)
            .or_insert_with(|| allocator.allocate());
    }
    for occurrence in occurrences {
        if let Some(id) = ids.get(&occurrence.id) {
            edits.push((occurrence.range, id.to_string().into_bytes()));
        }
    }

    let mut reader = Reader::from_reader(raw);
    let mut buffer = Vec::new();
    let mut scopes = vec![NamespaceBindings::default()];
    let mut path: Vec<Vec<u8>> = Vec::new();
    let mut inside_alternate = false;
    // The depth and start of an element being removed with its content.
    let mut removed: Option<(usize, usize)> = None;
    let mut positioned = false;
    loop {
        let start = reader.buffer_position() as usize;
        let event = reader.read_event_into(&mut buffer)?;
        let end = reader.buffer_position() as usize;
        match event {
            Event::Start(ref element) | Event::Empty(ref element) => {
                let opens = matches!(event, Event::Start(_));
                let scope = scopes
                    .last()
                    .ok_or_else(|| invalid("missing namespace scope"))?
                    .with_start(element)?;
                let name = element.name();
                let local = local_name(name.as_ref()).to_vec();
                let uri = scope.element_uri(name.as_ref());
                if path.is_empty() {
                    inside_alternate = uri == Some(MC_NS) && local == b"AlternateContent";
                }
                let shape_depth = if inside_alternate { 2 } else { 0 };
                let parents = path
                    .get(shape_depth + 1..)
                    .unwrap_or_default()
                    .iter()
                    .map(Vec::as_slice)
                    .collect::<Vec<_>>();
                let mut remove = false;
                match (uri, local.as_slice(), parents.as_slice()) {
                    (Some(A_NS), b"stCxn" | b"endCxn", _) => {
                        remove = attribute(raw, start, element, b"id")?
                            .and_then(|(_, _, value)| value.parse::<u32>().ok())
                            .is_none_or(|id| !ids.contains_key(&id));
                    }
                    (Some(A16_NS), b"creationId", _) => {
                        if let Some((_, value, _)) = attribute(raw, start, element, b"id")? {
                            edits.push((value, (options.creation_id)().into_bytes()));
                        }
                    }
                    // It names a shape of the slide's legacy VML drawing,
                    // which stays the original's.
                    (Some(P_NS), b"oleObj", _) => {
                        if let Some((whole, _, _)) = attribute(raw, start, element, b"spid")? {
                            edits.push((whole, Vec::new()));
                        }
                    }
                    (Some(A_NS), b"off", [b"spPr" | b"grpSpPr", b"xfrm"] | [b"xfrm"])
                        if path.len() > shape_depth =>
                    {
                        positioned = true;
                        for (key, delta) in [(b"x", options.offset.0), (b"y", options.offset.1)] {
                            if delta == 0 {
                                continue;
                            }
                            let (_, range, value) = attribute(raw, start, element, key)?
                                .ok_or_else(|| invalid("the shape position is incomplete"))?;
                            let moved = value
                                .parse::<i64>()
                                .ok()
                                .and_then(|value| value.checked_add(delta))
                                .ok_or_else(|| invalid("the shape position is out of range"))?;
                            edits.push((range, moved.to_string().into_bytes()));
                        }
                    }
                    (
                        Some(P_NS),
                        b"ph",
                        [b"nvSpPr" | b"nvPicPr" | b"nvGraphicFramePr", b"nvPr"],
                    ) => remove = options.detach_placeholder,
                    (Some(A_NS), b"spLocks", [b"nvSpPr", b"cNvSpPr"])
                    | (Some(A_NS), b"picLocks", [b"nvPicPr", b"cNvPicPr"])
                        if options.detach_placeholder =>
                    {
                        if let Some((whole, _, _)) = attribute(raw, start, element, b"noGrp")? {
                            edits.push((whole, Vec::new()));
                        }
                    }
                    (Some(P_NS), b"cNvSpPr", [b"nvSpPr"])
                        if options.detach_placeholder
                            && attribute(raw, start, element, b"txBox")?.is_none() =>
                    {
                        let at = start + 1 + name.as_ref().len();
                        edits.push((at..at, br#" txBox="1""#.to_vec()));
                    }
                    _ => {}
                }
                if remove && removed.is_none() {
                    if opens {
                        removed = Some((path.len(), start));
                    } else {
                        edits.push((start..end, Vec::new()));
                    }
                }
                if opens {
                    path.push(local);
                    scopes.push(scope);
                }
            }
            Event::End(_) => {
                path.pop();
                scopes.pop();
                if let Some((depth, from)) = removed
                    && depth == path.len()
                {
                    edits.push((from..end, Vec::new()));
                    removed = None;
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }

    edits.sort_by_key(|(range, _)| (range.start, std::cmp::Reverse(range.end)));
    let mut xml = Vec::with_capacity(raw.len());
    let mut copied = 0;
    for (range, replacement) in edits {
        // Inside an element removed whole.
        if range.start < copied {
            continue;
        }
        xml.extend_from_slice(&raw[copied..range.start]);
        xml.extend_from_slice(&replacement);
        copied = range.end;
    }
    xml.extend_from_slice(&raw[copied..]);
    Ok(ShapeCopy {
        xml,
        ids,
        positioned,
    })
}

/// One attribute: its byte range with the space before it, the range of its
/// value, and that value decoded.
type Attribute = (Range<usize>, Range<usize>, String);

/// Finds one unprefixed attribute of the tag at `start`.
fn attribute(
    raw: &[u8],
    start: usize,
    element: &BytesStart<'_>,
    name: &[u8],
) -> Result<Option<Attribute>> {
    for attribute in element.attributes() {
        let attribute = attribute?;
        if attribute.key.as_ref() != name {
            continue;
        }
        let value = attribute.value.as_ref();
        let at = |part: &[u8]| {
            (part.as_ptr() as usize)
                .checked_sub(element.as_ptr() as usize)
                .filter(|offset| offset + part.len() <= element.len())
                .map(|offset| start + 1 + offset)
                .ok_or_else(|| invalid("an attribute is outside its start tag"))
        };
        let (key_start, value_start) = (at(attribute.key.as_ref())?, at(value)?);
        let value_range = value_start..value_start + value.len();
        let blank = raw[..key_start]
            .iter()
            .rev()
            .take_while(|byte| byte.is_ascii_whitespace())
            .count();
        let decoded = attribute
            .decoded_and_normalized_value(XmlVersion::Implicit1_0, element.decoder())?
            .into_owned();
        return Ok(Some((
            key_start - blank..value_range.end + 1,
            value_range,
            decoded,
        )));
    }
    Ok(None)
}

fn invalid(message: &str) -> OxmlError {
    OxmlError::InvalidValue(message.to_owned())
}
