//! Removed paragraph marks: paragraphs that go or merge with the next.

use super::*;

impl<'a> XmlTree<'a> {
    pub(super) fn paragraph_mark_removes(&self, index: usize, state: &RenderState<'_>) -> bool {
        self.paragraph_markers(index, state).iter().any(|marker| {
            let kind = self.elements[*marker]
                .revision
                .as_ref()
                .expect("paragraph marker is a revision")
                .kind;
            removes_content(state.resolution, kind)
        })
    }

    fn paragraph_markers(&self, index: usize, state: &RenderState<'_>) -> Vec<usize> {
        let paragraph = &self.elements[index];
        let Some(properties) = paragraph
            .children
            .iter()
            .find(|child| self.elements[**child].word && self.elements[**child].local == "pPr")
        else {
            return Vec::new();
        };
        let Some(run_properties) = self.elements[*properties]
            .children
            .iter()
            .find(|child| self.elements[**child].word && self.elements[**child].local == "rPr")
        else {
            return Vec::new();
        };
        self.elements[*run_properties]
            .children
            .iter()
            .filter_map(|child| {
                let metadata = self.elements[*child].revision.as_ref()?;
                (matches!(
                    metadata.kind,
                    RevisionKind::Insertion
                        | RevisionKind::Deletion
                        | RevisionKind::MoveFrom
                        | RevisionKind::MoveTo
                ) && state.chosen(*child, metadata))
                .then_some(*child)
            })
            .collect()
    }

    /// A paragraph, table or block content control: an owner a story holds,
    /// rather than its section properties or markup around owners.
    pub(super) fn story_owner(&self, index: usize) -> bool {
        let element = &self.elements[index];
        self.semantic_element(index)
            && element.word
            && matches!(element.local.as_str(), "p" | "tbl" | "sdt")
    }

    /// Whether child `position` of `parent` is the body's last paragraph and
    /// its mark goes with a move this resolution removes: a range of the
    /// move holds that mark, and Word removes it with the move's content
    /// (the trailing-moves oracle, "move to 'Bravo¶'"). When the paragraph
    /// keeps nothing, it goes, and the paragraph before ends the body: only
    /// a paragraph (past the tables and controls the resolution removes), as
    /// after a table or block control that stays Word keeps a paragraph to
    /// end the body, and the mark stays.
    pub(super) fn last_mark_goes_with_move(
        &self,
        parent: &XmlElement,
        position: usize,
        state: &RenderState<'_>,
    ) -> bool {
        parent.word
            && parent.local == "body"
            && parent.children[position + 1..]
                .iter()
                .all(|&next| !self.story_owner(next))
            && parent.children[..position]
                .iter()
                .rev()
                .find(|&&before| {
                    self.story_owner(before)
                        && !(self.elements[before].local == "tbl"
                            && self.owned_rows_all_remove(before, state)
                            || self.elements[before].local == "sdt"
                                && self.control_owners_all_remove(before, state))
                })
                .is_some_and(|&before| self.elements[before].local == "p")
            && state
                .move_held_ends
                .get(&parent.children[position])
                .is_some_and(|(kind, _)| removes_content(state.resolution, *kind))
    }

    /// Whether every paragraph of `chain` lies, its mark included, in a
    /// range of the move whose range holds the last one's mark. A chain
    /// that starts at a mark another change removes (an empty paragraph
    /// inserted before the moves) merges into the body's last paragraph,
    /// which keeps its mark: rejecting every change then gives back an
    /// original that ended with an empty paragraph.
    pub(super) fn chain_within_move(&self, chain: &[usize], state: &RenderState<'_>) -> bool {
        let group = chain
            .last()
            .and_then(|last| state.move_held_ends.get(last))
            .map(|(_, group)| *group);
        group.is_some()
            && chain.iter().all(|paragraph| {
                state.move_held_ends.get(paragraph).map(|(_, other)| *other) == group
            })
    }

    /// Whether the paragraphs from child `position` of `parent` to the end
    /// of the body can go: the owner before them, past the tables and block
    /// controls this resolution removes whole, is a table or control it
    /// keeps, or such an owner was crossed, among them (`crossed`) or before
    /// them, so that the body ends with whatever came before it.
    pub(super) fn body_end_goes(
        &self,
        parent: &XmlElement,
        position: usize,
        mut crossed: bool,
        state: &RenderState<'_>,
    ) -> bool {
        for &child in parent.children[..position].iter().rev() {
            if !self.story_owner(child) {
                continue;
            }
            let element = &self.elements[child];
            if element.local == "tbl" && self.owned_rows_all_remove(child, state)
                || element.local == "sdt" && self.control_owners_all_remove(child, state)
            {
                crossed = true;
                continue;
            }
            return matches!(element.local.as_str(), "tbl" | "sdt") || crossed;
        }
        crossed
    }

    /// Resolve paragraphs whose marks are removed next to a table or block
    /// content control that stays, before it or ending the body after it,
    /// or ending the body after one that goes, and which go, into the range
    /// markers they leave at block level where they were (see
    /// `collect_removed_paragraph_markers`): the starts, then the ends.
    pub(super) fn render_removed_paragraphs(
        &self,
        paragraphs: &[usize],
        state: &mut RenderState<'_>,
    ) -> Result<(Vec<u8>, Vec<u8>)> {
        let group = paragraphs
            .iter()
            .map(|paragraph| self.elements[*paragraph].start..self.elements[*paragraph].end)
            .collect::<Vec<_>>();
        let mut markers = Vec::new();
        for paragraph in paragraphs {
            if !self.collect_removed_paragraph_markers(*paragraph, state, &group, &mut markers)? {
                return Err(Error::Other(
                    "a paragraph that goes whole with its mark must keep no content but range markers: a comment \
                     reference or a field it holds needs a paragraph"
                        .to_owned(),
                ));
            }
        }
        self.render_left_markers(markers, state)
    }

    /// Whether the paragraph keeps nothing of its content but its properties,
    /// proofing marks and range markers: every other child is a revision the
    /// resolution removes. Only then does a bookmark with an end inside such
    /// a revision go whole with it (see `bookmark_partner_removed`); a
    /// paragraph that keeps text keeps the bookmark that covers it.
    pub(super) fn paragraph_content_all_removed(
        &self,
        paragraph: usize,
        state: &RenderState<'_>,
    ) -> bool {
        self.elements[paragraph].children.iter().all(|&child| {
            let inner = &self.elements[child];
            if inner.word && matches!(inner.local.as_str(), "pPr" | "proofErr") {
                return true;
            }
            if inner.word && range_marker(&inner.local) {
                return true;
            }
            self.semantic_element(child)
                && inner.revision.as_ref().is_some_and(|metadata| {
                    state.chosen(child, metadata)
                        && removes_content(state.resolution, metadata.kind)
                })
        })
    }

    pub(super) fn render_merged_paragraphs(
        &self,
        paragraphs: &[usize],
        joins: &HashMap<usize, Vec<usize>>,
        state: &mut RenderState<'_>,
        destination: &[(String, String)],
    ) -> Result<Vec<u8>> {
        let current = paragraphs[0];
        let next = *paragraphs.last().expect("paragraph chain exists");
        let current_element = &self.elements[current];
        let next_element = &self.elements[next];
        let declarations = self.relocation_namespaces(current, destination);
        let current_scope = merged_namespaces(
            &merged_namespaces(destination, &declarations),
            &current_element.namespace_declarations,
        );
        let mut output = inject_namespace_declarations(
            &self.source[current_element.start..current_element.open_end],
            &current_element.namespace_declarations,
            &declarations,
        );
        // Comparison leaves keep their place in the merged paragraph. The
        // mark that stays is the last paragraph's: its properties, and a
        // second `w:pPr` a producer wrote after them, stay as written; the
        // properties of the marks that go, go with them.
        for properties in next_element
            .children
            .iter()
            .filter(|child| self.elements[**child].word && self.elements[**child].local == "pPr")
        {
            let leaf_mark = state.leaf_updates.len();
            let rendered =
                self.render_with_namespaces(*properties, state, false, &current_scope)?;
            state.shift_leaves(leaf_mark, output.len());
            output.extend_from_slice(&rendered);
        }
        for paragraph in paragraphs {
            for child in &self.elements[*paragraph].children {
                let child_element = &self.elements[*child];
                if child_element.word && child_element.local == "pPr" {
                    if *paragraph != next {
                        self.validate_selected_descendants(*child, state)?;
                    }
                } else if self.paragraph_content_all_removed(*paragraph, state)
                    && self.bookmark_partner_removed(*paragraph, *child, state)
                {
                    // The bookmark's range goes whole with the removed content.
                } else {
                    let leaf_mark = state.leaf_updates.len();
                    let rendered =
                        self.render_with_namespaces(*child, state, false, &current_scope)?;
                    state.shift_leaves(leaf_mark, output.len());
                    output.extend_from_slice(&rendered);
                }
            }
            for marker in joins.get(paragraph).into_iter().flatten() {
                output.extend_from_slice(&self.render_with_namespaces(
                    *marker,
                    state,
                    false,
                    &current_scope,
                )?);
            }
        }
        output.extend_from_slice(&self.source[current_element.close_start..current_element.end]);
        Ok(output)
    }
}
