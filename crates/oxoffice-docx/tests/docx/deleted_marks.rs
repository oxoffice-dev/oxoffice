//! Matches across a deleted paragraph mark: the accepted view joins the two
//! paragraphs, and counting and replacing read the joined text.

use oxoffice_docx::{Document, ReplaceOptions, RevisionDate, StoryKind, TrackedChanges};

use crate::support::{doc_with_body, texts};

/// A paragraph whose mark is deleted, holding `content`.
fn joining(content: &str) -> String {
    format!(
        r#"<w:p><w:pPr><w:rPr><w:del w:id="9" w:author="Ann" w:date="2026-01-01T00:00:00Z"/></w:rPr></w:pPr>{content}</w:p>"#
    )
}

fn run(text: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

fn paragraph(content: &str) -> String {
    format!("<w:p>{content}</w:p>")
}

/// The accepted view of the document once saved and opened again.
fn reopened_text(doc: &mut Document) -> String {
    Document::from_bytes(&doc.to_bytes().unwrap())
        .expect("the edited document opens")
        .text()
}

#[test]
fn a_match_across_a_deleted_paragraph_mark_is_counted_and_replaced_by_every_route() {
    let pair = joining(&run("Hello wo")) + &paragraph(&run("rld again"));
    let three = joining(&run("Hello wo")) + &joining(&run("r")) + &paragraph(&run("ld again"));
    let link = joining(&run("Hello wo"))
        + &paragraph(&format!(
            r#"<w:hyperlink w:anchor="x">{}</w:hyperlink>{}"#,
            run("rld"),
            run(" again")
        ));
    let inserted = joining(&format!(
        r#"{}<w:ins w:id="5" w:author="Ann" w:date="2026-01-01T00:00:00Z">{}</w:ins>"#,
        run("Hello "),
        run("wo")
    )) + &paragraph(&run("rld again"));
    let control = format!(
        "<w:sdt><w:sdtContent>{}</w:sdtContent></w:sdt>",
        joining(&run("Hello wo")) + &paragraph(&run("rld again"))
    );
    let tracked = || TrackedChanges::new("Rev", RevisionDate::At("2026-12-07T10:00:00Z")).unwrap();
    type Edit = fn(&mut Document) -> oxoffice_docx::Result<usize>;
    // Name, body, edit, count it gives or refusal it names, accepted view after.
    type Row<'a> = (&'a str, &'a str, Edit, Result<usize, &'a str>, &'a str);
    let rows: Vec<Row> = vec![
        (
            "count",
            &pair,
            |doc| Ok(doc.count_text("world")?[0].1),
            Ok(1),
            "Hello world again\n",
        ),
        (
            "replace",
            &pair,
            |doc| doc.try_replace_text("world", "earth"),
            Ok(1),
            "Hello earth again\n",
        ),
        (
            "replace across two deleted marks",
            &three,
            |doc| doc.try_replace_text("world", "earth"),
            Ok(1),
            "Hello earth again\n",
        ),
        (
            "replace in a block content control",
            &control,
            |doc| doc.try_replace_text("world", "earth"),
            Ok(1),
            "Hello earth again\n",
        ),
        (
            "regex",
            &pair,
            |doc| doc.replace_regex("w(or)ld", "W${1}LD"),
            Ok(1),
            "Hello WorLD again\n",
        ),
        (
            "a match inside one paragraph",
            &pair,
            |doc| doc.try_replace_text("again", "twice"),
            Ok(1),
            "Hello world twice\n",
        ),
        (
            "a link past the mark",
            &link,
            |doc| doc.try_replace_text("world", "earth"),
            Err("deleted paragraph mark"),
            "Hello world again\n",
        ),
        (
            "an insertion before the mark",
            &inserted,
            |doc| doc.try_replace_text("world", "earth"),
            Err("deleted paragraph mark"),
            "Hello world again\n",
        ),
        (
            "scoped",
            &pair,
            |doc| {
                let location = doc.story_paragraphs()?[0].location.clone();
                Ok(doc
                    .try_replace_text_at(&location, "world", "earth", None)?
                    .unwrap())
            },
            Err("deleted paragraph mark"),
            "Hello world again\n",
        ),
    ];
    for (name, body, edit, expected, after) in rows {
        let mut doc = doc_with_body(body);
        assert_eq!(doc.text(), "Hello world again\n", "{name}");
        match (edit(&mut doc), expected) {
            (Ok(found), Ok(expected)) => assert_eq!(found, expected, "{name}"),
            (Err(error), Err(refusal)) => {
                assert!(error.to_string().contains(refusal), "{name}: {error}")
            }
            (got, expected) => panic!("{name}: {got:?}, expected {expected:?}"),
        }
        assert_eq!(doc.text(), after, "{name}");
        assert_eq!(reopened_text(&mut doc), after, "{name}");
    }

    // Tracked: the tail of the first paragraph and the head of the second
    // deleted, the value inserted in the first; rejecting gives the text back.
    let mut doc = doc_with_body(&pair);
    let changes = tracked();
    assert_eq!(
        doc.track_changes(&changes)
            .try_replace_text("world", "earth")
            .unwrap(),
        1
    );
    assert_eq!(doc.text(), "Hello earth again\n");
    assert_eq!(reopened_text(&mut doc), "Hello earth again\n");
    assert_eq!(doc.count_text("earth").unwrap(), [(StoryKind::Body, 1)]);
    let mut rejected = Document::from_bytes(&doc.to_bytes().unwrap()).unwrap();
    rejected.reject_all().unwrap();
    assert_eq!(rejected.text(), "Hello wo\nrld again\n");
}

#[test]
fn a_crossing_match_starting_in_a_field_result_is_left_and_nothing_moves() {
    // A field left open at the end of the first paragraph: "wo" is its result.
    let body = joining(&format!(
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> QUOTE x </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{}"#,
        run("Hello wo")
    )) + r#"<w:p><w:r><w:t>rld</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;
    let allowed = ReplaceOptions {
        allow_unreached: true,
    };
    let changes = TrackedChanges::new("Rev", RevisionDate::At("2026-12-07T10:00:00Z")).unwrap();
    for tracked in [false, true] {
        let mut doc = doc_with_body(&body);
        let before = texts(&doc);
        if tracked {
            doc.start_tracked_changes(&changes).unwrap();
        }
        let report = doc
            .try_replace_all_checked(&[("world", "earth", None)], allowed)
            .unwrap()
            .unwrap();
        assert_eq!(report.counts, [0], "tracked {tracked}");
        assert_eq!(report.left.len(), 1, "tracked {tracked}");
        assert_eq!(texts(&doc), before, "tracked {tracked}");
        // No stray insertion or deletion: only the deleted mark remains.
        assert_eq!(doc.revisions().len(), 1, "tracked {tracked}");
    }
}

#[test]
fn matches_at_the_edge_of_a_deleted_mark_and_a_partial_move_that_is_undone() {
    let empty = joining(&run("Hello wo")) + &joining("") + &paragraph(&run("rld again"));
    // The middle paragraph holds an insertion past the first mark, so the move
    // that starts with the last paragraph fails half-way.
    let partial = joining(&run("Hello wo"))
        + &joining(&format!(
            r#"{}<w:ins w:id="5" w:author="Ann" w:date="2026-01-01T00:00:00Z">{}</w:ins>"#,
            run("r"),
            run("l")
        ))
        + &paragraph(&run("d again"));
    let pair = joining(&run("Hello wo")) + &paragraph(&run("rld again"));
    // Name, body, text to find, count, paragraph texts after a replacement
    // by "X" that leaves the paragraphs as they are when it is refused.
    let rows: [(&str, &String, &str, usize, &[&str]); 5] = [
        (
            "ends at the mark",
            &pair,
            "Hello wo",
            1,
            &["X", "rld again"],
        ),
        (
            "starts at the next head",
            &pair,
            "rld",
            1,
            &["Hello wo", "X again"],
        ),
        (
            "a whole paragraph at the next head",
            &pair,
            "rld again",
            1,
            &["Hello wo", "X"],
        ),
        (
            "an empty paragraph between",
            &empty,
            "world",
            1,
            &["Hello X", "", " again"],
        ),
        (
            "a partial move is undone",
            &partial,
            "world",
            0,
            &["Hello wo", "rl", "d again"],
        ),
    ];
    for (name, body, find, count, after) in rows {
        let mut doc = doc_with_body(body);
        let before = texts(&doc);
        assert_eq!(doc.count_text(find).unwrap()[0].1, count.max(1), "{name}");
        // Left as it is, not refused, so that nothing rolls the document back.
        let allowed = ReplaceOptions {
            allow_unreached: true,
        };
        let report = doc
            .try_replace_all_checked(&[(find, "X", None)], allowed)
            .unwrap()
            .unwrap();
        assert_eq!(report.counts, [count], "{name}");
        assert_eq!(report.left.len(), usize::from(count == 0), "{name}");
        if count == 0 {
            assert_eq!(texts(&doc), before, "{name}");
        } else {
            assert_eq!(texts(&doc), after, "{name}");
        }
    }
}

#[test]
fn a_scoped_replacement_of_a_match_ending_at_a_deleted_mark_is_not_refused() {
    let body = joining(&run("Hello wo")) + &paragraph(&run("rld again"));
    let mut doc = doc_with_body(&body);
    let location = doc.story_paragraphs().unwrap()[0].location.clone();
    let replaced = doc
        .try_replace_text_at(&location, "Hello wo", "X", None)
        .unwrap();
    assert_eq!(replaced.unwrap(), 1);
    assert_eq!(doc.text(), "Xrld again\n");
}
