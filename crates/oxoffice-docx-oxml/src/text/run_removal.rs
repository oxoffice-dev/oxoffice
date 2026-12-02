//! Removing direct runs with the fields, links and marks that go with them.

use super::*;

#[allow(non_snake_case)]
impl CT_P {
    /// Remove the direct runs flagged in `removed` and move every run-boundary
    /// projection onto the boundary that remains. Raw children, comment
    /// markers, bookmarks and controls of the boundaries that collapse into
    /// one keep their order, and a hyperlink or a ruby annotation left
    /// without runs is dropped. A hyperlink that still holds a marker or a
    /// tracked change stays where it was, after the children at its start.
    ///
    /// The paragraph is staged, so a refused source reservation leaves it
    /// exactly as it was rather than half-removed with an unfilled
    /// placeholder.
    pub(crate) fn remove_runs(&mut self, removed: &[bool]) -> Result<()> {
        let mut candidate = self.clone();
        candidate.remove_runs_core(removed, None)?;
        *self = candidate;
        Ok(())
    }

    /// Retained original source bytes the paragraph still owns, including run,
    /// hyperlink, revision and paragraph raw records. Read-only.
    pub(crate) fn retained_paragraph_source_bytes(&self) -> Result<usize> {
        let mut total = 0usize;
        let mut add = |bytes: usize| -> Result<()> {
            total = total.checked_add(bytes).ok_or_else(|| {
                OxmlError::InvalidValue("paragraph retained source byte overflow".into())
            })?;
            Ok(())
        };
        for (_, raw) in &self.extra_xml {
            add(raw.len())?;
        }
        for run in &self.runs {
            for raw in &run.extra_xml {
                add(raw.len())?;
            }
        }
        for hyperlink in &self.hyperlinks {
            for (_, _, raw) in &hyperlink.extra_xml {
                add(raw.len())?;
            }
        }
        for (_, _, revision) in &self.revisions {
            add(revision.retained_source_len())?;
        }
        Ok(total)
    }

    /// The unchanged private affected-source envelope for one collapsed-root
    /// mutation. It is derived from the paragraph's retained original source,
    /// the actual source scope and current typed facts, never from the
    /// replacement bytes the mutation would construct.
    fn collapsed_hyperlink_source_allowance(
        &self,
        source_context: Option<&[(&str, &str)]>,
    ) -> Result<usize> {
        let source_bytes = self.retained_paragraph_source_bytes()?;
        let mut scope_bytes = 0usize;
        for (prefix, namespace) in source_context.unwrap_or(&[]) {
            scope_bytes = scope_bytes
                .checked_add(prefix.len())
                .and_then(|bytes| bytes.checked_add(namespace.len()))
                .ok_or_else(|| {
                    OxmlError::InvalidValue("collapsed hyperlink scope byte overflow".into())
                })?;
        }
        let mut current_bytes = 0usize;
        for run in &self.runs {
            current_bytes = current_bytes
                .checked_add(run.content.len())
                .ok_or_else(|| {
                    OxmlError::InvalidValue("collapsed hyperlink current byte overflow".into())
                })?;
            for content in &run.content {
                if let RunContent::Text(text) = content {
                    current_bytes =
                        current_bytes.checked_add(text.text.len()).ok_or_else(|| {
                            OxmlError::InvalidValue(
                                "collapsed hyperlink current byte overflow".into(),
                            )
                        })?;
                }
            }
        }
        for hyperlink in &self.hyperlinks {
            // A generated root and its matching end are bounded current facts,
            // so a replacement never derives its allowance from its expansion.
            current_bytes = current_bytes.checked_add(64).ok_or_else(|| {
                OxmlError::InvalidValue("collapsed hyperlink current byte overflow".into())
            })?;
            for fact in [
                hyperlink.rel_id.as_deref(),
                hyperlink.anchor.as_deref(),
                hyperlink.tooltip.as_deref(),
                hyperlink.doc_location.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                current_bytes = current_bytes.checked_add(fact.len()).ok_or_else(|| {
                    OxmlError::InvalidValue("collapsed hyperlink current byte overflow".into())
                })?;
            }
            for (name, value) in &hyperlink.extra_attributes {
                current_bytes = current_bytes
                    .checked_add(name.len())
                    .and_then(|bytes| bytes.checked_add(value.len()))
                    .ok_or_else(|| {
                        OxmlError::InvalidValue("collapsed hyperlink current byte overflow".into())
                    })?;
            }
        }
        affected_source_dynamic_work(scope_bytes.checked_add(current_bytes).ok_or_else(|| {
            OxmlError::InvalidValue("collapsed hyperlink envelope overflow".into())
        })?)
        .and_then(|work| work.checked_add(source_bytes))
        .ok_or_else(|| OxmlError::InvalidValue("collapsed hyperlink envelope overflow".into()))
    }

    /// One checked TOTAL estimate for every collapsed hyperlink replacement,
    /// computed before the first expanded construction. Generated root, end,
    /// declarations and typed attributes are counted with the retained raw
    /// children so the shared reservation can never under-count a child.
    fn collapsed_hyperlink_source_total(
        &self,
        collapsed: &[usize],
        source_context: Option<&[(&str, &str)]>,
    ) -> Result<usize> {
        let mut total = 0usize;
        for index in collapsed {
            let hyperlink = &self.hyperlinks[*index];
            let word_prefix = safe_hyperlink_name(
                hyperlink,
                "w",
                "rdocxW",
                crate::namespace::W_NS,
                source_context,
                XmlWriteRole::Source,
            );
            let relationship_prefix = safe_hyperlink_name(
                hyperlink,
                "r",
                "rdocxR",
                R_NS,
                source_context,
                XmlWriteRole::Source,
            );
            let name_len = word_prefix.prefix_len() + 1 + "hyperlink".len();
            let mut bytes = 0usize;
            let mut add = |value: usize| -> Result<()> {
                bytes = bytes.checked_add(value).ok_or_else(|| {
                    OxmlError::InvalidValue("collapsed hyperlink growth overflow".into())
                })?;
                Ok(())
            };
            // `<word:hyperlink ...>` and `</word:hyperlink>`, including delimiters.
            add(2 + name_len)?;
            add(2 + name_len + 1)?;
            if word_prefix.declaration {
                add(1
                    + 6
                    + word_prefix.prefix_len()
                    + 2
                    + escaped_source_len(crate::namespace::W_NS)?
                    + 1)?;
            }
            if hyperlink.rel_id.is_some() && relationship_prefix.declaration {
                add(1 + 6 + relationship_prefix.prefix_len() + 2 + escaped_source_len(R_NS)? + 1)?;
            }
            if let Some(rel_id) = &hyperlink.rel_id {
                add(1
                    + relationship_prefix.prefix_len()
                    + 1
                    + 2
                    + 2
                    + escaped_source_len(rel_id)?
                    + 1)?;
            }
            if let Some(anchor) = &hyperlink.anchor {
                add(1 + word_prefix.prefix_len() + 1 + 6 + 2 + escaped_source_len(anchor)? + 1)?;
            }
            if let Some(tooltip) = &hyperlink.tooltip {
                add(1 + word_prefix.prefix_len() + 1 + 7 + 2 + escaped_source_len(tooltip)? + 1)?;
            }
            if let Some(doc_location) = &hyperlink.doc_location {
                add(1
                    + word_prefix.prefix_len()
                    + 1
                    + 11
                    + 2
                    + escaped_source_len(doc_location)?
                    + 1)?;
            }
            for (name, value) in &hyperlink.extra_attributes {
                add(name.len() + 2 + escaped_source_len(value)? + 1 + 1)?;
            }
            for (_, _, raw) in &hyperlink.extra_xml {
                add(raw.len())?;
            }
            // A revision-backed collapsed hyperlink emits every revision that
            // collapses onto its surviving boundary. Count those retained raw
            // bytes before the first replacement is constructed.
            for (at, slot, revision) in &self.revisions {
                if hyperlink_revision_index(*slot) == Some(*index)
                    && *at >= hyperlink.run_start
                    && *at <= hyperlink.run_end
                {
                    add(revision.retained_source_len())?;
                }
            }
            total = total.checked_add(bytes).ok_or_else(|| {
                OxmlError::InvalidValue("collapsed hyperlink total overflow".into())
            })?;
        }
        Ok(total)
    }

    pub(crate) fn remove_runs_core(
        &mut self,
        removed: &[bool],
        source_context: Option<&[(&str, &str)]>,
    ) -> Result<()> {
        self.remove_runs_core_in(removed, source_context, None, None, None)
    }

    pub(crate) fn remove_runs_core_in(
        &mut self,
        removed: &[bool],
        source_context: Option<&[(&str, &str)]>,
        mut extra_maps: Option<&mut WordExtraSourceMaps>,
        mut work: Option<&mut WordOperationWork>,
        emission: Option<&FieldXmlEmission>,
    ) -> Result<()> {
        if extra_maps
            .as_ref()
            .is_some_and(|maps| maps.len() != self.extra_xml.len())
        {
            return Err(OxmlError::InvalidValue(
                "paragraph extra source map alignment changed".into(),
            ));
        }
        let removed_run_addresses = self
            .runs
            .iter()
            .zip(removed)
            .filter_map(|(run, remove)| remove.then_some(std::ptr::from_ref(run)))
            .collect::<Vec<_>>();
        let removed_projected_indices = accepted_paragraph_runs(self)
            .into_iter()
            .enumerate()
            .filter_map(|(index, run)| {
                removed_run_addresses
                    .contains(&std::ptr::from_ref(run))
                    .then_some(index)
            })
            .collect::<Vec<_>>();

        let old_run_count = self.runs.len();
        // A hyperlink keeping no run is written in place of a raw child at its
        // boundary. Its placeholder goes after the children at its start, so
        // the children at its end stay after it.
        let collapsed = (0..self.hyperlinks.len())
            .filter(|&index| {
                let hyperlink = &self.hyperlinks[index];
                hyperlink.preserved_raw_before.is_none()
                    && hyperlink.run_start < hyperlink.run_end
                    && hyperlink.run_end <= old_run_count
                    && removed[hyperlink.run_start..hyperlink.run_end]
                        .iter()
                        .all(|remove| *remove)
                    && (!hyperlink.extra_xml.is_empty()
                        || self
                            .revisions
                            .iter()
                            .any(|(_, slot, _)| hyperlink_revision_index(*slot) == Some(index)))
            })
            .collect::<Vec<_>>();
        // Admission precedes every mutation and every expanded replacement.
        // The collapsed-root growth and its retained raw children share one
        // operation-local reservation, so a later child cannot renew it.
        let mut collapsed_reservation = 0usize;
        if !collapsed.is_empty() {
            let needed = self.collapsed_hyperlink_source_total(&collapsed, source_context)?;
            let allowance = self.collapsed_hyperlink_source_allowance(source_context)?;
            if needed > allowance {
                return Err(OxmlError::InvalidValue(
                    "collapsed hyperlink source growth exceeds admitted source work".into(),
                ));
            }
            collapsed_reservation = needed;
        }
        for index in &collapsed {
            let start = self.hyperlinks[*index].run_start;
            let slot = self
                .extra_xml
                .iter()
                .filter(|(position, _)| *position == start)
                .count();
            self.extra_xml.push((start, Vec::new()));
            if let Some(maps) = extra_maps.as_deref_mut() {
                maps.push(None);
            }
            self.hyperlinks[*index].preserved_raw_before = Some(slot);
        }
        let boundary_map = (0..=old_run_count)
            .map(|boundary| {
                boundary
                    - removed
                        .iter()
                        .take(boundary)
                        .filter(|remove| **remove)
                        .count()
            })
            .collect::<Vec<_>>();
        let mut raw_counts = vec![0usize; old_run_count + 1];
        for (position, raw) in &self.extra_xml {
            if Self::raw_is_root_attributes(*position, raw) {
                continue;
            }
            raw_counts[(*position).min(old_run_count)] += 1;
        }
        let mut raw_prefixes = vec![0usize; old_run_count + 1];
        for boundary in 1..=old_run_count {
            if boundary_map[boundary] == boundary_map[boundary - 1] {
                raw_prefixes[boundary] = raw_prefixes[boundary - 1] + raw_counts[boundary - 1];
            }
        }

        if let Some(maps) = extra_maps {
            let mut paired = std::mem::take(&mut self.extra_xml)
                .into_iter()
                .zip(std::mem::take(maps))
                .collect::<Vec<_>>();
            paired.sort_by_key(|((position, _), _)| *position);
            (self.extra_xml, *maps) = paired.into_iter().unzip();
        } else {
            self.extra_xml.sort_by_key(|(position, _)| *position);
        }
        self.comment_ranges
            .sort_by_key(|marker| (marker.run_index(), marker.raw_before()));
        self.bookmark_markers.sort_by_key(|marker| marker.run_index);
        self.content_controls
            .sort_by_key(|(at, raw_before, markers_before, _)| (*at, *raw_before, *markers_before));

        for control_index in 0..self.content_controls.len() {
            let (run_index, raw_before, markers_before) = {
                let control = &self.content_controls[control_index];
                (control.0, control.1, control.2)
            };
            let old_boundary = run_index.min(old_run_count);
            let old_raw_slot = raw_before.min(raw_counts[old_boundary]);
            let new_boundary = boundary_map[old_boundary];
            let new_raw_slot = raw_prefixes[old_boundary] + old_raw_slot;
            let preceding_markers = self
                .comment_ranges
                .iter()
                .filter(|marker| {
                    let marker_boundary = marker.run_index().min(old_run_count);
                    marker_boundary < old_boundary
                        && boundary_map[marker_boundary] == new_boundary
                        && raw_prefixes[marker_boundary]
                            + marker.raw_before().min(raw_counts[marker_boundary])
                            == new_raw_slot
                })
                .count();
            let local_marker_count = self
                .comment_ranges
                .iter()
                .filter(|marker| {
                    marker.run_index() == old_boundary
                        && marker.raw_before().min(raw_counts[old_boundary]) == old_raw_slot
                })
                .count();
            let control = &mut self.content_controls[control_index];
            control.0 = new_boundary;
            control.1 = new_raw_slot;
            control.2 = preceding_markers + markers_before.min(local_marker_count);
        }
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
                } => {
                    let old_boundary = (*run_index).min(old_run_count);
                    *run_index = boundary_map[old_boundary];
                    *raw_before =
                        raw_prefixes[old_boundary] + (*raw_before).min(raw_counts[old_boundary]);
                }
            }
        }
        for marker in &mut self.bookmark_markers {
            let old_boundary = marker.run_index.min(old_run_count);
            marker.run_index = boundary_map[old_boundary];
            marker.raw_before =
                raw_prefixes[old_boundary] + marker.raw_before.min(raw_counts[old_boundary]);
            marker.projected_run_index -= removed_projected_indices
                .iter()
                .filter(|index| **index < marker.projected_run_index)
                .count();
        }
        let hyperlink_revision_counts = self
            .hyperlinks
            .iter()
            .enumerate()
            .map(|(hyperlink_index, hyperlink)| {
                let start = hyperlink.run_start.min(old_run_count);
                let end = hyperlink.run_end.min(old_run_count);
                (start..=end)
                    .map(|boundary| {
                        self.revisions
                            .iter()
                            .filter(|(at, slot, _)| {
                                *at == boundary
                                    && hyperlink_revision_index(*slot) == Some(hyperlink_index)
                            })
                            .count()
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        for (run_index, raw_before, _) in &mut self.revisions {
            let old_boundary = (*run_index).min(old_run_count);
            *run_index = boundary_map[old_boundary];
            if hyperlink_revision_index(*raw_before).is_none() {
                *raw_before =
                    raw_prefixes[old_boundary] + (*raw_before).min(raw_counts[old_boundary]);
            }
        }
        for (position, raw) in &mut self.extra_xml {
            if Self::raw_is_root_attributes(*position, raw) {
                continue;
            }
            *position = boundary_map[(*position).min(old_run_count)];
        }
        for (position, raw_before, _) in &mut self.equations {
            let old_boundary = (*position).min(old_run_count);
            *position = boundary_map[old_boundary];
            *raw_before = raw_prefixes[old_boundary] + (*raw_before).min(raw_counts[old_boundary]);
        }
        for ruby in &mut self.rubies {
            ruby.base_start = boundary_map[ruby.base_start.min(old_run_count)];
            ruby.base_end = boundary_map[ruby.base_end.min(old_run_count)];
        }
        // An annotation over no base run is not written, so drop it.
        self.rubies.retain(|ruby| ruby.base_start < ruby.base_end);
        let old_hyperlinks = std::mem::take(&mut self.hyperlinks);
        let mut hyperlink_map = vec![None; old_hyperlinks.len()];
        for (old_index, mut hyperlink) in old_hyperlinks.into_iter().enumerate() {
            let old_start = hyperlink.run_start.min(old_run_count);
            let old_end = hyperlink.run_end.min(old_run_count);
            if let Some(raw_before) = hyperlink.preserved_raw_before {
                hyperlink.preserved_raw_before =
                    Some(raw_prefixes[old_start] + raw_before.min(raw_counts[old_start]));
            }
            let revision_counts = &hyperlink_revision_counts[old_index];
            let new_start = boundary_map[old_start];
            let new_end = boundary_map[old_end];
            for (boundary, revisions_before, _) in &mut hyperlink.extra_xml {
                let old_relative = (*boundary).min(old_end - old_start);
                let old_boundary = old_start + old_relative;
                let new_boundary = boundary_map[old_boundary];
                let collapsed_before = (0..old_relative)
                    .filter(|relative| boundary_map[old_start + relative] == new_boundary)
                    .map(|relative| revision_counts[relative])
                    .sum::<usize>();
                *boundary = new_boundary.saturating_sub(new_start);
                *revisions_before =
                    collapsed_before + (*revisions_before).min(revision_counts[old_relative]);
            }
            let owns_revision = self
                .revisions
                .iter()
                .any(|(_, slot, _)| hyperlink_revision_index(*slot) == Some(old_index));
            hyperlink.run_start = new_start;
            hyperlink.run_end = new_end;
            if new_start < new_end || owns_revision || !hyperlink.extra_xml.is_empty() {
                hyperlink_map[old_index] = Some(self.hyperlinks.len());
                self.hyperlinks.push(hyperlink);
            }
        }
        for (_, slot, _) in &mut self.revisions {
            let Some(old_index) = hyperlink_revision_index(*slot) else {
                continue;
            };
            if let Some(new_index) = hyperlink_map.get(old_index).copied().flatten() {
                *slot = hyperlink_revision_slot(new_index);
            }
        }
        self.runs = self
            .runs
            .drain(..)
            .zip(removed)
            .filter_map(|(run, remove)| (!*remove).then_some(run))
            .collect();
        for old_index in collapsed {
            let Some(index) = hyperlink_map[old_index] else {
                continue;
            };
            let hyperlink = &self.hyperlinks[index];
            let (boundary, slot) = (
                hyperlink.run_start,
                hyperlink.preserved_raw_before.unwrap_or_default(),
            );
            let record_context = ParagraphBoundary {
                role: XmlWriteRole::Source,
                emission,
                source_context,
                extra_xml: &self.extra_xml,
                extra_maps: None,
                content_controls: &self.content_controls,
                markers: &self.comment_ranges,
                hyperlinks: &self.hyperlinks,
                revisions: &self.revisions,
                equations: &self.equations,
            };
            let result = if let Some(emission) = emission {
                // A new complete record is distinct from an outer retained or
                // prepaid transport. Inner actual event prepayments may apply.
                let (output, _outer) = emission.new_source_record_output();
                let mut writer = Writer::new(output);
                write_hyperlink_record(
                    &mut writer,
                    &record_context,
                    index,
                    boundary,
                    work.as_deref_mut(),
                )
                .map(|()| writer.into_inner().into_mapped_parts().0)
            } else {
                let mut raw = Vec::new();
                write_hyperlink_record(
                    &mut Writer::new(&mut raw),
                    &record_context,
                    index,
                    boundary,
                    work.as_deref_mut(),
                )
                .map(|()| raw)
            };
            let (raw, succeeded) = match result {
                Ok(raw) => (raw, true),
                Err(error)
                    if work
                        .as_deref()
                        .is_some_and(WordOperationWork::resource_refused)
                        || emission.is_some_and(|emission| {
                            emission
                                .output
                                .lock()
                                .expect("normalization ledger poisoned")
                                .refused
                        }) =>
                {
                    return Err(match work.as_deref() {
                        Some(work) => work.writer_error(error),
                        None => error,
                    });
                }
                Err(error) if source_context.is_some() => return Err(error),
                Err(_) => (Vec::new(), false),
            };
            if succeeded {
                if raw.len() > collapsed_reservation {
                    return Err(OxmlError::InvalidValue(
                        "collapsed hyperlink replacement exceeds its reservation".into(),
                    ));
                }
                collapsed_reservation -= raw.len();
            }
            if succeeded
                && let Some((_, placeholder)) = self
                    .extra_xml
                    .iter_mut()
                    .filter(|(position, _)| *position == boundary)
                    .nth(slot)
            {
                *placeholder = raw;
            }
        }
        let _ = self.refresh_bookmark_projection();
        Ok(())
    }
}
