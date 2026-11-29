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
    pub colour: Option<RgbColor>,
}

impl TitleRunProperties {
    /// These properties, with what they leave out taken from `fallback`.
    fn or(&self, fallback: &Self) -> Self {
        Self {
            size: self.size.or(fallback.size),
            bold: self.bold.or(fallback.bold),
            italic: self.italic.or(fallback.italic),
            typeface: self.typeface.clone().or_else(|| fallback.typeface.clone()),
            colour: self.colour.or(fallback.colour),
        }
    }
}

/// What a title says and how it is set, read for drawing.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct TitleDisplay {
    /// The title has a `c:tx`; one without is Excel's automatic title.
    pub has_text_element: bool,
    /// The lines of the text: the paragraphs of `c:rich`, else the cached
    /// text of `c:strRef`. Empty when the title says nothing.
    pub lines: Vec<String>,
    /// The title is drawn over the plot (`c:overlay`), which then keeps its size.
    pub overlay: bool,
    /// The properties of the first run, else of the first paragraph, else of `c:txPr`.
    pub properties: TitleRunProperties,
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
                lines: vec![text.to_owned()],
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

type Step = (Space, Vec<u8>);

/// Which run properties an `a:rPr` or `a:defRPr` fills.
#[derive(Clone, Copy)]
enum Slot {
    /// The `a:rPr` of the first run.
    Run = 0,
    /// The `a:defRPr` of the first paragraph.
    Paragraph = 1,
    /// The `a:defRPr` of the title's own `c:txPr`.
    TxPr = 2,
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

/// Reads the text, the run properties and the overlay of the `c:title` in
/// `xml`, by namespace and local name: a file spells its prefixes, or none.
fn read_display(xml: &[u8], inherited: &NamespaceBindings) -> Result<TitleDisplay> {
    use Space::{Chart, Drawing};
    use quick_xml::name::ResolveResult;

    let mut scope = chart_namespace_defaults();
    for (prefix, namespace) in inherited {
        upsert_namespace_binding(&mut scope, prefix.clone(), namespace.clone());
    }
    let mut wrapped = b"<scope".to_vec();
    for (prefix, namespace) in &scope {
        wrapped.extend_from_slice(b" xmlns");
        if !prefix.is_empty() {
            wrapped.push(b':');
            wrapped.extend_from_slice(prefix);
        }
        wrapped.extend_from_slice(b"=\"");
        wrapped.extend_from_slice(escape_attribute_value(namespace).as_bytes());
        wrapped.push(b'"');
    }
    wrapped.push(b'>');
    wrapped.extend_from_slice(xml);
    wrapped.extend_from_slice(b"</scope>");

    let text_error = |error: quick_xml::encoding::EncodingError| ChartError::InvalidValue {
        element: "c:title".to_owned(),
        value: error.to_string(),
    };
    let mut reader = oxoffice_core::xml_reader::NsReader::from_reader(wrapped.as_slice());
    let mut display = TitleDisplay::default();
    // The path from the wrapper down: [scope, title, ...].
    let mut path: Vec<Step> = Vec::new();
    let mut paragraphs: Vec<String> = Vec::new();
    let mut cached = String::new();
    let mut runs = 0usize;
    let mut properties = [
        TitleRunProperties::default(),
        TitleRunProperties::default(),
        TitleRunProperties::default(),
    ];
    // The `a:rPr` or `a:defRPr` being read: its depth in `path` and its slot.
    let mut open: Option<(usize, Slot)> = None;
    loop {
        let (namespace, event) = reader.read_resolved_event().map_err(OxmlError::from)?;
        let space = match namespace {
            ResolveResult::Bound(uri) if uri.as_ref() == C_NS.as_bytes() => Chart,
            ResolveResult::Bound(uri) if uri.as_ref() == A_NS.as_bytes() => Drawing,
            _ => Space::Other,
        };
        let (element, empty) = match event {
            Event::Start(element) => (element, false),
            Event::Empty(element) => (element, true),
            Event::End(_) => {
                path.pop();
                if open.is_some_and(|(depth, _)| path.len() < depth) {
                    open = None;
                }
                continue;
            }
            Event::Text(text) => {
                let text = text.xml10_content().map_err(text_error)?;
                read_text(&path, &text, &mut paragraphs, &mut cached);
                continue;
            }
            Event::CData(text) => {
                let text = text.xml10_content().map_err(text_error)?;
                read_text(&path, &text, &mut paragraphs, &mut cached);
                continue;
            }
            Event::GeneralRef(reference) => {
                read_text(
                    &path,
                    &resolve_entity(&reference),
                    &mut paragraphs,
                    &mut cached,
                );
                continue;
            }
            Event::Eof => break,
            _ => continue,
        };
        path.push((space, element.local_name().as_ref().to_vec()));
        let below = path.get(2..).unwrap_or_default();
        let paragraph = |name: &'static [u8]| -> [(Space, &'static [u8]); 4] {
            [
                (Chart, b"tx"),
                (Chart, b"rich"),
                (Drawing, b"p"),
                (Drawing, name),
            ]
        };
        if at(below, &[(Chart, b"tx")]) {
            display.has_text_element = true;
        } else if at(below, &[(Chart, b"overlay")]) {
            display.overlay = flag(attribute_value(&element, b"val")?).unwrap_or(true);
        } else if at(below, &[(Chart, b"tx"), (Chart, b"rich"), (Drawing, b"p")]) {
            paragraphs.push(String::new());
        } else if at(below, &paragraph(b"r")) || at(below, &paragraph(b"fld")) {
            runs += 1;
        } else if at(below, &paragraph(b"br")) {
            if let Some(last) = paragraphs.last_mut() {
                last.push('\n');
            }
        } else {
            let slot = if at(
                below,
                &[
                    (Chart, b"tx"),
                    (Chart, b"rich"),
                    (Drawing, b"p"),
                    (Drawing, b"pPr"),
                    (Drawing, b"defRPr"),
                ],
            ) && paragraphs.len() == 1
            {
                Some(Slot::Paragraph)
            } else if (at(
                below,
                &[
                    (Chart, b"tx"),
                    (Chart, b"rich"),
                    (Drawing, b"p"),
                    (Drawing, b"r"),
                    (Drawing, b"rPr"),
                ],
            ) || at(
                below,
                &[
                    (Chart, b"tx"),
                    (Chart, b"rich"),
                    (Drawing, b"p"),
                    (Drawing, b"fld"),
                    (Drawing, b"rPr"),
                ],
            )) && runs == 1
            {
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
                let set = &mut properties[slot as usize];
                set.size = attribute_value(&element, b"sz")?.and_then(|size| size.parse().ok());
                set.bold = flag(attribute_value(&element, b"b")?);
                set.italic = flag(attribute_value(&element, b"i")?);
                if !empty {
                    open = Some((path.len(), slot));
                }
            } else if let Some((depth, slot)) = open {
                let set = &mut properties[slot as usize];
                let last = path.last().map(|(space, name)| (*space, name.as_slice()));
                if path.len() == depth + 1 && last == Some((Drawing, b"latin".as_slice())) {
                    set.typeface = attribute_value(&element, b"typeface")?;
                } else if path.len() == depth + 2
                    && path[depth] == (Drawing, b"solidFill".to_vec())
                    && last == Some((Drawing, b"srgbClr".as_slice()))
                {
                    set.colour = attribute_value(&element, b"val")?
                        .and_then(|value| RgbColor::parse(&value).ok());
                }
            }
        }
        if empty {
            path.pop();
        }
    }
    display.lines = if paragraphs.is_empty() {
        vec![cached]
    } else {
        paragraphs
            .iter()
            .flat_map(|paragraph| paragraph.split('\n'))
            .map(str::to_owned)
            .collect()
    };
    if display.lines.iter().all(|line| line.trim().is_empty()) {
        display.lines.clear();
    }
    let [run, paragraph, text] = properties;
    display.properties = run.or(&paragraph).or(&text);
    Ok(display)
}

/// Adds the text of an element to the title: the text of a run, or the cached
/// text of a linked title.
fn read_text(path: &[Step], text: &str, paragraphs: &mut [String], cached: &mut String) {
    use Space::{Chart, Drawing};
    let below = path.get(2..).unwrap_or_default();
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
        if let Some(last) = paragraphs.last_mut() {
            last.push_str(text);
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
