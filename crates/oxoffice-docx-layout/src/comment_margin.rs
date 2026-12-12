//! Comments printed in a margin, as Word prints its markup pane: a pass over
//! the laid-out pages that scales each page down, draws a grey pane on its
//! right and a balloon per comment, joined to its anchor by a dashed line.
//!
//! The geometry was measured on the PDFs Word for Mac prints (see
//! `specs/2026-12-11-docx-render-comments-margin.md`). All lengths are in
//! page points before the scale.

use std::collections::HashMap;
use std::sync::Arc;

use oxoffice_layout::{
    Color, FillRule, FontId, GroupElement, LayoutResult, Paint, Path, PathCommand, PathElement,
    Point, PositionedElement, Rect, SourceNodeId, Stroke, Transform, walk,
};

use crate::engine::{CommentMark, CommentMarkKind};

/// Width Word adds after the right edge of the text area before it scales
/// the page to the paper.
const MARKUP_WIDTH: f64 = 277.0;
/// The page scale is a multiple of this.
const SCALE_STEP: f64 = 1.0 / 300.0;
/// Where the scaled page starts on the paper.
const PAGE_LEFT: f64 = 0.96;
/// The grey pane, from the right edge of the text area.
const PANE_LEFT: f64 = 9.12;
const PANE_RIGHT: f64 = 266.4;
const PANE_COLOR: Color = Color {
    r: 0.949,
    g: 0.949,
    b: 0.949,
    a: 1.0,
};
/// A balloon, from the right edge of the text area.
const BOX_LEFT: f64 = 31.44;
const BOX_RIGHT: f64 = 261.84;
const BOX_RADIUS: f64 = 6.0;
const BOX_STROKE: f64 = 0.48;
/// Space between two stacked balloons.
const BOX_GAP: f64 = 0.96;
/// Inset of the text in its balloon.
const TEXT_INSET_X: f64 = 4.56;
const TEXT_INSET_Y: f64 = 2.24;
/// The balloon text is drawn at this fraction of its size.
pub const BALLOON_TEXT_SCALE: f64 = 0.912;
/// The width the balloon text is laid out in, at its full size.
pub const BALLOON_TEXT_WIDTH: f64 =
    (BOX_RIGHT - BOX_LEFT - 2.0 * TEXT_INSET_X) / BALLOON_TEXT_SCALE;
/// The dashed line: where it leaves the text area, and where it meets the
/// balloon under the balloon's top.
const LEADER_TURN: f64 = 4.44;
const LEADER_DROP: f64 = 6.12;
const LEADER_WIDTH: f64 = 0.24;
const LEADER_DASH: f64 = 0.72;
/// Balloons keep this far from the top and bottom of the page.
const PANE_PAD: f64 = 9.12;
/// A balloon that must be cut to fit keeps at least this height.
const MIN_CUT_HEIGHT: f64 = 36.0;
/// The dots that mark a cut balloon: their side and the space between them.
const CUT_DOT: f64 = 1.44;
const CUT_DOT_GAP: f64 = 1.92;
/// A resolved comment is drawn at this opacity: Word greys it.
const RESOLVED_OPACITY: f64 = 0.5;

/// Where a comment's range starts on the laid-out pages, in page points.
#[derive(Debug, Clone, PartialEq)]
pub struct CommentAnchor {
    pub id: i32,
    /// Zero-based page index.
    pub page: usize,
    pub x: f64,
    /// Top of the line that holds the start.
    pub line_top: f64,
    /// Bottom of that line.
    pub line_bottom: f64,
    /// The text the range covers, line piece by line piece: zero-based page
    /// index and rectangle. Word shades it with the balloon's fill.
    pub highlights: Vec<(usize, Rect)>,
}

/// The anchors of the comments that have a reference, in the order of their
/// references (Word numbers comments so). A comment anchors at the start of
/// its range, or at its reference when the range has no start. A comment
/// whose anchor no page draws is left out.
pub fn locate_comment_anchors(layout: &LayoutResult, marks: &[CommentMark]) -> Vec<CommentAnchor> {
    let runs = TextRunIndex::new(layout);
    let mut anchors = Vec::new();
    for reference in marks
        .iter()
        .filter(|mark| mark.kind == CommentMarkKind::Reference)
    {
        if anchors
            .iter()
            .any(|anchor: &CommentAnchor| anchor.id == reference.id)
        {
            continue;
        }
        let start = marks
            .iter()
            .find(|mark| mark.id == reference.id && mark.kind == CommentMarkKind::RangeStart)
            .unwrap_or(reference);
        if let Some(anchor) = runs
            .locate(start.source, start.offset)
            .or_else(|| runs.locate(reference.source, reference.offset))
        {
            let end = marks
                .iter()
                .find(|mark| mark.id == reference.id && mark.kind == CommentMarkKind::RangeEnd);
            let highlights = match end {
                Some(end) if start.kind == CommentMarkKind::RangeStart => runs.cover(start, end),
                _ => Vec::new(),
            };
            anchors.push(CommentAnchor {
                id: reference.id,
                highlights,
                ..anchor
            });
        }
    }
    anchors
}

/// One laid-out text run that projects source text.
struct TextRunHit {
    page: usize,
    char_start: usize,
    char_end: usize,
    /// Page x of each character boundary, `char_end - char_start + 1` values.
    edges: Vec<f64>,
    line_top: f64,
    line_bottom: f64,
}

struct TextRunIndex {
    by_source: HashMap<SourceNodeId, Vec<TextRunHit>>,
}

impl TextRunIndex {
    fn new(layout: &LayoutResult) -> Self {
        let mut metrics = FontMetricsCache::new(layout);
        let mut by_source: HashMap<SourceNodeId, Vec<TextRunHit>> = HashMap::new();
        for (page_index, page) in layout.pages.iter().enumerate() {
            walk(&page.elements, &mut |element, transform| {
                let (source, origin, font_id, font_size, chars, glyph_advances) = match element {
                    PositionedElement::Text(run) => (
                        run.source,
                        run.origin,
                        run.font_id,
                        run.font_size,
                        run.text.chars().count(),
                        run.advances.as_slice(),
                    ),
                    PositionedElement::MultilingualText(run) => (
                        run.source,
                        run.origin,
                        run.font_id,
                        run.font_size,
                        run.logical_text.chars().count(),
                        run.x_advances.as_slice(),
                    ),
                    _ => return,
                };
                let Some(source) = source else {
                    return;
                };
                let char_start = source.char_start as usize;
                let char_end = (source.char_end as usize).max(char_start);
                let count = char_end - char_start;
                let total: f64 = glyph_advances.iter().sum();
                let mut edges = Vec::with_capacity(count + 1);
                let mut x = origin.x;
                edges.push(x);
                for index in 0..count {
                    if glyph_advances.len() == chars && chars == count {
                        x += glyph_advances[index];
                    } else if count > 0 {
                        x += total / count as f64;
                    }
                    edges.push(x);
                }
                let (ascent, descent) = metrics.get(font_id);
                let top = transform.apply(Point {
                    x: origin.x,
                    y: origin.y - ascent * font_size,
                });
                let bottom = transform.apply(Point {
                    x: origin.x,
                    y: origin.y + descent * font_size,
                });
                let edges = edges
                    .into_iter()
                    .map(|x| transform.apply(Point { x, y: origin.y }).x)
                    .collect();
                by_source.entry(source.node).or_default().push(TextRunHit {
                    page: page_index,
                    char_start,
                    char_end,
                    edges,
                    line_top: top.y,
                    line_bottom: bottom.y,
                });
            });
        }
        Self { by_source }
    }

    /// Where the character at `offset` of `source` is drawn: the run that
    /// holds it, else the run that ends there, else the next run drawn.
    fn locate(&self, source: SourceNodeId, offset: usize) -> Option<CommentAnchor> {
        let runs = self.by_source.get(&source)?;
        let hit = runs
            .iter()
            .find(|run| run.char_start <= offset && offset < run.char_end)
            .or_else(|| runs.iter().find(|run| run.char_end == offset))
            .or_else(|| runs.iter().find(|run| run.char_start > offset))?;
        let index = offset.clamp(hit.char_start, hit.char_end) - hit.char_start;
        Some(CommentAnchor {
            id: 0,
            page: hit.page,
            x: hit.edges[index.min(hit.edges.len() - 1)],
            line_top: hit.line_top,
            line_bottom: hit.line_bottom,
            highlights: Vec::new(),
        })
    }

    /// The pieces of text from `start` to `end`: the source nodes between
    /// them are the paragraphs between them, as nodes are numbered in
    /// document order.
    fn cover(&self, start: &CommentMark, end: &CommentMark) -> Vec<(usize, Rect)> {
        let from = (start.source, start.offset);
        let to = (end.source, end.offset);
        if to <= from {
            return Vec::new();
        }
        let mut pieces = Vec::new();
        let mut nodes: Vec<_> = self
            .by_source
            .keys()
            .filter(|node| from.0 <= **node && **node <= to.0)
            .collect();
        nodes.sort();
        for node in nodes {
            for hit in &self.by_source[node] {
                let low = if *node == from.0 {
                    from.1.max(hit.char_start)
                } else {
                    hit.char_start
                };
                let high = if *node == to.0 {
                    to.1.min(hit.char_end)
                } else {
                    hit.char_end
                };
                if low >= high {
                    continue;
                }
                let x0 = hit.edges[low - hit.char_start];
                let x1 = hit.edges[high - hit.char_start];
                pieces.push((
                    hit.page,
                    Rect {
                        x: x0.min(x1),
                        y: hit.line_top,
                        width: (x1 - x0).abs(),
                        height: hit.line_bottom - hit.line_top,
                    },
                ));
            }
        }
        pieces
    }
}

/// Ascent and descent of each font, in ems.
struct FontMetricsCache<'a> {
    layout: &'a LayoutResult,
    cache: HashMap<FontId, (f64, f64)>,
}

impl<'a> FontMetricsCache<'a> {
    fn new(layout: &'a LayoutResult) -> Self {
        Self {
            layout,
            cache: HashMap::new(),
        }
    }

    fn get(&mut self, font_id: FontId) -> (f64, f64) {
        let layout = self.layout;
        *self.cache.entry(font_id).or_insert_with(|| {
            layout
                .fonts
                .iter()
                .find(|font| font.id == font_id)
                .and_then(|font| ttf_parser::Face::parse(&font.data, font.face_index).ok())
                .map_or((0.8, 0.2), |face| {
                    // Word sets lines with the Windows metrics.
                    let units = f64::from(face.units_per_em());
                    let (ascent, descent) = face
                        .tables()
                        .os2
                        .map_or((face.ascender(), face.descender()), |os2| {
                            (os2.windows_ascender(), os2.windows_descender())
                        });
                    (f64::from(ascent) / units, -f64::from(descent) / units)
                })
        })
    }
}

/// One balloon to draw in the pane.
#[derive(Debug, Clone)]
pub struct Balloon {
    pub anchor: CommentAnchor,
    /// The author's colour: the balloon's outline and its dashed line.
    pub stroke: Color,
    /// The balloon's fill.
    pub fill: Color,
    /// The balloon's text laid out from `(0, 0)` in [`BALLOON_TEXT_WIDTH`],
    /// at its full size. Its fonts must be in the layout's fonts.
    pub content: Vec<PositionedElement>,
    /// The height of `content`, at its full size.
    pub content_height: f64,
    /// A resolved comment, drawn greyed.
    pub resolved: bool,
}

/// What the pane could not hold in full.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MarginReport {
    /// Balloons that did not fit their page and were not drawn.
    pub dropped: usize,
    /// Balloons cut to fit, drawn with three dots at their foot.
    pub cut: usize,
}

/// The scale Word gives a page whose text area ends at `text_right`.
pub fn margin_scale(page_width: f64, text_right: f64) -> f64 {
    let fit = page_width / (text_right + MARKUP_WIDTH);
    ((fit / SCALE_STEP + 1e-9).floor() * SCALE_STEP).min(1.0)
}

/// Draw the comment pane on every page of `layout`: the page shrinks to
/// leave room for the pane on the same paper, and each balloon goes in the
/// pane at the height of its anchor, under the balloon above it.
///
/// `text_right` gives the right edge of the text area of each page.
pub fn apply_comment_margin(
    layout: &mut LayoutResult,
    text_right: &[f64],
    balloons: &[Balloon],
) -> MarginReport {
    let mut report = MarginReport::default();
    let mut frames = Vec::with_capacity(layout.pages.len());
    for (page_index, page) in layout.pages.iter_mut().enumerate() {
        let Some(&right) = text_right.get(page_index) else {
            frames.push(None);
            continue;
        };
        let scale = margin_scale(page.width, right);
        let mut elements = Vec::with_capacity(3);
        elements.push(PositionedElement::FilledRect {
            rect: Rect {
                x: right + PANE_LEFT,
                y: 0.0,
                width: PANE_RIGHT - PANE_LEFT,
                height: page.height,
            },
            color: PANE_COLOR,
        });
        for balloon in balloons {
            for (_, rect) in balloon
                .anchor
                .highlights
                .iter()
                .filter(|(page, _)| *page == page_index)
            {
                elements.push(PositionedElement::FilledRect {
                    rect: *rect,
                    color: balloon.fill,
                });
            }
        }
        let frame = Arc::make_mut(page);
        elements.append(&mut frame.elements);
        let mut on_page: Vec<&Balloon> = balloons
            .iter()
            .filter(|balloon| balloon.anchor.page == page_index)
            .collect();
        on_page.sort_by(|a, b| a.anchor.line_top.total_cmp(&b.anchor.line_top));
        let heights: Vec<f64> = on_page
            .iter()
            .map(|balloon| balloon.content_height * BALLOON_TEXT_SCALE + 2.0 * TEXT_INSET_Y)
            .collect();
        let lines: Vec<f64> = on_page
            .iter()
            .map(|balloon| balloon.anchor.line_top)
            .collect();
        let placed = place_balloons(&lines, &heights, frame.height);
        report.dropped += on_page.len() - placed.len();
        for (balloon, (top, height)) in on_page.iter().zip(placed) {
            let natural = balloon.content_height * BALLOON_TEXT_SCALE + 2.0 * TEXT_INSET_Y;
            let cut = height < natural - 1e-9;
            report.cut += usize::from(cut);
            draw_balloon(&mut elements, balloon, right, top, height, cut);
        }
        let offset_y = (frame.height - frame.height * scale) / 2.0;
        frames.push(Some((scale, offset_y)));
        frame.elements = vec![PositionedElement::Group(GroupElement {
            transform: Transform {
                a: scale,
                b: 0.0,
                c: 0.0,
                d: scale,
                e: PAGE_LEFT,
                f: offset_y,
            },
            clip: None,
            opacity: 1.0,
            effects: Vec::new(),
            children: elements,
        })];
    }
    // The outline points into the pages: it moves with them.
    for entry in &mut layout.outlines {
        if let Some(Some((scale, offset_y))) = frames.get(entry.page_index) {
            entry.y_position = offset_y + entry.y_position * scale;
        }
    }
    report
}

/// Where the balloons of one page go, in the order of their anchors'
/// lines: `(top, height)` of each balloon that fits, the first ones.
///
/// Each balloon starts level with its line, under the one above it. When
/// they run past the foot of the page they move up as far as the page
/// allows; when they still do not fit, the tallest are cut to an equal
/// height (never under [`MIN_CUT_HEIGHT`]), and the last ones that still do
/// not fit are left out.
fn place_balloons(lines: &[f64], heights: &[f64], page_height: f64) -> Vec<(f64, f64)> {
    let band_top = PANE_PAD;
    let band_bottom = page_height - PANE_PAD;
    let room = |count: usize| band_bottom - band_top - BOX_GAP * count.saturating_sub(1) as f64;
    let mut count = heights.len();
    let mut cap = f64::INFINITY;
    let total = |count: usize, cap: f64| heights[..count].iter().map(|h| h.min(cap)).sum::<f64>();
    if total(count, cap) > room(count) {
        // The cap that makes the balloons fill the pane exactly.
        let mut sorted = heights.to_vec();
        sorted.sort_by(|a, b| b.total_cmp(a));
        let mut rest: f64 = sorted.iter().sum();
        for (index, height) in sorted.iter().enumerate() {
            rest -= height;
            let level = (room(count) - rest) / (index + 1) as f64;
            if level >= sorted.get(index + 1).copied().unwrap_or(0.0) {
                cap = level;
                break;
            }
        }
        if !cap.is_finite() || cap < MIN_CUT_HEIGHT {
            cap = MIN_CUT_HEIGHT;
            while count > 0 && total(count, cap) > room(count) {
                count -= 1;
            }
        }
    }
    let heights: Vec<f64> = heights[..count].iter().map(|h| h.min(cap)).collect();
    let mut tops = Vec::with_capacity(count);
    let mut next_top = band_top;
    for (line, height) in lines.iter().zip(&heights) {
        let top = line.max(next_top);
        tops.push(top);
        next_top = top + height + BOX_GAP;
    }
    let mut limit = band_bottom;
    for (top, height) in tops.iter_mut().zip(&heights).rev() {
        if *top + height > limit {
            *top = limit - height;
        }
        limit = *top - BOX_GAP;
    }
    tops.into_iter().zip(heights).collect()
}

fn draw_balloon(
    elements: &mut Vec<PositionedElement>,
    balloon: &Balloon,
    right: f64,
    top: f64,
    height: f64,
    cut: bool,
) {
    let anchor = &balloon.anchor;
    let mut leader = Stroke::new(Paint::Solid(balloon.stroke), LEADER_WIDTH);
    leader.dash = Some(vec![LEADER_DASH, LEADER_DASH]);
    let turn = Point {
        x: right + LEADER_TURN,
        y: anchor.line_bottom,
    };
    elements.push(PositionedElement::Path(PathElement {
        path: polyline(&[
            Point {
                x: anchor.x,
                y: anchor.line_bottom,
            },
            turn,
            Point {
                x: right + BOX_LEFT,
                y: top + LEADER_DROP,
            },
        ]),
        fill: None,
        stroke: Some(leader),
    }));
    let rect = Rect {
        x: right + BOX_LEFT,
        y: top,
        width: BOX_RIGHT - BOX_LEFT,
        height,
    };
    elements.push(PositionedElement::Path(PathElement {
        path: Path::round_rect(rect, BOX_RADIUS),
        fill: Some(Paint::Solid(balloon.fill)),
        stroke: Some(Stroke::new(Paint::Solid(balloon.stroke), BOX_STROKE)),
    }));
    // A cut balloon shows its text down to the dots at its foot.
    let text_bottom = if cut {
        height - TEXT_INSET_Y - CUT_DOT - CUT_DOT_GAP
    } else {
        height
    };
    elements.push(PositionedElement::Group(GroupElement {
        transform: Transform {
            a: BALLOON_TEXT_SCALE,
            b: 0.0,
            c: 0.0,
            d: BALLOON_TEXT_SCALE,
            e: rect.x + TEXT_INSET_X,
            f: top + TEXT_INSET_Y,
        },
        clip: cut.then(|| {
            Path::rect(Rect {
                x: -TEXT_INSET_X,
                y: 0.0,
                width: (rect.width + TEXT_INSET_X) / BALLOON_TEXT_SCALE,
                height: (text_bottom - TEXT_INSET_Y) / BALLOON_TEXT_SCALE,
            })
        }),
        opacity: if balloon.resolved {
            RESOLVED_OPACITY
        } else {
            1.0
        },
        effects: Vec::new(),
        children: balloon.content.clone(),
    }));
    if cut {
        for index in 0..3 {
            elements.push(PositionedElement::FilledRect {
                rect: Rect {
                    x: rect.x + rect.width
                        - BOX_RADIUS
                        - (3 - index) as f64 * (CUT_DOT + CUT_DOT_GAP),
                    y: top + height - TEXT_INSET_Y - CUT_DOT,
                    width: CUT_DOT,
                    height: CUT_DOT,
                },
                color: balloon.stroke,
            });
        }
    }
}

fn polyline(points: &[Point]) -> Path {
    let commands = points
        .iter()
        .enumerate()
        .map(|(index, point)| {
            if index == 0 {
                PathCommand::MoveTo(*point)
            } else {
                PathCommand::LineTo(*point)
            }
        })
        .collect();
    Path {
        commands,
        fill_rule: FillRule::NonZero,
    }
}

/// The right edge of the text area of each page of `result`, from the page
/// size and right margin of its section.
pub fn page_text_right_edges(
    input: &crate::LayoutInput,
    result: &crate::WordLayoutResult,
) -> Vec<f64> {
    let sections = crate::engine::document_sections(&input.document);
    result
        .layout
        .pages
        .iter()
        .enumerate()
        .map(|(index, page)| {
            result
                .page_sections
                .iter()
                .find(|section| section.physical_page == index + 1)
                .and_then(|section| sections.get(section.section_index))
                .map(|sect_pr| {
                    let geometry = crate::engine::sect_pr_to_geometry(sect_pr);
                    page.width - geometry.margin_right
                })
                .unwrap_or(page.width - 72.0)
        })
        .collect()
}

impl crate::WordLayoutResult {
    /// A copy of this result whose pages print the comment pane (see
    /// [`apply_comment_margin`]). The source map stays the one of the
    /// unscaled pages.
    ///
    /// Balloons the pane cannot hold in full get a render note.
    pub fn with_comment_margin(&self, text_right: &[f64], balloons: &[Balloon]) -> Self {
        let mut layout = self.layout.clone();
        let report = apply_comment_margin(&mut layout, text_right, balloons);
        if report.dropped > 0 {
            layout
                .diagnostics
                .push(oxoffice_layout::Diagnostic::left_out(
                    &plural(report.dropped, "comment balloon"),
                    "no room in the margin of its page",
                ));
        }
        if report.cut > 0 {
            layout
                .diagnostics
                .push(oxoffice_layout::Diagnostic::left_out(
                    &format!("the end of {}", plural(report.cut, "comment balloon")),
                    "cut to fit the margin of its page, marked with three dots",
                ));
        }
        Self {
            layout,
            revision_view: self.revision_view,
            source_nodes: self.source_nodes.clone(),
            body_fragments: self.body_fragments.clone(),
            numbering_by_source: self.numbering_by_source.clone(),
            navigation_failure: self.navigation_failure.clone(),
            navigation_by_source: self.navigation_by_source.clone(),
            paragraph_pages: self.paragraph_pages.clone(),
            bookmark_numbering: self.bookmark_numbering.clone(),
            bookmark_suppressed: self.bookmark_suppressed.clone(),
            page_reference_names: self.page_reference_names.clone(),
            page_sections: self.page_sections.clone(),
            field_placements: self.field_placements.clone(),
            bookmark_pages: self.bookmark_pages.clone(),
            field_source_xml: self.field_source_xml.clone(),
            text_box_owner_indices: self.text_box_owner_indices.clone(),
            picture_draw_owners: self.picture_draw_owners.clone(),
        }
    }
}

/// `1 comment` or `3 comments`.
pub fn plural(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

#[cfg(test)]
mod tests {
    use super::margin_scale;

    #[test]
    fn margin_scale_matches_words_pdfs() {
        // (page width, right margin, scale Word printed)
        for (width, margin, scale) in [
            (612.0, 72.0, 224.0),
            (612.0, 54.0, 219.0),
            (612.0, 90.0, 229.0),
            (595.3, 72.0, 223.0),
        ] {
            let got = margin_scale(width, width - margin);
            assert!(
                (got - scale / 300.0).abs() < 1e-9,
                "{width} {margin}: {got}"
            );
        }
    }
}
