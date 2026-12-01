//! The JSON record of a style: the full one and the compact one, which is
//! flat, under the keywords of `set_style`, and says only what differs from
//! the default.

use oxoffice_xlsx::style_json;
use oxoffice_xlsx::{StylePatch, Workbook};
use serde_json::{Value, json};

use crate::support::{package_parts, patch, zip_of};

fn some(value: &str) -> Option<String> {
    Some(value.to_owned())
}

/// The style a cell has after `patch`, as the compact record says it.
fn compact_after(patch: StylePatch) -> Value {
    let mut workbook = Workbook::new();
    workbook
        .sheet_mut("Sheet1")
        .unwrap()
        .set_style("A1", &patch)
        .unwrap();
    let saved = Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap();
    let style = saved.sheet("Sheet1").unwrap().cell("A1").unwrap().style;
    style_json::style(&style, true)
}

#[test]
fn a_compact_style_says_only_the_parts_that_differ_from_the_default() {
    let base = json!({"font_name": "Calibri", "font_size": 11.0});
    let with = |parts: Value| {
        let mut record = base.clone();
        record
            .as_object_mut()
            .unwrap()
            .extend(parts.as_object().unwrap().clone());
        record
    };
    let cases: Vec<(&str, StylePatch, Value)> = vec![
        ("a cell that says nothing", patch(|_| {}), base.clone()),
        (
            "font parts, the default text colour left out",
            patch(|p| {
                p.bold = Some(true);
                p.italic = Some(true);
                p.underline = Some(true);
                p.strike = Some(true);
                p.font_vertical_align = some("superscript");
                p.font_color = some("c00000");
                p.font_size = Some(9.5);
            }),
            json!({"font_name": "Calibri", "font_size": 9.5, "bold": true, "italic": true,
                "underline": true, "strike": true, "font_vertical_align": "superscript",
                "font_color": "C00000"}),
        ),
        (
            "a solid fill, a number format, alignment parts",
            patch(|p| {
                p.fill = some("FFE699");
                p.number_format = some("0.00");
                p.horizontal = some("center");
                p.vertical = some("top");
                p.indent = Some(2);
                p.wrap_text = Some(true);
                p.text_rotation = Some(45);
                p.reading_order = Some(2);
            }),
            with(
                json!({"fill": "FFE699", "number_format": "0.00", "horizontal": "center",
                "vertical": "top", "indent": 2, "wrap_text": true, "text_rotation": 45,
                "reading_order": 2}),
            ),
        ),
        (
            "four alike sides are one border",
            patch(|p| {
                p.border = some("thin");
                p.border_color = some("808080");
            }),
            with(json!({"border": "thin", "border_color": "808080"})),
        ),
        (
            "sides that differ, and a diagonal",
            patch(|p| {
                p.border = some("thin");
                p.border_bottom = some("double");
                p.border_bottom_color = some("FF0000");
                p.border_diagonal = some("hair");
                p.border_diagonal_up = Some(true);
            }),
            with(
                json!({"border_left": "thin", "border_right": "thin", "border_top": "thin",
                "border_bottom": "double", "border_bottom_color": "FF0000",
                "border_diagonal": "hair", "border_diagonal_up": true}),
            ),
        ),
        (
            "protection, only when it is not the default",
            patch(|p| {
                p.locked = Some(false);
                p.hidden = Some(true);
            }),
            with(json!({"locked": false, "hidden": true})),
        ),
    ];
    for (case, patch, expected) in cases {
        assert_eq!(compact_after(patch), expected, "{case}");
    }
}

#[test]
fn the_full_record_keeps_every_part_nested() {
    let mut workbook = Workbook::new();
    workbook
        .sheet_mut("Sheet1")
        .unwrap()
        .set_style(
            "A1",
            &patch(|p| {
                p.bold = Some(true);
                p.fill = some("FFE699");
                p.border_bottom = some("thin");
            }),
        )
        .unwrap();
    let style = workbook.sheet("Sheet1").unwrap().cell("A1").unwrap().style;
    let record = style_json::style(&style, false);
    assert_eq!(record["font"]["bold"], json!(true));
    assert_eq!(record["fill"]["foreground"]["rgb"], json!("FFE699"));
    assert_eq!(record["border"]["bottom"]["style"], json!("thin"));
    assert_eq!(record["alignment"]["horizontal"], json!("general"));
    assert_eq!(record["style_name"], json!("Normal"));
}

#[test]
fn the_default_cell_style_is_left_out_whatever_its_name_is() {
    let bytes = Workbook::new().to_bytes().unwrap();
    let mut parts = package_parts(&bytes);
    let styles = String::from_utf8(parts["xl/styles.xml"].clone()).unwrap();
    assert!(styles.contains(r#"name="Normal""#));
    parts.insert(
        "xl/styles.xml".to_owned(),
        styles
            .replace(r#"name="Normal""#, r#"name="Standard""#)
            .into_bytes(),
    );
    let entries: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    let workbook = Workbook::from_bytes(&zip_of(&entries)).unwrap();
    let style = workbook.sheet("Sheet1").unwrap().cell("A1").unwrap().style;
    // The full record names it, the compact one does not.
    assert_eq!(
        style_json::style(&style, false)["style_name"],
        json!("Standard")
    );
    assert!(style_json::style(&style, true).get("style_name").is_none());
}
