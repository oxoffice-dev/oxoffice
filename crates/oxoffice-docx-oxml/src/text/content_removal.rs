//! Removing one accepted run, raw children, revisions and comment marks.

use super::*;

#[allow(non_snake_case)]
impl CT_P {
    /// Remove one accepted-view run.
    ///
    /// The comment, bookmark and permission markers and the other preserved
    /// children around the run stay where they are. A run inside a
    /// hyperlink, an inline content control or a tracked insertion is removed
    /// inside it. A hyperlink or a tracked insertion left with nothing in it
    /// goes too, while a content control stays with its properties, as Word
    /// keeps an emptied control to show its placeholder. A run holding a
    /// comment, footnote or endnote reference, part of a complex field whose
    /// other parts are in other runs, or part of a tracked move destination
    /// is refused, since the note, the field or the move would lose its
    /// balance. On
    /// error the paragraph is unchanged.
    #[doc(hidden)]
    pub fn remove_accepted_run(&mut self, path: &AcceptedRunPath) -> Result<()> {
        let stale = || OxmlError::InvalidValue("accepted run path is stale".to_owned());
        let run = self.accepted_run(path).ok_or_else(stale)?;
        if let Some(id) = run.content.iter().find_map(|content| match content {
            RunContent::CommentReference { id, .. } => Some(*id),
            _ => None,
        }) {
            return Err(OxmlError::InvalidValue(format!(
                "it holds the reference of comment {id}, which removing the comment removes"
            )));
        }
        if let Some((kind, id)) = run.content.iter().find_map(|content| match content {
            RunContent::FootnoteRef { id, .. } => Some(("footnote", *id)),
            RunContent::EndnoteRef { id, .. } => Some(("endnote", *id)),
            _ => None,
        }) {
            return Err(OxmlError::InvalidValue(format!(
                "it holds the reference of {kind} {id}, which would be left without one"
            )));
        }
        if run
            .extra_xml
            .iter()
            .any(|raw| raw_is_complex_field_part(raw))
        {
            return Err(OxmlError::InvalidValue(
                "it holds part of a complex field whose other parts are in other runs".to_owned(),
            ));
        }
        let mut paragraph = self.clone();
        if !paragraph.remove_accepted_run_segments(path.segments())? {
            return Err(stale());
        }
        // Accepted run indexes after the run moved down by one.
        let _ = paragraph.refresh_bookmark_projection();
        *self = paragraph;
        Ok(())
    }

    /// Remove the accepted-view run at `path`, and a tracked insertion left
    /// with nothing in it. Returns false for a stale path.
    pub(crate) fn remove_accepted_run_segments(
        &mut self,
        path: &[AcceptedRunPathSegment],
    ) -> Result<bool> {
        let Some((first, rest)) = path.split_first() else {
            return Ok(false);
        };
        match *first {
            AcceptedRunPathSegment::Run(index) if rest.is_empty() => {
                if index >= self.runs.len() {
                    return Ok(false);
                }
                let mut removed = vec![false; self.runs.len()];
                removed[index] = true;
                self.remove_runs(&removed)?;
                Ok(true)
            }
            AcceptedRunPathSegment::ContentControl(index) => {
                let Some((_, _, _, control)) = self.content_controls.get_mut(index) else {
                    return Ok(false);
                };
                control.remove_accepted_run_segments(rest)
            }
            AcceptedRunPathSegment::Revision(index) => {
                let Some((_, _, revision)) = self.revisions.get_mut(index) else {
                    return Ok(false);
                };
                match revision.remove_accepted_run_segments(rest)? {
                    None => Ok(false),
                    Some(emptied) => {
                        if emptied {
                            self.remove_revision(index);
                        }
                        Ok(true)
                    }
                }
            }
            AcceptedRunPathSegment::Run(_) => Ok(false),
        }
    }

    /// Whether the paragraph has no child at all, attributes aside.
    pub(crate) fn has_no_children(&self) -> bool {
        self.runs.is_empty()
            && self.hyperlinks.is_empty()
            && self.comment_ranges.is_empty()
            && self.bookmark_markers.is_empty()
            && self.content_controls.is_empty()
            && self.revisions.is_empty()
            && self.equations.is_empty()
            && self.rubies.is_empty()
            && self
                .extra_xml
                .iter()
                .all(|(position, raw)| Self::raw_is_root_attributes(*position, raw))
    }

    /// Remove the preserved children at these indices of
    /// [`Self::extra_xml`], with the revision written in place of one, and
    /// move every projection that counts the children before them. Returns
    /// how many went.
    #[doc(hidden)]
    pub fn remove_raw_children(&mut self, positions: &[usize]) -> usize {
        let mut positions = positions.to_vec();
        positions.sort_unstable();
        positions.dedup();
        let mut removed = 0;
        for position in positions.into_iter().rev() {
            let Some((boundary, _)) = self.extra_xml.get(position) else {
                continue;
            };
            let boundary = *boundary;
            let slot = self.extra_xml[..position]
                .iter()
                .filter(|(at, _)| *at == boundary)
                .count();
            match self.revisions.iter().position(|(at, other, _)| {
                *at == boundary && *other == slot && hyperlink_revision_index(*other).is_none()
            }) {
                Some(index) => self.remove_revision(index),
                None => self.remove_boundary_raw(boundary, slot),
            }
            removed += 1;
        }
        if removed > 0 {
            // A bookmark the removed children held goes from the projection.
            let _ = self.refresh_bookmark_projection();
        }
        removed
    }

    /// Remove the tracked insertions, deletions and moves inside the
    /// paragraph's hyperlinks, with everything they hold, and a hyperlink left
    /// with nothing in it, then the paragraph mark's own insertion, deletion
    /// or move: the mark stays, untracked. Those among the paragraph's own
    /// children go with [`Self::remove_raw_children`]. The changes of
    /// properties stay. Returns how many went.
    #[doc(hidden)]
    pub fn remove_content_revisions(&mut self) -> usize {
        let mut removed = 0;
        for index in (0..self.revisions.len()).rev() {
            if self.revisions[index].2.kind().changes_content() {
                self.remove_revision(index);
                removed += 1;
            }
        }
        if let Some(mark) = self
            .properties
            .as_mut()
            .and_then(|properties| properties.rpr.as_mut())
        {
            let before = mark.revision_markers.len();
            mark.revision_markers
                .retain(|marker| !marker.kind().changes_content());
            removed += before - mark.revision_markers.len();
            for index in (0..mark.revision_xml.len()).rev() {
                if crate::revision::raw_changes_content(&mark.revision_xml[index]) {
                    if mark.revision_xml_positions.len() == mark.revision_xml.len() {
                        mark.revision_xml_positions.remove(index);
                    }
                    mark.revision_xml.remove(index);
                    removed += 1;
                }
            }
        }
        if removed > 0 {
            let _ = self.refresh_bookmark_projection();
        }
        removed
    }

    /// Remove the revision wrapper at `index` with the placeholder that holds
    /// its place among the paragraph children, or its place inside a
    /// hyperlink, and the hyperlink when nothing else is left in it.
    fn remove_revision(&mut self, index: usize) {
        let (boundary, slot, _) = self.revisions.remove(index);
        let Some(hyperlink_index) = hyperlink_revision_index(slot) else {
            self.remove_boundary_raw(boundary, slot);
            return;
        };
        // The children of a hyperlink count the revisions written before them.
        let position = self.revisions[..index]
            .iter()
            .filter(|(at, other, _)| *at == boundary && *other == slot)
            .count();
        let Some(hyperlink) = self.hyperlinks.get_mut(hyperlink_index) else {
            return;
        };
        let relative = boundary.saturating_sub(hyperlink.run_start);
        for (at, revisions_before, _) in &mut hyperlink.extra_xml {
            if *at == relative && *revisions_before > position {
                *revisions_before -= 1;
            }
        }
        let emptied = hyperlink.run_start == hyperlink.run_end
            && hyperlink.extra_xml.is_empty()
            && !self.revisions.iter().any(|(_, other, _)| *other == slot);
        if !emptied {
            return;
        }
        let hyperlink = self.hyperlinks.remove(hyperlink_index);
        for (_, other, _) in &mut self.revisions {
            if let Some(later) = hyperlink_revision_index(*other)
                && later > hyperlink_index
            {
                *other = hyperlink_revision_slot(later - 1);
            }
        }
        if let Some(raw_before) = hyperlink.preserved_raw_before {
            self.remove_boundary_raw(hyperlink.run_start, raw_before);
        }
    }

    /// Remove the preserved child at `slot` among those at run `boundary`,
    /// and move every projection that counts the children before it. The
    /// children on both sides of it then share one slot, where those that
    /// came before it stay first.
    fn remove_boundary_raw(&mut self, boundary: usize, slot: usize) {
        let Some(position) = self
            .extra_xml
            .iter()
            .enumerate()
            .filter(|(_, (at, _))| *at == boundary)
            .nth(slot)
            .map(|(position, _)| position)
        else {
            return;
        };
        self.extra_xml.remove(position);
        self.comment_ranges
            .sort_by_key(|marker| (marker.run_index(), marker.raw_before()));
        let merged_markers = self
            .comment_ranges
            .iter()
            .filter(|marker| marker.run_index() == boundary && marker.raw_before() == slot)
            .count();
        let shift = |before: &mut usize| {
            if *before > slot {
                *before -= 1;
            }
        };
        for marker in &mut self.comment_ranges {
            match marker {
                CommentRangeMarker::Start {
                    run_index,
                    raw_before,
                    ..
                }
                | CommentRangeMarker::End {
                    run_index,
                    raw_before,
                    ..
                } if *run_index == boundary => shift(raw_before),
                _ => {}
            }
        }
        for (at, raw_before, markers_before, _) in &mut self.content_controls {
            if *at == boundary {
                if *raw_before == slot + 1 {
                    *markers_before += merged_markers;
                }
                shift(raw_before);
            }
        }
        for marker in &mut self.bookmark_markers {
            if marker.run_index == boundary {
                shift(&mut marker.raw_before);
            }
        }
        for (at, other, _) in &mut self.revisions {
            if *at == boundary && hyperlink_revision_index(*other).is_none() {
                shift(other);
            }
        }
        for (at, other, _) in &mut self.equations {
            if *at == boundary {
                shift(other);
            }
        }
        for hyperlink in &mut self.hyperlinks {
            if hyperlink.run_start == boundary
                && let Some(raw_before) = hyperlink.preserved_raw_before.as_mut()
            {
                shift(raw_before);
            }
        }
    }

    /// Remove selected comment anchors and remap every collapsed run boundary.
    ///
    /// The whole removal is staged. If the run removal refuses its source
    /// reservation, the paragraph keeps its prior state instead of losing its
    /// markers and references with nothing installed in their place.
    #[doc(hidden)]
    pub fn remove_comment_anchors(&mut self, ids: &[i32]) {
        let mut candidate = self.clone();
        if candidate.remove_comment_anchors_core(ids).is_err() {
            return;
        }
        *self = candidate;
    }

    fn remove_comment_anchors_core(&mut self, ids: &[i32]) -> Result<()> {
        for (run_index, raw_before, markers_before, _) in &mut self.content_controls {
            let preceding_removed =
                self.comment_ranges
                    .iter()
                    .filter(|marker| {
                        marker.run_index() == *run_index && marker.raw_before() == *raw_before
                    })
                    .take(*markers_before)
                    .filter(|marker| match marker {
                        CommentRangeMarker::Start { id, .. }
                        | CommentRangeMarker::End { id, .. } => ids.contains(id),
                    })
                    .count();
            *markers_before = markers_before.saturating_sub(preceding_removed);
        }
        self.comment_ranges.retain(|marker| match marker {
            CommentRangeMarker::Start { id, .. } | CommentRangeMarker::End { id, .. } => {
                !ids.contains(id)
            }
        });

        let mut removed = Vec::with_capacity(self.runs.len());
        for run in &mut self.runs {
            let removed_reference = run.remove_comment_references(ids);
            removed.push(
                removed_reference
                    && run.content.is_empty()
                    && run.extra_xml.is_empty()
                    && run.alt_drawings.is_empty(),
            );
        }
        if removed.iter().all(|remove| !remove) {
            return Ok(());
        }
        self.remove_runs(&removed)
    }
}
