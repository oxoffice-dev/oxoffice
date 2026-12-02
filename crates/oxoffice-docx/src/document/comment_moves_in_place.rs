//! Moving a comment within one or between two direct body paragraphs, in place.
//!
//! See `specs/2026-11-24-staged-edits-in-place.md`. The staged route of
//! [`Document::move_comment`] clones the document, writes the main part,
//! removes the comment's marks and reference run from its bytes, anchors
//! the range again and reopens the copy. When the comment has no reply, its
//! start, end and reference run are direct children of one direct body
//! paragraph and the destination is a range of one direct body paragraph
//! (the same paragraph or another one), the affected paragraph(s) are edited
//! on their typed model and swapped in place under one `BodyBlocks` unit each.

use super::*;
use crate::comments::StoryRunRange;
use oxoffice_docx_oxml::text::{CommentRangeMarker, RangeAnchor};

impl Document {
    /// The direct body slots that moving comment `id` onto `range` edits in
    /// place, `block` being the direct body block the caller found for the
    /// range's paragraph: `Some` (in ascending slot order) when
    /// [`Self::move_comment_in_block`] moves it in place, decided before any
    /// edit, `None` for the staged route of [`Self::move_comment`].
    #[doc(hidden)]
    pub fn move_comment_in_place_slots(
        &self,
        id: i32,
        range: &StoryRunRange,
        block: crate::ControlBlock,
    ) -> Option<Vec<usize>> {
        self.comment_moved_in_block(id, range, block).map(|moved| {
            moved
                .blocks
                .into_iter()
                .map(|(slot, _)| slot)
                .collect::<Vec<_>>()
        })
    }

    /// [`Self::move_comment`] for a root comment without replies whose
    /// start, end and reference run are direct children of one direct body
    /// paragraph, moved to a range of one direct body paragraph at `block`
    /// (the same paragraph or another one, found by the caller as
    /// [`Self::add_story_permission_range_in_block`] takes it): the marks
    /// and the reference run are removed from the typed source paragraph,
    /// the range anchored again on the accepted run axis of the destination
    /// paragraph and the original reference run put back in place of the
    /// one anchoring wrote, as the staged route does on the bytes; the
    /// edited paragraph(s) are swapped in place. `Ok(Some(()))` when moved
    /// or already on the range. `Ok(None)`, changing nothing, for every
    /// other shape (decided before the edit,
    /// [`Self::move_comment_in_place_slots`]): the caller then takes
    /// [`Self::move_comment`].
    #[doc(hidden)]
    pub fn move_comment_in_block(
        &mut self,
        id: i32,
        range: &StoryRunRange,
        block: crate::ControlBlock,
    ) -> Result<Option<()>> {
        let Some(moved) = self.comment_moved_in_block(id, range, block) else {
            return Ok(None);
        };
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = if moved.blocks.is_empty() {
            // Already on the range: the staged route publishes nothing.
            Ok(())
        } else {
            let units = moved
                .blocks
                .iter()
                .map(|(slot, _)| EditUnit::BodyBlocks {
                    slot: *slot,
                    count: 1,
                })
                .collect::<Vec<_>>();
            let blocks = moved
                .blocks
                .into_iter()
                .map(|(slot, paragraph)| (slot, BodyContent::Paragraph(Box::new(paragraph))))
                .collect::<Vec<_>>();
            self.edit_in_place_with_body_blocks(&units, blocks, |_| Ok(()))
        };
        #[cfg(debug_assertions)]
        self.assert_in_place_matches_staged_declarations_aside(before, &result, |staged| {
            let mut range = range.clone();
            range.start.location = staged.fingerprinted(&range.start.location);
            range.end.location = staged.fingerprinted(&range.end.location);
            staged.move_comment(id, range)
        });
        result.map(Some)
    }

    /// The paragraph(s) with comment `id` moved onto `range` in `block`
    /// (`blocks` empty when the comment already has that range, else sorted
    /// by ascending slot), or `None` for the staged route: see
    /// [`Self::move_comment_in_block`]. A destination the staged route
    /// refuses is the staged route's to refuse.
    fn comment_moved_in_block(
        &self,
        id: i32,
        range: &StoryRunRange,
        block: crate::ControlBlock,
    ) -> Option<MovedComment> {
        // Pending notes or comments the staged route's flush would write, or
        // a comparison record its reopening reads.
        if self.footnotes_dirty
            || self.comments_dirty
            || self
                .package
                .contains_part(crate::comparison::COMMENT_COMPARISON_PART)
            || range.start.location != range.end.location
            || self.unsavable_body_edit().is_some()
        {
            return None;
        }
        let dest_paragraph = self.direct_body_paragraph_at(&range.start.location, block)?;
        if !self.comment_is_root_without_replies(id) || self.story_parts_hold_comment_id(id)? {
            return None;
        }
        // The comment's three marks, all in one direct body paragraph, as
        // its direct children.
        let hits = self.body_slots_counting_comment_references(&HashSet::from([id]));
        let [(hit, typed)] = hits.as_slice() else {
            return None;
        };
        if hit.raw || *typed != 3 {
            return None;
        }
        let source_slot = hit.slot;
        let dest_slot = block.slot;
        let BodyContent::Paragraph(source_paragraph) =
            self.document.body.content.get(source_slot)?
        else {
            return None;
        };
        let starts = source_paragraph
            .comment_ranges
            .iter()
            .filter(|marker| matches!(marker, CommentRangeMarker::Start { id: found, .. } if *found == id))
            .count();
        let ends = source_paragraph
            .comment_ranges
            .iter()
            .filter(|marker| matches!(marker, CommentRangeMarker::End { id: found, .. } if *found == id))
            .count();
        let is_reference = |content: &RunContent| matches!(content, RunContent::CommentReference { id: found, .. } if *found == id);
        let references = source_paragraph
            .runs
            .iter()
            .enumerate()
            .filter(|(_, run)| run.content.iter().any(is_reference))
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        let [reference_run] = references.as_slice() else {
            return None;
        };
        if starts != 1 || ends != 1 {
            return None;
        }
        // The reference run travels whole: it holds the reference alone,
        // its properties and the attributes of its root aside (else the
        // staged route keeps the rest).
        let transported = source_paragraph.runs[*reference_run].clone();
        if transported.content.len() != 1
            || transported.extra_xml_positions.len() != transported.extra_xml.len()
            || !transported
                .extra_xml_positions
                .iter()
                .all(|encoded| CT_R::raw_child_is_root_attributes(*encoded))
            || !transported.alt_drawings.is_empty()
        {
            return None;
        }
        // The current range on the accepted run axis: validates the source
        // projection (and detects a same-paragraph no-op move).
        let (_, false, Some(current_start), Some(current_end)) = source_paragraph
            .accepted_comment_projection(id, false)
            .ok()?
        else {
            return None;
        };
        if source_slot == dest_slot
            && (current_start, current_end) == (range.start.run_index, range.end.run_index)
        {
            return Some(MovedComment { blocks: Vec::new() });
        }
        // The accepted index of the reference run: proves it sits on the
        // accepted run axis, and lets a same-paragraph move rebase the
        // destination's run boundaries after it.
        let mut reference_index = None;
        for (index, path) in source_paragraph.accepted_run_paths().iter().enumerate() {
            if source_paragraph
                .accepted_run(path)?
                .content
                .iter()
                .any(is_reference)
            {
                reference_index.replace(index).is_none().then_some(())?;
            }
        }
        let reference_index = reference_index?;
        let mut source_moved = source_paragraph.as_ref().clone();
        // Without its root's attributes the emptied run goes whole, as the
        // staged route removes it.
        let emptied = &mut source_moved.runs[*reference_run];
        emptied.extra_xml.clear();
        emptied.extra_xml_positions.clear();
        source_moved.remove_comment_anchors(&[id]);
        let left = source_moved.comment_ranges.iter().any(|marker| {
            let (CommentRangeMarker::Start { id: found, .. }
            | CommentRangeMarker::End { id: found, .. }) = marker;
            *found == id
        }) || source_moved
            .runs
            .iter()
            .any(|run| run.content.iter().any(is_reference));
        if left || source_moved.runs.len() + 1 != source_paragraph.runs.len() {
            return None;
        }
        if range.start.run_index > range.end.run_index {
            return None;
        }
        if source_slot == dest_slot {
            let rebased = |run_index: usize| run_index - usize::from(run_index > reference_index);
            let (start, end) = (rebased(range.start.run_index), rebased(range.end.run_index));
            if start > end {
                return None;
            }
            source_moved
                .anchor_accepted_range(Some(start), Some(end), RangeAnchor::Comment(id))
                .ok()?;
            replace_written_comment_reference(&mut source_moved, is_reference, transported)?;
            return Some(MovedComment {
                blocks: vec![(source_slot, source_moved)],
            });
        }
        if source_moved.runs.is_empty() {
            return None;
        }
        let mut dest_moved = dest_paragraph.clone();
        dest_moved
            .anchor_accepted_range(
                Some(range.start.run_index),
                Some(range.end.run_index),
                RangeAnchor::Comment(id),
            )
            .ok()?;
        replace_written_comment_reference(&mut dest_moved, is_reference, transported)?;
        let mut blocks = vec![(source_slot, source_moved), (dest_slot, dest_moved)];
        blocks.sort_by_key(|(slot, _)| *slot);
        Some(MovedComment { blocks })
    }

    /// Whether comment `id` is defined, is the root of its thread and has
    /// no reply, read from the comments and extended comments models.
    fn comment_is_root_without_replies(&self, id: i32) -> bool {
        let Some(comment) = self
            .comments
            .as_ref()
            .and_then(|comments| comments.comments.iter().find(|comment| comment.id == id))
        else {
            return false;
        };
        let Some(extended) = self.comments_extended.as_ref() else {
            return true;
        };
        let own = comment
            .paragraph_ids
            .iter()
            .filter_map(|para_id| para_id.as_deref().map(str::to_ascii_uppercase))
            .collect::<HashSet<_>>();
        extended.comments.iter().all(|entry| {
            let entry_id = entry.para_id.to_ascii_uppercase();
            let parent = entry.para_id_parent.as_deref().map(str::to_ascii_uppercase);
            !(own.contains(&entry_id) && parent.is_some())
                && !parent.as_ref().is_some_and(|parent| own.contains(parent))
        })
    }
}

/// The direct body paragraph(s) edited by moving a comment in place, sorted by
/// ascending slot; empty when the comment already sits on the target range.
struct MovedComment {
    blocks: Vec<(usize, CT_P)>,
}

/// Put the original reference run `transported` in place of the reference run
/// anchoring just wrote into `paragraph`.
fn replace_written_comment_reference(
    paragraph: &mut CT_P,
    is_reference: impl Fn(&RunContent) -> bool,
    transported: CT_R,
) -> Option<()> {
    let written = paragraph
        .runs
        .iter()
        .enumerate()
        .filter(|(_, run)| run.content.iter().any(&is_reference))
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    let [written] = written.as_slice() else {
        return None;
    };
    paragraph.runs[*written] = transported;
    Some(())
}
