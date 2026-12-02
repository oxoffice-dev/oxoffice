//! Speaker notes (set, read, edit, clear, through slide reorder, duplication
//! and removal, on the decks of every corpus editor) and slide comments
//! (authors, comments, replies, resolution, removal, anchors, legacy parts).

use std::io::Cursor;
use std::sync::OnceLock;

use oxoffice_opc::OpcPackage;
use oxoffice_opc::relationship::rel_types;
use oxoffice_pptx::{
    Comment, CommentAuthor, CommentConversionLoss, CommentReply, Emu, Error, Presentation,
    ValidationIssue,
};

use crate::support::{corpus_deck, new_deck, reopen};

/// The speaker notes of the Highlights slide in every corpus deck.
const HIGHLIGHTS_NOTES: &str = "Start with the revenue story, then churn.";

const ADA: &str = "{11111111-1111-1111-1111-111111111111}";
const GRACE: &str = "{22222222-2222-2222-2222-222222222222}";
const MONDAY: &str = "2026-11-16T09:30:00Z";
const TUESDAY: &str = "2026-11-17T14:05:10.250+01:00";

/// A braced GUID for comment and reply ids: `guid(7)`.
fn guid(n: u32) -> String {
    format!("{{00000000-0000-4000-8000-{n:012}}}")
}

/// A new deck with `count` blank slides.
fn blank_deck(count: usize) -> Presentation {
    let mut prs = new_deck();
    let blank = (0..prs.layout_count())
        .find(|&index| prs.layout_name(index) == Some("Blank"))
        .expect("the default template has a Blank layout");
    for _ in 0..count {
        prs.add_slide(blank).expect("blank slide");
    }
    prs
}

/// The notes of every slide, in order.
fn all_notes(prs: &Presentation) -> Vec<Option<String>> {
    prs.slides().map(|slide| slide.notes_text()).collect()
}

fn package_of(prs: &Presentation) -> OpcPackage {
    let bytes = prs.to_bytes().expect("deck saves");
    OpcPackage::from_reader(Cursor::new(bytes)).expect("saved package opens")
}

fn bytes_of(package: &OpcPackage) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).expect("package writes");
    out.into_inner()
}

/// The zip entry names of the saved deck that start with `prefix` and end in
/// `.xml`, so relationship parts are left out.
fn parts_under(prs: &Presentation, prefix: &str) -> Vec<String> {
    package_of(prs)
        .zip_entries()
        .expect("package serialises")
        .into_iter()
        .map(|(name, _)| name)
        .filter(|name| name.starts_with(prefix) && name.ends_with(".xml"))
        .collect()
}

fn part_xml(prs: &Presentation, part_name: &str) -> String {
    let package = package_of(prs);
    let bytes = package
        .get_part(part_name)
        .unwrap_or_else(|| panic!("{part_name} is in the saved deck"));
    String::from_utf8(bytes.to_vec()).expect("part is UTF-8")
}

/// A deck with one blank slide and no notes master, as some generators write.
fn deck_without_notes_master() -> Presentation {
    let mut package = package_of(&blank_deck(1));
    let master = "/ppt/notesMasters/notesMaster1.xml";
    let master_theme = "/ppt/theme/theme2.xml";
    for part in [master, master_theme] {
        package.remove_part(part).expect("template part exists");
        package.remove_part_rels(part);
        package.content_types.remove_override(part);
    }
    package
        .get_part_rels_mut("/ppt/presentation.xml")
        .expect("presentation relationships")
        .items
        .retain(|relationship| relationship.rel_type != rel_types::NOTES_MASTER);
    Presentation::from_bytes(&bytes_of(&package)).expect("deck without notes master opens")
}

fn author(id: &str, name: &str, initials: Option<&str>) -> CommentAuthor {
    let user = name
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_lowercase();
    CommentAuthor::new(id, name, initials, format!("{user}@example.com"), "None")
        .expect("valid author")
}

fn comment(id: &str, author_id: &str, created: &str, text: &str) -> Comment {
    Comment::new(id, author_id, created, text).expect("valid comment")
}

fn reply(id: &str, author_id: &str, created: &str, text: &str) -> CommentReply {
    CommentReply::new(id, author_id, created, text).expect("valid reply")
}

/// A deck of three blank slides with Ada and Grace as comment authors and no
/// comment yet. Built once: every comment edit saves and reopens the deck.
fn reviewed_deck() -> Presentation {
    static DECK: OnceLock<Presentation> = OnceLock::new();
    DECK.get_or_init(|| {
        let mut prs = blank_deck(3);
        prs.add_comment_author(author(ADA, "Ada Lovelace", Some("AL")))
            .unwrap();
        prs.add_comment_author(author(GRACE, "Grace Hopper", Some("GH")))
            .unwrap();
        prs
    })
    .clone()
}

fn comment_texts(prs: &Presentation, slide: usize) -> Vec<String> {
    prs.comments(slide)
        .unwrap_or_default()
        .iter()
        .map(Comment::text)
        .collect()
}

fn reply_texts(comment: &Comment) -> Vec<String> {
    comment.replies().iter().map(CommentReply::text).collect()
}

/// The bytes of a one-slide deck whose comment parts are shaped like
/// PowerPoint 365's: a `modernComment_*` part with a slide anchor, a position
/// and a reply, and an author with a PowerPoint user id. `created` is the
/// date written on the comment and its reply.
fn powerpoint_comment_deck(created: &str) -> Vec<u8> {
    const AUTHOR: &str = "{CD37207E-7903-4ED4-8AE8-017538D2DF7E}";
    const COMMENT: &str = "{62A8A96D-E5A8-4BFC-B993-A6EAE3907CAD}";
    const REPLY: &str = "{0F8C8C0A-5D35-4F7E-9B53-3C1D2A9A6E11}";
    let mut prs = blank_deck(1);
    prs.add_comment_author(author(AUTHOR, "placeholder", None))
        .unwrap();
    prs.add_comment(0, comment(COMMENT, AUTHOR, MONDAY, "placeholder"))
        .unwrap();
    let slide_id = prs.slide(0).unwrap().id();
    let mut package = package_of(&prs);

    package.set_part(
        "/ppt/authors.xml",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p188:authorLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p188="http://schemas.microsoft.com/office/powerpoint/2018/8/main"><p188:author id="{AUTHOR}" name="Grace Hopper" initials="GH" userId="S::grace@example.com::5b7f2c9e-1d4a-4c39-8f0e-2a6b1c3d4e5f" providerId="AD"/></p188:authorLst>"#
        )
        .into_bytes(),
    );
    let modern = "/ppt/comments/modernComment_100_4F1B2C3D.xml";
    package.remove_part("/ppt/comments/comment1.xml");
    package
        .content_types
        .remove_override("/ppt/comments/comment1.xml");
    package
        .content_types
        .add_override(modern, "application/vnd.ms-powerpoint.comments+xml");
    package
        .get_part_rels_mut("/ppt/slides/slide1.xml")
        .expect("slide relationships")
        .items
        .iter_mut()
        .find(|relationship| relationship.rel_type == rel_types::POWERPOINT_COMMENTS)
        .expect("comment relationship")
        .target = "../comments/modernComment_100_4F1B2C3D.xml".to_owned();
    package.set_part(
        modern,
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p188:cmLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p188="http://schemas.microsoft.com/office/powerpoint/2018/8/main"><p188:cm id="{COMMENT}" authorId="{AUTHOR}" created="{created}"><pc:sldMkLst xmlns:pc="http://schemas.microsoft.com/office/powerpoint/2013/main/command"><pc:docMk/><pc:sldMk cId="3456789012" sldId="{slide_id}"/></pc:sldMkLst><p188:pos x="10668000" y="152400"/><p188:replyLst><p188:reply id="{REPLY}" authorId="{AUTHOR}" created="{created}"><p188:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Done in v2.</a:t></a:r></a:p></p188:txBody></p188:reply></p188:replyLst><p188:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>Needs a source for this figure.</a:t></a:r></a:p></p188:txBody></p188:cm></p188:cmLst>"#
        )
        .into_bytes(),
    );
    bytes_of(&package)
}

/// A deck of `slides` blank slides whose first slide carries one legacy
/// comment (`p:cmLst`, as PowerPoint 2007 to 2019 wrote them) by a legacy
/// author.
fn deck_with_legacy_comments(slides: usize) -> Presentation {
    with_legacy_comment(&blank_deck(slides))
}

/// `prs` with one legacy comment by a legacy author on its
/// `/ppt/slides/slide1.xml`, the first slide of every corpus deck.
fn with_legacy_comment(prs: &Presentation) -> Presentation {
    let mut package = package_of(prs);
    package.set_part(
        "/ppt/commentAuthors.xml",
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:cmAuthorLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cmAuthor id="1" name="Grace Hopper" initials="GH" lastIdx="1" clrIdx="0"/></p:cmAuthorLst>"#
            .to_vec(),
    );
    package.set_part(
        "/ppt/comments/comment1.xml",
        br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:cmLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cm authorId="1" dt="2016-03-04T10:20:30.000" idx="1"><p:pos x="10" y="10"/><p:text>Legacy remark on the opening slide</p:text></p:cm></p:cmLst>"#
            .to_vec(),
    );
    package.content_types.add_override(
        "/ppt/commentAuthors.xml",
        "application/vnd.openxmlformats-officedocument.presentationml.commentAuthors+xml",
    );
    package.content_types.add_override(
        "/ppt/comments/comment1.xml",
        "application/vnd.openxmlformats-officedocument.presentationml.comments+xml",
    );
    package
        .get_or_create_part_rels("/ppt/presentation.xml")
        .add(
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/commentAuthors",
            "commentAuthors.xml",
        );
    package
        .get_or_create_part_rels("/ppt/slides/slide1.xml")
        .add(rel_types::COMMENTS, "../comments/comment1.xml");
    Presentation::from_bytes(&bytes_of(&package)).expect("deck with legacy comments opens")
}

// Speaker notes.

#[test]
fn notes_on_a_deck_without_a_notes_master_bring_one() {
    let mut prs = deck_without_notes_master();
    assert!(parts_under(&prs, "ppt/notesMasters/").is_empty());

    prs.set_notes_text(0, "Speak slowly.").unwrap();

    let reopened = reopen(&prs);
    assert_eq!(
        reopened.slide(0).unwrap().notes_text().as_deref(),
        Some("Speak slowly.")
    );
    assert_eq!(parts_under(&reopened, "ppt/notesMasters/").len(), 1);
    assert!(reopened.validate().is_empty(), "{:?}", reopened.validate());
}

#[test]
fn cleared_notes_read_back_empty_not_missing() {
    let mut prs = blank_deck(1);
    prs.set_notes_text(0, "Remove me").unwrap();

    prs.set_notes_text(0, "").unwrap();

    assert_eq!(
        reopen(&prs).slide(0).unwrap().notes_text().as_deref(),
        Some("")
    );
}

#[test]
fn the_slide_handle_edits_notes_but_only_the_presentation_creates_them() {
    let mut prs = blank_deck(2);
    let before = prs.to_bytes().unwrap();

    let refused = prs
        .slide_mut(0)
        .unwrap()
        .set_notes_text("Created through the slide")
        .unwrap_err();
    assert!(refused.to_string().contains("no notes part"), "{refused}");
    assert!(matches!(
        prs.set_notes_text(2, "No such slide"),
        Err(Error::UnknownSlideIndex {
            index: 2,
            slide_count: 2
        })
    ));
    assert_eq!(prs.to_bytes().unwrap(), before, "refusals change nothing");

    prs.set_notes_text(0, "Created").unwrap();
    prs.slide_mut(0)
        .unwrap()
        .set_notes_text("Edited through the slide")
        .unwrap();
    assert_eq!(
        reopen(&prs).slide(0).unwrap().notes_text().as_deref(),
        Some("Edited through the slide")
    );
}

#[test]
fn find_and_replace_reaches_speaker_notes() {
    let mut prs = corpus_deck("powerpoint/deck.pptx");

    let count = prs.replace_text("revenue story", "growth story");

    assert_eq!(count, 1);
    assert_eq!(
        reopen(&prs).slide(1).unwrap().notes_text().as_deref(),
        Some("Start with the growth story, then churn.")
    );
}

#[test]
fn notes_added_to_a_corpus_slide_reuse_the_deck_notes_master() {
    for name in [
        "powerpoint/deck.pptx",
        "libreoffice/deck.pptx",
        "authored/deck.pptx",
    ] {
        let mut prs = corpus_deck(name);
        assert_eq!(prs.slide(0).unwrap().notes_text(), None, "{name}");

        prs.set_notes_text(0, "Welcome everyone.").unwrap();

        let reopened = reopen(&prs);
        assert_eq!(
            all_notes(&reopened)[..2],
            [
                Some("Welcome everyone.".to_owned()),
                Some(HIGHLIGHTS_NOTES.to_owned())
            ],
            "{name}"
        );
        assert_eq!(
            parts_under(&reopened, "ppt/notesMasters/").len(),
            1,
            "{name}"
        );
    }
}

#[test]
fn edited_libreoffice_notes_keep_their_font() {
    let mut prs = corpus_deck("libreoffice/deck.pptx");

    prs.set_notes_text(1, "First line\nSecond line").unwrap();

    // The facade has no reader for notes formatting: every new run keeps the
    // 20 pt Arial that LibreOffice wrote on the original one.
    let xml = part_xml(&prs, "/ppt/notesSlides/notesSlide2.xml");
    for line in ["First line", "Second line"] {
        let run = xml
            .split("<a:r>")
            .find(|run| run.contains(&format!("<a:t>{line}</a:t>")))
            .unwrap_or_else(|| panic!("a run holds {line:?}: {xml}"));
        assert!(run.contains(r#"sz="2000""#), "{run}");
        assert!(run.contains(r#"typeface="Arial""#), "{run}");
    }
}

// Comments.

#[test]
fn refused_comment_edits_leave_the_deck_as_it_was() {
    let mut prs = reviewed_deck();
    prs.add_comment(0, comment(&guid(1), ADA, MONDAY, "First"))
        .unwrap();
    let before = prs.to_bytes().unwrap();

    let refusals = [
        prs.add_comment_author(author(ADA, "Another Ada", None)),
        prs.add_comment(0, comment(&guid(2), &guid(99), MONDAY, "Unknown author")),
        prs.add_comment(1, comment(&guid(1), ADA, MONDAY, "Id taken on slide 0")),
        prs.reply_to_comment(0, &guid(1), reply(&guid(1), GRACE, MONDAY, "Same id")),
        prs.reply_to_comment(0, &guid(42), reply(&guid(3), GRACE, MONDAY, "No thread")),
        prs.remove_comment(0, &guid(42)),
        prs.remove_comment(1, &guid(1)),
    ];
    for (index, refusal) in refusals.into_iter().enumerate() {
        assert!(
            matches!(refusal, Err(Error::InvalidPresentationMutation { .. })),
            "refusal {index}: {refusal:?}"
        );
    }
    assert!(matches!(
        prs.add_comment(3, comment(&guid(5), ADA, MONDAY, "No slide")),
        Err(Error::UnknownSlideIndex { index: 3, .. })
    ));
    assert_eq!(prs.to_bytes().unwrap(), before);
}

#[test]
fn comment_ids_authors_and_dates_must_be_well_formed() {
    assert!(CommentAuthor::new("ada", "Ada", None, "ada", "None").is_err());
    assert!(CommentAuthor::new(ADA, "Ada\u{7}", None, "ada", "None").is_err());
    assert!(Comment::new("comment-1", ADA, MONDAY, "text").is_err());
    assert!(Comment::new(guid(1), ADA, "2026-11-16", "text").is_err());
    assert!(Comment::new(guid(1), ADA, "16/11/2026 09:30", "text").is_err());
    assert!(CommentReply::new(guid(1), ADA, "yesterday", "text").is_err());
    assert!(Comment::new(guid(1), ADA, TUESDAY, "an offset date is fine").is_ok());
}

#[test]
fn replies_keep_their_order_authors_and_dates() {
    let mut prs = reviewed_deck();
    prs.add_comment(0, comment(&guid(1), ADA, MONDAY, "Check the totals"))
        .unwrap();
    prs.reply_to_comment(0, &guid(1), reply(&guid(2), GRACE, TUESDAY, "Checked"))
        .unwrap();
    prs.reply_to_comment(0, &guid(1), reply(&guid(3), ADA, TUESDAY, "Thanks!"))
        .unwrap();

    let mut prs = reopen(&prs);
    let thread = &prs.comments(0).unwrap()[0];
    assert_eq!(reply_texts(thread), ["Checked", "Thanks!"]);
    let first = &thread.replies()[0];
    assert_eq!(
        (
            first.id.as_str(),
            first.author_id.as_str(),
            first.created.as_str()
        ),
        (guid(2).as_str(), GRACE, TUESDAY)
    );

    prs.move_reply(0, &guid(1), 1, 0).unwrap();
    assert_eq!(
        reply_texts(&reopen(&prs).comments(0).unwrap()[0]),
        ["Thanks!", "Checked"]
    );
}

#[test]
fn comments_on_a_slide_keep_their_order_and_can_be_reordered() {
    let mut prs = reviewed_deck();
    for (n, text) in [(1, "first"), (2, "second"), (3, "third")] {
        prs.add_comment(0, comment(&guid(n), ADA, MONDAY, text))
            .unwrap();
    }
    let mut prs = reopen(&prs);
    assert_eq!(comment_texts(&prs, 0), ["first", "second", "third"]);

    prs.move_comment(0, 2, 0).unwrap();

    assert_eq!(
        comment_texts(&reopen(&prs), 0),
        ["third", "first", "second"]
    );
}

#[test]
fn resolving_a_comment_marks_its_thread_and_nothing_else() {
    let mut prs = reviewed_deck();
    prs.add_comment(0, comment(&guid(1), ADA, MONDAY, "Fix the legend"))
        .unwrap();
    prs.add_comment(0, comment(&guid(2), ADA, MONDAY, "Open question"))
        .unwrap();
    prs.reply_to_comment(0, &guid(1), reply(&guid(3), GRACE, TUESDAY, "Fixed"))
        .unwrap();

    assert!(
        prs.resolve_comment(0, &guid(3)).is_err(),
        "a reply has no status of its own"
    );
    prs.resolve_comment(0, &guid(1)).unwrap();

    let reopened = reopen(&prs);
    let comments = reopened.comments(0).unwrap();
    assert_eq!(comments[0].status.as_deref(), Some("resolved"));
    assert_eq!(comments[0].replies()[0].status, None);
    assert_eq!(comments[1].status, None);
}

#[test]
fn removing_a_reply_or_a_thread_keeps_the_rest() {
    let mut prs = reviewed_deck();
    prs.add_comment(0, comment(&guid(1), ADA, MONDAY, "Thread"))
        .unwrap();
    prs.add_comment(0, comment(&guid(2), GRACE, MONDAY, "Other"))
        .unwrap();
    for (n, text) in [(3, "keep me"), (4, "drop me")] {
        prs.reply_to_comment(0, &guid(1), reply(&guid(n), GRACE, TUESDAY, text))
            .unwrap();
    }

    prs.remove_comment(0, &guid(4)).unwrap();
    let mut prs = reopen(&prs);
    assert_eq!(comment_texts(&prs, 0), ["Thread", "Other"]);
    assert_eq!(reply_texts(&prs.comments(0).unwrap()[0]), ["keep me"]);

    prs.remove_comment(0, &guid(1)).unwrap();
    assert!(
        prs.remove_comment(0, &guid(3)).is_err(),
        "the replies went with their thread"
    );
    let mut prs = reopen(&prs);
    assert_eq!(comment_texts(&prs, 0), ["Other"]);

    prs.remove_comment(0, &guid(2)).unwrap();
    let reopened = reopen(&prs);
    assert!(reopened.comments(0).unwrap_or_default().is_empty());
    assert!(reopened.validate().is_empty(), "{:?}", reopened.validate());
}

#[test]
fn removing_a_commented_slide_removes_only_its_comments() {
    let mut prs = reviewed_deck();
    prs.add_comment(0, comment(&guid(1), ADA, MONDAY, "Goes with the slide"))
        .unwrap();
    prs.add_comment(1, comment(&guid(2), GRACE, MONDAY, "Stays"))
        .unwrap();

    prs.remove_slide(0).unwrap();

    let reopened = reopen(&prs);
    assert_eq!(comment_texts(&reopened, 0), ["Stays"]);
    assert_eq!(parts_under(&reopened, "ppt/comments/").len(), 1);
    assert_eq!(reopened.comment_authors().len(), 2);
    assert!(reopened.validate().is_empty(), "{:?}", reopened.validate());
}

#[test]
fn a_commented_slide_can_be_copied_by_importing_it_from_a_clone() {
    let mut prs = reviewed_deck();
    prs.add_comment(0, comment(&guid(1), GRACE, MONDAY, "Travels with the copy"))
        .unwrap();
    prs.reply_to_comment(0, &guid(1), reply(&guid(2), ADA, TUESDAY, "Noted"))
        .unwrap();
    let source = prs.clone();

    prs.import_slide(&source, 0, None, Some(1)).unwrap();

    let reopened = reopen(&prs);
    assert_eq!(reopened.len(), 4);
    let original = &reopened.comments(0).unwrap()[0];
    let copy = &reopened.comments(1).unwrap()[0];
    assert_eq!(original.id, guid(1));
    assert_ne!(copy.id, original.id, "the copy has a fresh id");
    assert_eq!(
        (copy.author_id.as_str(), copy.text(), reply_texts(copy)),
        (GRACE, original.text(), vec!["Noted".to_owned()])
    );
    assert_eq!(
        reopened.comment_authors().len(),
        2,
        "authors are not doubled"
    );
    assert!(reopened.comments(2).is_none());
    assert!(reopened.comments(3).is_none());
}

#[test]
fn a_comment_can_point_at_a_shape_or_at_a_span_of_its_text() {
    let mut prs = corpus_deck("powerpoint/deck.pptx");
    let body = prs
        .slide(1)
        .unwrap()
        .shapes()
        .find(|shape| {
            shape
                .text()
                .is_some_and(|text| text.starts_with("Subscription"))
        })
        .and_then(|shape| shape.non_visual_id())
        .expect("the Highlights body has an id");
    prs.add_comment_author(author(ADA, "Ada Lovelace", Some("AL")))
        .unwrap();

    prs.add_comment_at_shape(1, comment(&guid(1), ADA, MONDAY, "Whole list"), body, None)
        .unwrap();
    // "Subscription" is the first 12 UTF-16 units of the body text.
    prs.add_comment_at_shape(
        1,
        comment(&guid(2), ADA, MONDAY, "Which plans?"),
        body,
        Some((0, 12)),
    )
    .unwrap();
    assert!(
        prs.add_comment_at_shape(1, comment(&guid(3), ADA, MONDAY, "x"), 9999, None)
            .is_err(),
        "a missing shape is refused"
    );
    assert!(
        prs.add_comment_at_shape(
            1,
            comment(&guid(3), ADA, MONDAY, "x"),
            body,
            Some((0, 10_000))
        )
        .is_err(),
        "a span past the end of the text is refused"
    );

    let reopened = reopen(&prs);
    let comments = reopened.comments(1).unwrap();
    let slide = format!(r#"sldId="{}""#, reopened.slide(1).unwrap().id());
    let on_shape = String::from_utf8_lossy(comments[0].anchor_xml()).into_owned();
    assert!(on_shape.contains(&slide), "{on_shape}");
    assert!(
        on_shape.contains(&format!(r#"spMk id="{body}""#)),
        "{on_shape}"
    );
    let on_text = String::from_utf8_lossy(comments[1].anchor_xml()).into_owned();
    assert!(on_text.contains(&slide), "{on_text}");
    assert!(on_text.contains(r#"cp="0" len="12""#), "{on_text}");
}

#[test]
fn an_entity_a_comment_keeps_as_written_survives_a_reply() {
    // Character data a comment and its reply keep as written, with an
    // entity in it: the edit that rewrites the part writes it back whole.
    let modern = "/ppt/comments/modernComment_100_4F1B2C3D.xml";
    let prs =
        Presentation::from_bytes(&powerpoint_comment_deck("2026-11-16T09:30:00.503Z")).unwrap();
    let mut package = package_of(&prs);
    let xml = String::from_utf8(package.get_part(modern).unwrap().to_vec()).unwrap();
    let xml = xml.replacen("<p188:pos ", "c&amp;m<p188:pos ", 1).replacen(
        "<p188:txBody>",
        "r&amp;y<p188:txBody>",
        1,
    );
    package.set_part(modern, xml.into_bytes());
    let mut prs = Presentation::from_bytes(&bytes_of(&package)).unwrap();
    let thread_id = prs.comments(0).unwrap()[0].id.clone();

    prs.add_comment_author(author(ADA, "Ada Lovelace", None))
        .unwrap();
    prs.reply_to_comment(0, &thread_id, reply(&guid(1), ADA, TUESDAY, "Source added"))
        .unwrap();
    let xml = part_xml(&reopen(&prs), modern);
    assert!(xml.contains("Source added"), "{xml}");
    for kept in ["c&amp;m<p188:pos ", "r&amp;y<p188:txBody>"] {
        assert!(xml.contains(kept), "{kept}: {xml}");
    }
}

#[test]
fn an_entity_a_notes_slide_keeps_as_written_survives_a_notes_edit() {
    let mut prs = blank_deck(1);
    prs.set_notes_text(0, "First draft").unwrap();
    let mut package = package_of(&prs);
    let notes = "/ppt/notesSlides/notesSlide1.xml";
    let xml = String::from_utf8(package.get_part(notes).unwrap().to_vec()).unwrap();
    let xml = xml.replacen("<p:cSld", "n&amp;s<p:cSld", 1);
    package.set_part(notes, xml.into_bytes());
    let mut prs = Presentation::from_bytes(&bytes_of(&package)).unwrap();

    prs.set_notes_text(0, "Second draft").unwrap();
    let xml = part_xml(&reopen(&prs), notes);
    assert!(xml.contains("Second draft"), "{xml}");
    assert!(xml.contains("n&amp;s<p:cSld"), "{xml}");
}

// A comment date is an xsd:dateTime (MS-PPTX), whose time zone is optional.
#[test]
fn a_comment_dated_in_local_time_opens() {
    let mut prs = Presentation::from_bytes(&powerpoint_comment_deck("2026-11-16T09:30:00.503"))
        .expect("a deck with a comment dated in local time opens");

    let thread = &prs.comments(0).unwrap()[0];
    assert_eq!(thread.created, "2026-11-16T09:30:00.503");
    assert_eq!(thread.replies()[0].created, "2026-11-16T09:30:00.503");
    let thread_id = thread.id.clone();
    prs.add_comment_author(author(ADA, "Ada Lovelace", None))
        .unwrap();
    prs.reply_to_comment(0, &thread_id, reply(&guid(1), ADA, TUESDAY, "Seen"))
        .unwrap();

    let reopened = reopen(&prs);
    let thread = &reopened.comments(0).unwrap()[0];
    assert_eq!(thread.created, "2026-11-16T09:30:00.503");
    let dates: Vec<_> = thread
        .replies()
        .iter()
        .map(|reply| reply.created.as_str())
        .collect();
    assert_eq!(dates, ["2026-11-16T09:30:00.503", TUESDAY]);
}

#[test]
fn a_comment_date_may_omit_its_time_zone_but_not_its_shape() {
    for date in [
        "2026-11-16T09:30:00",
        "2026-11-16T09:30:00.5",
        "2026-11-16T09:30:00Z",
        "2026-11-16T09:30:00-05:00",
    ] {
        assert!(Comment::new(guid(1), ADA, date, "text").is_ok(), "{date}");
        assert!(
            CommentReply::new(guid(1), ADA, date, "text").is_ok(),
            "{date}"
        );
    }
    for date in [
        "2026-11-16T09:30",
        "2026-11-16 09:30:00",
        "2026-11-16T09:30:00.",
        "2026-11-16T09:30:00+0100",
        "2026-11-16T09:30:00 ",
        "2026-02-30T09:30:00",
        "2026-11-16T24:30:00",
    ] {
        assert!(Comment::new(guid(1), ADA, date, "text").is_err(), "{date}");
        assert!(
            CommentReply::new(guid(1), ADA, date, "text").is_err(),
            "{date}"
        );
    }
}

#[test]
fn a_duplicated_comment_anchor_follows_the_copy_and_its_shapes() {
    let body_of = |prs: &Presentation, slide: usize| {
        prs.slide(slide)
            .unwrap()
            .shapes()
            .find(|shape| {
                shape
                    .text()
                    .is_some_and(|text| text.starts_with("Subscription"))
            })
            .and_then(|shape| shape.non_visual_id())
            .expect("the Highlights body has an id")
    };
    let mut prs = corpus_deck("powerpoint/deck.pptx");
    let body = body_of(&prs, 1);
    prs.add_comment_author(author(ADA, "Ada Lovelace", Some("AL")))
        .unwrap();
    prs.add_comment_at_shape(1, comment(&guid(1), ADA, MONDAY, "Whole list"), body, None)
        .unwrap();
    prs.add_comment_at_shape(
        1,
        comment(&guid(2), ADA, MONDAY, "Which plans?"),
        body,
        Some((0, 12)),
    )
    .unwrap();

    prs.duplicate_slide(1).unwrap();

    let reopened = reopen(&prs);
    for (slide, shape) in [(1, body), (2, body_of(&reopened, 2))] {
        let comments = reopened.comments(slide).unwrap();
        let slide_id = format!(r#"sldId="{}""#, reopened.slide(slide).unwrap().id());
        let on_shape = String::from_utf8_lossy(comments[0].anchor_xml()).into_owned();
        assert!(on_shape.contains(&slide_id), "{on_shape}");
        assert!(
            on_shape.contains(&format!(r#"spMk id="{shape}""#)),
            "{on_shape}"
        );
        let on_text = String::from_utf8_lossy(comments[1].anchor_xml()).into_owned();
        assert!(on_text.contains(&slide_id), "{on_text}");
        assert!(on_text.contains(r#"cp="0" len="12""#), "{on_text}");
    }
}

#[test]
fn a_duplicated_powerpoint_comment_keeps_its_position_and_reply() {
    let mut prs =
        Presentation::from_bytes(&powerpoint_comment_deck("2026-11-16T09:30:00.503Z")).unwrap();

    prs.duplicate_slide(0).unwrap();

    let reopened = reopen(&prs);
    let (original, copy) = (
        &reopened.comments(0).unwrap()[0],
        &reopened.comments(1).unwrap()[0],
    );
    assert_ne!(copy.id, original.id);
    assert_ne!(copy.replies()[0].id, original.replies()[0].id);
    assert_eq!(copy.text(), "Needs a source for this figure.");
    assert_eq!(reply_texts(copy), ["Done in v2."]);
    assert_eq!(copy.author_id, original.author_id);
    let anchor = String::from_utf8_lossy(copy.anchor_xml()).into_owned();
    let copy_slide = format!(r#"sldId="{}""#, reopened.slide(1).unwrap().id());
    assert!(anchor.contains(&copy_slide), "{anchor}");
    let comment_parts = parts_under(&reopened, "ppt/comments/");
    assert_eq!(comment_parts.len(), 2, "{comment_parts:?}");
    let copied: Vec<_> = comment_parts
        .iter()
        .filter(|name| !name.contains("modernComment_100_4F1B2C3D"))
        .collect();
    let xml = part_xml(&reopened, &format!("/{}", copied[0]));
    assert!(
        xml.contains(r#"<p188:pos x="10668000" y="152400"/>"#),
        "{xml}"
    );
    assert!(reopened.validate().is_empty(), "{:?}", reopened.validate());
}

#[test]
fn a_duplicated_legacy_thread_keeps_its_reply_on_the_copied_parent() {
    // Slide 5 holds a legacy comment by author 2 (index 1) and a reply by
    // author 1 (index 2) whose parent is that comment, as PowerPoint wrote them.
    let mut prs = corpus_deck("powerpoint/training.pptx");
    prs.duplicate_slide(4).unwrap();

    let reopened = reopen(&prs);
    assert!(reopened.validate().is_empty(), "{:?}", reopened.validate());
    let package = package_of(&reopened);
    let mut comment_parts = package
        .parts
        .keys()
        .filter(|part| part.starts_with("/ppt/slides/slide"))
        .filter_map(|slide| {
            let relationships = package.get_part_rels(slide)?;
            let relationship = relationships.get_by_type(rel_types::COMMENTS)?;
            Some(OpcPackage::resolve_rel_target(slide, &relationship.target).to_string())
        })
        .collect::<Vec<_>>();
    comment_parts.sort();
    comment_parts.dedup();
    assert_eq!(
        comment_parts.len(),
        3,
        "each commented slide has its own part"
    );
    let comments_of = |slide: &str| {
        let relationship = package
            .get_part_rels(slide)?
            .get_by_type(rel_types::COMMENTS)?;
        Some(OpcPackage::resolve_rel_target(slide, &relationship.target).to_string())
    };
    assert_eq!(
        comments_of("/ppt/slides/slide3.xml").as_deref(),
        Some("/ppt/comments/comment1.xml")
    );
    assert_eq!(
        comments_of("/ppt/slides/slide5.xml").as_deref(),
        Some("/ppt/comments/comment2.xml"),
        "the source keeps its own part, the copy takes the new one"
    );
    let copy = comment_parts
        .iter()
        .find(|part| !part.ends_with("/comment1.xml") && !part.ends_with("/comment2.xml"))
        .expect("the copy's part is new");

    let original = part_xml(&reopened, "/ppt/comments/comment2.xml");
    assert!(original.contains(r#"authorId="2" dt="2026-11-21T09:00:00" idx="1""#));
    assert!(original.contains(r#"parentCm authorId="2" idx="1""#));
    let copied = part_xml(&reopened, copy);
    assert!(
        copied.contains(r#"authorId="2" dt="2026-11-21T09:00:00" idx="2""#),
        "{copied}"
    );
    assert!(
        copied.contains(r#"authorId="1" dt="2026-11-21T14:30:00" idx="3""#),
        "{copied}"
    );
    assert!(
        copied.contains(r#"parentCm authorId="2" idx="2""#),
        "the reply points at the copied comment: {copied}"
    );
}

#[test]
fn validate_names_a_comment_part_two_slides_share_and_the_deck_still_saves() {
    // oxoffice 0.1.0 left such decks after duplicate_slide.
    let prs = deck_with_legacy_comments(2);
    let mut package = package_of(&prs);
    package
        .get_or_create_part_rels("/ppt/slides/slide2.xml")
        .add(rel_types::COMMENTS, "../comments/comment1.xml");
    let mut prs = Presentation::from_bytes(&bytes_of(&package)).unwrap();
    let shared = ValidationIssue::SharedSlidePart {
        part: "/ppt/comments/comment1.xml".to_owned(),
        slides: vec![0, 1],
    };
    assert!(prs.validate().contains(&shared), "{:?}", prs.validate());
    assert_eq!(
        shared.to_string(),
        "/ppt/comments/comment1.xml belongs to one slide but slides 1, 2 relate to it"
    );
    // Reported, not blocking: the deck still saves and edits.
    prs.set_notes_text(0, "kept").unwrap();
    let reopened = reopen(&prs);
    assert!(reopened.validate().contains(&shared));
}

#[test]
fn a_duplicated_slide_gets_its_own_copy_of_its_legacy_comments() {
    let mut prs = deck_with_legacy_comments(2);
    prs.duplicate_slide(0).unwrap();

    let reopened = reopen(&prs);
    let package = package_of(&reopened);
    let comments_of = |slide: &str| {
        package
            .get_part_rels(slide)
            .and_then(|relationships| relationships.get_by_type(rel_types::COMMENTS))
            .map(|relationship| {
                OpcPackage::resolve_rel_target(slide, &relationship.target).to_string()
            })
    };
    let original = comments_of("/ppt/slides/slide1.xml").expect("the original keeps its comments");
    let copy = comments_of("/ppt/slides/slide3.xml").expect("the copy has legacy comments");
    assert_eq!(original, "/ppt/comments/comment1.xml");
    assert_ne!(copy, original, "the copy has a comment part of its own");
    let copied = part_xml(&reopened, &copy);
    assert!(
        copied.contains("Legacy remark on the opening slide"),
        "{copied}"
    );
    assert!(
        copied.contains(r#"idx="2""#),
        "the copied comment takes its author's next index: {copied}"
    );
    assert!(part_xml(&reopened, &original).contains(r#"idx="1""#));
    assert!(part_xml(&reopened, "/ppt/commentAuthors.xml").contains(r#"lastIdx="2""#));
    assert!(reopened.validate().is_empty(), "{:?}", reopened.validate());

    prs.remove_slide(0).unwrap();
    let reopened = reopen(&prs);
    assert_eq!(
        parts_under(&reopened, "ppt/comments/"),
        [copy.trim_start_matches('/')]
    );
    assert!(part_xml(&reopened, &copy).contains("Legacy remark on the opening slide"));

    prs.remove_slide(0).unwrap();
    assert!(parts_under(&reopen(&prs), "ppt/comments/").is_empty());
    assert!(part_xml(&reopen(&prs), "/ppt/commentAuthors.xml").contains("Grace Hopper"));
}

/// Two slides of `prs` whose second slide relates to the first one's notes
/// slide, as decks edited by oxoffice 0.1.0 can.
fn deck_sharing_notes() -> Presentation {
    let mut prs = blank_deck(2);
    prs.set_notes_text(0, "Shared notes").unwrap();
    let mut package = package_of(&prs);
    let notes = package
        .get_part_rels("/ppt/slides/slide1.xml")
        .and_then(|relationships| relationships.get_by_type(rel_types::NOTES_SLIDE))
        .map(|relationship| relationship.target.clone())
        .expect("slide 1 has notes");
    package
        .get_or_create_part_rels("/ppt/slides/slide2.xml")
        .add(rel_types::NOTES_SLIDE, &notes);
    Presentation::from_bytes(&bytes_of(&package)).unwrap()
}

fn notes_of(prs: &Presentation) -> Vec<Option<String>> {
    prs.slides().map(|slide| slide.notes_text()).collect()
}

fn no_shared_part(prs: &Presentation) -> bool {
    !prs.validate()
        .iter()
        .any(|issue| matches!(issue, ValidationIssue::SharedSlidePart { .. }))
}

/// The slide each slide's notes slide names, by slide index.
fn notes_named_slides(prs: &Presentation) -> Vec<Option<String>> {
    let package = package_of(prs);
    let slides = package
        .get_part_rels("/ppt/presentation.xml")
        .map(|relationships| relationships.get_all_by_type(rel_types::SLIDE))
        .unwrap_or_default();
    let order = elements_in(&part_xml(prs, "/ppt/presentation.xml"), "p:sldId");
    order
        .iter()
        .map(|id| {
            let relationship = slides
                .iter()
                .find(|relationship| relationship.id == *id)
                .expect("slide relationship");
            let slide =
                OpcPackage::resolve_rel_target("/ppt/presentation.xml", &relationship.target);
            let notes = package
                .get_part_rels(&slide)
                .and_then(|relationships| relationships.get_by_type(rel_types::NOTES_SLIDE))
                .map(|relationship| OpcPackage::resolve_rel_target(&slide, &relationship.target))?;
            package
                .get_part_rels(&notes)
                .and_then(|relationships| relationships.get_by_type(rel_types::SLIDE))
                .map(|relationship| {
                    let named = OpcPackage::resolve_rel_target(&notes, &relationship.target);
                    if named == slide {
                        "itself".to_owned()
                    } else {
                        named
                    }
                })
        })
        .collect()
}

/// The `r:id` of every `name` element of `xml`, in order.
fn elements_in(xml: &str, name: &str) -> Vec<String> {
    xml.split(&format!("<{name} "))
        .skip(1)
        .filter_map(|element| element.split("r:id=\"").nth(1)?.split('"').next())
        .map(str::to_owned)
        .collect()
}

#[test]
fn editing_the_notes_one_slide_shares_gives_it_its_own_and_leaves_the_other() {
    type Edit = fn(&mut Presentation, usize);
    let edits: [(&str, Edit); 4] = [
        ("set_notes_text", |prs, slide| {
            prs.set_notes_text(slide, "Edited").unwrap()
        }),
        ("try_replace_slide_text", |prs, slide| {
            prs.try_replace_slide_text(slide, "Shared notes", "Edited", true, None)
                .unwrap();
        }),
        // A committing edit after the notes edit re-reads the package.
        ("set_notes_text then a commit", |prs, slide| {
            prs.set_notes_text(slide, "Edited").unwrap();
            prs.set_slide_number_start(Some(3)).unwrap();
        }),
        // An edit that stages the package, then commits it.
        ("set_notes_text then a hyperlink", |prs, slide| {
            prs.set_notes_text(slide, "Edited").unwrap();
            prs.slide_mut(0)
                .unwrap()
                .add_textbox(Emu(0), Emu(0), Emu(914_400), Emu(457_200))
                .unwrap();
            let shape = prs.slide(0).unwrap().shapes().next().unwrap();
            let shape = shape.non_visual_id().unwrap();
            prs.set_shape_hyperlink(0, shape, Some("https://example.com/"))
                .unwrap();
        }),
    ];
    for (name, edit) in edits {
        for edited in [0, 1] {
            let mut prs = deck_sharing_notes();
            edit(&mut prs, edited);
            let reopened = reopen(&prs);
            let mut expected = vec![Some("Shared notes".to_owned()); 2];
            expected[edited] = Some("Edited".to_owned());
            assert_eq!(notes_of(&reopened), expected, "{name}, slide {edited}");
            assert!(
                reopened.validate().is_empty(),
                "{name}: {:?}",
                reopened.validate()
            );
            assert_eq!(
                notes_named_slides(&reopened),
                [Some("itself".to_owned()), Some("itself".to_owned())],
                "{name}, slide {edited}: each notes slide names its own slide"
            );
        }
    }
}

#[test]
fn replacing_text_in_every_slide_gives_each_slide_its_own_notes() {
    let mut prs = deck_sharing_notes();
    assert_eq!(prs.replace_text("Shared", "Own"), 2);
    let reopened = reopen(&prs);
    assert_eq!(notes_of(&reopened), vec![Some("Own notes".to_owned()); 2]);
    assert!(no_shared_part(&reopened), "{:?}", reopened.validate());
    assert_eq!(
        notes_named_slides(&reopened),
        [Some("itself".to_owned()), Some("itself".to_owned())]
    );
}

#[test]
fn a_refused_notes_edit_leaves_a_shared_notes_slide_shared() {
    // A notes slide without a body placeholder refuses set_notes_text.
    let prs = deck_sharing_notes();
    let mut package = package_of(&prs);
    let notes = package
        .get_part_rels("/ppt/slides/slide1.xml")
        .and_then(|relationships| relationships.get_by_type(rel_types::NOTES_SLIDE))
        .map(|relationship| {
            OpcPackage::resolve_rel_target("/ppt/slides/slide1.xml", &relationship.target)
        })
        .unwrap();
    package.set_part(
        &notes,
        br#"<p:notes xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld></p:notes>"#.to_vec(),
    );
    let mut prs = Presentation::from_bytes(&bytes_of(&package)).unwrap();
    let before = prs.to_bytes().unwrap();
    assert!(prs.set_notes_text(1, "Edited").is_err());
    assert_eq!(
        prs.to_bytes().unwrap(),
        before,
        "a refused edit changes nothing"
    );
}

#[test]
fn removing_a_slide_keeps_the_notes_another_slide_shares() {
    for removed in [0, 1] {
        let mut prs = deck_sharing_notes();
        prs.remove_slide(removed).unwrap();
        let reopened = reopen(&prs);
        assert_eq!(notes_of(&reopened), [Some("Shared notes".to_owned())]);
        assert!(reopened.validate().is_empty(), "{:?}", reopened.validate());
        // The notes slide names the slide that kept it, not the removed one.
        let package = package_of(&reopened);
        let slide = package
            .get_part_rels("/ppt/presentation.xml")
            .and_then(|relationships| relationships.get_by_type(rel_types::SLIDE))
            .map(|relationship| {
                OpcPackage::resolve_rel_target("/ppt/presentation.xml", &relationship.target)
            })
            .expect("one slide left");
        let notes = package
            .get_part_rels(&slide)
            .and_then(|relationships| relationships.get_by_type(rel_types::NOTES_SLIDE))
            .map(|relationship| OpcPackage::resolve_rel_target(&slide, &relationship.target))
            .expect("the slide keeps its notes");
        let named = package
            .get_part_rels(&notes)
            .and_then(|relationships| relationships.get_by_type(rel_types::SLIDE))
            .map(|relationship| OpcPackage::resolve_rel_target(&notes, &relationship.target));
        assert_eq!(
            named.as_deref(),
            Some(slide.as_str()),
            "removed slide {removed}"
        );
    }
}

#[test]
fn a_comment_reads_back_with_its_author_initials_text_and_date() {
    let mut prs = blank_deck(2);
    assert!(prs.comment_authors().is_empty());
    assert!(prs.comments(0).is_none());

    prs.add_comment_author(author(ADA, "Ada Lovelace", Some("AL")))
        .unwrap();
    prs.add_comment(1, comment(&guid(1), ADA, MONDAY, "Is this figure final?"))
        .unwrap();

    let reopened = reopen(&prs);
    assert!(reopened.comments(0).unwrap_or_default().is_empty());
    let [remark] = reopened.comments(1).unwrap() else {
        panic!("one comment on the second slide");
    };
    assert_eq!(remark.id, guid(1));
    assert_eq!(remark.text(), "Is this figure final?");
    assert_eq!(remark.created, MONDAY);
    assert_eq!(remark.status, None);
    assert!(remark.replies().is_empty());
    let writer = reopened
        .comment_authors()
        .iter()
        .find(|listed| listed.id == remark.author_id)
        .expect("the comment author is listed");
    assert_eq!(writer.name, "Ada Lovelace");
    assert_eq!(writer.initials.as_deref(), Some("AL"));
    assert_eq!(writer.user_id, "ada@example.com");
    assert_eq!(writer.provider_id, "None");
}

#[test]
fn comments_stay_with_their_slide_through_a_reorder() {
    let mut prs = reviewed_deck();
    prs.add_comment(0, comment(&guid(1), ADA, MONDAY, "On the title"))
        .unwrap();
    prs.add_comment(2, comment(&guid(2), GRACE, MONDAY, "On the end"))
        .unwrap();
    let reopened = reopen(&prs);
    assert_eq!(comment_texts(&reopened, 0), ["On the title"]);
    assert!(reopened.comments(1).is_none());
    assert_eq!(comment_texts(&reopened, 2), ["On the end"]);

    prs.move_slide(2, 0).unwrap();

    let reopened = reopen(&prs);
    assert_eq!(comment_texts(&reopened, 0), ["On the end"]);
    assert_eq!(comment_texts(&reopened, 1), ["On the title"]);
    assert!(reopened.comments(2).is_none());
}

// Converting modern comments to classic ones, for Google Slides.

/// The corpus deck with, on its Highlights slide (index 1), a thread with a
/// reply, a resolved comment and comments anchored on the body and on a span
/// of its text, by Ada and by Grace.
fn deck_with_modern_threads() -> Presentation {
    let mut prs = corpus_deck("powerpoint/deck.pptx");
    let body = prs
        .slide(1)
        .unwrap()
        .shapes()
        .find(|shape| {
            shape
                .text()
                .is_some_and(|text| text.starts_with("Subscription"))
        })
        .and_then(|shape| shape.non_visual_id())
        .expect("the Highlights body has an id");
    prs.add_comment_author(author(ADA, "Ada Lovelace", Some("AL")))
        .unwrap();
    prs.add_comment_author(author(GRACE, "Grace Hopper", None))
        .unwrap();
    prs.add_comment(1, comment(&guid(1), ADA, MONDAY, "Needs a source & a date"))
        .unwrap();
    prs.reply_to_comment(1, &guid(1), reply(&guid(2), GRACE, TUESDAY, "Added <both>"))
        .unwrap();
    prs.add_comment(1, comment(&guid(3), GRACE, MONDAY, "Old remark"))
        .unwrap();
    prs.resolve_comment(1, &guid(3)).unwrap();
    prs.add_comment_at_shape(1, comment(&guid(4), ADA, MONDAY, "Whole list"), body, None)
        .unwrap();
    prs.add_comment_at_shape(
        1,
        comment(&guid(5), ADA, MONDAY, "Which plans?"),
        body,
        Some((0, 12)),
    )
    .unwrap();
    prs
}

#[test]
fn converting_comments_writes_classic_ones_and_removes_every_modern_part() {
    let mut prs = deck_with_modern_threads();
    let modern_part = {
        let package = package_of(&prs);
        let relationship = package
            .get_part_rels("/ppt/slides/slide2.xml")
            .and_then(|relationships| relationships.get_by_type(rel_types::POWERPOINT_COMMENTS))
            .expect("the slide relates to its modern comments")
            .clone();
        OpcPackage::resolve_rel_target("/ppt/slides/slide2.xml", &relationship.target)
    };

    let converted = prs.convert_comments_to_classic().unwrap();

    let summary = converted
        .iter()
        .map(|comment| {
            (
                comment.slide,
                comment.id.clone(),
                comment.parent_id.clone(),
                comment.losses.clone(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        summary,
        [
            (1, guid(1), None, vec![]),
            (1, guid(2), Some(guid(1)), vec![]),
            (1, guid(3), None, vec![CommentConversionLoss::ResolvedState]),
            (1, guid(4), None, vec![CommentConversionLoss::ShapeAnchor]),
            (
                1,
                guid(5),
                None,
                vec![CommentConversionLoss::TextRangeAnchor]
            ),
        ]
    );
    let reopened = reopen(&prs);
    assert!(reopened.comments(1).is_none());
    assert!(reopened.comment_authors().is_empty());
    let authors = reopened.classic_comment_authors().unwrap();
    let names = authors
        .iter()
        .map(|author| {
            (
                author.name.as_str(),
                author.initials.as_str(),
                author.last_idx,
            )
        })
        .collect::<Vec<_>>();
    // Grace has no initials in the modern list: they are made from her name.
    assert_eq!(
        names,
        [("Ada Lovelace", "AL", 3), ("Grace Hopper", "GH", 2)]
    );
    let ada = authors[0].id;
    let grace = authors[1].id;
    let classic = reopened.classic_comments(1).unwrap();
    let read = classic
        .iter()
        .map(|comment| {
            (
                comment.author_id,
                comment.idx,
                comment.text.as_str(),
                comment.parent,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        read,
        [
            (ada, 1, "Needs a source & a date", None),
            (grace, 1, "Added <both>", Some((ada, 1))),
            (grace, 2, "Old remark", None),
            (ada, 2, "Whole list", None),
            (ada, 3, "Which plans?", None),
        ]
    );
    assert_eq!(classic[1].date.as_deref(), Some(TUESDAY));
    assert_eq!((converted[1].author_id, converted[1].idx), (grace, 1));

    // Nothing modern is left: parts, relationships, overrides, the slide's
    // commentRel extension.
    let package = package_of(&reopened);
    assert!(package.get_part(&modern_part).is_none());
    assert!(package.get_part("/ppt/authors.xml").is_none());
    for (owner, kind) in [
        ("/ppt/slides/slide2.xml", rel_types::POWERPOINT_COMMENTS),
        ("/ppt/presentation.xml", rel_types::POWERPOINT_AUTHORS),
    ] {
        assert!(
            package
                .get_part_rels(owner)
                .is_none_or(|relationships| relationships.get_by_type(kind).is_none()),
            "{owner} still relates to {kind}"
        );
    }
    assert!(
        package.content_types.content_type_for(&modern_part)
            != Some("application/vnd.ms-powerpoint.comments+xml")
    );
    let slide = part_xml(&reopened, "/ppt/slides/slide2.xml");
    assert!(!slide.contains("commentRel"), "{slide}");
    assert!(reopened.validate().is_empty(), "{:?}", reopened.validate());

    // Converting again changes nothing.
    let mut again = reopened.clone();
    assert!(again.convert_comments_to_classic().unwrap().is_empty());
    assert_eq!(again.classic_comments(1).unwrap(), classic);
}

#[test]
fn converted_comments_join_the_slide_classic_part_and_its_authors() {
    let mut prs = with_legacy_comment(&blank_deck(2));
    prs.add_comment_author(author(ADA, "Ada Lovelace", Some("AL")))
        .unwrap();
    prs.add_comment_author(author(GRACE, "Grace Hopper", Some("GH")))
        .unwrap();
    prs.add_comment(0, comment(&guid(1), GRACE, MONDAY, "Modern remark"))
        .unwrap();
    prs.add_comment(1, comment(&guid(2), ADA, MONDAY, "On the second slide"))
        .unwrap();

    prs.convert_comments_to_classic().unwrap();

    let reopened = reopen(&prs);
    // Grace Hopper (GH) is the classic author 1 already: her converted
    // comment takes her next index, in the slide's existing part.
    let first = reopened.classic_comments(0).unwrap();
    let texts = first
        .iter()
        .map(|comment| (comment.author_id, comment.idx, comment.text.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        texts,
        [
            (1, 1, "Legacy remark on the opening slide"),
            (1, 2, "Modern remark")
        ]
    );
    let second = reopened.classic_comments(1).unwrap();
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].text, "On the second slide");
    let authors = reopened.classic_comment_authors().unwrap();
    assert_eq!(authors.len(), 2);
    assert_eq!((authors[0].id, authors[0].last_idx), (1, 2));
    assert_eq!(authors[1].name, "Ada Lovelace");
    assert_eq!(second[0].author_id, authors[1].id);
    assert_eq!(
        parts_under(&reopened, "ppt/comments/").len(),
        2,
        "one classic part per slide"
    );
    assert!(reopened.validate().is_empty(), "{:?}", reopened.validate());
}

#[test]
fn a_converted_deck_duplicates_and_imports_its_classic_comments() {
    let mut prs = deck_with_modern_threads();
    prs.convert_comments_to_classic().unwrap();

    let mut duplicated = reopen(&prs);
    duplicated.duplicate_slide(1).unwrap();
    let reopened = reopen(&duplicated);
    let copy = reopened.classic_comments(2).unwrap();
    assert_eq!(copy.len(), 5);
    // The copied reply still names its copied thread.
    assert_eq!(copy[1].parent, Some((copy[0].author_id, copy[0].idx)));
    assert!(reopened.validate().is_empty(), "{:?}", reopened.validate());

    let mut destination = blank_deck(1);
    destination
        .import_slide(&reopen(&prs), 1, None, None)
        .unwrap();
    let imported = reopen(&destination);
    let comments = imported.classic_comments(1).unwrap();
    assert_eq!(comments.len(), 5);
    assert_eq!(comments[1].text, "Added <both>");
    assert_eq!(
        comments[1].parent,
        Some((comments[0].author_id, comments[0].idx))
    );
    assert!(imported.validate().is_empty(), "{:?}", imported.validate());
}

#[test]
fn a_converted_comment_keeps_its_position_and_the_slide_its_other_extensions() {
    // PowerPoint's comment sits at x 10668000, y 152400 EMU; its slide also
    // carries p14:creationId in the same extension list.
    let mut package =
        OpcPackage::from_reader(Cursor::new(powerpoint_comment_deck(MONDAY))).unwrap();
    let slide =
        String::from_utf8(package.get_part("/ppt/slides/slide1.xml").unwrap().to_vec()).unwrap();
    let creation = r#"<p:ext uri="{BB962C8B-B14F-4D97-AF65-F5344CB8AC3E}"><p14:creationId xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" val="1234"/></p:ext>"#;
    assert!(slide.contains("</p:extLst>"), "{slide}");
    package.set_part(
        "/ppt/slides/slide1.xml",
        slide
            .replacen("</p:extLst>", &format!("{creation}</p:extLst>"), 1)
            .into_bytes(),
    );
    let mut prs = Presentation::from_bytes(&bytes_of(&package)).unwrap();

    prs.convert_comments_to_classic().unwrap();

    let reopened = reopen(&prs);
    let classic = reopened.classic_comments(0).unwrap();
    // 1/8 point is 1587.5 EMU.
    assert_eq!(classic[0].position, (6720, 96));
    assert_eq!(
        classic[1].position,
        (6720, 96),
        "a reply sits with its thread"
    );
    let slide = part_xml(&reopened, "/ppt/slides/slide1.xml");
    assert!(slide.contains(r#"<p14:creationId"#), "{slide}");
    assert!(!slide.contains("commentRel"), "{slide}");
}

#[test]
fn slides_that_share_a_classic_part_keep_every_converted_comment() {
    // Decks copied relationship by relationship relate two slides to one
    // classic part.
    let mut package = package_of(&deck_with_legacy_comments(2));
    package
        .get_or_create_part_rels("/ppt/slides/slide2.xml")
        .add(rel_types::COMMENTS, "../comments/comment1.xml");
    let mut prs = Presentation::from_bytes(&bytes_of(&package)).unwrap();
    prs.add_comment_author(author(ADA, "Ada Lovelace", Some("AL")))
        .unwrap();
    prs.add_comment(0, comment(&guid(1), ADA, MONDAY, "On slide one"))
        .unwrap();
    prs.add_comment(1, comment(&guid(2), ADA, MONDAY, "On slide two"))
        .unwrap();
    prs.reply_to_comment(1, &guid(2), reply(&guid(3), ADA, TUESDAY, "Reply on two"))
        .unwrap();

    let converted = prs.convert_comments_to_classic().unwrap();

    assert_eq!(
        converted
            .iter()
            .map(|comment| (comment.slide, comment.idx))
            .collect::<Vec<_>>(),
        [(0, 1), (1, 2), (1, 3)]
    );
    let reopened = reopen(&prs);
    let texts = reopened
        .classic_comments(0)
        .unwrap()
        .into_iter()
        .map(|comment| (comment.text, comment.parent))
        .collect::<Vec<_>>();
    let ada = converted[0].author_id;
    assert_eq!(
        texts,
        [
            ("Legacy remark on the opening slide".to_owned(), None),
            ("On slide one".to_owned(), None),
            ("On slide two".to_owned(), None),
            ("Reply on two".to_owned(), Some((ada, 2))),
        ]
    );
    assert_eq!(reopened.classic_comments(1).unwrap().len(), 4);
}

#[test]
fn a_self_closed_classic_list_is_empty_and_takes_converted_comments() {
    let mut package = package_of(&deck_with_legacy_comments(1));
    package.set_part(
        "/ppt/comments/comment1.xml",
        br#"<p:cmLst xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"/>"#
            .to_vec(),
    );
    let mut prs = Presentation::from_bytes(&bytes_of(&package)).unwrap();
    assert!(prs.classic_comments(0).unwrap().is_empty());
    prs.add_comment_author(author(ADA, "Ada Lovelace", Some("AL")))
        .unwrap();
    prs.add_comment(0, comment(&guid(1), ADA, MONDAY, "Now there is one"))
        .unwrap();

    prs.convert_comments_to_classic().unwrap();

    let reopened = reopen(&prs);
    let comments = reopened.classic_comments(0).unwrap();
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].text, "Now there is one");
    assert!(reopened.validate().is_empty(), "{:?}", reopened.validate());
}

#[test]
fn authors_without_comments_leave_no_classic_part() {
    let mut prs = blank_deck(1);
    prs.add_comment_author(author(ADA, "Ada Lovelace", Some("AL")))
        .unwrap();

    assert!(prs.convert_comments_to_classic().unwrap().is_empty());

    let reopened = reopen(&prs);
    assert!(reopened.comment_authors().is_empty());
    let package = package_of(&reopened);
    assert!(package.get_part("/ppt/authors.xml").is_none());
    assert!(package.get_part("/ppt/commentAuthors.xml").is_none());
    assert!(reopened.validate().is_empty(), "{:?}", reopened.validate());
}

#[test]
fn a_slide_with_classic_comments_imports_into_a_deck_without_classic_authors() {
    let source = deck_with_legacy_comments(1);
    let mut destination = blank_deck(1);

    destination.import_slide(&source, 0, None, None).unwrap();

    let reopened = reopen(&destination);
    let comments = reopened.classic_comments(1).unwrap();
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].text, "Legacy remark on the opening slide");
    assert_eq!(
        reopened.classic_comment_authors().unwrap()[0].name,
        "Grace Hopper"
    );
    assert!(reopened.validate().is_empty(), "{:?}", reopened.validate());
}
