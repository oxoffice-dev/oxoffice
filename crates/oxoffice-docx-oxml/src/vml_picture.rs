//! A picture written as VML: the shape of a `w:pict` or `w:object` whose
//! `v:imagedata` names an image part.
//!
//! Word 2003 wrote every picture this way, and Word still writes it for an
//! object's preview and for what older producers (scanner software, mail
//! clients, converters) put in a document. A run keeps the element verbatim;
//! the reader here projects the one picture it holds into the drawing layout
//! draws, sized and placed from the shape's CSS style string, as the
//! `mc:AlternateContent` projection does for a text box.

use oxoffice_core::xml_reader::NsReader;
use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};
use quick_xml::name::{Namespace, ResolveResult};

use crate::drawing::{
    AnchorAlignH, AnchorAlignV, CT_Anchor, CT_Drawing, CT_Inline, ST_RelativeFromH,
    ST_RelativeFromV, SourceRect, WrapType,
};
use crate::numbering::namespace_bindings;
use crate::units::Emu;

pub(crate) const VML_NS: &str = "urn:schemas-microsoft-com:vml";
pub(crate) const WORD_OFFICE_NS: &str = "urn:schemas-microsoft-com:office:word";
const OFFICE_NS: &str = "urn:schemas-microsoft-com:office:office";
pub(crate) const RELATIONSHIPS_NS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// Space Word keeps between a floating VML shape and the text around it when
/// the style names none: 0.125 inch left and right, none above and below.
const DEFAULT_SIDE_DISTANCE: Emu = Emu(114_300);

/// What one `v:shape` says about its picture.
#[derive(Clone, Default)]
pub(crate) struct Shape {
    pub(crate) style: String,
    pub(crate) description: Option<String>,
    pub(crate) relationship_id: Option<String>,
    /// `o:relid`, which names an image of a Word 2000 file by another id.
    pub(crate) relid: Option<String>,
    /// `cropleft`, `croptop`, `cropright` and `cropbottom` of `v:imagedata`.
    pub(crate) crop: [Option<String>; 4],
    pub(crate) wrap: Option<String>,
}

/// The picture `raw`, a `w:pict` or a `w:object`, holds, as a drawing layout
/// can place: in line with the text, or floating when the shape's style says
/// `position:absolute`.
///
/// Only the first picture of the element is read. A shape inside a group
/// (its coordinates are the group's) or inside a text box is left alone: the
/// first is not placed by its own style, the second is a run of its own.
pub(crate) fn parse_vml_picture(raw: &[u8], inherited_prefixes: &[String]) -> Option<CT_Drawing> {
    let raw = crate::text::raw_with_external_bindings(raw, &namespace_bindings(inherited_prefixes))
        .ok()?;
    let mut reader = NsReader::from_reader(raw.as_slice());
    reader.config_mut().trim_text(false);
    let mut buffer = Vec::new();
    // Depth inside an element whose children this does not read.
    let mut skipped = 0_usize;
    let mut shape: Option<Shape> = None;
    // The pictures read so far, in order.
    let mut pictures: Vec<Shape> = Vec::new();
    // Elements open, and the depth of the shape being read.
    let (mut depth, mut shape_depth) = (0_usize, 0_usize);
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
                } else if vml && matches!(local, b"textbox" | b"group" | b"shapetype") {
                    if is_start {
                        skipped = 1;
                    }
                } else if vml
                    && local == b"shape"
                    && shape.is_none()
                    && is_start
                    && !is_watermark(&reader, element)
                {
                    shape_depth = depth;
                    shape = Some(Shape {
                        style: unqualified_attribute(&reader, element, b"style")
                            .unwrap_or_default(),
                        description: unqualified_attribute(&reader, element, b"alt")
                            .filter(|alt| !alt.is_empty()),
                        ..Shape::default()
                    });
                } else if let Some(shape) = shape.as_mut() {
                    if vml && local == b"imagedata" {
                        shape.relationship_id = shape.relationship_id.take().or_else(|| {
                            namespaced_attribute(&reader, element, RELATIONSHIPS_NS, b"id")
                        });
                        shape.crop = crop_attributes(&reader, element);
                        shape.relid = shape.relid.take().or_else(|| {
                            namespaced_attribute(&reader, element, OFFICE_NS, b"relid")
                        });
                    } else if word_office && local == b"wrap" {
                        shape.wrap = unqualified_attribute(&reader, element, b"type");
                    }
                }
                if is_start && skipped == 0 {
                    depth += 1;
                }
            }
            Event::End(_) => {
                if skipped > 0 {
                    skipped -= 1;
                } else {
                    depth = depth.saturating_sub(1);
                    if shape.is_some() && depth == shape_depth {
                        // The end of a shape: the picture, or on to the next.
                        let done = shape.take()?;
                        if (done.relationship_id.is_some() || done.relid.is_some())
                            && pictures.len() < MAX_PICTURES
                        {
                            pictures.push(done);
                        }
                    }
                }
            }
            Event::Eof => {
                return match pictures.len() {
                    0 => None,
                    1 => picture_or_note(pictures.pop()?),
                    _ => several_pictures(pictures),
                };
            }
            _ => {}
        }
        buffer.clear();
    }
}

/// The most pictures one `w:pict` is drawn with.
const MAX_PICTURES: usize = 256;

/// The box a floating picture takes, in points from its frame, when its style
/// places and sizes it.
fn floating_box(style: &str) -> Option<[f64; 4]> {
    if !style_value(style, "position").is_some_and(|value| value.eq_ignore_ascii_case("absolute")) {
        return None;
    }
    let width = style_length(style, "width").filter(|width| *width > 0.0)?;
    let height = style_length(style, "height").filter(|height| *height > 0.0)?;
    let at = |margin: &str, edge: &str| {
        style_length(style, margin).unwrap_or(0.0) + style_length(style, edge).unwrap_or(0.0)
    };
    Some([
        at("margin-left", "left"),
        at("margin-top", "top"),
        width,
        height,
    ])
}

/// `style` with these declarations in place of its own of the same names.
fn restyled(style: &str, declarations: &[(&str, String)]) -> String {
    let mut kept: Vec<String> = style
        .split(';')
        .filter(|declaration| {
            declaration.split_once(':').is_some_and(|(name, _)| {
                !declarations
                    .iter()
                    .any(|(replaced, _)| name.trim().eq_ignore_ascii_case(replaced))
            })
        })
        .map(|declaration| declaration.trim().to_owned())
        .collect();
    kept.extend(
        declarations
            .iter()
            .map(|(name, value)| format!("{name}:{value}")),
    );
    kept.join(";")
}

/// The drawing of a `w:pict` that holds several pictures: the floating ones
/// that are placed against the same frame as the first, in one drawing the
/// size of their union, and a note for each other.
fn several_pictures(pictures: Vec<Shape>) -> Option<CT_Drawing> {
    let frame = |shape: &Shape| {
        let style = shape.style.as_str();
        [
            "mso-position-horizontal-relative",
            "mso-position-vertical-relative",
            "mso-position-horizontal",
            "mso-position-vertical",
        ]
        .map(|name| style_value(style, name))
    };
    let mut drawn: Vec<(Shape, [f64; 4])> = Vec::new();
    let mut left_out: Option<(String, &'static str)> = None;
    let leave_out =
        |left_out: &mut Option<(String, &'static str)>, shape: &Shape, reason: &'static str| {
            let subject = match shape.relationship_id.as_deref() {
                Some(id) => format!("VML picture ({id})"),
                None => "VML picture".to_owned(),
            };
            left_out.get_or_insert((subject, reason));
        };
    let mut pictures = pictures.into_iter().filter(|shape| {
        !(style_value(&shape.style, "visibility").is_some_and(|value| value == "hidden")
            || style_value(&shape.style, "display").is_some_and(|value| value == "none"))
    });
    for shape in pictures.by_ref() {
        if shape.relationship_id.is_none() {
            leave_out(
                &mut left_out,
                &shape,
                "names its image by o:relid, which the render does not read",
            );
        } else if let Some(rect) = floating_box(&shape.style) {
            if drawn
                .first()
                .is_none_or(|(first, _)| frame(first) == frame(&shape) && first.wrap == shape.wrap)
            {
                drawn.push((shape, rect));
            } else {
                leave_out(
                    &mut left_out,
                    &shape,
                    "it shares its w:pict with a picture placed against another frame",
                );
            }
        } else if drawn.is_empty() {
            // A first picture in line with the text, or one the style does
            // not size, is the drawing; the others, which this cannot set
            // beside it, are left out.
            let mut drawing = picture_or_note(shape.clone())?;
            let size =
                style_length(&shape.style, "width").zip(style_length(&shape.style, "height"));
            let note = (
                "VML picture".to_owned(),
                "it shares its w:pict with a picture in line with the text".to_owned(),
            );
            match (&mut drawing.inline, size, shape.relationship_id) {
                // The picture becomes the one item of a drawing that can
                // carry the note.
                (Some(inline), Some((width, height)), Some(relationship_id))
                    if inline.vml.is_none() =>
                {
                    let (degrees, flip_horizontal, flip_vertical) =
                        crate::vml_shapes::turn_of(&shape.style);
                    inline.vml = Some(Box::new(crate::vml_shapes::VmlShapes {
                        items: vec![crate::vml_shapes::VmlItem {
                            geometry: crate::vml_shapes::VmlGeometry::Picture {
                                relationship_id,
                                crop: crop_rectangle(&shape.crop),
                            },
                            rect: [0.0, 0.0, width, height],
                            degrees,
                            flip_horizontal,
                            flip_vertical,
                            turns: Vec::new(),
                            fill: None,
                            stroke: None,
                            text: None,
                        }],
                        left_out: Some(note),
                    }));
                }
                (Some(inline), ..) => {
                    if let Some(vml) = inline.vml.as_mut() {
                        vml.left_out.get_or_insert(note);
                    }
                }
                _ => {}
            }
            return Some(drawing);
        } else {
            leave_out(
                &mut left_out,
                &shape,
                "its style does not place and size it",
            );
        }
    }
    let Some((first, _)) = drawn.first() else {
        return left_out.map(|(subject, reason)| left_out_drawing(subject, reason));
    };
    let left = drawn
        .iter()
        .map(|(_, rect)| rect[0])
        .fold(f64::MAX, f64::min);
    let top = drawn
        .iter()
        .map(|(_, rect)| rect[1])
        .fold(f64::MAX, f64::min);
    let right = drawn
        .iter()
        .map(|(_, rect)| rect[0] + rect[2])
        .fold(f64::MIN, f64::max);
    let bottom = drawn
        .iter()
        .map(|(_, rect)| rect[1] + rect[3])
        .fold(f64::MIN, f64::max);
    let style = restyled(
        &first.style,
        &[
            ("margin-left", format!("{left}pt")),
            ("margin-top", format!("{top}pt")),
            ("left", "0pt".to_owned()),
            ("top", "0pt".to_owned()),
            ("width", format!("{}pt", right - left)),
            ("height", format!("{}pt", bottom - top)),
        ],
    );
    let wrap = first.wrap.clone();
    let items = drawn
        .into_iter()
        .filter_map(|(shape, rect)| {
            let (degrees, flip_horizontal, flip_vertical) =
                crate::vml_shapes::turn_of(&shape.style);
            Some(crate::vml_shapes::VmlItem {
                geometry: crate::vml_shapes::VmlGeometry::Picture {
                    relationship_id: shape.relationship_id?,
                    crop: crop_rectangle(&shape.crop),
                },
                rect: [rect[0] - left, rect[1] - top, rect[2], rect[3]],
                degrees,
                flip_horizontal,
                flip_vertical,
                turns: Vec::new(),
                fill: None,
                stroke: None,
                text: None,
            })
        })
        .collect();
    let mut drawing = picture_drawing(Shape {
        style,
        relationship_id: Some(String::new()),
        wrap,
        ..Shape::default()
    })?;
    let shapes = Box::new(crate::vml_shapes::VmlShapes {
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

/// The drawing of a picture shape, or, when the shape holds a picture the
/// render cannot place, a drawing of nothing that says so, for the layout's
/// left-out notes.
fn picture_or_note(shape: Shape) -> Option<CT_Drawing> {
    let hidden = |style: &str| {
        style_value(style, "visibility").is_some_and(|value| value == "hidden")
            || style_value(style, "display").is_some_and(|value| value == "none")
    };
    if hidden(&shape.style) {
        return None;
    }
    let reason = match shape.relationship_id.as_deref() {
        None => "names its image by o:relid, which the render does not read",
        Some(_)
            if ["width", "height"].iter().any(|name| {
                style_length(&shape.style, name).is_none_or(|length| length <= 0.0)
            }) =>
        {
            NO_SIZE_REASON
        }
        Some(_) => return picture_drawing(shape),
    };
    let subject = match shape.relationship_id.as_deref() {
        Some(id) => format!("VML picture ({id})"),
        None => "VML picture".to_owned(),
    };
    Some(left_out_drawing(subject, reason))
}

/// A drawing of nothing that says what it leaves out and why, for the
/// layout's left-out notes.
pub(crate) fn left_out_drawing(subject: String, reason: &str) -> CT_Drawing {
    let mut inline = CT_Inline::new("", 0, 0);
    inline.vml = Some(Box::new(crate::vml_shapes::VmlShapes {
        items: Vec::new(),
        left_out: Some((subject, reason.to_owned())),
    }));
    CT_Drawing {
        inline: Some(Box::new(inline)),
        anchor: None,
    }
}

/// Why a style's size cannot be read: it gives none, or in a unit this does
/// not convert (`em` and `%` depend on the text and the frame around).
pub(crate) const NO_SIZE_REASON: &str =
    "its style gives no width and height in pt, in, cm, mm, pc or px";

/// The drawing a shape stands for: its extent and, for an absolutely
/// positioned shape, its anchor, all from the CSS style string.
pub(crate) fn picture_drawing(shape: Shape) -> Option<CT_Drawing> {
    let relationship_id = shape.relationship_id?;
    let style = shape.style.as_str();
    // A hidden shape is in the file and not on the page.
    if style_value(style, "visibility").is_some_and(|value| value == "hidden")
        || style_value(style, "display").is_some_and(|value| value == "none")
    {
        return None;
    }
    let width = style_length(style, "width").filter(|width| *width > 0.0)?;
    let height = style_length(style, "height").filter(|height| *height > 0.0)?;
    let (cx, cy) = (Emu::from_pt(width), Emu::from_pt(height));
    let source_rect = crop_rectangle(&shape.crop);

    if !style_value(style, "position").is_some_and(|value| value.eq_ignore_ascii_case("absolute")) {
        let mut inline = CT_Inline::new(&relationship_id, cx.0, cy.0);
        inline.description = shape.description;
        inline.source_rect = source_rect;
        return Some(CT_Drawing {
            inline: Some(Box::new(inline)),
            anchor: None,
        });
    }

    let mut anchor = CT_Anchor::background(&relationship_id, cx.0, cy.0);
    anchor.name = None;
    anchor.description = shape.description;
    anchor.source_rect = source_rect;
    anchor.behind_doc =
        style_value(style, "z-index").is_some_and(|value| value.trim().starts_with('-'));
    anchor.pos_h_relative_from = match style_value(style, "mso-position-horizontal-relative")
        .as_deref()
        .unwrap_or("text")
    {
        "page" => ST_RelativeFromH::Page,
        "margin" => ST_RelativeFromH::Margin,
        "char" => ST_RelativeFromH::Character,
        "left-margin-area" => ST_RelativeFromH::LeftMargin,
        "right-margin-area" => ST_RelativeFromH::RightMargin,
        "inner-margin-area" => ST_RelativeFromH::InsideMargin,
        "outer-margin-area" => ST_RelativeFromH::OutsideMargin,
        _ => ST_RelativeFromH::Column,
    };
    anchor.pos_v_relative_from = match style_value(style, "mso-position-vertical-relative")
        .as_deref()
        .unwrap_or("text")
    {
        "page" => ST_RelativeFromV::Page,
        "margin" => ST_RelativeFromV::Margin,
        "line" => ST_RelativeFromV::Line,
        "top-margin-area" => ST_RelativeFromV::TopMargin,
        "bottom-margin-area" => ST_RelativeFromV::BottomMargin,
        "inner-margin-area" => ST_RelativeFromV::InsideMargin,
        "outer-margin-area" => ST_RelativeFromV::OutsideMargin,
        _ => ST_RelativeFromV::Paragraph,
    };
    // An aligned shape takes no offset; `absolute`, or nothing, is placed by
    // `margin-left` and `left` (and their vertical twins), which add up.
    anchor.pos_h_align =
        style_value(style, "mso-position-horizontal").and_then(|value| match value.as_str() {
            "left" => Some(AnchorAlignH::Left),
            "center" => Some(AnchorAlignH::Center),
            "right" => Some(AnchorAlignH::Right),
            "inside" => Some(AnchorAlignH::Inside),
            "outside" => Some(AnchorAlignH::Outside),
            _ => None,
        });
    anchor.pos_v_align =
        style_value(style, "mso-position-vertical").and_then(|value| match value.as_str() {
            "top" => Some(AnchorAlignV::Top),
            "center" => Some(AnchorAlignV::Center),
            "bottom" => Some(AnchorAlignV::Bottom),
            "inside" => Some(AnchorAlignV::Inside),
            "outside" => Some(AnchorAlignV::Outside),
            _ => None,
        });
    let offset = |margin: &str, edge: &str| {
        Emu::from_pt(
            style_length(style, margin).unwrap_or(0.0) + style_length(style, edge).unwrap_or(0.0),
        )
    };
    anchor.pos_h_offset = offset("margin-left", "left");
    anchor.pos_v_offset = offset("margin-top", "top");
    anchor.wrap = match shape.wrap.as_deref() {
        Some("topAndBottom") => WrapType::TopAndBottom,
        Some("square") => WrapType::Square,
        Some("tight") => WrapType::Tight,
        Some("through") => WrapType::Through,
        _ => WrapType::None,
    };
    let distance =
        |name: &str, default: Emu| style_length(style, name).map_or(default, Emu::from_pt);
    anchor.dist_l = distance("mso-wrap-distance-left", DEFAULT_SIDE_DISTANCE);
    anchor.dist_r = distance("mso-wrap-distance-right", DEFAULT_SIDE_DISTANCE);
    anchor.dist_t = distance("mso-wrap-distance-top", Emu(0));
    anchor.dist_b = distance("mso-wrap-distance-bottom", Emu(0));
    Some(CT_Drawing {
        inline: None,
        anchor: Some(Box::new(anchor)),
    })
}

/// The four crop attributes of a `v:imagedata`, left, top, right, bottom.
pub(crate) fn crop_attributes(
    reader: &NsReader<&[u8]>,
    element: &BytesStart<'_>,
) -> [Option<String>; 4] {
    [
        b"cropleft".as_slice(),
        b"croptop",
        b"cropright",
        b"cropbottom",
    ]
    .map(|name| unqualified_attribute(reader, element, name))
}

/// The crop of `v:imagedata`, each side a fraction of the picture: `3277f`
/// in 65536ths, `5%`, or a plain fraction. A negative side extends the
/// picture, as Word's `cropbottom="-16693f"` does. `None` when nothing is
/// cropped.
pub(crate) fn crop_rectangle(crop: &[Option<String>; 4]) -> Option<SourceRect> {
    let side = |value: &Option<String>| -> i32 {
        let Some(value) = value.as_deref().map(str::trim) else {
            return 0;
        };
        let fraction = if let Some(fixed) = value.strip_suffix('f') {
            fixed.parse::<f64>().ok().map(|number| number / 65_536.0)
        } else if let Some(percent) = value.strip_suffix('%') {
            percent.parse::<f64>().ok().map(|number| number / 100.0)
        } else {
            value.parse::<f64>().ok()
        };
        fraction
            .filter(|fraction| fraction.is_finite() && (-10.0..1.0).contains(fraction))
            .map_or(0, |fraction| (fraction * 100_000.0).round() as i32)
    };
    let rect = SourceRect {
        left: side(&crop[0]),
        top: side(&crop[1]),
        right: side(&crop[2]),
        bottom: side(&crop[3]),
    };
    (rect != SourceRect::default()).then_some(rect)
}

/// The value of one property of a CSS style string, matched without regard
/// to case.
pub(crate) fn style_value(style: &str, name: &str) -> Option<String> {
    style.split(';').find_map(|declaration| {
        let (key, value) = declaration.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case(name)
            .then(|| value.trim().to_ascii_lowercase())
    })
}

/// A length property in points. `pt`, `in`, `cm`, `mm`, `pc` and `px` (96 to
/// the inch); a number without a unit is in points.
pub(crate) fn style_length(style: &str, name: &str) -> Option<f64> {
    let value = style_value(style, name)?;
    let split = value
        .find(|character: char| {
            !(character.is_ascii_digit() || matches!(character, '.' | '-' | '+'))
        })
        .unwrap_or(value.len());
    let (number, unit) = value.split_at(split);
    let number: f64 = number.parse().ok()?;
    let factor = match unit.trim() {
        "" | "pt" => 1.0,
        "in" => 72.0,
        "cm" => 72.0 / 2.54,
        "mm" => 72.0 / 25.4,
        "pc" => 12.0,
        "px" => 0.75,
        _ => return None,
    };
    Some(number * factor).filter(|length| length.is_finite())
}

/// Whether the shape is a watermark by its id (`WordPictureWatermark…`,
/// `PowerPlusWaterMarkObject…`): a header draws those itself, centred on the
/// page, so a run must not draw them again.
pub(crate) fn is_watermark(reader: &NsReader<&[u8]>, element: &BytesStart<'_>) -> bool {
    unqualified_attribute(reader, element, b"id")
        .is_some_and(|id| id.to_ascii_lowercase().contains("watermark"))
}

pub(crate) fn namespace_is(namespace: &ResolveResult<'_>, expected: &str) -> bool {
    matches!(namespace, ResolveResult::Bound(Namespace(uri)) if *uri == expected.as_bytes())
}

pub(crate) fn unqualified_attribute(
    reader: &NsReader<&[u8]>,
    element: &BytesStart<'_>,
    expected: &[u8],
) -> Option<String> {
    element.attributes().flatten().find_map(|attribute| {
        let (namespace, local) = reader.resolver().resolve_attribute(attribute.key);
        if matches!(namespace, ResolveResult::Unbound) && local.as_ref() == expected {
            attribute
                .decoded_and_normalized_value(XmlVersion::Implicit1_0, element.decoder())
                .ok()
                .map(|value| value.into_owned())
        } else {
            None
        }
    })
}

pub(crate) fn namespaced_attribute(
    reader: &NsReader<&[u8]>,
    element: &BytesStart<'_>,
    expected_namespace: &str,
    expected_local: &[u8],
) -> Option<String> {
    element.attributes().flatten().find_map(|attribute| {
        let (namespace, local) = reader.resolver().resolve_attribute(attribute.key);
        if namespace_is(&namespace, expected_namespace) && local.as_ref() == expected_local {
            attribute
                .decoded_and_normalized_value(XmlVersion::Implicit1_0, element.decoder())
                .ok()
                .map(|value| value.into_owned())
        } else {
            None
        }
    })
}
