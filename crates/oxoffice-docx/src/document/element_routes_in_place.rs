//! The element XML replacements of a direct body paragraph, of one of its
//! runs and of a section's properties, and the scoped text replacement in a
//! direct body paragraph, edited in place.
//!
//! See `specs/2026-11-24-staged-edits-in-place.md`. Each route writes the
//! one direct body block it changes alone, between the head and the tail of
//! the main part (`body_block_item`), reads it back and swaps it in under a
//! `BodyBlocks { slot, count: 1 }` unit; the body's last section properties
//! go under `SectionProperties { index }`. Nothing is staged, saved or reopened. A location
//! the route does not take answers `Ok(None)` and changes nothing: the caller
//! keeps today's staged route, which debug builds also run as the oracle of
//! every other answer.

use super::element_routes::paragraph_owned_section_profiles;
use super::fragment_checks::{
    WordXmlOwner, content_fragment_for_insertion,
    validate_element_owner_relationships_in_checked_story,
};
use super::story_text::bookmark_marker_spans;
use super::*;

/// Whether `incoming`, the XML that replaces the XML `previous` of a
/// paragraph, a run, a table or a cell, names the same comment and bookmark
/// markers in the same order, every note `previous` references, and no id
/// the registry does not hold for `previous` (drawing, bookmark, content
/// control and permission ids, each at most as often). Then the replacement
/// removes no note, comment or bookmark another part of the body could still
/// name, and reserves no id: nothing outside the element needs reading.
/// `false` for anything else, and for XML these scans do not read, which the
/// staged route answers.
pub(super) fn same_element_identities(previous: &[u8], incoming: &[u8]) -> bool {
    let comments = |xml: &[u8]| {
        crate::comments::comment_source_markers(xml).map(|markers| {
            markers
                .iter()
                .map(|marker| (marker.id, marker.family))
                .collect::<Vec<_>>()
        })
    };
    let bookmarks = |xml: &[u8]| {
        bookmark_marker_spans(xml).map(|markers| {
            markers
                .into_iter()
                .map(|marker| (marker.start, marker.id))
                .collect::<Vec<_>>()
        })
    };
    let definitions = |xml: &[u8]| {
        scan_identifier_definitions(xml, &STORY_CATEGORIES.into_iter().collect()).map(
            |definitions| {
                let mut counts = HashMap::<IdentifierDefinition, usize>::new();
                for definition in definitions {
                    *counts.entry(definition).or_default() += 1;
                }
                counts
            },
        )
    };
    let same = || -> Result<bool> {
        if comments(previous)? != comments(incoming)?
            || bookmarks(previous)? != bookmarks(incoming)?
        {
            return Ok(false);
        }
        let (before, after) = (
            content::note_reference_ids_in(previous)?,
            content::note_reference_ids_in(incoming)?,
        );
        if !before.footnotes.is_subset(&after.footnotes)
            || !before.endnotes.is_subset(&after.endnotes)
        {
            return Ok(false);
        }
        let (Some(held), Some(written)) = (definitions(previous), definitions(incoming)) else {
            return Ok(false);
        };
        Ok(written
            .iter()
            .all(|(definition, count)| held.get(definition).is_some_and(|held| held >= count)))
    };
    same().unwrap_or(false)
}

/// `block` without the namespace declarations of its first start tag that
/// bind a prefix to the namespace `scope`, the bindings in force around the
/// block, already binds it to: the same element in the same namespaces.
/// `None` when the block does not start with a start tag.
pub(super) fn without_declarations_in_scope(
    block: &[u8],
    scope: &BTreeMap<String, String>,
) -> Option<Vec<u8>> {
    let mut reader = oxoffice_core::xml_reader::Reader::from_reader(block);
    reader.config_mut().trim_text(false);
    let (element, empty) = match reader.read_event().ok()? {
        Event::Start(element) => (element, false),
        Event::Empty(element) => (element, true),
        _ => return None,
    };
    let end = reader.buffer_position() as usize;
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
            && scope.get(prefix).map(String::as_str) == Some(value.as_ref())
        {
            removed = true;
            continue;
        }
        kept.push_attribute(attribute);
    }
    if !removed {
        return Some(block.to_vec());
    }
    let mut out = Vec::with_capacity(block.len());
    let mut writer = Writer::new(&mut out);
    let event = if empty {
        Event::Empty(kept)
    } else {
        Event::Start(kept)
    };
    writer.write_event(event).ok()?;
    out.extend_from_slice(&block[end..]);
    Some(out)
}

/// A direct body block read from the XML an edit wrote, and whether the edit
/// declares no namespace the block did not declare but Word's extensions.
pub(super) struct EditedBlock {
    pub(super) block: BodyContent,
    same_declarations: bool,
}

impl Document {
    /// The direct body paragraph a location names, written alone in its
    /// block ([`Self::body_block_item`]), when `location` is a paragraph of
    /// the main part's body that is itself the direct body block `block`
    /// names. `None` for any other location, and for a body that cannot be
    /// saved after a typed edit.
    fn direct_paragraph_block_item(
        &self,
        location: &ContentLocation,
        block: crate::ControlBlock,
    ) -> Result<Option<BodyBlockItem>> {
        let story = &location.story;
        if story.kind != StoryKind::Body
            || story.owner_index != 0
            || block.owner_index != 0
            || block.item_index != 0
            || location.is_end
            || location.index_path.len() != 1
            || location.item_kind != StoryItemKind::Paragraph
            || story.part_name != self.doc_part_name
            || !matches!(
                self.document.body.content.get(block.slot),
                Some(BodyContent::Paragraph(_))
            )
        {
            return Ok(None);
        }
        if self.block_holds_nested_namespace_owner(&self.document.body.content[block.slot])? {
            return Ok(None);
        }
        self.body_block_item(
            block.slot,
            (StoryKind::Body, 0),
            0,
            StoryItemKind::Paragraph,
        )
    }

    /// Swap in the paragraph or table `fragment` holds for the direct body
    /// block of `source` at `slot`, an item of `story` whose
    /// namespace-complete XML is `previous`, as the staged element
    /// replacement splices it: `Some(changed)`. `None`, changing nothing,
    /// when the replacement changes a marker or an id
    /// ([`same_element_identities`]) or does not read back as it writes.
    pub(super) fn swap_checked_item_in_block(
        &mut self,
        story: &StoryId,
        slot: usize,
        source: &BodyBlockItem,
        previous: &[u8],
        fragment: ContentFragment,
    ) -> Result<Option<bool>> {
        if !same_element_identities(previous, &fragment.xml) {
            return Ok(None);
        }
        let scope = story_namespace_scope_at(&source.xml, source.item.start)?;
        let original = close_content_fragment_namespaces(&source.xml[source.item.clone()], &scope)?;
        let incoming = close_content_fragment_namespaces(&fragment.xml, &fragment.namespace_scope)?;
        if paragraph_owned_section_profiles(&original)?
            != paragraph_owned_section_profiles(&incoming)?
        {
            return Err(Error::Other("element XML changed or introduced paragraph-owned section properties are unsupported, use the checked section owner".into()));
        }
        let replacement = content_fragment_for_insertion(self, story, &fragment)?;
        let replacement = close_content_fragment_namespaces(&replacement, &scope)?;
        let mut updated = source.xml.clone();
        updated.splice(source.item.clone(), replacement);
        self.swap_block_xml(slot, source, &updated)
    }

    /// Swap in the block `updated`, an edit of `source`'s XML, for the
    /// direct body block at `slot`: `Some(changed)`. `None`, changing
    /// nothing, when the edit changed the head or the tail of the part or the
    /// block does not read back as it writes.
    pub(super) fn swap_block_xml(
        &mut self,
        slot: usize,
        source: &BodyBlockItem,
        updated: &[u8],
    ) -> Result<Option<bool>> {
        self.edited_block(source, updated)?
            .map(|edited| self.swap_edited_block(slot, edited))
            .transpose()
    }

    /// The direct body block that `updated`, an edit of `source`'s XML,
    /// reads as. `None` when the edit changed the head or the tail of the
    /// part or the block does not read back as it writes.
    pub(super) fn edited_block(
        &self,
        source: &BodyBlockItem,
        updated: &[u8],
    ) -> Result<Option<EditedBlock>> {
        if updated.len() < source.head.len() + source.tail
            || updated[..source.head.len()] != source.head[..]
            || updated[updated.len() - source.tail..] != *source.tail_bytes()
        {
            return Ok(None);
        }
        // The staged splice declares the part's namespaces again on the
        // block; the model writes them once, on the root.
        let scope = story_namespace_scope_at(&source.xml, source.item.start)?;
        let Some(block) = without_declarations_in_scope(source.block_of(updated), &scope) else {
            return Ok(None);
        };
        let Some(parsed) = Self::reparse_body_block(&source.head, source.tail_bytes(), &block)
        else {
            return Ok(None);
        };
        Ok(Some(EditedBlock {
            same_declarations: crate::content_control::declares_only_word_extensions(
                source.block_of(&source.xml),
                &block,
            ),
            block: parsed,
        }))
    }

    /// Swap in `edited` for the direct body block at `slot` it was read from,
    /// and answer whether the body changed.
    pub(super) fn swap_edited_block(&mut self, slot: usize, edited: EditedBlock) -> Result<bool> {
        // `body_block_item` answered that the body saves after a typed edit;
        // keep that answer only when the swap introduces no non-Word namespace
        // declaration and neither the old nor the new block holds a retained
        // nested namespace owner.
        let old_held_owner = self
            .document
            .body
            .content
            .get(slot)
            .map(|existing| self.block_holds_nested_namespace_owner(existing))
            .transpose()?
            .unwrap_or(false);
        let new_holds_owner = self.block_holds_nested_namespace_owner(&edited.block)?;
        let changed = self.replace_body_block_in_place(slot, edited.block)?;
        if changed {
            if !edited.same_declarations || old_held_owner || new_holds_owner {
                self.invalidate_layout();
            } else {
                self.keep_body_savable_after_swap();
            }
        }
        Ok(changed)
    }

    /// [`Self::replace_paragraph_xml`] on a direct body paragraph, the block
    /// `block` names (found by the caller), edited in place under a
    /// `BodyBlocks { slot, count: 1 }` unit: `Some(changed)`, with the
    /// staged route's checks and errors; a refusal changes nothing. `None`,
    /// changing nothing, for any other location, a body that cannot be saved
    /// after a typed edit, a replacement that changes a comment or bookmark
    /// marker, drops a note reference or writes an id the paragraph did not
    /// hold, and XML that does not read back as it writes: the caller then
    /// takes [`Self::replace_paragraph_xml`].
    #[doc(hidden)]
    pub fn replace_paragraph_xml_in_block(
        &mut self,
        location: &ContentLocation,
        block: crate::ControlBlock,
        xml: &str,
    ) -> Result<Option<bool>> {
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = self.replace_paragraph_xml_in_block_unchecked(location, block, xml);
        #[cfg(debug_assertions)]
        self.assert_block_route_matches_staged(
            before,
            &result,
            true,
            |_| (),
            |staged| {
                let location = staged.fingerprinted(location);
                staged.replace_paragraph_xml(&location, xml)
            },
        );
        result
    }

    fn replace_paragraph_xml_in_block_unchecked(
        &mut self,
        location: &ContentLocation,
        block: crate::ControlBlock,
        xml: &str,
    ) -> Result<Option<bool>> {
        let Some(source) = self.direct_paragraph_block_item(location, block)? else {
            return Ok(None);
        };
        let Some(selected) = self.direct_body_paragraph_xml(block.slot)? else {
            return Ok(None);
        };
        if self.tracking.is_some() {
            let mut paragraph = CT_P::from_xml_fragment_checked(xml.as_bytes())?;
            if !same_element_identities(&selected, xml.as_bytes()) {
                return Ok(None);
            }
            let Some(BodyContent::Paragraph(current)) = self.document.body.content.get(block.slot)
            else {
                return Ok(None);
            };
            if current
                .properties
                .as_ref()
                .and_then(|properties| properties.sect_pr.as_ref())
                .is_some()
                || paragraph
                    .properties
                    .as_ref()
                    .and_then(|properties| properties.sect_pr.as_ref())
                    .is_some()
            {
                return Ok(None);
            }
            let before = current.as_ref().clone();
            self.localize_run_styles(&mut paragraph);
            if validate_element_owner_relationships_in_checked_story(
                self,
                &location.story,
                WordXmlOwner::Paragraph(&paragraph),
            )
            .is_err()
            {
                return Ok(None);
            }
            let savable_before = self.unsavable_body_edit_cache.get() == Some(&None);
            let old_held_owner =
                self.block_holds_nested_namespace_owner(&self.document.body.content[block.slot])?;
            self.edit_in_place(
                &[EditUnit::BodyBlocks {
                    slot: block.slot,
                    count: 1,
                }],
                |document| {
                    let redlined = document.redline_edited_paragraph(&before, paragraph)?;
                    document.document.body.content[block.slot] =
                        BodyContent::Paragraph(Box::new(redlined));
                    Ok(())
                },
            )?;
            let changed = self.take_last_edit_changed();
            if changed && !old_held_owner {
                self.keep_body_savable_after_typed_insert(block.slot, savable_before);
            }
            return Ok(Some(changed));
        }
        if selected == xml.as_bytes() {
            return Ok(Some(false));
        }
        let paragraph = CT_P::from_xml_fragment_checked(xml.as_bytes())?;
        let context = edited_paragraph_ancestor_context(&source.xml, source.item.start)?;
        admit_edited_paragraph(&selected, xml.as_bytes(), &context)?;
        validate_element_owner_relationships_in_checked_story(
            self,
            &location.story,
            WordXmlOwner::Paragraph(&paragraph),
        )?;
        let fragment = ContentFragment {
            kind: StoryItemKind::Paragraph,
            xml: xml.as_bytes().to_vec(),
            namespace_scope: BTreeMap::new(),
            source_part_name: Some(location.story.part_name.clone()),
            source_story_kind: Some(location.story.kind),
            source_owner_index: Some(location.story.owner_index),
            relationships: Vec::new(),
            markers: FragmentMarkers::default(),
        };
        self.swap_checked_item_in_block(&location.story, block.slot, &source, &selected, fragment)
    }

    /// [`Self::replace_run_xml`] on a run of a direct body paragraph, the
    /// block `block` names, edited in place as
    /// [`Self::replace_paragraph_xml_in_block`] edits the paragraph, with the
    /// same `None` cases.
    #[doc(hidden)]
    pub fn replace_run_xml_in_block(
        &mut self,
        position: &StoryRunPosition,
        block: crate::ControlBlock,
        xml: &str,
    ) -> Result<Option<bool>> {
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = self.replace_run_xml_in_block_unchecked(position, block, xml);
        #[cfg(debug_assertions)]
        self.assert_block_route_matches_staged(
            before,
            &result,
            true,
            |_| (),
            |staged| {
                let position = StoryRunPosition {
                    location: staged.fingerprinted(&position.location),
                    run_index: position.run_index,
                };
                staged.replace_run_xml(&position, xml)
            },
        );
        result
    }

    fn replace_run_xml_in_block_unchecked(
        &mut self,
        position: &StoryRunPosition,
        block: crate::ControlBlock,
        xml: &str,
    ) -> Result<Option<bool>> {
        if self.tracking.is_some() {
            return Ok(None);
        }
        let location = &position.location;
        let Some(source) = self.direct_paragraph_block_item(location, block)? else {
            return Ok(None);
        };
        let Some(snapshot) = self.direct_body_paragraph_xml(block.slot)? else {
            return Ok(None);
        };
        let mut paragraph = CT_P::from_xml_fragment(&snapshot)?;
        let path = paragraph
            .accepted_run_paths()
            .get(position.run_index)
            .cloned()
            .ok_or_else(|| Error::Other("element XML run index is out of range".into()))?;
        let current = paragraph
            .accepted_run(&path)
            .ok_or_else(|| Error::Other("element XML run owner is absent".into()))?;
        if current
            .content
            .iter()
            .any(|content| matches!(content, RunContent::Field(_)))
        {
            return Err(Error::Other(
                "element XML regular run replacement cannot replace a field owner".into(),
            ));
        }
        let mut current_xml = Vec::new();
        current.to_xml(&mut Writer::new(&mut current_xml))?;
        let bindings = BTreeMap::from([
            ("w".to_owned(), WORD_NAMESPACE.to_owned()),
            (
                "r".to_owned(),
                oxoffice_docx_oxml::namespace::R_NS.to_owned(),
            ),
        ]);
        let current_xml = close_content_fragment_namespaces(&current_xml, &bindings)?;
        if current_xml == xml.as_bytes() {
            return Ok(Some(false));
        }
        let replacement = CT_R::from_xml_fragment_checked(xml.as_bytes())?;
        validate_element_owner_relationships_in_checked_story(
            self,
            &location.story,
            WordXmlOwner::Run(&replacement),
        )?;
        // The run's markers and ids are those of the paragraph around it:
        // the paragraph check below answers for them.
        if !same_element_identities(&current_xml, xml.as_bytes()) {
            return Ok(None);
        }
        if !paragraph.replace_accepted_run(&path, replacement)? {
            return Err(Error::Other("element XML run owner disappeared".into()));
        }
        let mut fragment = ContentFragment::paragraph(paragraph)?;
        fragment.source_part_name = Some(location.story.part_name.clone());
        fragment.source_story_kind = Some(location.story.kind);
        fragment.source_owner_index = Some(location.story.owner_index);
        self.swap_checked_item_in_block(&location.story, block.slot, &source, &snapshot, fragment)
    }

    /// The scoped text replacement of [`Self::try_replace_text_at`] in a
    /// direct body paragraph, the block `block` names, edited in place under
    /// a `BodyBlocks { slot, count: 1 }` unit: the scoped operation runs on
    /// that paragraph written alone, which is read back and swapped in.
    /// `Some` holds what the staged route answers (the count, `Ok(0)` when
    /// nothing matched, or the count mismatch, which changes nothing). `None`,
    /// changing nothing, for a table, a content control or any location
    /// [`Self::replace_paragraph_xml_in_block`] does not take: the caller
    /// then takes [`Self::try_replace_text_at_owned`].
    #[doc(hidden)]
    pub fn replace_text_in_block(
        &mut self,
        location: &ContentLocation,
        block: crate::ControlBlock,
        placeholder: &str,
        replacement: &str,
        expected: Option<usize>,
    ) -> Result<Option<std::result::Result<usize, ReplacementCountMismatch>>> {
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = self
            .replace_text_in_block_unchecked(location, block, placeholder, replacement, expected)
            // The staged route names the look-alike text of the paragraph on a
            // short count; this route reads it the same way, on failure only.
            .map(|answer| {
                answer.map(|answer| {
                    answer.map_err(|mismatch| mismatch.with_near_misses(self, Some(location)))
                })
            });
        #[cfg(debug_assertions)]
        self.assert_block_route_matches_staged(before, &result, true, Clone::clone, |staged| {
            let location = staged.fingerprinted(location);
            staged.try_replace_text_at_staged(&location, placeholder, replacement, expected)
        });
        result
    }

    /// The block of the direct body paragraph `location` names, for
    /// [`Self::replace_text_in_block`], when `location` is current: its body
    /// story has the fingerprint the body has now. `None` for any other
    /// location, a stale one included, and when the body does not read:
    /// the staged route then answers it, with its own refusal.
    pub(super) fn current_direct_body_paragraph_block(
        &self,
        location: &ContentLocation,
    ) -> Option<crate::ControlBlock> {
        let story = &location.story;
        if story.kind != StoryKind::Body
            || story.owner_index != 0
            || story.part_name != self.doc_part_name
            || location.is_end
            || location.item_kind != StoryItemKind::Paragraph
            || location.index_path.len() != 1
        {
            return None;
        }
        let (xml, content, children) = self.main_part_with_body_spans().ok()?;
        let layout = self
            .main_story_layout(&xml, &content, &children, true)
            .ok()?;
        let owner = layout.owner(&xml, StoryKind::Body, 0).ok()??;
        if owner.fingerprint != story.fingerprint {
            return None;
        }
        let slot = layout
            .direct_body_slot(&xml, location.index_path[0])
            .ok()??;
        Some(crate::ControlBlock {
            slot,
            owner_index: 0,
            item_index: 0,
        })
    }

    fn replace_text_in_block_unchecked(
        &mut self,
        location: &ContentLocation,
        block: crate::ControlBlock,
        placeholder: &str,
        replacement: &str,
        expected: Option<usize>,
    ) -> Result<Option<std::result::Result<usize, ReplacementCountMismatch>>> {
        oxoffice_core::xml::reject_non_xml_characters("replacement text", replacement)?;
        let Some(source) = self.direct_paragraph_block_item(location, block)? else {
            return Ok(None);
        };
        self.refuse_scoped_match_across_deleted_mark(
            location,
            &super::mark_joins::literal(placeholder),
        )?;
        if self.tracking.is_some() {
            let Some(BodyContent::Paragraph(current)) = self.document.body.content.get(block.slot)
            else {
                return Ok(None);
            };
            if current
                .properties
                .as_ref()
                .and_then(|properties| properties.sect_pr.as_ref())
                .is_some()
            {
                return Ok(None);
            }
            let before = current.as_ref().clone();
            let mut edited = before.clone();
            let found = super::replace::scoped_paragraph_replacement(
                &mut edited,
                placeholder,
                replacement,
                &mut self.open_fields_before_body_slot(block.slot),
            )?;
            if let Some(expected) = expected
                && found != expected
            {
                return Ok(Some(Err(ReplacementCountMismatch::in_item(
                    placeholder,
                    expected,
                    found,
                ))));
            }
            if found == 0 {
                return Ok(Some(Ok(0)));
            }
            let savable_before = self.unsavable_body_edit_cache.get() == Some(&None);
            let old_held_owner =
                self.block_holds_nested_namespace_owner(&self.document.body.content[block.slot])?;
            self.with_replace_pattern(
                || super::tracked::ReplacePattern::literal(placeholder, replacement),
                |document| {
                    document.edit_in_place(
                        &[EditUnit::BodyBlocks {
                            slot: block.slot,
                            count: 1,
                        }],
                        |document| {
                            let redlined = document.redline_edited_paragraph(&before, edited)?;
                            document.document.body.content[block.slot] =
                                BodyContent::Paragraph(Box::new(redlined));
                            Ok(())
                        },
                    )
                },
            )?;
            let changed = self.take_last_edit_changed();
            if changed && !old_held_owner {
                self.keep_body_savable_after_typed_insert(block.slot, savable_before);
            }
            return Ok(Some(Ok(found)));
        }
        // A paragraph holding a retained nested namespace owner is framed
        // without those declarations in `body_block_item`; let the staged
        // route replay them and produce its exact diagnostic.
        if self.block_holds_nested_namespace_owner(&self.document.body.content[block.slot])? {
            return Ok(None);
        }
        // The paragraph is a direct child of the body owner, which no
        // `mc:AlternateContent` text box holds: the scoped route pairs no
        // other copy with it (`paired_scoped_edits` selects a text box copy
        // around the owner).
        let span = source.item.clone();
        let scope = story_namespace_scope_at(&source.xml, span.start)?;
        let literal_input = Cell::new(false);
        let mut operation = oxoffice_docx_oxml::document::ScopedWordOperation::new(&source.xml);
        let (raw, count) = super::replace::scoped_block_replacement(
            &mut operation,
            span.clone(),
            &scope,
            None,
            (placeholder, replacement),
            &literal_input,
            self.open_fields_before_body_slot(block.slot),
        )?;
        if let Some(expected) = expected
            && count != expected
        {
            return Ok(Some(Err(ReplacementCountMismatch::in_item(
                placeholder,
                expected,
                count,
            ))));
        }
        if count == 0 {
            return Ok(Some(Ok(0)));
        }
        let mut updated = source.xml.clone();
        updated.splice(span, raw);
        Ok(self
            .swap_block_xml(block.slot, &source, &updated)?
            .map(|_| Ok(count)))
    }

    /// Replace the properties of section `index`, as
    /// [`Self::replace_section_properties_xml`] does, under the
    /// `SectionProperties { index }` unit: only that `CT_SectPr` is copied.
    /// `Some(changed)`; a refusal changes nothing. Finding the owner walks
    /// the typed body blocks, which `section` does too; nothing is written
    /// or read as XML but the section.
    #[doc(hidden)]
    pub fn replace_section_properties_xml_in_place(
        &mut self,
        index: usize,
        xml: &str,
    ) -> Result<Option<bool>> {
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = self.replace_section_properties_xml_in_place_unchecked(index, xml);
        #[cfg(debug_assertions)]
        self.assert_block_route_matches_staged(
            before,
            &result,
            false,
            |_| (),
            |staged| staged.replace_section_properties_xml_staged(index, xml),
        );
        result
    }

    fn replace_section_properties_xml_in_place_unchecked(
        &mut self,
        index: usize,
        xml: &str,
    ) -> Result<Option<bool>> {
        // The paragraph slot that owns section `index`, or `None` for the
        // body's last section properties.
        let mut remaining = index;
        let mut owner = None;
        for (slot, content) in self.document.body.content.iter().enumerate() {
            if let BodyContent::Paragraph(paragraph) = content
                && paragraph
                    .properties
                    .as_ref()
                    .is_some_and(|properties| properties.sect_pr.is_some())
            {
                if remaining == 0 {
                    owner = Some(Some(slot));
                    break;
                }
                remaining -= 1;
            }
        }
        if owner.is_none() && remaining == 0 && self.document.body.sect_pr.is_some() {
            owner = Some(None);
        }
        let current = match owner {
            Some(Some(slot)) => match &self.document.body.content[slot] {
                BodyContent::Paragraph(paragraph) => paragraph
                    .properties
                    .as_ref()
                    .and_then(|properties| properties.sect_pr.as_ref()),
                _ => None,
            },
            Some(None) => self.document.body.sect_pr.as_ref(),
            None => None,
        }
        .ok_or_else(|| Error::Other("element XML section owner is absent".into()))?;
        let replacement = CT_SectPr::from_xml_fragment_checked(xml.as_bytes())?;
        self.validate_section_replacement_references(&replacement)?;
        let mut bytes = Vec::new();
        current.to_xml(&mut Writer::new(&mut bytes))?;
        let scope = BTreeMap::from([
            ("w".to_owned(), WORD_NAMESPACE.to_owned()),
            (
                "r".to_owned(),
                oxoffice_docx_oxml::namespace::R_NS.to_owned(),
            ),
        ]);
        if close_content_fragment_namespaces(&bytes, &scope)? == xml.as_bytes() {
            return Ok(Some(false));
        }
        // The staged route's one refusal among the section findings.
        if replacement.page_width.is_some_and(|size| size.0 <= 0)
            || replacement.page_height.is_some_and(|size| size.0 <= 0)
        {
            return Err(Error::Other(
                "element XML section geometry has nonpositive page size".into(),
            ));
        }
        // Only that `CT_SectPr` changes: the paragraph that holds it keeps
        // every other property, so its unit is the section's, not a block.
        self.edit_in_place(&[EditUnit::SectionProperties { index }], |document| {
            let section = document
                .section_mut(index)
                .ok_or_else(|| Error::Other("element XML section owner is absent".into()))?;
            *section.inner = replacement;
            Ok(())
        })?;
        Ok(Some(self.take_last_edit_changed()))
    }

    /// Debug proof of a block route whose answer was `result`: `Ok(None)`
    /// left the document as it was; any other answer is the one `staged`,
    /// the staged route run on `before` (a copy taken before the edit),
    /// gives, read through `value`, with the same saved bytes, or the same
    /// parts once namespace declarations are set aside when
    /// `declarations_aside` (the staged splice declares the part's
    /// namespaces again on the block it writes).
    #[cfg(debug_assertions)]
    pub(super) fn assert_block_route_matches_staged<U, T: PartialEq + std::fmt::Debug>(
        &self,
        before: Self,
        result: &Result<Option<U>>,
        declarations_aside: bool,
        value: impl FnOnce(&U) -> T,
        staged: impl FnOnce(&mut Self) -> Result<T>,
    ) {
        let answer = match result {
            Ok(None) => {
                assert!(
                    self.clone_for_staging().to_bytes().ok()
                        == before.clone_for_staging().to_bytes().ok(),
                    "an edit left to the staged route changed the document"
                );
                return;
            }
            Ok(Some(answer)) => Ok(value(answer)),
            Err(error) => Err(Error::Other(error.to_string())),
        };
        // A save drops the pictures and links an edit removed since the file
        // was opened. The staged route forgets that file when it reopens its
        // copy, so it would keep them: its save compares with the same file.
        let opened = before.parsed.clone();
        let staged = |document: &mut Self| {
            let answer = staged(document)?;
            document.parsed = opened;
            Ok(answer)
        };
        if declarations_aside {
            self.assert_in_place_matches_staged_declarations_aside(before, &answer, staged);
        } else {
            self.assert_in_place_matches_staged(before, &answer, staged);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three body paragraphs, "Alpha", "Hello NAME" and "Gamma".
    fn three_paragraphs() -> Document {
        let mut document = Document::new();
        for text in ["Alpha", "Hello NAME", "Gamma"] {
            document.add_paragraph(text);
        }
        document
    }

    /// The location of the direct body block at `slot` and the block itself.
    fn block_at(document: &Document, slot: usize) -> (ContentLocation, crate::ControlBlock) {
        let location = document
            .direct_body_item_location(slot)
            .unwrap()
            .expect("the block has a location");
        (
            location,
            crate::ControlBlock {
                slot,
                owner_index: 0,
                item_index: 0,
            },
        )
    }

    fn saved(document: &Document) -> Vec<u8> {
        document.clone_for_staging().to_bytes().unwrap()
    }

    /// The parts a save writes, without their namespace declarations and
    /// without the whitespace between the XML declaration and the root
    /// element: the staged splice declares the part's namespaces again on
    /// the paragraph it writes, the model on the root alone, and a part
    /// written from a staged copy drops the newline a producer writes after
    /// the XML declaration, which an edit in place keeps.
    fn saved_parts(document: &Document) -> Vec<(String, String)> {
        let declaration = regex::Regex::new(r#" xmlns(:[A-Za-z_][\w.-]*)?="[^"]*""#).unwrap();
        let after_declaration = regex::Regex::new(r"\?>\s+<").unwrap();
        let package = oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(saved(document)))
            .expect("a saved package reopens");
        let mut parts = package
            .parts
            .iter()
            .map(|(name, bytes)| {
                let text = String::from_utf8_lossy(bytes);
                let text = declaration.replace_all(&text, "");
                (
                    name.clone(),
                    after_declaration.replace(&text, "?><").into_owned(),
                )
            })
            .collect::<Vec<_>>();
        parts.sort();
        parts
    }

    /// The paragraph XML at `slot` with `from` replaced by `to`.
    fn paragraph_xml_with(document: &Document, slot: usize, from: &str, to: &str) -> String {
        let xml = document.direct_body_paragraph_xml(slot).unwrap().unwrap();
        let xml = String::from_utf8(xml).unwrap();
        assert!(xml.contains(from), "{xml} holds {from}");
        xml.replace(from, to)
    }

    /// Run `edit` holding its undo, and return its answer and the report of
    /// what it changed in place, if anything.
    fn held<T>(
        document: &mut Document,
        edit: impl FnOnce(&mut Document) -> Result<T>,
    ) -> (Result<T>, Option<EditReport>) {
        document.hold_edit_undo();
        let result = edit(document);
        let report = document.take_edit_undo().map(|undo| undo.report().clone());
        (result, report)
    }

    fn one_paragraph_changed(report: Option<EditReport>, slot: usize) {
        let report = report.expect("the edit changed the document in place");
        assert_eq!(
            report.units,
            [(EditUnit::BodyBlocks { slot, count: 1 }, true)]
        );
        assert_eq!(
            report.body,
            Some(BodyBlocksChange {
                slot,
                removed: 1,
                inserted: 1
            })
        );
    }

    #[test]
    fn a_paragraph_xml_replacement_edits_its_paragraph_in_place() {
        let mut document = three_paragraphs();
        let mut staged = document.clone_for_staging();
        let (location, block) = block_at(&document, 1);
        let xml = paragraph_xml_with(&document, 1, "Hello NAME", "Hello there");
        let (result, report) = held(&mut document, |document| {
            document.replace_paragraph_xml_in_block(&location, block, &xml)
        });
        assert_eq!(result.unwrap(), Some(true));
        one_paragraph_changed(report, 1);
        staged.replace_paragraph_xml(&location, &xml).unwrap();
        assert_eq!(saved_parts(&document), saved_parts(&staged));
        assert_eq!(document.paragraphs()[1].text(), "Hello there");
    }

    #[test]
    fn a_paragraph_that_keeps_its_footnote_reference_is_replaced_in_place() {
        let mut document = three_paragraphs();
        let id = document.add_footnote("A note");
        document.paragraph_mut(1).unwrap().add_footnote_ref(id);
        let mut staged = document.clone_for_staging();
        let (location, block) = block_at(&document, 1);
        let xml = paragraph_xml_with(&document, 1, "Hello NAME", "Hello there");
        let (result, report) = held(&mut document, |document| {
            document.replace_paragraph_xml_in_block(&location, block, &xml)
        });
        assert_eq!(result.unwrap(), Some(true));
        one_paragraph_changed(report, 1);
        staged.replace_paragraph_xml(&location, &xml).unwrap();
        assert_eq!(saved_parts(&document), saved_parts(&staged));
    }

    #[test]
    fn a_paragraph_replacement_that_drops_a_note_reference_keeps_the_staged_route() {
        let mut document = three_paragraphs();
        let id = document.add_footnote("A note");
        document.paragraph_mut(1).unwrap().add_footnote_ref(id);
        let before = saved(&document);
        let (location, block) = block_at(&document, 1);
        let xml = format!(r#"<w:p xmlns:w="{WORD_NAMESPACE}"><w:r><w:t>Plain</w:t></w:r></w:p>"#);
        let (result, report) = held(&mut document, |document| {
            document.replace_paragraph_xml_in_block(&location, block, &xml)
        });
        assert_eq!(result.unwrap(), None);
        assert!(report.is_none());
        assert_eq!(saved(&document), before);
    }

    #[test]
    fn a_refused_paragraph_replacement_leaves_the_document_unchanged() {
        let mut document = three_paragraphs();
        let before = saved(&document);
        let (location, block) = block_at(&document, 1);
        let xml = paragraph_xml_with(
            &document,
            1,
            "<w:r>",
            r#"<w:pPr><w:sectPr><w:pgSz w:w="12240" w:h="15840"/></w:sectPr></w:pPr><w:r>"#,
        );
        let (result, report) = held(&mut document, |document| {
            document.replace_paragraph_xml_in_block(&location, block, &xml)
        });
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("section properties"),
            "a paragraph may not gain a section"
        );
        assert!(report.is_none());
        assert_eq!(saved(&document), before);
    }

    #[test]
    fn the_same_paragraph_xml_reports_unchanged() {
        let mut document = three_paragraphs();
        let before = saved(&document);
        let (location, block) = block_at(&document, 1);
        let xml = paragraph_xml_with(&document, 1, "NAME", "NAME");
        let (result, report) = held(&mut document, |document| {
            document.replace_paragraph_xml_in_block(&location, block, &xml)
        });
        assert_eq!(result.unwrap(), Some(false));
        assert!(report.is_none());
        assert_eq!(saved(&document), before);
    }

    #[test]
    fn a_paragraph_of_a_table_cell_keeps_the_staged_route() {
        let mut document = three_paragraphs();
        document.add_table(1, 1);
        let location = document
            .stories()
            .unwrap()
            .into_iter()
            .find(|story| story.kind() == StoryKind::TableCell)
            .map(|story| ContentLocation::new(story, StoryItemKind::Paragraph, vec![0]))
            .expect("the cell has a story");
        // Even a block that names a body paragraph does not take a cell's
        // paragraph to the body route.
        let block = crate::ControlBlock {
            slot: 1,
            owner_index: 0,
            item_index: 0,
        };
        let before = saved(&document);
        let xml = format!(r#"<w:p xmlns:w="{WORD_NAMESPACE}"><w:r><w:t>Cell</w:t></w:r></w:p>"#);
        let result = document.replace_paragraph_xml_in_block(&location, block, &xml);
        assert_eq!(result.unwrap(), None);
        assert_eq!(saved(&document), before);
    }

    #[test]
    fn a_run_xml_replacement_edits_its_paragraph_in_place() {
        let mut document = three_paragraphs();
        let mut staged = document.clone_for_staging();
        let (location, block) = block_at(&document, 1);
        let position = StoryRunPosition {
            location,
            run_index: 0,
        };
        let xml = format!(
            r#"<w:r xmlns:w="{WORD_NAMESPACE}"><w:rPr><w:b/></w:rPr><w:t>Bold</w:t></w:r>"#
        );
        let (result, report) = held(&mut document, |document| {
            document.replace_run_xml_in_block(&position, block, &xml)
        });
        assert_eq!(result.unwrap(), Some(true));
        one_paragraph_changed(report, 1);
        staged.replace_run_xml(&position, &xml).unwrap();
        assert_eq!(saved_parts(&document), saved_parts(&staged));
        assert_eq!(document.paragraphs()[1].text(), "Bold");
    }

    #[test]
    fn a_refused_run_replacement_leaves_the_document_unchanged() {
        let mut document = three_paragraphs();
        let before = saved(&document);
        let (location, block) = block_at(&document, 1);
        let position = StoryRunPosition {
            location,
            run_index: 7,
        };
        let xml = format!(r#"<w:r xmlns:w="{WORD_NAMESPACE}"><w:t>x</w:t></w:r>"#);
        let (result, report) = held(&mut document, |document| {
            document.replace_run_xml_in_block(&position, block, &xml)
        });
        assert!(result.unwrap_err().to_string().contains("out of range"));
        assert!(report.is_none());
        assert_eq!(saved(&document), before);
    }

    #[test]
    fn a_scoped_text_count_mismatch_leaves_the_document_unchanged() {
        let mut document = three_paragraphs();
        let before = saved(&document);
        let (location, block) = block_at(&document, 1);
        let (result, report) = held(&mut document, |document| {
            document.replace_text_in_block(&location, block, "NAME", "World", Some(2))
        });
        let mismatch = result.unwrap().unwrap().unwrap_err();
        assert_eq!((mismatch.expected, mismatch.found), (2, 1));
        assert!(report.is_none());
        assert_eq!(saved(&document), before);
    }

    #[test]
    fn a_scoped_text_replacement_without_a_match_reports_unchanged() {
        let mut document = three_paragraphs();
        let before = saved(&document);
        let (location, block) = block_at(&document, 0);
        let (result, report) = held(&mut document, |document| {
            document.replace_text_in_block(&location, block, "NAME", "World", None)
        });
        assert_eq!(result.unwrap(), Some(Ok(0)));
        assert!(report.is_none());
        assert_eq!(saved(&document), before);
    }

    /// The section XML of section `index` with its page width set to `width`.
    fn section_xml_with_width(document: &Document, index: usize, width: &str) -> String {
        let xml = String::from_utf8(document.section_properties_xml(index).unwrap()).unwrap();
        let start = xml
            .find("<w:pgSz w:w=\"")
            .expect("the section has a page size")
            + 13;
        let end = start + xml[start..].find('"').unwrap();
        format!("{}{width}{}", &xml[..start], &xml[end..])
    }

    #[test]
    fn the_last_section_properties_are_replaced_in_place() {
        let mut document = three_paragraphs();
        let mut staged = document.clone_for_staging();
        let xml = section_xml_with_width(&document, 0, "11000");
        let (result, report) = held(&mut document, |document| {
            document.replace_section_properties_xml_in_place(0, &xml)
        });
        assert_eq!(result.unwrap(), Some(true));
        let report = report.expect("the section changed in place");
        assert_eq!(
            report.units,
            [(EditUnit::SectionProperties { index: 0 }, true)]
        );
        staged
            .replace_section_properties_xml_staged(0, &xml)
            .unwrap();
        assert_eq!(saved_parts(&document), saved_parts(&staged));
    }

    #[test]
    fn a_paragraph_owned_section_is_replaced_in_place() {
        let mut document = three_paragraphs();
        document.insert_section(0).unwrap();
        // The first section is held by a paragraph.
        document
            .document
            .body
            .content
            .iter()
            .position(|block| {
                matches!(block, BodyContent::Paragraph(paragraph)
                    if paragraph.properties.as_ref().is_some_and(|p| p.sect_pr.is_some()))
            })
            .expect("a paragraph owns the first section");
        let mut staged = document.clone_for_staging();
        let xml = section_xml_with_width(&document, 0, "11000");
        let (result, report) = held(&mut document, |document| {
            document.replace_section_properties_xml_in_place(0, &xml)
        });
        assert_eq!(result.unwrap(), Some(true));
        // Only the section's properties are a unit: the block is not.
        let report = report.expect("the edit changed the section");
        assert_eq!(
            report.units,
            [(EditUnit::SectionProperties { index: 0 }, true)]
        );
        assert!(report.body_blocks.is_empty());
        staged
            .replace_section_properties_xml_staged(0, &xml)
            .unwrap();
        assert_eq!(saved_parts(&document), saved_parts(&staged));
    }

    #[test]
    fn a_refused_section_replacement_leaves_the_document_unchanged() {
        let mut document = three_paragraphs();
        let before = saved(&document);
        let xml = section_xml_with_width(&document, 0, "0");
        let (result, report) = held(&mut document, |document| {
            document.replace_section_properties_xml_in_place(0, &xml)
        });
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("nonpositive page size")
        );
        assert!(report.is_none());
        assert_eq!(saved(&document), before);
    }

    #[test]
    fn the_same_section_xml_reports_unchanged() {
        let mut document = three_paragraphs();
        let before = saved(&document);
        let xml = String::from_utf8(document.section_properties_xml(0).unwrap()).unwrap();
        let (result, report) = held(&mut document, |document| {
            document.replace_section_properties_xml_in_place(0, &xml)
        });
        assert_eq!(result.unwrap(), Some(false));
        assert!(report.is_none());
        assert_eq!(saved(&document), before);
    }

    /// [`three_paragraphs`] saved and opened again with the second
    /// paragraph written as a producer writes it: an rsid, a preserved space
    /// and a bookmark around its text.
    fn opened_with_producer_paragraph() -> Document {
        let bytes = saved(&three_paragraphs());
        let mut package =
            oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(bytes)).unwrap();
        let name = package.main_document_part().unwrap();
        let xml = String::from_utf8(package.get_part(&name).unwrap().to_vec()).unwrap();
        let producer = xml.replacen(
            "<w:p><w:r><w:t>Hello NAME</w:t></w:r></w:p>",
            r#"<w:p w:rsidR="00AB12CD"><w:bookmarkStart w:id="7" w:name="here"/><w:r><w:t xml:space="preserve">Hello NAME </w:t></w:r><w:bookmarkEnd w:id="7"/></w:p>"#,
            1,
        );
        assert_ne!(producer, xml, "the paragraph is written as expected");
        package.set_part(&name, producer.into_bytes());
        let mut out = std::io::Cursor::new(Vec::new());
        package.write_to(&mut out).unwrap();
        Document::from_bytes(&out.into_inner()).unwrap()
    }

    #[test]
    fn a_producer_paragraph_takes_a_scoped_text_replacement_in_place() {
        let mut document = opened_with_producer_paragraph();
        let mut staged = document.clone_for_staging();
        let (location, block) = block_at(&document, 1);
        let (result, report) = held(&mut document, |document| {
            document.replace_text_in_block(&location, block, "NAME", "World", None)
        });
        assert_eq!(result.unwrap(), Some(Ok(1)));
        one_paragraph_changed(report, 1);
        assert_eq!(
            staged
                .try_replace_text_at(&location, "NAME", "World", None)
                .unwrap(),
            Ok(1)
        );
        assert_eq!(saved_parts(&document), saved_parts(&staged));
    }

    #[test]
    fn a_producer_paragraph_takes_a_paragraph_xml_replacement_in_place() {
        let mut document = opened_with_producer_paragraph();
        let mut staged = document.clone_for_staging();
        let (location, block) = block_at(&document, 1);
        let xml = paragraph_xml_with(&document, 1, "Hello NAME", "Hello there");
        let (result, report) = held(&mut document, |document| {
            document.replace_paragraph_xml_in_block(&location, block, &xml)
        });
        assert_eq!(result.unwrap(), Some(true));
        one_paragraph_changed(report, 1);
        staged.replace_paragraph_xml(&location, &xml).unwrap();
        assert_eq!(saved_parts(&document), saved_parts(&staged));
    }

    #[test]
    fn a_paragraph_with_a_hyperlink_is_replaced_in_place() {
        let mut document = three_paragraphs();
        let id = document.add_hyperlink_relationship("https://example.com");
        document
            .paragraph_mut(1)
            .unwrap()
            .add_hyperlink(" link", &id);
        let mut staged = document.clone_for_staging();
        let (location, block) = block_at(&document, 1);
        let xml = paragraph_xml_with(&document, 1, "Hello NAME", "Hello there");
        let (result, report) = held(&mut document, |document| {
            document.replace_paragraph_xml_in_block(&location, block, &xml)
        });
        assert_eq!(result.unwrap(), Some(true));
        one_paragraph_changed(report, 1);
        staged.replace_paragraph_xml(&location, &xml).unwrap();
        assert_eq!(saved_parts(&document), saved_parts(&staged));
        let missing = paragraph_xml_with(&document, 1, &format!(r#""{id}""#), r#""rIdMissing""#);
        let before = saved(&document);
        assert!(
            document
                .replace_paragraph_xml_in_block(&location, block, &missing)
                .is_err()
        );
        assert_eq!(saved(&document), before);
    }

    /// The debug oracle of the route runs here: without the whitespace of
    /// the XML declaration set aside it fails, since a file Word wrote
    /// carries a newline there that an edit in place keeps and a part
    /// written from a staged copy drops.
    #[test]
    fn a_paragraph_xml_replacement_in_place_saves_what_the_staged_route_saves_on_a_word_file() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/corpus/files/word/report.docx"
        );
        let mut document = Document::open(path).expect("the Word report opens");
        let slot = (0..document.content_count())
            .find(|slot| {
                document
                    .direct_body_paragraph_xml(*slot)
                    .ok()
                    .flatten()
                    .is_some_and(|xml| String::from_utf8_lossy(&xml).contains("<w:t"))
            })
            .expect("the report has a direct body paragraph with text");
        let mut staged = document.clone_for_staging();
        let (location, block) = block_at(&document, slot);
        let xml = paragraph_xml_with(&document, slot, "<w:t", "<w:t xml:space=\"preserve\"");
        assert_eq!(
            document
                .replace_paragraph_xml_in_block(&location, block, &xml)
                .unwrap(),
            Some(true)
        );
        staged.replace_paragraph_xml(&location, &xml).unwrap();
        assert_eq!(saved_parts(&document), saved_parts(&staged));
    }

    /// The parts a save writes, byte for byte.
    fn raw_parts(document: &Document) -> Vec<(String, String)> {
        let package = oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(saved(document)))
            .expect("a saved package reopens");
        let mut parts = package
            .parts
            .iter()
            .map(|(name, bytes)| (name.clone(), String::from_utf8_lossy(bytes).into_owned()))
            .collect::<Vec<_>>();
        parts.sort();
        parts
    }

    /// A document saved with `body` as the children of its body.
    fn with_body(body: &str) -> Document {
        let mut package =
            oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(saved(&Document::new())))
                .unwrap();
        let name = package.main_document_part().unwrap();
        let xml = String::from_utf8(package.get_part(&name).unwrap().to_vec()).unwrap();
        let xml = xml.replacen(
            "<w:document ",
            r#"<w:document xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" "#,
            1,
        );
        let start = xml.find("<w:body>").unwrap() + "<w:body>".len();
        let end = xml.find("<w:sectPr").unwrap();
        package.set_part(
            &name,
            format!("{}{body}{}", &xml[..start], &xml[end..]).into_bytes(),
        );
        let mut out = std::io::Cursor::new(Vec::new());
        package.write_to(&mut out).unwrap();
        Document::from_bytes(&out.into_inner()).unwrap()
    }

    /// The facade's scoped replacements take the in-place route where it
    /// applies and answer, and save, what the staged route does: the same
    /// counts, mismatches, refusals and parts. The bytes are the same but
    /// under a session, where the staged route writes the root's namespace
    /// declarations in its own order and the in-place route keeps the
    /// producer's.
    #[test]
    fn facade_scoped_replacements_match_the_staged_route() {
        const NAME: &str = r#"<w:p w14:paraId="1A2B3C4D" w14:textId="77777777" w:rsidR="00AB12CD" w:rsidRDefault="0044216F"><w:r w:rsidR="006333BD"><w:t>Hello NAME</w:t></w:r></w:p>"#;
        const OTHER: &str = "<w:p><w:r><w:t>Other</w:t></w:r></w:p>";
        let control = r#"<w:sdt><w:sdtPr><w:tag w:val="t"/></w:sdtPr><w:sdtContent><w:p><w:r><w:t>In NAME</w:t></w:r></w:p></w:sdtContent></w:sdt>"#;
        let toc = concat!(
            r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-3" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>Entry</w:t></w:r></w:p>"#,
            "<w:p><w:r><w:t>Second NAME</w:t></w:r></w:p>",
            r#"<w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
        );
        let straddle = r#"<w:p><w:r><w:t>Hello NA</w:t></w:r><w:fldSimple w:instr="PAGE"><w:r><w:t>ME</w:t></w:r></w:fldSimple></w:p>"#;
        let table = r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:tcPr/><w:p><w:r><w:t>Cell NAME</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#;
        let plain = format!("{OTHER}{NAME}");
        let after_control = format!("{control}{NAME}");
        let in_table = format!("{OTHER}{table}");
        enum Target {
            Slot(usize),
            Stale(usize),
            Cell,
        }
        // Body, target, expected count, tracked, whether the call is edited
        // in place, whether the saved bytes are the same.
        type Case<'a> = (&'a str, &'a str, Target, Option<usize>, bool, bool, bool);
        let cases: [Case; 10] = [
            ("plain", &plain, Target::Slot(1), None, false, true, true),
            ("tracked", &plain, Target::Slot(1), None, true, true, false),
            (
                "mismatch",
                &plain,
                Target::Slot(1),
                Some(2),
                false,
                false,
                true,
            ),
            (
                "no match",
                &plain,
                Target::Slot(0),
                None,
                false,
                false,
                true,
            ),
            (
                "after a block control",
                &after_control,
                Target::Slot(1),
                Some(1),
                false,
                true,
                true,
            ),
            (
                "in an open complex field",
                toc,
                Target::Slot(1),
                None,
                false,
                true,
                true,
            ),
            (
                "straddling a field",
                straddle,
                Target::Slot(0),
                None,
                false,
                false,
                true,
            ),
            (
                "stale location",
                &plain,
                Target::Stale(1),
                None,
                false,
                false,
                true,
            ),
            ("cell", &in_table, Target::Cell, Some(1), false, true, true),
            (
                "tracked cell",
                &in_table,
                Target::Cell,
                Some(1),
                true,
                true,
                true,
            ),
        ];
        for (name, body, target, expected, tracked, in_place, same_bytes) in cases {
            let mut live = with_body(body);
            if tracked {
                let changes = crate::TrackedChanges::new(
                    "Ann",
                    crate::RevisionDate::At("2026-01-01T00:00:00Z"),
                )
                .unwrap();
                live.start_tracked_changes(&changes).unwrap();
            }
            let location = match target {
                Target::Slot(slot) | Target::Stale(slot) => {
                    let location = live.direct_body_item_location(slot).unwrap();
                    if matches!(target, Target::Stale(_)) {
                        live.add_paragraph("Changed");
                    }
                    location
                }
                Target::Cell => None,
            };
            let mut staged = live.clone_for_staging();
            let (answer, report) = held(&mut live, |document| match &location {
                Some(location) => document.try_replace_text_at(location, "NAME", "World", expected),
                None => {
                    document.try_replace_text_in_cell((0, 0, 0), None, "NAME", "World", expected)
                }
            });
            let staged_answer = match &location {
                Some(location) => {
                    staged.try_replace_text_at_staged(location, "NAME", "World", expected)
                }
                None => staged.try_replace_text_in_cell_staged(
                    (0, 0, 0),
                    None,
                    "NAME",
                    "World",
                    expected,
                ),
            };
            assert_eq!(
                answer.map_err(|error| error.to_string()),
                staged_answer.map_err(|error| error.to_string()),
                "{name}"
            );
            assert_eq!(report.is_some(), in_place, "{name}: edited in place");
            assert_eq!(
                saved_parts(&live),
                saved_parts(&staged),
                "{name}: saved parts"
            );
            assert_eq!(
                raw_parts(&live) == raw_parts(&staged),
                same_bytes,
                "{name}: bytes"
            );
        }
    }

    mod system {
        use super::*;

        #[test]
        fn a_scoped_text_replacement_edits_its_paragraph_in_place() {
            let mut document = three_paragraphs();
            let mut staged = document.clone_for_staging();
            let (location, block) = block_at(&document, 1);
            let (result, report) = held(&mut document, |document| {
                document.replace_text_in_block(&location, block, "NAME", "World", Some(1))
            });
            assert_eq!(result.unwrap(), Some(Ok(1)));
            one_paragraph_changed(report, 1);
            assert_eq!(
                staged
                    .try_replace_text_at(&location, "NAME", "World", Some(1))
                    .unwrap(),
                Ok(1)
            );
            assert_eq!(saved_parts(&document), saved_parts(&staged));
            assert_eq!(document.paragraphs()[1].text(), "Hello World");
        }
    }
}
