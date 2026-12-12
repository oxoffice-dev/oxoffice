//! The runs a paragraph displays: field identity and values, stored results.

use super::*;

/// The slots of a run that hold a field, with the field's source index.
type FieldSlots = Vec<(usize, Option<u32>)>;

/// The source index of each field of a paragraph that has a source.
pub(super) fn source_field_indices(ctx: &ParagraphContext<'_>) -> FieldIndices {
    let &ParagraphContext {
        para, source_node, ..
    } = ctx;

    // Physical typed runs reserve stable field identity before accepted
    // selection, including deleted and inserted revision owners.
    source_node
        .map(|_| {
            source_fields(para)
                .into_iter()
                .map(std::ptr::from_ref)
                .zip(0u32..)
                .collect::<HashMap<_, _>>()
        })
        .unwrap_or_default()
}

/// Copy each run that holds a field, and normalise the stored results of the
/// copy. Returns the copies and the field slots, by run.
pub(super) fn prepare_runs(
    original_runs: &[ProjectedRun<'_>],
    field_indices: &FieldIndices,
) -> Result<(Vec<Option<CT_R>>, Vec<FieldSlots>)> {
    let mut prepared_runs = Vec::with_capacity(original_runs.len());
    let mut original_indices = Vec::with_capacity(original_runs.len());
    for projected in original_runs {
        let mut indices = Vec::new();
        for (slot, content) in projected.run.content.iter().enumerate() {
            if let RunContent::Field(field) = content {
                field
                    .validate_for_attachment()
                    .map_err(|error| LayoutError::Layout(error.to_string()))?;
                indices.push((slot, field_indices.get(&std::ptr::from_ref(field)).copied()));
            }
        }
        let prepared = if indices.is_empty() {
            None
        } else {
            let mut run = projected.run.clone();
            for (slot, _) in &indices {
                let RunContent::Field(field) = &mut run.content[*slot] else {
                    unreachable!()
                };
                field
                    .normalize_cached_result_owner()
                    .map_err(|error| LayoutError::Layout(error.to_string()))?;
            }
            Some(run)
        };
        prepared_runs.push(prepared);
        original_indices.push(indices);
    }
    Ok((prepared_runs, original_indices))
}

/// The projected runs with each prepared copy in place of its run. Gives the
/// fields of the copies their source index.
pub(super) fn bind_prepared_runs<'a>(
    original_runs: &'a [ProjectedRun<'a>],
    prepared_runs: &'a [Option<CT_R>],
    original_indices: &[FieldSlots],
    field_indices: &mut FieldIndices,
) -> Vec<ProjectedRun<'a>> {
    original_runs
        .iter()
        .enumerate()
        .map(|(index, projected)| {
            let run = prepared_runs[index].as_ref().unwrap_or(projected.run);
            for (slot, source_index) in &original_indices[index] {
                if let (RunContent::Field(field), Some(source_index)) =
                    (&run.content[*slot], source_index)
                {
                    let mut pending = vec![&**field];
                    let mut next = *source_index;
                    while let Some(field) = pending.pop() {
                        field_indices.insert(std::ptr::from_ref(field), next);
                        next += 1;
                        pending.extend(field.all_nested_fields_in_source_order().into_iter().rev());
                    }
                }
            }
            ProjectedRun { run, ..*projected }
        })
        .collect::<Vec<_>>()
}

/// Compute the value of each field of the runs, in order.
pub(super) fn compute_fields(
    ctx: &ParagraphContext<'_>,
    projected_runs: &[ProjectedRun<'_>],
    field_indices: &FieldIndices,
    num_state: &NumberingState,
    diagnostics: &mut Vec<Diagnostic>,
) -> HashMap<*const oxoffice_docx_oxml::text::Field, ComputedField> {
    let &ParagraphContext {
        input, source_node, ..
    } = ctx;

    let mut computed_fields = HashMap::new();
    for projected in projected_runs {
        for content in &projected.run.content {
            if let RunContent::Field(field) = content {
                let source = source_node
                    .zip(field_indices.get(&std::ptr::from_ref(&**field)).copied())
                    .map(|(node, index)| FieldSource { node, index });
                // A field in deleted text is no field of the live text: it
                // takes no number of a sequence and no reference. The page
                // fields are not numbered by the text, they show where they
                // stand, so a deleted one shown (tracked view) shows it too.
                let deleted = matches!(
                    projected.revision,
                    Some(RevisionKind::Deletion | RevisionKind::MoveFrom)
                );
                let computed = if deleted
                    && !matches!(
                        field.effective_instruction().name.as_str(),
                        "PAGE" | "NUMPAGES" | "SECTION" | "SECTIONPAGES"
                    ) {
                    (None, None)
                } else {
                    computed_layout_field(field, source, source_node, input, num_state, diagnostics)
                };
                computed_fields.insert(std::ptr::from_ref(&**field), computed);
            }
        }
    }
    computed_fields
}

/// Read the stored result of each run that is one field: the runs it draws
/// (when no value is computed, or when it holds a note reference), its length,
/// its legacy form mark.
pub(super) fn stored_displays(
    ctx: &ParagraphContext<'_>,
    projected_runs: &[ProjectedRun<'_>],
    field_indices: &FieldIndices,
    computed_fields: &HashMap<*const oxoffice_docx_oxml::text::Field, ComputedField>,
) -> Result<StoredDisplays> {
    let &ParagraphContext {
        input,
        source_node,
        form_paragraph,
        ..
    } = ctx;

    let mut stored_caches = Vec::with_capacity(projected_runs.len());
    let mut stored_char_lengths = Vec::with_capacity(projected_runs.len());
    let mut legacy_marks = HashMap::new();
    for (projected_index, projected) in projected_runs.iter().enumerate() {
        let cache = if let [RunContent::Field(field)] = projected.run.content.as_slice() {
            let source = source_node
                .zip(field_indices.get(&std::ptr::from_ref(field)).copied())
                .map(|(node, index)| FieldSource { node, index });
            if let Some(form) = form_paragraph
                && crate::forms::is_mapped_legacy(field)
                && let Some(source) = source
            {
                legacy_marks.insert(
                    projected_index,
                    oxoffice_layout::FormMark {
                        node: form.node,
                        field: crate::forms::legacy_mark(source.index),
                    },
                );
            }
            let cache = stored_note_cache_runs(
                field,
                projected.run.properties.as_deref(),
                input.revision_view,
                source,
                matches!(
                    projected.revision,
                    Some(RevisionKind::Deletion | RevisionKind::MoveFrom)
                ),
                matches!(
                    projected.revision,
                    Some(RevisionKind::Deletion | RevisionKind::MoveFrom)
                ),
                Some(input),
                false,
            )?;
            stored_char_lengths.push(
                cache
                    .iter()
                    .map(|stored| stored.run.text().chars().count())
                    .sum::<usize>(),
            );
            let has_notes = cache.iter().any(|stored| {
                stored.run.content.iter().any(|content| {
                    matches!(
                        content,
                        RunContent::FootnoteRef { .. } | RunContent::EndnoteRef { .. }
                    )
                })
            });
            let stored = computed_fields
                .get(&std::ptr::from_ref(field))
                .is_none_or(|(value, _)| value.is_none());
            (has_notes || stored).then_some(cache)
        } else {
            stored_char_lengths.push(projected.run.text().chars().count());
            None
        };
        stored_caches.push(cache);
    }
    Ok(StoredDisplays {
        stored_caches,
        stored_char_lengths,
        legacy_marks,
    })
}

/// Replace each run that draws its stored result with the runs of that
/// result. Returns the runs to lay out and the length of the paragraph.
pub(super) fn expand_stored_displays<'a>(
    projected_runs: Vec<ProjectedRun<'a>>,
    stored: &'a StoredDisplays,
) -> (Vec<DisplayRun<'a>>, usize) {
    let StoredDisplays {
        stored_caches,
        stored_char_lengths,
        ..
    } = stored;

    let mut projection_char_offset = 0usize;
    let mut expanded = Vec::new();
    for (index, (projected, cache)) in projected_runs.into_iter().zip(stored_caches).enumerate() {
        let start = projection_char_offset;
        projection_char_offset += stored_char_lengths[index];
        if let Some(cache) = cache {
            let mut stored_start = start;
            for (cache_index, stored) in cache.iter().enumerate() {
                expanded.push(DisplayRun {
                    projected_index: index,
                    projected: ProjectedRun {
                        run: &stored.run,
                        force_underline: projected.force_underline || stored.force_underline,
                        force_strike: projected.force_strike || stored.force_strike,
                        revision: stored.revision.or(projected.revision),
                        ..projected
                    },
                    projected_run_start: stored_start,
                    stored_cache: true,
                    first: cache_index == 0,
                    stored_source: stored.source,
                    stored_field_kind: stored.field_kind,
                    stored_occurrence: stored.occurrence,
                });
                stored_start += stored.run.text().chars().count();
            }
        } else {
            expanded.push(DisplayRun {
                projected_index: index,
                projected,
                projected_run_start: start,
                stored_cache: false,
                first: true,
                stored_source: None,
                stored_field_kind: None,
                stored_occurrence: None,
            });
        }
    }
    (expanded, projection_char_offset)
}
