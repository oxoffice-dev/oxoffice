//! Pictures, charts and hyperlinks: adding, reading and replacing them.

use super::*;

impl Document {
    // ---- Image support ----

    /// Add an inline image to the document.
    ///
    /// Embeds the image data (PNG, JPEG, etc.) into the package and adds a
    /// paragraph containing the image. Returns a mutable reference to the
    /// paragraph for further configuration.
    ///
    /// `width` and `height` specify the display size.
    pub fn add_picture(
        &mut self,
        image_data: &[u8],
        image_filename: &str,
        width: Length,
        height: Length,
    ) -> Paragraph<'_> {
        self.try_add_picture(image_data, image_filename, width, height)
            .expect("an in-memory document cannot exhaust image identifiers");
        let Some(BodyContent::Paragraph(paragraph)) = self.document.body.content.last_mut() else {
            unreachable!("picture staging appends one paragraph")
        };
        Paragraph { inner: paragraph }
    }

    fn try_add_picture(
        &mut self,
        image_data: &[u8],
        image_filename: &str,
        width: Length,
        height: Length,
    ) -> Result<()> {
        let mut candidate = self.clone_for_staging();
        let owner = candidate.doc_part_name.clone();
        let rel_id = candidate.add_image_relationship_sized(
            &owner,
            image_data,
            image_filename,
            Some((width.to_emu(), height.to_emu())),
        )?;
        let drawing_id = candidate.identifiers.reserve_drawing_id()?;

        let mut inline = CT_Inline::new(&rel_id, width.to_emu(), height.to_emu());
        inline.svg_embed_id = candidate.svg_alternate(&owner, &rel_id);
        inline.doc_pr_id = drawing_id;

        let drawing = CT_Drawing::inline(inline);
        let run = CT_R {
            alt_drawings: Vec::new(),
            properties: None,
            content: vec![RunContent::Drawing(drawing)],
            extra_xml: Vec::new(),
            extra_xml_positions: Vec::new(),
        };

        let mut p = CT_P::new();
        p.runs.push(run);
        candidate
            .document
            .body
            .content
            .push(BodyContent::Paragraph(Box::new(p)));
        candidate.invalidate_layout();
        self.commit_staged_mutation(candidate);
        Ok(())
    }

    fn chart_legend_owner(
        &self,
        paragraph: usize,
        operation: &str,
    ) -> Result<(ContentLocation, Vec<u8>, WordChartReference, String)> {
        if self.content_index_of_paragraph(paragraph).is_none() {
            return Err(Error::Other(format!(
                "{operation} requires a direct body paragraph"
            )));
        }
        let location = self
            .paragraph_story_location(paragraph)?
            .ok_or_else(|| Error::Other("chart paragraph is absent".into()))?;
        let xml = self.paragraph_element_xml(&location)?;
        let (reference, part) = self.chart_reference_target(&xml)?;
        Ok((location, xml, reference, part))
    }

    /// The one owned chart reference of the paragraph `xml` and the chart
    /// part it names, checked: its relationship, the part's content type
    /// and the parts the chart relates to.
    fn chart_reference_target(&self, xml: &[u8]) -> Result<(WordChartReference, String)> {
        let references = word_chart_references(xml)?
            .into_iter()
            .filter(|reference| reference.owned)
            .collect::<Vec<_>>();
        let [reference] = references.as_slice() else {
            return Err(Error::Other(
                "chart paragraph requires exactly one owned chart".into(),
            ));
        };
        let id = &reference.relationship_id;
        if self
            .package
            .get_part_rels(&self.doc_part_name)
            .map_or(0, |rels| rels.items.iter().filter(|r| r.id == *id).count())
            != 1
        {
            return Err(Error::Other(
                "chart relationship is missing or ambiguous".into(),
            ));
        }
        let relationship = self
            .package
            .get_part_rels(&self.doc_part_name)
            .and_then(|r| r.get_by_id(id))
            .filter(|r| r.rel_type == rel_types::CHART && relationship_is_internal(r))
            .ok_or_else(|| {
                Error::Other("chart relationship is missing, external or invalid".into())
            })?;
        let part = OpcPackage::resolve_rel_target(&self.doc_part_name, &relationship.target);
        if self.package.content_types.content_type_for(&part) != Some(content_types::CHART)
            || self.package.get_part(&part).is_none()
        {
            return Err(Error::Other(
                "chart target is missing or has invalid content type".into(),
            ));
        }
        if let Some(rels) = self.package.get_part_rels(&part) {
            for rel in &rels.items {
                if relationship_is_internal(rel)
                    && self
                        .package
                        .get_part(&OpcPackage::resolve_rel_target(&part, &rel.target))
                        .is_none()
                {
                    return Err(Error::Other("chart related part is missing".into()));
                }
            }
        }
        Ok((reference.clone(), part))
    }

    /// Owned chart snapshots in direct main-body paragraph and occurrence order.
    /// Related stories, tables and opaque wrappers are outside this finite scope.
    pub fn charts(&self) -> Result<Vec<(Option<i64>, oxoffice_chart::ChartData)>> {
        let mut charts = Vec::new();
        let source = self.document.to_xml()?;
        let owner = scan_story_owners(&source, StoryKind::Body)?
            .into_iter()
            .find(|owner| owner.kind == StoryKind::Body)
            .ok_or_else(|| Error::Other("chart body owner is absent".into()))?;
        let paragraphs = scan_story_items(&source, &owner, None)?
            .into_iter()
            .filter(|item| item.direct_owner_child && item.kind == StoryItemKind::Paragraph)
            .collect::<Vec<_>>();
        let scopes =
            story_namespace_scopes_at(&source, paragraphs.iter().map(|item| item.full.start))?;
        for paragraph in paragraphs {
            let scope = scopes
                .get(&paragraph.full.start)
                .ok_or_else(|| Error::Other("chart paragraph namespace scope is absent".into()))?;
            let xml = close_content_fragment_namespaces(&source[paragraph.full], scope)?;
            for reference in word_chart_references(&xml)?.into_iter().filter(|r| r.owned) {
                let relationships = self
                    .package
                    .get_part_rels(&self.doc_part_name)
                    .ok_or_else(|| Error::Other("chart relationships are absent".into()))?;
                let mut matching = relationships
                    .items
                    .iter()
                    .filter(|r| r.id == reference.relationship_id);
                let relationship = matching
                    .next()
                    .filter(|r| r.rel_type == rel_types::CHART && relationship_is_internal(r))
                    .ok_or_else(|| {
                        Error::Other("chart relationship is missing, external or invalid".into())
                    })?;
                if matching.next().is_some() {
                    return Err(Error::Other("chart relationship is ambiguous".into()));
                }
                let part =
                    OpcPackage::resolve_rel_target(&self.doc_part_name, &relationship.target);
                if self.package.content_types.content_type_for(&part) != Some(content_types::CHART)
                {
                    return Err(Error::Other(format!(
                        "chart {part} has invalid content type"
                    )));
                }
                let source = self
                    .package
                    .get_part(&part)
                    .ok_or_else(|| Error::Other(format!("chart {part} is absent")))?;
                let kind = oxoffice_chart::read_chart_type(source)
                    .map_err(|e| Error::Other(format!("chart {part}: {e}")))?;
                let (_, data) = oxoffice_chart::read_chart_data(source)
                    .map_err(|e| Error::Other(format!("chart {part}: {e}")))?;
                charts.push((kind, data));
            }
        }
        Ok(charts)
    }

    /// Read effective legend settings from exactly one owned direct-body chart.
    pub fn chart_legend(&self, paragraph: usize) -> Result<oxoffice_chart::LegendSettings> {
        let (_, _, _, part) = self.chart_legend_owner(paragraph, "chart legend")?;
        oxoffice_chart::chart_legend_settings(
            self.package
                .get_part(&part)
                .ok_or_else(|| Error::Other("chart part disappeared".into()))?,
        )
        .map_err(|e| Error::Other(format!("invalid chart legend: {e}")))
    }

    /// Atomically edit one chart legend, isolating any shared ChartML part.
    pub fn set_chart_legend(
        &mut self,
        paragraph: usize,
        visible: Option<bool>,
        position: Option<oxoffice_chart::LegendPosition>,
        overlay: Option<bool>,
    ) -> Result<()> {
        if self
            .set_unshared_chart_legend(paragraph, visible, position, overlay)?
            .is_some()
        {
            return Ok(());
        }
        self.set_chart_legend_staged(paragraph, visible, position, overlay)
    }

    /// [`Self::set_chart_legend`] on a chart no other element or
    /// relationship names, in place: only its chart part changes, under
    /// `EditUnit::Parts`, so no handle changes. The chart is found in the
    /// paragraph's direct body block, written alone, and whether another
    /// element names its relationship by a walk of what the main part
    /// writes, not a serialization. `None`, changing nothing, for a shared
    /// chart, a paragraph that is not one direct body block, any refusal
    /// or a body a save is known to refuse: the caller takes the staged
    /// route, which isolates a shared chart and reports the refusal.
    #[doc(hidden)]
    pub fn set_unshared_chart_legend(
        &mut self,
        paragraph: usize,
        visible: Option<bool>,
        position: Option<oxoffice_chart::LegendPosition>,
        overlay: Option<bool>,
    ) -> Result<Option<()>> {
        let Some((xml, reference, part)) = self.unshared_chart_target(paragraph)? else {
            return Ok(None);
        };
        // Only the debug oracle below reads the block's XML.
        #[cfg(not(debug_assertions))]
        drop(xml);
        let Some(source) = self.package.get_part(&part) else {
            return Ok(None);
        };
        let Ok(updated) = oxoffice_chart::set_chart_legend(source, visible, position, overlay)
        else {
            return Ok(None);
        };
        if updated == source {
            return Ok(Some(()));
        }
        let shared = self.main_part_relationship_references(&reference.relationship_id) != 1
            || self.part_relationship_count(&part) > 1;
        if shared {
            return Ok(None);
        }
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = self.edit_in_place(&[EditUnit::Parts], |document| {
            document.package.set_part(&part, updated);
            Ok(())
        });
        #[cfg(debug_assertions)]
        {
            assert_eq!(
                before
                    .paragraph_story_location(paragraph)
                    .and_then(|location| {
                        location
                            .ok_or_else(|| Error::Other("chart paragraph is absent".into()))
                            .and_then(|location| before.paragraph_element_xml(&location))
                    })
                    .ok(),
                Some(xml),
                "the chart paragraph's block reads otherwise than its story"
            );
            self.assert_in_place_matches_staged(before, &result, |staged| {
                staged.set_chart_legend_staged(paragraph, visible, position, overlay)
            });
        }
        result.map(Some)
    }

    /// The staged route of [`Self::set_chart_legend`]: a shared chart is
    /// isolated in a copy of its part, with a relationship of its own.
    fn set_chart_legend_staged(
        &mut self,
        paragraph: usize,
        visible: Option<bool>,
        position: Option<oxoffice_chart::LegendPosition>,
        overlay: Option<bool>,
    ) -> Result<()> {
        let (location, xml, reference, part) =
            self.chart_legend_owner(paragraph, "chart legend")?;
        let id = &reference.relationship_id;
        let source = self
            .package
            .get_part(&part)
            .ok_or_else(|| Error::Other("chart part disappeared".into()))?;
        let updated = oxoffice_chart::set_chart_legend(source, visible, position, overlay)
            .map_err(|e| Error::Other(format!("invalid chart legend: {e}")))?;
        if updated == source {
            return Ok(());
        }
        let references = word_chart_references(&self.document.to_xml()?)?;
        let shared = references
            .iter()
            .filter(|r| &r.relationship_id == id)
            .count()
            > 1
            || self.part_relationship_count(&part) > 1;
        let mut candidate = self.clone_for_staging();
        candidate
            .identifiers
            .observe_package_graph(&candidate.package)?;
        let target = if shared {
            candidate
                .identifiers
                .reserve_part_name("/word/charts", "chart", "xml")?
        } else {
            part.clone()
        };
        if shared {
            if let Some(mut rels) = candidate.package.get_part_rels(&part).cloned() {
                for rel in &mut rels.items {
                    if relationship_is_internal(rel) {
                        let dest = OpcPackage::resolve_rel_target(&part, &rel.target);
                        if candidate.package.get_part(&dest).is_none() {
                            return Err(Error::Other("chart related part is missing".into()));
                        }
                        rel.target = relative_target(&target, &dest);
                    }
                }
                candidate.package.set_part_rels(&target, rels);
            }
            let owner = candidate.doc_part_name.clone();
            let isolated = candidate.add_relative_internal_relationship_checked(
                &owner,
                rel_types::CHART,
                &target,
            )?;
            let mut rewritten = xml;
            rewritten.splice(reference.value_span, isolated.bytes());
            let rewritten =
                std::str::from_utf8(&rewritten).map_err(|e| Error::Other(e.to_string()))?;
            candidate.package.set_part(&target, updated);
            candidate
                .package
                .content_types
                .add_override(&target, content_types::CHART);
            candidate.replace_paragraph_xml(&location, rewritten)?;
        } else {
            candidate.package.set_part(&target, updated);
        }
        candidate.invalidate_layout();
        let candidate = candidate.prepare_and_reopen_staged()?;
        self.commit_staged_mutation(candidate);
        Ok(())
    }

    /// The paragraph's chart for an in-place edit: the block's XML, its one
    /// owned chart reference and the chart part, found in the direct body
    /// block written alone. `None` for a paragraph that is not one such
    /// block or whose chart does not check: the caller takes the staged
    /// route, which reports the refusal.
    fn unshared_chart_target(
        &mut self,
        paragraph: usize,
    ) -> Result<Option<(Vec<u8>, WordChartReference, String)>> {
        let Some(slot) = self.content_index_of_paragraph(paragraph) else {
            return Ok(None);
        };
        let Some(block) =
            self.framed_body_block_item(slot, (StoryKind::Body, 0), 0, StoryItemKind::Paragraph)?
        else {
            return Ok(None);
        };
        let scope = story_namespace_scope_at(&block.xml, block.item.start)?;
        let xml = close_content_fragment_namespaces(&block.xml[block.item.clone()], &scope)?;
        let Ok((reference, part)) = self.chart_reference_target(&xml) else {
            return Ok(None);
        };
        Ok(Some((xml, reference, part)))
    }

    /// How many internal relationships, of any part, name `part`.
    fn part_relationship_count(&self, part: &str) -> usize {
        self.package
            .part_rels
            .iter()
            .flat_map(|(owner, rels)| rels.items.iter().map(move |r| (owner, r)))
            .filter(|(owner, r)| {
                relationship_is_internal(r)
                    && OpcPackage::resolve_rel_target(owner, &r.target).eq_ignore_ascii_case(part)
            })
            .count()
    }

    /// The relationship id and part of the workbook embedded in `chart_part`.
    fn chart_workbook(&self, chart_part: &str) -> Result<(String, String)> {
        let source = self
            .package
            .get_part(chart_part)
            .ok_or_else(|| Error::Other("chart part disappeared".into()))?;
        let id = oxoffice_chart::chart_workbook_relationship_id(source)
            .map_err(|e| Error::Other(format!("invalid chart: {e}")))?
            .ok_or_else(|| Error::Other("chart has no embedded workbook to change".into()))?;
        let embedded = self
            .package
            .get_part_rels(chart_part)
            .and_then(|rels| rels.get_by_id(&id))
            .filter(|r| r.rel_type == rel_types::PACKAGE && relationship_is_internal(r))
            .map(|r| OpcPackage::resolve_rel_target(chart_part, &r.target))
            .filter(|part| {
                self.package.get_part(part).is_some()
                    && self.package.content_types.content_type_for(part)
                        == Some(content_types::EMBEDDED_WORKBOOK)
            });
        embedded.map(|part| (id, part)).ok_or_else(|| {
            Error::Other(
                "the chart's data lives in a workbook outside the document, \
                 so it cannot be replaced"
                    .into(),
            )
        })
    }

    /// Read the kind and cached data of exactly one owned direct-body chart.
    pub fn chart_data(
        &self,
        paragraph: usize,
    ) -> Result<(oxoffice_chart::ChartKind, oxoffice_chart::ChartData)> {
        let (_, _, _, part) = self.chart_legend_owner(paragraph, "chart data")?;
        oxoffice_chart::read_chart_data(
            self.package
                .get_part(&part)
                .ok_or_else(|| Error::Other("chart part disappeared".into()))?,
        )
        .map_err(|e| Error::Other(format!("invalid chart data: {e}")))
    }

    /// The kind of the chart in a direct body paragraph, as
    /// [`Self::chart_data`] reads it, at a cost that does not grow with the
    /// body when [`Self::chart_kind_in_block`] answers; any other paragraph
    /// takes the route of `chart_data`, which reports the refusal.
    #[doc(hidden)]
    pub fn chart_kind(&mut self, paragraph: usize) -> Result<oxoffice_chart::ChartKind> {
        match self.chart_kind_in_block(paragraph) {
            Some(kind) => Ok(kind),
            None => self.chart_data(paragraph).map(|(kind, _)| kind),
        }
    }

    /// The kind of the chart of a paragraph that is one direct body block
    /// with one owned chart, read from that block and its chart part alone.
    /// `None` for any other paragraph (two charts, a chart in a table or a
    /// block control, no chart, an unreadable chart): [`Self::chart_kind`]
    /// then reads it as `chart_data` does. It is the lookup of the in-place
    /// setters, which does not ask whether a save of the body is known to
    /// fail (that answer costs the body once after every edit) nor validate
    /// the whole main story: they change a chart part and no element of the
    /// body. The chart checks are those of `chart_data`. A shared chart is answered
    /// too: its kind does not depend on who names it, and the setters
    /// isolate it before they write.
    #[doc(hidden)]
    pub fn chart_kind_in_block(&mut self, paragraph: usize) -> Option<oxoffice_chart::ChartKind> {
        let (_, _, part) = self.unshared_chart_target(paragraph).ok()??;
        let source = self.package.get_part(&part)?;
        oxoffice_chart::read_chart_data(source)
            .ok()
            .map(|(kind, _)| kind)
    }

    /// Replace the data of one chart and of its embedded workbook together,
    /// keeping the series formatting and isolating a chart another drawing
    /// shares. A chart whose data is linked outside the document is refused.
    pub fn replace_chart_data(
        &mut self,
        paragraph: usize,
        data: &oxoffice_chart::ChartData,
    ) -> Result<()> {
        if self.replace_unshared_chart_data(paragraph, data)?.is_some() {
            return Ok(());
        }
        self.replace_chart_data_staged(paragraph, data)
    }

    /// [`Self::replace_chart_data`] in place on a chart and workbook no
    /// other element or relationship names, as
    /// [`Self::set_unshared_chart_legend`] does for a legend: `None`,
    /// changing nothing, when the staged route must run or report.
    #[doc(hidden)]
    pub fn replace_unshared_chart_data(
        &mut self,
        paragraph: usize,
        data: &oxoffice_chart::ChartData,
    ) -> Result<Option<()>> {
        let Some((_xml, reference, part)) = self.unshared_chart_target(paragraph)? else {
            return Ok(None);
        };
        let Ok((_, workbook)) = self.chart_workbook(&part) else {
            return Ok(None);
        };
        let (Some(chart_source), Some(workbook_source)) = (
            self.package.get_part(&part),
            self.package.get_part(&workbook),
        ) else {
            return Ok(None);
        };
        let Ok((chart, book)) =
            oxoffice_chart::replace_chart_data(chart_source, workbook_source, data)
        else {
            return Ok(None);
        };
        if chart == chart_source && book == workbook_source {
            return Ok(Some(()));
        }
        if self.main_part_relationship_references(&reference.relationship_id) != 1
            || self.part_relationship_count(&part) > 1
            || self.part_relationship_count(&workbook) > 1
        {
            return Ok(None);
        }
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = self.edit_in_place(&[EditUnit::Parts], |document| {
            document.package.set_part(&part, chart);
            document.package.set_part(&workbook, book);
            Ok(())
        });
        #[cfg(debug_assertions)]
        self.assert_in_place_matches_staged(before, &result, |staged| {
            staged.replace_chart_data_staged(paragraph, data)
        });
        result.map(Some)
    }

    /// The staged route of [`Self::replace_chart_data`]: a chart or workbook
    /// shared with another owner is copied, with its relationships.
    fn replace_chart_data_staged(
        &mut self,
        paragraph: usize,
        data: &oxoffice_chart::ChartData,
    ) -> Result<()> {
        let (location, xml, reference, part) = self.chart_legend_owner(paragraph, "chart data")?;
        let (workbook_id, workbook) = self.chart_workbook(&part)?;
        let chart_source = self
            .package
            .get_part(&part)
            .ok_or_else(|| Error::Other("chart part disappeared".into()))?;
        let workbook_source = self
            .package
            .get_part(&workbook)
            .ok_or_else(|| Error::Other("chart workbook disappeared".into()))?;
        let (chart, book) = oxoffice_chart::replace_chart_data(chart_source, workbook_source, data)
            .map_err(|e| Error::Other(format!("invalid chart data: {e}")))?;
        if chart == chart_source && book == workbook_source {
            return Ok(());
        }
        let shared_chart = word_chart_references(&self.document.to_xml()?)?
            .iter()
            .filter(|r| r.relationship_id == reference.relationship_id)
            .count()
            > 1
            || self.part_relationship_count(&part) > 1;
        let shared_workbook = shared_chart || self.part_relationship_count(&workbook) > 1;
        let mut candidate = self.clone_for_staging();
        candidate
            .identifiers
            .observe_package_graph(&candidate.package)?;
        let chart_target = if shared_chart {
            candidate
                .identifiers
                .reserve_part_name("/word/charts", "chart", "xml")?
        } else {
            part.clone()
        };
        let workbook_target = if shared_workbook {
            candidate.identifiers.reserve_part_name(
                "/word/embeddings",
                "Microsoft_Excel_Worksheet",
                "xlsx",
            )?
        } else {
            workbook.clone()
        };
        candidate.package.set_part(&chart_target, chart);
        candidate.package.set_part(&workbook_target, book);
        if shared_chart || shared_workbook {
            let mut rels = candidate
                .package
                .get_part_rels(&part)
                .cloned()
                .ok_or_else(|| Error::Other("chart has no relationships".into()))?;
            for rel in &mut rels.items {
                if relationship_is_internal(rel) {
                    let dest = if rel.id == workbook_id {
                        workbook_target.clone()
                    } else {
                        let dest = OpcPackage::resolve_rel_target(&part, &rel.target);
                        if candidate.package.get_part(&dest).is_none() {
                            return Err(Error::Other("chart related part is missing".into()));
                        }
                        dest
                    };
                    rel.target = relative_target(&chart_target, &dest);
                }
            }
            candidate.package.set_part_rels(&chart_target, rels);
        }
        if shared_chart {
            let owner = candidate.doc_part_name.clone();
            let isolated = candidate.add_relative_internal_relationship_checked(
                &owner,
                rel_types::CHART,
                &chart_target,
            )?;
            let mut rewritten = xml;
            rewritten.splice(reference.value_span, isolated.bytes());
            let rewritten =
                std::str::from_utf8(&rewritten).map_err(|e| Error::Other(e.to_string()))?;
            candidate
                .package
                .content_types
                .add_override(&chart_target, content_types::CHART);
            candidate.replace_paragraph_xml(&location, rewritten)?;
        }
        if shared_workbook {
            candidate
                .package
                .content_types
                .add_override(&workbook_target, content_types::EMBEDDED_WORKBOOK);
        }
        candidate.invalidate_layout();
        let candidate = candidate.prepare_and_reopen_staged()?;
        self.commit_staged_mutation(candidate);
        Ok(())
    }

    /// Add an editable inline chart to the document.
    ///
    /// The ChartML cache and embedded workbook are authored from the same
    /// validated data. Invalid dimensions or data leave the document unchanged.
    pub fn add_chart(
        &mut self,
        kind: ChartKind,
        width: Length,
        height: Length,
        data: &ChartData,
    ) -> Result<Paragraph<'_>> {
        self.add_chart_package(kind, data, width, height)?;
        let Some(BodyContent::Paragraph(paragraph)) = self.document.body.content.last_mut() else {
            unreachable!("chart package assembly appends one paragraph");
        };
        Ok(Paragraph { inner: paragraph })
    }

    /// Insert an editable chart immediately after a direct body paragraph.
    /// Validation and package assembly complete on a candidate before publication.
    pub fn add_chart_after(
        &mut self,
        after: usize,
        kind: ChartKind,
        width: Length,
        height: Length,
        data: &ChartData,
    ) -> Result<Paragraph<'_>> {
        let index = self.content_index_of_paragraph(after).ok_or_else(|| {
            Error::Other("chart insertion requires a direct body paragraph".to_owned())
        })? + 1;
        let mut candidate = self.clone_for_staging();
        candidate.add_chart(kind, width, height, data)?;
        let paragraph =
            candidate.document.body.content.pop().ok_or_else(|| {
                Error::Other("chart assembly did not create a paragraph".to_owned())
            })?;
        candidate.document.body.content.insert(index, paragraph);
        candidate.document.to_xml()?;
        self.commit_staged_mutation(candidate);
        let BodyContent::Paragraph(paragraph) = &mut self.document.body.content[index] else {
            unreachable!("chart assembly creates a paragraph");
        };
        Ok(Paragraph { inner: paragraph })
    }

    /// Add an inline image at its native size using 72 DPI when none is declared.
    ///
    /// Returns an error without changing the document when the image dimensions
    /// cannot be determined.
    pub fn add_picture_auto(
        &mut self,
        image_data: &[u8],
        image_filename: &str,
    ) -> Result<Paragraph<'_>> {
        let native_size = oxoffice_media::probe(image_data)
            .and_then(|info| info.native_size(72.0))
            .ok_or_else(|| Error::UnavailableImageDimensions {
                filename: image_filename.to_owned(),
            })?;

        self.try_add_picture(
            image_data,
            image_filename,
            Length::emu(native_size.width_emu),
            Length::emu(native_size.height_emu),
        )?;
        let Some(BodyContent::Paragraph(paragraph)) = self.document.body.content.last_mut() else {
            unreachable!("picture staging appends one paragraph")
        };
        Ok(Paragraph { inner: paragraph })
    }

    /// Add a full-page background image behind text.
    ///
    /// The image is placed at position (0,0) relative to the page with
    /// dimensions matching the page size from section properties.
    /// It is inserted at the beginning of the document body so it renders
    /// behind all other content.
    pub fn add_background_image(
        &mut self,
        image_data: &[u8],
        image_filename: &str,
    ) -> Paragraph<'_> {
        let mut candidate = self.clone_for_staging();

        // Get page dimensions from section properties (default US Letter)
        let sect = candidate
            .document
            .body
            .sect_pr
            .as_ref()
            .cloned()
            .unwrap_or_else(CT_SectPr::default_letter);
        let page_width_emu = sect
            .page_width
            .unwrap_or(oxoffice_docx_oxml::units::Twips(12240))
            .to_emu()
            .0;
        let page_height_emu = sect
            .page_height
            .unwrap_or(oxoffice_docx_oxml::units::Twips(15840))
            .to_emu()
            .0;

        let rel_id = candidate.embed_image_sized(
            image_data,
            image_filename,
            Some((page_width_emu, page_height_emu)),
        );
        let mut anchor = CT_Anchor::background(&rel_id, page_width_emu, page_height_emu);
        anchor.svg_embed_id = candidate.svg_alternate(&candidate.doc_part_name, &rel_id);
        // A full-page background is decoration: screen readers skip it and
        // Word's accessibility checker asks no alt text of it.
        anchor.decorative = true;
        anchor.doc_pr_id = candidate
            .identifiers
            .reserve_drawing_id()
            .expect("an in-memory document cannot exhaust every drawing identifier");
        let drawing = CT_Drawing::anchor(anchor);
        let run = CT_R {
            alt_drawings: Vec::new(),
            properties: None,
            content: vec![RunContent::Drawing(drawing)],
            extra_xml: Vec::new(),
            extra_xml_positions: Vec::new(),
        };

        let mut p = CT_P::new();
        p.runs.push(run);
        candidate.document.body.insert_paragraph(0, p);
        candidate.invalidate_layout();
        self.commit_staged_mutation(candidate);
        match &mut self.document.body.content[0] {
            BodyContent::Paragraph(p) => Paragraph { inner: p },
            _ => unreachable!(),
        }
    }

    /// Add an anchored (floating) image to the document.
    ///
    /// If `behind_text` is true, the image renders behind text content.
    /// The image is inserted at the beginning of the document body.
    pub fn add_anchored_image(
        &mut self,
        image_data: &[u8],
        image_filename: &str,
        width: Length,
        height: Length,
        behind_text: bool,
    ) -> Paragraph<'_> {
        let mut candidate = self.clone_for_staging();
        let rel_id = candidate.embed_image_sized(
            image_data,
            image_filename,
            Some((width.to_emu(), height.to_emu())),
        );

        let mut anchor = CT_Anchor::background(&rel_id, width.to_emu(), height.to_emu());
        anchor.svg_embed_id = candidate.svg_alternate(&candidate.doc_part_name, &rel_id);
        anchor.doc_pr_id = candidate
            .identifiers
            .reserve_drawing_id()
            .expect("an in-memory document cannot exhaust every drawing identifier");
        anchor.behind_doc = behind_text;

        let drawing = CT_Drawing::anchor(anchor);
        let run = CT_R {
            alt_drawings: Vec::new(),
            properties: None,
            content: vec![RunContent::Drawing(drawing)],
            extra_xml: Vec::new(),
            extra_xml_positions: Vec::new(),
        };

        let mut p = CT_P::new();
        p.runs.push(run);
        candidate.document.body.insert_paragraph(0, p);
        candidate.invalidate_layout();
        self.commit_staged_mutation(candidate);
        match &mut self.document.body.content[0] {
            BodyContent::Paragraph(p) => Paragraph { inner: p },
            _ => unreachable!(),
        }
    }

    /// Store image bytes as a new media part and declare its content type.
    ///
    /// Returns the relationship target to use when referencing it, e.g.
    /// `media/image3.png`. No relationship is created here: an image referenced
    /// from a header or footer must be related to *that* part, not the
    /// document, so the caller decides where it is attached.
    pub(super) fn store_image_part(&mut self, image_data: &[u8], filename: &str) -> String {
        let (part_name, format) = self
            .reserve_image_part(image_data, filename)
            .expect("an in-memory package cannot exhaust every media part suffix");
        self.install_reserved_image_part(&part_name, image_data, format)
    }

    pub(super) fn reserve_image_part(
        &mut self,
        image_data: &[u8],
        filename: &str,
    ) -> Result<(String, oxoffice_media::ImageFormat)> {
        let format = oxoffice_media::resolve(image_data, filename);
        let part_name =
            self.identifiers
                .reserve_part_name("/word/media", "image", format.extension())?;
        Ok((part_name, format))
    }

    pub(super) fn install_reserved_image_part(
        &mut self,
        part_name: &str,
        image_data: &[u8],
        format: oxoffice_media::ImageFormat,
    ) -> String {
        let extension = format.extension();

        self.package.set_part(part_name, image_data.to_vec());
        let content_type = format.content_type();
        // Journaled, so that an in-place edit puts the declarations back.
        match self.package.content_types.content_type_for(part_name) {
            Some(existing) if existing == content_type => {}
            Some(_) => self.add_override_journaled(part_name, content_type),
            None => self.add_content_type_default_journaled(extension, content_type),
        }
        if self.package.content_types.contains_override(part_name) {
            self.identifiers.register_content_type_override(part_name);
        }

        part_name
            .strip_prefix("/word/")
            .unwrap_or(part_name)
            .to_owned()
    }

    /// Embed an image into the OPC package and return the relationship ID.
    ///
    /// Public so callers can pre-embed an image and then pass the returned
    /// `rel_id` to [`crate::Cell::add_picture`] for inline cell images.
    pub fn embed_image(&mut self, image_data: &[u8], filename: &str) -> String {
        self.embed_image_sized(image_data, filename, None)
    }

    /// [`Document::embed_image`] for a picture shown at `display` EMU, which
    /// sizes the PNG fallback of an SVG.
    pub(crate) fn embed_image_sized(
        &mut self,
        image_data: &[u8],
        filename: &str,
        display: Option<(i64, i64)>,
    ) -> String {
        let mut candidate = self.clone_for_staging();
        let owner = candidate.doc_part_name.clone();
        let relationship_id = candidate
            .add_image_relationship_checked(&owner, image_data, filename, display)
            .expect("an in-memory package cannot exhaust every relationship identifier");
        candidate.invalidate_layout();
        self.commit_staged_mutation(candidate);
        relationship_id
    }
}

impl Document {
    /// Append an external hyperlink to the last paragraph (creating one if
    /// the document is empty): adds the External relationship and wraps the
    /// new run in a hyperlink span. A character XML 1.0 cannot carry is
    /// dropped from the text and the address.
    pub fn append_hyperlink(&mut self, text: &str, url: &str) {
        let mut candidate = self.clone_for_staging();
        candidate.invalidate_layout();
        let owner = candidate.doc_part_name.clone();
        let url = oxoffice_core::xml::strip_non_xml_characters(url);
        let rel_id = candidate
            .add_external_relationship_checked(&owner, rel_types::HYPERLINK, &url)
            .expect("an in-memory document can install a hyperlink relationship");

        if !matches!(
            candidate.document.body.content.last(),
            Some(BodyContent::Paragraph(_))
        ) {
            candidate
                .document
                .body
                .content
                .push(BodyContent::Paragraph(Box::default()));
        }
        let Some(BodyContent::Paragraph(p)) = candidate.document.body.content.last_mut() else {
            unreachable!();
        };
        crate::Paragraph { inner: p }.add_hyperlink(text, &rel_id);
        self.commit_staged_mutation(candidate);
    }

    /// Add an external hyperlink relationship and return its relationship ID.
    ///
    /// Use this with [`crate::Paragraph::add_hyperlink`] when the target
    /// paragraph is not the last body paragraph, such as a paragraph inside a
    /// table cell. A character XML 1.0 cannot carry is dropped from the
    /// address.
    pub fn add_hyperlink_relationship(&mut self, url: &str) -> String {
        let mut candidate = self.clone_for_staging();
        candidate.invalidate_layout();
        let owner = candidate.doc_part_name.clone();
        let url = oxoffice_core::xml::strip_non_xml_characters(url);
        let id = candidate
            .add_external_relationship_checked(&owner, rel_types::HYPERLINK, &url)
            .expect("an in-memory document can install a hyperlink relationship");
        self.commit_staged_mutation(candidate);
        id
    }

    /// Get a builder for the last paragraph in the body, if any. Lets
    /// callers interleave plain runs with `append_hyperlink` calls.
    pub fn last_paragraph_mut(&mut self) -> Option<Paragraph<'_>> {
        self.invalidate_layout();
        match self.document.body.content.last_mut() {
            Some(BodyContent::Paragraph(p)) => Some(Paragraph { inner: p }),
            _ => None,
        }
    }

    /// Fetch the raw bytes of an embedded image by its relationship ID.
    pub fn image_data(&self, rel_id: &str) -> Option<Vec<u8>> {
        let rels = self.package.get_part_rels(&self.doc_part_name)?;
        let rel = rels.items.iter().find(|relationship| {
            relationship.id == rel_id
                && relationship.rel_type == rel_types::IMAGE
                && relationship_is_internal(relationship)
        })?;
        let target = OpcPackage::resolve_rel_target(&self.doc_part_name, &rel.target);
        self.package.get_part(&target).map(|b| b.to_vec())
    }

    /// Replace an embedded body picture by its relationship ID.
    ///
    /// The relationship and every drawing that shows the picture, with its
    /// extent, alt text and position, stay as they are. Shared target parts use
    /// copy-on-write, and the target name and content type follow the new bytes.
    ///
    /// A picture that is an SVG (a PNG fallback in its blip and the SVG in
    /// its `svgBlip`) is replaced as a whole: given an SVG, both images are
    /// written again (the PNG at the size the picture is shown at); given
    /// another image, the `svgBlip` is dropped, with its relationship and
    /// part when nothing else shows them, so Office shows the new picture.
    pub fn replace_image(&mut self, rel_id: &str, image_data: &[u8]) -> Result<()> {
        let owner = self.doc_part_name.clone();
        // The SVG route stages the whole document and reads its text, so its
        // cost grows with the body; it is taken only when an SVG can be
        // involved: the new image is one, or the owner holds an SVG part
        // that a blip could carry. A raster replace in a document without
        // SVG stays a flat, in-place relationship edit. A document that does
        // hold an SVG keeps the staged route for every replace (a linear
        // cost, left because telling which blip carries it needs the text).
        if (oxoffice_media::ImageFormat::sniff(image_data)
            == Some(oxoffice_media::ImageFormat::Svg)
            || self.owner_holds_svg_image(&owner))
            && self.replace_svg_picture_image(&owner, rel_id, image_data)?
        {
            return Ok(());
        }
        self.replace_image_relationship(&owner, rel_id, image_data)
    }

    /// Whether an image relationship of `owner` names an SVG part: by its
    /// extension, or by its bytes when the extension says nothing. A compare
    /// per relationship, never a read of the body.
    fn owner_holds_svg_image(&self, owner: &str) -> bool {
        let Some(relationships) = self.package.get_part_rels(owner) else {
            return false;
        };
        relationships
            .items
            .iter()
            .filter(|rel| rel.rel_type == rel_types::IMAGE)
            .any(|rel| {
                let target = OpcPackage::resolve_rel_target(owner, &rel.target);
                match target.rsplit_once('.').and_then(|(_, extension)| {
                    oxoffice_media::ImageFormat::from_extension(extension)
                }) {
                    Some(format) => format == oxoffice_media::ImageFormat::Svg,
                    None => self.package.get_part(&target).is_some_and(|bytes| {
                        oxoffice_media::ImageFormat::sniff(bytes)
                            == Some(oxoffice_media::ImageFormat::Svg)
                    }),
                }
            })
    }

    /// [`Self::replace_image`] for a picture whose blip carries an SVG:
    /// `Ok(false)` when it does not.
    fn replace_svg_picture_image(
        &mut self,
        owner: &str,
        rel_id: &str,
        image_data: &[u8],
    ) -> Result<bool> {
        let mut candidate = self.clone_for_staging();
        candidate.flush_to_package()?;
        let xml = candidate.document.to_xml()?;
        let text = String::from_utf8_lossy(&xml).into_owned();
        let svg_relationships = svg_relationships_of_blip(&text, rel_id);
        let is_svg = oxoffice_media::ImageFormat::sniff(image_data)
            == Some(oxoffice_media::ImageFormat::Svg);
        if svg_relationships.is_empty() {
            if !is_svg || !text.contains(&format!("<a:blip r:embed=\"{rel_id}\"")) {
                return Ok(false);
            }
            // A raster picture takes an SVG: the pair Word writes, the PNG
            // fallback in place of the raster and the SVG beside it.
            let shown = super::render::svg_shown_size(Some(&xml), rel_id);
            let png = super::relationships::svg_fallback_png(image_data, "image.svg", shown)?;
            candidate.replace_image_relationship(owner, rel_id, &png)?;
            let (svg_part, format) = candidate.reserve_image_part(image_data, "image.svg")?;
            candidate.install_reserved_image_part(&svg_part, image_data, format);
            let svg = candidate.add_relative_internal_relationship_checked(
                owner,
                rel_types::IMAGE,
                &svg_part,
            )?;
            let updated = add_svg_blip(&text, rel_id, &svg);
            set_story_source_xml(&mut candidate, owner, updated.into_bytes())?;
            let reopened = candidate.prepare_and_reopen_staged()?;
            self.commit_staged_mutation(reopened);
            return Ok(true);
        }
        let mut updated = text;
        if is_svg {
            let shown = super::render::svg_shown_size(Some(&xml), rel_id);
            let png = super::relationships::svg_fallback_png(image_data, "image.svg", shown)?;
            candidate.replace_image_relationship(owner, rel_id, &png)?;
            for svg in &svg_relationships {
                candidate.replace_image_relationship(owner, svg, image_data)?;
            }
        } else {
            candidate.replace_image_relationship(owner, rel_id, image_data)?;
            for svg in &svg_relationships {
                updated = drop_svg_blip(&updated, svg);
            }
            for svg in &svg_relationships {
                if updated.contains(&format!("embed=\"{svg}\"")) {
                    continue;
                }
                let part = candidate
                    .package
                    .get_part_rels(owner)
                    .and_then(|rels| rels.get_by_id(svg))
                    .map(|rel| OpcPackage::resolve_rel_target(owner, &rel.target));
                candidate
                    .package
                    .remove_relationships_where(owner, |rel| rel.id == *svg);
                if let Some(part) = part
                    && candidate.internal_references_to(&part) == 0
                {
                    candidate.package.remove_part(&part);
                    candidate.package.remove_part_rels(&part);
                }
            }
        }
        set_story_source_xml(&mut candidate, owner, updated.into_bytes())?;
        let reopened = candidate.prepare_and_reopen_staged()?;
        self.commit_staged_mutation(reopened);
        Ok(true)
    }

    /// Resize every main-document picture that shows one image relationship.
    ///
    /// Each inline or anchored `pic:pic` drawing whose blip names `rel_id`
    /// gets the new `wp:extent` and `pic:spPr` `a:ext`, so pictures that share
    /// the relationship are all resized. Its `wp:effectExtent` scales with the
    /// extent on each axis, and anchor positions stay as they are. Returns the
    /// number of drawings resized.
    ///
    /// A VML `w:pict` picture that uses the relationship is not resized. The
    /// relationship of an SVG blip extension is not matched, so pass the
    /// relationship of its `a:blip` instead. A picture inside a group is not
    /// resized, so a relationship that only grouped pictures use is an error.
    pub fn set_picture_size(
        &mut self,
        rel_id: &str,
        width: Length,
        height: Length,
    ) -> Result<usize> {
        const MAX_POSITIVE_COORDINATE: i64 = 27_273_042_316_900;
        let (cx, cy) = (width.to_emu(), height.to_emu());
        if !(1..=MAX_POSITIVE_COORDINATE).contains(&cx)
            || !(1..=MAX_POSITIVE_COORDINATE).contains(&cy)
        {
            return Err(Error::Other(format!(
                "picture size {cx} x {cy} EMU must be positive and within the DrawingML coordinate range"
            )));
        }
        let owner = self.doc_part_name.clone();
        let is_image = self
            .package
            .get_part_rels(&owner)
            .and_then(|relationships| relationships.get_by_id(rel_id))
            .is_some_and(|relationship| relationship.rel_type == rel_types::IMAGE);
        if !is_image {
            return Err(Error::Other(format!(
                "relationship owner {owner} has no image relationship {rel_id}"
            )));
        }
        #[cfg(debug_assertions)]
        let before = self.clone_for_staging();
        let result = self.set_picture_size_in_blocks(rel_id, cx, cy);
        #[cfg(debug_assertions)]
        match &result {
            Ok(None) => assert!(
                self.clone_for_staging().to_bytes().ok()
                    == before.clone_for_staging().to_bytes().ok(),
                "a picture resize left to the staged route changed the document"
            ),
            _ => self.assert_in_place_matches_staged(before, &result, |staged| {
                staged.set_picture_size_staged(rel_id, cx, cy).map(Some)
            }),
        }
        match result? {
            Some(resized) => Ok(resized),
            None => self.set_picture_size_staged(rel_id, cx, cy),
        }
    }

    /// The staged route of [`Self::set_picture_size`]: the whole main part
    /// written, resized and read again. Its debug oracle, and the route of a
    /// relationship shown outside the body or in many blocks.
    pub(super) fn set_picture_size_staged(
        &mut self,
        rel_id: &str,
        cx: i64,
        cy: i64,
    ) -> Result<usize> {
        let owner = self.doc_part_name.clone();
        let mut candidate = self.clone_for_staging();
        candidate.flush_to_package()?;
        let (updated, resized) =
            resize_story_pictures(&candidate.document.to_xml()?, rel_id, cx, cy)?;
        if resized == 0 {
            return Err(Error::Other(format!(
                "no picture drawing shows image relationship {rel_id}"
            )));
        }
        set_story_source_xml(&mut candidate, &owner, updated)?;
        let reopened = candidate.prepare_and_reopen_staged()?;
        self.commit_staged_mutation(reopened);
        Ok(resized)
    }

    /// Resolve a hyperlink relationship ID to its external URL.
    pub fn hyperlink_url(&self, rel_id: &str) -> Option<String> {
        use oxoffice_opc::relationship::rel_types;
        let rels = self.package.get_part_rels(&self.doc_part_name)?;
        rels.items
            .iter()
            .find(|relationship| {
                relationship.id == rel_id
                    && relationship.rel_type == rel_types::HYPERLINK
                    && relationship.target_mode.as_deref() == Some("External")
            })
            .map(|r| r.target.clone())
    }
}

#[derive(Clone)]
struct WordChartReference {
    relationship_id: String,
    value_span: Range<usize>,
    owned: bool,
}

fn word_chart_references(xml: &[u8]) -> Result<Vec<WordChartReference>> {
    let mut reader = NsReader::from_reader(xml);
    let mut references = Vec::new();
    let mut parents: Vec<(Vec<u8>, Vec<u8>, bool)> = Vec::new();
    loop {
        let before = reader.buffer_position() as usize;
        let (namespace, event) = reader
            .read_resolved_event()
            .map_err(|e| Error::Other(e.to_string()))?;
        let namespace = match namespace {
            ResolveResult::Bound(Namespace(uri)) => quick_xml::escape::unescape(
                std::str::from_utf8(uri).map_err(|e| Error::Other(e.to_string()))?,
            )
            .map_err(|e| Error::Other(e.to_string()))?
            .as_bytes()
            .to_vec(),
            _ => Vec::new(),
        };
        let after = reader.buffer_position() as usize;
        let empty = matches!(event, Event::Empty(_));
        match event {
            Event::Start(element) | Event::Empty(element) => {
                let local = element.local_name().as_ref().to_vec();
                // Only the supported direct paragraph/run/drawing owner grants
                // authority. A qualified lookalike under any opaque ancestor does not.
                let owned = namespace == oxoffice_chart::C_NS.as_bytes()
                    && local == b"chart"
                    && parents.len() == 6
                    && parents[0].0 == W_NS.as_bytes()
                    && parents[0].1 == b"p"
                    && parents[1].0 == W_NS.as_bytes()
                    && parents[1].1 == b"r"
                    && parents[2].0 == W_NS.as_bytes()
                    && parents[2].1 == b"drawing"
                    && parents[3].0 == drawing_ns::WP.as_bytes()
                    && matches!(parents[3].1.as_slice(), b"inline" | b"anchor")
                    && parents[4].0 == oxoffice_chart::A_NS.as_bytes()
                    && parents[4].1 == b"graphic"
                    && parents[5].0 == oxoffice_chart::A_NS.as_bytes()
                    && parents[5].1 == b"graphicData"
                    && parents[5].2;
                let previous_references = references.len();
                let mut chart_data = false;
                for attribute in element.attributes() {
                    let attribute = attribute.map_err(|e| Error::Other(e.to_string()))?;
                    let value = attribute
                        .decoded_and_normalized_value(XmlVersion::Implicit1_0, element.decoder())
                        .map_err(|e| Error::Other(e.to_string()))?;
                    if attribute.key.as_ref() == b"uri" && value == oxoffice_chart::C_NS {
                        chart_data = true;
                    }
                    let (ns, name) = reader.resolver().resolve_attribute(attribute.key);
                    if matches!(ns, ResolveResult::Bound(Namespace(uri)) if
                        quick_xml::escape::unescape(std::str::from_utf8(uri)
                            .map_err(|e| Error::Other(e.to_string()))?)
                            .map_err(|e| Error::Other(e.to_string()))?.as_ref() == oxoffice_docx_oxml::namespace::R_NS)
                    {
                        let (start, end) =
                            story_attribute_value_span(&xml[before..after], attribute.key.as_ref())
                                .ok_or_else(|| {
                                    Error::Other("chart relationship source span is absent".into())
                                })?;
                        references.push(WordChartReference {
                            relationship_id: value.into_owned(),
                            value_span: before + start..before + end,
                            owned: owned && name.as_ref() == b"id",
                        });
                    }
                }
                if owned
                    && (references[previous_references..]
                        .iter()
                        .filter(|r| r.owned)
                        .count()
                        != 1
                        || references[previous_references..]
                            .iter()
                            .any(|r| r.owned && r.relationship_id.is_empty()))
                {
                    return Err(Error::Other(
                        "owned chart requires exactly one relationship id".into(),
                    ));
                }
                if !empty {
                    parents.push((namespace, local, chart_data));
                }
            }
            Event::End(_) => {
                parents.pop();
            }
            Event::Eof => return Ok(references),
            _ => {}
        }
    }
}

/// The `a:blip` elements of `xml`, as the byte range of each whole element.
fn blip_ranges(xml: &str) -> Vec<std::ops::Range<usize>> {
    let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
    for (start, _) in xml.match_indices("<a:blip") {
        if ranges.last().is_some_and(|last| start < last.end) {
            continue;
        }
        if let Ok(span) = oxoffice_core::xml_element::element_span(&xml[start..])
            && span.name == "a:blip"
        {
            let range = span.range();
            ranges.push(start + range.start..start + range.end);
        }
    }
    ranges
}

/// The relationships of the `svgBlip` extensions of the blips of `xml` whose
/// `r:embed` is `rel_id`.
fn svg_relationships_of_blip(xml: &str, rel_id: &str) -> Vec<String> {
    let needle = format!("embed=\"{rel_id}\"");
    let mut found = Vec::new();
    for range in blip_ranges(xml) {
        let blip = &xml[range];
        let Ok(span) = oxoffice_core::xml_element::element_span(blip) else {
            continue;
        };
        if !blip[span.start_tag.clone()].contains(&needle) {
            continue;
        }
        if let Some(at) = blip.find("svgBlip") {
            let tag = &blip[at..blip.len().min(at + blip[at..].find('>').unwrap_or(0))];
            if let Some(embed) = tag.find(":embed=\"") {
                let value = &tag[embed + 8..];
                if let Some(close) = value.find('"') {
                    found.push(value[..close].to_owned());
                }
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

/// `xml` with an `svgBlip` extension for relationship `svg` in each
/// `a:blip` that embeds `rel_id`.
fn add_svg_blip(xml: &str, rel_id: &str, svg: &str) -> String {
    use oxoffice_core::xml_element::{element_span, replace_content};
    let extension = format!(
        "<a:ext uri=\"{}\"><asvg:svgBlip xmlns:asvg=\"{}\" r:embed=\"{svg}\"/></a:ext>",
        oxoffice_drawing::fill::SVG_BLIP_URI,
        oxoffice_drawing::fill::SVG_BLIP_NS,
    );
    let open = format!("<a:blip r:embed=\"{rel_id}\"");
    let mut output = String::new();
    let mut last = 0;
    for range in blip_ranges(xml) {
        let blip = &xml[range.clone()];
        let Ok(span) = element_span(blip) else {
            continue;
        };
        if !blip.starts_with(&open) {
            continue;
        }
        let content = &blip[span.content.clone()];
        // An existing extension list takes the extension first; otherwise the
        // blip gets one.
        let new_content = match content.find("<a:extLst>") {
            Some(list) => {
                let at = list + "<a:extLst>".len();
                format!("{}{extension}{}", &content[..at], &content[at..])
            }
            None => format!("{content}<a:extLst>{extension}</a:extLst>"),
        };
        let Ok((changed, _)) = replace_content(blip, &new_content) else {
            continue;
        };
        output.push_str(&xml[last..range.start]);
        output.push_str(&changed);
        last = range.end;
    }
    output.push_str(&xml[last..]);
    output
}

/// `xml` without the `svgBlip` extension of relationship `svg`, and without
/// the extension list it leaves empty.
fn drop_svg_blip(xml: &str, svg: &str) -> String {
    use oxoffice_core::xml_element::element_span;
    let needle = format!("embed=\"{svg}\"");
    let mut output = xml.to_owned();
    while let Some(at) = output
        .match_indices("svgBlip")
        .map(|(at, _)| at)
        .find(|at| {
            output[*at..]
                .find('>')
                .is_some_and(|end| output[*at..*at + end].contains(&needle))
        })
    {
        let Some(ext_start) = output[..at].rfind("<a:ext ") else {
            break;
        };
        let Ok(ext) = element_span(&output[ext_start..]) else {
            break;
        };
        let range = ext.range();
        output.replace_range(ext_start + range.start..ext_start + range.end, "");
        // The list that held the extension, not the first one of the part
        // (Word writes one in `wp:docPr` before every picture).
        if let Some(list_start) = output[..ext_start].rfind("<a:extLst")
            && let Ok(list) = element_span(&output[list_start..])
            && list.name == "a:extLst"
            && output[list_start + list.content.start..list_start + list.content.end]
                .trim()
                .is_empty()
        {
            let range = list.range();
            output.replace_range(list_start + range.start..list_start + range.end, "");
        }
    }
    output
}
