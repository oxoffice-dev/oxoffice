//! The text of a range, a section or a search by body index, and the outline,
//! on a body with a table and a block content control.

use oxoffice_docx::{Document, TextSelect};

use crate::support::doc_with_body;

fn paragraph(style: Option<&str>, text: &str) -> String {
    let style = style.map_or(String::new(), |id| {
        format!(r#"<w:pPr><w:pStyle w:val="{id}"/></w:pPr>"#)
    });
    format!("<w:p>{style}<w:r><w:t>{text}</w:t></w:r></w:p>")
}

/// Body indexes 0-10: Alpha (H1), one, Sub (H2), two needle, a table,
/// Beta (H1), three, a control holding the H2 "In control", four, alpha (H1),
/// five.
fn document() -> Document {
    let table = concat!(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/><w:gridCol w:w="4000"/></w:tblGrid>"#,
        r#"<w:tr><w:tc><w:p><w:r><w:t>x</w:t></w:r></w:p></w:tc>"#,
        r#"<w:tc><w:p><w:r><w:t>y needle</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
    );
    doc_with_body(&[
        paragraph(Some("Heading1"), "Alpha"),
        paragraph(None, "one"),
        paragraph(Some("Heading2"), "Sub"),
        paragraph(None, "two needle"),
        table.to_owned(),
        paragraph(Some("Heading1"), "Beta"),
        paragraph(None, "three"),
        format!(
            r#"<w:sdt><w:sdtPr><w:id w:val="7"/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>"#,
            paragraph(Some("Heading2"), "In control")
        ),
        paragraph(None, "four"),
        paragraph(Some("Heading1"), "alpha"),
        paragraph(None, "five"),
    ]
    .concat())
}

fn texts(doc: &Document, select: &TextSelect<'_>) -> Vec<String> {
    let selection = doc.select_text(select).unwrap();
    selection
        .lines
        .iter()
        .map(|line| line.text.clone())
        .collect()
}

#[test]
fn the_lines_of_the_body_are_the_text_of_the_document() {
    let doc = document();
    let lines = doc.body_lines();
    let printed = lines
        .iter()
        .map(|line| format!("{}\n", line.text))
        .collect::<String>();
    assert_eq!(printed, doc.text());
    let kinds = lines
        .iter()
        .map(|line| line.kind.name())
        .collect::<Vec<_>>();
    assert_eq!(kinds[4], "table");
    assert_eq!(kinds[7], "content-control");
    assert_eq!(lines[4].text, "x\ty needle\t");
    assert_eq!(lines[2].style.as_deref(), Some("Heading2"));
}

#[test]
fn a_section_runs_to_the_next_heading_of_its_level_or_higher() {
    let doc = document();
    // (heading, last index): a subsection stops at the next H1, an H1 holds
    // the H2 of a control.
    for (heading, range) in [
        ("Alpha", (0, 4)),
        ("Sub", (2, 4)),
        ("Beta", (5, 8)),
        ("alpha", (9, 10)),
        ("in CONTROL", (7, 8)),
    ] {
        let (_, found) = doc.section_range(heading).unwrap();
        assert_eq!(found, range, "{heading}");
    }
}

#[test]
fn a_section_that_matches_no_heading_or_several_is_refused_with_the_candidates() {
    let doc = document();
    let none = doc.section_range("Gamma").unwrap_err().to_string();
    assert!(
        none.contains("[0 L1] Alpha") && none.contains("[7 L2] In control"),
        "{none}"
    );
    let near = doc.section_range("contr").unwrap_err().to_string();
    assert!(
        near.contains("contain it") && !near.contains("Alpha"),
        "{near}"
    );
    // `ALPHA` is exactly neither, and case-insensitively both.
    let several = doc.section_range("ALPHA").unwrap_err().to_string();
    assert!(
        several.contains("2 headings") && several.contains("[9 L1] alpha"),
        "{several}"
    );
}

#[test]
fn filters_combine_and_a_search_reads_the_cells_of_a_table() {
    let doc = document();
    let select = |range, section, grep, context| TextSelect {
        range,
        section,
        grep,
        context,
        ..TextSelect::default()
    };
    assert_eq!(
        texts(&doc, &select(Some((3, 4)), None, None, 0)),
        ["two needle", "x\ty needle\t"]
    );
    // A last index past the body is cut to it.
    assert_eq!(
        texts(&doc, &select(Some((10, 99)), None, None, 0)),
        ["five"]
    );
    // A search inside a section: "Beta" holds no "needle".
    assert_eq!(
        texts(&doc, &select(None, Some("Alpha"), Some("needle"), 0)).len(),
        2
    );
    assert!(texts(&doc, &select(None, Some("Beta"), Some("needle"), 0)).is_empty());
    // Context: the matches 3 and 4 touch and merge, the window stops at the
    // region.
    let merged = doc
        .select_text(&select(None, None, Some("needle"), 1))
        .unwrap();
    assert_eq!(merged.matches, [3, 4]);
    assert_eq!(merged.groups, [(2, 5)]);
    // Matches next to each other touch and merge even without context.
    let touching = doc
        .select_text(&select(None, None, Some("needle"), 0))
        .unwrap();
    assert_eq!(touching.groups, [(3, 4)]);
    let apart = doc
        .select_text(&select(None, None, Some("one"), 0))
        .unwrap();
    assert_eq!(apart.groups, [(1, 1)]);
    let two = doc.select_text(&select(None, None, Some("e"), 0)).unwrap();
    assert!(two.groups.len() > 1, "{:?}", two.groups);
    let clamped = doc
        .select_text(&select(Some((1, 3)), None, Some("one"), 5))
        .unwrap();
    assert_eq!(clamped.groups, [(1, 3)]);
    assert!(
        doc.select_text(&select(Some((11, 12)), None, None, 0))
            .is_err()
    );
    assert!(
        doc.select_text(&select(Some((4, 2)), None, None, 0))
            .is_err()
    );
    assert!(doc.select_text(&select(None, None, Some(""), 0)).is_err());
    // A range and a section that do not meet read nothing.
    let none = doc
        .select_text(&select(Some((9, 10)), Some("Beta"), None, 0))
        .unwrap();
    assert!(none.region.is_none() && none.lines.is_empty());
}

#[test]
fn an_outline_lists_the_headings_with_their_pages_and_takes_the_same_filters() {
    let doc = document();
    let all = doc.outline(&TextSelect::default(), true).unwrap();
    let listed = all
        .iter()
        .map(|entry| (entry.body_index, entry.level, entry.text.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        listed,
        [
            (0, 1, "Alpha"),
            (2, 2, "Sub"),
            (5, 1, "Beta"),
            (7, 2, "In control"),
            (9, 1, "alpha")
        ]
    );
    assert!(
        all.iter()
            .all(|entry| entry.page == Some(1) || entry.body_index == 7),
        "{all:?}"
    );
    assert!(
        doc.outline(&TextSelect::default(), false)
            .unwrap()
            .iter()
            .all(|e| e.page.is_none())
    );
    let beta = TextSelect {
        section: Some("Beta"),
        ..TextSelect::default()
    };
    assert_eq!(doc.outline(&beta, false).unwrap().len(), 2);
    let grep = TextSelect {
        grep: Some("sub"),
        ignore_case: true,
        ..TextSelect::default()
    };
    let found = doc.outline(&grep, false).unwrap();
    assert_eq!(
        found.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(),
        ["Sub"]
    );
}

#[test]
fn an_outline_search_reads_the_heading_and_a_heading_in_a_control_has_its_page() {
    let doc = doc_with_body(&[
        paragraph(Some("Heading1"), "Top"),
        format!(
            r#"<w:sdt><w:sdtPr><w:id w:val="7"/></w:sdtPr><w:sdtContent>{}{}</w:sdtContent></w:sdt>"#,
            paragraph(Some("Heading2"), "In control"),
            paragraph(None, "ctl text")
        ),
    ]
    .concat());
    let search = |grep| TextSelect {
        grep: Some(grep),
        ..TextSelect::default()
    };
    // "text" is in the control's other paragraph, not in a heading.
    assert!(doc.outline(&search("text"), false).unwrap().is_empty());
    assert_eq!(doc.outline(&search("control"), false).unwrap().len(), 1);
    let all = doc.outline(&TextSelect::default(), true).unwrap();
    assert_eq!(
        all.iter().map(|e| e.page).collect::<Vec<_>>(),
        [Some(1), Some(1)]
    );
}

#[test]
fn a_paragraph_with_a_deleted_mark_is_read_by_any_index_it_spans() {
    let deleted = r#"<w:p><w:pPr><w:rPr><w:del w:id="1" w:author="a" w:date="2020-01-01T00:00:00Z"/></w:rPr></w:pPr><w:r><w:t>a0</w:t></w:r></w:p>"#;
    let doc = doc_with_body(&[deleted.to_owned(), paragraph(None, "Dup")].concat());
    for range in [(0, 0), (1, 1), (0, 1)] {
        let select = TextSelect {
            range: Some(range),
            ..TextSelect::default()
        };
        assert_eq!(texts(&doc, &select), ["a0Dup"], "{range:?}");
    }
}
