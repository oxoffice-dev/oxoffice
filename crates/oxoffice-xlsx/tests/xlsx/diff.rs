//! `diff`: the changes between two versions of a corpus workbook, each pair
//! made by editing one copy, as one line per change.

use oxoffice_xlsx::{
    Align, CellChange, CellChangeKind, CellInput, Clear, Diff, DiffOptions, FormulaOptions,
    RowChangeKind, Value, Workbook, diff,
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
