//! Comments that come with an imported fragment.

use super::*;

impl Document {
    pub(crate) fn ensure_fragment_comment_models_staged(&mut self) -> Result<String> {
        self.ensure_comment_models()?;
        self.ensure_comment_relationships()?;
        self.comments_part_name
            .clone()
            .ok_or_else(|| Error::Other("comments part name is missing".to_owned()))
    }

    pub(crate) fn fragment_comment_dependency_xml(
        source: Option<&CT_Comments>,
        source_extended: Option<&CT_CommentsEx>,
        ids: &[String],
    ) -> Result<Option<Vec<u8>>> {
        if ids.is_empty() {
            return Ok(None);
        }
        let source = source.ok_or_else(|| {
            Error::Other("document fragment references a missing comments part".to_owned())
        })?;
        let included_ids = selected_fragment_comment_ids(source, source_extended, ids)?;
        let mut selected = source.clone();
        selected
            .comments
            .retain(|comment| included_ids.contains(&comment.id));
        selected.extra_xml.clear();
        Ok(Some(selected.to_xml()?))
    }

    /// Give each copy of a comment (`copies`, old id to new) the entries in
    /// `commentsIds` and `commentsExtensible` that Word writes: a new durable
    /// id and the instant of the original. A comment the file keeps no
    /// durable id for takes none.
    pub(crate) fn copy_comments_with_companions(
        &mut self,
        ids: &[String],
    ) -> Result<BTreeMap<String, String>> {
        let source = self.comments.clone();
        let extended = self.comments_extended.clone();
        let before = self.comment_metadata_lookup();
        let copies =
            self.import_fragment_comments_staged(source.as_ref(), extended.as_ref(), ids)?;
        self.copy_comment_companions(&copies, &before, source.as_ref())?;
        Ok(copies)
    }

    fn copy_comment_companions(
        &mut self,
        copies: &BTreeMap<String, String>,
        before: &CommentMetadataLookup,
        source: Option<&CT_Comments>,
    ) -> Result<()> {
        let Some(source) = source else {
            return Ok(());
        };
        for (old, new) in copies {
            let (Ok(old), Ok(new)) = (old.parse::<i32>(), new.parse::<i32>()) else {
                continue;
            };
            let Some(original) = source.comments.iter().find(|comment| comment.id == old) else {
                continue;
            };
            let metadata = before.of(original);
            if metadata.durable_id.is_none() {
                continue;
            }
            let Some(copy) = self
                .comments
                .as_ref()
                .and_then(|comments| comments.comments.iter().find(|comment| comment.id == new))
            else {
                continue;
            };
            let Some(para_id) = last_para_id(copy).map(str::to_owned) else {
                continue;
            };
            let author = copy.author.clone().unwrap_or_default();
            let date = metadata.date_utc.or_else(|| copy.date.clone());
            self.push_comment_companions(&para_id, &author, date.as_deref())?;
        }
        Ok(())
    }

    pub(crate) fn import_fragment_comments_staged(
        &mut self,
        source: Option<&CT_Comments>,
        source_extended: Option<&CT_CommentsEx>,
        ids: &[String],
    ) -> Result<BTreeMap<String, String>> {
        if ids.is_empty() {
            return Ok(BTreeMap::new());
        }
        let source = source.ok_or_else(|| {
            Error::Other("document fragment references a missing comments part".to_owned())
        })?;
        self.ensure_comment_models()?;
        self.ensure_comment_relationships()?;
        let included_ids = selected_fragment_comment_ids(source, source_extended, ids)?;

        let mut remap = BTreeMap::<String, String>::new();
        let mut paragraph_remap = HashMap::<String, String>::new();
        let mut reserved_para_ids =
            occupied_para_ids(self.comments.as_ref(), self.comments_extended.as_ref());
        for comment in source
            .comments
            .iter()
            .filter(|comment| included_ids.contains(&comment.id))
        {
            let new_id = self.identifiers.reserve_comment_id()?;
            remap.insert(comment.id.to_string(), new_id.to_string());
            for old_para_id in comment.paragraph_ids.iter().flatten() {
                let new_para_id = allocate_para_id_from_occupied(&mut reserved_para_ids)?;
                paragraph_remap.insert(old_para_id.clone(), new_para_id);
            }
        }

        let mut imported_comments = Vec::new();
        for source_comment in source
            .comments
            .iter()
            .filter(|comment| included_ids.contains(&comment.id))
        {
            let new_id = remap
                .get(&source_comment.id.to_string())
                .and_then(|id| id.parse::<i32>().ok())
                .ok_or_else(|| {
                    Error::Other("document fragment comment remap is incomplete".to_owned())
                })?;
            let mut imported = source_comment.clone();
            imported.id = new_id;
            for para_id in imported.paragraph_ids.iter_mut().flatten() {
                *para_id = paragraph_remap.get(para_id).cloned().ok_or_else(|| {
                    Error::Other("document fragment paragraph remap is incomplete".to_owned())
                })?;
            }
            imported_comments.push(imported);
        }
        self.comments
            .as_mut()
            .expect("fragment comment models were initialized")
            .comments
            .extend(imported_comments);

        if let Some(source_extended) = source_extended {
            let mut imported_extended = Vec::new();
            for extension in &source_extended.comments {
                let Some(para_id) = paragraph_remap.get(&extension.para_id).cloned() else {
                    continue;
                };
                let para_id_parent = extension
                    .para_id_parent
                    .as_ref()
                    .map(|parent| {
                        paragraph_remap.get(parent).cloned().ok_or_else(|| {
                            Error::Other(
                                "document fragment comment parent is outside the selected closure"
                                    .to_owned(),
                            )
                        })
                    })
                    .transpose()?;
                let mut imported = extension.clone();
                imported.para_id = para_id;
                imported.para_id_parent = para_id_parent;
                imported_extended.push(imported);
            }
            self.comments_extended
                .as_mut()
                .expect("fragment comment extension model was initialized")
                .comments
                .extend(imported_extended);
        }
        self.comments_dirty = true;
        Ok(remap)
    }
}

pub(super) fn only_authored_comment_root_attributes(attributes: &[(String, String)]) -> bool {
    let binding = |prefix: &str| {
        attributes
            .iter()
            .find(|(name, _)| name == &format!("xmlns:{prefix}"))
            .map(|(_, uri)| uri.as_str())
    };
    let mut ignorable = false;
    attributes.iter().all(|(name, value)| {
        if name == "xmlns" || name.starts_with("xmlns:") {
            return true;
        }
        let Some((prefix, local)) = name.split_once(':') else {
            return false;
        };
        if local != "Ignorable"
            || binding(prefix)
                != Some("http://schemas.openxmlformats.org/markup-compatibility/2006")
            || binding("w14") != Some("http://schemas.microsoft.com/office/word/2010/wordml")
            || !value.split_whitespace().eq(["w14"])
            || ignorable
        {
            return false;
        }
        ignorable = true;
        true
    })
}

fn selected_fragment_comment_ids(
    source: &CT_Comments,
    source_extended: Option<&CT_CommentsEx>,
    ids: &[String],
) -> Result<HashSet<i32>> {
    let mut included_ids = ids
        .iter()
        .map(|id| {
            id.parse::<i32>()
                .map_err(|_| Error::Other(format!("document fragment comment id {id} is invalid")))
        })
        .collect::<Result<HashSet<_>>>()?;
    for id in &included_ids {
        if !source.comments.iter().any(|comment| comment.id == *id) {
            return Err(Error::Other(format!(
                "document fragment comment id {id} has no definition"
            )));
        }
    }
    if let Some(extended) = source_extended {
        loop {
            let included_para_ids = source
                .comments
                .iter()
                .filter(|comment| included_ids.contains(&comment.id))
                .flat_map(para_ids)
                .collect::<HashSet<_>>();
            let before = included_ids.len();
            for extension in &extended.comments {
                if extension
                    .para_id_parent
                    .as_deref()
                    .is_some_and(|parent| included_para_ids.contains(parent))
                    && let Some(comment) = source
                        .comments
                        .iter()
                        .find(|comment| para_ids(comment).any(|para| para == extension.para_id))
                {
                    included_ids.insert(comment.id);
                }
            }
            if included_ids.len() == before {
                break;
            }
        }
    }
    Ok(included_ids)
}

impl Document {
    pub(crate) fn refuse_commented_fragment(xml: &[u8]) -> Result<()> {
        if let Some(marker) = comment_source_markers(xml)?.first() {
            return Err(Error::Other(format!(
                "cannot detach content bearing comment {}; fragments do not own comment threads",
                marker.id
            )));
        }
        Ok(())
    }
}
