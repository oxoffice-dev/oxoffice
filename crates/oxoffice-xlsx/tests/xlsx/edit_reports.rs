//! What an edit does that a caller may not have meant is repaired or
//! reported, not left silent: a date widens its column of default width, a
//! text that reads as a formula and a spill without a range are noted.

use oxoffice_xlsx::{
    Calculation, CellInput, CellRef, DateValue, EditNote, FormulaOptions, Spill, Workbook,
    WorksheetMut,
};

/// `2026-01-05 10:30:00`, which needs more than the default 8.43 characters.
fn date() -> CellInput {
    CellInput::Date(DateValue::DateTime(oxoffice_numfmt::DateTime {
        year: 2026,
        month: 1,
        day: 5,
        hour: 10,
        minute: 30,
        second: 0,
        millisecond: 0,
    }))
}

fn width(workbook: &Workbook, column: &str) -> Option<f64> {
    let sheet = workbook.sheet_at(0).unwrap();
    sheet.column_dimension(column).unwrap().width
}

#[test]
fn a_date_widens_a_column_of_default_width_and_never_one_with_an_explicit_width() {
    let mut workbook = Workbook::new();
    {
        let mut sheet = workbook.sheet_at_mut(0).unwrap();
        sheet.set_column_width("B", 3.0).unwrap();
        sheet.set_column_width("C", 30.0).unwrap();
        sheet.set_value("A1", date()).unwrap();
        sheet.set_value("B1", date()).unwrap();
        sheet.set_value("C1", date()).unwrap();
        // Written in bulk, and a second date in the column changes nothing.
        sheet.write("D1", vec![vec![date()], vec![date()]]).unwrap();
        sheet.set_value("A2", 7).unwrap();
    }
    let widened = width(&workbook, "A").expect("a width");
    assert!(widened > 15.0, "{widened}");
    // The width is the static table's, not a font's: the same in every build.
    assert_eq!(widened, 18.57);
    assert_eq!(width(&workbook, "D"), Some(widened));
    // An explicit width is the caller's: narrower or wider, it stays.
    assert_eq!(width(&workbook, "B"), Some(3.0));
    assert_eq!(width(&workbook, "C"), Some(30.0));
    // And a width stays through a save.
    let saved = Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap();
    assert_eq!(width(&saved, "A"), Some(widened));
}

fn notes_of(edit: impl FnOnce(&mut WorksheetMut<'_>), calculation: Calculation) -> Vec<EditNote> {
    let mut workbook = Workbook::new();
    workbook.set_calculation(calculation).unwrap();
    edit(&mut workbook.sheet_at_mut(0).unwrap());
    workbook.take_notes()
}

#[test]
fn a_text_that_reads_as_a_formula_is_noted_and_a_formula_or_other_text_is_not() {
    let note = |cell: CellRef, text: &str| EditNote::TextReadsAsFormula {
        sheet: "Sheet1".to_owned(),
        cell,
        text: text.to_owned(),
    };
    type Case = (&'static str, fn(&mut WorksheetMut<'_>), Vec<EditNote>);
    let cases: Vec<Case> = vec![
        (
            "a text formula",
            |sheet| sheet.set_value("A1", "=SUM(B1:B3)").unwrap(),
            vec![note(CellRef::new(0, 0), "=SUM(B1:B3)")],
        ),
        (
            "in a bulk write",
            |sheet| {
                sheet
                    .write(
                        "A1",
                        vec![vec!["x".into(), "=B1*2".into(), "== h ==".into()]],
                    )
                    .unwrap();
            },
            vec![note(CellRef::new(0, 1), "=B1*2")],
        ),
        (
            "a text that is no formula, a plain text, a Formula",
            |sheet| {
                sheet.set_value("A1", "=").unwrap();
                sheet.set_value("A2", "=== title ===").unwrap();
                sheet.set_value("A3", "SUM(A1)").unwrap();
                sheet
                    .set_value(
                        "A4",
                        CellInput::Formula("SUM(A1:A3)".to_owned(), FormulaOptions::default()),
                    )
                    .unwrap();
            },
            vec![],
        ),
    ];
    for (name, edit, expected) in cases {
        assert_eq!(notes_of(edit, Calculation::Automatic), expected, "{name}");
    }
}

#[test]
fn a_spill_without_a_range_is_noted_only_where_the_formula_stays_on_its_cell() {
    let spill = |text: &'static str, spill: Spill| -> Box<dyn Fn(&mut WorksheetMut<'_>)> {
        Box::new(move |sheet| {
            sheet.set_value("B1", 3).unwrap();
            sheet
                .set_formula(
                    "D1",
                    text,
                    FormulaOptions {
                        spill: Some(spill),
                        ..FormulaOptions::default()
                    },
                )
                .unwrap();
        })
    };
    let alone = vec![EditNote::SpillWithoutRange {
        sheet: "Sheet1".to_owned(),
        cell: CellRef::new(0, 3),
    }];
    let range = oxoffice_xlsx::CellRange::new(CellRef::new(0, 3), CellRef::new(2, 3));
    // (case, edit, calculation, expected notes)
    type Edit = Box<dyn Fn(&mut WorksheetMut<'_>)>;
    let cases: Vec<(&str, Edit, Calculation, Vec<EditNote>)> = vec![
        (
            "not calculated, no size",
            spill("SEQUENCE(B1)", Spill::Anchor),
            Calculation::Manual,
            alone.clone(),
        ),
        (
            "calculated: the evaluator sizes it",
            spill("SEQUENCE(B1)", Spill::Anchor),
            Calculation::Automatic,
            vec![],
        ),
        (
            "the text gives the size",
            spill("SEQUENCE(3)", Spill::Anchor),
            Calculation::Manual,
            vec![],
        ),
        (
            "the caller gives the range",
            spill("SEQUENCE(B1)", Spill::Range(range)),
            Calculation::Manual,
            vec![],
        ),
        (
            "not calculated: a function the evaluator lacks",
            spill("RANDARRAY(B1)", Spill::Anchor),
            Calculation::Automatic,
            alone,
        ),
    ];
    for (name, edit, calculation, expected) in cases {
        assert_eq!(notes_of(edit, calculation), expected, "{name}");
    }
}

/// The width Excel needs for `text` in Calibri 11 (Carlito's advances at 96
/// dpi: a digit 7.43 px) with its 5 px padding, in the column unit of 7 px.
fn needed(text: &str) -> f64 {
    let pixels: f64 = text
        .chars()
        .map(|c| match c {
            '0'..='9' => 7.43,
            '/' => 5.66,
            '-' => 4.49,
            ':' => 3.93,
            ' ' => 3.3,
            'D' => 8.5,
            _ => 7.4,
        })
        .sum();
    (pixels + 5.0) / 7.0
}

#[test]
fn a_numeric_date_is_never_left_narrower_than_excel_needs() {
    for (format, text) in [
        ("mm/dd/yyyy", "12/30/2026"),
        ("dd/mm/yyyy", "30/09/2026"),
        ("yyyy-mm-dd", "2026-09-30"),
        ("yyyy/mm/dd", "2026/09/30"),
        ("m/d/yyyy h:mm", "12/30/2026 10:30"),
        ("dd-mmm-yyyy", "30-Dec-2026"),
    ] {
        let month = if text.starts_with("12/") || text.contains("Dec") {
            12
        } else {
            9
        };
        let day = 30;
        let mut workbook = Workbook::new();
        {
            let mut sheet = workbook.sheet_at_mut(0).unwrap();
            sheet.set_number_format("A1", format).unwrap();
            sheet
                .set_value(
                    "A1",
                    CellInput::Date(DateValue::DateTime(oxoffice_numfmt::DateTime {
                        year: 2026,
                        month,
                        day,
                        hour: 10,
                        minute: 30,
                        second: 0,
                        millisecond: 0,
                    })),
                )
                .unwrap();
        }
        let shown = workbook.sheet_at(0).unwrap().cell("A1").unwrap().text;
        assert_eq!(shown, text, "{format}");
        // The width the API reads leaves out the 5 px of padding.
        let stored = width(&workbook, "A").expect("a width") + 5.0 / 7.0;
        assert!(
            stored >= needed(text),
            "{format}: {stored} is narrower than the {} Excel needs",
            needed(text)
        );
    }
}
