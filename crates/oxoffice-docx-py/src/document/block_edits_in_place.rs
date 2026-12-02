//! Facade edits of direct body blocks made in place under one `BodyBlocks`
//! unit and published by the block replacement splice
//! ([`PyDocument::publish_body_blocks_replaced`]), and the direct body block
//! that holds a story item, read from the inventory pieces.

use super::paragraph_in_place::{BlockRetention, BlocksPublication};
use super::*;

/// Stops holding the edit undo however the edit ends; an edit that panics
/// or fails leaves the document as it was. Arm it right after
/// `hold_edit_undo`; [`HeldUndo::take`] ends the hold and hands the undo
/// over.
pub(super) struct HeldUndo<'a> {
    pub(super) document: &'a mut oxoffice_docx::Document,
    pub(super) armed: bool,
}

impl Drop for HeldUndo<'_> {
    fn drop(&mut self) {
        let undo = self.document.take_edit_undo();
        if self.armed
            && let Some(undo) = undo
        {
            self.document.undo_edit(undo);
        }
    }
}

impl HeldUndo<'_> {
    pub(super) fn take(mut self) -> Option<oxoffice_docx::EditUndo> {
        self.armed = false;
        self.document.take_edit_undo()
    }
}

impl PyDocument {
    /// The location of `item` for an in-place route, when it names an item
    /// of the main part's body, its table cells or text boxes: checked as
    /// [`Self::native_location`] checks it, without listing the stories,
    /// which reads the whole main part for the fingerprints the staged route
    /// checks. The in-place routes find the item in its block instead; the
    /// staged route a caller falls back to takes [`Self::native_location`].
    pub(crate) fn in_place_location(
        &self,
        py: Python<'_>,
        item: &PyStoryItem,
    ) -> PyResult<Option<oxoffice_docx::ContentLocation>> {
        use oxoffice_docx::StoryKind;
        self.validate_owned_item(py, item)?;
        if item.binding.is_none()
            && item.story.binding.is_none()
            && item.revision != self.revisions.current()
        {
            // The staged route's location refuses it.
            return Ok(None);
        }
        let story = &item.story;
        let Some(kind) = [StoryKind::Body, StoryKind::TableCell, StoryKind::TextBox]
            .into_iter()
            .find(|kind| story_kind_name(*kind) == story.kind)
        else {
            return Ok(None);
        };
        Ok(Some(oxoffice_docx::ContentLocation::new(
            oxoffice_docx::StoryId::new(kind, story.part_name.clone(), story.owner_index),
            story_item_kind_from_name(&item.kind)?,
            item.index_path.clone(),
        )))
    }

    /// The direct body block that holds the story item at `location`, from
    /// the pieces of the inventory, without reading the stories: its slot,
    /// the index of the item's story owner among the block's owners of its
    /// kind (0 for the body) and the index of the item among that owner's
    /// items inside the block. `None` when the item is not in the main
    /// part's body, its table cells or text boxes, or the pieces do not
    /// tell.
    pub(crate) fn story_item_block(
        &mut self,
        py: Python<'_>,
        location: &oxoffice_docx::ContentLocation,
    ) -> PyResult<Option<oxoffice_docx::ControlBlock>> {
        use oxoffice_docx::StoryKind;
        let story = location.story();
        let kind = story.kind();
        if !matches!(
            kind,
            StoryKind::Body | StoryKind::TableCell | StoryKind::TextBox
        ) || (kind == StoryKind::Body && story.owner_index() != 0)
            || location.index_path().len() != 1
        {
            return Ok(None);
        }
        self.ensure_word_authority(py)?;
        let Some(pieces) = self.pieces.as_ref() else {
            return Ok(None);
        };
        let context = self.inner.body_item_context();
        if pieces.context.as_ref() != Some(&context)
            || pieces.blocks.len() != self.inner.body_children().len()
            || story.part_name() != context.part_name()
        {
            return Ok(None);
        }
        // A body item is counted among the body's items, an item of a cell
        // or a text box by its story among the block's stories.
        let index = location.index_path()[0];
        let target = if kind == StoryKind::Body {
            index
        } else {
            story.owner_index()
        };
        let mut base = 0;
        for (slot, piece) in pieces.blocks.iter().enumerate() {
            let Some(owners) = piece.owners.as_ref() else {
                return Ok(None);
            };
            let count = match kind {
                StoryKind::Body => owners.body_items,
                StoryKind::TableCell => owners.cell_stories,
                _ => owners.text_boxes,
            };
            if target < base + count {
                let local = target - base;
                return Ok(Some(if kind == StoryKind::Body {
                    oxoffice_docx::ControlBlock {
                        slot,
                        owner_index: 0,
                        item_index: local,
                    }
                } else {
                    oxoffice_docx::ControlBlock {
                        slot,
                        owner_index: local,
                        item_index: index,
                    }
                }));
            }
            base += count;
        }
        Ok(None)
    }

    /// Run `edit`, a facade edit of direct body blocks made in place under
    /// one `BodyBlocks` unit, and publish the blocks it changed with the
    /// block replacement splice. `Ok(None)` from the edit, or a shape the
    /// splice does not take, leaves the document and every handle as they
    /// were and answers `Ok(None)`: the caller then takes its own route. An
    /// edit or a publication that fails leaves them as they were too, and
    /// its error is returned.
    pub(crate) fn publish_blocks_edited_in_place<T: Send>(
        &mut self,
        py: Python<'_>,
        operation: &'static str,
        retention: BlockRetention,
        edit: impl FnOnce(&mut oxoffice_docx::Document) -> oxoffice_docx::Result<Option<T>> + Send,
    ) -> PyResult<Option<T>> {
        self.ensure_word_authority(py)?;
        #[cfg(debug_assertions)]
        let before_document = self.inner.clone_for_staging();
        self.inner.hold_edit_undo();
        let held = HeldUndo {
            document: &mut self.inner,
            armed: true,
        };
        let (result, held) = py.detach(move || {
            let result = edit(held.document);
            (result, held)
        });
        let value = match result {
            Ok(Some(value)) => value,
            // Dropping the guard undoes whatever the edit left.
            Ok(None) => return Ok(None),
            Err(error) => {
                drop(held);
                return Err(docx_to_pyerr(py, error));
            }
        };
        let Some(undo) = held.take() else {
            return Ok(Some(value));
        };
        let Some(change) = undo.report().body.filter(|_| undo.report().changed()) else {
            if undo.report().changed() {
                // A unit other than the body changed: not an edit of blocks.
                self.inner.undo_edit(undo);
                return Ok(None);
            }
            return Ok(Some(value));
        };
        let previous = undo
            .previous_body_blocks()
            .map(<[_]>::to_vec)
            .unwrap_or_default();
        // A publication that panics leaves the inventory as it was: put the
        // blocks back before the panic goes on.
        let published = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.publish_body_blocks_replaced_with_debug_before(
                py,
                change.slot,
                &previous,
                change.inserted,
                operation,
                retention,
                #[cfg(debug_assertions)]
                Some(before_document),
            )
        }));
        let published = match published {
            Ok(published) => published,
            Err(panic) => {
                self.inner.undo_edit(undo);
                std::panic::resume_unwind(panic);
            }
        };
        match published {
            Ok(BlocksPublication::Unchanged | BlocksPublication::Published) => Ok(Some(value)),
            Ok(BlocksPublication::WholeRoute) => {
                self.inner.undo_edit(undo);
                Ok(None)
            }
            Err(error) => {
                self.inner.undo_edit(undo);
                Err(error)
            }
        }
    }

    /// Run `Document::add_heading_hyperlink_in_blocks` and publish the edited
    /// source block (plus refresh the cached piece of any distinct heading
    /// block that received only a bookmark marker, whose owners did not
    /// change) under one revision, with full rollback on refusal, error, or
    /// panic.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add_heading_hyperlink_in_place(
        &mut self,
        py: Python<'_>,
        source_index: usize,
        heading_index: usize,
        source_location: &oxoffice_docx::ContentLocation,
        heading_location: &oxoffice_docx::ContentLocation,
        text: &str,
        tooltip: Option<&str>,
    ) -> PyResult<Option<(usize, oxoffice_docx::AcceptedRunPath)>> {
        self.ensure_word_authority(py)?;
        self.inner.hold_edit_undo();
        let held = HeldUndo {
            document: &mut self.inner,
            armed: true,
        };
        let (result, held) = py.detach(move || {
            let result = held.document.add_heading_hyperlink_in_blocks(
                source_index,
                heading_index,
                source_location,
                heading_location,
                text,
                tooltip,
            );
            (result, held)
        });
        let oxoffice_docx::HeadingHyperlinkInPlace {
            source_slot,
            heading_slot,
            run_index,
            run_path,
        } = match result {
            Ok(Some(value)) => value,
            Ok(None) => return Ok(None),
            Err(error) => {
                drop(held);
                return Err(docx_to_pyerr(py, error));
            }
        };
        let Some(undo) = held.take() else {
            return Ok(Some((run_index, run_path)));
        };
        let Some(old_source) = undo
            .previous_body_units()
            .into_iter()
            .find_map(|(slot, blocks)| (slot == source_slot).then(|| blocks.to_vec()))
        else {
            self.inner.undo_edit(undo);
            return Ok(None);
        };
        if old_source.len() != 1 {
            self.inner.undo_edit(undo);
            return Ok(None);
        }
        // If a distinct heading block received a new bookmark marker, verify
        // its owners are unchanged and swap its cached piece before publishing
        // `source_slot`, restoring it on any rollback.
        let mut old_heading_piece = None;
        if let Some(h_slot) = heading_slot {
            if !self.reread_inserted_blocks(h_slot, 1) {
                self.inner.undo_edit(undo);
                return Ok(None);
            }
            let new_block = &self.inner.body_children()[h_slot];
            let Some(new_owners) = word_block_owners(&self.inner, new_block).ok().flatten() else {
                self.inner.undo_edit(undo);
                return Ok(None);
            };
            let context = self.inner.body_item_context();
            let can_refresh = self.pieces.as_ref().is_some_and(|pieces| {
                pieces.context.as_ref() == Some(&context)
                    && pieces.blocks.get(h_slot).is_some_and(|piece| {
                        piece.owners.as_ref().is_some_and(|old| {
                            old.body_items == new_owners.body_items
                                && old.tables == new_owners.tables
                                && old.cell_stories == new_owners.cell_stories
                                && old.text_boxes == new_owners.text_boxes
                                && old.facts.paragraphs.len() == new_owners.facts.paragraphs.len()
                                && old
                                    .facts
                                    .paragraphs
                                    .iter()
                                    .zip(&new_owners.facts.paragraphs)
                                    .all(|((loc_a, text_a, runs_a), (loc_b, text_b, runs_b))| {
                                        same_content_owner(loc_a, loc_b)
                                            && text_a == text_b
                                            && runs_a == runs_b
                                    })
                                && old.facts.links.len() == new_owners.facts.links.len()
                                && old
                                    .facts
                                    .links
                                    .iter()
                                    .zip(&new_owners.facts.links)
                                    .all(|(loc_a, loc_b)| same_content_owner(loc_a, loc_b))
                        })
                    })
            });
            if !can_refresh {
                self.inner.undo_edit(undo);
                return Ok(None);
            }
            let replacement = std::sync::Arc::new(WordBlockPiece {
                block: std::sync::Arc::new(new_block.clone()),
                owners: Some(new_owners),
            });
            let slot_ref = &mut self.pieces.as_mut().expect("active pieces").blocks[h_slot];
            old_heading_piece = Some((h_slot, std::mem::replace(slot_ref, replacement)));
        }
        let published = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.publish_body_blocks_replaced(
                py,
                source_slot,
                &old_source,
                1,
                "Document.add_heading_hyperlink",
                BlockRetention::EditedParagraphKeepsItsOwner,
            )
        }));
        let restore_heading =
            |doc: &mut Self, old: Option<(usize, std::sync::Arc<WordBlockPiece>)>| {
                if let Some((h_slot, piece)) = old
                    && let Some(pieces) = doc.pieces.as_mut()
                    && let Some(slot_ref) = pieces.blocks.get_mut(h_slot)
                {
                    *slot_ref = piece;
                }
            };
        let published = match published {
            Ok(published) => published,
            Err(panic) => {
                restore_heading(self, old_heading_piece);
                self.inner.undo_edit(undo);
                std::panic::resume_unwind(panic);
            }
        };
        match published {
            Ok(BlocksPublication::Unchanged | BlocksPublication::Published) => {
                Ok(Some((run_index, run_path)))
            }
            Ok(BlocksPublication::WholeRoute) => {
                restore_heading(self, old_heading_piece);
                self.inner.undo_edit(undo);
                Ok(None)
            }
            Err(error) => {
                restore_heading(self, old_heading_piece);
                self.inner.undo_edit(undo);
                Err(error)
            }
        }
    }

    /// Run `edit`, a facade edit that may change direct body blocks in place
    /// without changing any owner they hold (the extents of their pictures),
    /// and refresh the pieces of the blocks it changed. Nothing is
    /// published: every handle stays, as no element a handle names changed.
    /// A piece that did not hold the block before the edit stays as it is:
    /// the next publication reads that block again.
    pub(crate) fn edit_blocks_keeping_owners<T: Send>(
        &mut self,
        py: Python<'_>,
        edit: impl FnOnce(&mut oxoffice_docx::Document) -> oxoffice_docx::Result<T> + Send,
    ) -> PyResult<T> {
        self.ensure_word_authority(py)?;
        self.inner.hold_edit_undo();
        let held = HeldUndo {
            document: &mut self.inner,
            armed: true,
        };
        let (result, held) = py.detach(move || {
            let result = edit(held.document);
            (result, held)
        });
        let value = match result {
            Ok(value) => value,
            Err(error) => {
                drop(held);
                return Err(docx_to_pyerr(py, error));
            }
        };
        let Some(undo) = held.take() else {
            return Ok(value);
        };
        let context = self.inner.body_item_context();
        let mut refreshed = Vec::new();
        if let Some(pieces) = self.pieces.as_ref()
            && pieces.context.as_ref() == Some(&context)
            && pieces.blocks.len() == self.inner.body_children().len()
        {
            for (slot, previous) in undo.previous_body_units() {
                let ([previous], Some(piece), Some(block)) = (
                    previous,
                    pieces.blocks.get(slot),
                    self.inner.body_children().get(slot),
                ) else {
                    continue;
                };
                if !aligned_block(piece, previous) || piece.block.as_ref() == block {
                    continue;
                }
                // The edit refuses a block that reads back with other runs:
                // a kept handle names the owner it named.
                debug_assert_eq!(
                    piece.block.owner_shape(),
                    block.owner_shape(),
                    "an edit keeping the owners changed the owners of block {slot}"
                );
                if let Ok(Some(owners)) = word_block_owners(&self.inner, block) {
                    refreshed.push((
                        slot,
                        std::sync::Arc::new(WordBlockPiece {
                            block: std::sync::Arc::new(block.clone()),
                            owners: Some(owners),
                        }),
                    ));
                }
            }
        }
        if let Some(pieces) = self.pieces.as_mut() {
            for (slot, piece) in refreshed {
                pieces.blocks[slot] = piece;
            }
        }
        #[cfg(debug_assertions)]
        self.assert_word_inventory_rebuilds(false);
        Ok(value)
    }

    /// Run `edit`, a facade form operation made in place on the direct body
    /// blocks that hold its targets (one `BodyBlocks` unit per block), the
    /// header and footer parts that hold them and the custom XML items its
    /// bound controls write, and publish it: a changed block keeps every
    /// handle when it holds the stories, items, paragraphs, tables and links
    /// it held (a value or a placeholder written inside a control keeps the
    /// control and every element around it), the owners of a changed header
    /// or footer part are read again from that part alone. `Ok(None)` from
    /// the edit, or a block of another shape, leaves the document and every
    /// handle as they were and answers `Ok(None)`: the caller then takes its
    /// staged route. An edit or a publication that fails leaves the document
    /// as it was.
    pub(crate) fn publish_form_edited_in_place(
        &mut self,
        py: Python<'_>,
        operation: &'static str,
        edit: impl FnOnce(
            &mut oxoffice_docx::Document,
        ) -> oxoffice_docx::Result<Option<oxoffice_docx::FormEdit>>
        + Send,
    ) -> PyResult<Option<Vec<usize>>> {
        self.ensure_word_authority(py)?;
        #[cfg(debug_assertions)]
        let before = self.inner.clone_for_staging();
        self.inner.hold_edit_undo();
        let held = HeldUndo {
            document: &mut self.inner,
            armed: true,
        };
        let (result, held) = py.detach(move || {
            let result = edit(held.document);
            (result, held)
        });
        let edited = match result {
            Ok(Some(edited)) => edited,
            // Dropping the guard undoes whatever the edit left.
            Ok(None) => return Ok(None),
            Err(error) => {
                drop(held);
                return Err(docx_to_pyerr(py, error));
            }
        };
        let Some(undo) = held.take() else {
            return Ok(Some(edited.counts));
        };
        // One story publication at most: a second one that failed could not
        // put back the handles of the first.
        if edited.stories.len() > 1 {
            self.inner.undo_edit(undo);
            return Ok(None);
        }
        let slots = undo
            .report()
            .body_blocks
            .iter()
            .map(|change| change.slot)
            .collect::<Vec<_>>();
        if !slots.is_empty() {
            match self.blocks_keeping_owners(&slots) {
                // The blocks are kept before a story is published: a story
                // publication reads the whole inventory (and checks it in
                // debug builds), so the body's owners must already read what
                // the blocks hold.
                Some(kept) => self.keep_block_owners(kept),
                None => {
                    self.inner.undo_edit(undo);
                    return Ok(None);
                }
            }
        }
        for story in &edited.stories {
            let published = self
                .splice_story_owners(
                    py,
                    operation,
                    story,
                    #[cfg(debug_assertions)]
                    &before,
                )
                .and_then(|spliced| {
                    if spliced {
                        return Ok(());
                    }
                    let prepared = self.prepare_story_revision(
                        py,
                        operation,
                        story,
                        #[cfg(debug_assertions)]
                        &before,
                    )?;
                    self.commit_story_revision(prepared)
                });
            if let Err(error) = published {
                // The blocks are already kept, so the inventory holds what
                // the undone edit wrote: read it again from the document the
                // undo put back.
                self.inner.undo_edit(undo);
                self.ensure_word_authority(py)?;
                return Err(error);
            }
        }
        #[cfg(debug_assertions)]
        if self.snapshot_scope.is_some() {
            self.assert_word_inventory_rebuilds(false);
        }
        Ok(Some(edited.counts))
    }

    /// Read the owners of the direct body blocks at `slots` again after an
    /// edit inside them, and keep them in their pieces; false, changing
    /// nothing, when one block now holds other stories, items, paragraphs,
    /// tables or links than it held.
    pub(super) fn follow_blocks_keeping_owners(&mut self, slots: &[usize]) -> bool {
        match self.blocks_keeping_owners(slots) {
            Some(kept) => {
                self.keep_block_owners(kept);
                true
            }
            None => false,
        }
    }

    /// What [`Self::follow_blocks_keeping_owners`] keeps, read without
    /// changing anything; `None` when a block holds other owners than it held.
    fn blocks_keeping_owners(&self, slots: &[usize]) -> Option<KeptBlocks> {
        let mut read = Vec::with_capacity(slots.len());
        for &slot in slots {
            let live = self.inner.body_children().get(slot)?;
            let Ok(Some(owners)) = word_block_owners(&self.inner, live) else {
                return None;
            };
            read.push((slot, live.clone(), owners));
        }
        let pieces = self.pieces.as_ref()?;
        if pieces.context.as_ref() != Some(&self.inner.body_item_context())
            || pieces.blocks.len() != self.inner.body_children().len()
        {
            return None;
        }
        let shape = |owners: &WordBlockOwners| {
            (
                owners.body_items,
                owners.cell_stories,
                owners.text_boxes,
                owners.tables,
                owners.paragraphs.clone(),
                owners.relationships.clone(),
                owners.facts.links.len(),
            )
        };
        // The text a paragraph owner of a changed block reads, at its route
        // in the document: the block's owners keep their places.
        let body = oxoffice_docx::StoryId::body();
        let mut texts = Vec::new();
        for (slot, _, owners) in &read {
            let held = pieces.blocks[*slot].owners.as_ref()?;
            if shape(held) != shape(owners) {
                return None;
            }
            let mut before = (0, (0, 0));
            for piece in &pieces.blocks[..*slot] {
                let owners = piece.owners.as_ref()?;
                before.0 += owners.body_items;
                before.1.0 += owners.cell_stories;
                before.1.1 += owners.text_boxes;
            }
            let old = word_piece_owner_addresses(held.facts.clone(), 0);
            let new = word_piece_owner_addresses(owners.facts.clone(), 0);
            if old.len() != new.len() {
                return None;
            }
            for (old, new) in old.iter().zip(new) {
                // Every owner keeps its route and its parent: a run that left
                // a tracked change around it has another path, and its
                // handle would name a run no longer there.
                if !old.location.same_route(&new.location) || old.parent != new.parent {
                    return None;
                }
                match (&old.read_facts, new.read_facts, &new.location) {
                    (WordReadFacts::None, WordReadFacts::None, _) => {}
                    (WordReadFacts::Table(was), WordReadFacts::Table(is), _) if *was == is => {}
                    (WordReadFacts::Paragraph(was), WordReadFacts::Paragraph(is), _)
                        if *was == is => {}
                    (
                        WordReadFacts::Paragraph(_),
                        WordReadFacts::Paragraph(is),
                        WordOwnerLocation::Paragraph(local),
                    ) => {
                        let placed =
                            WordOwnerLocation::Paragraph(placed_route(local, &body, before));
                        self.indexes.find(&self.owners, &placed)?;
                        texts.push((placed, is));
                    }
                    _ => return None,
                }
            }
        }
        Some(KeptBlocks { read, texts })
    }

    /// Keep what [`Self::blocks_keeping_owners`] read. The paragraph owners
    /// are found by their routes now: a story publication made since then
    /// may have renumbered the owner keys.
    fn keep_block_owners(&mut self, KeptBlocks { read, texts }: KeptBlocks) {
        for (location, text) in texts {
            let key = self.indexes.find(&self.owners, &location);
            debug_assert!(
                key.is_some(),
                "a kept paragraph owner is found by its route"
            );
            if let Some(key) = key {
                self.owners[key].read_facts = WordReadFacts::Paragraph(text);
            }
        }
        let Some(pieces) = &mut self.pieces else {
            return;
        };
        for (slot, live, owners) in read {
            pieces.blocks[slot] = std::sync::Arc::new(WordBlockPiece {
                block: std::sync::Arc::new(live),
                owners: Some(owners),
            });
        }
    }

    /// The location of the direct body paragraph whose owner state is
    /// `state`, for an in-place route, read from the inventory alone: `None`
    /// for a paragraph anywhere else, which keeps its route.
    pub(crate) fn in_place_paragraph_location(
        &mut self,
        py: Python<'_>,
        state: &RevisionState,
    ) -> PyResult<Option<oxoffice_docx::ContentLocation>> {
        self.ensure_word_authority(py)?;
        let Some((selected, _)) = self.plain_paragraph_owner(state) else {
            return Ok(None);
        };
        let WordOwnerLocation::Paragraph(location) = &*self.owners[selected].location() else {
            return Ok(None);
        };
        Ok(Some(location.clone()))
    }

    /// Replace the XML of the direct body paragraph at `location` in place
    /// (`Document::replace_paragraph_xml_in_block`) and publish it as
    /// `Paragraph.text` publishes its paragraph: the paragraph's handle
    /// stays, its runs retire, every other handle stays. `false`, with
    /// nothing changed, when the in-place route does not take it: the
    /// caller takes the staged route. A refusal leaves the document and
    /// every handle as they were.
    pub(crate) fn replace_paragraph_xml_in_place(
        &mut self,
        py: Python<'_>,
        location: &oxoffice_docx::ContentLocation,
        xml: &str,
    ) -> PyResult<bool> {
        let Some(block) = self.story_item_block(py, location)? else {
            return Ok(false);
        };
        Ok(self
            .publish_blocks_edited_in_place(
                py,
                "Paragraph.replace_xml",
                BlockRetention::EditedParagraphKeepsItsOwner,
                |document| document.replace_paragraph_xml_in_block(location, block, xml),
            )?
            .is_some())
    }

    /// Replace literal text in the direct body paragraph at `location` in
    /// place (`Document::replace_text_in_block`) and publish it as
    /// `Paragraph.text` publishes its paragraph: the paragraph keeps its
    /// handle, its runs retire, and every other handle stays. `None`, with
    /// nothing changed, when the in-place route does not take it.
    pub(crate) fn replace_text_in_place(
        &mut self,
        py: Python<'_>,
        location: &oxoffice_docx::ContentLocation,
        operation: &'static str,
        old: &str,
        new: &str,
        expect: Option<usize>,
    ) -> PyResult<Option<usize>> {
        let Some(block) = self.story_item_block(py, location)? else {
            return Ok(None);
        };
        let Some(replaced) = self.publish_blocks_edited_in_place(
            py,
            operation,
            BlockRetention::EditedParagraphKeepsItsOwner,
            |document| document.replace_text_in_block(location, block, old, new, expect),
        )?
        else {
            return Ok(None);
        };
        replaced
            .map(Some)
            .map_err(|mismatch| crate::replacement_count_to_pyerr(py, &mismatch, false))
    }

    /// `Run.text` on a run of the direct body paragraph at facade index
    /// `index`, in place: untracked edits publish with
    /// [`BlockRetention::EditedRunsKeepTheirOwners`] (the paragraph and its
    /// runs keep their handles); tracked edits split runs into revisions and
    /// publish with [`BlockRetention::EditedParagraphKeepsItsOwner`]. `false`,
    /// with nothing changed, when the in-place route does not take it.
    pub(crate) fn set_run_text_in_place(
        &mut self,
        py: Python<'_>,
        index: usize,
        path: &oxoffice_docx::AcceptedRunPath,
        text: &str,
    ) -> PyResult<bool> {
        let retention = if self.inner.tracks_changes() {
            BlockRetention::EditedParagraphKeepsItsOwner
        } else {
            BlockRetention::EditedRunsKeepTheirOwners
        };
        Ok(self
            .edit_body_paragraph_in_place_with(py, index, "Run.text", retention, |paragraph| {
                paragraph.edit_run(path, |run| run.set_text(text))
            })?
            .is_some())
    }

    /// The position of the run whose owner state is `state` in its direct
    /// body paragraph, read from the inventory and that paragraph alone:
    /// `None` for a run anywhere else, which keeps its route.
    pub(crate) fn in_place_run_position(
        &mut self,
        py: Python<'_>,
        state: &RevisionState,
    ) -> PyResult<Option<oxoffice_docx::StoryRunPosition>> {
        self.ensure_word_authority(py)?;
        let Some(&key) = self.indexes.by_generation.get(&state.generation()) else {
            return Ok(None);
        };
        let owner = &self.owners[key];
        let (true, WordOwnerLocation::Run(_, path), Some(parent)) = (
            owner.owner.same_state(state),
            owner.route_shape(),
            owner.parent,
        ) else {
            return Ok(None);
        };
        let Some(slot) = self.owners[parent].body_slot() else {
            return Ok(None);
        };
        if self.indexes.direct_body_paragraph(slot) != Some(parent) {
            return Ok(None);
        }
        let WordOwnerLocation::Paragraph(location) = &*self.owners[parent].location() else {
            return Ok(None);
        };
        let Some(oxoffice_docx_oxml::BodyContent::Paragraph(paragraph)) =
            self.inner.body_children().get(slot)
        else {
            return Ok(None);
        };
        let Some(run_index) = paragraph
            .accepted_run_paths()
            .iter()
            .position(|candidate| candidate == path)
        else {
            return Ok(None);
        };
        Ok(Some(oxoffice_docx::StoryRunPosition {
            location: location.clone(),
            run_index,
        }))
    }

    /// `Run.replace_xml` on the run at `position` of a direct body
    /// paragraph, in place (`Document::replace_run_xml_in_block`), published
    /// as [`Self::set_run_text_in_place`] publishes. `false`, with nothing
    /// changed, when the in-place route does not take it. A refusal leaves
    /// the document and every handle as they were.
    pub(crate) fn replace_run_xml_in_place(
        &mut self,
        py: Python<'_>,
        position: &oxoffice_docx::StoryRunPosition,
        xml: &str,
    ) -> PyResult<bool> {
        let Some(block) = self.story_item_block(py, &position.location)? else {
            return Ok(false);
        };
        Ok(self
            .publish_blocks_edited_in_place(
                py,
                "Run.replace_xml",
                BlockRetention::EditedRunsKeepTheirOwners,
                |document| document.replace_run_xml_in_block(position, block, xml),
            )?
            .is_some())
    }
}

/// The owners of edited blocks read again, kept in their pieces by
/// [`PyDocument::keep_block_owners`], and the texts their paragraph owners
/// read now, by route.
struct KeptBlocks {
    read: Vec<(usize, oxoffice_docx_oxml::BodyContent, WordBlockOwners)>,
    texts: Vec<(WordOwnerLocation, String)>,
}
