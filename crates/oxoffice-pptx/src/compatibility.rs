//! Compatibility report: what another consumer of the deck drops or shows
//! differently, found from the stored slides, layouts and masters.
//!
//! Every item was checked in that consumer: a deck holding it was opened
//! there and compared (see the corpus README, "Opened in Google Slides").

use oxoffice_core::xml_reader::NsReader;
use quick_xml::events::Event;
use quick_xml::name::ResolveResult;

use super::*;

const A14_NS: &str = "http://schemas.microsoft.com/office/drawing/2010/main";
const MC_NS: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const A_NS_URI: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

/// A consumer a deck can be checked against.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum CompatibilityTarget {
    /// Google Slides, opening a `.pptx` with conversion.
    GoogleSlides,
}

impl CompatibilityTarget {
    /// The target's name, as the CLI and Python take it.
    pub fn name(&self) -> &'static str {
        match self {
            Self::GoogleSlides => "google-slides",
        }
    }

    /// The target named `name`, as [`Self::name`] gives it.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "google-slides" => Some(Self::GoogleSlides),
            _ => None,
        }
    }
}

/// What a consumer drops or shows differently.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum CompatibilityKind {
    /// Modern comments (PowerPoint 365) are not shown.
    ModernComments,
    /// An equation is shown as its fallback picture, which cannot be edited.
    EquationAsPicture,
    /// An equation without a fallback picture is not shown at all.
    EquationDropped,
    /// Soft edges are dropped.
    SoftEdges,
    /// A glow is dropped.
    Glow,
    /// An artistic effect is dropped: the plain picture is shown.
    ArtisticEffect,
}

impl CompatibilityKind {
    /// The snake_case name, as Python and the CLI give it.
    pub fn name(&self) -> &'static str {
        match self {
            Self::ModernComments => "modern_comments",
            Self::EquationAsPicture => "equation_as_picture",
            Self::EquationDropped => "equation_dropped",
            Self::SoftEdges => "soft_edges",
            Self::Glow => "glow",
            Self::ArtisticEffect => "artistic_effect",
        }
    }
}

/// One thing a consumer drops or shows differently, where it is.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CompatibilityItem {
    pub target: CompatibilityTarget,
    pub kind: CompatibilityKind,
    /// The part that holds it: a slide, a layout or a master.
    pub part: String,
    /// The zero-based slide index, when the part is a slide.
    pub slide: Option<usize>,
    /// The shape that carries it, when it is on a shape.
    pub shape_id: Option<u32>,
    pub shape_name: Option<String>,
    /// How many of them: the modern comments and replies of a slide, else 1.
    pub count: usize,
}

impl CompatibilityItem {
    /// What the consumer does, in one sentence.
    pub fn message(&self) -> String {
        match self.kind {
            CompatibilityKind::ModernComments => format!(
                "{} modern comment{} and repl{} not shown",
                self.count,
                if self.count == 1 { "" } else { "s" },
                if self.count == 1 { "y is" } else { "ies are" },
            ),
            CompatibilityKind::EquationAsPicture => {
                "the equation is shown as its fallback picture, which cannot be edited".to_owned()
            }
            CompatibilityKind::EquationDropped => {
                "the equation has no fallback picture and is not shown".to_owned()
            }
            CompatibilityKind::SoftEdges => "soft edges are dropped".to_owned(),
            CompatibilityKind::Glow => "the glow is dropped".to_owned(),
            CompatibilityKind::ArtisticEffect => {
                "the artistic effect is dropped; the plain picture is shown".to_owned()
            }
        }
    }

    /// What to do about it.
    pub fn hint(&self) -> &'static str {
        match self.kind {
            CompatibilityKind::ModernComments => {
                "convert them to classic comments (Python convert_comments(\"classic\"), CLI comment convert --classic)"
            }
            CompatibilityKind::EquationAsPicture => {
                "keep the fallback picture current with the equation, or edit the equation in PowerPoint"
            }
            CompatibilityKind::EquationDropped => {
                "replace the equation with a picture of it, or save it from PowerPoint, which writes a fallback picture"
            }
            CompatibilityKind::SoftEdges
            | CompatibilityKind::Glow
            | CompatibilityKind::ArtisticEffect => {
                "use a picture with the effect drawn in, or remove the effect"
            }
        }
    }
}

/// `slide 3, shape 5 "Picture 4": soft edges are dropped (hint: ...)`.
impl std::fmt::Display for CompatibilityItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.slide {
            Some(slide) => write!(f, "slide {}", slide + 1)?,
            None => write!(f, "{}", self.part)?,
        }
        if let Some(id) = self.shape_id {
            write!(f, ", shape {id}")?;
            if let Some(name) = &self.shape_name {
                write!(f, " \"{name}\"")?;
            }
        }
        write!(f, ": {} (hint: {})", self.message(), self.hint())
    }
}

impl Presentation {
    /// Returns what `target` drops or shows differently in this deck, slides
    /// first, then layouts and masters, each in document order. Only what
    /// was checked in that consumer is listed.
    pub fn compatibility_report(
        &self,
        target: CompatibilityTarget,
    ) -> Result<Vec<CompatibilityItem>> {
        let mut items = Vec::new();
        for (index, record) in self.slides.iter().enumerate() {
            let count = record.comments.as_ref().map_or(0, |comments| {
                comments
                    .comments
                    .comments
                    .iter()
                    .map(|comment| 1 + comment.replies().len())
                    .sum()
            });
            if count > 0 {
                items.push(CompatibilityItem {
                    target,
                    kind: CompatibilityKind::ModernComments,
                    part: record.part_name.clone(),
                    slide: Some(index),
                    shape_id: None,
                    shape_name: None,
                    count,
                });
            }
            // The model, which an edit not saved yet has changed.
            let xml = record
                .slide
                .to_xml()
                .map_err(|error| Error::MalformedPart {
                    part_name: record.part_name.clone(),
                    message: error.to_string(),
                })?;
            scan_part(&xml, target, &record.part_name, Some(index), &mut items)?;
        }
        for layout in &self.layouts {
            let xml = layout
                .layout
                .to_xml()
                .map_err(|error| Error::MalformedPart {
                    part_name: layout.part_name.clone(),
                    message: error.to_string(),
                })?;
            scan_part(&xml, target, &layout.part_name, None, &mut items)?;
        }
        for master in &self.masters {
            let xml = match &master.master {
                Ok(model) => model.to_xml().map_err(|error| Error::MalformedPart {
                    part_name: master.part_name.clone(),
                    message: error.to_string(),
                })?,
                // A master kept as it was read: its stored bytes.
                Err(_) => required_part(&self.package, &master.part_name)?.to_vec(),
            };
            scan_part(&xml, target, &master.part_name, None, &mut items)?;
        }
        Ok(items)
    }
}

struct ShapeContext {
    depth: usize,
    id: Option<u32>,
    name: Option<String>,
}

struct AlternateContent {
    depth: usize,
    in_choice: bool,
    has_fallback: bool,
    /// The shape of the equation in the Choice, when there is one.
    equation: Option<Option<(Option<u32>, Option<String>)>>,
}

fn scan_part(
    xml: &[u8],
    target: CompatibilityTarget,
    part: &str,
    slide: Option<usize>,
    items: &mut Vec<CompatibilityItem>,
) -> Result<()> {
    let malformed = |message: String| Error::MalformedPart {
        part_name: part.to_owned(),
        message,
    };
    let mut reader = NsReader::from_reader(xml);
    // (namespace, local name) of every open element.
    let mut path: Vec<(Option<Vec<u8>>, Vec<u8>)> = Vec::new();
    let mut shapes: Vec<ShapeContext> = Vec::new();
    let mut alternates: Vec<AlternateContent> = Vec::new();
    let mut found = Vec::new();
    let mut add = |kind: CompatibilityKind, shape: Option<(Option<u32>, Option<String>)>| {
        let (shape_id, shape_name) = shape.unwrap_or((None, None));
        let item = CompatibilityItem {
            target,
            kind,
            part: part.to_owned(),
            slide,
            shape_id,
            shape_name,
            count: 1,
        };
        if !found.contains(&item) {
            found.push(item);
        }
    };
    loop {
        let (namespace, event) = reader
            .read_resolved_event()
            .map_err(|error| malformed(error.to_string()))?;
        let namespace = match namespace {
            ResolveResult::Bound(namespace) => Some(namespace.as_ref().to_vec()),
            _ => None,
        };
        let is = |uri: &str| namespace.as_deref() == Some(uri.as_bytes());
        match event {
            Event::Start(ref element) | Event::Empty(ref element) => {
                let empty = matches!(event, Event::Empty(_));
                let local = element.local_name().as_ref().to_vec();
                let depth = path.len();
                let current_shape = shapes.last().map(|shape| (shape.id, shape.name.clone()));
                // An element inside a Fallback: there is a fallback to show.
                if depth >= 1
                    && path[depth - 1].0.as_deref() == Some(MC_NS.as_bytes())
                    && path[depth - 1].1 == b"Fallback"
                    && let Some(alternate) = alternates
                        .last_mut()
                        .filter(|alternate| alternate.depth + 2 == depth)
                {
                    alternate.has_fallback = true;
                }
                if is(P_NS)
                    && matches!(
                        local.as_slice(),
                        b"sp" | b"pic" | b"cxnSp" | b"graphicFrame" | b"grpSp"
                    )
                    && !empty
                {
                    shapes.push(ShapeContext {
                        depth,
                        id: None,
                        name: None,
                    });
                } else if is(P_NS) && local == b"cNvPr" {
                    if let Some(shape) = shapes.last_mut().filter(|shape| shape.id.is_none()) {
                        for attribute in element.attributes().flatten() {
                            let value = attribute
                                .decoded_and_normalized_value(
                                    quick_xml::XmlVersion::Implicit1_0,
                                    reader.decoder(),
                                )
                                .map(|value| value.into_owned())
                                .unwrap_or_default();
                            match attribute.key.as_ref() {
                                b"id" => shape.id = value.parse().ok(),
                                b"name" => shape.name = Some(value),
                                _ => {}
                            }
                        }
                    }
                } else if is(MC_NS) && local == b"AlternateContent" && !empty {
                    alternates.push(AlternateContent {
                        depth,
                        in_choice: false,
                        has_fallback: false,
                        equation: None,
                    });
                } else if is(MC_NS) && local == b"Choice" {
                    if let Some(alternate) = alternates
                        .last_mut()
                        .filter(|alternate| alternate.depth + 1 == depth)
                    {
                        alternate.in_choice = !empty;
                    }
                } else if is(A14_NS) && local == b"m" {
                    match alternates
                        .last_mut()
                        .filter(|alternate| alternate.in_choice)
                    {
                        Some(alternate) => {
                            alternate.equation.get_or_insert(current_shape);
                        }
                        None => add(CompatibilityKind::EquationDropped, current_shape),
                    }
                } else if is(A_NS_URI) && matches!(local.as_slice(), b"softEdge" | b"glow") {
                    let in_shape_properties = depth >= 2
                        && path[depth - 1].1 == b"effectLst"
                        && path[depth - 2].0.as_deref() == Some(P_NS.as_bytes())
                        && matches!(path[depth - 2].1.as_slice(), b"spPr" | b"grpSpPr");
                    if in_shape_properties {
                        add(
                            if local == b"glow" {
                                CompatibilityKind::Glow
                            } else {
                                CompatibilityKind::SoftEdges
                            },
                            current_shape,
                        );
                    }
                } else if is(A14_NS)
                    && local.starts_with(b"artistic")
                    && depth >= 1
                    && path[depth - 1].1 == b"imgEffect"
                {
                    // Only artistic effects were checked; picture corrections
                    // (sharpen, saturation, colour temperature, brightness)
                    // are written as imgEffect children too.
                    add(CompatibilityKind::ArtisticEffect, current_shape);
                }
                if !empty {
                    path.push((namespace.clone(), local));
                }
            }
            Event::End(_) => {
                path.pop();
                let depth = path.len();
                if shapes.last().is_some_and(|shape| shape.depth == depth) {
                    shapes.pop();
                }
                if let Some(alternate) = alternates.last_mut() {
                    if alternate.depth + 1 == depth {
                        // A Choice or a Fallback closes.
                        alternate.in_choice = false;
                    } else if alternate.depth == depth {
                        let alternate = alternates.pop().expect("checked above");
                        if let Some(shape) = alternate.equation {
                            add(
                                if alternate.has_fallback {
                                    CompatibilityKind::EquationAsPicture
                                } else {
                                    CompatibilityKind::EquationDropped
                                },
                                shape,
                            );
                        }
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    items.extend(found);
    Ok(())
}
