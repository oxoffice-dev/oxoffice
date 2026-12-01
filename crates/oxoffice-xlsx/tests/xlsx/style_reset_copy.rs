//! Parts of a style that can be put back to their default (a fill, a font
//! colour, the vertical align of a font, the protection of a cell, a whole
//! part with `reset`), and the style of a cell given to other cells.

use std::io::Cursor;
use std::sync::Arc;

use oxoffice_xlsx::{
    ColorSource, Fill, ResolvedStyle, Rule, StylePart, StylePatch, Value, Workbook,
};

use crate::support::{package_parts, patch, workbook_with_sheets, zip_of};

fn some(value: &str) -> Option<String> {
    Some(value.to_owned())
}

/// The first cell format of a workbook that says nothing.
const BLANK_FIRST: &str = r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>"#;

/// A workbook of four sheets, `Sheet1`, `Sheet2`, `O'Brien` and `Chart` (a
/// chartsheet), whose styles hold a named cell style `Note` (cell format 1,
/// which also says `quotePrefix`) that `Sheet2!A1` and the row 7 of `Sheet2`
/// have, and whose first cell format is `first` (with the `numFmt` it needs
/// in `numfmts`). `O'Brien!A1` has a cell format the styles do not hold.
fn workbook_with(first: &str, numfmts: &str) -> Workbook {
    let sheet = |data: &str| {
        format!(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{data}</sheetData></worksheet>"#
        )
    };
    let (empty, note, missing) = (
        sheet(""),
        sheet(
            r#"<row r="1"><c r="A1" s="1" t="inlineStr"><is><t>note</t></is></c></row><row r="7" s="1" customFormat="1"><c r="A7"/></row>"#,
        ),
        sheet(r#"<row r="1"><c r="A1" s="99" t="inlineStr"><is><t>?</t></is></c></row>"#),
    );
    let mut workbook = workbook_with_sheets(&[&empty, &note, &missing, &empty], false);
    workbook.rename_sheet("Sheet3", "O'Brien").unwrap();
    workbook.rename_sheet("Sheet4", "Chart").unwrap();
    let bytes = workbook.to_bytes().unwrap();
    let mut package = oxoffice_opc::OpcPackage::from_reader(Cursor::new(bytes)).unwrap();
    let styles = String::from_utf8(package.get_part("/xl/styles.xml").unwrap().to_vec()).unwrap();
    let styles = styles
        .replace(
            r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>"#,
            r#"<cellStyleXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>"#,
        )
        .replace(
            r#"<cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>"#,
            &format!(
                r#"<cellXfs count="2">{first}<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="1" quotePrefix="1"/>"#
            ),
        )
        .replace(
            r#"<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/>"#,
            r#"<cellStyles count="2"><cellStyle name="Normal" xfId="0" builtinId="0"/><cellStyle name="Note" xfId="1"/>"#,
        )
        .replace("<fonts ", &format!("{numfmts}<fonts "));
    assert!(styles.contains(r#"quotePrefix="1""#) && styles.contains(r#"name="Note""#));
    package.set_part("/xl/styles.xml", styles.into_bytes());
    let mut bytes = Cursor::new(Vec::new());
    package.write_to(&mut bytes).unwrap();
    // The fourth sheet is a chartsheet.
    let mut parts = package_parts(bytes.get_ref());
    let rels = String::from_utf8(parts["xl/_rels/workbook.xml.rels"].clone()).unwrap();
    let rels: Vec<String> = rels
        .split("<Relationship ")
        .map(|part| match part.contains("worksheets/sheet4.xml") {
            true => part.replace("relationships/worksheet", "relationships/chartsheet"),
            false => part.to_owned(),
        })
        .collect();
    parts.insert(
        "xl/_rels/workbook.xml.rels".to_owned(),
        rels.join("<Relationship ").into_bytes(),
    );
    let entries: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    Workbook::from_bytes(&zip_of(&entries)).unwrap()
}

fn workbook() -> Workbook {
    workbook_with(BLANK_FIRST, "")
}

fn styles_of(workbook: &Workbook) -> String {
    let saved = workbook.to_bytes().unwrap();
    String::from_utf8(package_parts(&saved)["xl/styles.xml"].clone()).unwrap()
}

/// How many cell format records the workbook holds.
fn formats(workbook: &Workbook) -> usize {
    let styles = styles_of(workbook);
    let from = styles.find("<cellXfs count=\"").unwrap() + "<cellXfs count=\"".len();
    styles[from..].split('"').next().unwrap().parse().unwrap()
}

/// What a style says of the parts these tests write.
fn look(style: &ResolvedStyle) -> String {
    let fill = match &style.fill {
        Fill::Pattern {
            pattern,
            foreground: Some(color),
            ..
        } if pattern == "solid" => format!("solid/{}", color.rgb.as_deref().unwrap_or("?")),
        Fill::Pattern { pattern, .. } => pattern.clone(),
        Fill::Gradient { .. } => "gradient".to_owned(),
    };
    let font_color = match &style.font.color {
        None => "none".to_owned(),
        Some(color) => match (&color.source, &color.rgb) {
            (ColorSource::Auto, _) => "auto".to_owned(),
            (ColorSource::Theme(index), _) => format!("theme{index}"),
            (_, rgb) => rgb.clone().unwrap_or_default(),
        },
    };
    format!(
        "fill={fill} color={font_color} align={} bold={} italic={} size={} locked={} hidden={}",
        style.font.vertical_align.as_deref().unwrap_or("-"),
        style.font.bold,
        style.font.italic,
        style.font.size.unwrap_or(0.0),
        style.protection.locked,
        style.protection.hidden,
    )
}

/// A1 of the first sheet after each patch, saved and read again.
fn written(patches: &[StylePatch]) -> Workbook {
    let mut workbook = workbook();
    for patch in patches {
        workbook
            .sheet_at_mut(0)
            .unwrap()
            .set_style("A1", patch)
            .unwrap();
    }
    Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap()
}

fn style_at(workbook: &Workbook, sheet: &str, cell: &str) -> Arc<ResolvedStyle> {
    workbook.sheet(sheet).unwrap().cell(cell).unwrap().style
}

const DEFAULT: &str =
    "fill=none color=theme1 align=- bold=false italic=false size=11 locked=true hidden=false";

#[test]
fn a_fill_a_font_colour_a_vertical_align_and_the_protection_go_back_to_their_default() {
    let cases: Vec<(&str, Vec<StylePatch>, &str)> = vec![
        (
            "a vertical align",
            vec![patch(|p| p.font_vertical_align = some("superscript"))],
            "fill=none color=theme1 align=superscript bold=false italic=false size=11 locked=true hidden=false",
        ),
        (
            "subscript replaces superscript",
            vec![
                patch(|p| p.font_vertical_align = some("superscript")),
                patch(|p| p.font_vertical_align = some("subscript")),
            ],
            "fill=none color=theme1 align=subscript bold=false italic=false size=11 locked=true hidden=false",
        ),
        (
            "baseline takes it away and keeps the rest of the font",
            vec![
                patch(|p| {
                    p.font_vertical_align = some("superscript");
                    p.bold = Some(true);
                }),
                patch(|p| p.font_vertical_align = some("baseline")),
            ],
            "fill=none color=theme1 align=- bold=true italic=false size=11 locked=true hidden=false",
        ),
        (
            "none takes a fill away and keeps the font",
            vec![
                patch(|p| {
                    p.fill = some("FFFF00");
                    p.italic = Some(true);
                }),
                patch(|p| p.fill = some("none")),
            ],
            "fill=none color=theme1 align=- bold=false italic=true size=11 locked=true hidden=false",
        ),
        (
            "none on a cell without a fill changes nothing",
            vec![patch(|p| p.fill = some("none"))],
            DEFAULT,
        ),
        (
            "auto puts a font colour back",
            vec![
                patch(|p| p.font_color = some("FF0000")),
                patch(|p| p.font_color = some("auto")),
            ],
            "fill=none color=auto align=- bold=false italic=false size=11 locked=true hidden=false",
        ),
        (
            "auto replaces the theme colour of the font",
            vec![patch(|p| p.font_color = some("auto"))],
            "fill=none color=auto align=- bold=false italic=false size=11 locked=true hidden=false",
        ),
        (
            "unlocked and hidden",
            vec![patch(|p| {
                p.locked = Some(false);
                p.hidden = Some(true);
            })],
            "fill=none color=theme1 align=- bold=false italic=false size=11 locked=false hidden=true",
        ),
        (
            "locked again keeps hidden",
            vec![
                patch(|p| {
                    p.locked = Some(false);
                    p.hidden = Some(true);
                }),
                patch(|p| p.locked = Some(true)),
            ],
            "fill=none color=theme1 align=- bold=false italic=false size=11 locked=true hidden=true",
        ),
    ];
    for (case, patches, expected) in cases {
        let workbook = written(&patches);
        assert_eq!(
            look(&style_at(&workbook, "Sheet1", "A1")),
            expected,
            "{case}"
        );
    }
}

/// A style that writes a part of each kind.
fn busy() -> StylePatch {
    patch(|p| {
        p.bold = Some(true);
        p.italic = Some(true);
        p.font_size = Some(20.0);
        p.fill = some("FFFF00");
        p.border = some("thin");
        p.horizontal = some("right");
        p.wrap_text = Some(true);
        p.indent = Some(2);
        p.number_format = some("0.00");
        p.locked = Some(false);
    })
}

#[test]
fn a_reset_puts_whole_parts_back_before_the_keys_of_the_call_are_written() {
    let busy = busy();
    let reset = |parts: &[StylePart], set: fn(&mut StylePatch)| {
        patch(|p| {
            p.reset = parts.to_vec();
            set(p);
        })
    };
    let all_default = format!("{DEFAULT} | general indent=0 wrap=false bottom | none | General");
    // Each case reads A1: the style summary, its alignment and its
    // border, its number format.
    #[allow(clippy::type_complexity)]
    let cases: Vec<(&str, StylePatch, &str)> = vec![
        (
            "the font",
            reset(&[StylePart::Font], |p| p.italic = Some(true)),
            "fill=solid/FFFF00 color=theme1 align=- bold=false italic=true size=11 locked=false hidden=false | right indent=2 wrap=true bottom | thin | 0.00",
        ),
        (
            "the fill",
            reset(&[StylePart::Fill], |_| {}),
            "fill=none color=theme1 align=- bold=true italic=true size=20 locked=false hidden=false | right indent=2 wrap=true bottom | thin | 0.00",
        ),
        (
            "the border and a side written over it",
            reset(&[StylePart::Border], |p| p.border_bottom = some("medium")),
            "fill=solid/FFFF00 color=theme1 align=- bold=true italic=true size=20 locked=false hidden=false | right indent=2 wrap=true bottom | none,none,none,medium | 0.00",
        ),
        (
            "the alignment replaced by one part",
            reset(&[StylePart::Alignment], |p| p.vertical = some("top")),
            "fill=solid/FFFF00 color=theme1 align=- bold=true italic=true size=20 locked=false hidden=false | general indent=0 wrap=false top | thin | 0.00",
        ),
        (
            "the number format",
            reset(&[StylePart::NumberFormat], |_| {}),
            "fill=solid/FFFF00 color=theme1 align=- bold=true italic=true size=20 locked=false hidden=false | right indent=2 wrap=true bottom | thin | General",
        ),
        (
            "the protection",
            reset(&[StylePart::Protection], |_| {}),
            "fill=solid/FFFF00 color=theme1 align=- bold=true italic=true size=20 locked=true hidden=false | right indent=2 wrap=true bottom | thin | 0.00",
        ),
        (
            "every part at once",
            reset(&StylePart::ALL, |_| {}),
            &all_default,
        ),
    ];
    for (case, reset, expected) in cases {
        let mut workbook = workbook();
        let mut sheet = workbook.sheet_at_mut(0).unwrap();
        sheet.set_style("A1", &busy).unwrap();
        sheet.set_style("A1", &reset).unwrap();
        let workbook = Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap();
        let style = style_at(&workbook, "Sheet1", "A1");
        let sides = [
            &style.border.left,
            &style.border.right,
            &style.border.top,
            &style.border.bottom,
        ];
        let border = if sides.iter().all(|side| side.style == "thin") {
            "thin".to_owned()
        } else if sides.iter().all(|side| side.style == "none") {
            "none".to_owned()
        } else {
            sides
                .iter()
                .map(|side| side.style.as_str())
                .collect::<Vec<_>>()
                .join(",")
        };
        let read = format!(
            "{} | {} indent={} wrap={} {} | {border} | {}",
            look(&style),
            style.alignment.horizontal,
            style.alignment.indent,
            style.alignment.wrap_text,
            style.alignment.vertical,
            style.number_format,
        );
        assert_eq!(read, expected, "{case}");
    }
    // A reset leaves the named cell style of the cell as it is.
    let mut workbook = workbook();
    let mut sheet = workbook.sheet_mut("Sheet2").unwrap();
    sheet.set_style("A1", &busy).unwrap();
    sheet
        .set_style("A1", &reset(&StylePart::ALL, |_| {}))
        .unwrap();
    let style = style_at(&workbook, "Sheet2", "A1");
    assert_eq!(style.style_name.as_deref(), Some("Note"));
    assert_eq!(look(&style), DEFAULT);
}

#[test]
fn a_reset_goes_back_to_what_the_first_cell_format_says_and_a_full_reset_is_no_style() {
    // The first cell format as some producers write it: Google Sheets' (an
    // alignment), LibreOffice's (a General number format of its own, an
    // alignment and a protection spelled out), and one that is not a no-op.
    let cases = [
        ("a blank one", BLANK_FIRST, "", "general"),
        (
            "Google Sheets'",
            r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment vertical="bottom"/></xf>"#,
            "",
            "general",
        ),
        (
            "LibreOffice's",
            r#"<xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1" applyAlignment="1" applyProtection="1"><alignment horizontal="general" vertical="bottom" wrapText="false"/><protection locked="true" hidden="false"/></xf>"#,
            r#"<numFmts count="1"><numFmt numFmtId="164" formatCode="General"/></numFmts>"#,
            "general",
        ),
        (
            "one that is 0.00, centered and unlocked",
            r#"<xf numFmtId="2" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1" applyAlignment="1" applyProtection="1"><alignment horizontal="center"/><protection locked="0"/></xf>"#,
            "",
            "center",
        ),
    ];
    for (case, first, numfmts, horizontal) in cases {
        let mut workbook = workbook_with(first, numfmts);
        let untouched = style_at(&workbook, "Sheet1", "D1");
        let formats_before = formats(&workbook);
        let mut sheet = workbook.sheet_at_mut(0).unwrap();
        sheet.set_style("A1", &busy()).unwrap();
        sheet
            .set_style("A1", &patch(|p| p.reset = StylePart::ALL.to_vec()))
            .unwrap();
        // One part alone, and the keys of the call written over the first
        // cell format's own.
        sheet.set_style("B1", &busy()).unwrap();
        sheet
            .set_style(
                "B1",
                &patch(|p| {
                    p.reset = vec![StylePart::Alignment];
                    p.vertical = some("top");
                }),
            )
            .unwrap();
        let saved = Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap();
        // A full reset reads as a cell that never had a style, adds no record
        // (the one `busy` appended is the only one) and is no longer written.
        assert_eq!(style_at(&saved, "Sheet1", "A1"), untouched, "{case}");
        assert_eq!(formats(&saved), formats_before + 2, "{case}");
        let sheet_xml = String::from_utf8(
            package_parts(&workbook.to_bytes().unwrap())["xl/worksheets/sheet1.xml"].clone(),
        )
        .unwrap();
        assert!(!sheet_xml.contains(r#"r="A1""#), "{case}: {sheet_xml}");
        let alignment = &style_at(&saved, "Sheet1", "B1").alignment;
        assert_eq!(
            (
                alignment.horizontal.as_str(),
                alignment.vertical.as_str(),
                alignment.wrap_text,
                alignment.indent
            ),
            (horizontal, "top", false, 0),
            "{case}"
        );
    }
}

#[test]
fn the_records_written_are_in_schema_order_and_found_again() {
    let mut workbook = workbook();
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    sheet
        .set_style(
            "A1",
            &patch(|p| {
                p.horizontal = some("center");
                p.locked = Some(false);
                p.font_vertical_align = some("subscript");
                p.font_color = some("auto");
            }),
        )
        .unwrap();
    // The same again, a protection at its default and a fill that is none
    // add no record.
    sheet
        .set_style(
            "A2",
            &patch(|p| {
                p.horizontal = some("center");
                p.locked = Some(false);
                p.font_vertical_align = some("subscript");
                p.font_color = some("auto");
            }),
        )
        .unwrap();
    sheet
        .set_style(
            "A3",
            &patch(|p| {
                p.locked = Some(true);
                p.hidden = Some(false);
                p.fill = some("none");
            }),
        )
        .unwrap();
    let styles = styles_of(&workbook);
    assert!(
        styles.contains(concat!(
            r#"<font><vertAlign val="subscript"/><sz val="11"/><color auto="1"/>"#,
            r#"<name val="Calibri"/><family val="2"/><scheme val="minor"/></font>"#
        )),
        "{styles}"
    );
    assert!(
        styles
            .contains(r#"<alignment horizontal="center"/><protection locked="0"/></xf></cellXfs>"#),
        "{styles}"
    );
    assert!(styles.contains(r#"<fonts count="2">"#), "{styles}");
    assert!(styles.contains(r#"<fills count="2">"#), "{styles}");
    // The default cell format and the "Note" one, and the one written.
    assert_eq!(formats(&workbook), 3);
    // A cell format that says `locked="1"` is the one that says nothing.
    let sheet = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/></worksheet>"#;
    let mut explicit = workbook_with_sheets(&[sheet], false);
    let bytes = explicit.to_bytes().unwrap();
    let mut package = oxoffice_opc::OpcPackage::from_reader(Cursor::new(bytes)).unwrap();
    let text = String::from_utf8(package.get_part("/xl/styles.xml").unwrap().to_vec()).unwrap();
    package.set_part(
        "/xl/styles.xml",
        text.replace(
            r#"<cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>"#,
            r#"<cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyProtection="1"><protection locked="1" hidden="1"/></xf>"#,
        )
        .into_bytes(),
    );
    let mut bytes = Cursor::new(Vec::new());
    package.write_to(&mut bytes).unwrap();
    explicit = Workbook::from_bytes(bytes.get_ref()).unwrap();
    let mut sheet = explicit.sheet_at_mut(0).unwrap();
    sheet
        .set_style("A1", &patch(|p| p.hidden = Some(true)))
        .unwrap();
    assert_eq!(formats(&explicit), 2);
}

#[test]
fn a_style_that_cannot_be_written_is_refused_with_what_to_write() {
    let cases: Vec<(&str, StylePatch, &str)> = vec![
        (
            "a vertical align",
            patch(|p| p.font_vertical_align = some("sideways")),
            "\"sideways\" is not a font vertical alignment: write one of superscript, subscript, baseline",
        ),
        (
            "a fill that is not a colour",
            patch(|p| p.fill = some("red")),
            "fill is a colour of six hex digits such as \"FF0000\", or \"none\", not \"red\"",
        ),
        (
            "a font colour that is not a colour",
            patch(|p| p.font_color = some("none")),
            "font_color is a colour of six hex digits such as \"FF0000\", or \"auto\", not \"none\"",
        ),
    ];
    for (case, refused, message) in cases {
        let mut workbook = workbook();
        let mut sheet = workbook.sheet_at_mut(0).unwrap();
        let error = sheet.set_style("A1", &refused).unwrap_err();
        assert!(error.to_string().contains(message), "{case}: {error}");
    }
    assert_eq!(
        StylePart::parse("number_format"),
        Some(StylePart::NumberFormat)
    );
    assert_eq!(StylePart::parse("colour"), None);
}

#[test]
fn a_conditional_format_writes_colours_only_not_a_reset_or_none_or_auto() {
    let mut workbook = workbook();
    let mut sheet = workbook.sheet_at_mut(0).unwrap();
    for refused in [
        patch(|p| p.fill = some("none")),
        patch(|p| p.font_color = some("auto")),
        patch(|p| p.font_vertical_align = some("superscript")),
        patch(|p| p.locked = Some(false)),
        patch(|p| p.reset = vec![StylePart::Fill]),
    ] {
        let error = sheet
            .add_conditional_format("A1:A3", Rule::Unique, refused)
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("a conditional format writes colours"),
            "{error}"
        );
    }
}

/// Template cells: `Sheet2!A1` carries every part (the `Note` cell style and
/// its `quotePrefix` included), `O'Brien!B2` a number format only, and column
/// C of `Sheet2` is bold under no cell.
fn with_templates() -> Workbook {
    let mut workbook = workbook();
    let mut sheet = workbook.sheet_mut("Sheet2").unwrap();
    sheet
        .set_style(
            "A1",
            &patch(|p| {
                p.bold = Some(true);
                p.font_vertical_align = some("superscript");
                p.font_color = some("C00000");
                p.fill = some("FFFF00");
                p.border_bottom = some("medium");
                p.horizontal = some("center");
                p.indent = Some(1);
                p.number_format = some("0.00");
                p.locked = Some(false);
                p.hidden = Some(true);
            }),
        )
        .unwrap();
    sheet
        .set_style("C:C", &patch(|p| p.bold = Some(true)))
        .unwrap();
    let mut sheet = workbook.sheet_mut("O'Brien").unwrap();
    sheet.set_number_format("B2", "0.0%").unwrap();
    workbook
}

#[test]
fn the_whole_style_of_a_cell_is_given_to_other_cells_without_a_new_record() {
    let template = with_templates();
    let formats_before = formats(&template);
    let note = style_at(&template, "Sheet2", "A1");
    assert_eq!(note.style_name.as_deref(), Some("Note"));
    // Each case: the source as written and as (sheet, cell), the target
    // range, the cells read and what the source says.
    #[allow(clippy::type_complexity)]
    let cases: Vec<(&str, &str, (&str, &str), &str, Vec<&str>, &str)> = vec![
        (
            "a cell of another sheet to a range",
            "Sheet2!A1",
            ("Sheet2", "A1"),
            "B2:C3",
            vec!["B2", "C3"],
            "fill=solid/FFFF00 color=C00000 align=superscript bold=true italic=false size=11 locked=false hidden=true",
        ),
        (
            "a cell of a sheet with an apostrophe in its name, absolute",
            "'O''Brien'!$B$2",
            ("O'Brien", "B2"),
            "D4",
            vec!["D4"],
            DEFAULT,
        ),
        (
            "a cell of this sheet, the target's own style gone",
            "B2",
            ("Sheet1", "B2"),
            "A5:A6",
            vec!["A5", "A6"],
            "fill=none color=theme1 align=- bold=false italic=true size=11 locked=true hidden=false",
        ),
        (
            "a cell the sheet does not write takes its column's style",
            "Sheet2!C40",
            ("Sheet2", "C40"),
            "E1",
            vec!["E1"],
            "fill=none color=theme1 align=- bold=true italic=false size=11 locked=true hidden=false",
        ),
        (
            "a cell the sheet does not write takes its row's style",
            "Sheet2!B7",
            ("Sheet2", "B7"),
            "E8",
            vec!["E8"],
            DEFAULT,
        ),
        (
            "a cell whose style record the workbook does not hold gives the default one",
            "'O''Brien'!A1",
            ("O'Brien", "A1"),
            "E9:E10",
            vec!["E9", "E10"],
            DEFAULT,
        ),
        (
            "whole columns",
            "Sheet2!A1",
            ("Sheet2", "A1"),
            "F:G",
            vec!["F1", "G1000"],
            "fill=solid/FFFF00 color=C00000 align=superscript bold=true italic=false size=11 locked=false hidden=true",
        ),
        (
            "whole rows",
            "Sheet2!A1",
            ("Sheet2", "A1"),
            "9:10",
            vec!["A9", "J10"],
            "fill=solid/FFFF00 color=C00000 align=superscript bold=true italic=false size=11 locked=false hidden=true",
        ),
    ];
    for (case, from, (source_sheet, source_cell), to, read, expected) in cases {
        let mut workbook = with_templates();
        let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
        // The cells of Sheet1 have a style of their own, and B2 a value.
        sheet
            .set_style("A5:A6", &patch(|p| p.fill = some("00FF00")))
            .unwrap();
        sheet.set_value("B2", Value::Number(7.0)).unwrap();
        sheet
            .set_style("B2", &patch(|p| p.italic = Some(true)))
            .unwrap();
        sheet.copy_style(from, to).unwrap();
        let workbook_bytes = workbook.to_bytes().unwrap();
        let workbook = Workbook::from_bytes(&workbook_bytes).unwrap();
        let source = style_at(&workbook, source_sheet, source_cell);
        assert_eq!(look(&source), expected, "{case}");
        // No cell is written with a record the styles do not have.
        let sheet_xml =
            String::from_utf8(package_parts(&workbook_bytes)["xl/worksheets/sheet1.xml"].clone())
                .unwrap();
        assert!(!sheet_xml.contains(r#"s="99""#), "{case}: {sheet_xml}");
        for cell in read {
            assert_eq!(
                style_at(&workbook, "Sheet1", cell),
                source,
                "{case}: {cell}"
            );
        }
        // Only the records of the setup were written, none for the copy.
        assert_eq!(formats(&workbook), formats_before + 2, "{case}");
    }
    // The cell style comes along, the values stay.
    let mut workbook = with_templates();
    let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
    sheet.set_value("B2", Value::Number(7.0)).unwrap();
    sheet.copy_style("Sheet2!A1", "B2").unwrap();
    let saved = Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap();
    assert_eq!(style_at(&saved, "Sheet1", "B2"), note);
    assert_eq!(
        saved.sheet("Sheet1").unwrap().cell("B2").unwrap().value,
        Value::Number(7.0)
    );
}

#[test]
fn the_default_style_of_a_cell_clears_the_style_of_the_cells_it_is_given_to() {
    let mut workbook = with_templates();
    let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
    sheet
        .set_style("A1:B2", &patch(|p| p.bold = Some(true)))
        .unwrap();
    sheet.copy_style("Z99", "A1:B2").unwrap();
    for cell in ["A1", "B2"] {
        assert_eq!(
            look(&style_at(&workbook, "Sheet1", cell)),
            DEFAULT,
            "{cell}"
        );
    }
}

#[test]
fn a_style_is_copied_from_one_cell_of_this_workbook_and_the_rest_is_refused() {
    let cases: Vec<(&str, &str, &str, &str)> = vec![
        (
            "another workbook",
            "[Book2.xlsx]Sheet1!A1",
            "B1",
            "names another workbook",
        ),
        (
            "another workbook, quoted",
            "'[Book2.xlsx]Sheet 1'!A1",
            "B1",
            "names another workbook",
        ),
        (
            "a sheet the workbook does not have",
            "Nope!A1",
            "B1",
            "no sheet is named \"Nope\"",
        ),
        (
            "a sheet that holds no cells",
            "Chart!A1",
            "B1",
            "sheet Chart is a chartsheet: it holds no cells",
        ),
        (
            "a range as the source, a target of another shape",
            "A1:B2",
            "B1:C1",
            "A1:B2 (2 rows by 2 columns) a target of the same shape or a whole multiple of it, not B1:C1 (1 row by 2 columns)",
        ),
        (
            "a range as the source, a target that is not a multiple",
            "A1:B2",
            "A5:C6",
            "not A5:C6 (2 rows by 3 columns)",
        ),
        (
            "a range as the source, one cell as the target",
            "A1:B1",
            "A5",
            "name the whole target range",
        ),
        (
            "whole rows as the source",
            "1:2",
            "A5:B6",
            "not of whole rows or columns",
        ),
        (
            "whole columns as the source",
            "A:B",
            "A5:B6",
            "not of whole rows or columns",
        ),
        (
            "whole columns as the target of a range",
            "A1:B2",
            "C:D",
            "not to whole rows or columns",
        ),
        (
            "a range past a million cells",
            "A1:XFD1000",
            "A1:XFD2000",
            "at most 1000000 are styled at once",
        ),
        ("a source that is not a cell", "A0", "B1", "A0"),
        ("an unfinished sheet name", "'Sheet2!A1", "B1", "'Sheet2!A1"),
        ("a target that is not a range", "A1", "B", "B"),
    ];
    for (case, from, to, message) in cases {
        let mut workbook = with_templates();
        let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
        let error = sheet.copy_style(from, to).unwrap_err();
        assert!(error.to_string().contains(message), "{case}: {error}");
    }
    // A refusal changes nothing.
    let mut workbook = with_templates();
    let before = formats(&workbook);
    let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
    sheet.copy_style("Nope!A1", "A1:B2").unwrap_err();
    assert_eq!(formats(&workbook), before);
}

/// The fill colour of a cell, `-` for none.
fn fill_at(workbook: &Workbook, sheet: &str, cell: &str) -> String {
    let style = style_at(workbook, sheet, cell);
    match &style.fill {
        Fill::Pattern {
            pattern,
            foreground: Some(color),
            ..
        } if pattern == "solid" => color.rgb.clone().unwrap(),
        _ => "-".to_owned(),
    }
}

#[test]
fn a_range_of_styles_tiles_over_a_target_of_the_same_shape_or_a_multiple_and_overlap_is_read_first()
{
    let fills = |sheet: &str, cells: &[&str], workbook: &Workbook| -> Vec<String> {
        cells
            .iter()
            .map(|cell| fill_at(workbook, sheet, cell))
            .collect()
    };
    // (case, from, to, the cells read, the fills they hold)
    let cases = vec![
        (
            "the same shape",
            "A1:B2",
            "D1:E2",
            vec!["D1", "E1", "D2", "E2"],
            vec!["111111", "222222", "333333", "444444"],
        ),
        (
            "a multiple in each direction",
            "A1:B2",
            "A5:F8",
            vec!["A5", "B5", "C5", "D5", "A6", "B6", "A7", "B8", "F8"],
            vec![
                "111111", "222222", "111111", "222222", "333333", "444444", "111111", "444444",
                "444444",
            ],
        ),
        (
            "one row down a column",
            "A1:B1",
            "A10:B12",
            vec!["A10", "B10", "A11", "B12"],
            vec!["111111", "222222", "111111", "222222"],
        ),
        (
            "overlap: the source as it was before the call",
            "A1:B2",
            "A2:B5",
            vec!["A2", "B2", "A3", "B3", "A4", "B4", "A5", "B5"],
            vec![
                "111111", "222222", "333333", "444444", "111111", "222222", "333333", "444444",
            ],
        ),
        (
            "a range of another sheet",
            "Sheet2!A1:B1",
            "H1:K1",
            vec!["H1", "I1", "J1", "K1"],
            vec!["FFFF00", "-", "FFFF00", "-"],
        ),
        (
            "a range of one cell is a cell",
            "A1:A1",
            "G1:H3",
            vec!["G1", "H3"],
            vec!["111111", "111111"],
        ),
    ];
    for (case, from, to, read, expected) in cases {
        let mut workbook = with_templates();
        let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
        for (cell, color) in [
            ("A1", "111111"),
            ("B1", "222222"),
            ("A2", "333333"),
            ("B2", "444444"),
        ] {
            sheet
                .set_style(cell, &patch(|p| p.fill = some(color)))
                .unwrap();
        }
        let before = formats(&workbook);
        let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
        sheet.copy_style(from, to).unwrap();
        // No record is written for the copy.
        assert_eq!(formats(&workbook), before, "{case}");
        let saved = Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap();
        assert_eq!(fills("Sheet1", &read, &saved), expected, "{case}");
    }
    // The values of the targets stay.
    let mut workbook = with_templates();
    let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
    sheet.set_value("A5", Value::Number(7.0)).unwrap();
    sheet.copy_style("Sheet2!A1:B1", "A5:B5").unwrap();
    assert_eq!(
        workbook.sheet("Sheet1").unwrap().cell("A5").unwrap().value,
        Value::Number(7.0)
    );
}

#[test]
fn a_source_cell_the_sheet_does_not_write_tiles_with_its_row_or_column_style() {
    // Sheet2 styles the column C (bold) and the row 7 (the named style Note),
    // and writes none of the source cells below.
    let (bold, note) = (
        |s: &ResolvedStyle| s.font.bold,
        |s: &ResolvedStyle| s.style_name.as_deref() == Some("Note"),
    );
    let cases = vec![
        (
            "a column",
            "Sheet2!C1:D1",
            "A10:D10",
            vec!["A10", "B10", "C10", "D10"],
            vec![true, false, true, false],
        ),
        (
            "a row",
            "Sheet2!B7:B8",
            "A12:A15",
            vec!["A12", "A13", "A14", "A15"],
            vec![true, false, true, false],
        ),
    ];
    for (case, from, to, read, expected) in cases {
        let mut workbook = with_templates();
        workbook
            .sheet_mut("Sheet1")
            .unwrap()
            .copy_style(from, to)
            .unwrap();
        let saved = Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap();
        let said: Vec<bool> = read
            .iter()
            .map(|cell| {
                let style = style_at(&saved, "Sheet1", cell);
                if case == "a row" {
                    note(&style)
                } else {
                    bold(&style)
                }
            })
            .collect();
        assert_eq!(said, expected, "{case}");
    }
}
