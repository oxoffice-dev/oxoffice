//! Right-to-left text of a cell and a sheet set right to left, through the
//! whole layout with the bundled fonts: what holds on any machine (where
//! things are drawn and in which order, which glyphs), not pixels.

use std::sync::Arc;

use oxoffice_layout::{Color, FontManager, GroupElement, LayoutResult, PositionedElement, Rect};
use oxoffice_xlsx_oxml::CellRange;
use oxoffice_xlsx_oxml::resolved_style::{Color as StyleColor, ColorSource, Fill, ResolvedStyle};

use crate::input::{CellInput, ColumnRecord, SheetInput, ValueKind, WorkbookInput};
use crate::layout;

/// A run of text on a page and what it is made of.
#[derive(Debug)]
struct Drawn {
    /// The logical text of the run.
    text: String,
    x: f64,
    width: f64,
    y: f64,
    glyphs: Vec<u16>,
    /// The bidi level of a shaped span, `None` for a run drawn as written.
    level: Option<u8>,
    /// For each glyph, where its characters start in the logical text.
    char_starts: Vec<u32>,
    font_id: oxoffice_layout::FontId,
    font_size: f64,
}

fn walk(
    elements: &[PositionedElement],
    offset: (f64, f64),
    runs: &mut Vec<Drawn>,
    fills: &mut Vec<(Rect, Color)>,
) {
    for element in elements {
        match element {
            PositionedElement::Text(run) => runs.push(Drawn {
                text: run.text.clone(),
                x: run.origin.x + offset.0,
                width: run.advances.iter().sum(),
                y: run.origin.y + offset.1,
                glyphs: run.glyph_ids.clone(),
                level: None,
                char_starts: Vec::new(),
                font_id: run.font_id,
                font_size: run.font_size,
            }),
            PositionedElement::MultilingualText(run) => runs.push(Drawn {
                text: run.logical_text.clone(),
                x: run.origin.x + offset.0,
                width: run.x_advances.iter().sum(),
                y: run.origin.y + offset.1,
                glyphs: run.glyph_ids.clone(),
                level: Some(run.bidi_level),
                char_starts: run.clusters.iter().map(|c| c.char_start).collect(),
                font_id: run.font_id,
                font_size: run.font_size,
            }),
            PositionedElement::FilledRect { rect, color } => fills.push((
                Rect {
                    x: rect.x + offset.0,
                    y: rect.y + offset.1,
                    ..*rect
                },
                *color,
            )),
            PositionedElement::Group(GroupElement {
                transform,
                children,
                ..
            }) => walk(
                children,
                (offset.0 + transform.e, offset.1 + transform.f),
                runs,
                fills,
            ),
            _ => {}
        }
    }
}

fn style(edit: impl FnOnce(&mut ResolvedStyle)) -> Arc<ResolvedStyle> {
    let mut style = crate::tests::blank_style();
    edit(&mut style);
    Arc::new(style)
}

fn filled(hex: &str) -> Arc<ResolvedStyle> {
    style(|s| {
        s.fill = Fill::Pattern {
            pattern: "solid".to_owned(),
            foreground: Some(StyleColor {
                rgb: Some(hex.to_owned()),
                source: ColorSource::Rgb,
                tint: 0.0,
            }),
            background: None,
        }
    })
}

fn cell(at: &str, text: &str, style: &Arc<ResolvedStyle>) -> CellInput {
    let at = oxoffice_xlsx_oxml::CellRef::parse(at).unwrap();
    CellInput {
        row: at.row,
        column: at.column,
        text: text.to_owned(),
        kind: if text.is_empty() {
            ValueKind::Empty
        } else {
            ValueKind::Text
        },
        style: style.clone(),
        ..CellInput::default()
    }
}

/// A sheet of columns A to D, each 64 points wide, laid out and read back.
struct Page {
    runs: Vec<Drawn>,
    fills: Vec<(Rect, Color)>,
    width: f64,
    fonts: FontManager,
}

fn page(cells: Vec<CellInput>, merges: &[&str], right_to_left: bool, column_width: f64) -> Page {
    page_with(cells, merges, right_to_left, column_width, false)
}

fn page_with(
    cells: Vec<CellInput>,
    merges: &[&str],
    right_to_left: bool,
    column_width: f64,
    headings: bool,
) -> Page {
    let mut page_setup = crate::tests::blank_setup();
    page_setup.headings = headings;
    page_setup.grid_lines = headings;
    let input = WorkbookInput {
        sheets: vec![SheetInput {
            name: "S".to_owned(),
            columns: vec![ColumnRecord {
                first: 0,
                last: 3,
                width: Some(column_width),
                ..ColumnRecord::default()
            }],
            cells,
            merges: merges
                .iter()
                .map(|merge| CellRange::parse(merge).unwrap())
                .collect(),
            right_to_left,
            page_setup,
            ..SheetInput::default()
        }],
        normal: Arc::new(crate::tests::blank_style()),
        ..WorkbookInput::default()
    };
    let mut fonts = FontManager::new_deterministic().unwrap();
    let result: LayoutResult = layout(&input, &mut fonts).unwrap();
    let mut runs = Vec::new();
    let mut fills = Vec::new();
    walk(&result.pages[0].elements, (0.0, 0.0), &mut runs, &mut fills);
    Page {
        runs,
        fills,
        width: result.pages[0].width,
        fonts,
    }
}

impl Page {
    fn run(&self, text: &str) -> &Drawn {
        self.runs
            .iter()
            .find(|run| run.text == text)
            .unwrap_or_else(|| panic!("no run {text:?} in {:?}", self.runs))
    }

    /// The fill of a colour: where it lies across.
    fn fill(&self, hex: &str) -> Rect {
        self.fills
            .iter()
            .find(|(_, color)| color.to_hex() == hex)
            .unwrap_or_else(|| panic!("no fill {hex}"))
            .0
    }
}

const ARABIC: &str = "مرحبا";
const HEBREW: &str = "שלום";
/// 64 points: Calibri 11's column of 10.7 characters.
const COLUMN: f64 = 10.7109375;

#[test]
fn arabic_and_hebrew_are_drawn_in_visual_order_with_joined_letters() {
    let plain = style(|_| {});
    let page = page(
        vec![cell("A1", ARABIC, &plain), cell("B1", HEBREW, &plain)],
        &[],
        false,
        COLUMN,
    );
    for text in [ARABIC, HEBREW] {
        let run = page.run(text);
        assert_eq!(run.level, Some(1), "{text}: a right-to-left span");
        // Visual order: the glyph at the left end is the last letter's.
        let last = text.chars().count() as u32 - 1;
        assert_eq!(run.char_starts[0], last, "{text}");
        assert_eq!(*run.char_starts.last().unwrap(), 0, "{text}");
    }
    // The letters join: the glyphs are not the ones of the letters alone.
    let run = page.run(ARABIC);
    let (font, size) = (run.font_id, run.font_size);
    let mut joined = run.glyphs.clone();
    joined.reverse();
    let alone: Vec<u16> = ARABIC
        .chars()
        .flat_map(|c| {
            page.fonts
                .shape_text(font, &c.to_string(), size)
                .unwrap()
                .glyph_ids
        })
        .collect();
    assert_ne!(joined, alone, "initial, medial and final forms");
    // General text of a right-to-left reading starts at the right: it ends
    // two points before the edge of its column (50 to 114 on the page).
    let end = run.x + run.width;
    assert!((end - 112.0).abs() < 0.01, "{end}");
}

#[test]
fn mixed_text_follows_its_reading_order_and_digits_keep_theirs() {
    let text = "abc مرحبا 123";
    let context = style(|_| {});
    let right_to_left = style(|s| s.alignment.reading_order = 2);
    let left_to_right = style(|s| s.alignment.reading_order = 1);
    let page = page(
        vec![
            cell("A1", text, &context),
            cell("A2", text, &right_to_left),
            cell("A3", text, &left_to_right),
        ],
        &[],
        false,
        30.0,
    );
    // The spans of a row, left to right, by their logical text.
    let order = |row: usize| -> Vec<String> {
        let mut spans: Vec<&Drawn> = page
            .runs
            .iter()
            .filter(|run| (run.y - page.runs[0].y - 14.0 * row as f64).abs() < 3.0)
            .collect();
        spans.sort_by(|a, b| a.x.total_cmp(&b.x));
        spans
            .iter()
            .map(|run| run.text.trim().to_owned())
            .filter(|text| !text.is_empty())
            .collect()
    };
    // The first letter (a Latin one) sets the paragraph, left to right; the
    // digits that follow Arabic letters are Arabic numbers (UAX 9, W2): they
    // are put left of the letters they follow.
    assert_eq!(order(0), ["abc", "123", ARABIC]);
    // Right to left: the first words are on the right.
    assert_eq!(order(1), ["123", ARABIC, "abc"]);
    assert_eq!(order(2), ["abc", "123", ARABIC]);
    // The right-to-left cell is right aligned, the others left aligned.
    let end = |row: usize| {
        page.runs
            .iter()
            .filter(|run| (run.y - page.runs[0].y - 14.0 * row as f64).abs() < 3.0)
            .map(|run| run.x + run.width)
            .fold(0.0, f64::max)
    };
    assert!(end(1) > end(0));
}

#[test]
fn a_wrapped_right_to_left_text_is_put_in_order_line_by_line() {
    let wrap = style(|s| {
        s.alignment.wrap_text = true;
        s.alignment.reading_order = 2;
    });
    let sentence = "مرحبا بكم في هذا النص الطويل جدا";
    let page = page(vec![cell("A1", sentence, &wrap)], &[], false, 12.0);
    let mut lines: Vec<(f64, Vec<&Drawn>)> = Vec::new();
    for run in &page.runs {
        match lines.iter_mut().find(|(y, _)| (*y - run.y).abs() < 1.0) {
            Some((_, spans)) => spans.push(run),
            None => lines.push((run.y, vec![run])),
        }
    }
    assert!(lines.len() > 1, "the text wraps");
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    // The words of the text, line after line, are the whole text: the lines
    // are cut in reading order, and each one is drawn right to left.
    let mut words: Vec<String> = Vec::new();
    let mut ends: Vec<f64> = Vec::new();
    for (_, spans) in &mut lines {
        spans.sort_by(|a, b| b.x.total_cmp(&a.x));
        let line: Vec<String> = spans
            .iter()
            .flat_map(|run| run.text.split_whitespace().map(str::to_owned))
            .collect();
        words.extend(line);
        // Every line ends where the others do, at the right of the cell.
        ends.push(
            spans
                .iter()
                .map(|run| run.x + run.width)
                .fold(0.0, f64::max),
        );
    }
    assert_eq!(words.join(" "), sentence);
    assert!(
        ends.iter().all(|end| (end - ends[0]).abs() < 0.01),
        "{ends:?}"
    );
}

#[test]
fn a_sheet_set_right_to_left_prints_column_a_on_the_right() {
    let plain = style(|_| {});
    let cells = |_: ()| {
        vec![
            cell("A1", "alpha", &filled("FF0000")),
            cell("B1", "beta", &filled("0000FF")),
            cell("C1", "gamma", &plain),
            cell(
                "B2",
                "merged",
                &style(|s| s.alignment.horizontal = "center".into()),
            ),
        ]
    };
    let ltr = page(cells(()), &["B2:C2"], false, COLUMN);
    let rtl = page(cells(()), &["B2:C2"], true, COLUMN);
    // Columns run from the right edge: A is right of B, B of C.
    let (a, b) = (rtl.fill("FF0000"), rtl.fill("0000FF"));
    assert!(a.x > b.x, "A right of B");
    assert!((a.x - b.x - 64.0).abs() < 0.01, "{a:?} {b:?}");
    // The page mirrors the block about its middle (the margins are equal):
    // A starts where the left to right sheet's column D would end.
    let l = ltr.fill("FF0000");
    assert!((l.x + a.x + a.width - rtl.width).abs() < 1.0, "{l:?} {a:?}");
    // Text keeps its letters and sits in its own column: left text at the
    // left of the cell it is in, so A's is right of B's and C's.
    assert!(rtl.run("alpha").x > rtl.run("beta").x);
    assert!(rtl.run("beta").x > rtl.run("gamma").x);
    assert!(rtl.run("alpha").x >= a.x && rtl.run("alpha").x < a.x + a.width);
    // The merged range B2:C2 lies left of A, and its centred text is in it.
    let merged = rtl.run("merged");
    assert!(merged.x + merged.width < a.x);
    assert!(merged.x > b.x - 64.0 - 2.0);
    // The left to right sheet is as it was.
    assert!(ltr.run("alpha").x < ltr.run("beta").x);
}

#[test]
fn a_border_stays_on_the_side_the_file_puts_it_and_a_text_spills_towards_its_side() {
    let bordered = style(|s| {
        s.border.left.style = "thin".into();
        s.border.left.color = Some(StyleColor {
            rgb: Some("00FF00".into()),
            source: ColorSource::Rgb,
            tint: 0.0,
        });
    });
    let plain = style(|_| {});
    let right = style(|s| s.alignment.horizontal = "right".into());
    let long = "A long text that overflows its cell";
    let page = page(
        vec![
            cell("B1", "", &bordered),
            cell("B2", long, &plain),
            cell("A3", long, &right),
        ],
        &[],
        true,
        COLUMN,
    );
    // B is 434 to 498 on the page (A, from the right margin at 562, is 498
    // to 562). The border the file puts on B's left is on B's left edge.
    let border = page.fill("00FF00");
    assert!((border.x - 434.0).abs() <= 1.0, "{border:?}");
    // A left text of B starts in B and spills over A, to its right; a right
    // text of A ends in A and spills over B, to its left.
    let from_b = page.runs.iter().find(|run| run.y < 85.0).unwrap();
    assert!((from_b.x - (434.0 + 3.0)).abs() < 0.01, "{from_b:?}");
    let from_a = page.runs.iter().find(|run| run.y > 85.0).unwrap();
    assert!(
        (from_a.x + from_a.width - (562.0 - 2.0)).abs() < 0.01,
        "{from_a:?}"
    );
    assert!(from_a.x < 498.0);
}

#[test]
fn the_headings_and_gridlines_of_a_right_to_left_sheet_are_mirrored_with_it() {
    let plain = style(|_| {});
    let cells = || vec![cell("A1", "x", &plain), cell("B2", "y", &plain)];
    let ltr = page_with(cells(), &[], false, COLUMN, true);
    let rtl = page_with(cells(), &[], true, COLUMN, true);
    for (page, mirrored) in [(&ltr, false), (&rtl, true)] {
        // Column letters run with the columns, the row numbers stand on the
        // side the sheet starts from the other way: left, or right.
        assert_eq!(page.run("A").x < page.run("B").x, !mirrored);
        assert_eq!(page.run("1").x < page.run("A").x, !mirrored);
    }
    // The frame of the headings reaches the margin on the side they are on.
    let reach = |page: &Page| {
        page.fills
            .iter()
            .map(|(rect, _)| (rect.x, rect.x + rect.width))
            .fold((f64::INFINITY, 0.0_f64), |(a, b), (x0, x1)| {
                (a.min(x0), b.max(x1))
            })
    };
    assert!((reach(&ltr).0 - 50.0).abs() < 0.01);
    assert!((reach(&rtl).1 - 562.0).abs() <= 1.0, "{:?}", reach(&rtl));
}

/// A layout of one sheet as it stands (Letter, default margins, no frame).
fn laid(sheet: SheetInput) -> LayoutResult {
    let input = WorkbookInput {
        sheets: vec![sheet],
        normal: Arc::new(crate::tests::blank_style()),
        ..WorkbookInput::default()
    };
    let mut fonts = FontManager::new_deterministic().unwrap();
    layout(&input, &mut fonts).unwrap()
}

fn columns(count: u32, width: f64) -> Vec<ColumnRecord> {
    vec![ColumnRecord {
        first: 0,
        last: count - 1,
        width: Some(width),
        ..ColumnRecord::default()
    }]
}

fn number(at: &str, value: f64) -> CellInput {
    CellInput {
        kind: ValueKind::Number,
        number: Some(value),
        ..cell(at, &value.to_string(), &style(|_| {}))
    }
}

/// What a page draws: the rectangles of its images and of its paths, and the
/// runs of text with where each starts, the translations of the groups added.
type Shapes = (Vec<Rect>, Vec<Rect>, Vec<(String, f64)>);

fn drawn_shapes(result: &LayoutResult, page: usize) -> Shapes {
    let (mut images, mut paths, mut texts) = (Vec::new(), Vec::new(), Vec::new());
    oxoffice_layout::walk(
        &result.pages[page].elements,
        &mut |element, to_page| match element {
            PositionedElement::Image { rect, .. } => images.push(Rect {
                x: rect.x + to_page.e,
                ..*rect
            }),
            PositionedElement::Path(path) => {
                if let Some(bounds) = path.path.bounds() {
                    paths.push(Rect {
                        x: bounds.x + to_page.e,
                        ..bounds
                    });
                }
            }
            PositionedElement::Text(run) => {
                texts.push((run.text.clone(), run.origin.x + to_page.e));
            }
            _ => {}
        },
    );
    (images, paths, texts)
}

#[test]
fn a_data_bar_an_icon_and_a_picture_are_mirrored_with_their_sheet_and_the_icon_clears_the_number() {
    use oxoffice_xlsx_oxml::conditional::{
        BarAxis, CfKind, CfRule, CfValue, Cfvo, ConditionalFormat, DataBar, IconSet,
    };
    use oxoffice_xlsx_oxml::drawing::{Anchor, EMU_PER_POINT, Marker, ObjectKind, Placement};
    let cfvo = |value| Cfvo { value, gte: true };
    let rule = |kind| CfRule {
        kind,
        priority: 1,
        stop_if_true: false,
        dxf: None,
    };
    let colour = |hex: &str| StyleColor {
        rgb: Some(hex.to_owned()),
        source: ColorSource::Rgb,
        tint: 0.0,
    };
    let sheet = |right_to_left: bool| SheetInput {
        name: "S".to_owned(),
        columns: columns(4, COLUMN),
        cells: vec![
            number("A1", 10.0),
            number("A2", 50.0),
            number("B1", 10.0),
            number("B2", 50.0),
            number("B3", 90.0),
        ],
        conditional_formats: vec![
            ConditionalFormat {
                ranges: vec![CellRange::parse("A1:A2").unwrap()],
                rules: vec![rule(CfKind::DataBar(Box::new(DataBar {
                    min: cfvo(CfValue::Min),
                    max: cfvo(CfValue::Max),
                    color: colour("638EC6"),
                    min_length: 10.0,
                    max_length: 90.0,
                    show_value: true,
                    gradient: false,
                    border: None,
                    negative_fill: None,
                    negative_border: None,
                    axis: BarAxis::None,
                    axis_color: None,
                    // Starts from the right: in a left to right sheet that is
                    // the cell's right edge; a mirrored sheet starts its bars
                    // from the right anyway.
                    right_to_left: true,
                })))],
            },
            ConditionalFormat {
                ranges: vec![CellRange::parse("B1:B3").unwrap()],
                rules: vec![rule(CfKind::IconSet(IconSet {
                    name: "3Arrows".to_owned(),
                    values: vec![
                        cfvo(CfValue::Percent(0.0)),
                        cfvo(CfValue::Percent(33.0)),
                        cfvo(CfValue::Percent(67.0)),
                    ],
                    reverse: false,
                    show_value: true,
                }))],
            },
        ],
        drawings: vec![crate::input::DrawingInput {
            anchor: Anchor {
                placement: Placement::OneCell {
                    from: Marker {
                        column: 2,
                        column_offset: 0.0,
                        row: 5,
                        row_offset: 0.0,
                    },
                    width: 40.0 * EMU_PER_POINT,
                    height: 20.0 * EMU_PER_POINT,
                },
                edit_as: "oneCell".into(),
                kind: ObjectKind::Picture {
                    embed: "rId1".into(),
                },
                name: "Picture 1".into(),
                prints: true,
                hidden: false,
                crop: [0.0; 4],
                rotation: 0.0,
                flip_horizontal: false,
                flip_vertical: false,
            },
            content: crate::input::DrawingContent::Picture {
                data: Arc::new(vec![0x89, b'P', b'N', b'G']),
                content_type: "image/png".into(),
            },
        }],
        right_to_left,
        ..SheetInput::default()
    };
    let (plain, mirrored) = (laid(sheet(false)), laid(sheet(true)));
    // The picture starts at the left of column C: C is 178 to 242 on the
    // page, and 370 to 434 mirrored, where the picture is at its right end.
    assert_eq!(drawn_shapes(&plain, 0).0[0].x, 178.0);
    assert_eq!(drawn_shapes(&mirrored, 0).0[0].x, 434.0 - 40.0);
    // The first bar ends two points before its cell's right edge: A is 50 to
    // 114 on the page, and 498 to 562 mirrored.
    let bar_end = |result: &LayoutResult| {
        let mut ends = Vec::new();
        oxoffice_layout::walk(&result.pages[0].elements, &mut |element, to_page| {
            if let PositionedElement::FilledRect { rect, color } = element
                && color.to_hex() == "638EC6"
            {
                ends.push(rect.x + rect.width + to_page.e);
            }
        });
        ends[0]
    };
    assert_eq!(bar_end(&plain), 112.0);
    assert_eq!(bar_end(&mirrored), 560.0);
    // An icon stands clear of the number of its cell, on either sheet: it
    // ends before the number starts (B is 114 to 178, or 434 to 498).
    for (result, mirrored, from) in [(&plain, false, 114.0), (&mirrored, true, 434.0)] {
        let (_, paths, texts) = drawn_shapes(result, 0);
        let number = texts
            .iter()
            .find(|(text, x)| text == "10" && *x > from && *x < from + 64.0)
            .unwrap();
        let icons: Vec<&Rect> = paths
            .iter()
            .filter(|rect| rect.y < 66.0 && rect.x > from)
            .collect();
        assert!(!icons.is_empty(), "mirrored {mirrored}: an icon");
        for icon in icons {
            assert!(
                icon.x + icon.width <= number.1 + 0.01,
                "mirrored {mirrored}: {icon:?} {number:?}"
            );
        }
    }
}

#[test]
fn print_titles_repeat_on_the_right_of_the_body_of_a_mirrored_sheet() {
    let sheet = |right_to_left: bool| {
        let mut page_setup = crate::tests::blank_setup();
        page_setup.print_titles = Some("S!$A:$A".into());
        SheetInput {
            name: "S".to_owned(),
            columns: columns(4, 33.5),
            cells: vec![
                cell("A1", "titleA", &style(|_| {})),
                cell("C1", "bodyC", &style(|_| {})),
            ],
            page_setup,
            right_to_left,
            ..SheetInput::default()
        }
    };
    // Two 200 point columns fill a page: the second page holds the titles and C.
    for (right_to_left, titles_right) in [(false, false), (true, true)] {
        let result = laid(sheet(right_to_left));
        let (_, _, texts) = drawn_shapes(&result, 1);
        let at = |name: &str| texts.iter().find(|(text, _)| text == name).unwrap().1;
        assert_eq!(at("titleA") > at("bodyC"), titles_right, "{texts:?}");
    }
}

#[test]
fn a_cell_forced_left_to_right_starts_at_the_left_even_with_arabic_letters() {
    let forced = style(|s| s.alignment.reading_order = 1);
    let context = style(|_| {});
    let page = page(
        vec![cell("A1", ARABIC, &forced), cell("A2", ARABIC, &context)],
        &[],
        false,
        COLUMN,
    );
    // Forced left to right: the letters are still joined and ordered as
    // Arabic, but the General text starts at the left (50 and 3 in).
    let first = page.runs.iter().min_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    assert_eq!(first.level, Some(1));
    assert_eq!(first.x, 53.0);
    // The context order reads Arabic right to left: it ends at the right.
    let second = page.runs.iter().max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    assert!((second.x + second.width - 112.0).abs() < 0.01);
}

#[test]
fn a_text_the_mirrored_page_cannot_hold_whole_is_cut_at_its_edge_not_left_out() {
    // The export's pages are the first sheet's paper (A4 upright here); a sheet
    // on a wider one (Letter, 17 points wider) is cut at the frame's edge, and a text that crosses
    // it is left out when the sheet runs left to right (Excel draws a text
    // whole or not at all). On a mirrored sheet, whose text Excel was not
    // read for, it is cut at the edge, not left out: column A's text has no
    // column to spill into, and Letter's width is the frame's plus 17 points.
    let title = "Ledger, fourth quarter 2026";
    let sheet = |right_to_left: bool, paper: u32| {
        let mut page_setup = crate::tests::blank_setup();
        page_setup.paper_size = paper;
        SheetInput {
            name: "S".to_owned(),
            columns: columns(4, COLUMN),
            cells: vec![cell("A1", title, &style(|_| {}))],
            page_setup,
            right_to_left,
            ..SheetInput::default()
        }
    };
    let input = |right_to_left: bool| WorkbookInput {
        sheets: vec![sheet(false, 9), {
            let mut second = sheet(right_to_left, 1);
            second.name = "T".to_owned();
            second
        }],
        normal: Arc::new(crate::tests::blank_style()),
        ..WorkbookInput::default()
    };
    for right_to_left in [false, true] {
        let mut fonts = FontManager::new_deterministic().unwrap();
        let result = layout(&input(right_to_left), &mut fonts).unwrap();
        let mut kept = 0;
        oxoffice_layout::walk(&result.pages[1].elements, &mut |element, _| {
            if let PositionedElement::Text(run) = element
                && run.text == title
            {
                kept += 1;
            }
        });
        assert_eq!(kept, 1, "right_to_left {right_to_left}");
    }
}
