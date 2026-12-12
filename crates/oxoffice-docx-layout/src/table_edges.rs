//! The border two neighbouring cells share: which of their two edges wins.
//!
//! Each cell carries its own four edges, so a line two cells share was drawn
//! by both of them and, when they disagreed, twice over. Word draws one edge
//! there, chosen by the conflict rule of ECMA-376 17.4.66 (`tcBorders`): the
//! heavier border wins, the weight being the width times the style's number in
//! the standard's list; for equal weights the darker colour wins; and for
//! those too, the first cell (the left or the upper one). A border the cell
//! sets itself is not weighed against the table's: it wins over the table
//! border its neighbour inherits.

use crate::table::{TableRow, resolved_cell_edge};
use oxoffice_docx_oxml::borders::CT_BorderEdge;
use oxoffice_docx_oxml::shared::ST_Border;
use oxoffice_docx_oxml::table::CT_TblBorders;

/// The style's number in the list of ECMA-376 17.18.2 (`ST_Border`), which
/// multiplies the width to give the weight of a border.
fn style_number(style: ST_Border) -> f64 {
    match style {
        ST_Border::Single => 1.0,
        ST_Border::Thick => 2.0,
        ST_Border::Double => 3.0,
        ST_Border::Dotted => 4.0,
        ST_Border::Dashed => 5.0,
        ST_Border::DotDash => 6.0,
        ST_Border::DotDotDash => 7.0,
        ST_Border::Triple => 8.0,
        ST_Border::ThinThickSmallGap => 9.0,
        ST_Border::ThickThinSmallGap => 10.0,
        ST_Border::ThinThickThinSmallGap => 11.0,
        ST_Border::ThinThickMediumGap => 12.0,
        ST_Border::ThickThinMediumGap => 13.0,
        ST_Border::ThinThickThinMediumGap => 14.0,
        ST_Border::ThinThickLargeGap => 15.0,
        ST_Border::ThickThinLargeGap => 16.0,
        ST_Border::ThinThickThinLargeGap => 17.0,
        ST_Border::Wave => 18.0,
        ST_Border::DoubleWave => 19.0,
        ST_Border::DashSmallGap => 20.0,
        ST_Border::DashDotStroked => 21.0,
        ST_Border::ThreeDEmboss => 22.0,
        ST_Border::ThreeDEngrave => 23.0,
        ST_Border::Outset => 24.0,
        ST_Border::Inset => 25.0,
        _ => 1.0,
    }
}

fn weight(edge: &CT_BorderEdge) -> f64 {
    edge.sz.unwrap_or(4) as f64 * style_number(edge.val)
}

/// `R + B + 2 G` of the edge's colour, the darkness the standard compares.
/// `auto` and a missing colour are black.
fn brightness(edge: &CT_BorderEdge) -> u32 {
    let hex = edge.color.as_deref().filter(|color| *color != "auto");
    let channel = |at: usize| {
        hex.and_then(|hex| hex.get(at..at + 2))
            .and_then(|pair| u32::from_str_radix(pair, 16).ok())
            .unwrap_or(0)
    };
    channel(0) + channel(4) + 2 * channel(2)
}

/// Whether the two edges draw the same line.
fn same_line(a: &CT_BorderEdge, b: &CT_BorderEdge) -> bool {
    a.val == b.val && a.sz == b.sz && brightness(a) == brightness(b) && a.color == b.color
}

/// The edge that wins on the line two cells share, or `None` when it is
/// already the same on both sides (or neither draws one).
///
/// `first` and `second` are the cells' own edges, `table` the table's edge
/// both fall back to.
fn winner(
    first: Option<&CT_BorderEdge>,
    second: Option<&CT_BorderEdge>,
    table: Option<&CT_BorderEdge>,
) -> Option<CT_BorderEdge> {
    let a = resolved_cell_edge(first, table);
    let b = resolved_cell_edge(second, table);
    let explicit = |edge: Option<&CT_BorderEdge>| edge.is_some_and(|edge| !edge.val.is_none());
    let chosen = match (a, b) {
        (None, None) => return None,
        (Some(only), None) | (None, Some(only)) => only,
        (Some(a), Some(b)) => {
            if same_line(a, b) {
                return None;
            }
            match (explicit(first), explicit(second)) {
                (true, false) => a,
                (false, true) => b,
                _ => {
                    let (wa, wb) = (weight(a), weight(b));
                    if wa != wb {
                        if wa > wb { a } else { b }
                    } else if brightness(a) <= brightness(b) {
                        a
                    } else {
                        b
                    }
                }
            }
        }
    };
    Some(chosen.clone())
}

type Side = fn(&mut CT_TblBorders) -> &mut Option<CT_BorderEdge>;

fn set(borders: &mut Option<CT_TblBorders>, side: Side, edge: &CT_BorderEdge) {
    *side(borders.get_or_insert_with(CT_TblBorders::default)) = Some(edge.clone());
}

fn edge_of(
    borders: &Option<CT_TblBorders>,
    side: fn(&CT_TblBorders) -> Option<&CT_BorderEdge>,
) -> Option<&CT_BorderEdge> {
    borders.as_ref().and_then(side)
}

/// Give both cells of every shared line the edge that wins on it.
///
/// A line is shared by cells that are side by side in a row, and by the cell
/// above and the cell below it that cover the same grid columns; a cell that
/// continues a vertical merge has no edge of its own there. A table that
/// reads right to left is left alone, its cells' sides being the other way
/// round.
pub(crate) fn resolve_shared_edges(rows: &mut [TableRow], table: Option<&CT_TblBorders>) {
    let inside_v = table.and_then(|borders| borders.inside_v.as_ref());
    let inside_h = table.and_then(|borders| borders.inside_h.as_ref());
    for row in rows.iter_mut() {
        for at in 1..row.cells.len() {
            let (before, after) = row.cells.split_at_mut(at);
            let (left, right) = (&mut before[at - 1], &mut after[0]);
            if left.col_index + left.grid_span as usize != right.col_index
                || left.is_vmerge_continue
                || right.is_vmerge_continue
            {
                continue;
            }
            let chosen = winner(
                edge_of(&left.borders, |b| b.right.as_ref()),
                edge_of(&right.borders, |b| b.left.as_ref()),
                inside_v,
            );
            if let Some(edge) = chosen {
                set(&mut left.borders, |b| &mut b.right, &edge);
                set(&mut right.borders, |b| &mut b.left, &edge);
            }
        }
    }
    for row_index in 1..rows.len() {
        let (above, below) = rows.split_at_mut(row_index);
        let (above, below) = (&mut above[row_index - 1], &mut below[0]);
        for upper in above.cells.iter_mut() {
            if upper.merge_with_below || upper.is_vmerge_continue {
                continue;
            }
            let Some(lower) = below.cells.iter_mut().find(|lower| {
                lower.col_index == upper.col_index && lower.grid_span == upper.grid_span
            }) else {
                continue;
            };
            if lower.is_vmerge_continue {
                continue;
            }
            let chosen = winner(
                edge_of(&upper.borders, |b| b.bottom.as_ref()),
                edge_of(&lower.borders, |b| b.top.as_ref()),
                inside_h,
            );
            if let Some(edge) = chosen {
                set(&mut upper.borders, |b| &mut b.bottom, &edge);
                set(&mut lower.borders, |b| &mut b.top, &edge);
            }
            upper.shared_bottom = true;
        }
    }
}
