//! Writing a story again with the selected changes resolved.

use super::*;

impl<'a> XmlTree<'a> {
    pub(super) fn render(
        &self,
        index: usize,
        state: &mut RenderState<'_>,
        convert_deleted_text: bool,
    ) -> Result<Vec<u8>> {
        self.render_with_namespaces(
            index,
            state,
            convert_deleted_text,
            &self.elements[index]
                .parent
                .map(|parent| self.source_scope(parent))
                .unwrap_or_default(),
        )
    }

    pub(super) fn render_with_namespaces(
        &self,
        index: usize,
        state: &mut RenderState<'_>,
        convert_deleted_text: bool,
        destination: &[(String, String)],
    ) -> Result<Vec<u8>> {
        let element = &self.elements[index];
        // The range marks of a move the resolution settles go with it (F2),
        // and those of a comment whose references it removes (W9).
        if state.move_marks.contains(&index)
            || element.word
                && matches!(
                    element.local.as_str(),
                    "commentRangeStart" | "commentRangeEnd"
                )
                && self
                    .element_id(index)
                    .is_some_and(|id| state.going_comments.contains(&id))
        {
            return Ok(Vec::new());
        }
        let semantic = self.semantic_element(index);
        if semantic && state.retiring_simple_fields.contains(&index) {
            self.validate_selected_descendants(index, state)?;
            return Ok(Vec::new());
        }
        // A block content control whose every owner the resolution removes
        // goes whole, as a table whose every row it removes does: a control
        // added or removed whole holds only marked paragraphs and tables. So
        // does one whose paragraphs a merge from before it took.
        if semantic && self.control_owners_all_go(index, state) {
            return self.render_removed_control(index, state);
        }
        if let Some(metadata) = &element.revision
            && semantic
            && self.selects(index, metadata, state)
        {
            // A grid change that goes with its table's change is not one of
            // the changes the caller selected; the parts of a move are.
            if state.chosen(index, metadata) {
                state.resolved.insert(index);
            }
            return self.render_selected_revision(index, metadata.kind, state, destination);
        }
        // A row whose every cell the resolution removes goes whole.
        if semantic && element.word && element.local == "tr" && self.cells_all_remove(index, state)
        {
            self.validate_selected_descendants(index, state)?;
            return Ok(Vec::new());
        }

        if semantic && matches!(state.resolution, Resolution::Reject) {
            let changes = self.selected_property_changes(index, state)?;
            // A grid change that records no old grid keeps the grid.
            let changes = match element.local.as_str() {
                "tblGrid" => changes
                    .into_iter()
                    .filter(|(_, prior)| prior.is_some())
                    .collect(),
                _ => changes,
            };
            if let Some((_, prior)) = changes.first().copied() {
                for (selected, _) in &changes {
                    if self.elements[*selected]
                        .revision
                        .as_ref()
                        .is_some_and(|metadata| state.chosen(*selected, metadata))
                    {
                        state.resolved.insert(*selected);
                    }
                    self.validate_selected_descendants(*selected, state)?;
                }

                if !state.discarded
                    && state.leaf_elements.iter().any(|leaf| {
                        self.elements[*leaf].start >= element.start
                            && self.elements[*leaf].end <= element.end
                    })
                {
                    return Err(Error::Other(
                        "comparison leaf transport does not admit property replacement".into(),
                    ));
                }
                return self.render_rejected_property_owner(
                    index,
                    prior,
                    &changes,
                    state,
                    destination,
                );
            }
        }

        let markers = if semantic {
            self.selected_owner_markers(index, state)
        } else {
            Vec::new()
        };
        if markers.iter().any(|marker| {
            let kind = self.elements[*marker]
                .revision
                .as_ref()
                .expect("selected marker is a revision")
                .kind;
            removes_content(state.resolution, kind)
        }) {
            if element.local == "numPr" {
                return self.render_rejected_numbering_owner(index, &markers, state, destination);
            }
            self.validate_selected_descendants(index, state)?;
            return Ok(Vec::new());
        }

        self.render_ordinary(index, state, convert_deleted_text, destination)
    }

    fn render_selected_revision(
        &self,
        index: usize,
        kind: RevisionKind,
        state: &mut RenderState<'_>,
        destination: &[(String, String)],
    ) -> Result<Vec<u8>> {
        if is_property_change(kind) {
            let prior = self.prior_property(index, kind)?;
            // A grid change that records no old grid goes both ways.
            if matches!(state.resolution, Resolution::Accept)
                || kind == RevisionKind::TableGridChange && prior.is_none()
            {
                return Ok(Vec::new());
            }

            return match prior {
                Some(prior) => self.render_with_namespaces(prior, state, false, destination),
                None => Ok(self.empty_prior_xml(self.elements[index].parent.unwrap_or(index))),
            };
        }

        if self.is_contextual_marker(index) {
            return Ok(Vec::new());
        }

        if keeps_content(state.resolution, kind) {
            self.render_inner_with_namespaces(
                index,
                state,
                matches!(state.resolution, Resolution::Reject)
                    && matches!(kind, RevisionKind::Deletion | RevisionKind::MoveFrom),
                destination,
            )
        } else {
            self.validate_selected_descendants(index, state)?;
            let whole = self.comments_going_whole(index, state, &[]);
            let mut kept = Vec::new();
            for &child in &self.elements[index].children {
                let node = &self.elements[child];
                if state
                    .custody_pairs
                    .iter()
                    .any(|pair| pair.start <= node.start && node.end <= pair.end)
                {
                    kept.extend(self.render_with_namespaces(child, state, false, destination)?);
                } else {
                    let mut marks = Vec::new();
                    self.surviving_comment_marks(child, &whole, &mut marks);
                    for mark in marks {
                        kept.extend(self.render_with_namespaces(
                            mark,
                            state,
                            false,
                            destination,
                        )?);
                    }
                }
            }
            for mark in self.surviving_bookmark_marks(index, state) {
                kept.extend(self.render_with_namespaces(mark, state, false, destination)?);
            }
            Ok(kept)
        }
    }

    fn render_ordinary(
        &self,
        index: usize,
        state: &mut RenderState<'_>,
        convert_deleted_text: bool,
        destination: &[(String, String)],
    ) -> Result<Vec<u8>> {
        let leaf_mark = state.leaf_updates.len();
        let element = &self.elements[index];
        let declarations = self.relocation_namespaces(index, destination);
        let current_scope = merged_namespaces(
            &merged_namespaces(destination, &declarations),
            &element.namespace_declarations,
        );
        // Rejected deleted text reads as text again, and a deleted field
        // instruction as an instruction, only in its admitted source role.
        let semantic = self.semantic_element(index);
        let restored_local = match element.local.as_str() {
            "delText" if semantic && convert_deleted_text && element.word => Some("t"),
            "delInstrText" if semantic && convert_deleted_text && element.word => Some("instrText"),
            _ => None,
        };
        if element.empty {
            let raw = &self.source[element.start..element.end];
            let raw =
                inject_namespace_declarations(raw, &element.namespace_declarations, &declarations);
            let output = match restored_local {
                Some(local) => rename_element(&raw, &element.name, local),
                None => raw,
            };
            if !state.discarded
                && let Some(leaf) = state
                    .leaf_elements
                    .iter()
                    .position(|selected| *selected == index)
            {
                state.leaf_ranges[leaf] = Some(0..output.len());
                state.leaf_updates.push(leaf);
            }
            return Ok(output);
        }

        let resolves_paragraph_property_change = semantic
            && element.word
            && element.local == "pPr"
            && !self.selected_property_changes(index, state)?.is_empty();
        let removes_empty_property_shell = semantic
            && element.word
            && matches!(element.local.as_str(), "pPr" | "rPr" | "trPr" | "numPr")
            && (resolves_paragraph_property_change
                || self.subtree_contains_selected_contextual_marker(index, state));
        let inner =
            self.render_inner_with_namespaces(index, state, convert_deleted_text, &current_scope)?;
        if semantic
            && element.word
            && element.local == "tbl"
            && self.owned_rows_all_remove(index, state)
        {
            return Ok(Vec::new());
        }
        if semantic
            && element.word
            && element.local == "hyperlink"
            && inner.iter().all(u8::is_ascii_whitespace)
            && self.owned_content_all_removes(index, state)
        {
            return Ok(Vec::new());
        }
        if removes_empty_property_shell
            && inner.iter().all(u8::is_ascii_whitespace)
            && !self.element_has_attributes(index)?
            && element.namespace_declarations.is_empty()
        {
            return Ok(Vec::new());
        }

        let mut output = Vec::with_capacity(element.end - element.start);
        let open = inject_namespace_declarations(
            &self.source[element.start..element.open_end],
            &element.namespace_declarations,
            &declarations,
        );
        if let Some(local) = restored_local {
            output.extend_from_slice(&rename_element(&open, &element.name, local));
        } else {
            output.extend_from_slice(&open);
        }
        state.shift_leaves(leaf_mark, output.len());
        output.extend_from_slice(&inner);
        let close = &self.source[element.close_start..element.end];
        if let Some(local) = restored_local {
            output.extend_from_slice(&rename_element(close, &element.name, local));
        } else {
            output.extend_from_slice(close);
        }
        if !state.discarded
            && let Some(leaf) = state
                .leaf_elements
                .iter()
                .position(|selected| *selected == index)
        {
            state.leaf_ranges[leaf] = Some(0..output.len());
            state.leaf_updates.push(leaf);
        }
        Ok(output)
    }

    fn render_inner_with_namespaces(
        &self,
        index: usize,
        state: &mut RenderState<'_>,
        convert_deleted_text: bool,
        destination: &[(String, String)],
    ) -> Result<Vec<u8>> {
        let element = &self.elements[index];
        let mut output = Vec::new();
        let mut cursor = element.open_end;
        let mut child_index = 0;
        while child_index < element.children.len() {
            let child = element.children[child_index];
            let child_element = &self.elements[child];
            output.extend_from_slice(&self.source[cursor..child_element.start]);
            if state.absorbed.contains(&child) {
                cursor = child_element.end;
                child_index += 1;
                continue;
            }
            if self.semantic_element(child)
                && child_element.word
                && child_element.local == "p"
                && !state.discarded
                && (self.paragraph_mark_removes(child, state)
                    || self.last_mark_goes_with_move(element, child_index, state))
            {
                let mut paragraphs = vec![child];
                // A table whose every row is removed is crossed, so the
                // paragraphs on either side of it merge. Rendering it resolves
                // its row markers and yields no bytes.
                let mut siblings = vec![child];
                let mut next_index = child_index + 1;
                // A table that stays leaves the paragraphs nothing to merge
                // into, so they go when they keep no content.
                let mut before_table = false;
                // Whether that is a block control that stays: its first
                // paragraph cannot take the merge (not decided yet).
                let mut before_control = false;
                // A control that goes but for its last paragraph, which ends
                // the chain (see `control_last_paragraph_takes_merge`).
                let mut merged_control = None;
                let mut crossed_ends = Vec::new();
                // The range markers crossed after each paragraph of the
                // chain, which the merged paragraph keeps at that join.
                let mut joins = HashMap::<usize, Vec<usize>>::new();
                loop {
                    // The end of the body after a table that stays: as before
                    // a table, the paragraphs go, and the body ends with that
                    // table, as it did before they were inserted or after
                    // they were deleted. After a table this resolution
                    // removes, they go with it, and the body ends with what
                    // came before that table.
                    if element.children[next_index..]
                        .iter()
                        .all(|&next| !self.story_owner(next))
                    {
                        if element.word
                            && element.local == "body"
                            && self.body_end_goes(
                                element,
                                child_index,
                                siblings.iter().any(|sibling| {
                                    matches!(self.elements[*sibling].local.as_str(), "tbl" | "sdt")
                                }),
                                state,
                            )
                        {
                            before_table = true;
                            break;
                        }
                        // The body's last mark going with a move, the chain
                        // all its paragraphs: as after a table, they go when
                        // they keep nothing, and the paragraph before them
                        // ends the body.
                        if self.last_mark_goes_with_move(element, next_index - 1, state)
                            && self.chain_within_move(&paragraphs, state)
                        {
                            before_table = true;
                            break;
                        }
                        // The last mark of a block control merges, as Word
                        // merges it, with the paragraph after the control,
                        // which joins the control, past the end of the next
                        // controls too (see `merge_after_control`). With no
                        // paragraph to merge with (the end of the story, or a
                        // table that stays), the last mark of the chain
                        // stays, untracked, and the chain merges into its
                        // paragraph, whose removed content goes: Word cannot
                        // remove a story's last mark either. Google Docs
                        // writes a deleted last paragraph this way.
                        let last = *paragraphs.last().expect("paragraph chain exists");
                        let crossed = *siblings.last().expect("paragraph chain exists");
                        for paragraph in
                            self.merge_after_control(last, crossed, state, &mut joins)?
                        {
                            paragraphs.push(paragraph);
                            state.absorbed.insert(paragraph);
                        }
                        break;
                    }
                    let next = element.children[next_index];
                    let next_element = &self.elements[next];
                    if self.semantic_element(next)
                        && next_element.word
                        && next_element.local == "tbl"
                    {
                        if !self.owned_rows_all_remove(next, state) {
                            before_table = true;
                            break;
                        }
                        siblings.push(next);
                        next_index += 1;
                        continue;
                    }
                    // A block content control is crossed or stays as a table
                    // is: whole.
                    if self.story_owner(next) && next_element.local == "sdt" {
                        if self.control_owners_all_remove(next, state) {
                            siblings.push(next);
                            next_index += 1;
                            continue;
                        }
                        // A control whose content all goes but its last mark,
                        // the one that ended its story: that last paragraph
                        // takes the merge, and the control goes.
                        if let Some(last) = self.control_last_paragraph_takes_merge(next, state) {
                            siblings.push(next);
                            next_index += 1;
                            paragraphs.push(last);
                            merged_control = Some((next, last));
                            break;
                        }
                        before_table = true;
                        before_control = true;
                        break;
                    }
                    // A range marker between the paragraphs, as Google Docs
                    // writes a heading's bookmark, is crossed: the merged
                    // paragraph keeps it where the two join, as Word does.
                    if next_element.word && range_marker(&next_element.local) {
                        siblings.push(next);
                        joins
                            .entry(*paragraphs.last().expect("paragraph chain exists"))
                            .or_default()
                            .push(next);
                        next_index += 1;
                        continue;
                    }
                    if !self.semantic_element(next)
                        || !next_element.word
                        || next_element.local != "p"
                    {
                        return Err(Error::Other(
                            "paragraph mark removal requires an adjacent paragraph".to_owned(),
                        ));
                    }
                    siblings.push(next);
                    next_index += 1;
                    paragraphs.push(next);
                    // The body's last mark goes on with a move only when
                    // the chain is that move's own: one another change
                    // starts (an inserted paragraph, across a table it
                    // removes too) merges into the last paragraph, which
                    // keeps its mark, as the side that ended there needs.
                    if !self.paragraph_mark_removes(next, state)
                        && !(self.last_mark_goes_with_move(element, next_index - 1, state)
                            && self.chain_within_move(&paragraphs, state))
                    {
                        break;
                    }
                }
                // Paragraphs that keep content before a table that stays, or
                // ending the body after one, have no paragraph to merge
                // with: the last mark of the chain stays, as at the end of
                // a story, and the chain merges into its paragraph.
                if before_table
                    && paragraphs
                        .iter()
                        .any(|paragraph| !self.paragraph_content_all_removes(*paragraph, state))
                {
                    // Before a block control that stays, the text would
                    // have to move into the control's first paragraph,
                    // which is not decided (spec of 2026-11-26).
                    if before_control {
                        return Err(Error::Other(
                            "cannot remove the mark of a paragraph that keeps text before a block content \
                             control: the text would have to move into the control"
                                .to_owned(),
                        ));
                    }
                    before_table = false;
                }
                // A crossed table leaves nothing, so a comparison leaf in it
                // has no place in the output.
                if siblings.iter().any(|sibling| {
                    let sibling = &self.elements[*sibling];
                    matches!(sibling.local.as_str(), "tbl" | "sdt")
                        && state.leaf_elements.iter().any(|leaf| {
                            self.elements[*leaf].start >= sibling.start
                                && self.elements[*leaf].end <= sibling.end
                        })
                }) {
                    return Err(Error::Other(
                        "comparison leaf transport does not admit a crossed table".into(),
                    ));
                }
                // Paragraphs that go and merge into nothing leave their range
                // markers where they were: the starts before what the chain
                // crossed, the ends after it.
                if before_table {
                    let (starts, ends) = self.render_removed_paragraphs(&paragraphs, state)?;
                    output.extend_from_slice(&starts);
                    crossed_ends.extend_from_slice(&ends);
                }
                for pair in siblings.windows(2) {
                    output.extend_from_slice(
                        &self.source[self.elements[pair[0]].end..self.elements[pair[1]].start],
                    );
                    // A crossed table yields no bytes, a crossed control only
                    // the range markers it leaves (see `render_removed_control`).
                    // A crossed control's range starts stay in place and its
                    // ends follow the merged paragraph, which holds the
                    // chain's own markers: no range ends before it starts.
                    if self.elements[pair[1]].local == "sdt" {
                        let merged = merged_control
                            .filter(|(control, _)| *control == pair[1])
                            .map(|(_, last)| last);
                        let (starts, ends) = self.render_control_markers(pair[1], merged, state)?;
                        output.extend_from_slice(&starts);
                        crossed_ends.extend_from_slice(&ends);
                    } else if self.elements[pair[1]].local == "tbl" {
                        self.render(pair[1], state, false)?;
                    } else if before_table && range_marker(&self.elements[pair[1]].local) {
                        // The paragraphs go and nothing merges: the marker
                        // stays in place.
                        output.extend_from_slice(&self.render(pair[1], state, false)?);
                    }
                }
                if !before_table {
                    let leaf_mark = state.leaf_updates.len();
                    let merged =
                        self.render_merged_paragraphs(&paragraphs, &joins, state, destination)?;
                    state.shift_leaves(leaf_mark, output.len());
                    output.extend_from_slice(&merged);
                }
                output.extend_from_slice(&crossed_ends);
                cursor = self.elements[*siblings.last().expect("paragraph chain exists")].end;
                child_index = next_index;
                continue;
            }
            let leaf_mark = state.leaf_updates.len();
            let rendered =
                self.render_with_namespaces(child, state, convert_deleted_text, destination)?;
            state.shift_leaves(leaf_mark, output.len());
            output.extend_from_slice(&rendered);
            cursor = child_element.end;
            child_index += 1;
        }
        output.extend_from_slice(&self.source[cursor..element.close_start]);
        Ok(output)
    }

    fn selected_property_changes(
        &self,
        index: usize,
        state: &RenderState<'_>,
    ) -> Result<Vec<(usize, Option<usize>)>> {
        let element = &self.elements[index];
        let expected = match element.local.as_str() {
            "rPr" => RevisionKind::RunPropertyChange,
            "pPr" => RevisionKind::ParagraphPropertyChange,
            "tblPr" => RevisionKind::TablePropertyChange,
            "sectPr" => RevisionKind::SectionPropertyChange,
            "trPr" => RevisionKind::RowPropertyChange,
            "tcPr" => RevisionKind::CellPropertyChange,
            "tblPrEx" => RevisionKind::TablePropertyExceptionChange,
            "tblGrid" => RevisionKind::TableGridChange,
            _ => return Ok(Vec::new()),
        };
        element
            .children
            .iter()
            .filter_map(|child| {
                let metadata = self.elements[*child].revision.as_ref()?;
                (metadata.kind == expected && self.selects(*child, metadata, state))
                    .then_some(*child)
            })
            .map(|change| {
                self.prior_property(change, expected)
                    .map(|prior| (change, prior))
            })
            .collect()
    }

    fn render_rejected_property_owner(
        &self,
        owner: usize,
        prior: Option<usize>,
        selected: &[(usize, Option<usize>)],
        state: &mut RenderState<'_>,
        destination: &[(String, String)],
    ) -> Result<Vec<u8>> {
        let mut prior_xml = match prior {
            Some(prior) => self.render_with_namespaces(prior, state, false, destination)?,
            None => self.empty_prior_xml(owner),
        };
        let prior_scope = rendered_namespace_scope(&prior_xml, destination, None)?;
        if let Some(prior) = prior
            && let Some(markers) =
                self.legacy_mark_markers(owner, prior, state, &prior_xml, destination)?
            && !markers.is_empty()
        {
            prior_xml = insert_first_children(&prior_xml, "rPr", &markers, destination)?;
        }
        let selected = selected
            .iter()
            .map(|(change, _)| *change)
            .collect::<HashSet<_>>();
        let prior_children = prior.map_or(&[][..], |prior| &self.elements[prior].children);
        let retained = self.render_retained_owner_children(
            owner,
            Some(prior_children),
            &selected,
            state,
            &prior_scope,
        )?;
        // A prior value has the owner's name, so the owner speaks for an
        // empty one.
        let prior_element = &self.elements[prior.unwrap_or(owner)];
        let bare_prior = match prior {
            Some(prior) => {
                !self.element_has_attributes(prior)?
                    && (prior_element.empty
                        || self.source[prior_element.open_end..prior_element.close_start]
                            .iter()
                            .all(u8::is_ascii_whitespace))
            }
            None => true,
        };
        if prior_element.word
            && matches!(
                prior_element.local.as_str(),
                "pPr" | "tblPr" | "trPr" | "tcPr"
            )
            && retained.is_empty()
            && bare_prior
        {
            return Ok(Vec::new());
        }
        if prior_element.word && prior_element.local == "rPr" && !retained.is_empty() {
            let tree = XmlTree::parse_in_scope(&prior_xml, &prior_scope.iter().cloned().collect())?;
            // Retained markers precede any still-unselected prior rPrChange.
            if let Ok(change) = tree.direct_word_child(tree.root, "rPrChange") {
                let at = tree.elements[change].start;
                let mut output = prior_xml[..at].to_vec();
                output.extend_from_slice(&retained);
                output.extend_from_slice(&prior_xml[at..]);
                return Ok(output);
            }
        }
        // The references a section keeps come first, as the schema orders them.
        if prior_element.word && prior_element.local == "sectPr" && !retained.is_empty() {
            return prepend_children_to_element(&prior_xml, &retained);
        }
        append_children_to_element(&prior_xml, &retained)
    }

    fn element_has_attributes(&self, index: usize) -> Result<bool> {
        let element = &self.elements[index];
        let mut reader = Reader::from_reader(&self.source[element.start..element.open_end]);
        let mut buffer = Vec::new();
        match reader.read_event_into(&mut buffer).map_err(xml_error)? {
            Event::Start(start) | Event::Empty(start) => Ok(start.attributes().next().is_some()),
            _ => Err(Error::Other(
                "property owner XML has no start element".to_owned(),
            )),
        }
    }

    fn render_rejected_numbering_owner(
        &self,
        owner: usize,
        selected: &[usize],
        state: &mut RenderState<'_>,
        destination: &[(String, String)],
    ) -> Result<Vec<u8>> {
        let selected = selected.iter().copied().collect::<HashSet<_>>();
        for marker in &selected {
            state.resolved.insert(*marker);
            self.validate_selected_descendants(*marker, state)?;
        }
        let element = &self.elements[owner];
        let declarations = self.relocation_namespaces(owner, destination);
        let current_scope = merged_namespaces(
            &merged_namespaces(destination, &declarations),
            &element.namespace_declarations,
        );
        let retained =
            self.render_retained_owner_children(owner, None, &selected, state, &current_scope)?;
        if retained.is_empty() {
            return Ok(Vec::new());
        }
        let mut output = inject_namespace_declarations(
            &self.source[element.start..element.open_end],
            &element.namespace_declarations,
            &declarations,
        );
        output.extend_from_slice(&retained);
        output.extend_from_slice(&self.source[element.close_start..element.end]);
        Ok(output)
    }

    /// Render the children of a property owner that its rejected prior value
    /// does not replace.
    ///
    /// A `w:pPrChange` holds only the prior base paragraph properties, so the
    /// paragraph mark `w:rPr` and the `w:sectPr` stay and resolve their own
    /// revisions. Older rdocx redlines put the prior mark formatting in the
    /// prior properties, and that `w:rPr` replaces the current one, see
    /// [`Self::legacy_mark_markers`]. `prior` holds the children of the prior
    /// value, empty for a change that holds none.
    fn render_retained_owner_children(
        &self,
        owner: usize,
        prior: Option<&[usize]>,
        selected: &HashSet<usize>,
        state: &mut RenderState<'_>,
        destination: &[(String, String)],
    ) -> Result<Vec<u8>> {
        let element = &self.elements[owner];
        // A complete prior rPr replaces run or paragraph-mark formatting,
        // including opaque children. Independently scoped revision markers
        // remain current children and resolve through the normal selection.
        let replaces_run_properties = prior.is_some() && element.word && element.local == "rPr";
        let mut output = Vec::new();
        for child in &element.children {
            let child_element = &self.elements[*child];
            if replaces_run_properties
                && child_element.revision.is_none()
                && !retained_revision_local(&element.local, &child_element.local)
            {
                continue;
            }
            if let Some(prior) = prior
                && element.word
                && element.local == "pPr"
                && child_element.word
                && matches!(child_element.local.as_str(), "rPr" | "sectPr")
            {
                let replaced = child_element.local == "rPr"
                    && prior.iter().any(|replacement| {
                        self.elements[*replacement].word
                            && self.elements[*replacement].local == "rPr"
                    });
                if !replaced {
                    output.extend_from_slice(&self.render_with_namespaces(
                        *child,
                        state,
                        false,
                        destination,
                    )?);
                }
                continue;
            }
            if !selected.contains(child)
                && (child_element.revision.is_some()
                    || !child_element.word
                    || retained_revision_local(&element.local, &child_element.local)
                    || self.subtree_contains_revision(*child))
            {
                output.extend_from_slice(&self.render_with_namespaces(
                    *child,
                    state,
                    false,
                    destination,
                )?);
            }
        }
        Ok(output)
    }

    fn prior_property(&self, change: usize, kind: RevisionKind) -> Result<Option<usize>> {
        let Some(expected) = property_owner_local(kind) else {
            return Err(Error::Other(
                "selected revision is not a property change".to_owned(),
            ));
        };
        let element = &self.elements[change];
        // LibreOffice writes a change with no prior value where Word writes
        // an empty one; both mean the owner had no properties before.
        if element.children.is_empty()
            && (element.empty
                || self.source[element.open_end..element.close_start]
                    .iter()
                    .all(u8::is_ascii_whitespace))
        {
            return Ok(None);
        }
        let children = &element.children;
        if children.len() != 1 {
            return Err(Error::Other(format!(
                "selected property revision requires exactly one prior w:{expected} value"
            )));
        }
        children
            .first()
            .copied()
            .filter(|prior| self.elements[*prior].word && self.elements[*prior].local == expected)
            .map(Some)
            .ok_or_else(|| {
                Error::Other(format!(
                    "selected property revision requires a prior w:{expected} value"
                ))
            })
    }

    /// The empty prior value of a property owner whose change holds none,
    /// as Word writes it: the owner's name with no attribute or child.
    fn empty_prior_xml(&self, owner: usize) -> Vec<u8> {
        format!("<{}/>", self.elements[owner].name).into_bytes()
    }
}
