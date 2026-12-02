//! Appending and inserting other documents: their styles, numbering and parts.

use super::*;

fn equivalent_abstract_numbering(left: &CT_AbstractNum, right: &CT_AbstractNum) -> bool {
    let mut left = left.clone();
    let mut right = right.clone();
    left.abstract_num_id = 0;
    right.abstract_num_id = 0;
    // Parsed leaf snapshots record prior typed values. Compare the actual
    // owned XML projection, including opaque attributes and children, rather
    // than the preservation bookkeeping used to produce that projection.
    let mut left_xml = quick_xml::Writer::new(Vec::new());
    let mut right_xml = quick_xml::Writer::new(Vec::new());
    left.to_xml(&mut left_xml).is_ok()
        && right.to_xml(&mut right_xml).is_ok()
        && left_xml.into_inner() == right_xml.into_inner()
}

fn equivalent_numbering_instance(left: &CT_Num, right: &CT_Num, abstract_num_id: u32) -> bool {
    if left.abstract_num_id != abstract_num_id {
        return false;
    }
    let mut left = left.clone();
    let mut right = right.clone();
    left.num_id = 0;
    right.num_id = 0;
    left.abstract_num_id = abstract_num_id;
    right.abstract_num_id = abstract_num_id;
    let mut left_xml = quick_xml::Writer::new(Vec::new());
    let mut right_xml = quick_xml::Writer::new(Vec::new());
    left.to_xml(&mut left_xml).is_ok()
        && right.to_xml(&mut right_xml).is_ok()
        && left_xml.into_inner() == right_xml.into_inner()
}

impl Document {
    // ---- Document Merging ----

    /// Append the content of another document to this document.
    ///
    /// Copies all body content (paragraphs and tables) from the other document
    /// with what it depends on, as [`Self::import_fragment`] does with
    /// [`FragmentConflictPolicy::for_insert_document`]: pictures and other
    /// related parts, link addresses, footnotes, endnotes and comments, and
    /// fresh bookmark, control and revision ids. The content keeps the
    /// destination's formatting, as Word's Insert > Text from File does: a
    /// style the destination defines under the same id and type keeps the destination's
    /// definition, the source's document defaults are not carried, and lists
    /// restart. [`Self::import_fragment`] with
    /// `FragmentConflictPolicy::for_insert_document(Some(policy))` keeps the
    /// source's formatting instead.
    pub fn append(&mut self, other: &Document) {
        let mut candidate = self.clone_for_staging();
        candidate
            .import_document_at(None, other)
            .expect("document append preflight failed");
        self.commit_staged_mutation(candidate);
    }

    /// Append the content of another document with a section break, as
    /// [`Self::append`] does. The destination's pages keep their layout; the
    /// appended content starts a new section of `break_type` (continuous, on
    /// the next, an even or an odd page) with the same section formatting
    /// (page, columns, numbering format, first-page and even-page settings),
    /// and the same headers and footers until it sets its own. Inner sections
    /// the other document brings keep their own; its last one takes the new
    /// section's formatting, as [`Self::append`] gives it the destination's.
    pub fn append_with_break(&mut self, other: &Document, break_type: crate::SectionBreak) {
        let mut candidate = self.clone_for_staging();
        candidate.invalidate_layout();
        // A final section a producer left implicit gets its properties
        // written, so the break has section properties to carry: those of a
        // last paragraph that ends a section move to the body, otherwise the
        // last section's are copied (or Letter defaults).
        if candidate.document.body.sect_pr.is_none() {
            let content = &mut candidate.document.body.content;
            let last_mark = match content.last_mut() {
                Some(BodyContent::Paragraph(last)) => last
                    .properties
                    .as_mut()
                    .and_then(|properties| properties.sect_pr.take()),
                _ => None,
            };
            let final_section = last_mark.or_else(|| {
                content.iter().rev().find_map(|item| match item {
                    BodyContent::Paragraph(paragraph) => {
                        let mut properties = paragraph.properties.as_ref()?.sect_pr.clone()?;
                        properties.header_refs.clear();
                        properties.footer_refs.clear();
                        properties.change = None;
                        Some(properties)
                    }
                    _ => None,
                })
            });
            candidate.document.body.sect_pr =
                Some(final_section.unwrap_or_else(CT_SectPr::default_letter));
        }
        let destination_final = candidate
            .document
            .body
            .sect_pr
            .clone()
            .expect("the final section properties were just written");
        // The destination's section properties stay on its own pages: they
        // move to the break paragraph. The appended content starts a new
        // final section with the same formatting, as Word's section break
        // copies it, inheriting the headers and footers, without the page
        // number restart or the revision mark of the destination's section.
        let sections = candidate.section_count();
        candidate
            .insert_section_in_place(sections)
            .expect("a section can always be appended to an explicit final section");
        // As Word does, the section mark goes on the destination's last
        // paragraph when it holds none, instead of an empty paragraph.
        let content = &mut candidate.document.body.content;
        if let [
            ..,
            BodyContent::Paragraph(last),
            BodyContent::Paragraph(mark),
        ] = content.as_mut_slice()
            // A tracked paragraph mark is not one: accepting or rejecting it
            // merges the paragraph into the next and would take the mark away.
            && last.properties.as_ref().is_none_or(|properties| {
                properties.sect_pr.is_none()
                    && properties.rpr.as_ref().is_none_or(|mark| {
                        mark.revision_markers.is_empty() && mark.revision_xml.is_empty()
                    })
            })
            && mark.runs.is_empty()
        {
            let sect_pr = mark
                .properties
                .as_mut()
                .and_then(|properties| properties.sect_pr.take());
            last.properties.get_or_insert_with(Default::default).sect_pr = sect_pr;
            content.pop();
        }
        let mut appended = destination_final;
        appended.header_refs.clear();
        appended.footer_refs.clear();
        appended.change = None;
        if let Some(page_number) = appended.page_number.as_mut() {
            page_number.start = None;
        }
        candidate.document.body.sect_pr = Some(appended);
        candidate
            .import_document_at(None, other)
            .expect("document append-with-break preflight failed");
        // The first section of the appended content starts as the break
        // asks; when the source brings sections of its own, the last one
        // starts as it did in the source.
        let last = candidate.section_count() - 1;
        if last > sections {
            let source_type = other
                .document
                .body
                .sect_pr
                .as_ref()
                .and_then(|properties| properties.section_type);
            if let Some(mut section) = candidate.section_mut(last) {
                section.properties_mut().section_type = source_type;
            }
        }
        if let Some(mut section) = candidate.section_mut(sections) {
            section.properties_mut().section_type = match break_type {
                crate::SectionBreak::NextPage => None,
                crate::SectionBreak::Continuous => Some(ST_SectionType::Continuous),
                crate::SectionBreak::EvenPage => Some(ST_SectionType::EvenPage),
                crate::SectionBreak::OddPage => Some(ST_SectionType::OddPage),
            };
        }
        self.commit_staged_mutation(candidate);
    }

    /// Insert the content of another document at a specified body index, with
    /// what it depends on, as [`Self::append`] does.
    ///
    /// An `index` past the end is clamped to the end rather than panicking.
    /// The content goes before the bookmark starts that lead the block at
    /// `index`, as with [`Self::insert_paragraph`].
    pub fn insert_document(&mut self, index: usize, other: &Document) {
        self.import_document_at(Some(index), other)
            .expect("document insertion preflight failed");
    }

    /// Import the whole body of `other` before direct body item `index`, or at
    /// the end, with the dependency closure of [`Self::import_fragment`].
    fn import_document_at(&mut self, index: Option<usize>, other: &Document) -> Result<()> {
        if other.content_count() == 0 {
            return Ok(());
        }
        let start = other
            .direct_body_item_location(0)?
            .ok_or_else(|| Error::Other("the source body has no first item".to_owned()))?;
        let end = ContentLocation::end(start.story().clone());
        let fragment = DocumentFragment::from_range(other, &start, &end, false)?;
        let index = index.unwrap_or(usize::MAX).min(self.content_count());
        let destination = match self.direct_body_item_location(index)? {
            Some(location) => location,
            None => ContentLocation::end(
                self.stories()?
                    .into_iter()
                    .find(|story| story.kind() == StoryKind::Body)
                    .ok_or_else(|| Error::Other("the document has no body story".to_owned()))?,
            ),
        };
        self.import_fragment(
            &destination,
            &fragment,
            FragmentConflictPolicy::for_insert_document(None),
        )
    }

    pub(crate) fn insert_document_fragment_content_staged(
        &mut self,
        index: usize,
        other: &Document,
        reuse_equivalent_numbering: bool,
        source_owned_numbering: bool,
    ) -> Result<HashMap<u32, u32>> {
        self.insert_document_content_staged_with_numbering_policy(
            index,
            other,
            reuse_equivalent_numbering,
            source_owned_numbering,
        )
    }

    fn insert_document_content_staged_with_numbering_policy(
        &mut self,
        index: usize,
        other: &Document,
        reuse_equivalent_numbering: bool,
        source_owned_numbering: bool,
    ) -> Result<HashMap<u32, u32>> {
        self.reserve_merge_bundles(other)?;
        self.invalidate_layout();
        self.merge_styles(other)?;

        let insert_at = index.min(self.document.body.content.len());
        let inserted = other.document.body.content.len();
        for (i, content) in other.document.body.content.iter().enumerate() {
            self.document
                .body
                .content
                .insert(insert_at + i, content.clone());
        }

        struct InsertedBlocksGuard<'a> {
            document: &'a mut Document,
            insert_at: usize,
            inserted: usize,
            armed: bool,
        }
        impl Drop for InsertedBlocksGuard<'_> {
            fn drop(&mut self) {
                if self.armed {
                    self.document
                        .document
                        .body
                        .content
                        .drain(self.insert_at..self.insert_at + self.inserted);
                }
            }
        }
        let mut guard = InsertedBlocksGuard {
            document: self,
            insert_at,
            inserted,
            armed: true,
        };
        let remap = guard.document.remap_merged_numbering(
            other,
            insert_at,
            reuse_equivalent_numbering,
            source_owned_numbering,
        )?;
        guard.armed = false;
        Ok(remap)
    }

    fn reserve_merge_bundles(&mut self, other: &Document) -> Result<()> {
        let needs_styles = other
            .styles
            .styles
            .iter()
            .any(|style| self.styles.get_by_id(&style.style_id).is_none());
        let needs_numbering = other.numbering.is_some();
        let additional_relationships = usize::from(
            needs_styles
                && self.document_bundle_relationship_is_missing(
                    self.styles_part_name.as_deref(),
                    rel_types::STYLES,
                ),
        ) + usize::from(
            needs_numbering
                && self.document_bundle_relationship_is_missing(
                    self.numbering_part_name.as_deref(),
                    rel_types::NUMBERING,
                ),
        );
        self.identifiers
            .ensure_relationship_capacity(&self.doc_part_name, additional_relationships)?;
        if needs_styles {
            self.reserve_styles_bundle()?;
        }
        if needs_numbering {
            self.reserve_numbering_bundle()?;
        }
        Ok(())
    }

    fn document_bundle_relationship_is_missing(
        &self,
        part_name: Option<&str>,
        rel_type: &str,
    ) -> bool {
        let Some(part_name) = part_name else {
            return true;
        };
        !self
            .package
            .get_part_rels(&self.doc_part_name)
            .is_some_and(|relationships| {
                relationships.items.iter().any(|relationship| {
                    relationship.rel_type == rel_type
                        && relationship_is_internal(relationship)
                        && OpcPackage::resolve_rel_target(&self.doc_part_name, &relationship.target)
                            == part_name
                })
            })
    }

    /// Merge styles from another document, avoiding duplicates.
    ///
    /// A defect the destination styles already have is retained. Only a
    /// defect the merged styles introduce rejects the merge.
    fn merge_styles(&mut self, other: &Document) -> Result<()> {
        let source = self.styles.clone();
        for style in &other.styles.styles {
            if self.styles.get_by_id(&style.style_id).is_none() {
                Arc::make_mut(&mut self.styles).styles.push(style.clone());
            }
        }
        style::validate_style_graph_change(&source, &self.styles).map(|_| ())
    }

    // Only the same-document template range path selects this mode. Exact
    // original identities and their effective definitions must still agree.
    pub(crate) fn source_owned_numbering_remap(
        &self,
        other: &Document,
    ) -> Result<HashMap<u32, u32>> {
        let Some(source) = &other.numbering else {
            return Ok(HashMap::new());
        };
        let destination = self.numbering.as_ref().ok_or_else(|| {
            Error::Other("source-owned template numbering part disappeared".into())
        })?;
        for definition in &source.abstract_nums {
            if !destination.abstract_nums.iter().any(|existing| {
                existing.abstract_num_id == definition.abstract_num_id
                    && equivalent_abstract_numbering(existing, definition)
            }) {
                return Err(Error::Other(format!(
                    "source-owned template numbering definition {} changed",
                    definition.abstract_num_id
                )));
            }
        }
        let mut ids = HashMap::new();
        for instance in &source.nums {
            if !destination.nums.iter().any(|existing| {
                existing.num_id == instance.num_id
                    && equivalent_numbering_instance(existing, instance, instance.abstract_num_id)
            }) {
                return Err(Error::Other(format!(
                    "source-owned template numbering instance {} changed",
                    instance.num_id
                )));
            }
            ids.insert(instance.num_id, instance.num_id);
        }
        Ok(ids)
    }

    pub(crate) fn equivalent_numbering_dependency_id(
        &self,
        other: &Document,
        num_id: u32,
    ) -> Option<u32> {
        let (left_numbering, right_numbering) =
            self.numbering.as_ref().zip(other.numbering.as_ref())?;
        let right = right_numbering
            .nums
            .iter()
            .find(|instance| instance.num_id == num_id)?;
        let right_abstract = right_numbering
            .abstract_nums
            .iter()
            .find(|definition| definition.abstract_num_id == right.abstract_num_id)?;
        left_numbering.nums.iter().find_map(|left| {
            let left_abstract = left_numbering
                .abstract_nums
                .iter()
                .find(|definition| definition.abstract_num_id == left.abstract_num_id)?;
            (equivalent_abstract_numbering(left_abstract, right_abstract)
                && equivalent_numbering_instance(left, right, left.abstract_num_id))
            .then_some(left.num_id)
        })
    }

    /// Merge numbering from another document and remap IDs in the merged content.
    /// `start_idx` is the index where the other document's content starts in self.
    fn remap_merged_numbering(
        &mut self,
        other: &Document,
        start_idx: usize,
        reuse_equivalent: bool,
        source_owned_numbering: bool,
    ) -> Result<HashMap<u32, u32>> {
        if source_owned_numbering {
            return self.source_owned_numbering_remap(other);
        }
        let Some(other_numbering) = &other.numbering else {
            return Ok(HashMap::new());
        };
        let existing_numbering = self.numbering.clone();
        let mut abstract_remap = HashMap::new();
        let mut new_abstract_ids = HashSet::new();
        for abs_num in &other_numbering.abstract_nums {
            let new_id = existing_numbering
                .as_ref()
                .filter(|_| reuse_equivalent)
                .and_then(|numbering| {
                    numbering.abstract_nums.iter().find_map(|existing| {
                        equivalent_abstract_numbering(existing, abs_num)
                            .then_some(existing.abstract_num_id)
                    })
                })
                .map(Ok)
                .unwrap_or_else(|| self.identifiers.reserve_abstract_numbering_id())?;
            if !existing_numbering.as_ref().is_some_and(|numbering| {
                numbering
                    .abstract_nums
                    .iter()
                    .any(|existing| existing.abstract_num_id == new_id)
            }) {
                new_abstract_ids.insert(abs_num.abstract_num_id);
            }
            abstract_remap.insert(abs_num.abstract_num_id, new_id);
        }
        let mut num_remap = HashMap::new();
        let mut new_num_ids = HashSet::new();
        for num in &other_numbering.nums {
            if let std::collections::hash_map::Entry::Vacant(entry) =
                abstract_remap.entry(num.abstract_num_id)
            {
                let allocated = self.identifiers.reserve_abstract_numbering_id()?;
                new_abstract_ids.insert(num.abstract_num_id);
                entry.insert(allocated);
            }
            let mapped_abstract = abstract_remap[&num.abstract_num_id];
            let new_id = existing_numbering
                .as_ref()
                .filter(|_| reuse_equivalent)
                .and_then(|numbering| {
                    numbering.nums.iter().find_map(|existing| {
                        equivalent_numbering_instance(existing, num, mapped_abstract)
                            .then_some(existing.num_id)
                    })
                })
                .map(Ok)
                .unwrap_or_else(|| self.identifiers.reserve_numbering_instance_id())?;
            if !existing_numbering.as_ref().is_some_and(|numbering| {
                numbering
                    .nums
                    .iter()
                    .any(|existing| existing.num_id == new_id)
            }) {
                new_num_ids.insert(num.num_id);
            }
            num_remap.insert(num.num_id, new_id);
        }

        for source_style in &other.styles.styles {
            let Some(source_num_id) = source_style
                .ppr
                .as_ref()
                .and_then(|properties| properties.num_id)
            else {
                continue;
            };
            let Some(mapped_num_id) = num_remap.get(&source_num_id).copied() else {
                continue;
            };
            let Some(destination_style) = std::sync::Arc::make_mut(&mut self.styles)
                .styles
                .iter_mut()
                .find(|style| style.style_id == source_style.style_id)
            else {
                continue;
            };
            if destination_style == source_style
                && let Some(properties) = destination_style.ppr.as_mut()
            {
                properties.num_id = Some(mapped_num_id);
                properties.num_id_raw = None;
            }
        }

        let numbering =
            self.numbering
                .get_or_insert_with(|| oxoffice_docx_oxml::numbering::CT_Numbering {
                    abstract_nums: Vec::new(),
                    nums: Vec::new(),
                    root_attributes: Vec::new(),
                    extra_xml: Vec::new(),
                });
        for abs_num in &other_numbering.abstract_nums {
            if !new_abstract_ids.contains(&abs_num.abstract_num_id) {
                continue;
            }
            let mut new_abs = abs_num.clone();
            new_abs.abstract_num_id = abstract_remap[&abs_num.abstract_num_id];
            numbering.abstract_nums.push(new_abs);
        }
        for num in &other_numbering.nums {
            if !new_num_ids.contains(&num.num_id) {
                continue;
            }
            let mut new_num = num.clone();
            new_num.num_id = num_remap[&num.num_id];
            new_num.abstract_num_id = abstract_remap[&num.abstract_num_id];
            new_num.abstract_num_id_raw = None;
            numbering.nums.push(new_num);
        }
        let incoming_count = other.document.body.content.len();
        visit_body_paragraphs_mut(
            &mut self.document.body.content[start_idx..start_idx + incoming_count],
            &mut |paragraph| {
                if let Some(num_id) = paragraph
                    .properties
                    .as_mut()
                    .and_then(|properties| properties.num_id.as_mut())
                    && let Some(updated) = num_remap.get(num_id)
                {
                    *num_id = *updated;
                }
            },
        );
        Ok(num_remap)
    }
}
