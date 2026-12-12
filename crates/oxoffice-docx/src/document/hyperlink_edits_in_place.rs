//! Direct body hyperlink insertions edited in place, touching only their target
//! body block(s) and main-part relationships without cloning or reparsing the
//! whole body.

use super::*;

/// Result of [`Document::add_heading_hyperlink_in_blocks`].
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct HeadingHyperlinkInPlace {
    /// Direct body slot of the source paragraph that received the hyperlink.
    pub source_slot: usize,
    /// Direct body slot of the distinct heading paragraph when a new bookmark
    /// was inserted into it.
    pub heading_slot: Option<usize>,
    /// Accepted run index of the inserted hyperlink run in the source paragraph.
    pub run_index: usize,
    /// Accepted run path of the inserted hyperlink run in the source paragraph.
    pub run_path: crate::AcceptedRunPath,
}

/// Walks every raw XML fragment written by the body via [`WrittenVisitor`],
/// counting `<*:bookmarkStart>` / `<*:bookmarkEnd>` elements and flagging any
/// unmodeled container (`txbxContent`, `textbox`, `AlternateContent`) using
/// [`oxoffice_core::xml_reader::Reader`].
struct BookmarkRawScan {
    starts: usize,
    ends: usize,
    unmodeled_container: bool,
}

impl oxoffice_docx_oxml::document::WrittenVisitor for BookmarkRawScan {
    fn raw(&mut self, xml: &[u8]) {
        if self.unmodeled_container {
            return;
        }
        // An element is named in the bytes: a fragment that names none of
        // these is not read (a reader allocates for each fragment it opens,
        // and a body holds raw fragments in most paragraphs).
        if ![
            &b"bookmarkStart"[..],
            b"bookmarkEnd",
            b"txbxContent",
            b"textbox",
            b"AlternateContent",
        ]
        .iter()
        .any(|name| oxoffice_core::bytes::contains(xml, name))
        {
            return;
        }
        let mut reader = oxoffice_core::xml_reader::Reader::from_reader(xml);
        loop {
            match reader.read_event() {
                Ok(Event::Start(element) | Event::Empty(element)) => {
                    match element.local_name().as_ref() {
                        b"bookmarkStart" => self.starts += 1,
                        b"bookmarkEnd" => self.ends += 1,
                        b"txbxContent" | b"textbox" | b"AlternateContent" => {
                            self.unmodeled_container = true;
                            return;
                        }
                        _ => {}
                    }
                }
                Ok(Event::Eof) => break,
                Err(_) => {
                    self.unmodeled_container = true;
                    return;
                }
                _ => {}
            }
        }
    }
}

/// Whether `xml` holds any `bookmarkStart` or `bookmarkEnd` element (or is not
/// well-formed XML), read via [`oxoffice_core::xml_reader::Reader`].
fn xml_holds_bookmark_element(xml: &[u8]) -> bool {
    let mut reader = oxoffice_core::xml_reader::Reader::from_reader(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(element) | Event::Empty(element)) => {
                if matches!(
                    element.local_name().as_ref(),
                    b"bookmarkStart" | b"bookmarkEnd"
                ) {
                    return true;
                }
            }
            Ok(Event::Eof) => return false,
            Err(_) => return true,
            _ => {}
        }
    }
}

impl Document {
    /// Body bookmarks read in memory when every bookmark marker written by the
    /// main part is accounted for by [`Self::bookmarks`], no unmodeled
    /// container (text box / AlternateContent) is present, no related story
    /// part holds a bookmark marker, and every body bookmark is well-formed.
    /// `Ok(None)` when the caller must fall back to the staged
    /// `story_range_inventory()` route.
    fn simple_body_bookmarks(&self) -> Result<Option<Vec<crate::BookmarkRef>>> {
        let mut scan = BookmarkRawScan {
            starts: 0,
            ends: 0,
            unmodeled_container: false,
        };
        for block in &self.document.body.content {
            block.visit_written(&mut scan);
            if scan.unmodeled_container {
                return Ok(None);
            }
        }
        self.document.visit_written_outside_body(&mut scan);
        if scan.unmodeled_container {
            return Ok(None);
        }
        for source in self.related_story_sources()? {
            if xml_holds_bookmark_element(&source.xml) {
                return Ok(None);
            }
        }
        let bookmarks = self.bookmarks();
        if bookmarks
            .iter()
            .any(|bookmark| bookmark.issue().is_some() || bookmark.name().is_none())
            || scan.starts != bookmarks.len()
            || scan.ends != bookmarks.len()
        {
            return Ok(None);
        }
        Ok(Some(bookmarks))
    }

    /// Whether `paragraph` is an outline heading according to its direct
    /// `outlineLvl`, style ancestry, or TOC heading detection. Mirrors
    /// [`Self::add_heading_hyperlink_at`].
    fn check_outline_heading(&self, paragraph: &CT_P) -> Result<()> {
        let mut level = paragraph.properties.as_ref().and_then(|p| p.outline_lvl);
        let mut style = paragraph
            .properties
            .as_ref()
            .and_then(|p| p.style_id.as_deref());
        let mut seen = HashSet::new();
        while level.is_none() {
            let Some(id) = style else {
                break;
            };
            if !seen.insert(id) {
                return Err(Error::Other("heading style ancestry is cyclic".into()));
            }
            let Some(value) = self.styles.get_by_id(id) else {
                break;
            };
            level = value.ppr.as_ref().and_then(|p| p.outline_lvl);
            style = value.based_on.as_deref();
        }
        if !level.is_some_and(|level| level < 9)
            && self.detect_heading_level_for_toc(paragraph).is_none()
        {
            return Err(Error::Other(
                "heading target is not an outline heading".into(),
            ));
        }
        Ok(())
    }

    /// Append an external hyperlink to direct body paragraph `paragraph_index`
    /// in place (both untracked and under tracked changes), under
    /// `EditUnit::BodyBlocks { slot, count: 1 }` (plus `EditUnit::Parts` when
    /// untracked). Returns `Ok(Some((run_index, run_path)))` or `Ok(None)`
    /// leaving the document unchanged.
    #[doc(hidden)]
    pub fn append_external_hyperlink_in_block(
        &mut self,
        paragraph_index: usize,
        text: &str,
        url: &str,
        tooltip: Option<&str>,
    ) -> Result<Option<(usize, crate::AcceptedRunPath)>> {
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result =
            self.append_external_hyperlink_in_block_unchecked(paragraph_index, text, url, tooltip);
        #[cfg(debug_assertions)]
        match &result {
            Ok(None) => assert!(
                self.clone_for_staging().to_bytes().ok()
                    == before.clone_for_staging().to_bytes().ok(),
                "an external hyperlink left to the staged route changed the document"
            ),
            _ => self.assert_in_place_matches_staged_declarations_aside(
                before,
                &result
                    .as_ref()
                    .map(|res| res.as_ref().map(|(index, _)| *index))
                    .map_err(|error| Error::Other(error.to_string())),
                |staged| {
                    oxoffice_core::xml::reject_non_xml_characters("run text", text)?;
                    oxoffice_core::xml::reject_non_xml_characters("hyperlink address", url)?;
                    if let Some(tooltip) = tooltip {
                        oxoffice_core::xml::reject_non_xml_characters(
                            "hyperlink tooltip",
                            tooltip,
                        )?;
                    }
                    if staged.tracks_changes() {
                        let quoted = |value: &str| value.replace('\\', "\\\\").replace('"', "\\\"");
                        let field = match tooltip {
                            Some(tooltip) => {
                                format!("HYPERLINK \"{}\" \\o \"{}\"", quoted(url), quoted(tooltip))
                            }
                            None => format!("HYPERLINK \"{}\"", quoted(url)),
                        };
                        let run_index =
                            staged.edit_paragraph_mut(paragraph_index, |paragraph| {
                                let index = paragraph.run_count();
                                paragraph.add_run("").add_styled_complex_field(
                                    &field,
                                    text,
                                    Some("Hyperlink"),
                                )?;
                                Ok(index)
                            })?;
                        Ok(Some(run_index))
                    } else {
                        let rel_id = staged.add_hyperlink_relationship(url);
                        let run_index =
                            staged.edit_paragraph_mut(paragraph_index, |paragraph| {
                                let index = paragraph.run_count();
                                paragraph.add_hyperlink_with_tooltip(text, &rel_id, tooltip)?;
                                Ok(index)
                            })?;
                        Ok(Some(run_index))
                    }
                },
            ),
        }
        result
    }

    fn append_external_hyperlink_in_block_unchecked(
        &mut self,
        paragraph_index: usize,
        text: &str,
        url: &str,
        tooltip: Option<&str>,
    ) -> Result<Option<(usize, crate::AcceptedRunPath)>> {
        if self.unsavable_body_edit().is_some() {
            return Ok(None);
        }
        let Some(slot) = self.content_index_of_paragraph(paragraph_index) else {
            return Ok(None);
        };
        let Some(BodyContent::Paragraph(current)) = self.document.body.content.get(slot) else {
            return Ok(None);
        };
        if self.block_holds_nested_namespace_owner(&self.document.body.content[slot])? {
            return Ok(None);
        }
        oxoffice_core::xml::reject_non_xml_characters("run text", text)?;
        oxoffice_core::xml::reject_non_xml_characters("hyperlink address", url)?;
        if let Some(tooltip) = tooltip {
            oxoffice_core::xml::reject_non_xml_characters("hyperlink tooltip", tooltip)?;
        }
        if self.tracking.is_some() {
            let quoted = |value: &str| value.replace('\\', "\\\\").replace('"', "\\\"");
            let field = match tooltip {
                Some(tooltip) => {
                    format!("HYPERLINK \"{}\" \\o \"{}\"", quoted(url), quoted(tooltip))
                }
                None => format!("HYPERLINK \"{}\"", quoted(url)),
            };
            let before_para = current.as_ref().clone();
            let mut paragraph = before_para.clone();
            let savable_before = self.unsavable_body_edit_cache.get() == Some(&None);
            let result =
                self.edit_in_place(&[EditUnit::BodyBlocks { slot, count: 1 }], |document| {
                    let run_index = {
                        let mut handle = crate::Paragraph {
                            inner: &mut paragraph,
                        };
                        let index = handle.run_count();
                        handle.add_run("").add_styled_complex_field(
                            &field,
                            text,
                            Some("Hyperlink"),
                        )?;
                        index
                    };
                    document.localize_run_styles(&mut paragraph);
                    let mut paragraph =
                        document.redline_edited_paragraph(&before_para, paragraph)?;
                    let run_path = crate::Paragraph {
                        inner: &mut paragraph,
                    }
                    .run_path(run_index)
                    .ok_or_else(|| {
                        Error::Other("inserted tracked hyperlink run path missing".into())
                    })?;
                    document.document.body.content[slot] =
                        BodyContent::Paragraph(Box::new(paragraph));
                    Ok((run_index, run_path))
                })?;
            if self.take_last_edit_changed() {
                self.keep_body_savable_after_typed_insert(slot, savable_before);
            }
            return Ok(Some(result));
        }
        let mut paragraph = current.as_ref().clone();
        let savable_before = self.unsavable_body_edit_cache.get() == Some(&None);
        let owner = self.doc_part_name.clone();
        let result = self.edit_in_place(
            &[EditUnit::BodyBlocks { slot, count: 1 }, EditUnit::Parts],
            |document| {
                let rel_id = document.add_external_relationship_checked(
                    &owner,
                    rel_types::HYPERLINK,
                    url,
                )?;
                let run_index = {
                    let mut handle = crate::Paragraph {
                        inner: &mut paragraph,
                    };
                    let index = handle.run_count();
                    handle.add_hyperlink_with_tooltip(text, &rel_id, tooltip)?;
                    index
                };
                document.localize_run_styles(&mut paragraph);
                let run_path = crate::Paragraph {
                    inner: &mut paragraph,
                }
                .run_path(run_index)
                .ok_or_else(|| Error::Other("inserted hyperlink run path missing".into()))?;
                document.document.body.content[slot] = BodyContent::Paragraph(Box::new(paragraph));
                Ok((run_index, run_path))
            },
        )?;
        if self.take_last_edit_changed() {
            self.keep_body_savable_after_typed_insert(slot, savable_before);
        }
        Ok(Some(result))
    }

    /// Append an internal hyperlink to direct body paragraph `paragraph_index`
    /// in place, verifying bookmark uniqueness from in-memory body bookmarks
    /// and non-body story parts (never `story_range_inventory()`).
    #[doc(hidden)]
    pub fn append_internal_hyperlink_in_block(
        &mut self,
        paragraph_index: usize,
        location: &ContentLocation,
        text: &str,
        bookmark: &str,
        tooltip: Option<&str>,
    ) -> Result<Option<(usize, crate::AcceptedRunPath)>> {
        #[cfg(not(debug_assertions))]
        let _ = location;
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = self.append_internal_hyperlink_in_block_unchecked(
            paragraph_index,
            text,
            bookmark,
            tooltip,
        );
        #[cfg(debug_assertions)]
        match &result {
            Ok(None) => assert!(
                self.clone_for_staging().to_bytes().ok()
                    == before.clone_for_staging().to_bytes().ok(),
                "an internal hyperlink left to the staged route changed the document"
            ),
            _ => self.assert_in_place_matches_staged_declarations_aside(
                before,
                &result
                    .as_ref()
                    .map(|res| res.as_ref().map(|(index, _)| *index))
                    .map_err(|error| Error::Other(error.to_string())),
                |staged| {
                    let loc = staged.fingerprinted(location);
                    let pos = staged.add_internal_hyperlink_at(&loc, text, bookmark, tooltip)?;
                    Ok(Some(pos.run_index))
                },
            ),
        }
        result
    }

    fn append_internal_hyperlink_in_block_unchecked(
        &mut self,
        paragraph_index: usize,
        text: &str,
        bookmark: &str,
        tooltip: Option<&str>,
    ) -> Result<Option<(usize, crate::AcceptedRunPath)>> {
        if self.tracking.is_some() || self.unsavable_body_edit().is_some() {
            return Ok(None);
        }
        let Some(slot) = self.content_index_of_paragraph(paragraph_index) else {
            return Ok(None);
        };
        let Some(BodyContent::Paragraph(current)) = self.document.body.content.get(slot) else {
            return Ok(None);
        };
        if self.block_holds_nested_namespace_owner(&self.document.body.content[slot])? {
            return Ok(None);
        }
        for value in [Some(text), Some(bookmark), tooltip].into_iter().flatten() {
            oxoffice_core::xml::reject_non_xml_characters("internal hyperlink", value)?;
        }
        crate::comments::validate_bookmark_name(bookmark)?;
        let Some(bookmarks) = self.simple_body_bookmarks()? else {
            return Ok(None);
        };
        let matching = bookmarks
            .iter()
            .filter(|entry| {
                entry.name().is_some_and(|name| {
                    oxoffice_docx_oxml::text::same_bookmark_name(name, bookmark)
                })
            })
            .count();
        if matching != 1 {
            return Err(Error::Other(
                "internal hyperlink bookmark is missing or ambiguous".into(),
            ));
        }
        let mut paragraph = current.as_ref().clone();
        let savable_before = self.unsavable_body_edit_cache.get() == Some(&None);
        let result =
            self.edit_in_place(&[EditUnit::BodyBlocks { slot, count: 1 }], |document| {
                let run_index = {
                    let mut handle = crate::Paragraph {
                        inner: &mut paragraph,
                    };
                    let index = handle.run_count();
                    handle.add_internal_hyperlink(text, bookmark, tooltip);
                    index
                };
                document.localize_run_styles(&mut paragraph);
                let run_path = crate::Paragraph {
                    inner: &mut paragraph,
                }
                .run_path(run_index)
                .ok_or_else(|| Error::Other("inserted link run was not found".into()))?;
                document.document.body.content[slot] = BodyContent::Paragraph(Box::new(paragraph));
                Ok((run_index, run_path))
            })?;
        if self.take_last_edit_changed() {
            self.keep_body_savable_after_typed_insert(slot, savable_before);
        }
        Ok(Some(result))
    }

    /// [`Self::add_heading_hyperlink_at`] for two direct body paragraphs
    /// (`source_index`, `heading_index`), in place under one or two disjoint
    /// `EditUnit::BodyBlocks` units in slot order.
    #[doc(hidden)]
    #[allow(clippy::too_many_arguments)]
    pub fn add_heading_hyperlink_in_blocks(
        &mut self,
        source_index: usize,
        heading_index: usize,
        source_location: &ContentLocation,
        heading_location: &ContentLocation,
        text: &str,
        tooltip: Option<&str>,
    ) -> Result<Option<HeadingHyperlinkInPlace>> {
        #[cfg(not(debug_assertions))]
        let _ = (source_location, heading_location);
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = self.add_heading_hyperlink_in_blocks_unchecked(
            source_index,
            heading_index,
            text,
            tooltip,
        );
        #[cfg(debug_assertions)]
        match &result {
            Ok(None) => assert!(
                self.clone_for_staging().to_bytes().ok()
                    == before.clone_for_staging().to_bytes().ok(),
                "a heading hyperlink left to the staged route changed the document"
            ),
            _ => self.assert_in_place_matches_staged_declarations_aside(
                before,
                &result
                    .as_ref()
                    .map(|res| res.as_ref().map(|inserted| inserted.run_index))
                    .map_err(|error| Error::Other(error.to_string())),
                |staged| {
                    let src = staged.fingerprinted(source_location);
                    let dst = staged.fingerprinted(heading_location);
                    let pos = staged.add_heading_hyperlink_at(&src, &dst, text, tooltip)?;
                    Ok(Some(pos.run_index))
                },
            ),
        }
        result
    }

    fn add_heading_hyperlink_in_blocks_unchecked(
        &mut self,
        source_index: usize,
        heading_index: usize,
        text: &str,
        tooltip: Option<&str>,
    ) -> Result<Option<HeadingHyperlinkInPlace>> {
        if self.tracking.is_some() || self.unsavable_body_edit().is_some() {
            return Ok(None);
        }
        let (Some(source_slot), Some(heading_slot)) = (
            self.content_index_of_paragraph(source_index),
            self.content_index_of_paragraph(heading_index),
        ) else {
            return Ok(None);
        };
        let (Some(BodyContent::Paragraph(source_para)), Some(BodyContent::Paragraph(heading_para))) = (
            self.document.body.content.get(source_slot),
            self.document.body.content.get(heading_slot),
        ) else {
            return Ok(None);
        };
        if self.block_holds_nested_namespace_owner(&self.document.body.content[source_slot])?
            || self.block_holds_nested_namespace_owner(&self.document.body.content[heading_slot])?
        {
            return Ok(None);
        }
        self.check_outline_heading(heading_para)?;
        let Some(bookmarks) = self.simple_body_bookmarks()? else {
            return Ok(None);
        };
        for value in [Some(text), tooltip].into_iter().flatten() {
            oxoffice_core::xml::reject_non_xml_characters("internal hyperlink", value)?;
        }
        let heading_run_count = heading_para.accepted_run_paths().len();
        let existing = bookmarks.iter().find_map(|entry| {
            let name = entry.name()?;
            let range = entry.direct_range()?;
            (crate::comments::validate_bookmark_name(name).is_ok()
                && range.start.body_index == heading_slot
                && range.end.body_index == heading_slot
                && range.start.run_index == 0
                && range.end.run_index == heading_run_count)
                .then(|| name.to_owned())
        });
        let (name, needs_bookmark) = match existing {
            Some(name) => {
                // Make sure the existing bookmark name is unique (matches
                // `append_internal_hyperlink_staged`).
                let count = bookmarks
                    .iter()
                    .filter(|entry| {
                        entry.name().is_some_and(|other| {
                            oxoffice_docx_oxml::text::same_bookmark_name(other, &name)
                        })
                    })
                    .count();
                if count != 1 {
                    return Ok(None);
                }
                (name, false)
            }
            None => {
                let names = bookmarks
                    .iter()
                    .filter_map(|entry| entry.name())
                    .map(oxoffice_docx_oxml::text::bookmark_name_key)
                    .collect::<HashSet<_>>();
                let mut suffix = 1u32;
                let allocated = loop {
                    let candidate = format!("Heading_{suffix}");
                    if !names.contains(&oxoffice_docx_oxml::text::bookmark_name_key(&candidate)) {
                        break candidate;
                    }
                    suffix = suffix
                        .checked_add(1)
                        .ok_or_else(|| Error::Other("heading bookmark names exhausted".into()))?;
                };
                (allocated, true)
            }
        };

        let savable_before = self.unsavable_body_edit_cache.get() == Some(&None);
        let distinct_heading = needs_bookmark && source_slot != heading_slot;
        let units = if distinct_heading {
            if source_slot < heading_slot {
                vec![
                    EditUnit::BodyBlocks {
                        slot: source_slot,
                        count: 1,
                    },
                    EditUnit::BodyBlocks {
                        slot: heading_slot,
                        count: 1,
                    },
                ]
            } else {
                vec![
                    EditUnit::BodyBlocks {
                        slot: heading_slot,
                        count: 1,
                    },
                    EditUnit::BodyBlocks {
                        slot: source_slot,
                        count: 1,
                    },
                ]
            }
        } else {
            vec![EditUnit::BodyBlocks {
                slot: source_slot,
                count: 1,
            }]
        };

        let mut source_edited = source_para.as_ref().clone();
        let mut heading_edited = distinct_heading.then(|| heading_para.as_ref().clone());
        let (run_index, run_path) = self.edit_in_place(&units, |document| {
            if needs_bookmark {
                let id = document.identifiers.reserve_bookmark_id()?;
                let anchor = RangeAnchor::Bookmark { id, name: &name };
                let target = if let Some(heading_para) = heading_edited.as_mut() {
                    heading_para
                } else {
                    &mut source_edited
                };
                target
                    .anchor_accepted_range(Some(0), Some(heading_run_count), anchor)
                    .map_err(|error| {
                        Error::Other(format!("bookmark range cannot be anchored: {error}"))
                    })?;
            }
            let run_index = {
                let mut handle = crate::Paragraph {
                    inner: &mut source_edited,
                };
                let index = handle.run_count();
                handle.add_internal_hyperlink(text, &name, tooltip);
                index
            };
            document.localize_run_styles(&mut source_edited);
            let run_path = crate::Paragraph {
                inner: &mut source_edited,
            }
            .run_path(run_index)
            .ok_or_else(|| Error::Other("heading link run was not found".into()))?;
            document.document.body.content[source_slot] =
                BodyContent::Paragraph(Box::new(source_edited));
            if let Some(heading_para) = heading_edited {
                document.document.body.content[heading_slot] =
                    BodyContent::Paragraph(Box::new(heading_para));
            }
            Ok((run_index, run_path))
        })?;
        if self.take_last_edit_changed() {
            if distinct_heading {
                self.keep_body_savable_after_typed_edits(
                    [source_slot, heading_slot],
                    savable_before,
                );
            } else {
                self.keep_body_savable_after_typed_insert(source_slot, savable_before);
            }
        }
        Ok(Some(HeadingHyperlinkInPlace {
            source_slot,
            heading_slot: distinct_heading.then_some(heading_slot),
            run_index,
            run_path,
        }))
    }

    /// [`Self::add_hyperlink_to_story`] when `story` is the direct body story,
    /// in place under `EditUnit::BodyBlocks { slot: len, count: 0 }` +
    /// `EditUnit::Parts`. Returns `Ok(Some(insert_slot))` or `Ok(None)`.
    #[doc(hidden)]
    pub fn append_hyperlink_to_body_in_place(
        &mut self,
        text: &str,
        url: &str,
    ) -> Result<Option<usize>> {
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = self.append_hyperlink_to_body_in_place_unchecked(text, url);
        #[cfg(debug_assertions)]
        match &result {
            Ok(None) => assert!(
                self.clone_for_staging().to_bytes().ok()
                    == before.clone_for_staging().to_bytes().ok(),
                "a body story hyperlink left to the staged route changed the document"
            ),
            _ => self.assert_in_place_matches_staged_declarations_aside(
                before,
                &result
                    .as_ref()
                    .map(|res| res.map(|_| ()))
                    .map_err(|error| Error::Other(error.to_string())),
                |staged| {
                    let story = staged
                        .stories()?
                        .into_iter()
                        .find(|story| story.kind == StoryKind::Body)
                        .ok_or_else(|| Error::Other("body story missing".into()))?;
                    staged.add_hyperlink_to_story(&story, text, url)?;
                    Ok(Some(()))
                },
            ),
        }
        result
    }

    fn append_hyperlink_to_body_in_place_unchecked(
        &mut self,
        text: &str,
        url: &str,
    ) -> Result<Option<usize>> {
        if self.tracking.is_some() || self.unsavable_body_edit().is_some() {
            return Ok(None);
        }
        oxoffice_core::xml::reject_non_xml_characters("hyperlink text", text)?;
        oxoffice_core::xml::reject_non_xml_characters("external relationship target", url)?;
        let insert_slot = self.document.body.content.len();
        let savable_before = self.unsavable_body_edit_cache.get() == Some(&None);
        let owner = self.doc_part_name.clone();
        self.edit_in_place(
            &[
                EditUnit::BodyBlocks {
                    slot: insert_slot,
                    count: 0,
                },
                EditUnit::Parts,
            ],
            |document| {
                let relationship_id = document.add_external_relationship_checked(
                    &owner,
                    rel_types::HYPERLINK,
                    url,
                )?;
                let mut paragraph = CT_P::new();
                crate::Paragraph {
                    inner: &mut paragraph,
                }
                .add_hyperlink(text, &relationship_id);
                document.localize_run_styles(&mut paragraph);
                paragraph
                    .hyperlinks
                    .last_mut()
                    .expect("the authored hyperlink was appended")
                    .extra_attributes
                    .push(("xmlns:r".to_owned(), drawing_ns::R.to_owned()));
                document
                    .document
                    .body
                    .content
                    .push(BodyContent::Paragraph(Box::new(paragraph)));
                Ok(())
            },
        )?;
        if self.take_last_edit_changed() {
            self.keep_body_savable_after_typed_insert(insert_slot, savable_before);
        }
        Ok(Some(insert_slot))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_hyperlink_in_block_takes_in_place_route() {
        let mut doc = Document::new();
        doc.add_paragraph("alpha ");
        doc.add_hyperlink_to_story(
            &doc.stories().unwrap()[0].clone(),
            "existing",
            "https://example.com/existing",
        )
        .unwrap();
        let mut doc = Document::from_bytes(&doc.to_bytes().unwrap()).unwrap();
        let links = doc.story_link_snapshots().unwrap();
        assert_eq!(links.len(), 1);
        let (location, _) = links[0].clone();
        let block = crate::ControlBlock {
            slot: 1,
            owner_index: 0,
            item_index: 0,
        };
        let taken = doc
            .remove_hyperlink_in_block(&location, block, 0, 0)
            .unwrap();
        assert_eq!(
            taken,
            Some(()),
            "expected remove_hyperlink_in_block to succeed in place"
        );
        assert!(doc.story_link_snapshots().unwrap().is_empty());
    }

    // The save defines the Hyperlink style for the runs that name it: a link
    // added and removed before any save leaves the styles as they were.
    #[test]
    fn a_link_removed_before_a_save_leaves_no_hyperlink_style() {
        let mut doc = Document::new();
        doc.add_paragraph("alpha ");
        let mut doc = Document::from_bytes(&doc.to_bytes().unwrap()).unwrap();
        let styles = |doc: &mut Document| {
            let saved = Document::from_bytes(&doc.to_bytes().unwrap()).unwrap();
            let part = saved.styles_part_name.clone().unwrap();
            saved.package.get_part(&part).unwrap().to_vec()
        };
        let before = styles(&mut doc);
        doc.append_external_hyperlink_in_block(0, "link", "https://example.com/link", None)
            .unwrap()
            .expect("the link is added in place");
        assert_ne!(
            styles(&mut doc),
            before,
            "a save defines the style of the link"
        );
        let (location, _) = doc.story_link_snapshots().unwrap()[0].clone();
        let block = crate::ControlBlock {
            slot: 0,
            owner_index: 0,
            item_index: 0,
        };
        doc.remove_hyperlink_in_block(&location, block, 0, 0)
            .unwrap()
            .expect("the link is removed in place");
        assert!(doc.story_link_snapshots().unwrap().is_empty());
        assert_eq!(styles(&mut doc), before);
    }

    #[test]
    fn unwrap_story_hyperlink_preserves_custom_namespace_declaration() {
        let xml = br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body><w:p><w:hyperlink xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:custom="urn:example:custom" r:id="rId1"><w:r custom:flag="1"><w:rPr><w:rStyle w:val="Hyperlink"/></w:rPr><w:t>link</w:t></w:r></w:hyperlink></w:p></w:body></w:document>"#;
        let start = xml
            .windows(b"<w:hyperlink".len())
            .position(|w| w == b"<w:hyperlink")
            .unwrap();
        let end = xml
            .windows(b"</w:hyperlink>".len())
            .position(|w| w == b"</w:hyperlink>")
            .unwrap()
            + b"</w:hyperlink>".len();
        let parent_scope = story_inherited_namespace_scope_at(xml, start).unwrap();
        let mut styles = HashSet::new();
        styles.insert("Hyperlink".to_owned());
        let unwrapped = unwrap_story_hyperlink(xml, &(start..end), &parent_scope, &styles).unwrap();
        let text = std::str::from_utf8(&unwrapped).unwrap();
        assert!(
            text.contains(r#"xmlns:custom="urn:example:custom""#),
            "expected custom namespace declaration to move onto child run: {text}"
        );
        assert!(
            !text.contains(r#"<w:r xmlns:r="#),
            "expected redundant in-scope xmlns:r declaration to be skipped: {text}"
        );
        assert!(
            !text.contains("<w:rPr"),
            "expected emptied w:rPr to be collapsed: {text}"
        );
    }

    #[test]
    fn simple_body_bookmarks_falls_back_on_unmodeled_raw_bookmark() {
        let mut doc = Document::new();
        doc.add_paragraph("alpha");
        let raw_block = br#"<w:p xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:r><w:t>in raw</w:t></w:r><w:bookmarkStart w:id="99" w:name="raw_bm"/><w:bookmarkEnd w:id="99"/></w:p>"#;
        doc.document
            .body
            .content
            .push(BodyContent::RawXml(Box::new(raw_block.to_vec())));
        assert!(
            doc.simple_body_bookmarks().unwrap().is_none(),
            "expected unmodeled raw XML bookmark to fall back to staged route"
        );
    }
}
