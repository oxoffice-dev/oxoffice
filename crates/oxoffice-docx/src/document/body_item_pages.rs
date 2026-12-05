//! The pages a paragraph or table of the body story takes: a direct body
//! block, or one of a block content control at any depth (a table of
//! contents as Word and Google Docs write it).

use super::nested_element_routes::{address, body_block_route};
use super::*;
use oxoffice_docx_layout::{WordBodyLayoutFragment, WordLayoutResult};

/// Where a paragraph or table of the body story lies on the pages.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockPages {
    /// The direct body item that holds it: the block itself, or the block
    /// content control around it.
    pub body_index: usize,
    /// One per page it takes, each with its physical and displayed page and
    /// its extent in points, in page order. Empty for a block that takes no
    /// room: a paragraph an accepted deletion joins to the next, in the body
    /// or in a block content control.
    pub fragments: Vec<WordBodyLayoutFragment>,
}

/// Push the model paths (after the body index) of the paragraphs and tables
/// of `control`, at any depth, whose accepted text `matches`; a table reads
/// as its cells.
fn matching_control_blocks(
    control: &CT_Sdt,
    path: &mut Vec<usize>,
    matches: &dyn Fn(&str) -> bool,
    found: &mut Vec<Vec<usize>>,
) {
    for (index, content) in control.content.iter().enumerate() {
        path.push(index);
        match content {
            SdtContent::Paragraph(paragraph) if matches(&paragraph.accepted_text()) => {
                found.push(path.clone());
            }
            SdtContent::Table(table)
                if table
                    .rows
                    .iter()
                    .flat_map(|row| &row.cells)
                    .any(|cell| matches(&cell.accepted_text())) =>
            {
                found.push(path.clone());
            }
            SdtContent::ContentControl(nested) => {
                matching_control_blocks(nested, path, matches, found);
            }
            _ => {}
        }
        path.pop();
    }
}

impl Document {
    /// The fragments `layout` gives the paragraphs and tables of the block
    /// content control at body index `body_index`, at any depth, whose
    /// accepted text `matches` (a table by its cells). Empty when the item is
    /// no block control or nothing in it matches alone.
    pub(super) fn matching_control_fragments(
        &self,
        layout: &WordLayoutResult,
        body_index: usize,
        matches: &dyn Fn(&str) -> bool,
    ) -> Vec<WordBodyLayoutFragment> {
        let Some(BodyContent::ContentControl(control)) = self.document.body.content.get(body_index)
        else {
            return Vec::new();
        };
        let mut found = Vec::new();
        matching_control_blocks(control, &mut vec![body_index], matches, &mut found);
        found
            .iter()
            .filter_map(|path| layout.item_layout_fragments(&self.document.body, path))
            .flatten()
            .collect()
    }

    /// The pages `layout` gives the body paragraph or table at `target`.
    pub(super) fn block_pages(
        &self,
        layout: &WordLayoutResult,
        target: *const u8,
    ) -> Option<BlockPages> {
        let (body_index, route) = body_block_route(&self.document.body, target)?;
        let path = std::iter::once(body_index).chain(route).collect::<Vec<_>>();
        let fragments = layout.item_layout_fragments(&self.document.body, &path)?;
        Some(BlockPages {
            body_index,
            fragments,
        })
    }

    /// Where the body paragraph `paragraph_index` (the index of
    /// [`Self::paragraph`]) lies in `layout`, a layout of this document as
    /// it is now, such as [`Self::layout`] gives.
    ///
    /// A direct body paragraph has the fragments of its body item
    /// ([`WordLayoutResult::body_layout_fragments`]); a paragraph of a block
    /// content control, at any depth, has its own, inside those of the
    /// control. Returns `None` past the paragraphs and for a paragraph of a
    /// table cell, which this does not place.
    pub fn paragraph_pages(
        &self,
        layout: &WordLayoutResult,
        paragraph_index: usize,
    ) -> Option<BlockPages> {
        let paragraph = self.paragraph(paragraph_index)?;
        self.block_pages(layout, address(paragraph.inner))
    }

    /// Where the body table `table_index` (the index of [`Self::table`])
    /// lies in `layout`, as [`Self::paragraph_pages`] places a paragraph: a
    /// direct body table or one of a block content control. Returns `None`
    /// past the tables and for a table nested in a cell.
    pub fn table_pages(&self, layout: &WordLayoutResult, table_index: usize) -> Option<BlockPages> {
        let table = self.table(table_index)?;
        self.block_pages(layout, address(table.inner))
    }

    /// The model path of the body table `table_index` (the index of
    /// [`Self::table`]): its body index, then the content index in each block
    /// content control down to it, the path
    /// [`WordLayoutResult::item_layout_fragments`] takes and `docx layout
    /// --body-index N --path I,J` names. Returns `None` past the tables and
    /// for a table that a control around a cell holds.
    pub fn table_path(&self, table_index: usize) -> Option<Vec<usize>> {
        let table = self.table(table_index)?;
        let (body_index, route) = body_block_route(&self.document.body, address(table.inner))?;
        Some(std::iter::once(body_index).chain(route).collect())
    }
}
