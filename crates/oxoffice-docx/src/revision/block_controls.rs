//! Block content controls around removed paragraphs.

use super::*;

impl<'a> XmlTree<'a> {
    /// The paragraphs that the removed mark of `last`, the last paragraph of
    /// a block content control, merges with: after `crossed`, the last
    /// element its chain crossed in its container, the owners that follow in
    /// the story, down into the plain block controls they are (see
    /// `plain_wrapper_control`) and out of the controls that end, across the
    /// tables the resolution removes whole, up to the first paragraph whose
    /// mark stays. The walk stops before a table that stays, preserved XML
    /// or the end of the story, and the last paragraph it took then keeps
    /// its mark. The range markers between the paragraphs it takes join the
    /// merged paragraph where they were crossed (`joins`). A block control
    /// with properties of its own on the way refuses the merge: its
    /// paragraph would leave it.
    pub(super) fn merge_after_control(
        &self,
        last: usize,
        crossed: usize,
        state: &mut RenderState<'_>,
        joins: &mut HashMap<usize, Vec<usize>>,
    ) -> Result<Vec<usize>> {
        let mut merge = vec![last];
        let mut pending = Vec::new();
        let mut at = crossed;
        while let Some(parent) = self.elements[at].parent {
            let from = self.elements[parent]
                .children
                .iter()
                .position(|child| *child == at)
                .map_or(usize::MAX, |position| position + 1);
            if self.merge_from(parent, from, state, &mut merge, &mut pending, joins)? {
                break;
            }
            // The owners of a block control ran out: go on after the
            // control, never out of the story.
            let container = &self.elements[parent];
            match container.parent {
                Some(control)
                    if container.word
                        && container.local == "sdtContent"
                        && self.story_owner(control) =>
                {
                    at = control
                }
                _ => break,
            }
        }
        Ok(merge.split_off(1))
    }

    /// [`Self::merge_after_control`] over the children of `container` from
    /// `from` on: true when the walk stops.
    fn merge_from(
        &self,
        container: usize,
        from: usize,
        state: &mut RenderState<'_>,
        merge: &mut Vec<usize>,
        pending: &mut Vec<usize>,
        joins: &mut HashMap<usize, Vec<usize>>,
    ) -> Result<bool> {
        let children = &self.elements[container].children;
        for &next in children.get(from..).unwrap_or_default() {
            let element = &self.elements[next];
            if element.word && range_marker(&element.local) {
                pending.push(next);
                continue;
            }
            if !self.story_owner(next) {
                if element.word && matches!(element.local.as_str(), "proofErr" | "sectPr") {
                    continue;
                }
                return Ok(true);
            }
            match element.local.as_str() {
                "p" => {
                    let previous = *merge.last().expect("the merge starts with a paragraph");
                    for marker in pending.drain(..) {
                        joins.entry(previous).or_default().push(marker);
                        state.absorbed.insert(marker);
                    }
                    merge.push(next);
                    if !self.paragraph_mark_removes(next, state) {
                        return Ok(true);
                    }
                }
                "tbl" => {
                    if !self.owned_rows_all_remove(next, state) {
                        return Ok(true);
                    }
                }
                _ => {
                    let content = element.children.iter().copied().find(|child| {
                        self.elements[*child].word && self.elements[*child].local == "sdtContent"
                    });
                    match content {
                        Some(content)
                            if self.block_control_owners(next).is_some()
                                && self.plain_wrapper_control(next) =>
                        {
                            if self.merge_from(content, 0, state, merge, pending, joins)? {
                                return Ok(true);
                            }
                        }
                        _ => {
                            return Err(Error::Other(
                                "cannot remove the last paragraph mark of a block content control: the \
                                 block content control after it has properties of its own (a type, a \
                                 placeholder, a data binding, a building block or a title), and its \
                                 paragraph would have to leave it"
                                    .to_owned(),
                            ));
                        }
                    }
                }
            }
        }
        Ok(false)
    }

    /// Whether a block content control is a plain wrapper, as Google Docs
    /// writes one around a paragraph of a suggestion: its properties hold
    /// nothing but an id, a tag, a lock (which oxoffice keeps and does not
    /// enforce in any edit) and run properties. A merge may take its
    /// paragraphs out of it; a typed, data-bound or titled control, a
    /// building block (a table of contents, a cover page) or one showing a
    /// placeholder keeps them.
    fn plain_wrapper_control(&self, index: usize) -> bool {
        self.elements[index].children.iter().all(|&child| {
            let element = &self.elements[child];
            element.local != "sdtPr"
                || element.children.iter().all(|&property| {
                    let property = &self.elements[property];
                    property.word
                        && matches!(property.local.as_str(), "id" | "tag" | "lock" | "rPr")
                })
        })
    }

    /// The paragraphs, tables and block controls a block content control
    /// holds, in order. `None` for any other element, and for a control
    /// that holds runs, rows, cells or markup between its owners other than
    /// proofing marks and range markers.
    fn block_control_owners(&self, index: usize) -> Option<Vec<usize>> {
        let element = &self.elements[index];
        if !(element.word && element.local == "sdt") {
            return None;
        }
        let content = element.children.iter().copied().find(|child| {
            self.elements[*child].word && self.elements[*child].local == "sdtContent"
        })?;
        let mut owners = Vec::new();
        for &child in &self.elements[content].children {
            let child_element = &self.elements[child];
            if self.story_owner(child) {
                owners.push(child);
            } else if !(child_element.word
                && (child_element.local == "proofErr" || range_marker(&child_element.local)))
            {
                return None;
            }
        }
        Some(owners)
    }

    /// Whether the resolution removes every owner of a block content
    /// control: the mark and the content of each paragraph, every row of
    /// each table, and each nested block control whole. A control whose
    /// last mark goes but whose text stays merges with the paragraph after
    /// it instead (see `merge_after_control`).
    pub(super) fn control_owners_all_remove(&self, index: usize, state: &RenderState<'_>) -> bool {
        self.block_control_owners(index).is_some_and(|owners| {
            !owners.is_empty()
                && owners
                    .iter()
                    .all(|&owner| match self.elements[owner].local.as_str() {
                        "p" => {
                            self.paragraph_mark_removes(owner, state)
                                && self.paragraph_content_all_removes(owner, state)
                        }
                        "tbl" => self.owned_rows_all_remove(owner, state),
                        _ => self.control_owners_all_remove(owner, state),
                    })
        })
    }

    /// Whether every owner of a block content control goes: removed whole
    /// by the resolution (see `control_owners_all_remove`) or taken by a
    /// merge from before the control (see `merge_after_control`), which
    /// leaves it nothing to hold.
    pub(super) fn control_owners_all_go(&self, index: usize, state: &RenderState<'_>) -> bool {
        self.block_control_owners(index).is_some_and(|owners| {
            !owners.is_empty()
                && owners.iter().all(|&owner| {
                    state.absorbed.contains(&owner)
                        || match self.elements[owner].local.as_str() {
                            "p" => {
                                self.paragraph_mark_removes(owner, state)
                                    && self.paragraph_content_all_removes(owner, state)
                            }
                            "tbl" => self.owned_rows_all_remove(owner, state),
                            _ => self.control_owners_all_go(owner, state),
                        }
                })
        })
    }

    /// The last paragraph of a block content control whose every other owner
    /// the resolution removes whole, and whose own content, but not its mark,
    /// goes: a control that ended the story, whose change the paragraph
    /// before it carries. That paragraph's merge takes the last paragraph,
    /// and the control goes.
    pub(super) fn control_last_paragraph_takes_merge(
        &self,
        index: usize,
        state: &RenderState<'_>,
    ) -> Option<usize> {
        let owners = self.block_control_owners(index)?;
        let (&last, others) = owners.split_last()?;
        let siblings = &self.elements[self.elements[index].parent?].children;
        let position = siblings.iter().position(|child| *child == index)?;
        let ends_story = siblings[position + 1..]
            .iter()
            .all(|child| !self.story_owner(*child));
        // Its content goes, which an empty paragraph has none of: an empty
        // control stays, as a table does.
        let holds_content = self.elements[last].children.iter().any(|child| {
            let element = &self.elements[*child];
            !(element.word
                && (matches!(element.local.as_str(), "pPr" | "proofErr")
                    || range_marker(&element.local)))
        });
        (ends_story
            && holds_content
            && self.elements[last].local == "p"
            && !self.paragraph_mark_removes(last, state)
            && self.paragraph_content_all_removes(last, state)
            && others
                .iter()
                .all(|&owner| match self.elements[owner].local.as_str() {
                    "p" => {
                        self.paragraph_mark_removes(owner, state)
                            && self.paragraph_content_all_removes(owner, state)
                    }
                    "tbl" => self.owned_rows_all_remove(owner, state),
                    _ => self.control_owners_all_remove(owner, state),
                }))
        .then_some(last)
    }

    /// Resolve a block content control that goes whole, into the range
    /// markers it leaves at block level where it was (see
    /// `render_left_markers`). Its paragraphs go whole (see
    /// `collect_removed_paragraph_markers`).
    pub(super) fn render_removed_control(
        &self,
        index: usize,
        state: &mut RenderState<'_>,
    ) -> Result<Vec<u8>> {
        let (mut markers, ends) = self.render_control_markers(index, None, state)?;
        markers.extend_from_slice(&ends);
        Ok(markers)
    }
}
