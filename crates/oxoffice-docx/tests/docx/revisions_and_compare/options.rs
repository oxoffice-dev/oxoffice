//! What a comparison marks: granularity, formatting, whitespace, headers, scripts.

use super::*;

// ---- Comparing two versions ----

#[test]
fn word_and_character_granularity_mark_only_what_changed() {
    let original = ["Lorem ipsum dolor sit amet."];
    let edited = doc_with(&["Lorem ipsum DOLOR sit amet."]);
    for granularity in [
        ComparisonGranularity::Word,
        ComparisonGranularity::Character,
    ] {
        let mut doc = doc_with(&original);
        let options = ComparisonOptions {
            granularity,
            ..Default::default()
        };
        doc.compare_with_options(&edited, AUTHOR, DATE, &options)
            .unwrap();
        let deleted = revision_texts(&doc, RevisionKind::Deletion);
        assert_eq!(deleted, ["dolor"], "{granularity:?}");
        let inserted = revision_texts(&doc, RevisionKind::Insertion);
        assert_eq!(inserted, ["DOLOR"], "{granularity:?}");
        assert_eq!(texts(&rejected(&mut doc)), original, "{granularity:?}");
    }
    // Character granularity keeps the letters both words share.
    let mut doc = doc_with(&["colour"]);
    let options = ComparisonOptions {
        granularity: ComparisonGranularity::Character,
        ..Default::default()
    };
    doc.compare_with_options(&doc_with(&["color"]), AUTHOR, DATE, &options)
        .unwrap();
    assert_eq!(revision_texts(&doc, RevisionKind::Deletion), ["u"]);
    assert!(revision_texts(&doc, RevisionKind::Insertion).is_empty());
}

#[test]
fn a_format_change_is_recorded_unless_formatting_is_ignored() {
    let mut edited = Document::new();
    edited.add_paragraph("").add_run("plain").set_bold(true);
    let mut doc = redline(doc_with(&["plain"]), &edited);
    assert_eq!(kinds(&doc), [RevisionKind::RunPropertyChange]);
    let bold = |doc: &Document| doc.paragraph(0).unwrap().runs().all(|run| run.is_bold());
    assert!(bold(&accepted(&mut doc)));
    assert!(!bold(&rejected(&mut doc)));

    let mut ignored = doc_with(&["plain"]);
    let options = ComparisonOptions {
        ignore_formatting: true,
        ..Default::default()
    };
    ignored
        .compare_with_options(&edited, AUTHOR, DATE, &options)
        .unwrap();
    let ignored = reopen(&mut ignored);
    assert!(ignored.revisions().is_empty());
    assert!(!bold(&ignored), "the original side is kept");
}

/// A paragraph that loses its border and changes its words is a property change
/// beside the text change: the border goes, it is not written again empty.
#[test]
fn a_paragraph_that_loses_its_border_and_its_words_compares() {
    let paragraph = |properties: &str, text: &str| {
        doc_with_body(&format!(
            "<w:p><w:pPr>{properties}</w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"
        ))
    };
    let bordered = r#"<w:pBdr><w:bottom w:val="single" w:sz="3" w:space="4" w:color="E2E8F0"/></w:pBdr><w:spacing w:before="300" w:after="80"/>"#;
    let plain = r#"<w:spacing w:before="180" w:after="40"/>"#;
    let word = ComparisonOptions {
        granularity: ComparisonGranularity::Word,
        ..Default::default()
    };
    let mut doc = paragraph(bordered, "Collaboration and comments");
    doc.compare_with_options(&paragraph(plain, "Suggestion mode"), AUTHOR, DATE, &word)
        .unwrap();
    let xml = main_part_xml(&mut doc);
    assert!(
        !xml.contains("<w:pBdr></w:pBdr>") && !xml.contains("<w:pBdr/>"),
        "{xml}"
    );
    assert_eq!(texts(&accepted(&mut doc)), ["Suggestion mode"]);
    assert_eq!(texts(&rejected(&mut doc)), ["Collaboration and comments"]);
}

#[test]
fn a_format_change_of_a_run_holding_a_raw_child_is_recorded_unless_formatting_is_ignored() {
    // Properties added or removed do not move the raw child after them (a
    // VML picture, kept as written): a format change, or none with
    // formatting ignored.
    let picture = r#"<w:pict xmlns:v="urn:schemas-microsoft-com:vml"><v:rect style="width:9pt;height:9pt"/></w:pict>"#;
    let version = |properties: &str| {
        doc_with_body(&format!(
            "<w:p><w:r><w:t>Picture </w:t></w:r><w:r>{properties}{picture}</w:r></w:p>"
        ))
    };
    // Whether the run holding the picture, which stays in it, is bold.
    let bold = |doc: &mut Document| {
        let xml = main_xml(doc);
        let at = xml.find("<w:pict").unwrap();
        let run = &xml[xml[..at].rfind("<w:r>").unwrap()..at];
        assert!(!run.contains("</w:r>") && !run.contains("Picture"), "{xml}");
        run.contains("<w:b/>")
    };
    for (from, to) in [("", "<w:rPr><w:b/></w:rPr>"), ("<w:rPr><w:b/></w:rPr>", "")] {
        for ignore_formatting in [false, true] {
            let case = format!("{from} to {to}, ignore formatting {ignore_formatting}");
            let options = ComparisonOptions {
                ignore_formatting,
                ..ComparisonOptions::default()
            };
            let mut doc = version(from);
            doc.compare_with_options(&version(to), AUTHOR, DATE, &options)
                .unwrap_or_else(|error| panic!("{case}: {error}"));
            let mut doc = reopen(&mut doc);
            assert!(doc.validate().unwrap().is_valid(), "{case}");
            if ignore_formatting {
                assert_eq!(kinds(&doc), [], "{case}");
                assert_eq!(bold(&mut doc), !from.is_empty(), "{case}");
            } else {
                assert_eq!(kinds(&doc), [RevisionKind::RunPropertyChange], "{case}");
                assert_eq!(bold(&mut accepted(&mut doc)), !to.is_empty(), "{case}");
                assert_eq!(bold(&mut rejected(&mut doc)), !from.is_empty(), "{case}");
            }
        }
    }
}

#[test]
fn whitespace_changes_are_recorded_unless_whitespace_is_ignored() {
    let edited = doc_with(&["old tail"]);
    let mut tracked = doc_with(&["old  tail"]);
    tracked.compare(&edited, AUTHOR, DATE).unwrap();
    assert!(!tracked.revisions().is_empty());

    let mut ignored = doc_with(&["old  tail"]);
    let options = ComparisonOptions {
        ignore_whitespace: true,
        ..Default::default()
    };
    ignored
        .compare_with_options(&edited, AUTHOR, DATE, &options)
        .unwrap();
    assert!(ignored.revisions().is_empty());
    assert_eq!(texts(&ignored), ["old  tail"]);
}

#[test]
fn header_changes_are_compared_unless_headers_are_ignored() {
    let with_header = |text: &str| {
        let mut doc = doc_with(&["body"]);
        doc.set_header(text);
        doc
    };
    let edited = with_header("New header");
    let doc = redline(with_header("Old header"), &edited);
    assert_eq!(
        revision_texts(&doc, RevisionKind::Insertion),
        ["New header"]
    );

    let mut ignored = with_header("Old header");
    let options = ComparisonOptions {
        ignored_stories: vec![ComparisonStoryKind::Header],
        ..Default::default()
    };
    ignored
        .compare_with_options(&edited, AUTHOR, DATE, &options)
        .unwrap();
    let ignored = reopen(&mut ignored);
    assert!(ignored.story_revisions().unwrap().is_empty());
    assert_eq!(ignored.header_text().as_deref(), Some("Old header"));
}

#[test]
fn author_names_with_markup_characters_tabs_and_line_ends_and_offset_dates_survive_the_redline() {
    let author = "Ada & \"Bob\"\t<QA>\nteam\r";
    let date = "2026-11-21T09:00:00+01:00";
    let mut doc = doc_with(&["old"]);
    doc.compare(&doc_with(&["new"]), author, date).unwrap();
    let doc = reopen(&mut doc);
    assert!(!doc.revisions().is_empty());
    for revision in doc.revisions() {
        assert_eq!(revision.author(), author);
        assert_eq!(revision.timestamp(), Some(date));
    }
}

#[test]
fn rtl_and_cjk_text_compare_by_character() {
    let original = ["مرحبا بالعالم", "שלום עולם", "東京は大きい都市です"];
    let edited = ["مرحبا بالجميع", "שלום לכולם", "大阪は大きい都市です"];
    let mut doc = doc_with(&original);
    let options = ComparisonOptions {
        granularity: ComparisonGranularity::Character,
        ..Default::default()
    };
    doc.compare_with_options(&doc_with(&edited), AUTHOR, DATE, &options)
        .unwrap();
    let mut doc = reopen(&mut doc);
    let deleted = revision_texts(&doc, RevisionKind::Deletion);
    assert!(deleted.contains(&"東京".to_owned()), "{deleted:?}");
    assert!(revision_texts(&doc, RevisionKind::Insertion).contains(&"大阪".to_owned()));
    assert_eq!(texts(&accepted(&mut doc)), edited);
    assert_eq!(texts(&rejected(&mut doc)), original);
}

#[test]
fn accept_existing_compares_the_accepted_view_of_each_input_and_says_so() {
    let ins = |text: &str| {
        format!(
            r#"<w:ins w:id="1" w:author="Earlier" w:date="2026-01-01T00:00:00Z"><w:r><w:t>{text}</w:t></w:r></w:ins>"#
        )
    };
    let del = |text: &str| {
        format!(
            r#"<w:del w:id="2" w:author="Earlier" w:date="2026-01-01T00:00:00Z"><w:r><w:delText>{text}</w:delText></w:r></w:del>"#
        )
    };
    let body = |held: &str| {
        doc_with_body(&format!(
            r#"<w:p><w:r><w:t>Term.</w:t></w:r></w:p><w:p><w:r><w:t xml:space="preserve">Kept </w:t></w:r>{held}</w:p>"#
        ))
    };
    let plain = |text: &str| format!(r#"<w:r><w:t>{text}</w:t></w:r>"#);
    // A text moved to the end of the paragraph, and a run made bold.
    let moved = |text: &str| {
        let who = r#"w:author="Earlier" w:date="2026-01-01T00:00:00Z""#;
        format!(
            concat!(
                r#"<w:moveFromRangeStart w:id="10" w:name="m" {0}/><w:moveFrom w:id="11" {0}><w:r><w:delText>later </w:delText></w:r></w:moveFrom><w:moveFromRangeEnd w:id="10"/>"#,
                r#"<w:r><w:t xml:space="preserve">{1}</w:t></w:r>"#,
                r#"<w:moveToRangeStart w:id="12" w:name="m" {0}/><w:moveTo w:id="13" {0}><w:r><w:t>later</w:t></w:r></w:moveTo><w:moveToRangeEnd w:id="12"/>"#,
            ),
            who, text
        )
    };
    let bold = |text: &str| {
        format!(
            r#"<w:r><w:rPr><w:b/><w:rPrChange w:id="20" w:author="Earlier" w:date="2026-01-01T00:00:00Z"><w:rPr/></w:rPrChange></w:rPr><w:t>{text}</w:t></w:r>"#
        )
    };
    // original, edited, notes, accepted redline, rejected redline.
    type Row<'a> = (String, String, &'a [&'a str], &'a [&'a str], &'a [&'a str]);
    let rows: [Row; 6] = [
        (
            ins("clause.") + &del("old."),
            plain("clause amended."),
            &["accepted 2 existing tracked revisions of the original before comparing"],
            &["Term.", "Kept clause amended."],
            &["Term.", "Kept clause."],
        ),
        (
            plain("clause."),
            ins("clause amended.") + &del("extra."),
            &["accepted 2 existing tracked revisions of the edited version before comparing"],
            &["Term.", "Kept clause amended."],
            &["Term.", "Kept clause."],
        ),
        (
            ins("clause."),
            ins("clause amended."),
            &[
                "accepted 1 existing tracked revision of the original before comparing",
                "accepted 1 existing tracked revision of the edited version before comparing",
            ],
            &["Term.", "Kept clause amended."],
            &["Term.", "Kept clause."],
        ),
        (
            moved("clause. "),
            plain("clause. later amended."),
            &["accepted 2 existing tracked revisions of the original before comparing"],
            &["Term.", "Kept clause. later amended."],
            &["Term.", "Kept clause. later"],
        ),
        (
            bold("clause."),
            plain("clause amended."),
            &["accepted 1 existing tracked revision of the original before comparing"],
            &["Term.", "Kept clause amended."],
            &["Term.", "Kept clause."],
        ),
        (
            plain("clause."),
            plain("clause amended."),
            &[],
            &["Term.", "Kept clause amended."],
            &["Term.", "Kept clause."],
        ),
    ];
    for (index, (from, to, notes, accepts, rejects)) in rows.into_iter().enumerate() {
        let mut edited = body(&to);
        let edited_before = edited.to_bytes().unwrap();
        // Held, the change is refused and the refusal names the option; when
        // neither input holds a revision, there is nothing to refuse.
        let mut refused = body(&from);
        let refused_before = refused.to_bytes().unwrap();
        let result = refused.compare(&edited, AUTHOR, DATE);
        if notes.is_empty() {
            result.unwrap();
        } else {
            let message = result.unwrap_err().to_string();
            assert!(
                message.contains("accept_existing=True"),
                "row {index}: {message}"
            );
            assert_eq!(refused.to_bytes().unwrap(), refused_before, "row {index}");
        }
        let mut doc = body(&from);
        let options = ComparisonOptions {
            accept_existing: true,
            ..Default::default()
        };
        let diagnostics = doc
            .compare_with_options(&edited, AUTHOR, DATE, &options)
            .unwrap_or_else(|error| panic!("row {index}: {error}"));
        let said: Vec<_> = diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(said, notes, "row {index}");
        assert_eq!(edited.to_bytes().unwrap(), edited_before, "row {index}");
        assert_eq!(texts(&accepted(&mut doc)), accepts, "row {index} accepted");
        assert_eq!(texts(&rejected(&mut doc)), rejects, "row {index} rejected");
    }
}
