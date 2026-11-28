//! Table styles: the `dxf`s of a style's parts give the cells of a table
//! their fill, borders and font where the cell does not say otherwise. The
//! parts that apply to a cell: the whole table, the row or column stripe, the
//! first or last column, the header row and the totals row, the later
//! overriding the earlier.

use std::cell::RefCell;
use std::rc::Rc;

use oxoffice_xlsx_oxml::conditional::{Dxf, TableElement, TableInput, TableStyleDef};
use oxoffice_xlsx_oxml::resolved_style::{Fill, ResolvedStyle};

use crate::geometry::SheetGeometry;
use crate::input::{SheetInput, WorkbookInput};
use crate::items::StyleOverlay;

/// The notes a render of tables makes (a style that is not drawn), kept for
/// the source that reports them.
/// The rows and the columns a part of a table style covers, first and last.
type Span = (u32, u32);

pub(crate) type Notes = Rc<RefCell<Vec<String>>>;

/// Gives the cells of the tables of a sheet their style.
pub struct TableStyles {
    styles: Vec<TableStyleDef>,
    /// The font colour of the Normal style: a cell whose own differs has set it.
    normal_color: Option<oxoffice_xlsx_oxml::resolved_style::Color>,
    tables: Vec<(TableInput, Option<usize>)>,
    pub(crate) notes: Notes,
}

impl TableStyles {
    pub(crate) fn new(notes: Notes) -> Self {
        TableStyles {
            styles: Vec::new(),
            normal_color: None,
            tables: Vec::new(),
            notes,
        }
    }

    /// What the style gives the cell at (`row`, `column`) of `table`: the
    /// `dxf` of each part that covers it, its borders turned into the cell's own
    /// four sides, the later part over the earlier.
    fn dxf_of(table: &TableInput, style: &TableStyleDef, row: u32, column: u32) -> Dxf {
        let range = table.range;
        let body_first = range.first.row + table.header_rows;
        let total_first = range.last.row + 1 - table.totals_rows.min(range.last.row + 1);
        let header = row < body_first;
        let total = table.totals_rows > 0 && row >= total_first;
        let body = row.saturating_sub(body_first);
        // The rows and columns of a part: the cell's sides on the part's edge
        // take the part's outer lines, the others its inner ones.
        let rows = |first: u32, last: u32| (first, last);
        let (body_rows, all_rows) = (
            rows(body_first, total_first.saturating_sub(1).max(body_first)),
            rows(range.first.row, range.last.row),
        );
        let all_columns = (range.first.column, range.last.column);
        let mut parts: Vec<(TableElement, Span, Span)> =
            vec![(TableElement::WholeTable, all_rows, all_columns)];
        if !header && !total {
            if table.style.row_stripes {
                parts.push((
                    if body.is_multiple_of(2) {
                        TableElement::FirstRowStripe
                    } else {
                        TableElement::SecondRowStripe
                    },
                    (row, row),
                    all_columns,
                ));
            }
            if table.style.column_stripes {
                let index = column - range.first.column;
                parts.push((
                    if index.is_multiple_of(2) {
                        TableElement::FirstColumnStripe
                    } else {
                        TableElement::SecondColumnStripe
                    },
                    body_rows,
                    (column, column),
                ));
            }
        }
        if table.style.first_column && column == range.first.column {
            parts.push((TableElement::FirstColumn, all_rows, (column, column)));
        }
        if table.style.last_column && column == range.last.column {
            parts.push((TableElement::LastColumn, all_rows, (column, column)));
        }
        if header {
            parts.push((
                TableElement::HeaderRow,
                (range.first.row, body_first.saturating_sub(1)),
                all_columns,
            ));
        }
        if total {
            parts.push((
                TableElement::TotalRow,
                (total_first, range.last.row),
                all_columns,
            ));
        }
        let mut result = Dxf::default();
        for (kind, (first_row, last_row), (first_column, last_column)) in parts {
            let Some(dxf) = style
                .elements
                .iter()
                .find(|(element, _)| *element == kind)
                .map(|(_, dxf)| dxf)
            else {
                continue;
            };
            let mut local = dxf.clone();
            local.left = if column == first_column {
                dxf.left.clone()
            } else {
                dxf.vertical.clone()
            };
            local.right = if column == last_column {
                dxf.right.clone()
            } else {
                dxf.vertical.clone()
            };
            local.top = if row == first_row {
                dxf.top.clone()
            } else {
                dxf.horizontal.clone()
            };
            local.bottom = if row == last_row {
                dxf.bottom.clone()
            } else {
                dxf.horizontal.clone()
            };
            local.vertical = None;
            local.horizontal = None;
            // The later part wins what it sets; the rest stays.
            result = local.or(&result);
        }
        result
    }
}

impl StyleOverlay for TableStyles {
    fn begin_workbook(&mut self, input: &WorkbookInput) {
        self.styles = input.table_styles.clone();
        self.normal_color = input.normal.font.color.clone();
    }

    fn begin_sheet(&mut self, input: &SheetInput, _geometry: &SheetGeometry) {
        self.tables.clear();
        for table in &input.tables {
            let found = self
                .styles
                .iter()
                .position(|style| style.name == table.style.name);
            if found.is_none() {
                self.notes.borrow_mut().push(format!(
                    "the table style {} is not drawn: its look is not known yet",
                    table.style.name
                ));
            }
            self.tables.push((table.clone(), found));
        }
    }

    fn apply(&self, row: u32, column: u32, base: Option<&ResolvedStyle>) -> Option<ResolvedStyle> {
        let at = oxoffice_xlsx_oxml::CellRef::new(row, column);
        let (table, found) = self
            .tables
            .iter()
            .find(|(table, found)| found.is_some() && table.range.contains(at))?;
        let dxf = Self::dxf_of(table, &self.styles[(*found)?], row, column);
        if dxf.is_empty() {
            return None;
        }
        let mut style = base.cloned().unwrap_or_default();
        let own_fill = !matches!(&style.fill, Fill::Pattern { pattern, .. } if pattern == "none");
        let mut table_dxf = dxf;
        // A font colour the cell sets itself wins over the style's.
        if style.font.color != self.normal_color {
            table_dxf.font_color = None;
        }
        if own_fill {
            table_dxf.fill = None;
        }
        // A line the cell draws itself wins.
        for (own, set) in [
            (&style.border.left, &mut table_dxf.left),
            (&style.border.right, &mut table_dxf.right),
            (&style.border.top, &mut table_dxf.top),
            (&style.border.bottom, &mut table_dxf.bottom),
        ] {
            if own.style != "none" {
                *set = None;
            }
        }
        style = table_dxf.apply(&style);
        Some(style)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::SheetInput;
    use oxoffice_xlsx_oxml::conditional::TableStyleDef;
    use oxoffice_xlsx_oxml::resolved_style::{BorderSide, Color, ColorSource};
    use oxoffice_xlsx_oxml::table::TableStyleInfo;
    use oxoffice_xlsx_oxml::{CellRange, CellRef};
    use std::sync::Arc;

    fn color(hex: &str) -> Color {
        Color {
            rgb: Some(hex.to_owned()),
            source: ColorSource::Rgb,
            tint: 0.0,
        }
    }

    fn fill(hex: &str) -> Fill {
        Fill::Pattern {
            pattern: "solid".to_owned(),
            foreground: Some(color(hex)),
            background: None,
        }
    }

    fn line(style: &str, hex: &str) -> Option<BorderSide> {
        Some(BorderSide {
            style: style.to_owned(),
            color: Some(color(hex)),
        })
    }

    /// `TableStyleMedium2` as Excel defines it (and `budget`'s export shows):
    /// thin lines round the table and between its rows (not its columns), a
    /// header and stripes, a double line over the totals.
    fn medium_2() -> TableStyleDef {
        let thin = || line("thin", "95B3D7");
        TableStyleDef {
            name: "TableStyleMedium2".to_owned(),
            elements: vec![
                (
                    TableElement::WholeTable,
                    Dxf {
                        left: thin(),
                        right: thin(),
                        top: thin(),
                        bottom: thin(),
                        horizontal: thin(),
                        ..Dxf::default()
                    },
                ),
                (
                    TableElement::HeaderRow,
                    Dxf {
                        bold: Some(true),
                        font_color: Some(color("FFFFFF")),
                        fill: Some(fill("4F81BD")),
                        ..Dxf::default()
                    },
                ),
                (
                    TableElement::TotalRow,
                    Dxf {
                        bold: Some(true),
                        top: line("double", "4F81BD"),
                        ..Dxf::default()
                    },
                ),
                (
                    TableElement::FirstRowStripe,
                    Dxf {
                        fill: Some(fill("DCE6F1")),
                        ..Dxf::default()
                    },
                ),
                (
                    TableElement::FirstColumn,
                    Dxf {
                        bold: Some(true),
                        ..Dxf::default()
                    },
                ),
            ],
        }
    }

    /// What a cell of a 5 by 3 table (header, three body rows, totals) takes of
    /// the style: its fill, bold, and left, right, top and bottom lines.
    fn cell(first_column: bool, row: u32, column: u32) -> (Option<String>, bool, [String; 4]) {
        let mut styles = TableStyles::new(Rc::default());
        let workbook = WorkbookInput {
            table_styles: vec![medium_2()],
            normal: Arc::new(ResolvedStyle::default()),
            ..WorkbookInput::default()
        };
        styles.begin_workbook(&workbook);
        let sheet = SheetInput {
            tables: vec![TableInput {
                range: CellRange::new(CellRef::new(1, 1), CellRef::new(5, 3)),
                style: TableStyleInfo {
                    name: "TableStyleMedium2".to_owned(),
                    first_column,
                    last_column: false,
                    row_stripes: true,
                    column_stripes: false,
                },
                header_rows: 1,
                totals_rows: 1,
            }],
            ..SheetInput::default()
        };
        styles.begin_sheet(
            &sheet,
            &SheetGeometry::new(
                crate::geometry::Runs::new(16, 50.0, &[]),
                crate::geometry::Runs::new(16, 14.0, &[]),
            ),
        );
        let style = styles
            .apply(row, column, Some(&ResolvedStyle::default()))
            .unwrap_or_default();
        let fill = match &style.fill {
            Fill::Pattern {
                foreground: Some(color),
                pattern,
                ..
            } if pattern == "solid" => color.rgb.clone(),
            _ => None,
        };
        let side = |side: &BorderSide| {
            format!(
                "{} {}",
                side.style,
                side.color
                    .as_ref()
                    .and_then(|color| color.rgb.clone())
                    .unwrap_or_default()
            )
        };
        let border = &style.border;
        (
            fill,
            style.font.bold,
            [
                side(&border.left),
                side(&border.right),
                side(&border.top),
                side(&border.bottom),
            ],
        )
    }

    #[test]
    fn a_table_cell_takes_the_header_stripe_total_column_and_line_parts_that_cover_it() {
        let thin = "thin 95B3D7".to_owned();
        let none = "none ".to_owned();
        // Header: fill and bold; lines round the table and under it, none between columns.
        let (fill, bold, sides) = cell(false, 1, 2);
        assert_eq!((fill.as_deref(), bold), (Some("4F81BD"), true));
        assert_eq!(
            sides,
            [none.clone(), none.clone(), thin.clone(), thin.clone()]
        );
        // The first body row is the first stripe, the second has none; the outer lines are the table's.
        let (fill, bold, sides) = cell(false, 2, 1);
        assert_eq!((fill.as_deref(), bold), (Some("DCE6F1"), false));
        assert_eq!(
            sides,
            [thin.clone(), none.clone(), thin.clone(), thin.clone()]
        );
        assert_eq!(cell(false, 3, 2).0, None);
        assert_eq!(cell(false, 4, 3).0.as_deref(), Some("DCE6F1"));
        // The totals row: a double line over it, the table's line under it.
        let (fill, bold, sides) = cell(false, 5, 3);
        assert_eq!((fill, bold), (None, true));
        assert_eq!(
            sides,
            [
                none.clone(),
                thin.clone(),
                "double 4F81BD".to_owned(),
                thin.clone()
            ]
        );
        // The first column is bold when the table says so, the header over it keeps its fill.
        assert!(cell(true, 3, 1).1 && !cell(false, 3, 1).1);
        assert_eq!(cell(true, 1, 1).0.as_deref(), Some("4F81BD"));
    }

    #[test]
    fn a_font_colour_the_cell_sets_itself_beats_the_style_and_the_cells_own_fill_does_too() {
        let mut styles = TableStyles::new(Rc::default());
        let mut normal = ResolvedStyle::default();
        normal.font.color = Some(color("000000"));
        styles.begin_workbook(&WorkbookInput {
            table_styles: vec![medium_2()],
            normal: Arc::new(normal.clone()),
            ..WorkbookInput::default()
        });
        let sheet = SheetInput {
            tables: vec![TableInput {
                range: CellRange::new(CellRef::new(0, 0), CellRef::new(2, 0)),
                style: TableStyleInfo {
                    name: "TableStyleMedium2".to_owned(),
                    first_column: false,
                    last_column: false,
                    row_stripes: true,
                    column_stripes: false,
                },
                header_rows: 1,
                totals_rows: 0,
            }],
            ..SheetInput::default()
        };
        let geometry = SheetGeometry::new(
            crate::geometry::Runs::new(4, 50.0, &[]),
            crate::geometry::Runs::new(4, 14.0, &[]),
        );
        styles.begin_sheet(&sheet, &geometry);
        let mut own = normal.clone();
        own.font.color = Some(color("C00000"));
        own.fill = fill("FFFF00");
        let drawn = styles.apply(0, 0, Some(&own)).unwrap();
        assert_eq!(drawn.font.color, Some(color("C00000")));
        assert_eq!(drawn.fill, fill("FFFF00"));
        // A cell that says nothing takes the header's white.
        let plain = styles.apply(0, 0, Some(&normal)).unwrap();
        assert_eq!(plain.font.color, Some(color("FFFFFF")));
    }

    /// A style whose every part is a fill of its own, to see which part a cell takes.
    fn fills() -> TableStyleDef {
        let part = |kind, hex| {
            (
                kind,
                Dxf {
                    fill: Some(fill(hex)),
                    ..Dxf::default()
                },
            )
        };
        TableStyleDef {
            name: "Fills".to_owned(),
            elements: vec![
                part(TableElement::WholeTable, "000001"),
                part(TableElement::FirstRowStripe, "000002"),
                part(TableElement::SecondRowStripe, "000003"),
                part(TableElement::FirstColumnStripe, "000004"),
                part(TableElement::SecondColumnStripe, "000005"),
                part(TableElement::FirstColumn, "000006"),
                part(TableElement::LastColumn, "000007"),
                part(TableElement::HeaderRow, "000008"),
                part(TableElement::TotalRow, "000009"),
            ],
        }
    }

    /// The fill the cell (`row`, `column`) of a 5 by 3 table (header at row 1,
    /// body rows 2 to 4, totals at 5, columns 1 to 3) takes from `fills()`, for
    /// the flags row stripes, column stripes, first column, last column.
    fn part(flags: [bool; 4], row: u32, column: u32) -> String {
        let mut styles = TableStyles::new(Rc::default());
        styles.begin_workbook(&WorkbookInput {
            table_styles: vec![fills()],
            normal: Arc::new(ResolvedStyle::default()),
            ..WorkbookInput::default()
        });
        let sheet = SheetInput {
            tables: vec![TableInput {
                range: CellRange::new(CellRef::new(1, 1), CellRef::new(5, 3)),
                style: TableStyleInfo {
                    name: "Fills".to_owned(),
                    row_stripes: flags[0],
                    column_stripes: flags[1],
                    first_column: flags[2],
                    last_column: flags[3],
                },
                header_rows: 1,
                totals_rows: 1,
            }],
            ..SheetInput::default()
        };
        styles.begin_sheet(
            &sheet,
            &SheetGeometry::new(
                crate::geometry::Runs::new(16, 50.0, &[]),
                crate::geometry::Runs::new(16, 14.0, &[]),
            ),
        );
        match styles.apply(row, column, Some(&ResolvedStyle::default())) {
            Some(ResolvedStyle {
                fill:
                    Fill::Pattern {
                        foreground: Some(color),
                        ..
                    },
                ..
            }) => color.rgb.unwrap(),
            _ => "none".to_owned(),
        }
    }

    /// The parts of a style apply in this order, the later over the earlier: whole table,
    /// row stripes, column stripes, first and last column, header, totals (the
    /// order of the elements in Excel's preset styles).
    #[test]
    fn a_cell_takes_the_last_part_that_covers_it_in_the_order_of_the_style() {
        const NONE: [bool; 4] = [false; 4];
        for (name, flags, row, column, expected) in [
            ("the whole table", NONE, 2, 2, "000001"),
            (
                "the first row stripe",
                [true, false, false, false],
                2,
                2,
                "000002",
            ),
            (
                "the second row stripe",
                [true, false, false, false],
                3,
                2,
                "000003",
            ),
            (
                "the first row stripe again",
                [true, false, false, false],
                4,
                3,
                "000002",
            ),
            (
                "a column stripe",
                [false, true, false, false],
                2,
                1,
                "000004",
            ),
            (
                "the second column stripe",
                [false, true, false, false],
                3,
                2,
                "000005",
            ),
            (
                "column stripes over row stripes",
                [true, true, false, false],
                2,
                1,
                "000004",
            ),
            (
                "row stripes under the column stripes",
                [true, true, false, false],
                3,
                2,
                "000005",
            ),
            (
                "the first column over a stripe",
                [true, false, true, false],
                2,
                1,
                "000006",
            ),
            (
                "a stripe beside the first column",
                [true, false, true, false],
                2,
                2,
                "000002",
            ),
            (
                "the first column over column stripes",
                [false, true, true, false],
                3,
                1,
                "000006",
            ),
            (
                "the first column when off is a stripe",
                [true, false, false, false],
                2,
                1,
                "000002",
            ),
            (
                "the last column over a stripe",
                [true, false, false, true],
                3,
                3,
                "000007",
            ),
            (
                "the last column when off is a stripe",
                [true, false, false, false],
                3,
                3,
                "000003",
            ),
            (
                "the header over the first column",
                [true, true, true, true],
                1,
                1,
                "000008",
            ),
            (
                "the header over the last column",
                [true, true, true, true],
                1,
                3,
                "000008",
            ),
            (
                "the totals over the last column",
                [true, true, true, true],
                5,
                3,
                "000009",
            ),
            (
                "the totals over the first column",
                [true, true, true, true],
                5,
                1,
                "000009",
            ),
            (
                "no stripe on the header",
                [true, true, false, false],
                1,
                2,
                "000008",
            ),
            ("a cell outside the table", NONE, 7, 2, "none"),
        ] {
            assert_eq!(part(flags, row, column), expected, "{name}");
        }
    }
}
