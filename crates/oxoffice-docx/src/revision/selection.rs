//! Which changes a resolution selects, and what it removes whole.

use super::*;

/// A named move's parts, range marks, and the paragraphs whose mark one of
/// its ranges holds, with that range's kind.
type MoveGroup = (Vec<usize>, Vec<usize>, Vec<(usize, RevisionKind)>);

impl<'a> XmlTree<'a> {
    /// Read a selected custody attribute in this tree's actual ancestor scope.
    /// The named moves `scope` selects, as Word links a move's two sides by
    /// the `w:name` of their range starts: the `w:moveFrom` and `w:moveTo`
    /// wrappers and marks between each range start and its end (by id), and
    /// the range marks. A move any part of which `scope` selects (one of its
    /// ids, its author, its date, or every change) is selected whole (F2).
    pub(super) fn selected_moves(&self, scope: &RevisionScope<'_>) -> Result<SelectedMoves> {
        let mut starts: Vec<(usize, Option<String>, Option<String>)> = Vec::new();
        let mut ends: HashMap<String, usize> = HashMap::new();
        for (index, element) in self.elements.iter().enumerate() {
            if !element.word {
                continue;
            }
            match element.local.as_str() {
                "moveFromRangeStart" | "moveToRangeStart" => starts.push((
                    index,
                    self.word_attribute(index, "id")?,
                    self.word_attribute(index, "name")?,
                )),
                "moveFromRangeEnd" | "moveToRangeEnd" => {
                    if let Some(id) = self.word_attribute(index, "id")? {
                        ends.insert(
                            format!("{}:{id}", &element.local[..element.local.len() - 3]),
                            index,
                        );
                    }
                }
                _ => {}
            }
        }
        // A range mark as a change of its own: its id, author and date. An
        // id a revision wrapper or mark also carries names that change.
        let revision_ids = self
            .elements
            .iter()
            .filter_map(|element| element.revision.as_ref().map(|metadata| metadata.id))
            .collect::<HashSet<_>>();
        let mark_id = |index: usize| -> Result<Option<i32>> {
            Ok(self
                .word_attribute(index, "id")?
                .and_then(|id| id.trim().parse().ok())
                .filter(|id| !revision_ids.contains(id)))
        };
        let mark_matches = |index: usize| -> Result<bool> {
            Ok(match scope {
                RevisionScope::All => true,
                RevisionScope::Id(id) => mark_id(index)? == Some(*id),
                RevisionScope::Ids(ids) => mark_id(index)?.is_some_and(|id| ids.contains(&id)),
                RevisionScope::Author(author) => {
                    self.word_attribute(index, "author")?.as_deref() == Some(author)
                }
                RevisionScope::DateRange { start, end } => self
                    .word_attribute(index, "date")?
                    .and_then(|value| Instant::parse(&value).ok())
                    .is_some_and(|instant| *start <= instant && instant <= *end),
            })
        };
        let mut groups: HashMap<String, MoveGroup> = HashMap::new();
        for (start, id, name) in starts {
            let local = &self.elements[start].local;
            let end = id
                .as_ref()
                .and_then(|id| ends.get(&format!("{}:{id}", &local[..local.len() - 5])))
                .copied();
            // An unnamed range stands alone.
            let key = name.unwrap_or_else(|| format!("\u{0}{start}"));
            let (parts, marks, held) = groups.entry(key).or_default();
            marks.push(start);
            let Some(end) = end else {
                continue;
            };
            marks.push(end);
            let (wrapper, kind) = if local.starts_with("moveFrom") {
                ("moveFrom", RevisionKind::MoveFrom)
            } else {
                ("moveTo", RevisionKind::MoveTo)
            };
            // The wrappers inside the range, and the marks of the paragraphs
            // whose end it holds: a mark stands at its paragraph's end, so the
            // first paragraph's, before the range start, is a part too, and
            // the mark of a paragraph the range ends inside is not.
            let from = self.elements[start]
                .parent
                .filter(|&parent| self.elements[parent].word && self.elements[parent].local == "p")
                .unwrap_or(start);
            let (opens, closes) = (self.elements[start].start, self.elements[end].start);
            parts.extend((from + 1..end).filter(|&at| {
                let element = &self.elements[at];
                if !(element.word && element.local == wrapper && element.revision.is_some()) {
                    return false;
                }
                let at = self
                    .paragraph_of_mark(at)
                    .map_or(element.start, |paragraph| self.elements[paragraph].end);
                opens < at && at <= closes
            }));
            // The paragraphs whose end, their mark, the range holds, its
            // first one's included.
            held.extend(
                (from..end)
                    .filter(|&at| {
                        let element = &self.elements[at];
                        element.word
                            && element.local == "p"
                            && opens < element.end
                            && element.end <= closes
                    })
                    .map(|paragraph| (paragraph, kind)),
            );
        }
        let mut selected_moves = SelectedMoves::default();
        for (group, (group_parts, group_marks, group_held)) in groups.into_values().enumerate() {
            let mut selected = group_parts.iter().any(|&part| {
                self.elements[part]
                    .revision
                    .as_ref()
                    .is_some_and(|metadata| scope.matches(metadata))
            });
            for &mark in &group_marks {
                selected = selected || mark_matches(mark)?;
            }
            if selected {
                selected_moves.parts.extend(group_parts);
                selected_moves.marks.extend(group_marks);
                // Only a selected move's held paragraphs: an unselected one
                // stays tracked. Defensive, as a held paragraph keeping
                // content is left alone anyway; it matters only for an empty
                // held last paragraph, which no move compare writes holds.
                selected_moves.held_ends.extend(
                    group_held
                        .into_iter()
                        .map(|(paragraph, kind)| (paragraph, (kind, group))),
                );
            }
        }
        Ok(selected_moves)
    }

    /// Whether the element at `index` lies in a revision wrapper whose content
    /// this resolution removes.
    pub(super) fn removed_by_resolution(&self, index: usize, state: &RenderState<'_>) -> bool {
        let mut current = self.elements[index].parent;
        while let Some(ancestor) = current {
            if let Some(metadata) = &self.elements[ancestor].revision
                && self.semantic_element(ancestor)
                && state.chosen(ancestor, metadata)
                && !keeps_content(state.resolution, metadata.kind)
            {
                return true;
            }
            current = self.elements[ancestor].parent;
        }
        false
    }

    pub(super) fn subtree_contains_revision(&self, index: usize) -> bool {
        self.elements[index].children.iter().any(|child| {
            self.elements[*child].revision.is_some() || self.subtree_contains_revision(*child)
        })
    }

    pub(super) fn subtree_contains_selected_contextual_marker(
        &self,
        index: usize,
        state: &RenderState<'_>,
    ) -> bool {
        self.elements[index].children.iter().any(|child| {
            self.elements[*child]
                .revision
                .as_ref()
                .is_some_and(|metadata| {
                    matches!(
                        metadata.kind,
                        RevisionKind::Insertion
                            | RevisionKind::Deletion
                            | RevisionKind::MoveFrom
                            | RevisionKind::MoveTo
                    ) && state.chosen(*child, metadata)
                })
                || self.subtree_contains_selected_contextual_marker(*child, state)
        })
    }

    pub(super) fn owned_rows_all_remove(&self, index: usize, state: &RenderState<'_>) -> bool {
        let mut rows = Vec::new();
        for child in &self.elements[index].children {
            self.collect_owned_rows(*child, &mut rows);
        }
        !rows.is_empty()
            && rows
                .iter()
                .all(|row| self.owner_removes(*row, state) || self.cells_all_remove(*row, state))
    }

    /// Whether the resolution removes owner `index` (a row, a cell) by the
    /// marks of its properties.
    fn owner_removes(&self, index: usize, state: &RenderState<'_>) -> bool {
        self.selected_owner_markers(index, state)
            .iter()
            .any(|marker| {
                let kind = self.elements[*marker]
                    .revision
                    .as_ref()
                    .expect("owner marker is a revision")
                    .kind;
                removes_content(state.resolution, kind)
            })
    }

    /// Whether the resolution removes every cell of row `row`, which then
    /// goes whole rather than stay empty.
    pub(super) fn cells_all_remove(&self, row: usize, state: &RenderState<'_>) -> bool {
        let cells = self.elements[row]
            .children
            .iter()
            .filter(|child| self.elements[**child].word && self.elements[**child].local == "tc")
            .collect::<Vec<_>>();
        !cells.is_empty() && cells.iter().all(|cell| self.owner_removes(**cell, state))
    }

    /// Whether the resolution removes every child of a paragraph but its
    /// properties, proofing marks and range markers: each a revision wrapper
    /// it removes, a simple field it retires, or a hyperlink, field, inline
    /// control or other wrapper whose own content all goes.
    pub(super) fn paragraph_content_all_removes(
        &self,
        index: usize,
        state: &RenderState<'_>,
    ) -> bool {
        self.elements[index].children.iter().all(|&child| {
            let element = &self.elements[child];
            element.word && matches!(element.local.as_str(), "pPr" | "proofErr")
                || element.word && range_marker(&element.local)
                || self.inline_content_removes(child, state)
        })
    }

    pub(super) fn inline_content_removes(&self, index: usize, state: &RenderState<'_>) -> bool {
        let element = &self.elements[index];
        if state.retiring_simple_fields.contains(&index)
            || element.revision.as_ref().is_some_and(|metadata| {
                state.chosen(index, metadata) && removes_content(state.resolution, metadata.kind)
            })
        {
            return true;
        }
        element.word
            && matches!(
                element.local.as_str(),
                "hyperlink" | "fldSimple" | "sdt" | "sdtContent" | "smartTag" | "customXml"
            )
            && element.children.iter().all(|&child| {
                let inner = &self.elements[child];
                inner.word
                    && matches!(
                        inner.local.as_str(),
                        "sdtPr" | "sdtEndPr" | "smartTagPr" | "customXmlPr" | "proofErr"
                    )
                    || inner.word && range_marker(&inner.local)
                    || self.inline_content_removes(child, state)
            })
    }

    /// Whether the resolution removes every child of a hyperlink, each a
    /// revision wrapper, which would leave the hyperlink empty. Word reads a
    /// hyperlink as a field, and an empty one shows nothing.
    pub(super) fn owned_content_all_removes(&self, index: usize, state: &RenderState<'_>) -> bool {
        let children = &self.elements[index].children;
        !children.is_empty()
            && children.iter().all(|child| {
                state.retiring_simple_fields.contains(child)
                    || self.elements[*child]
                        .revision
                        .as_ref()
                        .is_some_and(|metadata| {
                            state.chosen(*child, metadata)
                                && removes_content(state.resolution, metadata.kind)
                        })
            })
    }

    fn collect_owned_rows(&self, index: usize, rows: &mut Vec<usize>) {
        let element = &self.elements[index];
        if element.word && element.local == "tbl" {
            return;
        }
        if element.word && element.local == "tr" {
            rows.push(index);
            return;
        }
        for child in &element.children {
            self.collect_owned_rows(*child, rows);
        }
    }

    /// Whether the resolution selects revision `index`. A table grid change
    /// with no author, as Word and Google Docs write it, goes with its
    /// table's property change, as well as by its id or with every change.
    pub(super) fn selects(
        &self,
        index: usize,
        metadata: &RevisionMetadata,
        state: &RenderState<'_>,
    ) -> bool {
        if state.chosen(index, metadata) {
            return true;
        }
        // Not for the ids a caller names, as comparison names its own: those
        // are exactly the changes it means.
        if metadata.kind != RevisionKind::TableGridChange
            || !metadata.author.is_empty()
            || matches!(state.scope, RevisionScope::Ids(_))
        {
            return false;
        }
        let table = self.elements[index]
            .parent
            .and_then(|grid| self.elements[grid].parent);
        table.is_some_and(|table| {
            self.elements[table]
                .children
                .iter()
                .filter(|child| {
                    self.elements[**child].word && self.elements[**child].local == "tblPr"
                })
                .flat_map(|properties| &self.elements[*properties].children)
                .any(|&change| {
                    self.elements[change]
                        .revision
                        .as_ref()
                        .is_some_and(|metadata| {
                            metadata.kind == RevisionKind::TablePropertyChange
                                && state.chosen(change, metadata)
                        })
                })
        })
    }

    pub(super) fn is_contextual_marker(&self, index: usize) -> bool {
        self.elements[index].parent.is_some_and(|parent| {
            matches!(
                self.elements[parent].local.as_str(),
                "rPr" | "trPr" | "tcPr" | "numPr"
            )
        })
    }

    pub(super) fn validate_selected_descendants(
        &self,
        index: usize,
        state: &mut RenderState<'_>,
    ) -> Result<()> {
        let discarded = std::mem::replace(&mut state.discarded, true);
        let validated = self.elements[index]
            .children
            .iter()
            .try_for_each(|child| self.render(*child, state, false).map(drop));
        state.discarded = discarded;
        validated
    }
}
