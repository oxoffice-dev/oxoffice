//! Style edits that name one side of a border or one part of an alignment:
//! what a cell reads back, which records are written and in which order,
//! and what is reused.

use std::io::Cursor;

use oxoffice_xlsx::{ColorSource, Rule, StylePatch, Workbook};

use crate::support::{package_parts, patch, workbook_with_sheet};

fn some(value: &str) -> Option<String> {
    Some(value.to_owned())
}

/// A workbook of one empty sheet, its styles' `borders` list replaced.
fn workbook_with_borders(borders: &str) -> Workbook {
    let sheet = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/></worksheet>"#;
    let bytes = workbook_with_sheet(sheet).to_bytes().unwrap();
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
        let mut sheet = workbook.sheet_at_mut(0).unwrap();
        sheet.set_style("A1", patch).unwrap();
    }
    Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap()
}

/// The sides of A1, left, right, top, bottom and diagonal, each its style
/// and its colour when it is an RGB one, then the directions of the diagonal.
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
    let thin = |color: &str| {
        patch(|p| {
            p.border = some("thin");
            p.border_color = some(color);
        })
    };
    let diagonal = |style: &str, up: bool, down: bool| {
        patch(|p| {
            p.border_diagonal = some(style);
            p.border_diagonal_up = Some(up);
            p.border_diagonal_down = Some(down);
        })
    };
    let cases: Vec<(&str, Vec<StylePatch>, &str)> = vec![
        (
            "one side",
            vec![patch(|p| p.border_bottom = some("thin"))],
            "none,none,none,thin,none",
        ),
        (
            "two sides, each with its style and colour",
            vec![patch(|p| {
                p.border_top = some("medium");
                p.border_top_color = some("C00000");
                p.border_bottom = some("thin");
                p.border_bottom_color = some("#0000ff");
            })],
            "none,none,medium/C00000,thin/0000FF,none",
        ),
        (
            "a side wins over border and border_color reaches it",
            vec![patch(|p| {
                p.border_bottom = some("medium");
                p.border = some("thin");
                p.border_color = some("00AA00");
            })],
            "thin/00AA00,thin/00AA00,thin/00AA00,medium/00AA00,none",
        ),
        (
            "a side's own colour wins over border_color",
            vec![patch(|p| {
                p.border_top_color = some("C00000");
                p.border = some("thin");
                p.border_color = some("00AA00");
            })],
            "thin/00AA00,thin/00AA00,thin/C00000,thin/00AA00,none",
        ),
        (
            "a side restyled alone is automatic, the others keep their colour",
            vec![thin("112233"), patch(|p| p.border_top = some("medium"))],
            "thin/112233,thin/112233,medium,thin/112233,none",
        ),
        (
            "none clears one side",
            vec![thin("112233"), patch(|p| p.border_left = some("none"))],
            "none,thin/112233,thin/112233,thin/112233,none",
        ),
        (
            "border does not write the diagonal",
            vec![
                diagonal("thin", true, false),
                patch(|p| p.border = some("none")),
            ],
            "none,none,none,none,thin up",
        ),
        (
            "a diagonal both ways, then one way",
            vec![
                diagonal("double", true, true),
                patch(|p| p.border_diagonal_up = Some(false)),
            ],
            "none,none,none,none,double down",
        ),
        (
            "none clears the diagonal and its directions",
            vec![
                diagonal("thin", true, false),
                patch(|p| p.border_diagonal = some("none")),
            ],
            "none,none,none,none,none",
        ),
        (
            "a diagonal drawn after a cleared one has only the direction it names",
            vec![
                diagonal("thin", true, false),
                patch(|p| p.border_diagonal = some("none")),
                patch(|p| {
                    p.border_diagonal = some("thin");
                    p.border_diagonal_down = Some(true);
                }),
            ],
            "none,none,none,none,thin down",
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
            vec![patch(|p| p.indent = Some(2))],
            "left indent=2 rotation=0 order=0 shrink=false wrap=false",
        ),
        (
            "an indent keeps the alignment the cell has",
            vec![
                patch(|p| p.horizontal = some("right")),
                patch(|p| p.indent = Some(1)),
            ],
            "right indent=1 rotation=0 order=0 shrink=false wrap=false",
        ),
        (
            "an alignment named with the indent is not changed",
            vec![patch(|p| {
                p.horizontal = some("general");
                p.indent = Some(3);
            })],
            "general indent=3 rotation=0 order=0 shrink=false wrap=false",
        ),
        (
            "an indent of 0 takes it away and keeps the alignment",
            vec![
                patch(|p| p.indent = Some(250)),
                patch(|p| p.indent = Some(0)),
            ],
            "left indent=0 rotation=0 order=0 shrink=false wrap=false",
        ),
        (
            "a rotation, a reading order and shrink to fit",
            vec![patch(|p| {
                p.text_rotation = Some(135);
                p.reading_order = Some(2);
                p.shrink_to_fit = Some(true);
            })],
            "general indent=0 rotation=135 order=2 shrink=true wrap=false",
        ),
        (
            "vertical text",
            vec![patch(|p| p.text_rotation = Some(255))],
            "general indent=0 rotation=255 order=0 shrink=false wrap=false",
        ),
        (
            "parts at their default are not kept",
            vec![
                patch(|p| {
                    p.text_rotation = Some(45);
                    p.reading_order = Some(1);
                    p.shrink_to_fit = Some(true);
                }),
                patch(|p| {
                    p.text_rotation = Some(0);
                    p.reading_order = Some(0);
                    p.shrink_to_fit = Some(false);
                }),
            ],
            "general indent=0 rotation=0 order=0 shrink=false wrap=false",
        ),
        (
            "shrink to fit takes wrap off",
            vec![
                patch(|p| p.wrap_text = Some(true)),
                patch(|p| p.shrink_to_fit = Some(true)),
            ],
            "general indent=0 rotation=0 order=0 shrink=true wrap=false",
        ),
        (
            "wrap takes shrink to fit off",
            vec![
                patch(|p| p.shrink_to_fit = Some(true)),
                patch(|p| p.wrap_text = Some(true)),
            ],
            "general indent=0 rotation=0 order=0 shrink=false wrap=true",
        ),
    ];
    for (case, patches, expected) in cases {
        let workbook = written(empty(), &patches);
        let style = workbook.sheet_at(0).unwrap().cell("A1").unwrap().style;
        let alignment = &style.alignment;
        let read = format!(
            "{} indent={} rotation={} order={} shrink={} wrap={}",
            alignment.horizontal,
            alignment.indent,
            alignment.text_rotation,
            alignment.reading_order,
            alignment.shrink_to_fit,
            alignment.wrap_text
        );
        assert_eq!(read, expected, "{case}");
    }
}

#[test]
fn a_side_is_written_in_schema_order_beside_what_the_border_keeps_and_records_are_reused() {
    // A border as some writers leave it: `start` and `end` for the sides, no
    // diagonal, an `outline` attribute and a tinted theme colour on a side
    // the edit does not name: all of it stays.
    let mut workbook = workbook_with_borders(concat!(
        r#"<borders count="1"><border outline="0"><start style="thin"><color rgb="FF112233"/></start>"#,
        r#"<end style="thin"><color theme="4" tint="0.5"/></end><top/><bottom/></border></borders>"#
    ));
    let edit = patch(|p| {
        p.border_left = some("medium");
        p.border_bottom = some("thin");
        p.border_diagonal = some("thin");
        p.border_diagonal_up = Some(true);
    });
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet.set_style("A1:A2", &edit).unwrap();
    // The same edit again, and an indent of 0 on a plain cell, add no record.
    sheet.set_style("A2", &edit).unwrap();
    sheet
        .set_style("C1", &patch(|p| p.indent = Some(0)))
        .unwrap();
    let saved = workbook.to_bytes().unwrap();
    let styles = String::from_utf8(package_parts(&saved)["xl/styles.xml"].clone()).unwrap();
    assert!(
        styles.contains(concat!(
            r#"<borders count="2"><border outline="0"><start style="thin"><color rgb="FF112233"/></start>"#,
            r#"<end style="thin"><color theme="4" tint="0.5"/></end><top/><bottom/></border>"#,
            r#"<border outline="0" diagonalUp="1"><start style="medium"><color indexed="64"/></start>"#,
            r#"<end style="thin"><color theme="4" tint="0.5"/></end><top/>"#,
            r#"<bottom style="thin"><color indexed="64"/></bottom>"#,
            r#"<diagonal style="thin"><color indexed="64"/></diagonal></border></borders>"#
        )),
        "{styles}"
    );
    assert!(styles.contains(r#"<cellXfs count="2">"#), "{styles}");
    assert_eq!(
        border_of(&Workbook::from_bytes(&saved).unwrap()),
        "medium,thin,none,thin,thin up"
    );
}

#[test]
fn a_conditional_format_takes_the_sides_of_a_border_but_not_a_diagonal_or_an_alignment() {
    let mut workbook = empty();
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    let side = patch(|p| {
        p.border_bottom = some("thin");
        p.border_bottom_color = some("C00000");
    });
    sheet
        .add_conditional_format("A1:A3", Rule::Unique, side)
        .unwrap();
    for refused in [
        patch(|p| p.indent = Some(1)),
        patch(|p| {
            p.border_diagonal = some("thin");
            p.border_diagonal_up = Some(true);
        }),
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
