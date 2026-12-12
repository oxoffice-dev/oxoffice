//! Comparing a body: alignment of its blocks, moved content, restoring the root.

use super::*;

/// Compare the owners of one story and return the tracked story content.
///
/// `held` names the owners of each side that hold an existing modeled
/// revision. Such an owner is kept only when both sides hold it unchanged,
/// and then its original bytes are emitted. Any other change that would
/// revise, delete, insert or move it, or mark its paragraph mark, is refused.
// Frames contain only live immutable parse owners. Nested body calls push a
// separate frame, and pop on every Result exit before their owners can drop.
pub(super) fn compare_body(
    documents: [&CT_Document; 2],
    location: &str,
    original_source: Option<OriginalBodySource<'_>>,
    edited_source: OriginalBodySource<'_>,
    held: [&HeldRevisions; 2],
    metadata: &mut Metadata<'_>,
    diagnostics: &mut Vec<ComparisonDiagnostic>,
) -> Result<String> {
    let [original, edited] = documents;
    let mut frame = SourceSnapshots {
        story: location.to_owned(),
        ..SourceSnapshots::default()
    };
    if let Some(source) = original_source {
        frame.input_role = 0;
        frame.body(original, source, held[0])?;
    }
    frame.input_role = 1;
    frame.body(edited, edited_source, held[1])?;
    metadata.source_frames.push(frame);
    let result = compare_body_impl(
        original,
        edited,
        location,
        original_source,
        edited_source,
        held,
        metadata,
        diagnostics,
    );
    metadata.source_frames.pop();
    result
}

fn compare_body_impl(
    original: &CT_Document,
    edited: &CT_Document,
    location: &str,
    original_source: Option<OriginalBodySource<'_>>,
    edited_source: OriginalBodySource<'_>,
    held: [&HeldRevisions; 2],
    metadata: &mut Metadata<'_>,
    diagnostics: &mut Vec<ComparisonDiagnostic>,
) -> Result<String> {
    let [held_original, held_edited] = held;
    let source_bindings = original_source.map_or(&[][..], |(_, _, bindings)| bindings);
    let original_signatures = original
        .body
        .content
        .iter()
        .map(|content| body_signature_with_options(content, metadata.options))
        .collect::<Vec<_>>();
    let edited_signatures = edited
        .body
        .content
        .iter()
        .map(|content| body_signature_with_options(content, metadata.options))
        .collect::<Vec<_>>();
    fn paragraphs(content: &[BodyContent]) -> Vec<Option<&CT_P>> {
        content
            .iter()
            .map(|content| match content {
                BodyContent::Paragraph(paragraph) => Some(paragraph.as_ref()),
                _ => None,
            })
            .collect()
    }
    let original_paragraphs = paragraphs(&original.body.content);
    let edited_paragraphs = paragraphs(&edited.body.content);
    let (aligned, carried) = replace_changed_paragraph_runs(
        pair_gaps_by_kind_and_bookmark(
            align(&original_signatures, &edited_signatures),
            [&original_signatures, &edited_signatures],
            [&original_paragraphs, &edited_paragraphs],
            &metadata.shared_bookmarks,
        ),
        &original_paragraphs,
        &edited_paragraphs,
        &original_signatures,
        &edited_signatures,
        metadata.options,
        &metadata.shared_bookmarks,
    )?;
    let mut moves = pair_moves(
        &aligned,
        &original_signatures,
        &edited_signatures,
        uncarried_field_owners(&aligned, &original_paragraphs, &edited_paragraphs, &carried)?,
        &mut metadata.ids,
    )?;
    // A bookmark start or end between two body paragraphs that one side
    // alone holds goes into the paragraph of that side next to it (see
    // [`carried_markers`]), and the marks are read without it.
    let mut carried_markers = carried_markers(
        aligned.len(),
        |position| {
            let (side, content, moved) = match aligned[position] {
                (Some(left), None) => (0, &original.body.content[left], moves.original[left]),
                (None, Some(right)) => (1, &edited.body.content[right], moves.edited[right]),
                _ => return None,
            };
            Some((
                side,
                match content {
                    BodyContent::Paragraph(_) => OneSidedOwner::Paragraph(moved.is_some()),
                    BodyContent::RawXml(raw) => OneSidedOwner::Raw(raw),
                    _ => OneSidedOwner::Other,
                },
            ))
        },
        &metadata.shared_bookmarks,
        |position| {
            let (left, right) = aligned[position];
            format!("{location}/raw[{}]", left.or(right).unwrap_or_default())
        },
    )?;
    let visible_of = |carried: &[Option<CarriedMarker>]| {
        (0..aligned.len())
            .filter(|&position| carried[position].is_none())
            .collect::<Vec<_>>()
    };
    let mut visible = visible_of(&carried_markers);
    let block = |content: &BodyContent| {
        matches!(
            content,
            BodyContent::Table(_) | BodyContent::ContentControl(_)
        )
    };
    let one_sided_owner = |side: usize, content: &BodyContent| match content {
        BodyContent::Paragraph(_) => AlignedOwner::Paragraph(Some(side)),
        content if block(content) => AlignedOwner::Block(Some(side)),
        _ => AlignedOwner::Other,
    };
    if relocate_kept_markers(
        &visible,
        |position| match aligned[position] {
            (Some(left), Some(right)) => {
                match (&original.body.content[left], &edited.body.content[right]) {
                    (BodyContent::RawXml(raw), BodyContent::RawXml(_))
                        if raw_bookmark(raw).is_some() =>
                    {
                        AlignedOwner::Marker
                    }
                    (BodyContent::Paragraph(_), BodyContent::Paragraph(_))
                        if !held_original.holds(Some(left)) && !held_edited.holds(Some(right)) =>
                    {
                        AlignedOwner::Paragraph(None)
                    }
                    (left, right) if block(left) && block(right) => AlignedOwner::Block(None),
                    _ => AlignedOwner::Other,
                }
            }
            (Some(left), None) => one_sided_owner(0, &original.body.content[left]),
            (None, Some(right)) => one_sided_owner(1, &edited.body.content[right]),
            (None, None) => AlignedOwner::Other,
        },
        &mut carried_markers,
        |position| {
            let (left, right) = aligned[position];
            format!("{location}/raw[{}]", left.or(right).unwrap_or_default())
        },
    )? {
        visible = visible_of(&carried_markers);
    }
    let (carried_markers, visible) = (carried_markers, visible);
    let visible_aligned = visible
        .iter()
        .map(|&position| aligned[position])
        .collect::<Vec<_>>();
    // A body-level marker both versions hold (a bookmark start between two
    // paragraphs, as Google Docs writes one before each heading) ends the
    // paragraphs before it for their marks as the end of the body does: the
    // paragraph before it cannot take the change of the next one across it.
    // So each run of paragraphs one side alone holds that ends at such a
    // marker is written as the run that ends the body (see
    // [`trailing_paragraph`]), each with its own state. The last barrier is
    // the end of the body.
    let barriers = visible_aligned
        .iter()
        .enumerate()
        .filter(|(_, (left, right))| {
            right.is_some()
                && left
                    .and_then(|index| original.body.content.get(index))
                    .is_some_and(|content| matches!(content, BodyContent::RawXml(_)))
        })
        .map(|(position, _)| position)
        .chain(std::iter::once(visible_aligned.len()))
        .collect::<Vec<_>>();
    let inserted_one_sided = |(left, right): (Option<usize>, Option<usize>)| {
        right
            .filter(|_| left.is_none())
            .and_then(|index| edited.body.content.get(index))
    };
    let deleted_one_sided = |(left, right): (Option<usize>, Option<usize>)| {
        left.filter(|_| right.is_none())
            .and_then(|index| original.body.content.get(index))
    };
    let trailing_inserted = trailing_runs(&visible_aligned, &barriers, inserted_one_sided);
    let trailing_deleted = trailing_runs(&visible_aligned, &barriers, deleted_one_sided);
    let inserted_moves = trailing_inserted
        .iter()
        .map(|&(first, last, _)| {
            share_trailing_move(
                &visible_aligned,
                Some((first, last)),
                |(_, right)| right,
                &edited.body.content,
                &mut moves,
                true,
            )
        })
        .collect::<Vec<_>>();
    let deleted_moves = trailing_deleted
        .iter()
        .map(|&(first, last, _)| {
            share_trailing_move(
                &visible_aligned,
                Some((first, last)),
                |(left, _)| left,
                &original.body.content,
                &mut moves,
                false,
            )
        })
        .collect::<Vec<_>>();
    // The runs by their positions in `aligned`.
    let in_aligned = |runs: Vec<(usize, usize, usize)>| {
        runs.into_iter()
            .map(|(first, last, barrier)| (visible[first], visible[last], barrier))
            .collect::<Vec<_>>()
    };
    let trailing_inserted = in_aligned(trailing_inserted);
    let trailing_deleted = in_aligned(trailing_deleted);
    // A final paragraph change marks the paragraph mark of an owner already
    // emitted, which must not be one that holds an existing revision.
    let refuse_held_mark = |position: Option<usize>| -> Result<()> {
        let Some((left, right)) = position.map(|position| aligned[position]) else {
            return Ok(());
        };
        if held_original.holds(left) || held_edited.holds(right) {
            return Err(Error::Other(format!(
                "comparison cannot mark the paragraph mark of {location}/paragraph[{}] for the final paragraph change after it, because that paragraph holds an existing tracked revision",
                left.or(right).unwrap_or_default()
            )));
        }
        Ok(())
    };
    // The protected-owner exception admits only actual equal content and
    // formatting. Caller ignore policies still govern ordinary comparison.
    let protected_equality_options = ComparisonOptions::default();
    let mut output: Vec<(EmittedOwner, String)> = Vec::new();
    let mut trailing = (0..barriers.len())
        .map(|_| TrailingState::default())
        .collect::<Vec<_>>();
    let mut owner_leaves = Vec::new();
    for (position, (original_index, edited_index)) in aligned.iter().copied().enumerate() {
        let item_leaf_mark = metadata.leaf_publications.len();
        let item = |(left, right): (Option<usize>, Option<usize>)| {
            right
                .and_then(|index| edited.body.content.get(index))
                .or_else(|| left.and_then(|index| original.body.content.get(index)))
        };
        if carried_markers[position].is_some() {
            output.push((EmittedOwner::Whitespace, String::new()));
            owner_leaves.push(metadata.leaf_publications.split_off(item_leaf_mark));
            continue;
        }
        let visible_position = visible.binary_search(&position).map_err(|_| {
            Error::Other(format!(
                "comparison lost the position of {location} owner {position}"
            ))
        })?;
        let next_takes_mark = next_kept_owner(&visible_aligned, visible_position, |pair| {
            matches!(
                item(pair),
                Some(BodyContent::Table(_) | BodyContent::ContentControl(_))
            )
        })
        .is_some_and(|pair| {
            matches!(
                item(pair),
                Some(
                    BodyContent::Paragraph(_)
                        | BodyContent::Table(_)
                        | BodyContent::ContentControl(_)
                )
            )
        });
        match (original_index, edited_index) {
            (Some(left), Some(right)) => {
                let original_content = &original.body.content[left];
                let edited_content = &edited.body.content[right];
                let protected = held_original.holds(Some(left)) || held_edited.holds(Some(right));
                let same_source = held_original.same_owner_source(left, held_edited, right);
                let equal = original_content == edited_content
                    || !metadata.leaf_capture
                        && if protected {
                            coalesced_held_owner_equal(
                                original_content,
                                edited_content,
                                &protected_equality_options,
                                metadata,
                            )
                        } else {
                            match (original_content, edited_content) {
                                (BodyContent::Paragraph(left), BodyContent::Paragraph(right)) => {
                                    coalesced_paragraphs_equal(
                                        left,
                                        right,
                                        metadata.options,
                                        metadata,
                                    )
                                }
                                _ => false,
                            }
                        };
                // A protected owner both versions hold as the same owner,
                // written another way (see `same_held_owner`: the same tree,
                // or, with the same residual, what the model writes back),
                // is unchanged: the redline keeps the original's bytes.
                let rewritten = protected
                    && !(equal && same_source)
                    && !metadata.leaf_capture
                    && same_held_owner(
                        equal,
                        same_source,
                        || same_owner_tree(original_source, left, edited_source, right),
                        || {
                            same_written_owner(
                                original_content,
                                edited_content,
                                original_source.map_or(&[][..], |(_, _, bindings)| bindings),
                                edited_source.2,
                            )
                        },
                    )?;
                let equal = equal || rewritten;
                let same_source = same_source || rewritten;
                let needs_field_dispatch = equal
                    && !(protected && same_source)
                    && SourceMetadata::body(
                        original_content,
                        &SourceSnapshots::default(),
                        metadata.options,
                    )?
                    .has_fields;
                let same_physical_source = if needs_field_dispatch
                    && let Some((source, spans, bindings)) = original_source
                {
                    if let Some((left, right)) = source
                        .get(spans[left].clone())
                        .zip(edited_source.0.get(edited_source.1[right].clone()))
                        && left == right
                    {
                        let external = |bindings: &[(String, String)]| {
                            bindings
                                .iter()
                                .map(|(name, uri)| {
                                    (
                                        name.strip_prefix("xmlns:").unwrap_or("").to_owned(),
                                        uri.clone(),
                                    )
                                })
                                .collect::<BTreeMap<_, _>>()
                        };
                        required_external_bindings(left.as_bytes(), &external(bindings))?
                            == required_external_bindings(
                                right.as_bytes(),
                                &external(edited_source.2),
                            )?
                    } else {
                        false
                    }
                } else {
                    false
                };
                // Global Field equality omits representation. Exact source and
                // required bindings additionally prove a field owner's no-op.
                let field_dispatch = needs_field_dispatch && !same_physical_source;
                let compared = if equal && !field_dispatch && (!protected || same_source) {
                    if let Some((source, spans, _)) = original_source {
                        source
                            .get(spans[left].clone())
                            .ok_or_else(|| {
                                Error::Other(format!(
                                    "comparison source span is invalid at {location}[{left}]"
                                ))
                            })?
                            .to_owned()
                    } else {
                        body_content_xml(original_content)?
                    }
                } else {
                    let held_reason = match (
                        held_original.holds(Some(left)),
                        held_edited.holds(Some(right)),
                    ) {
                        (true, true) => Some("the edited document changes it"),
                        (true, false) => Some(
                            "the edited document does not hold the revision the original holds there",
                        ),
                        (false, true) => Some(
                            "the edited document holds a tracked revision there that the original does not",
                        ),
                        (false, false) => None,
                    };
                    if let Some(reason) = held_reason {
                        return Err(Error::Other(format!(
                            "comparison cannot change {}, which holds an existing tracked revision: {reason}",
                            body_location(location, original_content, left)
                        )));
                    }
                    let content_source = original_source
                        .map(|(source, spans, bindings)| {
                            source_fragment(&source[spans[left].clone()], bindings)
                        })
                        .transpose()?;
                    metadata.final_pair = left + 1 == original.body.content.len()
                        && right + 1 == edited.body.content.len()
                        && matches!(original_content, BodyContent::Paragraph(_))
                        && matches!(edited_content, BodyContent::Paragraph(_));
                    let compared = compare_body_content(
                        original_content,
                        edited_content,
                        content_source.as_deref(),
                        &body_location(location, edited_content, right),
                        metadata,
                        diagnostics,
                    );
                    metadata.final_pair = false;
                    compared?
                };
                let owner = match (original_content, edited_content) {
                    (BodyContent::Table(_), BodyContent::Table(_)) => EmittedOwner::KeptTable,
                    (BodyContent::ContentControl(left), BodyContent::ContentControl(right)) => {
                        EmittedOwner::kept_control(left, right, metadata)?
                    }
                    _ => EmittedOwner::of(original_content, edited_content, None, metadata)?,
                };
                output.push((owner, compared));
            }
            (Some(left), None) => {
                let content = &original.body.content[left];
                if held_original.holds(Some(left)) {
                    let place = body_location(location, content, left);
                    return Err(Error::Other(if moves.original[left].is_some() {
                        format!(
                            "comparison cannot move {place}, which holds an existing tracked revision"
                        )
                    } else if carried.original.contains(&left) {
                        format!(
                            "comparison cannot replace {place} whole, because it holds an existing tracked revision"
                        )
                    } else {
                        format!(
                            "comparison cannot delete {place}, which holds an existing tracked revision"
                        )
                    }));
                }
                let move_id = moves.original[left];
                let kind = if move_id.is_some() { "moveFrom" } else { "del" };
                let whole = carried.original.contains(&left);
                if let BodyContent::Paragraph(paragraph) = content
                    && let Some((run, &(first, last, barrier))) = trailing_deleted
                        .iter()
                        .enumerate()
                        .find(|(_, (first, last, _))| (*first..=*last).contains(&position))
                {
                    trailing_paragraph(
                        &mut output,
                        TrailingRun {
                            content,
                            paragraph,
                            kind,
                            move_id,
                            carried: whole,
                            first: position == first,
                            single: first == last || deleted_moves[run].whole,
                            several_moves: deleted_moves[run].several,
                            next_takes_mark,
                            location,
                        },
                        &mut trailing[barrier],
                        &refuse_held_mark,
                        source_bindings,
                        metadata,
                    )?;
                } else if let BodyContent::Paragraph(paragraph) = content
                    && !next_takes_mark
                    && !after_kept_table(&output, kind, location)
                {
                    refuse_held_mark(previous_mark_position(&output, kind))?;
                    let merged = mark_before_final_paragraph(
                        &mut output,
                        kind,
                        move_id,
                        source_bindings,
                        metadata,
                    )?;
                    output.push(final_paragraph(
                        paragraph, kind, move_id, whole, merged, metadata,
                    )?);
                } else if let BodyContent::ContentControl(control) = content
                    && final_control_takes_previous_mark(
                        control,
                        position,
                        &aligned,
                        &output,
                        kind,
                        trailing[barriers.len() - 1].after_table,
                    )
                {
                    refuse_held_mark(previous_mark_position(&output, kind))?;
                    let merged = mark_before_final_paragraph(
                        &mut output,
                        kind,
                        move_id,
                        source_bindings,
                        metadata,
                    )?;
                    output.push((
                        EmittedOwner::of(content, content, Some(kind), metadata)?,
                        marked_control(control, kind, move_id, whole, Some(merged), metadata)?,
                    ));
                } else {
                    output.push(unmatched_body_owner(
                        content, kind, move_id, whole, metadata,
                    )?);
                }
            }
            (None, Some(right)) => {
                let content = &edited.body.content[right];
                if held_edited.holds(Some(right)) {
                    let action = if moves.edited[right].is_some() {
                        "move"
                    } else {
                        "insert"
                    };
                    return Err(Error::Other(format!(
                        "comparison cannot {action} edited {}, which holds a tracked revision that the original does not hold there",
                        body_location(location, content, right)
                    )));
                }
                let move_id = moves.edited[right];
                let kind = if move_id.is_some() { "moveTo" } else { "ins" };
                let whole = carried.edited.contains(&right);
                if let BodyContent::Paragraph(paragraph) = content
                    && let Some((run, &(first, last, barrier))) = trailing_inserted
                        .iter()
                        .enumerate()
                        .find(|(_, (first, last, _))| (*first..=*last).contains(&position))
                {
                    trailing_paragraph(
                        &mut output,
                        TrailingRun {
                            content,
                            paragraph,
                            kind,
                            move_id,
                            carried: whole,
                            first: position == first,
                            single: first == last || inserted_moves[run].whole,
                            several_moves: inserted_moves[run].several,
                            next_takes_mark,
                            location,
                        },
                        &mut trailing[barrier],
                        &refuse_held_mark,
                        source_bindings,
                        metadata,
                    )?;
                } else if let BodyContent::Paragraph(paragraph) = content
                    && !next_takes_mark
                    && !after_kept_table(&output, kind, location)
                {
                    refuse_held_mark(previous_mark_position(&output, kind))?;
                    let merged = mark_before_final_paragraph(
                        &mut output,
                        kind,
                        move_id,
                        source_bindings,
                        metadata,
                    )?;
                    output.push(final_paragraph(
                        paragraph, kind, move_id, whole, merged, metadata,
                    )?);
                } else if let BodyContent::ContentControl(control) = content
                    && final_control_takes_previous_mark(
                        control,
                        position,
                        &aligned,
                        &output,
                        kind,
                        trailing[barriers.len() - 1].after_table,
                    )
                {
                    refuse_held_mark(previous_mark_position(&output, kind))?;
                    let merged = mark_before_final_paragraph(
                        &mut output,
                        kind,
                        move_id,
                        source_bindings,
                        metadata,
                    )?;
                    output.push((
                        EmittedOwner::of(content, content, Some(kind), metadata)?,
                        marked_control(control, kind, move_id, whole, Some(merged), metadata)?,
                    ));
                } else {
                    output.push(unmatched_body_owner(
                        content, kind, move_id, whole, metadata,
                    )?);
                }
            }
            (None, None) => unreachable!(),
        }
        carry_markers(
            &carried_markers,
            position,
            |marker| match aligned[marker] {
                (Some(left), _) => match &original.body.content[left] {
                    BodyContent::RawXml(raw) => Some((0, raw.as_slice())),
                    _ => None,
                },
                (None, Some(right)) => match &edited.body.content[right] {
                    BodyContent::RawXml(raw) => Some((1, raw.as_slice())),
                    _ => None,
                },
                _ => None,
            },
            output.last_mut().map(|(_, xml)| xml),
            item_leaf_mark,
            metadata,
        )?;
        owner_leaves.push(metadata.leaf_publications.split_off(item_leaf_mark));
    }
    let mut output = if let Some((source, spans, bindings)) = original_source {
        let section = if original.body.sect_pr.is_some() {
            direct_word_child_span(source, bindings, b"sectPr")?
        } else {
            None
        };
        interleave_story_source(
            source,
            spans,
            &aligned,
            output,
            section,
            bindings,
            edited_source,
            &mut owner_leaves,
            &mut metadata.leaf_publications,
        )?
    } else {
        let mut result = String::new();
        for ((_, xml), mut leaves) in output.into_iter().zip(owner_leaves) {
            shift_leaf_publications(&mut leaves, result.len() as isize)?;
            metadata.leaf_publications.extend(leaves);
            result.push_str(&xml);
        }
        result
    };
    let same_section_source = held_original
        .section_source
        .as_ref()
        .zip(held_edited.section_source.as_ref())
        .is_some_and(|(original, edited)| original == edited);
    if (held_original.section || held_edited.section)
        && (original.body.sect_pr != edited.body.sect_pr || !same_section_source)
    {
        return Err(Error::Other(format!(
            "comparison cannot change the section properties of {location}, which hold an existing tracked revision"
        )));
    }
    let section_xml = section_properties_xml(
        original.body.sect_pr.as_ref(),
        edited.body.sect_pr.as_ref(),
        "section",
        metadata,
        diagnostics,
    )?;
    let section_xml = if let Some((source, _, bindings)) = original_source {
        let wrapper = source_fragment(&format!("<source>{source}</source>"), bindings)?;
        if let Some(span) = direct_word_element_spans(&wrapper, "sectPr")?.first() {
            if held_original.section {
                wrapper[span.clone()].to_owned()
            } else {
                let raw = source_child(&wrapper, span.clone())?;
                let before = original
                    .body
                    .sect_pr
                    .as_ref()
                    .map(section_property_xml)
                    .transpose()?
                    .unwrap_or_default();
                let current =
                    patch_property_source(&before, &section_xml, Some(&raw), &metadata.ids)?;
                preserve_prior_property_sources(&current, &raw)?
            }
        } else {
            section_xml
        }
    } else {
        section_xml
    };
    output.push_str(&section_xml);
    Ok(output)
}

/// Remove only closure added to a modeled source owner's root when it is
/// published back under identical inherited bindings. Authored declarations,
/// non-declaration attributes and every descendant byte remain untouched.
pub(super) fn retain_source_root_namespaces(
    published: &str,
    source: &str,
    destination: &[(String, String)],
) -> Result<String> {
    let scoped = source_fragment(source, destination)?;
    let mut source_reader = NsReader::from_str(&scoped);
    let (namespace, event) = source_reader
        .read_resolved_event()
        .map_err(|error| Error::Other(error.to_string()))?;
    let (Event::Start(root) | Event::Empty(root)) = event else {
        return Ok(published.to_owned());
    };
    if !matches!(namespace, ResolveResult::Bound(uri) if uri.as_ref() == W_NS.as_bytes())
        || !matches!(
            root.local_name().as_ref(),
            b"p" | b"tbl"
                | b"sdt"
                | b"hyperlink"
                | b"r"
                | b"t"
                | b"delText"
                | b"instrText"
                | b"delInstrText"
                | b"fldChar"
                | b"drawing"
                | b"tab"
                | b"br"
                | b"sym"
                | b"footnoteReference"
                | b"endnoteReference"
                | b"commentReference"
                | b"cr"
                | b"noBreakHyphen"
                | b"softHyphen"
                | b"ptab"
        )
    {
        return Ok(published.to_owned());
    }
    restore_extracted_root(published, source, destination)
}

/// Source-only namespace restoration after an actual retained owner has been
/// established. It does not participate in comparison identity or selection.
pub(super) fn restore_extracted_root(
    published: &str,
    source: &str,
    destination: &[(String, String)],
) -> Result<String> {
    let mut original = Reader::from_str(source);
    let (Event::Start(original) | Event::Empty(original)) = original
        .read_event()
        .map_err(|error| Error::Other(error.to_string()))?
    else {
        return Ok(published.to_owned());
    };
    let authored = declared_prefixes(&original)?;
    let original_scope = source_fragment(source, destination)?;
    let mut qualified_original = NsReader::from_str(&original_scope);
    let (source_namespace, _) = qualified_original
        .read_resolved_event()
        .map_err(|error| Error::Other(error.to_string()))?;
    let source_namespace = match source_namespace {
        ResolveResult::Bound(uri) => Some(uri.as_ref().to_vec()),
        ResolveResult::Unbound => None,
        ResolveResult::Unknown(_) => {
            return Err(Error::Other(
                "retained source root namespace is unresolved".into(),
            ));
        }
    };
    let published_scope = source_fragment(published, destination)?;
    let mut qualified = NsReader::from_str(&published_scope);
    let (namespace, qualified_event) = qualified
        .read_resolved_event()
        .map_err(|error| Error::Other(error.to_string()))?;
    let namespace = match namespace {
        ResolveResult::Bound(uri) => Some(uri.as_ref().to_vec()),
        ResolveResult::Unbound => None,
        ResolveResult::Unknown(_) => {
            return Err(Error::Other(
                "published retained root namespace is unresolved".into(),
            ));
        }
    };
    if namespace != source_namespace
        || !matches!(qualified_event, Event::Start(_) | Event::Empty(_))
    {
        return Ok(published.to_owned());
    }
    let mut reader = Reader::from_str(published);
    let event = reader
        .read_event()
        .map_err(|error| Error::Other(error.to_string()))?;
    let (Event::Start(element) | Event::Empty(element)) = event else {
        return Ok(published.to_owned());
    };
    if element.local_name().as_ref() != element_local_name(source).as_bytes() {
        return Ok(published.to_owned());
    }
    let mut remove = Vec::new();
    for attribute in element.attributes() {
        let attribute = attribute.map_err(|error| Error::Other(error.to_string()))?;
        let name = std::str::from_utf8(attribute.key.as_ref()).map_err(utf8_error)?;
        let prefix = if name == "xmlns" {
            ""
        } else if let Some(prefix) = name.strip_prefix("xmlns:") {
            prefix
        } else {
            continue;
        };
        let value = attribute
            .decoded_and_normalized_value(XmlVersion::Implicit1_0, element.decoder())
            .map_err(|error| Error::Other(error.to_string()))?;
        if authored.contains(prefix)
            || !destination
                .iter()
                .any(|(key, uri)| key == name && uri == value.as_ref())
        {
            continue;
        }
        // The borrowed event retains the exact source slices, including quotes.
        let key = attribute.key.as_ref().as_ptr() as usize - published.as_ptr() as usize;
        let end = attribute.value.as_ptr() as usize - published.as_ptr() as usize
            + attribute.value.len()
            + 1;
        if key == 0
            || end > published.len()
            || !matches!(published.as_bytes()[end - 1], b'\'' | b'"')
        {
            return Err(Error::Other(
                "namespace declaration has no exact source range".into(),
            ));
        }
        let start = if published.as_bytes()[key - 1].is_ascii_whitespace() {
            key - 1
        } else {
            key
        };
        remove.push(start..end);
    }
    let mut output = published.to_owned();
    for range in remove.into_iter().rev() {
        output.replace_range(range, "");
    }
    Ok(output)
}

/// Current pPr and its mark rPr retain their actual owner context. Prior
/// change payloads have different roles and deliberately keep their closure.
pub(super) fn restore_current_property_roots(
    published: &str,
    actual: &str,
    destination: &[(String, String)],
) -> Result<String> {
    let mut output = restore_extracted_root(published, actual, destination)?;
    if element_local_name(actual) == "pPr" {
        let scoped = source_fragment(actual, destination)?;
        if let (Some(source_span), Some(output_span)) = (
            direct_word_element_spans(&scoped, "rPr")?.first(),
            direct_word_element_spans(&output, "rPr")?.first(),
        ) {
            let delta = element_opening(&scoped)?
                .0
                .checked_sub(element_opening(actual)?.0)
                .ok_or_else(|| {
                    Error::Other("property extraction shortened its source root".into())
                })?;
            if scoped[element_opening(&scoped)?.0..] != actual[element_opening(actual)?.0..] {
                return Err(Error::Other(
                    "property extraction changed descendant bytes".into(),
                ));
            }
            let context = root_namespace_bindings(&output, "pPr", destination)?;
            let restored = restore_extracted_root(
                &output[output_span.clone()],
                &actual[source_span.start - delta..source_span.end - delta],
                &context,
            )?;
            output.replace_range(output_span.clone(), &restored);
        }
    }
    Ok(output)
}

fn interleave_story_source(
    source: &str,
    spans: &[Range<usize>],
    aligned: &[(Option<usize>, Option<usize>)],
    output: Vec<(EmittedOwner<'_>, String)>,
    section: Option<Range<usize>>,
    bindings: &[(String, String)],
    edited_source: OriginalBodySource<'_>,
    owner_leaves: &mut [Vec<LeafPublication>],
    publications: &mut Vec<LeafPublication>,
) -> Result<String> {
    if spans.len() != aligned.iter().filter(|(left, _)| left.is_some()).count()
        || aligned.len() != output.len()
    {
        return Err(Error::Other(
            "comparison source spans do not match related-story owners".to_owned(),
        ));
    }
    // The body's own section properties are published after its content.
    // A producer may write content after them (Word reads it as body
    // content): the gap holding them is published without them.
    if let Some(section) = &section
        && spans
            .iter()
            .any(|span| span.start < section.end && section.start < span.end)
    {
        return Err(Error::Other(
            "comparison section properties overlap body content".to_owned(),
        ));
    }
    let gap = |range: Range<usize>| match &section {
        Some(section) if range.start <= section.start && section.end <= range.end => {
            format!(
                "{}{}",
                &source[range.start..section.start],
                &source[section.end..range.end]
            )
        }
        _ => source[range].to_owned(),
    };
    let mut tracked = String::new();
    if let Some(first) = spans.first() {
        tracked.push_str(&gap(0..first.start));
    } else {
        tracked.push_str(&gap(0..source.len()));
    }
    let mut next_original = 0usize;
    for (owner_index, ((left, right), (_, xml))) in aligned.iter().zip(output).enumerate() {
        if let Some(index) = left {
            if *index != next_original {
                return Err(Error::Other(
                    "comparison related-story owner order is not monotonic".to_owned(),
                ));
            }
            if *index > 0 {
                tracked.push_str(&gap(spans[index - 1].end..spans[*index].start));
            }
            next_original += 1;
        }
        if xml.is_empty() {
            // A body-level marker carried into a paragraph beside it.
            continue;
        }
        let template = left
            .map(|index| &source[spans[index].clone()])
            .or_else(|| right.map(|index| &edited_source.0[edited_source.1[index].clone()]));
        let published = if let Some(template) = template {
            retain_source_root_namespaces(&xml, template, bindings)?
        } else {
            xml.clone()
        };
        let delta = element_opening(&published)?.0 as isize - element_opening(&xml)?.0 as isize;
        let mut leaves = std::mem::take(&mut owner_leaves[owner_index]);
        shift_leaf_publications(&mut leaves, tracked.len() as isize + delta)?;
        publications.extend(leaves);
        tracked.push_str(&published);
    }
    if let Some(last) = spans.last() {
        tracked.push_str(&gap(last.end..source.len()));
    }
    Ok(tracked)
}

fn direct_word_child_span(
    xml: &str,
    bindings: &[(String, String)],
    local_name: &[u8],
) -> Result<Option<Range<usize>>> {
    let (wrapped, offset) = story_wrapper(xml, bindings)?;
    let mut reader = NsReader::from_reader(wrapped.as_slice());
    reader.config_mut().trim_text(false);
    let mut depth = 0usize;
    let mut found = None;
    let mut buffer = Vec::new();
    loop {
        let before = reader.buffer_position() as usize;
        let (namespace, event) = reader
            .read_resolved_event_into(&mut buffer)
            .map_err(|error| Error::Other(format!("comparison XML scan failed: {error}")))?;
        let is_word = matches!(
            namespace,
            ResolveResult::Bound(Namespace(uri)) if uri == W_NS.as_bytes()
        );
        let after = (reader.buffer_position() as usize).saturating_sub(offset);
        match event {
            Event::Start(element) => {
                if found.is_none()
                    && depth == 2
                    && is_word
                    && element.local_name().as_ref() == local_name
                {
                    found = Some(before.saturating_sub(offset));
                }
                depth += 1;
            }
            Event::Empty(element)
                if depth == 2 && is_word && element.local_name().as_ref() == local_name =>
            {
                return Ok(Some(before.saturating_sub(offset)..after));
            }
            Event::End(_) => {
                depth = depth.saturating_sub(1);
                if depth == 2
                    && let Some(start) = found
                {
                    return Ok(Some(start..after));
                }
            }
            Event::Eof => return Ok(None),
            _ => {}
        }
        buffer.clear();
    }
}

/// Whether a block control one side alone holds, `position` in `aligned`,
/// ends the story after an emitted paragraph whose mark can carry its
/// change (not a kept control's last paragraph: resolving it would need a
/// paragraph after that control). Its own last mark is then the story's, which Word cannot
/// resolve, so the paragraph before it carries the change instead, as for
/// a final paragraph (see [`marked_control`]).
///
/// Not when the paragraphs before it end a run that a kept table precedes
/// (`after_table`, see [`trailing_paragraph`]): each of them carries its own
/// change, so the control carries its own too, and the resolution removing
/// them all leaves that table ending the body.
fn final_control_takes_previous_mark(
    control: &CT_Sdt,
    position: usize,
    aligned: &[(Option<usize>, Option<usize>)],
    output: &[(EmittedOwner<'_>, String)],
    kind: &str,
    after_table: bool,
) -> bool {
    !after_table
        && position + 1 == aligned.len()
        && matches!(control.content.last(), Some(SdtContent::Paragraph(_)))
        && matches!(
            previous_mark_position(output, kind).map(|position| &output[position].0),
            Some(EmittedOwner::Paragraph { .. })
        )
}

pub(super) fn moved_body_content(
    content: &BodyContent,
    kind: &str,
    id: i64,
    metadata: &mut Metadata<'_>,
) -> Result<String> {
    match content {
        BodyContent::Paragraph(paragraph) => moved_paragraph(paragraph, kind, id, metadata),
        BodyContent::Table(table) => moved_table(table, kind, id, metadata),
        BodyContent::ContentControl(control) => {
            marked_control(control, kind, Some(id), false, None, metadata)
        }
        BodyContent::RawXml(_) => Err(Error::Other(
            "comparison cannot move an opaque body node".to_owned(),
        )),
    }
}

pub(super) fn moved_paragraph(
    paragraph: &CT_P,
    kind: &str,
    id: i64,
    metadata: &mut Metadata<'_>,
) -> Result<String> {
    refuse_moved_markers(paragraph)?;
    let marker = metadata.ids.generated(IdAllocator::marker_with_id(
        kind,
        metadata.author,
        metadata.timestamp,
        id,
    ))?;
    let source = PropertySide::of(paragraph, metadata)?;
    let properties = marked_paragraph_properties_xml(
        &source
            .xml
            .unwrap_or(metadata.ids.generated("<w:pPr/>".to_owned())?),
        &marker,
        &metadata.ids,
    )?;
    let (mut output, closing) = paragraph_shell(metadata.paragraph_source(paragraph))?;
    output.push_str(&properties);
    output.push_str(&second_paragraph_properties(paragraph)?);
    let (children, published) = paragraph_children_xml(paragraph, false, false, metadata)?;
    output.push_str(&crate::revision::tracked_paragraph_children(
        &children,
        false,
        false,
        &published,
        &mut |content| {
            metadata.ids.generated(IdAllocator::revision_with_id(
                kind,
                metadata.author,
                metadata.timestamp,
                content,
                id,
            ))
        },
    )?);
    output.push_str(&closing);
    metadata.ids.generated(output)
}

/// Both ends of a move would hold the paragraph's bookmarks and comment
/// ranges, and each may appear once.
fn refuse_moved_markers(paragraph: &CT_P) -> Result<()> {
    if paragraph.bookmark_markers.is_empty() && paragraph.comment_ranges.is_empty() {
        return Ok(());
    }
    Err(Error::Other(
        "comparison cannot move a paragraph that holds a bookmark or comment range".to_owned(),
    ))
}

pub(super) fn moved_table(
    table: &CT_Tbl,
    kind: &str,
    id: i64,
    metadata: &Metadata<'_>,
) -> Result<String> {
    let source = metadata
        .table_source(table)
        .map(str::to_owned)
        .map_or_else(|| table_xml(table), Ok)?;
    let replacements = table
        .rows
        .iter()
        .map(|row| moved_row(row, kind, id, metadata))
        .collect::<Result<Vec<_>>>()?;
    metadata
        .ids
        .generated(replace_direct_word_elements(&source, "tr", &replacements)?)
}

fn moved_row(row: &CT_Row, kind: &str, id: i64, metadata: &Metadata<'_>) -> Result<String> {
    let marker = metadata.ids.generated(IdAllocator::marker_with_id(
        kind,
        metadata.author,
        metadata.timestamp,
        id,
    ))?;
    let mut xml = metadata
        .row_source(row)
        .map(str::to_owned)
        .map_or_else(|| row_xml(row), Ok)?;
    let properties = direct_word_element_spans(&xml, "trPr")?;
    if let Some(span) = properties.first() {
        let updated = append_word_child(&xml[span.clone()], "trPr", &marker)?;
        xml.replace_range(span.clone(), &updated);
        metadata.ids.generated(xml)
    } else {
        metadata.ids.generated(insert_first_child(
            &xml,
            &metadata
                .ids
                .generated(format!("<w:trPr>{marker}</w:trPr>"))?,
        )?)
    }
}

pub(super) fn body_location(location: &str, content: &BodyContent, index: usize) -> String {
    match content {
        BodyContent::Paragraph(_) => format!("{location}/paragraph[{index}]"),
        BodyContent::Table(_) => format!("{location}/table[{index}]"),
        BodyContent::ContentControl(_) => format!("{location}/content-control[{index}]"),
        BodyContent::RawXml(_) => format!("{location}/raw[{index}]"),
    }
}

/// Where a bookmark marker between two paragraphs that one side alone holds
/// is written: the position in the alignment of the paragraph of that side
/// it goes into, and whether it goes at that paragraph's end.
#[derive(Clone, Copy)]
pub(super) struct CarriedMarker {
    paragraph: usize,
    at_end: bool,
    /// Whether both versions hold the marker (see [`relocate_kept_markers`]).
    shared: bool,
}

/// An owner one side alone holds, as [`carried_markers`] reads it.
pub(super) enum OneSidedOwner<'r> {
    /// A paragraph, and whether it is moved.
    Paragraph(bool),
    /// Markup kept verbatim between paragraphs.
    Raw(&'r [u8]),
    Other,
}

/// For each of the `len` positions of an alignment, where its owner goes
/// when it is a bookmark start or end between two paragraphs (of a body or
/// of a block content control) that one side alone holds, as Google Docs
/// writes the start of each heading's `_Toc` bookmark before the heading.
/// `one_sided` gives the side (0 the original) that alone holds a position,
/// with its owner, and `location` names a position in a refusal.
///
/// No tracked change records a bookmark, and nothing can track a marker
/// between paragraphs. So it goes into the paragraph of the same side after
/// it, at its start, in a revision of its own (see [`carry_markers`]): the
/// resolution that removes that paragraph removes it too, and the other
/// keeps it at the start of the paragraph, which covers the same text. An
/// end with no such paragraph after it goes at the end of the one before
/// it instead. A marker with neither, or beside a moved paragraph, is
/// refused, and so is one of a bookmark that both versions hold (`shared`)
/// when the other one holds that marker inside a paragraph.
pub(super) fn carried_markers<'r>(
    len: usize,
    one_sided: impl Fn(usize) -> Option<(usize, OneSidedOwner<'r>)>,
    shared: &HashSet<i32>,
    location: impl Fn(usize) -> String,
) -> Result<Vec<Option<CarriedMarker>>> {
    // A bookmark marker one side alone holds: its side, whether it starts
    // and its id.
    let marker = |position: usize| match one_sided(position) {
        Some((side, OneSidedOwner::Raw(raw))) => {
            raw_bookmark(raw).map(|(start, id, _)| (side, start, id))
        }
        _ => None,
    };
    let between = (0..len)
        .filter_map(|position| {
            let (side, start, id) = marker(position)?;
            Some((side, start, id?))
        })
        .collect::<HashSet<_>>();
    let mut carried = vec![None; len];
    for (position, slot) in carried.iter_mut().enumerate() {
        let Some((side, start, id)) = marker(position) else {
            continue;
        };
        if id.is_some_and(|id| shared.contains(&id) && !between.contains(&(1 - side, start, id))) {
            return Err(Error::Other(format!(
                "comparison cannot compare the bookmark {} at {}: the other version holds the same bookmark inside a paragraph, and no tracked change records a bookmark marker moved into or out of one",
                if start { "start" } else { "end" },
                location(position)
            )));
        }
        // The paragraph of that side that the markers of that side next to
        // it lead to, when it is neither moved nor paired.
        let paragraph = |mut positions: Box<dyn Iterator<Item = usize>>| {
            positions
                .find(|&other| marker(other).is_none_or(|(other_side, ..)| other_side != side))
                .filter(|&other| {
                    matches!(
                        one_sided(other),
                        Some((other_side, OneSidedOwner::Paragraph(false))) if other_side == side
                    )
                })
        };
        let after = paragraph(Box::new(position + 1..len)).map(|paragraph| CarriedMarker {
            paragraph,
            at_end: false,
            shared: false,
        });
        let before = || {
            (!start)
                .then(|| paragraph(Box::new((0..position).rev())))
                .flatten()
                .map(|paragraph| CarriedMarker {
                    paragraph,
                    at_end: true,
                    shared: false,
                })
        };
        match after.or_else(before).filter(|_| id.is_some()) {
            Some(target) => *slot = Some(target),
            None => {
                let (action, paragraph) = if side == 0 {
                    ("delete", "deleted")
                } else {
                    ("insert", "inserted")
                };
                return Err(Error::Other(format!(
                    "comparison cannot {action} the bookmark {} at {}: no tracked change records a bookmark, and no {paragraph} paragraph beside it, other than a moved one, can hold it",
                    if start { "start" } else { "end" },
                    location(position)
                )));
            }
        }
    }
    Ok(carried)
}

/// Write the bookmark markers [`carried_markers`] puts into the paragraph
/// at `position` of the alignment, `owner` as emitted: the starts after its
/// properties and the ends before it closes, each group in a revision of
/// the side that alone holds them (`raw` gives that side and a marker's
/// source), record their ids, and move the leaf publications from
/// `leaf_mark` on that follow.
pub(super) fn carry_markers<'r>(
    carried: &[Option<CarriedMarker>],
    position: usize,
    raw: impl Fn(usize) -> Option<(usize, &'r [u8])>,
    owner: Option<&mut String>,
    leaf_mark: usize,
    metadata: &mut Metadata<'_>,
) -> Result<()> {
    let (mut starts, mut ends) = (String::new(), String::new());
    // A marker both versions hold goes in as it is, the others in a
    // revision of their side.
    let mut kind = None;
    for (marker, target) in carried.iter().enumerate() {
        let Some(target) = target.filter(|target| target.paragraph == position) else {
            continue;
        };
        let (side, bytes) = raw(marker).ok_or_else(|| {
            Error::Other("comparison lost a bookmark marker it carries".to_owned())
        })?;
        kind = (!target.shared).then_some(if side == 0 { "del" } else { "ins" });
        if let Some((_, Some(id), _)) = raw_bookmark(bytes) {
            for side in if target.shared { 0..2 } else { side..side + 1 } {
                metadata.carried_bookmarks[side].insert(id);
            }
        }
        let xml = std::str::from_utf8(bytes).map_err(utf8_error)?;
        if target.at_end {
            ends.push_str(xml);
        } else {
            starts.push_str(xml);
        }
    }
    if starts.is_empty() && ends.is_empty() {
        return Ok(());
    }
    let refusal = || {
        Error::Other(
            "comparison found no paragraph element to hold a bookmark marker beside it".to_owned(),
        )
    };
    let paragraph = owner.ok_or_else(refusal)?;
    let span = oxoffice_core::xml_element::element_span(paragraph.as_str())?;
    if span.is_self_closing() {
        return Err(refusal());
    }
    let insert = |paragraph: &mut String,
                  at: usize,
                  markers: &str,
                  metadata: &mut Metadata<'_>|
     -> Result<()> {
        let wrapped = match kind {
            Some(kind) => {
                metadata
                    .ids
                    .revision(kind, metadata.author, metadata.timestamp, markers)?
            }
            None => markers.to_owned(),
        };
        paragraph.insert_str(at, &wrapped);
        for leaf in &mut metadata.leaf_publications[leaf_mark..] {
            if leaf.range.start >= at {
                leaf.range.start += wrapped.len();
                leaf.range.end += wrapped.len();
            }
        }
        Ok(())
    };
    if !ends.is_empty() {
        insert(paragraph, span.end_tag.start, &ends, metadata)?;
    }
    if !starts.is_empty() {
        let at = direct_word_element_spans(paragraph, "pPr")?
            .first()
            .map_or(span.start_tag.end, |properties| properties.end);
        insert(paragraph, at, &starts, metadata)?;
    }
    Ok(())
}

/// An owner of an alignment position, as [`relocate_kept_markers`] reads it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AlignedOwner {
    /// A bookmark start or end between paragraphs that both versions hold.
    Marker,
    /// A paragraph that one side alone holds (0 the original), or both.
    Paragraph(Option<usize>),
    /// A table or block content control, likewise.
    Block(Option<usize>),
    /// Anything else, a paragraph both hold with an existing revision
    /// included.
    Other,
}

/// Relocate, in `carried`, each bookmark marker between paragraphs that
/// both versions hold and that ends a run of paragraphs one side alone
/// holds with no paragraph before the run (at the start of the story, or
/// after a table): the paragraph before a marker carries the change of the
/// run before it (see [`trailing_paragraph`]), and there is none. Such a
/// marker, and the markers both hold right after it, go at the start of the
/// paragraph both versions hold after them, which covers the same text,
/// and the run then marks that paragraph as any other. With no such
/// paragraph, the run is refused, unless those markers end the story. `visible` gives the positions of the
/// alignment that `carried` leaves, `owner` reads a position, and
/// `location` names one in a refusal. Returns whether any moved.
pub(super) fn relocate_kept_markers(
    visible: &[usize],
    owner: impl Fn(usize) -> AlignedOwner,
    carried: &mut [Option<CarriedMarker>],
    location: impl Fn(usize) -> String,
) -> Result<bool> {
    let owner = |index: usize| owner(visible[index]);
    let mut relocated = false;
    let mut barrier = 0;
    while barrier < visible.len() {
        if owner(barrier) != AlignedOwner::Marker {
            barrier += 1;
            continue;
        }
        // The side whose run before the marker has no paragraph before it.
        let orphan = (0..2).find(|&side| {
            let mut start = barrier;
            let mut paragraphs = false;
            while start > 0 {
                match owner(start - 1) {
                    AlignedOwner::Paragraph(Some(other)) if other == side => paragraphs = true,
                    AlignedOwner::Block(Some(other)) if other == side => {}
                    _ => break,
                }
                start -= 1;
            }
            paragraphs && !(start > 0 && matches!(owner(start - 1), AlignedOwner::Paragraph(_)))
        });
        let mut target = barrier + 1;
        while target < visible.len() && owner(target) == AlignedOwner::Marker {
            target += 1;
        }
        // Markers that end the story end the run as the end of the story
        // does, which [`trailing_paragraph`] writes.
        if let Some(side) = orphan
            && target < visible.len()
        {
            if owner(target) != AlignedOwner::Paragraph(None) {
                return Err(Error::Other(format!(
                    "comparison cannot {} the paragraphs before the bookmark marker at {}: no paragraph before them can take their change, and no paragraph both versions hold follows the marker",
                    if side == 0 { "delete" } else { "insert" },
                    location(visible[barrier])
                )));
            }
            for index in barrier..target {
                carried[visible[index]] = Some(CarriedMarker {
                    paragraph: visible[target],
                    at_end: false,
                    shared: true,
                });
            }
            relocated = true;
        }
        barrier = target;
    }
    Ok(relocated)
}
