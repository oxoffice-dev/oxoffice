//! The tracked changes a story holds: reading, counting and describing them.

use super::*;

pub(super) fn comment_comparison_record(
    document: &Document,
) -> Result<Option<(serde_json::Value, RevisionMetadata)>> {
    let Some(raw) = document
        .package
        .get_part(crate::comparison::COMMENT_COMPARISON_PART)
    else {
        return Ok(None);
    };
    use base64::Engine;
    let encoded = std::str::from_utf8(raw)
        .map_err(|error| Error::Other(error.to_string()))?
        .strip_prefix(crate::comparison::COMMENT_COMPARISON_OPEN)
        .and_then(|xml| xml.strip_suffix(crate::comparison::COMMENT_COMPARISON_CLOSE))
        .ok_or_else(|| Error::Other("invalid comment comparison XML".to_owned()))?;
    let data = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|error| Error::Other(error.to_string()))?;
    let record: serde_json::Value =
        serde_json::from_slice(&data).map_err(|error| Error::Other(error.to_string()))?;
    let metadata = RevisionMetadata {
        kind: RevisionKind::Insertion,
        id: record
            .get("id")
            .and_then(serde_json::Value::as_i64)
            .ok_or_else(|| Error::Other("invalid comment revision id".to_owned()))?,
        author: record
            .get("author")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| Error::Other("invalid comment revision author".to_owned()))?
            .to_owned(),
        timestamp: Some(
            record
                .get("timestamp")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| Error::Other("invalid comment revision date".to_owned()))?
                .to_owned(),
        ),
    };
    Ok(Some((record, metadata)))
}

pub(crate) fn comment_comparison_revision(
    document: &Document,
    story: StoryId,
) -> Result<Option<StoryRevision>> {
    Ok(
        comment_comparison_record(document)?.map(|(_, metadata)| StoryRevision {
            story,
            id: metadata.id,
            author: metadata.author,
            timestamp: metadata.timestamp,
            kind: metadata.kind,
            text: String::new(),
        }),
    )
}

pub(crate) fn modeled_revision_count(source: &[u8]) -> Result<usize> {
    Ok(modeled_revision_spans(source)?.len())
}

/// The modeled revision elements of one part in document order: the byte
/// range of each element and its `w:id`. These are the elements that
/// [`modeled_revision_count`] counts.
pub(crate) fn modeled_revision_spans(source: &[u8]) -> Result<Vec<(Range<usize>, i64)>> {
    let mut tree = XmlTree::parse(source)?;
    tree.qualify_note_revisions()?;
    Ok(tree
        .elements
        .iter()
        .filter_map(|element| {
            let revision = element.revision.as_ref()?;
            // A grid change with an id alone, which Google Docs writes in
            // every table, records no one's change: comparison leaves it as
            // it leaves any other markup.
            (revision.kind != RevisionKind::TableGridChange || !revision.author.is_empty())
                .then_some((element.start..element.end, revision.id))
        })
        .collect())
}

/// List the modeled revisions of one story part in document order.
///
/// These are the elements that resolving the part counts. Each one belongs to
/// the innermost span in `owners` that holds its start tag.
pub(crate) fn story_part_revisions(
    part_name: &str,
    source: &[u8],
    owners: &[(Range<usize>, StoryId)],
) -> Result<Vec<StoryRevision>> {
    let mut tree = XmlTree::parse(source)?;
    tree.qualify_note_revisions()?;
    let facts = tree.snapshot_facts();
    tree.elements
        .iter()
        .enumerate()
        .filter_map(|(index, element)| Some((index, element.start, element.revision.as_ref()?)))
        .map(|(index, start, metadata)| {
            let (_, story) = owners
                .iter()
                .filter(|(span, _)| span.contains(&start))
                .max_by_key(|(span, _)| span.start)
                .ok_or_else(|| {
                    Error::Other(format!(
                        "tracked revision at byte {start} of {part_name} has no story owner"
                    ))
                })?;
            Ok(StoryRevision {
                story: story.clone(),
                id: metadata.id,
                author: metadata.author.clone(),
                timestamp: metadata.timestamp.clone(),
                kind: metadata.kind,
                text: tree.snapshot_text(index, &facts)?,
            })
        })
        .collect()
}

/// Track actual paragraph-content owners without moving a simple field or
/// hyperlink into the narrower run-revision grammar. The adaptor supplies only
/// the caller's paragraph root and canonical writer binding, not a new resolver root.
///
/// `published` holds the byte ranges in `source` of paragraph children the
/// caller already wrapped, each a whole field in a wrapper of its own, a
/// child of the paragraph or of a hyperlink in it: they are written as they
/// are, and the markers next to them stay in the wrappers of their other
/// neighbours.
pub(crate) fn tracked_paragraph_children(
    source: &str,
    deleted: bool,
    inside_hyperlink: bool,
    published: &[Range<usize>],
    wrap: &mut impl FnMut(&str) -> Result<String>,
) -> Result<String> {
    struct Frame {
        owner: usize,
        next: usize,
        cursor: usize,
        groups: Vec<(String, bool)>,
        hyperlink: bool,
        output_start: usize,
    }
    fn flush(
        groups: &mut Vec<(String, bool)>,
        output: &mut String,
        wrap: &mut impl FnMut(&str) -> Result<String>,
    ) -> Result<()> {
        if groups.len() > 1
            && let Some((markers, false)) = groups.pop_if(|(_, content)| !*content)
            && let Some((group, _)) = groups.last_mut()
        {
            group.push_str(&markers);
        }
        for (group, _) in groups.drain(..) {
            output.push_str(&wrap(&group)?);
        }
        Ok(())
    }
    let opening = format!("<w:document xmlns:w=\"{WORD_NS}\"><w:body>");
    let input = format!("{opening}{source}</w:body></w:document>");
    let tree = XmlTree::parse(input.as_bytes())?;
    let body = tree.direct_word_child(tree.root, "body")?;
    let [paragraph] = tree.elements[body].children.as_slice() else {
        return Err(Error::Other(
            "whole-paragraph publication needs one actual paragraph".into(),
        ));
    };
    if !tree.elements[*paragraph].word || tree.elements[*paragraph].local != "p" {
        return Err(Error::Other(
            "whole-paragraph publication root is not Word p".into(),
        ));
    }
    let publication_frames = tree.paragraph_publication_frames(body);
    // Source-only paragraph grammar. This does not promote preserved lower
    // hyperlink/control payloads into typed Field or borrowed revision owners.
    let mut inline_source = vec![false; tree.elements.len()];
    let mut hyperlink_source = vec![false; tree.elements.len()];
    for (index, element) in tree.elements.iter().enumerate() {
        inline_source[index] = index == *paragraph
            || element.word
                && element.parent.is_some_and(|parent| {
                    inline_source[parent]
                        && match tree.elements[parent].local.as_str() {
                            "p" | "fldSimple" | "hyperlink" | "sdtContent" => matches!(
                                element.local.as_str(),
                                "r" | "fldSimple" | "hyperlink" | "sdt"
                            ),
                            "sdt" => element.local == "sdtContent",
                            _ => false,
                        }
                });
        hyperlink_source[index] = inline_source[index]
            && (element.local == "hyperlink"
                || element
                    .parent
                    .is_some_and(|parent| hyperlink_source[parent]));
    }
    let mut frames = vec![Frame {
        owner: *paragraph,
        next: 0,
        cursor: tree.elements[*paragraph].open_end,
        groups: Vec::new(),
        hyperlink: inside_hyperlink,
        output_start: 0,
    }];
    let mut output = String::new();
    let mut published_seen = 0;
    while let Some(frame) = frames.last_mut() {
        let owner = &tree.elements[frame.owner];
        let Some(child_index) = owner.children.get(frame.next).copied() else {
            if frame.cursor < owner.close_start {
                frame
                    .groups
                    .push((input[frame.cursor..owner.close_start].to_owned(), false));
            }
            flush(&mut frame.groups, &mut output, wrap)?;
            if frame.owner != *paragraph {
                if owner.local == "hyperlink" && output.len() == frame.output_start {
                    return Err(Error::Other(
                        "comparison cannot track a whole paragraph's empty hyperlink".into(),
                    ));
                }
                output.push_str(&input[owner.close_start..owner.end]);
            }
            frames.pop();
            continue;
        };
        frame.next += 1;
        let child = &tree.elements[child_index];
        if frame.cursor < child.start {
            frame
                .groups
                .push((input[frame.cursor..child.start].to_owned(), false));
        }
        frame.cursor = child.end;
        if (frame.owner == *paragraph || owner.word && owner.local == "hyperlink")
            && published.contains(&(child.start - opening.len()..child.end - opening.len()))
        {
            flush(&mut frame.groups, &mut output, wrap)?;
            output.push_str(&input[child.start..child.end]);
            published_seen += 1;
            continue;
        }
        if publication_frames[child_index] {
            if child.local == "hyperlink" && frame.hyperlink {
                return Err(Error::Other(
                    "comparison cannot track nested hyperlinks in a whole paragraph".into(),
                ));
            }
            flush(&mut frame.groups, &mut output, wrap)?;
            if child.empty {
                if child.local == "hyperlink" {
                    return Err(Error::Other(
                        "comparison cannot track a whole paragraph's empty hyperlink".into(),
                    ));
                }
                output.push_str(&input[child.start..child.end]);
                continue;
            }
            output.push_str(&input[child.start..child.open_end]);
            let mut next = 0;
            let mut cursor = child.open_end;
            if child.local == "fldSimple" {
                let data = child
                    .children
                    .iter()
                    .copied()
                    .filter(|index| {
                        tree.elements[*index].word && tree.elements[*index].local == "fldData"
                    })
                    .collect::<Vec<_>>();
                if data.len() > 1
                    || data
                        .first()
                        .is_some_and(|index| child.children.first() != Some(index))
                {
                    return Err(Error::Other(
                        "whole-field source has ambiguous or late fldData".into(),
                    ));
                }
                if let Some(data) = data.first() {
                    cursor = tree.elements[*data].end;
                    output.push_str(&input[child.open_end..cursor]);
                    next = 1;
                }
            }
            let hyperlink = frame.hyperlink || child.local == "hyperlink";
            let output_start = output.len();
            frames.push(Frame {
                owner: child_index,
                next,
                cursor,
                groups: Vec::new(),
                hyperlink,
                output_start,
            });
            continue;
        }
        let end = tree
            .elements
            .partition_point(|element| element.start < child.end);
        let mut renames = Vec::new();
        for index in child_index..end {
            let element = &tree.elements[index];
            if inline_source[index]
                && element.local == "hyperlink"
                && (frame.hyperlink
                    || element
                        .parent
                        .is_some_and(|parent| hyperlink_source[parent]))
            {
                return Err(Error::Other(
                    "comparison cannot track nested hyperlinks in a whole paragraph".into(),
                ));
            }
            if deleted
                && element.word
                && matches!(element.local.as_str(), "t" | "instrText")
                && element.parent.is_some_and(|parent| {
                    inline_source[parent]
                        && tree.elements[parent].modeled
                        && tree.elements[parent].word
                        && tree.elements[parent].local == "r"
                })
            {
                renames.push(index);
            }
        }
        let mut raw = input[child.start..child.end].to_owned();
        for index in renames.into_iter().rev() {
            let leaf = &tree.elements[index];
            let local = if leaf.local == "t" {
                "delText"
            } else {
                "delInstrText"
            };
            let mut renamed =
                rename_element(&tree.source[leaf.start..leaf.open_end], &leaf.name, local);
            if !leaf.empty {
                renamed.extend_from_slice(&tree.source[leaf.open_end..leaf.close_start]);
                renamed.extend_from_slice(&rename_element(
                    &tree.source[leaf.close_start..leaf.end],
                    &leaf.name,
                    local,
                ));
            }
            raw.replace_range(
                leaf.start - child.start..leaf.end - child.start,
                std::str::from_utf8(&renamed).map_err(|error| Error::Other(error.to_string()))?,
            );
        }
        let mut destination = tree.source_scope(frame.owner);
        destination.retain(|(prefix, _)| prefix != "w");
        destination.push(("w".to_owned(), WORD_NS.to_owned()));
        let declarations = tree.relocation_namespaces(child_index, &destination);
        // Descendant edits leave this atomic owner's opening unchanged. Close
        // its namespace scope on that tag before appending the edited remainder.
        let opening_len = child.open_end - child.start;
        let mut closed = inject_namespace_declarations(
            &raw.as_bytes()[..opening_len],
            &child.namespace_declarations,
            &declarations,
        );
        closed.extend_from_slice(&raw.as_bytes()[opening_len..]);
        raw = String::from_utf8(closed).map_err(|error| Error::Other(error.to_string()))?;
        let marker = child.word
            && matches!(
                child.local.as_str(),
                "bookmarkStart"
                    | "bookmarkEnd"
                    | "commentRangeStart"
                    | "commentRangeEnd"
                    | "proofErr"
            );
        if let Some((group, content)) = frame.groups.last_mut()
            && !*content
        {
            group.push_str(&raw);
            *content = !marker;
        } else {
            frame.groups.push((raw, !marker));
        }
    }
    if published_seen != published.len() {
        return Err(Error::Other(
            "a published whole-paragraph field is not a child of its paragraph".into(),
        ));
    }
    Ok(output)
}

pub(super) fn revision_metadata(
    start: &BytesStart<'_>,
    local: &str,
    scope: &NamespaceScope,
) -> Result<Option<RevisionMetadata>> {
    let kind = match local {
        "ins" => RevisionKind::Insertion,
        "del" => RevisionKind::Deletion,
        "moveFrom" => RevisionKind::MoveFrom,
        "moveTo" => RevisionKind::MoveTo,
        "rPrChange" => RevisionKind::RunPropertyChange,
        "pPrChange" => RevisionKind::ParagraphPropertyChange,
        "tblPrChange" => RevisionKind::TablePropertyChange,
        "sectPrChange" => RevisionKind::SectionPropertyChange,
        "trPrChange" => RevisionKind::RowPropertyChange,
        "tcPrChange" => RevisionKind::CellPropertyChange,
        "tblPrExChange" => RevisionKind::TablePropertyExceptionChange,
        "tblGridChange" => RevisionKind::TableGridChange,
        "numberingChange" => RevisionKind::NumberingChange,
        "cellIns" => RevisionKind::CellInsertion,
        "cellDel" => RevisionKind::CellDeletion,
        _ => return Ok(None),
    };
    let mut id = None;
    let mut author = None;
    let mut timestamp = None;
    for attribute in start.attributes() {
        let attribute = attribute.map_err(|error| Error::Other(error.to_string()))?;
        let key = std::str::from_utf8(attribute.key.as_ref())
            .map_err(|error| Error::Other(error.to_string()))?;
        let Some((prefix, local)) = key.split_once(':') else {
            continue;
        };
        if scope.get(prefix).map(String::as_str) != Some(WORD_NS) {
            continue;
        }
        let value = attribute
            .decoded_and_normalized_value(XmlVersion::Implicit1_0, start.decoder())
            .map_err(xml_error)?
            .into_owned();
        match local {
            "id" => {
                id = Some(value.trim().parse::<i64>().map_err(|_| {
                    Error::Other(format!(
                        "<{}> w:id=\"{value}\" is not a whole number in range",
                        std::str::from_utf8(start.name().as_ref()).unwrap_or("revision")
                    ))
                })?);
            }
            "author" => author = Some(value),
            "date" => timestamp = Some(value),
            _ => {}
        }
    }
    // Word writes a table grid change with an id alone, as Google Docs does.
    let author = author.or_else(|| (kind == RevisionKind::TableGridChange).then(String::new));
    Ok(id.zip(author).map(|(id, author)| RevisionMetadata {
        kind,
        id,
        author,
        timestamp,
    }))
}
