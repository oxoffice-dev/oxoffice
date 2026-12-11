//! Renaming, removing, moving, inserting and hiding sheets (piece 4 of
//! #724): what follows a sheet in every place that holds a reference to
//! it, what is refused, and that the package stays valid.
//!
//! `sheet-ops.tsv` is the table of the holders: a scenario on
//! `corpus/excel/budget.xlsx` (given `Summary`, a sheet of formulas that
//! read the others), and what the workbook holds after it, one holder a
//! line.

use std::collections::BTreeMap;

use oxoffice_xlsx::{FormulaOptions, SheetState, Workbook};

use crate::support::{corpus_bytes, package_parts, zip_of};

fn parts_of(workbook: &Workbook) -> BTreeMap<String, Vec<u8>> {
    package_parts(&workbook.to_bytes().unwrap())
}

fn text_of(parts: &BTreeMap<String, Vec<u8>>, part: &str) -> String {
    String::from_utf8(parts[part].clone()).unwrap()
}

/// The `name` elements of an XML text, each as its attributes then `|` then
/// its text.
fn elements(xml: &str, name: &str) -> Vec<String> {
    let mut found = Vec::new();
    let open = format!("<{name}");
    let mut rest = xml;
    while let Some(at) = rest.find(&open) {
        rest = &rest[at + open.len()..];
        if !rest.starts_with([' ', '>', '/']) {
            continue;
        }
        let tag_end = rest.find('>').unwrap();
        let attributes = rest[..tag_end].trim_end_matches('/').trim().to_owned();
        let body = if rest[..tag_end].ends_with('/') {
            String::new()
        } else {
            let end = rest.find(&format!("</{name}>")).unwrap();
            rest[tag_end + 1..end].replace("&apos;", "'")
        };
        found.push(format!("{attributes}|{body}"));
    }
    found
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let key = format!("{name}=\"");
    let at = tag.find(&key)?;
    let rest = &tag[at + key.len()..];
    Some(rest[..rest.find('"')?].to_owned())
}

/// The workbook of the table: the budget with its chart reading `Ledger` for
/// its categories, and a `Summary` of formulas that read the other sheets.
fn budget() -> Workbook {
    let mut parts = package_parts(&corpus_bytes("excel/budget.xlsx"));
    let chart =
        text_of(&parts, "xl/charts/chart1.xml").replace("Budget!$B$3:$E$3", "Ledger!$B$3:$E$3");
    parts.insert("xl/charts/chart1.xml".to_owned(), chart.into_bytes());
    let entries: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    let mut workbook = Workbook::from_bytes(&zip_of(&entries)).unwrap();
    let mut summary = workbook.add_sheet("Summary").unwrap();
    for (cell, formula) in [
        ("A1", "Budget!B15*TaxRate"),
        ("A2", "SUM(Budget!$B$4:$E$4)+Ledger!A1"),
        ("A3", "INDEX(Budget!A:A,1)"),
        ("A4", "SUM(Expenses[Amount])"),
        ("A5", "Totals"),
    ] {
        summary
            .set_formula(cell, formula, FormulaOptions::default())
            .unwrap();
    }
    workbook
}

/// What a workbook holds in the places a sheet is referred to: the tabs, the
/// names, the references of the charts, the formulas that read another
/// sheet, the validations, and the parts.
fn holders(workbook: &Workbook) -> Vec<(String, String)> {
    let parts = parts_of(workbook);
    let book = text_of(&parts, "xl/workbook.xml");
    let mut lines = vec![(
        "sheets".to_owned(),
        elements(&book, "sheet")
            .iter()
            .map(|sheet| {
                let name = attribute(sheet, "name").unwrap();
                match attribute(sheet, "state") {
                    Some(state) => format!("{name} ({state})"),
                    None => name,
                }
            })
            .collect::<Vec<_>>()
            .join(", "),
    )];
    if let Some(view) = elements(&book, "workbookView").first() {
        lines.push((
            "tabs".to_owned(),
            format!(
                "active {}, first {}",
                attribute(view, "activeTab").unwrap_or("-".into()),
                attribute(view, "firstSheet").unwrap_or("-".into())
            ),
        ));
    }
    for name in elements(&book, "definedName") {
        let (tag, text) = name.split_once('|').unwrap();
        lines.push((
            format!("name {}", attribute(tag, "name").unwrap()),
            format!(
                "@{} {text}",
                attribute(tag, "localSheetId").unwrap_or("-".into())
            ),
        ));
    }
    for (part, bytes) in &parts {
        let text = String::from_utf8_lossy(bytes);
        if part.starts_with("xl/charts/chart") {
            lines.push((
                part.clone(),
                elements(&text, "c:f")
                    .iter()
                    .map(|f| f.trim_start_matches('|').to_owned())
                    .collect::<Vec<_>>()
                    .join(" ; "),
            ));
        } else if part.starts_with("xl/worksheets/sheet") {
            for element in ["f", "formula1"] {
                let mut seen: Vec<String> = Vec::new();
                for found in elements(&text, element) {
                    let formula = found.split_once('|').unwrap().1.to_owned();
                    if (formula.contains('!') || formula.contains("REF") || element == "formula1")
                        && !seen.contains(&formula)
                    {
                        seen.push(formula);
                    }
                }
                if !seen.is_empty() {
                    lines.push((format!("{part} {element}"), seen.join(" ; ")));
                }
            }
        }
    }
    let selected: Vec<&String> = parts
        .iter()
        .filter(|(part, bytes)| {
            part.starts_with("xl/worksheets/sheet")
                && String::from_utf8_lossy(bytes).contains("tabSelected=\"1\"")
        })
        .map(|(part, _)| part)
        .collect();
    lines.push((
        "tabSelected".to_owned(),
        selected
            .iter()
            .map(|part| part.as_str())
            .collect::<Vec<_>>()
            .join(" "),
    ));
    for part in parts.keys().filter(|part| {
        ["worksheets/sheet", "tables/", "charts/", "drawings/drawing"]
            .iter()
            .any(|kind| part.contains(kind))
    }) {
        lines.push((format!("part {part}"), "present".to_owned()));
    }
    lines
}

/// Every internal relationship of a package names a part it holds, every
/// part has a content type, and the workbook opens again.
pub(crate) fn assert_valid(workbook: &Workbook, case: &str) {
    assert_valid_bytes(&workbook.to_bytes().unwrap(), case);
}

/// [`assert_valid`] on the bytes a workbook was already saved to.
pub(crate) fn assert_valid_bytes(bytes: &[u8], case: &str) {
    let parts = package_parts(bytes);
    let content_types = text_of(&parts, "[Content_Types].xml");
    for (name, data) in &parts {
        if let Some(owner) = name.strip_suffix(".rels") {
            let (directory, file) = owner.rsplit_once("_rels/").unwrap_or(("", owner));
            let text = String::from_utf8_lossy(data);
            for relationship in elements(&text, "Relationship") {
                let tag = relationship.split_once('|').unwrap().0;
                if attribute(tag, "TargetMode").as_deref() == Some("External") {
                    continue;
                }
                let target = attribute(tag, "Target").unwrap();
                if target.starts_with('#') {
                    continue;
                }
                let resolved = oxoffice_opc::OpcPackage::resolve_rel_target(
                    &format!("/{directory}{file}"),
                    &target,
                );
                assert!(
                    parts.contains_key(resolved.trim_start_matches('/')),
                    "{case}: {name} names {resolved}, which the package lacks"
                );
            }
        }
    }
    for name in parts.keys() {
        if name.ends_with(".xml") && !name.starts_with("[Content") && !name.ends_with(".rels") {
            assert!(
                content_types.contains(&format!("PartName=\"/{name}\"")),
                "{case}: {name} has no content type"
            );
        }
    }
    for part in content_types.split("PartName=\"/").skip(1) {
        let name = &part[..part.find('"').unwrap()];
        assert!(
            parts.contains_key(name),
            "{case}: an override for {name}, a part it lacks"
        );
    }
    Workbook::from_bytes(bytes).unwrap_or_else(|error| panic!("{case}: reopens: {error}"));
}

type Scenario = (&'static str, fn(&mut Workbook));

const SCENARIOS: &[Scenario] = &[
    ("rename Budget to Q1 budget", |workbook| {
        workbook.rename_sheet("Budget", "Q1 budget").unwrap()
    }),
    ("rename Ledger to Costs", |workbook| {
        workbook.rename_sheet("ledger", "Costs").unwrap()
    }),
    ("remove Budget", |workbook| {
        workbook.remove_sheet("Budget").unwrap()
    }),
    ("remove Ledger", |workbook| {
        workbook.remove_sheet("Ledger").unwrap()
    }),
    ("move Formats to 0", |workbook| {
        workbook.move_sheet("Formats", 0).unwrap()
    }),
    ("move Budget to 2", |workbook| {
        workbook.move_sheet("Budget", 2).unwrap()
    }),
    ("insert New at 0", |workbook| {
        workbook.insert_sheet("New", 0).unwrap();
    }),
    ("insert New at 2", |workbook| {
        workbook.insert_sheet("New", 2).unwrap();
    }),
    ("hide Budget", |workbook| {
        workbook
            .set_sheet_state("Budget", SheetState::Hidden)
            .unwrap()
    }),
];

#[test]
fn every_holder_of_a_reference_follows_the_sheet_it_names() {
    let table = include_str!("sheet-ops.tsv").replace("\r\n", "\n");
    let mut written = String::new();
    let start = holders(&budget());
    for (name, change) in SCENARIOS {
        let mut workbook = budget();
        change(&mut workbook);
        assert_valid(&workbook, name);
        // What differs from the budget as it starts: the holders that
        // changed, and those that are gone.
        let after = holders(&workbook);
        for (holder, text) in &after {
            if !start.contains(&(holder.clone(), text.clone())) {
                written.push_str(&format!("{name}\t{holder}\t{text}\n"));
            }
        }
        for (holder, _) in &start {
            if !after.iter().any(|(kept, _)| kept == holder) {
                written.push_str(&format!("{name}\t{holder}\t(gone)\n"));
            }
        }
    }
    if std::env::var_os("OXOFFICE_WRITE_TABLE").is_some() {
        std::fs::write(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/xlsx/sheet-ops.tsv"),
            &written,
        )
        .unwrap();
        return;
    }
    assert_eq!(written, table);
}

/// The sheets of a workbook with the stored formulas given, by sheet and cell.
fn with_formulas(names: &[&str], formulas: &[(&str, &str, &str)]) -> Workbook {
    let mut workbook = Workbook::with_sheet_names(names).unwrap();
    for (sheet, cell, formula) in formulas {
        workbook
            .sheet_mut(sheet)
            .unwrap()
            .set_formula(cell, formula, FormulaOptions::default())
            .unwrap();
    }
    workbook
}

fn formula(workbook: &Workbook, sheet: &str, cell: &str) -> String {
    workbook
        .sheet(sheet)
        .unwrap()
        .cell(cell)
        .unwrap()
        .stored_formula
        .unwrap()
}

#[test]
fn a_three_d_reference_follows_the_tabs_it_spans() {
    let months = ["Data", "Jan", "Feb", "Mar", "Dec"];
    let formulas = [
        ("Data", "A1", "SUM(Jan:Dec!B2)"),
        ("Data", "A2", "SUM(Feb:Mar!B2)"),
    ];
    // (what is done, the two formulas after it)
    type Case = (&'static str, fn(&mut Workbook), [&'static str; 2]);
    let cases: [Case; 8] = [
        (
            "remove Feb",
            |w| w.remove_sheet("Feb").unwrap(),
            ["SUM(Jan:Dec!B2)", "SUM(Mar!B2)"],
        ),
        (
            "remove Jan",
            |w| w.remove_sheet("Jan").unwrap(),
            ["SUM(Feb:Dec!B2)", "SUM(Feb:Mar!B2)"],
        ),
        (
            "remove Dec",
            |w| w.remove_sheet("Dec").unwrap(),
            ["SUM(Jan:Mar!B2)", "SUM(Feb:Mar!B2)"],
        ),
        (
            "remove Mar",
            |w| w.remove_sheet("Mar").unwrap(),
            ["SUM(Jan:Dec!B2)", "SUM(Feb!B2)"],
        ),
        (
            "rename Jan, Dec",
            |w| {
                w.rename_sheet("Jan", "Start").unwrap();
                w.rename_sheet("Dec", "End of year").unwrap();
            },
            ["SUM('Start:End of year'!B2)", "SUM(Feb:Mar!B2)"],
        ),
        // An end that crosses the other becomes its former neighbour (Q22).
        (
            "move Dec before Jan",
            |w| w.move_sheet("Dec", 1).unwrap(),
            ["SUM(Jan:Mar!B2)", "SUM(Feb:Mar!B2)"],
        ),
        (
            "insert Apr between",
            |w| {
                w.insert_sheet("Apr", 3).unwrap();
            },
            ["SUM(Jan:Dec!B2)", "SUM(Feb:Mar!B2)"],
        ),
        (
            "hide Feb",
            |w| w.set_sheet_state("Feb", SheetState::Hidden).unwrap(),
            ["SUM(Jan:Dec!B2)", "SUM(Feb:Mar!B2)"],
        ),
    ];
    for (case, change, expected) in cases {
        let mut workbook = with_formulas(&months, &formulas);
        change(&mut workbook);
        assert_valid(&workbook, case);
        let got = [
            formula(&workbook, "Data", "A1"),
            formula(&workbook, "Data", "A2"),
        ];
        assert_eq!(got, expected, "{case}");
    }
}

#[test]
fn a_change_reads_the_edits_a_sheet_holds_and_only_the_sheets_that_mention_the_sheet() {
    let mut workbook = with_formulas(
        &["Data", "Other", "Plain"],
        &[("Data", "A1", "Other!A1+1"), ("Plain", "A1", "Plain!B1+1")],
    );
    // A cell written and not saved yet, in the same row as the reference.
    let mut data = workbook.sheet_mut("Data").unwrap();
    data.set_formula("B1", "SUM(Other!A1:A3)", FormulaOptions::default())
        .unwrap();
    let before = parts_of(&workbook);
    workbook.rename_sheet("Other", "Other 2").unwrap();
    let after = parts_of(&workbook);
    assert_eq!(formula(&workbook, "Data", "A1"), "'Other 2'!A1+1");
    assert_eq!(formula(&workbook, "Data", "B1"), "SUM('Other 2'!A1:A3)");
    // The sheet that does not mention the other stays as it was, bytes.
    assert_eq!(
        before["xl/worksheets/sheet3.xml"],
        after["xl/worksheets/sheet3.xml"]
    );
    // The cells written afterwards go on top of what was rewritten.
    let mut data = workbook.sheet_mut("Data").unwrap();
    data.set_formula("C1", "'Other 2'!A1*2", FormulaOptions::default())
        .unwrap();
    assert_eq!(formula(&workbook, "Data", "A1"), "'Other 2'!A1+1");
    assert_valid(&workbook, "rename then write");
}

#[test]
fn a_shared_formula_is_rewritten_by_its_master() {
    let sheet = |formula: &str| {
        format!(
            r#"<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><f t="shared" ref="A1:A3" si="0">{formula}</f><v>1</v></c></row><row r="2"><c r="A2"><f t="shared" si="0"/><v>2</v></c></row><row r="3"><c r="A3"><f t="shared" si="0"/><v>3</v></c></row></sheetData></worksheet>"#
        )
    };
    let mut workbook = crate::support::workbook_with_sheets(
        &[
            &sheet("Sheet2!B1*2"),
            "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData/></worksheet>",
        ],
        false,
    );
    workbook.rename_sheet("Sheet2", "Costs").unwrap();
    let cells: Vec<String> = ["A1", "A2", "A3"]
        .iter()
        .map(|cell| formula(&workbook, "Sheet1", cell))
        .collect();
    assert_eq!(cells, ["Costs!B1*2", "Costs!B2*2", "Costs!B3*2"]);
    workbook.remove_sheet("Costs").unwrap();
    let cells: Vec<String> = ["A1", "A3"]
        .iter()
        .map(|cell| formula(&workbook, "Sheet1", cell))
        .collect();
    assert_eq!(cells, ["#REF!*2", "#REF!*2"]);
}

#[test]
fn what_cannot_be_done_is_refused_and_changes_nothing() {
    type Change = fn(&mut Workbook) -> oxoffice_xlsx::Result<()>;
    let cases: [(&str, Change, &str); 12] = [
        (
            "remove the only sheet",
            |w| w.remove_sheet("Only"),
            "cannot remove the last sheet",
        ),
        (
            "remove the only visible sheet",
            |w| w.remove_sheet("Data"),
            "cannot remove the last visible sheet",
        ),
        (
            "hide the only visible sheet",
            |w| w.set_sheet_state("Data", SheetState::Hidden),
            "cannot hide the last visible sheet",
        ),
        (
            "rename to another sheet's name",
            |w| w.rename_sheet("Data", "other"),
            "exists already",
        ),
        (
            "rename to a name Excel refuses",
            |w| w.rename_sheet("Data", "a/b"),
            "not a sheet name",
        ),
        (
            "rename to a name too long",
            |w| w.rename_sheet("Data", &"x".repeat(32)),
            "longer than 31",
        ),
        (
            "rename a sheet that is not there",
            |w| w.rename_sheet("Nope", "x"),
            "no sheet is named",
        ),
        (
            "move past the last tab",
            |w| w.move_sheet("Data", 2),
            "past the last tab",
        ),
        (
            "insert past the end",
            |w| w.insert_sheet("New", 3).map(|_| ()),
            "past the end",
        ),
        (
            "insert a name used",
            |w| w.insert_sheet("DATA", 0).map(|_| ()),
            "exists already",
        ),
        (
            "remove a sheet a custom view names",
            |w| w.remove_sheet("Other"),
            "customWorkbookView",
        ),
        (
            "rename a sheet a form control links",
            |w| w.rename_sheet("Data", "Moved"),
            "formControlPr",
        ),
    ];
    for (case, change, message) in cases {
        let mut workbook = match case {
            "remove the only sheet" => Workbook::with_sheet_names(&["Only"]).unwrap(),
            "remove the only visible sheet" | "hide the only visible sheet" => {
                let mut workbook = Workbook::with_sheet_names(&["Data", "Other"]).unwrap();
                workbook
                    .set_sheet_state("Other", SheetState::Hidden)
                    .unwrap();
                workbook
            }
            "remove a sheet a custom view names" => {
                let mut workbook = Workbook::with_sheet_names(&["Data", "Other"]).unwrap();
                let mut parts = package_parts(&workbook.to_bytes().unwrap());
                let book = text_of(&parts, "xl/workbook.xml").replacen(
                    "</workbook>",
                    r#"<customWorkbookViews><customWorkbookView name="v" guid="{00000000-0000-0000-0000-000000000000}" windowWidth="1" windowHeight="1" activeSheetId="2"/></customWorkbookViews></workbook>"#,
                    1,
                );
                parts.insert("xl/workbook.xml".to_owned(), book.into_bytes());
                workbook = reopened(&parts);
                workbook
            }
            "rename a sheet a form control links" => {
                let workbook = Workbook::with_sheet_names(&["Data", "Other"]).unwrap();
                let mut parts = package_parts(&workbook.to_bytes().unwrap());
                parts.insert(
                    "xl/ctrlProps/ctrlProp1.xml".to_owned(),
                    br#"<formControlPr xmlns="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" objectType="CheckBox" fmlaLink="Data!$A$1"/>"#.to_vec(),
                );
                let types = text_of(&parts, "[Content_Types].xml").replacen(
                    "</Types>",
                    r#"<Override PartName="/xl/ctrlProps/ctrlProp1.xml" ContentType="application/vnd.ms-excel.controlproperties+xml"/></Types>"#,
                    1,
                );
                parts.insert("[Content_Types].xml".to_owned(), types.into_bytes());
                reopened(&parts)
            }
            _ => Workbook::with_sheet_names(&["Data", "Other"]).unwrap(),
        };
        let before = workbook.to_bytes().unwrap();
        let error = change(&mut workbook).unwrap_err().to_string();
        assert!(error.contains(message), "{case}: {error}");
        assert_eq!(
            workbook.to_bytes().unwrap(),
            before,
            "{case}: changed something"
        );
    }
}

fn reopened(parts: &BTreeMap<String, Vec<u8>>) -> Workbook {
    let entries: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    Workbook::from_bytes(&zip_of(&entries)).unwrap()
}

#[test]
fn a_change_that_changes_nothing_leaves_the_workbook_as_it_was() {
    let mut workbook = Workbook::from_bytes(&corpus_bytes("excel/budget.xlsx")).unwrap();
    let before = workbook.to_bytes().unwrap();
    workbook.rename_sheet("Budget", "Budget").unwrap();
    workbook.move_sheet("Ledger", 1).unwrap();
    workbook
        .set_sheet_state("Formats", SheetState::Visible)
        .unwrap();
    assert_eq!(workbook.to_bytes().unwrap(), before);
}

// Oracle Q25 (Excel for Mac): a deleted sheet takes its drawing, VML, notes,
// threaded comments, table, form controls and the media only it used; the
// persons part stays. The pivot table and slicer case could not be made on the
// Mac: its rule (the pivot cache stays, a slicer refuses) is proposed.
#[test]
fn a_sheet_removed_takes_the_parts_only_it_used_and_keeps_the_others() {
    let mut workbook = budget();
    workbook.remove_sheet("Budget").unwrap();
    let parts = parts_of(&workbook);
    for gone in [
        "xl/charts/chart1.xml",
        "xl/drawings/drawing1.xml",
        "xl/media/image1.png",
        "xl/worksheets/_rels/sheet1.xml.rels",
    ] {
        assert!(!parts.contains_key(gone), "{gone}");
    }
    for kept in [
        "xl/tables/table1.xml",
        "xl/styles.xml",
        "xl/sharedStrings.xml",
    ] {
        assert!(parts.contains_key(kept), "{kept}");
    }
    assert!(!text_of(&parts, "[Content_Types].xml").contains("chart1"));
    assert!(!text_of(&parts, "xl/_rels/workbook.xml.rels").contains("worksheets/sheet1.xml"));
    assert_valid(&workbook, "remove Budget");
}

#[test]
fn a_renamed_table_sheet_keeps_its_table_and_a_removed_one_takes_it_with_its_references() {
    let mut workbook = budget();
    workbook.rename_sheet("Ledger", "Costs").unwrap();
    let parts = parts_of(&workbook);
    assert!(text_of(&parts, "xl/tables/table1.xml").contains(r#"name="Expenses""#));
    assert_eq!(formula(&workbook, "Summary", "A4"), "SUM(Expenses[Amount])");
    workbook.remove_sheet("Costs").unwrap();
    assert_eq!(formula(&workbook, "Summary", "A4"), "SUM(#REF!)");
    assert!(!parts_of(&workbook).contains_key("xl/tables/table1.xml"));
}

#[test]
fn every_corpus_workbook_stays_a_valid_package_through_each_sheet_change() {
    for file in crate::support::corpus_workbooks() {
        let original = Workbook::from_bytes(&file.bytes()).unwrap();
        let names: Vec<String> = original
            .sheets()
            .map(|sheet| sheet.name().to_owned())
            .collect();
        let last = names.len() - 1;
        let case = |change: &str| format!("{} {change}", file.path);
        let fresh = || Workbook::from_bytes(&file.bytes()).unwrap();

        let mut workbook = fresh();
        workbook.rename_sheet(&names[0], "Renamed sheet").unwrap();
        assert_valid(&workbook, &case("rename"));
        assert_eq!(workbook.sheet_at(0).unwrap().name(), "Renamed sheet");

        let mut workbook = fresh();
        workbook
            .insert_sheet("Inserted", 1.min(names.len()))
            .unwrap();
        assert_valid(&workbook, &case("insert"));
        assert_eq!(workbook.sheets().len(), names.len() + 1);

        if names.len() > 1 {
            let mut workbook = fresh();
            workbook.move_sheet(&names[last], 0).unwrap();
            assert_valid(&workbook, &case("move"));
            assert_eq!(workbook.sheet_at(0).unwrap().name(), names[last]);

            let mut workbook = fresh();
            match workbook.remove_sheet(&names[0]) {
                Ok(()) => {
                    assert_valid(&workbook, &case("remove"));
                    assert_eq!(workbook.sheets().len(), names.len() - 1);
                }
                Err(error) => assert!(error.to_string().contains("last visible"), "{error}"),
            }

            let mut workbook = fresh();
            if workbook
                .set_sheet_state(&names[0], SheetState::Hidden)
                .is_ok()
            {
                assert_valid(&workbook, &case("hide"));
                assert_eq!(workbook.sheet_at(0).unwrap().state(), SheetState::Hidden);
            }
        }
    }
}

#[test]
fn libreoffice_opens_every_sheet_change_and_computes_the_same_values() {
    let Some(soffice) = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|directory| directory.join("soffice"))
            .find(|candidate| candidate.is_file())
    }) else {
        eprintln!("skipped: soffice is not on the PATH");
        return;
    };
    let dir = std::env::temp_dir().join(format!("oxoffice-xlsx-sheet-ops-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (input, saved) = (dir.join("in"), dir.join("saved"));
    std::fs::create_dir_all(&input).unwrap();
    std::fs::create_dir_all(&saved).unwrap();
    let options = oxoffice_xlsx::SaveOptions {
        drop_cached_values: true,
        ..Default::default()
    };
    // The budget as it starts, and after each change.
    let mut cases: Vec<(String, Vec<String>)> = Vec::new();
    let mut paths = Vec::new();
    for (index, (name, change)) in
        std::iter::once(&("start", (|_: &mut Workbook| {}) as fn(&mut Workbook)))
            .chain(SCENARIOS.iter())
            .enumerate()
    {
        let mut workbook = budget();
        change(&mut workbook);
        let file = format!("case{index}.xlsx");
        std::fs::write(
            input.join(&file),
            workbook.to_bytes_with_options(options).unwrap(),
        )
        .unwrap();
        paths.push(input.join(&file));
        cases.push((
            (*name).to_owned(),
            workbook
                .sheets()
                .map(|sheet| sheet.name().to_owned())
                .collect(),
        ));
    }
    let status = std::process::Command::new(&soffice)
        .arg(format!(
            "-env:UserInstallation=file://{}",
            dir.join("profile").display()
        ))
        .args([
            "--headless",
            "--convert-to",
            "xlsx:Calc MS Excel 2007 XML",
            "--outdir",
        ])
        .arg(&saved)
        .args(&paths)
        .output()
        .expect("soffice runs");
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
    let value = |workbook: &Workbook| match workbook.sheet("Summary").map(|sheet| sheet.cell("A1"))
    {
        Some(Ok(cell)) => format!("{:?}", cell.value),
        _ => "no Summary".to_owned(),
    };
    let baseline = value(&Workbook::open(saved.join("case0.xlsx")).unwrap());
    assert!(
        baseline.starts_with("Number("),
        "LibreOffice computes {baseline}"
    );
    for (index, (name, sheets)) in cases.iter().enumerate() {
        let reread = Workbook::open(saved.join(format!("case{index}.xlsx")))
            .unwrap_or_else(|error| panic!("{name}: LibreOffice saved no workbook: {error}"));
        let names: Vec<String> = reread
            .sheets()
            .map(|sheet| sheet.name().to_owned())
            .collect();
        assert_eq!(&names, sheets, "{name}");
        // What a removal makes of a reference, an error, is not the value;
        // every other change leaves what the formula computes.
        if !name.starts_with("remove") {
            assert_eq!(value(&reread), baseline, "{name}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two sheets whose first holds a conditional format, a validation and a
/// hyperlink that read the second, and a link of a shape (a relationship).
fn linked() -> Workbook {
    let workbook = Workbook::with_sheet_names(&["Data", "Other"]).unwrap();
    let mut parts = package_parts(&workbook.to_bytes().unwrap());
    let sheet = text_of(&parts, "xl/worksheets/sheet1.xml").replacen(
        "<pageMargins",
        concat!(
            r#"<conditionalFormatting sqref="A1"><cfRule type="expression" priority="1"><formula>Other!$A$1&gt;0</formula></cfRule></conditionalFormatting>"#,
            r#"<dataValidations count="1"><dataValidation type="list" sqref="B1"><formula1>Other!$A$1:$A$5</formula1></dataValidation></dataValidations>"#,
            r#"<hyperlinks><hyperlink ref="C1" location="Other!A1"/></hyperlinks><pageMargins"#
        ),
        1,
    );
    parts.insert("xl/worksheets/sheet1.xml".to_owned(), sheet.into_bytes());
    parts.insert(
        "xl/worksheets/_rels/sheet1.xml.rels".to_owned(),
        br##"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="#Other!B2"/></Relationships>"##.to_vec(),
    );
    reopened(&parts)
}

#[test]
fn conditional_formats_validations_and_links_follow_a_rename_and_a_removal() {
    let read = |workbook: &Workbook| {
        let parts = parts_of(workbook);
        let sheet = text_of(&parts, "xl/worksheets/sheet1.xml");
        let find = |name: &str| {
            elements(&sheet, name)[0]
                .split_once('|')
                .unwrap()
                .1
                .to_owned()
        };
        let location = attribute(&elements(&sheet, "hyperlink")[0], "location").unwrap();
        let relationship = attribute(
            &elements(
                &text_of(&parts, "xl/worksheets/_rels/sheet1.xml.rels"),
                "Relationship",
            )[0],
            "Target",
        )
        .unwrap();
        [find("formula"), find("formula1"), location, relationship]
            .map(|text| text.replace("&apos;", "'").replace("&gt;", ">"))
    };
    let mut workbook = linked();
    workbook.rename_sheet("Other", "New name").unwrap();
    assert_eq!(
        read(&workbook),
        [
            "'New name'!$A$1>0",
            "'New name'!$A$1:$A$5",
            "'New name'!A1",
            "#'New name'!B2"
        ]
    );
    assert_valid(&workbook, "rename");
    let mut workbook = linked();
    workbook.remove_sheet("Other").unwrap();
    // A link to a sheet that is gone stays as Excel keeps it.
    assert_eq!(
        read(&workbook),
        ["#REF!>0", "#REF!", "Other!A1", "#Other!B2"]
    );
    assert_valid(&workbook, "remove");
}

/// A new workbook of `names` whose parts `edit` changes.
fn made(names: &[&str], edit: impl FnOnce(&mut BTreeMap<String, Vec<u8>>)) -> Workbook {
    let workbook = Workbook::with_sheet_names(names).unwrap();
    let mut parts = package_parts(&workbook.to_bytes().unwrap());
    edit(&mut parts);
    reopened(&parts)
}

/// Adds the part `name` of `content_type` to a package.
fn add_part(parts: &mut BTreeMap<String, Vec<u8>>, name: &str, content_type: &str, xml: &str) {
    parts.insert(name.to_owned(), xml.as_bytes().to_vec());
    let types = text_of(parts, "[Content_Types].xml").replacen(
        "</Types>",
        &format!(r#"<Override PartName="/{name}" ContentType="{content_type}"/></Types>"#),
        1,
    );
    parts.insert("[Content_Types].xml".to_owned(), types.into_bytes());
}

/// Edits the text of a part.
fn edit_text(parts: &mut BTreeMap<String, Vec<u8>>, part: &str, from: &str, to: &str) {
    let text = text_of(parts, part);
    assert!(text.contains(from), "{part} holds {from}");
    parts.insert(part.to_owned(), text.replacen(from, to, 1).into_bytes());
}

#[test]
fn a_part_of_a_kind_nobody_decided_about_refuses_a_change_that_reaches_it() {
    let activex = |reference: &str| {
        made(&["Data", "Other"], |parts| {
            add_part(
                parts,
                "xl/activeX/activeX1.xml",
                "application/vnd.ms-office.activeX+xml",
                &format!(r#"<ocx xmlns="urn:ax" LinkedCell="{reference}"/>"#),
            )
        })
    };
    for (case, change) in [
        (
            "rename",
            (|w: &mut Workbook| w.rename_sheet("Other", "New")) as fn(&mut Workbook) -> _,
        ),
        ("remove", |w| w.remove_sheet("Other")),
    ] {
        let mut workbook = activex("Other!A1");
        let before = workbook.to_bytes().unwrap();
        let error = change(&mut workbook).unwrap_err().to_string();
        assert!(error.contains("does not know"), "{case}: {error}");
        assert_eq!(workbook.to_bytes().unwrap(), before, "{case}");
        // A part that names another sheet is no reason.
        change(&mut activex("Data!A1")).unwrap();
    }
}

#[test]
fn removing_the_only_sheet_with_formulas_drops_the_calculation_chain() {
    let sheet = |cell: &str| {
        format!(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><f>{cell}</f><v>1</v></c></row></sheetData></worksheet>"#
        )
    };
    let plain = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/></worksheet>"#;
    let mut workbook = crate::support::workbook_with_sheets(&[&sheet("1+1"), plain], true);
    workbook.remove_sheet("Sheet1").unwrap();
    let parts = parts_of(&workbook);
    assert!(!parts.contains_key("xl/calcChain.xml"));
    assert!(text_of(&parts, "xl/workbook.xml").contains("fullCalcOnLoad"));
    assert!(!text_of(&parts, "[Content_Types].xml").contains("calcChain"));
}

#[test]
fn the_names_of_later_sheets_and_the_tabs_follow_a_removal() {
    let build = || {
        made(&["A", "B", "C", "D"], |parts| {
            edit_text(
                parts,
                "xl/workbook.xml",
                "</sheets>",
                r#"</sheets><definedNames><definedName name="OnA" localSheetId="0">A!$A$1</definedName><definedName name="OnC" localSheetId="2">C!$A$1</definedName><definedName name="OnD" localSheetId="3">D!$A$1</definedName></definedNames>"#,
            );
            edit_text(
                parts,
                "xl/workbook.xml",
                "<workbookView ",
                r#"<workbookView firstSheet="2" activeTab="2" "#,
            );
        })
    };
    let tabs = |workbook: &Workbook| {
        let book = text_of(&parts_of(workbook), "xl/workbook.xml");
        let view = elements(&book, "workbookView")[0].clone();
        let names: Vec<String> = elements(&book, "definedName")
            .iter()
            .map(|name| {
                format!(
                    "{}@{}",
                    attribute(name, "name").unwrap(),
                    attribute(name, "localSheetId").unwrap()
                )
            })
            .collect();
        (
            attribute(&view, "activeTab").unwrap_or_default(),
            attribute(&view, "firstSheet").unwrap_or_default(),
            names.join(" "),
        )
    };
    // B goes: the names of C and D move up a tab, the view with them.
    let mut workbook = build();
    workbook.remove_sheet("B").unwrap();
    assert_eq!(
        tabs(&workbook),
        ("1".into(), "1".into(), "OnA@0 OnC@1 OnD@2".into())
    );
    // C, in view, goes: the next visible sheet to the right takes the view (D)...
    let mut workbook = build();
    workbook.remove_sheet("C").unwrap();
    assert_eq!(
        tabs(&workbook),
        ("2".into(), "2".into(), "OnA@0 OnD@2".into())
    );
    assert_eq!(workbook.sheet_at(2).unwrap().name(), "D");
    // ...unless it is hidden: the sheet to the left does.
    let mut workbook = build();
    workbook.set_sheet_state("D", SheetState::Hidden).unwrap();
    workbook.remove_sheet("C").unwrap();
    assert_eq!(tabs(&workbook).0, "1");
}

#[test]
fn a_part_two_sheets_use_goes_with_the_last_of_them() {
    let mut workbook = made(&["Data", "Other", "Third"], |parts| {
        add_part(
            parts,
            "xl/drawings/drawing1.xml",
            "application/vnd.openxmlformats-officedocument.drawing+xml",
            "<wsDr/>",
        );
        for sheet in ["sheet1", "sheet2"] {
            parts.insert(
                format!("xl/worksheets/_rels/{sheet}.xml.rels"),
                br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing" Target="../drawings/drawing1.xml"/></Relationships>"#.to_vec(),
            );
        }
    });
    workbook.remove_sheet("Data").unwrap();
    assert!(parts_of(&workbook).contains_key("xl/drawings/drawing1.xml"));
    workbook.remove_sheet("Other").unwrap();
    assert!(!parts_of(&workbook).contains_key("xl/drawings/drawing1.xml"));
}

#[test]
fn a_slicer_of_a_table_of_the_removed_sheet_refuses_the_removal() {
    let mut workbook = made(&["Data", "Other"], |parts| {
        add_part(
            parts,
            "xl/tables/table1.xml",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml",
            r#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="5" name="T" displayName="T" ref="A1:A2"/>"#,
        );
        parts.insert(
            "xl/worksheets/_rels/sheet2.xml.rels".to_owned(),
            br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/table" Target="../tables/table1.xml"/></Relationships>"#.to_vec(),
        );
        add_part(
            parts,
            "xl/slicerCaches/slicerCache1.xml",
            "application/vnd.ms-excel.slicerCache+xml",
            r#"<slicerCacheDefinition xmlns="urn:s"><extLst><x15:tableSlicerCache xmlns:x15="urn:x15" tableId="5"/></extLst></slicerCacheDefinition>"#,
        );
    });
    let error = workbook.remove_sheet("Other").unwrap_err().to_string();
    assert!(error.contains("tableSlicerCache"), "{error}");
}

/// A workbook with a chartsheet after `Data`, `Jan` and `Dec`, and a 3D sum.
pub(crate) fn with_a_chartsheet() -> Workbook {
    let mut workbook = made(&["Data", "Jan", "Dec"], |parts| {
        add_part(
            parts,
            "xl/chartsheets/sheet1.xml",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.chartsheet+xml",
            r#"<chartsheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"/>"#,
        );
        edit_text(
            parts,
            "xl/_rels/workbook.xml.rels",
            "</Relationships>",
            r#"<Relationship Id="rId99" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chartsheet" Target="chartsheets/sheet1.xml"/></Relationships>"#,
        );
        edit_text(
            parts,
            "xl/workbook.xml",
            "</sheets>",
            r#"<sheet name="Chart" sheetId="9" r:id="rId99"/></sheets>"#,
        );
    });
    workbook
        .sheet_mut("Data")
        .unwrap()
        .set_formula("A1", "SUM(Jan:Dec!B2)", FormulaOptions::default())
        .unwrap();
    workbook
}

#[test]
fn a_chartsheet_is_not_moved_into_a_three_d_span() {
    let mut workbook = with_a_chartsheet();
    let before = workbook.to_bytes().unwrap();
    let error = workbook.move_sheet("Chart", 2).unwrap_err().to_string();
    assert!(error.contains("Jan:Dec"), "{error}");
    assert_eq!(workbook.to_bytes().unwrap(), before);
    // Next to the span, it is no part of it.
    workbook.move_sheet("Chart", 1).unwrap();
    workbook.move_sheet("Chart", 3).unwrap();
}
