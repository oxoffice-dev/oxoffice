//! Reading, replacing and splitting the accepted runs of a paragraph.

use super::*;

#[allow(non_snake_case)]
impl CT_P {
    /// Resolve one recursive accepted-view run address.
    #[doc(hidden)]
    pub fn accepted_run(&self, path: &AcceptedRunPath) -> Option<&CT_R> {
        self.accepted_run_segments(path.segments())
    }

    pub(crate) fn accepted_run_segments(&self, path: &[AcceptedRunPathSegment]) -> Option<&CT_R> {
        let (first, rest) = path.split_first()?;
        match *first {
            AcceptedRunPathSegment::Run(index) if rest.is_empty() => self.runs.get(index),
            AcceptedRunPathSegment::ContentControl(index) => self
                .content_controls
                .get(index)?
                .3
                .accepted_run_segments(rest),
            AcceptedRunPathSegment::Revision(index) => {
                self.revisions.get(index)?.2.accepted_run_segments(rest)
            }
            AcceptedRunPathSegment::Run(_) => None,
        }
    }

    pub(crate) fn accepted_run_segments_mut(
        &mut self,
        path: &[AcceptedRunPathSegment],
    ) -> Option<&mut CT_R> {
        let (first, rest) = path.split_first()?;
        match *first {
            AcceptedRunPathSegment::Run(index) if rest.is_empty() => self.runs.get_mut(index),
            AcceptedRunPathSegment::ContentControl(index) => self
                .content_controls
                .get_mut(index)?
                .3
                .accepted_run_segments_mut(rest),
            AcceptedRunPathSegment::Revision(index) => self
                .revisions
                .get_mut(index)?
                .2
                .accepted_run_segments_mut(rest),
            AcceptedRunPathSegment::Run(_) => None,
        }
    }

    pub(crate) fn has_changed_field_owners(&self) -> bool {
        self.runs.iter().any(|run| {
            run.content
                .iter()
                .any(|content| matches!(content, RunContent::Field(field) if !field.is_unchanged()))
        }) || self
            .content_controls
            .iter()
            .any(|(_, _, _, control)| control.has_changed_field_owners())
            || self.revisions.iter().any(|(_, _, revision)| {
                revision
                    .content_paragraph()
                    .is_some_and(CT_P::has_changed_field_owners)
            })
    }

    pub(crate) fn normalize_field_owners_in(&mut self, work: &mut WordOperationWork) -> Result<()> {
        self.validate_resource_limits()?;
        for run in &mut self.runs {
            for content in &mut run.content {
                if let RunContent::Field(field) = content {
                    field.normalize_cached_result_owner_in(work)?;
                }
            }
        }
        for (_, _, _, control) in &mut self.content_controls {
            control.normalize_field_owners_in(work)?;
        }
        for (_, _, revision) in &mut self.revisions {
            revision.normalize_pending_fields_in(work)?;
        }
        Ok(())
    }

    /// Replace one actual slot without retiring its containing revision/control.
    pub(crate) fn append_ordered_comment_ranges(
        &self,
        accepted: &mut usize,
        output: &mut Vec<CommentRangeMarker>,
    ) {
        for boundary in 0..=self.runs.len() {
            for item in self.boundary_items(boundary) {
                match item {
                    BoundaryItem::Control(index) => self.content_controls[index]
                        .3
                        .append_ordered_comment_ranges(accepted, output),
                    BoundaryItem::Marker(index) => {
                        let mut marker = self.comment_ranges[index].clone();
                        match &mut marker {
                            CommentRangeMarker::Start {
                                run_index,
                                raw_before,
                                ..
                            }
                            | CommentRangeMarker::End {
                                run_index,
                                raw_before,
                                ..
                            } => {
                                *run_index = *accepted;
                                *raw_before = 0;
                            }
                        }
                        output.push(marker);
                    }
                    BoundaryItem::Raw(index) => {
                        let slot = self.extra_xml[..index]
                            .iter()
                            .filter(|(at, _)| *at == boundary)
                            .count();
                        if let Some((_, _, revision)) = self
                            .revisions
                            .iter()
                            .find(|(at, raw, _)| *at == boundary && *raw == slot)
                            && matches!(
                                revision.kind(),
                                crate::revision::RevisionKind::Insertion
                                    | crate::revision::RevisionKind::MoveTo
                            )
                            && let Some(paragraph) = revision.content_paragraph()
                        {
                            paragraph.append_ordered_comment_ranges(accepted, output);
                        }
                    }
                }
            }
            if boundary < self.runs.len() {
                *accepted += 1;
            }
        }
    }

    pub(crate) fn insert_ordered_result_comment_ranges(
        &mut self,
        path: &[AcceptedRunPathSegment],
        ranges: &[CommentRangeMarker],
    ) -> Result<bool> {
        let Some((first, rest)) = path.split_first() else {
            return Ok(false);
        };
        match *first {
            AcceptedRunPathSegment::Run(base) if rest.is_empty() => {
                let mut boundaries = Vec::<(usize, Vec<BoundaryItem>)>::new();
                let mut inserted_at_boundary = 0;
                for marker in ranges {
                    let boundary = base.checked_add(marker.run_index()).ok_or_else(|| {
                        OxmlError::InvalidValue("annotation result boundary overflow".into())
                    })?;
                    if boundary > self.runs.len() {
                        return Ok(false);
                    }
                    if boundaries.last().is_none_or(|(at, _)| *at != boundary) {
                        boundaries.push((boundary, self.boundary_items(boundary)));
                        inserted_at_boundary = 0;
                    }
                    let mut current = marker.clone();
                    match &mut current {
                        CommentRangeMarker::Start { run_index, .. }
                        | CommentRangeMarker::End { run_index, .. } => *run_index = boundary,
                    }
                    let marker_index = self.comment_ranges.len();
                    self.comment_ranges.push(current);
                    let items = &mut boundaries.last_mut().expect("current boundary").1;
                    // At the first anchor the retained preceding events stay
                    // before the new payload. At later requested boundaries the
                    // new markers precede retained residual/source events.
                    if boundary == base {
                        items.push(BoundaryItem::Marker(marker_index));
                    } else {
                        items.insert(inserted_at_boundary, BoundaryItem::Marker(marker_index));
                    }
                    inserted_at_boundary += 1;
                }
                self.place_boundary_items(&boundaries);
                Ok(true)
            }
            AcceptedRunPathSegment::ContentControl(index) => {
                match self.content_controls.get_mut(index) {
                    Some((_, _, _, control)) => {
                        control.insert_ordered_result_comment_ranges(rest, ranges)
                    }
                    None => Ok(false),
                }
            }
            AcceptedRunPathSegment::Revision(index) => match self
                .revisions
                .get_mut(index)
                .and_then(|(_, _, revision)| revision.ordered_paragraph_mut())
            {
                Some(paragraph) => paragraph.insert_ordered_result_comment_ranges(rest, ranges),
                None => Ok(false),
            },
            AcceptedRunPathSegment::Run(_) => Ok(false),
        }
    }

    pub(crate) fn replace_ordered_result_slot(
        &mut self,
        path: &[AcceptedRunPathSegment],
        replacement: Vec<CT_R>,
        source_context: Option<&[(&str, &str)]>,
    ) -> Result<bool> {
        let Some((first, rest)) = path.split_first() else {
            return Ok(false);
        };
        match *first {
            AcceptedRunPathSegment::Run(index) if rest.is_empty() => {
                if index >= self.runs.len() {
                    return Ok(false);
                }
                if replacement.len() == 1 {
                    return self.replace_accepted_run_segments(
                        path,
                        replacement.into_iter().next().expect("one replacement run"),
                    );
                }
                let mut replacement = replacement;
                // A zero logical payload must retain the last physical base of
                // an excluded Ruby owner at its original anchor.
                if replacement.is_empty()
                    && self
                        .rubies
                        .iter()
                        .any(|ruby| ruby.base_start == index && ruby.base_end == index + 1)
                {
                    let mut residual = self.runs[index].clone();
                    residual.replace_content(Vec::new());
                    return self.replace_accepted_run_segments(path, residual);
                }
                let count = replacement.len();
                let new_len = self
                    .runs
                    .len()
                    .checked_sub(1)
                    .and_then(|len| len.checked_add(count))
                    .ok_or_else(|| OxmlError::InvalidValue("ordered run count overflow".into()))?;
                let shifted = |at: usize| -> Result<usize> {
                    let mapped = if at > index {
                        at.checked_sub(1).and_then(|at| at.checked_add(count))
                    } else {
                        Some(at)
                    };
                    mapped.filter(|at| *at <= new_len).ok_or_else(|| {
                        OxmlError::InvalidValue("ordered owner boundary overflow".into())
                    })
                };
                for ruby in &self.rubies {
                    if shifted(ruby.base_start)? >= shifted(ruby.base_end)? {
                        return Err(OxmlError::InvalidValue(
                            "ordered replacement collapsed Ruby base".into(),
                        ));
                    }
                }
                for hyperlink in &self.hyperlinks {
                    shifted(hyperlink.run_start)?;
                    shifted(hyperlink.run_end)?;
                    for (at, _, _) in &hyperlink.extra_xml {
                        shifted(hyperlink.run_start.checked_add(*at).ok_or_else(|| {
                            OxmlError::InvalidValue("ordered hyperlink boundary overflow".into())
                        })?)?;
                    }
                }
                let hyperlinks = self.hyperlinks.clone();
                let mut rubies = std::mem::take(&mut self.rubies);
                for ruby in &mut rubies {
                    ruby.base_start = shifted(ruby.base_start)?;
                    ruby.base_end = shifted(ruby.base_end)?;
                }
                let revision_slots = self
                    .revisions
                    .iter()
                    .map(|(_, slot, _)| *slot)
                    .collect::<Vec<_>>();
                for (offset, run) in replacement.drain(..).enumerate() {
                    if !self.insert_run_after_boundary_items(index + offset, usize::MAX, run) {
                        return Ok(false);
                    }
                }
                let mut removed = vec![false; self.runs.len()];
                removed[index + count] = true;
                self.remove_runs_core(&removed, source_context)?;
                self.rubies = rubies;
                // Every boundary was checked against the prospective length above.
                let shifted = |at: usize| if at > index { at - 1 + count } else { at };
                self.hyperlinks = hyperlinks
                    .into_iter()
                    .map(|mut hyperlink| {
                        let old_start = hyperlink.run_start;
                        hyperlink.run_start = shifted(hyperlink.run_start);
                        hyperlink.run_end = shifted(hyperlink.run_end);
                        for (at, _, _) in &mut hyperlink.extra_xml {
                            *at = shifted(old_start + *at) - hyperlink.run_start;
                        }
                        hyperlink
                    })
                    .collect();
                if revision_slots.len() != self.revisions.len() {
                    return Err(OxmlError::InvalidValue(
                        "ordered replacement changed revision slot cardinality".into(),
                    ));
                }
                for ((_, slot, _), original) in self.revisions.iter_mut().zip(revision_slots) {
                    if hyperlink_revision_index(original).is_some() {
                        *slot = original;
                    }
                }
                Ok(true)
            }
            AcceptedRunPathSegment::ContentControl(index) => self
                .content_controls
                .get_mut(index)
                .map(|(_, _, _, control)| {
                    control.replace_ordered_result_slot(rest, replacement, source_context)
                })
                .unwrap_or(Ok(false)),
            AcceptedRunPathSegment::Revision(index) => {
                let Some((_, _, revision)) = self.revisions.get_mut(index) else {
                    return Ok(false);
                };
                revision.replace_ordered_result_slot(rest, replacement)
            }
            AcceptedRunPathSegment::Run(_) => Ok(false),
        }
    }

    /// Replace one accepted-view run while retaining its recursive owner.
    #[doc(hidden)]
    pub fn replace_accepted_run(
        &mut self,
        path: &AcceptedRunPath,
        replacement: CT_R,
    ) -> Result<bool> {
        self.replace_accepted_run_segments(path.segments(), replacement)
    }

    pub(crate) fn replace_accepted_run_segments(
        &mut self,
        path: &[AcceptedRunPathSegment],
        replacement: CT_R,
    ) -> Result<bool> {
        self.replace_accepted_run_segments_in(path, replacement, None, None, false)
    }

    pub(crate) fn replace_accepted_run_segments_in(
        &mut self,
        path: &[AcceptedRunPathSegment],
        replacement: CT_R,
        work: Option<&mut WordOperationWork>,
        emission: Option<&FieldXmlEmission>,
        prepared_fields: bool,
    ) -> Result<bool> {
        let Some((first, rest)) = path.split_first() else {
            return Ok(false);
        };
        match *first {
            AcceptedRunPathSegment::Run(index) if rest.is_empty() => {
                let Some(run) = self.runs.get_mut(index) else {
                    return Ok(false);
                };
                *run = replacement;
                Ok(true)
            }
            AcceptedRunPathSegment::ContentControl(index) => {
                let Some((_, _, _, control)) = self.content_controls.get_mut(index) else {
                    return Ok(false);
                };
                if work.is_some() {
                    control.replace_accepted_run_segments_in(
                        rest,
                        replacement,
                        work,
                        emission,
                        prepared_fields,
                    )
                } else {
                    control.replace_accepted_run_segments(rest, replacement)
                }
            }
            AcceptedRunPathSegment::Revision(index) => {
                let Some((_, _, revision)) = self.revisions.get_mut(index) else {
                    return Ok(false);
                };
                if work.is_some() {
                    revision.replace_accepted_run_segments_in(
                        rest,
                        replacement,
                        work,
                        emission,
                        prepared_fields,
                    )
                } else {
                    revision.replace_accepted_run_segments(rest, replacement)
                }
            }
            AcceptedRunPathSegment::Run(_) => Ok(false),
        }
    }

    /// Split one accepted-view run and return the accepted boundary.
    #[doc(hidden)]
    pub fn split_accepted_run(
        &mut self,
        path: &AcceptedRunPath,
        accepted_index: usize,
        offset: usize,
    ) -> Result<usize> {
        self.split_accepted_run_in(path, accepted_index, offset, None, None)
    }

    pub(crate) fn split_accepted_run_in(
        &mut self,
        path: &AcceptedRunPath,
        accepted_index: usize,
        offset: usize,
        work: Option<&mut WordOperationWork>,
        emission: Option<&FieldXmlEmission>,
    ) -> Result<usize> {
        self.split_accepted_run_at(
            path,
            accepted_index,
            offset,
            work,
            emission,
            SplitEdge::Plain,
        )
    }

    /// [`Self::split_accepted_run_in`], where `edge` says where the text-free
    /// content at the cut goes.
    pub(crate) fn split_accepted_run_at(
        &mut self,
        path: &AcceptedRunPath,
        accepted_index: usize,
        offset: usize,
        work: Option<&mut WordOperationWork>,
        emission: Option<&FieldXmlEmission>,
        edge: SplitEdge,
    ) -> Result<usize> {
        let run = self
            .accepted_run(path)
            .ok_or_else(|| OxmlError::InvalidValue("accepted run path is stale".to_owned()))?;
        let literal_len = run.literal_len();
        if offset > literal_len {
            return Err(OxmlError::InvalidValue(format!(
                "split offset {offset} exceeds a run's literal text length of {literal_len} characters"
            )));
        }
        if run.split_point(offset, edge).is_none() {
            return Ok(if offset == 0 {
                accepted_index
            } else {
                accepted_index + 1
            });
        }
        // Field XML emission only applies to a recorded operation.
        let emission = emission.filter(|_| work.is_some());
        if self.split_accepted_run_segments_in(path.segments(), offset, work, emission, edge)? {
            Ok(accepted_index + 1)
        } else {
            Err(OxmlError::InvalidValue(
                "accepted run path is stale".to_owned(),
            ))
        }
    }

    /// Return the literal text of the accepted-view runs, the text that
    /// split offsets count. Tabs, breaks and other non-text content have no
    /// width.
    #[doc(hidden)]
    pub fn accepted_literal_text(&self) -> String {
        accepted_paragraph_runs(self)
            .into_iter()
            .flat_map(|run| run.content.iter().map(CT_R::literal_text))
            .collect()
    }

    /// Split accepted-view runs so that the non-empty literal text span
    /// `[start, end)`, in Unicode scalar values of
    /// [`Self::accepted_literal_text`], covers whole runs, and return the run
    /// boundaries around it.
    #[doc(hidden)]
    pub fn split_accepted_literal_span(
        &mut self,
        start: usize,
        end: usize,
    ) -> Result<(usize, usize)> {
        let lengths = accepted_paragraph_runs(self)
            .into_iter()
            .map(CT_R::literal_len)
            .collect::<Vec<_>>();
        // The run holding one literal character and its offset in that run.
        let locate = |character: usize| {
            let mut run_start = 0;
            lengths.iter().enumerate().find_map(|(index, len)| {
                let found = (character < run_start + len).then_some((index, character - run_start));
                run_start += len;
                found
            })
        };
        let outside = || {
            OxmlError::InvalidValue(format!(
                "literal span {start}..{end} is not inside the paragraph text"
            ))
        };
        let ((start_run, start_offset), (end_run, end_offset)) = match end.checked_sub(1) {
            Some(last) if start < end => (
                locate(start).ok_or_else(outside)?,
                locate(last).ok_or_else(outside)?,
            ),
            _ => return Err(outside()),
        };
        // The end goes first, so the start run keeps its index. Text-free
        // content at either edge stays outside the span, even at the edge of
        // a run.
        let path = self.accepted_run_paths()[end_run].clone();
        let end_boundary = self.split_accepted_run_at(
            &path,
            end_run,
            end_offset + 1,
            None,
            None,
            SplitEdge::SpanEnd,
        )?;
        let path = self.accepted_run_paths()[start_run].clone();
        let start_boundary = self.split_accepted_run_at(
            &path,
            start_run,
            start_offset,
            None,
            None,
            SplitEdge::SpanStart,
        )?;
        // A split of the start run adds one run before the end boundary.
        Ok((start_boundary, end_boundary + start_boundary - start_run))
    }

    pub(crate) fn split_accepted_run_segments_in(
        &mut self,
        path: &[AcceptedRunPathSegment],
        offset: usize,
        work: Option<&mut WordOperationWork>,
        emission: Option<&FieldXmlEmission>,
        edge: SplitEdge,
    ) -> Result<bool> {
        let Some((first, rest)) = path.split_first() else {
            return Ok(false);
        };
        match *first {
            AcceptedRunPathSegment::Run(index) if rest.is_empty() => self
                .split_run_with(index, offset, edge)
                .map(|_| true)
                .map_err(|error| OxmlError::InvalidValue(error.to_string())),
            AcceptedRunPathSegment::ContentControl(index) => {
                let Some((_, _, _, control)) = self.content_controls.get_mut(index) else {
                    return Ok(false);
                };
                control.split_accepted_run_segments_in(rest, offset, work, emission, edge)
            }
            AcceptedRunPathSegment::Revision(index) => {
                let Some((_, _, revision)) = self.revisions.get_mut(index) else {
                    return Ok(false);
                };
                revision.split_accepted_run_segments_in(rest, offset, work, emission, edge)
            }
            AcceptedRunPathSegment::Run(_) => Ok(false),
        }
    }
}
