//! Runs inside wrappers: hyperlinks, revisions, controls and simple fields.

use super::*;

/// The content controls, revision wrappers, smart tags and inline custom
/// XML elements at run `boundary` of `paragraph`, in document order.
pub(crate) fn boundary_owners(paragraph: &CT_P, boundary: usize) -> Vec<BoundaryOwner> {
    ordered_boundary_owners(paragraph, boundary)
        .into_iter()
        .map(|(_, owner)| owner)
        .collect()
}

/// [`boundary_owners`] with the place each takes among the raw children of
/// the boundary.
pub(super) fn ordered_boundary_owners(
    paragraph: &CT_P,
    boundary: usize,
) -> Vec<(AcceptedOwnerOrder, BoundaryOwner)> {
    let mut owners = paragraph
        .content_controls
        .iter()
        .enumerate()
        .filter(|(_, (at, _, _, _))| *at == boundary)
        .map(|(index, (_, raw_before, _, _))| {
            (
                AcceptedOwnerOrder::Raw(*raw_before),
                BoundaryOwner::ContentControl(index),
            )
        })
        .chain(
            paragraph
                .revisions
                .iter()
                .enumerate()
                .filter(|(_, (at, _, _))| *at == boundary)
                .map(|(index, (_, slot, _))| {
                    let order = if let Some(hyperlink_index) = hyperlink_revision_index(*slot) {
                        if let Some(raw_before) = paragraph
                            .hyperlinks
                            .get(hyperlink_index)
                            .and_then(|hyperlink| hyperlink.preserved_raw_before)
                        {
                            AcceptedOwnerOrder::Raw(raw_before)
                        } else if paragraph
                            .hyperlinks
                            .get(hyperlink_index)
                            .is_some_and(|hyperlink| boundary == hyperlink.run_end)
                        {
                            AcceptedOwnerOrder::BeforeRaw
                        } else {
                            AcceptedOwnerOrder::AfterRaw
                        }
                    } else {
                        AcceptedOwnerOrder::Raw(*slot)
                    };
                    (order, BoundaryOwner::Revision(index))
                }),
        )
        .chain(
            paragraph
                .extra_xml
                .iter()
                .enumerate()
                .filter(|(_, (at, _))| *at == boundary)
                .enumerate()
                .filter(|(_, (_, (_, raw)))| is_run_wrapper(raw))
                .map(|(slot, (index, _))| {
                    (AcceptedOwnerOrder::Raw(slot), BoundaryOwner::Wrapper(index))
                }),
        )
        .collect::<Vec<_>>();
    // A control goes before the raw child of the same slot.
    owners
        .sort_by_key(|(order, owner)| (*order, !matches!(owner, BoundaryOwner::ContentControl(_))));
    owners
}

/// Whether `raw` is a smart tag or an inline custom XML element with
/// content, read with the conventional `w` prefix and those it declares.
pub(super) fn is_run_wrapper(raw: &[u8]) -> bool {
    let mut reader = Reader::from_reader(raw);
    let mut buffer = Vec::new();
    let Ok(Event::Start(start)) = reader.read_event_into(&mut buffer) else {
        return false;
    };
    let inherited = ["w".to_owned()];
    let Ok(prefixes) = word_prefixes_at(&start, &inherited) else {
        return false;
    };
    is_word_element(start.name().as_ref(), b"smartTag", &prefixes)
        || is_word_element(start.name().as_ref(), b"customXml", &prefixes)
}

/// The content of a smart tag, an inline custom XML element or a simple
/// field, parsed as a paragraph from its preserved source `raw` in the scope
/// of the Word prefixes `inherited`. Its runs are the text a reader sees
/// inside the wrapper. None for any other element, and for a wrapper whose
/// content [`with_run_wrapper_content`] could not write back, because `w`
/// does not name WordprocessingML there.
pub(crate) fn run_wrapper_paragraph(raw: &[u8], inherited: &[String]) -> Option<CT_P> {
    run_wrapper_paragraph_in(raw, inherited, None, None, None, None)
        .ok()
        .flatten()
}

fn wrapper_resource_failure(
    mapped: Option<&crate::document::WordFieldInput>,
    work: Option<&WordOperationWork>,
) -> Option<OxmlError> {
    mapped
        .and_then(crate::document::WordFieldInput::resource_failure)
        .or_else(|| {
            work.filter(|work| work.resource_refused()).map(|_| {
                OxmlError::InvalidValue(
                    "normalized result exceeds its preflight source work".into(),
                )
            })
        })
}

/// The same actual wrapper reader, with optional producer-owned correspondence.
/// The synthetic paragraph is ordinary transport, not normalization demand.
pub(crate) fn run_wrapper_paragraph_in(
    raw: &[u8],
    inherited: &[String],
    mapped: Option<&crate::document::WordFieldInput>,
    work: Option<&mut WordOperationWork>,
    extra_maps: Option<&mut WordExtraSourceMaps>,
    word_facts: Option<&mut Option<WordParagraphReadFacts>>,
) -> Result<Option<CT_P>> {
    if let Some(error) = wrapper_resource_failure(mapped, work.as_deref()) {
        return Err(error);
    }
    let mut produced_maps = Vec::new();
    let mut produced_word = None;
    let collect_properties =
        mapped.is_some_and(|input| input.projection_parts().0.has_publication());
    let mut produced_properties = Vec::new();
    let parsed = (|| -> Result<Option<CT_P>> {
        let mut reader = Reader::from_reader(raw);
        let mut buffer = Vec::new();
        let Event::Start(start) = reader.read_event_into(&mut buffer)? else {
            return Ok(None);
        };
        let prefixes = word_prefixes_at(&start, inherited)?;
        if !["smartTag", "customXml", "fldSimple"]
            .iter()
            .any(|local| is_word_element(start.name().as_ref(), local.as_bytes(), &prefixes))
        {
            return Ok(None);
        }
        let Some((content_start, content_end)) = run_wrapper_content_bounds(raw) else {
            return Ok(None);
        };
        let length = (content_end - content_start)
            .checked_add(11)
            .ok_or_else(|| {
                let error = OxmlError::InvalidValue("wrapper paragraph byte overflow".into());
                if let Some(mapped) = mapped {
                    mapped
                        .registry()
                        .lock()
                        .expect("field origin registry poisoned")
                        .record_source_resource_failure(&error);
                }
                error
            })?;
        let wrapped = mapped
            .map(|input| input.slice(content_start..content_end)?.with_shell(5, 6))
            .transpose()?;
        let mut paragraph_xml = Vec::with_capacity(length);
        paragraph_xml.extend_from_slice(b"<w:p>");
        paragraph_xml.extend_from_slice(&raw[content_start..content_end]);
        paragraph_xml.extend_from_slice(b"</w:p>");
        let mut reader = Reader::from_reader(paragraph_xml.as_slice());
        let mut buffer = Vec::new();
        let Event::Start(root) = reader.read_event_into(&mut buffer)? else {
            return Ok(None);
        };
        let mut cursor = wrapped
            .as_ref()
            .map(|input| input.cursor(&paragraph_xml))
            .transpose()?;
        let mut texts = Vec::new();
        let mut nested = WordBlockSourceMaps::default();
        let paragraph = CT_P::from_xml_with_read_output(
            &mut reader,
            &prefixes,
            Some(&root),
            cursor.as_mut(),
            WordParagraphReadOutput {
                extra_maps: extra_maps.as_ref().map(|_| &mut produced_maps),
                text_facts: word_facts.as_ref().map(|_| &mut texts),
                nested_maps: word_facts.as_ref().map(|_| &mut nested),
                ordinary: collect_properties.then_some(&mut produced_properties),
                ..Default::default()
            },
        )?;
        if word_facts.is_some()
            && let Some(wrapped) = &wrapped
        {
            produced_word = Some(WordParagraphReadFacts {
                source_map: Arc::new(wrapped.projection_parts().0.clone()),
                texts,
                nested,
            });
        }
        Ok(Some(paragraph))
    })();
    if let Some(error) = wrapper_resource_failure(mapped, work.as_deref()) {
        return Err(error);
    }
    match parsed {
        Ok(Some(paragraph)) => {
            if let Some(mapped) = mapped {
                mapped
                    .registry()
                    .lock()
                    .expect("field origin registry poisoned")
                    .commit_publication_owner(
                        crate::document::WordOwner::Paragraph(&paragraph),
                        mapped.projection_parts().0,
                    );
            }
            crate::document::WordOrdinaryFact::publish_all(produced_properties);
            if let Some(output) = extra_maps {
                *output = produced_maps;
            }
            if let Some(output) = word_facts {
                *output = produced_word;
            }
            Ok(Some(paragraph))
        }
        Ok(None) | Err(_) => Ok(None),
    }
}

/// The source `raw` of a wrapper read by run_wrapper_paragraph, with its
/// content written by the same substantive Source paragraph emitter.
pub(crate) fn with_run_wrapper_content(
    raw: &[u8],
    paragraph: &CT_P,
    source_context: Option<&[(&str, &str)]>,
) -> Result<Vec<u8>> {
    with_run_wrapper_content_in(raw, paragraph, source_context, None, None, None, None)
        .map(|(bytes, _)| bytes)
}

pub(crate) fn with_run_wrapper_content_in(
    raw: &[u8],
    paragraph: &CT_P,
    source_context: Option<&[(&str, &str)]>,
    mapped: Option<&crate::document::WordFieldInput>,
    mut work: Option<&mut WordOperationWork>,
    emission: Option<&FieldXmlEmission>,
    content_maps: Option<&WordExtraSourceMaps>,
) -> Result<(Vec<u8>, crate::document::WordSourceMap)> {
    let _source_scope = root_binding_scope(0);
    if let Some(error) = wrapper_resource_failure(mapped, work.as_deref()) {
        return Err(error);
    }
    let (content_start, content_end) = run_wrapper_content_bounds(raw)
        .ok_or_else(|| OxmlError::MissingElement("wrapper content".into()))?;
    let (mut content, content_map) = if let Some(work) = work.as_deref_mut() {
        paragraph_content_mapped_in(
            paragraph,
            source_context,
            work,
            None,
            emission,
            content_maps,
        )?
    } else {
        let mut writer = Writer::new(Vec::new());
        paragraph.write_xml_content(&mut writer, XmlWriteRole::Source, source_context)?;
        let content = writer.into_inner();
        let map = crate::document::WordSourceMap::generated(content.len());
        (content, map)
    };
    if let Some(error) = wrapper_resource_failure(mapped, work.as_deref()) {
        return Err(error);
    }
    let length = raw
        .len()
        .checked_sub(content_end - content_start)
        .and_then(|length| length.checked_add(content.len()))
        .ok_or_else(|| OxmlError::InvalidValue("wrapper content byte overflow".into()))?;
    let raw_map = mapped.map_or_else(
        || crate::document::WordSourceMap::generated(raw.len()),
        |input| input.projection_parts().0.clone(),
    );
    let map = crate::document::WordSourceMap::concat(&[
        raw_map.slice(0..content_start)?,
        content_map,
        raw_map.slice(content_end..raw.len())?,
    ])?;
    // The substantive paragraph writer already materialized this content.
    // Reuse that same buffer instead of copying it into a second whole record.
    // Only the actual inserted wrapper bytes are new producer demand. Retain
    // the completed content validation and prospective-length checks above.
    if emission.is_some()
        && let Some(work) = work
    {
        work.reserve_inner_xml(raw.len() - (content_end - content_start))?;
    }
    content.splice(0..0, raw[..content_start].iter().copied());
    content.extend_from_slice(&raw[content_end..]);
    debug_assert_eq!(content.len(), length);
    Ok((content, map))
}

/// The byte range of the content of the element `raw`, between the end of
/// its start tag and the start of its end tag.
fn run_wrapper_content_bounds(raw: &[u8]) -> Option<(usize, usize)> {
    let mut reader = Reader::from_reader(raw);
    let mut buffer = Vec::new();
    let Ok(Event::Start(_)) = reader.read_event_into(&mut buffer) else {
        return None;
    };
    let content_start = reader.buffer_position() as usize;
    let content_end = raw.iter().rposition(|byte| *byte == b'<')?;
    (content_start <= content_end).then_some((content_start, content_end))
}

/// The preserved source of a run that holds only an unchanged simple field,
/// with the Word prefixes it was read with.
pub(crate) fn simple_field_source(run: &CT_R) -> Option<(&[u8], &[String])> {
    let [RunContent::Field(field)] = run.content.as_slice() else {
        return None;
    };
    match field.source.as_ref() {
        FieldSource::Parsed {
            form: FieldForm::Simple,
            raw_xml,
            word_prefixes,
            ..
        } if field.is_unchanged() => Some((raw_xml, word_prefixes)),
        _ => None,
    }
}

/// Read the simple field of `run` again from the source `raw`, which
/// [`with_run_wrapper_content`] wrote. Returns false, and changes nothing,
/// when `run` holds no unchanged simple field or `raw` is not one.
pub(crate) fn set_simple_field_source(run: &mut CT_R, raw: &[u8]) -> Result<bool> {
    set_simple_field_source_in(run, raw, None, None)
}

pub(crate) fn set_simple_field_source_in(
    run: &mut CT_R,
    raw: &[u8],
    mapped: Option<&crate::document::WordFieldInput>,
    work: Option<&mut WordOperationWork>,
) -> Result<bool> {
    if let Some(error) = wrapper_resource_failure(mapped, work.as_deref()) {
        return Err(error);
    }
    let Some((_, prefixes)) = simple_field_source(run) else {
        return Ok(false);
    };
    let parsed = parse_simple_field(raw, prefixes, mapped);
    if let Some(error) = wrapper_resource_failure(mapped, work.as_deref()) {
        return Err(error);
    }
    let Some(field) = parsed? else {
        return Ok(false);
    };
    if let Some(mapped) = mapped {
        let [RunContent::Field(previous)] = run.content.as_slice() else {
            return Ok(false);
        };
        let mut registry = mapped
            .registry()
            .lock()
            .expect("field origin registry poisoned");
        let facts = registry.original_for(previous);
        registry.register_forwarded(&field, mapped.projection_parts().0.clone(), facts)?;
    }
    run.content = vec![RunContent::Field(Box::new(field))];
    Ok(true)
}
