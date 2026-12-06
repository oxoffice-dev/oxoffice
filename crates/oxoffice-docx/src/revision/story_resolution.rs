//! Resolving the changes of one story's XML, with the source ranges that stay.

use super::*;

pub(crate) fn resolve_story_xml(
    source: &[u8],
    resolution: Resolution,
    scope: RevisionScope<'_>,
) -> Result<(Vec<u8>, usize)> {
    let (output, count, _) = resolve_story_xml_with_leaf_ranges(source, resolution, scope, &[])?;
    Ok((output, count))
}

/// Resolve revision `id` in a main part that holds one direct body
/// paragraph (`Document::body_block_in_frame`), as the main part's route
/// renders a whole main part, with no note custody pair: the part and the
/// number of revision elements resolved. The caller proved with
/// [`body_paragraph_resolves_alone`] that the paragraph resolves alone.
pub(crate) fn resolve_body_paragraph_alone(
    xml: &[u8],
    resolution: Resolution,
    id: i32,
) -> Result<(Vec<u8>, usize)> {
    let tree = XmlTree::parse(xml)?;
    let (output, count, _) =
        render_with_source_ranges(&tree, resolution, RevisionScope::Id(id), Vec::new())?;
    Ok((output, count))
}

/// Whether resolving revision `id` in the one direct body paragraph of the
/// main part `xml` (`Document::body_block_in_frame`) reads and changes that
/// paragraph alone, so that it gives the paragraph the whole main part's
/// route gives it, and nothing else changes:
///
/// - no paragraph mark carries a revision of `id`: removing a mark joins
///   the paragraph with the next one;
/// - it holds no section properties, no comment range mark or reference
///   (a comment whose marks go is removed with them), no footnote or
///   endnote reference and no comparison custody pair (note custody), and
///   no field character, field instruction or simple field (a field may
///   cross into another paragraph, and its carriage is checked across the
///   part).
///
/// The checks read the whole paragraph, revised or not, and the stories it
/// holds (text boxes): they keep the route conservative.
pub(crate) fn body_paragraph_resolves_alone(xml: &[u8], id: i32) -> Result<bool> {
    let tree = XmlTree::parse(xml)?;
    let word_child = |parent: usize, local: &str| {
        tree.elements[parent]
            .children
            .iter()
            .copied()
            .filter(|child| tree.elements[*child].word && tree.elements[*child].local == local)
            .collect::<Vec<_>>()
    };
    let [body] = word_child(tree.root, "body")[..] else {
        return Ok(false);
    };
    let owners = tree.elements[body]
        .children
        .iter()
        .copied()
        .filter(|child| tree.story_owner(*child))
        .collect::<Vec<_>>();
    let [paragraph] = owners[..] else {
        return Ok(false);
    };
    if tree.elements[paragraph].local != "p" {
        return Ok(false);
    }
    let span = tree.elements[paragraph].start..tree.elements[paragraph].end;
    let id = id.to_string();
    for (index, element) in tree.elements.iter().enumerate() {
        if !span.contains(&element.start) {
            continue;
        }
        if element.word
            && matches!(
                element.local.as_str(),
                "sectPr"
                    | "commentRangeStart"
                    | "commentRangeEnd"
                    | "commentReference"
                    | "footnoteReference"
                    | "endnoteReference"
                    | "fldChar"
                    | "instrText"
                    | "fldSimple"
                    | "moveFromRangeStart"
                    | "moveFromRangeEnd"
                    | "moveToRangeStart"
                    | "moveToRangeEnd"
            )
        {
            return Ok(false);
        }
        if element.word
            && element.local == "bookmarkStart"
            && tree
                .word_attribute(index, "name")?
                .is_some_and(|name| name.starts_with("_rdocxCmpNote"))
        {
            return Ok(false);
        }
        // A revision of the paragraph mark: a revision element of `id` in
        // the run properties of the paragraph's properties.
        if is_revision_local(&element.local)
            && tree
                .element_id(index)
                .is_some_and(|value| value.trim() == id)
            && element.parent.is_some_and(|properties| {
                let properties = &tree.elements[properties];
                properties.local == "rPr"
                    && properties
                        .parent
                        .is_some_and(|owner| tree.elements[owner].local == "pPr")
            })
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Transport positively associated whole text leaves through the actual resolver.
/// Indices are local source occurrences. No output correspondence is discovered.
pub(crate) fn resolve_story_xml_with_leaf_ranges(
    source: &[u8],
    resolution: Resolution,
    scope: RevisionScope<'_>,
    leaves: &[Range<usize>],
) -> Result<ResolvedStoryLeaves> {
    let mut tree = XmlTree::parse(source)?;
    tree.qualify_note_revisions()?;
    let mut selected = Vec::with_capacity(leaves.len());
    let mut previous_end = 0;
    for range in leaves {
        if range.start >= range.end || range.end > source.len() || range.start < previous_end {
            return Err(Error::Other(
                "invalid or overlapping comparison leaf ranges".into(),
            ));
        }
        let index = tree
            .elements
            .iter()
            .position(|element| element.start == range.start && element.end == range.end)
            .ok_or_else(|| {
                Error::Other("comparison leaf range is not a whole source element".into())
            })?;
        let element = &tree.elements[index];
        if !element.word
            || !matches!(element.local.as_str(), "t" | "delText")
            || !element.children.is_empty()
            || !element.parent.is_some_and(|parent| {
                tree.elements[parent].word && tree.elements[parent].local == "r"
            })
        {
            return Err(Error::Other(
                "comparison range has no qualified text-leaf owner".into(),
            ));
        }
        selected.push(index);
        previous_end = range.end;
    }
    render_with_source_ranges(&tree, resolution, scope, selected)
}

/// Transport a positively proved complete field publication, using the actual
/// renderer's ordinary-element hooks after descendant and namespace changes.
pub(crate) fn resolve_story_xml_with_publication_roots(
    source: &[u8],
    resolution: Resolution,
    scope: RevisionScope<'_>,
    publication: i32,
    roots: &[Range<usize>],
) -> Result<ResolvedStoryLeaves> {
    let mut tree = XmlTree::parse(source)?;
    tree.qualify_note_revisions()?;
    let selected = publication_root_indices(&tree, resolution, &scope, publication, roots)?;
    render_with_source_ranges(&tree, resolution, scope, selected)
}

/// [`resolve_story_xml_with_publication_roots`] for several publications of
/// one part in one resolution: the ranges of each one's roots, in order.
pub(crate) fn resolve_story_xml_with_publications(
    source: &[u8],
    resolution: Resolution,
    scope: RevisionScope<'_>,
    publications: &[(i32, Vec<Range<usize>>)],
) -> Result<ResolvedPublications> {
    let mut tree = XmlTree::parse(source)?;
    tree.qualify_note_revisions()?;
    let mut selected = Vec::new();
    for (publication, roots) in publications {
        selected.extend(publication_root_indices(
            &tree,
            resolution,
            &scope,
            *publication,
            roots,
        )?);
    }
    let (output, _, mut ranges) = render_with_source_ranges(&tree, resolution, scope, selected)?;
    let mut split = Vec::with_capacity(publications.len());
    for (_, roots) in publications.iter().rev() {
        split.push(ranges.split_off(ranges.len() - roots.len()));
    }
    split.reverse();
    Ok((output, split))
}

pub(super) fn publication_root_indices(
    tree: &XmlTree<'_>,
    resolution: Resolution,
    scope: &RevisionScope<'_>,
    publication: i32,
    roots: &[Range<usize>],
) -> Result<Vec<usize>> {
    let source = tree.source;
    let mut selected = Vec::with_capacity(roots.len());
    let mut previous = 0usize;
    let mut parent = None;
    for range in roots {
        if range.start >= range.end || range.end > source.len() || range.start < previous {
            return Err(Error::Other(
                "invalid or overlapping publication roots".into(),
            ));
        }
        let index = tree
            .elements
            .iter()
            .position(|element| element.start == range.start && element.end == range.end)
            .ok_or_else(|| {
                Error::Other("publication root is not a complete actual element".into())
            })?;
        let element = &tree.elements[index];
        if !element.word
            || !matches!(
                element.local.as_str(),
                "r" | "sdt"
                    | "customXml"
                    | "smartTag"
                    | "dir"
                    | "bdo"
                    | "proofErr"
                    | "permStart"
                    | "permEnd"
                    | "bookmarkStart"
                    | "bookmarkEnd"
                    | "commentRangeStart"
                    | "commentRangeEnd"
                    | "moveFromRangeStart"
                    | "moveFromRangeEnd"
                    | "moveToRangeStart"
                    | "moveToRangeEnd"
                    | "customXmlInsRangeStart"
                    | "customXmlInsRangeEnd"
                    | "customXmlDelRangeStart"
                    | "customXmlDelRangeEnd"
                    | "customXmlMoveFromRangeStart"
                    | "customXmlMoveFromRangeEnd"
                    | "customXmlMoveToRangeStart"
                    | "customXmlMoveToRangeEnd"
            )
        {
            return Err(Error::Other(
                "publication root has no qualified ordinary run-content owner".into(),
            ));
        }
        let actual_parent = element
            .parent
            .ok_or_else(|| Error::Other("publication root lacks a revision owner".into()))?;
        if parent.is_some_and(|parent| parent != actual_parent) {
            return Err(Error::Other(
                "publication roots cross actual revision owners".into(),
            ));
        }
        let metadata = tree.elements[actual_parent]
            .revision
            .as_ref()
            .ok_or_else(|| Error::Other("publication parent is not a modeled revision".into()))?;
        if metadata.id != publication
            || !scope.matches(metadata)
            || !keeps_content(resolution, metadata.kind)
            || !matches!(
                metadata.kind,
                RevisionKind::Insertion | RevisionKind::Deletion
            )
        {
            return Err(Error::Other(
                "publication root belongs to another or discarded revision".into(),
            ));
        }
        parent = Some(actual_parent);
        selected.push(index);
        previous = range.end;
    }
    let parent =
        parent.ok_or_else(|| Error::Other("field publication has no actual roots".into()))?;
    if selected != tree.elements[parent].children {
        return Err(Error::Other(
            "publication root coverage omits or duplicates an actual member".into(),
        ));
    }
    let trivia = |bytes: &[u8]| {
        bytes
            .iter()
            .all(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
    };
    let mut cursor = tree.elements[parent].open_end;
    for index in &selected {
        let element = &tree.elements[*index];
        if !trivia(&source[cursor..element.start]) {
            return Err(Error::Other(
                "publication root gaps contain independent source".into(),
            ));
        }
        cursor = element.end;
    }
    if !trivia(&source[cursor..tree.elements[parent].close_start]) {
        return Err(Error::Other(
            "publication has independent trailing source".into(),
        ));
    }
    fn marker(tree: &XmlTree<'_>, index: usize) -> Result<String> {
        let element = &tree.elements[index];
        let scope = tree
            .source_scope(index)
            .into_iter()
            .collect::<HashMap<_, _>>();
        let mut reader = Reader::from_reader(&tree.source[element.start..element.end]);
        let (Event::Start(root) | Event::Empty(root)) = reader.read_event().map_err(xml_error)?
        else {
            return Err(Error::Other("field marker is missing".into()));
        };
        let mut kind = None;
        for attribute in root.attributes() {
            let attribute = attribute.map_err(|error| Error::Other(error.to_string()))?;
            let key = std::str::from_utf8(attribute.key.as_ref())
                .map_err(|error| Error::Other(error.to_string()))?;
            if let Some((prefix, local)) = key.split_once(':')
                && scope.get(prefix).is_some_and(|uri| uri == WORD_NS)
                && local == "fldCharType"
            {
                if kind.is_some() {
                    return Err(Error::Other("duplicate qualified field marker kind".into()));
                }
                kind = Some(
                    attribute
                        .decoded_and_normalized_value(XmlVersion::Implicit1_0, root.decoder())
                        .map_err(xml_error)?
                        .into_owned(),
                );
            }
        }
        kind.ok_or_else(|| Error::Other("field marker lacks a qualified kind".into()))
    }
    fn edge(tree: &XmlTree<'_>, run: usize, marker: usize, begin: bool) -> bool {
        let element = &tree.elements[run];
        let properties = element
            .children
            .iter()
            .filter(|index| tree.elements[**index].word && tree.elements[**index].local == "rPr")
            .copied()
            .collect::<Vec<_>>();
        if properties.len() > 1
            || properties
                .first()
                .is_some_and(|property| element.children.first() != Some(property))
        {
            return false;
        }
        let material = &element.children[usize::from(!properties.is_empty())..];
        if (begin && material.first() != Some(&marker))
            || (!begin && material.last() != Some(&marker))
        {
            return false;
        }
        let boundary = if begin {
            properties
                .first()
                .map_or(element.open_end, |index| tree.elements[*index].end)
                ..tree.elements[marker].start
        } else {
            tree.elements[marker].end..element.close_start
        };
        tree.source[boundary]
            .iter()
            .all(|byte| matches!(byte, b' ' | b'\t' | b'\r' | b'\n'))
    }
    let mut depth = 0usize;
    let mut separate = false;
    for (slot, run) in selected.iter().copied().enumerate() {
        if tree.elements[run].local != "r" {
            continue;
        }
        for child in tree.elements[run].children.iter().copied() {
            if !tree.elements[child].word || tree.elements[child].local != "fldChar" {
                continue;
            }
            match marker(tree, child)?.as_str() {
                "begin" => {
                    if depth == 0 && (slot != 0 || !edge(tree, run, child, true)) {
                        return Err(Error::Other(
                            "publication begins with a shared or partial field run".into(),
                        ));
                    }
                    depth = depth
                        .checked_add(1)
                        .ok_or_else(|| Error::Other("publication field depth overflow".into()))?;
                }
                "separate" if depth == 1 => {
                    if separate {
                        return Err(Error::Other(
                            "publication has an ambiguous separate run".into(),
                        ));
                    }
                    separate = true;
                }
                "separate" if depth > 1 => {}
                "end" if depth > 0 => {
                    if depth == 1 && (slot + 1 != selected.len() || !edge(tree, run, child, false))
                    {
                        return Err(Error::Other(
                            "publication ends with a shared or partial field run".into(),
                        ));
                    }
                    depth -= 1;
                }
                _ => {
                    return Err(Error::Other(
                        "publication field markers are unbalanced".into(),
                    ));
                }
            }
        }
    }
    if depth != 0 || !separate {
        return Err(Error::Other(
            "publication lacks one complete actual complex field".into(),
        ));
    }
    Ok(selected)
}

fn render_with_source_ranges(
    tree: &XmlTree<'_>,
    resolution: Resolution,
    scope: RevisionScope<'_>,
    selected: Vec<usize>,
) -> Result<ResolvedStoryLeaves> {
    let mut state = RenderState {
        resolution,
        scope,
        resolved: HashSet::new(),
        discarded: false,
        leaf_ranges: vec![None; selected.len()],
        leaf_elements: selected,
        leaf_updates: Vec::new(),
        retiring_simple_fields: HashSet::new(),
        custody_pairs: Vec::new(),
        absorbed: HashSet::new(),
        move_parts: HashSet::new(),
        move_marks: HashSet::new(),
        move_held_ends: HashMap::new(),
        going_comments: HashSet::new(),
        going_with_groups: Default::default(),
    };
    let moves = tree.selected_moves(&state.scope)?;
    (state.move_parts, state.move_marks, state.move_held_ends) =
        (moves.parts, moves.marks, moves.held_ends);
    state.going_comments = tree.going_comments(&state, &[]);
    state.retiring_simple_fields = tree.carried_simple_field_retirements(&state)?;
    let mut output = Vec::with_capacity(tree.source.len());
    output.extend_from_slice(&tree.source[..tree.elements[tree.root].start]);
    let root = tree.render(tree.root, &mut state, false)?;
    state.shift_leaves(0, output.len());
    output.extend_from_slice(&root);
    output.extend_from_slice(&tree.source[tree.elements[tree.root].end..]);
    Ok((output, state.resolved.len(), state.leaf_ranges))
}
