//! Style edits that name one side of a border or one part of an alignment:
//! what a cell reads back, which records are written and in which order,
//! and what is reused.

use std::io::Cursor;

use oxoffice_xlsx::{ColorSource, Rule, StylePatch, Workbook};

use crate::support::{package_parts, workbook_with_sheet};

fn text(value: &str) -> Option<String> {
    Some(value.to_owned())
}

/// A workbook of one empty sheet, its styles' `borders` list replaced.
fn workbook_with_borders(borders: &str) -> Workbook {
    let bytes = workbook_with_sheet("<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData/></worksheet>")
        .to_bytes()
        .unwrap();
    let mut package = oxoffice_opc::OpcPackage::from_reader(Cursor::new(bytes)).unwrap();
    let styles = String::from_utf8(package.get_part("/xl/styles.xml").unwrap().to_vec()).unwrap();
    let (start, end) = (
        styles.find("<borders").unwrap(),
        styles.find("</borders>").unwrap() + "</borders>".len(),
    );
    let styles = format!("{}{borders}{}", &styles[..start], &styles[end..]);
    package.set_part("/xl/styles.xml", styles.into_bytes());
    let mut bytes = Cursor::new(Vec::new());
    package.write_to(&mut bytes).unwrap();
    Workbook::from_bytes(bytes.get_ref()).unwrap()
}

fn empty() -> Workbook {
    workbook_with_borders(
        r#"<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>"#,
    )
}

/// A1 after each patch, saved and read again.
fn written(mut workbook: Workbook, patches: &[StylePatch]) -> Workbook {
    for patch in patches {
        workbook
            .sheet_at_mut(0)
            .unwrap()
            .set_style("A1", patch)
            .unwrap();
    }
    Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap()
}

/// The sides of A1, left, right, top, bottom and diagonal, each its style
/// and its colour when it has one, then the directions of the diagonal.
fn border_of(workbook: &Workbook) -> String {
    let style = workbook.sheet_at(0).unwrap().cell("A1").unwrap().style;
    let border = &style.border;
    let sides: Vec<String> = [
        &border.left,
        &border.right,
        &border.top,
        &border.bottom,
        &border.diagonal,
    ]
    .iter()
    .map(|side| match &side.color {
        Some(color) if color.source == ColorSource::Rgb => {
            format!(
                "{}/{}",
                side.style,
                color.rgb.as_deref().unwrap_or_default()
            )
        }
        _ => side.style.clone(),
    })
    .collect();
    let up = if border.diagonal_up { " up" } else { "" };
    let down = if border.diagonal_down { " down" } else { "" };
    format!("{}{up}{down}", sides.join(","))
}

#[test]
fn a_border_side_is_written_alone_and_the_sides_no_key_names_keep_what_the_cell_has() {
    let all = |style: &str, color: &str| StylePatch {
        border: text(style),
        border_color: text(color),
        ..StylePatch::default()
    };
    let cases: Vec<(&str, Vec<StylePatch>, &str)> = vec![
        (
            "one side",
            vec![StylePatch {
                border_bottom: text("thin"),
                ..StylePatch::default()
            }],
            "none,none,none,thin,none",
        ),
        (
            "two sides, each with its style and colour",
            vec![StylePatch {
                border_top: text("medium"),
                border_top_color: text("C00000"),
                border_bottom: text("thin"),
                border_bottom_color: text("#0000ff"),
                ..StylePatch::default()
            }],
            "none,none,medium/C00000,thin/0000FF,none",
        ),
        (
            "a side wins over border and border_color reaches it",
            vec![StylePatch {
                border_bottom: text("medium"),
                ..all("thin", "00AA00")
            }],
            "thin/00AA00,thin/00AA00,thin/00AA00,medium/00AA00,none",
        ),
        (
            "a side's own colour wins over border_color",
            vec![StylePatch {
                border_top_color: text("C00000"),
                ..all("thin", "00AA00")
            }],
            "thin/00AA00,thin/00AA00,thin/C00000,thin/00AA00,none",
        ),
        (
            "a side restyled alone is automatic, the others keep their colour",
            vec![
                all("thin", "112233"),
                StylePatch {
                    border_top: text("medium"),
                    ..StylePatch::default()
                },
            ],
            "thin/112233,thin/112233,medium,thin/112233,none",
        ),
        (
            "none clears one side",
            vec![
                all("thin", "112233"),
                StylePatch {
                    border_left: text("none"),
                    ..StylePatch::default()
                },
            ],
            "none,thin/112233,thin/112233,thin/112233,none",
        ),
        (
            "border does not write the diagonal",
            vec![
                StylePatch {
                    border_diagonal: text("thin"),
                    border_diagonal_up: Some(true),
                    ..StylePatch::default()
                },
                StylePatch {
                    border: text("none"),
                    ..StylePatch::default()
                },
            ],
            "none,none,none,none,thin up",
        ),
        (
            "a diagonal both ways, then one way",
            vec![
                StylePatch {
                    border_diagonal: text("double"),
                    border_diagonal_color: text("FF00FF"),
                    border_diagonal_up: Some(true),
                    border_diagonal_down: Some(true),
                    ..StylePatch::default()
                },
                StylePatch {
                    border_diagonal_up: Some(false),
                    ..StylePatch::default()
                },
            ],
            "none,none,none,none,double/FF00FF down",
        ),
    ];
    for (case, patches, expected) in cases {
        assert_eq!(border_of(&written(empty(), &patches)), expected, "{case}");
    }
}

#[test]
fn every_alignment_part_a_cell_reads_is_written_with_its_range() {
    let cases: Vec<(&str, Vec<StylePatch>, &str)> = vec![
        (
            "an indent on a general alignment makes it left",
            vec![StylePatch {
                indent: Some(2),
                ..StylePatch::default()
            }],
            "left indent=2 rotation=0 order=0 shrink=false",
        ),
        (
            "an indent keeps the alignment the cell has",
            vec![
                StylePatch {
                    horizontal: text("right"),
                    ..StylePatch::default()
                },
                StylePatch {
                    indent: Some(1),
                    ..StylePatch::default()
                },
            ],
            "right indent=1 rotation=0 order=0 shrink=false",
        ),
        (
            "an alignment named with the indent is not changed",
            vec![StylePatch {
                horizontal: text("center"),
                indent: Some(1),
                ..StylePatch::default()
            }],
            "center indent=1 rotation=0 order=0 shrink=false",
        ),
        (
            "an indent of 0 takes it away and keeps the alignment",
            vec![
                StylePatch {
                    indent: Some(250),
                    ..StylePatch::default()
                },
                StylePatch {
                    indent: Some(0),
                    ..StylePatch::default()
                },
            ],
            "left indent=0 rotation=0 order=0 shrink=false",
        ),
        (
            "a rotation, a reading order and shrink to fit",
            vec![StylePatch {
                text_rotation: Some(135),
                reading_order: Some(2),
                shrink_to_fit: Some(true),
                ..StylePatch::default()
            }],
            "general indent=0 rotation=135 order=2 shrink=true",
        ),
        (
            "vertical text",
            vec![StylePatch {
                text_rotation: Some(255),
                ..StylePatch::default()
            }],
            "general indent=0 rotation=255 order=0 shrink=false",
        ),
        (
            "parts at their default are not kept",
            vec![
                StylePatch {
                    text_rotation: Some(45),
                    reading_order: Some(1),
                    shrink_to_fit: Some(true),
                    ..StylePatch::default()
                },
                StylePatch {
                    text_rotation: Some(0),
                    reading_order: Some(0),
                    shrink_to_fit: Some(false),
                    ..StylePatch::default()
                },
            ],
            "general indent=0 rotation=0 order=0 shrink=false",
        ),
    ];
    for (case, patches, expected) in cases {
        let workbook = written(empty(), &patches);
        let style = workbook.sheet_at(0).unwrap().cell("A1").unwrap().style;
        let alignment = &style.alignment;
        let read = format!(
            "{} indent={} rotation={} order={} shrink={}",
            alignment.horizontal,
            alignment.indent,
            alignment.text_rotation,
            alignment.reading_order,
            alignment.shrink_to_fit
        );
        assert_eq!(read, expected, "{case}");
    }
}

#[test]
fn a_side_is_written_in_schema_order_beside_what_the_border_keeps_and_records_are_reused() {
    // A border as some writers leave it: no diagonal, a theme colour on the
    // left, which the edit does not touch.
    let mut workbook = workbook_with_borders(
        r#"<borders count="1"><border><left style="thin"><color theme="4"/></left><right/><top/><bottom/></border></borders>"#,
    );
    let patch = StylePatch {
        border_bottom: text("thin"),
        border_diagonal: text("thin"),
        border_diagonal_up: Some(true),
        ..StylePatch::default()
    };
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet.set_style("A1:A2", &patch).unwrap();
    // The same edit again, and an indent of 0 on a plain cell, add no record.
    sheet.set_style("A2", &patch).unwrap();
    sheet
        .set_style(
            "C1",
            &StylePatch {
                indent: Some(0),
                ..StylePatch::default()
            },
        )
        .unwrap();
    let saved = workbook.to_bytes().unwrap();
    let styles = String::from_utf8(package_parts(&saved)["xl/styles.xml"].clone()).unwrap();
    assert!(
        styles.contains(concat!(
            r#"<borders count="2"><border><left style="thin"><color theme="4"/></left><right/><top/><bottom/></border>"#,
            r#"<border diagonalUp="1"><left style="thin"><color theme="4"/></left><right/><top/>"#,
            r#"<bottom style="thin"><color indexed="64"/></bottom>"#,
            r#"<diagonal style="thin"><color indexed="64"/></diagonal></border></borders>"#
        )),
        "{styles}"
    );
    assert!(styles.contains(r#"<cellXfs count="2">"#), "{styles}");
    let read = Workbook::from_bytes(&saved).unwrap();
    assert_eq!(
        border_of(&read),
        "thin,none,none,thin,thin up",
        "the left side kept"
    );
}

#[test]
fn a_conditional_format_takes_the_sides_of_a_border_but_not_a_diagonal_or_an_alignment() {
    let mut workbook = empty();
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet
        .add_conditional_format(
            "A1:A3",
            Rule::Unique,
            StylePatch {
                border_bottom: text("thin"),
                border_bottom_color: text("C00000"),
                ..StylePatch::default()
            },
        )
        .unwrap();
    for refused in [
        StylePatch {
            indent: Some(1),
            ..StylePatch::default()
        },
        StylePatch {
            border_diagonal: text("thin"),
            border_diagonal_up: Some(true),
            ..StylePatch::default()
        },
    ] {
        let error = sheet
            .add_conditional_format("A1:A3", Rule::Unique, refused)
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("not the font, its size, the alignment or a diagonal border"),
            "{error}"
        );
    }
    let saved = workbook.to_bytes().unwrap();
    let styles = String::from_utf8(package_parts(&saved)["xl/styles.xml"].clone()).unwrap();
    assert!(
        styles.contains(
            r#"<dxf><border><bottom style="thin"><color rgb="FFC00000"/></bottom></border></dxf>"#
        ),
        "{styles}"
    );
}
