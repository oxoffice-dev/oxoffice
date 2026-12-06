//! Moved paragraphs, tables and named moves.

use super::*;

/// A new document holding these body owners in order: a paragraph for each
/// text, a one-cell table for a text written `[cell text]`, and a block
/// content control holding one paragraph for a text written `<text>`.
fn doc_with_owners(owners: &[&str]) -> Document {
    if owners.iter().any(|owner| owner.starts_with('<')) {
        return doc_with_body(&owners_body(owners));
    }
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

/// The body XML of [`doc_with_owners`], every owner written plainly.
fn owners_body(owners: &[&str]) -> String {
    let paragraph = |text: &str| format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>");
    owners
        .iter()
        .map(|owner| {
            if let Some(cell) = owner.strip_prefix('[').and_then(|o| o.strip_suffix(']')) {
                format!(
                    r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcW w:w="4000" w:type="dxa"/></w:tcPr>{}</w:tc></w:tr></w:tbl>"#,
                    paragraph(cell)
                )
            } else if let Some(text) = owner.strip_prefix('<').and_then(|o| o.strip_suffix('>')) {
                format!(
                    r#"<w:sdt><w:sdtPr><w:alias w:val="c"/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>"#,
                    paragraph(text)
                )
            } else if owner.is_empty() {
                "<w:p/>".to_owned()
            } else {
                paragraph(owner)
            }
        })
        .collect()
}

/// The body owners of `doc` in order, written as [`doc_with_owners`] takes
/// them.
pub(super) fn owners(doc: &Document) -> Vec<String> {
    doc.body_items()
        .map(|item| match item {
            BodyItemRef::Paragraph(paragraph) => paragraph.text(),
            BodyItemRef::Table(table) => format!("[{}]", table.cell(0, 0).unwrap().text()),
            BodyItemRef::ContentControl(control) => format!("<{}>", control.text()),
            _ => panic!("the body holds only paragraphs, tables and controls"),
        })
        .collect()
}

/// The body XML `doc` compares into with `edited` (author Oracle, the
/// oracle's timestamp), as the oracle's files hold it: no UTC dates, no
/// namespace declared on an element.
fn compared_body(doc: &mut Document, edited: &Document) -> String {
    doc.compare(edited, "Oracle", "2026-12-06T09:00:00Z")
        .unwrap();
    let xml = main_part_xml(doc);
    let mut body = xml[xml.find("<w:body>").unwrap() + 8..xml.find("<w:sectPr").unwrap()]
        .replace(r#" w16du:dateUtc="2026-12-06T09:00:00Z""#, "");
    while let Some(start) = body.find(" xmlns:") {
        let value = start + body[start..].find("=\"").unwrap() + 2;
        let end = value + body[value..].find('"').unwrap() + 1;
        body.replace_range(start..end, "");
    }
    body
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
fn distinct_ids(doc: &Document) -> Vec<i32> {
    let mut seen = Vec::new();
    for id in ids(doc) {
        if !seen.contains(&id) {
            seen.push(id);
        }
    }
    seen
}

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
    let moved = doc
        .revisions()
        .iter()
        .filter(|revision| revision.kind() == RevisionKind::MoveTo)
        .map(|revision| revision.id())
        .collect::<Vec<_>>();
    assert_eq!(moved.len(), 2, "both paragraphs are moved");
    assert_eq!(moved[0], moved[1], "they move as one block");
    let id = moved[0];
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
    let moves = distinct_ids(&doc);
    assert_eq!(moves.len(), 1, "{:?}", kinds(&doc));
    assert_eq!(resolved_alone(&mut doc, moves[0], true), edited);
    assert_eq!(resolved_alone(&mut doc, moves[0], false), original);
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

/// The body owners of `doc` after resolving move `id` alone, accepting it or
/// rejecting it, then every other revision the same way as `rest_accepted`,
/// saved and reopened between the two.
fn alone_then_rest(
    doc: &mut Document,
    id: i32,
    accept: bool,
    rest_accepted: bool,
) -> Result<Vec<String>, String> {
    let mut copy = reopen(doc);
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
    alone
        .and(rest)
        .map(|_| owners(&reopen(&mut copy)))
        .map_err(|error| error.to_string())
}

/// A redline of two paragraphs moved to the end from separate places, Alpha
/// and Bravo, and what Word gives for it.
struct TrailingMoves<'a> {
    name: &'a str,
    body: String,
    /// The destination ids of Alpha's move and Bravo's.
    moves: [i32; 2],
    /// Word's body owners for each row of `TRAILING_MOVE_ROWS`.
    word: [&'a [&'a str]; 8],
}

/// The rows of the trailing-moves oracle, in order: Alpha's move (0) or
/// Bravo's (1) accepted or rejected alone, then the rest accepted or
/// rejected.
const TRAILING_MOVE_ROWS: [(usize, bool, bool); 8] = [
    (0, true, false),
    (0, true, true),
    (0, false, true),
    (0, false, false),
    (1, true, false),
    (1, true, true),
    (1, false, true),
    (1, false, false),
];

#[test]
fn two_moves_to_the_end_resolved_alone_then_the_rest_give_what_word_gives() {
    // tools/word-oracle/trailing-moves: Word for Mac resolving each file.
    const A: &str = r#"w:author="Oracle" w:date="2026-12-06T09:00:00Z""#;
    let redlines = [
        // The comparison of Alpha, Xray, Bravo, Yankee with Xray, Yankee,
        // Alpha, Bravo: Yankee's mark inserted, and Bravo's destination the
        // body's last paragraph, its mark held by the move's range. Word
        // joins Yankee with the move accepted when it rejects the rest.
        TrailingMoves {
            name: "compared",
            body: format!(
                r#"<w:p><w:pPr><w:rPr><w:moveFrom w:id="0" {A}/></w:rPr></w:pPr><w:moveFromRangeStart w:id="3" {A} w:name="move3"/><w:moveFrom w:id="5" {A}><w:r><w:t>Alpha</w:t></w:r></w:moveFrom></w:p><w:moveFromRangeEnd w:id="3"/><w:p><w:r><w:t>Xray</w:t></w:r></w:p><w:p><w:pPr><w:rPr><w:moveFrom w:id="1" {A}/></w:rPr></w:pPr><w:moveFromRangeStart w:id="8" {A} w:name="move8"/><w:moveFrom w:id="10" {A}><w:r><w:t>Bravo</w:t></w:r></w:moveFrom></w:p><w:moveFromRangeEnd w:id="8"/><w:p><w:pPr><w:rPr><w:ins w:id="2" {A}/></w:rPr></w:pPr><w:r><w:t>Yankee</w:t></w:r></w:p><w:p><w:pPr><w:rPr><w:moveTo w:id="6" {A}/></w:rPr></w:pPr><w:moveToRangeStart w:id="4" {A} w:name="move3"/><w:moveTo w:id="7" {A}><w:r><w:t>Alpha</w:t></w:r></w:moveTo></w:p><w:moveToRangeEnd w:id="4"/><w:p><w:moveToRangeStart w:id="9" {A} w:name="move8"/><w:moveTo w:id="11" {A}><w:r><w:t>Bravo</w:t></w:r></w:moveTo></w:p><w:moveToRangeEnd w:id="9"/>"#
            ),
            moves: [7, 11],
            word: [
                &["Xray", "Bravo", "YankeeAlpha"],
                &["Xray", "Yankee", "Alpha", "Bravo"],
                &["Alpha", "Xray", "Yankee", "Bravo"],
                &["Alpha", "Xray", "Bravo", "Yankee"],
                &["Alpha", "Xray", "YankeeBravo"],
                &["Xray", "Yankee", "Alpha", "Bravo"],
                &["Xray", "Bravo", "Yankee", "Alpha"],
                &["Alpha", "Xray", "Bravo", "Yankee"],
            ],
        },
        // The same with a table added after Yankee.
        TrailingMoves {
            name: "compared with a table",
            body: format!(
                r#"<w:p><w:pPr><w:rPr><w:moveFrom w:id="0" {A}/></w:rPr></w:pPr><w:moveFromRangeStart w:id="6" {A} w:name="move6"/><w:moveFrom w:id="8" {A}><w:r><w:t>Alpha</w:t></w:r></w:moveFrom></w:p><w:moveFromRangeEnd w:id="6"/><w:p><w:r><w:t>Xray</w:t></w:r></w:p><w:p><w:pPr><w:rPr><w:moveFrom w:id="1" {A}/></w:rPr></w:pPr><w:moveFromRangeStart w:id="11" {A} w:name="move11"/><w:moveFrom w:id="13" {A}><w:r><w:t>Bravo</w:t></w:r></w:moveFrom></w:p><w:moveFromRangeEnd w:id="11"/><w:p><w:pPr><w:rPr><w:ins w:id="5" {A}/></w:rPr></w:pPr><w:r><w:t>Yankee</w:t></w:r></w:p><w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:trPr><w:ins w:id="2" {A}/></w:trPr><w:tc><w:tcPr><w:tcW w:w="4000" w:type="dxa"/></w:tcPr><w:p><w:pPr><w:rPr><w:ins w:id="3" {A}/></w:rPr></w:pPr><w:ins w:id="4" {A}><w:r><w:t>Table</w:t></w:r></w:ins></w:p></w:tc></w:tr></w:tbl><w:p><w:pPr><w:rPr><w:moveTo w:id="9" {A}/></w:rPr></w:pPr><w:moveToRangeStart w:id="7" {A} w:name="move6"/><w:moveTo w:id="10" {A}><w:r><w:t>Alpha</w:t></w:r></w:moveTo></w:p><w:moveToRangeEnd w:id="7"/><w:p><w:moveToRangeStart w:id="12" {A} w:name="move11"/><w:moveTo w:id="14" {A}><w:r><w:t>Bravo</w:t></w:r></w:moveTo></w:p><w:moveToRangeEnd w:id="12"/>"#
            ),
            moves: [10, 14],
            word: [
                &["Xray", "Bravo", "YankeeAlpha"],
                &["Xray", "Yankee", "[Table]", "Alpha", "Bravo"],
                &["Alpha", "Xray", "Yankee", "[Table]", "Bravo"],
                &["Alpha", "Xray", "Bravo", "Yankee"],
                &["Alpha", "Xray", "YankeeBravo"],
                &["Xray", "Yankee", "[Table]", "Alpha", "Bravo"],
                &["Xray", "Bravo", "Yankee", "[Table]", "Alpha"],
                &["Alpha", "Xray", "Bravo", "Yankee"],
            ],
        },
        // Word's own redline of the first edit (Compare), which ends with
        // an empty paragraph.
        TrailingMoves {
            name: "Word's own",
            body: format!(
                r#"<w:p><w:pPr><w:rPr><w:moveFrom w:id="0" {A}/></w:rPr></w:pPr><w:moveFromRangeStart w:id="1" {A} w:name="move247448087"/><w:moveFrom w:id="2" {A}><w:r><w:t>Alpha</w:t></w:r></w:moveFrom></w:p><w:moveFromRangeEnd w:id="1"/><w:p><w:r><w:t>Xray</w:t></w:r></w:p><w:p><w:pPr><w:rPr><w:moveFrom w:id="3" {A}/></w:rPr></w:pPr><w:moveFromRangeStart w:id="4" {A} w:name="move247448089"/><w:moveFrom w:id="5" {A}><w:r><w:t>Bravo</w:t></w:r></w:moveFrom></w:p><w:moveFromRangeEnd w:id="4"/><w:p><w:pPr><w:rPr><w:moveTo w:id="6" {A}/></w:rPr></w:pPr><w:r><w:t>Yankee</w:t></w:r><w:ins w:id="7" {A}><w:r><w:t xml:space="preserve"> </w:t></w:r></w:ins><w:moveToRangeStart w:id="8" {A} w:name="move247448087"/><w:moveTo w:id="9" {A}><w:r><w:t>Alpha</w:t></w:r></w:moveTo></w:p><w:p><w:pPr><w:rPr><w:moveTo w:id="10" {A}/></w:rPr></w:pPr><w:moveToRangeStart w:id="11" {A} w:name="move247448089"/><w:moveToRangeEnd w:id="8"/><w:moveTo w:id="12" {A}><w:r><w:t>Bravo</w:t></w:r></w:moveTo></w:p><w:moveToRangeEnd w:id="11"/><w:p/>"#
            ),
            moves: [9, 12],
            word: [
                &["Xray", "Bravo", "YankeeAlpha", ""],
                &["Xray", "Yankee Alpha", "Bravo", ""],
                &["Alpha", "Xray", "Yankee Bravo", ""],
                &["Alpha", "Xray", "Bravo", "Yankee"],
                &["Alpha", "Xray", "YankeeBravo", ""],
                &["Xray", "Yankee Alpha", "Bravo", ""],
                &["Xray", "Bravo", "Yankee Alpha", ""],
                &["Alpha", "Xray", "Bravo", "Yankee"],
            ],
        },
    ];
    // The two compared redlines are what compare writes, byte for byte.
    let edited: [&[&str]; 2] = [
        &["Xray", "Yankee", "Alpha", "Bravo"],
        &["Xray", "Yankee", "[Table]", "Alpha", "Bravo"],
    ];
    for (redline, edited) in redlines.iter().zip(edited) {
        let mut doc = doc_with_body(&owners_body(&["Alpha", "Xray", "Bravo", "Yankee"]));
        let body = compared_body(&mut doc, &doc_with_body(&owners_body(edited)));
        assert_eq!(body, redline.body, "{}", redline.name);
    }
    let mut failed = Vec::new();
    for redline in &redlines {
        let mut doc = doc_with_body(&redline.body);
        for (row, ((alpha_or_bravo, accept, rest_accepted), word)) in
            TRAILING_MOVE_ROWS.iter().zip(redline.word).enumerate()
        {
            let got = alone_then_rest(
                &mut doc,
                redline.moves[*alpha_or_bravo],
                *accept,
                *rest_accepted,
            );
            if got != Ok(word.iter().map(|owner| owner.to_string()).collect()) {
                failed.push(format!("{} row {}: {got:?}", redline.name, row + 1));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn a_lone_move_to_the_end_stays_as_main_writes_it_and_several_are_named() {
    // tools/word-oracle/trailing-moves, v3: Word for Mac shown these files
    // named. A lone move or block at the end of the body, named, left Word a
    // revision it cannot resolve once rejected, so compare writes it as main
    // does, its move on the mark before it, unnamed; its rows are oxoffice's
    // (each move alone, on its destination then on its source, then the
    // rest). A block beside a separate move stays named: its rows are
    // Word's, rows 1 and 5 joined as Word joins them.
    const A: &str = r#"w:author="Oracle" w:date="2026-12-06T09:00:00Z""#;
    type Rows<'a> = &'a [(&'a str, [&'a [&'a str]; 4])];
    let files: [(&[&str], &[&str], String, Rows<'_>); 3] = [
        (
            &["Alpha", "Xray", "Yankee"],
            &["Xray", "Yankee", "Alpha"],
            format!(
                r#"<w:p><w:pPr><w:rPr><w:moveFrom w:id="0" {A}/></w:rPr></w:pPr><w:moveFrom w:id="0" {A}><w:r><w:t>Alpha</w:t></w:r></w:moveFrom></w:p><w:p><w:r><w:t>Xray</w:t></w:r></w:p><w:p><w:pPr><w:rPr><w:moveTo w:id="0" {A}/></w:rPr></w:pPr><w:r><w:t>Yankee</w:t></w:r></w:p><w:p><w:moveTo w:id="0" {A}><w:r><w:t>Alpha</w:t></w:r></w:moveTo></w:p>"#
            ),
            &[(
                "Alpha",
                [
                    &["Xray", "Yankee", "Alpha"],
                    &["Xray", "Yankee", "Alpha"],
                    &["Alpha", "Xray", "Yankee"],
                    &["Alpha", "Xray", "Yankee"],
                ],
            )],
        ),
        (
            &["Alpha", "Bravo", "Xray", "Yankee"],
            &["Xray", "Yankee", "Alpha", "Bravo"],
            format!(
                r#"<w:p><w:pPr><w:rPr><w:moveFrom w:id="0" {A}/></w:rPr></w:pPr><w:moveFrom w:id="0" {A}><w:r><w:t>Alpha</w:t></w:r></w:moveFrom></w:p><w:p><w:pPr><w:rPr><w:moveFrom w:id="0" {A}/></w:rPr></w:pPr><w:moveFrom w:id="0" {A}><w:r><w:t>Bravo</w:t></w:r></w:moveFrom></w:p><w:p><w:r><w:t>Xray</w:t></w:r></w:p><w:p><w:pPr><w:rPr><w:moveTo w:id="0" {A}/></w:rPr></w:pPr><w:r><w:t>Yankee</w:t></w:r></w:p><w:p><w:pPr><w:rPr><w:moveTo w:id="0" {A}/></w:rPr></w:pPr><w:moveTo w:id="0" {A}><w:r><w:t>Alpha</w:t></w:r></w:moveTo></w:p><w:p><w:moveTo w:id="0" {A}><w:r><w:t>Bravo</w:t></w:r></w:moveTo></w:p>"#
            ),
            &[(
                "Alpha",
                [
                    &["Xray", "Yankee", "Alpha", "Bravo"],
                    &["Xray", "Yankee", "Alpha", "Bravo"],
                    &["Alpha", "Bravo", "Xray", "Yankee"],
                    &["Alpha", "Bravo", "Xray", "Yankee"],
                ],
            )],
        ),
        (
            &[
                "Alpha", "Whiskey", "Xray", "Bravo", "Charlie", "Yankee", "Zulu",
            ],
            &[
                "Whiskey", "Xray", "Yankee", "Zulu", "Alpha", "Bravo", "Charlie",
            ],
            format!(
                r#"<w:p><w:pPr><w:rPr><w:moveFrom w:id="0" {A}/></w:rPr></w:pPr><w:moveFromRangeStart w:id="4" {A} w:name="move4"/><w:moveFrom w:id="6" {A}><w:r><w:t>Alpha</w:t></w:r></w:moveFrom></w:p><w:moveFromRangeEnd w:id="4"/><w:p><w:r><w:t>Whiskey</w:t></w:r></w:p><w:p><w:r><w:t>Xray</w:t></w:r></w:p><w:p><w:pPr><w:rPr><w:moveFrom w:id="1" {A}/></w:rPr></w:pPr><w:moveFromRangeStart w:id="9" {A} w:name="move9"/><w:moveFrom w:id="11" {A}><w:r><w:t>Bravo</w:t></w:r></w:moveFrom></w:p><w:p><w:pPr><w:rPr><w:moveFrom w:id="12" {A}/></w:rPr></w:pPr><w:moveFrom w:id="13" {A}><w:r><w:t>Charlie</w:t></w:r></w:moveFrom></w:p><w:moveFromRangeEnd w:id="9"/><w:p><w:r><w:t>Yankee</w:t></w:r></w:p><w:p><w:pPr><w:rPr><w:ins w:id="3" {A}/></w:rPr></w:pPr><w:r><w:t>Zulu</w:t></w:r></w:p><w:p><w:pPr><w:rPr><w:moveTo w:id="7" {A}/></w:rPr></w:pPr><w:moveToRangeStart w:id="5" {A} w:name="move4"/><w:moveTo w:id="8" {A}><w:r><w:t>Alpha</w:t></w:r></w:moveTo></w:p><w:moveToRangeEnd w:id="5"/><w:p><w:pPr><w:rPr><w:moveTo w:id="14" {A}/></w:rPr></w:pPr><w:moveToRangeStart w:id="10" {A} w:name="move9"/><w:moveTo w:id="15" {A}><w:r><w:t>Bravo</w:t></w:r></w:moveTo></w:p><w:p><w:moveTo w:id="16" {A}><w:r><w:t>Charlie</w:t></w:r></w:moveTo></w:p><w:moveToRangeEnd w:id="10"/>"#
            ),
            &[
                (
                    "Alpha",
                    [
                        &["Whiskey", "Xray", "Bravo", "Charlie", "Yankee", "ZuluAlpha"],
                        &[
                            "Whiskey", "Xray", "Yankee", "Zulu", "Alpha", "Bravo", "Charlie",
                        ],
                        &[
                            "Alpha", "Whiskey", "Xray", "Yankee", "Zulu", "Bravo", "Charlie",
                        ],
                        &[
                            "Alpha", "Whiskey", "Xray", "Bravo", "Charlie", "Yankee", "Zulu",
                        ],
                    ],
                ),
                (
                    "Bravo",
                    [
                        &["Alpha", "Whiskey", "Xray", "Yankee", "ZuluBravo", "Charlie"],
                        &[
                            "Whiskey", "Xray", "Yankee", "Zulu", "Alpha", "Bravo", "Charlie",
                        ],
                        &[
                            "Whiskey", "Xray", "Bravo", "Charlie", "Yankee", "Zulu", "Alpha",
                        ],
                        &[
                            "Alpha", "Whiskey", "Xray", "Bravo", "Charlie", "Yankee", "Zulu",
                        ],
                    ],
                ),
            ],
        ),
    ];
    let mut failed = Vec::new();
    for (original, edited, body, rows) in files {
        let mut doc = doc_with_body(&owners_body(original));
        assert_eq!(
            compared_body(&mut doc, &doc_with_body(&owners_body(edited))),
            body,
            "{original:?}"
        );
        let mut doc = doc_with_body(&body);
        for (moved, results) in rows {
            for kind in [RevisionKind::MoveTo, RevisionKind::MoveFrom] {
                let id = doc
                    .story_revisions()
                    .unwrap()
                    .iter()
                    .find(|revision| revision.kind() == kind && revision.text() == *moved)
                    .map(|revision| revision.id())
                    .expect("the paragraph is moved");
                // Word's rows: accept alone then reject the rest, accept
                // then accept, reject then accept, reject then reject.
                for ((accept, rest_accepted), expected) in
                    [(true, false), (true, true), (false, true), (false, false)]
                        .into_iter()
                        .zip(results)
                {
                    let got = alone_then_rest(&mut doc, id, accept, rest_accepted);
                    if got != Ok(expected.iter().map(|owner| owner.to_string()).collect()) {
                        failed.push(format!(
                            "{original:?} {moved} {kind:?} accepted {accept}, rest accepted {rest_accepted}: {got:?}"
                        ));
                    }
                }
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn a_move_resolved_alone_takes_the_last_paragraph_it_empties() {
    // Shapes the oracles did not check. Each shape: the original, the
    // edited version, its number of named moves, and rows of the moved
    // owner, whether it is accepted alone, whether the rest is, and the
    // owners that gives. Every comparison round-trips, and a mark carries
    // at most one move marker of a kind.
    type Rows<'a> = &'a [(&'a str, bool, bool, &'a [&'a str])];
    let shapes: [(&[&str], &[&str], usize, Rows<'_>); 7] = [
        // B moved away from the end: accepting it alone removes its source,
        // and the paragraph before ends the body. A plain removed mark
        // before the moves still joins its paragraph with the next, as Word
        // does.
        (
            &["P", "Q", "R", "S", "A", "B"],
            &["B", "P", "Q", "A", "R", "S"],
            2,
            &[
                ("B", true, false, &["B", "P", "Q", "R", "S", "A"]),
                ("A", false, true, &["B", "P", "Q", "R", "SA"]),
            ],
        ),
        // A table before the destination: B's last paragraph stays after
        // it, as Word keeps a paragraph after a table that ends the body.
        (
            &["A", "X", "B", "Y"],
            &["X", "Y", "A", "[T]", "B"],
            2,
            &[
                ("B", false, true, &["X", "B", "Y", "A", "[T]", ""]),
                ("A", true, false, &["X", "B", "YA"]),
            ],
        ),
        // A chain from a mark another change removes (the empty paragraph
        // inserted before the moves) keeps the last mark: rejecting every
        // change gives the original back.
        (
            &["A", "X", "Y", ""],
            &["X", "", "Y", "A"],
            2,
            &[("A", false, false, &["A", "X", "Y", ""])],
        ),
        // A move after an inserted table, the original ending with an empty
        // paragraph: the chain from the inserted paragraph keeps that last
        // paragraph, and the move resolved alone leaves it after the table.
        (
            &["A", "D", "B", "F", ""],
            &["D", "F", "A", "[T]", "B"],
            1,
            &[
                ("B", false, false, &["A", "D", "B", "F", ""]),
                ("B", false, true, &["D", "B", "F", "A", "[T]", ""]),
                ("B", true, false, &["A", "D", "F", "B"]),
            ],
        ),
        // The same moved away, the edited version ending with an empty
        // paragraph after a table: a lone move, its marker on the mark
        // before it.
        (
            &["C", "[T]", "B", "A"],
            &["A", "B", "C", "[T]", ""],
            0,
            &[
                ("A", true, false, &["A", "C", "[T]", "B"]),
                ("A", false, true, &["B", "C", "[T]", "", "A"]),
            ],
        ),
        // A block control moved to the end after a lone moved paragraph:
        // each move's marker on the mark before it, as main writes them.
        (
            &["A", "<B>", "X", "Y"],
            &["X", "Y", "A", "<B>"],
            0,
            &[
                ("A", true, false, &["<B>", "X", "Y", "A"]),
                ("A", false, true, &["A", "X", "Y", "<B>"]),
                ("B", false, true, &["<B>", "X", "Y", "A"]),
                ("B", true, false, &["A", "X", "Y", "<B>"]),
            ],
        ),
        // The same after two moves: the paragraph whose mark the control's
        // move takes is deleted and inserted, so no named range holds a
        // mark another move marks. Accepting A alone then rejecting the rest
        // joins as Word does and leaves the control's last paragraph, as an
        // inserted last paragraph rejected after an accepted move does.
        (
            &["<C>", "B", "X", "A", "Y"],
            &["X", "Y", "A", "B", "<C>"],
            1,
            &[
                ("C", true, false, &["B", "X", "A", "Y", "<C>"]),
                ("C", false, true, &["<C>", "X", "Y", "A", "B"]),
                ("A", true, false, &["<C>", "B", "X", "YA", ""]),
                ("A", false, true, &["X", "A", "Y", "B", "<C>"]),
            ],
        ),
    ];
    let strings = |owners: &[&str]| owners.iter().map(|owner| owner.to_string()).collect();
    for (original, edited, named, rows) in shapes {
        let mut doc = redline(doc_with_owners(original), &doc_with_owners(edited));
        let xml = main_part_xml(&mut doc);
        assert_eq!(named_moves(&mut doc), named, "{xml}");
        for marks in xml.split("<w:rPr>").skip(1) {
            let marks = &marks[..marks.find("</w:rPr>").unwrap_or(marks.len())];
            for kind in ["<w:moveFrom ", "<w:moveTo "] {
                assert!(marks.matches(kind).count() <= 1, "{xml}");
            }
        }
        assert_eq!(owners(&accepted(&mut doc)), strings(edited), "{original:?}");
        assert_eq!(
            owners(&rejected(&mut doc)),
            strings(original),
            "{original:?}"
        );
        for (moved, accept, rest_accepted, expected) in rows {
            let id = doc
                .story_revisions()
                .unwrap()
                .iter()
                .find(|revision| {
                    revision.kind() == RevisionKind::MoveTo && revision.text() == *moved
                })
                .map(|revision| revision.id())
                .expect("the paragraph is moved");
            assert_eq!(
                alone_then_rest(&mut doc, id, *accept, *rest_accepted),
                Ok(strings(expected)),
                "{original:?} -> {edited:?}, {moved} accepted {accept}, rest accepted {rest_accepted}"
            );
        }
    }
}

#[test]
fn a_move_of_two_paragraphs_to_the_end_rejected_alone_takes_both() {
    // Word names every move: one range holding both destinations, the
    // second the body's last paragraph.
    const A: &str = r#"w:author="Oracle" w:date="2026-12-06T09:00:00Z""#;
    let mut doc = doc_with_body(&format!(
        r#"<w:p><w:pPr><w:rPr><w:moveFrom w:id="0" {A}/></w:rPr></w:pPr><w:moveFromRangeStart w:id="1" {A} w:name="move1"/><w:moveFrom w:id="2" {A}><w:r><w:t>Alpha</w:t></w:r></w:moveFrom></w:p><w:p><w:pPr><w:rPr><w:moveFrom w:id="3" {A}/></w:rPr></w:pPr><w:moveFrom w:id="4" {A}><w:r><w:t>Bravo</w:t></w:r></w:moveFrom></w:p><w:moveFromRangeEnd w:id="1"/><w:p><w:r><w:t>Xray</w:t></w:r></w:p><w:p><w:pPr><w:rPr><w:ins w:id="5" {A}/></w:rPr></w:pPr><w:r><w:t>Yankee</w:t></w:r></w:p><w:p><w:pPr><w:rPr><w:moveTo w:id="6" {A}/></w:rPr></w:pPr><w:moveToRangeStart w:id="7" {A} w:name="move1"/><w:moveTo w:id="8" {A}><w:r><w:t>Alpha</w:t></w:r></w:moveTo></w:p><w:p><w:moveTo w:id="9" {A}><w:r><w:t>Bravo</w:t></w:r></w:moveTo></w:p><w:moveToRangeEnd w:id="7"/>"#
    ));
    assert_eq!(
        alone_then_rest(&mut doc, 8, false, true),
        Ok(["Alpha", "Bravo", "Xray", "Yankee"]
            .map(String::from)
            .to_vec())
    );
}

#[test]
fn a_move_ending_a_table_cell_rejected_leaves_the_cell_its_paragraph() {
    // The body's last mark alone goes with a move: at the end of a cell, as
    // a Word file may hold a move (compare moves nothing inside a cell), the
    // emptied paragraph stays.
    const A: &str = r#"w:author="T" w:date="2026-12-06T09:00:00Z""#;
    let mut doc = doc_with_body(&format!(
        r#"<w:p><w:pPr><w:rPr><w:moveFrom w:id="0" {A}/></w:rPr></w:pPr><w:moveFromRangeStart w:id="1" {A} w:name="m1"/><w:moveFrom w:id="2" {A}><w:r><w:t>Alpha</w:t></w:r></w:moveFrom></w:p><w:moveFromRangeEnd w:id="1"/><w:p><w:r><w:t>Mid</w:t></w:r></w:p><w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcW w:w="4000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>Cell</w:t></w:r></w:p><w:p><w:moveToRangeStart w:id="3" {A} w:name="m1"/><w:moveTo w:id="4" {A}><w:r><w:t>Alpha</w:t></w:r></w:moveTo></w:p><w:moveToRangeEnd w:id="3"/></w:tc></w:tr></w:tbl><w:p><w:r><w:t>After</w:t></w:r></w:p>"#
    ));
    let doc = rejected(&mut doc);
    let BodyItemRef::Table(table) = doc.body_items().nth(2).unwrap() else {
        panic!("the table stays third");
    };
    let cell = table.cell(0, 0).unwrap();
    assert_eq!(
        cell.paragraphs()
            .map(|paragraph| paragraph.text())
            .collect::<Vec<_>>(),
        ["Cell", ""]
    );
    assert_eq!(owners(&doc).len(), 4);
}

#[test]
fn a_final_block_control_after_a_table_and_paragraphs_one_side_holds_resolves_to_either_version() {
    // The paragraphs between the table and the control carry their own
    // change, and so does the control: resolving them all leaves the table
    // ending the body.
    let shapes: [(&[&str], &[&str]); 9] = [
        // Two moves, the final table removed, the control added.
        (&["G", "C", "F", "[T1]"], &["F", "C", "<G>"]),
        (&["A", "B", "[T]"], &["B", "A", "<Y>"]),
        // The control itself moved.
        (&["<A>", "B", "C", "[T]"], &["C", "B", "<A>"]),
        // No move: the table removed, or kept.
        (&["A", "[T]"], &["A", "X", "<Y>"]),
        (&["A", "[T]"], &["A", "[T]", "X", "<Y>"]),
        // The control removed.
        (&["A", "[T]", "X", "<Y>"], &["A", "[T]"]),
        (&["A", "B", "[T]", "C", "<D>"], &["C", "A", "B", "[T]"]),
        // The table added at the end, or in the middle.
        (&["F", "C", "<G>"], &["G", "C", "F", "[T1]"]),
        (&["G", "C", "[T1]", "F"], &["F", "C", "<G>"]),
    ];
    for (original, edited) in shapes {
        let mut doc = redline(doc_with_owners(original), &doc_with_owners(edited));
        assert_eq!(owners(&accepted(&mut doc)), edited, "{original:?}");
        assert_eq!(owners(&rejected(&mut doc)), original, "{original:?}");
    }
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
