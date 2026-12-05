//! Removing comments, with their replies and what only they used.

use super::*;

impl Document {
    /// Remove a qualified comment thread and its source anchors atomically.
    /// Unsupported or ambiguous companion ownership leaves the document unchanged.
    pub fn remove_comment(&mut self, id: i32) -> Result<bool> {
        if !self.comments().iter().any(|comment| comment.id() == id) {
            return Ok(false);
        }
        match self.remove_comment_in_place(id) {
            Ok(Some(_)) => Ok(true),
            Ok(None) => self.remove_comment_staged(id),
            Err(error) => Err(error),
        }
    }

    /// Remove the thread of the comment `id` in place when the in-place
    /// route takes it, and answer the stories of its comments; `None`, with
    /// nothing changed, when it leaves the thread to the staged route. The
    /// binding publishes the body blocks of the edit and those stories.
    #[doc(hidden)]
    pub fn remove_comment_in_place(&mut self, id: i32) -> Result<Option<Vec<crate::StoryId>>> {
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = self.remove_comment_in_place_unchecked(id);
        #[cfg(debug_assertions)]
        if !matches!(result, Ok(None)) {
            let answer = match &result {
                Ok(_) => Ok(true),
                Err(error) => Err(Error::Other(error.to_string())),
            };
            self.assert_in_place_matches_staged_declarations_aside(before, &answer, |staged| {
                staged.remove_comment_staged(id)
            });
        }
        result
    }

    /// [`Self::remove_comment`] on the live document, at the cost of the
    /// comment parts and the body blocks that hold the thread's marks (the
    /// written fragment walk finds them, one unit each): the thread and its ownership are read with the main part
    /// replaced by those blocks written alone, which lose the thread's marks
    /// as the staged route's byte removal removes them, and are read back.
    /// `None`, with nothing changed, for what the staged route keeps: stale
    /// story parts, a thread with no mark in the body, a removal that leaves
    /// no comment (it may remove the owned comment parts), a block that does
    /// not read back, a thread the ownership reads otherwise.
    fn remove_comment_in_place_unchecked(
        &mut self,
        id: i32,
    ) -> Result<Option<Vec<crate::StoryId>>> {
        // The staged route reads the comment parts it flushes first.
        let unwritten = |part: &Option<String>| {
            part.as_ref()
                .is_some_and(|part| self.package.get_part(part).is_none())
        };
        if self.comments_dirty
            || self.footnotes_dirty
            || unwritten(&self.comments_part_name)
            || unwritten(&self.comments_extended_part_name)
        {
            return Ok(None);
        }
        let comments = self.comments();
        let mut ids = HashSet::from([id]);
        loop {
            let before = ids.len();
            for comment in &comments {
                if comment
                    .parent_id()
                    .is_some_and(|parent| ids.contains(&parent))
                {
                    ids.insert(comment.id());
                }
            }
            if ids.len() == before {
                break;
            }
        }
        if comments.iter().all(|comment| ids.contains(&comment.id())) {
            return Ok(None);
        }
        // A removal that empties a metadata part this session made: the
        // staged route removes the part.
        let removed = comments
            .iter()
            .filter(|comment| ids.contains(&comment.id()))
            .filter_map(|comment| last_para_id(comment.inner))
            .map(str::to_ascii_uppercase)
            .collect::<HashSet<_>>();
        drop(comments);
        let mut removed_durable = HashSet::new();
        for (companion, key) in [(&COMMENT_IDS, "paraId"), (&COMMENT_EXTENSIBLE, "durableId")] {
            let Ok(Some((part, entries))) = self.comment_companion(companion) else {
                continue;
            };
            let gone = |value: &String| match key {
                "paraId" => removed.contains(&value.to_ascii_uppercase()),
                _ => removed_durable.contains(&value.to_ascii_uppercase()),
            };
            if !entries.is_empty()
                && !self.identifiers.part_is_preserved(&part)
                && entries
                    .iter()
                    .all(|entry| entry.attributes.get(key).is_some_and(gone))
            {
                return Ok(None);
            }
            let durable = entries
                .iter()
                .filter(|entry| entry.attributes.get("paraId").is_some_and(gone))
                .filter_map(|entry| entry.attributes.get("durableId"))
                .map(|value| value.to_ascii_uppercase())
                .collect::<Vec<_>>();
            removed_durable.extend(durable);
        }
        let hits = self.body_slots_referencing_comments(&ids);
        if hits.is_empty() {
            return Ok(None);
        }
        // The main part as the ownership reads it: the hit blocks, each
        // written alone, under the part's head and tail.
        let mut main = Vec::new();
        let mut tail = Vec::new();
        let mut blocks = Vec::with_capacity(hits.len());
        for hit in &hits {
            let Some(alone) = self.body_block_part(hit.slot)? else {
                return Ok(None);
            };
            if main.is_empty() {
                main.extend_from_slice(&alone.head);
                tail = alone.tail_bytes().to_vec();
            }
            main.extend_from_slice(alone.block_of(&alone.xml));
            let Some(block) =
                self.body_block_after_byte_edit(hit.slot, |xml| without_comment_marks(xml, &ids))?
            else {
                return Ok(None);
            };
            blocks.push((hit.slot, block));
        }
        main.extend_from_slice(&tail);
        let ownership = self.comment_ownership_with(&self.doc_part_name, Some(&main))?;
        if ownership.descendants(id) != ids {
            return Ok(None);
        }
        // The stories of the thread: the comment owners of the part, in the
        // order of the comments model.
        let Some(part_name) = self.comments_part_name.clone() else {
            return Ok(None);
        };
        let Some(part) = self.package.get_part(&part_name) else {
            return Ok(None);
        };
        let owners = crate::document::scan_story_owners(part, crate::StoryKind::Comment)?
            .into_iter()
            .filter(|owner| owner.kind == crate::StoryKind::Comment)
            .collect::<Vec<_>>();
        let model = &self.comments.as_ref().expect("a comment exists").comments;
        if owners.len() != model.len() {
            return Ok(None);
        }
        let stories = model
            .iter()
            .zip(owners)
            .filter(|(comment, _)| ids.contains(&comment.id))
            .map(|(_, owner)| {
                crate::StoryId::of_owner(crate::StoryKind::Comment, &part_name, &owner)
            })
            .collect::<Vec<_>>();
        // One unit per hit block: a span from the first to the last could
        // cover the whole body.
        let units = hits
            .iter()
            .map(|hit| crate::EditUnit::BodyBlocks {
                slot: hit.slot,
                count: 1,
            })
            .chain([crate::EditUnit::Comments, crate::EditUnit::Parts])
            .collect::<Vec<_>>();
        self.edit_in_place_with_body_blocks(&units, blocks, |document| {
            // The thread entries as the model holds them, which the staged
            // route flushes first: a reply's entry may not be written yet.
            if let (Some(model), Some(part)) = (
                &document.comments_extended,
                document.comments_extended_part_name.as_deref(),
            ) && document
                .package
                .get_part(part)
                .is_some_and(|xml| CT_CommentsEx::from_xml(xml).ok().as_ref() != Some(model))
            {
                let xml = model.to_xml()?;
                document.package.set_part(part, xml);
            }
            let owner = document.doc_part_name.clone();
            document.remove_comment_ids_with(&owner, &ids, Some(&main))
        })?;
        Ok(Some(stories))
    }

    /// The staged route of [`Self::remove_comment`]: the whole main part is
    /// serialized and its marks inventoried, the debug oracle of the
    /// in-place route.
    fn remove_comment_staged(&mut self, id: i32) -> Result<bool> {
        let mut candidate = self.clone_for_staging();
        candidate.flush_to_package()?;
        let ownership = candidate.comment_ownership_at(&candidate.doc_part_name)?;
        let removed = ownership.descendants(id);
        candidate.remove_comment_ids_staged_at(&candidate.doc_part_name.clone(), &removed)?;
        // An inverse add/remove can recover the complete retained producer source.
        // Compare every modeled value and raw child, ignoring only declarations
        // introduced by the intermediate canonical serialization.
        if let Some(retained) = self.package.get_part(&self.doc_part_name)
            && let Ok(original) = oxoffice_docx_oxml::document::CT_Document::from_xml(retained)
        {
            let declarations_preserved = original
                .extra_namespaces
                .iter()
                .all(|binding| candidate.document.extra_namespaces.contains(binding));
            let only_added_canonical_wp = candidate.document.extra_namespaces.iter().all(|binding|
                original.extra_namespaces.contains(binding)
                    || (binding.0 == "xmlns:wp"
                        && binding.1 == "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
                        && !original.extra_namespaces.iter().any(|original| original.0 == binding.0)));
            let mut restored = candidate.document.clone();
            restored.extra_namespaces = original.extra_namespaces.clone();
            // Full canonical XML equality includes all modeled values and opaque
            // bytes while ignoring unused inherited-prefix projection caches.
            if declarations_preserved
                && only_added_canonical_wp
                && restored.to_xml()? == original.to_xml()?
            {
                let part = candidate.doc_part_name.clone();
                crate::document::set_story_source_xml(&mut candidate, &part, retained.to_vec())?;
            }
        }
        let reopened = candidate.prepare_and_reopen_staged()?;
        self.commit_staged_mutation(reopened);
        Ok(true)
    }
}

impl Document {
    /// Compare one unpublished destructive edit with its frozen source inventory.
    pub(crate) fn reconcile_comment_removal(&mut self, before: &Document) -> Result<()> {
        let mut owners = vec![before.doc_part_name.clone()];
        let local = before.glossary_comment_owner()?;
        if local != self.glossary_comment_owner()? {
            return Err(Error::Other(
                "glossary comment relationship owner changed during edit".into(),
            ));
        }
        owners.extend(local);
        for owner in owners {
            self.reconcile_comment_removal_at(before, &owner)?;
        }
        Ok(())
    }

    /// Copy from `source` the definition of every comment a marker of this
    /// document names and no definition here holds, into this document's
    /// comments part, made from `source`'s when it has none. A comparison
    /// keeps the markers of a removed comment in the deleted content until
    /// the deletion is accepted, and so the comment. Its companion entries
    /// (reply, resolved state) are not copied: a comment needs none.
    pub(crate) fn keep_comment_definitions_from(&mut self, source: &Document) -> Result<()> {
        let owner = self.doc_part_name.clone();
        let defined_ids = |entries: &[CommentPartEntry]| {
            entries
                .iter()
                .filter_map(|entry| entry.attributes.get("id")?.parse::<i32>().ok())
                .collect::<HashSet<_>>()
        };
        let defined = self
            .comment_definition_entries_at(&owner)?
            .map(|(_, entries)| defined_ids(&entries))
            .unwrap_or_default();
        let missing = self
            .comment_source_inventory_at(&owner)?
            .values()
            .flatten()
            .map(|marker| marker.id)
            .filter(|id| !defined.contains(id))
            .collect::<HashSet<_>>();
        if missing.is_empty() {
            return Ok(());
        }
        let Some((source_part, entries)) =
            source.comment_definition_entries_at(&source.doc_part_name)?
        else {
            return Ok(());
        };
        let source_xml = source
            .package
            .get_part(&source_part)
            .expect("checked comments part");
        let mut kept = Vec::new();
        for entry in entries.iter().filter(|entry| {
            entry
                .attributes
                .get("id")
                .and_then(|id| id.parse::<i32>().ok())
                .is_some_and(|id| missing.contains(&id))
        }) {
            let scope = crate::document::story_namespace_scope_at(source_xml, entry.span.start)?;
            kept.extend(crate::document::close_content_fragment_namespaces(
                &source_xml[entry.span.clone()],
                &scope,
            )?);
        }
        if kept.is_empty() {
            return Ok(());
        }
        let kept = String::from_utf8(kept).map_err(|error| Error::Other(error.to_string()))?;
        let text = |xml: &[u8]| {
            std::str::from_utf8(xml)
                .map(str::to_owned)
                .map_err(|error| Error::Other(error.to_string()))
        };
        let with_kept = |xml: &str| -> Result<String> {
            let root = oxoffice_core::xml_element::root_element_span(xml)?;
            let (start, end) = (root.start_tag.start, root.end_tag.end);
            Ok(format!(
                "{}{}{}",
                &xml[..start],
                oxoffice_core::xml_element::append_content(&xml[start..end], &kept)?,
                &xml[end..]
            ))
        };
        let part = self.comment_relationship_part_at(
            &owner,
            oxoffice_opc::relationship::rel_types::COMMENTS,
        )?;
        if let Some(part) = part {
            let xml = with_kept(&text(self.package.get_part(&part).expect("checked part"))?)?;
            self.package.set_part(&part, xml.into_bytes());
            return Ok(());
        }
        // A part of the source's own name, holding only the kept comments.
        if self.package.get_part(&source_part).is_some() {
            return Err(Error::Other(format!(
                "comment definitions cannot be kept: {source_part} is another part"
            )));
        }
        let shell = text(source_xml)?;
        let root = oxoffice_core::xml_element::root_element_span(&shell)?;
        let (start, end) = (root.start_tag.start, root.end_tag.end);
        let empty = oxoffice_core::xml_element::replace_content(&shell[start..end], "")?.0;
        let xml = with_kept(&format!("{}{empty}{}", &shell[..start], &shell[end..]))?;
        self.package.set_part(&source_part, xml.into_bytes());
        self.package
            .content_types
            .add_override(&source_part, COMMENTS_CONTENT_TYPE);
        let target = source_part
            .strip_prefix(&format!(
                "{}/",
                owner.rsplit_once('/').map_or("", |(folder, _)| folder)
            ))
            .unwrap_or(&source_part)
            .to_owned();
        self.package
            .get_or_create_part_rels(&owner)
            .add(oxoffice_opc::relationship::rel_types::COMMENTS, &target);
        Ok(())
    }

    fn reconcile_comment_removal_at(&mut self, before: &Document, owner: &str) -> Result<()> {
        let mut source = before.clone_for_staging();
        source.flush_to_package()?;
        self.flush_to_package()?;
        let before_counts =
            CommentOwnership::marker_counts(&source.comment_source_inventory_at(owner)?);
        let after_counts =
            CommentOwnership::marker_counts(&self.comment_source_inventory_at(owner)?);
        // Only source ownership decreases need deletion proof. Unchanged
        // or cloned anchors must not validate or repair unrelated producer
        // definitions. Explicit deletion and CLI validation remain strict.
        if before_counts.iter().all(|(id, count)| {
            let after = after_counts.get(id).copied().unwrap_or_default();
            count
                .iter()
                .zip(after)
                .all(|(before, after)| after >= *before)
        }) {
            return Ok(());
        }
        // A demonstrably undefined source marker cannot orphan an absent
        // definition. Retain its established editing/comparison lifecycle.
        // Raw qualified entries prove absence even if typed projection omits one.
        let definitions = source.comment_definition_entries_at(owner)?;
        let defined_decrease = definitions.as_ref().is_some_and(|(_, entries)| {
            entries.iter().any(|entry| {
                let id = entry.attributes["id"]
                    .parse::<i32>()
                    .expect("validated definition id");
                let before = before_counts.get(&id).copied().unwrap_or_default();
                let after = after_counts.get(&id).copied().unwrap_or_default();
                before
                    .iter()
                    .zip(after)
                    .any(|(before, after)| after < *before)
            })
        });
        if !defined_decrease {
            return Ok(());
        }
        let original = source.comment_ownership_at(owner)?;
        let remaining = self.comment_ownership_at(owner)?;
        let before_counts = CommentOwnership::marker_counts(&original.markers);
        let after_counts = CommentOwnership::marker_counts(&remaining.markers);
        let mut removed = HashSet::new();
        for (&id, count) in &before_counts {
            let after = after_counts.get(&id).copied().unwrap_or_default();
            if count
                .iter()
                .zip(after)
                .all(|(before, after)| after >= *before)
            {
                continue;
            }
            if after != [0; 3] || count.iter().any(|count| *count > 1) || count[0] != count[1] {
                return Err(Error::Other(format!(
                    "cannot remove part of comment {id}; its source graph survives or is ambiguous"
                )));
            }
            // Its replies go with it, their anchors too, as Word removes a
            // thread whose root goes (W9).
            removed.extend(original.descendants(id));
        }
        if !removed.is_empty() {
            self.remove_comment_ids_staged_at(owner, &removed)?;
        }
        Ok(())
    }

    fn remove_comment_ids_staged_at(&mut self, owner: &str, ids: &HashSet<i32>) -> Result<()> {
        self.remove_comment_ids_with(owner, ids, None)
    }

    /// [`Self::remove_comment_ids_staged_at`], the main part read as `main`
    /// when given: its marks are left to the caller, which removes them
    /// from the body blocks `main` holds.
    fn remove_comment_ids_with(
        &mut self,
        owner: &str,
        ids: &HashSet<i32>,
        main: Option<&[u8]>,
    ) -> Result<()> {
        let ownership = self.comment_ownership_with(owner, main)?;
        for (part, entries) in &ownership.entries {
            for (_, span) in entries.iter().filter(|(id, _)| ids.contains(id)) {
                if let Some(marker) =
                    ownership
                        .markers
                        .get(part)
                        .into_iter()
                        .flatten()
                        .find(|marker| {
                            !ids.contains(&marker.id)
                                && span.start <= marker.span.start
                                && marker.span.end <= span.end
                        })
                {
                    return Err(Error::Other(format!(
                        "cannot remove a comment definition carrying unrelated comment {}",
                        marker.id
                    )));
                }
            }
        }
        let mut spans = BTreeMap::<String, Vec<Range<usize>>>::new();
        for (part, markers) in ownership.markers {
            for marker in markers
                .into_iter()
                .filter(|marker| ids.contains(&marker.id))
            {
                spans
                    .entry(part.clone())
                    .or_default()
                    .push(marker.empty_run.unwrap_or(marker.span));
            }
        }
        for (part, entries) in ownership.entries {
            for (id, span) in entries.into_iter().filter(|(id, _)| ids.contains(id)) {
                let _ = id;
                spans.entry(part.clone()).or_default().push(span);
            }
        }
        for (part, mut ranges) in spans {
            if main.is_some() && part == self.doc_part_name {
                continue;
            }
            ranges.sort_by_key(|range| range.start);
            ranges.dedup();
            // A removed definition can contain a source marker of another removed comment.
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
            let held = self
                .package
                .get_part(&part)
                .ok_or_else(|| Error::Other("comment removal part disappeared".into()))?;
            let mut xml = held.to_vec();
            for range in outer.into_iter().rev() {
                xml.drain(range);
            }
            // A control that held nothing but those marks goes with them.
            let xml = without_newly_emptied_controls(held, xml)?;
            if self.comments_extended_part_name.as_deref() == Some(part.as_str()) {
                self.comments_extended = Some(CT_CommentsEx::from_xml(&xml)?);
            }
            crate::document::set_story_source_xml(self, &part, xml)?;
        }
        if owner == self.doc_part_name {
            self.identifiers
                .retire_authored_comment_ids(ids.iter().copied());
            self.remove_owned_empty_comment_parts();
            self.comments_dirty = false;
        }
        self.invalidate_layout();
        Ok(())
    }
}
