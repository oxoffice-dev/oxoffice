//! Replies and resolved threads.

use super::*;

impl Document {
    /// Add a reply linked to the selected comment's last paragraph, dated
    /// now. Each line of `text` becomes one paragraph of the reply.
    pub fn reply_to(&mut self, parent_id: i32, author: &str, text: &str) -> Result<i32> {
        self.reply_to_with_initials(parent_id, author, None, text, CommentDate::Now)
    }

    /// Add a reply linked to the selected comment's last paragraph, dated as
    /// `date` says. Each line of `text` becomes one paragraph of the reply.
    pub fn reply_to_with_date(
        &mut self,
        parent_id: i32,
        author: &str,
        text: &str,
        date: CommentDate<'_>,
    ) -> Result<i32> {
        self.reply_to_with_initials(parent_id, author, None, text, date)
    }

    /// Add a reply with optional author initials, dated as `date` says.
    ///
    /// The reply has its own crossing range around the selected parent's text
    /// and reference. A parent without a projectable range/reference refuses.
    pub fn reply_to_with_initials(
        &mut self,
        parent_id: i32,
        author: &str,
        initials: Option<&str>,
        text: &str,
        date: CommentDate<'_>,
    ) -> Result<i32> {
        reject_non_xml_comment(author, initials, text)?;
        let date = date.resolve()?;
        let date = date.as_deref();
        // Decided before any edit: a parent whose marks are direct children
        // of direct body paragraphs is answered in place, any other on the
        // staged route.
        let Some(marks) = self.reply_marks_in_body(parent_id) else {
            return self.reply_to_with_initials_staged(parent_id, author, initials, text, date);
        };
        let slots = marks.slots();
        let mut units = slots
            .iter()
            .map(|&slot| crate::EditUnit::BodyBlocks { slot, count: 1 })
            .collect::<Vec<_>>();
        // The flush of pending typed notes and comments writes their parts.
        units.extend([
            crate::EditUnit::Comments,
            crate::EditUnit::Footnotes,
            crate::EditUnit::Styles,
            crate::EditUnit::Parts,
        ]);
        let savable_before = self.body_known_savable();
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = self.edit_in_place(&units, |document| {
            let id = document.reply_to_in_place(&marks, parent_id, author, initials, text, date)?;
            document.flush_dirty_related_story_models()?;
            Ok(id)
        });
        if result.is_ok() {
            self.keep_body_savable_after_typed_edits(slots, savable_before);
        }
        #[cfg(debug_assertions)]
        self.assert_in_place_matches_staged_declarations_aside(before, &result, |staged| {
            staged.reply_to_with_initials_staged(parent_id, author, initials, text, date)
        });
        result
    }

    /// The direct body slots a reply to `parent_id` writes its marks in, in
    /// ascending order, when [`Self::reply_to_with_initials`] answers it in
    /// place; `None` when it takes the staged route.
    #[doc(hidden)]
    pub fn reply_in_place_slots(&self, parent_id: i32) -> Option<Vec<usize>> {
        self.reply_marks_in_body(parent_id)
            .map(|marks| marks.slots())
    }

    /// Where a reply to `parent_id` writes its marks when the parent's
    /// start, end and reference run are direct children of direct body
    /// paragraphs, found by a walk of the body's typed blocks and read on
    /// those paragraphs alone: the reply starts where the parent starts and
    /// ends after the parent's reference run, as
    /// [`Self::anchor_reply_crossing`] places it. `None`, for the staged
    /// route, for any other shape: a parent in another story, a table cell,
    /// a block control, a hyperlink, a control or a raw fragment, a parent
    /// without a single start, end and reference, a reference that does not
    /// follow the end, and marks that cannot be written as the staged route
    /// writes them (checked on copies of the paragraphs).
    fn reply_marks_in_body(&self, parent_id: i32) -> Option<ReplyMarks> {
        self.comments
            .as_ref()?
            .comments
            .iter()
            .any(|comment| comment.id == parent_id)
            .then_some(())?;
        if self.unsavable_body_edit().is_some() || self.story_parts_hold_comment_id(parent_id)? {
            return None;
        }
        let hits = self.body_slots_counting_comment_references(&HashSet::from([parent_id]));
        if hits.is_empty() || hits.len() > 2 || hits.iter().any(|(hit, _)| hit.raw) {
            return None;
        }
        let (mut start, mut end, mut reference) = (None, None, None);
        for (hit, typed) in &hits {
            let BodyContent::Paragraph(paragraph) = self.document.body.content.get(hit.slot)?
            else {
                return None;
            };
            let mut direct = 0;
            for marker in &paragraph.comment_ranges {
                match marker {
                    CommentRangeMarker::Start { id, .. } if *id == parent_id => {
                        start.replace(hit.slot).is_none().then_some(())?;
                        direct += 1;
                    }
                    CommentRangeMarker::End { id, .. } if *id == parent_id => {
                        end.replace(hit.slot).is_none().then_some(())?;
                        direct += 1;
                    }
                    _ => {}
                }
            }
            for run in &paragraph.runs {
                for content in &run.content {
                    if matches!(content, RunContent::CommentReference { id, .. } if *id == parent_id)
                    {
                        reference.replace(hit.slot).is_none().then_some(())?;
                        direct += 1;
                    }
                }
            }
            // A mark the walk found outside the paragraph's direct children.
            if direct != *typed {
                return None;
            }
        }
        let (start_slot, end_slot) = (start?, end?);
        if reference != Some(end_slot) || start_slot > end_slot {
            return None;
        }
        let paragraph = |slot: usize| match &self.document.body.content[slot] {
            BodyContent::Paragraph(paragraph) => paragraph.as_ref(),
            _ => unreachable!("hit slots are paragraphs"),
        };
        // The accepted run axis the staged route reads the parent on.
        let (start_run, end_run) = if start_slot == end_slot {
            match paragraph(start_slot)
                .accepted_comment_projection(parent_id, false)
                .ok()?
            {
                (_, false, Some(start), Some(end)) => (start, end),
                _ => return None,
            }
        } else {
            let (start, end) = (
                paragraph(start_slot)
                    .accepted_comment_projection(parent_id, false)
                    .ok()?,
                paragraph(end_slot)
                    .accepted_comment_projection(parent_id, true)
                    .ok()?,
            );
            match (start, end) {
                ((_, true, Some(start), None), (_, false, None, Some(end))) => (start, end),
                _ => return None,
            }
        };
        // The reference run is the accepted run the parent's range ends
        // before, and holds the reference alone.
        let last = paragraph(end_slot);
        let mut found = None;
        for (index, path) in last.accepted_run_paths().iter().enumerate() {
            let run = last.accepted_run(path)?;
            if run.content.iter().any(
                |content| matches!(content, RunContent::CommentReference { id, .. } if *id == parent_id),
            ) {
                found.replace((index, run)).is_none().then_some(())?;
            }
        }
        let (index, run) = found?;
        if index != end_run || !reply_reference_has_only_metadata(run, parent_id).ok()? {
            return None;
        }
        let marks = ReplyMarks {
            start_slot,
            end_slot,
            start_run,
            end_run: end_run + 1,
        };
        // The marks of a reply whose id no mark of these paragraphs uses.
        let used = |id: i32| {
            [start_slot, end_slot].iter().any(|slot| {
                paragraph(*slot).comment_ranges.iter().any(|marker| {
                    let (CommentRangeMarker::Start { id: found, .. }
                    | CommentRangeMarker::End { id: found, .. }) = marker;
                    *found == id
                })
            })
        };
        let probe = (0..=i32::MAX).rev().find(|id| !used(*id))?;
        self.reply_marked_paragraphs(&marks, parent_id, probe, "CommentReference")
            .ok()?;
        Some(marks)
    }

    /// The paragraphs of `marks` with the marks of reply `id` written as
    /// [`Self::anchor_reply_crossing`] and
    /// [`Self::style_written_comment_reference`] write them: the range
    /// anchored on the accepted run axis with its reference run after the
    /// end, the start moved just after the parent's start, the reference
    /// run styled `style`.
    fn reply_marked_paragraphs(
        &self,
        marks: &ReplyMarks,
        parent_id: i32,
        id: i32,
        style: &str,
    ) -> Result<Vec<(usize, CT_P)>> {
        let paragraph = |slot: usize| match self.document.body.content.get(slot) {
            Some(BodyContent::Paragraph(paragraph)) => Ok(paragraph.as_ref().clone()),
            _ => Err(Error::Other(format!(
                "comment id {parent_id} has no range to reply to"
            ))),
        };
        let anchor = RangeAnchor::Comment(id);
        let label = "comment reply";
        let mut first = paragraph(marks.start_slot)?;
        let mut written = if marks.start_slot == marks.end_slot {
            anchor_paragraph_range(
                &mut first,
                Some(marks.start_run),
                Some(marks.end_run),
                anchor,
                label,
            )?;
            vec![(marks.start_slot, first)]
        } else {
            let mut last = paragraph(marks.end_slot)?;
            anchor_paragraph_range(&mut first, Some(marks.start_run), None, anchor, label)?;
            anchor_paragraph_range(&mut last, None, Some(marks.end_run), anchor, label)?;
            vec![(marks.start_slot, first), (marks.end_slot, last)]
        };
        if !written[0].1.place_comment_start_after(id, parent_id) {
            return Err(Error::Other(format!(
                "comment id {parent_id} has no range to reply to"
            )));
        }
        let last = written.len() - 1;
        style_comment_reference(&mut written[last].1, id, style)?;
        Ok(written)
    }

    /// The in-place half of [`Self::reply_to_with_initials`], inside its
    /// open edit: the reply's marks written in the paragraphs of `marks`,
    /// then the reply as the staged route defines it.
    fn reply_to_in_place(
        &mut self,
        marks: &ReplyMarks,
        parent_id: i32,
        author: &str,
        initials: Option<&str>,
        text: &str,
        date: Option<&str>,
    ) -> Result<i32> {
        validate_comment_date(date)?;
        let parent_index = self.reply_parent_index(parent_id)?;
        let id = self.identifiers.reserve_comment_id()?;
        let styles = self.prepare_comment_authoring()?;
        for (slot, paragraph) in self.reply_marked_paragraphs(marks, parent_id, id, &styles.1)? {
            self.replace_body_block_in_place(slot, BodyContent::Paragraph(Box::new(paragraph)))?;
        }
        self.push_reply_definition(parent_index, id, author, initials, text, date, &styles)?;
        Ok(id)
    }

    /// The staged route of [`Self::reply_to_with_initials`], its debug
    /// oracle and its route for every parent not taken in place.
    fn reply_to_with_initials_staged(
        &mut self,
        parent_id: i32,
        author: &str,
        initials: Option<&str>,
        text: &str,
        date: Option<&str>,
    ) -> Result<i32> {
        let mut candidate = self.clone_for_staging();
        let id = candidate.reply_to_staged(parent_id, author, initials, text, date)?;
        candidate.flush_dirty_related_story_models()?;
        self.commit_staged_mutation(candidate);
        Ok(id)
    }

    fn reply_parent_index(&self, parent_id: i32) -> Result<usize> {
        self.comments
            .as_ref()
            .and_then(|comments| {
                comments
                    .comments
                    .iter()
                    .position(|item| item.id == parent_id)
            })
            .ok_or_else(|| Error::Other(format!("comment id {parent_id} does not exist")))
    }

    fn reply_to_staged(
        &mut self,
        parent_id: i32,
        author: &str,
        initials: Option<&str>,
        text: &str,
        date: Option<&str>,
    ) -> Result<i32> {
        validate_comment_date(date)?;
        let parent_index = self.reply_parent_index(parent_id)?;
        let (id, story) = self.anchor_reply_crossing(parent_id, None)?;
        let styles = self.prepare_comment_authoring()?;
        self.style_written_comment_reference(&story, id, &styles.1)?;
        self.push_reply_definition(parent_index, id, author, initials, text, date, &styles)?;
        Ok(id)
    }

    /// Define reply `id` to the comment at `parent_index`, whose marks are
    /// written: its paragraphs styled with `styles`, the paragraph ids that
    /// link it to its parent, its comments and extended comments entries
    /// (the last of their parts), and the models and relationships they
    /// need.
    #[allow(clippy::too_many_arguments)]
    fn push_reply_definition(
        &mut self,
        parent_index: usize,
        id: i32,
        author: &str,
        initials: Option<&str>,
        text: &str,
        date: Option<&str>,
        styles: &(String, String),
    ) -> Result<()> {
        let existing_parent_para_id = last_para_id(
            &self
                .comments
                .as_ref()
                .expect("parent lookup proved the model exists")
                .comments[parent_index],
        )
        .map(str::to_owned);
        let mut occupied =
            occupied_para_ids(self.comments.as_ref(), self.comments_extended.as_ref());
        let parent_para_id = match existing_parent_para_id {
            Some(para_id) => para_id,
            None => allocate_para_id_from_occupied(&mut occupied)?,
        };
        let (paragraphs, paragraph_ids, para_id) =
            comment_text_paragraphs(text, &mut occupied, styles)?;
        self.ensure_comment_models()?;
        self.ensure_comment_relationships()?;

        let comments = self.comments.as_mut().expect("model was initialized");
        let parent = &mut comments.comments[parent_index];
        if parent.paragraphs.is_empty() {
            parent.paragraphs.push(CT_P::new());
        }
        if parent.paragraph_ids.len() < parent.paragraphs.len() {
            parent.paragraph_ids.resize(parent.paragraphs.len(), None);
        }
        parent.paragraph_ids[parent.paragraphs.len() - 1] = Some(parent_para_id.clone());
        comments.comments.push(CT_Comment {
            id,
            author: Some(author.to_owned()),
            date: date.map(str::to_owned),
            initials: initials.map(str::to_owned),
            paragraphs,
            paragraph_ids,
            extra_attributes: Vec::new(),
            extra_xml: Vec::new(),
        });

        let extended = self
            .comments_extended
            .as_mut()
            .expect("model was initialized");
        if extended
            .comments
            .iter()
            .all(|entry| entry.para_id != parent_para_id)
        {
            extended.comments.push(CT_CommentEx {
                para_id: parent_para_id.clone(),
                para_id_parent: None,
                done: Some(false),
                extra_attributes: Vec::new(),
            });
        }
        // Threads are flat: a reply to a reply names the thread's root, as
        // Word rewrites it (W11), and takes the thread's state (W10).
        let root_para_id = thread_root_para_id(self.comments.as_ref(), extended, &parent_para_id);
        let done = extended
            .comments
            .iter()
            .find(|entry| entry.para_id == root_para_id)
            .map_or(Some(false), |root| Some(root.done.unwrap_or(false)));
        extended.comments.push(CT_CommentEx {
            para_id: para_id.clone(),
            para_id_parent: Some(root_para_id),
            done,
            extra_attributes: Vec::new(),
        });
        self.push_comment_companions(&para_id, author, date)?;
        self.comments_dirty = true;
        self.invalidate_layout();
        Ok(())
    }

    /// Reuse checked story endpoints, extending the reply through the parent's
    /// reference run. Physical start adjacency is then enforced in that same
    /// owner without moving or rewriting any intervening producer payload.
    /// A new reply reserves its id once the parent proves projectable, while
    /// a reply moving with its thread keeps `existing`. Returns the reply id
    /// and the story that now holds its markers.
    pub(super) fn anchor_reply_crossing(
        &mut self,
        parent_id: i32,
        existing: Option<i32>,
    ) -> Result<(i32, crate::StoryId)> {
        let no_range = || Error::Other(format!("comment id {parent_id} has no range to reply to"));
        self.flush_to_package()?;
        let read = CommentAnchorRead::from_prepared(self, Some(parent_id))?;
        let parent = read.project(parent_id)?.0.ok_or_else(no_range)?;
        let (story, end) = read.reply_boundary(parent_id, &parent)?;
        drop(read);
        let id = match existing {
            Some(id) => id,
            None => self.identifiers.reserve_comment_id()?,
        };
        self.anchor_story_range(
            &StoryRunRange {
                start: parent.start,
                end,
            },
            RangeAnchor::Comment(id),
            "comment reply",
            false,
        )?;
        let (mut xml, owner) = self
            .refreshed_story_owner_span(&story)?
            .ok_or_else(no_range)?;
        let markers = comment_source_markers(&xml)?;
        let selected = |selected_id| {
            markers.iter().find(|marker| {
                marker.id == selected_id && marker.family == 0 && owner.contains(&marker.span.start)
            })
        };
        let parent_start = selected(parent_id).ok_or_else(no_range)?.span.clone();
        let reply_start = selected(id).ok_or_else(no_range)?.span.clone();
        if parent_start.end != reply_start.start {
            let marker = xml[reply_start.clone()].to_vec();
            let destination = parent_start.end
                - if reply_start.end <= parent_start.start {
                    reply_start.len()
                } else {
                    0
                };
            xml.drain(reply_start);
            xml.splice(destination..destination, marker);
            self.write_story_part(story.part_name(), xml)?;
        }
        Ok((id, story))
    }

    /// Set or clear the resolved state for a comment.
    pub fn resolve_comment(&mut self, id: i32, resolved: bool) -> Result<bool> {
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = self.edit_in_place(&[crate::EditUnit::Comments], |document| {
            let updated = document.resolve_comment_staged(id, resolved)?;
            if updated {
                document.flush_dirty_related_story_models()?;
            }
            Ok(updated)
        });
        #[cfg(debug_assertions)]
        self.assert_in_place_matches_staged(before, &result, |staged| {
            staged.resolve_comment_on_a_copy(id, resolved)
        });
        result
    }

    /// The staged route of [`Self::resolve_comment`], the debug oracle of
    /// its in-place edit.
    #[cfg(debug_assertions)]
    fn resolve_comment_on_a_copy(&mut self, id: i32, resolved: bool) -> Result<bool> {
        let mut candidate = self.clone_for_staging();
        let updated = candidate.resolve_comment_staged(id, resolved)?;
        if updated {
            candidate.flush_dirty_related_story_models()?;
            self.commit_staged_mutation(candidate);
        }
        Ok(updated)
    }

    fn resolve_comment_staged(&mut self, id: i32, resolved: bool) -> Result<bool> {
        let Some(comment_index) = self
            .comments
            .as_ref()
            .and_then(|comments| comments.comments.iter().position(|item| item.id == id))
        else {
            return Ok(false);
        };
        let existing_para_id = last_para_id(
            &self
                .comments
                .as_ref()
                .expect("comment lookup proved the model exists")
                .comments[comment_index],
        )
        .map(str::to_owned);
        let para_id = match existing_para_id {
            Some(para_id) => para_id,
            None => allocate_para_id(self.comments.as_ref(), self.comments_extended.as_ref())?,
        };
        self.ensure_comment_models()?;
        self.ensure_comment_relationships()?;
        let comment = &mut self
            .comments
            .as_mut()
            .expect("model was initialized")
            .comments[comment_index];
        if comment.paragraphs.is_empty() {
            comment.paragraphs.push(CT_P::new());
        }
        if comment.paragraph_ids.len() < comment.paragraphs.len() {
            comment.paragraph_ids.resize(comment.paragraphs.len(), None);
        }
        let last = comment.paragraphs.len() - 1;
        comment.paragraph_ids[last] = Some(para_id.clone());
        let extended = self
            .comments_extended
            .as_mut()
            .expect("model was initialized");
        let root_para_id = thread_root_para_id(self.comments.as_ref(), extended, &para_id);
        if extended
            .comments
            .iter()
            .all(|entry| entry.para_id != root_para_id)
        {
            extended.comments.push(CT_CommentEx {
                para_id: root_para_id.clone(),
                para_id_parent: None,
                done: None,
                extra_attributes: Vec::new(),
            });
        }
        // The whole thread, as Word saves a resolved thread (W10).
        let thread = extended
            .comments
            .iter()
            .map(|entry| {
                thread_root_para_id(self.comments.as_ref(), extended, &entry.para_id)
                    == root_para_id
            })
            .collect::<Vec<_>>();
        for (entry, in_thread) in extended.comments.iter_mut().zip(thread) {
            if in_thread {
                entry.done = Some(resolved);
            }
        }
        self.comments_dirty = true;
        self.invalidate_layout();
        Ok(true)
    }
}

/// The `w14:paraId` of the comment's last paragraph, which keys its
/// `w15:commentEx` entry and names it as a reply's `w15:paraIdParent`.
pub(super) fn last_para_id(comment: &CT_Comment) -> Option<&str> {
    let last = comment.paragraphs.len().checked_sub(1)?;
    comment.paragraph_ids.get(last)?.as_deref()
}

/// Every `w14:paraId` of the comment. Identifiers are unique, so a parent
/// link naming any of them, as older producers wrote, still finds it.
pub(super) fn para_ids(comment: &CT_Comment) -> impl Iterator<Item = &str> {
    comment.paragraph_ids.iter().filter_map(Option::as_deref)
}

/// Prove the whole selected reference run adds no unrelated payload. The
/// existing writer supplies retained namespace context for raw empty Word Text,
/// which the preservation parser keeps as raw XML rather than typed content.
pub(super) fn reply_reference_has_only_metadata(
    run: &CT_R,
    parent_id: i32,
) -> oxoffice_docx_oxml::Result<bool> {
    let mut remainder = run.clone();
    remainder.remove_comment_references(&[parent_id]);
    if !remainder.content.iter().all(|content| match content {
        RunContent::Text(text) => text.text.is_empty(),
        _ => false,
    }) || !remainder.alt_drawings.is_empty()
    {
        return Ok(false);
    }
    if remainder.extra_xml.iter().enumerate().all(|(index, raw)| {
        remainder
            .extra_xml_positions
            .get(index)
            .is_some_and(|encoded| CT_R::raw_child_is_root_attributes(*encoded))
            && oxoffice_docx_oxml::text::is_root_attribute_record(raw)
    }) {
        return Ok(true);
    }
    let mut writer = quick_xml::Writer::new(Vec::new());
    let mut wrapper = BytesStart::new("rdocxReplyMetadata");
    wrapper.push_attribute(("xmlns:w", oxoffice_docx_oxml::namespace::W_NS));
    writer.write_event(Event::Start(wrapper))?;
    remainder.to_xml(&mut writer)?;
    writer.write_event(Event::End(BytesEnd::new("rdocxReplyMetadata")))?;
    let xml = writer.into_inner();
    let mut reader = NsReader::from_reader(xml.as_slice());
    let mut buffer = Vec::new();
    let mut depth = 0;
    loop {
        let event = reader.read_event_into(&mut buffer)?;
        let empty = matches!(event, Event::Empty(_));
        match event {
            Event::Start(element) | Event::Empty(element) => {
                let (namespace, local) = reader.resolver().resolve_element(element.name());
                let word = matches!(namespace, ResolveResult::Bound(Namespace(uri)) if uri == oxoffice_docx_oxml::namespace::W_NS.as_bytes());
                if depth == 1 && (!word || local.as_ref() != b"r") {
                    return Ok(false);
                }
                if depth == 2 {
                    if !word || !matches!(local.as_ref(), b"rPr" | b"t") {
                        return Ok(false);
                    }
                    if !empty && local.as_ref() == b"rPr" {
                        reader.read_to_end_into(element.name(), &mut Vec::new())?;
                    } else if !empty {
                        // Empty typed Text serializes as paired tags. Raw opaque
                        // children inside Text are never treated as metadata.
                        loop {
                            match reader.read_event_into(&mut Vec::new())? {
                                Event::End(end) if end.name() == element.name() => break,
                                Event::Text(text) if text.is_empty() => {}
                                Event::CData(text) if text.is_empty() => {}
                                _ => return Ok(false),
                            }
                        }
                    }
                } else if !empty {
                    depth += 1;
                }
            }
            Event::End(_) => depth -= 1,
            Event::Text(text) if text.iter().all(u8::is_ascii_whitespace) => {}
            Event::Eof => return Ok(depth == 0),
            _ => return Ok(false),
        }
        buffer.clear();
    }
}

/// The last paragraph id of the thread root of the comment whose paragraph
/// is `para_id`. A parent link may name any paragraph of the parent, as
/// older producers wrote: it is read as the parent's last paragraph.
fn thread_root_para_id(
    comments: Option<&CT_Comments>,
    extended: &CT_CommentsEx,
    para_id: &str,
) -> String {
    let last = |para_id: &str| {
        comments
            .into_iter()
            .flat_map(|comments| &comments.comments)
            .find(|comment| para_ids(comment).any(|id| id == para_id))
            .and_then(last_para_id)
            .unwrap_or(para_id)
            .to_owned()
    };
    let mut current = last(para_id);
    let mut seen = HashSet::new();
    while seen.insert(current.clone()) {
        let Some(parent) = extended
            .comments
            .iter()
            .find(|entry| entry.para_id == current)
            .and_then(|entry| entry.para_id_parent.as_ref())
        else {
            break;
        };
        current = last(parent);
    }
    current
}
