//! Comments: adding them on text, on run ranges and in other stories, author,
//! initials and date, reply threads, the done state, editing, moving and
//! removing them, and the comments Word, Google Docs and LibreOffice saved.

use std::io::Cursor;

use oxoffice_docx::paragraph::ParagraphItemRef;
use oxoffice_docx::{
    CommentDate, CommentRef, ContentLocation, ControlBlock, Document, HalfPoint, RunItemRef,
    RunPosition, RunRange, StoryKind, StoryRangeKind, StoryRunPosition, StoryRunRange,
    StyleBuilder, StyleType, TextCommentOptions, Twips,
};
use oxoffice_opc::OpcPackage;

use crate::support::{doc_with, doc_with_body, reopen, texts, with_body};

/// The body story of `doc`.
fn body_story(doc: &Document) -> oxoffice_docx::StoryId {
    doc.stories()
        .unwrap()
        .into_iter()
        .find(|story| story.kind() == StoryKind::Body)
        .unwrap()
}

/// Runs `start_run..end_run`, from body paragraph `start` to body paragraph `end`.
fn run_range(start: usize, start_run: usize, end: usize, end_run: usize) -> RunRange {
    RunRange {
        start: RunPosition {
            body_index: start,
            run_index: start_run,
        },
        end: RunPosition {
            body_index: end,
            run_index: end_run,
        },
    }
}

/// Runs `start_run..end_run` of the story paragraph at `location`.
fn story_range(location: &ContentLocation, start_run: usize, end_run: usize) -> StoryRunRange {
    StoryRunRange {
        start: StoryRunPosition {
            location: location.clone(),
            run_index: start_run,
        },
        end: StoryRunPosition {
            location: location.clone(),
            run_index: end_run,
        },
    }
}

/// The first paragraph of the `nth` story of this kind, in story order.
fn story_paragraph(doc: &Document, kind: StoryKind, nth: usize) -> ContentLocation {
    let story = doc
        .stories()
        .expect("stories")
        .into_iter()
        .filter(|story| story.kind() == kind)
        .nth(nth)
        .unwrap_or_else(|| panic!("{kind:?} story {nth} exists"));
    doc.story_items(&story).expect("story items")[0]
        .location()
        .clone()
}

/// Comment `id`, as `Document::comments` lists it.
fn comment(doc: &Document, id: i32) -> CommentRef<'_> {
    doc.comments()
        .into_iter()
        .find(|comment| comment.id() == id)
        .unwrap_or_else(|| panic!("comment {id} exists"))
}

/// The story kind where the anchor of comment `id` starts.
fn anchor_kind(doc: &Document, id: i32) -> StoryKind {
    doc.comment_anchor(id)
        .expect("anchor reads")
        .expect("comment has a range")
        .start
        .location
        .story()
        .kind()
}

/// The comment ids marked in the body paragraphs (range starts, range ends
/// and references), in document order.
fn comment_marks(doc: &Document) -> Vec<i32> {
    let mut marks = Vec::new();
    for paragraph in doc.paragraphs() {
        for item in paragraph.items() {
            match item {
                ParagraphItemRef::CommentRangeStart { id, .. }
                | ParagraphItemRef::CommentRangeEnd { id, .. } => marks.push(id),
                ParagraphItemRef::Run(run) => {
                    marks.extend(run.items().filter_map(|item| match item {
                        RunItemRef::CommentReference(id) => Some(id),
                        _ => None,
                    }))
                }
                _ => {}
            }
        }
    }
    marks
}

/// "Before", a 2 x 2 table (north, south / east, west), "After".
fn table_doc() -> Document {
    let mut doc = doc_with(&["Before"]);
    let mut table = doc.add_table(2, 2);
    for (row, col, text) in [
        (0, 0, "north"),
        (0, 1, "south"),
        (1, 0, "east"),
        (1, 1, "west"),
    ] {
        table.cell(row, col).expect("cell").set_text(text);
    }
    doc.add_paragraph("After");
    doc
}

#[test]
fn author_initials_and_date_read_back_as_given() {
    let mut doc = doc_with(&["Hello brave world"]);
    let full = doc
        .add_comment_on_text(
            "brave",
            "Ada Lovelace",
            "Which one?",
            TextCommentOptions {
                initials: Some("AL"),
                date: CommentDate::At("2026-11-20T10:00:00Z"),
                ..Default::default()
            },
        )
        .unwrap();
    let bare = doc
        .add_comment_on_text(
            "world",
            "",
            "No initials, no date",
            TextCommentOptions {
                date: CommentDate::Undated,
                ..Default::default()
            },
        )
        .unwrap();

    let doc = reopen(&mut doc);
    let full = comment(&doc, full);
    assert_eq!(full.author(), Some("Ada Lovelace"));
    assert_eq!(full.initials(), Some("AL"));
    assert_eq!(full.date(), Some("2026-11-20T10:00:00Z"));
    assert_eq!(full.text(), "Which one?");
    assert_eq!(full.anchor_text().unwrap().as_deref(), Some("brave"));
    assert_eq!(full.parent_id(), None);
    assert_eq!(full.resolved(), Some(false));
    let bare = comment(&doc, bare);
    assert_eq!(bare.author(), Some(""));
    assert_eq!(bare.initials(), None);
    assert_eq!(bare.date(), None);
    assert_eq!(texts(&doc), ["Hello brave world"]);
}

#[test]
fn anchors_the_main_story_search_cannot_find_are_refused() {
    let mut doc = doc_with(&["end of one", "start of two"]);
    doc.set_header("Header words");
    let before = doc.to_bytes().unwrap();

    let empty = doc
        .add_comment_on_text(
            "",
            "Ada",
            "Nothing",
            TextCommentOptions {
                date: CommentDate::Undated,
                ..Default::default()
            },
        )
        .unwrap_err();
    assert!(empty.to_string().contains("must not be empty"), "{empty}");
    // One match never spans two paragraphs.
    assert!(
        doc.add_comment_on_text(
            "one start",
            "Ada",
            "Across",
            TextCommentOptions {
                date: CommentDate::Undated,
                ..Default::default()
            }
        )
        .is_err()
    );
    // Headers, footers and notes are not searched: comment them by range.
    let header = doc
        .add_comment_on_text(
            "Header",
            "Ada",
            "In the header",
            TextCommentOptions {
                date: CommentDate::Undated,
                ..Default::default()
            },
        )
        .unwrap_err();
    assert!(header.to_string().contains("in the main story"), "{header}");
    assert_eq!(doc.to_bytes().unwrap(), before);
}

#[test]
fn a_run_range_outside_its_paragraph_is_refused_without_a_change() {
    let mut doc = doc_with(&["only run"]);
    doc.add_table(1, 1);
    let before = doc.to_bytes().unwrap();

    let refusals = [
        (run_range(0, 0, 0, 2), "exceeds paragraph run count 1"),
        (run_range(0, 1, 0, 0), "start must not follow its end"),
        (run_range(1, 0, 1, 1), "is not a paragraph"),
    ];
    for (range, reason) in refusals {
        let error = doc
            .add_comment(range, "Ada", None, "Nowhere")
            .unwrap_err()
            .to_string();
        assert!(error.contains(reason), "{error}");
    }
    assert!(doc.comments().is_empty());
    assert_eq!(doc.to_bytes().unwrap(), before);
}

#[test]
fn a_date_is_kept_as_written_and_a_date_that_is_not_rfc_3339_is_refused() {
    let mut doc = doc_with(&["text"]);
    for date in ["2026-02-30", "yesterday", "2026-11-20 10:00"] {
        let error = doc
            .add_comment_on_text(
                "text",
                "Ada",
                "Dated",
                TextCommentOptions {
                    date: CommentDate::At(date),
                    ..Default::default()
                },
            )
            .unwrap_err()
            .to_string();
        assert!(error.contains("invalid RFC 3339"), "{date}: {error}");
    }
    let id = doc
        .add_comment_on_text(
            "text",
            "Ada",
            "Dated",
            TextCommentOptions {
                date: CommentDate::At("2026-09-16T11:00:00+01:00"),
                ..Default::default()
            },
        )
        .unwrap();
    let reply = doc
        .reply_to_with_date(
            id,
            "Ben",
            "Later",
            CommentDate::At("2026-09-16T12:30:15.250Z"),
        )
        .unwrap();

    let doc = reopen(&mut doc);
    assert_eq!(comment(&doc, id).date(), Some("2026-09-16T11:00:00+01:00"));
    assert_eq!(
        comment(&doc, reply).date(),
        Some("2026-09-16T12:30:15.250Z")
    );
}

/// A copied block takes its comments with it, under new ids, replies included.
#[test]
fn clone_content_copies_the_comments_anchored_in_the_block_with_their_replies() {
    let mut doc = doc_with(&["Hello brave world", "other"]);
    let root = doc
        .add_comment_on_text(
            "brave",
            "Ada",
            "root",
            TextCommentOptions {
                date: CommentDate::Undated,
                ..Default::default()
            },
        )
        .unwrap();
    let reply = doc.reply_to(root, "Ben", "a reply").unwrap();
    let mut doc = reopen(&mut doc);
    let items = doc.story_items(&body_story(&doc)).unwrap();
    let source = items[0].location().clone();
    let destination = items[1].location().clone();
    doc.clone_content(&source, &destination).unwrap();

    let doc = reopen(&mut doc);
    let listed: Vec<(i32, Option<i32>, String)> = doc
        .comments()
        .iter()
        .map(|comment| (comment.id(), comment.parent_id(), comment.text()))
        .collect();
    assert_eq!(listed.len(), 4, "{listed:?}");
    let copy = listed
        .iter()
        .find(|(id, _, text)| *id != root && text.contains("root"))
        .expect("the root comment is copied");
    assert!(copy.0 != reply);
    let copied_reply = listed
        .iter()
        .find(|(id, parent, text)| {
            *id != reply && text.contains("a reply") && *parent == Some(copy.0)
        })
        .expect("the reply is copied under the copied root");
    assert!(copied_reply.0 != copy.0);
    assert_eq!(
        doc.comment_anchor_text(copy.0).unwrap().as_deref(),
        Some("brave")
    );
    assert_eq!(
        doc.comment_anchor_text(root).unwrap().as_deref(),
        Some("brave")
    );
}

/// A comment whose range is only partly in the copied block is copied with
/// its range cut to the block, and the document stays valid.
#[test]
fn clone_content_cuts_a_comment_range_that_runs_past_the_block_to_the_block() {
    let mut doc = doc_with(&["one", "two", "three"]);
    let root = doc
        .add_comment(run_range(0, 0, 1, 1), "Ada", None, "root")
        .unwrap();
    doc.reply_to(root, "Ben", "a reply").unwrap();
    let mut doc = reopen(&mut doc);
    let items = doc.story_items(&body_story(&doc)).unwrap();
    let source = items[0].location().clone();
    let end = ContentLocation::end(body_story(&doc));
    doc.clone_content(&source, &end).unwrap();
    // And the block the range ends in.
    let items = doc.story_items(&body_story(&doc)).unwrap();
    let second = items[1].location().clone();
    doc.clone_content(&second, &ContentLocation::end(body_story(&doc)))
        .unwrap();
    let doc = reopen(&mut doc);
    let report = doc.validate().unwrap();
    assert!(report.is_valid(), "{:?}", report.findings);
    assert_eq!(doc.comments().len(), 6);
    for comment in doc.comments() {
        assert!(
            doc.comment_anchor(comment.id()).unwrap().is_some(),
            "comment {} has a range",
            comment.id()
        );
    }
}

/// A comment that is only a reference mark, a point, as some producers
/// write one, stays a point in a copy of its block: no range is added.
#[test]
fn clone_content_keeps_a_point_comment_a_point() {
    let mut doc = doc_with(&["alpha one", "beta two"]);
    let id = doc
        .add_comment(run_range(1, 0, 1, 1), "Ada", None, "point")
        .unwrap();
    let xml = main_part(&mut doc);
    let (start, end) = (
        format!(r#"<w:commentRangeStart w:id="{id}"/>"#),
        format!(r#"<w:commentRangeEnd w:id="{id}"/>"#),
    );
    assert!(xml.contains(&start) && xml.contains(&end), "{xml}");
    let xml = xml.replace(&start, "").replace(&end, "");
    let mut doc = Document::from_bytes(&crate::support::with_main_part(
        doc.to_bytes().unwrap(),
        &xml,
    ))
    .unwrap();
    assert_eq!(doc.comment_anchor_text(id).unwrap().as_deref(), Some(""));
    let items = doc.story_items(&body_story(&doc)).unwrap();
    let source = items[1].location().clone();
    doc.clone_content(&source, &ContentLocation::end(body_story(&doc)))
        .unwrap();
    let mut doc = reopen(&mut doc);
    let xml = main_part(&mut doc);
    assert!(!xml.contains("<w:commentRange"), "{xml}");
    assert_eq!(xml.matches("<w:commentReference").count(), 2, "{xml}");
    assert_eq!(doc.comments().len(), 2);
    for comment in doc.comments() {
        assert_eq!(doc.comment_anchor(comment.id()).unwrap(), None);
        assert_eq!(
            doc.comment_anchor_text(comment.id()).unwrap().as_deref(),
            Some("")
        );
    }
    let report = doc.validate().unwrap();
    assert!(report.is_valid(), "{:?}", report.findings);
}

/// A copy of a comment has its own durable id and the original's instant.
#[test]
fn clone_content_gives_copied_comments_their_own_durable_ids_and_the_original_date() {
    let mut doc = doc_with(&["Hello brave world", "other"]);
    let root = doc
        .add_comment_with_date(
            run_range(0, 0, 0, 1),
            "Ada",
            None,
            "root",
            CommentDate::At("2026-09-16T11:00:00Z"),
        )
        .unwrap();
    let mut doc = reopen(&mut doc);
    let items = doc.story_items(&body_story(&doc)).unwrap();
    let (source, destination) = (items[0].location().clone(), items[1].location().clone());
    doc.clone_content(&source, &destination).unwrap();
    let doc = reopen(&mut doc);
    let metadata = doc.comment_metadata();
    let original = metadata.get(&root).expect("the original has metadata");
    assert!(original.durable_id.is_some() && original.date_utc.is_some());
    let copy = doc
        .comments()
        .iter()
        .map(|comment| comment.id())
        .find(|id| *id != root)
        .unwrap();
    let copied = metadata.get(&copy).expect("the copy has metadata");
    assert!(copied.durable_id.is_some());
    assert_ne!(copied.durable_id, original.durable_id);
    assert_eq!(copied.date_utc, original.date_utc);
}

/// Threads are flat, as Word rewrites them (W11): a reply to a reply names
/// the thread's root.
#[test]
fn a_thread_keeps_every_reply_under_its_root() {
    let mut doc = doc_with(&["Hello brave world"]);
    let root = doc
        .add_comment_on_text(
            "brave",
            "Ada",
            "root",
            TextCommentOptions {
                date: CommentDate::Undated,
                ..Default::default()
            },
        )
        .unwrap();
    let first = doc.reply_to(root, "Ben", "first reply").unwrap();
    let second = doc.reply_to(root, "Cy", "second reply").unwrap();
    let nested = doc.reply_to(first, "Di", "reply to the first").unwrap();

    let doc = reopen(&mut doc);
    let parents: Vec<(i32, Option<i32>)> = doc
        .comments()
        .iter()
        .map(|comment| (comment.id(), comment.parent_id()))
        .collect();
    assert_eq!(
        parents,
        [
            (root, None),
            (first, Some(root)),
            (second, Some(root)),
            (nested, Some(root)),
        ]
    );
}

/// Reply to `parent` as `Ben`, undated, holding the edit's undo: the reply
/// and the body slots the edit changed in place, none on the staged route.
fn reply_in_place(doc: &mut Document, parent: i32) -> (i32, Vec<usize>) {
    doc.hold_edit_undo();
    let reply = doc
        .reply_to_with_date(parent, "Ben", "reply", CommentDate::Undated)
        .unwrap();
    let slots = doc
        .take_edit_undo()
        .map(|undo| {
            undo.report()
                .body_blocks
                .iter()
                .map(|change| change.slot)
                .collect()
        })
        .unwrap_or_default();
    (reply, slots)
}

#[test]
fn a_reply_in_one_body_paragraph_writes_its_marks_in_place() {
    let mut doc = doc_with(&["before", "Hello brave world", "after"]);
    let root = doc
        .add_comment_on_text(
            "brave",
            "Ada",
            "root",
            TextCommentOptions {
                date: CommentDate::Undated,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(doc.reply_in_place_slots(root), Some(vec![1]));
    let (reply, slots) = reply_in_place(&mut doc, root);
    assert_eq!(slots, [1]);
    // A reply to the reply has its own marks around the thread's.
    assert_eq!(doc.reply_in_place_slots(reply), Some(vec![1]));
    let (nested, _) = reply_in_place(&mut doc, reply);

    let doc = reopen(&mut doc);
    assert_eq!(texts(&doc), ["before", "Hello brave world", "after"]);
    for id in [root, reply, nested] {
        assert_eq!(
            doc.comment_anchor_text(id).unwrap().as_deref(),
            Some("brave")
        );
    }
    assert_eq!(comment(&doc, reply).parent_id(), Some(root));
    assert_eq!(comment(&doc, nested).parent_id(), Some(root));
    // Each start follows its parent's; each end and reference follows the
    // parent's reference.
    assert_eq!(
        comment_marks(&doc),
        [
            root, reply, nested, root, root, reply, reply, nested, nested
        ]
    );
}

#[test]
fn a_reply_to_a_range_over_paragraphs_edits_its_first_and_last_paragraph_in_place() {
    for (end, expected) in [(1, "first\nsecond"), (2, "first\nsecond\nthird")] {
        let mut doc = doc_with(&["first", "second", "third", "fourth"]);
        let root = doc
            .add_comment(run_range(0, 0, end, 1), "Ada", None, "span")
            .unwrap();
        assert_eq!(doc.reply_in_place_slots(root), Some(vec![0, end]));
        let (reply, slots) = reply_in_place(&mut doc, root);
        assert_eq!(slots, [0, end]);

        let doc = reopen(&mut doc);
        assert_eq!(texts(&doc), ["first", "second", "third", "fourth"]);
        assert_eq!(
            doc.comment_anchor_text(reply).unwrap().as_deref(),
            Some(expected)
        );
        assert_eq!(comment(&doc, reply).parent_id(), Some(root));
    }
}

#[test]
fn a_reply_around_bookmarks_and_links_writes_the_staged_marks_in_place() {
    let mut doc = doc_with(&["text"]);
    let root = doc
        .add_comment(run_range(0, 0, 0, 1), "Ada", None, "root")
        .unwrap();
    let saved = doc.to_bytes().unwrap();
    let start = format!(r#"<w:commentRangeStart w:id="{root}"/>"#);
    let end = format!(
        r#"<w:commentRangeEnd w:id="{root}"/><w:r><w:commentReference w:id="{root}"/></w:r>"#
    );
    for (body, anchored) in [
        // The reply's start goes back before the bookmark, after the
        // parent's start, as the staged route moves it.
        (
            format!(
                r#"<w:p>{start}<w:bookmarkStart w:id="0" w:name="b"/><w:r><w:t>text</w:t></w:r><w:bookmarkEnd w:id="0"/>{end}</w:p>"#
            ),
            "text",
        ),
        (
            format!(
                r#"<w:p><w:r><w:t>a </w:t></w:r>{start}<w:hyperlink w:anchor="b"><w:r><w:t>link</w:t></w:r></w:hyperlink>{end}<w:r><w:t> z</w:t></w:r></w:p>"#
            ),
            "link",
        ),
        (
            format!(
                r#"<w:p>{start}<w:r><w:t>one</w:t></w:r></w:p><w:p><w:r><w:t>two</w:t></w:r><w:bookmarkStart w:id="0" w:name="b"/><w:bookmarkEnd w:id="0"/>{end}</w:p>"#
            ),
            "one\ntwo",
        ),
    ] {
        let mut doc = Document::from_bytes(&with_body(saved.clone(), &body)).unwrap();
        let expected = doc.reply_in_place_slots(root).expect("in place");
        let (reply, slots) = reply_in_place(&mut doc, root);
        assert_eq!(slots, expected, "{body}");
        let doc = reopen(&mut doc);
        assert_eq!(
            doc.comment_anchor_text(reply).unwrap().as_deref(),
            Some(anchored),
            "{body}"
        );
    }
}

#[test]
fn a_reply_to_a_comment_outside_direct_body_paragraphs_takes_the_staged_route() {
    // A header.
    let mut doc = doc_with(&["body text"]);
    doc.set_header("Header words");
    let header = story_paragraph(&doc, StoryKind::Header, 0);
    let root = doc
        .add_story_comment_with_date(
            story_range(&header, 0, 1),
            "Ada",
            None,
            "On the header",
            CommentDate::Undated,
        )
        .unwrap();
    assert_eq!(doc.reply_in_place_slots(root), None);
    let (reply, slots) = reply_in_place(&mut doc, root);
    assert!(slots.is_empty());
    let reopened = reopen(&mut doc);
    assert_eq!(anchor_kind(&reopened, reply), StoryKind::Header);
    assert_eq!(
        reopened.comment_anchor_text(reply).unwrap().as_deref(),
        Some("Header words")
    );

    // A parent whose reference run a tracked insertion holds: a raw hit.
    let mut doc = doc_with(&["text"]);
    let root = doc
        .add_comment(run_range(0, 0, 0, 1), "Ada", None, "root")
        .unwrap();
    let bytes = with_body(
        doc.to_bytes().unwrap(),
        &format!(
            concat!(
                r#"<w:p><w:commentRangeStart w:id="{id}"/><w:r><w:t>text</w:t></w:r>"#,
                r#"<w:commentRangeEnd w:id="{id}"/><w:ins w:id="90" w:author="a" "#,
                r#"w:date="2024-01-01T00:00:00Z"><w:r><w:commentReference w:id="{id}"/>"#,
                r#"</w:r></w:ins></w:p>"#
            ),
            id = root
        ),
    );
    let mut doc = Document::from_bytes(&bytes).unwrap();
    assert_eq!(doc.reply_in_place_slots(root), None);
    let (reply, slots) = reply_in_place(&mut doc, root);
    assert!(slots.is_empty());
    let doc = reopen(&mut doc);
    assert_eq!(
        doc.comment_anchor_text(reply).unwrap().as_deref(),
        Some("text")
    );
    assert_eq!(comment(&doc, reply).parent_id(), Some(root));
}

#[test]
fn unknown_comment_ids_are_refused_or_reported_without_a_change() {
    let mut doc = doc_with(&["text"]);
    doc.add_comment_on_text(
        "text",
        "Ada",
        "Known",
        TextCommentOptions {
            date: CommentDate::Undated,
            ..Default::default()
        },
    )
    .unwrap();
    let before = doc.to_bytes().unwrap();

    let reply = doc.reply_to(99, "Ben", "To nobody").unwrap_err();
    assert!(reply.to_string().contains("99 does not exist"), "{reply}");
    assert!(!doc.resolve_comment(99, true).unwrap());
    assert!(!doc.remove_comment(99).unwrap());
    let moved = doc.move_comment_to_text(99, "text", 0).unwrap_err();
    assert!(moved.to_string().contains("unknown comment 99"), "{moved}");
    assert!(doc.comment_anchor_text(99).is_err());
    assert_eq!(doc.to_bytes().unwrap(), before);
}

#[test]
fn removing_a_comment_keeps_the_text_it_covered() {
    let mut doc = Document::new();
    let mut paragraph = doc.add_paragraph("");
    paragraph.add_run("left ");
    paragraph.add_run("middle ");
    paragraph.add_run("right");
    // Right to left: each comment adds its reference run after its range,
    // which shifts the run indexes that follow.
    let kept = doc
        .add_comment(run_range(0, 2, 0, 3), "Ben", None, "keep me")
        .unwrap();
    let removed = doc
        .add_comment(run_range(0, 0, 0, 1), "Ada", None, "remove me")
        .unwrap();

    assert!(doc.remove_comment(removed).unwrap());
    let doc = reopen(&mut doc);
    assert_eq!(texts(&doc), ["left middle right"]);
    assert_eq!(doc.comments().len(), 1);
    assert_eq!(
        comment(&doc, kept).anchor_text().unwrap().as_deref(),
        Some("right")
    );
    assert_eq!(comment_marks(&doc), [kept, kept, kept]);
}

#[test]
fn deleting_commented_content_takes_whole_threads_and_refuses_half_ones() {
    let mut doc = doc_with(&["keep", "commented", "first", "second"]);
    let whole = doc
        .add_comment_on_text(
            "commented",
            "Ada",
            "Whole paragraph",
            TextCommentOptions {
                date: CommentDate::Undated,
                ..Default::default()
            },
        )
        .unwrap();
    doc.reply_to(whole, "Ben", "Reply").unwrap();
    let span = doc
        .add_comment(run_range(2, 0, 3, 1), "Cy", None, "Two paragraphs")
        .unwrap();

    assert!(doc.try_remove_content(1).unwrap());
    let ids: Vec<i32> = doc.comments().iter().map(CommentRef::id).collect();
    assert_eq!(ids, [span]);

    // "first" holds only the start of the span comment.
    let error = doc.try_remove_content(1).unwrap_err();
    assert!(error.to_string().contains("part of comment"), "{error}");
    // The run after "second" holds the reference of the span comment.
    let error = doc.paragraph_mut(2).unwrap().remove_run(1).unwrap_err();
    assert!(error.to_string().contains("comment"), "{error}");

    let doc = reopen(&mut doc);
    assert_eq!(texts(&doc), ["keep", "first", "second"]);
    assert_eq!(
        doc.comment_anchor_text(span).unwrap().as_deref(),
        Some("first\nsecond")
    );
}

#[test]
fn moving_a_comment_to_other_text_brings_its_replies() {
    let mut doc = doc_with(&["alpha beta", "gamma delta"]);
    let root = doc
        .add_comment_on_text(
            "beta",
            "Ada",
            "root",
            TextCommentOptions {
                date: CommentDate::Undated,
                ..Default::default()
            },
        )
        .unwrap();
    let reply = doc.reply_to(root, "Ben", "reply").unwrap();

    doc.move_comment_to_text(root, "delta", 0).unwrap();
    let error = doc.move_comment_to_text(reply, "alpha", 0).unwrap_err();
    assert!(error.to_string().contains("is a reply"), "{error}");

    let doc = reopen(&mut doc);
    for id in [root, reply] {
        assert_eq!(
            doc.comment_anchor_text(id).unwrap().as_deref(),
            Some("delta")
        );
    }
    assert_eq!(comment(&doc, reply).parent_id(), Some(root));
    assert_eq!(comment(&doc, root).text(), "root");
    assert_eq!(texts(&doc), ["alpha beta", "gamma delta"]);
}

#[test]
fn editing_the_commented_text_keeps_the_comment_on_it() {
    let mut doc = doc_with(&["Hello brave world", "Other"]);
    let id = doc
        .add_comment_on_text(
            "brave",
            "Ada",
            "Which one?",
            TextCommentOptions {
                date: CommentDate::Undated,
                ..Default::default()
            },
        )
        .unwrap();

    assert_eq!(doc.try_replace_text("brave", "bold").unwrap(), 1);
    assert_eq!(
        doc.comment_anchor_text(id).unwrap().as_deref(),
        Some("bold")
    );
    // Setting the paragraph text moves the range around the new text.
    doc.paragraph_mut(0)
        .unwrap()
        .set_text("Entirely new")
        .unwrap();

    let doc = reopen(&mut doc);
    assert_eq!(texts(&doc), ["Entirely new", "Other"]);
    assert_eq!(
        doc.comment_anchor_text(id).unwrap().as_deref(),
        Some("Entirely new")
    );
    assert_eq!(comment(&doc, id).text(), "Which one?");
}

#[test]
fn a_comment_in_a_table_cell_reads_back_its_cell_and_goes_with_its_row() {
    let mut doc = table_doc();
    let south = doc
        .add_comment_on_text(
            "south",
            "Ada",
            "On text in a cell",
            TextCommentOptions {
                date: CommentDate::Undated,
                ..Default::default()
            },
        )
        .unwrap();
    // The fourth cell, west, commented by range over its one run.
    let west_cell = story_paragraph(&doc, StoryKind::TableCell, 3);
    let west = doc
        .add_story_comment(story_range(&west_cell, 0, 1), "Ben", None, "Whole cell")
        .unwrap();

    let mut doc = reopen(&mut doc);
    for (id, text) in [(south, "south"), (west, "west")] {
        assert_eq!(anchor_kind(&doc, id), StoryKind::TableCell);
        assert_eq!(doc.comment_anchor_text(id).unwrap().as_deref(), Some(text));
    }

    assert!(doc.remove_table_row(0, 1).unwrap());
    let doc = reopen(&mut doc);
    let ids: Vec<i32> = doc.comments().iter().map(CommentRef::id).collect();
    assert_eq!(ids, [south]);
}

#[test]
fn a_comment_reuses_comment_styles_found_by_id_and_refuses_one_of_the_wrong_type() {
    // A file written before comment styles carried Word's names: they are
    // found by their ids and kept as they are.
    let mut doc = doc_with(&["review this"]);
    doc.add_style(StyleBuilder::paragraph("CommentText", "CommentText"))
        .unwrap();
    doc.add_style(StyleBuilder::character(
        "CommentReference",
        "CommentReference",
    ))
    .unwrap();
    let style_count = doc.styles().len();
    let id = doc
        .add_comment_on_text(
            "review",
            "Ada",
            "Please review",
            TextCommentOptions {
                date: CommentDate::Undated,
                ..Default::default()
            },
        )
        .unwrap();
    let doc = reopen(&mut doc);
    assert_eq!(doc.styles().len(), style_count, "no style is created");
    for id in ["CommentText", "CommentReference"] {
        assert_eq!(
            doc.style(id)
                .and_then(|style| style.name().map(str::to_owned))
                .as_deref(),
            Some(id),
            "the existing style {id} is reused, not renamed"
        );
    }
    let xml = doc.part_xml("word/comments.xml").unwrap();
    assert!(xml.contains(r#"<w:pStyle w:val="CommentText"/>"#), "{xml}");
    assert!(
        xml.contains(r#"<w:rStyle w:val="CommentReference"/>"#),
        "{xml}"
    );
    let body = doc.part_xml("word/document.xml").unwrap();
    assert_eq!(
        comment_reference_style(&body, id).as_deref(),
        Some("CommentReference"),
        "the body mark:\n{body}"
    );

    let mut doc = doc_with(&["review this"]);
    doc.add_style(StyleBuilder::character("CommentText", "CommentText"))
        .unwrap();
    let error = doc
        .add_comment_on_text(
            "review",
            "Ada",
            "Please review",
            TextCommentOptions {
                date: CommentDate::Undated,
                ..Default::default()
            },
        )
        .unwrap_err()
        .to_string();
    assert!(error.contains("wrong type"), "{error}");
}

#[test]
fn a_comment_mark_style_of_the_wrong_type_leaves_no_comment_text_style_behind() {
    // The comment text style is created before the mark's style is found
    // to be a paragraph style: the refused add takes it back.
    type Add = fn(&mut Document) -> oxoffice_docx::Result<i32>;
    let routes: [(&str, Add); 3] = [
        ("on text", |doc| {
            doc.add_comment_on_text(
                "review",
                "Ada",
                "Please review",
                TextCommentOptions {
                    date: CommentDate::Undated,
                    ..Default::default()
                },
            )
        }),
        ("on runs", |doc| {
            doc.add_comment_with_date(
                run_range(0, 0, 0, 1),
                "Ada",
                None,
                "Please review",
                CommentDate::Undated,
            )
        }),
        ("on a story range", |doc| {
            let first = story_paragraph(doc, StoryKind::Body, 0);
            let second = doc.story_items(first.story()).unwrap()[1]
                .location()
                .clone();
            let mut range = story_range(&first, 0, 1);
            range.end = StoryRunPosition {
                location: second,
                run_index: 1,
            };
            doc.add_story_comment_with_date(
                range,
                "Ada",
                None,
                "Please review",
                CommentDate::Undated,
            )
        }),
    ];
    for (route, add) in routes {
        let mut doc = doc_with(&["review this", "and this"]);
        doc.add_style(StyleBuilder::paragraph(
            "CommentReference",
            "CommentReference",
        ))
        .unwrap();
        let before = doc.to_bytes().unwrap();
        let error = add(&mut doc).unwrap_err().to_string();
        assert!(
            error.contains("comment style CommentReference has the wrong type"),
            "{route}: {error}"
        );
        assert!(
            doc.style("CommentText").is_none(),
            "{route}: no comment text style is left behind"
        );
        assert_eq!(doc.to_bytes().unwrap(), before, "{route}: nothing changed");
    }
}

#[test]
fn a_missing_occurrence_is_refused_with_its_count_and_changes_nothing() {
    let mut doc = doc_with(&["text and text", "aaa"]);
    let before = doc.to_bytes().unwrap();
    // Matches do not overlap: "aaa" holds "aa" once.
    for (text, occurrence, said) in [
        ("text", 2, "has no occurrence 2: it occurs 2 times"),
        ("aa", 1, "it occurs 1 time "),
        ("absent", 0, "it occurs 0 times"),
    ] {
        let options = TextCommentOptions {
            occurrence,
            date: CommentDate::Undated,
            ..Default::default()
        };
        let error = doc
            .add_comment_on_text(text, "Ada", "Again?", options)
            .unwrap_err()
            .to_string();
        assert!(error.contains(said), "{text}: {error}");
    }
    assert!(doc.comments().is_empty());
    assert_eq!(doc.to_bytes().unwrap(), before);
}

/// `doc` saved, its `word/styles.xml` rewritten by `edit`, and reopened:
/// styles as another producer wrote them, which the facade would not write.
fn with_styles_xml(doc: &mut Document, edit: impl FnOnce(String) -> String) -> Document {
    let bytes = doc.to_bytes().expect("document saves");
    let mut package = OpcPackage::from_reader(Cursor::new(bytes)).expect("package opens");
    let xml = String::from_utf8(
        package
            .get_part("/word/styles.xml")
            .expect("styles part")
            .to_vec(),
    )
    .expect("styles are UTF-8");
    package.set_part("/word/styles.xml", edit(xml).into_bytes());
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).expect("package writes");
    Document::from_bytes(&out.into_inner()).expect("document with these styles opens")
}

/// The styles the comment text and comment reference styles that a new
/// comment on "review" creates are based on, after a save.
fn comment_style_bases(doc: &mut Document) -> [Option<String>; 2] {
    doc.add_comment_on_text(
        "review",
        "Ada",
        "Please review",
        TextCommentOptions {
            date: CommentDate::Undated,
            ..Default::default()
        },
    )
    .unwrap();
    let doc = reopen(doc);
    ["CommentText", "CommentReference"].map(|id| {
        doc.style(id)
            .unwrap_or_else(|| panic!("{id} is created"))
            .based_on()
            .map(str::to_owned)
    })
}

#[test]
fn a_base_id_naming_a_style_of_the_other_type_is_no_comment_style_base() {
    // No style is marked default, and Word's usual base ids name styles of
    // the other type: the created comment styles are based on nothing.
    let mut doc = doc_with(&["review this"]);
    doc.add_style(StyleBuilder::paragraph(
        "DefaultParagraphFont",
        "Default Paragraph Font",
    ))
    .unwrap();
    let mut doc = with_styles_xml(&mut doc, |xml| {
        xml.replace(r#" w:default="1""#, "").replace(
            r#"w:type="paragraph" w:styleId="Normal""#,
            r#"w:type="character" w:styleId="Normal""#,
        )
    });
    assert_eq!(
        doc.style("Normal").map(|style| style.style_type()),
        Some(StyleType::Character)
    );
    assert_eq!(comment_style_bases(&mut doc), [None, None]);
}

/// The character style of the run that holds the reference of comment `id`
/// in `xml`, a story part as saved.
fn comment_reference_style(xml: &str, id: i32) -> Option<String> {
    let at = xml.find(&format!("<w:commentReference w:id=\"{id}\""))?;
    let before = &xml[..at];
    let run = before.rfind("<w:r>").max(before.rfind("<w:r "))?;
    let tag = "<w:rStyle w:val=\"";
    let style = before[run..].find(tag)? + run + tag.len();
    Some(xml[style..style + xml[style..].find('"')?].to_owned())
}

#[test]
fn new_comment_styles_have_words_sizes_and_every_new_comment_mark_takes_the_reference_style() {
    let mut doc = doc_with(&["review this", "and this run", "and this story range"]);
    doc.set_header("Header words");
    // The first comment, in a header, comes with the comment parts.
    let header = story_paragraph(&doc, StoryKind::Header, 0);
    let in_header = doc
        .add_story_comment_with_date(
            story_range(&header, 0, 1),
            "Ada",
            None,
            "On the header",
            CommentDate::Undated,
        )
        .unwrap();
    let on_text = doc
        .add_comment_on_text(
            "review",
            "Ada",
            "Please review",
            TextCommentOptions {
                date: CommentDate::Undated,
                ..Default::default()
            },
        )
        .unwrap();
    let on_runs = doc
        .add_comment_with_date(
            run_range(1, 0, 1, 1),
            "Ada",
            None,
            "On the run",
            CommentDate::Undated,
        )
        .unwrap();
    let reply = doc
        .reply_to_with_date(on_text, "Ben", "Agreed", CommentDate::Undated)
        .unwrap();
    let body = story_paragraph(&doc, StoryKind::Body, 0).story().clone();
    let third = doc.story_items(&body).unwrap()[2].location().clone();
    let on_story_range = doc
        .add_story_comment_with_date(
            story_range(&third, 0, 1),
            "Ada",
            None,
            "On the story range",
            CommentDate::Undated,
        )
        .unwrap();
    let doc = reopen(&mut doc);

    // Word's built-in "annotation text" is 10 pt on single lines, its
    // "annotation reference" 8 pt.
    let text = doc.style("CommentText").expect("comment text style");
    let run = text.run_properties().expect("comment text run properties");
    assert_eq!(
        (run.sz, run.sz_cs),
        (Some(HalfPoint(20)), Some(HalfPoint(20)))
    );
    let paragraph = text
        .paragraph_properties()
        .expect("comment text paragraph properties");
    assert_eq!(
        (paragraph.line_spacing, paragraph.line_rule.as_deref()),
        (Some(Twips(240)), Some("auto"))
    );
    let reference = doc
        .style("CommentReference")
        .expect("comment reference style");
    let mark = reference
        .run_properties()
        .expect("comment reference run properties");
    assert_eq!(
        (mark.sz, mark.sz_cs),
        (Some(HalfPoint(16)), Some(HalfPoint(16)))
    );
    // Both are kept out of the style gallery until used, as Word's are.
    for style in [&text, &reference] {
        assert_eq!(
            (
                style.priority(),
                style.semi_hidden(),
                style.unhide_when_used()
            ),
            (Some(99), Some(true), Some(true)),
            "{}",
            style.style_id()
        );
    }

    let body = doc.part_xml("word/document.xml").unwrap();
    for id in [on_text, on_runs, reply, on_story_range] {
        assert_eq!(
            comment_reference_style(&body, id).as_deref(),
            Some("CommentReference"),
            "the body mark of comment {id}:\n{body}"
        );
    }
    let header = doc.part_xml("word/header1.xml").unwrap();
    assert_eq!(
        comment_reference_style(&header, in_header).as_deref(),
        Some("CommentReference"),
        "the header mark:\n{header}"
    );
}

/// `doc` has no comment yet: no comments part, nothing listed.
fn assert_no_comments_yet(doc: &Document) {
    assert!(doc.comments().is_empty(), "no comment yet");
    assert!(
        doc.part_xml("word/comments.xml").is_err(),
        "no comments part yet"
    );
}

/// After a save, comment `id` reads back `text`, and its mark in `part`
/// carries the comment reference style.
fn assert_first_comment_reads_back(doc: &mut Document, id: i32, part: &str, text: &str) {
    let doc = reopen(doc);
    assert_eq!(comment(&doc, id).text(), text);
    let xml = doc.part_xml(part).unwrap();
    assert_eq!(
        comment_reference_style(&xml, id).as_deref(),
        Some("CommentReference"),
        "the mark of comment {id} in {part}:\n{xml}"
    );
}

#[test]
fn a_first_story_comment_in_a_block_content_control_comes_with_the_comment_parts() {
    let mut doc = doc_with_body(concat!(
        "<w:p><w:r><w:t>before</w:t></w:r></w:p>",
        "<w:sdt><w:sdtPr/><w:sdtContent>",
        "<w:p><w:r><w:t>in a control</w:t></w:r></w:p>",
        "</w:sdtContent></w:sdt>",
    ));
    assert_no_comments_yet(&doc);
    let control = doc.paragraph_story_location(1).unwrap().unwrap();
    assert_eq!(control.index_path().len(), 2, "a paragraph in a control");
    let id = doc
        .add_story_comment(story_range(&control, 0, 1), "Ada", None, "In a control")
        .unwrap();
    assert_first_comment_reads_back(&mut doc, id, "word/document.xml", "In a control");
}

#[test]
fn writing_each_run_text_back_keeps_the_comment_reference() {
    let mut doc = doc_with(&["Commented"]);
    let id = doc
        .add_comment(run_range(0, 0, 0, 1), "Ada", None, "Note")
        .unwrap();
    let mut doc = reopen(&mut doc);
    {
        // The find-and-replace loop over every run, the reference run included.
        let mut paragraph = doc.paragraph_mut(0).unwrap();
        let count = paragraph.runs().count();
        for index in 0..count {
            let mut run = paragraph.run_mut(index).unwrap();
            let text = run.text().replace("Commented", "Reviewed");
            run.set_text(&text);
        }
    }
    let doc = reopen(&mut doc);
    assert_eq!(texts(&doc), ["Reviewed"]);
    assert_eq!(
        doc.comment_anchor_text(id).unwrap().as_deref(),
        Some("Reviewed")
    );
    assert!(
        doc.part_xml("word/document.xml")
            .unwrap()
            .contains("<w:commentReference")
    );
}

// ---- Range edges inside tracked changes ----

/// A document whose one body paragraph is `paragraph`, with a comment `id`
/// whose range markers `paragraph` places itself.
fn commented_paragraph(paragraph: &str) -> (Document, i32) {
    let mut doc = doc_with(&["Placeholder"]);
    let id = doc
        .add_comment_on_text("Placeholder", "Ada", "Note", TextCommentOptions::default())
        .unwrap();
    let bytes = doc.to_bytes().unwrap();
    let mut package = OpcPackage::from_reader(Cursor::new(bytes)).expect("package opens");
    let main = package.main_document_part().unwrap();
    let xml = String::from_utf8(package.get_part(&main).unwrap().to_vec()).unwrap();
    let start = xml.find("<w:p>").or_else(|| xml.find("<w:p ")).unwrap();
    let end = xml[start..].find("</w:p>").unwrap() + start + "</w:p>".len();
    let paragraph = paragraph.replace("ID", &id.to_string());
    package.set_part(
        &main,
        format!("{}{paragraph}{}", &xml[..start], &xml[end..]).into_bytes(),
    );
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    (Document::from_bytes(&out.into_inner()).unwrap(), id)
}

const DEL: &str = r#"w:id="91" w:author="Bo" w:date="2026-11-21T00:00:00Z""#;
const INS: &str = r#"w:id="92" w:author="Bo" w:date="2026-11-21T00:00:00Z""#;

#[test]
fn a_comment_starting_inside_a_deletion_can_be_moved_and_removed() {
    let (mut doc, id) = commented_paragraph(&format!(
        concat!(
            r#"<w:p><w:r><w:t xml:space="preserve">Within </w:t></w:r>"#,
            r#"<w:del {}><w:r><w:delText>ninety (90)</w:delText></w:r><w:commentRangeStart w:id="ID"/></w:del>"#,
            r#"<w:ins {}><w:r><w:t>120 days</w:t></w:r></w:ins>"#,
            r#"<w:commentRangeEnd w:id="ID"/><w:r><w:commentReference w:id="ID"/></w:r></w:p>"#
        ),
        DEL, INS
    ));
    doc.move_comment_to_text(id, "Within", 0).unwrap();
    let mut doc = reopen(&mut doc);
    assert_eq!(
        doc.comment_anchor_text(id).unwrap().as_deref(),
        Some("Within")
    );
    assert!(doc.remove_comment(id).unwrap());
    let doc = reopen(&mut doc);
    assert!(doc.comments().is_empty());
    let main = doc.part_xml("word/document.xml").unwrap();
    assert!(!main.contains("commentRange"), "{main}");
    assert!(main.contains("ninety (90)"), "the deletion stays: {main}");
}

const REVIEWER: &str = "Reviewer";

/// A comment id and the ids of its paragraphs.
type CommentParagraphs = (i32, Vec<String>);
/// A `commentEx` entry: paraId, paraIdParent, done.
type CommentEntry = (String, Option<String>, bool);

/// The ids of the paragraphs of each comment in `comments.xml`, by comment
/// id, and the `commentEx` entries of `commentsExtended.xml` as (paraId,
/// paraIdParent, done).
fn comment_paragraph_ids(bytes: &[u8]) -> (Vec<CommentParagraphs>, Vec<CommentEntry>) {
    let parts = crate::support::package_parts(bytes);
    let comments = String::from_utf8(parts["word/comments.xml"].clone()).unwrap();
    let attribute = |tag: &str, name: &str| {
        tag.split(&format!("{name}=\""))
            .nth(1)
            .map(|rest| rest.split('"').next().unwrap().to_owned())
    };
    let by_comment = comments
        .split("<w:comment ")
        .skip(1)
        .map(|chunk| {
            let id = attribute(chunk, "w:id").unwrap().parse().unwrap();
            let body = chunk.split("</w:comment>").next().unwrap();
            let ids = body
                .split("<w:p ")
                .skip(1)
                .filter_map(|tag| attribute(tag.split('>').next().unwrap(), "w14:paraId"))
                .collect();
            (id, ids)
        })
        .collect();
    let extended = String::from_utf8(parts["word/commentsExtended.xml"].clone()).unwrap();
    let entries = extended
        .split("<w15:commentEx ")
        .skip(1)
        .map(|tag| {
            let tag = tag.split("/>").next().unwrap();
            (
                attribute(tag, "w15:paraId").unwrap(),
                attribute(tag, "w15:paraIdParent"),
                attribute(tag, "w15:done").as_deref() == Some("1"),
            )
        })
        .collect();
    (by_comment, entries)
}

/// Word and Google Docs key a comment's thread and resolved state on its
/// last paragraph: a reply names its parent's last paragraph, and the done
/// mark sits on the entry of each comment of the resolved thread (W10).
#[test]
fn threads_and_resolved_state_are_written_on_the_last_paragraph_of_a_comment() {
    let mut doc = doc_with(&["The fees are due within thirty days."]);
    let parent = doc
        .add_comment_on_text(
            "thirty days",
            "Ann",
            "first line\nsecond line",
            TextCommentOptions {
                date: CommentDate::Undated,
                ..Default::default()
            },
        )
        .unwrap();
    let reply = doc
        .reply_to_with_date(parent, "Ben", "agreed\nwith a note", CommentDate::Undated)
        .unwrap();
    doc.resolve_comment(parent, true).unwrap();
    let (by_comment, entries) = comment_paragraph_ids(&doc.to_bytes().unwrap());

    let last = |id: i32| {
        let (_, ids) = by_comment
            .iter()
            .find(|(comment, _)| *comment == id)
            .unwrap();
        assert_eq!(
            ids.len(),
            2,
            "comment {id} keeps its two lines as paragraphs"
        );
        ids[1].clone()
    };
    let (parent_last, reply_last) = (last(parent), last(reply));
    assert!(
        entries.contains(&(parent_last.clone(), None, true)),
        "{entries:?}"
    );
    assert!(
        entries.contains(&(reply_last, Some(parent_last), true)),
        "{entries:?}"
    );
    let firsts = by_comment
        .iter()
        .map(|(_, ids)| ids[0].clone())
        .collect::<Vec<_>>();
    assert!(
        entries.iter().all(|(id, _, _)| !firsts.contains(id)),
        "no entry names a first paragraph: {entries:?}"
    );
}

/// The body of the saved main document part, without its section properties.
fn main_body(doc: &mut Document) -> String {
    let parts = crate::support::package_parts(&doc.to_bytes().unwrap());
    let xml = String::from_utf8(parts["word/document.xml"].clone()).unwrap();
    let start = xml.find("<w:body>").unwrap();
    let end = xml.find("<w:sectPr").unwrap_or(xml.len());
    xml[start..end].to_owned()
}

#[test]
fn a_bookmark_on_part_of_a_tracked_insertion_stays_inside_it() {
    let mut doc = doc_with_body(
        r#"<w:p><w:r><w:t>Kept </w:t></w:r><w:ins w:id="1" w:author="A" w:date="2026-01-01T00:00:00Z"><w:r><w:t xml:space="preserve">new </w:t></w:r><w:r><w:t>words</w:t></w:r><w:r><w:t xml:space="preserve"> here</w:t></w:r></w:ins></w:p>"#,
    );
    doc.add_bookmark("phrase", run_range(0, 2, 0, 3)).unwrap();
    let mut doc = reopen(&mut doc);
    let bookmark = doc
        .bookmarks()
        .into_iter()
        .find(|bookmark| bookmark.name() == Some("phrase"))
        .unwrap();
    assert_eq!(bookmark.text(), "words");
    assert_eq!(doc.story_revisions().unwrap().len(), 1);
    let body = main_body(&mut doc);
    let inserted = &body[body.find("<w:ins ").unwrap()..body.find("</w:ins>").unwrap()];
    assert!(inserted.contains("w:bookmarkStart"), "{body}");
    assert!(inserted.contains("w:bookmarkEnd"), "{body}");
}

/// Comment `text` in a body of raw paragraphs, then the text it covers once
/// saved and reopened, the revision texts, and the saved body.
fn comment_on(body: &str, text: &str) -> (String, Vec<String>, String) {
    let mut doc = doc_with_body(body);
    doc.add_comment_on_text(
        text,
        REVIEWER,
        "Check",
        TextCommentOptions {
            date: CommentDate::Undated,
            ..Default::default()
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let mut doc = reopen(&mut doc);
    let anchor = doc.comments()[0].anchor_text().unwrap().unwrap_or_default();
    let revisions = doc
        .story_revisions()
        .unwrap()
        .iter()
        .map(|revision| revision.text().to_owned())
        .collect();
    (anchor, revisions, main_body(&mut doc))
}

#[test]
fn a_comment_into_a_tracked_insertion_inside_a_link_keeps_its_mark_inside() {
    // No paragraph-level place follows an insertion that ends a link with
    // runs of its own, so the comment mark stays inside the insertion.
    let (anchor, revisions, body) = comment_on(
        r#"<w:p><w:r><w:t xml:space="preserve">Kept </w:t></w:r><w:hyperlink w:anchor="target"><w:r><w:t xml:space="preserve">link </w:t></w:r><w:ins w:id="1" w:author="A" w:date="2026-01-01T00:00:00Z"><w:r><w:t>new words</w:t></w:r></w:ins></w:hyperlink></w:p>"#,
        "Kept link new",
    );
    assert_eq!(anchor, "Kept link new");
    assert_eq!(revisions, ["new words"]);
    assert!(body.contains("w:commentReference"), "{body}");
}

#[test]
fn a_comment_on_part_of_a_tracked_move_destination_stays_inside_it() {
    let (anchor, _, body) = comment_on(
        r#"<w:p><w:r><w:t xml:space="preserve">Kept </w:t></w:r><w:moveTo w:id="1" w:author="A" w:date="2026-01-01T00:00:00Z"><w:r><w:t>moved words here</w:t></w:r></w:moveTo></w:p>"#,
        "words",
    );
    assert_eq!(anchor, "words");
    let moved = &body[body.find("<w:moveTo ").unwrap()..body.find("</w:moveTo>").unwrap()];
    assert!(moved.contains("<w:commentRangeStart"), "{body}");
    assert!(moved.contains("<w:commentRangeEnd"), "{body}");
}

#[test]
fn a_comment_across_paragraphs_with_both_edges_inside_tracked_insertions() {
    let ins = |id: u32, first: &str, second: &str| {
        format!(
            r#"<w:ins w:id="{id}" w:author="A" w:date="2026-01-01T00:00:00Z"><w:r><w:t xml:space="preserve">{first}</w:t></w:r><w:r><w:t xml:space="preserve">{second}</w:t></w:r></w:ins>"#
        )
    };
    let mut doc = doc_with_body(&format!(
        "<w:p><w:r><w:t xml:space=\"preserve\">One </w:t></w:r>{}</w:p><w:p>{}<w:r><w:t xml:space=\"preserve\"> two</w:t></w:r></w:p>",
        ins(1, "first ", "added"),
        ins(2, "second", " added"),
    ));
    // From the second run of the first insertion to the end of the first
    // run of the second.
    let id = doc
        .add_comment_with_date(
            run_range(0, 2, 1, 1),
            REVIEWER,
            None,
            "Check",
            CommentDate::Undated,
        )
        .unwrap();
    let mut doc = reopen(&mut doc);
    let anchor = comment(&doc, id).anchor_text().unwrap().unwrap();
    assert!(
        anchor.starts_with("added") && anchor.ends_with("second"),
        "{anchor:?}"
    );
    let texts = doc
        .story_revisions()
        .unwrap()
        .iter()
        .map(|revision| revision.text().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(texts, ["first added", "second added"]);
    let body = main_body(&mut doc);
    for marker in ["<w:commentRangeStart", "<w:commentRangeEnd"] {
        let at = body.find(marker).unwrap();
        let opened = body[..at].rfind("<w:ins ").unwrap();
        assert!(
            body[opened..at].find("</w:ins>").is_none(),
            "{marker} inside: {body}"
        );
    }
}

#[test]
fn a_range_from_a_tracked_insertion_into_a_control_is_refused_as_crossing_it() {
    let mut doc = doc_with_body(
        r#"<w:p><w:ins w:id="1" w:author="A" w:date="2026-01-01T00:00:00Z"><w:r><w:t xml:space="preserve">new </w:t></w:r><w:r><w:t>words</w:t></w:r></w:ins><w:sdt><w:sdtPr><w:tag w:val="box"/></w:sdtPr><w:sdtContent><w:r><w:t xml:space="preserve">in </w:t></w:r><w:r><w:t>box</w:t></w:r></w:sdtContent></w:sdt></w:p>"#,
    );
    let error = doc
        .add_comment_with_date(
            run_range(0, 1, 0, 3),
            REVIEWER,
            None,
            "Check",
            CommentDate::Undated,
        )
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("crosses the edge of an inline content control"),
        "{error}"
    );
    // A bookmark is refused the same way and gives its id back: the next
    // one takes 0, the first id no bookmark and no revision holds.
    let error = doc
        .add_bookmark("crossing", run_range(0, 1, 0, 3))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("crosses the edge of an inline content control"),
        "{error}"
    );
    assert_eq!(doc.add_bookmark("kept", run_range(0, 0, 0, 2)).unwrap(), 0);
}

/// The name or comment id of each story range, with its run boundaries.
fn listed_ranges(doc: &Document) -> Vec<(String, usize, usize)> {
    doc.story_ranges()
        .unwrap()
        .iter()
        .map(|range| {
            let label = match range.kind() {
                StoryRangeKind::Bookmark { name, .. } => name.clone(),
                StoryRangeKind::Comment { id } => format!("comment {id}"),
                other => format!("{other:?}"),
            };
            (
                label,
                range.range().start.run_index,
                range.range().end.run_index,
            )
        })
        .collect()
}

#[test]
fn a_bookmark_whose_end_the_ranges_do_not_read_is_not_left_out() {
    // The end sits where the range scan does not look: the bookmark is
    // still Word's, so the inventory refuses it rather than drop it.
    for end in [
        r#"<w:smartTag w:uri="urn:example" w:element="place"><w:r><w:t>Paris</w:t></w:r><w:bookmarkEnd w:id="0"/></w:smartTag>"#,
        r#"<w:del w:id="9" w:author="A" w:date="2026-01-01T00:00:00Z"><w:r><w:delText>Paris</w:delText></w:r><w:bookmarkEnd w:id="0"/></w:del>"#,
    ] {
        let mut doc = doc_with_body(&format!(
            r#"<w:p><w:bookmarkStart w:id="0" w:name="place"/><w:r><w:t>in </w:t></w:r>{end}</w:p>"#
        ));
        let error = doc.story_ranges().unwrap_err().to_string();
        assert!(error.contains("unmatched start"), "{end}: {error}");
        assert!(doc.remove_story_bookmark(0).is_err(), "{end}");
    }
}

#[test]
fn a_heading_bookmark_takes_a_name_no_bookmark_start_holds_in_any_case() {
    let mut doc = doc_with_body(
        r#"<w:p><w:bookmarkStart w:id="0" w:name="heading_1"/><w:r><w:t>see</w:t></w:r></w:p><w:p><w:pPr><w:outlineLvl w:val="0"/></w:pPr><w:r><w:t>Title</w:t></w:r></w:p>"#,
    );
    let source = doc.paragraph_story_location(0).unwrap().unwrap();
    let heading = doc.paragraph_story_location(1).unwrap().unwrap();
    doc.add_heading_hyperlink_at(&source, &heading, "link", None)
        .unwrap();
    let doc = reopen(&mut doc);
    assert!(
        listed_ranges(&doc)
            .iter()
            .any(|(name, _, _)| name == "Heading_2"),
        "{:?}",
        listed_ranges(&doc)
    );
}

#[test]
fn removing_a_saved_thread_across_paragraphs_is_taken_in_place() {
    let mut doc = doc_with(&["one", "two", "three", "four"]);
    let kept = doc
        .add_comment(run_range(3, 0, 3, 1), "Di", None, "kept")
        .unwrap();
    let root = doc
        .add_comment(run_range(0, 0, 2, 1), "Ada", None, "three paragraphs")
        .unwrap();
    doc.reply_to(root, "Ben", "a reply").unwrap();
    let mut doc = reopen(&mut doc);
    let stories = doc
        .remove_comment_in_place(root)
        .unwrap()
        .expect("a saved thread is removed in place");
    assert_eq!(stories.len(), 2);
    let doc = reopen(&mut doc);
    let ids: Vec<i32> = doc.comments().iter().map(CommentRef::id).collect();
    assert_eq!(ids, [kept]);
    assert_eq!(texts(&doc), ["one", "two", "three", "four"]);
}

/// A note whose text carries a comment: removing the note removes the
/// comment's marks too, which the in-place route leaves to the staged one.
#[test]
fn removing_a_commented_note_is_left_to_the_staged_route() {
    let mut doc = doc_with(&["noted", "other"]);
    let note = doc.add_footnote("commented note");
    doc.paragraph_mut(0).unwrap().add_footnote_ref(note);
    let in_note = story_paragraph(&doc, StoryKind::Footnote, 0);
    doc.add_story_comment(story_range(&in_note, 0, 1), "Ada", None, "in the note")
        .unwrap();
    doc.add_comment(run_range(1, 0, 1, 1), "Ben", None, "in the body")
        .unwrap();
    let mut doc = reopen(&mut doc);
    let before = doc.to_bytes().unwrap();
    assert_eq!(
        doc.remove_note_in_place(StoryKind::Footnote, note).unwrap(),
        None
    );
    assert_eq!(doc.to_bytes().unwrap(), before);
    doc.remove_footnote(note).unwrap();
    assert!(doc.footnotes().iter().all(|(id, _)| *id != note));
}

/// A package with no styles part gets one with its first comment on text: a
/// relationship added afterwards takes an id neither the comment's parts nor
/// the styles part hold.
#[test]
fn a_first_comment_on_text_reserves_the_styles_part_it_adds() {
    let mut package =
        OpcPackage::from_reader(Cursor::new(doc_with(&["alpha beta"]).to_bytes().unwrap()))
            .unwrap();
    package.remove_part("/word/styles.xml");
    package.content_types.remove_override("/word/styles.xml");
    let relationships = package.get_part_rels_mut("/word/document.xml").unwrap();
    relationships
        .items
        .retain(|rel| !rel.rel_type.ends_with("/styles"));
    let mut bytes = Cursor::new(Vec::new());
    package.write_to(&mut bytes).unwrap();
    let mut doc = Document::from_bytes(&bytes.into_inner()).unwrap();
    // A refused comment drops its staged copy: the next one takes the first id.
    assert!(
        doc.add_comment_on_text("gamma", "Ada", "x", TextCommentOptions::default())
            .is_err()
    );
    let id = doc
        .add_comment_on_text("beta", "Ada", "x", TextCommentOptions::default())
        .unwrap();
    assert_eq!(id, 0);
    let link = doc.add_hyperlink_relationship("https://example.com/");
    let saved = doc.to_bytes().unwrap();
    let package = OpcPackage::from_reader(Cursor::new(saved.clone())).unwrap();
    let relationships = &package.get_part_rels("/word/document.xml").unwrap().items;
    let ids = relationships
        .iter()
        .map(|rel| rel.id.as_str())
        .collect::<Vec<_>>();
    let distinct = ids.iter().collect::<std::collections::HashSet<_>>();
    assert_eq!(distinct.len(), ids.len(), "{ids:?}");
    assert!(ids.contains(&link.as_str()), "{ids:?}");
    assert_eq!(Document::from_bytes(&saved).unwrap().comments().len(), 1);
}

/// Ann's comment on "brave", dated in a zone an hour east of UTC, or undated.
fn ann_comments(doc: &mut Document, date: CommentDate<'_>) -> i32 {
    doc.add_comment_on_text(
        "brave",
        "Ann",
        "root",
        TextCommentOptions {
            date,
            ..Default::default()
        },
    )
    .unwrap()
}

/// "Hello brave world" with Ann's dated comment on "brave".
fn commented() -> (Document, i32) {
    let mut doc = doc_with(&["Hello brave world"]);
    let id = ann_comments(&mut doc, CommentDate::At("2026-11-27T18:52:00+01:00"));
    (doc, id)
}

/// `doc` saved, each part through `edit` (its name, its text), opened again.
fn rewritten(doc: &mut Document, edit: impl Fn(&str, String) -> String) -> Document {
    let mut package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    let names = package.parts.keys().cloned().collect::<Vec<_>>();
    for name in names.iter().filter(|name| name.ends_with(".xml")) {
        let xml = String::from_utf8(package.get_part(name).unwrap().to_vec()).unwrap();
        package.set_part(name, edit(name, xml).into_bytes());
    }
    if names.iter().all(|name| name != "/word/people.xml") {
        let people = edit("/word/people.xml", String::new());
        if !people.is_empty() {
            package.set_part("/word/people.xml", people.into_bytes());
            package.content_types.add_override(
                "/word/people.xml",
                "application/vnd.openxmlformats-officedocument.wordprocessingml.people+xml",
            );
            package.get_or_create_part_rels("/word/document.xml").add(
                "http://schemas.microsoft.com/office/2011/relationships/people",
                "people.xml",
            );
        }
    }
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    Document::from_bytes(&out.into_inner()).unwrap()
}

/// What Word keeps beside a comment (W10, W11, Q8), as each edit leaves it:
/// the entry a part holds.
#[test]
fn new_comments_and_replies_carry_the_metadata_word_writes() {
    type Row = (&'static str, fn() -> Document, &'static str, &'static str);
    let rows: [Row; 11] = [
        (
            "a comment has a durable id",
            || commented().0,
            "word/commentsIds.xml",
            r#"<w16cid:commentId w16cid:paraId="00000001" w16cid:durableId="00000001"/>"#,
        ),
        (
            "and its instant in UTC under it",
            || commented().0,
            "word/commentsExtensible.xml",
            r#"<w16cex:commentExtensible w16cex:durableId="00000001" w16cex:dateUtc="2026-11-27T17:52:00Z"/>"#,
        ),
        (
            "an undated comment has no UTC date",
            || {
                let mut doc = doc_with(&["Hello brave world"]);
                ann_comments(&mut doc, CommentDate::Undated);
                doc
            },
            "word/commentsExtensible.xml",
            r#"<w16cex:commentExtensible w16cex:durableId="00000001"/>"#,
        ),
        (
            "a new thread is open",
            || commented().0,
            "word/commentsExtended.xml",
            r#"<w15:commentEx w15:paraId="00000001" w15:done="0"/>"#,
        ),
        (
            "a reply has ids of its own",
            || {
                let (mut doc, root) = commented();
                doc.reply_to(root, "Ben", "first").unwrap();
                doc
            },
            "word/commentsIds.xml",
            r#"<w16cid:commentId w16cid:paraId="00000002" w16cid:durableId="00000002"/>"#,
        ),
        (
            "a reply to a reply names the root",
            || {
                let (mut doc, root) = commented();
                let first = doc.reply_to(root, "Ben", "first").unwrap();
                doc.reply_to(first, "Cy", "second").unwrap();
                doc
            },
            "word/commentsExtended.xml",
            r#"<w15:commentEx w15:paraId="00000003" w15:paraIdParent="00000001" w15:done="0"/>"#,
        ),
        (
            "resolving a reply resolves its whole thread",
            || {
                let (mut doc, root) = commented();
                let reply = doc.reply_to(root, "Ben", "first").unwrap();
                doc.resolve_comment(reply, true).unwrap();
                doc
            },
            "word/commentsExtended.xml",
            concat!(
                r#"<w15:commentEx w15:paraId="00000001" w15:done="1"/>"#,
                r#"<w15:commentEx w15:paraId="00000002" w15:paraIdParent="00000001" w15:done="1"/>"#,
            ),
        ),
        (
            "a reply to a resolved thread keeps it resolved",
            || {
                let (mut doc, root) = commented();
                doc.resolve_comment(root, true).unwrap();
                doc.reply_to(root, "Ben", "first").unwrap();
                doc
            },
            "word/commentsExtended.xml",
            r#"<w15:commentEx w15:paraId="00000002" w15:paraIdParent="00000001" w15:done="1"/>"#,
        ),
        (
            "an author new to people.xml joins it, a known one does not again",
            || {
                let mut doc = rewritten(&mut doc_with(&["Hello brave world"]), |name, xml| {
                    match name {
                        "/word/people.xml" => concat!(
                            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
                            r#"<w15:people xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml">"#,
                            r#"<w15:person w15:author="Ann"><w15:presenceInfo w15:providerId="Windows Live" w15:userId="1"/></w15:person>"#,
                            "</w15:people>",
                        )
                        .to_owned(),
                        _ => xml,
                    }
                });
                let root = ann_comments(&mut doc, CommentDate::Undated);
                doc.reply_to(root, "Ben & Co", "first").unwrap();
                doc
            },
            "word/people.xml",
            concat!(
                r#"<w15:presenceInfo w15:providerId="Windows Live" w15:userId="1"/></w15:person>"#,
                r#"<w15:person w15:author="Ben &amp; Co"><w15:presenceInfo w15:providerId="None" w15:userId="Ben &amp; Co"/></w15:person></w15:people>"#,
            ),
        ),
        (
            "a parent named by a first paragraph is resolved with its reply",
            || {
                let mut doc = doc_with(&["Hello brave world"]);
                doc.add_comment_on_text(
                    "brave",
                    "Ann",
                    "first\nlast",
                    TextCommentOptions::default(),
                )
                .unwrap();
                doc.reply_to(0, "Ben", "reply").unwrap();
                // An older producer names the parent's first paragraph.
                let mut doc = rewritten(&mut doc, |_, xml| {
                    xml.replace(r#"paraIdParent="00000002""#, r#"paraIdParent="00000001""#)
                });
                doc.resolve_comment(1, true).unwrap();
                doc
            },
            "word/commentsExtended.xml",
            r#"<w15:commentEx w15:paraId="00000002" w15:done="1"/>"#,
        ),
        (
            "ids stay within MS-DOCX bounds",
            || {
                // Word's highest paragraph id and durable id taken.
                let mut doc = rewritten(&mut commented().0, |_, xml| {
                    xml.replace(r#"paraId="00000001""#, r#"paraId="7FFFFFFF""#)
                        .replace(r#"durableId="00000001""#, r#"durableId="7FFFFFFE""#)
                });
                doc.reply_to(0, "Ben", "first").unwrap();
                doc
            },
            "word/commentsIds.xml",
            r#"<w16cid:commentId w16cid:paraId="00000001" w16cid:durableId="00000001"/>"#,
        ),
    ];
    let mut failures = Vec::new();
    for (name, build, part, entry) in rows {
        let mut doc = build();
        let report = doc.validate().unwrap();
        assert!(report.is_valid(), "{name}: {:?}", report.findings);
        let parts = crate::support::package_parts(&doc.to_bytes().unwrap());
        let xml = parts
            .get(part)
            .map(|xml| String::from_utf8_lossy(xml).into_owned());
        if !xml.as_ref().is_some_and(|xml| xml.contains(entry)) {
            failures.push(format!("{name}: {part} holds no {entry}\n{xml:?}"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
    // The last new comment removed takes the parts it made.
    let (mut doc, root) = commented();
    assert!(doc.remove_comment(root).unwrap());
    let parts = crate::support::package_parts(&doc.to_bytes().unwrap());
    assert!(
        !parts.keys().any(|part| part.starts_with("word/comments")),
        "{:?}",
        parts.keys()
    );
}

/// A part beside the comments that does not read, or two of a kind, takes
/// no entry: the comment is added all the same. (A reply reads the thread
/// links, which such a part leaves unproved, and is refused.)
#[test]
fn a_comment_beside_an_unreadable_metadata_part_is_added_without_its_entries() {
    let (mut doc, _) = commented();
    let mut broken = rewritten(&mut doc, |name, xml| match name {
        "/word/commentsIds.xml" => xml.replace("w16cid:commentsIds", "w16cid:other"),
        _ => xml,
    });
    let added = ann_comments(&mut broken, CommentDate::Undated);
    assert_eq!(comment(&broken, added).durable_id(), None);
    let mut package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    package.get_or_create_part_rels("/word/document.xml").add(
        "http://schemas.microsoft.com/office/2018/08/relationships/commentsExtensible",
        "commentsExtensible.xml",
    );
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    let mut twice = Document::from_bytes(&out.into_inner()).unwrap();
    let ids = twice.part_xml("/word/commentsIds.xml").unwrap();
    let added = ann_comments(&mut twice, CommentDate::Undated);
    assert_eq!(comment(&twice, added).text(), "root");
    assert_eq!(comment(&twice, added).durable_id(), None);
    assert_eq!(twice.part_xml("/word/commentsIds.xml").unwrap(), ids);
}

/// A reply resolved, then removed, on the files Word and Google Docs saved:
/// each stays valid, and the parts a session made and emptied go.
#[test]
fn a_reply_resolved_and_removed_leaves_word_and_google_files_valid() {
    for producer in ["word", "google"] {
        let mut doc = crate::support::corpus_doc(&format!("{producer}/report.docx"));
        let parts = |doc: &mut Document| {
            crate::support::package_parts(&doc.to_bytes().unwrap())
                .into_keys()
                .collect::<Vec<_>>()
        };
        let before = parts(&mut doc);
        let root = doc.comments()[0].id();
        let reply = doc.reply_to(root, "Ben", "agreed").unwrap();
        doc.resolve_comment(reply, true).unwrap();
        assert!(doc.validate().unwrap().is_valid(), "{producer}: resolved");
        assert!(doc.remove_comment(reply).unwrap());
        assert!(doc.validate().unwrap().is_valid(), "{producer}: removed");
        assert_eq!(parts(&mut doc), before, "{producer}");
    }
}

#[test]
fn a_comment_reads_back_its_durable_id_and_utc_date() {
    let (mut doc, root) = commented();
    let undated = doc
        .reply_to_with_date(root, "Ben", "first", CommentDate::Undated)
        .unwrap();
    let doc = reopen(&mut doc);
    assert_eq!(
        comment(&doc, root).durable_id().as_deref(),
        Some("00000001")
    );
    assert_eq!(
        comment(&doc, root).date_utc().as_deref(),
        Some("2026-11-27T17:52:00Z")
    );
    assert_eq!(
        comment(&doc, undated).durable_id().as_deref(),
        Some("00000002")
    );
    assert_eq!(comment(&doc, undated).date_utc(), None);
    let metadata = doc.comment_metadata();
    assert_eq!(
        metadata[&root].date_utc.as_deref(),
        Some("2026-11-27T17:52:00Z")
    );
    assert_eq!(metadata[&undated].durable_id.as_deref(), Some("00000002"));
}

/// The location of body paragraph `slot`, in a body whose items are its
/// direct paragraphs.
fn body_paragraph(doc: &Document, slot: usize) -> ContentLocation {
    let body = doc
        .stories()
        .unwrap()
        .into_iter()
        .find(|story| story.kind() == StoryKind::Body)
        .unwrap();
    doc.story_items(&body).unwrap()[slot].location().clone()
}

/// The direct body block of body paragraph `slot`.
fn paragraph_block(slot: usize) -> ControlBlock {
    ControlBlock {
        slot,
        owner_index: 0,
        item_index: 0,
    }
}

/// Move comment `id` onto `range` of body paragraph `slot` holding the
/// edit's undo, in place when the facade takes it, else by the staged
/// route: the body slots changed in place.
fn move_in_place(doc: &mut Document, id: i32, range: StoryRunRange, slot: usize) -> Vec<usize> {
    doc.hold_edit_undo();
    let moved = doc
        .move_comment_in_block(id, &range, paragraph_block(slot))
        .unwrap();
    let slots = doc
        .take_edit_undo()
        .map(|undo| {
            undo.report()
                .body_blocks
                .iter()
                .map(|change| change.slot)
                .collect()
        })
        .unwrap_or_default();
    if moved.is_none() {
        doc.move_comment(id, range).unwrap();
    }
    slots
}

/// A comment of `Ada` on "beta" in "alpha beta gamma", the second of three
/// paragraphs.
fn comment_on_beta() -> (Document, i32) {
    let mut doc = doc_with(&["before", "alpha beta gamma", "after"]);
    let id = doc
        .add_comment_on_text(
            "beta",
            "Ada",
            "on beta",
            TextCommentOptions {
                date: CommentDate::Undated,
                ..Default::default()
            },
        )
        .unwrap();
    (doc, id)
}

#[test]
fn a_comment_moved_within_its_body_paragraph_is_moved_in_place() {
    // Runs "alpha ", "beta", the reference, " gamma": before the reference,
    // on it and after it.
    for (start, end, anchored) in [
        (0, 1, "alpha "),
        (0, 2, "alpha beta"),
        (2, 4, " gamma"),
        (0, 4, "alpha beta gamma"),
    ] {
        let (mut doc, id) = comment_on_beta();
        let location = body_paragraph(&doc, 1);
        let range = story_range(&location, start, end);
        assert_eq!(
            doc.move_comment_in_place_slots(id, &range, paragraph_block(1)),
            Some(vec![1]),
            "{start}..{end}"
        );
        assert_eq!(move_in_place(&mut doc, id, range, 1), [1], "{start}..{end}");

        let doc = reopen(&mut doc);
        assert_eq!(texts(&doc), ["before", "alpha beta gamma", "after"]);
        assert_eq!(
            doc.comment_anchor_text(id).unwrap().as_deref(),
            Some(anchored),
            "{start}..{end}"
        );
        assert_eq!(comment_marks(&doc), [id, id, id]);
    }
}

#[test]
fn a_comment_moved_onto_its_own_range_changes_nothing() {
    let (mut doc, id) = comment_on_beta();
    let range = doc.comment_anchor(id).unwrap().unwrap();
    let saved = doc.to_bytes().unwrap();
    assert_eq!(
        doc.move_comment_in_place_slots(id, &range, paragraph_block(1)),
        Some(vec![])
    );
    assert!(move_in_place(&mut doc, id, range, 1).is_empty());
    assert_eq!(doc.to_bytes().unwrap(), saved);
}

#[test]
fn a_comment_moved_to_another_body_paragraph_is_moved_in_place() {
    // Forward (slot 1 -> slot 2) and backward (slot 1 -> slot 0).
    for (dest, expected_slots, anchored) in [(2, vec![1, 2], "after"), (0, vec![0, 1], "before")] {
        let (mut doc, id) = comment_on_beta();
        let range = story_range(&body_paragraph(&doc, dest), 0, 1);
        assert_eq!(
            doc.move_comment_in_place_slots(id, &range, paragraph_block(dest)),
            Some(expected_slots.clone()),
            "dest={dest}"
        );
        assert_eq!(
            move_in_place(&mut doc, id, range, dest),
            expected_slots,
            "dest={dest}"
        );
        let reopened = reopen(&mut doc);
        assert_eq!(texts(&reopened), ["before", "alpha beta gamma", "after"]);
        assert_eq!(
            reopened.comment_anchor_text(id).unwrap().as_deref(),
            Some(anchored),
            "dest={dest}"
        );
        assert_eq!(comment_marks(&reopened), [id, id, id]);
    }
}

#[test]
fn a_reversed_range_crossing_the_reference_run_is_refused() {
    // Runs: "alpha " (0), "beta" (1), commentReference (2), " gamma" (3).
    // (3, 2) is reversed before rebasing and would collapse to (2, 2) after rebasing.
    let (mut doc, id) = comment_on_beta();
    let saved = doc.to_bytes().unwrap();
    let range = story_range(&body_paragraph(&doc, 1), 3, 2);
    assert_eq!(
        doc.move_comment_in_place_slots(id, &range, paragraph_block(1)),
        None
    );
    assert_eq!(
        doc.move_comment_in_block(id, &range, paragraph_block(1))
            .unwrap(),
        None
    );
    assert!(doc.move_comment(id, range).is_err());
    assert_eq!(doc.to_bytes().unwrap(), saved);
}

#[test]
fn a_comment_with_mixed_case_para_id_reply_takes_the_staged_route() {
    let (mut doc, root) = comment_on_beta();
    let reply = doc
        .reply_to_with_date(root, "Ben", "reply", CommentDate::Undated)
        .unwrap();
    let bytes = doc.to_bytes().unwrap();
    let mut package =
        oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(bytes)).expect("package opens");
    let ext = String::from_utf8(
        package
            .get_part("word/commentsExtended.xml")
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    // Flip paraId/paraIdParent hex letters to lowercase so they differ in case
    // from comments.xml while still naming the same reply relationship.
    let mut lower = String::with_capacity(ext.len());
    let mut rest = ext.as_str();
    while let Some(pos) = rest.find("paraId") {
        let after = &rest[pos..];
        let eq = after.find('"').unwrap();
        let val_start = pos + eq + 1;
        let val_end = val_start + rest[val_start..].find('"').unwrap();
        lower.push_str(&rest[..val_start]);
        lower.push_str(&rest[val_start..val_end].to_ascii_lowercase());
        rest = &rest[val_end..];
    }
    lower.push_str(rest);
    package.set_part("word/commentsExtended.xml", lower.into_bytes());
    let mut saved = Vec::new();
    package
        .write_to(std::io::Cursor::new(&mut saved))
        .expect("package saves");

    let doc = Document::from_bytes(&saved).unwrap();
    let range = story_range(&body_paragraph(&doc, 1), 0, 1);
    assert_eq!(
        doc.move_comment_in_place_slots(root, &range, paragraph_block(1)),
        None,
        "root with mixed-case reply must not move alone"
    );
    assert_eq!(
        doc.move_comment_in_place_slots(reply, &range, paragraph_block(1)),
        None,
        "reply with mixed-case paraId must not move alone"
    );
}

#[test]
fn a_comment_move_out_of_its_story_takes_the_staged_route() {
    // To a header.
    let (mut doc, id) = comment_on_beta();
    doc.set_header("Header words");
    let header = story_paragraph(&doc, StoryKind::Header, 0);
    let range = story_range(&header, 0, 1);
    assert_eq!(
        doc.move_comment_in_place_slots(id, &range, paragraph_block(1)),
        None
    );
    doc.move_comment(id, range).unwrap();
    let reopened = reopen(&mut doc);
    assert_eq!(anchor_kind(&reopened, id), StoryKind::Header);

    // From a header.
    let mut doc = doc_with(&["body text"]);
    doc.set_header("Header words");
    let header = story_paragraph(&doc, StoryKind::Header, 0);
    let id = doc
        .add_story_comment_with_date(
            story_range(&header, 0, 1),
            "Ada",
            None,
            "On the header",
            CommentDate::Undated,
        )
        .unwrap();
    let range = story_range(&body_paragraph(&doc, 0), 0, 1);
    assert_eq!(
        doc.move_comment_in_place_slots(id, &range, paragraph_block(0)),
        None
    );
    assert!(move_in_place(&mut doc, id, range, 0).is_empty());
    let reopened = reopen(&mut doc);
    assert_eq!(anchor_kind(&reopened, id), StoryKind::Body);
}

#[test]
fn a_comment_with_a_reply_moves_by_the_staged_route() {
    let (mut doc, id) = comment_on_beta();
    let reply = doc
        .reply_to_with_date(id, "Ben", "reply", CommentDate::Undated)
        .unwrap();
    let range = story_range(&body_paragraph(&doc, 1), 0, 1);
    assert_eq!(
        doc.move_comment_in_place_slots(id, &range, paragraph_block(1)),
        None
    );
    assert!(move_in_place(&mut doc, id, range, 1).is_empty());
    let reopened = reopen(&mut doc);
    for moved in [id, reply] {
        assert_eq!(
            reopened.comment_anchor_text(moved).unwrap().as_deref(),
            Some("alpha ")
        );
    }
}

#[test]
fn a_comment_whose_source_paragraph_holds_only_its_marks_is_left_to_the_staged_route() {
    let mut doc = doc_with(&["text"]);
    let id = doc
        .add_comment(run_range(0, 0, 0, 1), "Ada", None, "root")
        .unwrap();
    let body = format!(
        concat!(
            r#"<w:p><w:commentRangeStart w:id="{id}"/><w:commentRangeEnd w:id="{id}"/>"#,
            r#"<w:r><w:commentReference w:id="{id}"/></w:r></w:p>"#,
            r#"<w:p><w:r><w:t>text</w:t></w:r></w:p>"#
        ),
        id = id
    );
    let mut doc = Document::from_bytes(&with_body(doc.to_bytes().unwrap(), &body)).unwrap();
    let saved = doc.to_bytes().unwrap();
    let range = story_range(&body_paragraph(&doc, 1), 0, 1);
    assert_eq!(
        doc.move_comment_in_place_slots(id, &range, paragraph_block(1)),
        None
    );
    assert_eq!(
        doc.move_comment_in_block(id, &range, paragraph_block(1))
            .unwrap(),
        None
    );
    assert_eq!(doc.to_bytes().unwrap(), saved);
}

#[test]
fn a_comment_move_the_staged_route_refuses_is_refused_unchanged() {
    let (mut doc, id) = comment_on_beta();
    let saved = doc.to_bytes().unwrap();
    // Past the last run, and a reversed range.
    for (start, end) in [(0, 9), (3, 1)] {
        let range = story_range(&body_paragraph(&doc, 1), start, end);
        assert_eq!(
            doc.move_comment_in_place_slots(id, &range, paragraph_block(1)),
            None
        );
        assert!(doc.move_comment(id, range).is_err());
        assert_eq!(doc.to_bytes().unwrap(), saved);
    }
    // An unknown comment.
    let range = story_range(&body_paragraph(&doc, 1), 0, 1);
    assert_eq!(
        doc.move_comment_in_place_slots(id + 100, &range, paragraph_block(1)),
        None
    );
}

#[test]
fn a_reference_run_with_root_attributes_travels_whole_in_place() {
    let mut doc = doc_with(&["text"]);
    let id = doc
        .add_comment(run_range(0, 0, 0, 1), "Ada", None, "root")
        .unwrap();
    let body = format!(
        concat!(
            r#"<w:p w:rsidR="00AB0001"><w:commentRangeStart w:id="{id}"/>"#,
            r#"<w:r w:rsidR="00AB0002"><w:t>commented</w:t></w:r><w:commentRangeEnd w:id="{id}"/>"#,
            r#"<w:r w:rsidR="00AB0003"><w:rPr><w:rStyle w:val="CommentReference"/></w:rPr>"#,
            r#"<w:commentReference w:id="{id}"/></w:r><w:r><w:t> tail</w:t></w:r></w:p>"#
        ),
        id = id
    );
    for (start, end, anchored) in [(0, 0, ""), (2, 3, " tail"), (0, 3, "commented tail")] {
        let mut doc = Document::from_bytes(&with_body(doc.to_bytes().unwrap(), &body)).unwrap();
        let range = story_range(&body_paragraph(&doc, 0), start, end);
        assert_eq!(
            doc.move_comment_in_place_slots(id, &range, paragraph_block(0)),
            Some(vec![0])
        );
        assert_eq!(move_in_place(&mut doc, id, range, 0), [0]);
        let doc = reopen(&mut doc);
        assert_eq!(texts(&doc), ["commented tail"]);
        assert_eq!(
            doc.comment_anchor_text(id).unwrap().as_deref(),
            Some(anchored),
            "{start}..{end}"
        );
    }
}

/// The main part of `doc` as saved, for a check of what its markup holds.
fn main_part(doc: &mut Document) -> String {
    let package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    let part = package.main_document_part().unwrap();
    String::from_utf8(package.get_part(&part).unwrap().to_vec()).unwrap()
}

#[test]
fn removing_or_moving_a_comment_removes_the_google_control_it_left_empty() {
    // Google Docs saves the start of a comment range alone in an inline
    // content control tagged `goog_rdk_N`. The control goes with the mark
    // when it held nothing else (removed, or moved to another text); one that
    // held more, and one that was empty before, stay.
    let control = |tag: &str, inside: &str| {
        format!(
            r#"<w:sdt><w:sdtPr><w:id w:val="{}"/><w:tag w:val="{tag}"/></w:sdtPr><w:sdtContent>{inside}</w:sdtContent></w:sdt>"#,
            tag.len() * 7919
        )
    };
    for (moves, case, tag, extra, controls_left, other_comment) in [
        (false, "alone", "goog_rdk_0", "", 1, false),
        (false, "alone, among others", "goog_rdk_0", "", 1, true),
        (
            false,
            "with a run",
            "goog_rdk_1",
            "<w:r><w:t>kept</w:t></w:r>",
            2,
            true,
        ),
        (false, "not Google's", "other", "", 2, true),
        (true, "moved", "goog_rdk_0", "", 1, false),
    ] {
        let mut doc = Document::new();
        let mut paragraph = doc.add_paragraph("");
        paragraph.add_run("one two");
        paragraph.add_run(" three");
        if other_comment {
            doc.add_comment(run_range(0, 1, 0, 2), "Ben", None, "stays")
                .unwrap();
        }
        let id = doc
            .add_comment(run_range(0, 0, 0, 1), "Ada", None, "remark")
            .unwrap();
        let mark = format!(r#"<w:commentRangeStart w:id="{id}"/>"#);
        let xml = main_part(&mut doc);
        assert!(xml.contains(&mark), "{case}");
        // The control around the mark, and a control that was empty before.
        let xml = xml
            .replace(&mark, &control(tag, &format!("{mark}{extra}")))
            .replace(
                "<w:body>",
                &format!("<w:body><w:p>{}</w:p>", control("goog_rdk_9", "")),
            );
        let mut doc = Document::from_bytes(&crate::support::with_main_part(
            doc.to_bytes().unwrap(),
            &xml,
        ))
        .unwrap();
        let id = doc
            .comments()
            .iter()
            .find(|comment| comment.author() == Some("Ada"))
            .unwrap()
            .id();
        if moves {
            doc.move_comment_to_text(id, "three", 0).unwrap();
        } else {
            assert!(doc.remove_comment(id).unwrap(), "{case}");
        }
        let xml = main_part(&mut doc);
        assert_eq!(
            xml.matches("<w:commentRangeStart").count(),
            usize::from(other_comment || moves),
            "{case}"
        );
        assert_eq!(xml.matches("<w:sdt>").count(), controls_left, "{case}");
        assert!(
            xml.contains("goog_rdk_9"),
            "{case}: the empty control stays"
        );
        // A save and a reopen leave the document as the edit did. (A control
        // nested in another control Google left is not handled: only the
        // control that holds the mark directly is removed.)
        let mut reopened = crate::support::reopen(&mut doc);
        assert_eq!(
            main_part(&mut reopened).matches("<w:sdt>").count(),
            controls_left,
            "{case}: after a reopen"
        );
    }
}

/// An opened document saves the copied comments: the copy is not an edit of
/// the body part alone.
#[test]
fn clone_content_of_an_opened_document_saves_the_copied_comments_and_replies() {
    let mut doc = doc_with(&["Hello brave world", "other"]);
    let root = doc
        .add_comment_on_text(
            "brave",
            "Ada",
            "root",
            TextCommentOptions {
                date: CommentDate::Undated,
                ..Default::default()
            },
        )
        .unwrap();
    doc.reply_to(root, "Ben", "a reply").unwrap();
    let bytes = doc.to_bytes().unwrap();
    let mut doc = Document::from_bytes(&bytes).unwrap();
    let items = doc.story_items(&body_story(&doc)).unwrap();
    let (source, destination) = (items[0].location().clone(), items[1].location().clone());
    // The in-place route the Python binding takes for body indexes declines a
    // block with comment anchors, and the staged route copies them.
    if doc.clone_body_block_in_place(0, 1).unwrap().is_none() {
        doc.clone_content(&source, &destination).unwrap();
    }
    let saved = Document::from_bytes(&doc.to_bytes().unwrap()).unwrap();
    let mut listed: Vec<String> = saved.comments().iter().map(|c| c.text()).collect();
    listed.sort();
    assert_eq!(listed, ["a reply", "a reply", "root", "root"]);
    let ids: std::collections::HashSet<i32> = saved.comments().iter().map(|c| c.id()).collect();
    assert_eq!(ids.len(), 4);
}

/// The labels and the scale of the first page of a margin render.
fn margin_page(
    doc: &Document,
    options: oxoffice_docx::RenderOptions,
) -> (Vec<String>, Option<f64>) {
    let layout = doc.layout_deterministic_with_options(options).unwrap();
    let page = &layout.layout.pages[0];
    let mut texts = Vec::new();
    oxoffice_layout::walk(&page.elements, &mut |element, _| {
        if let oxoffice_layout::PositionedElement::Text(run) = element {
            texts.push(run.text.clone());
        }
    });
    let scale = match page.elements.as_slice() {
        [oxoffice_layout::PositionedElement::Group(group)] => Some(group.transform.a),
        _ => None,
    };
    (texts, scale)
}

#[test]
fn comments_print_in_a_margin_only_when_asked() {
    use oxoffice_docx::{CommentsDisplay, RenderOptions};

    let mut doc = doc_with(&["Hello brave world", "A second paragraph"]);
    let root = doc
        .add_comment_on_text(
            "brave",
            "Ada Lovelace",
            "Which one?",
            TextCommentOptions {
                initials: Some("AL"),
                ..Default::default()
            },
        )
        .unwrap();
    doc.reply_to_with_initials(
        root,
        "Ada Lovelace",
        Some("AL"),
        "This one.",
        CommentDate::Undated,
    )
    .unwrap();
    doc.add_comment_on_text("second", "", "No author.", TextCommentOptions::default())
        .unwrap();

    let (plain, scale) = margin_page(&doc, RenderOptions::default());
    assert_eq!(scale, None, "the default render keeps the page as it is");
    assert!(!plain.iter().any(|text| text.contains("Commented")));

    let margin = RenderOptions::default().with_comments(CommentsDisplay::Margin);
    let (texts, scale) = margin_page(&doc, margin);
    // Letter with 1 inch margins: Word's 224/300.
    assert!((scale.unwrap() - 224.0 / 300.0).abs() < 1e-9, "{scale:?}");
    // Runs split at spaces: read the page as one string, balloons in order.
    let drawn = texts.concat();
    let mut rest = drawn.as_str();
    for text in [
        "Commented [AL1]: Which one?",
        "Commented [AL1R2]: This one.",
        "Commented [2]: No author.",
    ] {
        let at = rest
            .find(text)
            .unwrap_or_else(|| panic!("{text} in {drawn}"));
        rest = &rest[at + text.len()..];
    }
    assert!(
        doc.to_pdf_deterministic_with_options(margin.with_fillable_forms(true))
            .unwrap_err()
            .to_string()
            .contains("comments in a margin and fillable forms exclude each other")
    );
}

/// The grey pane and the balloon boxes of the first page of a margin
/// render, in page points before the scale, and the render notes.
fn margin_boxes(
    doc: &Document,
) -> (
    oxoffice_layout::Rect,
    Vec<oxoffice_layout::Rect>,
    Vec<String>,
) {
    use oxoffice_layout::PositionedElement;
    let margin = oxoffice_docx::RenderOptions::default()
        .with_comments(oxoffice_docx::CommentsDisplay::Margin);
    let layout = doc.layout_deterministic_with_options(margin).unwrap();
    let layout = &layout.layout;
    let [PositionedElement::Group(group)] = layout.pages[0].elements.as_slice() else {
        panic!("one scaled group");
    };
    let Some(PositionedElement::FilledRect { rect: pane, .. }) = group.children.first() else {
        panic!("the pane first");
    };
    let boxes = group
        .children
        .iter()
        .filter_map(|child| match child {
            PositionedElement::Path(path) if path.fill.is_some() && path.stroke.is_some() => {
                path.path.bounds()
            }
            _ => None,
        })
        .collect();
    let notes = layout
        .diagnostics
        .iter()
        .map(|note| note.message.clone())
        .collect();
    (*pane, boxes, notes)
}

fn words(count: usize) -> String {
    vec!["lorem"; count].join(" ")
}

#[test]
fn comment_balloons_stack_inside_the_page_and_say_what_they_leave_out() {
    // (paragraphs, comments as (anchor text, comment text), notes expected)
    let lines: Vec<String> = (0..28).map(|line| format!("Line {line:02}")).collect();
    let foot: Vec<(String, String)> = (14..28)
        .map(|line| (format!("Line {line:02}"), words(60)))
        .collect();
    let long = vec![
        ("Line 00".to_owned(), words(900)),
        ("Line 01".to_owned(), "Short.".to_owned()),
    ];
    let same_line = vec![
        ("Line 00".to_owned(), "First.".to_owned()),
        ("Line 00".to_owned(), "Second.".to_owned()),
    ];
    for (name, comments, cut) in [
        ("two on one line", &same_line, false),
        ("fourteen at the foot", &foot, true),
        ("a long one above a short one", &long, true),
    ] {
        let paragraphs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let mut doc = doc_with(&paragraphs);
        for (anchor, text) in comments {
            doc.add_comment_on_text(anchor, "Ada", text, TextCommentOptions::default())
                .unwrap();
        }
        let (pane, boxes, notes) = margin_boxes(&doc);
        // Letter with 1 inch margins: the text area ends at 540.
        assert!(
            (pane.x - 549.12).abs() < 1e-6 && (pane.width - 257.28).abs() < 1e-6,
            "{name}: {pane:?}"
        );
        assert_eq!(boxes.len(), comments.len(), "{name}: every balloon drawn");
        for pair in boxes.windows(2) {
            assert!(
                pair[1].y >= pair[0].y + pair[0].height + 0.96 - 1e-6,
                "{name}: {pair:?}"
            );
        }
        assert!(
            boxes.iter().all(|b| b.y >= 0.0 && b.y + b.height <= 792.0),
            "{name}: {boxes:?}"
        );
        assert!((boxes[0].x - 571.44).abs() < 1e-6, "{name}: {:?}", boxes[0]);
        assert_eq!(
            notes.iter().any(|note| note.contains("cut to fit")),
            cut,
            "{name}: {notes:?}"
        );
    }
}

#[test]
fn comments_the_margin_cannot_print_or_draw_in_full_get_render_notes() {
    let mut doc = doc_with(&["Hello brave world"]);
    let kept = doc
        .add_comment_on_text("brave", "Ada", "Kept.", TextCommentOptions::default())
        .unwrap();
    let lost = doc
        .add_comment_on_text("world", "Ada", "No anchor.", TextCommentOptions::default())
        .unwrap();
    let tabled = doc
        .add_comment_on_text(
            "Hello",
            "Ada",
            "Has a table.",
            TextCommentOptions::default(),
        )
        .unwrap();
    // Only the first and last comments keep an anchor in the body, and the
    // last one holds a table.
    let bytes = with_body(
        doc.to_bytes().unwrap(),
        &format!(
            r#"<w:p><w:commentRangeStart w:id="{tabled}"/><w:r><w:t xml:space="preserve">Hello </w:t></w:r><w:commentRangeEnd w:id="{tabled}"/><w:r><w:commentReference w:id="{tabled}"/></w:r><w:commentRangeStart w:id="{kept}"/><w:r><w:t>brave</w:t></w:r><w:commentRangeEnd w:id="{kept}"/><w:r><w:commentReference w:id="{kept}"/></w:r></w:p>"#
        ),
    );
    let mut package = OpcPackage::from_reader(Cursor::new(bytes)).unwrap();
    let comments =
        String::from_utf8(package.get_part("/word/comments.xml").unwrap().to_vec()).unwrap();
    let at = comments.rfind("</w:comment>").unwrap();
    let comments = format!(
        "{}<w:tbl><w:tr><w:tc><w:p><w:r><w:t>cell a</w:t></w:r></w:p></w:tc></w:tr></w:tbl>{}",
        &comments[..at],
        &comments[at..]
    );
    package.set_part("/word/comments.xml", comments.into_bytes());
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    let doc = Document::from_bytes(&out.into_inner()).unwrap();
    assert!(doc.comments().iter().any(|comment| comment.id() == lost));

    let (_, boxes, notes) = margin_boxes(&doc);
    assert_eq!(boxes.len(), 2);
    let left_out: Vec<&String> = notes
        .iter()
        .filter(|note| note.contains("left out of the render"))
        .collect();
    // The comment with no anchor is left out; the one with a table is drawn
    // without its table.
    assert_eq!(left_out.len(), 2, "{notes:?}");
    assert!(
        left_out[0].starts_with("1 comment left out of the render"),
        "{left_out:?}"
    );
    assert!(
        left_out[1].starts_with("a table or other block of 1 comment left out of the render"),
        "{left_out:?}"
    );
}

#[test]
fn comment_margin_keeps_threads_together_greys_resolved_ones_and_moves_the_outline() {
    use oxoffice_docx::{CommentsDisplay, RenderOptions};
    use oxoffice_layout::PositionedElement;

    let mut doc = Document::new();
    doc.add_paragraph("Scope").style("Heading1");
    doc.add_paragraph("Hello brave world");
    doc.insert_toc(0, 1).unwrap();
    let first = doc
        .add_comment_on_text("brave", "Ada", "First.", TextCommentOptions::default())
        .unwrap();
    let other = doc
        .add_comment_on_text("world", "Ben", "Other.", TextCommentOptions::default())
        .unwrap();
    doc.reply_to(first, "Ben", "Reply.").unwrap();
    doc.resolve_comment(other, true).unwrap();

    // A document with a table of contents lays out its balloons too.
    let plain = doc
        .layout_deterministic_with_options(RenderOptions::default())
        .unwrap();
    let plain = &plain.layout;
    let margin = doc
        .layout_deterministic_with_options(
            RenderOptions::default().with_comments(CommentsDisplay::Margin),
        )
        .unwrap();
    let margin = &margin.layout;
    let page = plain
        .outlines
        .last()
        .expect("the heading's outline entry")
        .page_index;
    let [PositionedElement::Group(group)] = margin.pages[page].elements.as_slice() else {
        panic!("one scaled group");
    };
    let (scale, offset) = (group.transform.d, group.transform.f);
    let moved = margin.outlines.last().unwrap().y_position;
    let expected = offset + plain.outlines.last().unwrap().y_position * scale;
    assert!((moved - expected).abs() < 1e-6, "{moved} != {expected}");

    // The reply follows its parent, before the comment anchored after it.
    let mut texts = String::new();
    let mut greyed = Vec::new();
    oxoffice_layout::walk(&margin.pages[page].elements, &mut |element, _| {
        if let PositionedElement::Text(run) = element {
            texts.push_str(&run.text);
        }
    });
    for child in &group.children {
        if let PositionedElement::Group(balloon) = child {
            greyed.push(balloon.opacity < 1.0);
        }
    }
    let order: Vec<usize> = ["First.", "Reply.", "Other."]
        .iter()
        .map(|text| {
            texts
                .find(text)
                .unwrap_or_else(|| panic!("{text} in {texts}"))
        })
        .collect();
    assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{texts}");
    assert!(
        texts.contains("Commented [1]: First.") && texts.contains("[1R2]: Reply."),
        "{texts}"
    );
    assert_eq!(
        greyed.iter().filter(|grey| **grey).count(),
        1,
        "only the resolved one greyed"
    );
}
