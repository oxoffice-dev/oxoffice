//! Errors that name what to act on: the file as given, the text a counted
//! replacement missed by one character, the bookmark a table of contents
//! cannot place.

use oxoffice_docx::Document;

use crate::support::{doc_with, doc_with_body};

#[test]
fn a_file_that_cannot_be_read_or_written_is_named_by_the_path_as_given() {
    let missing = Document::open("missing/never.docx")
        .err()
        .unwrap()
        .to_string();
    assert!(
        missing.contains("missing/never.docx: No such file"),
        "{missing}"
    );
    let missing = Document::open_markdown("missing/never.md")
        .err()
        .unwrap()
        .to_string();
    assert!(
        missing.contains("missing/never.md: No such file"),
        "{missing}"
    );
    let saved = doc_with(&["a"])
        .save("missing/out.docx")
        .unwrap_err()
        .to_string();
    assert!(saved.contains("missing/out.docx: No such file"), "{saved}");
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
