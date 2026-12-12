//! Comments that go with what a resolution or a comparison removes.

use super::*;

#[test]
fn a_redline_holds_the_styles_and_the_comments_its_content_names() {
    // Content taken from the edited version names styles the original may
    // lack, and a removed comment's markers stay in the deleted content
    // until the deletion is accepted: the redline brings those styles, with
    // the styles they are based on, and keeps that comment.
    let styled = |styled: bool| {
        let mut doc = doc_with(&["Claim."]);
        if styled {
            doc.add_style(StyleBuilder::paragraph("Base", "Base"))
                .unwrap();
            doc.add_style(StyleBuilder::paragraph("Clause", "Clause").based_on("Base"))
                .unwrap();
            doc.add_paragraph("Added.").style("Clause");
        }
        doc
    };
    // A header paragraph in a style whose next style the original lacks too.
    let headed = |styled: bool| {
        let mut doc = doc_with(&["Claim."]);
        doc.set_header("Head");
        if !styled {
            return doc;
        }
        doc.add_style(StyleBuilder::paragraph("After", "After"))
            .unwrap();
        doc.add_style(StyleBuilder::paragraph("Banner", "Banner").next_style("After"))
            .unwrap();
        with_part(&mut doc, "header1.xml", |xml| {
            xml.replacen(
                "<w:r>",
                r#"<w:pPr><w:pStyle w:val="Banner"/></w:pPr><w:r>"#,
                1,
            )
        })
    };
    let commented = |commented: bool| {
        let mut doc = doc_with(&["Claim.", "Two."]);
        if commented {
            let at = |run_index| oxoffice_docx::RunPosition {
                body_index: 0,
                run_index,
            };
            let range = oxoffice_docx::RunRange {
                start: at(0),
                end: at(1),
            };
            doc.add_comment_with_date(
                range,
                "Ada",
                None,
                "Note.",
                oxoffice_docx::CommentDate::Undated,
            )
            .unwrap();
        }
        doc
    };
    for (case, mut original, edited) in [
        ("a style the original lacks", styled(false), styled(true)),
        (
            "a header style and its next style",
            headed(false),
            headed(true),
        ),
        ("the first comment", commented(false), commented(true)),
        ("a comment removed whole", commented(true), commented(false)),
    ] {
        let mut doc = redline(reopen(&mut original), &edited);
        let report = doc.validate().unwrap();
        assert!(report.is_valid(), "{case}: {:?}", report.findings);
        assert_eq!(
            story_texts(&accepted(&mut doc)),
            story_texts(&edited),
            "{case}"
        );
        assert_eq!(
            story_texts(&rejected(&mut doc)),
            story_texts(&original),
            "{case}"
        );
    }
}

/// `Kept four tail` with a comment on `Kept four`, whose end and comment
/// mark are then wrapped in a tracked `wrapper` (`del` or `ins`), as
/// LibreOffice writes a comment that ends on changed text, with `four` in a
/// second wrapper of the same kind.
fn comment_ending_inside_a_revision(wrapper: &str) -> Document {
    let mut doc = doc_with_body(
        r#"<w:p><w:r><w:t xml:space="preserve">Kept </w:t></w:r><w:r><w:t>four</w:t></w:r><w:r><w:t xml:space="preserve"> tail</w:t></w:r></w:p>"#,
    );
    let range = oxoffice_docx::RunRange {
        start: oxoffice_docx::RunPosition {
            body_index: 0,
            run_index: 0,
        },
        end: oxoffice_docx::RunPosition {
            body_index: 0,
            run_index: 2,
        },
    };
    doc.add_comment_with_date(
        range,
        "Reviewer",
        None,
        "Check",
        oxoffice_docx::CommentDate::Undated,
    )
    .unwrap();
    let bytes = doc.to_bytes().unwrap();
    let mut package = oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(bytes)).unwrap();
    let part = package.main_document_part().unwrap();
    let xml = String::from_utf8(package.get_part(&part).unwrap().to_vec()).unwrap();
    let open = |id: u32| {
        format!(r#"<w:{wrapper} w:id="{id}" w:author="A" w:date="2026-01-01T00:00:00Z">"#)
    };
    let text = if wrapper == "del" { "delText" } else { "t" };
    let mark_start = xml.find("<w:commentRangeEnd").unwrap();
    let mark_end = xml[mark_start..].find("</w:r>").unwrap() + mark_start + "</w:r>".len();
    let four = xml.find("<w:r><w:t>four</w:t></w:r>").unwrap();
    let xml = format!(
        "{}{}<w:r><w:{text}>four</w:{text}></w:r></w:{wrapper}>{}{}</w:{wrapper}>{}",
        &xml[..four],
        open(90),
        open(91),
        &xml[mark_start..mark_end],
        &xml[mark_end..],
    );
    package.set_part(&part, xml.into_bytes());
    let mut out = std::io::Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    Document::from_bytes(&out.into_inner()).unwrap()
}

/// The text the only comment of `doc` covers after `resolve`, `None` when
/// the comment went.
fn comment_after(
    doc: &mut Document,
    resolve: fn(&mut Document) -> oxoffice_docx::Result<usize>,
) -> Option<String> {
    let mut doc = reopen(doc);
    resolve(&mut doc).unwrap_or_else(|e| panic!("{e}"));
    let doc = reopen(&mut doc);
    let comments = doc.comments();
    assert!(comments.len() <= 1);
    comments
        .first()
        .map(|comment| comment.anchor_text().unwrap().unwrap_or_default())
}

#[test]
fn a_comment_whose_mark_an_accepted_deletion_holds_goes_with_it() {
    // W9: the reference run alone is enough, the range start left aside.
    let mut doc = comment_ending_inside_a_revision("del");
    assert_eq!(comment_after(&mut doc, Document::accept_all), None);
    assert_eq!(
        comment_after(&mut doc, Document::reject_all).as_deref(),
        Some("Kept four")
    );
}

#[test]
fn accept_existing_says_how_many_comments_the_accepted_deletions_took() {
    // The deletion holds the comment's end: accepting it removes the comment.
    let mut original = comment_ending_inside_a_revision("del");
    assert_eq!(original.comments().len(), 1);
    let edited = doc_with_body(
        r#"<w:p><w:r><w:t xml:space="preserve">Kept </w:t></w:r><w:r><w:t xml:space="preserve"> tail amended</w:t></w:r></w:p>"#,
    );
    let options = ComparisonOptions {
        accept_existing: true,
        ..Default::default()
    };
    let notes = original
        .compare_with_options(&edited, AUTHOR, DATE, &options)
        .unwrap();
    let said: Vec<_> = notes.iter().map(|note| note.message.as_str()).collect();
    assert_eq!(
        said,
        [
            "accepted 2 existing tracked revisions of the original before comparing; 1 comment of the deleted text dropped"
        ]
    );
    assert!(original.comments().is_empty());
}

#[test]
fn a_comment_whose_mark_a_rejected_insertion_holds_goes_with_it() {
    // W9: the reference run alone is enough, the range start left aside.
    let mut doc = comment_ending_inside_a_revision("ins");
    assert_eq!(
        comment_after(&mut doc, Document::accept_all).as_deref(),
        Some("Kept four")
    );
    assert_eq!(comment_after(&mut doc, Document::reject_all), None);
}

#[test]
fn every_revision_of_libreoffices_record_is_accepted_and_a_deleted_mark_takes_its_comment() {
    // LibreOffice writes the end and the mark of one of its four comments
    // inside a deletion: accepting it removes that comment, as Word does (W9).
    let mut doc = crate::support::corpus_doc("libreoffice/record.docx");
    assert_eq!(doc.comments().len(), 4);
    doc.accept_all().unwrap_or_else(|e| panic!("{e}"));
    let doc = reopen(&mut doc);
    assert_eq!(doc.comments().len(), 3);
    assert!(
        doc.comments()
            .iter()
            .all(|comment| comment.anchor_text().is_ok_and(|text| text.is_some())),
    );
}

/// `Kept 30 days tail` with a comment on `30 days`, its main part then
/// rewritten by `edit`.
fn comment_on_thirty_days(edit: impl FnOnce(&str) -> String) -> Document {
    let mut doc = doc_with_body(
        r#"<w:p><w:r><w:t xml:space="preserve">Kept </w:t></w:r><w:r><w:t>30</w:t></w:r><w:r><w:t xml:space="preserve"> days</w:t></w:r><w:r><w:t xml:space="preserve"> tail</w:t></w:r></w:p>"#,
    );
    let range = oxoffice_docx::RunRange {
        start: oxoffice_docx::RunPosition {
            body_index: 0,
            run_index: 1,
        },
        end: oxoffice_docx::RunPosition {
            body_index: 0,
            run_index: 3,
        },
    };
    doc.add_comment_with_date(
        range,
        "Reviewer",
        None,
        "Check",
        oxoffice_docx::CommentDate::Undated,
    )
    .unwrap();
    let bytes = doc.to_bytes().unwrap();
    let mut package = oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(bytes)).unwrap();
    let part = package.main_document_part().unwrap();
    let xml = String::from_utf8(package.get_part(&part).unwrap().to_vec()).unwrap();
    package.set_part(&part, edit(&xml).into_bytes());
    let mut out = std::io::Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    Document::from_bytes(&out.into_inner()).unwrap()
}

/// `xml` with `from..to` wrapped in a tracked `wrapper` with this id, its
/// text turned into deleted text for a deletion.
pub(super) fn wrapped(xml: &str, from: usize, to: usize, wrapper: &str, id: u32) -> String {
    let inner = &xml[from..to];
    let inner = if wrapper == "del" {
        inner
            .replace("<w:t>", "<w:delText>")
            .replace(
                "<w:t xml:space=\"preserve\">",
                "<w:delText xml:space=\"preserve\">",
            )
            .replace("</w:t>", "</w:delText>")
    } else {
        inner.to_owned()
    };
    format!(
        r#"{}<w:{wrapper} w:id="{id}" w:author="A" w:date="2026-01-01T00:00:00Z">{inner}</w:{wrapper}>{}"#,
        &xml[..from],
        &xml[to..]
    )
}

/// The start of the comment through `30`, and ` days` through the comment
/// mark, as two deletions 90 and 91.
fn thirty_days_in_two_deletions(xml: &str) -> String {
    let start = xml.find("<w:commentRangeStart").unwrap();
    let thirty = xml.find("<w:t>30</w:t></w:r>").unwrap() + "<w:t>30</w:t></w:r>".len();
    let days = xml.find("<w:r><w:t xml:space=\"preserve\"> days").unwrap();
    let reference = xml.find("<w:commentReference").unwrap();
    let mark = xml[reference..].find("</w:r>").unwrap() + reference + "</w:r>".len();
    let xml = wrapped(xml, days, mark, "del", 91);
    wrapped(&xml, start, thirty, "del", 90)
}

#[test]
fn a_comment_whose_range_two_accepted_deletions_hold_goes_with_them() {
    let mut doc = comment_on_thirty_days(thirty_days_in_two_deletions);
    doc.accept_all().unwrap_or_else(|e| panic!("{e}"));
    let doc = reopen(&mut doc);
    assert!(doc.comments().is_empty());
    assert_eq!(texts(&doc), ["Kept  tail"]);
}

#[test]
fn accepting_only_the_deletion_with_a_comment_mark_removes_the_comment() {
    // W9: the mark goes, so does the comment, its start in the other
    // deletion, which is not resolved, with it.
    let mut doc = comment_on_thirty_days(thirty_days_in_two_deletions);
    doc.accept_revision_id(91).unwrap_or_else(|e| panic!("{e}"));
    let doc = reopen(&mut doc);
    assert!(doc.comments().is_empty());
    let xml = doc.part_xml("/word/document.xml").unwrap();
    assert!(!xml.contains("commentRange"), "{xml}");
}

/// A thread goes with its root's reference, its replies with it, as Word
/// removes a thread (W9): resolving by id the revision that holds only the
/// root's reference run, in either direction.
#[test]
fn a_thread_goes_with_its_roots_reference_its_replies_with_it() {
    for (wrapper, accept, goes) in [
        ("ins", false, true),
        ("del", true, true),
        ("ins", true, false),
        ("del", false, false),
    ] {
        let mut doc = doc_with(&["Hello brave world"]);
        let root = doc
            .add_comment_on_text("brave", "Ada", "Note", Default::default())
            .unwrap();
        doc.reply_to(root, "Bob", "Reply").unwrap();
        let mut doc = with_part_edited(&mut doc, "word/document.xml", |xml| {
            let reference = xml
                .find(&format!(r#"<w:commentReference w:id="{root}"/>"#))
                .unwrap();
            let start = xml[..reference].rfind("<w:r>").unwrap();
            let end = reference + xml[reference..].find("</w:r>").unwrap() + "</w:r>".len();
            format!(
                r#"{}<w:{wrapper} w:id="77" w:author="A" w:date="{DATE}">{}</w:{wrapper}>{}"#,
                &xml[..start],
                &xml[start..end],
                &xml[end..]
            )
        });
        let row = format!("{wrapper}, accept {accept}");
        match accept {
            true => doc.accept_revision_id(77),
            false => doc.reject_revision_id(77),
        }
        .unwrap_or_else(|e| panic!("{row}: {e}"));
        let doc = reopen(&mut doc);
        let xml = doc.part_xml("/word/document.xml").unwrap();
        assert_eq!(doc.comments().len(), if goes { 0 } else { 2 }, "{row}");
        assert_eq!(xml.contains("w:comment"), !goes, "{row}: {xml}");
    }
}

#[test]
fn a_comment_mark_in_a_deletion_inside_a_rejected_insertion_goes_with_it() {
    // ` days`, the end and the mark were inserted, then the end and the mark
    // deleted by someone else.
    let mut doc = comment_on_thirty_days(|xml| {
        let end = xml.find("<w:commentRangeEnd").unwrap();
        let reference = xml.find("<w:commentReference").unwrap();
        let mark = xml[reference..].find("</w:r>").unwrap() + reference + "</w:r>".len();
        let xml = wrapped(xml, end, mark, "del", 93);
        let days = xml.find("<w:r><w:t xml:space=\"preserve\"> days").unwrap();
        let close = xml.find("</w:del>").unwrap() + "</w:del>".len();
        wrapped(&xml, days, close, "ins", 92)
    });
    // W9: rejecting the insertion removes the mark, and the comment with it.
    assert_eq!(comment_after(&mut doc, Document::reject_all), None);
}

/// The same document with the range end of comment 0 written between the
/// table and the paragraph after it, and its reference run at the start of
/// that paragraph, as Word writes a range that ends past a table.
fn past_table(doc: Document) -> Document {
    ending_between(doc, "</w:tbl><w:p>")
}

/// The same, for a range end between two paragraphs of a table cell or of a
/// block content control: `joint` is the end of one block and the start of
/// the next, and the range end goes between them.
fn ending_between(mut doc: Document, joint: &str) -> Document {
    let xml = doc.part_xml("/word/document.xml").unwrap();
    let end = r#"<w:commentRangeEnd w:id="0"/>"#;
    let reference = r#"<w:r><w:rPr><w:rStyle w:val="CommentReference"/></w:rPr><w:commentReference w:id="0"/></w:r>"#;
    assert!(xml.contains(end) && xml.contains(reference), "{xml}");
    let xml = xml.replacen(end, "", 1).replacen(reference, "", 1);
    let (closing, rest) = joint.split_at(joint.find("<w:p>").unwrap());
    let xml = xml.replacen(
        joint,
        &format!("{closing}{end}<w:p>{reference}{}", &rest["<w:p>".len()..]),
        1,
    );
    assert!(xml.contains(&format!("{closing}{end}")), "{xml}");
    Document::from_bytes(&crate::support::with_main_part(
        doc.to_bytes().unwrap(),
        &xml,
    ))
    .unwrap()
}

/// A comment one version adds or removes whole is compared as Word tracks
/// it (Q6, W9): its reference run alone inserted or deleted, its range marks
/// where the version that holds it has them, outside the revision, and no
/// private record, since accepting and rejecting give back both versions'
/// comments. Beside a comment whose text changed, the record stays.
#[test]
fn a_comment_added_or_removed_whole_is_compared_as_word_tracks_it() {
    const TEXT: &str = "The quick brown fox jumps over the lazy dog near the old river bank";
    const RECORD: &str = "/customXml/rdocxComparisonComments.xml";
    const BETWEEN_BLOCKS: [&str; 2] = ["</w:tbl><w:commentRangeEnd", "</w:p><w:commentRangeEnd"];
    let word = ComparisonOptions {
        granularity: ComparisonGranularity::Word,
        ..Default::default()
    };
    let plain = |text: &str| doc_with(&[text, "Second line"]);
    let with = |mut doc: Document, anchors: &[(&str, &str)], removed: &[i32]| {
        for (anchor, note) in anchors {
            doc.add_comment_on_text(anchor, "Ada", note, Default::default())
                .unwrap();
        }
        for &id in removed {
            doc.remove_comment(id).unwrap();
        }
        reopen(&mut doc)
    };
    let commented = |text: &str, note: &str| with(plain(text), &[("fox", note)], &[]);
    // The comments of a document and the text each covers.
    let comments = |doc: &mut Document| {
        reopen(doc)
            .comments()
            .iter()
            .map(|comment| match comment.anchor_text() {
                Ok(text) => text.unwrap_or_default(),
                // A range that ends past a table has no anchor text to read.
                Err(_) => "(past a table)".to_owned(),
            })
            .collect::<Vec<_>>()
    };
    // The reference run of comment `id` alone in a revision, right after
    // its range end.
    let alone = |xml: &str, id: i32| {
        let end = format!(r#"<w:commentRangeEnd w:id="{id}"/>"#);
        xml.find(&end).is_some_and(|at| {
            let rest = &xml[at + end.len()..];
            let kind = ["ins", "del"]
                .into_iter()
                .find(|kind| rest.starts_with(&format!("<w:{kind} ")));
            kind.is_some_and(|kind| {
                let close = format!("</w:{kind}>");
                rest.find(&close).is_some_and(|close| {
                    let inside = &rest[..close];
                    inside.contains(&format!(r#"<w:commentReference w:id="{id}"/>"#))
                        && inside.matches("<w:r>").count() == 1
                        && !inside.contains("<w:t")
                        && !inside.contains("<w:delText")
                })
            })
        })
    };
    let two_paragraphs = || {
        let mut doc = plain(TEXT);
        let range = oxoffice_docx::RunRange {
            start: oxoffice_docx::RunPosition {
                body_index: 0,
                run_index: 0,
            },
            end: oxoffice_docx::RunPosition {
                body_index: 1,
                run_index: 0,
            },
        };
        doc.add_comment_with_date(
            range,
            "Ada",
            None,
            "Both",
            oxoffice_docx::CommentDate::Undated,
        )
        .unwrap();
        reopen(&mut doc)
    };
    let table = |commented: bool| {
        let mut doc = doc_with_body(concat!(
            r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc>"#,
            r#"<w:p><w:r><w:t>A cell with a few words in it</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
            r#"<w:p><w:r><w:t>After.</w:t></w:r></w:p>"#,
        ));
        if commented {
            doc.add_comment_on_text("few", "Ada", "Cell", Default::default())
                .unwrap();
        }
        reopen(&mut doc)
    };
    // Two paragraphs inside a table cell or a block content control, the
    // comment on the first, its range ending between them when `between`.
    let in_container = |open: &str, close: &str, commented: bool, between: bool| {
        let mut doc = doc_with_body(&format!(
            concat!(
                "{open}<w:p><w:r><w:t>A cell with a few words in it</w:t></w:r></w:p>",
                "<w:p><w:r><w:t>Tail of it.</w:t></w:r></w:p>{close}",
                "<w:p><w:r><w:t>After.</w:t></w:r></w:p>"
            ),
            open = open,
            close = close,
        ));
        if commented {
            doc.add_comment_on_text("few", "Ada", "Cell", Default::default())
                .unwrap();
        }
        let doc = reopen(&mut doc);
        match between {
            true => ending_between(doc, "</w:p><w:p><w:r><w:t>Tail"),
            false => doc,
        }
    };
    let cell = |commented, between| {
        in_container(
            r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc>"#,
            "</w:tc></w:tr></w:tbl>",
            commented,
            between,
        )
    };
    let control = |commented, between| {
        in_container(
            "<w:sdt><w:sdtPr/><w:sdtContent>",
            "</w:sdtContent></w:sdt>",
            commented,
            between,
        )
    };
    // Two cells, the comment on the first, its range ending after the last
    // paragraph of that cell when `trailing`.
    let two_cells = |commented: bool, trailing: bool| {
        let mut doc = doc_with_body(concat!(
            r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/><w:gridCol w:w="4000"/></w:tblGrid><w:tr>"#,
            r#"<w:tc><w:p><w:r><w:t>A cell with a few words in it</w:t></w:r></w:p></w:tc>"#,
            r#"<w:tc><w:p><w:r><w:t>The next cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
            r#"<w:p><w:r><w:t>After.</w:t></w:r></w:p>"#,
        ));
        if commented {
            doc.add_comment_on_text("few", "Ada", "Cell", Default::default())
                .unwrap();
        }
        let mut doc = reopen(&mut doc);
        if trailing {
            let xml = doc.part_xml("/word/document.xml").unwrap();
            let end = r#"<w:commentRangeEnd w:id="0"/>"#;
            let reference = r#"<w:r><w:rPr><w:rStyle w:val="CommentReference"/></w:rPr><w:commentReference w:id="0"/></w:r>"#;
            let xml = xml.replacen(end, "", 1).replacen(reference, "", 1);
            let xml = xml.replacen(
                "</w:p></w:tc>",
                &format!("{reference}</w:p>{end}</w:tc>"),
                1,
            );
            doc = Document::from_bytes(&crate::support::with_main_part(
                doc.to_bytes().unwrap(),
                &xml,
            ))
            .unwrap();
        }
        doc
    };
    let mut failed = Vec::new();
    for (row, original, edited, options, alone_ids, record) in [
        (
            "added",
            plain(TEXT),
            commented(TEXT, "Note"),
            &word,
            &[0][..],
            false,
        ),
        (
            "removed",
            commented(TEXT, "Note"),
            plain(TEXT),
            &word,
            &[0],
            false,
        ),
        // Both written as revisions; the record stays, since the comment
        // parts the resolutions leave are not those of either version byte
        // for byte.
        (
            "one added, another removed",
            commented(TEXT, "Note"),
            with(plain(TEXT), &[("fox", "Note"), ("dog", "New")], &[0]),
            &word,
            &[0, 1],
            true,
        ),
        (
            "added, a word of its paragraph changed",
            plain(TEXT),
            commented(&TEXT.replace("lazy", "sleepy"), "Note"),
            &word,
            &[0],
            false,
        ),
        (
            "added over two paragraphs",
            plain(TEXT),
            two_paragraphs(),
            &word,
            &[],
            false,
        ),
        (
            "added in a table",
            table(false),
            table(true),
            &word,
            &[0],
            false,
        ),
        (
            "added, its range ending between a table and a paragraph",
            table(false),
            past_table(table(true)),
            &word,
            &[],
            false,
        ),
        (
            "removed, its range ending between a table and a paragraph",
            past_table(table(true)),
            table(false),
            &word,
            &[],
            false,
        ),
        (
            "added, its range ending between two paragraphs of a table cell",
            cell(false, false),
            cell(true, true),
            &word,
            &[],
            false,
        ),
        (
            "removed, its range ending between two paragraphs of a table cell",
            cell(true, true),
            cell(false, false),
            &word,
            &[],
            false,
        ),
        (
            "added, its range ending between two paragraphs of a block content control",
            control(false, false),
            control(true, true),
            &word,
            &[],
            false,
        ),
        (
            "removed, its range ending between two paragraphs of a block content control",
            control(true, true),
            control(false, false),
            &word,
            &[],
            false,
        ),
        (
            "added, its range ending after the last paragraph of a table cell",
            two_cells(false, false),
            two_cells(true, true),
            &word,
            &[],
            false,
        ),
        (
            "removed, its range ending after the last paragraph of a table cell",
            two_cells(true, true),
            two_cells(false, false),
            &word,
            &[],
            false,
        ),
        (
            "added, whole runs compared",
            plain(TEXT),
            commented(TEXT, "Note"),
            &ComparisonOptions::default(),
            &[],
            false,
        ),
        (
            "added beside a comment whose text changed",
            commented(TEXT, "Note"),
            with(commented(TEXT, "Other note"), &[("dog", "New")], &[]),
            &word,
            &[1],
            true,
        ),
    ] {
        let (mut original, mut edited) = (original, edited);
        let (accept, reject) = (comments(&mut edited), comments(&mut original));
        let held = |doc: &mut Document| {
            let xml = doc.part_xml("/word/document.xml").unwrap();
            BETWEEN_BLOCKS.iter().any(|mark| xml.contains(mark))
        };
        let between_blocks = held(&mut original) || held(&mut edited);
        let mut redlined = original;
        match redlined.compare_with_options(&edited, AUTHOR, DATE, options) {
            Ok(diagnostics) if diagnostics.is_empty() => {}
            other => {
                failed.push(format!("{row}: {other:?}"));
                continue;
            }
        }
        let mut redlined = reopen(&mut redlined);
        let xml = redlined.part_xml("/word/document.xml").unwrap();
        let mut problems = Vec::new();
        if redlined.part_xml(RECORD).is_ok() != record {
            problems.push("record");
        }
        if !alone_ids.iter().all(|&id| alone(&xml, id)) {
            problems.push("shape");
        }
        // A range end between blocks stays between blocks.
        if between_blocks != BETWEEN_BLOCKS.iter().any(|mark| xml.contains(mark)) {
            problems.push("range end between blocks");
        }
        // No paragraph replaced whole: its mark stays as it was.
        if xml.contains("<w:rPr><w:ins ") || xml.contains("<w:rPr><w:del ") {
            problems.push("paragraph mark");
        }
        if !redlined.validate().unwrap().is_valid() {
            problems.push("validation");
        }
        if comments(&mut accepted(&mut redlined)) != accept {
            problems.push("accept");
        }
        if comments(&mut rejected(&mut redlined)) != reject {
            problems.push("reject");
        }
        if !problems.is_empty() {
            failed.push(format!("{row}: {problems:?}: {xml}"));
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// When the comparison fails with the comment marks taken out and again
/// without them, the refusal names the first cause: the second pass meets
/// the range end between blocks, which no revision holds, before anything else.
#[test]
fn a_comparison_that_fails_twice_names_its_first_refusal() {
    let table = concat!(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc>"#,
        r#"<w:p><w:r><w:t>A cell with a few words in it</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
    );
    let ins = format!(
        r#"<w:ins w:id="90" w:author="Ann" w:date="{DATE}"><w:r><w:t>one</w:t></w:r></w:ins>"#
    );
    let mut original = doc_with_body(&format!(
        "{table}<w:p><w:r><w:t>After </w:t></w:r>{ins}</w:p>"
    ));
    let mut edited = doc_with_body(&format!(
        "{table}<w:p><w:r><w:t>After two</w:t></w:r></w:p>"
    ));
    edited
        .add_comment_on_text("few", "Ada", "Cell", Default::default())
        .unwrap();
    let edited = past_table(reopen(&mut edited));
    let error = original
        .compare(&edited, AUTHOR, DATE)
        .unwrap_err()
        .to_string();
    assert!(
        error.starts_with("comparison cannot replace")
            && error.contains("existing tracked revision")
            && error.contains(
                "tracked whole fails too: comparison cannot insert an unmatched opaque body node"
            ),
        "{error}"
    );
}

/// A comment the edited version holds comes with the relationship id that
/// version numbered it by. The original may use that id for another part: the
/// redline numbers the comment's relationship over again.
#[test]
fn a_comment_whose_relationship_id_the_original_uses_for_another_part_is_compared() {
    let mut edited = doc_with(&["The quick brown fox", "Second line"]);
    edited
        .add_comment_on_text("fox", "Ada", "Note", Default::default())
        .unwrap();
    let rels_of = |doc: &mut Document| {
        let parts = crate::support::package_parts(&doc.to_bytes().unwrap());
        String::from_utf8(parts["word/_rels/document.xml.rels"].clone()).unwrap()
    };
    let rels = rels_of(&mut edited);
    let edited = reopen(&mut edited);
    let comment_id = rels
        .split("<Relationship ")
        .find(|item| item.contains("/relationships/comments\""))
        .and_then(|item| item.split("Id=\"").nth(1))
        .and_then(|item| item.split('"').next())
        .expect("the edited version links its comments");
    let original = || {
        let mut original = doc_with(&["The quick brown fox", "Second line"]);
        let mut package = oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(
            original.to_bytes().unwrap(),
        ))
        .unwrap();
        package
            .get_or_create_part_rels("/word/document.xml")
            .items
            .push(oxoffice_opc::relationship::Relationship {
                id: comment_id.to_owned(),
                rel_type:
                    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink"
                        .to_owned(),
                target: "https://example.com/".to_owned(),
                target_mode: Some("External".to_owned()),
            });
        let mut out = std::io::Cursor::new(Vec::new());
        package.write_to(&mut out).unwrap();
        Document::from_bytes(&out.into_inner()).unwrap()
    };
    let mut doc = redline(original(), &edited);
    assert!(doc.validate().unwrap().is_valid());
    assert_eq!(story_texts(&accepted(&mut doc)), story_texts(&edited));
    assert_eq!(story_texts(&rejected(&mut doc)), story_texts(&original()));
}

/// `doc` with its comment ids changed to `to`, in the body and in the
/// comments part, as another producer numbers the same comments.
fn comments_numbered(doc: &mut Document, from: &[(i32, i32)], parts: &[&str]) -> Document {
    // Only comments hold a `w:id` in these documents.
    let renumber = |xml: &str| {
        let mut out = xml.to_owned();
        for &(old, new) in from {
            out = out.replace(&format!(r#"w:id="{old}""#), &format!(r#"w:id="@{new}""#));
        }
        out.replace("w:id=\"@", "w:id=\"")
    };
    let mut doc = reopen(doc);
    for part in parts {
        doc = with_part(&mut doc, part, renumber);
    }
    doc
}

/// Word renumbers comment ids on every save. The same comments, numbered
/// differently by the two versions, are the same comments, in a paragraph or
/// between two, and a comment the other version does not hold keeps to its own.
#[test]
fn comments_the_two_versions_number_differently_are_compared() {
    let marked = |changed: bool, between: bool| {
        let mut doc = doc_with(&["The quick brown fox jumps", "Second line", "Third line"]);
        for (anchor, note) in [("fox", "One"), ("Third", "Two")] {
            let dated = oxoffice_docx::TextCommentOptions {
                date: oxoffice_docx::CommentDate::At("2026-12-11T10:00:00Z"),
                ..Default::default()
            };
            doc.add_comment_on_text(anchor, "Ada", note, dated).unwrap();
        }
        if changed {
            doc.replace_text("jumps", "leaps").unwrap();
        }
        let mut doc = reopen(&mut doc);
        if !between {
            return doc;
        }
        // The start of the second comment before its paragraph, as a
        // producer writes a range that begins between two paragraphs.
        with_part(&mut doc, "document.xml", |xml| {
            let start = r#"<w:commentRangeStart w:id="1"/>"#;
            let without = xml.replacen(start, "", 1);
            let at = without
                .find(r#"<w:commentRangeEnd w:id="1"/>"#)
                .and_then(|end| without[..end].rfind("<w:p>"))
                .expect("the paragraph of the second comment");
            format!("{}{start}{}", &without[..at], &without[at..])
        })
    };
    for (case, between) in [("in a paragraph", false), ("between paragraphs", true)] {
        let mut original = marked(false, between);
        let mut edited = marked(true, between);
        let edited = comments_numbered(
            &mut edited,
            &[(0, 7), (1, 9)],
            &["document.xml", "comments.xml"],
        );
        let mut doc = redline(reopen(&mut original), &edited);
        assert!(doc.validate().unwrap().is_valid(), "{case}");
        assert_eq!(
            story_texts(&accepted(&mut doc)),
            story_texts(&edited),
            "{case}"
        );
        assert_eq!(
            story_texts(&rejected(&mut doc)),
            story_texts(&marked(false, between)),
            "{case}"
        );
    }
}

/// The comment ids of two versions reconcile in every story that holds a
/// range mark, and a comment the original does not hold takes a fresh id
/// where the original uses its own for another comment.
#[test]
fn comment_ids_follow_in_a_header_and_a_new_comment_avoids_an_id_the_original_uses() {
    let dated = || oxoffice_docx::TextCommentOptions {
        date: oxoffice_docx::CommentDate::At("2026-12-11T10:00:00Z"),
        ..Default::default()
    };
    // The comment of a header: its marks moved there from the body.
    let in_header = |body: &str| {
        let mut doc = doc_with(&[body]);
        doc.set_header("Head");
        doc.add_comment_on_text("fox", "Ada", "One", dated())
            .unwrap();
        let mut doc = reopen(&mut doc);
        let mut doc = with_part(&mut doc, "document.xml", |xml| {
            xml.replace(r#"<w:commentRangeStart w:id="0"/>"#, "")
                .replace(r#"<w:commentRangeEnd w:id="0"/>"#, "")
                .replace(
                    r#"<w:r><w:rPr><w:rStyle w:val="CommentReference"/></w:rPr><w:commentReference w:id="0"/></w:r>"#,
                    "",
                )
        });
        with_part(&mut doc, "header1.xml", |xml| {
            xml.replace(
                "<w:p><w:r><w:t>Head</w:t></w:r></w:p>",
                concat!(
                    r#"<w:p><w:commentRangeStart w:id="0"/><w:r><w:t>Head</w:t></w:r><w:commentRangeEnd w:id="0"/>"#,
                    r#"<w:r><w:rPr><w:rStyle w:val="CommentReference"/></w:rPr><w:commentReference w:id="0"/></w:r></w:p>"#,
                ),
            )
        })
    };
    let mut original = in_header("The quick brown fox");
    let mut edited = in_header("The quick brown fox jumps");
    let edited = comments_numbered(&mut edited, &[(0, 4)], &["comments.xml", "header1.xml"]);
    let mut doc = redline(reopen(&mut original), &edited);
    assert!(doc.validate().unwrap().is_valid());
    assert_eq!(story_texts(&accepted(&mut doc)), story_texts(&edited));
    assert_eq!(
        story_texts(&rejected(&mut doc)),
        story_texts(&in_header("The quick brown fox"))
    );

    // Original: X (0) and Y (1). Edited: X numbered 5 and a new comment Z
    // numbered 0, the id the original gives X.
    let marked = |second: &str| {
        let mut doc = doc_with(&["The quick brown fox jumps", "Second line", "Third line"]);
        doc.add_comment_on_text("fox", "Ada", "X", dated()).unwrap();
        doc.add_comment_on_text("Third", "Ada", second, dated())
            .unwrap();
        reopen(&mut doc)
    };
    let mut original = marked("Y");
    // The new comment is the third written, and keeps its paragraph id once
    // the second is removed, as the comments of a producer have their own.
    let mut edited = {
        let mut doc = doc_with(&["The quick brown fox jumps", "Second line", "Third line"]);
        doc.add_comment_on_text("fox", "Ada", "X", dated()).unwrap();
        let dummy = doc
            .add_comment_on_text("Second", "Ada", "-", dated())
            .unwrap();
        doc.add_comment_on_text("Third", "Ada", "Z", dated())
            .unwrap();
        doc.remove_comment(dummy).unwrap();
        reopen(&mut doc)
    };
    let edited = comments_numbered(
        &mut edited,
        &[(0, 5), (2, 0)],
        &["document.xml", "comments.xml"],
    );
    let mut doc = redline(reopen(&mut original), &edited);
    assert!(doc.validate().unwrap().is_valid());
    assert_eq!(story_texts(&accepted(&mut doc)), story_texts(&edited));
    assert_eq!(story_texts(&rejected(&mut doc)), story_texts(&marked("Y")));

    // Original: X (0) on "fox". Edited: X removed, and an unrelated comment
    // by another author on "Third", numbered 0 too: it takes a fresh id, as
    // X stays in the redline under 0. The same comment with its text edited
    // keeps its id, and its text is compared, also when its date changed: it
    // keeps its paragraph id.
    let one = |anchor: &str, author: &str, note: &str, date: &'static str| {
        let mut doc = doc_with(&["The quick brown fox jumps", "Second line", "Third line"]);
        let options = oxoffice_docx::TextCommentOptions {
            date: oxoffice_docx::CommentDate::At(date),
            ..Default::default()
        };
        doc.add_comment_on_text(anchor, author, note, options)
            .unwrap();
        reopen(&mut doc)
    };
    const CREATED: &str = "2026-12-11T10:00:00Z";
    // The unrelated comment is the second written, with its own paragraph
    // id, then numbered 0.
    let unrelated = {
        let mut doc = doc_with(&["The quick brown fox jumps", "Second line", "Third line"]);
        let dummy = doc
            .add_comment_on_text("Second", "Ada", "-", dated())
            .unwrap();
        doc.add_comment_on_text("Third", "Bob", "Z", dated())
            .unwrap();
        doc.remove_comment(dummy).unwrap();
        let mut doc = reopen(&mut doc);
        comments_numbered(&mut doc, &[(1, 0)], &["document.xml", "comments.xml"])
    };
    for edited in [
        unrelated,
        one("fox", "Ada", "X edited", CREATED),
        one("fox", "Ada", "X edited", "2026-12-11T10:00:01Z"),
    ] {
        let mut doc = redline(one("fox", "Ada", "X", CREATED), &edited);
        assert!(doc.validate().unwrap().is_valid());
        assert_eq!(story_texts(&accepted(&mut doc)), story_texts(&edited));
        assert_eq!(
            story_texts(&rejected(&mut doc)),
            story_texts(&one("fox", "Ada", "X", CREATED))
        );
    }
}

#[test]
fn a_paragraph_holding_a_comment_a_bookmark_or_a_link_tracks_its_properties_change() {
    // Such a paragraph is compared whole at run granularity, and a change
    // of its properties or of its mark's run properties is tracked there
    // too, with or without a change of its text.
    let paragraph = |properties: &str, markers: &str, text: &str| match markers {
        "bookmark" => format!(
            r#"<w:p>{properties}<w:bookmarkStart w:id="1" w:name="Here"/><w:r><w:t>{text}</w:t></w:r><w:bookmarkEnd w:id="1"/></w:p>"#
        ),
        "link" => format!(
            r#"<w:p>{properties}<w:hyperlink w:anchor="Here"><w:r><w:t>{text}</w:t></w:r></w:hyperlink></w:p>"#
        ),
        _ => format!("<w:p>{properties}<w:r><w:t>{text}</w:t></w:r></w:p>"),
    };
    let build = |properties: &str, markers: &str, text: &str| {
        let mut doc = doc_with_body(&format!(
            "{}{}",
            paragraph(properties, markers, text),
            plain("After")
        ));
        if markers == "comment" {
            let at = |run_index| oxoffice_docx::RunPosition {
                body_index: 0,
                run_index,
            };
            doc.add_comment_with_date(
                oxoffice_docx::RunRange {
                    start: at(0),
                    end: at(1),
                },
                "Ada",
                None,
                "Note.",
                oxoffice_docx::CommentDate::Undated,
            )
            .unwrap();
        }
        doc
    };
    for markers in ["comment", "bookmark", "link"] {
        for properties in [
            r#"<w:pPr><w:rPr><w:rFonts w:hint="eastAsia"/></w:rPr></w:pPr>"#,
            r#"<w:pPr><w:rPr><w:b/></w:rPr></w:pPr>"#,
            r#"<w:pPr><w:jc w:val="center"/></w:pPr>"#,
        ] {
            for edited_text in ["Text", "Text changed"] {
                super::no_change::resolves_both_ways(
                    || build(properties, markers, "Text"),
                    || build("", markers, edited_text),
                    &format!("{markers}, {properties}, {edited_text:?}"),
                );
            }
        }
    }
}
