//! Comment, bookmark and move marks next to or inside what goes.

use super::*;

impl<'a> XmlTree<'a> {
    /// The comments that go whole with the revision wrapper at `index`,
    /// whose content this resolution removes (see `comment_goes_whole`).
    pub(super) fn comments_going_whole(
        &self,
        index: usize,
        state: &RenderState<'_>,
        group: &[Range<usize>],
    ) -> HashSet<String> {
        let mut ids = HashSet::new();
        let mut pending = self.elements[index].children.clone();
        while let Some(descendant) = pending.pop() {
            let node = &self.elements[descendant];
            if node.word && is_comment_marker(&node.local) {
                ids.extend(self.element_id(descendant));
            }
            pending.extend(node.children.iter().copied());
        }
        ids.retain(|id| self.comment_goes_whole(id, state, group));
        ids
    }

    /// The comment range markers and reference runs that content the
    /// resolution removes keeps, in order: those of the comments that do not
    /// go whole (`whole`). They stay at the place the text collapses to, as
    /// Word keeps a comment on a tracked change it accepts or rejects, and as
    /// LibreOffice writes the end and mark of a comment inside a deletion.
    /// Wrappers in the removed content are searched too.
    pub(super) fn surviving_comment_marks(
        &self,
        index: usize,
        whole: &HashSet<String>,
        kept: &mut Vec<usize>,
    ) {
        let node = &self.elements[index];
        if !node.word {
            return;
        }
        let survives = |id: Option<String>| id.is_none_or(|id| !whole.contains(&id));
        let marker = matches!(node.local.as_str(), "commentRangeStart" | "commentRangeEnd")
            && survives(self.element_id(index));
        // A run holding nothing but run properties and comment references.
        let references = node.local == "r"
            && node.children.iter().any(|&child| {
                self.elements[child].word && self.elements[child].local == "commentReference"
            })
            && node.children.iter().all(|&child| {
                let child = &self.elements[child];
                child.word && matches!(child.local.as_str(), "rPr" | "commentReference")
            });
        if marker
            || references
                && node.children.iter().all(|&child| {
                    self.elements[child].local != "commentReference"
                        || survives(self.element_id(child))
                })
        {
            kept.push(index);
        } else if matches!(
            node.local.as_str(),
            "del"
                | "ins"
                | "moveFrom"
                | "moveTo"
                | "smartTag"
                | "customXml"
                | "sdt"
                | "sdtContent"
                | "hyperlink"
        ) {
            for &child in &node.children {
                self.surviving_comment_marks(child, whole, kept);
            }
        }
    }

    /// Whether comment `id` goes with this resolution: it removes every
    /// reference of the comment, each in a revision wrapper whose content it
    /// removes or in content it removes whole, `group` (the source spans of
    /// the paragraphs and tables that go whole with a block content control
    /// or before a table). Word removes a comment whose reference run a
    /// rejected insertion or an accepted deletion holds, wherever its range
    /// marks stand, and its range marks with it (W9).
    fn comment_goes_whole(
        &self,
        id: &str,
        state: &RenderState<'_>,
        group: &[Range<usize>],
    ) -> bool {
        if group.is_empty() {
            return state.going_comments.contains(id);
        }
        state
            .going_with_groups
            .borrow_mut()
            .entry(group.to_vec())
            .or_insert_with(|| self.going_comments(state, group))
            .contains(id)
    }

    /// The comments whose every reference goes with this resolution or with
    /// `group` (see `comment_goes_whole`).
    pub(super) fn going_comments(
        &self,
        state: &RenderState<'_>,
        group: &[Range<usize>],
    ) -> HashSet<String> {
        let mut going = HashMap::new();
        for (index, node) in self.elements.iter().enumerate() {
            if !(node.word && node.local == "commentReference") {
                continue;
            }
            let Some(id) = self.element_id(index) else {
                continue;
            };
            let goes = self.removed_by_resolution(index, state)
                || group
                    .iter()
                    .any(|span| span.start <= node.start && node.end <= span.end);
            *going.entry(id).or_insert(true) &= goes;
        }
        going
            .into_iter()
            .filter_map(|(id, goes)| goes.then_some(id))
            .collect()
    }

    /// The prior mark `w:rPr` of an older rdocx `w:pPrChange`, and the
    /// paragraph-mark markers of the current mark that the rejection leaves
    /// in place, which go first in the prior mark.
    ///
    /// Those redlines put the prior mark formatting in the prior properties,
    /// where it replaces the current mark formatting. A mark formatting change
    /// left in place has no owner then, so it is refused.
    pub(super) fn legacy_mark_markers(
        &self,
        owner: usize,
        prior: usize,
        state: &mut RenderState<'_>,
        prior_xml: &[u8],
        destination: &[(String, String)],
    ) -> Result<Option<Vec<u8>>> {
        let mark = |properties: usize| {
            self.elements[properties]
                .children
                .iter()
                .copied()
                .find(|child| self.elements[*child].word && self.elements[*child].local == "rPr")
        };
        let owner_element = &self.elements[owner];
        if !owner_element.word || owner_element.local != "pPr" {
            return Ok(None);
        }
        let (Some(current), Some(_)) = (mark(owner), mark(prior)) else {
            return Ok(None);
        };
        let namespaces = rendered_namespace_scope(prior_xml, destination, Some("rPr"))?;
        let mut markers = Vec::new();
        for child in &self.elements[current].children {
            let rendered = self.render_with_namespaces(*child, state, false, &namespaces)?;
            match &self.elements[*child].revision {
                Some(metadata)
                    if matches!(
                        metadata.kind,
                        RevisionKind::Insertion
                            | RevisionKind::Deletion
                            | RevisionKind::MoveFrom
                            | RevisionKind::MoveTo
                    ) =>
                {
                    markers.extend_from_slice(&rendered);
                }
                Some(metadata)
                    if metadata.kind == RevisionKind::RunPropertyChange
                        && !state.chosen(*child, metadata) =>
                {
                    return Err(Error::Other(
                        "rejecting a paragraph property change whose prior properties hold the \
                         mark formatting cannot keep a mark formatting change"
                            .to_owned(),
                    ));
                }
                _ => {}
            }
        }
        Ok(Some(markers))
    }

    /// [`Self::render_removed_control`] for a control whose paragraph
    /// `merged`, if any, a merge takes elsewhere: the range starts it leaves,
    /// then the range ends, so that writing the starts before and the ends
    /// after other content never ends a range before it starts.
    pub(super) fn render_control_markers(
        &self,
        index: usize,
        merged: Option<usize>,
        state: &mut RenderState<'_>,
    ) -> Result<(Vec<u8>, Vec<u8>)> {
        // The owners that go whole with the control, nested controls whole.
        let group = self.elements[index]
            .children
            .iter()
            .filter(|child| {
                self.elements[**child].word && self.elements[**child].local == "sdtContent"
            })
            .flat_map(|content| &self.elements[*content].children)
            .filter(|owner| {
                self.story_owner(**owner)
                    && Some(**owner) != merged
                    && !state.absorbed.contains(*owner)
            })
            .map(|owner| self.elements[*owner].start..self.elements[*owner].end)
            .collect::<Vec<_>>();
        let mut markers = Vec::new();
        self.collect_removed_control_markers(index, merged, state, &group, &mut markers)?;
        self.render_left_markers(markers, state)
    }

    /// Whether `marker`, a bookmark start or end that is a child of the
    /// paragraph `owner`, has its other end inside content of that paragraph
    /// which the resolution removes (a `w:del` holding the `w:bookmarkEnd` of
    /// a heading's bookmark). The bookmark's whole range goes, so the marker
    /// goes with it, not left alone with no other end.
    pub(super) fn bookmark_partner_removed(
        &self,
        owner: usize,
        marker: usize,
        state: &RenderState<'_>,
    ) -> bool {
        let element = &self.elements[marker];
        let partner = match element.local.as_str() {
            "bookmarkStart" => "bookmarkEnd",
            "bookmarkEnd" => "bookmarkStart",
            _ => return false,
        };
        let Some(id) = self.element_id(marker) else {
            return false;
        };
        let holds = |wrapper: usize| {
            let mut pending = self.elements[wrapper].children.clone();
            while let Some(node) = pending.pop() {
                let node_element = &self.elements[node];
                if node_element.word
                    && node_element.local == partner
                    && self.element_id(node).as_deref() == Some(id.as_str())
                {
                    return true;
                }
                pending.extend(node_element.children.iter().copied());
            }
            false
        };
        self.elements[owner].children.iter().any(|&child| {
            let inner = &self.elements[child];
            self.semantic_element(child)
                && inner.revision.as_ref().is_some_and(|metadata| {
                    state.chosen(child, metadata)
                        && removes_content(state.resolution, metadata.kind)
                })
                && holds(child)
        })
    }

    /// The bookmark markers that the revision `index`, whose content the
    /// resolution removes, leaves in a paragraph that keeps other content:
    /// those whose other end is elsewhere in that paragraph, outside the
    /// revision. The range then ends where the removed text collapses to,
    /// not nowhere; one whose two ends are both inside the revision goes
    /// with it, and so does every one in a paragraph that goes whole.
    pub(super) fn surviving_bookmark_marks(
        &self,
        index: usize,
        state: &RenderState<'_>,
    ) -> Vec<usize> {
        let Some(owner) = self.elements[index].parent else {
            return Vec::new();
        };
        if !(self.elements[owner].word && self.elements[owner].local == "p")
            || self.paragraph_content_all_removed(owner, state)
        {
            return Vec::new();
        }
        // A bookmark marker as (is a start, id).
        let key = |node: usize| {
            let element = &self.elements[node];
            if !element.word || !matches!(element.local.as_str(), "bookmarkStart" | "bookmarkEnd") {
                return None;
            }
            self.element_id(node)
                .map(|id| (element.local == "bookmarkStart", id))
        };
        let mut inside = Vec::new();
        let mut pending = self.elements[index].children.clone();
        while let Some(node) = pending.pop() {
            if let Some(found) = key(node) {
                inside.push((node, found));
            }
            pending.extend(self.elements[node].children.iter().copied());
        }
        inside.sort_unstable_by_key(|(node, _)| *node);
        // The markers of the paragraph outside this revision: a partner in
        // another revision the resolution removes leaves its own marker, so
        // the range still spans what stays between them.
        let mut outside = Vec::new();
        let mut pending = self.elements[owner].children.clone();
        while let Some(node) = pending.pop() {
            if node == index {
                continue;
            }
            if let Some(found) = key(node) {
                outside.push(found);
            }
            pending.extend(self.elements[node].children.iter().copied());
        }
        inside
            .iter()
            .filter(|(_, (start, id))| {
                let other = |(s, i): &(bool, String)| s != start && i == id;
                !inside.iter().any(|(_, found)| other(found)) && outside.iter().any(other)
            })
            .map(|(node, _)| *node)
            .collect()
    }

    /// Whether the element at `index` is a comment range marker whose
    /// comment goes whole with `group` (see `comment_goes_whole`).
    fn comment_marker_goes(
        &self,
        index: usize,
        state: &RenderState<'_>,
        group: &[Range<usize>],
    ) -> bool {
        matches!(
            self.elements[index].local.as_str(),
            "commentRangeStart" | "commentRangeEnd"
        ) && self
            .element_id(index)
            .is_some_and(|id| self.comment_goes_whole(&id, state, group))
    }

    /// Render the range markers that content removed whole leaves, split
    /// into starts and ends. A bookmark whose both ends it holds goes with
    /// it, as Word drops a bookmark whose whole range is deleted (a
    /// heading's `_Toc` bookmark, `_GoBack`); every other marker stays, so
    /// that a bookmark, comment or permission range that only starts or
    /// ends in it keeps both ends.
    pub(super) fn render_left_markers(
        &self,
        markers: Vec<usize>,
        state: &mut RenderState<'_>,
    ) -> Result<(Vec<u8>, Vec<u8>)> {
        let bookmark_ids = |local: &str| -> HashSet<String> {
            markers
                .iter()
                .filter(|marker| self.elements[**marker].local == local)
                .filter_map(|marker| self.element_id(*marker))
                .collect()
        };
        let enclosed = bookmark_ids("bookmarkStart")
            .intersection(&bookmark_ids("bookmarkEnd"))
            .cloned()
            .collect::<HashSet<_>>();
        let (mut starts, mut ends) = (Vec::new(), Vec::new());
        for marker in markers {
            let element = &self.elements[marker];
            if matches!(element.local.as_str(), "bookmarkStart" | "bookmarkEnd")
                && self
                    .element_id(marker)
                    .is_some_and(|id| enclosed.contains(&id))
            {
                continue;
            }
            let rendered = self.render(marker, state, false)?;
            if element.local.ends_with("End") {
                ends.extend_from_slice(&rendered);
            } else {
                starts.extend_from_slice(&rendered);
            }
        }
        Ok((starts, ends))
    }

    /// The range markers of a block content control that goes whole, in
    /// order, its paragraphs going whole with the owners in `group` (see
    /// `collect_removed_paragraph_markers`).
    fn collect_removed_control_markers(
        &self,
        index: usize,
        merged: Option<usize>,
        state: &mut RenderState<'_>,
        group: &[Range<usize>],
        markers: &mut Vec<usize>,
    ) -> Result<()> {
        let refusal = || {
            Error::Other(
                "a content control removed whole requires its paragraphs to keep no content"
                    .to_owned(),
            )
        };
        let content = self.elements[index].children.iter().copied().find(|child| {
            self.elements[*child].word && self.elements[*child].local == "sdtContent"
        });
        for &child in content.map_or(&[][..], |content| &self.elements[content].children[..]) {
            let element = &self.elements[child];
            if Some(child) == merged || state.absorbed.contains(&child) {
                continue;
            }
            match element.local.as_str() {
                "p" if element.word => {
                    if !self.collect_removed_paragraph_markers(child, state, group, markers)? {
                        return Err(refusal());
                    }
                }
                "tbl" if element.word => {
                    self.render(child, state, false)?;
                }
                "sdt" if element.word => {
                    self.collect_removed_control_markers(child, None, state, group, markers)?
                }
                local
                    if element.word
                        && range_marker(local)
                        && !self.comment_marker_goes(child, state, group) =>
                {
                    markers.push(child)
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Resolve a paragraph the resolution removes whole, mark and content,
    /// into the range markers it leaves, in order: false when anything else
    /// of it would stay but its properties and proofing marks. An inline
    /// content control, hyperlink, smart tag or custom XML element left with
    /// nothing inside (see `inline_content_removes`) goes with it, as Google
    /// Docs wraps the runs of a suggestion and the start of a comment in
    /// inline controls; so do the comment range markers that content it
    /// removes keeps (see `surviving_comment_marks`). A comment whose every
    /// marker and reference goes with `group`, the content removed whole with
    /// this paragraph, or with the revisions removed in it, goes whole.
    pub(super) fn collect_removed_paragraph_markers(
        &self,
        index: usize,
        state: &mut RenderState<'_>,
        group: &[Range<usize>],
        markers: &mut Vec<usize>,
    ) -> Result<bool> {
        let element = &self.elements[index];
        let mut cursor = element.open_end;
        for &child in &element.children {
            let inner = &self.elements[child];
            if !self.source[cursor..inner.start]
                .iter()
                .all(u8::is_ascii_whitespace)
            {
                return Ok(false);
            }
            cursor = inner.end;
            let removed_revision = self.semantic_element(child)
                && inner.revision.as_ref().is_some_and(|metadata| {
                    state.chosen(child, metadata)
                        && removes_content(state.resolution, metadata.kind)
                });
            if inner.word && inner.local == "proofErr" {
                continue;
            }
            if inner.word
                && matches!(
                    inner.local.as_str(),
                    "pPr" | "sdtPr" | "sdtEndPr" | "smartTagPr" | "customXmlPr"
                )
            {
                self.validate_selected_descendants(child, state)?;
            } else if inner.word && range_marker(&inner.local) {
                if !self.comment_marker_goes(child, state, group)
                    && !self.bookmark_partner_removed(index, child, state)
                {
                    markers.push(child);
                }
            } else if removed_revision {
                if self.render(child, state, false)?.is_empty() {
                    continue;
                }
                // Only comment range markers may stay of it: a reference
                // run or a custody pair needs a paragraph.
                if state
                    .custody_pairs
                    .iter()
                    .any(|pair| pair.start < inner.end && inner.start < pair.end)
                {
                    return Ok(false);
                }
                let whole = self.comments_going_whole(child, state, group);
                let mut marks = Vec::new();
                for &descendant in &inner.children {
                    self.surviving_comment_marks(descendant, &whole, &mut marks);
                }
                if !marks
                    .iter()
                    .all(|mark| range_marker(&self.elements[*mark].local))
                {
                    return Ok(false);
                }
                markers.extend(marks);
            } else if inner.word
                && matches!(
                    inner.local.as_str(),
                    "sdt" | "sdtContent" | "hyperlink" | "smartTag" | "customXml"
                )
                && self.inline_content_removes(child, state)
            {
                if !self.collect_removed_paragraph_markers(child, state, group, markers)? {
                    return Ok(false);
                }
            } else if !self.render(child, state, false)?.is_empty() {
                return Ok(false);
            }
        }
        Ok(element.empty
            || self.source[cursor..element.close_start]
                .iter()
                .all(u8::is_ascii_whitespace))
    }

    pub(super) fn selected_owner_markers(
        &self,
        index: usize,
        state: &RenderState<'_>,
    ) -> Vec<usize> {
        let owner = &self.elements[index];
        let property_local = match owner.local.as_str() {
            "r" => "rPr",
            "tr" => "trPr",
            "tc" => "tcPr",
            "numPr" => "numPr",
            _ => return Vec::new(),
        };
        let property = if owner.local == "numPr" {
            index
        } else {
            let Some(property) = owner.children.iter().find(|child| {
                self.elements[**child].word && self.elements[**child].local == property_local
            }) else {
                return Vec::new();
            };
            *property
        };
        self.elements[property]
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
                        | RevisionKind::CellInsertion
                        | RevisionKind::CellDeletion
                ) && state.chosen(*child, metadata))
                .then_some(*child)
            })
            .collect()
    }
}
