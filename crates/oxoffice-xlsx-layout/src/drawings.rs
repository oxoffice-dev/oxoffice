//! Pictures and charts: the anchored objects of a sheet, placed through the
//! geometry and drawn over the cells' ink (an [`ItemSource`] registered after
//! the text).
//!
//! The export places an object by the cells its anchor names, whatever the
//! anchor kind: a two-cell anchor stretches from its first cell to its last
//! through the sheet's own columns and rows, so a hidden row under it
//! shortens it (`render-anchors`, "Hidden rows"). An object that a page break
//! cuts is drawn on every page it reaches, cut at the page's cells. Shapes,
//! text boxes, groups and connectors are not drawn yet: a diagnostic names
//! each.

use std::sync::Arc;

use oxoffice_layout::{GroupElement, MediaId, Path, PositionedElement, Rect, Transform};
use oxoffice_xlsx_oxml::drawing::{Anchor, EMU_PER_POINT, Marker, ObjectKind, Placement};
use oxoffice_xlsx_oxml::{CellRange, CellRef};

use crate::geometry::SheetGeometry;
use crate::input::{DrawingContent, WorkbookInput};
use crate::items::{ItemSource, Services, SheetItem};
use crate::pages::print_titles;
use crate::view::SheetView;

fn points(emu: f64) -> f64 {
    emu / EMU_PER_POINT
}

fn at_marker(g: &SheetGeometry, marker: &Marker) -> (f64, f64) {
    (
        g.x(marker.column) + points(marker.column_offset),
        g.y(marker.row) + points(marker.row_offset),
    )
}

/// Where an anchor puts its object, in points from the top-left of A1.
pub fn anchor_rect(g: &SheetGeometry, anchor: &Anchor) -> Rect {
    match anchor.placement {
        Placement::TwoCell { from, to } => {
            let (x0, y0) = at_marker(g, &from);
            let (x1, y1) = at_marker(g, &to);
            Rect {
                x: x0,
                y: y0,
                width: (x1 - x0).max(0.0),
                height: (y1 - y0).max(0.0),
            }
        }
        Placement::OneCell {
            from,
            width,
            height,
        } => {
            let (x, y) = at_marker(g, &from);
            Rect {
                x,
                y,
                width: points(width),
                height: points(height),
            }
        }
        Placement::Absolute {
            x,
            y,
            width,
            height,
        } => Rect {
            x: points(x),
            y: points(y),
            width: points(width),
            height: points(height),
        },
    }
}

/// The cells an object covers: those under its first and last points (a point
/// on a boundary belongs to the cell that ends there).
pub fn anchor_cells(g: &SheetGeometry, rect: Rect) -> CellRange {
    let end = |position: f64, size: f64, unit_at: &dyn Fn(f64) -> Option<u32>| {
        let last = position + size;
        unit_at((last - 1e-6).max(position)).unwrap_or(0)
    };
    let first_column = g.column_at(rect.x.max(0.0)).unwrap_or(0);
    let first_row = g.row_at(rect.y.max(0.0)).unwrap_or(0);
    let last_column = end(rect.x.max(0.0), rect.width, &|x| g.column_at(x)).max(first_column);
    let last_row = end(rect.y.max(0.0), rect.height, &|y| g.row_at(y)).max(first_row);
    CellRange::new(
        CellRef::new(first_row, first_column),
        CellRef::new(last_row, last_column),
    )
}

/// The cells the printed extent of a sheet's drawings reaches, for a sheet
/// without a print area (the used range takes in its objects).
pub fn drawings_extent(sheet: &crate::input::SheetInput, g: &SheetGeometry) -> Option<CellRange> {
    let mut extent: Option<CellRange> = None;
    for drawing in &sheet.drawings {
        if !drawing.anchor.prints {
            continue;
        }
        let cells = anchor_cells(g, anchor_rect(g, &drawing.anchor));
        extent = Some(match extent {
            Some(so_far) => CellRange::new(
                CellRef::new(0, 0),
                CellRef::new(
                    so_far.last.row.max(cells.last.row),
                    so_far.last.column.max(cells.last.column),
                ),
            ),
            None => CellRange::new(CellRef::new(0, 0), cells.last),
        });
    }
    extent
}

/// What an object that is not drawn is called in a diagnostic.
fn describe(kind: &str) -> &'static str {
    match kind {
        "sp" => "a shape or text box",
        "cxnSp" => "a connector",
        "grpSp" => "a group of shapes",
        "contentPart" => "an embedded content part",
        _ => "an object of another kind",
    }
}

struct Placed {
    index: usize,
    rect: Rect,
    cells: CellRange,
}

/// The pictures and charts of a sheet.
#[derive(Default)]
pub struct DrawingSource {
    theme: Option<Arc<oxoffice_drawing::theme::CT_OfficeStyleSheet>>,
    placed: Vec<Placed>,
}

fn flipped(horizontal: bool, vertical: bool, rect: Rect) -> Option<Transform> {
    if !horizontal && !vertical {
        return None;
    }
    let (sx, sy) = (
        if horizontal { -1.0 } else { 1.0 },
        if vertical { -1.0 } else { 1.0 },
    );
    Some(Transform {
        a: sx,
        d: sy,
        e: if horizontal {
            2.0 * rect.x + rect.width
        } else {
            0.0
        },
        f: if vertical {
            2.0 * rect.y + rect.height
        } else {
            0.0
        },
        ..Transform::IDENTITY
    })
}

fn group(transform: Transform, clip: Option<Path>, child: PositionedElement) -> PositionedElement {
    PositionedElement::Group(GroupElement {
        transform,
        clip,
        opacity: 1.0,
        effects: Vec::new(),
        children: vec![child],
    })
}

/// The box a rotated rectangle covers.
fn rotated_bounds(rect: Rect, degrees: f64) -> Rect {
    if degrees % 360.0 == 0.0 {
        return rect;
    }
    let (sin, cos) = degrees.to_radians().sin_cos();
    let width = rect.width * cos.abs() + rect.height * sin.abs();
    let height = rect.width * sin.abs() + rect.height * cos.abs();
    Rect {
        x: rect.x + (rect.width - width) / 2.0,
        y: rect.y + (rect.height - height) / 2.0,
        width,
        height,
    }
}

impl DrawingSource {
    fn picture(
        anchor: &Anchor,
        rect: Rect,
        data: &Arc<Vec<u8>>,
        content_type: &str,
    ) -> PositionedElement {
        let [left, top, right, bottom] = anchor.crop;
        let retained_width = (1.0 - left - right).max(0.01);
        let retained_height = (1.0 - top - bottom).max(0.01);
        let (width, height) = (rect.width / retained_width, rect.height / retained_height);
        let image_rect = Rect {
            x: rect.x - width * left,
            y: rect.y - height * top,
            width,
            height,
        };
        let mut element = PositionedElement::Image {
            rect: image_rect,
            data: data.to_vec(),
            content_type: content_type.to_owned(),
            media_id: MediaId::from_bytes(data),
        };
        if anchor.crop != [0.0; 4] {
            element = group(Transform::IDENTITY, Some(Path::rect(rect)), element);
        }
        element
    }

    fn orient(anchor: &Anchor, rect: Rect, mut element: PositionedElement) -> PositionedElement {
        if let Some(transform) = flipped(anchor.flip_horizontal, anchor.flip_vertical, rect) {
            element = group(transform, None, element);
        }
        if anchor.rotation % 360.0 != 0.0 {
            element = group(
                Transform::rotate_about(
                    anchor.rotation,
                    rect.x + rect.width / 2.0,
                    rect.y + rect.height / 2.0,
                ),
                None,
                element,
            );
        }
        element
    }

    /// Whether `cells` is a block of repeated print titles of a sheet that
    /// goes on past them: objects are drawn where they lie, not repeated.
    fn is_title_block(sheet: &SheetView<'_>, cells: &CellRange) -> bool {
        let Some(text) = sheet.input.page_setup.print_titles.as_deref() else {
            return false;
        };
        let titles = print_titles(text);
        let past_rows = |last: u32| {
            sheet.input.cells.last().is_some_and(|cell| cell.row > last)
                || sheet.input.drawings.iter().any(|d| {
                    anchor_cells(sheet.geometry, anchor_rect(sheet.geometry, &d.anchor))
                        .last
                        .row
                        > last
                })
        };
        let rows = titles
            .rows
            .is_some_and(|(a, b)| cells.first.row >= a && cells.last.row <= b && past_rows(b));
        let columns = titles.columns.is_some_and(|(a, b)| {
            cells.first.column >= a
                && cells.last.column <= b
                && sheet.input.cells.iter().any(|cell| cell.column > b)
        });
        rows || columns
    }
}

impl ItemSource for DrawingSource {
    fn begin_workbook(&mut self, input: &WorkbookInput) {
        self.theme = input.theme.clone();
    }

    fn begin_sheet(&mut self, sheet: &SheetView<'_>, services: &mut Services<'_, '_>) {
        self.placed.clear();
        let name = &sheet.input.name;
        for (index, drawing) in sheet.input.drawings.iter().enumerate() {
            if !drawing.anchor.prints {
                continue;
            }
            match &drawing.content {
                DrawingContent::Other(kind) => {
                    services.diagnostics.push(format!(
                        "sheet {name}: {} ({}) is not drawn",
                        describe(kind),
                        drawing.anchor.name
                    ));
                    continue;
                }
                DrawingContent::Unavailable(why) => {
                    let chart = matches!(drawing.anchor.kind, ObjectKind::Chart { .. });
                    services.diagnostics.push(format!(
                        "sheet {name}: {} could not be read ({why}){}",
                        drawing.anchor.name,
                        if chart {
                            ", a placeholder is drawn"
                        } else {
                            " and is not drawn"
                        }
                    ));
                    if !chart {
                        continue;
                    }
                }
                _ => {}
            }
            let rect = anchor_rect(sheet.geometry, &drawing.anchor);
            if rect.width <= 0.0 || rect.height <= 0.0 {
                continue;
            }
            let cells = anchor_cells(sheet.geometry, rect);
            self.placed.push(Placed { index, rect, cells });
        }
    }

    fn items(
        &mut self,
        sheet: &SheetView<'_>,
        services: &mut Services<'_, '_>,
        cells: &CellRange,
        out: &mut Vec<SheetItem>,
    ) {
        if self.placed.is_empty() || Self::is_title_block(sheet, cells) {
            return;
        }
        for placed in &self.placed {
            if !placed.cells.intersects(cells) {
                continue;
            }
            let drawing = &sheet.input.drawings[placed.index];
            let anchor = &drawing.anchor;
            let element = match &drawing.content {
                DrawingContent::Picture { data, content_type } => {
                    Self::picture(anchor, placed.rect, data, content_type)
                }
                DrawingContent::Chart(chart) => {
                    let default;
                    let theme = match &self.theme {
                        Some(theme) => theme.as_ref(),
                        None => {
                            default =
                                oxoffice_drawing::theme::CT_OfficeStyleSheet::office_default();
                            &default
                        }
                    };
                    let bounds = Rect {
                        x: 0.0,
                        y: 0.0,
                        width: placed.rect.width,
                        height: placed.rect.height,
                    };
                    let rendered = oxoffice_chart::render_chart(
                        chart,
                        bounds,
                        theme,
                        &oxoffice_drawing::color::ColorMap::default(),
                        services.metrics.fonts(),
                    );
                    let chart_group = match rendered {
                        Ok(drawn) => drawn,
                        Err(error) => {
                            services.diagnostics.push(format!(
                                "sheet {}: chart {} cannot be drawn ({error}), a placeholder is drawn",
                                sheet.input.name, anchor.name
                            ));
                            match oxoffice_chart::render_chart_placeholder(
                                bounds,
                                services.metrics.fonts(),
                            ) {
                                Ok(placeholder) => placeholder,
                                Err(_) => continue,
                            }
                        }
                    };
                    group(
                        Transform {
                            e: placed.rect.x,
                            f: placed.rect.y,
                            ..Transform::IDENTITY
                        },
                        None,
                        PositionedElement::Group(chart_group),
                    )
                }
                DrawingContent::Unavailable(_) => {
                    let bounds = Rect {
                        x: 0.0,
                        y: 0.0,
                        width: placed.rect.width,
                        height: placed.rect.height,
                    };
                    match oxoffice_chart::render_chart_placeholder(bounds, services.metrics.fonts())
                    {
                        Ok(placeholder) => group(
                            Transform {
                                e: placed.rect.x,
                                f: placed.rect.y,
                                ..Transform::IDENTITY
                            },
                            None,
                            PositionedElement::Group(placeholder),
                        ),
                        Err(_) => continue,
                    }
                }
                DrawingContent::Other(_) => continue,
            };
            let element = Self::orient(anchor, placed.rect, element);
            out.push(SheetItem {
                bounds: rotated_bounds(placed.rect, anchor.rotation),
                cells: placed.cells,
                element,
            });
        }
    }
}

/// The elements of a chartsheet's page: its chart over the printable area.
pub fn chartsheet_elements(
    sheet: &crate::input::SheetInput,
    page: &crate::paginate::PageBox,
    input: &WorkbookInput,
    services: &mut Services<'_, '_>,
) -> Vec<PositionedElement> {
    let Some(chart) = sheet
        .drawings
        .iter()
        .find_map(|drawing| match &drawing.content {
            DrawingContent::Chart(chart) => Some(chart),
            _ => None,
        })
    else {
        services.diagnostics.push(format!(
            "sheet {}: the chartsheet holds no chart that can be drawn",
            sheet.name
        ));
        return Vec::new();
    };
    let default;
    let theme = match &input.theme {
        Some(theme) => theme.as_ref(),
        None => {
            default = oxoffice_drawing::theme::CT_OfficeStyleSheet::office_default();
            &default
        }
    };
    let bounds = Rect {
        x: 0.0,
        y: 0.0,
        width: page.printable_width,
        height: page.printable_height,
    };
    match oxoffice_chart::render_chart(
        chart,
        bounds,
        theme,
        &oxoffice_drawing::color::ColorMap::default(),
        services.metrics.fonts(),
    ) {
        Ok(drawn) => vec![group(
            Transform {
                e: page.left,
                f: page.top,
                ..Transform::IDENTITY
            },
            None,
            PositionedElement::Group(drawn),
        )],
        Err(error) => {
            services.diagnostics.push(format!(
                "sheet {}: the chart cannot be drawn ({error})",
                sheet.name
            ));
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Runs;
    use oxoffice_xlsx_oxml::reference::{MAX_COLUMNS, MAX_ROWS};

    fn geometry(hidden_rows: &[(u32, u32)]) -> SheetGeometry {
        let explicit: Vec<(u32, u32, f64)> =
            hidden_rows.iter().map(|(a, b)| (*a, *b, 0.0)).collect();
        SheetGeometry::new(
            Runs::new(MAX_COLUMNS, 76.0, &[]),
            Runs::new(MAX_ROWS, 14.0, &explicit),
        )
    }

    fn anchor(placement: Placement) -> Anchor {
        Anchor {
            placement,
            edit_as: "twoCell".into(),
            kind: ObjectKind::Picture {
                embed: "rId1".into(),
            },
            name: "Picture 1".into(),
            prints: true,
            crop: [0.0; 4],
            rotation: 0.0,
            flip_horizontal: false,
            flip_vertical: false,
        }
    }

    fn marker(column: u32, column_offset: f64, row: u32, row_offset: f64) -> Marker {
        Marker {
            column,
            column_offset,
            row,
            row_offset,
        }
    }

    #[test]
    fn each_kind_of_anchor_puts_its_object_where_its_cells_and_size_say() {
        let g = geometry(&[]);
        let two = anchor(Placement::TwoCell {
            from: marker(3, 0.0, 1, 0.0),
            to: marker(5, 447_675.0, 6, 119_063.0),
        });
        let rect = anchor_rect(&g, &two);
        assert_eq!((rect.x, rect.y), (278.0 - 50.0, 14.0));
        assert!((rect.width - 187.25).abs() < 1e-9 && (rect.height - 79.375).abs() < 1e-3);
        let one = anchor(Placement::OneCell {
            from: marker(1, 127_000.0, 2, 0.0),
            width: 254_000.0,
            height: 127_000.0,
        });
        let rect = anchor_rect(&g, &one);
        assert_eq!(
            (rect.x, rect.y, rect.width, rect.height),
            (86.0, 28.0, 20.0, 10.0)
        );
        let absolute = anchor(Placement::Absolute {
            x: 127_000.0,
            y: 254_000.0,
            width: 12_700.0,
            height: 12_700.0,
        });
        let rect = anchor_rect(&g, &absolute);
        assert_eq!((rect.x, rect.y), (10.0, 20.0));
    }

    #[test]
    fn a_hidden_row_under_a_two_cell_object_shortens_it() {
        let two = anchor(Placement::TwoCell {
            from: marker(1, 0.0, 2, 0.0),
            to: marker(4, 28_575.0, 16, 47_625.0),
        });
        let plain = anchor_rect(&geometry(&[]), &two);
        let hidden = anchor_rect(&geometry(&[(3, 5)]), &two);
        // `render-anchors`: three hidden rows of 14 points take 42 from it.
        assert!((plain.height - hidden.height - 42.0).abs() < 1e-9);
    }

    #[test]
    fn the_cells_of_an_object_end_at_the_cell_its_last_point_is_in() {
        let g = geometry(&[]);
        // A rectangle that ends exactly on a boundary stays in the cell before it.
        let cells = anchor_cells(
            &g,
            Rect {
                x: 0.0,
                y: 0.0,
                width: 152.0,
                height: 28.0,
            },
        );
        assert_eq!(cells.to_string(), "A1:B2");
        let cells = anchor_cells(
            &g,
            Rect {
                x: 10.0,
                y: 10.0,
                width: 152.0,
                height: 29.0,
            },
        );
        assert_eq!(cells.to_string(), "A1:C3");
    }

    #[test]
    fn a_rotated_rectangle_is_bounded_by_its_turned_box() {
        let turned = rotated_bounds(
            Rect {
                x: 0.0,
                y: 0.0,
                width: 100.0,
                height: 100.0,
            },
            45.0,
        );
        assert!((turned.width - 141.42).abs() < 0.01 && turned.x < 0.0);
    }

    fn images(elements: &[PositionedElement]) -> usize {
        elements
            .iter()
            .map(|element| match element {
                PositionedElement::Image { .. } => 1,
                PositionedElement::Group(group) => images(&group.children),
                _ => 0,
            })
            .sum()
    }

    /// A picture over rows 1 to 70 of a sheet that repeats rows 1 and 2.
    fn picture_over_titles() -> oxoffice_layout::LayoutResult {
        use crate::input::{CellInput, DrawingInput, SheetInput, ValueKind};
        use oxoffice_xlsx_oxml::resolved_style::ResolvedStyle;
        let mut style = ResolvedStyle::default();
        style.font.name = Some("Calibri".into());
        style.font.size = Some(11.0);
        let style = Arc::new(style);
        let cell = |row: u32| CellInput {
            row,
            column: 0,
            text: format!("row {row}"),
            kind: ValueKind::Text,
            style: Arc::clone(&style),
            stale: false,
        };
        let setup = oxoffice_xlsx_oxml::page_setup::PageSetup {
            print_titles: Some("S!$1:$2".into()),
            ..Default::default()
        };
        let sheet = SheetInput {
            name: "S".into(),
            page_setup: setup,
            cells: (0..120).map(cell).collect(),
            drawings: vec![DrawingInput {
                anchor: anchor(Placement::TwoCell {
                    from: marker(1, 0.0, 0, 0.0),
                    to: marker(3, 0.0, 69, 0.0),
                }),
                content: DrawingContent::Picture {
                    data: Arc::new(vec![0x89, b'P', b'N', b'G']),
                    content_type: "image/png".into(),
                },
            }],
            ..SheetInput::default()
        };
        let input = WorkbookInput {
            sheets: vec![sheet],
            normal: style,
            ..WorkbookInput::default()
        };
        let mut fonts = oxoffice_layout::FontManager::new_deterministic().unwrap();
        crate::layout(&input, &mut fonts).unwrap()
    }

    #[test]
    fn an_object_over_the_rows_of_the_print_titles_is_drawn_once_a_page_not_in_each_block() {
        let layout = picture_over_titles();
        assert_eq!(layout.pages.len(), 3);
        // Rows 1 to 48 on the first page, the titles and rows 49 to 94 on the
        // second: the picture ends at row 70 and shows once on each.
        assert_eq!(images(&layout.pages[0].elements), 1);
        assert_eq!(images(&layout.pages[1].elements), 1);
        assert_eq!(images(&layout.pages[2].elements), 0);
    }
}
