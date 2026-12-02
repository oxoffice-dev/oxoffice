//! Adding and splitting the direct runs of a paragraph.

use super::*;

#[allow(non_snake_case)]
impl CT_P {
    /// Add a run with the given text.
    pub fn add_run(&mut self, text: &str) -> &mut CT_R {
        self.runs.push(CT_R::new(text));
        self.runs.last_mut().unwrap()
    }

    /// Insert a direct run while keeping every paragraph boundary projection aligned.
    #[doc(hidden)]
    pub fn insert_unwrapped_run(&mut self, run_index: usize, run: CT_R) -> bool {
        if run_index > self.runs.len() {
            return false;
        }
        self.shift_run_boundaries_from(run_index);

        let mut hyperlinks = Vec::with_capacity(self.hyperlinks.len() + 1);
        let mut hyperlink_map = Vec::with_capacity(self.hyperlinks.len());
        for mut hyperlink in self.hyperlinks.drain(..) {
            if hyperlink.run_start >= run_index {
                hyperlink.run_start += 1;
                hyperlink.run_end += 1;
                hyperlink_map.push((hyperlinks.len(), None, false));
                hyperlinks.push(hyperlink);
            } else if hyperlink.run_end > run_index {
                let split_at = run_index - hyperlink.run_start;
                let suffix = HyperlinkSpan {
                    rel_id: hyperlink.rel_id.clone(),
                    anchor: hyperlink.anchor.clone(),
                    tooltip: hyperlink.tooltip.clone(),
                    doc_location: hyperlink.doc_location.clone(),
                    run_start: run_index + 1,
                    run_end: hyperlink.run_end + 1,
                    extra_attributes: hyperlink.extra_attributes.clone(),
                    extra_xml: hyperlink
                        .extra_xml
                        .iter()
                        .filter(|(boundary, _, _)| *boundary >= split_at)
                        .map(|(boundary, before, raw)| (boundary - split_at, *before, raw.clone()))
                        .collect(),
                    preserved_raw_before: None,
                };
                hyperlink
                    .extra_xml
                    .retain(|(boundary, _, _)| *boundary < split_at);
                hyperlink.run_end = run_index;
                let prefix_index = hyperlinks.len();
                hyperlinks.push(hyperlink);
                let suffix_index = hyperlinks.len();
                hyperlinks.push(suffix);
                hyperlink_map.push((prefix_index, Some(suffix_index), false));
            } else {
                hyperlink_map.push((hyperlinks.len(), None, hyperlink.run_end == run_index));
                hyperlinks.push(hyperlink);
            }
        }
        self.hyperlinks = hyperlinks;
        for (at, slot, _) in &mut self.revisions {
            let Some(old_index) = hyperlink_revision_index(*slot) else {
                continue;
            };
            let Some((prefix, suffix, ended_at_insertion)) = hyperlink_map.get(old_index) else {
                continue;
            };
            if *ended_at_insertion && *at == run_index + 1 {
                *at = run_index;
            }
            let new_index = suffix.filter(|_| *at > run_index).unwrap_or(*prefix);
            *slot = hyperlink_revision_slot(new_index);
        }
        self.shift_ruby_spans_for_insert(run_index);
        self.runs.insert(run_index, run);
        self.refresh_bookmark_projection()
    }

    /// Split the direct run at `run_index` at a Unicode scalar offset of its
    /// literal text.
    ///
    /// The run keeps the text before `offset`. A new direct run at
    /// `run_index + 1` receives the rest with cloned properties, inside the
    /// same hyperlink. Zero selects the boundary before the run and the literal
    /// text length selects the boundary after it without changing the paragraph.
    /// Tabs, breaks, fields, drawings, references, and raw children are
    /// zero-width for this operation.
    /// Text-free content and raw children right after the split point go to
    /// the second run with the text that follows, and boundary markers after
    /// the original run stay after the second.
    /// Only [`RunSplitError::BookmarkProjection`] leaves the paragraph changed.
    pub fn split_run(
        &mut self,
        run_index: usize,
        offset: usize,
    ) -> std::result::Result<usize, RunSplitError> {
        self.split_run_with(run_index, offset, SplitEdge::Plain)
    }

    /// [`Self::split_run`], where `edge` says where the text-free content at
    /// the cut goes.
    pub(crate) fn split_run_with(
        &mut self,
        run_index: usize,
        offset: usize,
        edge: SplitEdge,
    ) -> std::result::Result<usize, RunSplitError> {
        let run_count = self.runs.len();
        let run = self
            .runs
            .get(run_index)
            .ok_or(RunSplitError::RunOutOfRange {
                run_index,
                run_count,
            })?;
        let literal_len = run.literal_len();
        if offset > literal_len {
            return Err(RunSplitError::OffsetOutOfRange {
                offset,
                len: literal_len,
            });
        }
        if run.split_point(offset, edge).is_none() {
            return Ok(if offset == 0 {
                run_index
            } else {
                run_index + 1
            });
        }
        let tail = self.runs[run_index].split_off_at(offset, edge)?;
        let inserted = run_index + 1;
        self.shift_run_boundaries_from(inserted);
        for hyperlink in &mut self.hyperlinks {
            if hyperlink.run_start >= inserted {
                hyperlink.run_start += 1;
                hyperlink.run_end += 1;
            } else if hyperlink.run_end >= inserted {
                // The hyperlink contains the split run, so it grows by one run.
                let boundary_after_run = inserted - hyperlink.run_start;
                for (boundary, _, _) in &mut hyperlink.extra_xml {
                    if *boundary >= boundary_after_run {
                        *boundary += 1;
                    }
                }
                hyperlink.run_end += 1;
            }
        }
        self.shift_ruby_spans_for_insert(inserted);
        self.runs.insert(inserted, tail);
        if self.refresh_bookmark_projection() {
            Ok(inserted)
        } else {
            Err(RunSplitError::BookmarkProjection)
        }
    }

    /// Move every run-boundary projection at or after `run_index` one run later.
    ///
    /// Hyperlink spans are left to the caller, which decides whether the new
    /// run joins or splits them.
    /// Move every ruby span across one run inserted at `inserted`.
    ///
    /// A span that starts at or after the insertion point moves whole, and a
    /// span that already contains the point grows by one run, which is the
    /// rule `w:hyperlink` spans follow beside this call.
    fn shift_ruby_spans_for_insert(&mut self, inserted: usize) {
        for ruby in &mut self.rubies {
            if ruby.base_start >= inserted {
                ruby.base_start += 1;
                ruby.base_end += 1;
            } else if ruby.base_end >= inserted {
                ruby.base_end += 1;
            }
        }
    }

    fn shift_run_boundaries_from(&mut self, run_index: usize) {
        for marker in &mut self.comment_ranges {
            match marker {
                CommentRangeMarker::Start { run_index: at, .. }
                | CommentRangeMarker::End { run_index: at, .. }
                    if *at >= run_index =>
                {
                    *at += 1;
                }
                CommentRangeMarker::Start { .. } | CommentRangeMarker::End { .. } => {}
            }
        }
        for marker in &mut self.bookmark_markers {
            if marker.run_index >= run_index {
                marker.run_index += 1;
            }
        }
        for (at, _, _, _) in &mut self.content_controls {
            if *at >= run_index {
                *at += 1;
            }
        }
        for (at, _, _) in &mut self.revisions {
            if *at >= run_index {
                *at += 1;
            }
        }
        for (position, _) in &mut self.extra_xml {
            if *position != ROOT_ATTRIBUTES_POSITION && *position >= run_index {
                *position += 1;
            }
        }
        for (position, _, _) in &mut self.equations {
            if *position >= run_index {
                *position += 1;
            }
        }
    }
}
