//! Borders of cells, paragraphs and pages: their edges and dash patterns.

use super::*;

/// A resolved border edge: (thickness in pt, color, optional dash pattern as (dash, gap)).
type BorderEdge = (f64, Color, Option<(f64, f64)>);

/// Draw the bands of a compound edge as solid lines: `low` is where the first
/// band starts across the edge, `along` the extent of the edge.
fn push_bands(
    elements: &mut Vec<PositionedElement>,
    bands: &[(f64, f64)],
    color: Color,
    horizontal: bool,
    low: f64,
    along_start: f64,
    along_end: f64,
) {
    for (offset, width) in bands {
        let center = low + offset + width / 2.0;
        let (start, end) = if horizontal {
            (
                Point {
                    x: along_start,
                    y: center,
                },
                Point {
                    x: along_end,
                    y: center,
                },
            )
        } else {
            (
                Point {
                    x: center,
                    y: along_start,
                },
                Point {
                    x: center,
                    y: along_end,
                },
            )
        };
        elements.push(PositionedElement::Line {
            start,
            end,
            width: *width,
            color,
            dash_pattern: None,
        });
    }
}

/// Render borders for a table cell.
pub(super) fn render_cell_borders(
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    cell_borders: &Option<oxoffice_docx_oxml::table::CT_TblBorders>,
    table_borders: Option<&oxoffice_docx_oxml::table::CT_TblBorders>,
    cell_idx: usize,
    num_cells: usize,
    is_first_row: bool,
    is_last_row: bool,
    draw_top_border: bool,
    draw_bottom_border: bool,
    elements: &mut Vec<PositionedElement>,
) {
    // Determine effective border for each edge (cell overrides table)
    let get_edge = |cell_edge: Option<&oxoffice_docx_oxml::borders::CT_BorderEdge>,
                    table_edge: Option<&oxoffice_docx_oxml::borders::CT_BorderEdge>|
     -> Option<BorderEdge> {
        let edge = crate::table::resolved_cell_edge(cell_edge, table_edge)?;
        let thickness = edge.sz.unwrap_or(4) as f64 / 8.0; // sz is in 1/8 pt
        let color = edge
            .color
            .as_ref()
            .filter(|c| c.as_str() != "auto")
            .map(|c| Color::from_hex(c))
            .unwrap_or(Color::BLACK);
        let dash = border_dash_pattern(edge.val, thickness);
        Some((thickness, color, dash))
    };

    // A compound edge is its bands, drawn side by side across the edge.
    let compound = |cell_edge: Option<&oxoffice_docx_oxml::borders::CT_BorderEdge>,
                    table_edge: Option<&oxoffice_docx_oxml::borders::CT_BorderEdge>|
     -> Option<(Vec<(f64, f64)>, Color)> {
        let edge = crate::table::resolved_cell_edge(cell_edge, table_edge)?;
        let thickness = edge.sz.unwrap_or(4) as f64 / 8.0;
        let bands = if edge.val == ST_Border::Double {
            // Two lines with a gap as wide as one of them between.
            vec![(0.0, thickness), (2.0 * thickness, thickness)]
        } else {
            crate::block::compound_border_bands(edge.val, thickness)?
        };
        let color = edge
            .color
            .as_ref()
            .filter(|c| c.as_str() != "auto")
            .map(|c| Color::from_hex(c))
            .unwrap_or(Color::BLACK);
        Some((bands, color))
    };

    // Top border: use table top for first row, table insideH otherwise
    let table_top = table_borders.and_then(|b| {
        if is_first_row {
            b.top.as_ref()
        } else {
            b.inside_h.as_ref()
        }
    });
    // A horizontal border fills the band below the row boundary it sits on,
    // which the row heights reserve, rather than straddling the boundary.
    let cell_top = cell_borders.as_ref().and_then(|b| b.top.as_ref());
    if draw_top_border && let Some((bands, color)) = compound(cell_top, table_top) {
        push_bands(elements, &bands, color, true, y, x, x + w);
    } else if draw_top_border
        && let Some((thickness, color, dash_pattern)) = get_edge(cell_top, table_top)
    {
        let line_y = y + thickness / 2.0;
        elements.push(PositionedElement::Line {
            start: Point { x, y: line_y },
            end: Point {
                x: x + w,
                y: line_y,
            },
            width: thickness,
            color,
            dash_pattern,
        });
    }

    // Bottom border: use table bottom for last row, table insideH otherwise
    let table_bottom = table_borders.and_then(|b| {
        if is_last_row {
            b.bottom.as_ref()
        } else {
            b.inside_h.as_ref()
        }
    });
    let cell_bottom = cell_borders.as_ref().and_then(|b| b.bottom.as_ref());
    if draw_bottom_border && let Some((bands, color)) = compound(cell_bottom, table_bottom) {
        let total = bands.last().map_or(0.0, |(offset, width)| offset + width);
        let base = if is_last_row { y + h - total } else { y + h };
        push_bands(elements, &bands, color, true, base, x, x + w);
    } else if draw_bottom_border
        && let Some((thickness, color, dash_pattern)) = get_edge(cell_bottom, table_bottom)
    {
        // The table's bottom band is the last row's own, so its line sits
        // inside the row. Any other bottom edge is in the next row's band.
        let line_y = if is_last_row {
            y + h - thickness / 2.0
        } else {
            y + h + thickness / 2.0
        };
        elements.push(PositionedElement::Line {
            start: Point { x, y: line_y },
            end: Point {
                x: x + w,
                y: line_y,
            },
            width: thickness,
            color,
            dash_pattern,
        });
    }

    // Left border: use table left for first cell, table insideV otherwise
    let table_left = table_borders.and_then(|b| {
        if cell_idx == 0 {
            b.left.as_ref()
        } else {
            b.inside_v.as_ref()
        }
    });
    let cell_left = cell_borders.as_ref().and_then(|b| b.left.as_ref());
    if let Some((bands, color)) = compound(cell_left, table_left) {
        let total = bands.last().map_or(0.0, |(offset, width)| offset + width);
        push_bands(elements, &bands, color, false, x - total / 2.0, y, y + h);
    } else if let Some((thickness, color, dash_pattern)) = get_edge(cell_left, table_left) {
        elements.push(PositionedElement::Line {
            start: Point { x, y },
            end: Point { x, y: y + h },
            width: thickness,
            color,
            dash_pattern,
        });
    }

    // Right border: use table right for last cell, table insideV otherwise
    let table_right = table_borders.and_then(|b| {
        if cell_idx == num_cells - 1 {
            b.right.as_ref()
        } else {
            b.inside_v.as_ref()
        }
    });
    let cell_right = cell_borders.as_ref().and_then(|b| b.right.as_ref());
    if let Some((bands, color)) = compound(cell_right, table_right) {
        let total = bands.last().map_or(0.0, |(offset, width)| offset + width);
        push_bands(
            elements,
            &bands,
            color,
            false,
            x + w - total / 2.0,
            y,
            y + h,
        );
    } else if let Some((thickness, color, dash_pattern)) = get_edge(cell_right, table_right) {
        elements.push(PositionedElement::Line {
            start: Point { x: x + w, y },
            end: Point { x: x + w, y: y + h },
            width: thickness,
            color,
            dash_pattern,
        });
    }
}

/// Paragraph frames measure space to the inside edge and join corresponding
/// single or double bands. Page borders keep their separate existing geometry.
pub(super) fn render_paragraph_border_edges(
    borders: &CT_PBdr,
    rect: Rect,
    fragment: (bool, bool, f64),
    elements: &mut Vec<PositionedElement>,
) {
    let top = fragment.0.then_some(borders.top.as_ref()).flatten();
    let bottom = fragment.1.then_some(borders.bottom.as_ref()).flatten();
    let left = borders.left.as_ref();
    let right = borders.right.as_ref();
    let band = crate::block::paragraph_border_width;
    let padding = crate::block::paragraph_border_padding;
    let outer_left = rect.x - 1.5 - padding(left);
    let outer_right = rect.x + rect.width + 1.5 + padding(right);
    let outer_top = rect.y - padding(top) - if top.is_none() { fragment.2 } else { 0.0 };
    let outer_bottom = rect.y + rect.height + padding(bottom);
    // A frame's layers, outermost first; a horizontal layer stops short of the
    // corner by what the vertical edge's layer of the same rank starts at.
    let layers = |edge: Option<&CT_BorderEdge>, outer_low: bool| {
        crate::block::border_edge_layers(edge.filter(|edge| band(Some(edge)) > 0.0), outer_low)
    };
    let inner_inset = |edge: Option<&CT_BorderEdge>, outer_low: bool, layer: usize| {
        layers(edge, outer_low)
            .get(layer)
            .map_or(0.0, |layer| layer.0)
    };
    // Horizontal bands own the corner paint, as in the independent Word frame.
    for (edge, horizontal, trailing) in [
        (left, false, false),
        (right, false, true),
        (top, true, false),
        (bottom, true, true),
    ] {
        let Some(edge) = edge.filter(|edge| band(Some(edge)) > 0.0) else {
            continue;
        };
        let color = edge
            .color
            .as_ref()
            .filter(|color| color.as_str() != "auto")
            .map(|color| Color::from_hex(color))
            .unwrap_or(Color::BLACK);
        for (layer, (layer_offset, width)) in layers(Some(edge), !trailing).into_iter().enumerate()
        {
            let dash_pattern = border_dash_pattern(edge.val, width);
            let offset = layer_offset + width / 2.0;
            let (start, end) = if horizontal {
                let y = if trailing {
                    outer_bottom - offset
                } else {
                    outer_top + offset
                };
                (
                    Point {
                        x: outer_left + inner_inset(left, true, layer),
                        y,
                    },
                    Point {
                        x: outer_right - inner_inset(right, false, layer),
                        y,
                    },
                )
            } else {
                let x = if trailing {
                    outer_right - offset
                } else {
                    outer_left + offset
                };
                (
                    Point {
                        x,
                        y: outer_top + inner_inset(top, true, layer),
                    },
                    Point {
                        x,
                        y: outer_bottom - inner_inset(bottom, false, layer),
                    },
                )
            };
            elements.push(PositionedElement::Line {
                start,
                end,
                width,
                color,
                dash_pattern,
            });
        }
    }
}

/// Where a page border's rectangle puts the edge it is given: the border is
/// drawn outward from it (a frame measured from the text) or inward from it (one
/// measured from the page edge).
#[derive(Clone, Copy, PartialEq)]
pub(super) enum BorderReference {
    InnerEdge,
    OuterEdge,
}

/// Render paragraph border edges as positioned lines.
pub(super) fn render_border_edges(
    borders: &oxoffice_docx_oxml::borders::CT_PBdr,
    reference: BorderReference,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    elements: &mut Vec<PositionedElement>,
) {
    let render_edge = |edge: &oxoffice_docx_oxml::borders::CT_BorderEdge,
                       outer_low: bool,
                       start: Point,
                       end: Point,
                       elements: &mut Vec<PositionedElement>| {
        // A picture border has no line to draw, so it keeps its token and
        // draws nothing, as it did when it read as `none`.
        if edge.val.is_none() || matches!(edge.val, ST_Border::Art(_)) {
            return;
        }
        let thickness = edge.sz.unwrap_or(4) as f64 / 8.0; // sz is in eighths of a point
        let color = edge
            .color
            .as_ref()
            .filter(|c| c.as_str() != "auto")
            .map(|c| Color::from_hex(c))
            .unwrap_or(Color::BLACK);
        let dash_pattern = border_dash_pattern(edge.val, thickness);

        if crate::block::compound_border_bands(edge.val, thickness).is_some() {
            // A compound border is its bands side by side, each shorter than
            // the one outside it by its offset, as nested frames are.
            let horizontal = start.y == end.y;
            let line = if horizontal { start.y } else { start.x };
            let layers = crate::block::border_edge_layers(Some(edge), outer_low);
            let total = crate::block::paragraph_border_width(Some(edge));
            // The coordinate of the outer side of the border.
            let outer = match (reference, outer_low) {
                (BorderReference::InnerEdge, true) => line - total,
                (BorderReference::InnerEdge, false) => line + total,
                (BorderReference::OuterEdge, _) => line,
            };
            for (offset, width) in layers {
                let center = if outer_low {
                    outer + offset + width / 2.0
                } else {
                    outer - offset - width / 2.0
                };
                let (start, end) = if horizontal {
                    (
                        Point {
                            x: start.x + offset,
                            y: center,
                        },
                        Point {
                            x: end.x - offset,
                            y: center,
                        },
                    )
                } else {
                    (
                        Point {
                            x: center,
                            y: start.y + offset,
                        },
                        Point {
                            x: center,
                            y: end.y - offset,
                        },
                    )
                };
                elements.push(PositionedElement::Line {
                    start,
                    end,
                    width,
                    color,
                    dash_pattern: None,
                });
            }
        } else if edge.val == ST_Border::Double {
            // Double border: emit two parallel lines
            let gap = thickness * 2.0;
            let dx = end.x - start.x;
            let dy = end.y - start.y;
            let len = (dx * dx + dy * dy).sqrt();
            let (nx, ny) = if len > 0.0 {
                (-dy / len, dx / len)
            } else {
                (0.0, 1.0)
            };
            let offset = gap / 2.0;
            elements.push(PositionedElement::Line {
                start: Point {
                    x: start.x + nx * offset,
                    y: start.y + ny * offset,
                },
                end: Point {
                    x: end.x + nx * offset,
                    y: end.y + ny * offset,
                },
                width: thickness,
                color,
                dash_pattern: None,
            });
            elements.push(PositionedElement::Line {
                start: Point {
                    x: start.x - nx * offset,
                    y: start.y - ny * offset,
                },
                end: Point {
                    x: end.x - nx * offset,
                    y: end.y - ny * offset,
                },
                width: thickness,
                color,
                dash_pattern: None,
            });
        } else {
            elements.push(PositionedElement::Line {
                start,
                end,
                width: thickness,
                color,
                dash_pattern,
            });
        }
    };

    if let Some(ref edge) = borders.top {
        let space = edge.space.unwrap_or(0) as f64;
        render_edge(
            edge,
            true,
            Point { x, y: y - space },
            Point {
                x: x + w,
                y: y - space,
            },
            elements,
        );
    }
    if let Some(ref edge) = borders.bottom {
        let space = edge.space.unwrap_or(0) as f64;
        render_edge(
            edge,
            false,
            Point {
                x,
                y: y + h + space,
            },
            Point {
                x: x + w,
                y: y + h + space,
            },
            elements,
        );
    }
    if let Some(ref edge) = borders.left {
        let space = edge.space.unwrap_or(0) as f64;
        render_edge(
            edge,
            true,
            Point { x: x - space, y },
            Point {
                x: x - space,
                y: y + h,
            },
            elements,
        );
    }
    if let Some(ref edge) = borders.right {
        let space = edge.space.unwrap_or(0) as f64;
        render_edge(
            edge,
            false,
            Point {
                x: x + w + space,
                y,
            },
            Point {
                x: x + w + space,
                y: y + h,
            },
            elements,
        );
    }
}

/// Map a border style to a dash pattern (dash_on, dash_off) in points.
/// Returns None for solid lines (Single, Thick, Double, etc.).
///
/// A style with no pattern of its own draws as the nearest one here:
/// `dashSmallGap` as `dashed` and `dashDotStroked` as `dotDash`.
fn border_dash_pattern(style: ST_Border, thickness: f64) -> Option<(f64, f64)> {
    match style {
        ST_Border::Dashed | ST_Border::DashSmallGap => Some((3.0 * thickness, 2.0 * thickness)),
        ST_Border::Dotted => Some((thickness, thickness)),
        ST_Border::DotDash | ST_Border::DotDotDash | ST_Border::DashDotStroked => {
            Some((3.0 * thickness, thickness))
        }
        _ => None,
    }
}
