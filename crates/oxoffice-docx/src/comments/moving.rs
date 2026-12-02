//! Moving a comment, with its thread, to another range.

use super::*;

impl Document {
    /// Move one existing root comment and its replies without changing their
    /// thread identity.
    ///
    /// Each reply with its own range and reference crosses the root's new
    /// range as [`Self::reply_to`] writes it. A reply without any marker
    /// follows through the thread metadata. Unknown IDs, replies, incomplete
    /// anchors, a reply anchor that cannot travel and unsupported
    /// destinations are refused without publishing any change. Moving a root
    /// onto its own range publishes nothing when every anchored reply already
    /// crosses it, and otherwise brings the replies back onto it.
    pub fn move_comment(&mut self, id: i32, range: StoryRunRange) -> Result<()> {
        let selected = self.checked_movable_comment(id)?;
        if self.thread_on_range(id, &range)? {
            self.story_range_paragraph_snapshot(&range.start.location)?;
            if range.end.location != range.start.location {
                self.story_range_paragraph_snapshot(&range.end.location)?;
            }
            return Ok(());
        }
        self.move_story_range(&selected, range)
    }

    /// Move an existing root comment and its replies onto a literal
    /// main-story occurrence, as [`Self::move_comment`] does. Search and run
    /// splitting follow [`Self::add_comment_on_text`].
    pub fn move_comment_to_text(&mut self, id: i32, anchor: &str, occurrence: usize) -> Result<()> {
        let selected = self.checked_movable_comment(id)?;
        let mut candidate = self.clone_for_staging();
        // The move reads the main part as its source authority, which an
        // in-place edit such as `add_comment` leaves behind the typed body.
        candidate.flush_to_package()?;
        let replies = candidate.anchored_thread_replies(id)?;
        let reference = candidate.remove_comment_source_for_move(&selected)?;
        candidate.anchor_existing_comment_on_text(id, anchor, occurrence, false, None)?;
        candidate.restore_comment_reference_run(id, reference)?;
        candidate.move_replies_with_root(id, &replies)?;
        candidate.flush_to_package()?;
        candidate.comment_ownership_at(&candidate.doc_part_name)?;
        let reopened = candidate.prepare_and_reopen_staged()?;
        self.commit_staged_mutation(reopened);
        Ok(())
    }

    /// The anchored replies of `root`, parents first and siblings in id
    /// order, each with the nearest anchored ancestor its range crosses.
    /// Replying in that order writes the markers [`Self::reply_to`] writes.
    /// A reply without any marker follows through thread metadata alone.
    /// Any other reply anchor cannot travel with the thread and refuses
    /// before an edit. `self` must be flushed.
    pub(super) fn anchored_thread_replies(&self, root: i32) -> Result<Vec<(i32, i32)>> {
        let ownership = self.comment_ownership_at(&self.doc_part_name)?;
        let counts = CommentOwnership::marker_counts(&ownership.markers);
        let mut replies = Vec::new();
        let mut parents = std::collections::VecDeque::from([(root, root)]);
        while let Some((parent, anchored)) = parents.pop_front() {
            for (&reply, _) in ownership
                .parents
                .iter()
                .filter(|(_, found)| **found == Some(parent))
            {
                match counts.get(&reply).copied().unwrap_or_default() {
                    [0, 0, 0] => parents.push_back((reply, anchored)),
                    [1, 1, 1] => {
                        replies.push((reply, anchored));
                        parents.push_back((reply, reply));
                    }
                    _ => {
                        return Err(Error::Other(format!(
                            "comment {root} cannot move: reply {reply} has an incomplete anchor"
                        )));
                    }
                }
            }
        }
        Ok(replies)
    }

    /// Bring each anchored reply onto its ancestor's current range on this
    /// staged candidate, after the root moved. The original reference run
    /// travels as the root's does. A failure names the root and the reply.
    pub(super) fn move_replies_with_root(
        &mut self,
        root: i32,
        replies: &[(i32, i32)],
    ) -> Result<()> {
        for &(reply, anchored) in replies {
            let mut moved = || -> Result<()> {
                self.flush_to_package()?;
                let selected = self.checked_flushed_comment_source(reply, false)?;
                let reference = self.remove_comment_source_for_move(&selected)?;
                let (_, written) = self.anchor_reply_crossing(anchored, Some(reply))?;
                // Anchoring rewrote that owner, so take its current identity.
                let story = self
                    .stories()?
                    .into_iter()
                    .find(|story| {
                        story.kind() == written.kind()
                            && story.part_name() == written.part_name()
                            && story.owner_index() == written.owner_index()
                    })
                    .ok_or_else(|| Error::Other("reply story disappeared".into()))?;
                self.splice_comment_reference_run(&story, reply, reference)
            };
            moved().map_err(|error| {
                Error::Other(format!(
                    "comment {root} cannot move: reply {reply}: {error}"
                ))
            })?;
        }
        Ok(())
    }

    /// Whether `root` already has `range` and every anchored reply crosses
    /// its ancestor's range, as [`Self::reply_to`] writes it.
    fn thread_on_range(&self, root: i32, range: &StoryRunRange) -> Result<bool> {
        let mut proof = self.clone_for_staging();
        proof.flush_to_package()?;
        let read = CommentAnchorRead::from_prepared(&proof, None)?;
        if read.project(root)?.0.as_ref() != Some(range) {
            return Ok(false);
        }
        for (reply, anchored) in proof.anchored_thread_replies(root)? {
            let (Some(reply), Some(anchored)) = (read.project(reply)?.0, read.project(anchored)?.0)
            else {
                return Ok(false);
            };
            if reply.start != anchored.start || reply.end.location != anchored.end.location {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(crate) fn checked_movable_comment(&self, id: i32) -> Result<StoryRangeRef> {
        self.checked_comment_source(id, true)
    }

    /// Select one comment's complete paired range and reference. `root`
    /// refuses a reply, which only moves with its thread.
    pub(crate) fn checked_comment_source(&self, id: i32, root: bool) -> Result<StoryRangeRef> {
        let mut proof = self.clone_for_staging();
        proof.flush_to_package()?;
        proof.checked_flushed_comment_source(id, root)
    }

    /// [`Self::checked_comment_source`] on a document whose package is
    /// already flushed, such as a staged candidate.
    fn checked_flushed_comment_source(&self, id: i32, root: bool) -> Result<StoryRangeRef> {
        let ownership = self.comment_ownership_at(&self.doc_part_name)?;
        match ownership.parents.get(&id) {
            None => return Err(Error::Other(format!("unknown comment {id}"))),
            Some(Some(_)) if root => {
                return Err(Error::Other(format!(
                    "comment {id} is a reply, not a movable root: it moves with its thread root {}",
                    ownership.thread_root(id)
                )));
            }
            Some(_) => {}
        }
        let counts = CommentOwnership::marker_counts(&ownership.markers);
        if counts.get(&id) != Some(&[1, 1, 1]) {
            return Err(Error::Other(format!(
                "comment {id} requires one complete paired range and reference"
            )));
        }
        // This exact accepted projection also rejects hidden, reversed,
        // cross-story or unrepresentable endpoints rather than inventing one.
        // A range across table cells is read but placing it takes one owner.
        let anchor = CommentAnchorRead::from_prepared(self, Some(id))?
            .project(id)?
            .0
            .ok_or_else(|| Error::Other(format!("comment {id} has no movable paired range")))?;
        if anchor.start.location.story() != anchor.end.location.story() {
            return Err(Error::Other(format!(
                "comment {id} range runs across story owners and cannot be moved"
            )));
        }
        let (sources, paragraphs) = self.story_range_located_paragraphs_with_sources()?;
        let sources = sources.iter().map(AsRef::as_ref).collect::<Vec<_>>();
        let blocks = sources_block_bookmarks(&sources)?;
        let (mut located, identity_counts) = located_story_markers(&paragraphs, &blocks)?;
        located.retain(|(_, _, _, marker)| {
            matches!(marker.kind, StoryRangeKind::Comment { id: found } if found == id)
        });
        // Only comment markers are left: no bookmark start to leave out.
        let (ranges, across) =
            pair_located_story_markers(&located, &identity_counts, &HashSet::new())?;
        if !across.is_empty() {
            return Err(Error::Other(format!(
                "comment {id} range runs across story owners and cannot be moved"
            )));
        }
        let mut selected = ranges.into_iter();
        let entry = selected
            .next()
            .ok_or_else(|| Error::Other(format!("comment {id} has no selected source range")))?;
        if selected.next().is_some() {
            return Err(Error::Other(format!(
                "comment {id} has ambiguous source ranges"
            )));
        }
        Ok(entry)
    }
}
