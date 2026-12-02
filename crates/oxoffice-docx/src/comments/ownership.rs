//! Which comment definitions a part owns, and keeping them in step with the marks.

use super::*;

impl CommentOwnership {
    pub(super) fn marker_counts(
        markers: &BTreeMap<String, Vec<CommentSourceMarker>>,
    ) -> BTreeMap<i32, [usize; 3]> {
        let mut counts = BTreeMap::new();
        for marker in markers.values().flatten() {
            counts.entry(marker.id).or_insert([0; 3])[marker.family] += 1;
        }
        counts
    }

    pub(super) fn descendants(&self, id: i32) -> HashSet<i32> {
        let mut ids = HashSet::from([id]);
        loop {
            let before = ids.len();
            for (&child, parent) in &self.parents {
                if parent.is_some_and(|parent| ids.contains(&parent)) {
                    ids.insert(child);
                }
            }
            if ids.len() == before {
                return ids;
            }
        }
    }

    /// The root of `id`'s thread, following defined parents. A malformed
    /// parent cycle stops once every definition was visited.
    pub(super) fn thread_root(&self, id: i32) -> i32 {
        let mut root = id;
        for _ in 0..self.parents.len() {
            match self.parents.get(&root) {
                Some(Some(parent)) if self.parents.contains_key(parent) => root = *parent,
                _ => break,
            }
        }
        root
    }
}

/// Scan only qualified direct entries, retaining exact source spans for removal.
pub(super) fn comment_part_entries(
    xml: &[u8],
    namespace: &str,
    root: &[u8],
    item: &[u8],
) -> Result<Vec<CommentPartEntry>> {
    let mut reader = NsReader::from_reader(xml);
    let mut buffer = Vec::new();
    let mut depth = 0usize;
    let mut saw_root = false;
    let mut entries = Vec::new();
    loop {
        let start = reader.buffer_position() as usize;
        let event = reader
            .read_event_into(&mut buffer)
            .map_err(|error| Error::Other(error.to_string()))?;
        let empty = matches!(event, Event::Empty(_));
        match event {
            Event::Start(element) | Event::Empty(element) => {
                let (resolved, local) = reader.resolver().resolve_element(element.name());
                let qualified = matches!(resolved, ResolveResult::Bound(Namespace(uri)) if uri == namespace.as_bytes());
                if depth == 0 {
                    if saw_root || !qualified || local.as_ref() != root {
                        return Err(Error::Other(
                            "comment part has no unique qualified root".into(),
                        ));
                    }
                    saw_root = true;
                } else if depth == 1 && qualified && local.as_ref() == item {
                    let mut attributes = BTreeMap::new();
                    for attribute in element.attributes() {
                        let attribute =
                            attribute.map_err(|error| Error::Other(error.to_string()))?;
                        let (resolved, local) = reader.resolver().resolve_attribute(attribute.key);
                        if matches!(resolved, ResolveResult::Bound(Namespace(uri)) if uri == namespace.as_bytes())
                        {
                            let key = String::from_utf8_lossy(local.as_ref()).into_owned();
                            let value = attribute
                                .decoded_and_normalized_value(
                                    XmlVersion::Implicit1_0,
                                    reader.decoder(),
                                )
                                .map_err(|error| Error::Other(error.to_string()))?
                                .into_owned();
                            if attributes.insert(key, value).is_some() {
                                return Err(Error::Other(
                                    "comment part has duplicate qualified attributes".into(),
                                ));
                            }
                        }
                    }
                    if !empty {
                        reader
                            .read_to_end_into(element.name(), &mut Vec::new())
                            .map_err(|error| Error::Other(error.to_string()))?;
                    }
                    entries.push(CommentPartEntry {
                        attributes,
                        span: start..reader.buffer_position() as usize,
                    });
                    buffer.clear();
                    continue;
                }
                if !empty {
                    depth += 1;
                }
            }
            Event::End(_) => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| Error::Other("comment XML is unbalanced".into()))?;
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    if !saw_root || depth != 0 {
        return Err(Error::Other("comment XML has no complete root".into()));
    }
    Ok(entries)
}

impl Document {
    /// Classify glossary review ownership from one actual internal relationship.
    pub(crate) fn glossary_comment_owner(&self) -> Result<Option<String>> {
        let Some(owner) = self.glossary_part_name.as_deref() else {
            return Ok(None);
        };
        let Some(_part) = self
            .comment_relationship_part_at(owner, oxoffice_opc::relationship::rel_types::COMMENTS)?
        else {
            if self
                .package
                .get_part_rels(owner)
                .iter()
                .flat_map(|rels| &rels.items)
                .any(|relationship| {
                    matches!(
                        relationship.rel_type.as_str(),
                        COMMENTS_EXTENDED_REL_TYPE
                            | COMMENTS_IDS_REL_TYPE
                            | COMMENTS_EXTENSIBLE_REL_TYPE
                    )
                })
            {
                return Err(Error::Other(
                    "glossary comment companions have no owned definitions relationship".into(),
                ));
            }
            return Ok(None);
        };
        self.comment_definition_entries_at(owner)?;
        self.comment_owned_graph_at(owner, None, None)?;
        // Two review graphs cannot claim the same physical part.
        for local in self
            .package
            .get_part_rels(owner)
            .iter()
            .flat_map(|rels| &rels.items)
        {
            if !matches!(
                local.rel_type.as_str(),
                oxoffice_opc::relationship::rel_types::COMMENTS
                    | COMMENTS_EXTENDED_REL_TYPE
                    | COMMENTS_IDS_REL_TYPE
                    | COMMENTS_EXTENSIBLE_REL_TYPE
            ) {
                continue;
            }
            if !crate::document::relationship_is_internal(local) {
                return Err(Error::Other(
                    "glossary comment companion is external".into(),
                ));
            }
            let target = OpcPackage::resolve_rel_target(owner, &local.target);
            if self
                .package
                .get_part_rels(&self.doc_part_name)
                .iter()
                .flat_map(|rels| &rels.items)
                .any(|main| {
                    crate::document::relationship_is_internal(main)
                        && crate::document::part_name_identity(&OpcPackage::resolve_rel_target(
                            &self.doc_part_name,
                            &main.target,
                        )) == crate::document::part_name_identity(&target)
                })
            {
                return Err(Error::Other(
                    "glossary and main comment owners share a dependency target".into(),
                ));
            }
        }
        // Shared unannotated notes are harmless. A marked physical source,
        // however, cannot belong to both independent review graphs.
        let main_sources = self.word_story_part_names();
        for local in self
            .package
            .get_part_rels(owner)
            .iter()
            .flat_map(|rels| &rels.items)
        {
            if !crate::document::relationship_is_internal(local)
                || !matches!(
                    local.rel_type.as_str(),
                    oxoffice_opc::relationship::rel_types::FOOTNOTES
                        | oxoffice_opc::relationship::rel_types::ENDNOTES
                )
            {
                continue;
            }
            let target = OpcPackage::resolve_rel_target(owner, &local.target);
            let identity = crate::document::part_name_identity(&target);
            if main_sources.iter().any(|part| {
                crate::document::part_name_identity(part) == identity
                    && crate::document::part_name_identity(part)
                        != crate::document::part_name_identity(owner)
            }) && let Some(xml) = self.package.get_part(&target)
                && !comment_source_markers(xml)?.is_empty()
            {
                return Err(Error::Other(
                    "glossary and main review owners share a marked physical source".into(),
                ));
            }
        }
        Ok(Some(owner.to_owned()))
    }

    pub(super) fn comment_relationship_part_at(
        &self,
        owner: &str,
        relationship_type: &str,
    ) -> Result<Option<String>> {
        let mut target = None;
        for relationship in self
            .package
            .get_part_rels(owner)
            .iter()
            .flat_map(|rels| &rels.items)
            .filter(|relationship| relationship.rel_type == relationship_type)
        {
            if !crate::document::relationship_is_internal(relationship) || target.is_some() {
                return Err(Error::Other(
                    "comment part ownership is external or ambiguous".into(),
                ));
            }
            let part = OpcPackage::resolve_rel_target(owner, &relationship.target);
            if self.package.get_part(&part).is_none() {
                return Err(Error::Other(format!(
                    "comment relationship targets missing part {part}"
                )));
            }
            target = Some(part);
        }
        Ok(target)
    }

    pub(crate) fn comment_source_inventory_at(
        &self,
        owner: &str,
    ) -> Result<BTreeMap<String, Vec<CommentSourceMarker>>> {
        self.comment_source_inventory_with(owner, None)
    }

    /// [`Self::comment_source_inventory_at`], the main part read as `main`
    /// when given (the body blocks an in-place edit changes, written alone).
    fn comment_source_inventory_with(
        &self,
        owner: &str,
        main: Option<&[u8]>,
    ) -> Result<BTreeMap<String, Vec<CommentSourceMarker>>> {
        if self.package.get_part(&self.doc_part_name).is_none() {
            return Err(Error::Other("main comment source part is missing".into()));
        }
        let mut markers = BTreeMap::new();
        let local = if owner == self.doc_part_name {
            self.glossary_comment_owner()?
        } else {
            None
        };
        let parts = if owner == self.doc_part_name {
            self.word_story_part_names()
                .into_iter()
                .filter(|part| local.as_deref() != Some(part.as_str()))
                .collect::<Vec<_>>()
        } else {
            let mut parts = vec![owner.to_owned()];
            for relationship in self
                .package
                .get_part_rels(owner)
                .iter()
                .flat_map(|rels| &rels.items)
            {
                if crate::document::relationship_is_internal(relationship)
                    && matches!(
                        relationship.rel_type.as_str(),
                        oxoffice_opc::relationship::rel_types::COMMENTS
                            | oxoffice_opc::relationship::rel_types::FOOTNOTES
                            | oxoffice_opc::relationship::rel_types::ENDNOTES
                    )
                {
                    parts.push(OpcPackage::resolve_rel_target(owner, &relationship.target));
                }
            }
            parts
        };
        for part in parts {
            // Dangling story relationships contain no source to inventory.
            // Package validation diagnoses them independently of comment ownership.
            let xml = match main {
                Some(main) if part == self.doc_part_name => Some(main),
                _ => self.package.get_part(&part),
            };
            if let Some(xml) = xml {
                markers.insert(part, comment_source_markers(xml)?);
            }
        }
        Ok(markers)
    }

    pub(super) fn comment_definition_entries_at(
        &self,
        owner: &str,
    ) -> Result<Option<(String, Vec<CommentPartEntry>)>> {
        let Some(part) = self
            .comment_relationship_part_at(owner, oxoffice_opc::relationship::rel_types::COMMENTS)?
        else {
            if owner == self.doc_part_name && self.comments_part_name.is_some() {
                return Err(Error::Other(
                    "owned comment definition relationship is missing".into(),
                ));
            }
            return Ok(None);
        };
        let entries = comment_part_entries(
            self.package.get_part(&part).expect("checked part"),
            oxoffice_docx_oxml::namespace::W_NS,
            b"comments",
            b"comment",
        )?;
        let mut ids = HashSet::new();
        for entry in &entries {
            let id = entry
                .attributes
                .get("id")
                .and_then(|id| id.parse::<i32>().ok())
                .ok_or_else(|| Error::Other("comment definition has invalid id".into()))?;
            if !ids.insert(id) {
                return Err(Error::Other(format!(
                    "comment {id} has duplicate definitions"
                )));
            }
        }
        Ok(Some((part, entries)))
    }

    /// Maintain the actual final paragraph identity of a changed comment.
    /// Unchanged legacy absence and imported durable-ID bytes are preserved.
    pub(crate) fn reconcile_comment_paragraph_publication(
        &mut self,
        next: &mut CT_Comments,
    ) -> Result<bool> {
        let Some(old) = self.comments.as_ref() else {
            return Ok(false);
        };
        let old_by_id = old
            .comments
            .iter()
            .map(|comment| (comment.id, comment))
            .collect::<BTreeMap<_, _>>();
        let needs_publication = next.comments.iter().any(|comment| {
            old_by_id.get(&comment.id).is_some_and(|old| {
                (comment.paragraphs.len() > old.paragraphs.len() && last_para_id(comment).is_none())
                    || (last_para_id(old).is_some() && last_para_id(old) != last_para_id(comment))
            })
        });
        if !needs_publication {
            return Ok(false);
        }
        self.comment_owned_graph_at(&self.doc_part_name, Some(old), None)?;
        let next_ids = next
            .comments
            .iter()
            .map(|comment| comment.id)
            .collect::<HashSet<_>>();
        if next_ids.len() != next.comments.len() || next_ids != old_by_id.keys().copied().collect()
        {
            return Err(Error::Other(
                "comment paragraph publication changes definition ownership".into(),
            ));
        }
        let mut occupied = occupied_para_ids(Some(old), self.comments_extended.as_ref());
        occupied.extend(
            next.comments
                .iter()
                .flat_map(para_ids)
                .filter_map(parse_para_id),
        );
        let mut rebind = BTreeMap::new();
        for comment in &mut next.comments {
            let previous = old_by_id[&comment.id];
            let appended = comment.paragraphs.len() > previous.paragraphs.len();
            let changed_terminal =
                last_para_id(previous).is_some() && last_para_id(previous) != last_para_id(comment);
            if !(appended && last_para_id(comment).is_none()) && !changed_terminal {
                continue;
            }
            if comment.paragraphs.is_empty() {
                return Err(Error::Other(
                    "comment companion needs an actual final paragraph".into(),
                ));
            }
            if last_para_id(comment).is_none() && appended {
                comment.paragraph_ids.resize(comment.paragraphs.len(), None);
                let last = comment.paragraphs.len() - 1;
                comment.paragraph_ids[last] = Some(allocate_para_id_from_occupied(&mut occupied)?);
            }
            if let Some(old_id) = last_para_id(previous) {
                let new_id = last_para_id(comment).ok_or_else(|| {
                    Error::Other(
                        "comment publication lost its existing final paragraph identity".into(),
                    )
                })?;
                if !old_id.eq_ignore_ascii_case(new_id) {
                    rebind.insert(old_id.to_ascii_uppercase(), new_id.to_owned());
                }
            }
        }
        let mut updates = BTreeMap::new();
        let mut next_extended = None;
        if let Some(part) =
            self.comment_relationship_part_at(&self.doc_part_name, COMMENTS_EXTENDED_REL_TYPE)?
        {
            let source = self
                .package
                .get_part(&part)
                .expect("checked companion source");
            let mut source_spellings = BTreeMap::new();
            for entry in comment_part_entries(
                source,
                oxoffice_docx_oxml::comments_extended::W15_NS,
                b"commentsEx",
                b"commentEx",
            )? {
                for key in ["paraId", "paraIdParent"] {
                    if let Some(old_value) = entry.attributes.get(key)
                        && let Some(new_value) = rebind.get(&old_value.to_ascii_uppercase())
                    {
                        source_spellings.insert(old_value.clone(), new_value.clone());
                    }
                }
            }
            if !source_spellings.is_empty() {
                let xml = crate::field::patch_ref_comment_identity_attributes(
                    source,
                    &BTreeMap::new(),
                    &source_spellings,
                    &BTreeMap::new(),
                )?;
                next_extended = Some(CT_CommentsEx::from_xml(&xml)?);
                updates.insert(part, xml);
            }
        }
        // The durable ids follow the last paragraph too: an entry of
        // commentsIds is keyed by it (W10). Its other bytes stay as written.
        if let Some((part, entries)) = self.comment_companion(&COMMENT_IDS)? {
            let source_spellings = entries
                .iter()
                .filter_map(|entry| {
                    let old_value = entry.attributes.get("paraId")?;
                    let new_value = rebind.get(&old_value.to_ascii_uppercase())?;
                    Some((old_value.clone(), new_value.clone()))
                })
                .collect::<BTreeMap<_, _>>();
            if !source_spellings.is_empty() {
                let source = self
                    .package
                    .get_part(&part)
                    .expect("checked companion source");
                let xml = crate::field::patch_ref_comment_identity_attributes(
                    source,
                    &BTreeMap::new(),
                    &source_spellings,
                    &BTreeMap::new(),
                )?;
                updates.insert(part, xml);
            }
        }
        // A companion whose old target cannot remain valid refuses here.
        self.comment_owned_graph_at(&self.doc_part_name, Some(next), Some(&updates))?;
        for (part, xml) in updates {
            self.package.set_part(&part, xml);
        }
        if let Some(extended) = next_extended {
            self.comments_extended = Some(extended);
        }
        Ok(true)
    }

    pub(super) fn comment_owned_graph_at(
        &self,
        owner: &str,
        parsed: Option<&CT_Comments>,
        companion_overrides: Option<&BTreeMap<String, Vec<u8>>>,
    ) -> Result<CommentOwnership> {
        self.comment_owned_graph_with(owner, parsed, companion_overrides, None)
    }

    fn comment_owned_graph_with(
        &self,
        owner: &str,
        parsed: Option<&CT_Comments>,
        companion_overrides: Option<&BTreeMap<String, Vec<u8>>>,
        main: Option<&[u8]>,
    ) -> Result<CommentOwnership> {
        let mut ownership = CommentOwnership {
            markers: self.comment_source_inventory_with(owner, main)?,
            parents: BTreeMap::new(),
            entries: BTreeMap::new(),
        };
        let source_definitions = self.comment_definition_entries_at(owner)?;
        let owned;
        let comments = if let Some(parsed) = parsed {
            parsed
        } else {
            owned = if let Some((part, _)) = &source_definitions {
                CT_Comments::from_xml(self.package.get_part(part).expect("checked part"))?
            } else {
                CT_Comments::new()
            };
            &owned
        };
        let mut by_para = BTreeMap::new();
        let mut by_parent_para = BTreeMap::new();
        let mut definitions = Vec::new();
        for entry in source_definitions
            .as_ref()
            .into_iter()
            .flat_map(|(_, entries)| entries)
        {
            let id = entry
                .attributes
                .get("id")
                .and_then(|id| id.parse::<i32>().ok())
                .ok_or_else(|| Error::Other("comment definition has invalid id".into()))?;
            if ownership.parents.insert(id, None).is_some() {
                return Err(Error::Other(format!(
                    "comment {id} has duplicate definitions"
                )));
            }
            definitions.push((id, entry.span.clone()));
        }
        if comments.comments.len() != definitions.len() {
            return Err(Error::Other(
                "comment definitions cannot be qualified without losing opaque ownership".into(),
            ));
        }
        for comment in &comments.comments {
            for para in para_ids(comment) {
                if by_parent_para
                    .insert(para.to_ascii_uppercase(), comment.id)
                    .is_some()
                {
                    return Err(Error::Other(
                        "comment paragraph identity is ambiguous".into(),
                    ));
                }
            }
            if !ownership.parents.contains_key(&comment.id) {
                return Err(Error::Other(
                    "comment model differs from qualified source definitions".into(),
                ));
            }
            if let Some(para) = last_para_id(comment)
                && by_para
                    .insert(para.to_ascii_uppercase(), comment.id)
                    .is_some()
            {
                return Err(Error::Other(
                    "comment last-paragraph identity is ambiguous".into(),
                ));
            }
        }
        if let Some((part, _)) = source_definitions {
            ownership.entries.insert(part, definitions);
        }
        const IDS_REL: &str = COMMENTS_IDS_REL_TYPE;
        const EXTENSIBLE_REL: &str = COMMENTS_EXTENSIBLE_REL_TYPE;
        const IDS_NS: &str = COMMENT_IDS.namespace;
        const CEX_NS: &str = COMMENT_EXTENSIBLE.namespace;
        let mut by_durable = BTreeMap::new();
        for (relationship, namespace, root, item, key) in [
            (
                COMMENTS_EXTENDED_REL_TYPE,
                oxoffice_docx_oxml::comments_extended::W15_NS,
                b"commentsEx".as_slice(),
                b"commentEx".as_slice(),
                "paraId",
            ),
            (
                IDS_REL,
                IDS_NS,
                b"commentsIds".as_slice(),
                b"commentId".as_slice(),
                "paraId",
            ),
            (
                EXTENSIBLE_REL,
                CEX_NS,
                b"commentsExtensible".as_slice(),
                b"commentExtensible".as_slice(),
                "durableId",
            ),
        ] {
            let Some(part) = self.comment_relationship_part_at(owner, relationship)? else {
                continue;
            };
            let xml = companion_overrides
                .and_then(|parts| parts.get(&part))
                .map(Vec::as_slice)
                .unwrap_or_else(|| self.package.get_part(&part).expect("checked part"));
            let mut mapped = Vec::new();
            let mut seen = HashSet::new();
            for entry in comment_part_entries(xml, namespace, root, item)? {
                let value = entry
                    .attributes
                    .get(key)
                    .ok_or_else(|| Error::Other(format!("comment companion has no {key}")))?
                    .to_ascii_uppercase();
                if !seen.insert(value.clone()) {
                    return Err(Error::Other(format!(
                        "comment companion {key} {value} is ambiguous"
                    )));
                }
                let id = if key == "paraId" {
                    by_para.get(&value)
                } else {
                    by_durable.get(&value)
                }
                .copied()
                .ok_or_else(|| {
                    Error::Other(format!(
                        "comment companion {key} {value} has unprovable linkage"
                    ))
                })?;
                if relationship == COMMENTS_EXTENDED_REL_TYPE
                    && let Some(parent) = entry.attributes.get("paraIdParent")
                {
                    let parent = by_parent_para
                        .get(&parent.to_ascii_uppercase())
                        .copied()
                        .ok_or_else(|| {
                            Error::Other(format!("comment {id} has unknown parent {parent}"))
                        })?;
                    ownership.parents.insert(id, Some(parent));
                }
                if relationship == IDS_REL {
                    let durable = entry
                        .attributes
                        .get("durableId")
                        .ok_or_else(|| {
                            Error::Other(format!("comment {id} has no durable identity"))
                        })?
                        .to_ascii_uppercase();
                    if durable.len() != 8
                        || u32::from_str_radix(&durable, 16).is_err()
                        || by_durable.insert(durable, id).is_some()
                    {
                        return Err(Error::Other(format!(
                            "comment {id} has invalid or duplicate durable identity"
                        )));
                    }
                }
                mapped.push((id, entry.span));
            }
            ownership.entries.insert(part, mapped);
        }
        for &id in ownership.parents.keys() {
            let mut seen = HashSet::new();
            let mut ancestor = Some(id);
            while let Some(current) = ancestor {
                if !seen.insert(current) {
                    return Err(Error::Other(format!(
                        "comment {id} has cyclic thread ownership"
                    )));
                }
                ancestor = ownership.parents[&current];
            }
        }
        Ok(ownership)
    }

    pub(super) fn comment_ownership_at(&self, owner: &str) -> Result<CommentOwnership> {
        self.comment_ownership_with(owner, None)
    }

    /// [`Self::comment_ownership_at`], the main part read as `main` when
    /// given.
    pub(super) fn comment_ownership_with(
        &self,
        owner: &str,
        main: Option<&[u8]>,
    ) -> Result<CommentOwnership> {
        let ownership = self.comment_owned_graph_with(owner, None, None, main)?;
        let counts = CommentOwnership::marker_counts(&ownership.markers);
        if !counts.is_empty()
            && self
                .comment_relationship_part_at(
                    owner,
                    oxoffice_opc::relationship::rel_types::COMMENTS,
                )?
                .is_none()
        {
            return Err(Error::Other(
                "comment markers have no owned definitions part".into(),
            ));
        }
        for id in counts.keys() {
            if !ownership.parents.contains_key(id) {
                return Err(Error::Other(format!(
                    "comment {id} has markers but no definition"
                )));
            }
        }
        Ok(ownership)
    }

    /// Check raw comment presence and thread ownership across relationship-resolved stories.
    #[doc(hidden)]
    pub fn validate_comment_ownership(&self) -> Result<()> {
        let mut candidate = self.clone_for_staging();
        candidate.flush_to_package()?;
        let mut owners = vec![candidate.doc_part_name.clone()];
        owners.extend(candidate.glossary_comment_owner()?);
        for owner in owners {
            let ownership = candidate.comment_ownership_at(&owner)?;
            let counts = CommentOwnership::marker_counts(&ownership.markers);
            for (&id, parent) in &ownership.parents {
                let count = counts.get(&id).copied().unwrap_or_default();
                if count.iter().any(|count| *count > 1) || count[0] != count[1] {
                    return Err(Error::Other(format!(
                        "comment {id} has duplicate or unmatched source markers"
                    )));
                }
                if parent.is_none() && count == [0; 3] {
                    return Err(Error::Other(format!(
                        "comment {id} is an orphan root with no source range or reference"
                    )));
                }
            }
        }
        Ok(())
    }
}
