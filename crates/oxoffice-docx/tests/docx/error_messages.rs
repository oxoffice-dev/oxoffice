//! Errors that name what to act on: the file as given, the text a counted
//! replacement missed by one character, the bookmark a table of contents
//! cannot place, the read budget a hostile part exceeds.

use oxoffice_docx::Document;

use crate::support::{doc_with, doc_with_body, docx_with_body};

/// Whether `message` names `path` and says it is not there, in the wording of
/// the platform (Unix: no such file; Windows: cannot find the path or file).
fn names_missing(message: &str, path: &str) -> bool {
    message.contains(&format!("{path}: "))
        && (message.contains("No such file") || message.contains("cannot find"))
}

#[test]
fn a_counted_replacement_names_the_look_alike_character_it_missed() {
    let nbsp = "\u{00a0}";
    for (held, searched, character, offset, name) in [
        (
            "ratio 0.84\u{00a0}in",
            "0.84 in",
            "U+00A0",
            10,
            "no-break space",
        ),
        (
            "ratio 0.84\u{202f}in",
            "0.84 in",
            "U+202F",
            10,
            "narrow no-break space",
        ),
        (
            "say \u{201c}hi\u{201d}",
            "say \"hi\"",
            "U+201C",
            4,
            "curly double quote",
        ),
        ("it\u{2019}s", "it's", "U+2019", 2, "curly single quote"),
        ("a\u{2013}b", "a-b", "U+2013", 1, "dash"),
        ("a\u{2212}b", "a-b", "U+2212", 1, "minus sign"),
        ("co\u{00ad}operate", "cooperate", "U+00AD", 2, "soft hyphen"),
        (
            "zero\u{200b}width",
            "zerowidth",
            "U+200B",
            4,
            "zero-width space",
        ),
    ] {
        let mut doc = doc_with(&["first", held]);
        let error = doc
            .try_replace_all_expected(&[(searched, "x", Some(1))])
            .unwrap()
            .unwrap_err()
            .to_string();
        let said = format!("holds it with {character} ({name}) at offset {offset}");
        assert!(error.contains(&said), "{held:?}: {error}");
    }
    // The searched text holding the look-alike, not the document.
    let mut doc = doc_with(&["ratio 0.84 in"]);
    let error = doc
        .try_replace_all_expected(&[(&format!("0.84{nbsp}in"), "x", Some(1))])
        .unwrap()
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("where the text searched for has U+00A0"),
        "{error}"
    );
    // Nothing near, and a count that was reached or exceeded: nothing said.
    let mut doc = doc_with(&["plain text", "plain text"]);
    for (searched, expected) in [("absent", 1), ("plain", 3)] {
        let error = doc
            .try_replace_all_expected(&[(searched, "x", Some(expected))])
            .unwrap()
            .unwrap_err()
            .to_string();
        assert!(!error.contains("but for one character"), "{error}");
    }
}

#[test]
fn a_near_miss_names_its_place_in_words() {
    let mut doc = doc_with(&["first", "second"]);
    {
        let mut table = doc.add_table(2, 3);
        table.cell(1, 2).unwrap().set_text("cell\u{00a0}text");
    }
    doc.add_paragraph("after the table");
    doc.set_header("head\u{00a0}line");
    let id = doc.add_footnote("note\u{00a0}text");
    doc.paragraph_mut(1).unwrap().add_footnote_ref(id);
    for (searched, place) in [
        (
            "cell text",
            "table 0 row 1 cell 2 paragraph 0 holds it with U+00A0",
        ),
        ("head line", "header 1 paragraph 0 holds it with U+00A0"),
        (
            "note text",
            &format!("footnote {id} paragraph 0 holds it with U+00A0"),
        ),
    ] {
        let error = doc
            .try_replace_all_expected(&[(searched, "x", Some(1))])
            .unwrap()
            .unwrap_err()
            .to_string();
        assert!(error.contains(place), "{searched}: {error}");
    }
    let mut doc = doc_with(&["first", "second", "ratio 0.84\u{00a0}in"]);
    let error = doc
        .try_replace_all_expected(&[("0.84 in", "x", Some(1))])
        .unwrap()
        .unwrap_err()
        .to_string();
    assert!(error.contains("body paragraph 2 holds it"), "{error}");
}

const BOOKMARK_END: &str = r#"<w:bookmarkEnd w:id="4242"/>"#;
const BOOKMARK_START: &str = r#"<w:bookmarkStart w:id="4243" w:name="lonely"/>"#;

#[test]
fn a_stray_bookmark_is_a_finding_and_a_table_of_contents_rebuild_leaves_it() {
    let toc = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-3" \h </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r></w:p>"#;
    let end = r#"<w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;
    let heading =
        r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Intro</w:t></w:r></w:p>"#;
    // Outside the result a rebuild rewrites: left alone, and reported.
    for (case, stray, finding) in [
        (
            "an end",
            BOOKMARK_END,
            "bookmark end with id 4242 in paragraph 3 has no start",
        ),
        (
            "a start",
            BOOKMARK_START,
            "bookmark start \"lonely\" (id 4243) in paragraph 3 has no end",
        ),
    ] {
        let body = format!("{toc}{end}{heading}<w:p><w:r><w:t>Text</w:t></w:r>{stray}</w:p>");
        let mut doc = doc_with_body(&body);
        let report = doc.validate().unwrap();
        assert!(
            report.findings.iter().any(|f| f.message.contains(finding)),
            "{case}: {report:?}"
        );
        assert_eq!(doc.rebuild_toc().unwrap().entry_count, 1, "{case}");
        let mut saved = Document::from_bytes(&doc.to_bytes().unwrap()).unwrap();
        let xml = String::from_utf8(
            oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(saved.to_bytes().unwrap()))
                .unwrap()
                .get_part("/word/document.xml")
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(xml.contains(stray), "{case}: the stray bookmark stays");
    }
    // Inside the result: a rebuild would have to move it, so it names it.
    for (case, stray, said) in [
        (
            "an end",
            BOOKMARK_END,
            "end of a bookmark with id 4242 and no start",
        ),
        (
            "a start",
            BOOKMARK_START,
            "start of bookmark lonely (id 4243)",
        ),
    ] {
        let body = format!("{toc}<w:p><w:r><w:t>old</w:t></w:r>{stray}</w:p>{end}{heading}");
        let mut doc = doc_with_body(&body);
        let error = doc.rebuild_toc().unwrap_err().to_string();
        assert!(
            error.contains(said) && error.contains("paragraph 1"),
            "{case}: {error}"
        );
    }
}

// The corpus walk is `corpus::every_document_of_the_corpus_passes_every_corpus_check`.
#[test]
fn the_form_field_pattern_of_libreoffice_next_to_a_real_stray_names_only_the_stray() {
    // The same pattern next to a real stray: only the stray is named.
    let body = format!(
        r#"<w:p><w:bookmarkStart w:id="4" w:name="Field"/><w:bookmarkStart w:id="5" w:name="Field"/><w:bookmarkEnd w:id="5"/></w:p><w:p>{BOOKMARK_START}</w:p>"#
    );
    let report = doc_with_body(&body).validate().unwrap();
    let said: Vec<_> = report
        .findings
        .iter()
        .filter(|f| f.message.contains("bookmark start"))
        .map(|f| f.message.as_str())
        .collect();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("lonely"), "{said:?}");
}

/// An id that is no whole number is refused, naming the element and the
/// value, never read as zero or left out with the text it holds.
#[test]
fn an_id_that_is_not_a_whole_number_is_refused_with_its_element_and_value() {
    let rows = [
        (
            r#"<w:p><w:ins w:id="abc" w:author="A"><w:r><w:t>x</w:t></w:r></w:ins></w:p>"#,
            r#"<w:ins> w:id="abc""#,
        ),
        (
            r#"<w:p><w:r><w:footnoteReference w:id="99999999999"/></w:r></w:p>"#,
            r#"<w:footnoteReference> w:id="99999999999""#,
        ),
        (
            r#"<w:p><w:bookmarkStart w:id="x1" w:name="b"/><w:r><w:t>x</w:t></w:r></w:p>"#,
            r#"<w:bookmarkStart> w:id="x1""#,
        ),
        (
            r#"<w:p><w:commentRangeStart w:id="c"/><w:r><w:t>x</w:t></w:r></w:p>"#,
            r#"<w:commentRangeStart> w:id="c""#,
        ),
    ];
    for (body, expected) in rows {
        let error = Document::from_bytes(&crate::support::docx_with_body(body))
            .err()
            .unwrap_or_else(|| panic!("{expected} is refused"))
            .to_string();
        assert!(error.contains(expected), "{expected}: {error}");
    }
}

#[test]
fn a_document_past_the_read_budget_is_refused_by_name_before_it_is_read() {
    let blocks = "more than 1000000 Word paragraphs, tables, rows and cells";
    let paragraphs = |count: usize| {
        format!(
            r#"<w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">{}</w:hdr>"#,
            "<w:p/>".repeat(count)
        )
    };
    // (body, extra parts). The limits themselves are tested on
    // the count, in `read_budget.rs`.
    let rows = [
        // A header alone past the budget.
        (
            String::new(),
            vec![("/word/header9.xml", paragraphs(1_000_001))],
        ),
        // Each part under the budget, the parts together past it.
        (
            "<w:p/>".repeat(400_000),
            vec![
                ("/word/header8.xml", paragraphs(400_000)),
                ("/word/header9.xml", paragraphs(400_000)),
            ],
        ),
    ];
    for (body, parts) in rows {
        let mut package =
            oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(docx_with_body(&body)))
                .expect("package opens");
        for (name, xml) in parts {
            package.set_part(name, xml.into_bytes());
        }
        let mut bytes = std::io::Cursor::new(Vec::new());
        package.write_to(&mut bytes).expect("package writes");
        let error = Document::from_bytes(&bytes.into_inner())
            .err()
            .expect("a document past the budget is refused")
            .to_string();
        assert!(
            error.contains(blocks) && error.contains("read limit"),
            "{error}"
        );
    }
}

mod system {
    use super::*;

    #[test]
    fn a_file_that_cannot_be_read_or_written_is_named_by_the_path_as_given() {
        let missing = Document::open("missing/never.docx")
            .err()
            .unwrap()
            .to_string();
        assert!(names_missing(&missing, "missing/never.docx"), "{missing}");
        let missing = Document::open_markdown("missing/never.md")
            .err()
            .unwrap()
            .to_string();
        assert!(names_missing(&missing, "missing/never.md"), "{missing}");
        let saved = doc_with(&["a"])
            .save("missing/out.docx")
            .unwrap_err()
            .to_string();
        assert!(names_missing(&saved, "missing/out.docx"), "{saved}");
    }
}
