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
    let parts = package_parts(&bytes);
    let edited: Vec<(String, Vec<u8>)> = parts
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

#[test]
fn a_workbook_whose_values_are_not_known_current_is_drawn_calculated_and_left_as_it_was() {
    // A file of another producer: oxoffice's mark that the values are fresh is
    // not there.
    let unmarked = |name: &str, text: String| match (name, text.find("<extLst>")) {
        ("xl/workbook.xml", Some(start)) => {
            let end = text.find("</extLst>").unwrap() + "</extLst>".len();
            format!("{}{}", &text[..start], &text[end..])
        }
        _ => text,
    };
    let without_the_request = |name: &str, text: String| match name {
        "xl/workbook.xml" => unmarked(name, text).replace(" fullCalcOnLoad=\"1\"", ""),
        _ => text,
    };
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
fn the_render_reads_no_clock_today_is_the_date_it_prints() {
    // 2026-11-28 is day 46354: B1 is 5, so TODAY() - 46349 is 5 on that day.
    for (date, rows) in [("2026-11-28", vec![1]), ("2026-11-29", vec![])] {
        let mut workbook = tracker();
        workbook
            .sheet_mut("Sheet1")
            .unwrap()
            .add_conditional_format("B1:B4", expression("$B1=TODAY()-46349"), green())
            .unwrap();
        let layout = workbook
            .render_layout(&[], &options().with_date(date))
            .unwrap();
        assert_eq!(filled_rows(&layout, "00B050"), rows, "{date}");
    }
}

#[test]
fn a_colour_scale_whose_values_are_formulas_is_drawn_between_what_they_calculate() {
    let scale = |low: &str, high: &str| {
        let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
        format!(
            r#"<worksheet xmlns="{main}"><sheetData><row r="1"><c r="A1"><v>5</v></c><c r="D1"><v>5</v></c></row><row r="2"><c r="A2"><v>10</v></c><c r="D2"><v>15</v></c></row><row r="3"><c r="A3"><v>15</v></c></row></sheetData><conditionalFormatting sqref="A1:A3"><cfRule type="colorScale" priority="1"><colorScale><cfvo type="formula" val="{low}"/><cfvo type="formula" val="{high}"/><color rgb="FFFF0000"/><color rgb="FF00FF00"/></colorScale></cfRule></conditionalFormatting></worksheet>"#
        )
    };
    // (the two values, the rows at the low colour, at the high colour, a note)
    let cases = [
        ("$D$1", "$D$2", vec![1], vec![3], None),
        (
            "MYFUNCTION($D$1)",
            "$D$2",
            vec![],
            vec![],
            Some("colorScale: "),
        ),
    ];
    for (low, high, red, lime, note) in cases {
        let layout = crate::support::workbook_with_sheet(&scale(low, high))
            .render_layout(&[], &options())
            .unwrap();
        assert_eq!(filled_rows(&layout, "FF0000"), red, "{low}");
        assert_eq!(filled_rows(&layout, "00FF00"), lime, "{low}");
        let said = notes(&layout)
            .iter()
            .find(|n| n.contains("is not applied"))
            .copied();
        match (said, note) {
            (None, None) => {}
            (Some(said), Some(note)) => assert!(said.contains(note), "{low}: {said}"),
            (said, note) => panic!("{low}: the note is {said:?}, expected {note:?}"),
        }
    }
}
