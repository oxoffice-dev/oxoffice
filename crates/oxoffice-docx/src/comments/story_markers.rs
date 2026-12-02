//! Comment, bookmark and permission markers of a story: scanning, locating and pairing them.

use super::*;

pub(super) fn word_marker_attribute(
    reader: &NsReader<&[u8]>,
    element: &BytesStart<'_>,
    name: &[u8],
) -> Result<Option<String>> {
    for attribute in element.attributes() {
        let attribute = attribute.map_err(|error| Error::Other(error.to_string()))?;
        let (namespace, local) = reader.resolver().resolve_attribute(attribute.key);
        if local.as_ref() == name
            && matches!(namespace, ResolveResult::Bound(Namespace(uri)) if uri == oxoffice_docx_oxml::namespace::W_NS.as_bytes())
        {
            return Ok(Some(
                attribute
                    .decoded_and_normalized_value(XmlVersion::Implicit1_0, reader.decoder())
                    .map_err(|error| Error::Other(error.to_string()))?
                    .into_owned(),
            ));
        }
    }
    Ok(None)
}

fn scan_story_markers(xml: &[u8], location: &ContentLocation) -> Result<(Vec<StoryMarker>, usize)> {
    let mut reader = NsReader::from_reader(xml);
    reader.config_mut().trim_text(false);
    let mut stack: Vec<(Vec<u8>, bool, Option<usize>)> = Vec::new();
    let mut markers = Vec::<StoryMarker>::new();
    let mut run_index = 0usize;
    let mut buffer = Vec::new();
    loop {
        let before = reader.buffer_position() as usize;
        let (namespace, event) = reader
            .read_resolved_event_into(&mut buffer)
            .map_err(|error| Error::Other(format!("story marker scan failed: {error}")))?;
        let is_word = matches!(namespace, ResolveResult::Bound(Namespace(uri)) if uri == oxoffice_docx_oxml::namespace::W_NS.as_bytes());
        drop(namespace);
        let after = reader.buffer_position() as usize;
        match event {
            Event::Start(ref element) | Event::Empty(ref element) => {
                let local = element.local_name().as_ref().to_vec();
                let hidden = stack.iter().any(|(name, word, _)| {
                    *word
                        && matches!(
                            name.as_slice(),
                            b"del"
                                | b"moveFrom"
                                | b"txbxContent"
                                | b"smartTag"
                                | b"customXml"
                                | b"fldSimple"
                        )
                });
                if is_word && local == b"r" && !hidden {
                    run_index += 1;
                }
                // A comment marker inside tracked deleted or moved-away text
                // sits at the next run boundary of the accepted view, as
                // Google Docs writes a comment on a tracked change; the runs
                // there count for nothing. Other markers there stay hidden,
                // as the bookmark scan of the story text hides them.
                let marker_hidden = stack.iter().any(|(name, word, _)| {
                    *word
                        && matches!(
                            name.as_slice(),
                            b"txbxContent" | b"smartTag" | b"customXml" | b"fldSimple"
                        )
                }) || (hidden
                    && !matches!(local.as_slice(), b"commentRangeStart" | b"commentRangeEnd"));
                let marker = if is_word && !marker_hidden {
                    let id = word_marker_attribute(&reader, element, b"id")?;
                    match local.as_slice() {
                        b"bookmarkStart" | b"bookmarkEnd" => {
                            let id = id.and_then(|id| id.parse().ok()).ok_or_else(|| {
                                Error::Other("bookmark marker has no valid id".to_owned())
                            })?;
                            let name = word_marker_attribute(&reader, element, b"name")?
                                .unwrap_or_default();
                            Some((
                                StoryRangeKind::Bookmark { id, name },
                                local == b"bookmarkStart",
                            ))
                        }
                        b"commentRangeStart" | b"commentRangeEnd" => {
                            let id = id.and_then(|id| id.parse().ok()).ok_or_else(|| {
                                Error::Other("comment marker has no valid id".to_owned())
                            })?;
                            Some((
                                StoryRangeKind::Comment { id },
                                local == b"commentRangeStart",
                            ))
                        }
                        b"permStart" | b"permEnd" => {
                            let id = id.and_then(|id| id.parse().ok()).ok_or_else(|| {
                                Error::Other("permission marker has no valid id".to_owned())
                            })?;
                            let editor = word_marker_attribute(&reader, element, b"ed")?;
                            let group = word_marker_attribute(&reader, element, b"edGrp")?;
                            Some((
                                StoryRangeKind::Permission { id, editor, group },
                                local == b"permStart",
                            ))
                        }
                        b"proofErr" => {
                            let kind = word_marker_attribute(&reader, element, b"type")?;
                            match kind.as_deref() {
                                Some("spellStart") => Some((
                                    StoryRangeKind::Proofing {
                                        kind: "spell".to_owned(),
                                    },
                                    true,
                                )),
                                Some("spellEnd") => Some((
                                    StoryRangeKind::Proofing {
                                        kind: "spell".to_owned(),
                                    },
                                    false,
                                )),
                                Some("gramStart") => Some((
                                    StoryRangeKind::Proofing {
                                        kind: "gram".to_owned(),
                                    },
                                    true,
                                )),
                                Some("gramEnd") => Some((
                                    StoryRangeKind::Proofing {
                                        kind: "gram".to_owned(),
                                    },
                                    false,
                                )),
                                _ => None,
                            }
                        }
                        _ => None,
                    }
                } else {
                    None
                };
                let marker_index = marker.map(|(kind, start)| {
                    markers.push(StoryMarker {
                        kind,
                        start,
                        run_index,
                        span: before..after,
                        location: location.clone(),
                        ordinal: 0,
                    });
                    markers.len() - 1
                });
                if matches!(event, Event::Start(_)) {
                    stack.push((local, is_word, marker_index));
                }
            }
            Event::End(_) => {
                if let Some((_, _, Some(index))) = stack.pop() {
                    markers[index].span.end = after;
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    Ok((markers, run_index))
}

/// What pairs a start with its end: the family and identifier, or the kind of
/// a proofing range, which has no identifier.
fn pairing_key(kind: &StoryRangeKind) -> (u8, i32, &str) {
    match kind {
        StoryRangeKind::Proofing { kind } => (3, 0, kind),
        _ => {
            let (family, id) = marker_identity_key(kind).expect("only proofing has no identity");
            (family, id, "")
        }
    }
}

fn marker_identity_key(kind: &StoryRangeKind) -> Option<(u8, i32)> {
    match kind {
        StoryRangeKind::Bookmark { id, .. } => Some((0, *id)),
        StoryRangeKind::Comment { id } => Some((1, *id)),
        StoryRangeKind::Permission { id, .. } => Some((2, *id)),
        StoryRangeKind::Proofing { .. } => None,
    }
}

/// Namespace closure inserts only into the root opening tag. A marker offset in
/// that closed paragraph, minus the inserted bytes, is its offset in the raw span.
fn story_marker_source_position(
    raw_span: &Range<usize>,
    closed_len: usize,
    marker_start: usize,
) -> Result<usize> {
    let raw_len = raw_span.len();
    if closed_len < raw_len {
        return Err(Error::Other(
            "story marker closure is shorter than its source span".to_owned(),
        ));
    }
    let delta = closed_len - raw_len;
    let offset = marker_start.checked_sub(delta).ok_or_else(|| {
        Error::Other("story marker position is outside its source span".to_owned())
    })?;
    if offset >= raw_len {
        return Err(Error::Other(
            "story marker position is outside its source span".to_owned(),
        ));
    }
    raw_span
        .start
        .checked_add(offset)
        .ok_or_else(|| Error::Other("story marker position is outside its source span".to_owned()))
}

/// Bookmark-start names and identifiers from the projected paragraphs.
///
/// This is the legacy `CT_P` count. It includes starts the marker scan hides,
/// and it does not depend on scanning or pairing those paragraphs.
#[allow(clippy::type_complexity)]
pub(super) fn bookmark_start_names(
    paragraphs: &[(usize, usize, Range<usize>, ContentLocation, Vec<u8>)],
) -> Vec<(String, Option<i32>)> {
    let mut names = Vec::new();
    for (_, _, _, _, xml) in paragraphs {
        if let Ok(paragraph) = CT_P::from_xml_fragment(xml) {
            for marker in paragraph
                .bookmark_markers
                .iter()
                .filter(|marker| marker.is_start())
            {
                if let Some(name) = marker.name() {
                    names.push((name.to_owned(), marker.id()));
                }
            }
        }
    }
    names
}

/// The bookmark starts of the story sources, counted by name.
#[derive(Debug, Default)]
pub(crate) struct BookmarkStartNames {
    /// Every start, one with no end included: the names a new bookmark
    /// cannot take.
    pub(crate) taken: HashMap<String, usize>,
    /// The starts whose identifier has an end somewhere in the sources
    /// (all of them when the end scan fails): the bookmarks a field finds
    /// by name. A start with no end, as LibreOffice writes beside a copied
    /// form field, is no bookmark to Word.
    pub(crate) closed: HashMap<String, usize>,
}

/// The identifiers of every bookmark end of the story sources.
pub(super) fn sources_bookmark_end_ids(sources: &[&[u8]]) -> Result<HashSet<i32>> {
    let mut ids = HashSet::new();
    for source in sources {
        ids.extend(crate::document::source_bookmark_end_ids(source)?);
    }
    Ok(ids)
}

/// The bookmark markers between blocks of each story source.
pub(super) fn sources_block_bookmarks(
    sources: &[&[u8]],
) -> Result<Vec<Vec<crate::document::SourceBlockMarker>>> {
    sources
        .iter()
        .map(|source| crate::document::source_block_bookmarks(source))
        .collect()
}

/// The names of the bookmark starts between the blocks of every story: the
/// markers read as story paragraphs, which the story marker scan places on
/// them.
#[allow(clippy::type_complexity)]
pub(super) fn block_bookmark_start_names(
    paragraphs: &[(usize, usize, Range<usize>, ContentLocation, Vec<u8>)],
    blocks: &[Vec<crate::document::SourceBlockMarker>],
) -> Vec<(String, Option<i32>)> {
    let read = paragraphs
        .iter()
        .map(|(source_index, _, span, _, _)| (*source_index, span.start))
        .collect::<HashSet<_>>();
    let mut names = Vec::new();
    for (source_index, markers) in blocks.iter().enumerate() {
        names.extend(
            markers
                .iter()
                .filter(|marker| marker.start && read.contains(&(source_index, marker.paragraph)))
                .map(|marker| (marker.name.clone(), Some(marker.id))),
        );
    }
    names
}

#[allow(clippy::type_complexity)]
pub(super) fn located_story_markers(
    paragraphs: &[(usize, usize, Range<usize>, ContentLocation, Vec<u8>)],
    blocks: &[Vec<crate::document::SourceBlockMarker>],
) -> Result<(
    Vec<(usize, usize, usize, StoryMarker)>,
    HashMap<(u8, i32), (usize, usize)>,
)> {
    let mut scanned = Vec::with_capacity(paragraphs.len());
    for (_, _, _, location, xml) in paragraphs {
        scanned.push(scan_story_markers(xml, location)?);
    }
    // A bookmark marker between blocks belongs to the paragraph it wraps
    // (`source_block_bookmarks`).
    type BlockMarker = (usize, bool, i32, String);
    let mut leading = vec![Vec::<BlockMarker>::new(); paragraphs.len()];
    let mut trailing = vec![Vec::<BlockMarker>::new(); paragraphs.len()];
    let by_start = paragraphs
        .iter()
        .enumerate()
        .map(|(index, (source_index, _, span, _, _))| ((*source_index, span.start), index))
        .collect::<HashMap<_, _>>();
    for (source_index, markers) in blocks.iter().enumerate() {
        for marker in markers {
            let Some(&index) = by_start.get(&(source_index, marker.paragraph)) else {
                continue;
            };
            let entry = (marker.offset, marker.start, marker.id, marker.name.clone());
            if marker.leading {
                leading[index].push(entry);
            } else {
                trailing[index].push(entry);
            }
        }
    }

    let mut located = Vec::new();
    let mut identity_counts = HashMap::<(u8, i32), (usize, usize)>::new();
    let mut story = None;
    let mut story_sequence = 0usize;
    // Each located marker's story and its place in the source: its own
    // offset for a marker between blocks, its paragraph's start for one
    // inside, whose markers keep their scan order.
    let mut places = Vec::new();
    let mut enumeration = 0usize;
    for (index, ((source_index, _, raw_span, location, xml), (markers, run_count))) in
        paragraphs.iter().zip(scanned).enumerate()
    {
        if story.as_ref() != Some(location.story()) {
            story = Some(location.story().clone());
            story_sequence += 1;
        }
        let block = |(physical, start, id, name): &BlockMarker, run_index: usize| {
            (
                *physical,
                StoryMarker {
                    kind: StoryRangeKind::Bookmark {
                        id: *id,
                        name: if *start { name.clone() } else { String::new() },
                    },
                    start: *start,
                    run_index,
                    span: 0..0,
                    location: location.clone(),
                    ordinal: 0,
                },
            )
        };
        // `true` for a marker inside the paragraph.
        let mut all = leading[index]
            .iter()
            .map(|marker| Ok((block(marker, 0), false)))
            .collect::<Vec<Result<_>>>();
        for marker in markers {
            all.push(
                story_marker_source_position(raw_span, xml.len(), marker.span.start)
                    .map(|physical| ((physical, marker), true)),
            );
        }
        all.extend(
            trailing[index]
                .iter()
                .map(|marker| Ok((block(marker, run_count), false))),
        );
        for entry in all {
            let ((physical, marker), inside) = entry?;
            places.push((
                story_sequence,
                if inside { raw_span.start } else { physical },
            ));
            if let Some(key) = marker_identity_key(&marker.kind) {
                let counts = identity_counts.entry(key).or_default();
                if marker.start {
                    counts.0 += 1;
                } else {
                    counts.1 += 1;
                }
            }
            located.push((*source_index, physical, enumeration, marker));
            enumeration += 1;
        }
    }
    // A marker's ordinal is its rank among the markers of its story in
    // source order, as the marker selection counts them, those between
    // blocks included.
    let mut order = (0..located.len()).collect::<Vec<_>>();
    order.sort_by_key(|index| places[*index]);
    let mut previous_story = None;
    let mut ordinal = 0usize;
    for index in order {
        let (story, _) = places[index];
        if previous_story != Some(story) {
            previous_story = Some(story);
            ordinal = 0;
        }
        located[index].3.ordinal = ordinal;
        ordinal += 1;
    }
    Ok((located, identity_counts))
}

/// `bookmark_end_ids` holds the identifier of every bookmark end of the
/// sources, those the marker scan hides included.
pub(super) fn pair_located_story_markers(
    located: &[(usize, usize, usize, StoryMarker)],
    identity_counts: &HashMap<(u8, i32), (usize, usize)>,
    bookmark_end_ids: &HashSet<i32>,
) -> Result<(Vec<StoryRangeRef>, Vec<StoryRangeKind>)> {
    let mut order: Vec<usize> = (0..located.len()).collect();
    order.sort_by_key(|&index| {
        let (source_index, physical, enumeration, _) = &located[index];
        (*source_index, *physical, *enumeration)
    });
    let mut bookmark_names = HashSet::new();
    let mut bookmark_ids = HashSet::new();
    let mut comment_ids = HashSet::new();
    let mut permission_ids = HashSet::new();
    let mut reserve = |kind: &StoryRangeKind| -> Result<()> {
        if let StoryRangeKind::Bookmark { name, .. } = kind
            && (name.is_empty() || !bookmark_names.insert(name.clone()))
        {
            return Err(Error::Other(
                "bookmark name is missing or duplicated".to_owned(),
            ));
        }
        let unique = match kind {
            StoryRangeKind::Bookmark { id, .. } => bookmark_ids.insert(*id),
            StoryRangeKind::Comment { id } => comment_ids.insert(*id),
            StoryRangeKind::Permission { id, editor, group } => {
                if editor.is_some() == group.is_some() {
                    return Err(Error::Other(
                        "permission start needs one editor or group".to_owned(),
                    ));
                }
                permission_ids.insert(*id)
            }
            StoryRangeKind::Proofing { .. } => true,
        };
        if !unique {
            return Err(Error::Other(
                "paired marker identity is duplicated".to_owned(),
            ));
        }
        Ok(())
    };
    // Word and Google write overlapping ranges with crossing markers, so an
    // end closes the open start of its own identity, not the last one. Proofing
    // ranges have none and nest within their own kind.
    let mut open = HashMap::<(u8, i32, &str), Vec<usize>>::new();
    let mut current_source: Option<(usize, String)> = None;
    let mut ranges = Vec::<(usize, StoryRangeRef)>::new();
    let mut across = Vec::<(u8, i32, StoryRangeKind)>::new();
    for index in order {
        let source_index = located[index].0;
        let part_name = located[index].3.location.story().part_name().to_owned();
        let is_start = located[index].3.start;
        let next_source = (source_index, part_name);
        if current_source.as_ref() != Some(&next_source) {
            if open.values().any(|starts| !starts.is_empty()) {
                return Err(Error::Other(
                    "paired marker crosses a story owner".to_owned(),
                ));
            }
            current_source = Some(next_source);
        }
        // A bookmark start whose identifier has no end anywhere in the
        // sources, as LibreOffice writes beside a copied form field, is no
        // bookmark to Word: it is left out. Its identifier stays taken (the
        // identifier scan reserves every start), and its name too
        // (`add_story_bookmark`). One whose end the scan hides is still
        // refused below.
        if is_start
            && let StoryRangeKind::Bookmark { id, .. } = &located[index].3.kind
            && !bookmark_end_ids.contains(id)
        {
            continue;
        }
        let key = pairing_key(&located[index].3.kind);
        if is_start {
            open.entry(key).or_default().push(index);
            continue;
        }
        let start_index = open
            .get_mut(&key)
            .and_then(Vec::pop)
            .ok_or_else(|| Error::Other("paired marker has an unmatched end".to_owned()))?;
        let start = &located[start_index].3;
        let end = &located[index].3;
        let same_owner = start.location.story() == end.location.story();
        let same_part = start.location.story().part_name() == end.location.story().part_name();
        let start_kind = start.kind.clone();
        let start_location = start.location.clone();
        let start_run_index = start.run_index;
        let start_ordinal = start.ordinal;
        let end_location = end.location.clone();
        let end_run_index = end.run_index;
        let end_ordinal = end.ordinal;
        let end_enumeration = located[index].2;
        if same_owner {
            reserve(&start_kind)?;
            ranges.push((
                end_enumeration,
                StoryRangeRef {
                    kind: start_kind,
                    range: StoryRunRange {
                        start: StoryRunPosition {
                            location: start_location,
                            run_index: start_run_index,
                        },
                        end: StoryRunPosition {
                            location: end_location,
                            run_index: end_run_index,
                        },
                    },
                    start_ordinal,
                    end_ordinal,
                },
            ));
            continue;
        }
        if matches!(start_kind, StoryRangeKind::Proofing { .. }) || !same_part {
            return Err(Error::Other(
                "paired marker crosses a story owner".to_owned(),
            ));
        }
        let Some(identity) = marker_identity_key(&start_kind) else {
            return Err(Error::Other(
                "paired marker crosses a story owner".to_owned(),
            ));
        };
        if identity_counts.get(&identity).copied() != Some((1, 1)) {
            return Err(Error::Other(
                "paired marker identity is duplicated".to_owned(),
            ));
        }
        reserve(&start_kind)?;
        across.push((identity.0, identity.1, start_kind));
    }
    if open.values().any(|starts| !starts.is_empty()) {
        return Err(Error::Other(
            "paired marker has an unmatched start".to_owned(),
        ));
    }
    ranges.sort_by_key(|(enumeration, _)| *enumeration);
    across.sort_by_key(|(family, id, _)| (*family, *id));
    Ok((
        ranges.into_iter().map(|(_, range)| range).collect(),
        across.into_iter().map(|(_, _, kind)| kind).collect(),
    ))
}
