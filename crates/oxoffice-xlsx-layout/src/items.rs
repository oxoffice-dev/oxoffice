//! The sheet layer: display items in sheet coordinates (points from the
//! top-left of A1), each with its bounds and the cell range it belongs to,
//! and the one function that places an item on a page.
//!
//! These are the extension points of the later pieces: a source of items
//! (cell text, drawings, conditional format marks) implements [`ItemSource`]
//! and is registered in [`crate::sources`]; the paginator does the rest.

use std::collections::BTreeSet;

use oxoffice_layout::{GroupElement, Path, PositionedElement, Rect, Transform};
use oxoffice_xlsx_oxml::CellRange;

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

/// What a page shows of the sheet and where it goes on the paper.
#[derive(Clone, Debug)]
pub struct PageRegion {
    /// The cells of the page.
    pub cells: CellRange,
    /// What of the sheet the page shows, in sheet coordinates: the cells
    /// with the pixel and the border width a cell's lines may lie beyond it.
    pub clip: Rect,
    /// What moves a sheet point to its place on the paper.
    pub offset: (f64, f64),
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
pub trait ItemSource {
    fn items(
        &self,
        sheet: &SheetView<'_>,
        services: &mut Services<'_, '_>,
        cells: &CellRange,
        out: &mut Vec<SheetItem>,
    );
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

/// An item as the page shows it, in paper coordinates, or `None` when the
/// page shows none of it. An item inside the page's clip is moved as it
/// is; a filled rectangle is cut to the clip; anything else that crosses
/// the clip is drawn in a group clipped to it.
pub fn clip_to_page(item: &SheetItem, region: &PageRegion) -> Option<PositionedElement> {
    let (dx, dy) = region.offset;
    if contains(region.clip, item.bounds) {
        return Some(translated(&item.element, dx, dy));
    }
    intersection(item.bounds, region.clip)?;
    if let PositionedElement::FilledRect { rect, color } = &item.element {
        let cut = intersection(*rect, region.clip)?;
        return Some(PositionedElement::FilledRect {
            rect: moved(cut, dx, dy),
            color: *color,
        });
    }
    Some(PositionedElement::Group(GroupElement {
        transform: translation(dx, dy),
        clip: Some(Path::rect(region.clip)),
        opacity: 1.0,
        effects: Vec::new(),
        children: vec![item.element.clone()],
    }))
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

    fn region() -> PageRegion {
        PageRegion {
            cells: CellRange::new(CellRef::new(0, 0), CellRef::new(3, 3)),
            clip: rect(100.0, 50.0, 200.0, 100.0),
            offset: (-50.0, 4.0),
        }
    }

    #[test]
    fn an_item_is_moved_cut_wrapped_or_left_out() {
        let fill = |bounds: Rect| {
            item(
                bounds,
                PositionedElement::FilledRect {
                    rect: bounds,
                    color: Color::BLACK,
                },
            )
        };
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
        let region = region();
        // Inside: moved by the offset.
        assert_eq!(
            clip_to_page(&fill(rect(110.0, 60.0, 20.0, 10.0)), &region),
            Some(PositionedElement::FilledRect {
                rect: rect(60.0, 64.0, 20.0, 10.0),
                color: Color::BLACK
            })
        );
        // Across the left edge: a filled rectangle is cut.
        assert_eq!(
            clip_to_page(&fill(rect(80.0, 60.0, 40.0, 10.0)), &region),
            Some(PositionedElement::FilledRect {
                rect: rect(50.0, 64.0, 20.0, 10.0),
                color: Color::BLACK
            })
        );
        // Outside, or only touching the clip: nothing.
        assert_eq!(
            clip_to_page(&fill(rect(300.0, 60.0, 20.0, 10.0)), &region),
            None
        );
        assert_eq!(
            clip_to_page(&fill(rect(60.0, 60.0, 40.0, 10.0)), &region),
            None
        );
        // Another element across an edge: a group clipped to the page.
        let Some(PositionedElement::Group(group)) = clip_to_page(&line, &region) else {
            panic!("a clipped group");
        };
        assert_eq!(group.clip, Some(Path::rect(region.clip)));
        assert_eq!((group.transform.e, group.transform.f), (-50.0, 4.0));
        assert_eq!(group.children.len(), 1);
    }
}
