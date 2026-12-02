//! Bookmarks, permission ranges and proofing marks of any story: adding, moving and removing them.

use super::*;

impl Document {
    /// Add a bookmark across one checked story owner.
    pub fn add_story_bookmark(&mut self, name: &str, range: StoryRunRange) -> Result<i32> {
        validate_bookmark_name(name)?;
        let (paired, start_names) = self.story_range_metadata()?;
        let (ranges, across) = paired?;
        // Every bookmark start names a bookmark, those left out of the
        // ranges included.
        if ranges.iter().map(StoryRangeRef::kind).chain(&across).any(|kind| {
            matches!(kind, StoryRangeKind::Bookmark { name: existing, .. } if oxoffice_docx_oxml::text::same_bookmark_name(existing, name))
        }) || start_names
            .taken
            .keys()
            .any(|existing| oxoffice_docx_oxml::text::same_bookmark_name(existing, name))
        {
            return Err(Error::Other(format!("bookmark name {name} already exists")));
        }
        let mut candidate = self.clone_for_staging();
        let mut identifiers = candidate.identifiers.clone();
        let id = identifiers.reserve_bookmark_id()?;
        candidate.anchor_story_range(
            &range,
            RangeAnchor::Bookmark { id, name },
            "bookmark",
            false,
        )?;
        candidate.identifiers = identifiers;
        candidate.story_ranges()?;
        let reopened = candidate.prepare_and_reopen_staged()?;
        self.commit_staged_mutation(reopened);
        Ok(id)
    }

    /// Add a permission range with exactly one editor or editor group.
    pub fn add_story_permission_range(
        &mut self,
        editor: Option<&str>,
        group: Option<&str>,
        range: StoryRunRange,
    ) -> Result<i32> {
        check_permission_holder(editor, group)?;
        let mut candidate = self.clone_for_staging();
        // Reserved on the candidate, whose registry a success commits and a
        // refusal drops with it.
        let id = candidate.identifiers.reserve_permission_id()?;
        candidate.anchor_story_range(
            &range,
            RangeAnchor::Permission { id, editor, group },
            "permission",
            false,
        )?;
        candidate.story_ranges()?;
        let reopened = candidate.prepare_and_reopen_staged()?;
        self.commit_staged_mutation(reopened);
        Ok(id)
    }

    /// [`Self::add_story_permission_range`] for a range whose two ends sit
    /// in one direct body paragraph of the main part
    /// (`direct_body_paragraph_at`, `block` found by the caller),
    /// swapped in place under a `BodyBlocks` unit, the id reserved from the
    /// registry in the same edit: `Some(id)`. The markers of other
    /// paragraphs and stories are not read: a document whose markers do not
    /// pair keeps them as they are, and the range added pairs. `None`,
    /// changing nothing, sends the caller to
    /// [`Self::add_story_permission_range`].
    #[doc(hidden)]
    pub fn add_story_permission_range_in_block(
        &mut self,
        editor: Option<&str>,
        group: Option<&str>,
        range: &StoryRunRange,
        block: crate::ControlBlock,
    ) -> Result<Option<i32>> {
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result =
            self.add_story_permission_range_in_block_unchecked(editor, group, range, block);
        #[cfg(debug_assertions)]
        match &result {
            Ok(None) => assert!(
                self.clone_for_staging().to_bytes().ok()
                    == before.clone_for_staging().to_bytes().ok(),
                "a permission range left to the staged route changed the document"
            ),
            // The staged route refuses a document whose range markers did not
            // pair before the call, in any story; this route reads and writes
            // the markers of its paragraph alone, a pair of a fresh id.
            Ok(Some(_)) if before.story_ranges().is_err() => {}
            _ => self.assert_in_place_matches_staged_declarations_aside(
                before,
                &result
                    .as_ref()
                    .map(|id| id.unwrap_or_default())
                    .map_err(|error| Error::Other(error.to_string())),
                |staged| {
                    let mut range = range.clone();
                    range.start.location = staged.fingerprinted(&range.start.location);
                    range.end.location = staged.fingerprinted(&range.end.location);
                    staged.add_story_permission_range(editor, group, range)
                },
            ),
        }
        result
    }

    fn add_story_permission_range_in_block_unchecked(
        &mut self,
        editor: Option<&str>,
        group: Option<&str>,
        range: &StoryRunRange,
        block: crate::ControlBlock,
    ) -> Result<Option<i32>> {
        check_permission_holder(editor, group)?;
        let Some(id) = self.identifiers.lowest_free_permission_id() else {
            return Ok(None);
        };
        let Some(anchored) = self.story_range_anchored_block(
            range,
            block,
            RangeAnchor::Permission { id, editor, group },
            "permission",
        )?
        else {
            return Ok(None);
        };
        self.replace_body_block_in_place_with(block.slot, anchored, |document| {
            let reserved = document.identifiers.reserve_permission_id()?;
            debug_assert_eq!(
                reserved, id,
                "the permission id written is the one reserved"
            );
            Ok(())
        })?;
        Ok(Some(id))
    }

    /// Add a spelling (`spell`) or grammar (`gram`) proofing range.
    pub fn add_story_proofing_range(&mut self, kind: &str, range: StoryRunRange) -> Result<()> {
        if !matches!(kind, "spell" | "gram") {
            return Err(Error::Other(
                "proofing kind must be spell or gram".to_owned(),
            ));
        }
        self.story_ranges()?;
        let mut candidate = self.clone_for_staging();
        candidate.anchor_story_range(&range, RangeAnchor::Proofing { kind }, "proofing", false)?;
        candidate.story_ranges()?;
        let reopened = candidate.prepare_and_reopen_staged()?;
        self.commit_staged_mutation(reopened);
        Ok(())
    }

    /// Remove one checked bookmark pair by its identifier, a marker between
    /// paragraphs included.
    pub fn remove_story_bookmark(&mut self, id: i32) -> Result<bool> {
        let (ranges, across) = self.story_range_inventory()?;
        if across.iter().any(
            |kind| matches!(kind, StoryRangeKind::Bookmark { id: existing, .. } if *existing == id),
        ) {
            return Err(Error::Other(format!(
                "bookmark {id} runs across story owners and is not one story range"
            )));
        }
        let entry = ranges.into_iter().find(|entry| {
            matches!(entry.kind, StoryRangeKind::Bookmark { id: existing, .. } if existing == id)
        });
        let Some(entry) = entry else {
            return Ok(false);
        };
        let mut candidate = self.clone_for_staging();
        candidate.remove_story_range_markers(&entry, false)?;
        let reopened = candidate.prepare_and_reopen_staged()?;
        self.commit_staged_mutation(reopened);
        Ok(true)
    }

    /// Move one checked pair to `range`. A bookmark marker between
    /// paragraphs moves too: the pair is written inside the paragraphs of
    /// `range`.
    pub fn move_story_range(
        &mut self,
        selected: &StoryRangeRef,
        range: StoryRunRange,
    ) -> Result<()> {
        if let StoryRangeKind::Comment { id } = selected.kind() {
            let checked = self.checked_movable_comment(*id)?;
            if &checked != selected {
                return Err(Error::Other("selected comment range is stale".into()));
            }
            let mut candidate = self.clone_for_staging();
            // As in `move_comment_to_text`, bring the main part up to date.
            candidate.flush_to_package()?;
            let replies = candidate.anchored_thread_replies(*id)?;
            candidate.move_comment_story_range(selected, &range, *id)?;
            candidate.move_replies_with_root(*id, &replies)?;
            candidate.flush_to_package()?;
            candidate.comment_ownership_at(&candidate.doc_part_name)?;
            candidate.checked_movable_comment(*id)?;
            let reopened = candidate.prepare_and_reopen_staged()?;
            self.commit_staged_mutation(reopened);
            return Ok(());
        }
        if !self.story_ranges()?.contains(selected) {
            return Err(Error::Other("selected story range is stale".to_owned()));
        }
        let mut candidate = self.clone_for_staging();
        let (removed_part, removed) = candidate.remove_story_range_markers(selected, true)?;
        let anchor = match selected.kind() {
            StoryRangeKind::Bookmark { id, name } => RangeAnchor::Bookmark { id: *id, name },
            StoryRangeKind::Comment { id } => RangeAnchor::Comment(*id),
            StoryRangeKind::Permission { id, editor, group } => RangeAnchor::Permission {
                id: *id,
                editor: editor.as_deref(),
                group: group.as_deref(),
            },
            StoryRangeKind::Proofing { kind } => RangeAnchor::Proofing { kind },
        };
        let mut placement_check = self.clone_for_staging();
        placement_check.anchor_story_range(&range, anchor, "story", false)?;
        let refreshed = candidate.stories()?;
        let rebase = |position: &StoryRunPosition| -> Result<StoryRunPosition> {
            let source = position.location.story();
            let story = refreshed
                .iter()
                .find(|story| {
                    story.kind() == source.kind()
                        && story.part_name() == source.part_name()
                        && story.owner_index() == source.owner_index()
                })
                .ok_or_else(|| {
                    Error::Other("target story disappeared during range move".to_owned())
                })?;
            // A removed marker between blocks before the position was an
            // item of its story.
            let mut index_path = position.location.index_path().to_vec();
            if source.part_name() == removed_part
                && let Some(first) = index_path.first_mut()
            {
                *first -= self.story_items_among(source, &removed, *first)?;
            }
            Ok(StoryRunPosition {
                location: ContentLocation::new(
                    story.clone(),
                    position.location.item_kind(),
                    index_path,
                ),
                run_index: position.run_index,
            })
        };
        let range = StoryRunRange {
            start: rebase(&range.start)?,
            end: rebase(&range.end)?,
        };
        candidate.anchor_story_range(&range, anchor, "story", false)?;
        candidate.story_ranges()?;
        let reopened = candidate.prepare_and_reopen_staged()?;
        self.commit_staged_mutation(reopened);
        Ok(())
    }

    /// Remove one checked pair, a bookmark marker between paragraphs
    /// included. Its attached comment definition, if any, remains a separate
    /// comment operation.
    pub fn remove_story_range(&mut self, selected: &StoryRangeRef) -> Result<bool> {
        if !self.story_ranges()?.contains(selected) {
            return Ok(false);
        }
        let mut candidate = self.clone_for_staging();
        candidate.remove_story_range_markers(selected, false)?;
        let reopened = candidate.prepare_and_reopen_staged()?;
        self.commit_staged_mutation(reopened);
        Ok(true)
    }

    /// Return checked paired-marker ranges in legacy story order.
    ///
    /// Each end closes the start of its own identifier, so overlapping
    /// ranges, whose markers cross as Word and Google write them, are listed
    /// each with its own start and end. A bookmark start whose identifier
    /// has no end is left out, as Word ignores it; its name and identifier
    /// still count as taken. Other unmatched, reversed, duplicate and
    /// cross-part markers are rejected. A unique bookmark, comment or
    /// permission pair with one start and one end in two owners of one part
    /// is omitted when its physical order is valid. Its name and identifier
    /// still count as taken. Proofing is never omitted across owners.
    /// [`Self::comment_anchor`] reads a comment on its own.
    pub fn story_ranges(&self) -> Result<Vec<StoryRangeRef>> {
        Ok(self.story_range_inventory()?.0)
    }

    /// [`Self::story_ranges`] with the kinds of the pairs it leaves out
    /// across owners, whose names and identifiers stay taken.
    pub(crate) fn story_range_inventory(
        &self,
    ) -> Result<(Vec<StoryRangeRef>, Vec<StoryRangeKind>)> {
        let (paired, _) = self.story_range_metadata()?;
        paired
    }

    /// Pairing result beside bookmark-start name counts from one inventory.
    ///
    /// The outer result fails only when the paragraph projection fails. Name
    /// counts still return when marker scanning or pairing fails. They are the
    /// legacy `CT_P` bookmark-start counts, see [`BookmarkStartNames`]. Owner-grouped paragraph order still
    /// assigns ordinals and the returned range order. Validation order is the
    /// source index and the translated raw byte position.
    #[allow(clippy::type_complexity)]
    pub(crate) fn story_range_metadata(
        &self,
    ) -> Result<(
        Result<(Vec<StoryRangeRef>, Vec<StoryRangeKind>)>,
        BookmarkStartNames,
    )> {
        let (sources, paragraphs) = self.story_range_located_paragraphs_with_sources()?;
        let sources = sources.iter().map(AsRef::as_ref).collect::<Vec<_>>();
        // A bookmark start between the blocks of any story names a bookmark
        // too.
        let blocks = sources_block_bookmarks(&sources)?;
        let bookmark_end_ids = sources_bookmark_end_ids(&sources);
        let mut names = BookmarkStartNames::default();
        for (name, id) in bookmark_start_names(&paragraphs)
            .into_iter()
            .chain(block_bookmark_start_names(&paragraphs, &blocks))
        {
            let closed = match (&bookmark_end_ids, id) {
                (Ok(end_ids), Some(id)) => end_ids.contains(&id),
                _ => true,
            };
            *names.taken.entry(name.clone()).or_default() += 1;
            if closed {
                *names.closed.entry(name).or_default() += 1;
            }
        }
        let paired = bookmark_end_ids.and_then(|bookmark_end_ids| {
            let (located, identity_counts) = located_story_markers(&paragraphs, &blocks)?;
            pair_located_story_markers(&located, &identity_counts, &bookmark_end_ids)
        });
        Ok((paired, names))
    }

    /// Whether the bookmark markers with this identifier that sit between
    /// blocks lead the paragraph they are read as (`true`) or close it, for
    /// the start and for the end; `None` when no such marker or when they
    /// disagree.
    pub(crate) fn block_bookmark_sides(&self, id: i32) -> Result<(Option<bool>, Option<bool>)> {
        let (sources, _) = self.story_range_located_paragraphs_with_sources()?;
        let sources = sources.iter().map(AsRef::as_ref).collect::<Vec<_>>();
        let mut sides = (HashSet::new(), HashSet::new());
        for marker in sources_block_bookmarks(&sources)?.into_iter().flatten() {
            if marker.id == id {
                if marker.start {
                    sides.0.insert(marker.leading);
                } else {
                    sides.1.insert(marker.leading);
                }
            }
        }
        let one =
            |side: HashSet<bool>| (side.len() == 1).then(|| side.into_iter().next()).flatten();
        Ok((one(sides.0), one(sides.1)))
    }
}

/// A permission range names exactly one editor or editor group, of XML text.
fn check_permission_holder(editor: Option<&str>, group: Option<&str>) -> Result<()> {
    if editor.is_some() == group.is_some()
        || editor.is_some_and(str::is_empty)
        || group.is_some_and(str::is_empty)
    {
        return Err(Error::Other(
            "permission range needs one editor or group".to_owned(),
        ));
    }
    oxoffice_core::xml::reject_non_xml_characters("permission editor", editor.unwrap_or_default())?;
    oxoffice_core::xml::reject_non_xml_characters("permission group", group.unwrap_or_default())?;
    Ok(())
}
