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
    /// content control occupies every page its fragments touch. For a text,
    /// a block control (a table of contents) gives the pages of the
    /// paragraphs and tables inside it that hold the text
    /// ([`Self::paragraph_pages`]), not every page it spans; for a body
    /// index, every page of the control.
    ///
    /// A table gives, for a text, the pages its matching cell paragraphs
    /// start on; for a body index, every page of the table. Only the body
    /// is searched, not headers, footers, text boxes or notes.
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
        let kinds = self
            .body_lines()
            .into_iter()
            .map(|line| (line.body_index, line.kind))
            .collect::<std::collections::HashMap<_, _>>();
        let mut pages = Vec::new();
        for &index in &body_indexes {
            // A table is split by rows over the pages: for a text, the page
            // each matching cell paragraph starts on, not every page of the
            // table. A paragraph that starts on one page and runs on to the
            // next gives its first page.
            if let PageTarget::Text { text, ignore_case } = target
                && kinds.get(&index) == Some(&BodyLineKind::Table)
                && layout.navigation_failure().is_none()
            {
                let needle = if ignore_case {
                    text.to_lowercase()
                } else {
                    text.to_owned()
                };
                let cells = layout
                    .paragraph_navigation()
                    .filter(|(_, path, _, paragraph, _, _, _)| {
                        path.story == oxoffice_docx_layout::WordStory::Document
                            && path.children.first() == Some(&index)
                            && if ignore_case {
                                paragraph.to_lowercase().contains(&needle)
                            } else {
                                paragraph.contains(&needle)
                            }
                    })
                    .filter_map(|(_, _, _, _, _, _, page)| page)
                    .collect::<Vec<_>>();
                if !cells.is_empty() {
                    pages.extend(cells);
                    continue;
                }
            }
            // A block control spans pages: for a text, the pages of the
            // blocks inside it that hold the text alone, when some do.
            if let PageTarget::Text { text, ignore_case } = target
                && kinds.get(&index) == Some(&BodyLineKind::ContentControl)
            {
                let needle = if ignore_case {
                    text.to_lowercase()
                } else {
                    text.to_owned()
                };
                let matches = |block: &str| {
                    if ignore_case {
                        block.to_lowercase().contains(&needle)
                    } else {
                        block.contains(&needle)
                    }
                };
                let inside = self.matching_control_fragments(layout, index, &matches);
                if !inside.is_empty() {
                    pages.extend(inside.iter().map(|fragment| fragment.physical_page));
                    continue;
                }
            }
            if let Some(fragments) = layout.body_layout_fragments(index) {
                pages.extend(fragments.iter().map(|fragment| fragment.physical_page));
            }
        }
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
