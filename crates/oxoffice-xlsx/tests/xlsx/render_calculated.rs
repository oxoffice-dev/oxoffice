//! A render draws what Excel shows: a workbook whose values are not known
//! current is calculated first (on a copy), and the conditional format rules
//! a formula decides are drawn. See `specs/2026-11-29-xlsx-render-values.md`.

use oxoffice_layout::{LayoutResult, PositionedElement};
use oxoffice_xlsx::{
    Calculation, FormulaOptions, Operator, RenderOptions, Rule, SaveOptions, StylePatch, Value,
    Workbook,
};

use crate::support::{package_parts, zip_of};

fn options() -> RenderOptions {
    RenderOptions::default().with_bundled_fonts_only(true)
}

/// The words of the first page, in drawing order.
fn words(layout: &LayoutResult) -> Vec<String> {
    layout.pages[0]
        .elements
        .iter()
        .filter_map(|element| match element {
            PositionedElement::Text(run) => Some(run.text.clone()),
            _ => None,
        })
        .collect()
}

/// The rows (from 1) of the first page filled with `rgb`, one cell wide.
fn filled_rows(layout: &LayoutResult, rgb: &str) -> Vec<u32> {
    let channel = |value: f64| (value * 255.0).round() as u8;
    let mut rows = Vec::new();
    for element in &layout.pages[0].elements {
        if let PositionedElement::FilledRect { rect, color } = element
            && format!(
                "{:02X}{:02X}{:02X}",
                channel(color.r),
                channel(color.g),
                channel(color.b)
            ) == rgb
        {
            // The top margin is 54 pt and a default row 15 pt high; the cells
            // of a column that are filled in a row make one rectangle.
            let first = ((rect.y - 54.0) / 15.0).round() as u32 + 1;
            rows.extend(first..first + (rect.height / 15.0).round() as u32);
        }
    }
    rows.sort_unstable();
    rows
}

fn notes(layout: &LayoutResult) -> Vec<&str> {
    layout
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.message.as_str())
        .collect()
}

/// The package `bytes` with `edit` applied to the text of each part, opened.
fn reopened(bytes: &[u8], edit: impl Fn(&str, String) -> String) -> Workbook {
    let edited: Vec<(String, Vec<u8>)> = package_parts(bytes)
        .into_iter()
        .map(|(name, data)| {
            let text = edit(&name, String::from_utf8_lossy(&data).into_owned());
            (name, text.into_bytes())
        })
        .collect();
    let entries: Vec<(&str, &[u8])> = edited
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    Workbook::from_bytes(&zip_of(&entries)).unwrap()
}

/// `A1` 21 and `B1` the formula `formula`, saved with what the producer
/// leaves of its calculation: `edit` changes the parts of the package.
fn saved_with(formula: &str, edit: impl Fn(&str, String) -> String, drop_values: bool) -> Workbook {
    let mut workbook = Workbook::new();
    {
        let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
        sheet.set_value("A1", 21.0).unwrap();
        sheet
            .set_formula("B1", formula, FormulaOptions::default())
            .unwrap();
    }
    let bytes = workbook
        .to_bytes_with_options(SaveOptions {
            drop_cached_values: drop_values,
            ..SaveOptions::default()
        })
        .unwrap();
    reopened(&bytes, edit)
}

/// A file of another producer: oxoffice's mark that the values are fresh is
/// not there.
fn unmarked(name: &str, text: String) -> String {
    match (name, text.find("<extLst>")) {
        ("xl/workbook.xml", Some(start)) => {
            let end = text.find("</extLst>").unwrap() + "</extLst>".len();
            format!("{}{}", &text[..start], &text[end..])
        }
        _ => text,
    }
}

/// A file that does not ask Excel to calculate it on open.
fn without_the_request(name: &str, text: String) -> String {
    match name {
        "xl/workbook.xml" => unmarked(name, text).replace(" fullCalcOnLoad=\"1\"", ""),
        _ => text,
    }
}

#[test]
fn a_workbook_whose_values_are_not_known_current_is_drawn_calculated_and_left_as_it_was() {
    let stale = |name: &str, text: String| match name {
        "xl/worksheets/sheet1.xml" => text.replace("<v>42</v>", "<v>1</v>"),
        _ => unmarked(name, text),
    };
    let volatile = |name: &str, text: String| match name {
        "xl/worksheets/sheet1.xml" => text.replace("<f>", "<f ca=\"1\">"),
        _ => unmarked(name, text),
    };
    let stale_unasked = |name: &str, text: String| without_the_request(name, stale(name, text));
    let cached_unasked =
        |name: &str, text: String| without_the_request(name, text.replace("<v>42</v>", "<v>7</v>"));
    // (what the file says, the workbook, the number drawn in B1)
    let cases: Vec<(&str, Workbook, &str)> = vec![
        (
            "asks on open, no cached value",
            saved_with("A1*2", unmarked, true),
            "42",
        ),
        (
            "asks on open, a stale value",
            saved_with("A1*2", stale, false),
            "42",
        ),
        (
            "asks on open, no cached value, and a volatile formula (calculated too)",
            saved_with("A1*2", volatile, true),
            "42",
        ),
        (
            "does not ask, no cached value",
            saved_with("A1*2", without_the_request, true),
            "42",
        ),
        (
            "does not ask, a stale value is still the value the file holds",
            saved_with("A1*2", cached_unasked, false),
            "7",
        ),
        (
            "does not ask, a stale value is still the value the file holds (1)",
            saved_with("A1*2", stale_unasked, false),
            "1",
        ),
    ];
    for (label, workbook, drawn) in cases {
        let layout = workbook.render_layout(&[], &options()).unwrap();
        assert_eq!(words(&layout), ["21", drawn], "{label}");
        assert!(
            notes(&layout)
                .iter()
                .all(|n| !n.contains("producer cached")),
            "{label}"
        );
        // The caller's workbook is not calculated by the render.
        assert_eq!(
            workbook.sheet("Sheet1").unwrap().cell("B1").unwrap().value == Value::Empty,
            label.contains("no cached value"),
            "{label}"
        );
    }
}

#[test]
fn an_edit_elsewhere_does_not_turn_the_calculation_of_the_render_off() {
    // (what the file says, what the render draws)
    let cases: [(&str, Workbook); 2] = [
        (
            "no cached value, the file does not ask",
            saved_with("A1*2", without_the_request, true),
        ),
        (
            "no cached value, the file asks (openpyxl)",
            saved_with("A1*2", unmarked, true),
        ),
    ];
    for (label, mut workbook) in cases {
        workbook
            .sheet_mut("Sheet1")
            .unwrap()
            .set_value("C1", 5.0)
            .unwrap();
        let layout = workbook.render_layout(&[], &options()).unwrap();
        assert_eq!(words(&layout), ["21", "42", "5"], "{label}");
        assert!(
            notes(&layout)
                .iter()
                .all(|n| !n.contains("producer cached")),
            "{label}: {:?}",
            notes(&layout)
        );
    }
}

#[test]
fn only_a_formula_that_cannot_be_calculated_is_drawn_with_its_cached_value_and_counted() {
    let mut workbook = Workbook::new();
    {
        let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
        sheet.set_value("A1", 21.0).unwrap();
        sheet
            .set_formula("B1", "MYFUNCTION(A1)", FormulaOptions::default())
            .unwrap();
        sheet
            .set_formula("B2", "A1*2", FormulaOptions::default())
            .unwrap();
    }
    let bytes = workbook
        .to_bytes_with_options(SaveOptions {
            drop_cached_values: true,
            ..SaveOptions::default()
        })
        .unwrap();
    let layout = Workbook::from_bytes(&bytes)
        .unwrap()
        .render_layout(&[], &options())
        .unwrap();
    assert_eq!(words(&layout), ["21", "42"]);
    assert_eq!(
        notes(&layout)
            .iter()
            .filter(|n| n.contains("producer cached"))
            .count(),
        1
    );
}

#[test]
fn a_manual_workbook_is_drawn_with_the_values_it_holds() {
    let mut workbook = Workbook::new();
    workbook.set_calculation(Calculation::Manual).unwrap();
    {
        let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
        sheet.set_value("A1", 21.0).unwrap();
        sheet
            .set_formula("B1", "A1*2", FormulaOptions::default())
            .unwrap();
    }
    let layout = workbook.render_layout(&[], &options()).unwrap();
    assert_eq!(words(&layout), ["21"]);
}

/// A sheet of four rows: states in A, numbers in B, limits in D.
fn tracker() -> Workbook {
    let mut workbook = Workbook::new();
    {
        let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
        for (row, (state, number)) in [("Done", 5.0), ("Open", 20.0), ("Done", 30.0), ("Open", 1.0)]
            .into_iter()
            .enumerate()
        {
            sheet.set_value(&format!("A{}", row + 1), state).unwrap();
            sheet.set_value(&format!("B{}", row + 1), number).unwrap();
        }
        sheet.set_value("D1", 10.0).unwrap();
        sheet.set_value("D2", 25.0).unwrap();
    }
    workbook
}

fn green() -> StylePatch {
    StylePatch {
        fill: Some("00B050".to_owned()),
        ..StylePatch::default()
    }
}

fn expression(formula: &str) -> Rule {
    Rule::Expression {
        formula: formula.to_owned(),
    }
}

fn cell_is(operator: Operator, first: &str, second: Option<&str>) -> Rule {
    Rule::CellIs {
        operator,
        value1: first.to_owned(),
        value2: second.map(str::to_owned),
    }
}

#[test]
fn a_rule_a_formula_decides_marks_the_cells_the_formula_is_true_for() {
    // (what the rule is, the rule, its range, the rows drawn green)
    let cases = [
        // Relative references move with the cell, from the range's top-left.
        (
            "expression on the same row",
            expression("$A1=\"Done\""),
            "A1:A4",
            vec![1, 3],
        ),
        (
            "expression on another column",
            expression("$B2>10"),
            "A2:A4",
            vec![2, 3],
        ),
        (
            "expression with a function",
            expression("AND($A1=\"Open\",$B1<10)"),
            "A1:A4",
            vec![4],
        ),
        (
            "expression false everywhere",
            expression("$B1>100"),
            "A1:A4",
            vec![],
        ),
        // A number marks the cell when it is not 0: the zebra rows of a table.
        (
            "expression that gives a number, not TRUE",
            expression("MOD(ROW(),2)"),
            "A1:A4",
            vec![1, 3],
        ),
        // A range of two areas reads from the top-left cell of both together,
        // whatever their order (Excel for Mac 16.115).
        (
            "expression over two areas",
            expression("$B1>10"),
            "A1:A2 C3:C4",
            vec![2, 3],
        ),
        (
            "expression over two areas, the first one lower",
            expression("$B1>10"),
            "A3:A4 C1:C2",
            vec![2, 3],
        ),
        (
            "cellIs against a cell",
            cell_is(Operator::GreaterThan, "$D$1", None),
            "B1:B4",
            vec![2, 3],
        ),
        (
            "cellIs against a cell, as a number",
            cell_is(Operator::Equal, "$D$1/2", None),
            "B1:B4",
            vec![1],
        ),
        (
            "cellIs between cells",
            cell_is(Operator::Between, "$D$1", Some("$D$2")),
            "B1:B4",
            vec![2],
        ),
        (
            "cellIs outside cells",
            cell_is(Operator::NotBetween, "$D$1", Some("$D$2")),
            "B1:B4",
            vec![1, 3, 4],
        ),
        (
            "cellIs against a relative cell",
            cell_is(Operator::GreaterThan, "B1", None),
            "B2:B4",
            vec![2, 3],
        ),
    ];
    for (label, rule, range, rows) in cases {
        let mut workbook = tracker();
        workbook
            .sheet_mut("Sheet1")
            .unwrap()
            .add_conditional_format(range, rule, green())
            .unwrap();
        let layout = workbook.render_layout(&[], &options()).unwrap();
        assert_eq!(filled_rows(&layout, "00B050"), rows, "{label}");
        assert!(
            notes(&layout).iter().all(|n| !n.contains("not applied")),
            "{label}"
        );
    }
}

#[test]
fn a_rule_that_cannot_be_calculated_is_left_out_with_the_reason() {
    let mut workbook = tracker();
    workbook
        .sheet_mut("Sheet1")
        .unwrap()
        .add_conditional_format("A1:A4", expression("MYFUNCTION($A1)"), green())
        .unwrap();
    let layout = workbook.render_layout(&[], &options()).unwrap();
    assert!(filled_rows(&layout, "00B050").is_empty());
    assert!(
        notes(&layout)
            .iter()
            .any(|note| note.contains("A1:A4 (expression: ")
                && note.contains("MYFUNCTION is not computed yet")
                && note.ends_with("is not applied")),
        "{:?}",
        notes(&layout)
    );
}

#[test]
fn a_rule_that_asks_for_a_formula_marks_the_typed_cells_only() {
    let mut workbook = Workbook::new();
    {
        let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
        sheet.set_value("A1", 21.0).unwrap();
        sheet
            .set_formula("A2", "A1*2", FormulaOptions::default())
            .unwrap();
        sheet
            .add_conditional_format("A1:A2", expression("NOT(ISFORMULA(A1))"), green())
            .unwrap();
    }
    let layout = workbook.render_layout(&[], &options()).unwrap();
    assert_eq!(filled_rows(&layout, "00B050"), [1]);
    assert!(
        notes(&layout).iter().all(|n| !n.contains("not applied")),
        "{:?}",
        notes(&layout)
    );
}

#[test]
fn a_rule_reads_the_values_the_render_calculated() {
    // B1 and B2 are formulas the file leaves to calculate on open; the rule
    // reads them: the render calculates a copy, then the rule.
    let mut workbook = Workbook::new();
    {
        let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
        sheet.set_value("A1", 21.0).unwrap();
        sheet.set_value("A2", 3.0).unwrap();
        for (cell, formula) in [("B1", "A1*2"), ("B2", "A2*2")] {
            sheet
                .set_formula(cell, formula, FormulaOptions::default())
                .unwrap();
        }
        sheet
            .add_conditional_format("B1:B2", expression("B1>40"), green())
            .unwrap();
    }
    let bytes = workbook
        .to_bytes_with_options(SaveOptions {
            drop_cached_values: true,
            ..SaveOptions::default()
        })
        .unwrap();
    let layout = Workbook::from_bytes(&bytes)
        .unwrap()
        .render_layout(&[], &options())
        .unwrap();
    assert_eq!(filled_rows(&layout, "00B050"), [1]);
}

#[test]
fn today_is_the_date_the_render_prints_in_an_expression_and_a_time_period_rule() {
    // 2026-11-28 is day 46354: B1 is 5, so TODAY() - 46349 is 5 on that day.
    // (the rule's type, the date, the rows drawn green)
    let cases = [
        ("expression", "2026-11-28", vec![1]),
        ("expression", "2026-11-29", vec![]),
        ("timePeriod", "2026-11-28", vec![1]),
        ("timePeriod", "2026-11-29", vec![]),
    ];
    for (kind, date, rows) in cases {
        let mut workbook = tracker();
        workbook
            .sheet_mut("Sheet1")
            .unwrap()
            .add_conditional_format("B1:B4", expression("$B1=TODAY()-46349"), green())
            .unwrap();
        // Excel writes a time period rule with the formula of its period.
        let workbook = reopened(&workbook.to_bytes().unwrap(), |name, text| match name {
            "xl/worksheets/sheet1.xml" if kind == "timePeriod" => text.replace(
                "type=\"expression\"",
                "type=\"timePeriod\" timePeriod=\"today\"",
            ),
            _ => text,
        });
        let layout = workbook
            .render_layout(&[], &options().with_date(date))
            .unwrap();
        assert_eq!(filled_rows(&layout, "00B050"), rows, "{kind} on {date}");
    }
}

#[test]
fn the_values_of_a_scale_a_bar_and_an_icon_set_may_be_formulas() {
    let sheet = |kind: &str, low: &str, high: &str| {
        let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
        let rule = match kind {
            "colorScale" => format!(
                r#"<colorScale><cfvo type="formula" val="{low}"/><cfvo type="formula" val="{high}"/><color rgb="FFFF0000"/><color rgb="FF00FF00"/></colorScale>"#
            ),
            "dataBar" => format!(
                r#"<dataBar><cfvo type="formula" val="{low}"/><cfvo type="formula" val="{high}"/><color rgb="FF638EC6"/></dataBar>"#
            ),
            _ => format!(
                r#"<iconSet iconSet="3Arrows"><cfvo type="percent" val="0"/><cfvo type="formula" val="{low}"/><cfvo type="formula" val="{high}"/></iconSet>"#
            ),
        };
        format!(
            r#"<worksheet xmlns="{main}"><sheetData><row r="1"><c r="A1"><v>5</v></c><c r="D1"><v>5</v></c></row><row r="2"><c r="A2"><v>10</v></c><c r="D2"><v>15</v></c></row><row r="3"><c r="A3"><v>15</v></c></row></sheetData><conditionalFormatting sqref="A1:A3"><cfRule type="{kind}" priority="1">{rule}</cfRule></conditionalFormatting></worksheet>"#
        )
    };
    for kind in ["colorScale", "dataBar", "iconSet"] {
        let drawn = |low: &str| {
            crate::support::workbook_with_sheet(&sheet(kind, low, "$D$2"))
                .render_layout(&[], &options())
                .unwrap()
        };
        // The values are the numbers the formulas give: drawn, nothing said.
        let worked = drawn("$D$1");
        assert!(
            notes(&worked).iter().all(|n| !n.contains("not applied")),
            "{kind}: {:?}",
            notes(&worked)
        );
        // A formula that cannot be calculated leaves the rule out, with the
        // reason, and draws nothing of it.
        let failed = drawn("MYFUNCTION($D$1)");
        assert!(
            notes(&failed)
                .iter()
                .any(|n| n.contains(&format!("({kind}: "))
                    && n.contains("MYFUNCTION is not computed yet")
                    && n.ends_with("is not applied")),
            "{kind}: {:?}",
            notes(&failed)
        );
        assert!(
            worked.pages[0].elements.len() > failed.pages[0].elements.len(),
            "{kind}"
        );
        if kind == "colorScale" {
            // The lowest value is the first colour, the highest the second.
            assert_eq!(filled_rows(&worked, "FF0000"), [1]);
            assert_eq!(filled_rows(&worked, "00FF00"), [3]);
        }
    }
}

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const X14: &str = r#"xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main""#;

/// The `extLst` of a sheet with the x14 conditional formats `formats`.
fn x14_list(formats: &str) -> String {
    format!(
        r#"<extLst><ext uri="{{78C0D931-6437-407d-A8EE-F0AAD7539E65}}" {X14}><x14:conditionalFormattings>{formats}</x14:conditionalFormattings></ext></extLst>"#
    )
}

/// An x14 conditional format over `range` with one rule: its attributes and
/// what is inside it (`xm:f`, `x14:dxf`, a bar or an icon set).
fn x14_format(attributes: &str, body: &str, range: &str) -> String {
    format!(
        r#"<x14:conditionalFormatting><x14:cfRule {attributes}>{body}</x14:cfRule><xm:sqref>{range}</xm:sqref></x14:conditionalFormatting>"#
    )
}

/// A format written in place: a fill, or bold.
fn x14_dxf(fill: Option<&str>, bold: bool) -> String {
    let font = if bold { "<font><b/></font>" } else { "" };
    let fill = fill.map_or(String::new(), |rgb| {
        format!(r#"<fill><patternFill><bgColor rgb="FF{rgb}"/></patternFill></fill>"#)
    });
    format!("<x14:dxf>{font}{fill}</x14:dxf>")
}

/// Two sheets: `Sheet1` with numbers in A (3, 6, 9, 4) and fruits in B, and
/// `Sheet2` with numbers in A (5, 1, 9, 2) and a word in B1; the extension
/// list `extensions` goes in `Sheet1`.
fn two_sheets(extensions: &str) -> Workbook {
    let rows = |cells: &[(&str, &str)]| {
        let mut xml = String::new();
        for row in 0..4 {
            xml += &format!(r#"<row r="{}">"#, row + 1);
            for (column, values) in cells
                .iter()
                .map(|(c, v)| (*c, v.split(' ').collect::<Vec<_>>()))
            {
                let Some(value) = values.get(row) else {
                    continue;
                };
                let at = format!("{column}{}", row + 1);
                xml += &if value.parse::<f64>().is_ok() {
                    format!(r#"<c r="{at}"><v>{value}</v></c>"#)
                } else {
                    format!(r#"<c r="{at}" t="inlineStr"><is><t>{value}</t></is></c>"#)
                };
            }
            xml += "</row>";
        }
        xml
    };
    let first = format!(
        r#"<worksheet xmlns="{MAIN}"><sheetData>{}</sheetData>{extensions}</worksheet>"#,
        rows(&[("A", "3 6 9 4"), ("B", "apple pear grape fig")])
    );
    let second = format!(
        r#"<worksheet xmlns="{MAIN}"><sheetData>{}</sheetData></worksheet>"#,
        rows(&[("A", "5 1 9 2"), ("B", "ap")])
    );
    crate::support::workbook_with_sheets(&[&first, &second], false)
}

/// What the first page of `two_sheets(extensions)` draws.
fn drawn(extensions: &str) -> Vec<PositionedElement> {
    two_sheets(extensions)
        .render_layout(&[], &options())
        .unwrap()
        .pages[0]
        .elements
        .clone()
}

/// The thresholds of an icon set: `(type, value)`.
type Thresholds<'a> = [(&'a str, &'a str); 3];
const PERCENTS: Thresholds = [("percent", "0"), ("percent", "33"), ("percent", "67")];
const PAIR_ID: &str = "{00000000-0000-0000-0000-000000000002}";

/// The `x14:iconSet` of the set `name`, with `icons` (`x14:cfIcon`) after its thresholds.
fn x14_icon_set(name: &str, attributes: &str, thresholds: &Thresholds, icons: &str) -> String {
    let values: String = thresholds
        .iter()
        .map(|(kind, formula)| {
            format!(r#"<x14:cfvo type="{kind}"><xm:f>{formula}</xm:f></x14:cfvo>"#)
        })
        .collect();
    format!(r#"<x14:iconSet iconSet="{name}"{attributes}>{values}{icons}</x14:iconSet>"#)
}

/// An icon set over `A1:A4` that only the x14 extension holds.
fn x14_only_icons(name: &str, thresholds: &Thresholds) -> String {
    x14_list(&x14_format(
        &format!(r#"type="iconSet" priority="1" id="{PAIR_ID}""#),
        &x14_icon_set(name, "", thresholds, ""),
        "A1:A4",
    ))
}

/// An icon set of a main rule over `A1:A4`; `pair` is what points it at its x14 rule.
fn main_icons(name: &str, thresholds: &Thresholds, pair: &str) -> String {
    let values: String = thresholds
        .iter()
        .map(|(kind, value)| format!(r#"<cfvo type="{kind}" val="{value}"/>"#))
        .collect();
    format!(
        r#"<conditionalFormatting sqref="A1:A4"><cfRule type="iconSet" priority="1"><iconSet iconSet="{name}">{values}</iconSet>{pair}</cfRule></conditionalFormatting>"#
    )
}

/// The `extLst` of a main rule that points at the x14 rule `PAIR_ID`.
fn pointer() -> String {
    format!(
        r#"<extLst><ext uri="{{B025F937-C7B1-47D3-B67F-A62EFF666E3E}}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:id>{PAIR_ID}</x14:id></ext></extLst>"#
    )
}

#[test]
fn a_rule_only_the_x14_extension_holds_is_drawn_as_a_main_rule_is() {
    let fill = x14_dxf(Some("00B050"), false);
    let rule = |kind: &str, formulas: &[&str]| {
        let body: String = formulas
            .iter()
            .map(|formula| format!("<xm:f>{formula}</xm:f>"))
            .collect();
        (
            format!(r#"type="{kind}" priority="1" id="{{00000000-0000-0000-0000-000000000001}}""#),
            body,
        )
    };
    // (what the rule is, its attributes, what is in it, its range, what the render shows)
    let (expression, expression_body) = rule("expression", &["Sheet2!$A1&gt;2"]);
    let (cell_is, cell_is_body) = rule("cellIs", &["Sheet2!$A$1"]);
    let (text, text_body) = rule(
        "containsText",
        &["NOT(ISERROR(SEARCH(Sheet2!$B$1,B1)))", "Sheet2!$B$1"],
    );
    // (the label, the attributes of the rule, what is in it, its range, the rows
    // drawn green or the note said)
    type Case<'a> = (&'a str, String, String, &'a str, Result<Vec<u32>, &'a str>);
    let cases: Vec<Case> = vec![
        (
            "expression over another sheet",
            expression,
            format!("{expression_body}{fill}"),
            "A1:A4",
            Ok(vec![1, 3]),
        ),
        (
            "cellIs against a cell of another sheet",
            format!(r#"{cell_is} operator="greaterThan""#),
            format!("{cell_is_body}{fill}"),
            "A1:A4",
            Ok(vec![2, 3]),
        ),
        (
            "text the other sheet holds",
            format!(r#"{text} operator="containsText""#),
            format!("{text_body}{fill}"),
            "B1:B4",
            Ok(vec![1, 3]),
        ),
        (
            "a bar has its fill colour in the main rule",
            r#"type="dataBar" priority="1" id="{00000000-0000-0000-0000-000000000001}""#.to_owned(),
            r#"<x14:dataBar><x14:cfvo type="autoMin"/><x14:cfvo type="autoMax"/></x14:dataBar>"#
                .to_owned(),
            "A1:A4",
            Err("it is only in the x14 extension, which holds no fill colour"),
        ),
        (
            "icons chosen one by one",
            r#"type="iconSet" priority="1" id="{00000000-0000-0000-0000-000000000001}""#.to_owned(),
            x14_icon_set("3Triangles", r#" custom="1""#, &PERCENTS, ""),
            "A1:A4",
            Err("its icons are chosen one by one"),
        ),
    ];
    for (label, attributes, body, range, expected) in cases {
        let extensions = x14_list(&x14_format(&attributes, &body, range));
        let layout = two_sheets(&extensions)
            .render_layout(&[], &options())
            .unwrap();
        match expected {
            Ok(rows) => {
                assert_eq!(filled_rows(&layout, "00B050"), rows, "{label}");
                assert!(
                    notes(&layout).iter().all(|n| !n.contains("not applied")),
                    "{label}: {:?}",
                    notes(&layout)
                );
            }
            Err(why) => {
                assert!(filled_rows(&layout, "00B050").is_empty(), "{label}");
                assert!(
                    notes(&layout)
                        .iter()
                        .any(|n| n.contains(why) && n.ends_with("is not applied")),
                    "{label}: {:?}",
                    notes(&layout)
                );
            }
        }
    }
}

#[test]
fn main_and_x14_rules_are_ordered_together_by_priority_and_stop_if_true_ends_both() {
    /// What the rules are: the main one over the rows with a number over 10
    /// (2 and 3), the x14 one over the rows marked Done (1 and 3).
    struct Case {
        label: &'static str,
        /// The main rule fills green, or only makes the text bold.
        main_fills: bool,
        main: (u32, bool),
        /// The x14 rule fills red, or only makes the text bold.
        x14_fills: bool,
        x14: (u32, bool),
        /// The rows left green, the rows left red.
        green: Vec<u32>,
        red: Vec<u32>,
    }
    let case = |label, main_fills, main, x14_fills, x14, green: &[u32], red: &[u32]| Case {
        label,
        main_fills,
        main,
        x14_fills,
        x14,
        green: green.to_vec(),
        red: red.to_vec(),
    };
    let cases = [
        case(
            "the x14 rule is first",
            true,
            (2, false),
            true,
            (1, false),
            &[2],
            &[1, 3],
        ),
        case(
            "the main rule is first",
            true,
            (1, false),
            true,
            (2, false),
            &[2, 3],
            &[1],
        ),
        // The same number: the main rule goes first.
        case(
            "a priority both have",
            true,
            (1, false),
            true,
            (1, false),
            &[2, 3],
            &[1],
        ),
        // Bold sets no fill: only a stop keeps the main rule's green from row 3.
        case(
            "an x14 rule that does not stop",
            true,
            (2, false),
            false,
            (1, false),
            &[2, 3],
            &[],
        ),
        case(
            "an x14 rule that stops",
            true,
            (2, false),
            false,
            (1, true),
            &[2],
            &[],
        ),
        // The same the other way: the main rule's stop keeps the x14 red from row 3.
        case(
            "a main rule that does not stop",
            false,
            (1, false),
            true,
            (2, false),
            &[],
            &[1, 3],
        ),
        case(
            "a main rule that stops",
            false,
            (1, true),
            true,
            (2, false),
            &[],
            &[1],
        ),
    ];
    for case in cases {
        let mut workbook = tracker();
        let patch = if case.main_fills {
            green()
        } else {
            StylePatch {
                bold: Some(true),
                ..StylePatch::default()
            }
        };
        workbook
            .sheet_mut("Sheet1")
            .unwrap()
            .add_conditional_format("A1:A4", expression("$B1>10"), patch)
            .unwrap();
        let bytes = workbook.to_bytes().unwrap();
        let stop = |stops: bool| if stops { r#" stopIfTrue="1""# } else { "" };
        let format = x14_dxf(case.x14_fills.then_some("FF0000"), !case.x14_fills);
        let extensions = x14_list(&x14_format(
            &format!(
                r#"type="expression" priority="{}"{} id="{{00000000-0000-0000-0000-000000000001}}""#,
                case.x14.0,
                stop(case.x14.1)
            ),
            &format!(r#"<xm:f>$A1="Done"</xm:f>{format}"#),
            "A1:A4",
        ));
        let layout = reopened(&bytes, |name, text| {
            if name == "xl/worksheets/sheet1.xml" {
                text.replace(
                    r#"priority="1""#,
                    &format!(r#"priority="{}"{}"#, case.main.0, stop(case.main.1)),
                )
                .replace("</worksheet>", &format!("{extensions}</worksheet>"))
            } else {
                text
            }
        })
        .render_layout(&[], &options())
        .unwrap();
        assert_eq!(filled_rows(&layout, "00B050"), case.green, "{}", case.label);
        assert_eq!(filled_rows(&layout, "FF0000"), case.red, "{}", case.label);
    }
}

#[test]
fn the_x14_extension_is_kept_whole_when_a_workbook_with_x14_rules_is_rendered_and_saved() {
    let extensions = x14_list(&x14_format(
        r#"type="expression" priority="1" id="{00000000-0000-0000-0000-000000000001}""#,
        &format!(
            "<xm:f>Sheet2!$A1&gt;2</xm:f>{}",
            x14_dxf(Some("00B050"), false)
        ),
        "A1:A4",
    ));
    let workbook = two_sheets(&extensions);
    workbook.render_layout(&[], &options()).unwrap();
    let saved = package_parts(&workbook.to_bytes().unwrap());
    let sheet = saved
        .iter()
        .find(|(name, _)| *name == "xl/worksheets/sheet1.xml")
        .unwrap();
    assert!(String::from_utf8_lossy(sheet.1).contains(&extensions));
}

#[test]
fn an_icon_set_the_extension_holds_or_completes_is_drawn_as_a_main_one_is() {
    let plain = drawn("");
    let numbers: Thresholds = [("num", "0"), ("num", "100"), ("num", "200")];
    // Sheet2 holds 5, 1, 9, 2 in A: A4 is 2 and A1 is 5.
    let cells: Thresholds = [
        ("percent", "0"),
        ("percent", "Sheet2!$A$4"),
        ("percent", "Sheet2!$A$1"),
    ];
    let literal: Thresholds = [("percent", "0"), ("percent", "2"), ("percent", "5")];
    let zeros: Thresholds = [("percent", "0"), ("percent", "0"), ("percent", "0")];
    let pair = format!(
        "{}{}",
        main_icons("3Arrows", &PERCENTS, &pointer()),
        x14_list(&x14_format(
            &format!(r#"type="iconSet" priority="1" id="{PAIR_ID}""#),
            &x14_icon_set("3Arrows", "", &numbers, ""),
            "A1:A4",
        ))
    );
    // (what the file holds, the main rule that draws the same, a main rule it must not draw)
    let cases = [
        (
            "an icon set only the extension holds",
            x14_only_icons("3Triangles", &PERCENTS),
            main_icons("3Triangles", &PERCENTS, ""),
            None,
        ),
        // The thresholds are the numbers of the cells, not 0.
        (
            "percents that are cells of another sheet, in the extension",
            x14_only_icons("3Triangles", &cells),
            main_icons("3Triangles", &literal, ""),
            Some(main_icons("3Triangles", &zeros, "")),
        ),
        (
            "percents that are cells of another sheet, in a main rule",
            main_icons("3Arrows", &cells, ""),
            main_icons("3Arrows", &literal, ""),
            Some(main_icons("3Arrows", &zeros, "")),
        ),
        // Once, with the thresholds of the pair.
        (
            "a main icon set with its x14 pair",
            pair,
            main_icons("3Arrows", &numbers, ""),
            Some(main_icons("3Arrows", &PERCENTS, "")),
        ),
    ];
    for (label, file, same, other) in cases {
        let icons = drawn(&file);
        assert_ne!(icons, plain, "{label}: icons are drawn");
        assert_eq!(icons, drawn(&same), "{label}: the icons of the main rule");
        if let Some(other) = other {
            assert_ne!(icons, drawn(&other), "{label}: not the other thresholds");
        }
    }
}

#[test]
fn a_main_icon_set_whose_x14_pair_chooses_the_icons_one_by_one_is_said_not_drawn_plain() {
    let flags = r#"<x14:cfIcon iconSet="3Flags" iconId="0"/><x14:cfIcon iconSet="3Flags" iconId="1"/><x14:cfIcon iconSet="3Flags" iconId="2"/>"#;
    let file = format!(
        "{}{}",
        main_icons("3Arrows", &PERCENTS, &pointer()),
        x14_list(&x14_format(
            &format!(r#"type="iconSet" priority="1" id="{PAIR_ID}""#),
            &x14_icon_set("3Arrows", r#" custom="1""#, &PERCENTS, flags),
            "A1:A4",
        ))
    );
    let layout = two_sheets(&file).render_layout(&[], &options()).unwrap();
    assert!(
        notes(&layout).iter().any(|n| n
            .contains("A1:A4 (iconSet: its icons are chosen one by one")
            && n.ends_with("is not applied")),
        "{:?}",
        notes(&layout)
    );
    assert_eq!(layout.pages[0].elements, drawn(""));
}

#[test]
fn a_rule_added_after_a_date_write_still_draws() {
    // A date write reads the formats of the workbook; the rule's own format
    // is added after, and must be read too.
    let mut workbook = tracker();
    {
        let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
        sheet
            .set_value(
                "F1",
                oxoffice_xlsx::CellInput::Date(oxoffice_xlsx::DateValue::DateTime(
                    oxoffice_numfmt::DateTime {
                        year: 2026,
                        month: 1,
                        day: 5,
                        hour: 1,
                        minute: 0,
                        second: 0,
                        millisecond: 0,
                    },
                )),
            )
            .unwrap();
        sheet
            .add_conditional_format("A1:A4", expression("$A1=\"Done\""), green())
            .unwrap();
    }
    let layout = workbook.render_layout(&[], &options()).unwrap();
    assert_eq!(filled_rows(&layout, "00B050"), [1, 3]);
}
