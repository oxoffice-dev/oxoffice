//! Document properties of a package: the core, application and custom
//! properties parts, edited in place.
//!
//! Every edit keeps what the file holds as it is: a field the caller changes
//! is patched into the part it is in, a field it leaves alone keeps its
//! bytes, and an element or a part the model does not own stays verbatim. A
//! part the package lacks is made with its relationship and content type, and
//! only then. The facades of Word, PowerPoint and Excel call these functions
//! and keep to themselves what each does around them (staging, validation).

use oxoffice_core::app_properties::AppProperties;
use oxoffice_core::core_properties::CoreProperties;
use oxoffice_core::custom_properties::{CustomProperties, CustomProperty, CustomPropertyValue};
use oxoffice_core::xml_reader::NsReader;
use quick_xml::events::Event as XmlEvent;
use quick_xml::name::{Namespace as XmlNamespace, ResolveResult as XmlResolveResult};

use crate::content_types;
use crate::relationship::rel_types;
use crate::{OpcPackage, Relationship};

/// Why a property edit was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropertiesError {
    /// The edit cannot be made as asked; `operation` names what was edited
    /// (`core properties`, `application properties`, `custom properties`).
    Invalid {
        operation: &'static str,
        message: String,
    },
    /// A property relationship names a target outside the package.
    ExternalRelationship { relationship_id: String },
    /// A property relationship names a part the package lacks.
    MissingPart { part_name: String },
    /// The core properties part is to be made at a name another part holds.
    PartCollision { part_name: String },
}

impl std::fmt::Display for PropertiesError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid { operation, message } => write!(formatter, "{operation}: {message}"),
            Self::ExternalRelationship { relationship_id } => write!(
                formatter,
                "relationship {relationship_id} of the package names a target outside it"
            ),
            Self::MissingPart { part_name } => {
                write!(formatter, "package part is missing: {part_name}")
            }
            Self::PartCollision { part_name } => write!(
                formatter,
                "{part_name} holds a part no relationship names: it cannot take the core properties"
            ),
        }
    }
}

impl std::error::Error for PropertiesError {}

type Result<T> = std::result::Result<T, PropertiesError>;

fn invalid_shape_mutation(operation: &'static str, message: impl Into<String>) -> PropertiesError {
    PropertiesError::Invalid {
        operation,
        message: message.into(),
    }
}

fn required_part<'a>(package: &'a OpcPackage, part_name: &str) -> Result<&'a [u8]> {
    package
        .get_part(part_name)
        .ok_or_else(|| PropertiesError::MissingPart {
            part_name: part_name.to_owned(),
        })
}

fn reject_external(relationship: &Relationship) -> Result<()> {
    if relationship
        .target_mode
        .as_deref()
        .is_some_and(|mode| mode.eq_ignore_ascii_case("external"))
    {
        return Err(PropertiesError::ExternalRelationship {
            relationship_id: relationship.id.clone(),
        });
    }
    Ok(())
}

fn xml_local_name(name: &[u8]) -> &[u8] {
    name.rsplit(|byte| *byte == b':').next().unwrap_or(name)
}

fn xml_is(namespace: &XmlResolveResult<'_>, expected: &str) -> bool {
    matches!(namespace, XmlResolveResult::Bound(XmlNamespace(uri)) if *uri == expected.as_bytes())
}

/// The namespace of `docProps/app.xml`.
pub const EXTENDED_PROPERTIES_NS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties";

/// The namespace of `docProps/app.xml` in a Strict Open XML package, and the
/// type of the relationship to it.
const STRICT_EXTENDED_PROPERTIES_NS: &str =
    "http://purl.oclc.org/ooxml/officeDocument/extendedProperties";
const STRICT_EXTENDED_PROPERTIES: &str =
    "http://purl.oclc.org/ooxml/officeDocument/relationships/extendedProperties";

/// The namespace the root of an `app.xml` is in: the Strict one, else the
/// Transitional one.
fn extended_properties_namespace(source: &[u8]) -> &'static str {
    let mut reader = NsReader::from_reader(source);
    let mut buffer = Vec::new();
    while let Ok((namespace, event)) = reader.read_resolved_event_into(&mut buffer) {
        match event {
            XmlEvent::Start(_) | XmlEvent::Empty(_) => {
                return if xml_is(&namespace, STRICT_EXTENDED_PROPERTIES_NS) {
                    STRICT_EXTENDED_PROPERTIES_NS
                } else {
                    EXTENDED_PROPERTIES_NS
                };
            }
            XmlEvent::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    EXTENDED_PROPERTIES_NS
}

fn expanded_property_root(source: &[u8], namespace: &str, root: &str) -> Result<Vec<u8>> {
    let mut reader = NsReader::from_reader(source);
    let mut buffer = Vec::new();
    loop {
        let begin = reader.buffer_position() as usize;
        let (qualified, event) = {
            let (ns, event) = reader
                .read_resolved_event_into(&mut buffer)
                .map_err(|e| invalid_shape_mutation("properties", e.to_string()))?;
            (xml_is(&ns, namespace), event)
        };
        let end = reader.buffer_position() as usize;
        match event {
            XmlEvent::Empty(start)
                if qualified && xml_local_name(start.name().as_ref()) == root.as_bytes() =>
            {
                let tag = oxoffice_core::xml_element::start_tag(&source[begin..])
                    .map_err(|e| invalid_shape_mutation("properties", e.to_string()))?;
                let mut result = source[..begin + tag.attributes_end].to_vec();
                result.push(b'>');
                result.extend_from_slice(b"</");
                result.extend_from_slice(start.name().as_ref());
                result.push(b'>');
                result.extend_from_slice(&source[end..]);
                return Ok(result);
            }
            XmlEvent::Start(_) | XmlEvent::Empty(_) | XmlEvent::Eof => return Ok(source.to_vec()),
            XmlEvent::Decl(_) | XmlEvent::Comment(_) | XmlEvent::PI(_) => {}
            XmlEvent::Text(text) if text.iter().all(u8::is_ascii_whitespace) => {}
            _ => {
                return Err(invalid_shape_mutation(
                    "properties",
                    format!("unsupported property root at {begin}"),
                ));
            }
        };
        buffer.clear();
    }
}

/// The children of an element: namespace, local name, start and end.
pub type PropertyChildRanges = Vec<(Option<String>, String, usize, usize)>;

/// The children of the root `root` of `source` (in `namespace`) by namespace,
/// local name and byte range, and where the root's content ends.
pub fn property_child_ranges(
    source: &[u8],
    namespace: &str,
    root: &str,
) -> Result<(PropertyChildRanges, usize)> {
    let mut reader = NsReader::from_reader(source);
    let mut buffer = Vec::new();
    let mut depth = 0;
    let mut pending = None;
    let mut children = Vec::new();
    let mut root_end = None;
    loop {
        let begin = reader.buffer_position() as usize;
        let (uri, event) = {
            let (resolved, event) = reader
                .read_resolved_event_into(&mut buffer)
                .map_err(|e| invalid_shape_mutation("properties", e.to_string()))?;
            let uri = match resolved {
                quick_xml::name::ResolveResult::Bound(ns) => {
                    Some(String::from_utf8_lossy(ns.as_ref()).into_owned())
                }
                _ => None,
            };
            (uri, event)
        };
        let end = reader.buffer_position() as usize;
        match event {
            XmlEvent::Start(start) => {
                if depth == 0
                    && (uri.as_deref() != Some(namespace)
                        || xml_local_name(start.name().as_ref()) != root.as_bytes())
                {
                    return Err(invalid_shape_mutation(
                        "properties",
                        "unqualified core owner",
                    ));
                }
                if depth == 1 {
                    pending = Some((
                        uri,
                        String::from_utf8_lossy(xml_local_name(start.name().as_ref())).into_owned(),
                        begin,
                    ));
                }
                depth += 1;
            }
            XmlEvent::Empty(start) if depth == 0 => {
                if uri.as_deref() != Some(namespace)
                    || xml_local_name(start.name().as_ref()) != root.as_bytes()
                {
                    return Err(invalid_shape_mutation(
                        "properties",
                        "unqualified core owner",
                    ));
                }
                // An owner written with an end tag and nothing inside takes
                // children before that end tag; a self-closed one has no place.
                root_end = reader.empty_end_tag_position().map(|at| at as usize);
            }
            XmlEvent::Empty(start) if depth == 1 => children.push((
                uri,
                String::from_utf8_lossy(xml_local_name(start.name().as_ref())).into_owned(),
                begin,
                end,
            )),
            XmlEvent::End(_) => {
                depth -= 1;
                if depth == 1
                    && let Some((uri, name, start)) = pending.take()
                {
                    children.push((uri, name, start, end));
                }
                if depth == 0 {
                    root_end = Some(begin);
                }
            }
            XmlEvent::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    let insertion = root_end
        .ok_or_else(|| invalid_shape_mutation("properties", "missing core closing owner"))?;
    Ok((children, insertion))
}

/// `source`, `docProps/app.xml`, with the fields that differ between `old` and `new`
/// changed in place, and the rest as it was.
pub fn patch_application_properties(
    source: &[u8],
    old: &AppProperties,
    new: &AppProperties,
) -> Result<Vec<u8>> {
    let ns = extended_properties_namespace(source);
    let fields = [
        ("Template", old.template.clone(), new.template.clone()),
        ("Manager", old.manager.clone(), new.manager.clone()),
        ("Company", old.company.clone(), new.company.clone()),
        (
            "Pages",
            old.pages.map(|value| value.to_string()),
            new.pages.map(|value| value.to_string()),
        ),
        (
            "Words",
            old.words.map(|value| value.to_string()),
            new.words.map(|value| value.to_string()),
        ),
        (
            "Characters",
            old.characters.map(|value| value.to_string()),
            new.characters.map(|value| value.to_string()),
        ),
        (
            "PresentationFormat",
            old.presentation_format.clone(),
            new.presentation_format.clone(),
        ),
        (
            "Lines",
            old.lines.map(|value| value.to_string()),
            new.lines.map(|value| value.to_string()),
        ),
        (
            "Paragraphs",
            old.paragraphs.map(|value| value.to_string()),
            new.paragraphs.map(|value| value.to_string()),
        ),
        (
            "Slides",
            old.slides.map(|value| value.to_string()),
            new.slides.map(|value| value.to_string()),
        ),
        (
            "Notes",
            old.notes.map(|value| value.to_string()),
            new.notes.map(|value| value.to_string()),
        ),
        (
            "TotalTime",
            old.total_time.map(|value| value.to_string()),
            new.total_time.map(|value| value.to_string()),
        ),
        (
            "HiddenSlides",
            old.hidden_slides.map(|value| value.to_string()),
            new.hidden_slides.map(|value| value.to_string()),
        ),
        (
            "MMClips",
            old.multimedia_clips.map(|value| value.to_string()),
            new.multimedia_clips.map(|value| value.to_string()),
        ),
        (
            "ScaleCrop",
            old.scale_crop.map(|value| value.to_string()),
            new.scale_crop.map(|value| value.to_string()),
        ),
        (
            "LinksUpToDate",
            old.links_up_to_date.map(|value| value.to_string()),
            new.links_up_to_date.map(|value| value.to_string()),
        ),
        (
            "CharactersWithSpaces",
            old.characters_with_spaces.map(|value| value.to_string()),
            new.characters_with_spaces.map(|value| value.to_string()),
        ),
        (
            "SharedDoc",
            old.shared_document.map(|value| value.to_string()),
            new.shared_document.map(|value| value.to_string()),
        ),
        (
            "HyperlinksChanged",
            old.hyperlinks_changed.map(|value| value.to_string()),
            new.hyperlinks_changed.map(|value| value.to_string()),
        ),
        (
            "Application",
            old.application.clone(),
            new.application.clone(),
        ),
        (
            "AppVersion",
            old.application_version.clone(),
            new.application_version.clone(),
        ),
    ];
    let expanded = expanded_property_root(source, ns, "Properties")?;
    let source = expanded.as_slice();
    let (children, insertion) = property_child_ranges(source, ns, "Properties")?;
    let mut edits = Vec::new();
    let mut append = Vec::new();
    for (name, before, after) in fields {
        if before == after {
            continue;
        }
        if let Some(value) = &after {
            oxoffice_core::xml::reject_non_xml_characters("application property", value)
                .map_err(|e| invalid_shape_mutation("application properties", e.to_string()))?;
        }
        let matches = children
            .iter()
            .filter(|(uri, local, _, _)| uri.as_deref() == Some(ns) && local == name)
            .collect::<Vec<_>>();
        if matches.len() > 1
            || children
                .iter()
                .any(|(uri, local, _, _)| local == name && uri.as_deref() != Some(ns))
        {
            return Err(invalid_shape_mutation(
                "application properties",
                "ambiguous or foreign property spelling",
            ));
        }
        if let Some((_, _, start, end)) = matches.first() {
            // A removed value removes its element: an empty count or flag is
            // not a valid value.
            let retained = match &after {
                Some(value) => edit_property_text(&source[*start..*end], Some(value))?,
                None => Vec::new(),
            };
            edits.push((*start, *end, retained));
        } else if let Some(value) = after {
            append.extend(
                format!(
                    "<ap:{name} xmlns:ap=\"{ns}\">{}</ap:{name}>",
                    oxoffice_core::xml::escape_text(&value)
                )
                .into_bytes(),
            );
        }
    }
    if !append.is_empty() {
        edits.push((insertion, insertion, append));
    }
    edits.sort_by_key(|(start, _, _)| *start);
    let mut result = Vec::new();
    let mut cursor = 0;
    for (start, end, bytes) in edits {
        result.extend_from_slice(&source[cursor..start]);
        result.extend(bytes);
        cursor = end;
    }
    result.extend_from_slice(&source[cursor..]);
    let parsed = AppProperties::from_xml(&result)
        .map_err(|e| invalid_shape_mutation("application properties", e.to_string()))?;
    if &parsed != new {
        return Err(invalid_shape_mutation(
            "application properties",
            "retained source prevents exact typed update",
        ));
    }
    Ok(result)
}

/// `current` with the fields `wanted` changes from `before`: a field the
/// caller left as it read it follows the part as it is now.
pub fn changed_application_properties(
    before: &AppProperties,
    wanted: &AppProperties,
    current: &AppProperties,
) -> AppProperties {
    let mut merged = current.clone();
    macro_rules! changed {
        ($($field:ident),* $(,)?) => {
            $(if wanted.$field != before.$field {
                merged.$field = wanted.$field.clone();
            })*
        };
    }
    changed!(
        template,
        manager,
        company,
        pages,
        words,
        characters,
        presentation_format,
        lines,
        paragraphs,
        slides,
        notes,
        total_time,
        hidden_slides,
        multimedia_clips,
        scale_crop,
        links_up_to_date,
        characters_with_spaces,
        shared_document,
        hyperlinks_changed,
        application,
        application_version,
    );
    merged
}

fn custom_value_xml(value: &CustomPropertyValue) -> Result<String> {
    let (kind,text)=match value {
        CustomPropertyValue::Lpstr(s)=>("lpstr",s.clone()),CustomPropertyValue::Lpwstr(s)=>("lpwstr",s.clone()),
        CustomPropertyValue::I4(n)=>("i4",n.to_string()),CustomPropertyValue::R8(n) if n.is_finite()=>("r8",n.to_string()),
        CustomPropertyValue::Bool(b)=>("bool",b.to_string()),CustomPropertyValue::FileTime(s)=>("filetime",s.clone()),
        CustomPropertyValue::Empty=>return Ok(r#"<vt:empty xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"/>"#.to_owned()),
        _=>return Err(invalid_shape_mutation("custom properties","new value must be a supported finite custom type")),
    };
    oxoffice_core::xml::reject_non_xml_characters("custom property value", &text)
        .map_err(|e| invalid_shape_mutation("custom properties", e.to_string()))?;
    Ok(format!(
        "<vt:{kind} xmlns:vt=\"http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes\">{}</vt:{kind}>",
        oxoffice_core::xml::escape_text(&text)
    ))
}

fn patch_custom_property(
    source: &[u8],
    name: &str,
    replacement: Option<(&CustomProperty, &str)>,
) -> Result<Vec<u8>> {
    const NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/custom-properties";
    let expanded = expanded_property_root(source, NS, "Properties")?;
    let source = expanded.as_slice();
    let (children, insertion) = property_child_ranges(source, NS, "Properties")?;
    let mut selected = None;
    for (uri, local, start, end) in children {
        if uri.as_deref() != Some(NS) || local != "property" {
            return Err(invalid_shape_mutation(
                "custom properties",
                "unqualified custom owner",
            ));
        }
        let mut reader = oxoffice_core::xml_reader::Reader::from_reader(&source[start..end]);
        if let XmlEvent::Start(root) | XmlEvent::Empty(root) = reader
            .read_event()
            .map_err(|e| invalid_shape_mutation("custom properties", e.to_string()))?
        {
            let property_name = root
                .attributes()
                .find_map(|a| a.ok().filter(|a| a.key.as_ref() == b"name"))
                .map(|a| {
                    a.decoded_and_normalized_value(
                        quick_xml::XmlVersion::Implicit1_0,
                        reader.decoder(),
                    )
                    .map(|v| v.into_owned())
                })
                .transpose()
                .map_err(|e| invalid_shape_mutation("custom properties", e.to_string()))?;
            if property_name.as_deref() == Some(name) && selected.replace((start, end)).is_some() {
                return Err(invalid_shape_mutation(
                    "custom properties",
                    "duplicate property name",
                ));
            }
        }
    }
    let Some((start, end)) = selected else {
        if let Some((property, value)) = replacement {
            let xml = format!(
                "<property xmlns=\"{NS}\" fmtid=\"{}\" pid=\"{}\" name=\"{}\">{value}</property>",
                oxoffice_core::xml::escape_attribute_value(&property.fmtid),
                property.pid,
                oxoffice_core::xml::escape_attribute_value(name)
            );
            let mut result = source[..insertion].to_vec();
            result.extend(xml.as_bytes());
            result.extend_from_slice(&source[insertion..]);
            return Ok(result);
        }
        return Ok(source.to_vec());
    };
    let bytes = if let Some((_, value)) = replacement {
        let owner = &source[start..end];
        let mut reader = oxoffice_core::xml_reader::Reader::from_reader(owner);
        let mut depth = 0;
        let mut value_start = None;
        let mut value_range = None;
        loop {
            let begin = reader.buffer_position() as usize;
            let event = reader
                .read_event()
                .map_err(|e| invalid_shape_mutation("custom properties", e.to_string()))?;
            let finish = reader.buffer_position() as usize;
            match event {
                XmlEvent::Start(_) => {
                    if depth == 1 {
                        value_start = Some(begin);
                    }
                    depth += 1;
                }
                XmlEvent::Empty(_) if depth == 1 => {
                    if value_range.replace((begin, finish)).is_some() {
                        return Err(invalid_shape_mutation(
                            "custom properties",
                            "ambiguous custom value",
                        ));
                    }
                }
                XmlEvent::End(_) => {
                    depth -= 1;
                    if depth == 1
                        && let Some(begin) = value_start.take()
                        && value_range.replace((begin, finish)).is_some()
                    {
                        return Err(invalid_shape_mutation(
                            "custom properties",
                            "ambiguous custom value",
                        ));
                    }
                }
                XmlEvent::Eof => break,
                _ => {}
            }
        }
        let (begin, finish) = value_range
            .ok_or_else(|| invalid_shape_mutation("custom properties", "custom value is absent"))?;
        let old_value = &owner[begin..finish];
        let mut old_reader = oxoffice_core::xml_reader::Reader::from_reader(old_value);
        let old_start = old_reader
            .read_event()
            .map_err(|e| invalid_shape_mutation("custom properties", e.to_string()))?;
        let mut new_reader = oxoffice_core::xml_reader::Reader::from_reader(value.as_bytes());
        let new_start = new_reader
            .read_event()
            .map_err(|e| invalid_shape_mutation("custom properties", e.to_string()))?;
        let value_bytes = match (old_start, new_start) {
            (XmlEvent::Start(old), XmlEvent::Start(new))
                if xml_local_name(old.name().as_ref()) == xml_local_name(new.name().as_ref()) =>
            {
                let raw = new_reader
                    .read_text(new.name())
                    .map_err(|e| invalid_shape_mutation("custom properties", e.to_string()))?;
                let decoded = raw
                    .decode()
                    .map_err(|e| invalid_shape_mutation("custom properties", e.to_string()))?;
                let text = quick_xml::escape::unescape(&decoded)
                    .map_err(|e| invalid_shape_mutation("custom properties", e.to_string()))?;
                edit_property_text(old_value, Some(&text))?
            }
            (XmlEvent::Start(old) | XmlEvent::Empty(old), _) => {
                for attribute in old.attributes() {
                    let attribute = attribute
                        .map_err(|e| invalid_shape_mutation("custom properties", e.to_string()))?;
                    if attribute.key.as_ref() != b"xmlns"
                        && !attribute.key.as_ref().starts_with(b"xmlns:")
                    {
                        return Err(invalid_shape_mutation(
                            "custom properties",
                            "changing the value type would discard an opaque attribute",
                        ));
                    }
                }
                edit_property_text(old_value, None)?;
                value.as_bytes().to_vec()
            }
            _ => {
                return Err(invalid_shape_mutation(
                    "custom properties",
                    "unsupported custom value owner",
                ));
            }
        };
        let mut result = owner[..begin].to_vec();
        result.extend(value_bytes);
        result.extend_from_slice(&owner[finish..]);
        result
    } else {
        Vec::new()
    };
    let mut result = source[..start].to_vec();
    result.extend(bytes);
    result.extend_from_slice(&source[end..]);
    CustomProperties::from_xml(&result)
        .map_err(|e| invalid_shape_mutation("custom properties", e.to_string()))?;
    Ok(result)
}

/// The part the package's single relationship of `rel_type` names, when it
/// has one of content type `content_type`. The relationship to `app.xml` may
/// be the one of a Strict Open XML package.
pub fn property_part(
    package: &OpcPackage,
    rel_type: &str,
    content_type: &str,
) -> Result<Option<String>> {
    let mut matches = package.package_rels.get_all_by_type(rel_type);
    if rel_type == rel_types::EXTENDED_PROPERTIES {
        matches.extend(
            package
                .package_rels
                .get_all_by_type(STRICT_EXTENDED_PROPERTIES),
        );
    }
    if matches.len() > 1 {
        return Err(invalid_shape_mutation(
            "properties",
            "ambiguous package property relationships",
        ));
    }
    let Some(rel) = matches.first() else {
        return Ok(None);
    };
    reject_external(rel)?;
    let name = OpcPackage::resolve_rel_target("/", &rel.target);
    required_part(package, &name)?;
    if package.content_types.content_type_for(&name) != Some(content_type) {
        return Err(invalid_shape_mutation(
            "properties",
            "property content type does not match its relationship",
        ));
    }
    Ok(Some(name))
}

pub fn publish_property_part(
    package: &mut OpcPackage,
    rel_type: &str,
    content_type: &str,
    default: &str,
    bytes: Vec<u8>,
) -> Result<()> {
    let held = property_part(package, rel_type, content_type)?;
    let name = held.clone().unwrap_or_else(|| default.to_owned());
    if held.is_none() {
        if package.contains_part(&name) {
            return Err(invalid_shape_mutation(
                "properties",
                "unowned property part collision",
            ));
        }
        package
            .package_rels
            .add(rel_type, name.trim_start_matches('/'));
    }
    package.content_types.add_override(&name, content_type);
    package.set_part(&name, bytes);
    Ok(())
}

fn edit_property_text(source: &[u8], value: Option<&str>) -> Result<Vec<u8>> {
    let mut reader = oxoffice_core::xml_reader::Reader::from_reader(source);
    let mut buffer = Vec::new();
    let mut result = Vec::new();
    let mut opened = false;
    let mut wrote = false;
    loop {
        let begin = reader.buffer_position() as usize;
        let event = reader
            .read_event_into(&mut buffer)
            .map_err(|error| invalid_shape_mutation("properties", error.to_string()))?;
        let end = reader.buffer_position() as usize;
        match event {
            XmlEvent::Start(_) if !opened => {
                opened = true;
                result.extend_from_slice(&source[begin..end]);
            }
            XmlEvent::Empty(start) if !opened => {
                let tag = oxoffice_core::xml_element::start_tag(&source[begin..])
                    .map_err(|error| invalid_shape_mutation("properties", error.to_string()))?;
                result.extend_from_slice(&source[begin..begin + tag.attributes_end]);
                result.push(b'>');
                result.extend_from_slice(
                    oxoffice_core::xml::escape_text(value.unwrap_or("")).as_bytes(),
                );
                result.extend_from_slice(b"</");
                result.extend_from_slice(start.name().as_ref());
                result.push(b'>');
            }
            XmlEvent::Text(_) | XmlEvent::CData(_) | XmlEvent::GeneralRef(_) => {
                if !wrote {
                    result.extend_from_slice(
                        oxoffice_core::xml::escape_text(value.unwrap_or("")).as_bytes(),
                    );
                    wrote = true;
                }
            }
            XmlEvent::End(_) => {
                if !wrote {
                    result.extend_from_slice(
                        oxoffice_core::xml::escape_text(value.unwrap_or("")).as_bytes(),
                    );
                    wrote = true;
                }
                result.extend_from_slice(&source[begin..end]);
            }
            XmlEvent::Comment(_) | XmlEvent::PI(_) => result.extend_from_slice(&source[begin..end]),
            XmlEvent::Eof => break,
            _ => {
                return Err(invalid_shape_mutation(
                    "properties",
                    "opaque nested property value cannot be changed safely",
                ));
            }
        }
        buffer.clear();
    }
    Ok(result)
}

/// `source`, `docProps/core.xml`, with the fields that differ between `old` and
/// `new` changed in place, and the rest as it was.
pub fn patch_core_properties(
    source: &[u8],
    old: &CoreProperties,
    new: &CoreProperties,
) -> Result<Vec<u8>> {
    const CP: &str = "http://schemas.openxmlformats.org/package/2006/metadata/core-properties";
    const DC: &str = "http://purl.org/dc/elements/1.1/";
    const DT: &str = "http://purl.org/dc/terms/";
    let fields = [
        (DC, "title", &old.title, &new.title),
        (DC, "subject", &old.subject, &new.subject),
        (DC, "creator", &old.creator, &new.creator),
        (DC, "description", &old.description, &new.description),
        (DC, "identifier", &old.identifier, &new.identifier),
        (DC, "language", &old.language, &new.language),
        (CP, "keywords", &old.keywords, &new.keywords),
        (
            CP,
            "lastModifiedBy",
            &old.last_modified_by,
            &new.last_modified_by,
        ),
        (CP, "revision", &old.revision, &new.revision),
        (CP, "lastPrinted", &old.last_printed, &new.last_printed),
        (CP, "category", &old.category, &new.category),
        (
            CP,
            "contentStatus",
            &old.content_status,
            &new.content_status,
        ),
        (CP, "version", &old.version, &new.version),
        (DT, "created", &old.created, &new.created),
        (DT, "modified", &old.modified, &new.modified),
    ];
    let expanded = expanded_property_root(source, CP, "coreProperties")?;
    let source = expanded.as_slice();
    let (children, insertion) = property_child_ranges(source, CP, "coreProperties")?;
    let mut edits = Vec::new();
    let mut append = Vec::new();
    for (uri, name, before, after) in fields {
        if before == after {
            continue;
        }
        let matches: Vec<_> = children
            .iter()
            .filter(|(ns, local, _, _)| ns.as_deref() == Some(uri) && local == name)
            .collect();
        if matches.len() > 1 {
            return Err(invalid_shape_mutation(
                "core properties",
                format!("duplicate owned {name}"),
            ));
        }
        let replacement = after.as_ref().map(|value| {
            let prefix = if uri == DC { "dc" } else if uri == DT { "dcterms" } else { "cp" };
            let typed = if uri == DT { r#" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:type="dcterms:W3CDTF""# } else { "" };
            format!("<{prefix}:{name} xmlns:{prefix}=\"{uri}\"{typed}>{}</{prefix}:{name}>", oxoffice_core::xml::escape_text(value)).into_bytes()
        }).unwrap_or_default();
        if let Some((_, _, start, end)) = matches.first() {
            // A removed value removes its element: an empty W3CDTF date or
            // revision is not a valid value.
            let retained = match after {
                Some(value) => edit_property_text(&source[*start..*end], Some(value))?,
                None => Vec::new(),
            };
            edits.push((*start, *end, retained));
        } else {
            append.extend(replacement);
        }
    }
    if !append.is_empty() {
        edits.push((insertion, insertion, append));
    }
    edits.sort_by_key(|(start, _, _)| *start);
    let mut result = Vec::new();
    let mut cursor = 0;
    for (start, end, bytes) in edits {
        result.extend_from_slice(&source[cursor..start]);
        result.extend(bytes);
        cursor = end;
    }
    result.extend_from_slice(&source[cursor..]);
    let parsed = CoreProperties::from_xml(&result)
        .map_err(|e| invalid_shape_mutation("core properties", e.to_string()))?;
    if &parsed != new {
        return Err(invalid_shape_mutation(
            "core properties",
            "retained foreign owner prevents exact typed update",
        ));
    }
    Ok(result)
}

/// Makes `properties` ready to be written over what the part holds (`held`):
/// an empty value reads back as no value, so it removes the property; a
/// character XML cannot hold is refused unless the file holds it already.
pub fn prepare_core_properties(
    properties: &mut CoreProperties,
    held: Option<&CoreProperties>,
) -> Result<()> {
    for (_, value) in properties.named_fields_mut() {
        if value.as_deref() == Some("") {
            *value = None;
        }
    }
    properties
        .reject_new_non_xml_characters(held)
        .map_err(|error| invalid_shape_mutation("core properties", error.to_string()))?;
    properties
        .to_xml()
        .map_err(|error| invalid_shape_mutation("core properties", error.to_string()))?;
    Ok(())
}

/// Writes `new` as the core properties part `part_name`: the part the package
/// holds is patched field by field against `old` (what it held), so an
/// unchanged field keeps its bytes; a package without the part gets it, with
/// its content type and its relationship.
pub fn write_core_properties(
    package: &mut OpcPackage,
    part_name: &str,
    old: Option<&CoreProperties>,
    new: &CoreProperties,
) -> Result<()> {
    let xml = if let (Some(old), Some(source)) = (old, package.get_part(part_name)) {
        patch_core_properties(source, old, new)?
    } else {
        if package.contains_part(part_name) {
            return Err(PropertiesError::PartCollision {
                part_name: part_name.to_owned(),
            });
        }
        new.to_xml()
            .map_err(|error| invalid_shape_mutation("core properties", error.to_string()))?
    };
    package.set_part(part_name, xml);
    package
        .content_types
        .add_override(part_name, content_types::CORE_PROPERTIES);
    if package
        .package_rels
        .get_by_type(rel_types::CORE_PROPERTIES)
        .is_none()
    {
        package.package_rels.add(
            rel_types::CORE_PROPERTIES,
            part_name.trim_start_matches('/'),
        );
    }
    Ok(())
}

/// Refuses application properties that cannot be written: an application
/// version that is not `XX.YYYY`, a character XML cannot hold.
pub fn prepare_application_properties(properties: &AppProperties) -> Result<()> {
    if let Some(version) = &properties.application_version {
        let bytes = version.as_bytes();
        if bytes.len() != 7
            || bytes[2] != b'.'
            || !bytes[..2].iter().chain(&bytes[3..]).all(u8::is_ascii_digit)
        {
            return Err(invalid_shape_mutation(
                "application properties",
                "application_version must be XX.YYYY",
            ));
        }
    }
    properties
        .to_xml()
        .map_err(|e| invalid_shape_mutation("application properties", e.to_string()))?;
    Ok(())
}

/// Writes `new` as the application properties part: the part the package
/// holds is patched against `old` (what it held), a package without one gets
/// `docProps/app.xml`, with its content type and its relationship.
pub fn write_application_properties(
    package: &mut OpcPackage,
    old: Option<&AppProperties>,
    new: &AppProperties,
) -> Result<()> {
    let xml = if let Some(name) = property_part(
        package,
        rel_types::EXTENDED_PROPERTIES,
        content_types::EXTENDED_PROPERTIES,
    )? {
        patch_application_properties(
            required_part(package, &name)?,
            old.ok_or_else(|| {
                invalid_shape_mutation("application properties", "missing parsed property owner")
            })?,
            new,
        )?
    } else {
        new.to_xml()
            .map_err(|e| invalid_shape_mutation("application properties", e.to_string()))?
    };
    publish_property_part(
        package,
        rel_types::EXTENDED_PROPERTIES,
        content_types::EXTENDED_PROPERTIES,
        "/docProps/app.xml",
        xml,
    )
}

/// Sets one custom property by name in `package` and `properties` (its model),
/// keeping the identity and the place of one that exists; a new one is
/// appended with `property.pid`, which must be unique and at least 2. A
/// package without the part gets `docProps/custom.xml`, with its content type
/// and its relationship. Whether anything changed: a property set to the
/// value it has changes nothing. Nothing changes on a refusal.
pub fn set_custom_property(
    package: &mut OpcPackage,
    properties: &mut Option<CustomProperties>,
    mut property: CustomProperty,
) -> Result<bool> {
    let name = property
        .name
        .clone()
        .filter(|n| !n.is_empty())
        .ok_or_else(|| {
            invalid_shape_mutation("custom properties", "property name must not be empty")
        })?;
    oxoffice_core::xml::reject_non_xml_characters("custom property name", &name)
        .map_err(|e| invalid_shape_mutation("custom properties", e.to_string()))?;
    let held: &[CustomProperty] = properties.as_ref().map_or(&[], |p| &p.properties);
    if let Some(old) = held.iter().find(|p| p.name.as_deref() == Some(&name)) {
        if old.value.is_same_value(&property.value) {
            return Ok(false);
        }
        if matches!(old.value, CustomPropertyValue::Raw(_)) {
            return Err(invalid_shape_mutation(
                "custom properties",
                "unsupported retained custom values are read-only",
            ));
        }
        property.pid = old.pid;
        property.fmtid = old.fmtid.clone();
    } else if property.pid < 2 || held.iter().any(|p| p.pid == property.pid) {
        return Err(invalid_shape_mutation(
            "custom properties",
            "custom property PID must be unique and at least 2",
        ));
    }
    oxoffice_core::xml::reject_non_xml_characters("custom property fmtid", &property.fmtid)
        .map_err(|e| invalid_shape_mutation("custom properties", e.to_string()))?;
    let value = custom_value_xml(&property.value)?;
    let mut updated = properties.clone().unwrap_or_default();
    if let Some(index) = updated
        .properties
        .iter()
        .position(|p| p.name.as_deref() == Some(&name))
    {
        updated.properties[index] = property.clone();
    } else {
        updated.properties.push(property.clone());
    }
    let part = property_part(
        package,
        rel_types::CUSTOM_PROPERTIES,
        content_types::CUSTOM_PROPERTIES,
    )?;
    let xml = if let Some(part) = part {
        patch_custom_property(
            required_part(package, &part)?,
            &name,
            Some((&property, &value)),
        )?
    } else {
        updated
            .to_xml()
            .map_err(|e| invalid_shape_mutation("custom properties", e.to_string()))?
    };
    publish_property_part(
        package,
        rel_types::CUSTOM_PROPERTIES,
        content_types::CUSTOM_PROPERTIES,
        "/docProps/custom.xml",
        xml,
    )?;
    *properties = Some(updated);
    Ok(true)
}

/// Removes the custom property `name` from `package` and `properties`
/// without changing the others or their order, and gives what it held.
pub fn remove_custom_property(
    package: &mut OpcPackage,
    properties: &mut Option<CustomProperties>,
    name: &str,
) -> Result<Option<CustomProperty>> {
    let Some(old) = properties
        .as_ref()
        .and_then(|p| {
            p.properties
                .iter()
                .find(|p| p.name.as_deref() == Some(name))
        })
        .cloned()
    else {
        return Ok(None);
    };
    let part = property_part(
        package,
        rel_types::CUSTOM_PROPERTIES,
        content_types::CUSTOM_PROPERTIES,
    )?
    .ok_or_else(|| invalid_shape_mutation("custom properties", "property bundle is absent"))?;
    let xml = patch_custom_property(required_part(package, &part)?, name, None)?;
    package.set_part(&part, xml);
    if let Some(properties) = properties {
        properties
            .properties
            .retain(|p| p.name.as_deref() != Some(name));
    }
    Ok(Some(old))
}
