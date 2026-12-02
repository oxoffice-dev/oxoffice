//! Comment marks written in place in direct body paragraphs: the facade
//! changes the live document, and the paragraphs and the new comment story
//! are published alone, every other handle kept.

use super::paragraph_in_place::BlocksPublication;
use super::*;

/// Puts an in-place edit back on every exit but a publication: an error,
/// the whole route, a panic.
struct HeldEdit<'a> {
    document: &'a mut PyDocument,
    undo: Option<oxoffice_docx::EditUndo>,
}

impl Drop for HeldEdit<'_> {
    fn drop(&mut self) {
        if let Some(undo) = self.undo.take() {
            self.document.inner.undo_edit(undo);
        }
    }
}

impl PyDocument {
    /// Publish an in-place edit that changed one or more direct body
    /// paragraphs at the slots of `previous` (each was the block beside its
    /// slot, one paragraph for one) and, with `story`, added that story in a
    /// related part (a note or a comment, the last entry of its part): each
    /// paragraph keeps its owner and properties states and its runs are born
    /// again, then the story's owners are born; every other owner keeps its
    /// states, all under one revision.
    ///
    /// [`BlocksPublication::WholeRoute`] with nothing published when any
    /// half cannot be taken.
    pub(crate) fn publish_body_paragraphs_and_story(
        &mut self,
        py: Python<'_>,
        previous: &[(usize, oxoffice_docx_oxml::BodyContent)],
        story: Option<&oxoffice_docx::StoryId>,
        operation: &'static str,
        #[cfg(debug_assertions)] before: &oxoffice_docx::Document,
    ) -> PyResult<BlocksPublication> {
        let blocks = previous
            .iter()
            .map(|(slot, block)| (*slot, block))
            .collect::<Vec<_>>();
        self.publish_body_paragraphs_and_optional_story(
            py,
            &blocks,
            story,
            operation,
            #[cfg(debug_assertions)]
            before,
        )
    }

    /// Whether [`Self::publish_body_paragraphs_and_story`] can take an
    /// edit of the direct body paragraphs at `slots`, from the inventory
    /// alone, before the edit runs. The caller ensured the Word authority.
    fn body_paragraphs_publishable(&self, slots: &[usize]) -> bool {
        !slots.is_empty() && slots.iter().all(|slot| self.publishable_body_slot(*slot))
    }

    /// Add the reply of `Document.reply_to` on the live document when the
    /// facade writes its marks in place in direct body paragraphs
    /// ([`oxoffice_docx::Document::reply_in_place_slots`]) that a block
    /// replacement publishes, and the comments part is published by part:
    /// the paragraphs and the reply's story are published alone
    /// ([`Self::publish_body_paragraphs_and_story`]), every other handle
    /// stays. `Ok(None)` leaves the document and every handle as they were,
    /// for the whole route, decided before the edit where the inventory
    /// tells. A refusal of the edit leaves them as they were too, and is the
    /// answer.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn reply_in_place(
        &mut self,
        py: Python<'_>,
        parent_id: i32,
        author: &str,
        initials: Option<&str>,
        text: &str,
        date: oxoffice_docx::CommentDate<'_>,
    ) -> PyResult<Option<i32>> {
        const OPERATION: &str = "Document.reply_to";
        let Some(slots) = self.inner.reply_in_place_slots(parent_id) else {
            return Ok(None);
        };
        self.ensure_word_authority(py)?;
        if !self.body_paragraphs_publishable(&slots)
            || !self.annotation_part_published(py, oxoffice_docx::StoryKind::Comment)?
        {
            return Ok(None);
        }
        #[cfg(debug_assertions)]
        let before = self.inner.clone_for_staging();
        self.inner.hold_edit_undo();
        let held_undo = super::block_edits_in_place::HeldUndo {
            document: &mut self.inner,
            armed: true,
        };
        let replied = held_undo
            .document
            .reply_to_with_initials(parent_id, author, initials, text, date);
        let undo = held_undo.take();
        let id = match replied {
            Ok(id) => id,
            Err(error) => {
                if let Some(undo) = undo {
                    self.inner.undo_edit(undo);
                }
                return Err(docx_to_pyerr(py, error));
            }
        };
        let undo = undo.expect("a reply in body paragraphs edits in place");
        let report = undo.report();
        let previous = undo
            .previous_body_units()
            .filter(|(slot, _)| report.body_blocks.iter().any(|change| change.slot == *slot))
            .map(|(slot, blocks)| blocks.first().cloned().map(|block| (slot, block)))
            .collect::<Option<Vec<_>>>();
        let mut held = HeldEdit {
            document: self,
            undo: Some(undo),
        };
        let (Some(previous), Ok(Some(story))) = (previous, held.document.inner.comment_story(id))
        else {
            return Ok(None);
        };
        let published = held.document.publish_body_paragraphs_and_story(
            py,
            &previous,
            Some(&story),
            OPERATION,
            #[cfg(debug_assertions)]
            &before,
        )?;
        if published != BlocksPublication::Published {
            return Ok(None);
        }
        held.undo = None;
        Ok(Some(id))
    }

    /// Accept (`accept`) or reject revision `id` on the live document when
    /// the facade resolves it in place in direct body paragraphs
    /// ([`oxoffice_docx::Document::revision_id_in_place_slots`]) that a
    /// block replacement publishes: those paragraphs are published alone
    /// ([`Self::publish_body_paragraphs_and_story`]), every other handle
    /// stays, and a resolution that changes nothing keeps every handle.
    /// `Ok(None)` leaves the document and every handle as they were, for
    /// the whole route, decided before the edit. A refusal of the facade
    /// leaves them as they were too, and is the answer.
    pub(super) fn revision_id_in_place(
        &mut self,
        py: Python<'_>,
        id: i32,
        accept: bool,
        operation: &'static str,
    ) -> PyResult<Option<usize>> {
        let Some(slots) = self.inner.revision_id_in_place_slots(id, accept) else {
            return Ok(None);
        };
        self.ensure_word_authority(py)?;
        if !self.body_paragraphs_publishable(&slots) {
            return Ok(None);
        }
        #[cfg(debug_assertions)]
        let before = self.inner.clone_for_staging();
        self.inner.hold_edit_undo();
        let held_undo = super::block_edits_in_place::HeldUndo {
            document: &mut self.inner,
            armed: true,
        };
        let resolved = if accept {
            held_undo.document.accept_revision_id(id)
        } else {
            held_undo.document.reject_revision_id(id)
        };
        let undo = held_undo.take();
        let count = match resolved {
            Ok(count) => count,
            Err(error) => {
                if let Some(undo) = undo {
                    self.inner.undo_edit(undo);
                }
                return Err(docx_to_pyerr(py, error));
            }
        };
        // Nothing changed in place: every handle stays.
        let Some(undo) = undo else {
            return Ok(Some(count));
        };
        let report = undo.report();
        let previous = undo
            .previous_body_units()
            .filter(|(slot, _)| report.body_blocks.iter().any(|change| change.slot == *slot))
            .map(|(slot, blocks)| blocks.first().cloned().map(|block| (slot, block)))
            .collect::<Option<Vec<_>>>();
        let mut held = HeldEdit {
            document: self,
            undo: Some(undo),
        };
        let Some(previous) = previous else {
            return Ok(None);
        };
        match held.document.publish_body_paragraphs_and_story(
            py,
            &previous,
            None,
            operation,
            #[cfg(debug_assertions)]
            &before,
        )? {
            BlocksPublication::Published | BlocksPublication::Unchanged => {
                held.undo = None;
                Ok(Some(count))
            }
            BlocksPublication::WholeRoute => Ok(None),
        }
    }

    /// Move comment `id` onto `range` on the live document when the facade
    /// moves it in place within one or between two direct body paragraphs
    /// ([`oxoffice_docx::Document::move_comment_in_block`], the range's
    /// paragraph found from the inventory's pieces): those paragraph(s) are
    /// published alone, every other handle kept, and a move onto the
    /// comment's own range keeps every handle. `Ok(false)` leaves the
    /// document and every handle as they were, for the whole route, decided
    /// before the edit where the inventory tells.
    pub(super) fn move_comment_in_place(
        &mut self,
        py: Python<'_>,
        id: i32,
        range: &PyStoryRunRange,
    ) -> PyResult<bool> {
        const OPERATION: &str = "Document.move_comment";
        let (Some(start), Some(end)) = (
            self.in_place_location(py, &range.start.item)?,
            self.in_place_location(py, &range.end.item)?,
        ) else {
            return Ok(false);
        };
        if start != end {
            return Ok(false);
        }
        let Some(block) = self.story_item_block(py, &start)? else {
            return Ok(false);
        };
        let native = oxoffice_docx::StoryRunRange {
            start: oxoffice_docx::StoryRunPosition {
                location: start,
                run_index: range.start.run_index,
            },
            end: oxoffice_docx::StoryRunPosition {
                location: end,
                run_index: range.end.run_index,
            },
        };
        let Some(slots) = self.inner.move_comment_in_place_slots(id, &native, block) else {
            return Ok(false);
        };
        self.ensure_word_authority(py)?;
        if !slots.is_empty() && !self.body_paragraphs_publishable(&slots) {
            return Ok(false);
        }
        #[cfg(debug_assertions)]
        let before = self.inner.clone_for_staging();
        self.inner.hold_edit_undo();
        let held_undo = super::block_edits_in_place::HeldUndo {
            document: &mut self.inner,
            armed: true,
        };
        let moved = held_undo.document.move_comment_in_block(id, &native, block);
        let undo = held_undo.take();
        match moved {
            Ok(Some(())) => {}
            Ok(None) => {
                if let Some(undo) = undo {
                    self.inner.undo_edit(undo);
                }
                return Ok(false);
            }
            Err(error) => {
                if let Some(undo) = undo {
                    self.inner.undo_edit(undo);
                }
                return Err(docx_to_pyerr(py, error));
            }
        }
        // Already on the target range: nothing changed, every handle stays.
        let Some(undo) = undo else {
            return Ok(true);
        };
        let report = undo.report();
        let previous = undo
            .previous_body_units()
            .filter(|(slot, _)| report.body_blocks.iter().any(|change| change.slot == *slot))
            .map(|(slot, blocks)| blocks.first().cloned().map(|block| (slot, block)))
            .collect::<Option<Vec<_>>>();
        let mut held = HeldEdit {
            document: self,
            undo: Some(undo),
        };
        let Some(previous) = previous else {
            return Ok(false);
        };
        match held.document.publish_body_paragraphs_and_story(
            py,
            &previous,
            None,
            OPERATION,
            #[cfg(debug_assertions)]
            &before,
        )? {
            BlocksPublication::Published | BlocksPublication::Unchanged => {
                held.undo = None;
                Ok(true)
            }
            BlocksPublication::WholeRoute => Ok(false),
        }
    }
}
