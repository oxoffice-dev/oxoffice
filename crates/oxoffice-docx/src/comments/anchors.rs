//! Where comments are anchored: their marks, their text, and leaving them out.

use super::*;

impl CommentAnchorRead {
    pub(super) fn from_prepared(source: &Document, selected: Option<i32>) -> Result<Self> {
        let ownership = source.comment_owned_graph_at(&source.doc_part_name, None, None)?;
        if let Some(id) = selected
            && !ownership.parents.contains_key(&id)
        {
            return Err(Error::Other(format!("unknown comment {id}")));
        }
        let counts = CommentOwnership::marker_counts(&ownership.markers);
        let located = source.comment_story_range_paragraphs()?;
        let mut values = source.comment_paragraph_read();
        let paragraphs = located
            .into_iter()
            .map(|(flow, offset, location, xml)| {
                let ids = comment_source_markers(&xml)?
                    .into_iter()
                    .map(|marker| marker.id)
                    .collect::<HashSet<_>>();
                let paragraph = values.read(&location, &xml)?;
                Ok((location, paragraph, ids, xml, flow, offset))
            })
            .collect::<Result<Vec<_>>>()?;
        // Physical order: the source, then the offset in it.
        let order = |index: &usize| (paragraphs[*index].4.0, paragraphs[*index].5);
        let mut marker_paragraphs = HashMap::<i32, Vec<usize>>::new();
        // A range runs through one flow, the paragraphs of one story owner and
        // of the table cells it holds, in physical order.
        let mut flow_paragraphs = HashMap::<(usize, usize), Vec<usize>>::new();
        for (index, (_, _, ids, _, flow, _)) in paragraphs.iter().enumerate() {
            flow_paragraphs.entry(*flow).or_default().push(index);
            for &id in ids {
                marker_paragraphs.entry(id).or_default().push(index);
            }
        }
        for indexes in flow_paragraphs
            .values_mut()
            .chain(marker_paragraphs.values_mut())
        {
            indexes.sort_by_key(order);
        }
        Ok(Self {
            ownership,
            counts,
            paragraphs,
            marker_paragraphs,
            flow_paragraphs,
        })
    }

    pub(super) fn project(&self, id: i32) -> Result<(Option<StoryRunRange>, Option<String>)> {
        let order = |index: &usize| (self.paragraphs[*index].4.0, self.paragraphs[*index].5);
        let count = self.counts.get(&id).copied().unwrap_or_default();
        if count == [0; 3] {
            return Ok((None, None));
        }
        if count == [0, 0, 1] {
            return Ok((None, Some(String::new())));
        }
        if count[0] != 1 || count[1] != 1 || count[2] > 1 {
            return Err(Error::Other(format!(
                "comment {id} has duplicate or unmatched source markers"
            )));
        }
        let mut start = None::<StoryRunPosition>;
        let mut end = None::<StoryRunPosition>;
        let mut open = false;
        let mut text = String::new();
        let mut first_paragraph = None;
        for &index in self.marker_paragraphs.get(&id).into_iter().flatten() {
            let (_, _, _, xml, _, _) = &self.paragraphs[index];
            let (_, _, first, last) = CT_P::accepted_comment_source_projection(xml, id, false)?;
            if first.is_some() || last.is_some() {
                first_paragraph = Some(index);
                break;
            }
        }
        let first_paragraph = first_paragraph.ok_or_else(|| Error::Other(format!(
            "comment {id} source cannot be projected faithfully on the existing accepted run axis"
        )))?;
        let flow = &self.flow_paragraphs[&self.paragraphs[first_paragraph].4];
        let offset = flow
            .binary_search_by_key(&order(&first_paragraph), order)
            .expect("registered flow paragraph");
        for &index in &flow[offset..] {
            let (location, paragraph, ids, xml, _, _) = &self.paragraphs[index];
            let was_open = open;
            let (contribution, next_open, first, last) = if ids.contains(&id) {
                CT_P::accepted_comment_source_projection(xml, id, open)?
            } else {
                (paragraph.accepted_text(), open, None, None)
            };
            if let Some(index) = first {
                if start.is_some() {
                    return Err(Error::Other(format!(
                        "comment {id} has duplicate projected starts"
                    )));
                }
                start = Some(StoryRunPosition {
                    location: location.clone(),
                    run_index: index,
                });
            }
            if was_open || first.is_some() {
                if was_open {
                    text.push('\n');
                }
                text.push_str(&contribution);
            }
            if let Some(index) = last {
                if end.is_some() {
                    return Err(Error::Other(format!(
                        "comment {id} has duplicate projected ends"
                    )));
                }
                end = Some(StoryRunPosition {
                    location: location.clone(),
                    run_index: index,
                });
            }
            open = next_open;
            if end.is_some() {
                break;
            }
        }
        match (start, end) {
            (Some(start), Some(end)) if !open => {
                Ok((Some(StoryRunRange { start, end }), Some(text)))
            }
            (None, _) => Err(Error::Other(format!(
                "comment {id} source cannot be projected faithfully on the existing accepted run axis"
            ))),
            _ => Err(Error::Other(format!(
                "comment {id} range has no ordered end in the same story or its table cells"
            ))),
        }
    }

    pub(super) fn reply_boundary(
        &self,
        parent_id: i32,
        parent: &StoryRunRange,
    ) -> Result<(crate::StoryId, StoryRunPosition)> {
        let no_range = || Error::Other(format!("comment id {parent_id} has no range to reply to"));
        let story = parent.start.location.story().clone();
        let inventory = &self.ownership.markers;
        let mut counts = [0usize; 3];
        for (part, markers) in inventory {
            for marker in markers.iter().filter(|marker| marker.id == parent_id) {
                if part != story.part_name() {
                    return Err(no_range());
                }
                counts[marker.family] += 1;
            }
        }
        if counts != [1, 1, 1] || parent.end.location.story() != &story {
            return Err(no_range());
        }
        let markers = inventory.get(story.part_name()).ok_or_else(no_range)?;
        let parent_end = markers
            .iter()
            .find(|marker| marker.id == parent_id && marker.family == 1)
            .ok_or_else(no_range)?;
        let parent_reference = markers
            .iter()
            .find(|marker| marker.id == parent_id && marker.family == 2)
            .ok_or_else(no_range)?;
        if parent_end.span.end > parent_reference.span.start {
            return Err(no_range());
        }
        let mut reference = None;
        for (location, paragraph, _, _, _, _) in &self.paragraphs {
            if location.story() != &story {
                continue;
            }
            for (index, path) in paragraph.accepted_run_paths().iter().enumerate() {
                let run = paragraph.accepted_run(path).ok_or_else(no_range)?;
                if !run.content.iter().any(|content| match content {
                    RunContent::CommentReference { id, .. } => *id == parent_id,
                    _ => false,
                }) {
                    continue;
                }
                if reference.is_some()
                    || location != &parent.end.location
                    || index != parent.end.run_index
                {
                    return Err(no_range());
                }
                if !reply_reference_has_only_metadata(run, parent_id)? {
                    return Err(no_range());
                }
                reference = Some(StoryRunPosition {
                    location: location.clone(),
                    run_index: index + 1,
                });
            }
        }
        let end = reference.ok_or_else(no_range)?;
        Ok((story, end))
    }
}

/// `xml` without the range marks and references of the comments `ids`, as
/// the staged removal drains them: a reference with its run when the run
/// holds nothing else.
pub(super) fn without_comment_marks(xml: &[u8], ids: &HashSet<i32>) -> Result<Vec<u8>> {
    let mut ranges = comment_source_markers(xml)?
        .into_iter()
        .filter(|marker| ids.contains(&marker.id))
        .map(|marker| marker.empty_run.unwrap_or(marker.span))
        .collect::<Vec<_>>();
    ranges.sort_by_key(|range| range.start);
    ranges.dedup();
    let mut outer = Vec::<Range<usize>>::new();
    for range in ranges {
        if let Some(previous) = outer.last() {
            if range.end <= previous.end {
                continue;
            }
            if range.start < previous.end {
                return Err(Error::Other(
                    "comment removal spans overlap ambiguously".into(),
                ));
            }
        }
        outer.push(range);
    }
    let mut drained = xml.to_vec();
    for range in outer.into_iter().rev() {
        drained.drain(range);
    }
    // A control that held nothing but those marks goes with them.
    without_newly_emptied_controls(xml, drained)
}

pub(crate) fn comment_source_markers(xml: &[u8]) -> Result<Vec<CommentSourceMarker>> {
    let mut reader = NsReader::from_reader(xml);
    reader.config_mut().trim_text(false);
    let mut buffer = Vec::new();
    let mut markers = Vec::new();
    let mut preceding_run: Option<(usize, usize, Vec<u8>)> = None;
    loop {
        let start = reader.buffer_position() as usize;
        let event = reader
            .read_event_into(&mut buffer)
            .map_err(|error| Error::Other(error.to_string()))?;
        let empty = matches!(event, Event::Empty(_));
        match event {
            Event::Start(element) | Event::Empty(element) => {
                let preceding = preceding_run.take();
                let end = reader.buffer_position() as usize;
                let (namespace, local) = reader.resolver().resolve_element(element.name());
                if matches!(namespace, ResolveResult::Bound(Namespace(uri)) if uri == oxoffice_docx_oxml::namespace::W_NS.as_bytes())
                {
                    if local.as_ref() == b"r"
                        && !empty
                        && element.attributes().all(|attribute| {
                            attribute.is_ok_and(|attribute| {
                                attribute.key.as_ref() == b"xmlns"
                                    || attribute.key.as_ref().starts_with(b"xmlns:")
                            })
                        })
                    {
                        preceding_run = Some((start, end, element.name().as_ref().to_vec()));
                    }
                    // Word styles a comment mark: run properties before the
                    // reference still leave a run holding nothing else.
                    if local.as_ref() == b"rPr"
                        && let Some((run_start, run_end, name)) = preceding.as_ref()
                        && *run_end == start
                    {
                        if !empty {
                            reader
                                .read_to_end_into(element.name(), &mut Vec::new())
                                .map_err(|error| Error::Other(error.to_string()))?;
                        }
                        preceding_run =
                            Some((*run_start, reader.buffer_position() as usize, name.clone()));
                    }
                    let family = match local.as_ref() {
                        b"commentRangeStart" => Some(0),
                        b"commentRangeEnd" => Some(1),
                        b"commentReference" => Some(2),
                        _ => None,
                    };
                    if let Some(family) = family {
                        let mut ids = 0;
                        for attribute in element.attributes() {
                            let attribute =
                                attribute.map_err(|error| Error::Other(error.to_string()))?;
                            let (namespace, local) =
                                reader.resolver().resolve_attribute(attribute.key);
                            if local.as_ref() == b"id"
                                && matches!(namespace, ResolveResult::Bound(Namespace(uri)) if uri == oxoffice_docx_oxml::namespace::W_NS.as_bytes())
                            {
                                ids += 1;
                            }
                        }
                        if ids != 1 {
                            return Err(Error::Other(
                                "comment marker has missing or ambiguous qualified id".into(),
                            ));
                        }
                        let id = word_marker_attribute(&reader, &element, b"id")?
                            .and_then(|id| id.parse::<i32>().ok())
                            .ok_or_else(|| {
                                Error::Other("comment marker has an invalid qualified id".into())
                            })?;
                        if !empty {
                            reader
                                .read_to_end_into(element.name(), &mut Vec::new())
                                .map_err(|error| Error::Other(error.to_string()))?;
                        }
                        let marker_end = reader.buffer_position() as usize;
                        let empty_run = preceding.and_then(|(run_start, run_end, name)| {
                            let mut close = b"</".to_vec();
                            close.extend(name);
                            close.push(b'>');
                            (family == 2
                                && run_end == start
                                && xml.get(marker_end..marker_end + close.len())
                                    == Some(close.as_slice()))
                            .then_some(run_start..marker_end + close.len())
                        });
                        markers.push(CommentSourceMarker {
                            id,
                            family,
                            span: start..marker_end,
                            empty_run,
                        });
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    Ok(markers)
}

impl Document {
    /// Return a selected comment's exact accepted-view run range.
    /// Unknown or malformed ownership and unrepresentable endpoints are errors.
    /// Known orphans and reference-only points have no paired range. A range
    /// may run from one table cell into a later cell of the same story, or
    /// between a table cell and the story around its table, so its two ends
    /// are then in different story owners.
    pub fn comment_anchor(&self, id: i32) -> Result<Option<StoryRunRange>> {
        Ok(self
            .comment_anchor_snapshots_selected(Some(id))?
            .remove(&id)
            .ok_or_else(|| Error::Other(format!("unknown comment {id}")))??
            .0)
    }

    /// Return accepted span text, empty for a reference-only point and absent
    /// for a known orphan or a reply without its own source markers. One
    /// newline separates two paragraphs, table cells included.
    pub fn comment_anchor_text(&self, id: i32) -> Result<Option<String>> {
        Ok(self
            .comment_anchor_snapshots_selected(Some(id))?
            .remove(&id)
            .ok_or_else(|| Error::Other(format!("unknown comment {id}")))??
            .1)
    }

    /// Build checked owned anchor snapshots with one source inventory for listings.
    ///
    /// A failure of the document, such as its comment ownership, fails the
    /// whole listing. One comment that cannot be read fails this strict
    /// listing too. [`Self::comment_anchor_snapshot_results`] keeps that
    /// comment's error and still returns the others.
    #[doc(hidden)]
    #[allow(clippy::type_complexity)] // Concrete shared range and text listing contract.
    pub fn comment_anchor_snapshots(
        &self,
    ) -> Result<BTreeMap<i32, (Option<StoryRunRange>, Option<String>)>> {
        self.comment_anchor_snapshot_results()?
            .into_iter()
            .map(|(id, snapshot)| Ok((id, snapshot?)))
            .collect()
    }

    /// Same inventory as [`Self::comment_anchor_snapshots`], with each
    /// comment's own projection result. An ownership or inventory failure
    /// still fails the whole map.
    #[doc(hidden)]
    #[allow(clippy::type_complexity)] // Per-comment projection beside the strict listing.
    pub fn comment_anchor_snapshot_results(
        &self,
    ) -> Result<BTreeMap<i32, Result<(Option<StoryRunRange>, Option<String>)>>> {
        self.comment_anchor_snapshots_selected(None)
    }

    #[allow(clippy::type_complexity)] // Same concrete payload as the public batch accessor.
    fn comment_anchor_snapshots_selected(
        &self,
        selected: Option<i32>,
    ) -> Result<BTreeMap<i32, Result<(Option<StoryRunRange>, Option<String>)>>> {
        let mut source = self.clone_for_staging();
        source.flush_to_package()?;
        let read = CommentAnchorRead::from_prepared(&source, selected)?;
        Ok(read
            .ownership
            .parents
            .keys()
            .filter(|id| selected.is_none_or(|selected| selected == **id))
            .map(|&id| (id, read.project(id)))
            .collect())
    }

    /// Omit only qualified marker spans, retaining mixed runs and opaque siblings.
    pub(crate) fn omit_comment_markers(xml: &[u8]) -> Result<Vec<u8>> {
        let edits = Self::omit_comment_marker_edits(xml)?;
        let mut result = xml.to_vec();
        for (start, end, _) in edits {
            result.drain(start..end);
        }
        Ok(result)
    }

    pub(crate) fn omit_comment_marker_edits(xml: &[u8]) -> Result<Vec<(usize, usize, Vec<u8>)>> {
        let markers = comment_source_markers(xml)?;
        let mut edits = Vec::new();
        for marker in markers.into_iter().rev() {
            let mut reader =
                oxoffice_core::xml_reader::Reader::from_reader(&xml[marker.span.clone()]);
            if matches!(
                reader
                    .read_event()
                    .map_err(|error| Error::Other(error.to_string()))?,
                Event::Start(_)
            ) && !matches!(
                reader
                    .read_event()
                    .map_err(|error| Error::Other(error.to_string()))?,
                Event::End(_)
            ) {
                return Err(Error::Other(format!(
                    "cannot omit comment {} with opaque marker content",
                    marker.id
                )));
            }
            edits.push((marker.span.start, marker.span.end, Vec::new()));
        }
        Ok(edits)
    }
}
