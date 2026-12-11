//! Comments printed in a margin ([`CommentsDisplay::Margin`]): the balloons
//! of the comments, laid out as paragraphs of the document itself, and the
//! pass that draws them beside each page.
//!
//! See `specs/2026-12-11-docx-render-comments-margin.md`.

use std::collections::HashMap;

use oxoffice_core::units::Twips;
use oxoffice_docx_layout::comment_margin::{
    BALLOON_TEXT_WIDTH, Balloon, CommentAnchor, locate_comment_anchors, page_text_right_edges,
};
use oxoffice_docx_layout::{LayoutInput, WordLayoutResult};
use oxoffice_docx_oxml::document::{BodyContent, CT_SectPr};
use oxoffice_docx_oxml::properties::CT_RPr;
use oxoffice_docx_oxml::text::{CT_P, CT_R};
use oxoffice_layout::{Color, FontId, GroupElement, LayoutResult, PositionedElement, Transform};

use super::render_options::{COMMENTS_MARGIN_EXCLUDES_FORMS, CommentsDisplay, RenderOptions};
use crate::{CommentRef, Document, Error, Result};

/// Word's label face: Word for Mac prints `Commented [...]:` in bold Times
/// New Roman.
const LABEL_FONT: &str = "Times New Roman";
/// The page the balloons are laid out on is this tall, in points.
const BALLOON_PAGE_HEIGHT: f64 = 1584.0;

/// An RGB colour, each channel from 0 to 1.
type Rgb = (f64, f64, f64);

/// Reviewer colours, outline then fill, in the order authors first appear.
/// Word picks one per author and session; these are colours it uses.
const AUTHOR_COLORS: [(Rgb, Rgb); 8] = [
    ((0.0, 0.471, 0.831), (0.835, 0.929, 1.0)),
    ((0.361, 0.18, 0.569), (0.918, 0.875, 0.957)),
    ((0.8, 0.208, 0.584), (0.969, 0.867, 0.929)),
    ((0.012, 0.514, 0.529), (0.839, 0.992, 0.996)),
    ((0.812, 0.059, 0.122), (0.988, 0.847, 0.859)),
    ((0.286, 0.51, 0.02), (0.871, 0.961, 0.835)),
    ((0.694, 0.274, 0.761), (0.949, 0.875, 0.957)),
    ((0.792, 0.314, 0.063), (0.988, 0.894, 0.835)),
];
/// A comment without an author.
const NO_AUTHOR_COLORS: (Rgb, Rgb) = ((0.376, 0.369, 0.361), (0.918, 0.918, 0.918));

fn color((r, g, b): Rgb) -> Color {
    Color { r, g, b, a: 1.0 }
}

/// One comment that gets a balloon.
struct BalloonComment<'a> {
    anchor: CommentAnchor,
    comment: CommentRef<'a>,
    label: String,
}

impl Document {
    /// `layout` with the comments printed in a margin when `options` ask for
    /// it and a comment of the main body is drawn; `None` otherwise.
    ///
    /// `input` is what `layout` laid out, and `lay_out` lays out another
    /// input with the same fonts.
    pub(super) fn comment_margin_layout(
        &self,
        layout: &WordLayoutResult,
        input: &LayoutInput,
        options: RenderOptions,
        lay_out: &mut dyn FnMut(&LayoutInput) -> Result<WordLayoutResult>,
    ) -> Result<Option<WordLayoutResult>> {
        if options.comments != CommentsDisplay::Margin {
            return Ok(None);
        }
        if options.fillable_forms {
            return Err(Error::Other(COMMENTS_MARGIN_EXCLUDES_FORMS.to_owned()));
        }
        let marks = oxoffice_docx_layout::engine::main_body_comment_marks(input, layout)?;
        let anchors = locate_comment_anchors(&layout.layout, &marks);
        let comments = self.comments();
        let by_id: HashMap<i32, &CommentRef<'_>> = comments
            .iter()
            .map(|comment| (comment.id(), comment))
            .collect();
        let shown = balloon_comments(&anchors, &by_id);
        if shown.is_empty() {
            return Ok(None);
        }

        let mut balloon_input = input.clone();
        let mut ranges = Vec::with_capacity(shown.len());
        let mut body = Vec::new();
        for item in &shown {
            let start = body.len();
            body.extend(
                balloon_paragraphs(item.comment.model().paragraphs.clone(), &item.label)
                    .into_iter()
                    .map(|paragraph| BodyContent::Paragraph(Box::new(paragraph))),
            );
            ranges.push(start..body.len());
        }
        balloon_input.document.body.content = body;
        balloon_input.document.body.sect_pr = Some(balloon_section());
        let balloon_layout = lay_out(&balloon_input)?;

        let mut fonts = FontMerge::new(&layout.layout);
        let mut colors: Vec<Option<&str>> = Vec::new();
        let mut balloons = Vec::with_capacity(shown.len());
        for (item, range) in shown.iter().zip(ranges) {
            let (mut content, content_height) = balloon_content(&balloon_layout, range);
            fonts.remap(&balloon_layout.layout, &mut content);
            let author = item.comment.author().filter(|author| !author.is_empty());
            let (stroke, fill) = match author {
                None => NO_AUTHOR_COLORS,
                Some(_) => {
                    let index = colors
                        .iter()
                        .position(|seen| *seen == author)
                        .unwrap_or_else(|| {
                            colors.push(author);
                            colors.len() - 1
                        });
                    AUTHOR_COLORS[index % AUTHOR_COLORS.len()]
                }
            };
            balloons.push(Balloon {
                anchor: item.anchor.clone(),
                stroke: color(stroke),
                fill: color(fill),
                content,
                content_height,
            });
        }
        let text_right = page_text_right_edges(input, layout);
        let mut result = layout.with_comment_margin(&text_right, &balloons);
        result.layout.fonts.extend(fonts.added);
        Ok(Some(result))
    }
}

/// The comments that get a balloon, in the order of their references, with
/// Word's label: `Commented [<initials><n>]: ` for the `n`-th top-level
/// comment, `[<initials><n>R<k>]` for the reply in place `k` of the thread
/// of comment `n` (the parent is in place 1).
fn balloon_comments<'a>(
    anchors: &[CommentAnchor],
    by_id: &HashMap<i32, &CommentRef<'a>>,
) -> Vec<BalloonComment<'a>> {
    let anchored = |id: i32| anchors.iter().any(|anchor| anchor.id == id);
    let mut numbers: HashMap<i32, usize> = HashMap::new();
    let mut replies: HashMap<i32, usize> = HashMap::new();
    let mut shown = Vec::new();
    for anchor in anchors {
        let Some(comment) = by_id.get(&anchor.id) else {
            continue;
        };
        let initials = comment.initials().unwrap_or_default();
        let parent = comment
            .parent_id()
            .filter(|parent| *parent != anchor.id && anchored(*parent));
        let label =
            match parent.and_then(|parent| numbers.get(&parent).copied().map(|n| (parent, n))) {
                Some((parent, number)) => {
                    let place = replies.entry(parent).or_insert(1);
                    *place += 1;
                    format!("Commented [{initials}{number}R{place}]: ")
                }
                None => {
                    let number = numbers.len() + 1;
                    numbers.insert(anchor.id, number);
                    format!("Commented [{initials}{number}]: ")
                }
            };
        shown.push(BalloonComment {
            anchor: anchor.clone(),
            comment: **comment,
            label,
        });
    }
    shown
}

/// The paragraphs of one balloon: the comment's paragraphs with no space
/// before or after them (Word's balloons have none), the label in bold where
/// the comment marks it (`w:annotationRef`), else at the start of a
/// paragraph of its own.
fn balloon_paragraphs(mut paragraphs: Vec<CT_P>, label: &str) -> Vec<CT_P> {
    let mut label_run = CT_R::new(label);
    label_run.properties = Some(CT_RPr {
        bold: Some(true),
        font_ascii: Some(LABEL_FONT.to_owned()),
        font_hansi: Some(LABEL_FONT.to_owned()),
        font_cs: Some(LABEL_FONT.to_owned()),
        ..CT_RPr::default()
    });
    let reference = paragraphs.iter().enumerate().find_map(|(paragraph, p)| {
        p.runs
            .iter()
            .position(|run| {
                run.extra_xml
                    .iter()
                    .any(|xml| xml.windows(13).any(|window| window == b"annotationRef"))
            })
            .map(|run| (paragraph, run))
    });
    match reference {
        Some((paragraph, run)) => {
            // Word prints the label at the size of the comment's text.
            let size = paragraphs[paragraph].runs[run + 1..]
                .iter()
                .find_map(|next| {
                    next.properties
                        .as_ref()
                        .and_then(|p| p.sz.zip(p.sz_cs).or(p.sz.map(|sz| (sz, sz))))
                });
            if let (Some((sz, sz_cs)), Some(properties)) = (size, label_run.properties.as_mut()) {
                properties.sz = Some(sz);
                properties.sz_cs = Some(sz_cs);
            }
            paragraphs[paragraph].runs[run] = label_run;
        }
        None => {
            let mut first = CT_P::new();
            first.properties = paragraphs.first().and_then(|p| p.properties.clone());
            first.runs.push(label_run);
            paragraphs.insert(0, first);
        }
    }
    if paragraphs.is_empty() {
        paragraphs.push(CT_P::new());
    }
    for paragraph in &mut paragraphs {
        let properties = paragraph.properties.get_or_insert_with(Default::default);
        properties.space_before = Some(Twips(0));
        properties.space_after = Some(Twips(0));
    }
    paragraphs
}

/// A page as wide as a balloon's text and tall enough for many balloons,
/// with no margin, header or footer.
fn balloon_section() -> CT_SectPr {
    let twips = |points: f64| Some(Twips((points * 20.0).round() as i32));
    CT_SectPr {
        page_width: twips(BALLOON_TEXT_WIDTH),
        page_height: twips(BALLOON_PAGE_HEIGHT),
        margin_top: twips(0.0),
        margin_right: twips(0.0),
        margin_bottom: twips(0.0),
        margin_left: twips(0.0),
        header_distance: twips(0.0),
        footer_distance: twips(0.0),
        ..CT_SectPr::default_letter()
    }
}

/// The elements of the body items `range` of the balloon layout, moved so
/// that the first starts at `(0, 0)` and the next ones follow it, and their
/// height.
fn balloon_content(
    layout: &WordLayoutResult,
    range: std::ops::Range<usize>,
) -> (Vec<PositionedElement>, f64) {
    let mut content = Vec::new();
    let mut height = 0.0;
    for body_index in range {
        let Some(fragments) = layout.body_layout_fragments(body_index) else {
            continue;
        };
        for fragment in fragments {
            let Some(page) = layout.layout.pages.get(fragment.physical_page - 1) else {
                continue;
            };
            let bottom = fragment.y + fragment.height;
            let children: Vec<PositionedElement> = page
                .elements
                .iter()
                .filter(|element| element_y(element).is_some_and(|y| fragment.y <= y && y < bottom))
                .cloned()
                .collect();
            content.push(PositionedElement::Group(GroupElement {
                transform: Transform {
                    e: -fragment.x,
                    f: height - fragment.y,
                    ..Transform::IDENTITY
                },
                clip: None,
                opacity: 1.0,
                effects: Vec::new(),
                children,
            }));
            height += fragment.height;
        }
    }
    (content, height)
}

/// The height an element is drawn at, to find the body item it belongs to.
fn element_y(element: &PositionedElement) -> Option<f64> {
    match element {
        PositionedElement::Text(run) => Some(run.origin.y),
        PositionedElement::MultilingualText(run) => Some(run.origin.y),
        PositionedElement::Line { start, end, .. } => Some((start.y + end.y) / 2.0),
        PositionedElement::FilledRect { rect, .. }
        | PositionedElement::Image { rect, .. }
        | PositionedElement::LinkAnnotation { rect, .. } => Some(rect.y + rect.height / 2.0),
        PositionedElement::Path(path) => path
            .path
            .bounds()
            .map(|bounds| bounds.y + bounds.height / 2.0),
        PositionedElement::Group(group) => group.children.iter().find_map(element_y).map(|y| {
            group
                .transform
                .apply(oxoffice_layout::Point { x: 0.0, y })
                .y
        }),
        PositionedElement::MarkedContent { children, .. } => children.iter().find_map(element_y),
        PositionedElement::FormField(field) => field.children.iter().find_map(element_y),
        PositionedElement::Destination { point, .. } => Some(point.y),
        _ => None,
    }
}

/// Moves the fonts of the balloon layout into the main layout's font table.
struct FontMerge {
    next_id: u32,
    existing: Vec<oxoffice_layout::FontData>,
    added: Vec<oxoffice_layout::FontData>,
    map: HashMap<FontId, FontId>,
}

impl FontMerge {
    fn new(layout: &LayoutResult) -> Self {
        Self {
            next_id: layout
                .fonts
                .iter()
                .map(|font| font.id.0 + 1)
                .max()
                .unwrap_or(0),
            existing: layout.fonts.clone(),
            added: Vec::new(),
            map: HashMap::new(),
        }
    }

    fn id_for(&mut self, source: &LayoutResult, id: FontId) -> FontId {
        if let Some(mapped) = self.map.get(&id) {
            return *mapped;
        }
        let Some(font) = source.fonts.iter().find(|font| font.id == id) else {
            return id;
        };
        let same = |other: &&oxoffice_layout::FontData| {
            other.face_index == font.face_index
                && other.bold == font.bold
                && other.italic == font.italic
                && other.synthetic_bold == font.synthetic_bold
                && other.synthetic_italic == font.synthetic_italic
                && other.variations == font.variations
                && (std::sync::Arc::ptr_eq(&other.data, &font.data) || other.data == font.data)
        };
        let mapped = match self.existing.iter().chain(&self.added).find(same) {
            Some(found) => found.id,
            None => {
                let mut added = font.clone();
                added.id = FontId(self.next_id);
                self.next_id += 1;
                self.added.push(added);
                FontId(self.next_id - 1)
            }
        };
        self.map.insert(id, mapped);
        mapped
    }

    fn remap(&mut self, source: &LayoutResult, elements: &mut [PositionedElement]) {
        for element in elements {
            match element {
                PositionedElement::Text(run) => run.font_id = self.id_for(source, run.font_id),
                PositionedElement::MultilingualText(run) => {
                    run.font_id = self.id_for(source, run.font_id);
                }
                PositionedElement::Group(group) => self.remap(source, &mut group.children),
                PositionedElement::MarkedContent { children, .. } => self.remap(source, children),
                PositionedElement::FormField(field) => self.remap(source, &mut field.children),
                _ => {}
            }
        }
    }
}
