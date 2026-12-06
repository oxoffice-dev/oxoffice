//! Pairing moved content, and the comment replies a comparison cannot carry.

use super::*;

/// Pair each deleted owner with an equal inserted one as a move, except the
/// `unmovable` owners of each side.
pub(super) fn pair_moves(
    aligned: &[(Option<usize>, Option<usize>)],
    original: &[String],
    edited: &[String],
    unmovable: [HashSet<usize>; 2],
    ids: &mut IdAllocator,
) -> Result<MovePairs> {
    let mut pairs = MovePairs {
        original: vec![None; original.len()],
        edited: vec![None; edited.len()],
    };
    let unmatched_edited = aligned
        .iter()
        .filter_map(|(left, right)| left.is_none().then_some(*right).flatten())
        .filter(|right| !unmovable[1].contains(right))
        .collect::<Vec<_>>();
    for left in aligned
        .iter()
        .filter_map(|(left, right)| right.is_none().then_some(*left).flatten())
        .filter(|left| !unmovable[0].contains(left))
    {
        let Some(right) = unmatched_edited
            .iter()
            .copied()
            .find(|right| pairs.edited[*right].is_none() && original[left] == edited[*right])
        else {
            continue;
        };
        let id = ids.allocate()?;
        pairs.original[left] = Some(id);
        pairs.edited[right] = Some(id);
    }
    Ok(pairs)
}

/// Give the moved paragraphs that end a run of owners one side alone holds
/// at the end of the body (`run`, see [`trailing_paragraphs`]) one move id
/// when they also follow each other in order on the other side, as Word
/// moves a selection of paragraphs. `side` gives the run's index on that
/// side, and `edited` names the side. Paragraphs moved from separate places
/// keep their own moves: each carries it on the mark before its text (see
/// [`trailing_paragraph`]).
pub(super) fn share_trailing_move(
    aligned: &[(Option<usize>, Option<usize>)],
    run: Option<(usize, usize)>,
    side: impl Fn((Option<usize>, Option<usize>)) -> Option<usize>,
    content: &[BodyContent],
    moves: &mut MovePairs,
    edited: bool,
) {
    let Some((first, last)) = run else {
        return;
    };
    let (own, other) = if edited {
        (&mut moves.edited, &mut moves.original)
    } else {
        (&mut moves.original, &mut moves.edited)
    };
    let source = |own: &[Option<i32>], index: usize| {
        own[index].and_then(|id| other.iter().position(|other| *other == Some(id)))
    };
    let mut block = Vec::<usize>::new();
    for position in (first..=last).rev() {
        let Some(index) = side(aligned[position]).filter(|index| {
            matches!(content[*index], BodyContent::Paragraph(_)) && own[*index].is_some()
        }) else {
            break;
        };
        if let Some(&after) = block.last()
            && source(own, index).map(|source| source + 1) != source(own, after)
        {
            break;
        }
        block.push(index);
    }
    if let Some(shared) = block.last().and_then(|index| own[*index]) {
        for index in &block {
            if let Some(old) = own[*index].filter(|old| *old != shared) {
                rename_move(own, other, old, Some(shared));
            }
        }
    }
}

/// Whether the owner at `position` in `aligned` is a table or block control
/// that only the `edited` side (or only the original) holds, which splits
/// the run that ends the body (see [`trailing_paragraph`]). A block control
/// ending the body with a paragraph, right after a paragraph of that side,
/// does not: it ends the run as a final paragraph does, its change on the
/// mark before it (see `final_control_takes_previous_mark`).
pub(super) fn splits_run(
    aligned: &[(Option<usize>, Option<usize>)],
    contents: [&[BodyContent]; 2],
    position: usize,
    edited: bool,
) -> bool {
    let owner = |position: usize| match aligned[position] {
        (None, Some(right)) if edited => contents[1].get(right),
        (Some(left), None) if !edited => contents[0].get(left),
        _ => None,
    };
    match owner(position) {
        Some(BodyContent::Table(_)) => true,
        Some(BodyContent::ContentControl(control)) => {
            !(position + 1 == aligned.len()
                && matches!(control.content.last(), Some(SdtContent::Paragraph(_)))
                && position
                    .checked_sub(1)
                    .and_then(owner)
                    .is_some_and(|before| matches!(before, BodyContent::Paragraph(_))))
        }
        _ => false,
    }
}

/// Write the move of the second of the run's last paragraphs, those after
/// its last table or block control (see [`trailing_paragraph`]), as a
/// deletion and an insertion, when the first is moved by another move and
/// they follow a table or block control: no mark before them can carry
/// anything, so the first carries its move on its own mark, where the
/// second one's change goes too, and a mark holds one move marker of a
/// kind. A Word move is one range on each side, so the two are not merged
/// into one. `contents` are the original's and the edited version's body
/// owners, and `edited` names the run's side.
pub(super) fn unpair_moves_on_one_mark(
    aligned: &[(Option<usize>, Option<usize>)],
    run: Option<(usize, usize)>,
    contents: [&[BodyContent]; 2],
    moves: &mut MovePairs,
    edited: bool,
) {
    let Some((first, last)) = run else {
        return;
    };
    let [original, edited_content] = contents;
    let run_index = |position: usize| match aligned[position] {
        (None, Some(right)) if edited => Some(right),
        (Some(left), None) if !edited => Some(left),
        _ => None,
    };
    let splits = |position: usize| splits_run(aligned, contents, position, edited);
    // A run that ends with a table or control has no last paragraphs.
    if (last + 1..aligned.len()).any(splits) {
        return;
    }
    let start = (first..=last)
        .rev()
        .take_while(|position| !splits(*position))
        .last()
        .unwrap_or(first);
    let ends_with_paragraph =
        |control: &CT_Sdt| matches!(control.content.last(), Some(SdtContent::Paragraph(_)));
    let after_table = start > first
        || first.checked_sub(1).is_some_and(|before| {
            splits(before)
                || match aligned[before] {
                    (Some(left), Some(right)) => match (&original[left], &edited_content[right]) {
                        (BodyContent::Table(_), BodyContent::Table(_)) => true,
                        (BodyContent::ContentControl(left), BodyContent::ContentControl(right)) => {
                            !(ends_with_paragraph(left) && ends_with_paragraph(right))
                        }
                        _ => false,
                    },
                    (Some(index), None) => matches!(
                        original[index],
                        BodyContent::Table(_) | BodyContent::ContentControl(_)
                    ),
                    (None, Some(index)) => matches!(
                        edited_content[index],
                        BodyContent::Table(_) | BodyContent::ContentControl(_)
                    ),
                    (None, None) => false,
                }
        });
    if !after_table || start == last {
        return;
    }
    let (Some(first), Some(second)) = (run_index(start), run_index(start + 1)) else {
        return;
    };
    let (own, other) = if edited {
        (&mut moves.edited, &mut moves.original)
    } else {
        (&mut moves.original, &mut moves.edited)
    };
    if let (Some(kept), Some(unpaired)) = (own[first], own[second])
        && kept != unpaired
    {
        rename_move(own, other, unpaired, None);
    }
}

/// Rename the move `old` to `new` on both sides, or write it as a deletion
/// and an insertion when `new` is `None`.
fn rename_move(own: &mut [Option<i32>], other: &mut [Option<i32>], old: i32, new: Option<i32>) {
    for id in own.iter_mut().chain(other.iter_mut()) {
        if *id == Some(old) {
            *id = new;
        }
    }
}

/// Enforce the same whole-owner law on the authored reply-copy producer.
fn refuse_changed_reply_held_owners(
    original: &Document,
    replay: &Document,
    stories: &[StoryPart],
) -> Result<()> {
    fn inner(
        left: &str,
        right: &str,
        left_bindings: &NamespaceBindings,
        right_bindings: &NamespaceBindings,
        location: &str,
    ) -> Result<()> {
        let left_spans = story_content_spans(left, left_bindings)?;
        let right_spans = story_content_spans(right, right_bindings)?;
        let held_left = HeldRevisions::of(left, &left_spans, left_bindings, true)?;
        let held_right = HeldRevisions::of(right, &right_spans, right_bindings, true)?;
        if !held_left
            .owners
            .iter()
            .chain(&held_right.owners)
            .any(|held| *held)
            && !held_left.section
            && !held_right.section
        {
            return Ok(());
        }
        let left_model = story_document(left, left_bindings)?;
        let right_model = story_document(right, right_bindings)?;
        if left_spans.len() != left_model.body.content.len()
            || right_spans.len() != right_model.body.content.len()
        {
            return Err(Error::Other(format!(
                "comparison could not correlate held reply owners at {location}"
            )));
        }
        for index in 0..held_left.owners.len().max(held_right.owners.len()) {
            if !held_left.holds(Some(index)) && !held_right.holds(Some(index)) {
                continue;
            }
            let left_owner = left_model.body.content.get(index);
            let right_owner = right_model.body.content.get(index);
            // The replay changes only the selected graph. Unrelated held
            // owners must stay the same owner, read as the compare path
            // reads one.
            if let Some((left_owner, right_owner)) = left_owner.zip(right_owner)
                && index < left_spans.len()
                && index < right_spans.len()
                && same_held_owner(
                    left_owner == right_owner,
                    held_left.same_owner_source(index, &held_right, index),
                    || {
                        same_owner_tree(
                            Some((left, &left_spans, left_bindings)),
                            index,
                            (right, &right_spans, right_bindings),
                            index,
                        )
                    },
                    || same_written_owner(left_owner, right_owner, left_bindings, right_bindings),
                )?
            {
                continue;
            }
            let owner_location = left_owner.or(right_owner).map_or_else(
                || format!("{location}/owner[{index}]"),
                |owner| body_location(location, owner, index),
            );
            return Err(Error::Other(format!(
                "comparison cannot change {owner_location}, which holds an existing tracked revision: the reply graph changes it"
            )));
        }
        if (held_left.section || held_right.section)
            && (left_model.body.sect_pr != right_model.body.sect_pr
                || !held_left
                    .section_source
                    .as_ref()
                    .zip(held_right.section_source.as_ref())
                    .is_some_and(|(left, right)| left == right))
        {
            return Err(Error::Other(format!(
                "comparison cannot change {location}/section, which holds an existing tracked revision: the reply graph changes it"
            )));
        }
        Ok(())
    }
    fn part(left: &[u8], right: &[u8], kind: ComparisonStoryKind, location: &str) -> Result<()> {
        if left == right {
            return Ok(());
        }
        let left = std::str::from_utf8(left).map_err(utf8_error)?;
        let right = std::str::from_utf8(right).map_err(utf8_error)?;
        if kind == ComparisonStoryKind::Main {
            let (a, a_bindings) = main_body_source(left.as_bytes())?;
            let (b, b_bindings) = main_body_source(right.as_bytes())?;
            return inner(&left[a], &right[b], &a_bindings, &b_bindings, location);
        }
        let a_bindings = root_namespace_bindings(left, kind.root_local(), &[])?;
        let b_bindings = root_namespace_bindings(right, kind.root_local(), &[])?;
        if let Some(local) = kind.owner_local() {
            let a = direct_word_element_spans(left, local)?;
            let b = direct_word_element_spans(right, local)?;
            if a.len() != b.len() {
                return Err(Error::Other(format!(
                    "comparison held reply story shell count changed at {location}"
                )));
            }
            for (index, (a, b)) in a.iter().zip(&b).enumerate() {
                let a = &left[a.clone()];
                let b = &right[b.clone()];
                let a_inner = element_inner_range_any_prefix(a, local)?;
                let b_inner = element_inner_range_any_prefix(b, local)?;
                let a_context = root_namespace_bindings(a, local, &a_bindings)?;
                let b_context = root_namespace_bindings(b, local, &b_bindings)?;
                inner(
                    &a[a_inner],
                    &b[b_inner],
                    &a_context,
                    &b_context,
                    &format!("{location}/{local}[{index}]"),
                )?;
            }
            Ok(())
        } else {
            let a = root_inner_range(left, kind.root_local())?;
            let b = root_inner_range(right, kind.root_local())?;
            inner(&left[a], &right[b], &a_bindings, &b_bindings, location)
        }
    }
    let left = original
        .package
        .get_part(&original.doc_part_name)
        .ok_or_else(|| Error::Other("comparison reply source has no main part".into()))?;
    let right = replay
        .package
        .get_part(&replay.doc_part_name)
        .ok_or_else(|| Error::Other("comparison reply replay has no main part".into()))?;
    part(left, right, ComparisonStoryKind::Main, "body")?;
    for story in stories {
        part(
            story_xml(original, story)?,
            story_xml(replay, story)?,
            story.kind,
            &format!("{}:{}", story.kind.label(), story.part_name),
        )?;
    }
    Ok(())
}

/// Prove a graph-only reply addition through the existing authoring owner.
/// Replaying on a staged original includes its required parent paraId and MC
/// preparation, without inventing another metadata-normalization policy.
pub(super) fn crossing_reply_additions(
    original: &Document,
    edited: &Document,
    options: &ComparisonOptions,
) -> Result<Option<(Vec<i32>, Document)>> {
    let old = original.comments();
    let new = edited.comments();
    let added = new
        .iter()
        .filter(|comment| !old.iter().any(|old| old.id() == comment.id()))
        .collect::<Vec<_>>();
    if added.is_empty()
        || old
            .iter()
            .any(|comment| !new.iter().any(|new| new.id() == comment.id()))
    {
        return Ok(None);
    }
    let mut replay = original.clone_for_staging();
    for comment in &added {
        let (Some(parent), Some(author)) = (comment.parent_id(), comment.author()) else {
            return Ok(None);
        };
        let id = match replay.reply_to_with_initials(
            parent,
            author,
            comment.initials(),
            &comment.text(),
            // Replay the edited reply's own date, or none when it had none.
            comment
                .date()
                .map_or(crate::CommentDate::Undated, crate::CommentDate::At),
        ) {
            Ok(id) => id,
            Err(_) => return Ok(None),
        };
        if id != comment.id() {
            return Ok(None);
        }
    }
    let replay = comparison_input(&replay)?;
    let replay_comments = comment_snapshot(&replay)?;
    let edited_comments = comment_snapshot(edited)?;
    if !comment_snapshots_match(&replay_comments, &edited_comments)?
        || !extended_comment_snapshots_match(&replay_comments, &edited_comments)
        || !comment_package_links_match(&replay_comments, &edited_comments)
    {
        return Ok(None);
    }
    let stories = story_parts_with_options(&replay, options)?
        .into_iter()
        .filter(|story| story.kind != ComparisonStoryKind::Comment)
        .collect::<Vec<_>>();
    let other_stories = story_parts_with_options(edited, options)?
        .into_iter()
        .filter(|story| story.kind != ComparisonStoryKind::Comment)
        .collect::<Vec<_>>();
    if stories != other_stories {
        return Ok(None);
    }
    let markers = comparison_text_box_markers(&replay, edited, &stories, options)?;
    if normalized_package(&replay, &stories, options, &markers)?
        != normalized_package(edited, &other_stories, options, &markers)?
    {
        return Ok(None);
    }
    refuse_changed_reply_held_owners(original, &replay, &stories)?;
    Ok(Some((
        added.into_iter().map(|comment| comment.id()).collect(),
        replay,
    )))
}

/// `xml`, a compared main part, with each move the comparison wrote (its
/// ids `written`) in Word's shape (Word checks W6 and W7): every element of
/// it takes an id of its own, and each side is covered by a range, the two
/// ranges named alike. Without them Word reads a deletion and an insertion
/// (F3, and the trailing-moves oracle).
///
/// A range holds the move's wrappers and the paragraph marks that carry
/// it, and no other move's: it starts in its first paragraph after the
/// properties (before a table), or, when its first mark is the one before
/// its text (a move at the body's end, see `trailing_paragraph`), at the
/// end of that paragraph, as Word reads it as a move (W6); it ends at body
/// level after its last block, or inside that block's paragraph when the
/// mark there carries no part of it.
pub(super) fn name_moves(
    xml: &[u8],
    written: impl Fn(i32) -> bool,
    ids: &mut IdAllocator,
) -> Result<Vec<u8>> {
    let tree = crate::revision::XmlTree::parse(xml)?;
    let elements = &tree.elements;
    // Each written move, by id: its elements on each side, in order.
    let mut moves: BTreeMap<i32, [Vec<usize>; 2]> = BTreeMap::new();
    for (index, element) in elements.iter().enumerate() {
        let side = match (element.word, element.local.as_str()) {
            (true, "moveFrom") => 0,
            (true, "moveTo") => 1,
            _ => continue,
        };
        if let Some(metadata) = element
            .revision
            .as_ref()
            .filter(|metadata| written(metadata.id))
        {
            moves.entry(metadata.id).or_default()[side].push(index);
        }
    }
    // The block of the body an element is in.
    let block = |mut index: usize| -> Option<usize> {
        while let Some(parent) = elements[index].parent {
            if elements[parent].word && elements[parent].local == "body" {
                return Some(index);
            }
            index = parent;
        }
        None
    };
    // The paragraph whose mark `index` marks, and where the resolver places
    // a part: a mark at its paragraph's end, any other at its start.
    let paragraph_of_mark = |index: usize| -> Option<usize> {
        let parent = |at: usize, local: &str| {
            elements[at]
                .parent
                .filter(|&parent| elements[parent].word && elements[parent].local == local)
        };
        parent(parent(parent(index, "rPr")?, "pPr")?, "p")
    };
    let position = |part: usize| {
        paragraph_of_mark(part).map_or(elements[part].start, |paragraph| elements[paragraph].end)
    };
    let inside = |index: usize, ancestor: usize| {
        let mut current = elements[index].parent;
        while let Some(at) = current {
            if at == ancestor {
                return true;
            }
            current = elements[at].parent;
        }
        false
    };
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for (id, sides) in moves {
        if sides.iter().any(Vec::is_empty) {
            continue;
        }
        let ranges = [ids.allocate()?, ids.allocate()?];
        let name = format!("move{}", ranges[0]);
        for (side, parts) in sides.iter().enumerate() {
            let kind = ["moveFrom", "moveTo"][side];
            // Every element but the first of the move takes an id of its own.
            for &part in &parts[usize::from(side == 0)..] {
                let element = &elements[part];
                let open = std::str::from_utf8(&xml[element.start..element.open_end])
                    .map_err(utf8_error)?;
                let attribute = format!(
                    r#" {}id=""#,
                    &element.name[..element.name.len() - element.local.len()]
                );
                let at = open
                    .find(&attribute)
                    .map(|at| element.start + at + attribute.len())
                    .ok_or_else(|| Error::Other("a written move part has no id".into()))?;
                edits.push((at..at + id.to_string().len(), ids.allocate()?.to_string()));
            }
            let first = parts.iter().copied().min_by_key(|&part| position(part));
            let last = parts.iter().copied().max_by_key(|&part| position(part));
            let (first, last) = (
                first.expect("a move side has parts"),
                last.expect("a move side has parts"),
            );
            let (Some(first_block), Some(last_block)) = (block(first), block(last)) else {
                return Err(Error::Other(
                    "a written move part lies outside the body".into(),
                ));
            };
            let metadata = elements[parts[0]]
                .revision
                .as_ref()
                .expect("a move part is a revision");
            let date = metadata.timestamp.as_deref().map_or(String::new(), |date| {
                format!(r#" w:date="{}""#, quick_xml::escape::escape(date))
            });
            let start = format!(
                r#"<w:{kind}RangeStart w:id="{}" w:author="{}"{date} w:name="{name}"/>"#,
                ranges[side],
                quick_xml::escape::escape(&metadata.author)
            );
            let holds_text = |paragraph: usize| {
                parts
                    .iter()
                    .any(|&part| paragraph_of_mark(part).is_none() && inside(part, paragraph))
            };
            let at = match paragraph_of_mark(first) {
                Some(paragraph) if !holds_text(paragraph) => elements[paragraph].close_start,
                _ => {
                    let first_element = &elements[first_block];
                    match first_element.local.as_str() {
                        "p" => first_element
                            .children
                            .iter()
                            .find(|child| {
                                elements[**child].word && elements[**child].local == "pPr"
                            })
                            .map_or(first_element.open_end, |properties| {
                                elements[*properties].end
                            }),
                        _ => first_element.start,
                    }
                }
            };
            edits.push((at..at, start));
            let last_element = &elements[last_block];
            let end = if last_element.word
                && last_element.local == "p"
                && !parts
                    .iter()
                    .any(|&part| paragraph_of_mark(part) == Some(last_block))
            {
                last_element.close_start
            } else {
                last_element.end
            };
            edits.push((
                end..end,
                format!(r#"<w:{kind}RangeEnd w:id="{}"/>"#, ranges[side]),
            ));
        }
    }
    if edits.is_empty() {
        return Ok(xml.to_vec());
    }
    edits.sort_by_key(|(range, _)| range.start);
    let mut output = Vec::with_capacity(xml.len() + edits.len() * 96);
    let mut copied = 0;
    for (range, text) in edits {
        output.extend_from_slice(&xml[copied..range.start]);
        output.extend_from_slice(text.as_bytes());
        copied = range.end;
    }
    output.extend_from_slice(&xml[copied..]);
    Ok(output)
}
