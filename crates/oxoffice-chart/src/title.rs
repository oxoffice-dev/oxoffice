//! Chart and axis titles with plain-text authoring.

use super::*;

/// A chart title with plain-text authoring and preserved unsupported children.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CT_Title {
    text: Option<CT_TextBody>,
    raw_attributes: Vec<(String, String)>,
    raw_children: OrderedRawChildren,
    display: TitleDisplay,
}

/// How one run of title text is set; every field the file leaves out is `None`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct TitleRunProperties {
    /// Hundredths of a point (`sz`).
    pub size: Option<u32>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub typeface: Option<String>,
    pub colour: Option<ColorChoice>,
}

impl TitleRunProperties {
    /// These properties, with what they leave out taken from `fallback`.
    pub(super) fn or(&self, fallback: &Self) -> Self {
        Self {
            size: self.size.or(fallback.size),
            bold: self.bold.or(fallback.bold),
            italic: self.italic.or(fallback.italic),
            typeface: self.typeface.clone().or_else(|| fallback.typeface.clone()),
            colour: self.colour.clone().or_else(|| fallback.colour.clone()),
        }
    }
}

/// One run of title text, or a line break (the text is `"\n"`).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct TitleRun {
    pub text: String,
    pub properties: TitleRunProperties,
}

impl TitleRun {
    pub(super) fn is_break(&self) -> bool {
        self.text == "\n"
    }
}

/// One paragraph of title text: its runs, and the properties it gives them.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct TitleParagraph {
    pub runs: Vec<TitleRun>,
    pub properties: TitleRunProperties,
}

impl TitleParagraph {
    pub(super) fn plain(text: &str) -> Self {
        Self {
            runs: vec![TitleRun {
                text: text.to_owned(),
                properties: TitleRunProperties::default(),
            }],
            properties: TitleRunProperties::default(),
        }
    }
}

/// Where a title says it sits: the left and the top of its box as parts of
/// the chart, in millionths, when `c:manualLayout` gives them in `edge` mode.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct TitlePlacement {
    pub x: Option<i64>,
    pub y: Option<i64>,
    /// The layout moves the title from its place (`factor` mode), which is not drawn.
    pub offset: bool,
}

/// What a title says and how it is set, read for drawing.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct TitleDisplay {
    /// The title has a `c:tx`; one without is Excel's automatic title.
    pub has_text_element: bool,
    /// The paragraphs of `c:rich`, else the cached text of `c:strRef`. Empty
    /// when the title says nothing.
    pub paragraphs: Vec<TitleParagraph>,
    /// The properties in the title's own `c:txPr`.
    pub text_properties: TitleRunProperties,
    /// The title is drawn over the plot (`c:overlay`), which then keeps its size.
    pub overlay: bool,
    pub placement: TitlePlacement,
    /// The text is turned (`a:bodyPr rot`), which is not drawn.
    pub rotated: bool,
    /// A title linked to cells (`c:strRef`): the formula, and whether the
    /// file carries the cached text.
    pub link: Option<(String, bool)>,
}

impl TitleDisplay {
    fn blank(&self) -> bool {
        self.paragraphs
            .iter()
            .flat_map(|paragraph| &paragraph.runs)
            .all(|run| run.text.trim().is_empty())
    }
}

impl CT_Title {
    pub(super) fn plain_text(text: &str) -> Self {
        let mut body = CT_TextBody::new();
        body.set_text(text);
        let mut raw_children = OrderedRawChildren::default();
        raw_children.push(1, br#"<c:layout/><c:overlay val="0"/>"#.to_vec());
        Self {
            text: Some(body),
            raw_children,
            display: TitleDisplay {
                has_text_element: true,
                paragraphs: vec![TitleParagraph::plain(text)],
                ..TitleDisplay::default()
            },
            ..Self::default()
        }
    }

    pub(super) fn from_xml(xml: &[u8]) -> Result<Self> {
        Self::from_xml_with_namespaces(xml, &chart_namespace_defaults())
    }

    /// Reads one `c:title` written inside the namespace scope `inherited`.
    pub(super) fn from_xml_with_namespaces(
        xml: &[u8],
        inherited: &NamespaceBindings,
    ) -> Result<Self> {
        let (raw_attributes, raw_children) = parse_raw_shell(xml, b"title", "c:title")?;
        Ok(Self {
            text: None,
            raw_attributes,
            raw_children,
            display: read_display(xml, inherited)?,
        })
    }

    /// What the title says and how it is set.
    pub(super) fn display(&self) -> &TitleDisplay {
        &self.display
    }

    /// The formula of the cells the title is linked to, when the file carries
    /// no cached text for it.
    pub(super) fn uncached_formula(&self) -> Option<&str> {
        match &self.display.link {
            Some((formula, false)) if !formula.is_empty() => Some(formula),
            _ => None,
        }
    }

    /// Gives a linked title the text its cells show. For drawing: the XML the
    /// title writes is the file's.
    pub(super) fn fill_text(&mut self, text: &str) {
        self.display.paragraphs = vec![TitleParagraph::plain(text)];
        if let Some((_, cached)) = &mut self.display.link {
            *cached = true;
        }
    }

    pub(super) fn write_xml<W: Write>(&self, writer: &mut Writer<W>) -> Result<()> {
        if self.text.is_none() {
            return write_raw_shell(writer, "c:title", &self.raw_attributes, &self.raw_children);
        }
        let mut start = BytesStart::new("c:title");
        push_attributes(&mut start, &self.raw_attributes);
        writer
            .write_event(Event::Start(start))
            .map_err(OxmlError::from)?;
        emit_raw(writer, self.raw_children.at(0))?;
        writer
            .write_event(Event::Start(BytesStart::new("c:tx")))
            .map_err(OxmlError::from)?;
        if let Some(text) = &self.text {
            text.write_xml_as(writer, "c:rich")?;
        }
        writer
            .write_event(Event::End(BytesEnd::new("c:tx")))
            .map_err(OxmlError::from)?;
        emit_raw(writer, self.raw_children.at(1))?;
        writer
            .write_event(Event::End(BytesEnd::new("c:title")))
            .map_err(OxmlError::from)?;
        Ok(())
    }

    pub fn raw_children(&self) -> &OrderedRawChildren {
        &self.raw_children
    }
}

/// Where an element of a title is: the chart namespace, DrawingML, or neither.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Space {
    Chart,
    Drawing,
    Other,
}

/// One step of the path from the `c:title` down to the element being read.
type Step = (Space, Vec<u8>);

/// Which run properties an `a:rPr` or `a:defRPr` fills.
#[derive(Clone, Copy)]
enum Slot {
    /// The `a:rPr` of the run being read.
    Run,
    /// The `a:defRPr` of the paragraph being read.
    Paragraph,
    /// The `a:defRPr` of the title's own `c:txPr`.
    TxPr,
}

fn at(path: &[Step], expected: &[(Space, &[u8])]) -> bool {
    path.len() == expected.len()
        && path
            .iter()
            .zip(expected)
            .all(|((space, name), (want_space, want))| space == want_space && name == want)
}

fn flag(value: Option<String>) -> Option<bool> {
    match value.as_deref() {
        Some("1" | "true") => Some(true),
        Some("0" | "false") => Some(false),
        _ => None,
    }
}

fn properties_of(display: &mut TitleDisplay, slot: Slot) -> Option<&mut TitleRunProperties> {
    match slot {
        Slot::Run => display
            .paragraphs
            .last_mut()
            .and_then(|paragraph| paragraph.runs.last_mut())
            .map(|run| &mut run.properties),
        Slot::Paragraph => display
            .paragraphs
            .last_mut()
            .map(|paragraph| &mut paragraph.properties),
        Slot::TxPr => Some(&mut display.text_properties),
    }
}

/// Reads the text of the `c:title` in `xml` with the properties of each run,
/// its overlay and its place, by namespace and local name: a file spells its
/// prefixes, or none.
fn read_display(xml: &[u8], inherited: &NamespaceBindings) -> Result<TitleDisplay> {
    use Space::{Chart, Drawing};

    let mut seeded = chart_namespace_defaults();
    for (prefix, namespace) in inherited {
        upsert_namespace_binding(&mut seeded, prefix.clone(), namespace.clone());
    }
    let text_error = |error: quick_xml::encoding::EncodingError| ChartError::InvalidValue {
        element: "c:title".to_owned(),
        value: error.to_string(),
    };
    let mut reader = Reader::from_reader(xml);
    let mut buffer = Vec::new();
    let mut display = TitleDisplay::default();
    // The namespaces in scope: the chart's, then one more for each open element.
    let mut scopes = vec![seeded];
    let mut path: Vec<Step> = Vec::new();
    let mut cached = String::new();
    // The `a:rPr` or `a:defRPr` being read: its depth in `path` and its slot.
    let mut open: Option<(usize, Slot)> = None;
    // `c:manualLayout`: the modes and the values of x and y.
    let mut layout: [Option<String>; 4] = [None, None, None, None];
    loop {
        buffer.clear();
        let event = reader
            .read_event_into(&mut buffer)
            .map_err(OxmlError::from)?;
        let (element, empty) = match event {
            Event::Start(element) => (element, false),
            Event::Empty(element) => (element, true),
            Event::End(_) => {
                path.pop();
                if scopes.len() > 1 {
                    scopes.pop();
                }
                if open.is_some_and(|(depth, _)| path.len() < depth) {
                    open = None;
                }
                continue;
            }
            Event::Text(text) => {
                let text = text.xml10_content().map_err(text_error)?;
                read_text(&path, &text, &mut display, &mut cached);
                continue;
            }
            Event::CData(text) => {
                let text = text.xml10_content().map_err(text_error)?;
                read_text(&path, &text, &mut display, &mut cached);
                continue;
            }
            Event::GeneralRef(reference) => {
                read_text(
                    &path,
                    &resolve_entity(&reference),
                    &mut display,
                    &mut cached,
                );
                continue;
            }
            Event::Eof => break,
            _ => continue,
        };
        let scope = scopes.last().cloned().unwrap_or_default();
        let space = if element_is_in_namespace(&element, C_NS, &scope)? {
            Chart
        } else if element_is_in_namespace(&element, A_NS, &scope)? {
            Drawing
        } else {
            Space::Other
        };
        let name = local_name(element.name().as_ref()).to_vec();
        // A colour in the solid fill of the properties being read.
        if let Some((depth, slot)) = open
            && space == Drawing
            && path.len() == depth + 1
            && path[depth] == (Drawing, b"solidFill".to_vec())
            && matches!(
                name.as_slice(),
                b"srgbClr" | b"schemeClr" | b"sysClr" | b"prstClr"
            )
        {
            let choice = if empty {
                ColorChoice::from_empty_xml(&element)
            } else {
                ColorChoice::from_xml(&mut reader, &element)
            };
            if let (Some(properties), Ok(choice)) = (properties_of(&mut display, slot), choice) {
                properties.colour.get_or_insert(choice);
            }
            continue;
        }
        path.push((space, name));
        if !empty {
            scopes.push(bindings_with_local(&scope, &element)?);
        }
        let below = path.get(1..).unwrap_or_default();
        let paragraph = |name: &'static [u8]| -> [(Space, &'static [u8]); 4] {
            [
                (Chart, b"tx"),
                (Chart, b"rich"),
                (Drawing, b"p"),
                (Drawing, name),
            ]
        };
        let run_properties = |name: &'static [u8]| -> [(Space, &'static [u8]); 5] {
            [
                (Chart, b"tx"),
                (Chart, b"rich"),
                (Drawing, b"p"),
                (Drawing, name),
                (Drawing, b"rPr"),
            ]
        };
        let slot = if at(
            below,
            &[
                (Chart, b"tx"),
                (Chart, b"rich"),
                (Drawing, b"p"),
                (Drawing, b"pPr"),
                (Drawing, b"defRPr"),
            ],
        ) {
            Some(Slot::Paragraph)
        } else if at(below, &run_properties(b"r")) || at(below, &run_properties(b"fld")) {
            Some(Slot::Run)
        } else if at(
            below,
            &[
                (Chart, b"txPr"),
                (Drawing, b"p"),
                (Drawing, b"pPr"),
                (Drawing, b"defRPr"),
            ],
        ) {
            Some(Slot::TxPr)
        } else {
            None
        };
        if let Some(slot) = slot {
            if let Some(properties) = properties_of(&mut display, slot) {
                properties.size =
                    attribute_value(&element, b"sz")?.and_then(|size| size.parse().ok());
                properties.bold = flag(attribute_value(&element, b"b")?);
                properties.italic = flag(attribute_value(&element, b"i")?);
            }
            if !empty {
                open = Some((path.len(), slot));
            }
        } else if at(below, &[(Chart, b"tx")]) {
            display.has_text_element = true;
        } else if at(below, &[(Chart, b"overlay")]) {
            display.overlay = flag(attribute_value(&element, b"val")?).unwrap_or(true);
        } else if at(
            below,
            &[(Chart, b"tx"), (Chart, b"rich"), (Drawing, b"bodyPr")],
        ) {
            display.rotated = attribute_value(&element, b"rot")?
                .and_then(|rot| rot.parse::<i64>().ok())
                .is_some_and(|rot| rot % 21_600_000 != 0);
        } else if at(below, &[(Chart, b"tx"), (Chart, b"rich"), (Drawing, b"p")]) {
            display.paragraphs.push(TitleParagraph::default());
        } else if at(below, &paragraph(b"r")) || at(below, &paragraph(b"fld")) {
            if let Some(last) = display.paragraphs.last_mut() {
                last.runs.push(TitleRun::default());
            }
        } else if at(below, &paragraph(b"br")) {
            if let Some(last) = display.paragraphs.last_mut() {
                last.runs.push(TitleRun {
                    text: "\n".to_owned(),
                    properties: TitleRunProperties::default(),
                });
            }
        } else if at(below, &[(Chart, b"tx"), (Chart, b"strRef")]) {
            display.link = Some((String::new(), false));
        } else if at(
            below,
            &[(Chart, b"tx"), (Chart, b"strRef"), (Chart, b"strCache")],
        ) {
            if let Some((_, cache)) = &mut display.link {
                *cache = true;
            }
        } else if let Some((depth, slot)) = open
            && path.len() == depth + 1
            && at(&path[depth..], &[(Drawing, b"latin")])
        {
            if let Some(properties) = properties_of(&mut display, slot) {
                properties.typeface = attribute_value(&element, b"typeface")?;
            }
        } else if let [(Chart, layout_name), (Chart, manual), (Chart, value)] = below
            && layout_name == b"layout"
            && manual == b"manualLayout"
        {
            let position = [b"xMode".as_slice(), b"yMode", b"x", b"y"]
                .iter()
                .position(|candidate| value == candidate);
            if let Some(position) = position {
                layout[position] = attribute_value(&element, b"val")?;
            }
        }
        if empty {
            path.pop();
        }
    }
    let [x_mode, y_mode, x, y] = layout;
    let fraction = |value: Option<String>, mode: Option<String>| {
        let value = value?
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())?;
        let edge = mode.as_deref() == Some("edge");
        Some((edge.then(|| (value * 1_000_000.0).round() as i64), !edge))
    };
    for (value, mode, field) in [(x, x_mode, 0), (y, y_mode, 1)] {
        if let Some((edge, offset)) = fraction(value, mode) {
            if field == 0 {
                display.placement.x = edge;
            } else {
                display.placement.y = edge;
            }
            display.placement.offset |= offset;
        }
    }
    if display.paragraphs.is_empty() && !cached.is_empty() {
        display.paragraphs.push(TitleParagraph::plain(&cached));
    }
    if display.blank() {
        display.paragraphs.clear();
    }
    Ok(display)
}

/// Adds the text of an element to the title: a run, the formula of a link,
/// or the cached text of one.
fn read_text(path: &[Step], text: &str, display: &mut TitleDisplay, cached: &mut String) {
    use Space::{Chart, Drawing};
    let below = path.get(1..).unwrap_or_default();
    let run = |name: &'static [u8]| -> [(Space, &'static [u8]); 5] {
        [
            (Chart, b"tx"),
            (Chart, b"rich"),
            (Drawing, b"p"),
            (Drawing, name),
            (Drawing, b"t"),
        ]
    };
    if at(below, &run(b"r")) || at(below, &run(b"fld")) {
        if let Some(last) = display
            .paragraphs
            .last_mut()
            .and_then(|paragraph| paragraph.runs.last_mut())
        {
            // A line feed in a run is a space; a break is an `a:br`.
            last.text.push_str(&text.replace(['\n', '\r'], " "));
        }
    } else if at(below, &[(Chart, b"tx"), (Chart, b"strRef"), (Chart, b"f")]) {
        if let Some((formula, _)) = &mut display.link {
            formula.push_str(text.trim());
        }
    } else if at(
        below,
        &[
            (Chart, b"tx"),
            (Chart, b"strRef"),
            (Chart, b"strCache"),
            (Chart, b"pt"),
            (Chart, b"v"),
        ],
    ) {
        cached.push_str(text);
    }
}
