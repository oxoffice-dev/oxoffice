//! Comment ids: the edited input takes the original's for the same comments.

use super::bookmarks::{bookmark_parts, rewritten_opening, word_attributes};
use super::*;

/// A comment definition: its id, and what makes it the same comment apart
/// from its id (its attributes and its content as written).
struct Definition {
    id: i32,
    key: Vec<u8>,
}

/// The part that holds the comments of `document` and its definitions.
fn definitions(document: &Document) -> Result<Option<(String, Vec<Definition>)>> {
    let Some(part) = document
        .package
        .get_part_rels(&document.doc_part_name)
        .and_then(|relationships| {
            relationships.items.iter().find(|relationship| {
                relationship.rel_type == rel_types::COMMENTS
                    && crate::document::relationship_is_internal(relationship)
            })
        })
        .map(|relationship| {
            OpcPackage::resolve_rel_target(&document.doc_part_name, &relationship.target)
        })
    else {
        return Ok(None);
    };
    let Some(xml) = document.package.get_part(&part) else {
        return Ok(None);
    };
    let tree = crate::revision::XmlTree::parse(xml)?;
    let mut definitions = Vec::new();
    for (index, node) in tree.elements.iter().enumerate() {
        if !node.word || node.local != "comment" {
            continue;
        }
        let mut attributes = word_attributes(&tree, xml, index)?;
        let Some(id) = attributes
            .remove("id")
            .and_then(|id| id.parse::<i32>().ok())
        else {
            return Ok(None);
        };
        let mut key = format!("{attributes:?}").into_bytes();
        key.extend_from_slice(&xml[node.open_end..node.close_start]);
        definitions.push(Definition { id, key });
    }
    Ok(Some((part, definitions)))
}

/// Word renumbers comment ids on every save, and no tracked change can
/// record that: the same comment, written the same, is the same comment
/// whatever its id. Before comparing, the edited input's comments that the
/// original holds written the same take the original's id for them, in its
/// comments part and in every range mark and reference that names them. A
/// comment the original does not hold keeps its id, or a fresh one where
/// the original, or another comment of the edited input, uses that.
pub(super) fn reconcile_comment_ids(original: &Document, edited: &mut Document) -> Result<()> {
    let (Some((_, left)), Some((comments_part, right))) =
        (definitions(original)?, definitions(edited)?)
    else {
        return Ok(());
    };
    let mut taken = HashSet::new();
    let mut ids = HashMap::new();
    let mut unmatched = Vec::new();
    // The same id and the same comment stay as they are.
    for comment in &right {
        if left
            .iter()
            .any(|other| other.id == comment.id && other.key == comment.key)
        {
            taken.insert(comment.id);
            ids.insert(comment.id, comment.id);
        } else {
            unmatched.push(comment);
        }
    }
    // Another id: the original's first comment not yet taken written the same.
    let mut kept = Vec::new();
    for comment in unmatched {
        match left
            .iter()
            .find(|other| other.key == comment.key && !taken.contains(&other.id))
        {
            Some(other) => {
                taken.insert(other.id);
                ids.insert(comment.id, other.id);
            }
            None => kept.push(comment),
        }
    }
    // A comment the original does not hold: its id, unless that is taken.
    let mut allocator = None;
    for comment in kept {
        let target = if taken.contains(&comment.id) {
            let allocator = allocator.get_or_insert_with(|| {
                IdAllocator::new(
                    left.iter()
                        .chain(&right)
                        .map(|comment| i64::from(comment.id))
                        .chain(taken.iter().map(|&id| i64::from(id)))
                        .collect(),
                )
            });
            allocator.allocate_i32()?
        } else {
            comment.id
        };
        taken.insert(target);
        ids.insert(comment.id, target);
    }
    ids.retain(|from, to| from != to);
    if ids.is_empty() {
        return Ok(());
    }
    let renumbered = |_: &str, value: &str| {
        let id = value.parse::<i32>().ok()?;
        ids.get(&id).map(i32::to_string)
    };
    let mut candidate = edited.clone_for_staging();
    for part in bookmark_parts(edited)?
        .into_iter()
        .chain(std::iter::once(comments_part.clone()))
    {
        let Some(xml) = edited.package.get_part(&part) else {
            continue;
        };
        let tree = crate::revision::XmlTree::parse(xml)?;
        let mut edits = Vec::new();
        for (index, node) in tree.elements.iter().enumerate() {
            let named = if part == comments_part {
                node.local == "comment"
            } else {
                matches!(
                    node.local.as_str(),
                    "commentRangeStart" | "commentRangeEnd" | "commentReference"
                )
            };
            if !node.word || !named {
                continue;
            }
            if let Some(updated) = rewritten_opening(&tree, xml, index, |local, value| {
                if local == "id" {
                    renumbered(local, value)
                } else {
                    None
                }
            })? {
                edits.push((node.start..node.open_end, updated));
            }
        }
        if edits.is_empty() {
            continue;
        }
        let mut updated = xml.to_vec();
        for (range, value) in edits.into_iter().rev() {
            updated.splice(range, value);
        }
        if part == comments_part {
            // The definitions change their ids: a new model, not an edit of
            // the one the document holds.
            if candidate.comments.is_some() {
                candidate.comments = Some(oxoffice_docx_oxml::comments::CT_Comments::from_xml(
                    &updated,
                )?);
            }
            candidate.package.set_part(&part, updated);
        } else {
            crate::document::set_story_source_xml(&mut candidate, &part, updated)?;
        }
    }
    *edited = candidate;
    Ok(())
}
