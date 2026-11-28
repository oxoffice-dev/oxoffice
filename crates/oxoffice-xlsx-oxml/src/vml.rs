//! The legacy drawing of a sheet (`xl/drawings/vmlDrawingN.vml`): the
//! shapes Excel draws notes and form controls with (M7 of #724).
//!
//! VML is not always well-formed XML (an unquoted attribute, an unclosed
//! `<br>` in a text box), so it is read leniently, by scanning its tags, and
//! written by replacing the ranges an edit names: everything else stays as
//! it was. A shape is a `v:shape` element; a note's is the one whose
//! `x:ClientData` has `ObjectType="Note"`, with its cell in `x:Row` and
//! `x:Column` (0-based) and its box in `x:Anchor` (left column, offset, top
//! row, offset, right column, offset, bottom row, offset). Other shapes
//! (buttons, check boxes) are listed with their kind and formulas.

use std::ops::Range;

/// A shape of a legacy drawing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shape {
    /// The whole `v:shape` element.
    pub range: Range<usize>,
    /// `ObjectType` of its `x:ClientData`: `Note`, `Button`, `Checkbox`...
    pub kind: Option<String>,
    /// The text range of `x:Row` and its value.
    pub row: Option<(Range<usize>, u32)>,
    /// The text range of `x:Column` and its value.
    pub column: Option<(Range<usize>, u32)>,
    /// The text range of `x:Anchor` and its eight numbers.
    pub anchor: Option<(Range<usize>, [i64; 8])>,
    /// The text ranges of the formulas (`x:FmlaLink`, `x:FmlaRange`,
    /// `x:FmlaTxbx`, `x:FmlaGroup`) and their text.
    pub formulas: Vec<(Range<usize>, String)>,
}

impl Shape {
    /// Whether this is a note's shape.
    pub fn is_note(&self) -> bool {
        self.kind.as_deref() == Some("Note")
    }
}

struct Tag<'a> {
    /// The start of `<`.
    start: usize,
    /// Just after `>`.
    end: usize,
    name: &'a str,
    closing: bool,
    self_closing: bool,
    attributes: &'a str,
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// The tags of `text` in order; comments and CDATA are skipped.
fn tags(text: &str) -> Vec<Tag<'_>> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(offset) = text[at..].find('<') {
        let start = at + offset;
        let rest = &text[start..];
        if rest.starts_with("<!--") {
            at = rest.find("-->").map_or(text.len(), |end| start + end + 3);
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            at = rest.find("]]>").map_or(text.len(), |end| start + end + 3);
            continue;
        }
        // The end of the tag: a `>` outside quotes.
        let mut quote = None;
        let mut end = None;
        for (index, byte) in bytes[start + 1..].iter().enumerate() {
            match (*byte, quote) {
                (b'"' | b'\'', None) => quote = Some(*byte),
                (b, Some(q)) if b == q => quote = None,
                (b'>', None) => {
                    end = Some(start + 1 + index + 1);
                    break;
                }
                _ => {}
            }
        }
        let Some(end) = end else { break };
        let inner = &text[start + 1..end - 1];
        at = end;
        if inner.starts_with(['?', '!']) {
            continue;
        }
        let closing = inner.starts_with('/');
        let self_closing = inner.ends_with('/');
        let body = inner
            .trim_start_matches('/')
            .trim_end_matches('/')
            .trim_start();
        let name_end = body.find(|c: char| c.is_whitespace()).unwrap_or(body.len());
        found.push(Tag {
            start,
            end,
            name: &body[..name_end],
            closing,
            self_closing,
            attributes: &body[name_end..],
        });
    }
    found
}

/// The value of attribute `name` in the text of a tag's attributes.
fn attribute(attributes: &str, name: &str) -> Option<String> {
    let mut rest = attributes;
    while let Some(at) = rest.find(name) {
        let before_ok = at == 0 || !rest.as_bytes()[at - 1].is_ascii_alphanumeric();
        let after = rest[at + name.len()..].trim_start();
        rest = &rest[at + name.len()..];
        if !before_ok {
            continue;
        }
        let Some(after) = after.strip_prefix('=') else {
            continue;
        };
        let after = after.trim_start();
        let quote = after.chars().next()?;
        if quote == '"' || quote == '\'' {
            let value = &after[1..];
            return Some(value[..value.find(quote)?].to_owned());
        }
        return Some(
            after
                .split(|c: char| c.is_whitespace() || c == '>')
                .next()?
                .to_owned(),
        );
    }
    None
}

/// The shapes of a legacy drawing, in order.
pub fn shapes(xml: &[u8]) -> Vec<Shape> {
    // Offsets are the bytes' only when they are UTF-8: no shape is read else.
    let Ok(text) = std::str::from_utf8(xml) else {
        return Vec::new();
    };
    let all = tags(text);
    let mut shapes = Vec::new();
    let mut index = 0;
    while index < all.len() {
        let tag = &all[index];
        index += 1;
        if tag.closing || tag.self_closing || local(tag.name) != "shape" {
            continue;
        }
        let name = tag.name;
        let mut shape = Shape {
            range: tag.start..tag.end,
            kind: None,
            row: None,
            column: None,
            anchor: None,
            formulas: Vec::new(),
        };
        let mut depth = 1;
        while index < all.len() {
            let inner = &all[index];
            index += 1;
            if inner.closing && inner.name == name {
                depth -= 1;
                if depth == 0 {
                    shape.range.end = inner.end;
                    break;
                }
                continue;
            }
            if !inner.closing && !inner.self_closing && inner.name == name {
                depth += 1;
                continue;
            }
            if inner.closing {
                continue;
            }
            let kind = local(inner.name);
            if kind == "ClientData" {
                shape.kind = attribute(inner.attributes, "ObjectType");
                continue;
            }
            if !matches!(
                kind,
                "Row" | "Column" | "Anchor" | "FmlaLink" | "FmlaRange" | "FmlaTxbx" | "FmlaGroup"
            ) || inner.self_closing
            {
                continue;
            }
            let content_end = text[inner.end..]
                .find('<')
                .map_or(text.len(), |at| inner.end + at);
            let range = inner.end..content_end;
            let value = text[range.clone()].to_owned();
            match kind {
                "Row" => shape.row = value.trim().parse().ok().map(|row| (range, row)),
                "Column" => shape.column = value.trim().parse().ok().map(|c| (range, c)),
                "Anchor" => {
                    let numbers: Vec<i64> = value
                        .split(',')
                        .filter_map(|part| part.trim().parse().ok())
                        .collect();
                    if let Ok(numbers) = <[i64; 8]>::try_from(numbers) {
                        shape.anchor = Some((range, numbers));
                    }
                }
                _ => shape.formulas.push((range, xml_unescape(&value))),
            }
        }
        shapes.push(shape);
    }
    shapes
}

/// The text of a formula element, its XML escapes resolved.
fn xml_unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// A formula written as text of a VML element.
pub fn escape_formula(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// `x:Anchor` text with its numbers.
pub fn write_anchor(numbers: &[i64; 8]) -> String {
    format!(
        "\n    {}",
        numbers
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const VML: &str = concat!(
        "<xml xmlns:v=\"urn:v\" xmlns:x=\"urn:x\"><v:shapetype id=\"t\"><v:stroke/></v:shapetype>",
        "<v:shape id=\"s1\" style='position:absolute;\n visibility:hidden'><v:textbox><div>a<br></div></v:textbox>",
        "<x:ClientData ObjectType=\"Note\"><x:Anchor>\n  5, 15, 3, 10, 6, 40, 7, 4</x:Anchor>",
        "<x:Row>4</x:Row><x:Column>4</x:Column></x:ClientData></v:shape>",
        "<v:shape id=\"s2\"><x:ClientData ObjectType='Checkbox'><x:FmlaLink>Sheet1!$A$1</x:FmlaLink>",
        "<x:Anchor>1, 2, 3, 4, 5, 6, 7, 8</x:Anchor></x:ClientData></v:shape></xml>"
    );

    #[test]
    fn notes_and_controls_are_read_with_their_cells_boxes_and_formulas() {
        let shapes = shapes(VML.as_bytes());
        assert_eq!(shapes.len(), 2);
        let note = &shapes[0];
        assert!(note.is_note());
        assert_eq!(
            (
                note.row.as_ref().unwrap().1,
                note.column.as_ref().unwrap().1
            ),
            (4, 4)
        );
        assert_eq!(note.anchor.as_ref().unwrap().1, [5, 15, 3, 10, 6, 40, 7, 4]);
        assert_eq!(&VML[note.range.clone()][..15], "<v:shape id=\"s1");
        assert!(VML[note.range.clone()].ends_with("</v:shape>"));
        let control = &shapes[1];
        assert_eq!(control.kind.as_deref(), Some("Checkbox"));
        assert_eq!(control.formulas[0].1, "Sheet1!$A$1");
        assert_eq!(&VML[control.formulas[0].0.clone()], "Sheet1!$A$1");
    }
}
