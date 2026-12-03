//! The local route of an edit of one paragraph of a direct body table cell:
//! the paragraph alone is read and published, at the cost of the paragraph.

use super::*;

/// Where a local cell paragraph edit lands: the direct body table at
/// `body_slot` (facade table `table_ordinal`), its cell at `row` and `cell`,
/// and the paragraph owner `paragraph`, paragraph `ordinal` of that cell.
#[derive(Clone, Copy)]
pub(crate) struct LocalCellParagraph {
    pub(crate) body_slot: usize,
    pub(crate) table_ordinal: usize,
    pub(crate) row: usize,
    pub(crate) cell: usize,
    pub(crate) paragraph: usize,
    pub(crate) ordinal: usize,
}

impl PyDocument {
    /// Publish one prepared edit of a paragraph of a direct body cell,
    /// touching only that paragraph's owners and its fact in the table's
    /// piece. `block` is the edited paragraph alone in a frame of its cell,
    /// as `direct_body_table_cell_paragraph_candidate` prepares it, and the
    /// checked reader reads that frame for the paragraph's facts. `false`,
    /// with nothing changed, when the edit is not one this route publishes
    /// alone; the cell route may then take it.
    ///
    /// The owners of the cell and the piece keep the cell story they hold:
    /// its fingerprint, a hash of the cell's bytes, then predates the edit,
    /// as the body story's does. Nothing but the debug checks reads it, and
    /// they set it aside.
    pub(crate) fn publish_local_cell_paragraph(
        &mut self,
        py: Python<'_>,
        target: LocalCellParagraph,
        block: &oxoffice_docx_oxml::BodyContent,
        operation: &'static str,
        publication: Option<&WordPublication>,
    ) -> PyResult<bool> {
        let LocalCellParagraph {
            body_slot,
            table_ordinal,
            row,
            cell,
            paragraph,
            ordinal,
        } = target;
        let oxoffice_docx_oxml::BodyContent::Table(frame) = block else {
            return Ok(false);
        };
        let Some(pieces) = &self.pieces else {
            return Ok(false);
        };
        if pieces.context.as_ref() != Some(&self.inner.body_item_context())
            || pieces.blocks.len() != self.inner.body_children().len()
        {
            return Ok(false);
        }
        let Some(piece) = pieces.blocks.get(body_slot) else {
            return Ok(false);
        };
        // The piece is edited in place after the revision commit.
        if std::sync::Arc::strong_count(piece) != 1 || std::sync::Arc::weak_count(piece) != 0 {
            return Ok(false);
        }
        if !aligned_block(piece, &self.inner.body_children()[body_slot]) {
            return Ok(false);
        }
        let Some(before) = &piece.owners else {
            return Ok(false);
        };
        // The qualification of the cell route: complete membership of the
        // table's cells, no text box and no link.
        if !before.local_table_membership
            || before.body_items != 1
            || !matches!(before.cell_paragraphs, Some((_, true)))
            || before.text_boxes != 0
            || !before.facts.links.is_empty()
        {
            return Ok(false);
        }
        // The cell's story ordinal in the table alone is its position in the
        // complete membership list.
        let Ok(local) = before
            .facts
            .cells
            .binary_search_by_key(&(row, cell), |(_, row, cell, _)| (*row, *cell))
        else {
            return Ok(false);
        };
        let Some(table_location) = self
            .indexes
            .body_tables
            .get(table_ordinal)
            .and_then(Option::as_ref)
            .map(AnchoredRoute::location)
        else {
            return Ok(false);
        };
        let Some(table_index) = self.indexes.find(
            &self.owners,
            &WordOwnerLocation::Table(table_location.clone()),
        ) else {
            return Ok(false);
        };
        if self.owners[table_index].body_slot() != Some(body_slot)
            || table_location.index_path().len() != 1
            || !matches!(&self.owners[table_index].read_facts, WordReadFacts::Table(rows)
                if rows.get(row).and_then(|cells| cells.get(cell)).is_some())
        {
            return Ok(false);
        }
        // The paragraph's cell is that cell of that table, and holds no table.
        let Some(selected) = self.owners[paragraph].parent else {
            return Ok(false);
        };
        if self.owners[selected].parent != Some(table_index)
            || !matches!(&*self.owners[selected].location(),
                WordOwnerLocation::Cell { row: r, cell: c, .. } if *r == row && *c == cell)
            || self
                .indexes
                .tables_by_parent
                .get(&selected)
                .is_some_and(|tables| !tables.is_empty())
        {
            return Ok(false);
        }
        let WordOwnerLocation::Paragraph(location) = self.owners[paragraph].location().into_owned()
        else {
            return Ok(false);
        };
        if location.index_path().len() != 1 {
            return Ok(false);
        }
        let text_edit = match publication {
            None => false,
            Some(WordPublication::ParagraphEdit(edited))
                if same_content_owner(edited, &location) =>
            {
                true
            }
            _ => return Ok(false),
        };
        // The facts of the paragraph, read in its cell's frame: the frame
        // holds this paragraph alone, with no table, text box or link.
        let Some(after) =
            word_block_owners(&self.inner, block).map_err(|error| docx_to_pyerr(py, error))?
        else {
            return Ok(false);
        };
        let Some((frame_routes, true)) = &after.cell_paragraphs else {
            return Ok(false);
        };
        let (Some(routes), Some((_, _, WordReadFacts::Table(frame_rows)))) =
            (frame_routes.get(&(0, 0, 0)), after.facts.items.first())
        else {
            return Ok(false);
        };
        if !after.local_table_membership
            || after.facts.cells.len() != 1
            || after.body_items != 1
            || after.cell_stories != 1
            || after.text_boxes != 0
            || after.tables != 1
            || !after.facts.links.is_empty()
            || frame_rows.as_slice() != [vec![1]]
            || routes.len() != 1
            || after.facts.paragraphs.len() != 1
        {
            return Ok(false);
        }
        let (frame_location, text, runs) = &after.facts.paragraphs[0];
        // The frame's paragraph is the paragraph `ordinal` places in the cell:
        // the paragraphs before it are the only items it lacks.
        if frame_location.story().kind() != oxoffice_docx::StoryKind::TableCell
            || frame_location.item_kind() != oxoffice_docx::StoryItemKind::Paragraph
            || !same_content_owner(&routes[0], frame_location)
            || frame_location.index_path().len() != 1
            || frame_location.index_path()[0].checked_add(ordinal) != Some(location.index_path()[0])
        {
            return Ok(false);
        }
        // The paragraph yields as many story items as before (a text edit that
        // drops a field or a drawing yields fewer), so the paragraphs after it
        // keep their places; the last one has none after it. In the frame, the
        // items before the paragraph are the cell's own (its properties).
        let Some((before_routes, _)) = &before.cell_paragraphs else {
            return Ok(false);
        };
        let Some(cell_routes) = before_routes.get(&(0, row, cell)) else {
            return Ok(false);
        };
        if let Some(next) = cell_routes.get(ordinal + 1)
            && (next.index_path().len() != 1
                || next.index_path()[0].checked_sub(location.index_path()[0])
                    != after
                        .cell_items
                        .and_then(|items| items.checked_sub(frame_location.index_path()[0])))
        {
            return Ok(false);
        }
        // Its fact in the piece, in the numbering of the table alone: the
        // paragraphs of the cell stories are in story order.
        let story_ordinal =
            |location: &oxoffice_docx::ContentLocation| location.story().owner_index();
        let fact = before
            .facts
            .paragraphs
            .partition_point(|(location, _, _)| story_ordinal(location) < local)
            .checked_add(ordinal);
        let Some(fact) = fact.filter(|fact| {
            before
                .facts
                .paragraphs
                .get(*fact)
                .is_some_and(|(piece_location, _, _)| {
                    story_ordinal(piece_location) == local
                        && piece_location.item_kind() == oxoffice_docx::StoryItemKind::Paragraph
                        && piece_location.index_path() == location.index_path()
                })
        }) else {
            return Ok(false);
        };
        // The runs: every old one at its path among the new ones, in order,
        // as the cell route matches them; the others are born.
        let old_runs = self
            .indexes
            .runs_by_parent
            .get(&paragraph)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut buckets = HashMap::<&oxoffice_docx_oxml::text::AcceptedRunPath, Vec<usize>>::new();
        for &index in old_runs {
            let WordOwnerLocation::Run(_, path) = self.owners[index].route_shape() else {
                return Ok(false);
            };
            buckets.entry(path).or_default().push(index);
        }
        let mut cursors = HashMap::<&oxoffice_docx_oxml::text::AcceptedRunPath, usize>::new();
        let mut matched = Vec::with_capacity(runs.len());
        for path in runs {
            let cursor = cursors.entry(path).or_default();
            matched.push(
                buckets
                    .get(path)
                    .and_then(|bucket| bucket.get(*cursor))
                    .copied(),
            );
            *cursor += 1;
        }
        let newborn = matched.iter().filter(|old| old.is_none()).count();
        if matched.len() - newborn != old_runs.len() || !text_edit && newborn != 0 {
            return Ok(false);
        }
        // A text edit retires the paragraph's content and every scope of its
        // runs, keeps its other states and the document epoch, and takes a
        // new snapshot scope.
        let mut retired = Vec::new();
        let mut births = Vec::new();
        let mut newborn_addresses = Vec::with_capacity(newborn);
        if text_edit {
            let Some(content) = &self.owners[paragraph].content else {
                return Ok(false);
            };
            retired.push(content.clone());
            births.push(WordOwnerLocation::Paragraph(location.clone()).scopes()[1]);
            for (path, old) in runs.iter().zip(&matched) {
                let run = WordOwnerLocation::Run(location.clone(), path.clone());
                births.extend_from_slice(run.scopes());
                match old {
                    Some(old) => retired.extend(self.owners[*old].states()),
                    None => newborn_addresses.push(WordOwnerAddress {
                        location: run,
                        parent: Some(paragraph),
                        body_slot: None,
                        projection_ordinal: None,
                        read_facts: WordReadFacts::None,
                    }),
                }
            }
            retired.push(
                self.snapshot_scope
                    .as_ref()
                    .expect("active authority")
                    .clone(),
            );
            births.push(RevisionScope::Text);
        }
        let holds_field = after.holds_field;
        let fail =
            |_| pyo3::exceptions::PyMemoryError::new_err("local cell paragraph allocation failed");
        self.owners.try_reserve(newborn).map_err(fail)?;
        self.indexes
            .by_generation
            .try_reserve(matched.len())
            .map_err(fail)?;
        self.indexes.by_route.try_reserve(newborn).map_err(fail)?;
        self.indexes.runs_by_parent.try_reserve(1).map_err(fail)?;
        let mut run_targets = Vec::new();
        run_targets.try_reserve(matched.len()).map_err(fail)?;
        let revision = if text_edit {
            Some(
                self.revisions
                    .prepare_local_scopes(operation, &retired, &births)
                    .map_err(revision_to_pyerr)?,
            )
        } else {
            None
        };
        #[cfg(debug_assertions)]
        let snapshot = text_edit.then(|| {
            (
                self.inner.clone_for_staging(),
                self.owners.clone(),
                self.owners[paragraph].owner.clone(),
            )
        });
        // The states of the scopes born, in the order of `births`.
        let mut born = revision
            .as_ref()
            .map(|revision| {
                (0..births.len()).map(|index| {
                    revision
                        .born(index)
                        .expect("prepared local cell paragraph scope")
                })
            })
            .into_iter()
            .flatten();
        let mut newborn_states = Vec::new();
        let mut renewed = Vec::new();
        let mut content = None;
        if text_edit {
            content = born.next();
            for old in &matched {
                let owner = born.next().expect("a run owner state");
                let text = born.next().expect("a run text state");
                match old {
                    Some(old) => renewed.push((*old, owner, text)),
                    None => newborn_states.extend([owner, text]),
                }
            }
        }
        let snapshot_scope = born.next();
        let newborn_owners =
            word_owners_with_states(newborn_addresses, &newborn_states, &self.indexes.items);
        let mut route_buckets = HashMap::<u64, Vec<usize>>::new();
        for (offset, owner) in newborn_owners.iter().enumerate() {
            let hash = owner.route_key();
            route_buckets
                .entry(hash)
                .or_insert_with(|| {
                    self.indexes
                        .by_route
                        .get(&hash)
                        .cloned()
                        .unwrap_or_default()
                })
                .push(self.owners.len() + offset);
        }
        let mut next = self.owners.len();
        for old in &matched {
            run_targets.push(old.unwrap_or_else(|| {
                next += 1;
                next - 1
            }));
        }
        let piece_paragraph = frame.rows[0].cells[0].content[0].clone();
        if let Some(revision) = revision {
            self.revisions
                .commit_scopes(revision)
                .map_err(revision_to_pyerr)?;
        }
        // No recoverably fallible operation follows the revision commit.
        self.inner.commit_direct_body_table_cell_paragraph(
            body_slot,
            row,
            cell,
            ordinal,
            (**frame).clone(),
        );
        if let Some(content) = content {
            self.owners[paragraph].content = Some(content);
        }
        self.owners[paragraph].read_facts = WordReadFacts::Paragraph(text.clone());
        for (index, owner, text) in renewed {
            let run = &mut self.owners[index];
            self.indexes.by_generation.remove(&run.owner.generation());
            self.indexes.by_generation.insert(owner.generation(), index);
            run.owner = owner;
            run.content = Some(text);
        }
        for owner in newborn_owners {
            self.indexes
                .by_generation
                .insert(owner.owner.generation(), self.owners.len());
            self.owners.push(owner);
        }
        for (hash, bucket) in route_buckets {
            self.indexes.by_route.insert(hash, bucket);
        }
        if run_targets.is_empty() {
            self.indexes.runs_by_parent.remove(&paragraph);
        } else {
            self.indexes.runs_by_parent.insert(paragraph, run_targets);
        }
        if let Some(snapshot_scope) = snapshot_scope {
            self.snapshot_scope = Some(snapshot_scope);
        }
        let piece = std::sync::Arc::get_mut(
            &mut self.pieces.as_mut().expect("active pieces").blocks[body_slot],
        )
        .expect("a piece checked unique");
        if let oxoffice_docx_oxml::BodyContent::Table(table) =
            std::sync::Arc::make_mut(&mut piece.block)
        {
            table.rows[row].cells[cell].content[ordinal] = piece_paragraph;
        }
        let owners = piece.owners.as_mut().expect("aligned piece owners");
        // The inventory reads the table and body items of a piece, here the
        // table's own item. A full read also lists the paragraphs of the cell
        // stories, which a body splice leaves out. Keep no stale ones.
        owners.facts.items.truncate(1);
        let (_, piece_text, piece_runs) = &mut owners.facts.paragraphs[fact];
        piece_text.clone_from(text);
        piece_runs.clone_from(runs);
        // A field elsewhere in the table may remain. The flag may stay set
        // until the next full read of the table, which a set flag asks for.
        owners.holds_field |= holds_field;
        #[cfg(debug_assertions)]
        self.assert_local_cell_publication(body_slot, table_index, table_ordinal);
        #[cfg(debug_assertions)]
        if let Some((document, owners, edited)) = snapshot {
            self.assert_word_inventory_rebuilds(false);
            let read = |document: &oxoffice_docx::Document| {
                document
                    .element_extent(location.story(), Some(location.index_path()))
                    .expect("an edited cell paragraph reads")
                    .expect("an edited cell paragraph has an extent")
            };
            let shift = BlockShift::of(location.story(), read(&document), read(&self.inner))
                .expect("a local cell paragraph edit changes its paragraph alone");
            assert_kept_owners_name_their_elements(
                (&document, &owners),
                (&self.inner, &self.owners),
                Some((&shift, &edited)),
            );
        }
        Ok(true)
    }
}
