//! The registry of holders (`holders.toml`) against the corpus: every part
//! of every workbook is of a kind the registry knows, and every value that
//! reads as a reference is an entry of it, so that no change leaves a
//! reference in a place nobody decided about.

use std::collections::BTreeSet;

use oxoffice_opc::OpcPackage;
use oxoffice_xlsx::Workbook;
use oxoffice_xlsx::holders::registry;
use oxoffice_xlsx_formula::{TokenKind, tokenize};
use quick_xml::events::Event;

use crate::support::{corpus_bytes, corpus_workbooks, package_parts, zip_of};

/// Whether a value is, or may be, a reference: it reads as a formula that
/// holds a cell, an area, rows, columns or a table reference.
fn reads_as_reference(value: &str) -> bool {
    // A GUID is not a reference; neither is a relationship id.
    value.len() < 4000
        && !value.starts_with('{')
        && !(value.starts_with("rId") && value[3..].bytes().all(|byte| byte.is_ascii_digit()))
        && tokenize(value).is_ok_and(|tokens| {
            tokens.iter().any(|token| {
                matches!(
                    token.kind,
                    TokenKind::Reference | TokenKind::StructuredReference
                )
            })
        })
}

/// The `(part kind, element, attribute)` of every value of a part that reads
/// as a reference.
fn candidates(xml: &[u8], kind: &str) -> BTreeSet<(String, String, Option<String>)> {
    let mut found = BTreeSet::new();
    let mut reader = quick_xml::Reader::from_reader(xml);
    let mut open: Vec<(String, String)> = Vec::new();
    loop {
        match reader.read_event().unwrap() {
            Event::Start(tag) | Event::Empty(tag) => {
                let local = String::from_utf8_lossy(tag.local_name().as_ref()).into_owned();
                for attribute in tag.attributes().flatten() {
                    let key = String::from_utf8_lossy(attribute.key.as_ref()).into_owned();
                    // A namespaced attribute is a relationship id, a revision id or
                    // an Ignorable list, never a cell or a formula.
                    if key.contains(':') {
                        continue;
                    }
                    let value = attribute
                        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                        .unwrap();
                    if reads_as_reference(&value) {
                        found.insert((kind.to_owned(), local.clone(), Some(key)));
                    }
                }
                open.push((local, String::new()));
            }
            Event::Text(text) => {
                if let Some((_, buffer)) = open.last_mut() {
                    buffer.push_str(&text.decode().unwrap());
                }
            }
            Event::End(_) => {
                let (local, text) = open.pop().unwrap();
                if reads_as_reference(text.trim()) && !text.trim().is_empty() {
                    found.insert((kind.to_owned(), local, None));
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    found
}

#[test]
fn every_reference_of_the_corpus_is_a_known_holder() {
    let registry = registry();
    let mut unknown_parts = BTreeSet::new();
    let mut missing = BTreeSet::new();
    let mut walked = 0;
    for file in corpus_workbooks() {
        let package =
            OpcPackage::from_reader(std::io::Cursor::new(corpus_bytes(&file.path))).unwrap();
        for (name, bytes) in &package.parts {
            let Some(content_type) = package.content_types.content_type_for(name) else {
                continue;
            };
            if !(name.ends_with(".xml") || name.ends_with(".vml")) {
                continue;
            }
            let Some(kind) = registry.kind_of(content_type) else {
                unknown_parts.insert(format!("{content_type} ({})", file.path));
                continue;
            };
            if kind == "none" {
                continue;
            }
            // VML is not always well-formed XML: its formulas are read by
            // the sheet operations leniently, and listed by name here.
            if kind == "vmlDrawing" {
                continue;
            }
            walked += 1;
            for (kind, element, attribute) in candidates(bytes, kind) {
                let known = registry
                    .holders_of(&kind)
                    .any(|holder| holder.element == element && holder.attribute == attribute);
                if !known {
                    missing.insert(format!(
                        "part = \"{kind}\"  element = \"{element}\"  attr = {attribute:?}"
                    ));
                }
            }
        }
    }
    assert!(walked > 50, "the walk read {walked} parts");
    assert!(
        unknown_parts.is_empty(),
        "parts of a kind holders.toml does not know:\n{}",
        unknown_parts.into_iter().collect::<Vec<_>>().join("\n")
    );
    assert!(
        missing.is_empty(),
        "values that read as a reference and are no holder of holders.toml:\n{}",
        missing.into_iter().collect::<Vec<_>>().join("\n")
    );
}

/// The value a holder of this kind of value reads when the sheet is `Other`.
fn value_of(holds: oxoffice_xlsx::holders::Holds) -> &'static str {
    use oxoffice_xlsx::holders::Holds;
    match holds {
        Holds::Formula => "Other!$A$1",
        Holds::Location => "Other!A1",
        Holds::SheetName => "Other",
        Holds::SheetId => "2",
        Holds::PivotSource => "[Book1.xlsx]Other!PivotTable1",
        other => panic!("{other:?} has no case"),
    }
}

/// A workbook of `Data` and `Other` with `snippet` in a part of `kind`.
fn with_snippet(kind: &str, snippet: &str) -> Workbook {
    let workbook = Workbook::with_sheet_names(&["Data", "Other"]).unwrap();
    let mut parts = package_parts(&workbook.to_bytes().unwrap());
    let text = |parts: &std::collections::BTreeMap<String, Vec<u8>>, part: &str| {
        String::from_utf8(parts[part].clone()).unwrap()
    };
    match kind {
        "worksheet" => {
            let sheet = text(&parts, "xl/worksheets/sheet1.xml");
            let sheet = if snippet.starts_with("<sheetData") {
                sheet.replace("<sheetData/>", snippet)
            } else {
                sheet.replace("</worksheet>", &format!("{snippet}</worksheet>"))
            };
            parts.insert("xl/worksheets/sheet1.xml".to_owned(), sheet.into_bytes());
        }
        "workbook" => {
            let book = text(&parts, "xl/workbook.xml")
                .replace("</workbook>", &format!("{snippet}</workbook>"));
            parts.insert("xl/workbook.xml".to_owned(), book.into_bytes());
        }
        kind => {
            let content_type = &oxoffice_xlsx::holders::registry()
                .parts
                .iter()
                .find(|part| part.kind == kind)
                .unwrap()
                .content_types[0];
            let part = "xl/test/part1.xml";
            parts.insert(
                part.to_owned(),
                format!("<root>{snippet}</root>").into_bytes(),
            );
            let types = text(&parts, "[Content_Types].xml").replacen(
                "</Types>",
                &format!(r#"<Override PartName="/{part}" ContentType="{content_type}"/></Types>"#),
                1,
            );
            parts.insert("[Content_Types].xml".to_owned(), types.into_bytes());
        }
    }
    let entries: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    Workbook::from_bytes(&zip_of(&entries)).unwrap()
}

/// One snippet per holder of the registry, through a rename and a removal.
#[test]
fn every_holder_follows_a_rename_and_a_removal_as_its_entry_says() {
    use oxoffice_xlsx::holders::{Action, Holds};
    let registry = registry();
    let mut covered = BTreeSet::new();
    for line in include_str!("holder-cases.tsv")
        .lines()
        .filter(|line| !line.starts_with('#'))
    {
        let [kind, element, attribute, snippet, renamed, removed] =
            line.split('\t').collect::<Vec<_>>()[..]
        else {
            panic!("{line}");
        };
        let attribute = (attribute != "-").then(|| attribute.to_owned());
        let holder = registry
            .holders_of(kind)
            .find(|holder| holder.element == element && holder.attribute == attribute)
            .unwrap_or_else(|| panic!("no holder for {line}"));
        covered.insert((kind.to_owned(), element.to_owned(), attribute));
        let value = value_of(holder.holds);
        let before = snippet.replace('@', value);
        for (change, expected) in [("rename", renamed), ("remove", removed)] {
            let mut workbook = with_snippet(kind, &before);
            let result = match change {
                "rename" => workbook.rename_sheet("Other", "New name"),
                _ => workbook.remove_sheet("Other"),
            };
            let case = format!("{kind}/{element}@{:?} {change}", holder.attribute);
            if expected == "refused" {
                let error = result.expect_err(&case).to_string();
                assert!(error.contains("cannot"), "{case}: {error}");
                continue;
            }
            result.unwrap_or_else(|error| panic!("{case}: {error}"));
            let new = if expected == "=" { value } else { expected };
            let after = snippet.replace('@', new);
            let parts = package_parts(&workbook.to_bytes().unwrap());
            let part = match kind {
                "worksheet" => "xl/worksheets/sheet1.xml",
                "workbook" => "xl/workbook.xml",
                _ => "xl/test/part1.xml",
            };
            let text = String::from_utf8(parts[part].clone())
                .unwrap()
                .replace("&apos;", "'")
                .replace("&gt;", ">");
            // A formula the removal turned to #REF! is calculated: its
            // cached value follows (see the calculation's own tests).
            let text = text.replace(r#" t="e""#, "").replace("<v>#REF!</v>", "");
            assert!(text.contains(&after), "{case}: {after} is not in {text}");
        }
    }
    // Every entry that rewrites a text or refuses has its case.
    for holder in &registry.holders {
        let handled = matches!(
            holder.holds,
            Holds::Formula
                | Holds::Location
                | Holds::SheetName
                | Holds::SheetId
                | Holds::PivotSource
        ) && [holder.rename, holder.remove]
            .iter()
            .any(|action| matches!(action, Action::Rewritten | Action::Refuses));
        let modelled = holder.part == "relationship"
            || (holder.part == "workbook" && holder.element != "customWorkbookView");
        if handled && !modelled {
            let key = (
                holder.part.clone(),
                holder.element.clone(),
                holder.attribute.clone(),
            );
            assert!(
                covered.contains(&key),
                "no case for {key:?} in holder-cases.tsv"
            );
        }
    }
}

/// The holders only a related part reaches (a note, a shape, a pivot table's
/// location, the changed sheet's own table, panes and breaks, column spans,
/// links of shapes): `rows-columns.tsv` and the corpus tests cover them.
const GRID_COVERED_ELSEWHERE: [(&str, &str); 22] = [
    ("comments", "comment"),
    ("threadedComments", "threadedComment"),
    ("vmlDrawing", "Row"),
    ("vmlDrawing", "Column"),
    ("vmlDrawing", "Anchor"),
    ("drawing", "col"),
    ("drawing", "row"),
    ("pivotTable", "location"),
    ("table", "table"),
    ("table", "autoFilter"),
    ("table", "sortState"),
    ("table", "sortCondition"),
    ("table", "tableColumn"),
    ("worksheet", "pane"),
    ("worksheet", "dimension"),
    ("worksheet", "col"),
    ("worksheet", "row"),
    ("worksheet", "brk"),
    ("relationship", "Relationship"),
    ("worksheet", "sheetView"),
    ("worksheet", "selection"),
    ("workbook", "workbookView"),
];

/// One snippet per holder that a change of rows or columns rewrites, through
/// an insertion and a deletion of the second row (column).
#[test]
fn every_holder_follows_inserted_and_deleted_rows_and_columns_as_its_entry_says() {
    use oxoffice_xlsx::holders::Action;
    let registry = registry();
    let mut covered = BTreeSet::new();
    for line in include_str!("holder-grid-cases.tsv")
        .lines()
        .filter(|line| !line.starts_with('#'))
    {
        let [
            kind,
            element,
            attribute,
            sheet,
            axis,
            snippet,
            inserted,
            deleted,
        ] = line.split('\t').collect::<Vec<_>>()[..]
        else {
            panic!("{line}");
        };
        let attribute = (attribute != "-").then(|| attribute.to_owned());
        assert!(
            registry
                .holders_of(kind)
                .any(|holder| holder.element == element && holder.attribute == attribute),
            "no holder for {line}"
        );
        covered.insert((kind.to_owned(), element.to_owned(), attribute.clone()));
        for (change, expected) in [("insert", inserted), ("delete", deleted)] {
            let mut workbook = with_snippet(kind, snippet);
            let mut target = workbook.sheet_mut(sheet).unwrap();
            let result = match (change, axis) {
                ("insert", "rows") => target.insert_rows("2"),
                ("delete", "rows") => target.delete_rows("2"),
                ("insert", _) => target.insert_columns("B"),
                _ => target.delete_columns("B"),
            };
            let case = format!("{kind}/{element}@{attribute:?} {change} {axis}");
            if expected == "refused" {
                let error = result.expect_err(&case).to_string();
                assert!(error.contains("cannot"), "{case}: {error}");
                continue;
            }
            result.unwrap_or_else(|error| panic!("{case}: {error}"));
            let parts = package_parts(&workbook.to_bytes().unwrap());
            let part = match kind {
                "worksheet" => "xl/worksheets/sheet1.xml",
                "workbook" => "xl/workbook.xml",
                _ => "xl/test/part1.xml",
            };
            let text = String::from_utf8(parts[part].clone())
                .unwrap()
                .replace("&apos;", "'")
                .replace("&gt;", ">");
            assert!(
                text.contains(expected),
                "{case}: {expected} is not in {text}"
            );
        }
    }
    for holder in &registry.holders {
        let changes = |action: Action| {
            matches!(
                action,
                Action::Rewritten | Action::Removed | Action::Refuses
            )
        };
        if !(changes(holder.rows) || changes(holder.columns)) {
            continue;
        }
        let key = (
            holder.part.clone(),
            holder.element.clone(),
            holder.attribute.clone(),
        );
        assert!(
            covered.contains(&key)
                || GRID_COVERED_ELSEWHERE
                    .iter()
                    .any(|(part, element)| *part == key.0 && *element == key.1),
            "no case for {key:?} in holder-grid-cases.tsv"
        );
    }
}
