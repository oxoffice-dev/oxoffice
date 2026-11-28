//! What a render is made of: the rule that cuts a printed range into pages,
//! the style overlays, the row fitters, the sources of items and the page
//! decorators. The later pieces register theirs here, one line each, and edit
//! no other file of the layout:
//!
//! | piece | registers |
//! | --- | --- |
//! | 3 text | `TextFitter` (wrap, rotation, rich text) and `TextSource` |
//! | 4 pages | its break rule in place of `SimpleBreaks`, a gridlines source first, decorators for the header, footer and headings |
//! | 5 drawings | a source after the text |
//! | 6 formats | the overlays `TableStyles` and `CondFormats`, `CondSource` (data bars, icon sets) after the fills |
//!
//! The order of `sources` is the order of ink: gridlines, fills, conditional
//! fills, borders, text, drawings.

use crate::drawings::DrawingSource;
use crate::fit::TextFitter;
use crate::headers::HeaderFooterDecorator;
use crate::ink::{BorderSource, FillSource};
use crate::items::{ItemSource, RowFitter, StyleOverlay};
use crate::pages::PageBreaks;
use crate::paginate::{BreakRule, PageDecorator};
use crate::printgrid::{GridlineSource, HeadingsDecorator};
use crate::text::TextSource;

/// The parts of a render, as a layout is asked to use them.
pub struct Pipeline {
    pub rule: Box<dyn BreakRule>,
    pub overlays: Vec<Box<dyn StyleOverlay>>,
    pub fitters: Vec<Box<dyn RowFitter>>,
    pub sources: Vec<Box<dyn ItemSource>>,
    pub decorators: Vec<Box<dyn PageDecorator>>,
}

impl Pipeline {
    /// What a render of the workbook is made of today.
    pub fn standard() -> Self {
        let (tables, formats, marks) = crate::cond::conditional_formats();
        Pipeline {
            rule: Box::new(PageBreaks),
            overlays: vec![Box::new(tables), Box::new(formats)],
            fitters: vec![Box::new(TextFitter)],
            sources: vec![
                // Piece 4: the gridlines go under everything.
                Box::new(GridlineSource),
                Box::new(FillSource),
                Box::new(marks),
                Box::new(BorderSource),
                Box::new(TextSource::new()),
                // Piece 5: pictures and charts go over the text.
                Box::new(DrawingSource::default()),
            ],
            decorators: vec![
                // Piece 4: headings, then the header and footer over them.
                Box::new(HeadingsDecorator),
                Box::new(HeaderFooterDecorator),
            ],
        }
    }
}
