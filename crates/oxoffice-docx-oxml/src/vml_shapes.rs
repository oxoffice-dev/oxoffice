//! VML shapes that are no lone picture: a `v:rect`, `v:roundrect` or `v:oval`
//! with a fill and an outline, a `v:line`, a freeform (a `v:shape` with a
//! `path`, a `v:polyline`, a `v:curve`), and a `v:group` of them and of
//! pictures, each in the group's coordinate space (`coordsize`,
//! `coordorigin`). A fill may be a gradient, an outline dashed, and a shape
//! carries the text of its `v:textbox`.
//!
//! The run keeps the `w:pict` verbatim. The reader here projects what it
//! holds into [`VmlShapes`], the rectangles, ovals and pictures in points
//! from the drawing's top-left corner, and the drawing is sized and placed
//! from the outermost shape's style as a lone picture is: in line, or
//! floating when the style says `position:absolute`.

use std::collections::HashMap;

use oxoffice_core::xml_reader::NsReader;
use quick_xml::events::{BytesStart, Event};

use crate::drawing::{
    CT_Drawing, CT_Shape, ShapeGradient, ShapeGradientKind, SourceRect, TextInsets,
};
use crate::numbering::namespace_bindings;
use crate::units::Emu;
use crate::vml_picture::{
    NO_SIZE_REASON, RELATIONSHIPS_NS, Shape, VML_NS, WORD_OFFICE_NS, crop_attributes,
    crop_rectangle, is_watermark, left_out_drawing, namespace_is, namespaced_attribute,
    picture_drawing, style_length, style_value, unqualified_attribute,
};

/// The most shapes one `w:pict` is drawn with.
const MAX_ITEMS: usize = 2_000;
/// The most points of one polyline, and commands of one path, that are read.
const MAX_POINTS: usize = 10_000;
const MAX_PATH_COMMANDS: usize = 10_000;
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
    /// The text of the shape's `v:textbox`, as a text box holds it: laid out
    /// in the shape's box less its insets.
    pub text: Option<Box<CT_Shape>>,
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
    /// A path of lines and curves, in points from the box's top-left corner.
    /// It is filled whether it is closed or not, as VML does.
    Freeform {
        commands: Vec<VmlPathCommand>,
    },
}

/// One step of a freeform's path, in points from the box's top-left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum VmlPathCommand {
    MoveTo((f64, f64)),
    LineTo((f64, f64)),
    CurveTo {
        c1: (f64, f64),
        c2: (f64, f64),
        to: (f64, f64),
    },
    Close,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VmlFill {
    /// `RRGGBB`. The first colour of a gradient.
    pub color: String,
    pub opacity: f64,
    /// What a `v:fill` of type `gradient` or `gradientRadial` says.
    pub gradient: Option<ShapeGradient>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VmlStroke {
    /// `RRGGBB`.
    pub color: String,
    /// In points.
    pub weight: f64,
    /// Painted and unpainted lengths in turn, in widths of the stroke; empty
    /// for a solid one.
    pub dash: Vec<f64>,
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
    /// A `v:shape`: a picture with an image, else a freeform or a preset one.
    Shape,
    /// A `v:polyline`.
    Polyline,
    /// A `v:curve`.
    Curve,
}

/// One drawable element being read.
struct Pending {
    kind: Kind,
    /// The outermost shape, the one that frames the drawing.
    top: bool,
    /// It has a `v:textpath`: WordArt.
    word_art: bool,
    style: String,
    fill_color: Option<String>,
    stroke_color: Option<String>,
    stroke_weight: Option<f64>,
    filled: bool,
    stroked: bool,
    fill_opacity: Option<f64>,
    /// The fill is a picture or a pattern: no flat colour, no gradient.
    fill_unsupported: bool,
    gradient: GradientAttributes,
    dash: Option<Vec<f64>>,
    /// `path` of the shape, or of its `type`.
    path: Option<String>,
    /// `coordsize` and `coordorigin` of a shape with a path.
    path_space: Option<((f64, f64), (f64, f64))>,
    /// The `type` of a shape, without its `#`.
    shape_type: Option<String>,
    /// The points of a polyline or a curve, in points from the drawing.
    points: Vec<(f64, f64)>,
    text: Option<Box<CT_Shape>>,
    corner: f64,
    relationship_id: Option<String>,
    crop: [Option<String>; 4],
    /// The space a group's children are in.
    space: Option<Space>,
    rect: Option<[f64; 4]>,
    /// The element depth it opened at.
    depth: usize,
    /// How many items were read before it opened: a group's own start.
    items_start: usize,
}

/// What a `v:shapetype` says that a shape of its type inherits.
#[derive(Clone, Default)]
struct ShapeType {
    path: Option<String>,
    coordinate_size: Option<(f64, f64)>,
}

/// What a `v:textbox` of the shape being read said before its content.
struct TextBox {
    inset: Option<String>,
    /// The `style` of the `v:textbox`, where Word writes `mso-fit-shape-to-text`.
    style: String,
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
    let mut types: HashMap<String, ShapeType> = HashMap::new();
    let mut text_box: Option<TextBox> = None;
    // The outermost shape: its style frames the drawing.
    let mut frame: Option<(String, Option<String>)> = None;
    let mut top_done = false;
    // The first shape this could not size, and so does not draw.
    let mut left_out: Option<(String, String)> = None;
    loop {
        let (namespace, event) = reader.read_resolved_event_into(&mut buffer).ok()?;
        match event {
            Event::Start(ref element) | Event::Empty(ref element) => {
                let is_start = matches!(event, Event::Start(_));
                let vml = namespace_is(&namespace, VML_NS);
                let word_office = namespace_is(&namespace, WORD_OFFICE_NS);
                let is_text_content = namespace_is(&namespace, crate::namespace::W_NS)
                    && element.local_name().as_ref() == b"txbxContent";
                let local = element.local_name();
                let local = local.as_ref();
                if skipped > 0 {
                    if is_start && skipped == 1 && is_text_content && text_box.is_some() {
                        // The content of the text box of the shape being
                        // read; it consumes through its own end tag.
                        let Ok(body) = crate::drawing::text_box_body(&mut reader, element, None, 0)
                        else {
                            // The reader stands inside the text, so nothing
                            // after it can be read: keep the shapes done.
                            left_out.get_or_insert((
                                open.last().map_or_else(
                                    || "VML shape".to_owned(),
                                    |pending| shape_subject(pending.kind),
                                ),
                                "its text box cannot be read".to_owned(),
                            ));
                            break;
                        };
                        if let Some(text) = text_box.as_ref()
                            && let Some(pending) = open.last_mut()
                            && pending.kind != Kind::Group
                        {
                            pending.text = Some(Box::new(text_shape(&body, text, pending)));
                        }
                        text_box = None;
                    } else if is_start {
                        skipped += 1;
                    }
                } else if vml && local == b"shapetype" {
                    let attribute = |name: &[u8]| unqualified_attribute(&reader, element, name);
                    if let Some(id) = attribute(b"id") {
                        types.insert(
                            id,
                            ShapeType {
                                path: attribute(b"path"),
                                coordinate_size: attribute(b"coordsize")
                                    .and_then(|value| pair_of(&value)),
                            },
                        );
                    }
                    if is_start {
                        skipped = 1;
                    }
                } else if vml && matches!(local, b"textbox" | b"formulas") {
                    if is_start {
                        skipped = 1;
                        if local == b"textbox" && !open.is_empty() {
                            text_box = Some(TextBox {
                                inset: unqualified_attribute(&reader, element, b"inset"),
                                style: unqualified_attribute(&reader, element, b"style")
                                    .unwrap_or_default(),
                            });
                        }
                    }
                } else if vml && is_drawable(local) {
                    let kind = match local {
                        b"group" => Kind::Group,
                        b"rect" => Kind::Rect,
                        b"roundrect" => Kind::RoundRect,
                        b"oval" => Kind::Oval,
                        b"line" => Kind::Line,
                        b"polyline" => Kind::Polyline,
                        b"curve" => Kind::Curve,
                        _ => Kind::Shape,
                    };
                    let top = open.is_empty();
                    if top && matches!(kind, Kind::Line | Kind::Polyline | Kind::Curve) {
                        // Framed by nothing.
                        return None;
                    }
                    if top && kind == Kind::Shape && is_watermark(&reader, element) {
                        // A header draws a watermark itself.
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
                    pending.top = top;
                    let parent_space = open.iter().rev().find_map(|parent| parent.space);
                    match kind {
                        Kind::Line | Kind::Curve => {
                            let raw_point = |name: &[u8]| {
                                let value = unqualified_attribute(&reader, element, name)?;
                                parent_space?.point(&value)
                            };
                            if kind == Kind::Line {
                                pending.points = [raw_point(b"from"), raw_point(b"to")]
                                    .into_iter()
                                    .flatten()
                                    .collect();
                            } else {
                                pending.points =
                                    [b"from".as_slice(), b"control1", b"control2", b"to"]
                                        .into_iter()
                                        .filter_map(raw_point)
                                        .collect();
                            }
                        }
                        Kind::Polyline => {
                            pending.points = unqualified_attribute(&reader, element, b"points")
                                .zip(parent_space)
                                .map(|(points, space)| points_of(&points, &space))
                                .unwrap_or_default();
                        }
                        Kind::Shape => {
                            let attribute =
                                |name: &[u8]| unqualified_attribute(&reader, element, name);
                            let inherited = attribute(b"type")
                                .map(|value| value.trim_start_matches('#').to_owned());
                            let shape_type = inherited
                                .as_ref()
                                .and_then(|id| types.get(id))
                                .cloned()
                                .unwrap_or_default();
                            pending.path = attribute(b"path").or(shape_type.path);
                            let size = attribute(b"coordsize")
                                .and_then(|value| pair_of(&value))
                                .or(shape_type.coordinate_size)
                                .unwrap_or((DEFAULT_COORDINATE_SIZE, DEFAULT_COORDINATE_SIZE));
                            let origin = attribute(b"coordorigin")
                                .and_then(|value| pair_of(&value))
                                .unwrap_or((0.0, 0.0));
                            pending.path_space = Some((size, origin));
                            pending.shape_type = inherited;
                        }
                        _ => {}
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
                            if matches!(kind, Kind::Line | Kind::Polyline | Kind::Curve) {
                                Some([0.0; 4])
                            } else {
                                space.place(&pending.style)
                            }
                        })
                    };
                    if rect.is_none() && !is_hidden(&pending.style) {
                        left_out.get_or_insert((shape_subject(kind), NO_SIZE_REASON.to_owned()));
                    }
                    pending.rect = rect;
                    pending.items_start = items.len();
                    if pending.kind == Kind::Group {
                        pending.space = rect.map(|rect| group_space(&reader, element, rect));
                    }
                    if is_start {
                        open.push(pending);
                        depth += 1;
                    } else if !finish_into(pending, &mut items, &mut left_out) {
                        return None;
                    }
                } else if let Some(pending) = open.last_mut() {
                    if vml && local == b"fill" {
                        fill_child(&reader, element, pending);
                    } else if vml && local == b"stroke" {
                        stroke_child(&reader, element, pending);
                    } else if vml && local == b"textpath" {
                        pending.word_art = true;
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
                    if !(vml && is_drawable(local)) {
                        depth += 1;
                    }
                }
            }
            Event::End(_) => {
                if skipped > 0 {
                    skipped -= 1;
                    if skipped == 0 {
                        text_box = None;
                    }
                } else {
                    depth = depth.saturating_sub(1);
                    if open.last().is_some_and(|pending| pending.depth == depth) {
                        let pending = open.pop()?;
                        if !finish_into(pending, &mut items, &mut left_out) {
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
        return left_out.map(|(subject, reason)| left_out_drawing(subject, &reason));
    }
    let (style, wrap) = frame?;
    let mut drawing = picture_drawing(Shape {
        style,
        relationship_id: Some(String::new()),
        wrap,
        ..Shape::default()
    })?;
    let shapes = Box::new(VmlShapes { items, left_out });
    match (&mut drawing.inline, &mut drawing.anchor) {
        (Some(inline), _) => inline.vml = Some(shapes),
        (_, Some(anchor)) => anchor.vml = Some(shapes),
        _ => return None,
    }
    Some(drawing)
}

/// The elements that draw something, and are read as shapes.
fn is_drawable(local: &[u8]) -> bool {
    matches!(
        local,
        b"group" | b"rect" | b"roundrect" | b"oval" | b"line" | b"shape" | b"polyline" | b"curve"
    )
}

/// What a note calls a shape of this kind.
fn shape_subject(kind: Kind) -> String {
    match kind {
        Kind::Group => "VML group",
        Kind::Rect => "VML rectangle",
        Kind::RoundRect => "VML rounded rectangle",
        Kind::Oval => "VML oval",
        Kind::Line => "VML line",
        Kind::Shape => "VML shape",
        Kind::Polyline => "VML polyline",
        Kind::Curve => "VML curve",
    }
    .to_owned()
}

/// The text box of a shape, as `body` holds it, in a shape whose style and
/// `v:textbox` say how it fits and how far its text keeps from the edge.
fn text_shape(body: &crate::document::CT_Body, text_box: &TextBox, pending: &Pending) -> CT_Shape {
    let mut insets = TextInsets::default();
    if let Some(inset) = &text_box.inset {
        let sides: Vec<&str> = inset.split(',').collect();
        let side = |index: usize, default: Emu| {
            sides
                .get(index)
                .map(|value| value.trim())
                .filter(|value| !value.is_empty())
                .and_then(length_of)
                .map_or(default, Emu::from_pt)
        };
        insets = TextInsets {
            left: side(0, insets.left),
            top: side(1, insets.top),
            right: side(2, insets.right),
            bottom: side(3, insets.bottom),
        };
    }
    let fits = |style: &str| {
        style_value(style, "mso-fit-shape-to-text")
            .is_some_and(|value| value == "t" || value == "true")
    };
    CT_Shape {
        // The body keeps tables and controls; the paragraphs serve readers
        // that know no more than those.
        text: body.paragraphs().cloned().collect(),
        text_body: Some(body.clone()),
        grows_to_fit_text: fits(&text_box.style) || fits(&pending.style),
        text_insets: insets,
        ..CT_Shape::default()
    }
}

/// `x,y` of a pair of numbers.
fn pair_of(value: &str) -> Option<(f64, f64)> {
    let (x, y) = value.split_once(',')?;
    Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
}

/// The points of a `v:polyline`, `x,y` pairs split by spaces or commas.
fn points_of(points: &str, space: &Space) -> Vec<(f64, f64)> {
    let numbers: Vec<&str> = points
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|number| !number.is_empty())
        .collect();
    numbers
        .chunks_exact(2)
        .filter_map(|pair| space.point(&format!("{},{}", pair[0], pair[1])))
        .take(MAX_POINTS)
        .collect()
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
        top: false,
        style,
        fill_color: attribute(b"fillcolor").and_then(|value| color_of(&value)),
        stroke_color: attribute(b"strokecolor").and_then(|value| color_of(&value)),
        stroke_weight: attribute(b"strokeweight").and_then(|value| length_of(&value)),
        filled: truth(b"filled", true),
        stroked: truth(b"stroked", true),
        fill_opacity: None,
        fill_unsupported: false,
        gradient: GradientAttributes::default(),
        dash: None,
        path: None,
        path_space: None,
        shape_type: None,
        points: Vec::new(),
        word_art: false,
        text: None,
        corner: attribute(b"arcsize").map_or(0.2, |value| fraction_of(&value).unwrap_or(0.2)),
        relationship_id: None,
        crop: Default::default(),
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
    let gradient = &mut pending.gradient;
    if let Some(color) = attribute(b"color2").and_then(|value| color_of(&value)) {
        gradient.color2 = Some(color);
    }
    if let Some(angle) = attribute(b"angle").and_then(|value| value.trim().parse::<f64>().ok()) {
        gradient.angle = angle;
    }
    if let Some(focus) = attribute(b"focus").and_then(|value| signed_fraction_of(&value)) {
        gradient.focus = focus;
    }
    if let Some(position) = attribute(b"focusposition").and_then(|value| fraction_pair_of(&value)) {
        gradient.focus_position = position;
    }
    if let Some(colors) = attribute(b"colors") {
        gradient.colors = Some(colors);
    }
    // Anything but a flat colour or a gradient is a picture or a pattern.
    match attribute(b"type").as_deref() {
        None | Some("solid") => {}
        Some("gradient") => gradient.kind = Some(false),
        Some("gradientRadial" | "gradientradial") => gradient.kind = Some(true),
        Some(_) => pending.fill_unsupported = true,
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
    if let Some(dash) = attribute(b"dashstyle") {
        pending.dash = Some(dash_of(&dash));
    }
}

/// The painted and unpainted lengths, in widths of the stroke, of a
/// `dashstyle`: a name of the VML ones, or the numbers of a custom one.
fn dash_of(value: &str) -> Vec<f64> {
    use oxoffice_drawing::line::ST_PresetLineDashVal as Dash;
    let preset = match value.trim().to_ascii_lowercase().as_str() {
        "solid" => Some(Dash::Solid),
        "shortdot" => Some(Dash::SystemDot),
        "shortdash" => Some(Dash::SystemDash),
        "shortdashdot" => Some(Dash::SystemDashDot),
        "shortdashdotdot" => Some(Dash::SystemDashDotDot),
        "dot" => Some(Dash::Dot),
        "dash" => Some(Dash::Dash),
        "dashdot" => Some(Dash::DashDot),
        "longdash" => Some(Dash::LargeDash),
        "longdashdot" => Some(Dash::LargeDashDot),
        "longdashdotdot" => Some(Dash::LargeDashDotDot),
        _ => None,
    };
    if let Some(preset) = preset {
        return preset.dash_array().iter().map(|&n| f64::from(n)).collect();
    }
    let numbers: Vec<f64> = value
        .split_whitespace()
        .map_while(|number| number.parse::<f64>().ok())
        .collect();
    let even = numbers.len() / 2 * 2;
    let numbers = &numbers[..even];
    if numbers.iter().all(|n| *n >= 0.0 && n.is_finite()) && numbers.iter().sum::<f64>() > 0.0 {
        numbers.to_vec()
    } else {
        Vec::new()
    }
}

/// What a `v:fill` says about a gradient.
#[derive(Default)]
struct GradientAttributes {
    /// `Some(false)` for `gradient`, `Some(true)` for `gradientRadial`.
    kind: Option<bool>,
    color2: Option<String>,
    angle: f64,
    focus: f64,
    focus_position: (f64, f64),
    colors: Option<String>,
}

/// The space the children of the group in `rect` are written in.
fn group_space(reader: &NsReader<&[u8]>, element: &BytesStart<'_>, rect: [f64; 4]) -> Space {
    let pair = |name: &[u8], default: (f64, f64)| {
        unqualified_attribute(reader, element, name)
            .and_then(|value| pair_of(&value))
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

/// Add what a finished element draws to `items`; `false` when there are too
/// many shapes to draw.
fn finish_into(
    pending: Pending,
    items: &mut Vec<VmlItem>,
    left_out: &mut Option<(String, String)>,
) -> bool {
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
    // A lone `v:shape` with an image is a picture, read elsewhere.
    if pending.top && pending.kind == Kind::Shape && pending.relationship_id.is_some() {
        return false;
    }
    match finish(pending, left_out) {
        Finished::Item(item) => {
            if items.len() >= MAX_ITEMS {
                return false;
            }
            items.push(item);
        }
        Finished::LeftOut(subject, reason) => {
            left_out.get_or_insert((subject, reason));
        }
        Finished::Nothing => {}
    }
    true
}

fn is_hidden(style: &str) -> bool {
    style_value(style, "visibility").is_some_and(|value| value == "hidden")
        || style_value(style, "display").is_some_and(|value| value == "none")
}

/// What a finished shape comes to.
enum Finished {
    Item(VmlItem),
    /// A shape that would be seen and is not drawn: its subject and why.
    LeftOut(String, String),
    Nothing,
}

fn finish(pending: Pending, left_out: &mut Option<(String, String)>) -> Finished {
    use Finished::{LeftOut, Nothing};
    let style = pending.style.as_str();
    if is_hidden(style) {
        return Nothing;
    }
    let Some(mut rect) = pending.rect else {
        return Nothing;
    };
    let subject = shape_subject(pending.kind);
    let (degrees, mut flip_horizontal, mut flip_vertical) = turn_of(style);
    let mut no_fill = false;
    let mut no_stroke = false;
    let geometry = match pending.kind {
        Kind::Group => return Nothing,
        Kind::Rect => VmlGeometry::Rect,
        Kind::RoundRect => VmlGeometry::RoundRect {
            corner: pending.corner.clamp(0.0, 0.5),
        },
        Kind::Oval => VmlGeometry::Oval,
        Kind::Line => {
            let [from, to] = pending.points[..] else {
                return Nothing;
            };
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
        Kind::Polyline | Kind::Curve => {
            if pending.points.len() < 2
                || (pending.kind == Kind::Curve && pending.points.len() != 4)
            {
                return Nothing;
            }
            let min = |axis: fn(&(f64, f64)) -> f64| {
                pending
                    .points
                    .iter()
                    .map(axis)
                    .fold(f64::INFINITY, f64::min)
            };
            let max = |axis: fn(&(f64, f64)) -> f64| {
                pending
                    .points
                    .iter()
                    .map(axis)
                    .fold(f64::NEG_INFINITY, f64::max)
            };
            let (left, top) = (min(|p| p.0), min(|p| p.1));
            rect = [left, top, max(|p| p.0) - left, max(|p| p.1) - top];
            let relative: Vec<(f64, f64)> = pending
                .points
                .iter()
                .map(|point| (point.0 - left, point.1 - top))
                .collect();
            let mut commands = vec![VmlPathCommand::MoveTo(relative[0])];
            if pending.kind == Kind::Curve {
                commands.push(VmlPathCommand::CurveTo {
                    c1: relative[1],
                    c2: relative[2],
                    to: relative[3],
                });
            } else {
                commands.extend(
                    relative[1..]
                        .iter()
                        .map(|point| VmlPathCommand::LineTo(*point)),
                );
            }
            VmlGeometry::Freeform { commands }
        }
        Kind::Shape => {
            if let Some(relationship_id) = pending.relationship_id.clone() {
                VmlGeometry::Picture {
                    relationship_id,
                    crop: crop_rectangle(&pending.crop),
                }
            } else if pending.word_art {
                return LeftOut(subject, "it is WordArt (a text path)".to_owned());
            } else if let Some(path) = pending.path.as_deref() {
                let ((size, origin), _) = (pending.path_space.unwrap_or_default(), ());
                match freeform(path, rect, size, origin) {
                    Ok((commands, none_fill, none_stroke)) => {
                        no_fill = none_fill;
                        no_stroke = none_stroke;
                        VmlGeometry::Freeform { commands }
                    }
                    Err(reason) => return LeftOut(subject, format!("its path {reason}")),
                }
            } else {
                match pending.shape_type.as_deref() {
                    None | Some("_x0000_t1" | "_x0000_t202") => VmlGeometry::Rect,
                    Some("_x0000_t2") => VmlGeometry::RoundRect { corner: 0.1667 },
                    Some("_x0000_t3") => VmlGeometry::Oval,
                    Some(_) => {
                        return LeftOut(subject, "its preset geometry is not drawn".to_owned());
                    }
                }
            }
        }
    };
    if !(rect.iter().all(|value| value.is_finite()) && rect[2] >= 0.0 && rect[3] >= 0.0) {
        return Nothing;
    }
    let is_line = pending.kind == Kind::Line;
    let is_picture = matches!(geometry, VmlGeometry::Picture { .. });
    let weight = pending
        .stroke_weight
        .unwrap_or(DEFAULT_STROKE_WEIGHT)
        .max(0.0);
    // Word fills a shape white and outlines it black by default.
    let wants_fill = !is_line && !is_picture && pending.filled && !no_fill;
    let fill = wants_fill.then(|| fill_of(&pending)).flatten();
    let stroke = (!is_picture && pending.stroked && !no_stroke).then(|| VmlStroke {
        color: pending
            .stroke_color
            .clone()
            .unwrap_or_else(|| "000000".to_owned()),
        weight,
        dash: pending.dash.clone().unwrap_or_default(),
    });
    if wants_fill && pending.fill_unsupported {
        left_out.get_or_insert((
            subject.clone(),
            "its fill is a picture or a pattern".to_owned(),
        ));
    }
    if fill.is_none() && stroke.is_none() && !is_picture && pending.text.is_none() {
        return Nothing;
    }
    Finished::Item(VmlItem {
        geometry,
        rect,
        degrees,
        flip_horizontal,
        flip_vertical,
        turns: Vec::new(),
        fill,
        stroke,
        text: pending.text,
    })
}

/// The fill of a shape: a flat colour, or a gradient. `None` for a picture or
/// a pattern, which this does not draw.
fn fill_of(pending: &Pending) -> Option<VmlFill> {
    if pending.fill_unsupported {
        return None;
    }
    let color = pending
        .fill_color
        .clone()
        .unwrap_or_else(|| "FFFFFF".to_owned());
    Some(VmlFill {
        gradient: gradient_of(pending, &color),
        color,
        opacity: pending.fill_opacity.unwrap_or(1.0).clamp(0.0, 1.0),
    })
}

/// The gradient a `v:fill` of type `gradient` or `gradientRadial` makes.
///
/// Read as LibreOffice reads Word's: the angle counts counterclockwise from
/// the bottom, so 0 runs from the top (`color2`) to the bottom (`color`); a
/// focus beyond a half, or an angle below zero, swaps the colours (both swap
/// them back); a focus near a half makes an axial gradient.
fn gradient_of(pending: &Pending, color: &str) -> Option<ShapeGradient> {
    let attributes = &pending.gradient;
    let radial = attributes.kind?;
    let color2 = attributes
        .color2
        .clone()
        .unwrap_or_else(|| "FFFFFF".to_owned());
    if let Some(colors) = &attributes.colors
        && let Some(stops) = stops_of(colors)
    {
        return Some(ShapeGradient {
            kind: kind_of(radial, attributes),
            stops: shape_stops(stops),
        });
    }
    let focus = attributes.focus;
    let stops = if radial {
        let outer_to_inner = (-0.5..=0.5).contains(&focus);
        let (inner, outer) = if outer_to_inner {
            (color2, color.to_owned())
        } else {
            (color.to_owned(), color2)
        };
        vec![(0.0, inner), (1.0, outer)]
    } else if (0.25..=0.75).contains(&focus.abs()) {
        let outer_to_inner = (focus > 0.0) != (attributes.angle < 0.0);
        let (outer, inner) = if outer_to_inner {
            (color.to_owned(), color2)
        } else {
            (color2, color.to_owned())
        };
        vec![(0.0, outer.clone()), (0.5, inner), (1.0, outer)]
    } else {
        let swap = (focus.abs() <= 0.5) != (attributes.angle < 0.0);
        let (start, end) = if swap {
            (color2, color.to_owned())
        } else {
            (color.to_owned(), color2)
        };
        vec![(0.0, start), (1.0, end)]
    };
    Some(ShapeGradient {
        kind: kind_of(radial, attributes),
        stops: shape_stops(stops),
    })
}

fn shape_stops(stops: Vec<(f64, String)>) -> Vec<(f64, crate::drawing::ShapeColor)> {
    stops
        .into_iter()
        .map(|(offset, hex)| (offset, hex.into()))
        .collect()
}

fn kind_of(radial: bool, attributes: &GradientAttributes) -> ShapeGradientKind {
    if radial {
        ShapeGradientKind::Radial {
            centre: attributes.focus_position,
        }
    } else {
        ShapeGradientKind::Linear {
            degrees: (90.0 - attributes.angle.rem_euclid(360.0)).rem_euclid(360.0),
        }
    }
}

/// The stops of a `colors` attribute: `0 red;.5 #ff0;1 blue`.
fn stops_of(colors: &str) -> Option<Vec<(f64, String)>> {
    let mut stops: Vec<(f64, String)> = colors
        .split(';')
        .filter_map(|stop| {
            let stop = stop.trim();
            let (offset, color) = stop.split_once(char::is_whitespace)?;
            Some((fraction_of(offset)?, color_of(color)?))
        })
        .collect();
    (stops.len() >= 2).then(|| {
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        stops
    })
}

/// The commands of a VML path, in points from the box `rect`: `size` and
/// `origin` are the path's own space. Also whether the path says `nf` (no
/// fill) and `ns` (no stroke). A path of arcs, formulas or quadratic curves
/// is refused with what it does not do.
#[allow(clippy::type_complexity)]
fn freeform(
    path: &str,
    rect: [f64; 4],
    size: (f64, f64),
    origin: (f64, f64),
) -> Result<(Vec<VmlPathCommand>, bool, bool), &'static str> {
    if size.0 <= 0.0 || size.1 <= 0.0 {
        return Err("has no coordinate size");
    }
    let scale = (rect[2] / size.0, rect[3] / size.1);
    let to_points = |(x, y): (f64, f64)| ((x - origin.0) * scale.0, (y - origin.1) * scale.1);
    let bytes = path.as_bytes();
    let mut commands = Vec::new();
    let (mut no_fill, mut no_stroke) = (false, false);
    let mut current = (0.0, 0.0);
    let mut start = (0.0, 0.0);
    let mut index = 0;
    while index < bytes.len() {
        let letter = bytes[index].to_ascii_lowercase();
        if !letter.is_ascii_alphabetic() {
            index += 1;
            continue;
        }
        index += 1;
        // Two-letter commands.
        let mut name = vec![letter];
        if matches!(letter, b'n' | b'q' | b'a' | b'w')
            && index < bytes.len()
            && bytes[index].is_ascii_alphabetic()
        {
            name.push(bytes[index].to_ascii_lowercase());
            index += 1;
        }
        let end = bytes[index..]
            .iter()
            .position(|byte| byte.is_ascii_alphabetic())
            .map_or(bytes.len(), |at| index + at);
        let segment = &path[index..end];
        index = end;
        if segment.contains(['@', '#']) {
            return Err("uses a formula");
        }
        let numbers = path_numbers(segment);
        if commands.len() > MAX_PATH_COMMANDS {
            return Err("is too long");
        }
        match name.as_slice() {
            b"m" | b"t" => {
                for (n, pair) in numbers.chunks_exact(2).enumerate() {
                    let point = if name[0] == b't' {
                        (current.0 + pair[0], current.1 + pair[1])
                    } else {
                        (pair[0], pair[1])
                    };
                    // More pairs after a move are lines.
                    commands.push(if n == 0 {
                        start = point;
                        VmlPathCommand::MoveTo(to_points(point))
                    } else {
                        VmlPathCommand::LineTo(to_points(point))
                    });
                    current = point;
                }
            }
            b"l" | b"r" => {
                for pair in numbers.chunks_exact(2) {
                    let point = if name[0] == b'r' {
                        (current.0 + pair[0], current.1 + pair[1])
                    } else {
                        (pair[0], pair[1])
                    };
                    commands.push(VmlPathCommand::LineTo(to_points(point)));
                    current = point;
                }
            }
            b"c" | b"v" => {
                for six in numbers.chunks_exact(6) {
                    let base = if name[0] == b'v' { current } else { (0.0, 0.0) };
                    let at = |i: usize| (base.0 + six[i], base.1 + six[i + 1]);
                    commands.push(VmlPathCommand::CurveTo {
                        c1: to_points(at(0)),
                        c2: to_points(at(2)),
                        to: to_points(at(4)),
                    });
                    current = at(4);
                }
            }
            b"x" => {
                commands.push(VmlPathCommand::Close);
                current = start;
            }
            b"e" => break,
            b"nf" => no_fill = true,
            b"ns" => no_stroke = true,
            _ => return Err("uses arcs or quadratic curves"),
        }
    }
    if commands.is_empty() {
        return Err("is empty");
    }
    Ok((commands, no_fill, no_stroke))
}

/// The numbers of the argument of a path command, split by commas; an empty
/// one, as in `m,l`, is 0. Split by spaces when there is no comma.
fn path_numbers(segment: &str) -> Vec<f64> {
    let segment = segment.trim();
    if segment.is_empty() {
        return Vec::new();
    }
    let parts: Vec<&str> = if segment.contains(',') {
        segment.split(',').collect()
    } else {
        segment.split_whitespace().collect()
    };
    parts
        .into_iter()
        .map(|part| part.trim().parse::<f64>().unwrap_or(0.0))
        .map(|number| if number.is_finite() { number } else { 0.0 })
        .collect()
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

/// A fraction that may be negative: `-0.5`, `-50%`, `32768f`.
fn signed_fraction_of(value: &str) -> Option<f64> {
    let value = value.trim();
    let fraction = if let Some(fixed) = value.strip_suffix('f') {
        fixed.parse::<f64>().ok()? / 65_536.0
    } else if let Some(percent) = value.strip_suffix('%') {
        percent.parse::<f64>().ok()? / 100.0
    } else {
        value.parse::<f64>().ok()?
    };
    fraction.is_finite().then_some(fraction.clamp(-1.0, 1.0))
}

/// Two fractions, `.5,.5` or `50%,50%`.
fn fraction_pair_of(value: &str) -> Option<(f64, f64)> {
    let (x, y) = value.split_once(',')?;
    Some((fraction_of(x)?, fraction_of(y)?))
}
