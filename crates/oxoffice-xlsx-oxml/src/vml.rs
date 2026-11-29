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
    /// The shape is shown on the sheet (`x:Visible`, or a `visibility:visible`
    /// style): a note is shown until the pointer leaves it only when its
    /// author asked for it to show always.
    pub visible: bool,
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
            visible: attribute(tag.attributes, "style").is_some_and(|style| {
                style
                    .replace(' ', "")
                    .to_ascii_lowercase()
                    .contains("visibility:visible")
            }),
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
            if kind == "Visible" {
                // `<x:Visible/>` or `True` shows the shape, `False` does not.
                let content = if inner.self_closing {
                    ""
                } else {
                    let end = text[inner.end..]
                        .find('<')
                        .map_or(text.len(), |at| inner.end + at);
                    text[inner.end..end].trim()
                };
                shape.visible = !content.eq_ignore_ascii_case("false");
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

/// The numbers of the shapes of a drawing (`_x0000_s1025` is 1025), in order.
pub fn shape_numbers(xml: &[u8]) -> Vec<u32> {
    let Ok(text) = std::str::from_utf8(xml) else {
        return Vec::new();
    };
    text.match_indices("_x0000_s")
        .filter_map(|(at, found)| {
            let digits: String = text[at + found.len()..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            digits.parse().ok()
        })
        .collect()
}

/// The `data` numbers of the `o:idmap` of a drawing (`data="1,2"`): the
/// blocks of 1024 shape ids it owns.
pub fn idmap_data(xml: &[u8]) -> Vec<u32> {
    let Ok(text) = std::str::from_utf8(xml) else {
        return Vec::new();
    };
    tags(text)
        .iter()
        .filter(|tag| !tag.closing && local(tag.name) == "idmap")
        .filter_map(|tag| attribute(tag.attributes, "data"))
        .flat_map(|data| {
            data.split(',')
                .filter_map(|number| number.trim().parse().ok())
                .collect::<Vec<u32>>()
        })
        .collect()
}

/// `xml` with block `data` added to the `data` of its `o:idmap` (`1` becomes
/// `1,2`); `None` when it has none.
pub fn add_idmap_block(xml: &[u8], data: u32) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(xml).ok()?;
    let tag = text.find("idmap")?;
    let value = tag + text[tag..].find("data=\"")? + "data=\"".len();
    let end = value + text[value..].find('"')?;
    Some(format!("{},{data}{}", &text[..end], &text[end..]).into_bytes())
}

/// The number of the next shape of a drawing, in the last block of its
/// `o:idmap` (ids `1024 * data + 1` to `+ 1023`); when that block is full,
/// the drawing takes the smallest block not in `used` and its bytes say so.
/// `None` when it has no `o:idmap` to extend.
pub fn allocate_shape_number(
    xml: &[u8],
    used: &std::collections::HashSet<u32>,
) -> Option<(Vec<u8>, u32)> {
    let last = *idmap_data(xml).last()?;
    let base = last * 1024;
    let top = shape_numbers(xml)
        .into_iter()
        .filter(|number| (base + 1..base + 1024).contains(number))
        .max();
    let next = top.map_or(base + 1, |top| top + 1);
    if next < base + 1024 {
        return Some((xml.to_vec(), next));
    }
    let data = (1..).find(|data| !used.contains(data))?;
    Some((add_idmap_block(xml, data)?, data * 1024 + 1))
}

/// The box Excel gives a new note on a cell (0-based `row`, `column`): from
/// one column right of the cell to three, from one row above it to three
/// below, as `review.xlsx` shows. The display is by column widths in Excel,
/// which sizes the box itself when it opens the file.
pub fn note_anchor(row: u32, column: u32) -> [i64; 8] {
    let (row, column) = (i64::from(row), i64::from(column));
    let columns = |at: i64| at.min(16_383);
    let top = (row - 1).max(0);
    let (top_offset, bottom, bottom_offset) = if row == 0 {
        (2, 3, 16)
    } else {
        (10, top + 4, 4)
    };
    [
        columns(column + 1),
        15,
        top,
        top_offset,
        columns(column + 3),
        15,
        bottom.min(1_048_575),
        bottom_offset,
    ]
}

/// The range of the value of the `style` attribute of the opening tag of
/// `shape`, and that value; `None` when the tag writes no style.
pub fn shape_style(xml: &[u8], shape: &Shape) -> Option<(Range<usize>, String)> {
    let text = std::str::from_utf8(xml).ok()?;
    let open = tags(text.get(shape.range.clone())?).into_iter().next()?;
    let tag_text = &text[shape.range.start + open.start..shape.range.start + open.end];
    let mut from = 0;
    while let Some(found) = tag_text[from..].find("style") {
        let at = from + found;
        from = at + "style".len();
        if at > 0 && !tag_text.as_bytes()[at - 1].is_ascii_whitespace() {
            continue;
        }
        let rest = tag_text[from..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else {
            continue;
        };
        let rest = rest.trim_start();
        let quote = rest.chars().next()?;
        if quote != '"' && quote != '\'' {
            return None;
        }
        let value_start = tag_text.len() - rest.len() + 1;
        let value_end = value_start + tag_text[value_start..].find(quote)?;
        let base = shape.range.start + open.start;
        return Some((
            base + value_start..base + value_end,
            tag_text[value_start..value_end].to_owned(),
        ));
    }
    None
}

/// Where a shape that lacks them takes a `style` attribute (just after its
/// tag name) and an `x:Anchor` (just after the start tag of its
/// `x:ClientData`, with that element's prefix; `None` when that element is
/// empty or missing, or already holds an `x:Anchor`, read or not).
pub fn insertion_points(xml: &[u8], shape: &Shape) -> (Option<usize>, Option<(usize, String)>) {
    let Some(text) = std::str::from_utf8(xml)
        .ok()
        .and_then(|text| text.get(shape.range.clone()))
    else {
        return (None, None);
    };
    let found = tags(text);
    let base = shape.range.start;
    let style = found
        .first()
        .map(|open| base + open.start + 1 + open.name.len());
    let has_anchor = found.iter().any(|tag| local(tag.name) == "Anchor");
    let anchor = found
        .iter()
        .find(|tag| !tag.closing && !tag.self_closing && local(tag.name) == "ClientData")
        .filter(|_| !has_anchor)
        .map(|tag| {
            let prefix = tag.name.rsplit_once(':').map_or("", |(prefix, _)| prefix);
            (base + tag.end, prefix.to_owned())
        });
    (style, anchor)
}

/// `style` with its `width` and `height` set to these points, the other
/// declarations kept in their order; added after `margin-top` (or at the
/// end) when it writes none.
pub fn sized_style(style: &str, width: f64, height: f64) -> String {
    let width = format!("width:{}pt", points(width));
    let height = format!("height:{}pt", points(height));
    let mut parts: Vec<String> = Vec::new();
    let (mut wrote_width, mut wrote_height) = (false, false);
    for part in style.split(';') {
        let name = part.split(':').next().unwrap_or("").trim();
        let lead: String = part.chars().take_while(|c| c.is_whitespace()).collect();
        if name.eq_ignore_ascii_case("width") {
            parts.push(format!("{lead}{width}"));
            wrote_width = true;
        } else if name.eq_ignore_ascii_case("height") {
            parts.push(format!("{lead}{height}"));
            wrote_height = true;
        } else {
            parts.push(part.to_owned());
        }
    }
    let mut missing = Vec::new();
    if !wrote_width {
        missing.push(width);
    }
    if !wrote_height {
        missing.push(height);
    }
    if !missing.is_empty() {
        let at = parts
            .iter()
            .position(|part| {
                part.split(':')
                    .next()
                    .is_some_and(|name| name.trim().eq_ignore_ascii_case("margin-top"))
            })
            .map_or(parts.len(), |at| at + 1);
        let at = if at == parts.len() && parts.last().is_some_and(|last| last.trim().is_empty()) {
            at - 1
        } else {
            at
        };
        for (offset, part) in missing.into_iter().enumerate() {
            parts.insert(at + offset, part);
        }
    }
    parts.join(";")
}

/// A number of points as a style writes it: at most two decimals, no
/// trailing zeros.
fn points(value: f64) -> String {
    let text = format!("{:.2}", (value * 100.0).round() / 100.0);
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// The `x:Anchor` of a box whose top-left corner is in column `column` at
/// `dx` pixels and row `row` at `dy` pixels, `width` by `height` pixels
/// wide, on columns and rows of the pixel sizes `column_pixels` and
/// `row_pixels` give (0 for a hidden one). The box ends at the last column
/// and row of the grid when it would go past.
pub fn span_anchor(
    (column, dx, row, dy): (i64, i64, i64, i64),
    (width, height): (i64, i64),
    column_pixels: impl Fn(i64) -> i64,
    row_pixels: impl Fn(i64) -> i64,
) -> [i64; 8] {
    let span = |start: i64, offset: i64, mut length: i64, size: &dyn Fn(i64) -> i64, last: i64| {
        let mut at = start;
        let mut room = (size(at) - offset).max(0);
        let mut used = offset;
        while length > room && at < last {
            length -= room;
            at += 1;
            room = size(at);
            used = 0;
        }
        // Past the last column or row, the box stops at its far edge.
        (
            at,
            if length > room {
                size(at)
            } else {
                used + length
            },
        )
    };
    let (right, right_offset) = span(column, dx, width, &column_pixels, 16_383);
    let (bottom, bottom_offset) = span(row, dy, height, &row_pixels, 1_048_575);
    [
        column,
        dx,
        row,
        dy,
        right,
        right_offset,
        bottom,
        bottom_offset,
    ]
}

const SHAPE_TYPE: &str = concat!(
    "<v:shapetype id=\"_x0000_t202\" coordsize=\"21600,21600\" o:spt=\"202\"\n",
    "  path=\"m,l,21600r21600,l21600,xe\">\n",
    "  <v:stroke joinstyle=\"miter\"/>\n",
    "  <v:path gradientshapeok=\"t\" o:connecttype=\"rect\"/>\n",
    " </v:shapetype>"
);

/// An empty legacy drawing as Excel writes it, its shape ids in the block
/// `data` (1 to 1024 are block 1's).
pub fn new_drawing(data: u32) -> String {
    format!(
        concat!(
            "<xml xmlns:v=\"urn:schemas-microsoft-com:vml\"\n",
            " xmlns:o=\"urn:schemas-microsoft-com:office:office\"\n",
            " xmlns:x=\"urn:schemas-microsoft-com:office:excel\">\n",
            " <o:shapelayout v:ext=\"edit\">\n",
            "  <o:idmap v:ext=\"edit\" data=\"{}\"/>\n",
            " </o:shapelayout>{}</xml>"
        ),
        data, SHAPE_TYPE
    )
}

/// The shape of a note on `row`, `column` (0-based), hidden, as Excel
/// writes it: `number` is the `_x0000_s` number, `z` its stacking order.
pub fn note_shape(number: u32, z: u32, row: u32, column: u32) -> String {
    let anchor = write_anchor(&note_anchor(row, column));
    format!(
        concat!(
            "<v:shape id=\"_x0000_s{number}\" type=\"#_x0000_t202\" style='position:absolute;\n",
            "  margin-left:{left}pt;margin-top:{top}pt;width:108pt;height:59.25pt;z-index:{z};\n",
            "  visibility:hidden' fillcolor=\"#ffffe1 [80]\" strokecolor=\"none [81]\"\n",
            "  o:insetmode=\"auto\">\n",
            "  <v:fill color2=\"#ffffe1 [80]\"/>\n",
            "  <v:shadow on=\"t\" color=\"none [81]\" obscured=\"t\"/>\n",
            "  <v:path o:connecttype=\"none\"/>\n",
            "  <v:textbox style='mso-direction-alt:auto'>\n",
            "   <div style='text-align:left'></div>\n",
            "  </v:textbox>\n",
            "  <x:ClientData ObjectType=\"Note\">\n",
            "   <x:MoveWithCells/>\n",
            "   <x:SizeWithCells/>\n",
            "   <x:Anchor>{anchor}</x:Anchor>\n",
            "   <x:AutoFill>False</x:AutoFill>\n",
            "   <x:Row>{row}</x:Row>\n",
            "   <x:Column>{column}</x:Column>\n",
            "  </x:ClientData>\n",
            " </v:shape>"
        ),
        number = number,
        z = z,
        left = (u64::from(column) + 1) * 48 + 11,
        top = u64::from(row.saturating_sub(1)) * 15 + 7,
        anchor = anchor,
        row = row,
        column = column,
    )
}

/// `xml` with `shape` written before the end of its root; the shape type
/// notes use goes first when the drawing has none. `None` when the
/// drawing is not UTF-8 text or has no end tag.
pub fn append_shape(xml: &[u8], shape: &str) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(xml).ok()?;
    let end = tags(text)
        .iter()
        .rev()
        .find(|tag| tag.closing && local(tag.name) == "xml")?
        .start;
    let mut out = text[..end].to_owned();
    if !text.contains("id=\"_x0000_t202\"") {
        out.push_str(SHAPE_TYPE);
    }
    out.push_str(shape);
    out.push_str(&text[end..]);
    Some(out.into_bytes())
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

    #[test]
    fn a_shape_is_shown_by_its_style_or_by_visible_unless_that_says_false() {
        let cases = [
            ("<v:shape style='visibility:hidden'>", "", false),
            (
                "<v:shape style='margin-left:1pt; visibility: visible'>",
                "",
                true,
            ),
            ("<v:shape style='visibility:hidden'>", "<x:Visible/>", true),
            ("<v:shape>", "", false),
            ("<v:shape style='Visibility:Visible'>", "", true),
            ("<v:shape>", "<x:Visible>True</x:Visible>", true),
            (
                "<v:shape style='visibility:hidden'>",
                "<x:Visible>False</x:Visible>",
                false,
            ),
        ];
        for (open, visible, expected) in cases {
            let xml = format!(
                "<xml>{open}<x:ClientData ObjectType=\"Note\">{visible}<x:Row>0</x:Row></x:ClientData></v:shape></xml>"
            );
            assert_eq!(shapes(xml.as_bytes())[0].visible, expected, "{xml}");
        }
    }

    #[test]
    fn a_note_shape_is_added_numbered_and_found_again() {
        let mut xml = new_drawing(1).into_bytes();
        assert_eq!(idmap_data(&xml), [1]);
        xml = append_shape(&xml, &note_shape(1025, 1, 4, 4)).unwrap();
        xml = append_shape(&xml, &note_shape(1026, 2, 0, 0)).unwrap();
        assert_eq!(shape_numbers(&xml), [1025, 1026]);
        let found = shapes(&xml);
        let cells: Vec<_> = found
            .iter()
            .map(|shape| {
                (
                    shape.row.as_ref().unwrap().1,
                    shape.column.as_ref().unwrap().1,
                )
            })
            .collect();
        assert_eq!(cells, [(4, 4), (0, 0)]);
        // The box is Excel's: review.xlsx's for E5, and the top row's.
        assert_eq!(
            found[0].anchor.as_ref().unwrap().1,
            [5, 15, 3, 10, 7, 15, 7, 4]
        );
        assert_eq!(
            found[1].anchor.as_ref().unwrap().1,
            [1, 15, 0, 2, 3, 15, 3, 16]
        );
        // One shape type, whatever the shapes added.
        assert_eq!(
            String::from_utf8(xml)
                .unwrap()
                .matches("<v:shapetype")
                .count(),
            1
        );
    }

    #[test]
    fn a_full_block_of_shape_ids_takes_the_next_free_one() {
        let used = std::collections::HashSet::from([1, 2]);
        let mut xml = new_drawing(1).into_bytes();
        assert_eq!(allocate_shape_number(&xml, &used).unwrap().1, 1025);
        xml = append_shape(&xml, &note_shape(2047, 1, 0, 0)).unwrap();
        // 2047 is the last id of block 1: block 3 is the first not used.
        let (bytes, number) = allocate_shape_number(&xml, &used).unwrap();
        assert_eq!(number, 3 * 1024 + 1);
        assert_eq!(idmap_data(&bytes), [1, 3]);
        // The next shape is numbered in the new block.
        let bytes = append_shape(&bytes, &note_shape(number, 2, 1, 0)).unwrap();
        assert_eq!(allocate_shape_number(&bytes, &used).unwrap().1, 3074);
        assert!(allocate_shape_number(b"<xml/>", &used).is_none());
    }
}

#[cfg(test)]
mod size_tests {
    use super::*;

    #[test]
    fn a_style_gets_its_size_replaced_or_added_after_the_margin() {
        assert_eq!(
            sized_style(
                "position:absolute;\n  margin-left:59pt;margin-top:1.5pt;width:108pt;height:59.25pt;z-index:1",
                300.0,
                12.345
            ),
            "position:absolute;\n  margin-left:59pt;margin-top:1.5pt;width:300pt;height:12.35pt;z-index:1"
        );
        assert_eq!(
            sized_style(
                "position:absolute;margin-top:2pt;visibility:hidden",
                100.0,
                50.0
            ),
            "position:absolute;margin-top:2pt;width:100pt;height:50pt;visibility:hidden"
        );
        assert_eq!(
            sized_style("z-index:1;", 10.0, 20.0),
            "z-index:1;width:10pt;height:20pt;"
        );
    }

    #[test]
    fn an_anchor_spans_the_pixels_of_the_columns_and_stops_at_the_grid_edge() {
        let anchor = span_anchor((1, 15, 0, 10), (400, 200), |_| 64, |_| 20);
        assert_eq!(anchor, [1, 15, 0, 10, 7, 31, 10, 10]);
        // A hidden column takes no pixels.
        let anchor = span_anchor(
            (1, 0, 0, 0),
            (100, 10),
            |c| if c == 2 { 0 } else { 64 },
            |_| 20,
        );
        assert_eq!(anchor, [1, 0, 0, 0, 3, 36, 0, 10]);
        let anchor = span_anchor((16_382, 0, 0, 0), (1000, 10), |_| 64, |_| 20);
        assert_eq!(anchor[4..6], [16_383, 64]);
    }

    #[test]
    fn a_shape_without_style_or_anchor_has_places_for_them() {
        let xml = "<xml><v:shape id=\"a\"><x:ClientData ObjectType=\"Note\"><x:Row>0</x:Row></x:ClientData></v:shape></xml>";
        let shape = shapes(xml.as_bytes()).remove(0);
        let (style, anchor) = insertion_points(xml.as_bytes(), &shape);
        assert_eq!(&xml[..style.unwrap()], "<xml><v:shape");
        let (at, prefix) = anchor.unwrap();
        assert!(xml[..at].ends_with("ObjectType=\"Note\">"));
        assert_eq!(prefix, "x");
        // An anchor that does not read is not doubled.
        let xml = "<xml><v:shape id=\"a\"><x:ClientData ObjectType=\"Note\"><x:Anchor/><x:Row>0</x:Row></x:ClientData></v:shape></xml>";
        let shape = shapes(xml.as_bytes()).remove(0);
        assert!(shape.anchor.is_none());
        assert_eq!(insertion_points(xml.as_bytes(), &shape).1, None);
    }

    #[test]
    fn the_style_of_a_shape_is_found_in_its_opening_tag() {
        let xml = concat!(
            "<xml><v:shape id=\"a\" type=\"#t\" style='position:absolute;width:1pt'>",
            "<x:ClientData ObjectType=\"Note\"><x:Row>0</x:Row></x:ClientData></v:shape></xml>"
        );
        let shape = shapes(xml.as_bytes()).remove(0);
        let (range, style) = shape_style(xml.as_bytes(), &shape).unwrap();
        assert_eq!(style, "position:absolute;width:1pt");
        assert_eq!(&xml[range], style);
    }
}
