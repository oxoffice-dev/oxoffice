//! Direct body blocks replaced in place: the facade changes the live
//! document, and a block replacement splice publishes the owners of the new
//! blocks, touching the owners of the replaced ones and the records of the
//! body items after them, never the rest of the inventory.

use super::blocks_spliced::BlocksSplice;
#[cfg(debug_assertions)]
use super::blocks_spliced::EditedOwners;
use super::*;

/// Which owners of a direct body table edited where it stands keep their
/// states. The table always keeps its owner state.
#[derive(Clone, Copy)]
pub(crate) struct TableRetention {
    cell: Option<(usize, usize)>,
    keeps_epoch: bool,
}

impl TableRetention {
    /// Rows, columns or merges changed: every row, cell and block of the
    /// table is born again, and the document epoch retires.
    pub(crate) const GRID: Self = Self {
        cell: None,
        keeps_epoch: false,
    };
    /// The table's XML was replaced: its rows, cells and blocks are born
    /// again.
    pub(crate) const XML: Self = Self {
        cell: None,
        keeps_epoch: true,
    };

    /// The text of cell `(row, cell)` was set: the cell keeps its owner
    /// state and what it holds is born again, every owner outside it keeps
    /// its states, and the document epoch retires.
    pub(crate) fn cell_text(row: usize, cell: usize) -> Self {
        Self {
            cell: Some((row, cell)),
            keeps_epoch: false,
        }
    }

    /// The content of cell `(row, cell)` changed in another way: as
    /// [`Self::cell_text`], and the document epoch survives.
    pub(crate) fn cell_content(row: usize, cell: usize) -> Self {
        Self {
            cell: Some((row, cell)),
            keeps_epoch: true,
        }
    }

    /// The one cell that changed, if the edit is one of a cell.
    pub(super) fn cell(self) -> Option<(usize, usize)> {
        self.cell
    }

    pub(super) fn keeps_epoch(self) -> bool {
        self.keeps_epoch
    }
}

/// Which owners of a replaced block keep their states.
#[derive(Clone, Copy)]
pub(crate) enum BlockRetention {
    /// One paragraph edited where it stands: its owner keeps its owner and
    /// properties states, and what it holds is born again (decision 1 of
    /// the one-block publication spec).
    EditedParagraphKeepsItsOwner,
    /// Blocks removed or inserted: their owners retire or are born, every
    /// other owner keeps its states, and the document epoch and the
    /// snapshot retire ("body handles follow their element", decision 2).
    Spliced,
    /// The runs of one paragraph edited where they stand (`Run.text`,
    /// `Run.replace_xml`): when the paragraph holds the same run routes
    /// before and after, the paragraph and each of its runs keep every
    /// state, as the staged run publications keep the handles of the
    /// paragraph and of its runs. Any other shape takes the whole route.
    EditedRunsKeepTheirOwners,
    /// One table edited where it stands: its owner keeps its owner state,
    /// and the owners the retention names keep theirs.
    EditedTable(TableRetention),
}

/// What [`PyDocument::publish_body_blocks_replaced`] did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum BlocksPublication {
    /// The new blocks are the old ones: nothing published, every handle stays.
    Unchanged,
    /// The owners of the new blocks are published.
    Published,
    /// A shape this splice does not take: nothing changed in the inventory,
    /// and the caller puts the old blocks back and takes the whole route.
    WholeRoute,
}

/// A block replacement planned with no state changed.
pub(crate) enum BlocksPlan {
    /// The new blocks are the old ones.
    Unchanged,
    /// One paragraph edited where it stands.
    Paragraph(ReplacedBlock, Box<ParagraphPlan>),
    /// Blocks removed or inserted, or one block edited where it stands
    /// whose owners are spliced.
    Spliced(Box<BlocksSplice>),
}

impl BlocksPlan {
    /// The states the publication retires, the snapshot scope aside.
    pub(crate) fn retired(&self) -> &[RevisionState] {
        match self {
            Self::Unchanged => &[],
            Self::Paragraph(_, plan) => &plan.retired,
            Self::Spliced(plan) => &plan.retired,
        }
    }

    /// The scopes the publication gives birth to, the snapshot scope aside.
    pub(crate) fn births(&self) -> &[RevisionScope] {
        match self {
            Self::Unchanged => &[],
            Self::Paragraph(_, plan) => &plan.births,
            Self::Spliced(plan) => &plan.births,
        }
    }

    /// Whether the document epoch survives (a revision prepared local): an
    /// edit keeps it, a splice that removes or inserts blocks retires it.
    pub(crate) fn keeps_epoch(&self) -> bool {
        !matches!(self, Self::Spliced(plan) if !plan.keeps_epoch())
    }

    /// Debug builds fail or panic before the commit on request, so that tests
    /// see the old blocks put back.
    pub(crate) fn debug_fail(&self) -> PyResult<()> {
        match self {
            Self::Spliced(plan) if !plan.edits_a_paragraph() => debug_fail_block_splice(),
            _ => debug_fail_paragraph_splice(),
        }
    }
}

/// What the debug oracle of a block replacement needs of its plan.
#[cfg(debug_assertions)]
#[derive(Clone)]
pub(crate) enum BlocksSummary {
    Unchanged,
    Paragraph(ReplacedBlock),
    /// A paragraph whose runs kept their owners.
    RunsKept(ReplacedBlock),
    /// The owners retired and born, and those kept over an edit.
    Spliced {
        retired: usize,
        born: usize,
        edited: EditedOwners,
    },
}

#[cfg(debug_assertions)]
impl BlocksPlan {
    /// What the debug oracle needs, taken before the commit consumes the plan.
    pub(crate) fn summary(&self, owners: &[WordOwner]) -> BlocksSummary {
        match self {
            Self::Unchanged => BlocksSummary::Unchanged,
            Self::Paragraph(target, plan) if plan.keeps_runs => {
                BlocksSummary::RunsKept(target.clone())
            }
            Self::Paragraph(target, _) => BlocksSummary::Paragraph(target.clone()),
            Self::Spliced(plan) => {
                let (retired, born, edited) = plan.counts(owners);
                BlocksSummary::Spliced {
                    retired,
                    born,
                    edited,
                }
            }
        }
    }
}

/// The document and the inventory before a block replacement.
#[cfg(debug_assertions)]
pub(crate) type BlocksDebugCopy = (oxoffice_docx::Document, Vec<WordOwner>);

/// The old block of a swap the facade made, held until the publication
/// commits: any other exit (a refusal, an error, a panic) puts it back.
struct SwappedBlock<'a> {
    document: &'a mut PyDocument,
    slot: usize,
    old: Option<oxoffice_docx_oxml::BodyContent>,
}

impl SwappedBlock<'_> {
    /// The publication committed: the edited block stays.
    fn keep(&mut self) {
        self.old = None;
    }
}

impl Drop for SwappedBlock<'_> {
    fn drop(&mut self) {
        if let Some(old) = self.old.take() {
            self.document
                .inner
                .swap_body_block(self.slot, old)
                .expect("the swapped slot is still in the body");
        }
    }
}

/// What the block replacement needs of the replaced block, read from the
/// inventory and the pieces.
#[derive(Clone)]
pub(crate) struct ReplacedBlock {
    slot: usize,
    /// The block's root owner and its body story item.
    selected: usize,
    location: oxoffice_docx::ContentLocation,
    /// The owners the root owner holds, and the body story items of the block.
    runs: Vec<usize>,
    items: usize,
}

impl PyDocument {
    /// Apply `edit` to the direct body paragraph at facade index `index` in
    /// place and publish it with [`Self::publish_body_blocks_replaced`]: the
    /// paragraph keeps its owner and properties states, its runs retire and
    /// the new ones are born, and every other owner keeps its states.
    /// `Ok(None)` before or after the edit leaves the document and every
    /// handle as they were: the caller then takes its own route. An edit
    /// that fails leaves them as they were too, and its error is returned.
    pub(crate) fn edit_body_paragraph_in_place<T>(
        &mut self,
        py: Python<'_>,
        index: usize,
        operation: &'static str,
        edit: impl FnOnce(&mut oxoffice_docx::Paragraph<'_>) -> oxoffice_docx::Result<T>,
    ) -> PyResult<Option<T>> {
        self.edit_body_paragraph_in_place_with(
            py,
            index,
            operation,
            BlockRetention::EditedParagraphKeepsItsOwner,
            edit,
        )
    }

    /// [`Self::edit_body_paragraph_in_place`] published with `retention`.
    pub(crate) fn edit_body_paragraph_in_place_with<T>(
        &mut self,
        py: Python<'_>,
        index: usize,
        operation: &'static str,
        retention: BlockRetention,
        edit: impl FnOnce(&mut oxoffice_docx::Paragraph<'_>) -> oxoffice_docx::Result<T>,
    ) -> PyResult<Option<T>> {
        self.ensure_word_authority(py)?;
        // A paragraph the splice would not take keeps its route before the
        // edit runs, so that the edit runs once.
        let Some(slot) = self.inner.content_index_of_paragraph(index) else {
            return Ok(None);
        };
        let block = &self.inner.body_children()[slot];
        let allowed = match retention {
            BlockRetention::EditedParagraphKeepsItsOwner => {
                self.publishable_paragraph_block(slot, block)
            }
            _ => self.replaced_block(slot, block).is_some(),
        };
        if !allowed {
            return Ok(None);
        }
        let Some((value, old)) = self
            .inner
            .edit_body_paragraph_in_place(index, edit)
            .map_err(|error| docx_to_pyerr(py, error))?
        else {
            return Ok(None);
        };
        let mut swapped = SwappedBlock {
            document: self,
            slot,
            old: Some(oxoffice_docx_oxml::BodyContent::Paragraph(Box::new(old))),
        };
        let SwappedBlock { document, old, .. } = &mut swapped;
        let published = document.publish_body_blocks_replaced(
            py,
            slot,
            std::slice::from_ref(old.as_ref().expect("held old block")),
            1,
            operation,
            retention,
        )?;
        if published == BlocksPublication::WholeRoute {
            // Dropping the guard puts the old paragraph back.
            return Ok(None);
        }
        swapped.keep();
        Ok(Some(value))
    }

    /// Publish the direct body blocks at `slot..slot + inserted`, which the
    /// facade already put in place of `previous` in the live document, with
    /// the owners of the new blocks alone: read from those blocks
    /// (`word_block_owners`), the owners of the old ones found from their
    /// root owner through the parent maps, and the records of the later body
    /// items moved by the change in body story items. `retention` says which
    /// owners keep their states.
    ///
    /// Shapes taken: with [`BlockRetention::EditedParagraphKeepsItsOwner`],
    /// one block replaced by one (`previous.len() == 1`, `inserted == 1`),
    /// both direct body paragraphs holding no table, cell story or text box,
    /// and without changing the body item count before a later hyperlink
    /// (paragraphs holding hyperlinks splice through [`BlocksSplice`] while
    /// keeping the paragraph owner); with [`BlockRetention::Spliced`], any
    /// number of direct body paragraphs, tables and block content controls
    /// replaced by any number of them, none holding a text box or a section
    /// break; with [`BlockRetention::EditedTable`], one such table replaced
    /// by one. Any other shape, an inventory whose body records are not
    /// anchored, or pieces not aligned with `previous` answers
    /// [`BlocksPublication::WholeRoute`] with nothing changed: the caller
    /// puts `previous` back and takes the whole route. An error leaves the
    /// inventory unchanged too.
    pub(crate) fn publish_body_blocks_replaced(
        &mut self,
        py: Python<'_>,
        slot: usize,
        previous: &[oxoffice_docx_oxml::BodyContent],
        inserted: usize,
        operation: &'static str,
        retention: BlockRetention,
    ) -> PyResult<BlocksPublication> {
        self.publish_body_blocks_replaced_with_debug_before(
            py,
            slot,
            previous,
            inserted,
            operation,
            retention,
            #[cfg(debug_assertions)]
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn publish_body_blocks_replaced_with_debug_before(
        &mut self,
        py: Python<'_>,
        slot: usize,
        previous: &[oxoffice_docx_oxml::BodyContent],
        inserted: usize,
        operation: &'static str,
        retention: BlockRetention,
        #[cfg(debug_assertions)] before_document: Option<oxoffice_docx::Document>,
    ) -> PyResult<BlocksPublication> {
        self.ensure_word_authority(py)?;
        if !self.reread_inserted_blocks(slot, inserted) {
            return Ok(BlocksPublication::WholeRoute);
        }
        let plan = match self.plan_blocks_replaced(slot, previous, inserted, retention)? {
            None => return Ok(BlocksPublication::WholeRoute),
            Some(BlocksPlan::Unchanged) => return Ok(BlocksPublication::Unchanged),
            Some(plan) => plan,
        };
        #[cfg(debug_assertions)]
        let (before, summary) = (
            match before_document {
                Some(document) => (document, self.owners.clone()),
                None => self.blocks_replaced_debug_copy(slot, previous, inserted),
            },
            plan.summary(&self.owners),
        );
        // One revision retires and gives birth for the blocks and the
        // snapshot; a caller composing another splice adds its own scopes
        // to the same revision.
        let mut retired = plan.retired().to_vec();
        retired.push(
            self.snapshot_scope
                .as_ref()
                .expect("active Word authority")
                .clone(),
        );
        let mut births = plan.births().to_vec();
        births.push(RevisionScope::Text);
        let revision = if plan.keeps_epoch() {
            self.revisions
                .prepare_local_scopes(operation, &retired, &births)
        } else {
            self.revisions.prepare_scopes(operation, &retired, &births)
        }
        .map_err(revision_to_pyerr)?;
        let states = (0..births.len())
            .map(|index| revision.born(index).expect("prepared birth"))
            .collect::<Vec<_>>();
        self.reserve_blocks_replaced(&plan)?;
        plan.debug_fail()?;
        self.revisions
            .commit_scopes(revision)
            .map_err(revision_to_pyerr)?;
        // The commit: nothing below fails.
        let (snapshot, states) = states.split_last().expect("snapshot birth");
        self.apply_blocks_replaced(plan, states);
        self.snapshot_scope = Some(snapshot.clone());
        #[cfg(debug_assertions)]
        {
            self.assert_blocks_replaced(&before, &summary);
            self.assert_blocks_read_as_their_bytes(slot, inserted);
        }
        Ok(BlocksPublication::Published)
    }

    /// Put in place of each block at `slot..slot + inserted`, which an edit
    /// in place built, the block a reopen of the saved document reads, so
    /// that the model, the owners read from it and every read after the
    /// edit are those of the saved file; at the cost of those blocks alone.
    /// `false` when a block does not read back: the caller takes the whole
    /// route, and puts its old blocks back as for any refusal.
    pub(super) fn reread_inserted_blocks(&mut self, slot: usize, inserted: usize) -> bool {
        inserted == 0
            || self
                .inner
                .reread_body_blocks_in_place(slot, inserted)
                .is_ok()
    }

    /// Under debug assertions, after a block replacement: each new block is
    /// what its own bytes read back as (O(blocks)). It holds once
    /// [`Self::reread_inserted_blocks`] ran, as the reread is a fixed point;
    /// it fails when a publication skips that step or when a reread is not
    /// stable. That the reread is what a reopen of the saved file reads is
    /// tested against reopens, not here.
    #[cfg(debug_assertions)]
    pub(super) fn assert_blocks_read_as_their_bytes(&self, slot: usize, inserted: usize) {
        for block in &self.inner.body_children()[slot..slot + inserted] {
            let reread = self
                .inner
                .reread_body_block(block)
                .expect("an edited block reads back");
            assert!(
                *block == reread,
                "an edited block is what its own bytes read back as"
            );
        }
    }

    /// The body slot of the paragraph at `location`, from the inventory
    /// alone, when it is a direct body paragraph that a block replacement
    /// can publish ([`Self::publishable_body_slot`]). The caller ensured the
    /// Word authority.
    pub(crate) fn publishable_paragraph_slot(&self, location: &ParagraphLocation) -> Option<usize> {
        let ParagraphLocation::Body(index) = location else {
            return None;
        };
        let native = self
            .indexes
            .body_paragraphs
            .as_ref()?
            .get(*index)?
            .as_ref()?
            .location();
        let key = self
            .indexes
            .find(&self.owners, &WordOwnerLocation::Paragraph(native))?;
        let slot = self.owners[key].body_slot()?;
        (self.indexes.direct_body_paragraph(slot) == Some(key) && self.publishable_body_slot(slot))
            .then_some(slot)
    }

    /// Whether the direct body block at `slot` is a paragraph that a block
    /// replacement can publish. The caller ensured the Word authority.
    pub(crate) fn publishable_body_slot(&self, slot: usize) -> bool {
        self.inner
            .body_children()
            .get(slot)
            .is_some_and(|block| self.publishable_paragraph_block(slot, block))
    }

    /// Whether `block` at `slot` is a direct body paragraph that
    /// [`BlockRetention::EditedParagraphKeepsItsOwner`] can publish (either as
    /// a plain paragraph or via [`BlocksSplice`] when it holds
    /// hyperlinks).
    fn publishable_paragraph_block(
        &self,
        slot: usize,
        block: &oxoffice_docx_oxml::BodyContent,
    ) -> bool {
        if self.replaced_block(slot, block).is_some() {
            return true;
        }
        let oxoffice_docx_oxml::BodyContent::Paragraph(paragraph) = block else {
            return false;
        };
        if paragraph
            .properties
            .as_ref()
            .is_some_and(|properties| properties.sect_pr.is_some())
        {
            return false;
        }
        let Some(pieces) = self.pieces.as_ref() else {
            return false;
        };
        let blocks = self.inner.body_children();
        if !self.indexes.items.ready()
            || pieces.context.as_ref() != Some(&self.inner.body_item_context())
            || pieces.blocks.len() != blocks.len()
        {
            return false;
        }
        let Some(piece) = pieces.blocks.get(slot) else {
            return false;
        };
        aligned_block(piece, block)
            && piece
                .owners
                .as_ref()
                .is_some_and(paragraph_block_without_nested)
            && self.indexes.direct_body_paragraph(slot).is_some()
    }

    /// Publish an in-place edit that changed the direct body paragraph at
    /// `slot` (it was `previous`) and added `story` in a related part (a
    /// note or a comment, the last entry of its part): the paragraph keeps
    /// its owner and properties states and its runs are born again, as
    /// [`Self::publish_body_blocks_replaced`] publishes them, then the
    /// story's owners are born as [`Self::splice_story_owners`] publishes
    /// them; every other owner keeps its states.
    ///
    /// [`BlocksPublication::WholeRoute`] when either half cannot be taken,
    /// with nothing published. Both halves publish under one revision,
    /// prepared and reserved before it commits: an error leaves the
    /// inventory as it was, and nothing after the commit fails. Under
    /// debug assertions the whole edit is checked once both are published
    /// (each half alone sees the other's change unpublished).
    pub(crate) fn publish_body_paragraph_and_story(
        &mut self,
        py: Python<'_>,
        slot: usize,
        previous: &oxoffice_docx_oxml::BodyContent,
        story: &oxoffice_docx::StoryId,
        operation: &'static str,
    ) -> PyResult<BlocksPublication> {
        if !self.reread_inserted_blocks(slot, 1) {
            return Ok(BlocksPublication::WholeRoute);
        }
        match self.inner.body_children().get(slot) {
            Some(new) if new != previous => {}
            _ => return Ok(BlocksPublication::WholeRoute),
        }
        self.ensure_word_authority(py)?;
        // A part that does not read alone takes the whole route, as one
        // that reads otherwise does.
        let Some(splice) = self.read_story_splice(py, story).ok().flatten() else {
            return Ok(BlocksPublication::WholeRoute);
        };
        let Some(plan @ BlocksPlan::Paragraph(..)) = self.plan_blocks_replaced(
            slot,
            std::slice::from_ref(previous),
            1,
            BlockRetention::EditedParagraphKeepsItsOwner,
        )?
        else {
            return Ok(BlocksPublication::WholeRoute);
        };
        #[cfg(debug_assertions)]
        let (before, summary) = (
            self.blocks_replaced_debug_copy(slot, std::slice::from_ref(previous), 1),
            plan.summary(&self.owners),
        );
        // One revision retires and gives birth for both halves: whatever can
        // fail comes before its commit, so both halves publish or neither.
        let (story_retired, story_births) = self.story_splice_scopes(story, &splice);
        let mut retired = plan.retired().to_vec();
        retired.extend(story_retired);
        retired.push(
            self.snapshot_scope
                .as_ref()
                .expect("active Word authority")
                .clone(),
        );
        let paragraph_births = plan.births().len();
        let mut births = plan.births().to_vec();
        births.extend(story_births);
        births.push(RevisionScope::Text);
        let revision = self
            .revisions
            .prepare_local_scopes(operation, &retired, &births)
            .map_err(revision_to_pyerr)?;
        let states = (0..births.len())
            .map(|index| revision.born(index).expect("prepared birth"))
            .collect::<Vec<_>>();
        self.reserve_blocks_replaced(&plan)?;
        self.reserve_story_splice(&splice)?;
        plan.debug_fail()?;
        self.revisions
            .commit_scopes(revision)
            .map_err(revision_to_pyerr)?;
        // The commit: nothing below fails.
        let (snapshot, states) = states.split_last().expect("snapshot birth");
        let (paragraph_states, story_states) = states.split_at(paragraph_births);
        self.apply_blocks_replaced(plan, paragraph_states);
        self.apply_story_splice(story, splice, story_states);
        self.snapshot_scope = Some(snapshot.clone());
        #[cfg(debug_assertions)]
        {
            self.assert_blocks_replaced(&before, &summary);
            self.assert_blocks_read_as_their_bytes(slot, 1);
        }
        Ok(BlocksPublication::Published)
    }

    /// The plan of [`Self::publish_body_blocks_replaced`], read from the
    /// inventory, the pieces and the new blocks with no state changed:
    /// `None` for the whole route, [`BlocksPlan::Unchanged`] for new blocks
    /// equal to the old ones (nothing to publish, every handle stays). The
    /// caller has ensured the Word authority. Debug builds check here that
    /// the old owners found by route are the blocks' closure.
    ///
    /// A caller composing this publication with its own: put
    /// [`BlocksPlan::retired`] and [`BlocksPlan::births`] in its revision
    /// (prepared local when [`BlocksPlan::keeps_epoch`], else not), call
    /// [`Self::reserve_blocks_replaced`] and its own reservations, commit the
    /// revision once, then [`Self::apply_blocks_replaced`] with the states
    /// born for [`BlocksPlan::births`], in order, its own application and
    /// the snapshot scope; under debug assertions, take
    /// [`Self::blocks_replaced_debug_copy`] before and call
    /// [`Self::assert_blocks_replaced`] after every application.
    pub(crate) fn plan_blocks_replaced(
        &self,
        slot: usize,
        previous: &[oxoffice_docx_oxml::BodyContent],
        inserted: usize,
        retention: BlockRetention,
    ) -> PyResult<Option<BlocksPlan>> {
        if let BlockRetention::Spliced = retention {
            let Some(plan) = self.plan_blocks_splice(slot, previous, inserted) else {
                return Ok(None);
            };
            #[cfg(debug_assertions)]
            self.assert_old_owners_are_the_blocks_closure(&plan);
            return Ok(Some(BlocksPlan::Spliced(Box::new(plan))));
        }
        let ([old], 1) = (previous, inserted) else {
            return Ok(None);
        };
        let Some(new) = self.inner.body_children().get(slot) else {
            return Ok(None);
        };
        if new == old {
            return Ok(Some(BlocksPlan::Unchanged));
        }
        if let BlockRetention::EditedTable(retention) = retention {
            let Some(plan) =
                self.plan_blocks_splice_keeping_table(slot, previous, inserted, retention)
            else {
                return Ok(None);
            };
            #[cfg(debug_assertions)]
            self.assert_old_owners_are_the_blocks_closure(&plan);
            return Ok(Some(BlocksPlan::Spliced(Box::new(plan))));
        }
        let keeps_runs = matches!(retention, BlockRetention::EditedRunsKeepTheirOwners);
        if let Some(target) = self.replaced_block(slot, old)
            && let Some(plan) = self.plan_paragraph_owners(&target, keeps_runs)?
        {
            return Ok(Some(BlocksPlan::Paragraph(target, Box::new(plan))));
        }
        if !keeps_runs
            && let Some(plan) = self.plan_blocks_splice_keeping_paragraph(slot, previous, inserted)
        {
            #[cfg(debug_assertions)]
            self.assert_old_owners_are_the_blocks_closure(&plan);
            return Ok(Some(BlocksPlan::Spliced(Box::new(plan))));
        }
        Ok(None)
    }

    /// Reserve what [`Self::apply_blocks_replaced`] adds, so that nothing
    /// fails once the revision commits.
    pub(crate) fn reserve_blocks_replaced(&mut self, plan: &BlocksPlan) -> PyResult<()> {
        match plan {
            BlocksPlan::Unchanged => Ok(()),
            BlocksPlan::Paragraph(_, plan) => {
                self.reserve_paragraph_owners(std::slice::from_ref(plan))
            }
            BlocksPlan::Spliced(plan) => self.reserve_blocks_splice(plan),
        }
    }

    /// Install `plan` after its revision committed, under `states`: the
    /// states born for [`BlocksPlan::births`], in order. Nothing here fails;
    /// the caller sets the snapshot scope. No debug oracle runs here.
    pub(crate) fn apply_blocks_replaced(&mut self, plan: BlocksPlan, states: &[RevisionState]) {
        match plan {
            BlocksPlan::Unchanged => {}
            BlocksPlan::Paragraph(target, plan) => {
                self.apply_paragraph_owners(&target, *plan, states);
            }
            BlocksPlan::Spliced(plan) => self.apply_blocks_splice(*plan, states),
        }
    }

    /// Under debug assertions, the document and the inventory as they were
    /// before the blocks at `slot..slot + inserted` replaced `previous`, for
    /// [`Self::assert_blocks_replaced`]. Take it before the commit.
    #[cfg(debug_assertions)]
    pub(crate) fn blocks_replaced_debug_copy(
        &self,
        slot: usize,
        previous: &[oxoffice_docx_oxml::BodyContent],
        inserted: usize,
    ) -> BlocksDebugCopy {
        let mut document = self.inner.clone_for_staging();
        document
            .splice_body_blocks(slot, inserted, previous.to_vec())
            .expect("the replaced slots are in the body");
        (document, self.owners.clone())
    }

    /// Under debug assertions, after a block replacement was applied and any
    /// application that goes with it: the oracles of the plan's shape (the
    /// rebuild, kept owners naming their elements, and the retention of the
    /// whole route or of a splice).
    #[cfg(debug_assertions)]
    pub(crate) fn assert_blocks_replaced(&self, before: &BlocksDebugCopy, summary: &BlocksSummary) {
        match summary {
            BlocksSummary::Unchanged => {}
            BlocksSummary::Paragraph(target) => self.assert_paragraph_replacement(before, target),
            BlocksSummary::RunsKept(target) => self.assert_runs_kept(before, target),
            BlocksSummary::Spliced {
                retired,
                born,
                edited,
            } => {
                self.assert_blocks_splice(before, *retired, *born, edited);
            }
        }
    }

    /// Publish an in-place removal of `stories` (a note, or the comments of
    /// a thread, all of one part; identities before the removal) that also
    /// changed the direct body paragraphs `blocks` (each a slot and the
    /// paragraph it held before), one paragraph for one: each paragraph
    /// keeps its owner and properties states and its runs are born again,
    /// as [`Self::publish_body_blocks_replaced`] publishes them, the owners
    /// of the removed stories retire, and every other owner keeps its
    /// states, the stories after a removed one followed to their new owner
    /// index ([`Self::read_removed_story_splice`]).
    ///
    /// [`BlocksPublication::WholeRoute`] when either half cannot be taken
    /// (a changed block that is not such a paragraph, a part that does not
    /// tell the removal alone, several paragraphs one of which changes its
    /// body item count), with nothing published. Both halves publish under
    /// one revision, prepared and reserved before it commits: an error
    /// leaves the inventory as it was, and nothing after the commit fails.
    /// Under debug assertions the whole edit is checked once both are
    /// published against `before`, the document before the edit.
    pub(crate) fn publish_body_blocks_and_removed_stories(
        &mut self,
        py: Python<'_>,
        blocks: &[(usize, &oxoffice_docx_oxml::BodyContent)],
        stories: &[oxoffice_docx::StoryId],
        operation: &'static str,
        #[cfg(debug_assertions)] before: &oxoffice_docx::Document,
    ) -> PyResult<BlocksPublication> {
        self.ensure_word_authority(py)?;
        let mut targets = Vec::new();
        targets
            .try_reserve(blocks.len())
            .map_err(allocation_failed)?;
        for &(slot, previous) in blocks {
            match self.inner.body_children().get(slot) {
                Some(new) if new != previous => {}
                _ => return Ok(BlocksPublication::WholeRoute),
            }
            let Some(target) = self.replaced_block(slot, previous) else {
                return Ok(BlocksPublication::WholeRoute);
            };
            targets.push(target);
        }
        let Some(splice) = self.read_removed_story_splice(py, stories).ok().flatten() else {
            return Ok(BlocksPublication::WholeRoute);
        };
        let mut plans = Vec::new();
        plans
            .try_reserve(targets.len())
            .map_err(allocation_failed)?;
        for target in &targets {
            let Some(plan) = self.plan_paragraph_owners(target, false)? else {
                return Ok(BlocksPublication::WholeRoute);
            };
            plans.push(plan);
        }
        // A paragraph that changes its body item count moves the items of
        // the later ones, which their plans read before it: one at most.
        if plans.len() > 1 && plans.iter().any(|plan| plan.items != 0) {
            return Ok(BlocksPublication::WholeRoute);
        }
        // Each paragraph's owner and runs, by generation: applying one
        // plan removes owners by swap, which moves the keys of the others.
        let generations = targets
            .iter()
            .map(|target| {
                (
                    self.owners[target.selected].owner.generation(),
                    target
                        .runs
                        .iter()
                        .map(|&run| self.owners[run].owner.generation())
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>();
        #[cfg(debug_assertions)]
        let old_owners = self.owners.clone();
        let mut retired = Vec::new();
        let mut births = Vec::new();
        let mut paragraph_births = Vec::new();
        for plan in &plans {
            retired.extend(plan.retired.iter().cloned());
            births.extend_from_slice(&plan.births);
            paragraph_births.push(plan.births.len());
        }
        retired.extend(self.removed_story_splice_scopes(&splice));
        retired.push(
            self.snapshot_scope
                .as_ref()
                .expect("active Word authority")
                .clone(),
        );
        births.push(RevisionScope::Text);
        let revision = self
            .revisions
            .prepare_local_scopes(operation, &retired, &births)
            .map_err(revision_to_pyerr)?;
        let states = (0..births.len())
            .map(|index| revision.born(index).expect("prepared birth"))
            .collect::<Vec<_>>();
        self.reserve_paragraph_owners(&plans)?;
        debug_fail_paragraph_splice()?;
        self.revisions
            .commit_scopes(revision)
            .map_err(revision_to_pyerr)?;
        // The commit: nothing below fails.
        let (snapshot, mut states) = states.split_last().expect("snapshot birth");
        for ((target, plan), (owner, runs)) in targets.iter().zip(plans).zip(&generations) {
            let (plan_states, rest) = states.split_at(plan.births.len());
            states = rest;
            let by_generation = &self.indexes.by_generation;
            let target = ReplacedBlock {
                selected: by_generation[owner],
                runs: runs.iter().map(|run| by_generation[run]).collect(),
                location: target.location.clone(),
                ..*target
            };
            self.apply_paragraph_owners(&target, plan, plan_states);
        }
        self.apply_removed_story_splice(stories, splice);
        self.snapshot_scope = Some(snapshot.clone());
        #[cfg(debug_assertions)]
        self.assert_removal_publication(before, old_owners, &generations);
        Ok(BlocksPublication::Published)
    }

    /// Publish an in-place edit that changed one or more direct body
    /// paragraphs `blocks` (each a slot and the paragraph it held before,
    /// one paragraph for one) and, with `story`, added that story in a
    /// related part (a note or a comment, the last entry of its part): each
    /// paragraph keeps its owner and properties states and its runs are born
    /// again, and the added story's owners are born, all under one revision;
    /// every other owner keeps its states.
    ///
    /// [`BlocksPublication::WholeRoute`] when any half cannot be taken, with
    /// nothing published. Under debug assertions the whole edit is checked
    /// once published against `before`, the document before the edit.
    pub(crate) fn publish_body_paragraphs_and_optional_story(
        &mut self,
        py: Python<'_>,
        blocks: &[(usize, &oxoffice_docx_oxml::BodyContent)],
        story: Option<&oxoffice_docx::StoryId>,
        operation: &'static str,
        #[cfg(debug_assertions)] before: &oxoffice_docx::Document,
    ) -> PyResult<BlocksPublication> {
        if blocks.is_empty() {
            return Ok(BlocksPublication::WholeRoute);
        }
        for &(slot, _) in blocks {
            if !self.reread_inserted_blocks(slot, 1) {
                return Ok(BlocksPublication::WholeRoute);
            }
        }
        self.ensure_word_authority(py)?;
        let mut targets = Vec::new();
        targets
            .try_reserve(blocks.len())
            .map_err(allocation_failed)?;
        for &(slot, previous) in blocks {
            match self.inner.body_children().get(slot) {
                Some(new) if new != previous => {}
                _ => return Ok(BlocksPublication::WholeRoute),
            }
            let Some(target) = self.replaced_block(slot, previous) else {
                return Ok(BlocksPublication::WholeRoute);
            };
            targets.push(target);
        }
        let splice = match story {
            Some(story) => {
                let Some(splice) = self.read_story_splice(py, story).ok().flatten() else {
                    return Ok(BlocksPublication::WholeRoute);
                };
                Some((story, splice))
            }
            None => None,
        };
        let mut plans = Vec::new();
        plans
            .try_reserve(targets.len())
            .map_err(allocation_failed)?;
        for target in &targets {
            let Some(plan) = self.plan_paragraph_owners(target, false)? else {
                return Ok(BlocksPublication::WholeRoute);
            };
            plans.push(plan);
        }
        // A paragraph that changes its body item count moves the items of
        // the later ones, which their plans read before it: one at most.
        if plans.len() > 1 && plans.iter().any(|plan| plan.items != 0) {
            return Ok(BlocksPublication::WholeRoute);
        }
        // Each paragraph's owner and runs, by generation: applying one
        // plan removes owners by swap, which moves the keys of the others.
        let generations = targets
            .iter()
            .map(|target| {
                (
                    self.owners[target.selected].owner.generation(),
                    target
                        .runs
                        .iter()
                        .map(|&run| self.owners[run].owner.generation())
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>();
        #[cfg(debug_assertions)]
        let old_owners = self.owners.clone();
        let mut retired = Vec::new();
        let mut births = Vec::new();
        for plan in &plans {
            retired.extend(plan.retired.iter().cloned());
            births.extend_from_slice(&plan.births);
        }
        if let Some((story, splice)) = &splice {
            let (story_retired, story_births) = self.story_splice_scopes(story, splice);
            retired.extend(story_retired);
            births.extend(story_births);
        }
        retired.push(
            self.snapshot_scope
                .as_ref()
                .expect("active Word authority")
                .clone(),
        );
        births.push(RevisionScope::Text);
        let revision = self
            .revisions
            .prepare_local_scopes(operation, &retired, &births)
            .map_err(revision_to_pyerr)?;
        let states = (0..births.len())
            .map(|index| revision.born(index).expect("prepared birth"))
            .collect::<Vec<_>>();
        self.reserve_paragraph_owners(&plans)?;
        if let Some((_, splice)) = &splice {
            self.reserve_story_splice(splice)?;
        }
        debug_fail_paragraph_splice()?;
        self.revisions
            .commit_scopes(revision)
            .map_err(revision_to_pyerr)?;
        // The commit: nothing below fails.
        let (snapshot, mut states) = states.split_last().expect("snapshot birth");
        for ((target, plan), (owner, runs)) in targets.iter().zip(plans).zip(&generations) {
            let (plan_states, rest) = states.split_at(plan.births.len());
            states = rest;
            let by_generation = &self.indexes.by_generation;
            let target = ReplacedBlock {
                selected: by_generation[owner],
                runs: runs.iter().map(|run| by_generation[run]).collect(),
                location: target.location.clone(),
                ..*target
            };
            self.apply_paragraph_owners(&target, plan, plan_states);
        }
        if let Some((story, splice)) = splice {
            self.apply_story_splice(story, splice, states);
        }
        self.snapshot_scope = Some(snapshot.clone());
        #[cfg(debug_assertions)]
        {
            self.assert_removal_publication(before, old_owners, &generations);
            for &(slot, _) in blocks {
                self.assert_blocks_read_as_their_bytes(slot, 1);
            }
        }
        Ok(BlocksPublication::Published)
    }

    /// Under debug assertions, after [`Self::publish_body_blocks_and_removed_stories`]:
    /// the inventory equals its rebuild from the whole document, every kept
    /// owner but the edited paragraphs names its own element, and each
    /// edited paragraph kept its owner while its runs were born again.
    #[cfg(debug_assertions)]
    fn assert_removal_publication(
        &self,
        before: &oxoffice_docx::Document,
        mut old_owners: Vec<WordOwner>,
        edited: &[(u64, Vec<u64>)],
    ) {
        self.assert_word_inventory_rebuilds(false);
        for (owner, runs) in edited {
            assert!(
                self.indexes.by_generation.contains_key(owner),
                "an edited paragraph keeps its owner"
            );
            assert!(
                runs.iter()
                    .all(|run| !self.indexes.by_generation.contains_key(run)),
                "an edited paragraph's runs are born again"
            );
        }
        // The edited paragraphs name their new element: the check of the
        // kept owners sets them aside.
        old_owners.retain(|owner| {
            !edited
                .iter()
                .any(|(edited, _)| owner.owner.generation() == *edited)
        });
        assert_kept_owners_name_their_elements(
            (before, &old_owners),
            (&self.inner, &self.owners),
            None,
        );
    }

    /// The inventory facts of the direct body block at `slot`, whose block
    /// is (or was, before an edit in place) `block`, when a block replacement
    /// can publish it: a paragraph whose body item and owners are anchored
    /// and indexed, whose piece is aligned with `block`, and which holds no
    /// text box, table, cell story or hyperlink.
    /// The inventory facts of the direct body block at `slot`, whose block
    /// is (or was, before an edit in place) `block`, when a block replacement
    /// can publish it: a paragraph whose body item and owners are anchored
    /// and indexed, whose piece is aligned with `block`, and which holds no
    /// text box, table, cell story or hyperlink.
    fn replaced_block(
        &self,
        slot: usize,
        block: &oxoffice_docx_oxml::BodyContent,
    ) -> Option<ReplacedBlock> {
        let indexes = &self.indexes;
        let pieces = self.pieces.as_ref()?;
        let blocks = self.inner.body_children();
        if !indexes.items.ready()
            || pieces.context.as_ref() != Some(&self.inner.body_item_context())
            || pieces.blocks.len() != blocks.len()
            || !matches!(block, oxoffice_docx_oxml::BodyContent::Paragraph(_))
        {
            return None;
        }
        let selected = indexes.direct_body_paragraph(slot)?;
        let owner = &self.owners[selected];
        let WordOwnerLocation::Paragraph(location) = &*owner.location() else {
            return None;
        };
        let [first] = *location.index_path() else {
            return None;
        };
        if owner.body_slot() != Some(slot) {
            return None;
        }
        let item = indexes.items.at(first)?;
        let piece = pieces.blocks.get(slot)?;
        if !aligned_block(piece, block) {
            return None;
        }
        let facts = piece.owners.as_ref()?;
        let runs = indexes
            .runs_by_parent
            .get(&selected)
            .cloned()
            .unwrap_or_default();
        if !plain_block(facts) {
            return None;
        }
        // What an aligned piece of a paragraph without link, text box or
        // table tells of its owners: its runs alone, all on its own item.
        #[cfg(debug_assertions)]
        {
            let holds = |map: &IndexMap<usize, Vec<usize>>| {
                map.get(&selected)
                    .is_some_and(|children| !children.is_empty())
            };
            assert_eq!(facts.facts.paragraphs[0].2.len(), runs.len(), "piece runs");
            assert!(
                !holds(&indexes.paragraphs_by_parent)
                    && !holds(&indexes.tables_by_parent)
                    && !holds(&indexes.cells_by_parent),
                "a paragraph owns runs alone"
            );
            assert_eq!((item.counts(), item.links()), ((1, 0, 0), 0), "item record");
            assert!(
                !indexes.items.any_between(first, first + facts.body_items),
                "a paragraph's later items hold no owner"
            );
        }
        #[cfg(not(debug_assertions))]
        let _ = item;
        Some(ReplacedBlock {
            slot,
            selected,
            location: location.clone(),
            runs,
            items: facts.body_items,
        })
    }

    /// What publishing the paragraph now at `target`'s slot retires and
    /// gives birth to, the snapshot scope aside, read before anything
    /// commits; `None` when a block replacement does not take it. Decision 1
    /// of the one-block publication spec: the paragraph's content retires,
    /// its runs retire and the new ones are born.
    ///
    /// With `keeps_runs` ([`BlockRetention::EditedRunsKeepTheirOwners`]), the
    /// paragraph must hold the routes of its old runs, no more and no fewer,
    /// and the same body items: no state retires (a run handle names its
    /// paragraph's content view too, which the staged run publications
    /// keep), only the paragraph's read text and its piece follow the edit.
    fn plan_paragraph_owners(
        &self,
        target: &ReplacedBlock,
        keeps_runs: bool,
    ) -> PyResult<Option<ParagraphPlan>> {
        let block = &self.inner.body_children()[target.slot];
        if !matches!(block, oxoffice_docx_oxml::BodyContent::Paragraph(_)) {
            return Ok(None);
        }
        let Some(owners) = word_block_owners(&self.inner, block).ok().flatten() else {
            return Ok(None);
        };
        if !plain_block(&owners) {
            return Ok(None);
        }
        let (text, runs) = {
            let (_, text, runs) = &owners.facts.paragraphs[0];
            (text.clone(), runs.clone())
        };
        let first = target.location.index_path()[0];
        let Some(items) = isize::try_from(owners.body_items)
            .ok()
            .zip(isize::try_from(target.items).ok())
            .map(|(after, before)| after - before)
        else {
            return Ok(None);
        };
        // Decision 1 retires the hyperlinks of later items when the item
        // count changes: the whole route publishes that.
        if items != 0 && self.indexes.items.links_after(first) {
            return Ok(None);
        }
        let selected = &self.owners[target.selected];
        if keeps_runs {
            // Each new run route names one old run owner, in order.
            let Some(kept) = self.kept_run_owners(target, &runs) else {
                return Ok(None);
            };
            if items != 0 {
                return Ok(None);
            }
            return Ok(Some(ParagraphPlan {
                owners,
                text,
                runs,
                first,
                items,
                retired: Vec::new(),
                births: Vec::new(),
                keeps_runs: true,
                kept,
            }));
        }
        let mut retired = Vec::new();
        retired
            .try_reserve(target.runs.len() * 2 + 1)
            .map_err(allocation_failed)?;
        retired.push(selected.content.clone().expect("a paragraph has content"));
        for run in &target.runs {
            retired.extend(self.owners[*run].scope_states().cloned());
        }
        let mut births = Vec::new();
        births
            .try_reserve(runs.len() * 2 + 1)
            .map_err(allocation_failed)?;
        births.push(RevisionScope::Text);
        for _ in &runs {
            births.extend_from_slice(&[RevisionScope::Owner, RevisionScope::Text]);
        }
        Ok(Some(ParagraphPlan {
            owners,
            text,
            runs,
            first,
            items,
            retired,
            births,
            keeps_runs: false,
            kept: Vec::new(),
        }))
    }

    /// The old run owners of `target`, one per route of `runs` and in that
    /// order, when the paragraph's runs have the same routes as before.
    fn kept_run_owners(
        &self,
        target: &ReplacedBlock,
        runs: &[oxoffice_docx::AcceptedRunPath],
    ) -> Option<Vec<usize>> {
        if runs.len() != target.runs.len() {
            return None;
        }
        let mut kept = Vec::with_capacity(runs.len());
        for path in runs {
            let owner = target.runs.iter().copied().find(|key| {
                matches!(
                    self.owners[*key].route_shape(),
                    WordOwnerLocation::Run(_, owned) if owned == path
                )
            })?;
            if kept.contains(&owner) {
                return None;
            }
            kept.push(owner);
        }
        Some(kept)
    }

    /// Reserve what [`Self::apply_paragraph_owners`] adds for `plans`, so
    /// that nothing fails once the revision commits.
    fn reserve_paragraph_owners(&mut self, plans: &[ParagraphPlan]) -> PyResult<()> {
        let runs = plans.iter().map(|plan| plan.runs.len()).sum();
        self.owners.try_reserve(runs).map_err(allocation_failed)?;
        self.indexes
            .by_generation
            .try_reserve(runs)
            .map_err(allocation_failed)?;
        self.indexes
            .by_route
            .try_reserve(runs)
            .map_err(allocation_failed)?;
        self.indexes
            .runs_by_parent
            .try_reserve(plans.len())
            .map_err(allocation_failed)?;
        Ok(())
    }

    /// Install the owners `plan` read, under `states` (the births of
    /// `plan.births`, in order), after the revision committed.
    fn apply_paragraph_owners(
        &mut self,
        target: &ReplacedBlock,
        plan: ParagraphPlan,
        states: &[RevisionState],
    ) {
        let ParagraphPlan {
            owners,
            text,
            runs,
            first,
            items,
            keeps_runs,
            kept,
            ..
        } = plan;
        let block = &self.inner.body_children()[target.slot];
        let piece = std::sync::Arc::new(WordBlockPiece {
            block: std::sync::Arc::new(block.clone()),
            owners: Some(owners),
        });
        if keeps_runs {
            // Every owner stays at its key with its states: only the
            // paragraph's read text and its piece follow the edit.
            debug_assert!(states.is_empty() && kept.len() == runs.len());
            self.owners[target.selected].read_facts = WordReadFacts::Paragraph(text);
            self.pieces.as_mut().expect("active pieces").blocks[target.slot] = piece;
            return;
        }
        let generation = self.owners[target.selected].owner.generation();
        let paragraph = &mut self.owners[target.selected];
        paragraph.content = Some(states[0].clone());
        paragraph.read_facts = WordReadFacts::Paragraph(text);
        self.remove_owners(&target.runs);
        // The removal may have moved the paragraph's owner to a freed key.
        let selected = self.indexes.by_generation[&generation];
        for (run, path) in runs.into_iter().enumerate() {
            let owner = WordOwner::new(
                WordOwnerAddress {
                    location: WordOwnerLocation::Run(target.location.clone(), path),
                    parent: Some(selected),
                    body_slot: None,
                    projection_ordinal: None,
                    read_facts: WordReadFacts::None,
                },
                &states[1 + 2 * run..3 + 2 * run],
                &self.indexes.items,
            );
            self.indexes.index_owner(self.owners.len(), &owner);
            self.owners.push(owner);
        }
        self.indexes.items.shift_after(first, items);
        self.pieces.as_mut().expect("active pieces").blocks[target.slot] = piece;
    }

    /// Under debug assertions, after a block replacement: the inventory
    /// equals its rebuild from the whole document, the block's read equals
    /// the whole part's, every kept owner names its own element, and the
    /// owners kept and retired are those the whole route keeps and retires.
    #[cfg(debug_assertions)]
    fn assert_paragraph_replacement(
        &self,
        (document, owners): &(oxoffice_docx::Document, Vec<WordOwner>),
        target: &ReplacedBlock,
    ) {
        self.assert_word_inventory_rebuilds(false);
        let story = target.location.story();
        let path = target.location.index_path();
        let pieces = self.pieces.as_ref().expect("active pieces");
        let mut bases = (0, 0, 0);
        for piece in &pieces.blocks[..target.slot] {
            let owners = piece.owners.as_ref().expect("aligned pieces have owners");
            bases.0 += owners.body_items;
            bases.1 += owners.text_boxes;
            bases.2 += owners.cell_stories;
        }
        let read = |document: &oxoffice_docx::Document| {
            let extent = document
                .block_element_extent(target.slot, bases, story, Some(path))
                .expect("a block element extent reads")
                .expect("the block holds the paragraph");
            let mut whole = document
                .element_extent(story, Some(path))
                .expect("an element extent reads")
                .expect("the part holds the paragraph");
            whole
                .links
                .retain(|(route, _, _)| extent.read.contains(&route[0]));
            whole.read = extent.read.clone();
            assert_eq!(extent, whole, "block element extent");
            extent
        };
        let shift = BlockShift::of(story, read(document), read(&self.inner))
            .expect("a paragraph edit changes its paragraph alone");
        let selected = &owners[target.selected];
        assert_kept_owners_name_their_elements(
            (document, owners),
            (&self.inner, &self.owners),
            Some((&shift, &selected.owner)),
        );
        // The retention of the whole route, from a walk of the document.
        let locations =
            word_owner_locations(&self.inner, None).expect("an edited document has a walk");
        let matches = indexed_inventory_matches(
            owners,
            &locations,
            &WordPublication::ParagraphEdit(target.location.clone()),
        );
        let keep = block_retention(owners, &locations, &matches, target.selected, &shift);
        for (index, address) in locations.iter().enumerate() {
            let key = self
                .indexes
                .find(&self.owners, &address.location)
                .expect("every walked owner is indexed");
            let states = self.owners[key].states();
            for (slot, kept) in keep[index].iter().enumerate() {
                let same = matches[index]
                    .is_some_and(|before| owners[before].states()[slot].same_state(&states[slot]));
                assert_eq!(
                    same, *kept,
                    "a paragraph replacement keeps what the whole route keeps"
                );
            }
        }
    }
}

impl PyDocument {
    /// Under debug assertions, after a block replacement whose runs kept
    /// their owners: the inventory equals its rebuild, every owner keeps its
    /// route and every state, and the owners outside the paragraph name
    /// their own elements.
    #[cfg(debug_assertions)]
    fn assert_runs_kept(
        &self,
        (document, owners): &(oxoffice_docx::Document, Vec<WordOwner>),
        target: &ReplacedBlock,
    ) {
        self.assert_word_inventory_rebuilds(false);
        let edited = std::iter::once(target.selected)
            .chain(target.runs.iter().copied())
            .map(|key| owners[key].owner.generation())
            .collect::<std::collections::HashSet<_>>();
        super::block_edits::assert_kept_owners_name_their_elements_but(
            (document, owners),
            (&self.inner, &self.owners),
            None,
            &edited,
        );
        assert_eq!(
            owners.len(),
            self.owners.len(),
            "no owner retires or is born"
        );
        for old in owners {
            let key = *self
                .indexes
                .by_generation
                .get(&old.owner.generation())
                .expect("every owner keeps its owner state");
            let new = &self.owners[key];
            assert_eq!(
                unfingerprinted_owner_location(&old.location()),
                unfingerprinted_owner_location(&new.location()),
                "a kept owner keeps its route"
            );
            let (before, after) = (old.states(), new.states());
            assert!(
                before.len() == after.len()
                    && before.iter().zip(&after).all(|(a, b)| a.same_state(b)),
                "every owner keeps every state"
            );
        }
    }
}

/// Whether the owner facts of a body block are those of one paragraph with
/// runs alone: no table, cell story, text box or hyperlink.
fn paragraph_block_without_nested(owners: &WordBlockOwners) -> bool {
    owners.tables == 0
        && owners.cell_stories == 0
        && owners.text_boxes == 0
        && owners.body_items >= 1
        && owners.facts.cells.is_empty()
        && owners.facts.paragraphs.len() == 1
        && owners.facts.paragraphs[0].0.index_path() == [0]
}

fn plain_block(owners: &WordBlockOwners) -> bool {
    paragraph_block_without_nested(owners) && owners.facts.links.is_empty()
}

impl PyDocument {
    /// `Document.split_run` on the direct body paragraph at `body_index`: in
    /// place when a block replacement publishes it, else through the staged
    /// route, which also gives the errors for a slot that is no paragraph.
    pub(super) fn split_run_in_place_or_staged(
        &mut self,
        py: Python<'_>,
        body_index: usize,
        run_index: usize,
        character_offset: usize,
    ) -> PyResult<usize> {
        if let Some(index) = self.inner.paragraph_index_of_content(body_index)
            && let Some(boundary) =
                self.edit_body_paragraph_in_place(py, index, "Document.split_run", |paragraph| {
                    paragraph.split_run(run_index, character_offset)
                })?
        {
            return Ok(boundary);
        }
        self.split_body_run(py, body_index, run_index, character_offset)
    }
}

/// What [`PyDocument::plan_paragraph_owners`] read of a replaced paragraph.
pub(crate) struct ParagraphPlan {
    owners: WordBlockOwners,
    text: String,
    runs: Vec<oxoffice_docx::AcceptedRunPath>,
    first: usize,
    items: isize,
    /// The states that retire and the scopes born, the snapshot scope aside.
    retired: Vec<RevisionState>,
    births: Vec<RevisionScope>,
    /// [`BlockRetention::EditedRunsKeepTheirOwners`]: the run owners stay,
    /// `kept` in the order of `runs`.
    keeps_runs: bool,
    kept: Vec<usize>,
}

fn allocation_failed(_: std::collections::TryReserveError) -> PyErr {
    pyo3::exceptions::PyMemoryError::new_err("Word paragraph splice allocation failed")
}

/// Debug builds can fail or panic before a paragraph publication commits,
/// on request, so that tests see the old paragraph put back.
pub(super) fn debug_fail_paragraph_splice() -> PyResult<()> {
    #[cfg(debug_assertions)]
    match std::env::var("OXOFFICE_DEBUG_FAIL_PARAGRAPH_SPLICE").as_deref() {
        Ok("error") => {
            return Err(pyo3::exceptions::PyRuntimeError::new_err(
                "paragraph splice failed on request",
            ));
        }
        Ok("panic") => panic!("paragraph splice panicked on request"),
        _ => {}
    }
    Ok(())
}

/// Debug builds can fail or panic before a block splice commits, on
/// request, so that tests see the old blocks put back.
pub(super) fn debug_fail_block_splice() -> PyResult<()> {
    #[cfg(debug_assertions)]
    match std::env::var("OXOFFICE_DEBUG_FAIL_BLOCK_SPLICE").as_deref() {
        Ok("error") => {
            return Err(pyo3::exceptions::PyRuntimeError::new_err(
                "block splice failed on request",
            ));
        }
        Ok("panic") => panic!("block splice panicked on request"),
        _ => {}
    }
    Ok(())
}
