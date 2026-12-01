//! The sheet layer: display items in sheet coordinates (points from the
//! top-left of A1), each with its bounds and the cell range it belongs to,
//! and the one function that places an item on a page.
//!
//! These are the extension points of the later pieces; the crate README says
//! which piece uses which, and `registry.rs` is where each is registered.

use std::borrow::Cow;
use std::collections::BTreeSet;

use oxoffice_layout::{GroupElement, Path, PositionedElement, Rect, Transform};
use oxoffice_xlsx_oxml::CellRange;
use oxoffice_xlsx_oxml::resolved_style::ResolvedStyle;

use crate::geometry::{Runs, SheetGeometry};
use crate::input::{CellInput, SheetInput, WorkbookInput};
use crate::metrics::Metrics;
use crate::view::SheetView;

/// A thing to draw, in sheet coordinates.
#[derive(Clone, Debug)]
pub struct SheetItem {
    /// Where it lies, in points from the top-left of A1.
    pub bounds: Rect,
    /// The cells it belongs to: the page that holds them asks for it.
    pub cells: CellRange,
    pub element: PositionedElement,
}

/// One block of cells on a page: the body, or the titles repeated above or
/// left of it.
#[derive(Clone, Debug)]
pub struct PagePart {
    /// The cells of the block.
    pub cells: CellRange,
    /// What of the sheet the block shows, in sheet coordinates: the cells
    /// with the pixel and the border width a cell's lines may lie beyond it.
    pub clip: Rect,
    /// What moves a sheet point to its place on the paper, after the scale:
    /// `paper = scale * sheet + offset`.
    pub offset: (f64, f64),
}

/// What a page shows of the sheet and where it goes on the paper.
#[derive(Clone, Debug)]
pub struct PageRegion {
    pub parts: Vec<PagePart>,
    /// The page's scale (1.0 at 100 %).
    pub scale: f64,
}

/// Diagnostics, each told once, in the order first told.
#[derive(Debug, Default)]
pub struct Diagnostics {
    seen: BTreeSet<String>,
    ordered: Vec<String>,
}

impl Diagnostics {
    pub fn push(&mut self, message: impl Into<String>) {
        let message = message.into();
        if self.seen.insert(message.clone()) {
            self.ordered.push(message);
        }
    }

    pub fn into_messages(self) -> Vec<String> {
        self.ordered
    }

    pub fn len(&self) -> usize {
        self.ordered.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ordered.is_empty()
    }
}

/// What a source of items may use besides the sheet.
pub struct Services<'a, 'f> {
    pub metrics: &'a mut Metrics<'f>,
    pub diagnostics: &'a mut Diagnostics,
}

/// A source of items: for the cells of a page, the items that belong to
/// them. An item may reach past the page (an overflowing text, a drawing
/// that crosses a break): [`clip_to_page`] cuts it.
///
/// A source is made once for a render and kept across its sheets and pages,
/// so range-wide state (the extremes a colour scale needs, the anchors of
/// a sheet) is computed in [`ItemSource::begin_sheet`] and read by every page.
pub trait ItemSource {
    /// A render starts: what a source reads of the workbook as a whole.
    fn begin_workbook(&mut self, _input: &WorkbookInput) {}

    /// A sheet starts, before any of its pages.
    fn begin_sheet(&mut self, _sheet: &SheetView<'_>, _services: &mut Services<'_, '_>) {}

    /// Whether the source draws in a block of print titles repeated after the
    /// rows or columns they stand on: cells do, objects that lie on the sheet
    /// (pictures, charts) do not.
    fn draws_repeated_blocks(&self) -> bool {
        true
    }

    /// The cells the source draws beyond what the sheet's cells say: the
    /// columns a text spills into. A sheet without a print area prints from
    /// A1 to the last cell it draws on, so the printed range grows to this.
    /// Called before [`ItemSource::begin_sheet`] (the extent decides which cells
    /// the pages hold), only for such a sheet.
    fn extent(
        &mut self,
        _sheet: &SheetView<'_>,
        _services: &mut Services<'_, '_>,
    ) -> Option<CellRange> {
        None
    }

    /// The items of the `cells` of one page.
    fn items(
        &mut self,
        sheet: &SheetView<'_>,
        services: &mut Services<'_, '_>,
        cells: &CellRange,
        out: &mut Vec<SheetItem>,
    );
}

/// Changes the style a cell has before anything is drawn of it: a `dxf` of a
/// conditional format or a table style gives a cell its fill, border, font or
/// number format. Every source reads styles through
/// [`SheetView::style_at`], which applies the overlays in order.
pub trait StyleOverlay {
    /// A render starts: what an overlay reads of the workbook as a whole.
    fn begin_workbook(&mut self, _input: &WorkbookInput) {}

    /// A sheet starts: the rules of the overlay are read for it.
    fn begin_sheet(&mut self, _input: &SheetInput, _geometry: &SheetGeometry) {}

    /// The style of a cell once changed, or `None` when the overlay leaves it
    /// as it is. `base` is the style so far, `None` for a cell that has none.
    fn apply(&self, row: u32, column: u32, base: Option<&ResolvedStyle>) -> Option<ResolvedStyle>;
}

/// What a [`RowFitter`] reads of the sheet besides the cells of the row: the
/// columns (a wrapped text needs its cell's width), the merges, the Normal
/// style and the digit width.
pub struct FitContext<'a> {
    pub sheet: &'a SheetInput,
    /// The columns of the sheet in points, as the geometry will have them.
    pub columns: &'a Runs,
    /// The merged ranges that remain after overlapping ones are dropped.
    pub merges: &'a [CellRange],
    pub normal: &'a ResolvedStyle,
    /// The width of a digit of the Normal font, in points.
    pub digit_width: f64,
}

impl FitContext<'_> {
    /// The width of a cell in points: its column, or its whole merged range.
    pub fn cell_width(&self, row: u32, column: u32) -> f64 {
        let (first, last) = SheetView::merge_of(self.merges, row, column)
            .map_or((column, column), |merge| {
                (merge.first.column, merge.last.column)
            });
        self.columns.start(last + 1) - self.columns.start(first)
    }

    /// Whether a cell is in a merged range (Excel does not fit those).
    pub fn is_merged(&self, row: u32, column: u32) -> bool {
        SheetView::merge_of(self.merges, row, column).is_some()
    }
}

/// Fits a row to what its cells need beyond their font: wrapped lines,
/// rotated text, rich runs.
pub trait RowFitter {
    /// The height, in points, the cells of one row need, or `None` when the
    /// row is none of this fitter's. The row takes the tallest answer and the
    /// height of its fonts.
    fn fit(
        &mut self,
        context: &FitContext<'_>,
        metrics: &mut Metrics<'_>,
        cells: &[&CellInput],
    ) -> Option<f64>;
}

fn intersection(a: Rect, b: Rect) -> Option<Rect> {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    (right > x && bottom > y).then_some(Rect {
        x,
        y,
        width: right - x,
        height: bottom - y,
    })
}

fn contains(outer: Rect, inner: Rect) -> bool {
    inner.x >= outer.x
        && inner.y >= outer.y
        && inner.x + inner.width <= outer.x + outer.width
        && inner.y + inner.height <= outer.y + outer.height
}

fn moved(rect: Rect, dx: f64, dy: f64) -> Rect {
    Rect {
        x: rect.x + dx,
        y: rect.y + dy,
        ..rect
    }
}

fn translation(dx: f64, dy: f64) -> Transform {
    Transform {
        e: dx,
        f: dy,
        ..Transform::IDENTITY
    }
}

/// An element moved by `(dx, dy)`.
fn translated(element: &PositionedElement, dx: f64, dy: f64) -> PositionedElement {
    use oxoffice_layout::Point;
    let shift = |point: Point| Point {
        x: point.x + dx,
        y: point.y + dy,
    };
    match element {
        PositionedElement::FilledRect { rect, color } => PositionedElement::FilledRect {
            rect: moved(*rect, dx, dy),
            color: *color,
        },
        PositionedElement::Line {
            start,
            end,
            width,
            color,
            dash_pattern,
        } => PositionedElement::Line {
            start: shift(*start),
            end: shift(*end),
            width: *width,
            color: *color,
            dash_pattern: *dash_pattern,
        },
        PositionedElement::Text(run) => {
            let mut run = run.clone();
            run.origin = shift(run.origin);
            PositionedElement::Text(run)
        }
        PositionedElement::MultilingualText(run) => {
            let mut run = run.clone();
            run.origin = shift(run.origin);
            PositionedElement::MultilingualText(run)
        }
        PositionedElement::Destination { name, point } => PositionedElement::Destination {
            name: name.clone(),
            point: shift(*point),
        },
        PositionedElement::Image {
            rect,
            data,
            content_type,
            media_id,
        } => PositionedElement::Image {
            rect: moved(*rect, dx, dy),
            data: data.clone(),
            content_type: content_type.clone(),
            media_id: *media_id,
        },
        PositionedElement::LinkAnnotation { rect, url } => PositionedElement::LinkAnnotation {
            rect: moved(*rect, dx, dy),
            url: url.clone(),
        },
        other => PositionedElement::Group(GroupElement {
            transform: translation(dx, dy),
            clip: None,
            opacity: 1.0,
            effects: Vec::new(),
            children: vec![other.clone()],
        }),
    }
}

/// An item of a sheet set right to left, moved to where it lies when column A
/// is on the right: the sheet's x runs the other way, so an item at `x` lies
/// at `-x` (its box, not its parts, is mirrored: the text of a cell keeps its
/// letters and its place in the cell's box, which the layout made for the
/// cell's own sides).
pub fn mirrored(item: &mut SheetItem) {
    let dx = -(2.0 * item.bounds.x + item.bounds.width);
    item.bounds.x += dx;
    item.element = translated(&item.element, dx, 0.0);
}

/// An item as the page shows it, in paper coordinates: for each part of the
/// page that holds its cells, nothing when the item lies outside the part's
/// clip. At a scale of 1 an item inside the clip is moved as it is, and a
/// filled rectangle is cut to the clip; anything else that crosses the clip,
/// or any item at another scale, is drawn in a group (scaled and moved, clipped
/// to the part when it crosses the clip).
pub fn clip_to_page(item: &SheetItem, region: &PageRegion) -> Vec<PositionedElement> {
    region
        .parts
        .iter()
        .filter(|part| part.cells.intersects(&item.cells))
        .filter_map(|part| clip_to_part(item, part, region.scale))
        .collect()
}

fn clip_to_part(item: &SheetItem, part: &PagePart, scale: f64) -> Option<PositionedElement> {
    let (dx, dy) = part.offset;
    let inside = contains(part.clip, item.bounds);
    if scale == 1.0 {
        if inside {
            return Some(translated(&item.element, dx, dy));
        }
        intersection(item.bounds, part.clip)?;
        if let PositionedElement::FilledRect { rect, color } = &item.element {
            let cut = intersection(*rect, part.clip)?;
            return Some(PositionedElement::FilledRect {
                rect: moved(cut, dx, dy),
                color: *color,
            });
        }
    } else if !inside {
        intersection(item.bounds, part.clip)?;
    }
    Some(PositionedElement::Group(GroupElement {
        transform: Transform {
            a: scale,
            d: scale,
            e: dx,
            f: dy,
            ..Transform::IDENTITY
        },
        clip: (!inside).then(|| Path::rect(part.clip)),
        opacity: 1.0,
        effects: Vec::new(),
        children: vec![item.element.clone()],
    }))
}

/// Styles of a cell, as an overlay chain gives them.
pub(crate) fn overlaid<'a>(
    overlays: &[Box<dyn StyleOverlay>],
    row: u32,
    column: u32,
    base: Option<&'a ResolvedStyle>,
) -> Option<Cow<'a, ResolvedStyle>> {
    let mut style: Option<Cow<'a, ResolvedStyle>> = base.map(Cow::Borrowed);
    for overlay in overlays {
        if let Some(changed) = overlay.apply(row, column, style.as_deref()) {
            style = Some(Cow::Owned(changed));
        }
    }
    style
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxoffice_layout::{Color, Point};
    use oxoffice_xlsx_oxml::CellRef;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    fn item(bounds: Rect, element: PositionedElement) -> SheetItem {
        SheetItem {
            bounds,
            cells: CellRange::new(CellRef::new(0, 0), CellRef::new(0, 0)),
            element,
        }
    }

    fn region(scale: f64) -> PageRegion {
        PageRegion {
            parts: vec![PagePart {
                cells: CellRange::new(CellRef::new(0, 0), CellRef::new(3, 3)),
                clip: rect(100.0, 50.0, 200.0, 100.0),
                offset: (-50.0, 4.0),
            }],
            scale,
        }
    }

    fn fill(bounds: Rect) -> SheetItem {
        item(
            bounds,
            PositionedElement::FilledRect {
                rect: bounds,
                color: Color::BLACK,
            },
        )
    }

    #[test]
    fn an_item_is_moved_cut_wrapped_or_left_out() {
        let line = item(
            rect(90.0, 60.0, 40.0, 1.0),
            PositionedElement::Line {
                start: Point { x: 90.0, y: 60.5 },
                end: Point { x: 130.0, y: 60.5 },
                width: 1.0,
                color: Color::BLACK,
                dash_pattern: None,
            },
        );
        let region = region(1.0);
        // Inside: moved by the offset.
        assert_eq!(
            clip_to_page(&fill(rect(110.0, 60.0, 20.0, 10.0)), &region),
            [PositionedElement::FilledRect {
                rect: rect(60.0, 64.0, 20.0, 10.0),
                color: Color::BLACK
            }]
        );
        // Across the left edge: a filled rectangle is cut.
        assert_eq!(
            clip_to_page(&fill(rect(80.0, 60.0, 40.0, 10.0)), &region),
            [PositionedElement::FilledRect {
                rect: rect(50.0, 64.0, 20.0, 10.0),
                color: Color::BLACK
            }]
        );
        // Outside, or only touching the clip: nothing.
        assert!(clip_to_page(&fill(rect(300.0, 60.0, 20.0, 10.0)), &region).is_empty());
        assert!(clip_to_page(&fill(rect(60.0, 60.0, 40.0, 10.0)), &region).is_empty());
        // Another element across an edge: a group clipped to the page.
        let drawn = clip_to_page(&line, &region);
        let [PositionedElement::Group(group)] = drawn.as_slice() else {
            panic!("a clipped group");
        };
        assert_eq!(group.clip, Some(Path::rect(region.parts[0].clip)));
        assert_eq!((group.transform.e, group.transform.f), (-50.0, 4.0));
        assert_eq!(group.children.len(), 1);
    }

    #[test]
    fn a_scaled_page_draws_an_item_in_a_scaled_group_and_a_page_of_parts_asks_each_for_its_cells() {
        // At 50 % even an item inside the clip is a group, scaled and moved.
        let scaled = region(0.5);
        let drawn = clip_to_page(&fill(rect(110.0, 60.0, 20.0, 10.0)), &scaled);
        let [PositionedElement::Group(group)] = drawn.as_slice() else {
            panic!("a scaled group");
        };
        assert_eq!(
            (
                group.transform.a,
                group.transform.d,
                group.transform.e,
                group.transform.f
            ),
            (0.5, 0.5, -50.0, 4.0)
        );
        assert!(group.clip.is_none());
        // Two parts (titles above the body): an item is drawn by the part
        // that holds its cells, once, whatever the other part's clip reaches.
        let mut two = region(1.0);
        two.parts.push(PagePart {
            cells: CellRange::new(CellRef::new(10, 0), CellRef::new(12, 3)),
            clip: rect(100.0, 50.0, 200.0, 100.0),
            offset: (0.0, 0.0),
        });
        let drawn = clip_to_page(&fill(rect(110.0, 60.0, 20.0, 10.0)), &two);
        assert_eq!(drawn.len(), 1);
        let mut below = fill(rect(110.0, 60.0, 20.0, 10.0));
        below.cells = CellRange::new(CellRef::new(11, 1), CellRef::new(11, 1));
        assert_eq!(
            clip_to_page(&below, &two),
            [PositionedElement::FilledRect {
                rect: rect(110.0, 60.0, 20.0, 10.0),
                color: Color::BLACK
            }]
        );
    }
}
