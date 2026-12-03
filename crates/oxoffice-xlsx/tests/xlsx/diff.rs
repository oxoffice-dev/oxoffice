//! `diff`: the changes between two versions of a corpus workbook, each pair
//! made by editing one copy, as one line per change.

use oxoffice_xlsx::{
    Align, CellChange, CellChangeKind, CellInput, Clear, Diff, DiffOptions, FormulaOptions,
    Operator, RowChangeKind, Rule, StylePatch, Validation, ValidationKind, Value, Workbook, diff,
};

use crate::support::{corpus_bytes, edited};

const MULTI: &str = "excel/multi.xlsx";

fn open(path: &str) -> Workbook {
    Workbook::from_bytes(&corpus_bytes(path)).unwrap()
}

fn number(n: impl Into<f64>) -> CellInput {
    CellInput::Value(Value::Number(n.into()))
}

fn lines(diff: &Diff) -> Vec<String> {
    let cell = |c: &CellChange| {
        let show = |v: &Option<Value>| match v {
            Some(Value::Number(n)) => n.to_string(),
            Some(Value::Text(t)) => format!("{t:?}"),
            Some(Value::Boolean(b)) => b.to_string(),
            Some(Value::Error(e)) => e.code().to_owned(),
            _ => "-".to_owned(),
        };
        let formula = |f: &Option<String>| f.clone().unwrap_or_else(|| "-".to_owned());
        let detail = match c.kind {
            CellChangeKind::Formula => {
                format!("{} -> {}", formula(&c.old_formula), formula(&c.new_formula))
            }
            _ => format!(
                "{} -> {}{}",
                show(&c.old),
                show(&c.new),
                if c.recalculated { " recalculated" } else { "" }
            ),
        };
        format!("{}!{} {} {detail}", c.sheet, c.address, c.kind.as_str())
    };
    let mut out: Vec<String> = diff
        .sheets
        .iter()
        .map(|s| {
            format!(
                "sheet {} {} {:?} -> {:?}",
                s.sheet,
                s.kind.as_str(),
                s.old,
                s.new
            )
        })
        .collect();
    out.extend(diff.cells.iter().map(cell));
    out.extend(diff.comments.iter().map(|c| {
        format!(
            "{}!{} comment {} {:?} -> {:?}",
            c.sheet,
            c.address,
            c.kind.as_str(),
            c.old,
            c.new
        )
    }));
    out.extend(
        diff.merges
            .iter()
            .map(|m| format!("{} merge {} {}", m.sheet, m.kind.as_str(), m.range)),
    );
    out
}

fn edit_cells(f: impl FnOnce(&mut oxoffice_xlsx::WorksheetMut<'_>)) -> Workbook {
    let mut workbook = open(MULTI);
    // The edit alone: what reads the cells is not calculated.
    workbook
        .set_calculation(oxoffice_xlsx::Calculation::Manual)
        .unwrap();
    f(&mut workbook.sheet_mut("Summary").unwrap());
    workbook
}

#[test]
fn edits_of_one_copy_are_the_changes_listed() {
    let formula = FormulaOptions::default();
    type Case = (&'static str, Workbook, DiffOptions, Vec<&'static str>);
    let cases: Vec<Case> = vec![
        (
            "a constant value",
            edit_cells(|s| s.set_value("A4", number(1)).unwrap()),
            DiffOptions::default(),
            vec!["Summary!A4 value \"North\" -> 1"],
        ),
        (
            "a formula replaced by a constant",
            edit_cells(|s| s.set_value("E4", number(7)).unwrap()),
            DiffOptions::default(),
            vec!["Summary!E4 formula C4*D4 -> -"],
        ),
        (
            "a formula rewritten",
            edit_cells(|s| s.set_formula("E4", "C4*D5", formula).unwrap()),
            DiffOptions::default(),
            vec!["Summary!E4 formula C4*D4 -> C4*D5"],
        ),
        (
            "a cell added and a cell cleared",
            edit_cells(|s| {
                s.set_value("J1", number(3)).unwrap();
                s.clear("A1", Clear::Contents).unwrap();
            }),
            DiffOptions::default(),
            vec![
                "Summary!A1 removed \"Regional sales summary\" -> -",
                "Summary!J1 added - -> 3",
            ],
        ),
        (
            "a sheet matched by name when its id differs",
            edited(
                MULTI,
                "xl/workbook.xml",
                &[(r#"name="Sales" sheetId="2""#, r#"name="Sales" sheetId="9""#)],
            ),
            DiffOptions::default(),
            vec![],
        ),
        (
            "two sheets that swapped ids keep their names",
            edited(
                MULTI,
                "xl/workbook.xml",
                &[
                    (r#"name="Sales" sheetId="2""#, r#"name="Sales" sheetId="3""#),
                    (
                        r#"name="Q1 Forecast" sheetId="3""#,
                        r#"name="Q1 Forecast" sheetId="2""#,
                    ),
                ],
            ),
            DiffOptions::default(),
            vec![],
        ),
        (
            "a sheet renamed in another case is matched by name",
            edited(
                MULTI,
                "xl/workbook.xml",
                &[(r#"name="Sales" sheetId="2""#, r#"name="SALES" sheetId="9""#)],
            ),
            DiffOptions::default(),
            vec![r#"sheet SALES renamed Some("Sales") -> Some("SALES")"#],
        ),
        (
            "a sheet added",
            {
                let mut workbook = open(MULTI);
                workbook.add_sheet("Notes").unwrap();
                workbook
            },
            DiffOptions::default(),
            vec!["sheet Notes added None -> None"],
        ),
        (
            "a sheet renamed keeps its cells matched",
            edited(
                MULTI,
                "xl/workbook.xml",
                &[(
                    r#"name="Sales" sheetId="2""#,
                    r#"name="Orders" sheetId="2""#,
                )],
            ),
            DiffOptions::default(),
            vec![r#"sheet Orders renamed Some("Sales") -> Some("Orders")"#],
        ),
        (
            "a sheet hidden",
            edited(
                MULTI,
                "xl/workbook.xml",
                &[(
                    r#"<sheet name="Sales" sheetId="2""#,
                    r#"<sheet state="hidden" name="Sales" sheetId="2""#,
                )],
            ),
            DiffOptions::default(),
            vec![r#"sheet Sales state Some("visible") -> Some("hidden")"#],
        ),
        (
            "a sheet moved to the end",
            edited(
                MULTI,
                "xl/workbook.xml",
                &[
                    (r#"<sheet name="Summary" sheetId="1" r:id="rId1"/>"#, ""),
                    (
                        r#"</sheets>"#,
                        r#"<sheet name="Summary" sheetId="1" r:id="rId1"/></sheets>"#,
                    ),
                ],
            ),
            DiffOptions::default(),
            vec![r#"sheet Summary moved Some("1") -> Some("5")"#],
        ),
        (
            "a merged range added",
            edited(
                MULTI,
                "xl/worksheets/sheet1.xml",
                &[(
                    "</sheetData>",
                    r#"</sheetData><mergeCells count="1"><mergeCell ref="A1:C1"/></mergeCells>"#,
                )],
            ),
            DiffOptions::default(),
            vec!["Summary merge added A1:C1"],
        ),
    ];
    for (name, new, options, expected) in cases {
        let found = lines(&diff(&open(MULTI), &new, &options).unwrap());
        assert_eq!(found, expected, "{name}");
    }
}

#[test]
fn comments_between_a_notes_copy_and_a_threads_copy() {
    let found = lines(
        &diff(
            &open("excel/review.xlsx"),
            &open("excel/threads.xlsx"),
            &DiffOptions::default(),
        )
        .unwrap(),
    );
    let comments: Vec<&str> = found
        .iter()
        .filter(|l| l.contains(" comment "))
        .map(String::as_str)
        .collect();
    // Three threads are added; the notes at E5, G9 and A14 are in both.
    assert_eq!(
        comments
            .iter()
            .filter(|l| l.contains("comment added"))
            .count(),
        3,
        "{comments:?}"
    );
    assert!(
        comments.iter().all(|l| l.contains("comment added")),
        "{comments:?}"
    );
    let back = lines(
        &diff(
            &open("excel/threads.xlsx"),
            &open("excel/review.xlsx"),
            &DiffOptions::default(),
        )
        .unwrap(),
    );
    assert_eq!(
        back.iter()
            .filter(|l| l.contains("comment removed"))
            .count(),
        3
    );
}

#[test]
fn a_workbook_against_its_own_copy_has_no_changes() {
    for path in ["excel/review.xlsx", "excel/budget.xlsx", "excel/multi.xlsx"] {
        let own = diff(&open(path), &open(path), &DiffOptions::default()).unwrap();
        assert!(own.is_empty(), "{path}");
    }
}

/// What Excel's copy of a workbook and another producer's differ by: caches
/// rounded or formatted, formulas spelled another way, spills not kept.
#[test]
fn producers_copies_differ_by_the_listed_changes_only() {
    let cases: Vec<(&str, &str, Vec<&str>)> = vec![
        ("review.xlsx", "google", vec![]),
        ("review.xlsx", "libreoffice", vec![]),
        (
            "budget.xlsx",
            "libreoffice",
            vec![
                "Budget!G9 value 0.08870174280884074 -> 0.0887017428088408 recalculated",
                "Budget!F13 value 949531.332 -> 949531.33 recalculated",
                "Ledger!D17 formula SUBTOTAL(109,Expenses[Quantity]) -> SUBTOTAL(109,[quantity])",
                "Ledger!F17 formula SUBTOTAL(109,Expenses[Amount]) -> SUBTOTAL(109,[amount])",
            ],
        ),
        (
            "multi.xlsx",
            "google",
            vec![
                "Summary!G4 value \"North: 45796,150\" -> \"North: 45\\u{202f}796\" recalculated",
                "Summary!G5 value \"South: 60092,520\" -> \"South: 60\\u{202f}093\" recalculated",
                "Summary!G6 value \"East: 42459,560\" -> \"East: 42\\u{202f}460\" recalculated",
                "Summary!G7 value \"West: 83131,890\" -> \"West: 83\\u{202f}132\" recalculated",
                "Q1 Forecast!F2 formula SORT(B2:B7,,-1) -> _xlws.SORT(B2:B7,,-1)",
                "Q1 Forecast!F3 removed 120 -> -",
                "Q1 Forecast!F4 removed 80 -> -",
                "Q1 Forecast!F5 removed 55 -> -",
                "Q1 Forecast!F6 removed 18 -> -",
                "Q1 Forecast!F7 removed 12 -> -",
                "Values!B2 value #DIV/0! -> \"#DIV/0!\" recalculated",
                "Values!B3 value #N/A -> \"#N/A\" recalculated",
                "Values!B4 value #VALUE! -> \"#VALUE!\" recalculated",
                "Values!B5 value #REF! -> \"#REF!\" recalculated",
                "Values!B6 value #NAME? -> \"#NAME?\" recalculated",
                "Values!B7 value #NUM! -> \"#NUM!\" recalculated",
                "Values!B8 value #NULL! -> \"#ERROR!\" recalculated",
            ],
        ),
    ];
    for (path, other, expected) in cases {
        let found = lines(
            &diff(
                &open(&format!("excel/{path}")),
                &open(&format!("{other}/{path}")),
                &DiffOptions::default(),
            )
            .unwrap(),
        );
        assert_eq!(found, expected, "{other}/{path}");
    }
}

#[test]
fn a_sheet_filter_limits_the_comparison_and_the_counts() {
    let new = edit_cells(|s| {
        s.set_value("B4", number(1)).unwrap();
        s.set_value("B5", number(2)).unwrap();
    });
    let only_other = DiffOptions {
        sheets: Some(vec!["sales".into()]),
        ..DiffOptions::default()
    };
    assert!(diff(&open(MULTI), &new, &only_other).unwrap().is_empty());
    assert!(
        diff(
            &open(MULTI),
            &new,
            &DiffOptions {
                sheets: Some(vec!["Nope".into()]),
                ..DiffOptions::default()
            }
        )
        .is_err()
    );
    let all = diff(&open(MULTI), &new, &DiffOptions::default()).unwrap();
    assert_eq!((all.summary.cells, all.cells.len()), (2, 2));
    assert!(all.to_json().contains("\"schema\": 1"));
}

#[test]
fn a_formula_whose_cache_differs_is_a_recalculated_value() {
    // The same formulas, a producer that cached another number: simulated by
    // changing the cached value in the sheet bytes.
    let new = edited(
        MULTI,
        "xl/worksheets/sheet1.xml",
        &[("<v>2289.8074999999999</v>", "<v>2290</v>")],
    );
    let found = lines(&diff(&open(MULTI), &new, &DiffOptions::default()).unwrap());
    assert_eq!(
        found,
        vec!["Summary!E4 value 2289.8075 -> 2290 recalculated"]
    );
}

fn thread_part(edits: &[(&str, &str)]) -> Workbook {
    edited(
        "excel/threads.xlsx",
        "xl/threadedComments/threadedComment1.xml",
        edits,
    )
}

/// A thread of the corpus copy without the thread rooted at `reference`.
fn without_thread(reference: &str) -> Workbook {
    let parts = crate::support::package_parts(&corpus_bytes("excel/threads.xlsx"));
    let part = "xl/threadedComments/threadedComment1.xml";
    let text = String::from_utf8(parts[part].clone()).unwrap();
    let start = text
        .find(&format!(r#"<threadedComment ref="{reference}""#))
        .unwrap();
    let end =
        start + text[start..].find("</threadedComment>").unwrap() + "</threadedComment>".len();
    let cut = format!("{}{}", &text[..start], &text[end..]);
    crate::support::with_part("excel/threads.xlsx", part, cut.as_bytes())
}

#[test]
fn comment_changes_are_told_by_cell_and_kind() {
    const B6: &str = r#"id="{6E2A9C41-7B3D-4F5E-9A0B-1C2D3E4F5C01}""#;
    let threads = || open("excel/threads.xlsx");
    let kinds = |old: &Workbook, new: &Workbook| -> Vec<String> {
        let found = diff(old, new, &DiffOptions::default()).unwrap();
        assert!(found.cells.is_empty());
        found
            .comments
            .iter()
            .map(|c| format!("{} {}", c.address, c.kind.as_str()))
            .collect()
    };
    let resolved_b6 = format!(r#"{B6} done="1""#);
    let cases: Vec<(&str, Workbook, Workbook, Vec<&str>)> = vec![
        (
            "a root text",
            threads(),
            thread_part(&[(
                "Is this supplier still approved?",
                "Is this supplier approved?",
            )]),
            vec!["B6 text"],
        ),
        (
            "a thread resolved",
            threads(),
            thread_part(&[(B6, &resolved_b6)]),
            vec!["B6 resolved"],
        ),
        (
            "a thread reopened",
            threads(),
            thread_part(&[(r#" done="1""#, "")]),
            vec!["F10 reopened"],
        ),
        (
            "a reply reworded",
            threads(),
            thread_part(&[("It includes the freight.", "Includes freight.")]),
            vec!["F10 reply_removed", "F10 reply_added"],
        ),
        (
            "a thread removed leaves its note copy",
            threads(),
            without_thread("B6"),
            vec!["B6 added", "B6 removed"],
        ),
        (
            "a thread added",
            without_thread("B6"),
            threads(),
            vec!["B6 removed", "B6 added"],
        ),
    ];
    for (name, old, new, expected) in cases {
        assert_eq!(kinds(&old, &new), expected, "{name}");
    }
}

#[test]
fn a_merged_range_removed_and_an_empty_filter() {
    let merged = edited(
        MULTI,
        "xl/worksheets/sheet1.xml",
        &[(
            "</sheetData>",
            r#"</sheetData><mergeCells count="1"><mergeCell ref="A1:C1"/></mergeCells>"#,
        )],
    );
    let found = lines(&diff(&merged, &open(MULTI), &DiffOptions::default()).unwrap());
    assert_eq!(found, vec!["Summary merge removed A1:C1"]);
    let every = DiffOptions {
        sheets: Some(vec![]),
        ..DiffOptions::default()
    };
    assert_eq!(lines(&diff(&merged, &open(MULTI), &every).unwrap()), found);
}

/// Rows inserted or deleted between two versions are the only change: the
/// cells below them are the cells they were, and the old formulas, read with
/// the rows moved, equal the new ones (what `--align auto` is for).
#[test]
fn rows_inserted_or_deleted_between_the_versions_are_the_only_change_when_aligned() {
    let old = open("excel/budget.xlsx");
    let rows = |found: &Diff| -> Vec<String> {
        found
            .rows
            .iter()
            .map(|row| {
                format!(
                    "{} {} {}+{}",
                    row.sheet,
                    row.kind.as_str(),
                    row.first + 1,
                    row.count
                )
            })
            .collect()
    };
    for (change, expected) in [
        (("insert", "6:7"), vec!["Budget rows_inserted 6+2"]),
        (("insert", "1"), vec!["Budget rows_inserted 1+1"]),
        (("delete", "9"), vec!["Budget rows_removed 9+1"]),
    ] {
        let mut new = open("excel/budget.xlsx");
        let mut sheet = new.sheet_mut("Budget").unwrap();
        match change.0 {
            "insert" => sheet.insert_rows(change.1).unwrap(),
            _ => sheet.delete_rows(change.1).unwrap(),
        }
        let found = diff(&old, &new, &DiffOptions::default()).unwrap();
        assert_eq!(rows(&found), expected, "{change:?}");
        assert_eq!((found.summary.merges, found.summary.comments), (0, 0));
        // Blank rows change no value; a deleted row changes the totals that
        // summed it, which are recalculated, and nothing else.
        assert!(
            found.cells.iter().all(|cell| cell.recalculated)
                && (change.0 == "delete" || found.cells.is_empty()),
            "{change:?}: {:?}",
            lines(&found)
        );
        // Without the alignment every cell below the change reads as changed.
        let none = DiffOptions {
            align: Align::None,
            ..DiffOptions::default()
        };
        let unaligned = diff(&old, &new, &none).unwrap();
        assert!(
            unaligned.rows.is_empty() && unaligned.summary.cells > 5,
            "{change:?}"
        );
    }
    // An edited row is an edited row, and not a row removed and one inserted.
    let mut new = open("excel/budget.xlsx");
    new.sheet_mut("Budget").unwrap().insert_rows("6").unwrap();
    new.sheet_mut("Budget")
        .unwrap()
        .set_value("B8", number(1))
        .unwrap();
    let found = diff(&old, &new, &DiffOptions::default()).unwrap();
    assert_eq!(
        (found.rows.len(), found.rows[0].kind),
        (1, RowChangeKind::Inserted)
    );
    // The edit, and the cells that read it, recalculated.
    let edited: Vec<_> = found.cells.iter().filter(|c| !c.recalculated).collect();
    assert_eq!(edited.len(), 1, "{:?}", lines(&found));
    assert_eq!(edited[0].address.to_string(), "B8");
}

/// A small sheet with each part of the form: a filled block of empty
/// cells, a column width, a row height, a validation, a conditional format
/// and a note; `edit` changes it before it is saved and read again.
fn form_sheet(edit: impl FnOnce(&mut oxoffice_xlsx::WorksheetMut<'_>)) -> Workbook {
    let mut workbook = Workbook::new();
    let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
    for row in 1..=8 {
        sheet
            .set_value(&format!("A{row}"), format!("r{row}").as_str())
            .unwrap();
    }
    sheet.set_style("B2:D6", &fill("DDEEFF")).unwrap();
    sheet.set_column_width("C", 12.0).unwrap();
    sheet.set_row_height("3", 20.0).unwrap();
    sheet.set_validation("E2:E8", list("a,b")).unwrap();
    sheet
        .add_conditional_format("F2:F8", greater_than("5"), bold())
        .unwrap();
    sheet.add_note("A2", "QA", "checked").unwrap();
    edit(&mut sheet);
    Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap()
}

/// [`form_sheet`] with a form below its values (row 12 taller, A12:C13
/// filled) and a validation on G7, the row above the last value row.
fn tail_sheet(edit: impl FnOnce(&mut oxoffice_xlsx::WorksheetMut<'_>)) -> Workbook {
    form_sheet(|s| {
        s.set_validation("G7", list("x")).unwrap();
        s.set_row_height("12", 30.0).unwrap();
        s.set_style("A12:C13", &fill("FFFF00")).unwrap();
        edit(s);
    })
}

/// A sheet with values in A1:A8 and only what `edit` adds.
fn plain_sheet(edit: impl FnOnce(&mut oxoffice_xlsx::WorksheetMut<'_>)) -> Workbook {
    let mut workbook = Workbook::new();
    let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
    for row in 1..=8 {
        sheet.set_value(&format!("A{row}"), "r").unwrap();
    }
    edit(&mut sheet);
    Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap()
}

/// Row 10 bold and column H filled: the cell they share is written, bold
/// and filled.
fn styled_row_and_column() -> Workbook {
    form_sheet(|s| {
        s.set_style("H:H", &fill("FFFF00")).unwrap();
        s.set_style("10:10", &bold()).unwrap();
    })
}

/// `workbook` with the text of one of its parts edited.
fn part_edited(workbook: &Workbook, part: &str, edit: impl FnOnce(&str) -> String) -> Workbook {
    let mut parts = crate::support::package_parts(&workbook.to_bytes().unwrap());
    let bytes = parts.get_mut(part).unwrap();
    *bytes = edit(std::str::from_utf8(bytes).unwrap()).into_bytes();
    let entries: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    Workbook::from_bytes(&crate::support::zip_of(&entries)).unwrap()
}

/// The text without its first piece from `start` to `end`, both included.
fn cut(text: &str, start: &str, end: &str) -> String {
    let from = text.find(start).unwrap();
    let to = from + text[from..].find(end).unwrap() + end.len();
    format!("{}{}", &text[..from], &text[to..])
}

fn fill(colour: &str) -> StylePatch {
    StylePatch {
        fill: Some(colour.to_owned()),
        ..StylePatch::default()
    }
}

fn bold() -> StylePatch {
    StylePatch {
        bold: Some(true),
        ..StylePatch::default()
    }
}

fn list(items: &str) -> Validation {
    Validation {
        kind: ValidationKind::List,
        value1: items.to_owned(),
        ..Validation::default()
    }
}

fn expression(formula: &str) -> Rule {
    Rule::Expression {
        formula: formula.to_owned(),
    }
}

fn greater_than(value: &str) -> Rule {
    Rule::CellIs {
        operator: Operator::GreaterThan,
        value1: value.to_owned(),
        value2: None,
    }
}

/// Two cells styled in the opposite order: the same look under other
/// `cellXfs` indices.
fn styled_in_order(bold_first: bool) -> Workbook {
    let mut workbook = Workbook::new();
    let mut sheet = workbook.sheet_mut("Sheet1").unwrap();
    let edits = [("A1", bold()), ("B1", fill("FFFF00"))];
    for (cell, patch) in if bold_first {
        edits.iter().collect::<Vec<_>>()
    } else {
        edits.iter().rev().collect()
    } {
        sheet.set_style(cell, patch).unwrap();
    }
    Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap()
}

fn form_lines(diff: &Diff) -> Vec<String> {
    diff.form
        .iter()
        .map(|change| {
            let changes: Vec<String> = change
                .changes
                .iter()
                .map(|(key, (old, new))| format!("{key} {old} -> {new}"))
                .collect();
            format!(
                "{} {} {} {}",
                change.part.as_str(),
                change.kind.as_str(),
                change.range.as_deref().unwrap_or("-"),
                changes.join("; ")
            )
        })
        .collect()
}

#[test]
fn the_form_is_compared_resolved_grouped_and_with_the_rows_aligned() {
    let form = DiffOptions {
        form: true,
        ..DiffOptions::default()
    };
    type Case = (&'static str, Workbook, Workbook, Vec<&'static str>);
    let base = || form_sheet(|_| {});
    let cases: Vec<Case> = vec![
        (
            "a restyled block is one range",
            base(),
            form_sheet(|s| s.set_style("B2:C6", &bold()).unwrap()),
            vec!["style changed B2:C6 bold false -> true"],
        ),
        (
            "the same look under other style indices",
            styled_in_order(true),
            styled_in_order(false),
            vec![],
        ),
        (
            "a column width",
            base(),
            form_sheet(|s| s.set_column_width("C", 20.0).unwrap()),
            vec!["column changed C width 12.0 -> 20.0"],
        ),
        (
            "a row height",
            base(),
            form_sheet(|s| s.set_row_height("3", 30.0).unwrap()),
            vec!["row changed 3 height 20.0 -> 30.0"],
        ),
        (
            "a hidden column",
            base(),
            form_sheet(|s| s.hide_columns("D").unwrap()),
            vec!["column changed D hidden false -> true"],
        ),
        (
            "a validation added",
            base(),
            form_sheet(|s| s.set_validation("G2:G4", list("x,y")).unwrap()),
            vec!["validation added G2:G4 type null -> \"list\"; value null -> \"x,y\""],
        ),
        (
            "a validation changed",
            base(),
            form_sheet(|s| s.set_validation("E2:E8", list("a,b,c")).unwrap()),
            vec!["validation changed E2:E8 value \"a,b\" -> \"a,b,c\""],
        ),
        (
            "a validation removed",
            base(),
            form_sheet(|s| s.remove_validation("E2:E8").unwrap()),
            vec!["validation removed E2:E8 type \"list\" -> null; value \"a,b\" -> null"],
        ),
        (
            "a conditional format changed",
            base(),
            form_sheet(|s| {
                s.remove_conditional_format("F2:F8", None).unwrap();
                s.add_conditional_format("F2:F8", greater_than("6"), bold())
                    .unwrap();
            }),
            vec!["conditional_format changed F2:F8 value \"5\" -> \"6\""],
        ),
        (
            "a conditional format extended",
            base(),
            form_sheet(|s| {
                s.remove_conditional_format("F2:F8", None).unwrap();
                s.add_conditional_format("F2:F9", greater_than("5"), bold())
                    .unwrap();
            }),
            vec!["conditional_format changed F2:F9 ref \"F2:F8\" -> \"F2:F9\""],
        ),
        (
            "a note box resized",
            base(),
            form_sheet(|s| s.set_note_size("A2", 200.0, 100.0).unwrap()),
            vec![
                "note changed A2 anchor [1,15,0,10,3,15,4,4] -> [1,15,0,10,5,1,6,16]; \
                 height 59.25 -> 100.0; width 108.0 -> 200.0",
            ],
        ),
        (
            "a validation changed in its message only",
            base(),
            form_sheet(|s| {
                let message = Some("a or b".to_owned());
                let rule = Validation {
                    error_message: message,
                    ..list("a,b")
                };
                s.set_validation("E2:E8", rule).unwrap();
            }),
            vec!["validation changed E2:E8 error_message null -> \"a or b\""],
        ),
        (
            "a formula of a rule spelled another way",
            form_sheet(|s| {
                s.add_conditional_format("G2:G4", expression("sum(a1) > 1"), bold())
                    .unwrap()
            }),
            form_sheet(|s| {
                s.add_conditional_format("G2:G4", expression("SUM(A1)>1"), bold())
                    .unwrap()
            }),
            vec![],
        ),
        (
            "a cell not written takes its row's style before its column's",
            part_edited(
                &styled_row_and_column(),
                "xl/worksheets/sheet1.xml",
                |xml| cut(xml, r#"<c r="H10" "#, "/>"),
            ),
            styled_row_and_column(),
            vec!["style changed H10 fill null -> \"FFFF00\""],
        ),
        (
            "a default height leaves a row that writes none",
            form_sheet(|s| s.hide_rows("12").unwrap()),
            form_sheet(|s| {
                s.hide_rows("12").unwrap();
                s.set_default_row_height(20.0).unwrap();
            }),
            vec!["format changed - default_row_height 15.0 -> 20.0"],
        ),
        (
            "the last value row deleted moves the form below",
            tail_sheet(|_| {}),
            tail_sheet(|s| s.delete_rows("8").unwrap()),
            vec![],
        ),
        (
            "a row inserted and the last value row deleted",
            tail_sheet(|_| {}),
            tail_sheet(|s| {
                s.insert_rows("3").unwrap();
                s.set_value("A3", "new").unwrap();
                s.delete_rows("9").unwrap();
            }),
            vec![],
        ),
        (
            "a value row inserted at the end moves the form below",
            tail_sheet(|_| {}),
            tail_sheet(|s| {
                s.insert_rows("9").unwrap();
                s.set_value("A9", "r9").unwrap();
                s.set_row_height("9", 30.0).unwrap();
            }),
            // The insertion grew the rules that end above it; the row's own
            // height is the row inserted.
            vec![
                "validation changed E2:E9 ref \"E2:E8\" -> \"E2:E9\"",
                "conditional_format changed F2:F9 ref \"F2:F8\" -> \"F2:F9\"",
            ],
        ),
        (
            "rules alone below the values move with the last value row deleted",
            plain_sheet(|s| {
                s.set_validation("D10:D12", list("x")).unwrap();
                s.add_conditional_format("E10:E12", greater_than("5"), bold())
                    .unwrap();
            }),
            plain_sheet(|s| {
                s.set_validation("D10:D12", list("x")).unwrap();
                s.add_conditional_format("E10:E12", greater_than("5"), bold())
                    .unwrap();
                s.delete_rows("8").unwrap();
            }),
            vec![],
        ),
        (
            "a note below tells the last value row deleted from a row that changed",
            plain_sheet(|s| {
                s.add_note("F11", "QA", "below").unwrap();
                s.set_row_height("12", 30.0).unwrap();
            }),
            plain_sheet(|s| {
                s.add_note("F11", "QA", "below").unwrap();
                s.set_row_height("12", 30.0).unwrap();
                s.delete_rows("8").unwrap();
                s.set_row_height("11", 40.0).unwrap();
            }),
            vec!["row changed 11 height 30.0 -> 40.0"],
        ),
        (
            "the last value cleared, nothing below to tell: in place",
            plain_sheet(|s| s.set_row_height("8", 20.0).unwrap()),
            plain_sheet(|s| {
                s.set_row_height("8", 20.0).unwrap();
                s.clear("A8", Clear::Contents).unwrap();
            }),
            vec![],
        ),
        (
            "a note box with no size and no anchor, as Google writes it",
            base(),
            part_edited(&base(), "xl/drawings/vmlDrawing1.vml", |vml| {
                let vml = cut(&cut(vml, "width:", ";"), "height:", ";");
                cut(&vml, "<x:Anchor>", "</x:Anchor>")
            }),
            vec![],
        ),
        (
            "a row inserted moves the form with it",
            base(),
            form_sheet(|s| {
                s.insert_rows("2").unwrap();
                s.set_value("A2", "new").unwrap();
            }),
            vec![],
        ),
    ];
    for (name, old, new, expected) in cases {
        let found = diff(&old, &new, &form).unwrap();
        assert_eq!(form_lines(&found), expected, "{name}");
        assert_eq!(found.summary.form, Some(expected.len()), "{name}");
        assert!(expected.is_empty() || !found.is_empty(), "{name}");
    }
    // Without the switch the form is neither compared nor counted.
    let found = diff(&base(), &styled_in_order(true), &DiffOptions::default()).unwrap();
    assert!(found.form.is_empty() && found.summary.form.is_none());
    assert!(!found.to_json().contains("\"form\""));
}
