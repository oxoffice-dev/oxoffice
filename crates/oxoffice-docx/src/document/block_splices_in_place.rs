//! In-place direct-body block insertions: `insert_content`, `clone_content`,
//! `import_fragment` (including `insert_document`), and `insert_html_fragment`.
//!
//! See `specs/2026-11-24-staged-edits-in-place.md`. Each route validates and
//! prepares the inserted blocks without serializing or reopening the rest of
//! the main document body, splices them under a `BodyBlocks { slot, count: 0 }`
//! unit (plus any package/style/numbering units the operation touches), and
//! verifies against the staged route in debug builds.

use super::fragment_checks::{
    content_fragment_for_insertion, fragment_holds_comment_anchors, fragment_holds_note_references,
    freshen_content_fragment_identities, freshen_taken_content_fragment_identities,
    referenced_relationships, reject_section_owning_content_fragment, without_w14_identities,
};
use super::story_text::bookmark_marker_spans;
use super::*;

fn is_direct_body_block(block: &BodyContent) -> bool {
    matches!(
        block,
        BodyContent::Paragraph(_) | BodyContent::Table(_) | BodyContent::ContentControl(_)
    )
}

/// Check that `content` can be inserted directly into `w:body`, matching
/// `BlockSlot::check_takes` for `ContainerTakes::Blocks`.
fn check_body_takes_content(content: &[u8]) -> Result<()> {
    let (items, _) = super::block_locations::block_kinds(content)?;
    if items > 0 {
        return Err(Error::Other(
            "a repeating section item stays directly in the content of a repeating section: \
             copy or move it before another item or to control_end(story, section), or add \
             one with repeat_content_control"
                .to_owned(),
        ));
    }
    Ok(())
}

/// Strip namespace declarations on each top-level child element's start/empty
/// tag in `children` that duplicate bindings already in force in `root_scope`.
pub(crate) fn strip_root_scope_from_children(
    children: &[u8],
    root_scope: &BTreeMap<String, String>,
) -> Option<Vec<u8>> {
    if children.is_empty() {
        return Some(Vec::new());
    }
    let mut reader = oxoffice_core::xml_reader::Reader::from_reader(children);
    reader.config_mut().trim_text(false);
    let mut depth = 0usize;
    let mut edits: Vec<(Range<usize>, Vec<u8>)> = Vec::new();
    let mut buffer = Vec::new();
    loop {
        let before = usize::try_from(reader.buffer_position()).ok()?;
        let event = reader.read_event_into(&mut buffer).ok()?;
        let after = usize::try_from(reader.buffer_position()).ok()?;
        match event {
            Event::Start(element) => {
                if depth == 0
                    && let Some(rewritten) = strip_start_tag_scope(&element, false, root_scope)?
                {
                    edits.push((before..after, rewritten));
                }
                depth += 1;
            }
            Event::Empty(element) => {
                if depth == 0
                    && let Some(rewritten) = strip_start_tag_scope(&element, true, root_scope)?
                {
                    edits.push((before..after, rewritten));
                }
            }
            Event::End(_) => {
                depth = depth.checked_sub(1)?;
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    if depth != 0 {
        return None;
    }
    if edits.is_empty() {
        return Some(children.to_vec());
    }
    let mut out = children.to_vec();
    for (range, replacement) in edits.into_iter().rev() {
        out.splice(range, replacement);
    }
    Some(out)
}

fn strip_start_tag_scope(
    element: &BytesStart<'_>,
    empty: bool,
    root_scope: &BTreeMap<String, String>,
) -> Option<Option<Vec<u8>>> {
    let mut kept = BytesStart::new(String::from_utf8(element.name().as_ref().to_vec()).ok()?);
    let mut removed = false;
    for attribute in element.attributes() {
        let attribute = attribute.ok()?;
        let key = attribute.key.as_ref();
        let prefix = match key {
            b"xmlns" => Some(""),
            _ => key
                .strip_prefix(b"xmlns:")
                .and_then(|p| std::str::from_utf8(p).ok()),
        };
        if let Some(prefix) = prefix
            && let Ok(value) = oxoffice_core::xml::attribute_text(&attribute)
            && root_scope.get(prefix).map(String::as_str) == Some(value.as_ref())
        {
            removed = true;
            continue;
        }
        kept.push_attribute(attribute);
    }
    if !removed {
        return Some(None);
    }
    let mut out = Vec::new();
    let mut writer = Writer::new(&mut out);
    let event = if empty {
        Event::Empty(kept)
    } else {
        Event::Start(kept)
    };
    writer.write_event(event).ok()?;
    Some(Some(out))
}

/// Compute the in-scope namespace bindings immediately inside `<w:body>` of an
/// empty body frame (`head`, `tail`).
pub(crate) fn empty_body_root_scope(head: &[u8], tail: &[u8]) -> Result<BTreeMap<String, String>> {
    let mut sample = Vec::with_capacity(head.len() + 6 + tail.len());
    sample.extend_from_slice(head);
    sample.extend_from_slice(b"<w:p/>");
    sample.extend_from_slice(tail);
    story_namespace_scope_at(&sample, head.len())
}

/// Whether `fragment` carries any unpaired bookmark start or end marker.
/// Unpaired markers keep their ID on paste and may collide with an existing
/// whole bookmark in the document; leave them to the staged route.
fn fragment_has_unpaired_bookmark(fragment: &ContentFragment) -> Result<bool> {
    let mut starts = HashSet::new();
    let mut ends = HashSet::new();
    for piece in fragment
        .markers
        .before
        .iter()
        .chain(std::iter::once(&fragment.xml))
        .chain(&fragment.markers.after)
    {
        for marker in bookmark_marker_spans(piece)? {
            if marker.start {
                starts.insert(marker.id);
            } else {
                ends.insert(marker.id);
            }
        }
    }
    Ok(starts != ends)
}

/// Whether a serialized `DocumentFragment` package carries companion stories
/// (footnotes, endnotes, comments, headers, or footers) whose import updates
/// parts directly and relies on a staged reopen to synchronize models.
fn fragment_package_needs_staged_import(bytes: &[u8]) -> bool {
    let Ok(package) = OpcPackage::from_reader(std::io::Cursor::new(bytes)) else {
        return false;
    };
    let Some(main_part) = package.main_document_part() else {
        return false;
    };
    if let Some(rels) = package.get_part_rels(&main_part) {
        for rel in &rels.items {
            if matches!(
                rel.rel_type.as_str(),
                rel_types::FOOTNOTES
                    | rel_types::ENDNOTES
                    | rel_types::COMMENTS
                    | rel_types::HEADER
                    | rel_types::FOOTER
            ) || rel.rel_type.ends_with("/commentsExtended")
            {
                return true;
            }
        }
    }
    package.parts.keys().any(|name| {
        let lower = name.to_ascii_lowercase();
        lower.contains("/footnotes")
            || lower.contains("/endnotes")
            || lower.contains("/comments")
            || lower.contains("/header")
            || lower.contains("/footer")
    })
}

impl Document {
    /// Check that inserting `parsed` at `insert_slot` introduces no retained
    /// nested namespace owner, and preserve `unsavable_body_edit_cache` when
    /// `savable_before` held and no non-Word namespace declarations were added.
    pub(crate) fn keep_body_savable_after_splice(
        &mut self,
        insert_slot: usize,
        inserted_count: usize,
        savable_before: bool,
        same_declarations: bool,
    ) {
        if !savable_before || !same_declarations {
            return;
        }
        let has_custom_owner = self
            .document
            .body
            .content
            .get(insert_slot..insert_slot + inserted_count)
            .is_none_or(|blocks| {
                blocks.iter().any(|block| {
                    self.block_holds_custom_nested_namespace_owner(block)
                        .unwrap_or(true)
                })
            });
        if !has_custom_owner {
            self.keep_body_savable_after_swap();
        }
    }

    #[cfg(debug_assertions)]
    pub(crate) fn direct_body_dest_location(&self, dest_slot: usize) -> ContentLocation {
        if dest_slot == self.document.body.content.len() {
            let body = self
                .stories()
                .expect("stories list")
                .into_iter()
                .find(|story| story.kind == StoryKind::Body && story.owner_index == 0)
                .expect("body story exists");
            ContentLocation::end(body)
        } else {
            self.direct_body_item_location(dest_slot)
                .expect("destination direct body block has a checked location")
                .expect("destination direct body block has a location")
        }
    }

    /// Insert `fragment` before direct body block `dest_slot` (or at the end
    /// when `dest_slot == content.len()`) in place under one `BodyBlocks`
    /// insertion unit. Returns `Ok(None)` without changing the document when
    /// the staged route is required.
    #[doc(hidden)]
    pub fn insert_body_fragment_in_place(
        &mut self,
        dest_slot: usize,
        fragment: ContentFragment,
    ) -> Result<Option<()>> {
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        #[cfg(debug_assertions)]
        let staged_fragment = fragment.clone();
        let result = self.insert_body_fragment_in_place_unchecked(dest_slot, fragment);
        #[cfg(debug_assertions)]
        if !matches!(result, Ok(None)) {
            let dest_loc = before.direct_body_dest_location(dest_slot);
            let oracle_result = match &result {
                Ok(_) => Ok(()),
                Err(error) => Err(Error::Other(error.to_string())),
            };
            self.assert_in_place_matches_staged_declarations_aside(
                before,
                &oracle_result,
                |staged| staged.insert_content_staged(&dest_loc, staged_fragment),
            );
        }
        result
    }

    fn insert_body_fragment_in_place_unchecked(
        &mut self,
        dest_slot: usize,
        mut fragment: ContentFragment,
    ) -> Result<Option<()>> {
        if self.tracking.is_some() || self.unsavable_body_edit().is_some() {
            return Ok(None);
        }
        let len = self.document.body.content.len();
        if dest_slot > len {
            return Ok(None);
        }
        if dest_slot < len && !is_direct_body_block(&self.document.body.content[dest_slot]) {
            return Ok(None);
        }
        if fragment_holds_note_references(&fragment)? || fragment_has_unpaired_bookmark(&fragment)?
        {
            return Ok(None);
        }
        let closed = close_content_fragment_namespaces(&fragment.xml, &fragment.namespace_scope)?;
        check_body_takes_content(&closed)?;
        reject_section_owning_content_fragment(&fragment)?;

        let insert_slot = if dest_slot == len {
            len
        } else {
            self.block_insertion_index(dest_slot)
        };
        let (head, tail) = self.empty_body_frame()?;
        let root_scope = empty_body_root_scope(&head, &tail)?;
        let story = StoryId::new(StoryKind::Body, self.doc_part_name.clone(), 0);
        let savable_before = self.body_known_savable();

        let mut declined = false;
        let mut inserted_count = 0usize;
        let mut same_declarations = false;
        let edit = self.edit_in_place(
            &[EditUnit::BodyBlocks {
                slot: insert_slot,
                count: 0,
            }],
            |document| {
                freshen_taken_content_fragment_identities(document, &mut fragment)?;
                let fragment_xml = content_fragment_for_insertion(document, &story, &fragment)?;
                let fragment_xml = without_w14_identities(&fragment_xml, &fragment.namespace_scope);
                if OpcPackage::reject_part_xml_characters(&document.doc_part_name, &fragment_xml)
                    .is_err()
                {
                    declined = true;
                    return Err(Error::Other(String::new()));
                }
                let Some(stripped) = strip_root_scope_from_children(&fragment_xml, &root_scope)
                else {
                    declined = true;
                    return Err(Error::Other(String::new()));
                };
                let Some(parsed) = Self::reparse_body_children(&head, &tail, &stripped) else {
                    declined = true;
                    return Err(Error::Other(String::new()));
                };
                for block in &parsed {
                    if document.block_holds_custom_nested_namespace_owner(block)? {
                        declined = true;
                        return Err(Error::Other(String::new()));
                    }
                }
                same_declarations =
                    crate::content_control::declares_only_word_extensions(b"", &stripped);
                inserted_count = parsed.len();
                document
                    .document
                    .body
                    .content
                    .splice(insert_slot..insert_slot, parsed);
                document.record_body_unit_after(0, inserted_count);
                Ok(())
            },
        );
        if declined {
            return Ok(None);
        }
        edit?;
        self.keep_body_savable_after_splice(
            insert_slot,
            inserted_count,
            savable_before,
            same_declarations,
        );
        Ok(Some(()))
    }

    /// Clone direct body block `from_slot` (and its owned bookmark markers)
    /// before direct body block `to_slot` (or at the end when
    /// `to_slot == content.len()`) in place under one `BodyBlocks` unit.
    #[doc(hidden)]
    pub fn clone_body_block_in_place(
        &mut self,
        from_slot: usize,
        to_slot: usize,
    ) -> Result<Option<()>> {
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = self.clone_body_block_in_place_unchecked(from_slot, to_slot);
        #[cfg(debug_assertions)]
        if !matches!(result, Ok(None)) {
            let source_loc = before
                .direct_body_item_location(from_slot)
                .expect("source direct body block has a checked location")
                .expect("source direct body block has a location");
            let dest_loc = before.direct_body_dest_location(to_slot);
            let oracle_result = match &result {
                Ok(_) => Ok(()),
                Err(error) => Err(Error::Other(error.to_string())),
            };
            self.assert_in_place_matches_staged_declarations_aside(
                before,
                &oracle_result,
                |staged| staged.clone_content(&source_loc, &dest_loc),
            );
        }
        result
    }

    fn clone_body_block_in_place_unchecked(
        &mut self,
        from_slot: usize,
        to_slot: usize,
    ) -> Result<Option<()>> {
        if self.tracking.is_some() || self.unsavable_body_edit().is_some() {
            return Ok(None);
        }
        let len = self.document.body.content.len();
        if from_slot >= len || to_slot > len {
            return Ok(None);
        }
        if !is_direct_body_block(&self.document.body.content[from_slot]) {
            return Ok(None);
        }
        if to_slot < len && !is_direct_body_block(&self.document.body.content[to_slot]) {
            return Ok(None);
        }
        if self.block_holds_custom_nested_namespace_owner(&self.document.body.content[from_slot])? {
            return Ok(None);
        }

        let story = StoryId::new(StoryKind::Body, self.doc_part_name.clone(), 0);
        let part = self
            .document
            .standalone_body_item_xml(&self.document.body.content[from_slot])?;
        let owner = scan_story_owners(&part, StoryKind::Body)?
            .into_iter()
            .find(|owner| owner.kind == StoryKind::Body)
            .ok_or_else(|| Error::Other("standalone body item has no body owner".into()))?;
        let items = direct_story_content_items(&part, &owner)?;
        let [item] = items.as_slice() else {
            return Ok(None);
        };
        if super::block_locations::unpaired_complex_field_marker(
            &part,
            std::slice::from_ref(&item.full),
        )?
        .is_some()
        {
            return Ok(None);
        }

        let owned = self.owned_bookmark_markers(from_slot, from_slot..from_slot + 1)?;
        let mut before_markers = Vec::with_capacity(owned.before.len());
        for &slot in &owned.before {
            before_markers.push(
                self.document
                    .body_item_xml(&self.document.body.content[slot])?,
            );
        }
        let mut after_markers = Vec::with_capacity(owned.after.len());
        for &slot in &owned.after {
            after_markers.push(
                self.document
                    .body_item_xml(&self.document.body.content[slot])?,
            );
        }

        let mut fragment = ContentFragment {
            kind: item.kind,
            xml: part[item.full.clone()].to_vec(),
            source_part_name: Some(self.doc_part_name.clone()),
            source_story_kind: Some(StoryKind::Body),
            source_owner_index: Some(0),
            namespace_scope: story_namespace_scope_at(&part, item.full.start)?,
            relationships: Vec::new(),
            markers: FragmentMarkers {
                before: before_markers,
                after: after_markers,
            },
        };
        reject_section_owning_content_fragment(&fragment)?;
        fragment.relationships = referenced_relationships(self, &story, &fragment)?;
        if fragment_holds_note_references(&fragment)? || fragment_holds_comment_anchors(&fragment)?
        {
            // The staged route copies the notes and the comments, which are
            // other parts than the body.
            return Ok(None);
        }
        let closed = close_content_fragment_namespaces(&fragment.xml, &fragment.namespace_scope)?;
        check_body_takes_content(&closed)?;

        let insert_slot = if to_slot == len {
            len
        } else {
            self.block_insertion_index(to_slot)
        };
        let (head, tail) = self.empty_body_frame()?;
        let root_scope = empty_body_root_scope(&head, &tail)?;
        let savable_before = self.body_known_savable();

        let mut declined = false;
        let mut inserted_count = 0usize;
        let mut same_declarations = false;
        let edit = self.edit_in_place(
            &[EditUnit::BodyBlocks {
                slot: insert_slot,
                count: 0,
            }],
            |document| {
                freshen_content_fragment_identities(document, &mut fragment)?;
                let fragment_xml = content_fragment_for_insertion(document, &story, &fragment)?;
                if OpcPackage::reject_part_xml_characters(&document.doc_part_name, &fragment_xml)
                    .is_err()
                {
                    declined = true;
                    return Err(Error::Other(String::new()));
                }
                let Some(stripped) = strip_root_scope_from_children(&fragment_xml, &root_scope)
                else {
                    declined = true;
                    return Err(Error::Other(String::new()));
                };
                let Some(parsed) = Self::reparse_body_children(&head, &tail, &stripped) else {
                    declined = true;
                    return Err(Error::Other(String::new()));
                };
                for block in &parsed {
                    if document.block_holds_custom_nested_namespace_owner(block)? {
                        declined = true;
                        return Err(Error::Other(String::new()));
                    }
                }
                same_declarations =
                    crate::content_control::declares_only_word_extensions(b"", &stripped);
                inserted_count = parsed.len();
                document
                    .document
                    .body
                    .content
                    .splice(insert_slot..insert_slot, parsed);
                document.record_body_unit_after(0, inserted_count);
                Ok(())
            },
        );
        if declined {
            return Ok(None);
        }
        edit?;
        self.keep_body_savable_after_splice(
            insert_slot,
            inserted_count,
            savable_before,
            same_declarations,
        );
        Ok(Some(()))
    }

    /// Import a cross-document `fragment` before direct body block `dest_slot`
    /// (or at the end when `dest_slot == content.len()`) in place when the
    /// fragment carries no companion stories (notes, comments, headers,
    /// footers) or final section properties.
    #[doc(hidden)]
    pub fn import_fragment_in_body(
        &mut self,
        dest_slot: usize,
        fragment: &DocumentFragment,
        policy: FragmentConflictPolicy,
    ) -> Result<Option<()>> {
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = self.import_fragment_in_body_unchecked(dest_slot, fragment, policy);
        #[cfg(debug_assertions)]
        if !matches!(result, Ok(None)) {
            let dest_loc = before.direct_body_dest_location(dest_slot);
            let oracle_result = match &result {
                Ok(_) => Ok(()),
                Err(error) => Err(Error::Other(error.to_string())),
            };
            self.assert_in_place_matches_staged_declarations_aside(
                before,
                &oracle_result,
                |staged| staged.import_fragment(&dest_loc, fragment, policy),
            );
        }
        result
    }

    fn import_fragment_in_body_unchecked(
        &mut self,
        dest_slot: usize,
        fragment: &DocumentFragment,
        policy: FragmentConflictPolicy,
    ) -> Result<Option<()>> {
        if self.tracking.is_some() || self.unsavable_body_edit().is_some() {
            return Ok(None);
        }
        let len = self.document.body.content.len();
        if dest_slot > len {
            return Ok(None);
        }
        if dest_slot < len && !is_direct_body_block(&self.document.body.content[dest_slot]) {
            return Ok(None);
        }
        if fragment.contains_section_properties()
            || fragment_package_needs_staged_import(&fragment.package)
        {
            return Ok(None);
        }

        let insert_slot = if dest_slot == len {
            len
        } else {
            self.block_insertion_index(dest_slot)
        };
        let (head, tail) = self.empty_body_frame()?;
        let root_scope = empty_body_root_scope(&head, &tail)?;
        let part_name = self.doc_part_name.clone();
        let savable_before = self.body_known_savable();

        let mut declined = false;
        let mut inserted_count = 0usize;
        let mut same_declarations = false;
        let edit = self.edit_in_place(
            &[
                EditUnit::BodyBlocks {
                    slot: insert_slot,
                    count: 0,
                },
                EditUnit::Parts,
                EditUnit::Styles,
                EditUnit::Numbering,
                EditUnit::Settings,
                EditUnit::FontTable,
                EditUnit::Theme,
            ],
            |document| {
                let imported_xml = fragment.import_content_staged(
                    document,
                    &part_name,
                    policy,
                    false,
                    &mut Vec::new(),
                )?;
                check_body_takes_content(&imported_xml)?;
                if OpcPackage::reject_part_xml_characters(&document.doc_part_name, &imported_xml)
                    .is_err()
                {
                    declined = true;
                    return Err(Error::Other(String::new()));
                }
                let Some(stripped) = strip_root_scope_from_children(&imported_xml, &root_scope)
                else {
                    declined = true;
                    return Err(Error::Other(String::new()));
                };
                let Some(parsed) = Self::reparse_body_children(&head, &tail, &stripped) else {
                    declined = true;
                    return Err(Error::Other(String::new()));
                };
                for block in &parsed {
                    if document.block_holds_custom_nested_namespace_owner(block)? {
                        declined = true;
                        return Err(Error::Other(String::new()));
                    }
                }
                same_declarations =
                    crate::content_control::declares_only_word_extensions(b"", &stripped);
                inserted_count = parsed.len();
                document
                    .document
                    .body
                    .content
                    .splice(insert_slot..insert_slot, parsed);
                document.record_body_unit_after(0, inserted_count);
                Ok(())
            },
        );
        if declined {
            return Ok(None);
        }
        edit?;
        self.keep_body_savable_after_splice(
            insert_slot,
            inserted_count,
            savable_before,
            same_declarations,
        );
        Ok(Some(()))
    }

    /// Project and insert one HTML fragment before direct body block
    /// `dest_slot` (or at the end when `dest_slot == content.len()`) in place.
    #[doc(hidden)]
    pub fn insert_html_in_body(
        &mut self,
        dest_slot: usize,
        html: &str,
        images: &[crate::HtmlImageResource<'_>],
    ) -> Result<Option<Vec<crate::HtmlDiagnostic>>> {
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = self.insert_html_in_body_unchecked(dest_slot, html, images);
        #[cfg(debug_assertions)]
        if !matches!(result, Ok(None)) {
            let dest_loc = before.direct_body_dest_location(dest_slot);
            let oracle_result = match &result {
                Ok(Some(diagnostics)) => Ok(diagnostics.clone()),
                Ok(None) => unreachable!(),
                Err(error) => Err(Error::Other(error.to_string())),
            };
            self.assert_in_place_matches_staged_declarations_aside(
                before,
                &oracle_result,
                |staged| {
                    staged
                        .insert_html_fragment(&dest_loc, html, images)
                        .map(|inserted| inserted.diagnostics)
                },
            );
        }
        result
    }

    fn insert_html_in_body_unchecked(
        &mut self,
        dest_slot: usize,
        html: &str,
        images: &[crate::HtmlImageResource<'_>],
    ) -> Result<Option<Vec<crate::HtmlDiagnostic>>> {
        if self.tracking.is_some() || self.unsavable_body_edit().is_some() {
            return Ok(None);
        }
        let len = self.document.body.content.len();
        if dest_slot > len {
            return Ok(None);
        }
        if dest_slot < len && !is_direct_body_block(&self.document.body.content[dest_slot]) {
            return Ok(None);
        }

        let insert_slot = if dest_slot == len {
            len
        } else {
            self.block_insertion_index(dest_slot)
        };
        let story = StoryId::new(StoryKind::Body, self.doc_part_name.clone(), 0);
        let savable_before = self.body_known_savable();

        let mut inserted_count = 0usize;
        let mut declined = false;
        let diagnostics = self.edit_in_place(
            &[
                EditUnit::BodyBlocks {
                    slot: insert_slot,
                    count: 0,
                },
                EditUnit::Parts,
                EditUnit::Styles,
                EditUnit::Numbering,
            ],
            |document| {
                let projected = crate::html::project_html_fragment(
                    document,
                    &story,
                    html,
                    images,
                    crate::html::FragmentPlace::Body(Some(insert_slot)),
                )?;
                for block in &projected.content {
                    if document.block_holds_custom_nested_namespace_owner(block)? {
                        declined = true;
                        return Err(Error::Other(String::new()));
                    }
                }
                inserted_count = projected.content.len();
                document
                    .document
                    .body
                    .content
                    .splice(insert_slot..insert_slot, projected.content);
                document.record_body_unit_after(0, inserted_count);
                Ok(projected.diagnostics)
            },
        );
        if declined {
            return Ok(None);
        }
        let diagnostics = diagnostics?;
        self.keep_body_savable_after_splice(insert_slot, inserted_count, savable_before, true);
        Ok(Some(diagnostics))
    }
}
