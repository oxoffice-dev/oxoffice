//! The text a comment's range covers.

use super::*;

struct CommentTextProjection {
    text: String,
    open: bool,
    start: Option<usize>,
    end: Option<usize>,
    start_offset: Option<usize>,
    end_offset: Option<usize>,
    markers: Vec<std::ops::Range<usize>>,
}

fn comment_projection_paragraph(
    xml: &[u8],
    runs: &[std::ops::Range<usize>],
    fields: &[std::ops::Range<usize>],
    window: std::ops::Range<usize>,
) -> Result<CT_P> {
    let kept = |span: &std::ops::Range<usize>| window.start <= span.start && span.end <= window.end;
    let mut removed = runs
        .iter()
        .filter(|span| !kept(span))
        .cloned()
        .collect::<Vec<_>>();
    removed.extend(
        fields
            .iter()
            .filter(|field| {
                !kept(field)
                    && !runs
                        .iter()
                        .any(|run| field.start <= run.start && run.end <= field.end && kept(run))
            })
            .cloned(),
    );
    removed.sort_by_key(|span| (span.start, std::cmp::Reverse(span.end)));
    let mut outer = Vec::<std::ops::Range<usize>>::new();
    for span in removed {
        if outer
            .last()
            .is_some_and(|previous| span.end <= previous.end)
        {
            continue;
        }
        outer.push(span);
    }
    let mut projected = xml.to_vec();
    for span in outer.into_iter().rev() {
        projected.drain(span);
    }
    CT_P::from_xml_fragment(&projected)
}

fn project_comment_text(xml: &[u8], id: i32, incoming: bool) -> Result<CommentTextProjection> {
    let invalid = |reason: &str| OxmlError::InvalidValue(format!("comment {id}: {reason}"));
    let mut reader = NsReader::from_reader(xml);
    reader.config_mut().trim_text(false);
    let mut stack = Vec::<(Vec<u8>, bool, usize, Option<usize>)>::new();
    let mut runs = Vec::new();
    let mut fields = Vec::new();
    let mut markers = Vec::<(bool, std::ops::Range<usize>)>::new();
    let mut buffer = Vec::new();
    loop {
        let before = reader.buffer_position() as usize;
        let (namespace, event) = reader.read_resolved_event_into(&mut buffer)?;
        let word = matches!(namespace, ResolveResult::Bound(Namespace(uri)) if uri == crate::namespace::W_NS.as_bytes()
            || std::str::from_utf8(uri).ok().and_then(|uri| quick_xml::escape::unescape(uri).ok()).is_some_and(|uri| uri == crate::namespace::W_NS));
        drop(namespace);
        let after = reader.buffer_position() as usize;
        match event {
            Event::Start(ref element) | Event::Empty(ref element) => {
                let local = element.local_name().as_ref().to_vec();
                let mut marker = None;
                if word && matches!(local.as_slice(), b"commentRangeStart" | b"commentRangeEnd") {
                    let mut selected_id = None;
                    for attribute in element.attributes() {
                        let attribute = attribute?;
                        let (namespace, name) = reader.resolver().resolve_attribute(attribute.key);
                        if name.as_ref() == b"id"
                            && matches!(namespace, ResolveResult::Bound(Namespace(uri)) if uri == crate::namespace::W_NS.as_bytes())
                        {
                            if selected_id.is_some() {
                                return Err(invalid("duplicate identity attribute"));
                            }
                            selected_id = Some(
                                attribute
                                    .decoded_and_normalized_value(
                                        XmlVersion::Implicit1_0,
                                        reader.decoder(),
                                    )?
                                    .parse::<i32>()
                                    .map_err(|_| invalid("invalid marker id"))?,
                            );
                        }
                    }
                    if selected_id == Some(id)
                        && !stack
                            .iter()
                            .any(|(name, word, _, _)| *word && name == b"txbxContent")
                    {
                        if stack.iter().any(|(name, word, _, _)| *word && name == b"r") {
                            return Err(invalid(
                                "existing accepted run axis cannot faithfully represent a mid-run source boundary",
                            ));
                        }
                        if stack.iter().any(|(name, word, _, _)| {
                            !*word
                                || !matches!(
                                    name.as_slice(),
                                    b"p" | b"sdt"
                                        | b"sdtContent"
                                        | b"hyperlink"
                                        | b"ins"
                                        // An edge inside tracked deleted or
                                        // moved-away text reads at the next
                                        // position of the accepted view, as
                                        // Google Docs writes a comment on a
                                        // tracked change.
                                        | b"del"
                                        | b"moveTo"
                                        | b"moveFrom"
                                        | b"smartTag"
                                        | b"customXml"
                                        | b"fldSimple"
                                )
                        }) {
                            return Err(invalid(
                                "selected source has an unsupported opaque owner outside the accepted paragraph view",
                            ));
                        }
                        markers.push((local == b"commentRangeStart", before..after));
                        marker = Some(markers.len() - 1);
                    }
                }
                if matches!(event, Event::Start(_)) {
                    stack.push((local, word, before, marker));
                } else if word && local == b"r" {
                    runs.push(before..after);
                } else if word && local == b"fldSimple" {
                    fields.push(before..after);
                }
            }
            Event::End(_) => {
                if let Some((name, word, start, marker)) = stack.pop() {
                    if let Some(index) = marker {
                        if !xml[markers[index].1.end..before]
                            .iter()
                            .all(u8::is_ascii_whitespace)
                        {
                            return Err(invalid(
                                "selected range marker has unsupported child content",
                            ));
                        }
                        markers[index].1.end = after;
                    }
                    if word && name == b"r" {
                        runs.push(start..after);
                    }
                    if word && name == b"fldSimple" {
                        fields.push(start..after);
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    let mut open = incoming;
    let mut start_span = None;
    let mut end_span = None;
    for (start, span) in &markers {
        if *start {
            if open || start_span.is_some() {
                return Err(invalid("duplicate or reversed selected start"));
            }
            start_span = Some(span.clone());
            open = true;
        } else {
            if !open || end_span.is_some() {
                return Err(invalid("unmatched or reversed selected end"));
            }
            end_span = Some(span.clone());
            open = false;
        }
    }
    let prefix = |at: usize| -> Result<(usize, usize)> {
        let p = comment_projection_paragraph(xml, &runs, &fields, 0..at)?;
        Ok((p.accepted_run_paths().len(), p.accepted_text().len()))
    };
    let start = start_span
        .as_ref()
        .map(|span| prefix(span.start))
        .transpose()?;
    let end = end_span
        .as_ref()
        .map(|span| prefix(span.start))
        .transpose()?;
    let text = if incoming || start_span.is_some() {
        comment_projection_paragraph(
            xml,
            &runs,
            &fields,
            start_span.as_ref().map_or(0, |span| span.end)
                ..end_span.as_ref().map_or(xml.len(), |span| span.start),
        )?
        .accepted_text()
    } else {
        String::new()
    };
    Ok(CommentTextProjection {
        text,
        open,
        start: start.map(|value| value.0),
        end: end.map(|value| value.0),
        start_offset: start.map(|value| value.1),
        end_offset: end.map(|value| value.1),
        markers: markers.into_iter().map(|(_, span)| span).collect(),
    })
}

#[allow(non_snake_case)]
impl CT_P {
    /// Project one selected comment span through the existing accepted text and run axis.
    /// Returns display, continuation state and optional start/end run boundaries.
    /// Original source is untouched. Unrepresentable source endpoints are errors.
    #[doc(hidden)]
    pub fn accepted_comment_projection(
        &self,
        id: i32,
        open_at_start: bool,
    ) -> Result<(String, bool, Option<usize>, Option<usize>)> {
        if self.comment_ranges.iter().any(|marker| match marker {
            CommentRangeMarker::Start {
                id: marker_id,
                has_child_content,
                ..
            }
            | CommentRangeMarker::End {
                id: marker_id,
                has_child_content,
                ..
            } => *marker_id == id && *has_child_content,
        }) {
            return Err(OxmlError::InvalidValue(format!(
                "comment {id}: selected range marker has unsupported child content"
            )));
        }
        let mut raw = Vec::new();
        self.to_xml(&mut Writer::new(&mut raw))?;
        Self::accepted_comment_source_projection(&raw, id, open_at_start)
    }

    /// Project a comment from its namespace-closed original paragraph source.
    /// Retain its exact inherited bindings through the private fidelity probe.
    /// The accepted text, endpoint axis and unsupported-source checks are the
    /// same as [`Self::accepted_comment_projection`].
    #[doc(hidden)]
    #[allow(clippy::type_complexity)] // Concrete text, open state and two accepted endpoints.
    pub fn accepted_comment_source_projection(
        xml: &[u8],
        id: i32,
        open_at_start: bool,
    ) -> Result<(String, bool, Option<usize>, Option<usize>)> {
        let raw = raw_with_external_bindings(
            xml,
            &[("w".to_owned(), crate::namespace::W_NS.to_owned())],
        )?;
        let mut root_reader = Reader::from_reader(raw.as_slice());
        let bindings = loop {
            match root_reader.read_event()? {
                Event::Start(element) | Event::Empty(element) => {
                    break raw_namespace_declarations(&element)?;
                }
                Event::Eof => {
                    return Err(OxmlError::MissingElement("comment paragraph root".into()));
                }
                _ => {}
            }
        };
        let selected = project_comment_text(&raw, id, open_at_start)?;
        if !selected.markers.is_empty() {
            // Remove only this selected pair before asking the existing checked
            // writer to place the same endpoints. No temporary identity is allocated.
            let mut unmarked = raw;
            for span in selected.markers.iter().rev() {
                unmarked.drain(span.clone());
            }
            let unfaithful = |detail: String| {
                OxmlError::InvalidValue(format!(
                    "comment {id}: existing accepted run axis cannot faithfully represent selected source{detail}"
                ))
            };
            // Place these edges with the checked writer and read them back.
            let place = |start: Option<usize>,
                         end: Option<usize>,
                         incoming: bool|
             -> Result<
                std::result::Result<CommentTextProjection, RangeAnchorError>,
            > {
                let mut probe = CT_P::from_xml_fragment(&unmarked)?;
                if let Err(error) =
                    probe.anchor_accepted_range(start, end, RangeAnchor::Comment(id))
                {
                    return Ok(Err(error));
                }
                let mut raw = Vec::new();
                probe.to_xml(&mut Writer::new(&mut raw))?;
                let raw = raw_with_external_bindings(&raw, &bindings)?;
                let raw = raw_with_external_bindings(
                    &raw,
                    &[("w".to_owned(), crate::namespace::W_NS.to_owned())],
                )?;
                Ok(Ok(project_comment_text(&raw, id, incoming)?))
            };
            match place(selected.start, selected.end, open_at_start)? {
                Ok(placed) => {
                    if selected.text != placed.text
                        || selected.start_offset != placed.start_offset
                        || selected.end_offset != placed.end_offset
                    {
                        return Err(unfaithful(String::new()));
                    }
                }
                // An edge the writer cannot place inside a tracked insertion
                // or move (one inside a control, or a wrapper it cannot write
                // back) is already exact when read: the accepted view holds
                // the inserted text. The other edge is still checked on its
                // own.
                Err(RangeAnchorError::InsideRevision { .. }) => {
                    // Each edge alone, as a collapsed range in this paragraph.
                    for (edge, is_start) in [(selected.start, true), (selected.end, false)] {
                        let Some(edge) = edge else {
                            continue;
                        };
                        match place(Some(edge), Some(edge), false)? {
                            Ok(placed) => {
                                let (read, wanted) = if is_start {
                                    (placed.start_offset, selected.start_offset)
                                } else {
                                    (placed.end_offset, selected.end_offset)
                                };
                                if read != wanted {
                                    return Err(unfaithful(String::new()));
                                }
                            }
                            Err(RangeAnchorError::InsideRevision { .. }) => {}
                            Err(error) => return Err(unfaithful(format!(": {error}"))),
                        }
                    }
                }
                Err(error) => return Err(unfaithful(format!(": {error}"))),
            }
        }
        Ok((selected.text, selected.open, selected.start, selected.end))
    }

    /// Return the text of every `t` element, in any namespace, between the
    /// range markers of comment `id`, or `None` when this paragraph does not
    /// hold both markers.
    ///
    /// Unlike [`Self::accepted_literal_text`], this includes the text of
    /// preserved children that the accepted view leaves out, such as a
    /// `w:fldSimple` result, so it is the text the commented range shows.
    #[doc(hidden)]
    pub fn comment_range_text(&self, id: i32) -> Option<String> {
        let mut xml = Vec::new();
        self.to_xml(&mut Writer::new(&mut xml)).ok()?;
        let is_marker = |element: &BytesStart<'_>, local: &[u8]| {
            matches_local_name(element.name().as_ref(), local)
                && element
                    .attributes()
                    .flatten()
                    .find(|attribute| matches_local_name(attribute.key.as_ref(), b"id"))
                    .and_then(|attribute| {
                        oxoffice_core::xml::attribute_text(&attribute)
                            .ok()?
                            .parse()
                            .ok()
                    })
                    == Some(id)
        };
        let mut reader = Reader::from_reader(xml.as_slice());
        let mut buffer = Vec::new();
        let mut text = None::<String>;
        loop {
            match reader.read_event_into(&mut buffer).ok()? {
                Event::Start(element) | Event::Empty(element)
                    if is_marker(&element, b"commentRangeStart") =>
                {
                    text = Some(String::new());
                }
                Event::Start(element) | Event::Empty(element)
                    if is_marker(&element, b"commentRangeEnd") =>
                {
                    return text;
                }
                Event::Start(element) if matches_local_name(element.name().as_ref(), b"t") => {
                    let content = crate::xml_text::read_element_text(&mut reader, element.name());
                    if let Some(text) = text.as_mut() {
                        text.push_str(&content);
                    }
                }
                Event::Eof => return None,
                _ => {}
            }
            buffer.clear();
        }
    }

    /// Read the literal range safeguard from its namespace-qualified source.
    /// Only qualified Word markers, identity attributes and `t` elements count.
    /// Tabs and breaks have zero width, while field-result text remains visible.
    /// This does not change the richer accepted anchor projection.
    #[doc(hidden)]
    pub fn comment_range_text_from_source(xml: &[u8], id: i32) -> Result<Option<String>> {
        // Validate the complete source separately. Text extraction below skips
        // `t` subtrees and ends at the selected marker, neither of which may
        // hide a missing namespace declaration elsewhere in the candidate.
        let mut validation = NsReader::from_reader(xml);
        loop {
            let (namespace, event) = validation.read_resolved_event()?;
            if let ResolveResult::Unknown(prefix) = namespace {
                return Err(OxmlError::InvalidValue(format!(
                    "comment literal source has unresolved element namespace prefix {:?}",
                    String::from_utf8_lossy(&prefix)
                )));
            }
            match event {
                Event::Start(element) | Event::Empty(element) => {
                    for attribute in element.attributes() {
                        let attribute = attribute?;
                        attribute.decoded_and_normalized_value(
                            XmlVersion::Implicit1_0,
                            validation.decoder(),
                        )?;
                        if !namespace_declaration(attribute.key.as_ref())
                            && let (ResolveResult::Unknown(prefix), _) =
                                validation.resolver().resolve_attribute(attribute.key)
                        {
                            return Err(OxmlError::InvalidValue(format!(
                                "comment literal source has unresolved attribute namespace prefix {:?}",
                                String::from_utf8_lossy(&prefix)
                            )));
                        }
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        let mut reader = NsReader::from_reader(xml);
        let mut text = None::<String>;
        loop {
            let (namespace, event) = reader.read_resolved_event()?;
            let word = matches!(namespace, ResolveResult::Bound(Namespace(uri)) if uri == crate::namespace::W_NS.as_bytes()
            || std::str::from_utf8(uri).ok().and_then(|uri| quick_xml::escape::unescape(uri).ok()).is_some_and(|uri| uri == crate::namespace::W_NS));
            drop(namespace);
            match event {
                Event::Start(element) | Event::Empty(element)
                    if word
                        && matches!(
                            element.local_name().as_ref(),
                            b"commentRangeStart" | b"commentRangeEnd"
                        ) =>
                {
                    let mut marker_id = None;
                    for attribute in element.attributes() {
                        let attribute = attribute?;
                        let (namespace, local) = reader.resolver().resolve_attribute(attribute.key);
                        if local.as_ref() == b"id"
                            && matches!(namespace, ResolveResult::Bound(Namespace(uri)) if uri == crate::namespace::W_NS.as_bytes())
                        {
                            marker_id = Some(
                                attribute
                                    .decoded_and_normalized_value(
                                        XmlVersion::Implicit1_0,
                                        reader.decoder(),
                                    )?
                                    .parse::<i32>()
                                    .map_err(|error| OxmlError::InvalidValue(error.to_string()))?,
                            );
                        }
                    }
                    if marker_id == Some(id) {
                        if element.local_name().as_ref() == b"commentRangeEnd" {
                            return Ok(text);
                        }
                        text = Some(String::new());
                    }
                }
                Event::Start(element) if word && element.local_name().as_ref() == b"t" => {
                    let encoded = reader.read_text(element.name())?;
                    if let Some(text) = text.as_mut() {
                        text.push_str(&crate::xml_text::decode_escaped(&encoded));
                    }
                }
                Event::Eof => return Ok(None),
                _ => {}
            }
        }
    }
}
