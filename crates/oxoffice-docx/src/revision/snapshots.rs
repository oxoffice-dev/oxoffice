//! What a story reads as before and after a resolution, compared by the checks.

use super::*;

impl<'a> XmlTree<'a> {
    // Physical roots come from the same admitted story inventory as discovery.
    // Fold ordinary modeled ancestry once. Only a positively admitted child
    // story may restart that ancestry across a drawing's opaque envelope.
    pub(crate) fn admitted_story_elements(&self, root_kind: crate::StoryKind) -> Result<Vec<bool>> {
        let roots = crate::document::scan_story_owners_with_special(self.source, root_kind, true)?
            .into_iter()
            .map(|owner| (owner.full.start, owner.full.end))
            .collect::<HashSet<_>>();
        let mut admitted = Vec::with_capacity(self.elements.len());
        for element in &self.elements {
            let actual_root = roots.contains(&(element.start, element.end));
            let parent_admitted = element.parent.is_some_and(|parent| admitted[parent]);
            // Each copy of a box an admitted run holds (an alternate
            // content's fallback beside its choice) is the same story.
            let box_copy = element.word
                && element.local == "txbxContent"
                && std::iter::successors(element.parent, |&parent| self.elements[parent].parent)
                    .find(|&ancestor| {
                        self.elements[ancestor].word && self.elements[ancestor].local == "r"
                    })
                    .is_some_and(|run| admitted[run]);
            admitted.push(
                element.word && element.modeled && (actual_root || parent_admitted || box_copy),
            );
        }
        Ok(admitted)
    }

    // This removes metadata only. It neither promotes invalid/special note
    // owners to normal nor changes the inherited generic textbox parser policy.
    pub(crate) fn qualify_note_revisions(&mut self) -> Result<()> {
        let root = &self.elements[self.root];
        if !root.word || root.local != "footnotes" {
            return Ok(());
        }
        let admitted = self.admitted_story_elements(crate::StoryKind::Footnote)?;
        for (element, admitted) in self.elements.iter_mut().zip(&admitted) {
            if !admitted {
                element.revision = None;
            }
        }
        self.note_admission = Some(admitted);
        Ok(())
    }

    // The revision parser models structural containers, while scalar run
    // content remains raw. Only recognized scalar leaves of an admitted run
    // share its semantic authority. Opaque ancestors do not transmit it.
    pub(super) fn semantic_element(&self, index: usize) -> bool {
        self.note_admission.as_ref().is_none_or(|admitted| {
            let element = &self.elements[index];
            admitted[index]
                || element.word
                    && element.children.is_empty()
                    && matches!(
                        element.local.as_str(),
                        "t" | "delText" | "instrText" | "delInstrText"
                    )
                    && element.parent.is_some_and(|parent| {
                        admitted[parent]
                            && self.elements[parent].word
                            && self.elements[parent].local == "r"
                    })
        })
    }

    /// Build source context once for the whole snapshot batch. Persistent
    /// scalar field heads share prefixes without copying stacks or source text.
    pub(super) fn snapshot_facts(&self) -> SnapshotFacts {
        let (stories, ends) = self.paragraph_source_domains();
        let mut facts = SnapshotFacts {
            nodes: Vec::with_capacity(self.elements.len()),
            fields: Vec::new(),
        };
        for (index, element) in self.elements.iter().enumerate() {
            let parent = element.parent.map(|parent| facts.nodes[parent]);
            let story = stories[index].unwrap_or(index);
            let mut node = SnapshotNode {
                story,
                domain: parent.map_or(story, |parent| parent.domain),
                domain_end: parent.map_or(element.end, |parent| parent.domain_end),
                canonical_w: parent.is_some_and(|parent| parent.canonical_w),
                control_parent: element.parent.and_then(|parent| {
                    if matches!(self.elements[parent].local.as_str(), "sdt" | "sdtContent") {
                        facts.nodes[parent].control_parent
                    } else {
                        Some(parent)
                    }
                }),
                admitted: false,
                wrappers: true,
                hidden: parent.is_some_and(|parent| parent.hidden),
                row_removed: element.word
                    && element.local == "tr"
                    && self.snapshot_row_removed(index),
                seed: None,
            };
            for (prefix, uri) in &element.namespace_declarations {
                if prefix == "w" {
                    node.canonical_w = uri == WORD_NS;
                }
            }
            if element.word && element.local == "p" {
                node.domain = story;
                node.domain_end = ends.get(&story).copied().unwrap_or(element.end);
            } else if element.word
                && matches!(
                    element.local.as_str(),
                    "fldSimple" | "hyperlink" | "sdtContent"
                )
            {
                node.domain = index;
                node.domain_end = element.end;
            }
            node.hidden |= node.row_removed
                || element.revision.as_ref().is_some_and(|metadata| {
                    matches!(
                        metadata.kind,
                        RevisionKind::Deletion | RevisionKind::MoveFrom
                    )
                });
            // Story roots may independently model textbox contents. An outer
            // owner's traversal still cannot cross the opaque drawing path.
            if element.word
                && element.modeled
                && matches!(
                    element.local.as_str(),
                    "body" | "hdr" | "ftr" | "comment" | "footnote" | "endnote" | "txbxContent"
                )
            {
                node.admitted = true;
            } else if let Some(parent) = element.parent
                && facts.nodes[parent].admitted
                && let Some(wrappers) = self.snapshot_child(parent, index, &facts, node.canonical_w)
            {
                node.admitted = true;
                node.wrappers = wrappers;
            }
            facts.nodes.push(node);
        }
        let mut heads = HashMap::<usize, Option<usize>>::new();
        let mut undo = Vec::<(usize, Option<usize>)>::new();
        let mut branches = Vec::<(usize, usize)>::new();
        for (index, element) in self.elements.iter().enumerate() {
            while branches
                .last()
                .is_some_and(|(end, _)| *end <= element.start)
            {
                let (_, checkpoint) = branches.pop().expect("branch exists");
                while undo.len() > checkpoint {
                    let (story, previous) = undo.pop().expect("undo exists");
                    heads.insert(story, previous);
                }
            }
            let node = facts.nodes[index];
            if !node.admitted {
                continue;
            }
            let mut head = heads.get(&node.story).copied().flatten();
            while let Some(active) = head {
                if facts.fields[active].end > element.start {
                    break;
                }
                head = facts.fields[active].previous;
            }
            let previous = heads.get(&node.story).copied().flatten();
            if head != previous {
                if !branches.is_empty() {
                    undo.push((node.story, previous));
                }
                heads.insert(node.story, head);
            }
            facts.nodes[index].seed = head;
            if element.revision.as_ref().is_some_and(|metadata| {
                matches!(
                    metadata.kind,
                    RevisionKind::Deletion | RevisionKind::MoveFrom
                )
            }) {
                branches.push((element.end, undo.len()));
            }
            if let Some(marker) = element.snapshot_field_marker.as_deref() {
                let next = snapshot_field_transition_from(
                    head.map(|index| facts.fields[index]),
                    head,
                    node,
                    marker,
                );
                let next = match next {
                    SnapshotFieldTransition::Keep => head,
                    SnapshotFieldTransition::Pop(previous) => previous,
                    SnapshotFieldTransition::Push(field) => {
                        let index = facts.fields.len();
                        facts.fields.push(field);
                        Some(index)
                    }
                };
                if next != head {
                    if !branches.is_empty() {
                        undo.push((node.story, head));
                    }
                    heads.insert(node.story, next);
                }
            }
        }
        facts
    }

    /// The same concrete child grammar drives context and owner projection.
    fn snapshot_child(
        &self,
        parent: usize,
        child: usize,
        facts: &SnapshotFacts,
        canonical_w: bool,
    ) -> Option<bool> {
        let element = &self.elements[parent];
        let next = &self.elements[child];
        if !next.word {
            return None;
        }
        let local = next.local.as_str();
        let wrappers = facts.nodes[parent].wrappers;
        let role = if element.local == "sdtContent" {
            facts.nodes[parent]
                .control_parent
                .map(|index| self.elements[index].local.as_str())
                .unwrap_or("")
        } else {
            element.local.as_str()
        };
        if element.local == "sdtContent"
            && matches!(
                role,
                "p" | "hyperlink"
                    | "ins"
                    | "del"
                    | "moveFrom"
                    | "moveTo"
                    | "smartTag"
                    | "customXml"
                    | "fldSimple"
            )
        {
            return matches!(local, "r" | "sdt" | "ins" | "del" | "moveFrom" | "moveTo")
                .then_some(false);
        }
        let admitted = match role {
            "tbl" => matches!(local, "tr" | "sdt"),
            "tr" => matches!(local, "tc" | "sdt"),
            "body" | "hdr" | "ftr" | "comment" | "footnote" | "endnote" | "txbxContent" | "tc" => {
                matches!(local, "p" | "tbl" | "sdt")
            }
            "sdt" => local == "sdtContent",
            "p" | "smartTag" | "customXml" | "fldSimple" => {
                matches!(
                    local,
                    "r" | "hyperlink" | "sdt" | "ins" | "del" | "moveFrom" | "moveTo"
                ) || wrappers
                    && canonical_w
                    && !next.empty
                    && matches!(local, "smartTag" | "customXml" | "fldSimple")
            }
            "hyperlink" | "ins" | "del" | "moveFrom" | "moveTo" => matches!(
                local,
                "r" | "hyperlink" | "sdt" | "ins" | "del" | "moveFrom" | "moveTo"
            ),
            // A phonetic guide in its run, as Word writes it: its base text
            // is the run's, its phonetic line (`w:rt`) is not.
            "r" => matches!(
                local,
                "t" | "delText" | "tab" | "br" | "cr" | "fldChar" | "ruby"
            ),
            "ruby" => local == "rubyBase",
            "rubyBase" => local == "r",
            _ => false,
        };
        admitted.then_some(if matches!(local, "p" | "tc" | "tbl") {
            true
        } else {
            wrappers
                && !matches!(
                    local,
                    "sdt" | "sdtContent" | "hyperlink" | "ins" | "del" | "moveFrom" | "moveTo"
                )
        })
    }

    pub(super) fn snapshot_text(&self, revision: usize, facts: &SnapshotFacts) -> Result<String> {
        let kind = self.elements[revision]
            .revision
            .as_ref()
            .expect("revision index")
            .kind;
        let current = matches!(
            kind,
            RevisionKind::RunPropertyChange
                | RevisionKind::ParagraphPropertyChange
                | RevisionKind::TablePropertyChange
        );
        if !matches!(
            kind,
            RevisionKind::Insertion
                | RevisionKind::Deletion
                | RevisionKind::MoveFrom
                | RevisionKind::MoveTo
                | RevisionKind::RunPropertyChange
                | RevisionKind::ParagraphPropertyChange
                | RevisionKind::TablePropertyChange
        ) {
            return Ok(String::new());
        }
        let owner = if current {
            let expected = match kind {
                RevisionKind::RunPropertyChange => ("rPr", "r"),
                RevisionKind::ParagraphPropertyChange => ("pPr", "p"),
                RevisionKind::TablePropertyChange => ("tblPr", "tbl"),
                _ => unreachable!("property kind"),
            };
            let Some(properties) = self.elements[revision].parent else {
                return Ok(String::new());
            };
            let Some(owner) = self.elements[properties].parent else {
                return Ok(String::new());
            };
            if !self.elements[properties].word
                || self.elements[properties].local != expected.0
                || !self.elements[owner].word
                || self.elements[owner].local != expected.1
            {
                return Ok(String::new());
            }
            owner
        } else {
            revision
        };
        if !facts.nodes[owner].admitted || current && facts.nodes[owner].hidden {
            return Ok(String::new());
        }
        let table = self.elements[owner].local == "tbl";
        let mut output = String::new();
        let mut pending = vec![(owner, false, 0usize)];
        let mut heads = HashMap::<usize, Option<usize>>::new();
        let mut local_fields = Vec::<SnapshotField>::new();
        let base = facts.fields.len();
        while let Some((index, exiting, table_depth)) = pending.pop() {
            let element = &self.elements[index];
            let node = facts.nodes[index];
            if exiting {
                if table && element.local == "p" {
                    output.push('\t');
                } else if table && element.local == "tr" && table_depth == 1 {
                    output.push('\n');
                }
                continue;
            }
            if current
                && (node.row_removed
                    || index != owner
                        && element.revision.as_ref().is_some_and(|metadata| {
                            matches!(
                                metadata.kind,
                                RevisionKind::Deletion | RevisionKind::MoveFrom
                            )
                        }))
            {
                continue;
            }
            let head = heads.entry(node.story).or_insert(node.seed);
            while let Some(active) = *head {
                let field = if active < base {
                    facts.fields[active]
                } else {
                    local_fields[active - base]
                };
                if field.end > element.start {
                    break;
                }
                *head = field.previous;
            }
            if let Some(marker) = element.snapshot_field_marker.as_deref() {
                let current = head.map(|active| {
                    if active < base {
                        facts.fields[active]
                    } else {
                        local_fields[active - base]
                    }
                });
                let transition = snapshot_field_transition_from(current, *head, node, marker);
                match transition {
                    SnapshotFieldTransition::Keep => {}
                    SnapshotFieldTransition::Pop(previous) => *head = previous,
                    SnapshotFieldTransition::Push(field) => {
                        *head = Some(base + local_fields.len());
                        local_fields.push(field);
                    }
                }
                continue;
            }
            if matches!(
                element.local.as_str(),
                "t" | "delText" | "tab" | "ptab" | "noBreakHyphen" | "br" | "cr"
            ) {
                let visible = head.is_none_or(|active| {
                    (if active < base {
                        facts.fields[active]
                    } else {
                        local_fields[active - base]
                    })
                    .instructions
                        == 0
                });
                if visible {
                    match element.local.as_str() {
                        "tab" | "ptab" => output.push('\t'),
                        "noBreakHyphen" => output.push('-'),
                        "br" | "cr" => output.push('\n'),
                        _ => output.push_str(&element.snapshot_scalar),
                    }
                }
                continue;
            }
            let depth = table_depth + usize::from(element.local == "tbl");
            pending.push((index, true, depth));
            for child in element.children.iter().rev().copied() {
                if self
                    .snapshot_child(index, child, facts, facts.nodes[child].canonical_w)
                    .is_some()
                {
                    pending.push((child, false, depth));
                }
            }
        }
        Ok(output)
    }

    fn snapshot_row_removed(&self, row: usize) -> bool {
        self.elements[row]
            .children
            .iter()
            .copied()
            .filter(|child| self.elements[*child].word && self.elements[*child].local == "trPr")
            .any(|properties| {
                self.elements[properties].children.iter().any(|child| {
                    self.elements[*child]
                        .revision
                        .as_ref()
                        .is_some_and(|metadata| {
                            matches!(
                                metadata.kind,
                                RevisionKind::Deletion | RevisionKind::MoveFrom
                            )
                        })
                })
            })
    }

    /// Exactly the shells left outside run revisions by paragraph publication.
    /// Every other child, including an SDT or opaque drawing, stays atomic.
    pub(super) fn paragraph_publication_frames(&self, body: usize) -> Vec<bool> {
        let mut frames = vec![false; self.elements.len()];
        for (index, element) in self.elements.iter().enumerate() {
            frames[index] = element.modeled
                && element.word
                && match element.local.as_str() {
                    "p" => element.parent == Some(body),
                    "fldSimple" | "hyperlink" => {
                        element.parent.is_some_and(|parent| frames[parent])
                    }
                    _ => false,
                };
        }
        frames
    }

    /// Consecutive paragraphs share a structural domain. A nested paragraph,
    /// including an independently modeled textbox, starts its own domain.
    pub(super) fn paragraph_source_domains(&self) -> (Vec<Option<usize>>, HashMap<usize, usize>) {
        let count = self.elements.len();
        let mut stories = vec![None; count];
        let mut next_domain = count;
        let mut domain_ends = HashMap::new();
        for parent in &self.elements {
            let mut domain = None;
            for child in &parent.children {
                let element = &self.elements[*child];
                if element.modeled && element.word && element.local == "p" {
                    let current = *domain.get_or_insert_with(|| {
                        next_domain += 1;
                        next_domain
                    });
                    stories[*child] = Some(current);
                    domain_ends.insert(current, element.end);
                } else {
                    domain = None;
                }
            }
        }
        for (index, element) in self.elements.iter().enumerate() {
            if stories[index].is_none() {
                stories[index] = element.parent.and_then(|parent| stories[parent]);
            }
        }
        (stories, domain_ends)
    }
}
