//! Checking a document against the schema and the package rules: findings and reports.

use super::*;

/// Severity of a document section validation finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationSeverity {
    Error,
    Warning,
}

/// One stable validation fact, in document order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationFinding {
    pub severity: ValidationSeverity,
    /// The check that found it, a stable name: `invalid_xml_child` (an
    /// element the schema does not allow there), `repeated_xml_child` (a
    /// one-slot element written again), `misplaced_xml_child` (an element out
    /// of the schema's place), `missing_xml_child`, `missing_attribute`,
    /// `invalid_value`, `misplaced_text`, `deleted_text`, `missing_note`,
    /// `dangling_relationship`, `dangling_relationship_id`,
    /// `relationship_content_type`, `missing_part`, `missing_main_document`,
    /// `undeclared_content_type`, `undeclared_compatibility_prefix`,
    /// `malformed_xml`, `unopenable`, `undefined_style`,
    /// `comment_ownership`, `section_page_size`, `unpaired_bookmark`,
    /// `duplicate_bookmark_id`, `undefined_numbering`, `omitted_findings`,
    /// and the advisory `empty_document`, `empty_paragraphs`,
    /// `heading_level_gap`, `missing_title`, `missing_author`, `unchecked`.
    pub kind: &'static str,
    /// The part the finding is in, such as `/word/document.xml`, when it is
    /// about one part.
    pub part: Option<String>,
    /// The element the finding is about, when the check reads elements: the
    /// names from the part's root down, each with its position among its
    /// parent's elements, from 1 (`/w:document[1]/w:body[1]/w:p[3]/w:br[2]`).
    /// A name has the usual prefix of its namespace (`w`, `m`, `r`, `mc`,
    /// `a`, `wp`, ...), whatever prefix the part writes, else `{uri}local`:
    /// two writings of one document give one path.
    pub path: Option<String>,
    pub message: String,
}

impl ValidationFinding {
    pub(crate) fn error(kind: &'static str, message: String) -> Self {
        Self::new(ValidationSeverity::Error, kind, message)
    }

    pub(crate) fn warning(kind: &'static str, message: String) -> Self {
        Self::new(ValidationSeverity::Warning, kind, message)
    }

    fn new(severity: ValidationSeverity, kind: &'static str, message: String) -> Self {
        Self {
            severity,
            kind,
            part: None,
            path: None,
            message,
        }
    }

    fn in_part(mut self, part: &str) -> Self {
        self.part = Some(part.to_owned());
        self
    }
}

/// Read-only validation results over the current document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationReport {
    pub findings: Vec<ValidationFinding>,
}

impl ValidationReport {
    /// Warnings do not invalidate a document.
    pub fn is_valid(&self) -> bool {
        self.findings
            .iter()
            .all(|finding| finding.severity != ValidationSeverity::Error)
    }
}

// Selected MC branches and preserved property-change subtrees determine the
// exact style-reference stream. Capabilities share the embedded-content authority.
#[derive(Default)]
struct StyleReferenceScope {
    excluded: bool,
    alternate: Option<(bool, bool, bool)>, // saw choice, selected branch, saw fallback
}

fn document_choice_supported(
    reader: &NsReader<&[u8]>,
    element: &BytesStart<'_>,
) -> std::result::Result<bool, String> {
    let mut requires = None;
    for attribute in element.attributes() {
        let attribute = attribute.map_err(|e| e.to_string())?;
        let (namespace, local) = reader.resolver().resolve_attribute(attribute.key);
        if matches!(namespace, ResolveResult::Unbound) && local.as_ref() == b"Requires" {
            if requires.is_some() {
                return Err("MC Choice has duplicate Requires".into());
            }
            requires = Some(
                attribute
                    .decoded_and_normalized_value(XmlVersion::Implicit1_0, reader.decoder())
                    .map_err(|e| e.to_string())?
                    .into_owned(),
            );
        }
    }
    Ok(requires.is_some_and(|requires| {
        let mut prefixes = requires.split_ascii_whitespace();
        prefixes.clone().next().is_some()
            && prefixes
                .all(|prefix| crate::embedded::must_understand_prefix_is_valid(reader, prefix))
    }))
}

pub(super) fn document_style_references(
    xml: &[u8],
) -> std::result::Result<Vec<(&'static str, String)>, String> {
    let mut reader = NsReader::from_reader(xml);
    let mut open: Vec<StyleReferenceScope> = Vec::new();
    let mut roots = 0usize;
    let mut references = Vec::new();
    let mut buffer = Vec::new();
    loop {
        let (namespace, event) = match reader.read_resolved_event_into(&mut buffer) {
            Ok(read) => read,
            Err(error) => return Err(format!("{error} at byte {}", reader.error_position())),
        };
        let is_word =
            matches!(namespace, ResolveResult::Bound(Namespace(uri)) if uri == W_NS.as_bytes());
        let is_compatibility =
            matches!(namespace, ResolveResult::Bound(Namespace(uri)) if uri == MC_NS.as_bytes());
        match event {
            Event::Start(ref element) | Event::Empty(ref element) => {
                if open.is_empty() {
                    roots += 1;
                    if roots > 1 {
                        return Err("the part has more than one root element".into());
                    }
                }
                let local = element.local_name();
                let mut excluded = open.last().is_some_and(|scope| scope.excluded)
                    || (is_word && local.as_ref().ends_with(b"PrChange"));
                if let Some(state) = open.last_mut().and_then(|scope| scope.alternate.as_mut()) {
                    if is_compatibility && local.as_ref() == b"Choice" {
                        if state.2 {
                            return Err("MC Choice follows Fallback".into());
                        }
                        state.0 = true;
                        let selected = !state.1 && document_choice_supported(&reader, element)?;
                        state.1 |= selected;
                        excluded |= !selected;
                    } else if is_compatibility && local.as_ref() == b"Fallback" {
                        if !state.0 || state.2 {
                            return Err(
                                "MC Fallback has no preceding Choice or is duplicated".into()
                            );
                        }
                        state.2 = true;
                        excluded |= state.1;
                        state.1 = true;
                    } else {
                        // A foreign lookalike is opaque, never an admitted branch.
                        excluded = true;
                    }
                } else if is_compatibility && matches!(local.as_ref(), b"Choice" | b"Fallback") {
                    excluded = true;
                }
                let kind = match local.as_ref() {
                    b"pStyle" => Some("paragraph"),
                    b"rStyle" => Some("character"),
                    b"tblStyle" => Some("table"),
                    _ => None,
                };
                if let Some(kind) = kind.filter(|_| is_word && !excluded)
                    && let Some(style_id) = document_word_value(&reader, element)?
                    && !style_id.is_empty()
                {
                    references.push((kind, style_id));
                }
                if matches!(event, Event::Start(_)) {
                    open.push(StyleReferenceScope {
                        excluded,
                        alternate: (is_compatibility && local.as_ref() == b"AlternateContent")
                            .then_some((false, false, false)),
                    });
                }
            }
            Event::End(_) => {
                open.pop();
            }
            Event::Text(text) if open.is_empty() && !text.iter().all(u8::is_ascii_whitespace) => {
                return Err("the part has text outside its root element".into());
            }
            Event::CData(_) if open.is_empty() => {
                return Err("the part has CDATA outside its root element".into());
            }
            Event::GeneralRef(_) if open.is_empty() => {
                return Err("the part has text outside its root element".into());
            }
            Event::Eof if roots == 0 => return Err("the part has no root element".into()),
            Event::Eof if !open.is_empty() => {
                return Err(format!(
                    "the part ends inside {} unclosed element(s)",
                    open.len()
                ));
            }
            Event::Eof => return Ok(references),
            _ => {}
        }
        buffer.clear();
    }
}

/// Return the `w:val` attribute of a WordprocessingML element.
fn document_word_value(
    reader: &NsReader<&[u8]>,
    element: &BytesStart<'_>,
) -> std::result::Result<Option<String>, String> {
    for attribute in element.attributes() {
        let attribute = attribute.map_err(|error| error.to_string())?;
        let (namespace, local_name) = reader.resolver().resolve_attribute(attribute.key);
        if matches!(namespace, ResolveResult::Bound(Namespace(uri)) if uri == W_NS.as_bytes())
            && local_name.as_ref() == b"val"
        {
            let value = attribute
                .decoded_and_normalized_value(XmlVersion::Implicit1_0, reader.decoder())
                .map_err(|error| error.to_string())?;
            return Ok(Some(value.into_owned()));
        }
    }
    Ok(None)
}

// Finite validator-only tables, matching the transitional body/p/r child
// inventories. These do not become parser admission or a full schema engine.
const BODY_CHILDREN: &[&str] = &["altChunk", "customXml", "sdt", "p", "tbl", "sectPr"];
const PARAGRAPH_CHILDREN: &[&str] = &[
    "pPr",
    "r",
    "bdo",
    "dir",
    "fldSimple",
    "hyperlink",
    "smartTag",
    "customXml",
    "sdt",
    "subDoc",
    "contentPart",
];
const RANGE_CHILDREN: &[&str] = &[
    "bookmarkStart",
    "bookmarkEnd",
    "commentRangeStart",
    "commentRangeEnd",
    "customXmlDelRangeStart",
    "customXmlDelRangeEnd",
    "customXmlInsRangeStart",
    "customXmlInsRangeEnd",
    "customXmlMoveFromRangeStart",
    "customXmlMoveFromRangeEnd",
    "customXmlMoveToRangeStart",
    "customXmlMoveToRangeEnd",
    "moveFromRangeStart",
    "moveFromRangeEnd",
    "moveToRangeStart",
    "moveToRangeEnd",
    "ins",
    "del",
    "moveFrom",
    "moveTo",
    "permStart",
    "permEnd",
    "proofErr",
];
const RUN_CHILDREN: &[&str] = &[
    "rPr",
    "br",
    "t",
    "delText",
    "instrText",
    "delInstrText",
    "noBreakHyphen",
    "softHyphen",
    "dayShort",
    "monthShort",
    "yearShort",
    "dayLong",
    "monthLong",
    "yearLong",
    "annotationRef",
    "footnoteRef",
    "endnoteRef",
    "separator",
    "continuationSeparator",
    "sym",
    "pgNum",
    "cr",
    "tab",
    "object",
    "pict",
    "fldChar",
    "ruby",
    "footnoteReference",
    "endnoteReference",
    "commentReference",
    "drawing",
    "ptab",
    "lastRenderedPageBreak",
    "contentPart",
];
const PARAGRAPH_JC: &[&str] = &[
    "start",
    "center",
    "end",
    "both",
    "mediumKashida",
    "distribute",
    "numTab",
    "highKashida",
    "lowKashida",
    "thaiDistribute",
    "left",
    "right",
];
const TABLE_JC: &[&str] = &["start", "center", "end", "left", "right"];
const ELEMENT_ONLY: &[&str] = &[
    "body",
    "p",
    "r",
    "pPr",
    "rPr",
    "tbl",
    "tblPr",
    "tblGrid",
    "tr",
    "trPr",
    "tc",
    "tcPr",
    "sectPr",
    "sdt",
    "sdtPr",
    "sdtContent",
    "hyperlink",
    "fldSimple",
    "smartTag",
    "customXml",
    "ins",
    "del",
    "moveFrom",
    "moveTo",
    "dir",
    "bdo",
];
const MAX_POSITIVE_COORDINATE: i64 = 27_273_042_316_900;
const MAX_STORY_FINDINGS: usize = 10;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SchemaNamespace {
    Word,
    Math,
    Drawing,
    WordDrawing,
    KnownContainer,
    Foreign,
}

/// An element's name as a finding's path names it: the usual prefix of its
/// namespace, whatever prefix the part writes, else `{uri}local` (no prefix
/// when the element is in no namespace).
fn path_name(uri: Option<&[u8]>, local: &str) -> String {
    const PREFIXES: [(&str, &str); 16] = [
        (W_NS, "w"),
        (M_NS, "m"),
        (
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
            "r",
        ),
        (
            "http://schemas.openxmlformats.org/markup-compatibility/2006",
            "mc",
        ),
        (drawing_ns::A, "a"),
        (
            "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
            "wp",
        ),
        (
            "http://schemas.openxmlformats.org/drawingml/2006/picture",
            "pic",
        ),
        (
            "http://schemas.microsoft.com/office/word/2010/wordml",
            "w14",
        ),
        (
            "http://schemas.microsoft.com/office/word/2012/wordml",
            "w15",
        ),
        (
            "http://schemas.microsoft.com/office/word/2010/wordprocessingShape",
            "wps",
        ),
        (
            "http://schemas.microsoft.com/office/word/2010/wordprocessingGroup",
            "wpg",
        ),
        (
            "http://schemas.microsoft.com/office/word/2010/wordprocessingCanvas",
            "wpc",
        ),
        ("urn:schemas-microsoft-com:vml", "v"),
        ("urn:schemas-microsoft-com:office:office", "o"),
        ("urn:schemas-microsoft-com:office:word", "w10"),
        (
            "http://schemas.openxmlformats.org/drawingml/2006/chart",
            "c",
        ),
    ];
    let Some(uri) = uri else {
        return local.to_owned();
    };
    match PREFIXES
        .iter()
        .find(|(namespace, _)| namespace.as_bytes() == uri)
    {
        Some((_, prefix)) => format!("{prefix}:{local}"),
        None => format!("{{{}}}{local}", String::from_utf8_lossy(uri)),
    }
}

impl SchemaNamespace {
    fn resolved(namespace: &ResolveResult<'_>) -> Self {
        match namespace {
            ResolveResult::Bound(Namespace(uri)) if *uri == W_NS.as_bytes() => Self::Word,
            ResolveResult::Bound(Namespace(uri)) if *uri == M_NS.as_bytes() => Self::Math,
            ResolveResult::Bound(Namespace(uri)) if *uri == drawing_ns::A.as_bytes() => {
                Self::Drawing
            }
            ResolveResult::Bound(Namespace(uri)) if *uri == drawing_ns::WP.as_bytes() => {
                Self::WordDrawing
            }
            ResolveResult::Bound(Namespace(uri))
                if [
                    MC_NS.as_bytes(),
                    drawing_ns::PIC.as_bytes(),
                    b"http://schemas.microsoft.com/office/word/2010/wordprocessingShape",
                    b"http://schemas.microsoft.com/office/word/2010/wordprocessingGroup",
                    b"urn:schemas-microsoft-com:vml",
                    b"urn:schemas-microsoft-com:office:office",
                ]
                .contains(uri) =>
            {
                Self::KnownContainer
            }
            _ => Self::Foreign,
        }
    }
}

struct StoryScanFrame {
    namespace: SchemaNamespace,
    local: String,
    opaque: bool,
    deleted: bool,
    children: usize,
    section_seen: bool,
    radical_degree: bool,
    radical_expression: bool,
    /// Where the element starts in the part (its `<`), its name as a path
    /// names it ([`path_name`]), and its position among its parent's
    /// elements, from 1.
    start: usize,
    name: String,
    position: usize,
    /// How many elements it holds so far, of every namespace.
    elements: usize,
    /// The local name of its last checked WordprocessingML child.
    last_child: Option<String>,
    /// Whether it holds its `w:pPr` (a `w:p`) or `w:rPr` (a `w:r`) already,
    /// and the bytes of the first one once it is closed.
    properties_seen: bool,
    first_properties: Option<std::ops::Range<usize>>,
    /// A copy of the properties already differs from the first one.
    properties_differ: bool,
    /// Whether it is the `w:pPr` of a `w:p` or the `w:rPr` of a `w:r`, and
    /// whether an earlier one was written.
    properties: Option<bool>,
    /// Whether it is a `w:br` written directly in a `w:p`.
    stray_break: bool,
}

/// An element a rewrite of `validate --fix` owns: its bytes in the part and
/// its path.
pub(super) struct PlacedElement {
    pub(super) range: std::ops::Range<usize>,
    pub(super) path: String,
}

/// What `validate --fix` can rewrite in a story part, every instance, not
/// only the first findings: each `w:br` written directly in a `w:p`, and
/// each repeated `w:pPr` or `w:rPr` that is a byte-identical copy of the
/// first one of its parent.
#[derive(Default)]
pub(super) struct StoryRewrites {
    pub(super) stray_breaks: Vec<PlacedElement>,
    pub(super) identical_copies: Vec<PlacedElement>,
}

struct StoryScanContext<'a> {
    part: &'a str,
    xml: &'a [u8],
    relationships: HashSet<&'a str>,
    notes: &'a [HashSet<i32>; 2],
    findings: Vec<ValidationFinding>,
    suppressed: usize,
    suppressed_error: bool,
    bookmarks: BTreeMap<i32, usize>,
    /// Each bookmark start's name and paragraph, by id, and each end's
    /// paragraph; a paragraph counts from 0 in the part.
    bookmark_starts: BTreeMap<i32, (String, usize)>,
    bookmark_ends: BTreeMap<i32, usize>,
    paragraphs: usize,
    rewrites: StoryRewrites,
}

impl StoryScanContext<'_> {
    /// The path of an element under the open elements `open`: each name
    /// with its position.
    fn path(&self, open: &[StoryScanFrame], last: Option<(&str, usize)>) -> String {
        let mut path = String::new();
        for (name, position) in open
            .iter()
            .map(|frame| (frame.name.as_str(), frame.position))
            .chain(last)
        {
            path.push_str(&format!("/{name}[{position}]"));
        }
        path
    }

    fn finding(
        &mut self,
        severity: ValidationSeverity,
        kind: &'static str,
        message: String,
        path: impl FnOnce(&Self) -> Option<String>,
    ) {
        if self.findings.len() < MAX_STORY_FINDINGS {
            let mut finding =
                ValidationFinding::new(severity, kind, format!("part {}: {message}", self.part))
                    .in_part(self.part);
            finding.path = path(self);
            self.findings.push(finding);
        } else {
            self.suppressed += 1;
            self.suppressed_error |= severity == ValidationSeverity::Error;
        }
    }

    /// The faults of `local` as the next child of `parent`: its kind and
    /// message each.
    fn child(
        parent: &mut StoryScanFrame,
        namespace: SchemaNamespace,
        local: &str,
    ) -> Vec<(&'static str, String)> {
        let mut faults = Vec::new();
        if parent.opaque || namespace == SchemaNamespace::Foreign {
            return faults;
        }
        if parent.namespace == SchemaNamespace::Word && namespace == SchemaNamespace::Word {
            let allowed = match parent.local.as_str() {
                "body" => Some(BODY_CHILDREN),
                "p" => Some(PARAGRAPH_CHILDREN),
                "r" => Some(RUN_CHILDREN),
                _ => None,
            };
            let range =
                matches!(parent.local.as_str(), "body" | "p") && RANGE_CHILDREN.contains(&local);
            if allowed.is_some_and(|allowed| !allowed.contains(&local) && !range) {
                faults.push((
                    "invalid_xml_child",
                    format!("w:{local} is not allowed in w:{}", parent.local),
                ));
            }
            if (parent.local == "p" && local == "pPr") || (parent.local == "r" && local == "rPr") {
                if parent.properties_seen {
                    faults.push((
                        "repeated_xml_child",
                        format!(
                            "w:{local} is written more than once in its w:{}, where the schema allows one",
                            parent.local
                        ),
                    ));
                } else if parent.children != 0 {
                    faults.push((
                        "misplaced_xml_child",
                        format!(
                            "w:{local} comes after w:{} in w:{}, where the schema puts it first",
                            parent.last_child.as_deref().unwrap_or("?"),
                            parent.local
                        ),
                    ));
                }
                parent.properties_seen = true;
            }
            if parent.local == "body" {
                if parent.section_seen {
                    faults.push((
                        "misplaced_xml_child",
                        format!("w:{local} follows w:sectPr, the last child of w:body"),
                    ));
                }
                parent.section_seen |= local == "sectPr";
            }
            parent.last_child = Some(local.to_owned());
        }
        if parent.namespace == SchemaNamespace::Math
            && parent.local == "rad"
            && namespace == SchemaNamespace::Math
        {
            parent.radical_degree |= local == "deg";
            parent.radical_expression |= local == "e";
        }
        parent.children += 1;
        faults
    }

    /// Closes `frame`, which ends at `end` in the part; `open` holds the
    /// elements around it.
    fn close(&mut self, open: &mut [StoryScanFrame], frame: StoryScanFrame, end: usize) {
        let here = Some((frame.name.as_str(), frame.position));
        if frame.stray_break {
            self.rewrites.stray_breaks.push(PlacedElement {
                range: frame.start..end,
                path: self.path(open, here),
            });
        }
        if let (Some(repeat), Some(parent)) = (frame.properties, open.last_mut()) {
            let range = frame.start..end;
            if !repeat {
                parent.first_properties.get_or_insert(range);
            } else if !parent.properties_differ
                && parent
                    .first_properties
                    .clone()
                    .is_some_and(|first| self.xml.get(first) == self.xml.get(range.clone()))
            {
                self.rewrites.identical_copies.push(PlacedElement {
                    range,
                    path: self.path(open, here),
                });
            } else {
                // Word merges the copies, a later one winning where they
                // differ: once one differs, a copy identical to the first
                // can be what decides (A, B, A), so none goes.
                parent.properties_differ = true;
            }
        }
        if !frame.opaque && frame.namespace == SchemaNamespace::Math && frame.local == "rad" {
            for (seen, child) in [
                (frame.radical_degree, "deg"),
                (frame.radical_expression, "e"),
            ] {
                if !seen {
                    self.finding(
                        ValidationSeverity::Error,
                        "missing_xml_child",
                        format!("m:rad is missing required child m:{child}"),
                        |context| Some(context.path(open, here)),
                    );
                }
            }
        }
    }

    /// Reads `element`, which starts at `start` in the part, and ends at
    /// `end` when it is empty.
    fn element(
        &mut self,
        reader: &NsReader<&[u8]>,
        element: &BytesStart<'_>,
        (namespace, uri): (SchemaNamespace, Option<&[u8]>),
        open: &mut Vec<StoryScanFrame>,
        (start, end): (usize, Option<usize>),
    ) -> std::result::Result<(), String> {
        let local = std::str::from_utf8(element.local_name().as_ref())
            .map_err(|error| error.to_string())?
            .to_owned();
        let name = path_name(uri, &local);
        let opaque =
            open.last().is_some_and(|frame| frame.opaque) || namespace == SchemaNamespace::Foreign;
        let deleted = open.last().is_some_and(|frame| frame.deleted)
            || (!opaque && namespace == SchemaNamespace::Word && local == "del");
        let position = open.last().map_or(1, |parent| parent.elements + 1);
        let here = Some((name.as_str(), position));
        let (mut stray_break, mut properties) = (false, None);
        if let Some(parent) = open.last_mut() {
            parent.elements += 1;
            let in_word = !parent.opaque
                && parent.namespace == SchemaNamespace::Word
                && namespace == SchemaNamespace::Word;
            stray_break = in_word && parent.local == "p" && local == "br";
            properties = (in_word
                && matches!(
                    (parent.local.as_str(), local.as_str()),
                    ("p", "pPr") | ("r", "rPr")
                ))
            .then_some(parent.properties_seen);
            for (kind, message) in Self::child(parent, namespace, &local) {
                self.finding(ValidationSeverity::Error, kind, message, |context| {
                    Some(context.path(open, here))
                });
            }
        }
        let mut attributes = BTreeMap::new();
        for attribute in element.attributes() {
            let attribute = attribute.map_err(|error| error.to_string())?;
            let (attribute_namespace, name) = reader.resolver().resolve_attribute(attribute.key);
            let value = attribute
                .decoded_and_normalized_value(XmlVersion::Implicit1_0, reader.decoder())
                .map_err(|error| error.to_string())?;
            if matches!(&attribute_namespace, ResolveResult::Bound(Namespace(uri)) if *uri == b"http://schemas.openxmlformats.org/officeDocument/2006/relationships")
                && !self.relationships.contains(value.as_ref())
            {
                self.finding(
                    ValidationSeverity::Error,
                    "dangling_relationship_id",
                    format!(
                        "{}:{} references dangling relationship id {value}",
                        local,
                        String::from_utf8_lossy(name.as_ref())
                    ),
                    |context| Some(context.path(open, here)),
                );
            }
            if word_element(&attribute_namespace) {
                attributes.insert(name.as_ref().to_vec(), value.into_owned());
            } else if !opaque
                && matches!(
                    namespace,
                    SchemaNamespace::Drawing | SchemaNamespace::WordDrawing
                )
                && matches!(local.as_str(), "ext" | "extent")
                && matches!(attribute_namespace, ResolveResult::Unbound)
                && matches!(name.as_ref(), b"cx" | b"cy")
                && value
                    .parse::<i64>()
                    .ok()
                    .is_none_or(|value| !(0..=MAX_POSITIVE_COORDINATE).contains(&value))
            {
                self.finding(
                    ValidationSeverity::Error,
                    "invalid_value",
                    format!(
                        "{local}/@{}={value:?} is not ST_PositiveCoordinate",
                        String::from_utf8_lossy(name.as_ref())
                    ),
                    |context| Some(context.path(open, here)),
                );
            }
        }
        if !opaque && namespace == SchemaNamespace::Word {
            let mut faults = Vec::new();
            if matches!(local.as_str(), "ins" | "del" | "moveFrom" | "moveTo") {
                for name in [b"id".as_slice(), b"author".as_slice()] {
                    if !attributes.contains_key(name) {
                        faults.push((
                            "missing_attribute",
                            format!(
                                "w:{local} is missing required w:{}",
                                String::from_utf8_lossy(name)
                            ),
                        ));
                    }
                }
            }
            if let Some(value) = attributes.get(b"val".as_slice()) {
                if local == "jc" {
                    let table = open.last().is_some_and(|frame| {
                        frame.namespace == SchemaNamespace::Word
                            && matches!(frame.local.as_str(), "tblPr" | "tblPrEx")
                    });
                    let allowed = if table { TABLE_JC } else { PARAGRAPH_JC };
                    if !allowed.contains(&value.as_str()) {
                        faults.push((
                            "invalid_value",
                            format!(
                                "w:jc w:val={value:?} is not an {} value",
                                if table { "ST_JcTable" } else { "ST_Jc" }
                            ),
                        ));
                    }
                } else if local == "color"
                    && value != "auto"
                    && !(value.len() == 6 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
                {
                    faults.push((
                        "invalid_value",
                        format!("w:color w:val={value:?} is not ST_HexColor"),
                    ));
                }
            }
            if matches!(local.as_str(), "footnoteReference" | "endnoteReference") {
                let family = usize::from(local == "endnoteReference");
                let value = attributes.get(b"id".as_slice());
                if value
                    .and_then(|value| value.parse::<i32>().ok())
                    .is_none_or(|id| !self.notes[family].contains(&id))
                {
                    faults.push((
                        "missing_note",
                        format!(
                            "w:{local} references missing {} id {}",
                            if family == 0 { "footnote" } else { "endnote" },
                            value.map_or("(absent)", String::as_str)
                        ),
                    ));
                }
            }
            if deleted && matches!(local.as_str(), "t" | "instrText") {
                faults.push((
                    "deleted_text",
                    format!(
                        "w:{local} inside w:del must use w:{}",
                        if local == "t" {
                            "delText"
                        } else {
                            "delInstrText"
                        }
                    ),
                ));
            }
            for (kind, message) in faults {
                self.finding(ValidationSeverity::Error, kind, message, |context| {
                    Some(context.path(open, here))
                });
            }
            if local == "p" {
                self.paragraphs += 1;
            }
            let paragraph = self.paragraphs.saturating_sub(1);
            if matches!(local.as_str(), "bookmarkStart" | "bookmarkEnd")
                && let Some(id) = attributes
                    .get(b"id".as_slice())
                    .and_then(|value| value.parse::<i32>().ok())
            {
                if local == "bookmarkStart" {
                    *self.bookmarks.entry(id).or_default() += 1;
                    self.bookmark_starts.entry(id).or_insert_with(|| {
                        (
                            attributes
                                .get(b"name".as_slice())
                                .cloned()
                                .unwrap_or_default(),
                            paragraph,
                        )
                    });
                } else {
                    self.bookmark_ends.entry(id).or_insert(paragraph);
                }
            }
        }
        let frame = StoryScanFrame {
            namespace,
            local,
            opaque,
            deleted,
            children: 0,
            section_seen: false,
            radical_degree: false,
            radical_expression: false,
            start,
            name,
            position,
            elements: 0,
            last_child: None,
            properties_seen: false,
            first_properties: None,
            properties_differ: false,
            properties,
            stray_break,
        };
        match end {
            Some(end) => self.close(open, frame, end),
            None => open.push(frame),
        }
        Ok(())
    }

    fn text(&mut self, open: &[StoryScanFrame], whitespace: bool) {
        if !whitespace
            && let Some(frame) = open.last()
            && !frame.opaque
            && frame.namespace == SchemaNamespace::Word
            && ELEMENT_ONLY.contains(&frame.local.as_str())
        {
            let message = format!("text directly inside w:{} is not allowed", frame.local);
            self.finding(
                ValidationSeverity::Error,
                "misplaced_text",
                message,
                |context| Some(context.path(open, None)),
            );
        }
    }
}

/// The findings of the scan of one story part, and what `validate --fix`
/// can rewrite in it.
pub(super) fn document_story_scan(
    package: &OpcPackage,
    part: &str,
    xml: &[u8],
    notes: &[HashSet<i32>; 2],
) -> (Vec<ValidationFinding>, StoryRewrites) {
    let mut context = StoryScanContext {
        part,
        xml,
        relationships: package
            .get_part_rels(part)
            .into_iter()
            .flat_map(|relationships| &relationships.items)
            .map(|relationship| relationship.id.as_str())
            .collect(),
        notes,
        findings: Vec::new(),
        suppressed: 0,
        suppressed_error: false,
        bookmarks: BTreeMap::new(),
        bookmark_starts: BTreeMap::new(),
        bookmark_ends: BTreeMap::new(),
        paragraphs: 0,
        rewrites: StoryRewrites::default(),
    };
    let mut reader = NsReader::from_reader(xml);
    let mut open = Vec::new();
    let mut buffer = Vec::new();
    loop {
        let start = usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX);
        let Ok((resolved, event)) = reader.read_resolved_event_into(&mut buffer) else {
            break;
        };
        let namespace = SchemaNamespace::resolved(&resolved);
        let uri = match resolved {
            ResolveResult::Bound(Namespace(uri)) => Some(uri.to_vec()),
            _ => None,
        };
        let end = usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX);
        match event {
            Event::Start(ref element) | Event::Empty(ref element) => {
                let empty = matches!(event, Event::Empty(_)).then_some(end);
                if context
                    .element(
                        &reader,
                        element,
                        (namespace, uri.as_deref()),
                        &mut open,
                        (start, empty),
                    )
                    .is_err()
                {
                    break;
                }
            }
            Event::End(_) => {
                if let Some(frame) = open.pop() {
                    context.close(&mut open, frame, end);
                }
            }
            Event::Text(text) => context.text(&open, text.iter().all(u8::is_ascii_whitespace)),
            Event::CData(text) => context.text(&open, text.iter().all(u8::is_ascii_whitespace)),
            Event::GeneralRef(reference) => context.text(
                &open,
                reference
                    .resolve_char_ref()
                    .ok()
                    .flatten()
                    .is_some_and(xml_1_0_whitespace),
            ),
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    // A bookmark start with no end, or an end with no start: no range, and
    // what a tool that moves bookmarks (a table of contents rebuild) cannot place.
    let starts = std::mem::take(&mut context.bookmark_starts);
    let ends = std::mem::take(&mut context.bookmark_ends);
    // LibreOffice writes a form field's bookmark as a start with no end
    // followed by one of the same name that has one; the name is carried by a
    // range, so that start is no stray.
    let ended_names = starts
        .iter()
        .filter(|(id, _)| ends.contains_key(id))
        .map(|(_, (name, _))| name.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    let no_path = |_: &StoryScanContext<'_>| None;
    for (id, (name, paragraph)) in &starts {
        if !ends.contains_key(id) && !ended_names.contains(name.as_str()) {
            context.finding(
                ValidationSeverity::Warning,
                "unpaired_bookmark",
                format!("bookmark start {name:?} (id {id}) in paragraph {paragraph} has no end"),
                no_path,
            );
        }
    }
    for (id, paragraph) in &ends {
        if !starts.contains_key(id) {
            context.finding(
                ValidationSeverity::Warning,
                "unpaired_bookmark",
                format!("bookmark end with id {id} in paragraph {paragraph} has no start"),
                no_path,
            );
        }
    }
    let bookmarks = std::mem::take(&mut context.bookmarks);
    for (id, count) in bookmarks {
        if count > 1 {
            context.finding(
                ValidationSeverity::Warning,
                "duplicate_bookmark_id",
                format!("bookmark id {id} is used by {count} bookmarks"),
                no_path,
            );
        }
    }
    if context.suppressed != 0 {
        context.findings.push(
            ValidationFinding::new(
                if context.suppressed_error {
                    ValidationSeverity::Error
                } else {
                    ValidationSeverity::Warning
                },
                "omitted_findings",
                format!(
                    "part {part}: {} additional subset finding(s) omitted",
                    context.suppressed
                ),
            )
            .in_part(part),
        );
    }
    (context.findings, context.rewrites)
}

fn document_note_ids(package: &OpcPackage, relationship_type: &str, local: &[u8]) -> HashSet<i32> {
    let mut ids = HashSet::new();
    let Some(main) = package.main_document_part() else {
        return ids;
    };
    let Some(relationship) = package.get_part_rels(&main).and_then(|relationships| {
        relationships.items.iter().find(|relationship| {
            relationship.rel_type == relationship_type && relationship_is_internal(relationship)
        })
    }) else {
        return ids;
    };
    let part = OpcPackage::resolve_rel_target(&main, &relationship.target);
    let Some(xml) = package.get_part(&part) else {
        return ids;
    };
    let mut reader = NsReader::from_reader(xml);
    let mut depth = 0usize;
    let mut qualified_root = false;
    let mut buffer = Vec::new();
    while let Ok((namespace, event)) = reader.read_resolved_event_into(&mut buffer) {
        match event {
            Event::Start(ref element) | Event::Empty(ref element) => {
                if depth == 0 {
                    qualified_root = word_element(&namespace)
                        && element.local_name().as_ref()
                            == if local == b"footnote" {
                                &b"footnotes"[..]
                            } else {
                                &b"endnotes"[..]
                            };
                }
                if qualified_root
                    && depth == 1
                    && word_element(&namespace)
                    && element.local_name().as_ref() == local
                    && editable_note_owner(&reader, element).unwrap_or(false)
                {
                    for attribute in element.attributes().flatten() {
                        let (namespace, name) = reader.resolver().resolve_attribute(attribute.key);
                        if word_element(&namespace)
                            && name.as_ref() == b"id"
                            && let Ok(value) = attribute.decoded_and_normalized_value(
                                XmlVersion::Implicit1_0,
                                reader.decoder(),
                            )
                            && let Ok(id) = value.parse::<i32>()
                        {
                            ids.insert(id);
                        }
                    }
                }
                if matches!(event, Event::Start(_)) {
                    depth += 1;
                }
            }
            Event::End(_) => depth = depth.saturating_sub(1),
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    ids
}

fn document_xml_lexical_fault(xml: &[u8]) -> Option<String> {
    // Match the existing OPC UTF-8/BOM and UTF-16 signature frontier without
    // replacing or rewriting the stored part. Other encodings stay unproved.
    let utf16 = if let Some(body) = xml.strip_prefix(&[0xff, 0xfe]) {
        Some((body, true))
    } else if let Some(body) = xml.strip_prefix(&[0xfe, 0xff]) {
        Some((body, false))
    } else if xml.len() >= 4 && xml[1] == 0 && xml[3] == 0 {
        Some((xml, true))
    } else if xml.len() >= 4 && xml[0] == 0 && xml[2] == 0 {
        Some((xml, false))
    } else {
        None
    };
    let decoded;
    let xml = if let Some((body, little_endian)) = utf16 {
        if !body.len().is_multiple_of(2) {
            return Some("odd UTF-16 byte length".into());
        }
        let units = body
            .chunks_exact(2)
            .map(|pair| {
                if little_endian {
                    u16::from_le_bytes([pair[0], pair[1]])
                } else {
                    u16::from_be_bytes([pair[0], pair[1]])
                }
            })
            .collect::<Vec<_>>();
        decoded = match String::from_utf16(&units) {
            Ok(decoded) => decoded,
            Err(error) => return Some(error.to_string()),
        };
        decoded.as_bytes()
    } else {
        xml.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(xml)
    };
    if let Err(error) = oxoffice_core::xml::validate_strict_xml_1_0(xml) {
        return Some(format!("{error:?}"));
    }
    let mut reader = oxoffice_core::xml_reader::Reader::from_reader(xml);
    let mut depth = 0usize;
    let mut roots = 0usize;
    let mut doctype = false;
    loop {
        let before = reader.buffer_position();
        match reader.read_event() {
            Ok(Event::Decl(_)) if before != 0 => {
                return Some("XML declaration is not first".into());
            }
            Ok(Event::DocType(_)) => {
                if doctype || roots != 0 || depth != 0 {
                    return Some("document type is not in the prolog".into());
                }
                doctype = true;
            }
            Ok(Event::Start(_)) => {
                if depth == 0 {
                    roots += 1;
                }
                depth += 1;
            }
            Ok(Event::Empty(_)) if depth == 0 => roots += 1,
            Ok(Event::End(_)) => depth = depth.saturating_sub(1),
            Ok(Event::Text(text)) if depth == 0 && !text.iter().all(u8::is_ascii_whitespace) => {
                return Some("text outside root element".into());
            }
            Ok(Event::CData(_) | Event::GeneralRef(_)) if depth == 0 => {
                return Some("text outside root element".into());
            }
            Ok(Event::Eof) => {
                return if roots == 1 && depth == 0 {
                    None
                } else {
                    Some("expected exactly one complete root element".into())
                };
            }
            Err(error) => return Some(error.to_string()),
            _ => {}
        }
    }
}

/// The footnote and the endnote ids that a note reference may name.
pub(super) fn document_notes(package: &OpcPackage) -> [HashSet<i32>; 2] {
    [
        document_note_ids(package, rel_types::FOOTNOTES, b"footnote"),
        document_note_ids(package, rel_types::ENDNOTES, b"endnote"),
    ]
}

/// The main document part and the internal parts it relates to, once each,
/// with whether one of its relationships gives the part a story role.
pub(super) fn main_document_related_parts(package: &OpcPackage) -> Vec<(String, bool)> {
    let Some(doc_part) = package.main_document_part() else {
        return Vec::new();
    };
    let mut parts = BTreeMap::from([(part_name_identity(&doc_part), (doc_part.clone(), true))]);
    for rel in package
        .get_part_rels(&doc_part)
        .iter()
        .flat_map(|rels| &rels.items)
    {
        if rel.target_mode.as_deref() == Some("External") {
            continue;
        }
        let target = oxoffice_opc::OpcPackage::resolve_rel_target(&doc_part, &rel.target);
        let story = STORY_TEXT_RELATIONSHIPS.contains(&rel.rel_type.as_str());
        parts
            .entry(part_name_identity(&target))
            .and_modify(|(_, has_story_role)| *has_story_role |= story)
            .or_insert((target, story));
    }
    parts.into_values().collect()
}

/// The stored bytes of `part_name` when its content type is XML.
pub(super) fn related_xml_part<'a>(package: &'a OpcPackage, part_name: &str) -> Option<&'a [u8]> {
    package
        .content_types
        .content_type_for(part_name)
        .is_some_and(|content_type| {
            content_type.ends_with("+xml") || content_type.ends_with("/xml")
        })
        .then(|| package.get_part(part_name))
        .flatten()
}

/// Whether `document_xml_lexical_fault` finds a fault in `xml`.
pub(super) fn malformed_xml(xml: &[u8]) -> bool {
    document_xml_lexical_fault(xml).is_some()
}

fn validate_document_read(
    read: std::result::Result<OpcPackage, oxoffice_opc::OpcError>,
) -> Result<ValidationReport> {
    match read {
        Ok(package) => validate_document_package(package),
        Err(oxoffice_opc::OpcError::InvalidXmlCharacter {
            part,
            code_point,
            line,
            column,
        }) => Ok(document_validation_report(
            vec![
                ValidationFinding::error(
                    "malformed_xml",
                    format!(
                        "part {part} is not well-formed XML: it holds U+{code_point:04X} at line {line}, column {column}, a character XML 1.0 forbids"
                    ),
                )
                .in_part(&part),
            ],
            Vec::new(),
        )),
        Err(error) => Err(error.into()),
    }
}

/// Validate serialized document bytes without changing a live document.
/// Non-package input and unexplained document-open failures remain errors.
pub fn validate_document_bytes(bytes: &[u8]) -> Result<ValidationReport> {
    validate_document_read(OpcPackage::from_reader(std::io::Cursor::new(bytes)))
}

/// Validate a document package at a path with the same findings as byte validation.
pub fn validate_document_file(path: impl AsRef<Path>) -> Result<ValidationReport> {
    validate_document_read(OpcPackage::open(path))
}

/// The errors, then the warnings.
fn document_validation_report(
    errors: Vec<ValidationFinding>,
    warnings: Vec<ValidationFinding>,
) -> ValidationReport {
    ValidationReport {
        findings: errors.into_iter().chain(warnings).collect(),
    }
}

impl Document {
    /// Validate an owned serialized snapshot, retaining this document's source and handles.
    pub fn validate(&self) -> Result<ValidationReport> {
        let mut snapshot = self.clone_for_staging();
        validate_document_bytes(&snapshot.to_bytes()?)
    }
}
fn validate_document_package(package: OpcPackage) -> Result<ValidationReport> {
    let mut errors: Vec<ValidationFinding> = Vec::new();
    let mut warnings: Vec<ValidationFinding> = Vec::new();

    // --- Structural errors ---

    // Every relationship must point at a part that is actually in the package.
    if let Some(doc_part) = package.main_document_part() {
        if package.get_part(&doc_part).is_none() {
            errors.push(
                ValidationFinding::error(
                    "missing_part",
                    format!("main document part {doc_part} is missing"),
                )
                .in_part(&doc_part),
            );
        }
        if let Some(rels) = package.get_part_rels(&doc_part) {
            for rel in &rels.items {
                // External targets live outside the package by definition.
                if rel.target_mode.as_deref() == Some("External") {
                    continue;
                }
                let target = oxoffice_opc::OpcPackage::resolve_rel_target(&doc_part, &rel.target);
                if package.get_part(&target).is_none() {
                    errors.push(
                        ValidationFinding::error(
                            "dangling_relationship",
                            format!("relationship {} points at missing part {target}", rel.id),
                        )
                        .in_part(&doc_part),
                    );
                    continue;
                }
                for kind in [HeaderFooterKind::Header, HeaderFooterKind::Footer] {
                    let content_type = package.content_types.content_type_for(&target);
                    if rel.rel_type == kind.relationship_type()
                        && content_type != Some(kind.content_type())
                    {
                        errors.push(
                            ValidationFinding::error(
                                "relationship_content_type",
                                format!(
                                    "{} relationship {} points at {target}, which is not a WordprocessingML {} part (content type {})",
                                    kind.part_stem(),
                                    rel.id,
                                    kind.part_stem(),
                                    content_type.unwrap_or("none"),
                                ),
                            )
                            .in_part(&doc_part),
                        );
                    }
                }
            }
        }
    } else {
        errors.push(ValidationFinding::error(
            "missing_main_document",
            "package declares no main document relationship".to_string(),
        ));
    }

    // Every part needs a declared content type; Word's trash is no part.
    for part_name in package.parts.keys() {
        if package.content_types.content_type_for(part_name).is_none()
            && !package.is_unreferenced_trash(part_name)
        {
            errors.push(
                ValidationFinding::error(
                    "undeclared_content_type",
                    format!("part {part_name} has no declared content type"),
                )
                .in_part(part_name),
            );
        }
    }

    // Markup Compatibility requires every prefix that `mc:Ignorable` or
    // `mc:MustUnderstand` lists to be declared, and a consumer may reject a
    // part that breaks the rule. A part that does not parse as XML is
    // outside this check.
    let mut xml_parts = package
        .parts
        .iter()
        .filter(|(part_name, _)| {
            package
                .content_types
                .content_type_for(part_name)
                .is_some_and(|content_type| content_type.ends_with("xml"))
        })
        .collect::<Vec<_>>();
    xml_parts.sort();
    for (part_name, xml) in xml_parts {
        let Ok(findings) = oxoffice_docx_oxml::namespace::undeclared_compatibility_prefixes(xml)
        else {
            continue;
        };
        for (attribute, prefix) in findings {
            errors.push(
                ValidationFinding::error(
                    "undeclared_compatibility_prefix",
                    format!(
                        "part {part_name} lists undeclared prefix `{prefix}` in mc:{attribute}"
                    ),
                )
                .in_part(part_name),
            );
        }
    }

    // Every XML part the main document relates to must be well formed. The
    // style ids that its story parts name are checked once the document opens.
    let mut style_references = Vec::new();
    let mut checked_xml = HashSet::new();
    let notes = document_notes(&package);
    {
        for (part_name, story) in main_document_related_parts(&package) {
            let Some(xml) = related_xml_part(&package, &part_name) else {
                continue;
            };
            if !checked_xml.insert(part_name_identity(&part_name)) {
                continue;
            }
            if let Some(detail) = document_xml_lexical_fault(xml) {
                errors.push(malformed_part(&part_name, &detail));
                continue;
            }
            if story {
                for finding in document_story_scan(&package, &part_name, xml, &notes).0 {
                    match finding.severity {
                        ValidationSeverity::Error => errors.push(finding),
                        ValidationSeverity::Warning => warnings.push(finding),
                    }
                }
                match document_style_references(xml) {
                    Err(detail) => errors.push(malformed_part(&part_name, &detail)),
                    Ok(references) => style_references.extend(
                        references
                            .into_iter()
                            .map(|(kind, style_id)| (kind, style_id, part_name.clone())),
                    ),
                }
            }
        }
    }

    let mut other_xml = package
        .parts
        .iter()
        .filter(|(part, _)| {
            !checked_xml.contains(&part_name_identity(part))
                && package
                    .content_types
                    .content_type_for(part)
                    .is_some_and(|content_type| content_type.to_ascii_lowercase().ends_with("xml"))
        })
        .collect::<Vec<_>>();
    other_xml.sort_by_key(|(part, _)| *part);
    for (part, xml) in other_xml {
        if let Some(detail) = document_xml_lexical_fault(xml) {
            errors.push(malformed_part(part, &detail));
        }
    }

    // A malformed part can keep the document from opening. The errors found
    // so far explain why, so they are reported together with the failure.
    let doc = match Document::from_package(package) {
        Ok(doc) => doc,
        Err(error) if !errors.is_empty() => {
            errors.push(ValidationFinding::error(
                "unopenable",
                format!("the document does not open: {error}"),
            ));
            return Ok(document_validation_report(errors, warnings));
        }
        Err(error) => return Err(error),
    };

    // Word falls back to the default style for a style id that no style
    // defines, so the style that the document names is silently lost.
    for (kind, style_id, part_name) in style_references {
        let issue = format!("{kind} style {style_id:?} used in {part_name} is not defined");
        if doc.style(&style_id).is_none() && !errors.iter().any(|found| found.message == issue) {
            errors.push(ValidationFinding::error("undefined_style", issue).in_part(&part_name));
        }
    }

    if let Err(error) = doc.validate_comment_ownership() {
        errors.push(ValidationFinding::error(
            "comment_ownership",
            format!("invalid comment ownership: {error}"),
        ));
    }

    // --- Advisory findings ---

    if doc.content_count() == 0 {
        warnings.push(ValidationFinding::warning(
            "empty_document",
            "Document has no content (no paragraphs or tables)".to_string(),
        ));
    }

    match doc.paragraph_visibility() {
        Ok(visibility) => {
            let empty_count = visibility.iter().filter(|visible| !**visible).count();
            if empty_count > 0 {
                warnings.push(ValidationFinding::warning(
                    "empty_paragraphs",
                    format!("{empty_count} empty paragraph(s) found"),
                ));
            }
        }
        Err(error) if !errors.is_empty() => warnings.push(ValidationFinding::warning(
            "unchecked",
            format!("Paragraph visibility could not be determined: {error}"),
        )),
        Err(error) => return Err(error),
    }

    let mut prev_level: Option<u32> = None;
    for (level, _) in doc.headings() {
        if let Some(prev) = prev_level
            && level > prev + 1
        {
            warnings.push(ValidationFinding::warning(
                "heading_level_gap",
                format!("Heading level gap: Heading{prev} -> Heading{level} (skipped level(s))"),
            ));
        }
        prev_level = Some(level);
    }

    if doc.title().is_none() {
        warnings.push(ValidationFinding::warning(
            "missing_title",
            "Missing document title".to_string(),
        ));
    }
    if doc.author().is_none() {
        warnings.push(ValidationFinding::warning(
            "missing_author",
            "Missing document author".to_string(),
        ));
    }

    for finding in doc.validate_sections().findings {
        match finding.severity {
            ValidationSeverity::Error => errors.push(finding),
            ValidationSeverity::Warning => warnings.push(finding),
        }
    }

    match dangling_numbering_warnings(&doc) {
        Ok(found) => warnings.extend(found),
        Err(error) => warnings.push(ValidationFinding::warning(
            "unchecked",
            format!("numbering references could not be checked: {error}"),
        )),
    }
    Ok(document_validation_report(errors, warnings))
}

/// One warning for each paragraph numbered by a numbering instance the
/// document does not define, or at a level its definition does not have.
/// Word opens such a file and shows the paragraph without a number. The
/// reference is resolved as `Document::validate_numbering_graph` resolves it:
/// direct numbering, then the paragraph style's. `doc` was just opened, so its
/// story parts are the bytes being validated. A part two relationships share
/// is read once, the glossary resolves against its own numbering and styles,
/// and the `mc:Fallback` copy of a text box is not read twice.
fn dangling_numbering_warnings(doc: &Document) -> Result<Vec<ValidationFinding>> {
    let glossary = doc.glossary_numbering()?;
    let mut warnings = Vec::new();
    let mut seen = HashSet::new();
    for part_name in doc.word_story_part_names() {
        if !seen.insert(part_name_identity(&part_name)) {
            continue;
        }
        let Some(xml) = doc
            .package
            .get_part(&part_name)
            .filter(|bytes| identifier_xml_is_well_formed(bytes))
            .filter(|_| !glossary.skipped.contains(&part_name))
        else {
            continue;
        };
        // A glossary resolves against its own numbering and styles.
        let (numbering, styles) = if glossary.part_names.contains(&part_name) {
            (glossary.numbering.as_ref(), &glossary.styles)
        } else {
            (doc.numbering.as_ref(), &*doc.styles)
        };
        for direct in xml_paragraph_numbering_properties(xml)? {
            let Some((num_id, level)) =
                super::numbering_types::effective_numbering_reference(styles, &direct)
            else {
                continue;
            };
            let Some((numbering, instance)) = numbering.and_then(|numbering| {
                numbering
                    .nums
                    .iter()
                    .find(|instance| instance.num_id == num_id)
                    .map(|instance| (numbering, instance))
            }) else {
                warnings.push(numbering_warning(
                    &part_name,
                    format!(
                        "a paragraph in {part_name} is numbered by numbering instance {num_id}, \
                     which the document does not define: Word shows it without a number"
                    ),
                ));
                continue;
            };
            match definition_levels(numbering, styles, instance.abstract_num_id) {
                None => warnings.push(numbering_warning(
                    &part_name,
                    format!(
                        "a paragraph in {part_name} is numbered by numbering instance {num_id}, \
                     whose definition {} the document does not define: Word shows it \
                     without a number",
                        instance.abstract_num_id
                    ),
                )),
                Some(levels) if !levels.iter().any(|candidate| candidate.ilvl == level) => {
                    warnings.push(numbering_warning(
                        &part_name,
                        format!(
                            "a paragraph in {part_name} is numbered at level {level} of numbering \
                         instance {num_id}, a level its definition does not have: Word shows \
                         it without a number"
                        ),
                    ));
                }
                Some(_) => {}
            }
        }
    }
    Ok(warnings)
}

fn numbering_warning(part: &str, message: String) -> ValidationFinding {
    ValidationFinding::warning("undefined_numbering", message).in_part(part)
}

fn malformed_part(part: &str, detail: &str) -> ValidationFinding {
    ValidationFinding::error(
        "malformed_xml",
        format!("part {part} is not well-formed XML: {detail}"),
    )
    .in_part(part)
}

/// The levels of numbering definition `abstract_num_id`. A definition without
/// levels that names a numbering style (`w:numStyleLink`), as Word writes a
/// list that uses a list style, takes the levels of the definition that
/// style's numbering instance uses. `None` when a definition, style or
/// instance on the way is missing.
fn definition_levels<'a>(
    numbering: &'a oxoffice_docx_oxml::numbering::CT_Numbering,
    styles: &oxoffice_docx_oxml::styles::CT_Styles,
    abstract_num_id: u32,
) -> Option<&'a [oxoffice_docx_oxml::numbering::CT_Lvl]> {
    let mut id = abstract_num_id;
    // A list style links once in Word; the bound stops a cycle of links.
    for _ in 0..8 {
        let definition = numbering
            .abstract_nums
            .iter()
            .find(|definition| definition.abstract_num_id == id)?;
        let link = definition
            .levels
            .is_empty()
            .then(|| num_style_link(&definition.extra_xml))
            .flatten();
        let Some(link) = link else {
            return Some(&definition.levels);
        };
        let num_id = styles
            .get_by_id(&link)
            .filter(|style| style.style_type == StyleType::Numbering)
            .and_then(|style| style.ppr.as_ref()?.num_id)?;
        id = numbering
            .nums
            .iter()
            .find(|instance| instance.num_id == num_id)?
            .abstract_num_id;
    }
    None
}

/// The style a definition's raw `w:numStyleLink` child names.
fn num_style_link(raw_children: &[(usize, Vec<u8>)]) -> Option<String> {
    raw_children.iter().find_map(|(_, raw)| {
        let mut reader = oxoffice_core::xml_reader::Reader::from_reader(raw.as_slice());
        let mut buffer = Vec::new();
        match reader.read_event_into(&mut buffer).ok()? {
            quick_xml::events::Event::Empty(element) | quick_xml::events::Event::Start(element)
                if element.local_name().as_ref() == b"numStyleLink" =>
            {
                element.attributes().flatten().find_map(|attribute| {
                    (attribute.key.local_name().as_ref() == b"val")
                        .then(|| {
                            attribute
                                .decoded_and_normalized_value(
                                    XmlVersion::Implicit1_0,
                                    reader.decoder(),
                                )
                                .ok()
                                .map(|value| value.into_owned())
                        })
                        .flatten()
                })
            }
            _ => None,
        }
    })
}
