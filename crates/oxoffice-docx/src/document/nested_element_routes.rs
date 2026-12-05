//! Raw XML of a paragraph, run, table or cell that is no direct body block,
//! read from its direct body block alone.
//!
//! A paragraph or table of a block content control (a table of contents as
//! Word and Google Docs write it), at any depth, reads from its direct body
//! control cut down to the controls that hold it and to the block itself,
//! at the cost of that block. A paragraph or run of a body table cell, the
//! table direct or in a control, reads from its table alone, as a cell of a
//! direct body table does ([`Document::direct_body_cell_xml`]). Each returns
//! the XML the whole-source read returns, up to the `w14` declaration, which
//! [`Document::close_direct_fragment`] decides from the root and the block
//! alone.

use super::*;

/// Where a paragraph or table of the body facade model sits: the direct body
/// slot of its block, and the content indexes of the block content controls
/// from that block down to it (empty for a direct block).
pub(super) type BodyBlockRoute = (usize, Vec<usize>);

/// The address of `value`, to find a model node by identity.
pub(super) fn address<T>(value: &T) -> *const u8 {
    (value as *const T).cast()
}

/// Push to `route` the content indexes from `control` down to the
/// paragraph or table at `target`; false, `route` unchanged, when the
/// control does not hold it.
fn control_route(control: &CT_Sdt, target: *const u8, route: &mut Vec<usize>) -> bool {
    for (index, child) in control.content.iter().enumerate() {
        let found = match child {
            SdtContent::Paragraph(paragraph) => address(paragraph) == target,
            SdtContent::Table(table) => address(table) == target,
            SdtContent::ContentControl(nested) => {
                route.push(index);
                if control_route(nested, target, route) {
                    return true;
                }
                route.pop();
                false
            }
            _ => false,
        };
        if found {
            route.push(index);
            return true;
        }
    }
    false
}

/// The route of the paragraph or table at `target` in `body`, or `None`
/// when no direct block or block content control holds it.
pub(super) fn body_block_route(body: &CT_Body, target: *const u8) -> Option<BodyBlockRoute> {
    body.content
        .iter()
        .enumerate()
        .find_map(|(slot, child)| match child {
            BodyContent::Paragraph(paragraph) if address(paragraph.as_ref()) == target => {
                Some((slot, Vec::new()))
            }
            BodyContent::Table(table) if address(table.as_ref()) == target => {
                Some((slot, Vec::new()))
            }
            BodyContent::ContentControl(control) => {
                let mut route = Vec::new();
                control_route(control, target, &mut route).then_some((slot, route))
            }
            _ => None,
        })
}

/// `control` cut down to the controls on `route` and the paragraph or table
/// at its end.
fn control_shell(control: &CT_Sdt, route: &[usize]) -> Option<CT_Sdt> {
    let (first, rest) = route.split_first()?;
    let child = match (control.content.get(*first)?, rest.is_empty()) {
        (SdtContent::Paragraph(paragraph), true) => SdtContent::Paragraph(paragraph.clone()),
        (SdtContent::Table(table), true) => SdtContent::Table(table.clone()),
        (SdtContent::ContentControl(nested), false) => {
            SdtContent::ContentControl(control_shell(nested, rest)?)
        }
        _ => return None,
    };
    Some(control.with_only_child(child))
}

/// The table item of span `full`, as [`Document::story_item_span`] gives a
/// table of a block control.
fn table_item(full: Range<usize>) -> StoryItemSpan {
    StoryItemSpan {
        kind: StoryItemKind::Table,
        scan: full.clone(),
        full,
        direct_owner_child: false,
        complex_field: false,
        complex_ancestors: Vec::new(),
        sdt_context: None,
    }
}

impl Document {
    /// A standalone main part of the direct body block on `route` alone, cut
    /// down to the controls on the route and the block at its end, and the
    /// span of that block, a paragraph or a table as `kind` says, in it.
    /// `None` when the route leads to no block of that kind.
    fn routed_block(
        &self,
        (slot, route): &BodyBlockRoute,
        kind: StoryItemKind,
    ) -> Result<Option<(Vec<u8>, Range<usize>)>> {
        let shell;
        let block = match (self.document.body.content.get(*slot), route.is_empty()) {
            (Some(block), true) => block,
            (Some(BodyContent::ContentControl(control)), false) => {
                let Some(cut) = control_shell(control, route) else {
                    return Ok(None);
                };
                shell = BodyContent::ContentControl(Box::new(cut));
                &shell
            }
            _ => return Ok(None),
        };
        let part = self.document.standalone_body_item_xml(block)?;
        let Some(body) = scan_story_owners(&part, StoryKind::Body)?
            .into_iter()
            .find(|owner| owner.kind == StoryKind::Body)
        else {
            return Ok(None);
        };
        let items = scan_story_items(&part, &body, None)?;
        let span = if route.is_empty() {
            match items.iter().find(|item| item.direct_owner_child) {
                Some(item) if item.kind == kind => item.full.clone(),
                _ => return Ok(None),
            }
        } else {
            // The controls on the route come first, outermost first, each
            // starting before the one it holds; the innermost holds the
            // block alone.
            let Some(control) = items
                .iter()
                .filter(|item| {
                    item.kind == StoryItemKind::ContentControl
                        && item.sdt_context == Some(StorySdtContext::Block)
                })
                .nth(route.len() - 1)
            else {
                return Ok(None);
            };
            let (paragraphs, tables) = scan_story_control_block_spans(&part, control)?;
            let blocks = if kind == StoryItemKind::Table {
                tables
            } else {
                paragraphs
            };
            match blocks.as_slice() {
                [span] => span.clone(),
                _ => return Ok(None),
            }
        };
        Ok(Some((part, span)))
    }

    /// The route of the body paragraph `paragraph_index` (the index of
    /// [`Self::paragraph`]) when a block content control holds it.
    fn control_paragraph_route(&self, paragraph_index: usize) -> Option<BodyBlockRoute> {
        let paragraph = self.paragraph(paragraph_index)?;
        body_block_route(&self.document.body, address(paragraph.inner))
            .filter(|(_, route)| !route.is_empty())
    }

    /// Namespace-complete XML for the body paragraph `paragraph_index` (the
    /// index of [`Self::paragraph`]) when it sits in a block content
    /// control, at any depth, read from its direct body control cut down to
    /// the controls that hold it and the paragraph: the XML of
    /// [`Self::paragraph_element_xml`] for it up to the `w14` declaration.
    /// `None` for a direct body paragraph or an index out of range.
    #[doc(hidden)]
    pub fn control_paragraph_xml(&self, paragraph_index: usize) -> Result<Option<Vec<u8>>> {
        let Some(route) = self.control_paragraph_route(paragraph_index) else {
            return Ok(None);
        };
        let Some((part, span)) = self.routed_block(&route, StoryItemKind::Paragraph)? else {
            return Ok(None);
        };
        let xml = self.close_direct_fragment(&part, span)?;
        CT_P::from_xml_fragment(&xml)?;
        Ok(Some(xml))
    }

    /// Namespace-complete XML for an accepted run of the body paragraph
    /// `paragraph_index` when it sits in a block content control, the bytes
    /// [`Self::run_element_xml`] returns for it, read as
    /// [`Self::control_paragraph_xml`] reads its paragraph.
    #[doc(hidden)]
    pub fn control_run_xml(
        &self,
        paragraph_index: usize,
        path: &oxoffice_docx_oxml::text::AcceptedRunPath,
    ) -> Result<Option<Vec<u8>>> {
        self.control_paragraph_xml(paragraph_index)?
            .map(|paragraph| accepted_run_xml(&paragraph, path))
            .transpose()
    }

    /// The route of the body table `table_index` (the index of
    /// [`Self::table`]), direct or in a block content control.
    fn body_table_route(&self, table_index: usize) -> Option<BodyBlockRoute> {
        let table = self.table(table_index)?;
        body_block_route(&self.document.body, address(table.inner))
    }

    /// Namespace-complete XML for the body table `table_index` (the index of
    /// [`Self::table`]) when it sits in a block content control, read from
    /// its direct body control cut down to the controls that hold it and the
    /// table: the XML of [`Self::table_element_xml`] for it up to the `w14`
    /// declaration. `None` for a direct body table or an index out of range.
    #[doc(hidden)]
    pub fn control_table_xml(&self, table_index: usize) -> Result<Option<Vec<u8>>> {
        let Some(route) = self
            .body_table_route(table_index)
            .filter(|(_, route)| !route.is_empty())
        else {
            return Ok(None);
        };
        let Some((part, span)) = self.routed_block(&route, StoryItemKind::Table)? else {
            return Ok(None);
        };
        Ok(Some(self.close_direct_fragment(&part, span)?))
    }

    /// The standalone part of the body table `table_index` and the owner of
    /// its cell `(row, cell)` (the coordinates of [`TableRef::cell`]) there.
    fn body_cell_owner(
        &self,
        table_index: usize,
        row: usize,
        cell: usize,
    ) -> Result<Option<(Vec<u8>, StoryOwnerSpan)>> {
        let Some(route) = self.body_table_route(table_index) else {
            return Ok(None);
        };
        let Some((part, span)) = self.routed_block(&route, StoryItemKind::Table)? else {
            return Ok(None);
        };
        let owner =
            physical_table_cell_owner(&part, StoryKind::Body, &table_item(span), row, cell)?;
        Ok(Some((part, owner)))
    }

    /// Namespace-complete XML for the cell `(row, cell)` of the body table
    /// `table_index` when that table sits in a block content control, read
    /// as [`Self::control_table_xml`] reads its table: the XML of
    /// [`Self::cell_element_xml`] up to the `w14` declaration. `None` for a
    /// cell of a direct body table, which [`Self::direct_body_cell_xml`]
    /// reads.
    #[doc(hidden)]
    pub fn control_cell_xml(
        &self,
        table_index: usize,
        row: usize,
        cell: usize,
    ) -> Result<Option<Vec<u8>>> {
        if self
            .body_table_route(table_index)
            .is_none_or(|(_, route)| route.is_empty())
        {
            return Ok(None);
        }
        let Some((part, owner)) = self.body_cell_owner(table_index, row, cell)? else {
            return Ok(None);
        };
        Ok(Some(self.close_direct_fragment(&part, owner.full)?))
    }

    /// Namespace-complete XML for paragraph `paragraph` of the cell
    /// `(row, cell)` of the body table `table_index` (the paragraph
    /// [`Self::cell_paragraph_story_location`] addresses), the table direct
    /// or in a block content control, read from that table alone: the XML of
    /// [`Self::paragraph_element_xml`] for it up to the `w14` declaration.
    #[doc(hidden)]
    pub fn cell_paragraph_xml(
        &self,
        table_index: usize,
        row: usize,
        cell: usize,
        paragraph: usize,
    ) -> Result<Option<Vec<u8>>> {
        let Some(count) = self.table(table_index).and_then(|table| {
            table
                .cell(row, cell)
                .map(|cell| cell.inner.paragraphs().len())
        }) else {
            return Ok(None);
        };
        let Some((part, owner)) = self.body_cell_owner(table_index, row, cell)? else {
            return Ok(None);
        };
        let story = StoryId {
            kind: owner.kind,
            part_name: self.doc_part_name.clone(),
            owner_index: owner.owner_index,
            fingerprint: owner.fingerprint,
        };
        // As the cell's story route counts them: in source order, those of
        // its controls among them.
        let mut paragraphs = story_range_paragraph_spans(&part, &[(story, owner)])?
            .into_iter()
            .next()
            .unwrap_or_default();
        paragraphs.sort_by_key(|(_, span)| span.start);
        if paragraphs.len() != count {
            return Ok(None);
        }
        let Some((_, span)) = paragraphs.into_iter().nth(paragraph) else {
            return Ok(None);
        };
        let xml = self.close_direct_fragment(&part, span)?;
        CT_P::from_xml_fragment(&xml)?;
        Ok(Some(xml))
    }

    /// Namespace-complete XML for an accepted run of a body cell paragraph,
    /// the bytes [`Self::run_element_xml`] returns for it, read as
    /// [`Self::cell_paragraph_xml`] reads its paragraph.
    #[doc(hidden)]
    pub fn cell_run_xml(
        &self,
        (table_index, row, cell, paragraph): (usize, usize, usize, usize),
        path: &oxoffice_docx_oxml::text::AcceptedRunPath,
    ) -> Result<Option<Vec<u8>>> {
        self.cell_paragraph_xml(table_index, row, cell, paragraph)?
            .map(|xml| accepted_run_xml(&xml, path))
            .transpose()
    }
}

/// The accepted run at `path` of the namespace-complete paragraph
/// `paragraph`, closed as [`Document::run_element_xml`] closes it.
pub(super) fn accepted_run_xml(
    paragraph: &[u8],
    path: &oxoffice_docx_oxml::text::AcceptedRunPath,
) -> Result<Vec<u8>> {
    let paragraph = CT_P::from_xml_fragment(paragraph)?;
    let run = paragraph
        .accepted_run(path)
        .ok_or_else(|| Error::Other("element XML run owner is absent".into()))?;
    let mut bytes = Vec::new();
    run.to_xml(&mut Writer::new(&mut bytes))?;
    let scope = BTreeMap::from([
        ("w".to_owned(), WORD_NAMESPACE.to_owned()),
        (
            "r".to_owned(),
            oxoffice_docx_oxml::namespace::R_NS.to_owned(),
        ),
    ]);
    close_content_fragment_namespaces(&bytes, &scope)
}
