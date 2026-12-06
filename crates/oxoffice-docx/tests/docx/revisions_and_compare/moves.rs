//! Moved paragraphs, tables and named moves.

use super::*;

/// A new document holding these body owners in order: a paragraph for each
/// text, and a one-cell table for a text written `[cell text]`.
fn doc_with_owners(owners: &[&str]) -> Document {
    let mut doc = Document::new();
    for owner in owners {
        if let Some(cell) = owner.strip_prefix('[').and_then(|o| o.strip_suffix(']')) {
            doc.add_table(1, 1).cell(0, 0).unwrap().set_text(cell);
        } else {
            doc.add_paragraph(owner);
        }
    }
    doc
}

/// The body owners of `doc` in order, written as [`doc_with_owners`] and
/// [`body_with_owners`] take them, a centred paragraph's text after `>`.
pub(super) fn owners(doc: &Document) -> Vec<String> {
    doc.body_items()
        .map(|item| match item {
            BodyItemRef::Paragraph(paragraph)
                if paragraph.alignment() == Some(Alignment::Center) =>
            {
                format!(">{}", paragraph.text())
            }
            BodyItemRef::Paragraph(paragraph) => paragraph.text(),
            BodyItemRef::Table(table) => format!("[{}]", table.cell(0, 0).unwrap().text()),
            BodyItemRef::ContentControl(control) => format!("{{{}}}", control.text()),
            _ => panic!("the body holds only paragraphs, tables and block controls"),
        })
        .collect()
}

/// Whether the main part of `doc` holds a table row marked as moved away
/// and one marked as moved here. Row move markers are not listed among
/// the revisions.
fn table_moved(doc: &mut Document) -> bool {
    let xml = main_part_xml(doc);
    xml.contains("<w:trPr><w:moveFrom ") && xml.contains("<w:trPr><w:moveTo ")
}

/// The saved main part of `doc`.
pub(super) fn main_part_xml(doc: &mut Document) -> String {
    let bytes = doc.to_bytes().expect("document saves");
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a ZIP package");
    let mut xml = String::new();
    std::io::Read::read_to_string(
        &mut zip.by_name("word/document.xml").expect("main part"),
        &mut xml,
    )
    .expect("main part is UTF-8");
    xml
}

/// `owners` redlined into `edited` by an earlier comparison, saved and
/// reopened: its tracked changes are existing ones for the next comparison.
fn earlier_redline(owners: &[&str], edited: &[&str]) -> Document {
    redline(doc_with_owners(owners), &doc_with_owners(edited))
}

/// The text and alignment of each body paragraph, in order.
fn aligned_texts(doc: &Document) -> Vec<(String, Option<Alignment>)> {
    doc.paragraphs()
        .iter()
        .map(|paragraph| (paragraph.text(), paragraph.alignment()))
        .collect()
}

/// These paragraphs, the one at `centred` centred.
fn doc_with_centred(paragraphs: &[&str], centred: usize) -> Document {
    let mut doc = doc_with(paragraphs);
    doc.paragraph_mut(centred)
        .unwrap()
        .set_alignment(Alignment::Center);
    doc
}

#[test]
fn the_final_paragraph_deleted_and_the_one_before_moved_away_are_compared() {
    let original = [
        "Beta paragraph.",
        "Gamma paragraph.",
        "closing",
        "Alpha paragraph.",
    ];
    let edited = ["Alpha paragraph.", "Beta paragraph.", "Gamma paragraph."];
    let mut doc = redline(
        doc_with_centred(&original, 1),
        &doc_with_centred(&edited, 2),
    );
    assert_eq!(
        revision_texts(&doc, RevisionKind::MoveFrom),
        ["Alpha paragraph."]
    );
    assert_eq!(
        aligned_texts(&accepted(&mut doc)),
        aligned_texts(&doc_with_centred(&edited, 2))
    );
    assert_eq!(
        aligned_texts(&rejected(&mut doc)),
        aligned_texts(&doc_with_centred(&original, 1))
    );
}

#[test]
fn a_paragraph_moved_to_the_end_after_a_moved_table_is_compared() {
    let original = [
        "Alpha paragraph.",
        "[cell]",
        "Beta paragraph.",
        "Gamma paragraph.",
    ];
    let edited = [
        "Beta paragraph.",
        "Gamma paragraph.",
        "added",
        "[cell]",
        "Alpha paragraph.",
    ];
    let mut doc = redline(doc_with_owners(&original), &doc_with_owners(&edited));
    assert!(table_moved(&mut doc), "the table is moved");
    assert_eq!(owners(&accepted(&mut doc)), edited);
    assert_eq!(owners(&rejected(&mut doc)), original);
}

/// The distinct revision ids of `doc`, in order.
/// The number of named moves in the main part of `doc`: the ranges of
/// each side, which must agree. As in Word, a range holds no text but its
/// move's wrappers.
fn named_moves(doc: &mut Document) -> usize {
    let xml = main_part_xml(doc);
    let mut count = [0; 2];
    for (side, kind) in ["moveFrom", "moveTo"].into_iter().enumerate() {
        let (start, open, close) = (
            format!("<w:{kind}RangeStart "),
            format!("<w:{kind} "),
            format!("</w:{kind}>"),
        );
        for (at, _) in xml.match_indices(&start) {
            let id = xml[at..].split('"').nth(1).expect("a range id");
            let end = format!(r#"<w:{kind}RangeEnd w:id="{id}"/>"#);
            let mut held = &xml[at..at + xml[at..].find(&end).expect("each range ends")];
            // The range with the move's wrappers taken out.
            let mut outside = String::new();
            while let Some(wrapper) = held.find(&open) {
                let tag = wrapper + held[wrapper..].find('>').expect("a tag ends");
                let after = if held[..tag].ends_with('/') {
                    tag + 1
                } else {
                    wrapper + held[wrapper..].find(&close).expect("a wrapper ends") + close.len()
                };
                outside.push_str(&held[..wrapper]);
                held = &held[after..];
            }
            outside.push_str(held);
            assert!(
                !["<w:t>", "<w:t ", "<w:delText"]
                    .iter()
                    .any(|text| outside.contains(text)),
                "range {id} holds text outside its move: {outside}"
            );
            count[side] += 1;
        }
    }
    assert_eq!(count[0], count[1], "each move has a range on each side");
    count[0]
}

/// The body owners after resolving revision `id` alone, accepting it or
/// rejecting it, as the text shows them: the other revisions stay tracked.
fn resolved_alone(doc: &mut Document, id: i32, accept: bool) -> Vec<String> {
    let mut copy = reopen(doc);
    let resolved = if accept {
        copy.accept_revision_id(id)
    } else {
        copy.reject_revision_id(id)
    };
    assert!(resolved.unwrap() > 0, "revision {id} resolves");
    let copy = reopen(&mut copy);
    assert!(
        copy.revisions().iter().all(|revision| revision.id() != id),
        "revision {id} is resolved whole"
    );
    owners(&copy)
}

#[test]
fn a_block_moved_to_the_end_after_an_added_paragraph_resolves_alone_to_either_version() {
    let original = [
        "Alpha paragraph.",
        "Beta paragraph.",
        "Gamma paragraph.",
        "Delta paragraph.",
    ];
    let edited = [
        "Gamma paragraph.",
        "Delta paragraph.",
        "Added paragraph.",
        "Alpha paragraph.",
        "Beta paragraph.",
    ];
    let mut doc = redline(doc_with(&original), &doc_with(&edited));
    assert_eq!(
        named_moves(&mut doc),
        1,
        "the two paragraphs move as one block"
    );
    let id = doc
        .revisions()
        .iter()
        .find(|revision| revision.kind() == RevisionKind::MoveTo)
        .expect("a move")
        .id();
    assert_eq!(resolved_alone(&mut doc, id, true), edited);
    // The added paragraph stays, still tracked.
    assert_eq!(
        resolved_alone(&mut doc, id, false),
        [
            "Alpha paragraph.",
            "Beta paragraph.",
            "Gamma paragraph.",
            "Delta paragraph.",
            "Added paragraph."
        ]
    );
    assert_eq!(owners(&accepted(&mut doc)), edited);
    assert_eq!(owners(&rejected(&mut doc)), original);
}

#[test]
fn paragraphs_moved_together_from_the_end_move_as_one_change() {
    let original = [
        "Gamma paragraph.",
        "Delta paragraph.",
        "Alpha paragraph.",
        "Beta paragraph.",
    ];
    let edited = [
        "Alpha paragraph.",
        "Beta paragraph.",
        "Gamma paragraph.",
        "Delta paragraph.",
    ];
    let mut doc = redline(doc_with(&original), &doc_with(&edited));
    assert_eq!(named_moves(&mut doc), 1, "{:?}", kinds(&doc));
    let id = ids(&doc)[0];
    assert_eq!(resolved_alone(&mut doc, id, true), edited);
    assert_eq!(resolved_alone(&mut doc, id, false), original);
}

#[test]
fn paragraphs_moved_to_the_end_from_separate_places_keep_their_own_moves() {
    let original = [
        "Alpha paragraph.",
        "Xray paragraph.",
        "Beta paragraph.",
        "Yankee paragraph.",
    ];
    let edited = [
        "Xray paragraph.",
        "Yankee paragraph.",
        "Alpha paragraph.",
        "Beta paragraph.",
    ];
    let mut doc = redline(doc_with(&original), &doc_with(&edited));
    let moved = doc
        .revisions()
        .iter()
        .filter(|revision| revision.kind() == RevisionKind::MoveTo)
        .map(|revision| revision.id())
        .collect::<Vec<_>>();
    assert_eq!(moved.len(), 2, "{:?}", kinds(&doc));
    assert_ne!(moved[0], moved[1], "each paragraph keeps its own move");
    assert_eq!(owners(&accepted(&mut doc)), edited);
    assert_eq!(owners(&rejected(&mut doc)), original);
}

#[test]
fn a_paragraph_deleted_before_a_final_table_deleted_by_an_earlier_redline_is_compared() {
    let mut redlined = earlier_redline(&["intro", "[cell]"], &["intro"]);
    let mut original = reopen(&mut redlined);
    original.insert_paragraph(1, "removed");
    // The cell's text is a tracked deletion.
    assert_eq!(owners(&original), ["intro", "removed", "[]"]);
    let mut doc = redline(original, &reopen(&mut redlined));
    assert_eq!(owners(&accepted(&mut doc)), ["intro"]);
    assert_eq!(owners(&rejected(&mut doc)), ["intro", "removed", "[cell]"]);
}

/// A move as Word writes it (W7): its two sides linked by the `w:name` of
/// their range starts. Any one of its ids resolves it whole, and resolving
/// it removes its range marks, as Accept All and Reject All do (F2).
#[test]
fn a_named_move_resolves_whole_and_its_range_marks_go() {
    let by = |kind: &str, id: i32, content: &str| {
        format!(
            r#"<w:{kind} w:id="{id}" w:author="Ada" w:date="2026-11-27T18:50:00Z">{content}</w:{kind}>"#
        )
    };
    let mark = |kind: &str, id: i32| {
        format!(
            r#"<w:pPr><w:rPr><w:{kind} w:id="{id}" w:author="Ada" w:date="2026-11-27T18:50:00Z"/></w:rPr></w:pPr>"#
        )
    };
    let range = |kind: &str, id: i32| {
        format!(
            r#"<w:{kind}RangeStart w:id="{id}" w:author="Ada" w:date="2026-11-27T18:50:00Z" w:name="move1"/>"#
        )
    };
    let text = |value: &str| format!("<w:r><w:t>{value}</w:t></w:r>");
    let body = [
        format!(
            "<w:p>{}{}{}</w:p>",
            mark("moveFrom", 0),
            range("moveFrom", 1),
            by("moveFrom", 2, &text("P1."))
        ),
        format!(
            "<w:p>{}{}</w:p>",
            mark("moveFrom", 3),
            by("moveFrom", 4, &text("P2."))
        ),
        r#"<w:moveFromRangeEnd w:id="1"/>"#.to_owned(),
        format!("<w:p>{}</w:p>", text("P3.")),
        format!(
            "<w:p>{}{}{}</w:p>",
            mark("moveTo", 5),
            range("moveTo", 6),
            by("moveTo", 7, &text("P1."))
        ),
        format!(
            "<w:p>{}{}</w:p>",
            mark("moveTo", 8),
            by("moveTo", 9, &text("P2."))
        ),
        r#"<w:moveToRangeEnd w:id="6"/>"#.to_owned(),
        format!("<w:p>{}</w:p>", text("P4.")),
    ]
    .concat();
    let moved = ["P3.", "P1.", "P2.", "P4."];
    let kept = ["P1.", "P2.", "P3.", "P4."];
    for (shape, resolve, expected) in [
        (
            "accept all",
            (|doc: &mut Document| doc.accept_all().map(|_| ()))
                as fn(&mut Document) -> oxoffice_docx::Result<()>,
            moved,
        ),
        ("reject all", |doc| doc.reject_all().map(|_| ()), kept),
        (
            "accept a moveFrom id",
            |doc| doc.accept_revision_id(2).map(|_| ()),
            moved,
        ),
        (
            "reject a moveTo mark id",
            |doc| doc.reject_revision_id(8).map(|_| ()),
            kept,
        ),
        (
            "accept a range mark id",
            |doc| doc.accept_revision_id(6).map(|_| ()),
            moved,
        ),
    ] {
        let mut doc = doc_with_body(&body);
        resolve(&mut doc).unwrap();
        let doc = reopen(&mut doc);
        let xml = doc.part_xml("/word/document.xml").unwrap();
        assert!(
            !xml.contains("Range") && !xml.contains("w:move"),
            "{shape}: {xml}"
        );
        let texts = doc
            .paragraphs()
            .into_iter()
            .map(|p| p.text())
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>();
        assert_eq!(texts, expected, "{shape}");
    }
}

/// Two moves side by side resolve apart: a move's parts are the wrappers
/// inside its own named range, and a change is selected by its element, so
/// an id or an author of one move, or an unrelated change that shares an
/// id number with a part or a range mark, leaves the other move whole.
#[test]
fn a_move_resolves_apart_from_the_moves_and_changes_beside_it() {
    let change = |kind: &str, id: i32, author: &str, content: &str| {
        format!(
            r#"<w:{kind} w:id="{id}" w:author="{author}" w:date="2026-11-27T18:50:00Z">{content}</w:{kind}>"#
        )
    };
    // Ada moves "Xa" (ids 10 to 13) and Bob "Yb" (20 to 23), inline in one
    // paragraph, Ada's range first.
    let inline_move = |side: &str, range: i32, id: i32, author: &str, text: &str| {
        format!(
            r#"<w:{side}RangeStart w:id="{range}" w:author="{author}" w:date="2026-11-27T18:50:00Z" w:name="m{author}"/>{}<w:{side}RangeEnd w:id="{range}"/>"#,
            change(side, id, author, &format!("<w:r><w:t>{text}</w:t></w:r>"))
        )
    };
    let moves = [
        inline_move("moveFrom", 10, 11, "Ada", "Xa"),
        "<w:r><w:t>Keep</w:t></w:r>".to_owned(),
        inline_move("moveFrom", 20, 21, "Bob", "Yb"),
        inline_move("moveTo", 12, 13, "Ada", "Xa"),
        inline_move("moveTo", 22, 23, "Bob", "Yb"),
    ]
    .concat();
    let other = |id: i32| {
        format!(
            "<w:p>{}</w:p>",
            change("ins", id, "Cy", "<w:r><w:t>Cy</w:t></w:r>")
        )
    };
    let ada = [
        r#"w:id="10""#,
        r#"w:id="11""#,
        r#"w:id="12""#,
        r#"w:id="13""#,
    ];
    let bob = [
        r#"w:id="20""#,
        r#"w:id="21""#,
        r#"w:id="22""#,
        r#"w:id="23""#,
    ];
    let mut failed = Vec::new();
    for (row, body, resolve, gone, kept) in [
        (
            "Bob's moveFrom id",
            format!("<w:p>{moves}</w:p>"),
            (|doc: &mut Document| doc.accept_revision_id(21).map(|_| ()))
                as fn(&mut Document) -> oxoffice_docx::Result<()>,
            &bob[..],
            &ada[..],
        ),
        (
            "Bob as author",
            format!("<w:p>{moves}</w:p>"),
            |doc| doc.reject_revisions_by_author("Bob").map(|_| ()),
            &bob[..],
            &ada[..],
        ),
        (
            "Bob's move, beside a change sharing a part's id",
            format!("<w:p>{moves}</w:p>{}", other(23)),
            |doc| doc.accept_revision_id(21).map(|_| ()),
            &[r#"w:id="20""#, r#"w:id="21""#, r#"w:id="22""#][..],
            &[r#"w:author="Cy""#, r#"w:id="11""#][..],
        ),
        (
            "a change sharing a range mark's id",
            format!("<w:p>{moves}</w:p>{}", other(22)),
            |doc| doc.accept_revision_id(22).map(|_| ()),
            &[r#"w:author="Cy""#][..],
            &[&bob[..], &ada[..]].concat()[..],
        ),
        (
            "an insertion holding Ada's move",
            format!("<w:p>{}</w:p>", change("ins", 30, "Cy", &moves)),
            |doc| doc.accept_revision_id(30).map(|_| ()),
            &[r#"w:author="Cy""#][..],
            &[&bob[..], &ada[..]].concat()[..],
        ),
    ] {
        let mut doc = doc_with_body(&body);
        resolve(&mut doc).unwrap_or_else(|e| panic!("{row}: {e}"));
        let doc = reopen(&mut doc);
        let xml = doc.part_xml("/word/document.xml").unwrap();
        if gone.iter().any(|id| xml.contains(id)) || !kept.iter().all(|id| xml.contains(id)) {
            failed.push(format!("{row}: {xml}"));
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// A paragraph compare finds moved is written as Word writes a move (W6,
/// W7): each side covered by a range named alike, every element with an id
/// of its own, and one id resolves it whole (F3).
#[test]
fn a_compared_move_is_written_as_word_writes_one() {
    let body = |texts: &[&str]| {
        let mut doc = doc_with_body(
            &texts
                .iter()
                .map(|text| format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>"))
                .collect::<String>(),
        );
        reopen(&mut doc)
    };
    let texts = |doc: &mut Document| {
        reopen(doc)
            .paragraphs()
            .into_iter()
            .map(|p| p.text())
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
    };
    let mut redlined = body(&["Alpha.", "Beta.", "Gamma.", "Delta."]);
    let edited = body(&["Alpha.", "Gamma.", "Beta.", "Delta."]);
    redlined.compare(&edited, AUTHOR, DATE).unwrap();
    let mut redlined = reopen(&mut redlined);
    let xml = redlined.part_xml("/word/document.xml").unwrap();
    for part in [
        "moveFromRangeStart",
        "moveFromRangeEnd",
        "moveToRangeStart",
        "moveToRangeEnd",
    ] {
        assert_eq!(xml.matches(part).count(), 1, "{part}: {xml}");
    }
    let mut ids = xml
        .match_indices(r#" w:id=""#)
        .filter(|(at, _)| !xml[..*at].ends_with("RangeEnd"))
        .map(|(at, _)| xml[at + 7..].split('"').next().unwrap().to_owned())
        .collect::<Vec<_>>();
    let count = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), count, "{xml}");
    let moved = ["Alpha.", "Gamma.", "Beta.", "Delta."];
    assert_eq!(texts(&mut accepted(&mut redlined)), moved);
    assert_eq!(
        texts(&mut rejected(&mut redlined)),
        ["Alpha.", "Beta.", "Gamma.", "Delta."]
    );
    let first = xml[xml.find("<w:moveFrom ").unwrap()..]
        .split('"')
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let mut by_id = reopen(&mut redlined);
    by_id.accept_revision_id(first).unwrap();
    assert_eq!(texts(&mut by_id), moved);
    assert!(
        !reopen(&mut by_id)
            .part_xml("/word/document.xml")
            .unwrap()
            .contains("w:move")
    );
}

/// A body holding these owners, as [`doc_with_owners`] takes them, a block
/// content control holding one paragraph for a text written `{text}`, and a
/// centred paragraph for one written `>text`.
fn body_with_owners(owners: &[&str]) -> Document {
    let xml = owners
        .iter()
        .map(|owner| {
            if let Some(text) = owner.strip_prefix('[').and_then(|o| o.strip_suffix(']')) {
                one_cell_table(&format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>"))
            } else if let Some(text) = owner.strip_prefix('{').and_then(|o| o.strip_suffix('}')) {
                format!(
                    "<w:sdt><w:sdtPr/><w:sdtContent><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:sdtContent></w:sdt>"
                )
            } else if let Some(text) = owner.strip_prefix('>') {
                format!(r#"<w:p><w:pPr><w:jc w:val="center"/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#)
            } else {
                format!("<w:p><w:r><w:t>{owner}</w:t></w:r></w:p>")
            }
        })
        .collect::<String>();
    let mut doc = doc_with_body(&xml);
    reopen(&mut doc)
}

/// Resolving one move alone, by an id of its own, gives the document with
/// only that move done or undone, for every shape a run of owners one side
/// alone holds can end the body with: moved together or from separate
/// places, beside added paragraphs, with a table or block control added
/// between them, after a table or control both versions keep. Each move,
/// named by the text of a paragraph it moves, is accepted alone and then the
/// rest rejected (`done`: the original with that move done), and rejected
/// alone and then the rest accepted (`undone`: the edited version with that
/// move undone); the other orders give the two versions back.
#[test]
fn a_move_at_the_end_of_the_body_resolves_alone_to_the_document_with_only_that_move() {
    /// A move, named by the text of a paragraph it moves, with the
    /// documents for it done and undone.
    type Move<'a> = (&'a str, &'a [&'a str], &'a [&'a str]);
    /// A shape: its name, the two versions and their moves.
    type Shape<'a> = (&'a str, &'a [&'a str], &'a [&'a str], &'a [Move<'a>]);
    let rows: &[Shape] = &[
        (
            "a block moved to the end",
            &["A", "B", "C", "D"],
            &["C", "D", "A", "B"],
            &[("A", &["C", "D", "A", "B"], &["A", "B", "C", "D"])],
        ),
        (
            "paragraphs moved to the end from separate places",
            &["A", "X", "B", "Y", "C", "Z"],
            &["X", "Y", "Z", "A", "B", "C"],
            &[
                (
                    "A",
                    &["X", "B", "Y", "C", "Z", "A"],
                    &["A", "X", "Y", "Z", "B", "C"],
                ),
                (
                    "B",
                    &["A", "X", "Y", "C", "Z", "B"],
                    &["X", "B", "Y", "Z", "A", "C"],
                ),
                (
                    "C",
                    &["A", "X", "B", "Y", "Z", "C"],
                    &["X", "Y", "C", "Z", "A", "B"],
                ),
            ],
        ),
        (
            "paragraphs moved away from the end to separate places",
            &["P", "Q", "R", "S", "A", "B"],
            &["B", "P", "Q", "A", "R", "S"],
            &[
                (
                    "A",
                    &["P", "Q", "A", "R", "S", "B"],
                    &["B", "P", "Q", "R", "S", "A"],
                ),
                (
                    "B",
                    &["B", "P", "Q", "R", "S", "A"],
                    &["P", "Q", "A", "R", "S", "B"],
                ),
            ],
        ),
        (
            "a paragraph moved between added ones",
            &["A", "B", "C"],
            &["B", "C", "N", "A", "M"],
            &[("A", &["B", "C", "A"], &["A", "B", "C", "N", "M"])],
        ),
        (
            "a table added between moved paragraphs, after a centred one",
            &["A", "X", "B", ">Y"],
            &["X", ">Y", "A", "[T]", "B"],
            &[
                ("A", &["X", "B", ">Y", "A"], &["A", "X", ">Y", "[T]", "B"]),
                ("B", &["A", "X", ">Y", "B"], &["X", "B", ">Y", "A", "[T]"]),
            ],
        ),
        (
            "a block control added between moved paragraphs, after a centred one",
            &["A", "X", "B", ">Y"],
            &["X", ">Y", "A", "{K}", "B"],
            &[
                ("A", &["X", "B", ">Y", "A"], &["A", "X", ">Y", "{K}", "B"]),
                ("B", &["A", "X", ">Y", "B"], &["X", "B", ">Y", "A", "{K}"]),
            ],
        ),
        (
            "a block control added at the end after a moved paragraph",
            &["A", "X"],
            &["X", "A", "{K}"],
            &[("A", &["X", "A"], &["A", "X", "{K}"])],
        ),
        (
            "a paragraph and a block control taken from the start to the end",
            &["A", "{K}", "X", "Y"],
            &["X", "Y", "A", "{K}"],
            &[
                ("A", &["{K}", "X", "Y", "A"], &["A", "X", "Y", "{K}"]),
                ("K", &["A", "X", "Y", "{K}"], &["{K}", "X", "Y", "A"]),
            ],
        ),
        (
            "paragraphs moved to the end after a kept block control",
            &["A", "X", "B", "{K}"],
            &["X", "{K}", "A", "B"],
            &[
                ("A", &["X", "B", "{K}", "A"], &["A", "X", "{K}", "B"]),
                ("B", &["A", "X", "{K}", "B"], &["X", "B", "{K}", "A"]),
            ],
        ),
        // After a table, the first paragraph's own mark carries its move and
        // the next one's change: a second move is written as a deletion and
        // an insertion.
        (
            "paragraphs moved to the end after a table that ended the body",
            &["A", "X", "B", "[T]"],
            &["X", "[T]", "A", "B"],
            &[("A", &["X", "B", "[T]", "A"], &["A", "X", "[T]", "B"])],
        ),
        (
            "a moved paragraph and an added one after an added table",
            &["A", "X", "Y"],
            &["X", "Y", "[T]", "A", "N"],
            &[("A", &["X", "Y", "A"], &["A", "X", "Y", "[T]", "N"])],
        ),
        (
            "an added paragraph and a moved one after an added table",
            &["A", "X", "Y"],
            &["X", "Y", "[T]", "N", "A"],
            &[("A", &["X", "Y", "A"], &["A", "X", "Y", "[T]", "N"])],
        ),
        (
            "paragraphs moved to the end after an added table",
            &["A", "X", "B", "Y"],
            &["X", "Y", "[T]", "A", "B"],
            &[("A", &["X", "B", "Y", "A"], &["A", "X", "Y", "[T]", "B"])],
        ),
    ];
    let mut failed = Vec::new();
    for (shape, original, edited, moves) in rows {
        let mut redlined = body_with_owners(original);
        redlined
            .compare(&body_with_owners(edited), AUTHOR, DATE)
            .unwrap_or_else(|e| panic!("{shape}: {e}"));
        let mut redlined = reopen(&mut redlined);
        // Each move is named, with a range on each side, as Word writes one.
        let named = named_moves(&mut redlined);
        if named != moves.len() {
            failed.push(format!("{shape}: {named} named moves"));
        }
        for (text, done, undone) in *moves {
            let id = redlined
                .story_revisions()
                .unwrap()
                .into_iter()
                .find(|revision| {
                    revision.kind() == RevisionKind::MoveTo && revision.text() == *text
                })
                .unwrap_or_else(|| panic!("{shape}: {text} is moved"))
                .id();
            for (accept, rest_accepted, expected) in [
                (true, false, *done),
                (true, true, *edited),
                (false, true, *undone),
                (false, false, *original),
            ] {
                let mut copy = reopen(&mut redlined);
                let alone = if accept {
                    copy.accept_revision_id(id)
                } else {
                    copy.reject_revision_id(id)
                };
                let mut copy = reopen(&mut copy);
                let rest = if rest_accepted {
                    copy.accept_all()
                } else {
                    copy.reject_all()
                };
                let got = alone
                    .and(rest)
                    .map(|_| owners(&reopen(&mut copy)))
                    .map_err(|e| e.to_string());
                if got != Ok(expected.iter().map(|text| text.to_string()).collect()) {
                    failed.push(format!(
                        "{shape}: {} {text} alone, {} the rest: {got:?}, expected {expected:?}",
                        if accept { "accept" } else { "reject" },
                        if rest_accepted { "accept" } else { "reject" },
                    ));
                }
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Two paragraphs moved one after the other to the end of the body, as Word
/// for Mac 16 wrote them (the trailing-moves oracle; its smart paste joined
/// "Alpha" to "Yankee" with an inserted space and left an empty last
/// paragraph). Each move's destination accepted or rejected alone, then
/// every other change, gives what Word gave.
#[test]
fn two_moves_word_wrote_to_the_end_resolve_alone_as_word_resolves_them() {
    const A: &str = r#"w:author="Oracle" w:date="2026-12-06T09:00:00Z""#;
    let body = [
        format!(
            r#"<w:p><w:pPr><w:rPr><w:moveFrom w:id="0" {A}/></w:rPr></w:pPr><w:moveFromRangeStart w:id="1" {A} w:name="move247448087"/><w:moveFrom w:id="2" {A}><w:r><w:t>Alpha</w:t></w:r></w:moveFrom></w:p><w:moveFromRangeEnd w:id="1"/>"#
        ),
        "<w:p><w:r><w:t>Xray</w:t></w:r></w:p>".to_owned(),
        format!(
            r#"<w:p><w:pPr><w:rPr><w:moveFrom w:id="3" {A}/></w:rPr></w:pPr><w:moveFromRangeStart w:id="4" {A} w:name="move247448089"/><w:moveFrom w:id="5" {A}><w:r><w:t>Bravo</w:t></w:r></w:moveFrom></w:p><w:moveFromRangeEnd w:id="4"/>"#
        ),
        format!(
            r#"<w:p><w:pPr><w:rPr><w:moveTo w:id="6" {A}/></w:rPr></w:pPr><w:r><w:t>Yankee</w:t></w:r><w:ins w:id="7" {A}><w:r><w:t xml:space="preserve"> </w:t></w:r></w:ins><w:moveToRangeStart w:id="8" {A} w:name="move247448087"/><w:moveTo w:id="9" {A}><w:r><w:t>Alpha</w:t></w:r></w:moveTo></w:p>"#
        ),
        format!(
            r#"<w:p><w:pPr><w:rPr><w:moveTo w:id="10" {A}/></w:rPr></w:pPr><w:moveToRangeStart w:id="11" {A} w:name="move247448089"/><w:moveToRangeEnd w:id="8"/><w:moveTo w:id="12" {A}><w:r><w:t>Bravo</w:t></w:r></w:moveTo></w:p><w:moveToRangeEnd w:id="11"/><w:p/>"#
        ),
    ]
    .concat();
    // The destination of Alpha's move is 9, of Bravo's 12.
    let rows: [(i32, bool, bool, [&str; 4]); 8] = [
        (9, true, false, ["Xray", "Bravo", "YankeeAlpha", ""]),
        (9, true, true, ["Xray", "Yankee Alpha", "Bravo", ""]),
        (9, false, true, ["Alpha", "Xray", "Yankee Bravo", ""]),
        (9, false, false, ["Alpha", "Xray", "Bravo", "Yankee"]),
        (12, true, false, ["Alpha", "Xray", "YankeeBravo", ""]),
        (12, true, true, ["Xray", "Yankee Alpha", "Bravo", ""]),
        (12, false, true, ["Xray", "Bravo", "Yankee Alpha", ""]),
        (12, false, false, ["Alpha", "Xray", "Bravo", "Yankee"]),
    ];
    let mut failed = Vec::new();
    for (id, accept, rest_accepted, expected) in rows {
        let mut doc = doc_with_body(&body);
        let alone = if accept {
            doc.accept_revision_id(id)
        } else {
            doc.reject_revision_id(id)
        };
        let mut doc = reopen(&mut doc);
        let rest = if rest_accepted {
            doc.accept_all()
        } else {
            doc.reject_all()
        };
        let got = alone
            .and(rest)
            .map(|_| texts(&reopen(&mut doc)))
            .map_err(|e| e.to_string());
        if got != Ok(expected.map(String::from).to_vec()) {
            failed.push(format!(
                "id {id}, accept {accept}, rest accepted {rest_accepted}: {got:?}"
            ));
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
