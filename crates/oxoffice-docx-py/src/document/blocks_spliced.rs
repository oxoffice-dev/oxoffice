//! Direct body blocks spliced in place: N blocks removed and M inserted at
//! one slot, published from the owners of those blocks alone. The old
//! owners are found by route, the new ones are read from the new blocks, and
//! the records of the body items after them move once.

use super::block_edits_in_place::HeldUndo;
use super::paragraph_in_place::{
    BlockRetention, BlocksPublication, TableRetention, debug_fail_block_splice,
};
use super::*;

/// What the owner of an edited block keeps of the owner it stands for.
#[derive(Clone, Copy)]
struct KeptOwner {
    /// The key of the old owner.
    key: usize,
    /// Which of its states survive, in the order of
    /// [`WordOwnerLocation::scopes`]: the others retire and are born again.
    states: [bool; 3],
}

/// The block a splice edits where it stands, whose owners keep states.
#[derive(Clone, Copy)]
enum EditedBlock {
    /// A paragraph: its owner and properties states survive.
    Paragraph,
    /// A table.
    Table(TableRetention),
}

/// The owner that stands for each owner of `new` in `old`, two readings of
/// one table whose cell `edited` changed: the owner at the same place of the
/// same cell. `None` for the owners inside the edited cell, and for the
/// whole when an owner outside it has no counterpart.
fn owners_outside_cell(
    old: &PlacedBlocks,
    new: &PlacedBlocks,
    edited: (usize, usize),
) -> Option<Vec<Option<usize>>> {
    /// An owner among those of its parent.
    #[derive(PartialEq, Eq, Hash)]
    enum Place<'a> {
        Table(&'a [usize]),
        Cell(usize, usize),
        Paragraph(&'a [usize]),
        Run(&'a oxoffice_docx::AcceptedRunPath),
        Hyperlink(&'a [usize], usize),
    }
    // A hyperlink names its paragraph and has no parent: it goes by the cell
    // whose story holds it.
    fn places(blocks: &PlacedBlocks) -> Option<Vec<(Option<usize>, Place<'_>)>> {
        let cells = blocks
            .addresses
            .iter()
            .enumerate()
            .filter_map(|(index, address)| match &address.location {
                WordOwnerLocation::Cell { story, .. } => Some((story.owner_index(), index)),
                _ => None,
            })
            .collect::<HashMap<_, _>>();
        blocks
            .addresses
            .iter()
            .map(|address| {
                Some(match &address.location {
                    WordOwnerLocation::Table(location) => {
                        (address.parent, Place::Table(location.index_path()))
                    }
                    WordOwnerLocation::Cell { row, cell, .. } => {
                        (address.parent, Place::Cell(*row, *cell))
                    }
                    WordOwnerLocation::Paragraph(location) => {
                        (address.parent, Place::Paragraph(location.index_path()))
                    }
                    WordOwnerLocation::Run(_, path) => (address.parent, Place::Run(path)),
                    WordOwnerLocation::Hyperlink(location, link) => (
                        Some(*cells.get(&location.story().owner_index())?),
                        Place::Hyperlink(location.index_path(), *link),
                    ),
                    WordOwnerLocation::Section(_) => return None,
                })
            })
            .collect()
    }
    /// Whether owner `index` is inside the edited cell of the table, owner 0.
    fn inside(
        places: &[(Option<usize>, Place<'_>)],
        mut index: usize,
        edited: (usize, usize),
    ) -> bool {
        while let Some(parent) = places[index].0 {
            if places[parent].0 == Some(0) && places[parent].1 == Place::Cell(edited.0, edited.1) {
                return true;
            }
            index = parent;
        }
        false
    }
    let (old, new) = (places(old)?, places(new)?);
    let mut by_place = HashMap::with_capacity(old.len());
    let mut outside = 0;
    for (index, (parent, place)) in old.iter().enumerate() {
        if !inside(&old, index, edited) {
            outside += 1;
            by_place.insert((*parent, place), index);
        }
    }
    // A parent is matched before what it holds.
    let mut order = (0..new.len()).collect::<Vec<_>>();
    let depth = |mut index: usize| {
        let mut depth = 0;
        while let Some(parent) = new[index].0 {
            depth += 1;
            index = parent;
        }
        depth
    };
    order.sort_by_cached_key(|index| depth(*index));
    let mut matched = vec![None; new.len()];
    for index in order {
        if inside(&new, index, edited) {
            continue;
        }
        let (parent, place) = &new[index];
        let parent = match parent {
            Some(parent) => Some(matched[*parent]?),
            None => None,
        };
        matched[index] = Some(by_place.remove(&(parent, place))?);
    }
    (by_place.is_empty() && matched.iter().flatten().count() == outside).then_some(matched)
}

/// The owners of some direct body blocks read alone, placed as the first
/// blocks of an empty body: body story items, slots, cell stories and every
/// ordinal counted from 0.
struct PlacedBlocks {
    /// The owners, with parents among themselves.
    addresses: Vec<WordOwnerAddress>,
    /// The records of their body items.
    records: WordBodyItems,
    /// Body story items, main-part cell stories and facade paragraphs.
    items: usize,
    cells: usize,
    /// The facade paragraph projection: each paragraph's route, if any.
    paragraphs: Vec<Option<oxoffice_docx::ContentLocation>>,
    /// The facade table projection: the route of each table, direct or in a
    /// block content control.
    tables: Vec<Option<oxoffice_docx::ContentLocation>>,
    /// The routes of each cell's paragraphs, by facade table.
    cell_paragraphs: Vec<HashMap<(usize, usize), Vec<oxoffice_docx::ContentLocation>>>,
}

/// Where placed blocks go: their first body story item, their first slot,
/// and what comes before them: main-part cell stories, body paragraph, body
/// table and body hyperlink owners.
#[derive(Clone, Copy)]
struct BlockBases {
    first: usize,
    slot: usize,
    cells: usize,
    paragraphs: usize,
    tables: usize,
    links: usize,
}

impl BlockBases {
    fn location(
        &self,
        location: &oxoffice_docx::ContentLocation,
    ) -> oxoffice_docx::ContentLocation {
        placed_route(location, location.story(), (self.first, (self.cells, 0)))
    }

    fn story(&self, story: &oxoffice_docx::StoryId) -> oxoffice_docx::StoryId {
        placed_story(story, (self.cells, 0))
    }

    /// `address`, placed at these bases.
    fn address(&self, address: &WordOwnerAddress) -> WordOwnerAddress {
        let body = |location: &oxoffice_docx::ContentLocation| {
            location.story().kind() == oxoffice_docx::StoryKind::Body
        };
        let (location, base) = match &address.location {
            WordOwnerLocation::Paragraph(location) => (
                WordOwnerLocation::Paragraph(self.location(location)),
                body(location).then_some(self.paragraphs),
            ),
            WordOwnerLocation::Table(location) => (
                WordOwnerLocation::Table(self.location(location)),
                body(location).then_some(self.tables),
            ),
            WordOwnerLocation::Run(location, path) => (
                WordOwnerLocation::Run(self.location(location), path.clone()),
                None,
            ),
            WordOwnerLocation::Hyperlink(location, index) => (
                WordOwnerLocation::Hyperlink(self.location(location), *index),
                body(location).then_some(self.links),
            ),
            WordOwnerLocation::Cell {
                table,
                row,
                cell,
                story,
            } => (
                WordOwnerLocation::Cell {
                    table: self.location(table),
                    row: *row,
                    cell: *cell,
                    story: self.story(story),
                },
                None,
            ),
            WordOwnerLocation::Section(index) => (WordOwnerLocation::Section(*index), None),
        };
        WordOwnerAddress {
            location,
            parent: address.parent,
            body_slot: address.body_slot.map(|slot| slot + self.slot),
            projection_ordinal: address
                .projection_ordinal
                .map(|ordinal| ordinal + base.unwrap_or(0)),
            read_facts: address.read_facts.clone(),
        }
    }
}

/// Place `blocks` (each block with its owners) as the first blocks of an
/// empty body, as [`WordPieces::inventory`] places pieces. `None` for a block
/// that holds a text box, or whose cell paragraphs are not all routed.
fn placed_blocks(
    body: &oxoffice_docx::StoryId,
    blocks: &[(&oxoffice_docx_oxml::BodyContent, &WordBlockOwners)],
) -> Option<PlacedBlocks> {
    let mut facts = WordOwnerFacts::default();
    let mut cells = WordOwnerFacts::default();
    let mut placed = PlacedBlocks {
        addresses: Vec::new(),
        records: WordBodyItems::default(),
        items: 0,
        cells: 0,
        paragraphs: Vec::new(),
        tables: Vec::new(),
        cell_paragraphs: Vec::new(),
    };
    let in_body = |location: &oxoffice_docx::ContentLocation| {
        location.story().kind() == oxoffice_docx::StoryKind::Body
    };
    for (slot, (block, owners)) in blocks.iter().enumerate() {
        if owners.text_boxes != 0 {
            return None;
        }
        let Some((routes, true)) = &owners.cell_paragraphs else {
            return None;
        };
        let stories = (placed.cells, 0);
        let place = |location: &oxoffice_docx::ContentLocation| {
            placed_route(location, body, (placed.items, stories))
        };
        for (location, direct, read_facts) in &owners.facts.items {
            let family = if in_body(location) {
                &mut facts.items
            } else {
                &mut cells.items
            };
            family.push((place(location), direct.map(|_| slot), read_facts.clone()));
        }
        for (table, row, cell, story) in &owners.facts.cells {
            facts
                .cells
                .push((place(table), *row, *cell, placed_story(story, stories)));
        }
        for (location, text, runs) in &owners.facts.paragraphs {
            let family = if in_body(location) {
                &mut facts.paragraphs
            } else {
                &mut cells.paragraphs
            };
            family.push((place(location), text.clone(), runs.clone()));
        }
        for location in &owners.facts.links {
            let family = if in_body(location) {
                &mut facts.links
            } else {
                &mut cells.links
            };
            family.push(place(location));
        }
        placed
            .paragraphs
            .extend(owners.paragraphs.iter().map(|path| {
                path.as_ref().map(|path| {
                    let mut location = oxoffice_docx::ContentLocation::new(
                        body.clone(),
                        oxoffice_docx::StoryItemKind::Paragraph,
                        path.clone(),
                    );
                    location.set_index_path_head(path[0] + placed.items);
                    location
                })
            }));
        let tables = placed.tables.len();
        if matches!(block, oxoffice_docx_oxml::BodyContent::Table(_)) {
            placed.tables.push(Some(oxoffice_docx::ContentLocation::new(
                body.clone(),
                oxoffice_docx::StoryItemKind::Table,
                vec![placed.items],
            )));
            placed.cell_paragraphs.push(HashMap::new());
        } else {
            // The tables of the block's controls, as the facade lists them:
            // a block whose source lists another number is not placed.
            let mut in_controls = 0;
            for (location, _, _) in &owners.facts.items {
                if in_body(location) && location.item_kind() == oxoffice_docx::StoryItemKind::Table
                {
                    placed.tables.push(Some(place(location)));
                    in_controls += 1;
                }
            }
            if in_controls != owners.tables {
                return None;
            }
            placed
                .cell_paragraphs
                .extend(std::iter::repeat_n(HashMap::new(), owners.tables));
        }
        for ((table, row, cell), locations) in routes {
            let table = placed.cell_paragraphs.get_mut(tables + table)?;
            table.insert((*row, *cell), locations.iter().map(&place).collect());
        }
        placed.items += owners.body_items;
        placed.cells += owners.cell_stories;
    }
    facts.items.append(&mut cells.items);
    facts.paragraphs.append(&mut cells.paragraphs);
    facts.links.append(&mut cells.links);
    placed.addresses = word_piece_owner_addresses(facts, 0);
    placed.records = WordBodyItems::of_blocks(&placed.addresses)?;
    Some(placed)
}

/// What each owner of `new`, the reading of a table edited where it stands,
/// keeps of the owners of `old`, its reading before, whose keys are
/// `old_keys`. The table keeps its owner state. With the edited cell `cell`,
/// that cell does too, and every owner outside it keeps all its states:
/// `None` when one has no counterpart.
fn kept_table_owners(
    old: &PlacedBlocks,
    new: &PlacedBlocks,
    old_keys: &[usize],
    cell: Option<(usize, usize)>,
) -> Option<Vec<Option<KeptOwner>>> {
    const OWNER: [bool; 3] = [true, false, false];
    let Some((row, column)) = cell else {
        let mut kept = vec![None; new.addresses.len()];
        kept[0] = Some(KeptOwner {
            key: *old_keys.first()?,
            states: OWNER,
        });
        return Some(kept);
    };
    let edited = new.addresses.iter().position(|address| {
        address.parent == Some(0)
            && matches!(
                &address.location,
                WordOwnerLocation::Cell { row: at_row, cell: at_cell, .. }
                    if (*at_row, *at_cell) == (row, column)
            )
    })?;
    let matched = owners_outside_cell(old, new, (row, column))?;
    Some(
        matched
            .into_iter()
            .enumerate()
            .map(|(index, old)| {
                old.map(|old| KeptOwner {
                    key: old_keys[old],
                    states: if index == edited { OWNER } else { [true; 3] },
                })
            })
            .collect(),
    )
}

/// A splice of direct body blocks, planned from the inventory alone.
pub(crate) struct BlocksSplice {
    slot: usize,
    removed: usize,
    inserted: usize,
    bases: BlockBases,
    old: PlacedBlocks,
    new: PlacedBlocks,
    /// The keys of the old owners, in the order of `old.addresses`.
    old_keys: Vec<usize>,
    /// The new owners, placed.
    born: Vec<WordOwnerAddress>,
    /// The facade paragraph index of the slot.
    paragraph: usize,
    pieces: Vec<WordBlockOwners>,
    /// What each owner of `born` keeps, when the splice edits a block where
    /// it stands; empty when it removes or inserts blocks.
    kept: Vec<Option<KeptOwner>>,
    /// The block the splice edits where it stands, if it does.
    edited: Option<EditedBlock>,
    /// The states that retire and the scopes born, the snapshot scope aside.
    pub(super) retired: Vec<RevisionState>,
    pub(super) births: Vec<RevisionScope>,
}

#[cfg(debug_assertions)]
impl BlocksSplice {
    /// The owners the splice retires and those it bears, and the generation
    /// of each owner it keeps over an edit of its element with which of its
    /// states survive.
    pub(super) fn counts(&self, owners: &[WordOwner]) -> (usize, usize, EditedOwners) {
        let kept = self.kept.iter().flatten().count();
        // The edited block's own owner comes first: what it holds changed,
        // even when it keeps every state.
        let edited = self
            .kept
            .iter()
            .enumerate()
            .filter_map(|(index, kept)| Some((index, kept.as_ref()?)))
            .map(|(index, kept)| (index, kept, owners[kept.key].scope_states().count()))
            .filter(|(index, kept, scopes)| {
                *index == 0 || !kept.states[..*scopes].iter().all(|kept| *kept)
            })
            .map(|(_, kept, scopes)| {
                (
                    owners[kept.key].owner.generation(),
                    kept.states[..scopes].to_vec(),
                )
            })
            .collect();
        (self.old_keys.len() - kept, self.born.len() - kept, edited)
    }
}

/// The owners a splice keeps over an edit of their element, by generation:
/// which of their states survive.
#[cfg(debug_assertions)]
pub(super) type EditedOwners = HashMap<u64, Vec<bool>>;

impl BlocksSplice {
    /// Whether the splice edits a paragraph where it stands.
    pub(super) fn edits_a_paragraph(&self) -> bool {
        matches!(self.edited, Some(EditedBlock::Paragraph))
    }

    /// Whether the document epoch survives.
    pub(super) fn keeps_epoch(&self) -> bool {
        match self.edited {
            None => false,
            Some(EditedBlock::Paragraph) => true,
            Some(EditedBlock::Table(retention)) => retention.keeps_epoch(),
        }
    }

    /// The scopes of each owner of `born` that are born, in order.
    fn births_of(&self, index: usize) -> impl Iterator<Item = RevisionScope> + use<> {
        let kept = self
            .kept
            .get(index)
            .copied()
            .flatten()
            .map_or([false; 3], |kept| kept.states);
        self.born[index]
            .location
            .scopes()
            .iter()
            .zip(kept)
            .filter(|(_, kept)| !kept)
            .map(|(scope, _)| *scope)
    }
}

impl PyDocument {
    /// The plan of a splice of `previous` by the `inserted` blocks now at
    /// `slot`, read from the inventory, the pieces and the new blocks, or
    /// `None` for the whole route.
    pub(super) fn plan_blocks_splice(
        &self,
        slot: usize,
        previous: &[oxoffice_docx_oxml::BodyContent],
        inserted: usize,
    ) -> Option<BlocksSplice> {
        self.plan_blocks_splice_inner(slot, previous, inserted, false, None)
    }

    pub(super) fn plan_blocks_splice_with(
        &self,
        slot: usize,
        previous: &[oxoffice_docx_oxml::BodyContent],
        inserted: usize,
        allow_section_break: bool,
    ) -> Option<BlocksSplice> {
        self.plan_blocks_splice_inner(slot, previous, inserted, allow_section_break, None)
    }

    /// Plan a 1→1 direct body paragraph edit that keeps the paragraph's owner
    /// and properties states while replacing its content state, runs and
    /// hyperlinks (shifting later body items' link bases through
    /// [`WordBodyItems::replace`]).
    pub(super) fn plan_blocks_splice_keeping_paragraph(
        &self,
        slot: usize,
        previous: &[oxoffice_docx_oxml::BodyContent],
        inserted: usize,
    ) -> Option<BlocksSplice> {
        self.plan_blocks_splice_inner(
            slot,
            previous,
            inserted,
            false,
            Some(EditedBlock::Paragraph),
        )
    }

    /// Plan an edit of one direct body table where it stands: the owners
    /// `retention` names keep their states, the others retire and are born
    /// again.
    pub(super) fn plan_blocks_splice_keeping_table(
        &self,
        slot: usize,
        previous: &[oxoffice_docx_oxml::BodyContent],
        inserted: usize,
        retention: TableRetention,
    ) -> Option<BlocksSplice> {
        self.plan_blocks_splice_inner(
            slot,
            previous,
            inserted,
            false,
            Some(EditedBlock::Table(retention)),
        )
    }

    fn plan_blocks_splice_inner(
        &self,
        slot: usize,
        previous: &[oxoffice_docx_oxml::BodyContent],
        inserted: usize,
        allow_section_break: bool,
        edited: Option<EditedBlock>,
    ) -> Option<BlocksSplice> {
        let indexes = &self.indexes;
        let items = &indexes.items;
        let pieces = self.pieces.as_ref()?;
        let blocks = self.inner.body_children();
        let removed = previous.len();
        if !items.ready()
            || pieces.context.as_ref() != Some(&self.inner.body_item_context())
            || pieces.blocks.len() + inserted != blocks.len() + removed
            || slot.checked_add(removed)? > pieces.blocks.len()
            || slot + inserted > blocks.len()
        {
            return None;
        }
        let story = items.story()?.clone();
        // A paragraph that ends a section moves the sections: their owners
        // would not follow unless the caller publishes sections too.
        let ends_section = |block: &oxoffice_docx_oxml::BodyContent| match block {
            oxoffice_docx_oxml::BodyContent::Paragraph(paragraph) => paragraph
                .properties
                .as_ref()
                .is_some_and(|properties| properties.sect_pr.is_some()),
            _ => false,
        };
        let new_blocks = &blocks[slot..slot + inserted];
        if !allow_section_break && previous.iter().chain(new_blocks).any(ends_section) {
            return None;
        }
        let old_pieces = &pieces.blocks[slot..slot + removed];
        let mut old_blocks = Vec::with_capacity(removed);
        for (piece, block) in old_pieces.iter().zip(previous) {
            if !aligned_block(piece, block) {
                return None;
            }
            old_blocks.push((block, piece.owners.as_ref()?));
        }
        let mut new_owners = Vec::with_capacity(inserted);
        for block in new_blocks {
            new_owners.push(word_block_owners(&self.inner, block).ok().flatten()?);
        }
        let old = placed_blocks(&story, &old_blocks)?;
        let new = placed_blocks(
            &story,
            &new_blocks.iter().zip(&new_owners).collect::<Vec<_>>(),
        )?;
        // Unanchored cell stories after the slot would not follow a change,
        // and a table projection without a route for every table would not
        // place the blocks' tables.
        if !items.cells_anchored() && (old.cells != 0 || new.cells != 0)
            || (!old.tables.is_empty() || !new.tables.is_empty())
                && indexes.body_tables.iter().any(Option::is_none)
        {
            return None;
        }
        let first = self.first_item_of_slot(slot, removed, &old)?;
        // The old items hold exactly the records of the old blocks.
        #[cfg(debug_assertions)]
        assert_eq!(
            items.records_between(first, first + old.items),
            old.records.len(),
            "records of the old blocks"
        );
        let (paragraphs, tables, cells) = items.before(first);
        let bases = BlockBases {
            first,
            slot,
            cells,
            paragraphs,
            tables,
            links: items.links_before(first),
        };
        // The old owners, found by their routes.
        let mut old_keys = Vec::with_capacity(old.addresses.len());
        for address in &old.addresses {
            old_keys.push(indexes.find(&self.owners, &bases.address(address).location)?);
        }
        // The projections take one range each.
        let paragraph = self.inner.paragraph_count_before_content(slot);
        if indexes
            .body_paragraphs
            .as_ref()
            .is_some_and(|routes| paragraph + old.paragraphs.len() > routes.len())
            || tables + old.tables.len() > indexes.body_tables.len()
            || tables + old.tables.len() > indexes.cell_paragraphs.len()
        {
            return None;
        }
        let born = new
            .addresses
            .iter()
            .map(|address| bases.address(address))
            .collect::<Vec<WordOwnerAddress>>();
        let kept = match edited {
            None => Vec::new(),
            Some(EditedBlock::Paragraph) => {
                if removed != 1
                    || inserted != 1
                    || (old.items != new.items && items.links_after(first))
                    || !matches!(previous[0], oxoffice_docx_oxml::BodyContent::Paragraph(_))
                    || !matches!(new_blocks[0], oxoffice_docx_oxml::BodyContent::Paragraph(_))
                    || !old.tables.is_empty()
                    || !new.tables.is_empty()
                    || old.cells != 0
                    || new.cells != 0
                    || old.paragraphs.len() != 1
                    || new.paragraphs.len() != 1
                    || old_keys.is_empty()
                    || born.is_empty()
                    || !matches!(
                        (&bases.address(&old.addresses[0]).location, &born[0].location),
                        (
                            WordOwnerLocation::Paragraph(old_loc),
                            WordOwnerLocation::Paragraph(new_loc),
                        ) if same_content_owner(old_loc, new_loc)
                    )
                    || self.owners[old_keys[0]].content.is_none()
                    || self.owners[old_keys[0]].properties.is_none()
                {
                    return None;
                }
                let mut kept = vec![None; born.len()];
                kept[0] = Some(KeptOwner {
                    key: old_keys[0],
                    states: [true, false, true],
                });
                kept
            }
            Some(EditedBlock::Table(retention)) => {
                if removed != 1
                    || inserted != 1
                    || !matches!(previous[0], oxoffice_docx_oxml::BodyContent::Table(_))
                    || !matches!(new_blocks[0], oxoffice_docx_oxml::BodyContent::Table(_))
                    || !matches!(
                        (old.addresses.first()?, new.addresses.first()?),
                        (
                            WordOwnerAddress {
                                location: WordOwnerLocation::Table(_),
                                ..
                            },
                            WordOwnerAddress {
                                location: WordOwnerLocation::Table(_),
                                ..
                            },
                        )
                    )
                {
                    return None;
                }
                kept_table_owners(&old, &new, &old_keys, retention.cell())?
            }
        };
        // The old owners retire and the new ones are born, but for the states
        // an edited block keeps.
        let surviving = kept
            .iter()
            .flatten()
            .map(|kept| (kept.key, kept.states))
            .collect::<HashMap<_, _>>();
        let mut retired = Vec::new();
        retired.try_reserve(old_keys.len() * 3).ok()?;
        for key in &old_keys {
            let kept = surviving.get(key).copied().unwrap_or_default();
            retired.extend(
                self.owners[*key]
                    .scope_states()
                    .zip(kept)
                    .filter(|(_, kept)| !kept)
                    .map(|(state, _)| state.clone()),
            );
        }
        let mut plan = BlocksSplice {
            slot,
            removed,
            inserted,
            bases,
            old,
            new,
            old_keys,
            born,
            paragraph,
            pieces: new_owners,
            kept,
            edited,
            retired,
            births: Vec::new(),
        };
        let mut births = Vec::new();
        births.try_reserve(plan.born.len() * 3).ok()?;
        for index in 0..plan.born.len() {
            births.extend(plan.births_of(index));
        }
        plan.births = births;
        Some(plan)
    }

    /// The body story item index of an insertion at direct body `slot`, read
    /// from the anchored body items around `slot` in O(1) (without scanning
    /// earlier blocks).
    pub(super) fn body_item_count_before_slot(&self, slot: usize) -> Option<usize> {
        let items = &self.indexes.items;
        if !items.ready() {
            return None;
        }
        let pieces = &self.pieces.as_ref()?.blocks;
        if pieces.len() != self.inner.body_children().len() || slot > pieces.len() {
            return None;
        }
        let count = |range: std::ops::Range<usize>| -> Option<usize> {
            let mut total = 0;
            for piece in pieces.get(range)? {
                total += piece.owners.as_ref()?.body_items;
            }
            Some(total)
        };
        let first = match items.first_at_or_after_slot(slot) {
            Some((index, at, true)) => index.checked_sub(count(slot..at)?)?,
            Some(_) => return None,
            None => match items.last_before_slot(slot) {
                Some((index, at, true)) => index + count(at..slot)?,
                Some(_) => return None,
                None => count(0..slot)?,
            },
        };
        #[cfg(debug_assertions)]
        if let Some(walked) = count(0..slot) {
            assert_eq!(first, walked, "body item count before slot");
        }
        Some(first)
    }

    /// The body story item index of the first item of direct body slot
    /// `slot`, before a splice of the `removed` blocks there that `old`
    /// placed: read from the records around the slot and the pieces of the
    /// blocks between them, never from the blocks before.
    fn first_item_of_slot(&self, slot: usize, removed: usize, old: &PlacedBlocks) -> Option<usize> {
        let items = &self.indexes.items;
        let pieces = &self.pieces.as_ref()?.blocks;
        let count = |range: std::ops::Range<usize>| -> Option<usize> {
            let mut total = 0;
            for piece in pieces.get(range)? {
                total += piece.owners.as_ref()?.body_items;
            }
            Some(total)
        };
        let first = match items.first_at_or_after_slot(slot) {
            Some((index, at, true)) if at < slot + removed => {
                // The first record of the old blocks.
                let (head, relative, true) = old.records.first_record()? else {
                    return None;
                };
                (at == slot + relative).then_some(())?;
                index.checked_sub(head)?
            }
            Some((index, at, true)) => index.checked_sub(count(slot..at)?)?,
            Some(_) => return None,
            None => match items.last_before_slot(slot) {
                Some((index, at, true)) => index + count(at..slot)?,
                Some(_) => return None,
                None => count(0..slot)?,
            },
        };
        #[cfg(debug_assertions)]
        if let Some(walked) = count(0..slot) {
            assert_eq!(first, walked, "first body story item of a slot");
        }
        Some(first)
    }

    /// Commit `plan`: retire the old owners and the snapshot, replace the
    /// records of the old items, splice the projections, remove the old
    /// owners by swap and append the new ones, then the pieces.
    /// Reserve what [`Self::apply_blocks_splice`] adds, so that nothing
    /// fails once the revision commits.
    pub(super) fn reserve_blocks_splice(&mut self, plan: &BlocksSplice) -> PyResult<()> {
        let fail =
            |_| pyo3::exceptions::PyMemoryError::new_err("Word block splice allocation failed");
        let added = plan.born.len();
        self.owners.try_reserve(added).map_err(fail)?;
        self.indexes
            .by_generation
            .try_reserve(added)
            .map_err(fail)?;
        self.indexes.by_route.try_reserve(added).map_err(fail)?;
        self.indexes
            .items
            .reserve(plan.new.records.len())
            .map_err(fail)?;
        self.indexes
            .direct_body_paragraphs
            .try_reserve(plan.inserted)
            .map_err(fail)?;
        if let Some(paragraphs) = &mut self.indexes.body_paragraphs {
            paragraphs
                .try_reserve(plan.new.paragraphs.len())
                .map_err(fail)?;
        }
        self.indexes
            .body_tables
            .try_reserve(plan.new.tables.len())
            .map_err(fail)?;
        self.indexes
            .cell_paragraphs
            .try_reserve(plan.new.tables.len())
            .map_err(fail)?;
        Ok(())
    }

    /// Install `plan` after its revision committed, under `states` (the
    /// births of `plan.births`, in order): replace the records of the old
    /// items, splice the projections, remove the old owners by swap and
    /// append the new ones, then the pieces. Nothing here fails.
    pub(super) fn apply_blocks_splice(&mut self, plan: BlocksSplice, states: &[RevisionState]) {
        let (slot, removed, pieces) = self.apply_blocks_splice_without_pieces(plan, states);
        self.pieces.as_mut().expect("active pieces").splice_blocks(
            &self.inner,
            slot,
            removed,
            pieces,
        );
    }

    fn apply_blocks_splice_without_pieces(
        &mut self,
        plan: BlocksSplice,
        states: &[RevisionState],
    ) -> (usize, usize, Vec<WordBlockOwners>) {
        let BlocksSplice {
            slot,
            removed,
            inserted,
            bases,
            old,
            new,
            old_keys,
            born,
            paragraph,
            pieces,
            kept,
            ..
        } = plan;
        let indexes = &mut self.indexes;
        indexes.items.replace(
            (bases.first, slot),
            (old.items, removed),
            &new.records,
            (new.items, inserted),
        );
        let slots = &mut indexes.direct_body_paragraphs;
        if slot < slots.len() {
            let end = (slot + removed).min(slots.len());
            slots.splice(slot..end, std::iter::repeat_n(None, inserted));
        }
        let items = &indexes.items;
        if let Some(routes) = &mut indexes.body_paragraphs {
            routes.splice(
                paragraph..paragraph + old.paragraphs.len(),
                new.paragraphs.iter().map(|location| {
                    location
                        .as_ref()
                        .map(|location| items.route(bases.location(location)))
                }),
            );
        }
        let table = bases.tables;
        indexes.body_tables.splice(
            table..table + old.tables.len(),
            new.tables.iter().map(|location| {
                location
                    .as_ref()
                    .map(|location| items.route(bases.location(location)))
            }),
        );
        indexes.cell_paragraphs.splice(
            table..table + old.tables.len(),
            new.cell_paragraphs.iter().map(|cells| {
                cells
                    .iter()
                    .map(|(cell, locations)| {
                        let routes = locations
                            .iter()
                            .map(|location| items.route(bases.location(location)))
                            .collect();
                        (*cell, routes)
                    })
                    .collect()
            }),
        );
        // The states an edited block keeps, before its old owners go.
        let mut kept = kept
            .into_iter()
            .map(|kept| {
                kept.map(|kept| {
                    self.owners[kept.key]
                        .scope_states()
                        .zip(kept.states)
                        .map(|(state, kept)| kept.then(|| state.clone()))
                        .collect::<smallvec::SmallVec<[_; 3]>>()
                })
            })
            .collect::<Vec<_>>()
            .into_iter();
        self.remove_owners(&old_keys);
        // The new owners take keys after every current one.
        let base = self.owners.len();
        let mut states = states.iter();
        for mut address in born {
            let kept = kept.next().flatten().unwrap_or_default();
            let scopes = (0..address.location.scopes().len())
                .map(|scope| match kept.get(scope) {
                    Some(Some(state)) => state.clone(),
                    _ => states.next().expect("a state for each birth").clone(),
                })
                .collect::<smallvec::SmallVec<[RevisionState; 3]>>();
            address.parent = address.parent.map(|parent| base + parent);
            let owner = WordOwner::new(address, &scopes, &self.indexes.items);
            self.indexes.index_owner(self.owners.len(), &owner);
            self.owners.push(owner);
        }
        (slot, removed, pieces)
    }

    /// Under debug assertions, before a splice commits: the old owners found
    /// by route are every owner of the old blocks, as a walk of the owners
    /// finds them by their body story item or main-part cell story.
    #[cfg(debug_assertions)]
    pub(super) fn assert_old_owners_are_the_blocks_closure(&self, plan: &BlocksSplice) {
        let items = plan.bases.first..plan.bases.first + plan.old.items;
        let cells = plan.bases.cells..plan.bases.cells + plan.old.cells;
        let part = self
            .indexes
            .items
            .story()
            .expect("a ready body")
            .part_name()
            .to_owned();
        let inside = |location: &oxoffice_docx::ContentLocation| {
            let story = location.story();
            story.part_name() == part
                && match story.kind() {
                    oxoffice_docx::StoryKind::Body => location
                        .index_path()
                        .first()
                        .is_some_and(|head| items.contains(head)),
                    oxoffice_docx::StoryKind::TableCell => cells.contains(&story.owner_index()),
                    _ => false,
                }
        };
        let mut walked = self
            .owners
            .iter()
            .enumerate()
            .filter(|(_, owner)| match &*owner.location() {
                WordOwnerLocation::Paragraph(location)
                | WordOwnerLocation::Table(location)
                | WordOwnerLocation::Run(location, _)
                | WordOwnerLocation::Hyperlink(location, _) => inside(location),
                WordOwnerLocation::Cell { table, .. } => inside(table),
                WordOwnerLocation::Section(_) => false,
            })
            .map(|(key, _)| key)
            .collect::<Vec<_>>();
        walked.sort_unstable();
        let mut found = plan.old_keys.clone();
        found.sort_unstable();
        assert_eq!(found, walked, "old block owners found by route");
        // The parent maps hold the same closure from the blocks' roots.
        let mut closure = found
            .iter()
            .copied()
            .filter(|key| {
                self.owners[*key].parent.is_none()
                    || !found.contains(&self.owners[*key].parent.expect("a parent"))
            })
            .collect::<Vec<_>>();
        let mut index = 0;
        while index < closure.len() {
            let key = closure[index];
            for map in [
                &self.indexes.paragraphs_by_parent,
                &self.indexes.tables_by_parent,
                &self.indexes.cells_by_parent,
                &self.indexes.runs_by_parent,
            ] {
                closure.extend(map.get(&key).into_iter().flatten().copied());
            }
            index += 1;
        }
        closure.sort_unstable();
        assert_eq!(closure, found, "old block owners are their roots' closure");
    }

    /// Under debug assertions, after a splice: the inventory equals its
    /// rebuild, every kept owner names its own element, and the splice kept
    /// every owner outside the blocks, those `edited` with the states it
    /// names, and the owners of an edited table outside its edited cell.
    #[cfg(debug_assertions)]
    pub(super) fn assert_blocks_splice(
        &self,
        (document, owners): &(oxoffice_docx::Document, Vec<WordOwner>),
        retired: usize,
        born: usize,
        edited: &EditedOwners,
    ) {
        self.assert_word_inventory_rebuilds(false);
        super::block_edits::assert_kept_owners_name_their_elements_but(
            (document, owners),
            (&self.inner, &self.owners),
            None,
            &edited.keys().copied().collect(),
        );
        let before = owners
            .iter()
            .map(|owner| (owner.owner.generation(), owner))
            .collect::<HashMap<_, _>>();
        let mut kept = 0;
        for owner in &self.owners {
            if let Some(old) = before.get(&owner.owner.generation()) {
                kept += 1;
                let states = old
                    .scope_states()
                    .zip(owner.scope_states())
                    .map(|(old, new)| old.same_state(new))
                    .collect::<Vec<_>>();
                match edited.get(&owner.owner.generation()) {
                    Some(expected) => assert_eq!(
                        &states, expected,
                        "a kept edited owner keeps the states of its edit and no other"
                    ),
                    None => assert!(
                        states.iter().all(|kept| *kept),
                        "a kept owner keeps its states"
                    ),
                }
            }
        }
        assert_eq!(
            (owners.len() - kept, self.owners.len() - kept),
            (retired, born),
            "a splice retires the owners of its old blocks and bears those of its new ones"
        );
    }
}

/// Blocks the facade removed in place, held until their publication
/// commits: any other exit (a refusal, an error, a panic) puts them back.
struct RemovedBlocks<'a> {
    document: &'a mut PyDocument,
    removed: Option<oxoffice_docx::RemovedBodyBlocks>,
}

impl RemovedBlocks<'_> {
    /// Publish the removal; `false` when the splice answers the whole route,
    /// and the guard then puts the blocks back when it drops.
    fn publish(&mut self, py: Python<'_>, operation: &'static str) -> PyResult<Option<usize>> {
        let Self { document, removed } = self;
        let removed = removed.as_ref().expect("held removed blocks");
        let published = document.publish_body_blocks_replaced(
            py,
            removed.slot(),
            removed.blocks(),
            0,
            operation,
            BlockRetention::Spliced,
        )?;
        if published != BlocksPublication::Published {
            return Ok(None);
        }
        let count = removed.blocks().len();
        self.removed = None;
        Ok(Some(count))
    }
}

impl Drop for RemovedBlocks<'_> {
    fn drop(&mut self) {
        if let Some(removed) = self.removed.take() {
            self.document
                .inner
                .restore_body_blocks(removed)
                .expect("removed blocks go back where they were");
        }
    }
}

/// Debug builds take the staged route on request, so that tests compare
/// what the two routes save.
fn staged_on_request() -> bool {
    #[cfg(debug_assertions)]
    {
        std::env::var_os("OXOFFICE_DEBUG_STAGED_BODY_REMOVAL").is_some()
    }
    #[cfg(not(debug_assertions))]
    {
        false
    }
}

impl PyDocument {
    /// Remove the direct body blocks `start..end` in place, with the
    /// bookmark markers they own, and publish their removal as a splice:
    /// the number of body items removed, or `None` with the document and
    /// every handle as they were when the facade or the splice refuses, so
    /// that the caller takes its staged route.
    /// Under a session, direct body blocks `start..end` written as removed
    /// in place (they stay, marked) and published as a splice of their
    /// owners, as a removal is: theirs retire, those of the marked blocks are
    /// born, every other owner keeps its states. The staged route when the
    /// splice does not take them.
    pub(super) fn remove_body_blocks_tracked(
        &mut self,
        py: Python<'_>,
        start: usize,
        end: usize,
        operation: &'static str,
    ) -> PyResult<()> {
        self.ensure_word_authority(py)?;
        let (old, before) = self
            .inner
            .mark_removed_body_blocks(start, end)
            .map_err(|error| docx_to_pyerr(py, error))?;
        let published = match self.indexes.items.ready() && self.pieces.is_some() {
            true => self.publish_body_blocks_replaced(
                py,
                start,
                &old,
                end - start,
                operation,
                BlockRetention::Spliced,
            ),
            false => Ok(BlocksPublication::WholeRoute),
        };
        match published {
            Ok(BlocksPublication::WholeRoute) => {}
            Ok(_) => return Ok(()),
            Err(error) => {
                self.inner.restore_removed_body_blocks(start, old, before);
                return Err(error);
            }
        }
        self.inner.restore_removed_body_blocks(start, old, before);
        let mut candidate = self.inner.clone_for_staging();
        candidate
            .mark_removed_body_blocks(start, end)
            .map_err(|error| docx_to_pyerr(py, error))?;
        let prepared = self.prepare_word_revision(
            py,
            &candidate,
            operation,
            crate::document::WordPublication::Conservative,
        )?;
        self.commit_word_revision(prepared)?;
        self.install_inner(candidate);
        Ok(())
    }

    pub(super) fn remove_body_blocks_local(
        &mut self,
        py: Python<'_>,
        start: usize,
        end: usize,
        operation: &'static str,
    ) -> PyResult<Option<usize>> {
        self.ensure_word_authority(py)?;
        if !self.indexes.items.ready() || self.pieces.is_none() || staged_on_request() {
            return Ok(None);
        }
        let Some(removed) = self
            .inner
            .remove_body_blocks_in_place(start, end)
            .map_err(|error| docx_to_pyerr(py, error))?
        else {
            return Ok(None);
        };
        RemovedBlocks {
            document: self,
            removed: Some(removed),
        }
        .publish(py, operation)
    }

    /// `Document.pop_content` of direct body slot `slot`, in place: its
    /// fragment, or `None` with the document and every handle as they were
    /// for the staged route. `location` is the slot's body story item, which
    /// debug builds use to compare the fragment with the staged one.
    /// Whether body story item `index` is the direct body block at `slot`,
    /// read from the body item records (false when they are not ready).
    pub(super) fn is_body_block_item(&self, slot: usize, index: usize) -> bool {
        self.indexes.items.ready()
            && self
                .indexes
                .items
                .at_slot(slot)
                .is_some_and(|item| item.index() == index)
    }

    pub(super) fn pop_body_block_local(
        &mut self,
        py: Python<'_>,
        slot: usize,
        location: Option<&oxoffice_docx::ContentLocation>,
    ) -> PyResult<Option<oxoffice_docx::ContentFragment>> {
        self.ensure_word_authority(py)?;
        if !self.indexes.items.ready() || self.pieces.is_none() || staged_on_request() {
            return Ok(None);
        }
        #[cfg(debug_assertions)]
        let staged = {
            let location = match location {
                Some(location) => Some(location.clone()),
                None => self.inner.direct_body_item_location(slot).ok().flatten(),
            };
            location.and_then(|location| {
                let mut candidate = self.inner.clone_for_staging();
                candidate.remove_content_at(&location).ok()
            })
        };
        #[cfg(not(debug_assertions))]
        let _ = location;
        let Some((fragment, removed)) = self
            .inner
            .pop_body_block_in_place(slot)
            .map_err(|error| docx_to_pyerr(py, error))?
        else {
            return Ok(None);
        };
        let published = RemovedBlocks {
            document: self,
            removed: Some(removed),
        }
        .publish(py, "Document.pop_content")?;
        if published.is_none() {
            return Ok(None);
        }
        #[cfg(debug_assertions)]
        {
            let staged = staged.expect("the staged route takes what the in-place route takes");
            assert!(
                fragment.same_taken_fragment(&staged),
                "an in-place fragment equals the staged one:\n{fragment:?}\n{staged:?}"
            );
        }
        Ok(Some(fragment))
    }

    /// Run `edit` (`Document::insert_section` or `Document::remove_section`)
    /// in place and publish its body block splice (if any) together with the
    /// updated section owners under one revision. Returns `Ok(None)` with the
    /// document and inventory restored if the edit changed parts or more than
    /// one body block unit, or if the splice cannot be planned.
    pub(super) fn publish_section_change_in_place(
        &mut self,
        py: Python<'_>,
        operation: &'static str,
        edit: impl FnOnce(&mut oxoffice_docx::Document) -> oxoffice_docx::Result<Option<()>> + Send,
    ) -> PyResult<Option<()>> {
        self.ensure_word_authority(py)?;
        if self.inner.tracks_changes()
            || !self.indexes.items.ready()
            || self.pieces.is_none()
            || staged_on_request()
        {
            return Ok(None);
        }
        #[cfg(debug_assertions)]
        let before = (self.inner.clone_for_staging(), self.owners.clone());
        let old_section_count = self.inner.section_count();
        self.inner.hold_edit_undo();
        let held = HeldUndo {
            document: &mut self.inner,
            armed: true,
        };
        let (result, held) = py.detach(move || {
            let result = edit(held.document);
            (result, held)
        });
        match result {
            Ok(Some(())) => {}
            Ok(None) => return Ok(None),
            Err(error) => {
                drop(held);
                return Err(docx_to_pyerr(py, error));
            }
        }
        let Some(undo) = held.take() else {
            return Ok(Some(()));
        };
        let report = undo.report();
        if !report.changed() {
            return Ok(Some(()));
        }
        let only_body_and_section = report.units.iter().all(|(unit, changed)| {
            !*changed
                || matches!(
                    unit,
                    oxoffice_docx::EditUnit::BodyBlocks { .. }
                        | oxoffice_docx::EditUnit::BodySection
                )
        });
        if !only_body_and_section || report.body_blocks.len() > 1 {
            self.inner.undo_edit(undo);
            return Ok(None);
        }
        let new_section_count = self.inner.section_count();
        let published =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> PyResult<bool> {
                let splice = if let Some(change) = report.body_blocks.first() {
                    if !self.reread_inserted_blocks(change.slot, change.inserted) {
                        return Ok(false);
                    }
                    let Some((_, previous)) = undo
                        .previous_body_units()
                        .find(|(slot, _)| *slot == change.slot)
                    else {
                        return Ok(false);
                    };
                    let Some(plan) =
                        self.plan_blocks_splice_with(change.slot, previous, change.inserted, true)
                    else {
                        return Ok(false);
                    };
                    #[cfg(debug_assertions)]
                    self.assert_old_owners_are_the_blocks_closure(&plan);
                    Some(plan)
                } else {
                    None
                };
                let mut old_section_keys = Vec::with_capacity(old_section_count);
                for index in 0..old_section_count {
                    let Some(key) = self
                        .indexes
                        .find(&self.owners, &WordOwnerLocation::Section(index))
                    else {
                        return Ok(false);
                    };
                    old_section_keys.push(key);
                }
                let section_born: Vec<WordOwnerAddress> = (0..new_section_count)
                    .map(|index| WordOwnerAddress {
                        location: WordOwnerLocation::Section(index),
                        parent: None,
                        body_slot: None,
                        projection_ordinal: None,
                        read_facts: WordReadFacts::None,
                    })
                    .collect();
                let mut retired = splice
                    .as_ref()
                    .map(|plan| plan.retired.clone())
                    .unwrap_or_default();
                for key in &old_section_keys {
                    retired.extend(self.owners[*key].scope_states().cloned());
                }
                retired.push(
                    self.snapshot_scope
                        .as_ref()
                        .expect("active Word authority")
                        .clone(),
                );
                let mut births = splice
                    .as_ref()
                    .map(|plan| plan.births.clone())
                    .unwrap_or_default();
                let splice_births = births.len();
                for address in &section_born {
                    births.extend_from_slice(address.location.scopes());
                }
                let section_births_end = births.len();
                births.push(RevisionScope::Text);
                let revision = self
                    .revisions
                    .prepare_scopes(operation, &retired, &births)
                    .map_err(revision_to_pyerr)?;
                let states = (0..births.len())
                    .map(|index| revision.born(index).expect("prepared birth"))
                    .collect::<Vec<_>>();
                if let Some(plan) = &splice {
                    self.reserve_blocks_splice(plan)?;
                }
                let fail = |_| {
                    pyo3::exceptions::PyMemoryError::new_err(
                        "Word section splice allocation failed",
                    )
                };
                self.owners.try_reserve(section_born.len()).map_err(fail)?;
                self.indexes
                    .by_generation
                    .try_reserve(section_born.len())
                    .map_err(fail)?;
                self.indexes
                    .by_route
                    .try_reserve(section_born.len())
                    .map_err(fail)?;
                debug_fail_block_splice()?;
                self.revisions
                    .commit_scopes(revision)
                    .map_err(revision_to_pyerr)?;
                #[cfg(debug_assertions)]
                let spliced_range = splice.as_ref().map(|plan| (plan.slot, plan.inserted));
                if let Some(plan) = splice {
                    self.apply_blocks_splice(plan, &states[..splice_births]);
                }
                // Re-resolve old section keys after `apply_blocks_splice`, because
                // `remove_owners` swap-removes owners and may shift keys.
                let current_section_keys: Vec<usize> = (0..old_section_count)
                    .filter_map(|index| {
                        self.indexes
                            .find(&self.owners, &WordOwnerLocation::Section(index))
                    })
                    .collect();
                self.remove_owners(&current_section_keys);
                let section_states = &states[splice_births..section_births_end];
                let mut offset = 0;
                for address in section_born {
                    let scopes = &section_states[offset..offset + address.location.scopes().len()];
                    offset += scopes.len();
                    let owner = WordOwner::new(address, scopes, &self.indexes.items);
                    self.indexes.index_owner(self.owners.len(), &owner);
                    self.owners.push(owner);
                }
                self.snapshot_scope = Some(states.last().expect("snapshot scope was born").clone());
                #[cfg(debug_assertions)]
                {
                    self.assert_word_inventory_rebuilds(false);
                    assert_kept_owners_name_their_elements(
                        (&before.0, &before.1),
                        (&self.inner, &self.owners),
                        None,
                    );
                    if let Some((slot, inserted)) = spliced_range {
                        self.assert_blocks_read_as_their_bytes(slot, inserted);
                    }
                }
                Ok(true)
            }));
        match published {
            Ok(Ok(true)) => Ok(Some(())),
            Ok(Ok(false)) => {
                self.inner.undo_edit(undo);
                Ok(None)
            }
            Ok(Err(error)) => {
                self.inner.undo_edit(undo);
                Err(error)
            }
            Err(panic) => {
                self.inner.undo_edit(undo);
                std::panic::resume_unwind(panic);
            }
        }
    }

    /// Move a direct body block in place (`Document::move_body_block_in_place`)
    /// and publish the removal and reinsertion as one revision. Returns
    /// `Ok(None)` with the document and inventory unchanged when the in-place
    /// route declines or the splice cannot be planned.
    pub(super) fn publish_body_block_move(
        &mut self,
        py: Python<'_>,
        from_slot: usize,
        to_slot: usize,
        operation: &'static str,
    ) -> PyResult<Option<()>> {
        self.ensure_word_authority(py)?;
        if !self.indexes.items.ready() || self.pieces.is_none() || staged_on_request() {
            return Ok(None);
        }
        #[cfg(debug_assertions)]
        let before = (self.inner.clone_for_staging(), self.owners.clone());
        self.inner.hold_edit_undo();
        let held = HeldUndo {
            document: &mut self.inner,
            armed: true,
        };
        let (result, held) = py.detach(move || {
            let result = held.document.move_body_block_in_place(from_slot, to_slot);
            (result, held)
        });
        let moved = match result {
            Ok(Some(oxoffice_docx::MovedBodyBlock::Unchanged)) => {
                let _ = held.take();
                return Ok(Some(()));
            }
            Ok(Some(oxoffice_docx::MovedBodyBlock::Moved(moved))) => moved,
            Ok(None) => return Ok(None),
            Err(error) => {
                drop(held);
                return Err(docx_to_pyerr(py, error));
            }
        };
        let Some(undo) = held.take() else {
            return Ok(Some(()));
        };
        let published =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> PyResult<bool> {
                if !self.reread_inserted_blocks(moved.insert_at, moved.count) {
                    return Ok(false);
                }
                let Some((plan_remove, plan_insert)) = self.plan_body_block_move(moved) else {
                    return Ok(false);
                };
                #[cfg(debug_assertions)]
                self.assert_old_owners_are_the_blocks_closure(&plan_remove);
                let mut retired = plan_remove.retired.clone();
                retired.push(
                    self.snapshot_scope
                        .as_ref()
                        .expect("active Word authority")
                        .clone(),
                );
                let mut births = plan_insert.births.clone();
                let insert_births = births.len();
                births.push(RevisionScope::Text);
                let revision = self
                    .revisions
                    .prepare_scopes(operation, &retired, &births)
                    .map_err(revision_to_pyerr)?;
                let states = (0..births.len())
                    .map(|index| revision.born(index).expect("prepared birth"))
                    .collect::<Vec<_>>();
                self.reserve_blocks_splice(&plan_remove)?;
                self.reserve_blocks_splice(&plan_insert)?;
                debug_fail_block_splice()?;
                self.revisions
                    .commit_scopes(revision)
                    .map_err(revision_to_pyerr)?;
                let (rem_slot, rem_count, _) =
                    self.apply_blocks_splice_without_pieces(plan_remove, &[]);
                self.pieces
                    .as_mut()
                    .expect("active pieces")
                    .remove_block_pieces(rem_slot, rem_count);
                self.apply_blocks_splice(plan_insert, &states[..insert_births]);
                self.snapshot_scope = Some(states.last().expect("snapshot scope was born").clone());
                #[cfg(debug_assertions)]
                {
                    self.assert_word_inventory_rebuilds(false);
                    assert_kept_owners_name_their_elements(
                        (&before.0, &before.1),
                        (&self.inner, &self.owners),
                        None,
                    );
                    self.assert_blocks_read_as_their_bytes(moved.insert_at, moved.count);
                }
                Ok(true)
            }));
        match published {
            Ok(Ok(true)) => Ok(Some(())),
            Ok(Ok(false)) => {
                self.inner.undo_edit(undo);
                Ok(None)
            }
            Ok(Err(error)) => {
                self.inner.undo_edit(undo);
                Err(error)
            }
            Err(panic) => {
                self.inner.undo_edit(undo);
                std::panic::resume_unwind(panic);
            }
        }
    }

    /// Plan the removal and reinsertion halves of a direct body block move
    /// (`moved`) before committing: `self.inner` already holds the post-move
    /// blocks while `self.indexes`, `self.pieces` and `self.owners` still hold
    /// the pre-move state.
    fn plan_body_block_move(
        &self,
        moved: oxoffice_docx::BodyBlockMove,
    ) -> Option<(BlocksSplice, BlocksSplice)> {
        let indexes = &self.indexes;
        let items = &indexes.items;
        let pieces = self.pieces.as_ref()?;
        let blocks = self.inner.body_children();
        if !items.ready()
            || pieces.context.as_ref() != Some(&self.inner.body_item_context())
            || pieces.blocks.len() != blocks.len()
            || moved.removed_slot.checked_add(moved.count)? > pieces.blocks.len()
            || moved.insert_at.checked_add(moved.count)? > blocks.len()
            || moved.dest_slot > pieces.blocks.len()
        {
            return None;
        }
        let story = items.story()?.clone();
        let moved_blocks = &blocks[moved.insert_at..moved.insert_at + moved.count];
        let ends_section = |block: &oxoffice_docx_oxml::BodyContent| match block {
            oxoffice_docx_oxml::BodyContent::Paragraph(paragraph) => paragraph
                .properties
                .as_ref()
                .is_some_and(|properties| properties.sect_pr.is_some()),
            _ => false,
        };
        if moved_blocks.iter().any(ends_section) {
            return None;
        }
        let old_pieces = &pieces.blocks[moved.removed_slot..moved.removed_slot + moved.count];
        let mut old_blocks = Vec::with_capacity(moved.count);
        for (piece, block) in old_pieces.iter().zip(moved_blocks) {
            if !aligned_block(piece, block) {
                return None;
            }
            old_blocks.push((block, piece.owners.as_ref()?));
        }
        let mut new_owners = Vec::with_capacity(moved.count);
        for block in moved_blocks {
            new_owners.push(word_block_owners(&self.inner, block).ok().flatten()?);
        }
        let old = placed_blocks(&story, &old_blocks)?;
        let new = placed_blocks(
            &story,
            &moved_blocks.iter().zip(&new_owners).collect::<Vec<_>>(),
        )?;
        let empty_remove = placed_blocks(&story, &[])?;
        let empty_insert = placed_blocks(&story, &[])?;
        if !items.cells_anchored() && (old.cells != 0 || new.cells != 0)
            || (!old.tables.is_empty() || !new.tables.is_empty())
                && indexes.body_tables.iter().any(Option::is_none)
        {
            return None;
        }
        let first_remove = self.first_item_of_slot(moved.removed_slot, moved.count, &old)?;
        let (paragraphs_r, tables_r, cells_r) = items.before(first_remove);
        let bases_remove = BlockBases {
            first: first_remove,
            slot: moved.removed_slot,
            cells: cells_r,
            paragraphs: paragraphs_r,
            tables: tables_r,
            links: items.links_before(first_remove),
        };
        let mut old_keys = Vec::with_capacity(old.addresses.len());
        for address in &old.addresses {
            old_keys.push(indexes.find(&self.owners, &bases_remove.address(address).location)?);
        }
        let paragraph_remove = if moved.insert_at < moved.removed_slot {
            self.inner
                .paragraph_count_before_content(moved.removed_slot + moved.count)
                .checked_sub(old.paragraphs.len())?
        } else {
            self.inner
                .paragraph_count_before_content(moved.removed_slot)
        };
        if indexes
            .body_paragraphs
            .as_ref()
            .is_some_and(|routes| paragraph_remove + old.paragraphs.len() > routes.len())
            || tables_r + old.tables.len() > indexes.body_tables.len()
            || tables_r + old.tables.len() > indexes.cell_paragraphs.len()
        {
            return None;
        }
        let mut retired = Vec::new();
        retired.try_reserve(old_keys.len() * 3).ok()?;
        for key in &old_keys {
            retired.extend(self.owners[*key].scope_states().cloned());
        }
        let dest_first = self.first_item_of_slot(moved.dest_slot, 0, &empty_insert)?;
        let (dest_p, dest_t, dest_c) = items.before(dest_first);
        let dest_links = items.links_before(dest_first);
        let bases_insert = if moved.dest_slot < moved.removed_slot {
            BlockBases {
                first: dest_first,
                slot: moved.insert_at,
                cells: dest_c,
                paragraphs: dest_p,
                tables: dest_t,
                links: dest_links,
            }
        } else {
            let end_remove = first_remove + old.items;
            let (end_p, end_t, end_c) = items.before(end_remove);
            let end_links = items.links_before(end_remove);
            BlockBases {
                first: dest_first.checked_sub(old.items)?,
                slot: moved.insert_at,
                cells: dest_c.checked_sub(end_c - cells_r)?,
                paragraphs: dest_p.checked_sub(end_p - paragraphs_r)?,
                tables: dest_t.checked_sub(end_t - tables_r)?,
                links: dest_links.checked_sub(end_links - bases_remove.links)?,
            }
        };
        let paragraph_insert = self.inner.paragraph_count_before_content(moved.insert_at);
        let born: Vec<WordOwnerAddress> = new
            .addresses
            .iter()
            .map(|address| bases_insert.address(address))
            .collect();
        let mut births = Vec::new();
        births.try_reserve(born.len() * 3).ok()?;
        for address in &born {
            births.extend_from_slice(address.location.scopes());
        }
        let plan_remove = BlocksSplice {
            slot: moved.removed_slot,
            removed: moved.count,
            inserted: 0,
            bases: bases_remove,
            old,
            new: empty_remove,
            old_keys,
            born: Vec::new(),
            paragraph: paragraph_remove,
            pieces: Vec::new(),
            kept: Vec::new(),
            edited: None,
            retired,
            births: Vec::new(),
        };
        let plan_insert = BlocksSplice {
            slot: moved.insert_at,
            removed: 0,
            inserted: moved.count,
            bases: bases_insert,
            old: empty_insert,
            new,
            old_keys: Vec::new(),
            born,
            paragraph: paragraph_insert,
            pieces: new_owners,
            kept: Vec::new(),
            edited: None,
            retired: Vec::new(),
            births,
        };
        Some((plan_remove, plan_insert))
    }
}
