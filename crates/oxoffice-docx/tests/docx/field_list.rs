//! Listing the fields of a document with their place (`Document::fields`).

use oxoffice_docx::{Document, FieldEvaluationContext, FieldKind, StoryKind, TextCommentOptions};

use crate::support::{
    corpus_doc, corpus_files, doc_with_body, map_in_parallel, reopen, text_box_run,
};

fn complex(instruction: &str, result: &str) -> String {
    format!(
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> {instruction} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>{result}</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#
    )
}

fn simple(instruction: &str, result: &str) -> String {
    format!(
        r#"<w:fldSimple w:instr=" {instruction} "><w:r><w:t>{result}</w:t></w:r></w:fldSimple>"#
    )
}

/// An `IF` whose condition holds a nested `MERGEFIELD`.
fn nested() -> String {
    format!(
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> IF </w:instrText></w:r>{}<w:r><w:instrText xml:space="preserve"> = 1 "yes" "no" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>no</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
        complex("MERGEFIELD x", "1")
    )
}

/// Word splits the instruction and the result over runs and marks the field
/// dirty when it wants it updated.
const SPLIT_PAGE: &str = r#"<w:r><w:t xml:space="preserve">Page </w:t></w:r><w:r><w:fldChar w:fldCharType="begin" w:dirty="true"/></w:r><w:r><w:instrText xml:space="preserve"> PA</w:instrText></w:r><w:r><w:instrText xml:space="preserve">GE \* MERGEFORMAT </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:t>2</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:t xml:space="preserve"> of the report</w:t></w:r>"#;

fn kind_name(kind: StoryKind) -> &'static str {
    match kind {
        StoryKind::Body => "body",
        StoryKind::TableCell => "cell",
        StoryKind::Header => "header",
        StoryKind::Footer => "footer",
        StoryKind::Footnote => "footnote",
        StoryKind::Endnote => "endnote",
        StoryKind::Comment => "comment",
        StoryKind::TextBox => "text box",
        _ => "other",
    }
}

/// One line per field: story, kind, instruction, result.
fn lines(doc: &Document) -> Vec<String> {
    doc.fields()
        .expect("fields are listed")
        .iter()
        .map(|field| {
            format!(
                "{} {} {} {:?}{}",
                kind_name(field.story().kind()),
                match field.kind() {
                    FieldKind::Simple => "simple",
                    FieldKind::Complex => "complex",
                },
                field.instruction(),
                field.result(),
                if field.spans_paragraphs() {
                    " spans"
                } else {
                    ""
                }
            )
        })
        .collect()
}

/// A copy of `doc` whose package part `part` is written again by `edit`.
fn with_part(doc: &mut Document, part: &str, edit: impl FnOnce(String) -> String) -> Document {
    let mut package =
        oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(doc.to_bytes().unwrap()))
            .unwrap();
    let xml = String::from_utf8(package.get_part(part).unwrap().to_vec()).unwrap();
    let edited = edit(xml.clone());
    assert_ne!(edited, xml, "the edit applies to {part}");
    package.set_part(part, edited.into_bytes());
    let mut out = std::io::Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    Document::from_bytes(&out.into_inner()).unwrap()
}

/// A document with a field in every kind of story the update walk covers.
fn every_story() -> Document {
    let table = format!(
        r#"<w:tbl><w:tr><w:tc><w:p><w:r><w:t>cell </w:t></w:r>{}</w:p></w:tc></w:tr></w:tbl>"#,
        simple("PAGE", "3")
    );
    let body = format!(
        r#"<w:p>{SPLIT_PAGE}</w:p><w:p>{}</w:p><w:p>{}</w:p>{table}<w:p>{}</w:p><w:p><w:r><w:t>noted</w:t></w:r></w:p><w:p><w:r><w:t>commented</w:t></w:r></w:p>"#,
        simple("DATE", "today"),
        nested(),
        text_box_run(7, &format!("<w:p>{}</w:p>", complex("SEQ Figure", "9"))),
    );
    let mut doc = doc_with_body(&body);
    let id = doc.add_footnote("FN");
    let index = doc.paragraphs().len() - 2;
    doc.paragraph_mut(index).unwrap().add_footnote_ref(id);
    doc.add_comment_on_text("commented", "me", "CM", TextCommentOptions::default())
        .unwrap();
    let mut doc = reopen(&mut doc);
    let mut doc = with_part(&mut doc, "/word/footnotes.xml", |xml| {
        xml.replace(
            "<w:t>FN</w:t></w:r>",
            &format!("<w:t></w:t></w:r>{}", simple("NOTEREF x", "n")),
        )
    });
    with_part(&mut doc, "/word/comments.xml", |xml| {
        xml.replace(
            "<w:t>CM</w:t></w:r>",
            &format!("<w:t></w:t></w:r>{}", complex("AUTHOR", "me")),
        )
    })
}

#[test]
fn every_kind_of_field_in_every_story_is_listed_in_order() {
    assert_eq!(
        lines(&every_story()),
        [
            r#"body complex PAGE \* MERGEFORMAT "12""#,
            r#"body simple DATE "today""#,
            r#"body complex IF  = 1 "yes" "no" "no""#,
            r#"body complex MERGEFIELD x "1""#,
            r#"cell simple PAGE "3""#,
            r#"text box complex SEQ Figure "9""#,
            r#"footnote simple NOTEREF x "n""#,
            r#"comment complex AUTHOR "me""#,
        ]
    );
}

#[test]
fn the_numbers_are_the_positions_in_the_listing_not_those_of_an_update_report() {
    // A table of contents is a field of the listing and none of the report.
    let doc = corpus_doc("word/toc.docx");
    let listed = doc.fields().unwrap();
    assert!(listed[0].instruction().starts_with("TOC"));
    assert!(listed.iter().enumerate().all(|(i, f)| f.index() == i));
    let report = doc
        .evaluate_fields(&FieldEvaluationContext::default())
        .unwrap();
    assert_eq!(report[0].field_index, 0);
    assert!(report[0].instruction.starts_with("PAGEREF"));
}

#[test]
fn a_field_over_several_paragraphs_is_listed_with_its_result_and_its_span() {
    let run = |text: &str| format!("<w:r><w:t>{text}</w:t></w:r>");
    let begin = r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r>"#;
    let sep = r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r>"#;
    let end = r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#;
    let instr = |text: &str| format!("<w:r><w:instrText> {text} </w:instrText></w:r>");
    // (body, expected lines: instruction, result, spans, anchor text)
    let table = [
        (
            // The reviewer's IF file.
            format!(
                "<w:p>{}{begin}{}{sep}{}</w:p><w:p>{}{end}{}</w:p><w:p>{}</w:p>",
                run("A "),
                instr(r#"IF 1 = 1 "x" "y""#),
                run("line one"),
                run("line two"),
                run(" after"),
                simple("PAGE", "1")
            ),
            vec![
                (r#"IF 1 = 1 "x" "y""#, "line one\nline two", true),
                ("PAGE", "1", false),
            ],
        ),
        (
            // A bibliography over two paragraphs.
            format!(
                "<w:p>{begin}{}{sep}{}</w:p><w:p>{}{end}</w:p><w:p>{}</w:p>",
                instr(r"BIBLIOGRAPHY \l 1036"),
                run("Ref 1"),
                run("Ref 2"),
                run("end")
            ),
            vec![(r"BIBLIOGRAPHY \l 1036", "Ref 1\nRef 2", true)],
        ),
        (
            // A REF and a field after it.
            format!(
                "<w:p>{}{begin}{}{sep}{}</w:p><w:p>{}{end}</w:p><w:p>{}</w:p>",
                run("x"),
                instr("REF a"),
                run("r1"),
                run("r2"),
                simple("DATE", "today")
            ),
            vec![("REF a", "r1\nr2", true), ("DATE", "today", false)],
        ),
        (
            // A field inside the result of another one that spans paragraphs.
            format!(
                "<w:p>{begin}{}{sep}{}</w:p><w:p>{}{end}</w:p>",
                instr("IF 1 = 1 a b"),
                complex("PAGE", "1"),
                run("two")
            ),
            vec![("IF 1 = 1 a b", "1\ntwo", true), ("PAGE", "1", false)],
        ),
    ];
    for (body, expected) in table {
        let doc = doc_with_body(&body);
        let fields = doc.fields().unwrap();
        let got = fields
            .iter()
            .map(|f| (f.instruction(), f.result(), f.spans_paragraphs()))
            .collect::<Vec<_>>();
        assert_eq!(got, expected, "{body}");
    }
}

#[test]
fn a_field_in_a_wrapper_is_anchored_on_the_whole_wrapper() {
    let page = complex("PAGE", "7");
    // The inserted run, the content control and the hyperlink each own the field.
    let table = [
        format!(r#"<w:ins w:id="1" w:author="a" w:date="2020-01-01T00:00:00Z">{page}</w:ins>"#),
        format!("<w:sdt><w:sdtContent>{page}</w:sdtContent></w:sdt>"),
        format!(r#"<w:hyperlink w:anchor="a">{page}</w:hyperlink>"#),
        format!(
            r#"<w:hyperlink w:anchor="a">{}</w:hyperlink>"#,
            simple("PAGE", "7")
        ),
    ];
    for owner in table {
        let mut doc = doc_with_body(&format!("<w:p><w:r><w:t>here</w:t></w:r>{owner}</w:p>"));
        let id = doc
            .add_comment_on_text("here", "me", "noted", TextCommentOptions::default())
            .unwrap();
        let field = doc.fields().unwrap().remove(0);
        doc.move_comment(id, field.anchor().clone()).unwrap();
        assert_eq!(
            doc.comment_anchor_text(id).unwrap().as_deref(),
            Some("7"),
            "{owner}"
        );
    }
}

#[test]
fn two_fields_of_one_run_are_listed_in_the_order_they_are_written() {
    // Both fields begin in the same run: PAGE first, then DATE.
    let run = r#"<w:r><w:fldChar w:fldCharType="begin"/><w:instrText> PAGE </w:instrText><w:fldChar w:fldCharType="separate"/><w:t>1</w:t><w:fldChar w:fldCharType="end"/><w:fldChar w:fldCharType="begin"/><w:instrText> DATE </w:instrText><w:fldChar w:fldCharType="separate"/><w:t>d</w:t><w:fldChar w:fldCharType="end"/></w:r>"#;
    let doc = doc_with_body(&format!("<w:p>{run}</w:p>"));
    assert_eq!(
        doc.fields()
            .unwrap()
            .iter()
            .map(|f| f.instruction())
            .collect::<Vec<_>>(),
        ["PAGE", "DATE"]
    );
}

#[test]
fn the_anchor_of_a_field_fits_the_document_that_was_listed() {
    // The listing reads a staged copy; its anchors must name the stories of
    // the listed document, or a read through them refuses them as stale.
    for file in ["google/thesis.docx"] {
        let doc = corpus_doc(file);
        for field in doc.fields().unwrap() {
            let xml = doc
                .paragraph_element_xml(&field.anchor().start.location)
                .unwrap_or_else(|error| panic!("{file} {}: {error}", field.instruction()));
            assert!(String::from_utf8(xml).unwrap().contains("<w:p"));
        }
    }
}

#[test]
fn a_field_anchor_covers_the_text_the_field_shows() {
    let mut doc = every_story();
    for (index, shown) in [(0, "12"), (1, "today"), (4, "3")] {
        let id = doc
            .add_comment_on_text("noted", "me", "here", TextCommentOptions::default())
            .unwrap();
        let field = doc.fields().unwrap().remove(index);
        doc.move_comment(id, field.anchor().clone()).unwrap();
        assert_eq!(
            doc.comment_anchor_text(id).unwrap().as_deref(),
            Some(shown),
            "{}",
            field.instruction()
        );
        doc.remove_comment(id).unwrap();
    }
}

#[test]
fn a_table_of_contents_is_one_field_over_its_paragraphs() {
    let doc = corpus_doc("word/toc.docx");
    let fields = doc.fields().unwrap();
    let toc = fields
        .iter()
        .find(|field| field.instruction().starts_with("TOC"))
        .expect("the document holds a TOC");
    assert!(toc.spans_paragraphs());
    assert_eq!(toc.kind(), FieldKind::Complex);
    let (start, end) = (&toc.anchor().start, &toc.anchor().end);
    assert_ne!(start.location, end.location);
    // The entries come after it and are fields of their own.
    assert!(
        fields
            .iter()
            .skip(toc.index() + 1)
            .all(|field| !field.spans_paragraphs())
    );
}

#[test]
fn producers_write_fields_in_their_own_way_and_all_are_listed() {
    // (file, fields per story kind, fields that span paragraphs). Word writes
    // the thesis fields, Google Docs fewer of them, LibreOffice a header and
    // a footer part for each page style.
    let table = [
        ("word/thesis.docx", "body 32, footer 2, header 2", 2),
        ("google/thesis.docx", "body 6, footer 2", 2),
        ("libreoffice/thesis.docx", "body 32, footer 8, header 6", 2),
        ("libreoffice/form.docx", "body 1, cell 5", 0),
        ("google-docs/toc.docx", "body 8", 1),
    ];
    for (file, stories, spanning) in table {
        let fields = corpus_doc(file).fields().unwrap();
        let mut counts = std::collections::BTreeMap::new();
        for field in &fields {
            *counts
                .entry(kind_name(field.story().kind()))
                .or_insert(0usize) += 1;
        }
        let counts = counts
            .iter()
            .map(|(kind, count)| format!("{kind} {count}"))
            .collect::<Vec<_>>()
            .join(", ");
        assert_eq!(counts, stories, "{file}");
        let spans = fields
            .iter()
            .filter(|field| field.spans_paragraphs())
            .count();
        assert_eq!(spans, spanning, "{file}");
    }
}

#[test]
fn a_dirty_or_locked_field_says_so() {
    let doc = doc_with_body(&format!(
        r#"<w:p>{SPLIT_PAGE}</w:p><w:p><w:fldSimple w:instr=" PAGE " w:fldLock="1"><w:r><w:t>1</w:t></w:r></w:fldSimple></w:p>"#
    ));
    let fields = doc.fields().unwrap();
    assert_eq!(
        fields
            .iter()
            .map(|f| (f.dirty(), f.locked()))
            .collect::<Vec<_>>(),
        [(Some(true), None), (None, Some(true))]
    );
}

#[test]
fn every_document_of_the_corpus_lists_its_fields() {
    let files = corpus_files("docx");
    let outcomes = map_in_parallel(&files, |file| {
        let fields = Document::from_bytes(&file.bytes())
            .and_then(|doc| doc.fields())
            .map_err(|error| error.to_string())?;
        if fields
            .iter()
            .enumerate()
            .any(|(index, field)| field.index() != index)
        {
            return Err("the numbers are not the positions".to_owned());
        }
        Ok(fields.len())
    });
    let failures = files
        .iter()
        .zip(outcomes)
        .filter_map(|(file, outcome)| match outcome {
            Some(Ok(_)) => None,
            Some(Err(error)) => Some(format!("{}: {error}", file.path)),
            None => Some(format!("{}: panicked", file.path)),
        })
        .collect::<Vec<_>>();
    assert!(failures.is_empty(), "{failures:#?}");
}

/// A complex field item reads as one standalone paragraph holding its runs,
/// first to last, whatever prefix each run binds the Word namespace to, even
/// one it declares itself; the paragraph takes the prefix in scope at the
/// first run.
#[test]
fn a_complex_field_item_holds_its_runs_whatever_their_prefix() {
    const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let middle = r#"<w:r><w:instrText xml:space="preserve"> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r>"#;
    let begin = r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r>"#;
    let end = r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#;
    let own_begin = format!(r#"<k:r xmlns:k="{W}"><k:fldChar k:fldCharType="begin"/></k:r>"#);
    let own_end = format!(r#"<k:r xmlns:k="{W}"><k:fldChar k:fldCharType="end"/></k:r>"#);
    for (case, runs, paragraph) in [
        ("plain", format!("{begin}{middle}{end}"), "w:p"),
        (
            "end run declares its prefix",
            format!("{begin}{middle}{own_end}"),
            "w:p",
        ),
        (
            "begin run declares its prefix",
            format!("{own_begin}{middle}{end}"),
            "k:p",
        ),
    ] {
        let doc = doc_with_body(&format!("<w:p>{runs}</w:p>"));
        let fields = doc
            .story_item_snapshots()
            .expect("story items")
            .into_iter()
            .filter(|item| item.location().item_kind() == oxoffice_docx::StoryItemKind::Field)
            .map(|item| String::from_utf8_lossy(item.xml()).into_owned())
            .collect::<Vec<_>>();
        let [xml] = fields.as_slice() else {
            panic!("{case}: one field item, got {fields:?}");
        };
        assert!(
            xml.starts_with(&format!("<{paragraph} "))
                && xml.ends_with(&format!(">{runs}</{paragraph}>")),
            "{case}: {xml}"
        );
    }
}
