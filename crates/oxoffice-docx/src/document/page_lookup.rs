//! Which pages hold a paragraph or a text, which pages differ from another
//! version, and a contact sheet: the reading side of a long document.

use super::*;
use oxoffice_docx_layout::WordLayoutResult;
use oxoffice_pdf::{ContactSheet, ContactSheetOptions, PageChanges};

/// What [`Document::pages_holding`] looks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageTarget<'a> {
    /// One direct body item, by body index.
    BodyIndex(usize),
    /// Every body item whose accepted text contains a literal text (a table
    /// by all its cells).
    Text { text: &'a str, ignore_case: bool },
}

/// The pages [`Document::pages_holding`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PagesHolding {
    /// The body indexes that hold the target: the one asked for, or every
    /// match of the text.
    pub body_indexes: Vec<usize>,
    /// The one-based physical pages those body indexes occupy, ascending,
    /// each once.
    pub pages: Vec<usize>,
}

impl Document {
    /// The pages that hold a paragraph or a text, read from the fragments of
    /// `layout` (a layout of this document: the one a render draws, so the
    /// pages are the ones rendered).
    ///
    /// This is the one lookup behind `render --around`, which any other page
    /// lookup of a body index should use too. A paragraph, a table or a block
    /// content control occupies every page its fragments touch; a block
    /// control is as long as its content, so its pages are every page it
    /// spans, which is more than the pages of one paragraph inside it.
    ///
    /// A body index past the end of the body is refused; a text found
    /// nowhere gives no body index and no page. An item that takes no room
    /// (preserved XML) has no page.
    pub fn pages_holding(
        &self,
        layout: &WordLayoutResult,
        target: PageTarget<'_>,
    ) -> Result<PagesHolding> {
        let body_indexes = match target {
            PageTarget::BodyIndex(index) => {
                let count = self.document.body.content.len();
                if index >= count {
                    return Err(Error::Other(format!(
                        "body index {index} is past the body, which has {count} items"
                    )));
                }
                vec![index]
            }
            PageTarget::Text { text, ignore_case } => {
                self.select_text(&TextSelect {
                    grep: Some(text),
                    ignore_case,
                    ..TextSelect::default()
                })?
                .matches
            }
        };
        let mut pages = body_indexes
            .iter()
            .filter_map(|&index| layout.body_layout_fragments(index))
            .flatten()
            .map(|fragment| fragment.physical_page)
            .collect::<Vec<_>>();
        pages.sort_unstable();
        pages.dedup();
        Ok(PagesHolding {
            body_indexes,
            pages,
        })
    }

    /// The pages of this document that are not drawn as the same page of
    /// `other`, an earlier version of it: the check after an edit. The
    /// pages are those of the deterministic layouts (bundled fonts, as
    /// [`Self::page_count`]) of both, compared by what they draw, so a text
    /// and a formatting change alike show. See [`PageChanges`].
    pub fn changed_pages(&self, other: &Document) -> Result<PageChanges> {
        let new = self.layout_deterministic()?;
        let old = other.layout_deterministic()?;
        Ok(oxoffice_pdf::changed_pages(&old.layout, &new.layout))
    }

    /// One PNG of the selected zero-based pages (all by default) as numbered
    /// thumbnails, from the deterministic layout. See [`ContactSheetOptions`].
    pub fn contact_sheet(
        &self,
        pages: Option<&[usize]>,
        options: ContactSheetOptions,
    ) -> Result<ContactSheet> {
        let layout = self.layout_deterministic()?;
        let all;
        let pages = match pages {
            Some(pages) => pages,
            None => {
                all = (0..layout.layout.pages.len()).collect::<Vec<_>>();
                &all
            }
        };
        oxoffice_pdf::render_contact_sheet(&layout.layout, pages, options)
            .map_err(|error| Error::Other(error.to_string()))
    }
}
