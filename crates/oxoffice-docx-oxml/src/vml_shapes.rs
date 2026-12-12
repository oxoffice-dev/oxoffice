//! VML shapes that are no lone picture: a `v:rect`, `v:roundrect` or `v:oval`
//! with a fill and an outline, a `v:line`, and a `v:group` of them and of
//! pictures, each in the group's coordinate space (`coordsize`,
//! `coordorigin`).
//!
//! The run keeps the `w:pict` verbatim. The reader here projects what it
//! holds into [`VmlShapes`], the rectangles, ovals and pictures in points
//! from the drawing's top-left corner, and the drawing is sized and placed
//! from the outermost shape's style as a lone picture is: in line, or
//! floating when the style says `position:absolute`.

use oxoffice_core::xml_reader::NsReader;
use quick_xml::events::{BytesStart, Event};

use crate::drawing::{CT_Drawing, SourceRect};
use crate::numbering::namespace_bindings;
use crate::vml_picture::{
    NO_SIZE_REASON, RELATIONSHIPS_NS, Shape, VML_NS, WORD_OFFICE_NS, crop_attributes,
    crop_rectangle, left_out_drawing, namespace_is, namespaced_attribute, picture_drawing,
    style_length, style_value, unqualified_attribute,
};

/// The most shapes one `w:pict` is drawn with.
const MAX_ITEMS: usize = 2_000;
/// What VML says when a group names no `coordsize`.
const DEFAULT_COORDINATE_SIZE: f64 = 1000.0;
/// What VML says when a shape names no `strokeweight`: 0.75 pt.
const DEFAULT_STROKE_WEIGHT: f64 = 0.75;

/// The shapes of one drawing, in paint order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VmlShapes {
    pub items: Vec<VmlItem>,
    /// The subject and the reason of a picture the render cannot place, when
    /// that is all this holds: it draws nothing and says so.
    pub left_out: Option<(String, String)>,
}

/// One shape, placed in points from the drawing's top-left corner.
#[derive(Debug, Clone, PartialEq)]
pub struct VmlItem {
    pub geometry: VmlGeometry,
    /// Left, top, width and height. A line has the box its end points span.
    pub rect: [f64; 4],
    /// Clockwise turn about the centre of the box, in degrees.
    pub degrees: f64,
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
    /// The turns and flips of the groups the shape is in, innermost first,
    /// each about its group's centre, applied after the shape's own.
    pub turns: Vec<VmlTurn>,
    pub fill: Option<VmlFill>,
    pub stroke: Option<VmlStroke>,
}

/// A group's own rotation and flip.
#[derive(Debug, Clone, PartialEq)]
pub struct VmlTurn {
    /// The centre of the group's box, in points.
    pub centre: (f64, f64),
    pub degrees: f64,
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum VmlGeometry {
    Rect,
    /// A rectangle with rounded corners: the radius as a fraction of the
    /// shorter side.
    RoundRect {
        corner: f64,
    },
    Oval,
    /// A line from the box's top-left corner to its bottom-right one, before
    /// the flips that say the other diagonal.
    Line,
    /// A picture: the relationship id of its image part, and the part of it
    /// `v:imagedata` crops to, if any.
    Picture {
        relationship_id: String,
        crop: Option<SourceRect>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct VmlFill {
    /// `RRGGBB`.
    pub color: String,
    pub opacity: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VmlStroke {
    /// `RRGGBB`.
    pub color: String,
    /// In points.
    pub weight: f64,
}

/// The coordinate space the children of a group are written in.
#[derive(Clone, Copy)]
struct Space {
    /// Points to one coordinate unit.
    scale: (f64, f64),
    /// The coordinate at the group's top-left corner.
    origin: (f64, f64),
    /// The group's top-left corner, in points from the drawing's.
    offset: (f64, f64),
}

/// Whether `value` is a bare number, a length in the group's coordinates.
fn is_plain(value: &str) -> bool {
    let digits = value.trim().trim_start_matches(['-', '+']);
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit() || c == '.')
}

impl Space {
    /// A point of a `from` or `to` attribute, `x,y`, in points.
    fn point(&self, value: &str) -> Option<(f64, f64)> {
        let (x, y) = value.split_once(',')?;
        let axis = |text: &str, scale: f64, origin: f64, offset: f64| -> Option<f64> {
            if is_plain(text) {
                Some(offset + (text.trim().parse::<f64>().ok()? - origin) * scale)
            } else {
                Some(offset + length_of(text)?)
            }
        };
        Some((
            axis(x, self.scale.0, self.origin.0, self.offset.0)?,
            axis(y, self.scale.1, self.origin.1, self.offset.1)?,
        ))
    }

    /// The box a child's style places, in points.
    fn place(&self, style: &str) -> Option<[f64; 4]> {
        let length = |names: &[&str], scale: f64, origin: f64| -> Option<f64> {
            names.iter().find_map(|name| {
                let value = style_value(style, name)?;
                if is_plain(&value) {
                    Some((value.trim().parse::<f64>().ok()? - origin) * scale)
                } else {
                    style_length(style, name)
                }
            })
        };
        let size = |name: &str, scale: f64| -> Option<f64> {
            let value = style_value(style, name)?;
            if is_plain(&value) {
                Some(value.trim().parse::<f64>().ok()? * scale)
            } else {
                style_length(style, name)
            }
        };
        let x = length(&["left", "margin-left"], self.scale.0, self.origin.0).unwrap_or(0.0);
        let y = length(&["top", "margin-top"], self.scale.1, self.origin.1).unwrap_or(0.0);
        let width = size("width", self.scale.0)?;
        let height = size("height", self.scale.1)?;
        (width.is_finite() && height.is_finite()).then_some([
            self.offset.0 + x,
            self.offset.1 + y,
            width,
            height,
        ])
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Kind {
    Group,
    Rect,
    RoundRect,
    Oval,
    Line,
    Picture,
}

/// One drawable element being read.
struct Pending {
    kind: Kind,
    style: String,
    fill_color: Option<String>,
    stroke_color: Option<String>,
    stroke_weight: Option<f64>,
    filled: bool,
    stroked: bool,
    fill_opacity: Option<f64>,
    fill_solid: bool,
    corner: f64,
    relationship_id: Option<String>,
    crop: [Option<String>; 4],
    from: Option<(f64, f64)>,
    to: Option<(f64, f64)>,
    /// The space a group's children are in.
    space: Option<Space>,
    rect: Option<[f64; 4]>,
    /// The element depth it opened at.
    depth: usize,
    /// How many items were read before it opened: a group's own start.
    items_start: usize,
}

/// The shapes `raw`, a `w:pict`, holds, as a drawing layout can place. `None`
/// for a picture of one `v:shape` (that is [`crate::vml_picture`]'s), and for
/// a pict that draws nothing.
pub(crate) fn parse_vml_shapes(raw: &[u8], inherited_prefixes: &[String]) -> Option<CT_Drawing> {
    let raw = crate::text::raw_with_external_bindings(raw, &namespace_bindings(inherited_prefixes))
        .ok()?;
    let mut reader = NsReader::from_reader(raw.as_slice());
    reader.config_mut().trim_text(false);
    let mut buffer = Vec::new();
    let mut skipped = 0_usize;
    let mut depth = 0_usize;
    let mut open: Vec<Pending> = Vec::new();
    let mut items: Vec<VmlItem> = Vec::new();
    // The outermost shape: its style frames the drawing.
    let mut frame: Option<(String, Option<String>)> = None;
    let mut top_done = false;
    // The first shape this could not size, and so does not draw.
    let mut left_out: Option<(String, &str)> = None;
    loop {
        let (namespace, event) = reader.read_resolved_event_into(&mut buffer).ok()?;
        match event {
            Event::Start(ref element) | Event::Empty(ref element) => {
                let is_start = matches!(event, Event::Start(_));
                let vml = namespace_is(&namespace, VML_NS);
                let word_office = namespace_is(&namespace, WORD_OFFICE_NS);
                let local = element.local_name();
                let local = local.as_ref();
                if skipped > 0 {
                    if is_start {
                        skipped += 1;
                    }
                } else if vml && matches!(local, b"textbox" | b"shapetype" | b"formulas") {
                    if is_start {
                        skipped = 1;
                    }
                } else if vml
                    && matches!(
                        local,
                        b"group" | b"rect" | b"roundrect" | b"oval" | b"line" | b"shape"
                    )
                {
                    let kind = match local {
                        b"group" => Kind::Group,
                        b"rect" => Kind::Rect,
                        b"roundrect" => Kind::RoundRect,
                        b"oval" => Kind::Oval,
                        b"line" => Kind::Line,
                        _ => Kind::Picture,
                    };
                    let top = open.is_empty();
                    if top && matches!(kind, Kind::Picture | Kind::Line) {
                        // A lone `v:shape` is a picture, read elsewhere; a
                        // line is framed by nothing.
                        return None;
                    }
                    if top && top_done {
                        // A second outermost shape is not framed.
                        if is_start {
                            skipped = 1;
                        }
                        buffer.clear();
                        continue;
                    }
                    let style =
                        unqualified_attribute(&reader, element, b"style").unwrap_or_default();
                    let mut pending = pending_from(&reader, element, kind, style, depth);
                    let parent_space = open.iter().rev().find_map(|parent| parent.space);
                    if kind == Kind::Line {
                        let raw_point = |name: &[u8]| {
                            let value = unqualified_attribute(&reader, element, name)?;
                            parent_space?.point(&value)
                        };
                        pending.from = raw_point(b"from");
                        pending.to = raw_point(b"to");
                    }
                    let rect = if top {
                        let size = style_length(&pending.style, "width")
                            .zip(style_length(&pending.style, "height"));
                        let Some((width, height)) = size else {
                            // No frame, so nothing to draw: say so, unless
                            // the shape is hidden.
                            if is_hidden(&pending.style) {
                                return None;
                            }
                            return Some(left_out_drawing(shape_subject(kind), NO_SIZE_REASON));
                        };
                        frame = Some((pending.style.clone(), None));
                        top_done = true;
                        Some([0.0, 0.0, width, height])
                    } else {
                        // A line has no box of its own: its end points make it.
                        parent_space.and_then(|space| {
                            if kind == Kind::Line {
                                Some([0.0; 4])
                            } else {
                                space.place(&pending.style)
                            }
                        })
                    };
                    if rect.is_none() && !is_hidden(&pending.style) {
                        left_out.get_or_insert((shape_subject(kind), NO_SIZE_REASON));
                    }
                    pending.rect = rect;
                    pending.items_start = items.len();
                    if pending.kind == Kind::Group {
                        pending.space = rect.map(|rect| group_space(&reader, element, rect));
                    }
                    if is_start {
                        open.push(pending);
                        depth += 1;
                    } else if !finish_into(pending, &mut items) {
                        return None;
                    }
                } else if let Some(pending) = open.last_mut() {
                    if vml && local == b"fill" {
                        fill_child(&reader, element, pending);
                    } else if vml && local == b"stroke" {
                        stroke_child(&reader, element, pending);
                    } else if vml && local == b"imagedata" {
                        pending.relationship_id = pending.relationship_id.take().or_else(|| {
                            namespaced_attribute(&reader, element, RELATIONSHIPS_NS, b"id")
                        });
                        pending.crop = crop_attributes(&reader, element);
                    } else if word_office
                        && local == b"wrap"
                        && open.len() == 1
                        && let Some((_, wrap)) = frame.as_mut()
                    {
                        *wrap = unqualified_attribute(&reader, element, b"type");
                    }
                }
                if is_start && skipped == 0 && !matches!(event, Event::Empty(_)) {
                    // Elements that are not drawables count too, so an end
                    // tag finds its own start.
                    if !(vml
                        && matches!(
                            local,
                            b"group" | b"rect" | b"roundrect" | b"oval" | b"line" | b"shape"
                        ))
                    {
                        depth += 1;
                    }
                }
            }
            Event::End(_) => {
                if skipped > 0 {
                    skipped -= 1;
                } else {
                    depth = depth.saturating_sub(1);
                    if open.last().is_some_and(|pending| pending.depth == depth) {
                        let pending = open.pop()?;
                        if !finish_into(pending, &mut items) {
                            return None;
                        }
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    if items.is_empty() {
        return left_out.map(|(subject, reason)| left_out_drawing(subject, reason));
    }
    let (style, wrap) = frame?;
    let mut drawing = picture_drawing(Shape {
        style,
        relationship_id: Some(String::new()),
        wrap,
        ..Shape::default()
    })?;
    let shapes = Box::new(VmlShapes {
        items,
        left_out: left_out.map(|(subject, reason)| (subject, reason.to_owned())),
    });
    match (&mut drawing.inline, &mut drawing.anchor) {
        (Some(inline), _) => inline.vml = Some(shapes),
        (_, Some(anchor)) => anchor.vml = Some(shapes),
        _ => return None,
    }
    Some(drawing)
}

/// What a note calls a shape of this kind.
fn shape_subject(kind: Kind) -> String {
    match kind {
        Kind::Group => "VML group",
        Kind::Rect => "VML rectangle",
        Kind::RoundRect => "VML rounded rectangle",
        Kind::Oval => "VML oval",
        Kind::Line => "VML line",
        Kind::Picture => "VML picture",
    }
    .to_owned()
}

fn pending_from(
    reader: &NsReader<&[u8]>,
    element: &BytesStart<'_>,
    kind: Kind,
    style: String,
    depth: usize,
) -> Pending {
    let attribute = |name: &[u8]| unqualified_attribute(reader, element, name);
    let truth = |name: &[u8], default: bool| {
        attribute(name).map_or(default, |value| {
            !matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "f" | "false" | "no" | "0"
            )
        })
    };
    Pending {
        kind,
        style,
        fill_color: attribute(b"fillcolor").and_then(|value| color_of(&value)),
        stroke_color: attribute(b"strokecolor").and_then(|value| color_of(&value)),
        stroke_weight: attribute(b"strokeweight").and_then(|value| length_of(&value)),
        filled: truth(b"filled", true),
        stroked: truth(b"stroked", true),
        fill_opacity: None,
        fill_solid: true,
        corner: attribute(b"arcsize").map_or(0.2, |value| fraction_of(&value).unwrap_or(0.2)),
        relationship_id: None,
        crop: Default::default(),
        from: None,
        to: None,
        space: None,
        rect: None,
        depth,
        items_start: 0,
    }
}

fn fill_child(reader: &NsReader<&[u8]>, element: &BytesStart<'_>, pending: &mut Pending) {
    let attribute = |name: &[u8]| unqualified_attribute(reader, element, name);
    if let Some(color) = attribute(b"color").and_then(|value| color_of(&value)) {
        pending.fill_color = Some(color);
    }
    if let Some(opacity) = attribute(b"opacity").and_then(|value| fraction_of(&value)) {
        pending.fill_opacity = Some(opacity);
    }
    if attribute(b"on").is_some_and(|value| matches!(value.as_str(), "f" | "false")) {
        pending.filled = false;
    }
    // A gradient, a tile or a picture fill is no flat colour.
    if attribute(b"type").is_some_and(|value| value != "solid") {
        pending.fill_solid = false;
    }
}

fn stroke_child(reader: &NsReader<&[u8]>, element: &BytesStart<'_>, pending: &mut Pending) {
    let attribute = |name: &[u8]| unqualified_attribute(reader, element, name);
    if let Some(color) = attribute(b"color").and_then(|value| color_of(&value)) {
        pending.stroke_color = Some(color);
    }
    if let Some(weight) = attribute(b"weight").and_then(|value| length_of(&value)) {
        pending.stroke_weight = Some(weight);
    }
    if attribute(b"on").is_some_and(|value| matches!(value.as_str(), "f" | "false")) {
        pending.stroked = false;
    }
}

/// The space the children of the group in `rect` are written in.
fn group_space(reader: &NsReader<&[u8]>, element: &BytesStart<'_>, rect: [f64; 4]) -> Space {
    let pair = |name: &[u8], default: (f64, f64)| {
        unqualified_attribute(reader, element, name)
            .and_then(|value| {
                let (x, y) = value.split_once(',')?;
                Some((x.trim().parse::<f64>().ok()?, y.trim().parse::<f64>().ok()?))
            })
            .unwrap_or(default)
    };
    let size = pair(
        b"coordsize",
        (DEFAULT_COORDINATE_SIZE, DEFAULT_COORDINATE_SIZE),
    );
    let origin = pair(b"coordorigin", (0.0, 0.0));
    let scale = |extent: f64, units: f64| if units > 0.0 { extent / units } else { 1.0 };
    Space {
        scale: (scale(rect[2], size.0), scale(rect[3], size.1)),
        origin,
        offset: (rect[0], rect[1]),
    }
}

/// The item a finished element draws, when it draws anything.
/// Add what a finished element draws to `items`; `false` when there are too
/// many shapes to draw.
fn finish_into(pending: Pending, items: &mut Vec<VmlItem>) -> bool {
    if pending.kind == Kind::Group {
        let style = pending.style.as_str();
        if is_hidden(style) {
            items.truncate(pending.items_start);
        } else if let Some(rect) = pending.rect {
            let (degrees, flip_horizontal, flip_vertical) = turn_of(style);
            if degrees != 0.0 || flip_horizontal || flip_vertical {
                let turn = VmlTurn {
                    centre: (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0),
                    degrees,
                    flip_horizontal,
                    flip_vertical,
                };
                for item in &mut items[pending.items_start..] {
                    item.turns.push(turn.clone());
                }
            }
        }
        return true;
    }
    if let Some(item) = finish(pending) {
        if items.len() >= MAX_ITEMS {
            return false;
        }
        items.push(item);
    }
    true
}

fn is_hidden(style: &str) -> bool {
    style_value(style, "visibility").is_some_and(|value| value == "hidden")
        || style_value(style, "display").is_some_and(|value| value == "none")
}

fn finish(pending: Pending) -> Option<VmlItem> {
    let style = pending.style.as_str();
    if is_hidden(style) {
        return None;
    }
    let mut rect = pending.rect?;
    let (degrees, mut flip_horizontal, mut flip_vertical) = turn_of(style);
    let geometry = match pending.kind {
        Kind::Group => return None,
        Kind::Rect => VmlGeometry::Rect,
        Kind::RoundRect => VmlGeometry::RoundRect {
            corner: pending.corner.clamp(0.0, 0.5),
        },
        Kind::Oval => VmlGeometry::Oval,
        Kind::Line => {
            let (from, to) = (pending.from?, pending.to?);
            rect = [
                from.0.min(to.0),
                from.1.min(to.1),
                (to.0 - from.0).abs(),
                (to.1 - from.1).abs(),
            ];
            // The box's diagonal runs from its top-left to its bottom-right
            // corner; a line the other way is that one flipped.
            flip_horizontal ^= from.0 > to.0;
            flip_vertical ^= from.1 > to.1;
            VmlGeometry::Line
        }
        Kind::Picture => VmlGeometry::Picture {
            relationship_id: pending.relationship_id?,
            crop: crop_rectangle(&pending.crop),
        },
    };
    if !(rect.iter().all(|value| value.is_finite()) && rect[2] >= 0.0 && rect[3] >= 0.0) {
        return None;
    }
    let is_line = pending.kind == Kind::Line;
    let is_picture = pending.kind == Kind::Picture;
    // Word fills a shape white and outlines it black by default.
    let fill = (!is_line && !is_picture && pending.filled && pending.fill_solid).then(|| VmlFill {
        color: pending
            .fill_color
            .clone()
            .unwrap_or_else(|| "FFFFFF".to_owned()),
        opacity: pending.fill_opacity.unwrap_or(1.0).clamp(0.0, 1.0),
    });
    let stroke = (!is_picture && pending.stroked).then(|| VmlStroke {
        color: pending
            .stroke_color
            .clone()
            .unwrap_or_else(|| "000000".to_owned()),
        weight: pending
            .stroke_weight
            .unwrap_or(DEFAULT_STROKE_WEIGHT)
            .max(0.0),
    });
    if fill.is_none() && stroke.is_none() && !is_picture {
        return None;
    }
    Some(VmlItem {
        geometry,
        rect,
        degrees,
        flip_horizontal,
        flip_vertical,
        turns: Vec::new(),
        fill,
        stroke,
    })
}

/// `rotation` (degrees, or `fd` for 65536ths of one) and `flip` of a style.
pub(crate) fn turn_of(style: &str) -> (f64, bool, bool) {
    let degrees = style_value(style, "rotation")
        .and_then(|value| {
            if let Some(fixed) = value.strip_suffix("fd") {
                fixed
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .map(|number| number / 65_536.0)
            } else {
                value.trim().parse::<f64>().ok()
            }
        })
        .filter(|degrees| degrees.is_finite())
        .unwrap_or(0.0);
    let flip = style_value(style, "flip").unwrap_or_default();
    (degrees, flip.contains('x'), flip.contains('y'))
}

/// A length in points: `1pt`, `.5pt`, `2mm`, or a bare number of points.
fn length_of(value: &str) -> Option<f64> {
    style_length(&format!("v:{}", value.trim()), "v")
}

/// A fraction: `0.5`, `50%` or `32768f` (65536ths).
fn fraction_of(value: &str) -> Option<f64> {
    let value = value.trim();
    let fraction = if let Some(fixed) = value.strip_suffix('f') {
        fixed.parse::<f64>().ok()? / 65_536.0
    } else if let Some(percent) = value.strip_suffix('%') {
        percent.parse::<f64>().ok()? / 100.0
    } else {
        value.parse::<f64>().ok()?
    };
    fraction.is_finite().then_some(fraction.clamp(0.0, 1.0))
}

/// `RRGGBB` of a VML colour: `#rrggbb`, `#rgb`, a name, each possibly
/// followed by a theme reference such as `[2404]`.
fn color_of(value: &str) -> Option<String> {
    let token = value.split_whitespace().next()?.to_ascii_lowercase();
    if let Some(hex) = token.strip_prefix('#') {
        return match hex.len() {
            6 if hex.chars().all(|c| c.is_ascii_hexdigit()) => Some(hex.to_ascii_uppercase()),
            3 if hex.chars().all(|c| c.is_ascii_hexdigit()) => Some(
                hex.chars()
                    .flat_map(|c| [c, c])
                    .collect::<String>()
                    .to_ascii_uppercase(),
            ),
            _ => None,
        };
    }
    let hex = match token.as_str() {
        "black" => "000000",
        "white" => "FFFFFF",
        "red" => "FF0000",
        "lime" => "00FF00",
        "green" => "008000",
        "blue" => "0000FF",
        "yellow" => "FFFF00",
        "aqua" | "cyan" => "00FFFF",
        "fuchsia" | "magenta" => "FF00FF",
        "gray" | "grey" => "808080",
        "silver" => "C0C0C0",
        "maroon" => "800000",
        "olive" => "808000",
        "navy" => "000080",
        "purple" => "800080",
        "teal" => "008080",
        "orange" => "FFA500",
        _ => return None,
    };
    Some(hex.to_owned())
}
