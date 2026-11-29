//! Fills and borders: the ink of the grid.
//!
//! A cell fills the pixel after its boundary as well (a column's pixel
//! holds its gridline, F5 of the spec): its rectangle is one point wider
//! and taller than the cell. A border side is a rectangle that starts at
//! the boundary and goes on after it (thin, 1 point), or is centred on the
//! boundary (medium, 2), or reaches one point before and two after it
//! (thick, 3); a double border is two thin lines with the boundary's pixel
//! between them. Where two cells style the same edge, one side wins (the
//! heavier, then the lower or right cell) and the edge is drawn once, a
//! run of cells with the same line as one rectangle, as Excel draws it.

use oxoffice_layout::{
    Color, GradientStop, Paint, PathElement, Point, PositionedElement, Rect, path::Path,
};
use oxoffice_xlsx_oxml::resolved_style::{Fill, ResolvedStyle};
use oxoffice_xlsx_oxml::{CellRange, CellRef};

use crate::items::{ItemSource, Services, SheetItem};
use crate::view::SheetView;

/// A colour of the style, `RRGGBB` or none.
pub(crate) fn color_of(color: Option<&oxoffice_xlsx_oxml::resolved_style::Color>) -> Option<Color> {
    color
        .and_then(|color| color.rgb.as_deref())
        .map(Color::from_hex)
}

fn rect_item(rect: Rect, color: Color, cells: CellRange) -> SheetItem {
    SheetItem {
        bounds: rect,
        cells,
        element: PositionedElement::FilledRect { rect, color },
    }
}

fn cells_of(row_first: u32, column_first: u32, row_last: u32, column_last: u32) -> CellRange {
    CellRange::new(
        CellRef::new(row_first, column_first),
        CellRef::new(row_last, column_last),
    )
}

// ---- Fills ----

/// The 8 x 8 tile of each hatch pattern, one byte a row, the leftmost point
/// the high bit, 1 for the foreground: the tiles Excel's own export draws
/// (`Q08`, one tiling pattern for each, repeated every 8 points).
const PATTERNS: [(&str, [u8; 8]); 17] = [
    (
        "mediumGray",
        [
            0b10101010, 0b01010101, 0b10101010, 0b01010101, 0b10101010, 0b01010101, 0b10101010,
            0b01010101,
        ],
    ),
    (
        "darkGray",
        [
            0b11101110, 0b10111011, 0b11101110, 0b10111011, 0b11101110, 0b10111011, 0b11101110,
            0b10111011,
        ],
    ),
    (
        "lightGray",
        [
            0b10001000, 0b00100010, 0b10001000, 0b00100010, 0b10001000, 0b00100010, 0b10001000,
            0b00100010,
        ],
    ),
    (
        "darkHorizontal",
        [
            0b11111111, 0b11111111, 0b00000000, 0b00000000, 0b11111111, 0b11111111, 0b00000000,
            0b00000000,
        ],
    ),
    (
        "darkVertical",
        [
            0b11001100, 0b11001100, 0b11001100, 0b11001100, 0b11001100, 0b11001100, 0b11001100,
            0b11001100,
        ],
    ),
    (
        "darkDown",
        [
            0b11001100, 0b01100110, 0b00110011, 0b10011001, 0b11001100, 0b01100110, 0b00110011,
            0b10011001,
        ],
    ),
    (
        "darkUp",
        [
            0b00110011, 0b01100110, 0b11001100, 0b10011001, 0b00110011, 0b01100110, 0b11001100,
            0b10011001,
        ],
    ),
    (
        "darkGrid",
        [
            0b10011001, 0b01100110, 0b01100110, 0b10011001, 0b10011001, 0b01100110, 0b01100110,
            0b10011001,
        ],
    ),
    (
        "darkTrellis",
        [
            0b11111111, 0b01100110, 0b11111111, 0b10011001, 0b11111111, 0b01100110, 0b11111111,
            0b10011001,
        ],
    ),
    (
        "lightHorizontal",
        [
            0b11111111, 0b00000000, 0b00000000, 0b00000000, 0b11111111, 0b00000000, 0b00000000,
            0b00000000,
        ],
    ),
    (
        "lightVertical",
        [
            0b10001000, 0b10001000, 0b10001000, 0b10001000, 0b10001000, 0b10001000, 0b10001000,
            0b10001000,
        ],
    ),
    (
        "lightDown",
        [
            0b10001000, 0b01000100, 0b00100010, 0b00010001, 0b10001000, 0b01000100, 0b00100010,
            0b00010001,
        ],
    ),
    (
        "lightUp",
        [
            0b00010001, 0b00100010, 0b01000100, 0b10001000, 0b00010001, 0b00100010, 0b01000100,
            0b10001000,
        ],
    ),
    (
        "lightGrid",
        [
            0b11111111, 0b10001000, 0b10001000, 0b10001000, 0b11111111, 0b10001000, 0b10001000,
            0b10001000,
        ],
    ),
    (
        "lightTrellis",
        [
            0b10001000, 0b01010101, 0b00100010, 0b01010101, 0b10001000, 0b01010101, 0b00100010,
            0b01010101,
        ],
    ),
    (
        "gray125",
        [
            0b10001000, 0b00000000, 0b00100010, 0b00000000, 0b10001000, 0b00000000, 0b00100010,
            0b00000000,
        ],
    ),
    (
        "gray0625",
        [
            0b10000000, 0b00000000, 0b00001000, 0b00000000, 0b10000000, 0b00000000, 0b00001000,
            0b00000000,
        ],
    ),
];

enum Painted {
    Solid(Color),
    Paint(Paint),
}

fn paint_of(
    style: &ResolvedStyle,
    bounds: Rect,
    services: &mut Services<'_, '_>,
) -> Option<Painted> {
    match &style.fill {
        Fill::Pattern {
            pattern,
            foreground,
            background,
        } => match pattern.as_str() {
            "none" => None,
            "solid" => color_of(foreground.as_ref()).map(Painted::Solid),
            other => {
                let Some((_, tile)) = PATTERNS.iter().find(|(name, _)| *name == other) else {
                    services.diagnostics.push(format!(
                        "the fill pattern {other} is not known and is left out"
                    ));
                    return None;
                };
                let foreground = color_of(foreground.as_ref()).unwrap_or(Color::BLACK);
                let background = color_of(background.as_ref()).unwrap_or(Color::WHITE);
                let colors = tile
                    .iter()
                    .flat_map(|row| (0..8).map(move |bit| row & (0x80 >> bit) != 0))
                    .map(|ink| if ink { foreground } else { background })
                    .collect();
                Paint::grid(
                    Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 8.0,
                        height: 8.0,
                    },
                    8,
                    8,
                    colors,
                )
                .map(Painted::Paint)
            }
        },
        Fill::Gradient {
            kind,
            degree,
            stops,
            ..
        } => {
            let stops: Vec<GradientStop> = stops
                .iter()
                .filter_map(|stop| {
                    Some(GradientStop {
                        offset: stop.position,
                        color: color_of(stop.color.as_ref())?,
                    })
                })
                .collect();
            if stops.is_empty() {
                return None;
            }
            let center = Point {
                x: bounds.x + bounds.width / 2.0,
                y: bounds.y + bounds.height / 2.0,
            };
            if kind == "path" {
                services
                    .diagnostics
                    .push("a path gradient is drawn as a radial one".to_owned());
                let radius = bounds.width.hypot(bounds.height) / 2.0;
                return Some(Painted::Paint(Paint::Radial {
                    center,
                    radius,
                    focal: center,
                    stops,
                    extend: (true, true),
                }));
            }
            let (sin, cos) = degree.to_radians().sin_cos();
            let half = (bounds.width * cos.abs() + bounds.height * sin.abs()) / 2.0;
            Some(Painted::Paint(Paint::linear(
                Point {
                    x: center.x - cos * half,
                    y: center.y - sin * half,
                },
                Point {
                    x: center.x + cos * half,
                    y: center.y + sin * half,
                },
                stops,
                (true, true),
            )))
        }
    }
}

/// The fills of the cells of a page.
pub struct FillSource;

impl FillSource {
    fn box_of(sheet: &SheetView<'_>, cells: &CellRange) -> Rect {
        let g = sheet.geometry;
        Rect {
            x: g.x(cells.first.column),
            y: g.y(cells.first.row),
            width: g.x(cells.last.column + 1) - g.x(cells.first.column) + 1.0,
            height: g.y(cells.last.row + 1) - g.y(cells.first.row) + 1.0,
        }
    }

    fn emit(bounds: Rect, painted: Painted, cells: CellRange, out: &mut Vec<SheetItem>) {
        match painted {
            Painted::Solid(color) => out.push(rect_item(bounds, color, cells)),
            Painted::Paint(paint) => out.push(SheetItem {
                bounds,
                cells,
                element: PositionedElement::Path(PathElement {
                    path: Path::rect(bounds),
                    fill: Some(paint),
                    stroke: None,
                }),
            }),
        }
    }
}

impl ItemSource for FillSource {
    fn items(
        &mut self,
        sheet: &SheetView<'_>,
        services: &mut Services<'_, '_>,
        cells: &CellRange,
        out: &mut Vec<SheetItem>,
    ) {
        let merges = sheet.merges_in(cells);
        let columns = sheet.visible_columns(cells);
        // Excel draws the cells of a row that share a fill as one rectangle,
        // and the rows that repeat a run as one taller one. A run being
        // built: its columns, colour and rows.
        struct Open {
            first: u32,
            last: u32,
            color: Color,
            from: u32,
            to: u32,
        }
        let emit_open = |open: Open, out: &mut Vec<SheetItem>| {
            let range = cells_of(open.from, open.first, open.to, open.last);
            out.push(rect_item(Self::box_of(sheet, &range), open.color, range));
        };
        let mut open: Vec<Open> = Vec::new();
        let mut previous_row: Option<u32> = None;
        let mut previous_signature: Option<Vec<(u32, u32, Color)>> = None;
        for row in sheet.visible_rows(cells) {
            // The runs of this row, in order.
            let mut runs: Vec<(u32, u32, Color)> = Vec::new();
            let mut previous_column: Option<u32> = None;
            for &column in &columns {
                let solid = if SheetView::merge_of(&merges, row, column).is_some() {
                    None
                } else {
                    match sheet.style_at(row, column) {
                        None => None,
                        Some(style) => {
                            let range = cells_of(row, column, row, column);
                            let bounds = Self::box_of(sheet, &range);
                            match paint_of(&style, bounds, services) {
                                Some(Painted::Solid(color)) => Some(color),
                                Some(other) => {
                                    Self::emit(bounds, other, range, out);
                                    None
                                }
                                None => None,
                            }
                        }
                    }
                };
                match (solid, runs.last_mut()) {
                    (Some(color), Some((_, last, same)))
                        if *same == color && Some(*last) == previous_column =>
                    {
                        *last = column;
                    }
                    (Some(color), _) => runs.push((column, column, color)),
                    (None, _) => {}
                }
                previous_column = Some(column);
            }
            // A row that repeats the runs of the row before goes on with them,
            // else they all end (Excel merges rows whose whole fill pattern is
            // the same).
            let signature = runs.clone();
            let repeats = Some(signature.clone()) == previous_signature
                && open.iter().all(|run| Some(run.to) == previous_row)
                && !open.is_empty();
            if repeats {
                for run in &mut open {
                    run.to = row;
                }
            } else {
                for run in open.drain(..) {
                    emit_open(run, out);
                }
                for (first, last, color) in runs {
                    open.push(Open {
                        first,
                        last,
                        color,
                        from: row,
                        to: row,
                    });
                }
            }
            previous_signature = Some(signature);
            previous_row = Some(row);
        }
        for run in open {
            emit_open(run, out);
        }
        for merge in &merges {
            if let Some(style) = sheet.style_at(merge.first.row, merge.first.column) {
                let bounds = Self::box_of(sheet, merge);
                if let Some(painted) = paint_of(&style, bounds, services) {
                    Self::emit(bounds, painted, *merge, out);
                }
            }
        }
    }
}

// ---- Borders ----

/// How a line is drawn: the band it covers across its boundary and, for the
/// dashed styles, its cycle of dash and gap lengths (Excel draws each dash as
/// its own rectangle, read from `Q04`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Line {
    /// From the boundary: the band the line covers, in points.
    band: (f64, f64),
    /// Dash and gap lengths, one cycle.
    dashes: &'static [(f64, f64)],
    double: bool,
    /// How heavy it is against another style on the same edge.
    rank: u8,
}

const DASHED: &[(f64, f64)] = &[(3.0, 1.0)];
const DOTTED: &[(f64, f64)] = &[(1.0, 1.0)];
const MEDIUM_DASHED: &[(f64, f64)] = &[(9.0, 3.0)];
const DASH_DOT: &[(f64, f64)] = &[(9.0, 3.0), (3.0, 3.0)];
const DASH_DOT_DOT: &[(f64, f64)] = &[(9.0, 3.0), (3.0, 3.0), (3.0, 3.0)];
const SLANT_DASH_DOT: &[(f64, f64)] = &[(11.0, 1.0), (5.0, 1.0)];

fn line_of(style: &str) -> Option<Line> {
    let thin = (0.0, 1.0);
    let medium = (-1.0, 1.0);
    let line = |band, dashes, rank| {
        Some(Line {
            band,
            dashes,
            double: false,
            rank,
        })
    };
    match style {
        "hair" => line(thin, DOTTED, 1),
        "dotted" => line(thin, DOTTED, 2),
        "dashDotDot" => line(thin, DASH_DOT_DOT, 3),
        "dashDot" => line(thin, DASH_DOT, 4),
        "dashed" => line(thin, DASHED, 5),
        "thin" => line(thin, &[], 6),
        "mediumDashDotDot" => line(medium, DASH_DOT_DOT, 7),
        "slantDashDot" => line((-0.5, 0.5), SLANT_DASH_DOT, 8),
        "mediumDashDot" => line(medium, DASH_DOT, 9),
        "mediumDashed" => line(medium, MEDIUM_DASHED, 10),
        "medium" => line(medium, &[], 11),
        "double" => Some(Line {
            band: (-1.0, 2.0),
            dashes: &[],
            double: true,
            rank: 12,
        }),
        "thick" => line((-1.0, 2.0), &[], 13),
        _ => None,
    }
}

/// A side of a cell that has a line.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Edge {
    line: Line,
    color: Color,
}

fn edge_of(side: &oxoffice_xlsx_oxml::resolved_style::BorderSide) -> Option<Edge> {
    Some(Edge {
        line: line_of(&side.style)?,
        color: color_of(side.color.as_ref()).unwrap_or(Color::BLACK),
    })
}

/// The colour as the number Excel's tie between two lines of one weight
/// seems to go by: thin red against thin blue, in either order, is blue
/// (`Q05`, pairs 9 and 10), the colour of the smaller value. That is the one
/// pair measured: the rule wants a probe with more colours before it is
/// trusted (red against green, black against red, blue against black).
fn colour_value(color: Color) -> u32 {
    let byte = |channel: f64| (channel.clamp(0.0, 1.0) * 255.0).round() as u32;
    byte(color.r) << 16 | byte(color.g) << 8 | byte(color.b)
}

/// The side that wins a shared edge: the heavier (`Q05` thick, medium, double,
/// dashed and hair against thin; `Q07` across a hidden unit); of two of one
/// weight the one with the smaller colour value, of two alike the second (the
/// lower or right cell's).
fn winner(first: Option<Edge>, second: Option<Edge>) -> Option<Edge> {
    match (first, second) {
        (Some(a), Some(b)) => Some(if a.line.rank != b.line.rank {
            if a.line.rank > b.line.rank { a } else { b }
        } else if a.color != b.color && colour_value(a.color) < colour_value(b.color) {
            a
        } else {
            b
        }),
        (a, b) => a.or(b),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Axis {
    /// Edges between rows: lines that run along x.
    Horizontal,
    /// Edges between columns: lines that run along y.
    Vertical,
}

/// The side of a cell that an edge of `axis` has on its first (above, left)
/// or second (below, right) cell.
fn side_style(
    style: &oxoffice_xlsx_oxml::resolved_style::Border,
    axis: Axis,
    first: bool,
) -> &oxoffice_xlsx_oxml::resolved_style::BorderSide {
    match (axis, first) {
        (Axis::Horizontal, true) => &style.bottom,
        (Axis::Horizontal, false) => &style.top,
        (Axis::Vertical, true) => &style.right,
        (Axis::Vertical, false) => &style.left,
    }
}

/// The line a cell has on one side. A cell on the outer edge of a merged
/// range that has none takes its first cell's: a border on the first cell
/// alone outlines the whole range, and the cells along an edge draw their
/// own (`Q06`).
fn cell_side(
    sheet: &SheetView<'_>,
    merges: &[CellRange],
    row: u32,
    column: u32,
    axis: Axis,
    first: bool,
) -> Option<Edge> {
    let own = sheet
        .style_at(row, column)
        .and_then(|style| edge_of(side_style(&style.border, axis, first)));
    if own.is_some() {
        return own;
    }
    let merge = SheetView::merge_of(merges, row, column)?;
    let outer = match (axis, first) {
        (Axis::Horizontal, true) => row == merge.last.row,
        (Axis::Horizontal, false) => row == merge.first.row,
        (Axis::Vertical, true) => column == merge.last.column,
        (Axis::Vertical, false) => column == merge.first.column,
    };
    if !outer || (merge.first.row, merge.first.column) == (row, column) {
        return None;
    }
    sheet
        .style_at(merge.first.row, merge.first.column)
        .and_then(|style| edge_of(side_style(&style.border, axis, first)))
}

/// The line drawn on the edge between two cells (`None` for a missing cell,
/// outside the sheet): none inside a merged range, else the winner.
fn edge_between(
    sheet: &SheetView<'_>,
    merges: &[CellRange],
    axis: Axis,
    before: Option<(u32, u32)>,
    after: Option<(u32, u32)>,
) -> Option<Edge> {
    if let (Some((r0, c0)), Some((r1, c1))) = (before, after)
        && SheetView::merge_of(merges, r0, c0)
            .is_some_and(|merge| merge.contains(CellRef::new(r1, c1)))
    {
        return None;
    }
    winner(
        before.and_then(|(r, c)| cell_side(sheet, merges, r, c, axis, true)),
        after.and_then(|(r, c)| cell_side(sheet, merges, r, c, axis, false)),
    )
}

/// A line of one edge over `start..end` along the axis.
fn draw(
    axis: Axis,
    boundary: f64,
    start: f64,
    end: f64,
    edge: Edge,
    cells: CellRange,
    out: &mut Vec<SheetItem>,
) {
    let band = |lo: f64, hi: f64, from: f64, to: f64| match axis {
        Axis::Horizontal => Rect {
            x: from,
            y: boundary + lo,
            width: to - from,
            height: hi - lo,
        },
        Axis::Vertical => Rect {
            x: boundary + lo,
            y: from,
            width: hi - lo,
            height: to - from,
        },
    };
    let Edge { line, color } = edge;
    if line.double {
        out.push(rect_item(band(-1.0, 0.0, start, end), color, cells));
        out.push(rect_item(band(1.0, 2.0, start, end), color, cells));
        return;
    }
    if line.dashes.is_empty() {
        out.push(rect_item(
            band(line.band.0, line.band.1, start, end),
            color,
            cells,
        ));
        return;
    }
    // Each dash is a rectangle of its own, the last cut at the end.
    let mut at = start;
    'cycles: loop {
        for &(on, off) in line.dashes {
            if at >= end {
                break 'cycles;
            }
            out.push(rect_item(
                band(line.band.0, line.band.1, at, (at + on).min(end)),
                color,
                cells,
            ));
            at += on + off;
        }
    }
}

/// The unit after `unit` among the visible units `along`.
fn next_along(along: &[u32], unit: u32) -> Option<u32> {
    along.iter().find(|candidate| **candidate > unit).copied()
}

/// The borders of the cells of a page.
pub struct BorderSource;

impl BorderSource {
    /// The visible units of `cells` along one axis, with the visible unit
    /// before the first and after the last (which share the outer edges).
    fn visible(
        sheet: &SheetView<'_>,
        axis_rows: bool,
        cells: &CellRange,
    ) -> (Vec<u32>, Option<u32>, Option<u32>) {
        let g = sheet.geometry;
        let size = |unit: u32| {
            if axis_rows {
                g.row_height(unit)
            } else {
                g.column_width(unit)
            }
        };
        let (units, limit) = if axis_rows {
            (
                sheet.visible_rows(cells),
                oxoffice_xlsx_oxml::reference::MAX_ROWS,
            )
        } else {
            (
                sheet.visible_columns(cells),
                oxoffice_xlsx_oxml::reference::MAX_COLUMNS,
            )
        };
        let before = units
            .first()
            .and_then(|first| (0..*first).rev().find(|unit| size(*unit) > 0.0));
        let after = units
            .last()
            .and_then(|last| (*last + 1..limit).find(|unit| size(*unit) > 0.0));
        (units, before, after)
    }

    /// The lines that cross a run at one of its ends: the edge a unit
    /// (the row above and the row below a horizontal run, the columns left
    /// and right of a vertical one) has at the boundary `(before, after)` of
    /// the units along the run, perpendicular to it.
    fn crossing(
        sheet: &SheetView<'_>,
        merges: &[CellRange],
        axis: Axis,
        along: (Option<u32>, Option<u32>),
        across: (Option<u32>, Option<u32>),
    ) -> (Option<Edge>, Option<Edge>) {
        let perpendicular = if axis == Axis::Horizontal {
            Axis::Vertical
        } else {
            Axis::Horizontal
        };
        let at = |unit: Option<u32>| {
            let unit = unit?;
            let cell = |along: Option<u32>| {
                along.map(|along| match axis {
                    Axis::Horizontal => (unit, along),
                    Axis::Vertical => (along, unit),
                })
            };
            edge_between(sheet, merges, perpendicular, cell(along.0), cell(along.1))
        };
        (at(across.0), at(across.1))
    }

    /// The edges of one axis: `across` are the units (rows for horizontal
    /// edges) whose boundaries are drawn, `along` the units each edge runs
    /// over.
    ///
    /// A run of cells with one line is one rectangle, and where a vertical
    /// and a horizontal line meet, one of them takes the corner as Excel
    /// draws it (`Q04`, `Q06`): a horizontal run starts after the vertical
    /// line at its start and ends at the outer edge of the one at its end; a
    /// vertical run starts at the outer edge of a horizontal line that begins
    /// at it, and after one that ends at it. Without a crossing line a run
    /// goes from its boundary to one point past the last. Of two runs that
    /// meet, the heavier keeps the pixel they share.
    #[allow(clippy::too_many_arguments)]
    fn edges(
        sheet: &SheetView<'_>,
        merges: &[CellRange],
        axis: Axis,
        across: &[u32],
        before: Option<u32>,
        after: Option<u32>,
        along: &[u32],
        out: &mut Vec<SheetItem>,
    ) {
        struct Run {
            first: u32,
            last: u32,
            edge: Edge,
            start: f64,
            end: f64,
        }
        let g = sheet.geometry;
        let cell = |across: u32, along: u32| match axis {
            Axis::Horizontal => (across, along),
            Axis::Vertical => (along, across),
        };
        let boundary_of = |unit: u32| match axis {
            Axis::Horizontal => g.y(unit),
            Axis::Vertical => g.x(unit),
        };
        let along_at = |unit: u32| match axis {
            Axis::Horizontal => g.x(unit),
            Axis::Vertical => g.y(unit),
        };
        let visible = |unit: u32| match axis {
            Axis::Horizontal => g.column_width(unit) > 0.0,
            Axis::Vertical => g.row_height(unit) > 0.0,
        };
        // One boundary for each visible unit, and the last one past the end.
        let mut boundaries: Vec<(Option<u32>, Option<u32>, f64)> = Vec::new();
        for (index, &unit) in across.iter().enumerate() {
            let previous = if index == 0 {
                before
            } else {
                Some(across[index - 1])
            };
            boundaries.push((previous, Some(unit), boundary_of(unit)));
        }
        if let Some(&last) = across.last() {
            boundaries.push((Some(last), after, boundary_of(last + 1)));
        }
        for (previous, next, position) in boundaries {
            // The runs of cells with the same line, in order.
            let mut runs: Vec<Run> = Vec::new();
            for &unit in along {
                let edge = edge_between(
                    sheet,
                    merges,
                    axis,
                    previous.map(|across| cell(across, unit)),
                    next.map(|across| cell(across, unit)),
                );
                match (edge, runs.last_mut()) {
                    (Some(edge), Some(run))
                        if run.edge == edge && next_along(along, run.last) == Some(unit) =>
                    {
                        run.last = unit;
                    }
                    (Some(edge), _) => runs.push(Run {
                        first: unit,
                        last: unit,
                        edge,
                        start: 0.0,
                        end: 0.0,
                    }),
                    (None, _) => {}
                }
            }
            for run in &mut runs {
                let first_before = along
                    .iter()
                    .position(|unit| *unit == run.first)
                    .and_then(|at| at.checked_sub(1).map(|at| along[at]))
                    .or_else(|| (0..run.first).rev().find(|unit| visible(*unit)));
                let after_last = along
                    .iter()
                    .find(|unit| **unit > run.last)
                    .copied()
                    .or_else(|| Some(run.last + 1));
                let (at_start, at_end) = (
                    Self::crossing(
                        sheet,
                        merges,
                        axis,
                        (first_before, Some(run.first)),
                        (previous, next),
                    ),
                    Self::crossing(
                        sheet,
                        merges,
                        axis,
                        (Some(run.last), after_last),
                        (previous, next),
                    ),
                );
                let hi = |edge: Option<Edge>| edge.map(|edge| edge.line.band.1);
                let lo = |edge: Option<Edge>| edge.map(|edge| edge.line.band.0);
                let most = |a: Option<f64>, b: Option<f64>| match (a, b) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    (a, b) => a.or(b),
                };
                let start = match axis {
                    // The vertical line at the start has the corner.
                    Axis::Horizontal => most(hi(at_start.0), hi(at_start.1)),
                    // A line that ends here is drawn over the corner; one that
                    // begins here is under the vertical.
                    Axis::Vertical => match (at_start.0, at_start.1) {
                        (None, Some(right)) => lo(Some(right)),
                        (left, right) => most(hi(left), hi(right)),
                    },
                };
                let end = most(hi(at_end.0), hi(at_end.1));
                run.start = along_at(run.first) + start.unwrap_or(0.0);
                run.end = along_at(run.last + 1) + end.unwrap_or(1.0);
            }
            // Two runs that meet share a pixel: the heavier keeps it.
            for at in 1..runs.len() {
                let (head, tail) = runs.split_at_mut(at);
                let (earlier, later) = (&mut head[at - 1], &mut tail[0]);
                if earlier.end > later.start {
                    if earlier.edge.line.rank >= later.edge.line.rank {
                        later.start = earlier.end;
                    } else {
                        earlier.end = later.start;
                    }
                }
            }
            for run in runs {
                let (a, b) = (
                    previous.or(next).unwrap_or(0),
                    next.or(previous).unwrap_or(0),
                );
                let ((r0, c0), (r1, c1)) = match axis {
                    Axis::Horizontal => ((a.min(b), run.first), (a.max(b), run.last)),
                    Axis::Vertical => ((run.first, a.min(b)), (run.last, a.max(b))),
                };
                draw(
                    axis,
                    position,
                    run.start,
                    run.end,
                    run.edge,
                    cells_of(r0, c0, r1, c1),
                    out,
                );
            }
        }
    }

    fn diagonals(
        sheet: &SheetView<'_>,
        merges: &[CellRange],
        cells: &CellRange,
        out: &mut Vec<SheetItem>,
    ) {
        let g = sheet.geometry;
        let mut draw_box = |range: CellRange, style: &ResolvedStyle| {
            let border = &style.border;
            let Some(edge) = edge_of(&border.diagonal) else {
                return;
            };
            let (x0, y0) = (g.x(range.first.column), g.y(range.first.row));
            let (x1, y1) = (g.x(range.last.column + 1), g.y(range.last.row + 1));
            let width = edge.line.band.1 - edge.line.band.0;
            let dash = edge.line.dashes.first().copied();
            let mut line = |from: Point, to: Point| {
                out.push(SheetItem {
                    bounds: Rect {
                        x: x0,
                        y: y0,
                        width: x1 - x0,
                        height: y1 - y0,
                    },
                    cells: range,
                    element: PositionedElement::Line {
                        start: from,
                        end: to,
                        width,
                        color: edge.color,
                        dash_pattern: dash,
                    },
                });
            };
            if border.diagonal_up {
                line(Point { x: x0, y: y1 }, Point { x: x1, y: y0 });
            }
            if border.diagonal_down {
                line(Point { x: x0, y: y0 }, Point { x: x1, y: y1 });
            }
        };
        for row in sheet.visible_rows(cells) {
            for column in sheet.visible_columns(cells) {
                if SheetView::merge_of(merges, row, column).is_some() {
                    continue;
                }
                if let Some(style) = sheet.style_at(row, column) {
                    draw_box(cells_of(row, column, row, column), &style);
                }
            }
        }
        for merge in merges {
            if let Some(style) = sheet.style_at(merge.first.row, merge.first.column) {
                draw_box(*merge, &style);
            }
        }
    }
}

impl ItemSource for BorderSource {
    fn items(
        &mut self,
        sheet: &SheetView<'_>,
        _services: &mut Services<'_, '_>,
        cells: &CellRange,
        out: &mut Vec<SheetItem>,
    ) {
        let merges = sheet.merges_in(cells);
        let (rows, row_before, row_after) = Self::visible(sheet, true, cells);
        let (columns, column_before, column_after) = Self::visible(sheet, false, cells);
        Self::edges(
            sheet,
            &merges,
            Axis::Horizontal,
            &rows,
            row_before,
            row_after,
            &columns,
            out,
        );
        Self::edges(
            sheet,
            &merges,
            Axis::Vertical,
            &columns,
            column_before,
            column_after,
            &rows,
            out,
        );
        Self::diagonals(sheet, &merges, cells, out);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::geometry::{Runs, SheetGeometry};
    use crate::input::{CellInput, SheetFormat, SheetInput, SheetKind, ValueKind};
    use crate::items::Diagnostics;
    use crate::metrics::Metrics;
    use oxoffice_layout::FontManager;
    use oxoffice_xlsx_oxml::resolved_style::{BorderSide, Color as StyleColor, ColorSource};

    fn colour(rgb: &str) -> Option<StyleColor> {
        Some(StyleColor {
            rgb: Some(rgb.to_owned()),
            source: ColorSource::Rgb,
            tint: 0.0,
        })
    }

    fn side(style: &str, rgb: &str) -> BorderSide {
        BorderSide {
            style: style.to_owned(),
            color: colour(rgb),
        }
    }

    /// A style with a solid fill and a side of its border, as the tests of
    /// this module put them on cells.
    fn style(fill: Option<&str>, edit: impl FnOnce(&mut ResolvedStyle)) -> Arc<ResolvedStyle> {
        let mut style = crate::tests::blank_style();
        if let Some(fill) = fill {
            style.fill = Fill::Pattern {
                pattern: "solid".to_owned(),
                foreground: colour(fill),
                background: None,
            };
        }
        edit(&mut style);
        Arc::new(style)
    }

    fn cell(at: &str, style: Arc<ResolvedStyle>) -> CellInput {
        let at = CellRef::parse(at).unwrap();
        CellInput {
            row: at.row,
            column: at.column,
            text: String::new(),
            kind: ValueKind::Empty,
            style,
            stale: false,
            ..CellInput::default()
        }
    }

    /// The fills then the borders of A1:C3 of a sheet of columns 53 points
    /// wide and rows 14 high holding these cells and merges, as rectangles
    /// `[x, y, width, height]` with their colour.
    fn ink(cells: Vec<CellInput>, merges: &[&str]) -> Vec<([f64; 4], String)> {
        items_of(cells, merges)
            .into_iter()
            .filter_map(|item| match item.element {
                PositionedElement::FilledRect { rect, color } => {
                    Some(([rect.x, rect.y, rect.width, rect.height], color.to_hex()))
                }
                _ => None,
            })
            .collect()
    }

    fn items_of(cells: Vec<CellInput>, merges: &[&str]) -> Vec<SheetItem> {
        items_with(cells, merges, 53.0, "A1:C3")
    }

    /// The fills and borders of `region` of a sheet of columns `width` points
    /// wide and rows 14 high.
    fn items_with(
        cells: Vec<CellInput>,
        merges: &[&str],
        width: f64,
        region: &str,
    ) -> Vec<SheetItem> {
        let input = SheetInput {
            name: "S".to_owned(),
            kind: SheetKind::Worksheet,
            page_setup: crate::tests::blank_setup(),
            format: SheetFormat::default(),
            columns: Vec::new(),
            rows: Vec::new(),
            cells,
            merges: Vec::new(),
            print_ranges: Vec::new(),
            ..SheetInput::default()
        };
        let geometry = SheetGeometry::new(
            Runs::new(16_384, width, &[]),
            Runs::new(1_048_576, 14.0, &[]),
        );
        let merges: Vec<CellRange> = merges
            .iter()
            .map(|merge| CellRange::parse(merge).unwrap())
            .collect();
        let normal = crate::tests::blank_style();
        let view = SheetView::new(&input, &geometry, &merges, &normal, &[]);
        let mut fonts = FontManager::new_deterministic().unwrap();
        let mut metrics = Metrics::new(&mut fonts).with_model(crate::PageModel::Mac);
        let mut diagnostics = Diagnostics::default();
        let mut services = Services {
            metrics: &mut metrics,
            diagnostics: &mut diagnostics,
        };
        let region = CellRange::parse(region).unwrap();
        let mut items = Vec::new();
        FillSource.items(&view, &mut services, &region, &mut items);
        BorderSource.items(&view, &mut services, &region, &mut items);
        items
    }

    #[test]
    fn a_run_of_cells_with_one_fill_is_one_rectangle_a_point_wider_and_taller() {
        let yellow = style(Some("FFFF00"), |_| {});
        let green = style(Some("00FF00"), |_| {});
        let drawn = ink(
            vec![
                cell("A1", yellow.clone()),
                cell("B1", yellow),
                cell("C1", green),
            ],
            &[],
        );
        assert_eq!(
            drawn,
            [
                ([0.0, 0.0, 107.0, 15.0], "FFFF00".to_owned()),
                ([106.0, 0.0, 54.0, 15.0], "00FF00".to_owned()),
            ]
        );
    }

    #[test]
    fn a_shared_edge_is_drawn_once_by_the_heavier_side_and_runs_join() {
        let thin = |edit: fn(&mut ResolvedStyle)| style(None, edit);
        // A1 and B1: A1's right is thin black, B1's left thick red; A1 and
        // A2: both thin, the bottom of A1 and the top of A2 black.
        let drawn = ink(
            vec![
                cell(
                    "A1",
                    thin(|s| {
                        s.border.right = side("thin", "000000");
                        s.border.bottom = side("thin", "000000");
                    }),
                ),
                cell("B1", thin(|s| s.border.left = side("thick", "FF0000"))),
                cell("A2", thin(|s| s.border.top = side("thin", "000000"))),
                cell("B2", thin(|s| s.border.top = side("thin", "000000"))),
            ],
            &[],
        );
        assert_eq!(
            drawn,
            [
                // The row boundary after row 1: A2's and B2's tops and A1's
                // bottom are one thin line over both columns.
                ([0.0, 14.0, 107.0, 1.0], "000000".to_owned()),
                // The column boundary at 53: thick red wins, three points
                // wide from one before it, over row 1.
                ([52.0, 0.0, 3.0, 15.0], "FF0000".to_owned()),
            ]
        );
    }

    #[test]
    fn a_double_border_is_two_lines_round_the_boundary_pixel() {
        let drawn = ink(
            vec![cell(
                "A2",
                style(None, |s| s.border.top = side("double", "0000FF")),
            )],
            &[],
        );
        assert_eq!(
            drawn,
            [
                ([0.0, 13.0, 54.0, 1.0], "0000FF".to_owned()),
                ([0.0, 15.0, 54.0, 1.0], "0000FF".to_owned()),
            ]
        );
    }

    /// `Q06`, the six merged ranges of the probe in one sheet (columns of 64
    /// points, rows of 14, three by three each), against the rectangles of
    /// Excel's export: `[x, y, width, height]` from the top-left of A1.
    #[test]
    fn merged_ranges_draw_the_fill_and_outline_excel_draws() {
        let red = |edit: &dyn Fn(&mut ResolvedStyle)| style(None, |s| edit(s));
        let all = |rgb: &'static str| {
            move |s: &mut ResolvedStyle| {
                s.border.left = side("thin", rgb);
                s.border.right = side("thin", rgb);
                s.border.top = side("thin", rgb);
                s.border.bottom = side("thin", rgb);
            }
        };
        fn block(
            cells: &mut Vec<CellInput>,
            top: u32,
            left: u32,
            master: Arc<ResolvedStyle>,
            others: &dyn Fn(u32, u32) -> Option<Arc<ResolvedStyle>>,
        ) {
            for r in 0..3 {
                for c in 0..3 {
                    let at = format!("{}{}", (b'A' + (left + c) as u8) as char, top + r + 1);
                    let style = if (r, c) == (0, 0) {
                        Some(master.clone())
                    } else {
                        others(r, c)
                    };
                    if let Some(style) = style {
                        cells.push(cell(&at, style));
                    }
                }
            }
        }
        let mut cells = Vec::new();
        // a: the first cell's border alone.
        block(&mut cells, 2, 0, red(&all("FF0000")), &|_, _| None);
        // b: the border of the other cells alone.
        block(&mut cells, 2, 4, red(&|_| {}), &|_, _| {
            Some(red(&all("0000FF")))
        });
        // c: the outer sides on the cells along each edge, the first cell none.
        block(&mut cells, 2, 8, red(&|_| {}), &|r, c| {
            Some(red(&move |s| {
                if r == 0 {
                    s.border.top = side("thin", "000000");
                }
                if r == 2 {
                    s.border.bottom = side("thin", "000000");
                }
                if c == 0 {
                    s.border.left = side("thin", "000000");
                }
                if c == 2 {
                    s.border.right = side("thin", "000000");
                }
            }))
        });
        // d: a yellow first cell, green others.
        block(&mut cells, 8, 0, style(Some("FFFF00"), |_| {}), &|_, _| {
            Some(style(Some("00FF00"), |_| {}))
        });
        // e: the first cell thin red all round, a thick blue left on the cell
        // right of the middle row.
        block(&mut cells, 8, 4, red(&all("FF0000")), &|_, _| None);
        cells.push(cell(
            "H10",
            red(&|s| s.border.left = side("thick", "0000FF")),
        ));
        // f: a thick bottom on the first cell, a thin red top on the cell below.
        block(
            &mut cells,
            8,
            9,
            red(&|s| s.border.bottom = side("thick", "000000")),
            &|_, _| None,
        );
        cells.push(cell("J12", red(&|s| s.border.top = side("thin", "FF0000"))));
        cells.sort_by_key(|cell| (cell.row, cell.column));
        let merges = ["A3:C5", "E3:G5", "I3:K5", "A9:C11", "E9:G11", "J9:L11"];
        let mut drawn: Vec<([f64; 4], String)> = items_with(cells, &merges, 64.0, "A1:N14")
            .into_iter()
            .filter_map(|item| match item.element {
                PositionedElement::FilledRect { rect, color } => Some((
                    [rect.x, rect.y, rect.x + rect.width, rect.y + rect.height],
                    color.to_hex(),
                )),
                _ => None,
            })
            .collect();
        drawn.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(&b.1)));
        let (red, blue, black, yellow) = ("FF0000", "0000FF", "000000", "FFFF00");
        let mut expected: Vec<([f64; 4], String)> = [
            ([0.0, 112.0, 193.0, 155.0], yellow),
            ([1.0, 28.0, 193.0, 29.0], red),
            ([320.0, 28.0, 449.0, 29.0], blue),
            ([1.0, 70.0, 193.0, 71.0], red),
            ([257.0, 70.0, 449.0, 71.0], blue),
            ([256.0, 42.0, 257.0, 71.0], blue),
            ([448.0, 29.0, 449.0, 71.0], blue),
            ([448.0, 113.0, 449.0, 126.0], red),
            ([447.0, 126.0, 450.0, 141.0], blue),
            ([257.0, 154.0, 449.0, 155.0], red),
            ([0.0, 28.0, 1.0, 71.0], red),
            ([192.0, 29.0, 193.0, 71.0], red),
            ([448.0, 141.0, 449.0, 155.0], red),
            ([704.0, 29.0, 705.0, 71.0], black),
            ([256.0, 112.0, 257.0, 155.0], red),
            ([512.0, 42.0, 513.0, 71.0], black),
            ([576.0, 28.0, 705.0, 29.0], black),
            ([513.0, 70.0, 705.0, 71.0], black),
            ([257.0, 112.0, 449.0, 113.0], red),
            ([576.0, 153.0, 769.0, 156.0], black),
        ]
        .into_iter()
        .map(|(rect, color)| (rect, color.to_owned()))
        .collect();
        expected.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(&b.1)));
        assert_eq!(drawn, expected);
    }

    /// `Q05` pairs 9 and 10 (thin red against thin blue, then the reverse), on
    /// a vertical and a horizontal edge: Excel draws blue both times.
    #[test]
    fn two_lines_of_one_weight_are_decided_by_colour_not_by_position() {
        for (first, second) in [("FF0000", "0000FF"), ("0000FF", "FF0000")] {
            let drawn = ink(
                vec![
                    cell(
                        "A1",
                        style(None, |s| {
                            s.border.right = side("thin", first);
                            s.border.bottom = side("thin", first);
                        }),
                    ),
                    cell("B1", style(None, |s| s.border.left = side("thin", second))),
                    cell("A2", style(None, |s| s.border.top = side("thin", second))),
                ],
                &[],
            );
            assert_eq!(
                drawn,
                [
                    ([0.0, 14.0, 54.0, 1.0], "0000FF".to_owned()),
                    ([53.0, 0.0, 1.0, 15.0], "0000FF".to_owned()),
                ],
                "{first} then {second}"
            );
        }
        // A heavier line wins whatever its colour, or its cell.
        let drawn = ink(
            vec![
                cell(
                    "A1",
                    style(None, |s| s.border.right = side("medium", "FF0000")),
                ),
                cell(
                    "B1",
                    style(None, |s| s.border.left = side("thin", "0000FF")),
                ),
            ],
            &[],
        );
        assert_eq!(drawn, [([52.0, 0.0, 2.0, 15.0], "FF0000".to_owned())]);
    }

    /// `Q04`: the cycle of dash and gap of each style that has one, thin
    /// (1 point) or medium (2), each dash a rectangle of its own.
    #[test]
    fn a_dashed_border_is_a_run_of_rectangles_in_the_cycle_excel_draws() {
        for (name, height, widths, gaps) in [
            ("dashed", 1.0, &[3.0][..], &[1.0][..]),
            ("mediumDashed", 2.0, &[9.0], &[3.0]),
            ("dashDot", 1.0, &[9.0, 3.0], &[3.0]),
            ("mediumDashDot", 2.0, &[9.0, 3.0], &[3.0]),
            ("dashDotDot", 1.0, &[9.0, 3.0, 3.0], &[3.0]),
            ("mediumDashDotDot", 2.0, &[9.0, 3.0, 3.0], &[3.0]),
            ("slantDashDot", 1.0, &[11.0, 5.0], &[1.0]),
        ] {
            let items = items_with(
                vec![cell(
                    "A1",
                    style(None, |s| s.border.top = side(name, "000000")),
                )],
                &[],
                200.0,
                "A1:A1",
            );
            let rects: Vec<Rect> = items
                .iter()
                .filter_map(|item| match &item.element {
                    PositionedElement::FilledRect { rect, .. }
                        if rect.width > 1.0 || rect.height == height =>
                    {
                        Some(*rect)
                    }
                    _ => None,
                })
                .filter(|rect| rect.height == height && rect.y <= 0.0 + 1.0)
                .collect();
            // Leave out the first and the last, which the ends cut.
            let inner = &rects[1..rects.len() - 1];
            assert!(inner.len() >= 6, "{name}: {rects:?}");
            for (at, rect) in inner.iter().enumerate() {
                assert_eq!(
                    rect.width,
                    widths[(at + 1) % widths.len()],
                    "{name} dash {at}"
                );
            }
            for (at, pair) in inner.windows(2).enumerate() {
                let gap = pair[1].x - (pair[0].x + pair[0].width);
                assert_eq!(gap, gaps[(at + 1) % gaps.len()], "{name} gap {at}");
            }
        }
    }

    #[test]
    fn a_hatch_pattern_is_the_eight_point_tile_excel_draws() {
        let pattern = |name: &str| {
            style(None, |s| {
                s.fill = Fill::Pattern {
                    pattern: name.to_owned(),
                    foreground: colour("FF0000"),
                    background: colour("FFFF00"),
                }
            })
        };
        let tile = |name: &str| {
            let items = items_of(vec![cell("A1", pattern(name))], &[]);
            let [
                SheetItem {
                    element:
                        PositionedElement::Path(PathElement {
                            fill:
                                Some(Paint::Grid {
                                    columns,
                                    rows,
                                    colors,
                                    ..
                                }),
                            ..
                        }),
                    ..
                },
            ] = items.as_slice()
            else {
                panic!("one patterned rectangle: {items:?}");
            };
            assert_eq!((*columns, *rows), (8, 8));
            colors
                .chunks(8)
                .map(|row| {
                    row.iter()
                        .map(|c| if c.to_hex() == "FF0000" { '1' } else { '0' })
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            tile("gray125"),
            [
                "10001000", "00000000", "00100010", "00000000", "10001000", "00000000", "00100010",
                "00000000"
            ]
        );
        assert_eq!(
            tile("darkHorizontal")[..4],
            ["11111111", "11111111", "00000000", "00000000"]
        );
        // `none` draws nothing.
        assert!(items_of(vec![cell("A1", pattern("none"))], &[]).is_empty());
    }
}
