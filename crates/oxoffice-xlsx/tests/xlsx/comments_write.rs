//! Notes and threaded comments written (piece 6 of #724): each operation a
//! row of a table (what it does, the comments read back, a fragment of the
//! parts), the refusals, the parts of a workbook that had none, and
//! determinism. What Excel writes that the corpus does not show (Q37, Q38)
//! is as the spec proposes it.

use std::collections::BTreeMap;

use oxoffice_xlsx::{DateTime, Workbook};

use crate::support::{corpus_bytes, package_parts, zip_of};

fn at(hour: u32, minute: u32) -> Option<DateTime> {
    Some(DateTime {
        year: 2026,
        month: 11,
        day: 24,
        hour,
        minute,
        second: 0,
        millisecond: 0,
    })
}

fn parts_of(workbook: &Workbook) -> BTreeMap<String, String> {
    package_parts(&workbook.to_bytes().unwrap())
        .into_iter()
        .map(|(name, bytes)| (name, String::from_utf8_lossy(&bytes).into_owned()))
        .collect()
}

/// The comments of `Orders` in one line each: `cell kind author: text`.
fn read(workbook: &Workbook) -> Vec<String> {
    workbook
        .sheet("Orders")
        .unwrap()
        .comments()
        .unwrap()
        .iter()
        .map(|c| {
            let replies: Vec<String> = c.replies.iter().map(|r| r.text.clone()).collect();
            format!(
                "{} {} {}{}: {}{}",
                c.address,
                c.kind.as_str(),
                c.author.as_deref().unwrap_or("-"),
                if c.resolved { " resolved" } else { "" },
                c.text,
                if replies.is_empty() {
                    String::new()
                } else {
                    format!(" / {}", replies.join(" / "))
                }
            )
        })
        .collect()
}

fn open(path: &str) -> Workbook {
    Workbook::from_bytes(&corpus_bytes(path)).unwrap()
}

type Action = fn(&mut oxoffice_xlsx::WorksheetMut<'_>);

#[test]
fn notes_are_added_edited_and_removed_with_their_comment_and_shape() {
    let cases: [(&str, Action, &str, &[&str]); 5] = [
        (
            "a new note goes among the others in row-major order",
            |ws| ws.add_note("B2", "Ann", "Check <this> & that").unwrap(),
            "B2 note Ann: Check <this> & that",
            &[
                r#"<comment ref="B2" authorId="1" shapeId="0"><text><r><rPr><sz val="8"/><color indexed="81"/><rFont val="Tahoma"/><family val="2"/></rPr><t>Check &lt;this&gt; &amp; that</t></r></text></comment><comment ref="E5""#,
                r#"<author>Reviewer</author><author>Ann</author>"#,
                "<x:Row>1</x:Row>",
                r#"id="_x0000_s1028""#,
            ],
        ),
        (
            "a note's text is replaced in its own font, its shape untouched",
            |ws| ws.edit_comment("G9", "Confirmed").unwrap(),
            "G9 note Reviewer: Confirmed",
            &[r#"<t>Confirmed</t>"#, r#"<rFont val="Tahoma"/>"#],
        ),
        (
            "add_note on a note replaces its text and keeps its author",
            |ws| ws.add_note("G9", "Ann", "Again").unwrap(),
            "G9 note Reviewer: Again",
            &[r#"<t>Again</t>"#],
        ),
        (
            "a removed note takes its shape",
            |ws| ws.remove_comment("E5").unwrap(),
            "A14 note Reviewer: Is this the 140 cm model?",
            &[r#"<comment ref="G9""#],
        ),
        (
            "the last note takes the comments part and the legacy drawing",
            |ws| {
                for cell in ["E5", "G9", "A14"] {
                    ws.remove_comment(cell).unwrap();
                }
            },
            "",
            &[],
        ),
    ];
    for (what, action, expected, fragments) in cases {
        let mut workbook = open("excel/review.xlsx");
        action(&mut workbook.sheet_mut("Orders").unwrap());
        let parts = parts_of(&workbook);
        let lines = read(&workbook);
        assert!(
            lines.iter().any(|line| line == expected) || (expected.is_empty() && lines.is_empty()),
            "{what}: {lines:?}"
        );
        let all = format!(
            "{}{}",
            parts.get("xl/comments1.xml").cloned().unwrap_or_default(),
            parts
                .get("xl/drawings/vmlDrawing1.vml")
                .cloned()
                .unwrap_or_default()
        );
        for fragment in fragments {
            assert!(all.contains(fragment), "{what}: {fragment} not in {all}");
        }
        if what.starts_with("a removed note") {
            assert!(!all.contains("<x:Row>4</x:Row>"), "{what}");
        }
        if what.starts_with("the last note") {
            assert!(!parts.contains_key("xl/comments1.xml"), "{what}");
            assert!(!parts.contains_key("xl/drawings/vmlDrawing1.vml"), "{what}");
            assert!(
                !parts["xl/worksheets/sheet1.xml"].contains("legacyDrawing"),
                "{what}"
            );
            assert!(
                !parts["xl/worksheets/_rels/sheet1.xml.rels"].contains("vmlDrawing"),
                "{what}"
            );
            assert!(
                !parts["[Content_Types].xml"].contains("comments1"),
                "{what}"
            );
        }
    }
}

#[test]
fn an_edit_leaves_the_other_comments_and_shapes_as_they_were() {
    let before = parts_of(&open("excel/review.xlsx"));
    let mut workbook = open("excel/review.xlsx");
    workbook
        .sheet_mut("Orders")
        .unwrap()
        .edit_comment("E5", "New text")
        .unwrap();
    let after = parts_of(&workbook);
    assert_eq!(
        before["xl/drawings/vmlDrawing1.vml"],
        after["xl/drawings/vmlDrawing1.vml"]
    );
    assert_eq!(
        before["xl/worksheets/sheet1.xml"],
        after["xl/worksheets/sheet1.xml"]
    );
    let (old, new) = (&before["xl/comments1.xml"], &after["xl/comments1.xml"]);
    let tail = |text: &str| text[text.find("<comment ref=\"G9\"").unwrap()..].to_owned();
    assert_eq!(tail(old), tail(new));
}

#[test]
fn threads_are_started_answered_edited_resolved_and_removed_with_their_note_copy() {
    let mut workbook = open("excel/threads.xlsx");
    {
        let mut ws = workbook.sheet_mut("Orders").unwrap();
        ws.add_thread("D2", "Ann", "Is the date right?", at(9, 10))
            .unwrap();
        ws.reply("D2", "Bob", "Yes", at(9, 20)).unwrap();
        ws.reply("D2", "Ann", "Thanks", at(9, 30)).unwrap();
    }
    let lines = read(&workbook);
    assert!(
        lines.contains(&"D2 thread Ann: Is the date right? / Yes / Thanks".to_owned()),
        "{lines:?}"
    );
    let parts = parts_of(&workbook);
    let threaded = &parts["xl/threadedComments/threadedComment1.xml"];
    assert!(threaded.contains(r#"ref="D2" dT="2026-11-24T09:10:00.00""#));
    assert!(threaded.contains(r#"done="0"><text>Is the date right?</text>"#));
    // Replies follow the thread they answer, and name their parent.
    assert_eq!(threaded.matches("parentId=").count(), 2 + 3);
    let persons = &parts["xl/persons/person.xml"];
    assert!(persons.contains(r#"displayName="Ann""#) && persons.contains(r#"displayName="Bob""#));
    assert!(persons.contains(r#"userId="Ann" providerId="None""#));
    // The note copy Excel writes, with its notice, its blocks and its shape.
    let comments = &parts["xl/comments1.xml"];
    assert!(comments.contains(
        "[Threaded comment]\n\nYour version of Excel allows you to read this threaded comment"
    ));
    assert!(
        comments
            .contains("Comment:\n    Is the date right?\nReply:\n    Yes\nReply:\n    Thanks</t>")
    );
    assert!(comments.contains("<author>tc={"));
    assert!(
        parts["xl/drawings/vmlDrawing1.vml"]
            .contains("<x:Row>1</x:Row>\n   <x:Column>3</x:Column>")
    );

    let mut ws = workbook.sheet_mut("Orders").unwrap();
    ws.edit_comment("D2", "Is the date correct?").unwrap();
    ws.resolve("D2", true).unwrap();
    ws.remove_reply("D2", 0).unwrap();
    let lines = read(&workbook);
    assert!(
        lines.contains(&"D2 thread Ann resolved: Is the date correct? / Thanks".to_owned()),
        "{lines:?}"
    );
    let comments = &parts_of(&workbook)["xl/comments1.xml"];
    assert!(comments.contains("Comment:\n    Is the date correct?\nReply:\n    Thanks</t>"));
    let mut ws = workbook.sheet_mut("Orders").unwrap();
    ws.resolve("D2", false).unwrap();
    ws.remove_comment("D2").unwrap();
    ws.remove_comment("C3").unwrap();
    ws.remove_comment("B6").unwrap();
    ws.remove_comment("F10").unwrap();
    let parts = parts_of(&workbook);
    assert_eq!(read(&workbook).len(), 3);
    // Nothing of the threads is left but the people.
    assert!(!parts.contains_key("xl/threadedComments/threadedComment1.xml"));
    assert!(parts.contains_key("xl/persons/person.xml"));
    assert!(!parts["xl/worksheets/_rels/sheet1.xml.rels"].contains("threadedComment"));
    // Their copies are gone (an author nobody uses stays, as the others keep their ids).
    assert_eq!(parts["xl/comments1.xml"].matches("<comment ").count(), 3);
    assert_eq!(
        parts["xl/drawings/vmlDrawing1.vml"]
            .matches("<v:shape ")
            .count(),
        3
    );
}

#[test]
fn a_workbook_without_comments_gets_the_parts_with_their_relationships() {
    let mut workbook = Workbook::new();
    let name = workbook.sheets().next().unwrap().name().to_owned();
    let mut ws = workbook.sheet_mut(&name).unwrap();
    ws.add_note("C5", "Ann", "Check this").unwrap();
    ws.add_thread("A1", "Ann", "Thread", at(8, 0)).unwrap();
    let parts = parts_of(&workbook);
    for part in [
        "xl/comments1.xml",
        "xl/drawings/vmlDrawing1.vml",
        "xl/threadedComments/threadedComment1.xml",
        "xl/persons/person.xml",
    ] {
        assert!(parts.contains_key(part), "{part}");
    }
    let types = &parts["[Content_Types].xml"];
    for fragment in [
        "vmlDrawing\"",
        "spreadsheetml.comments+xml",
        "threadedcomments+xml",
        "ms-excel.person+xml",
    ] {
        assert!(types.contains(fragment), "{fragment}");
    }
    assert!(parts["xl/worksheets/sheet1.xml"].contains("<legacyDrawing"));
    assert!(parts["xl/drawings/vmlDrawing1.vml"].contains("o:idmap v:ext=\"edit\" data=\"1\""));
    let sheet = workbook.sheet(&name).unwrap();
    let comments = sheet.comments().unwrap();
    assert_eq!(
        comments
            .iter()
            .map(|c| (c.address.to_string(), c.kind.as_str()))
            .collect::<Vec<_>>(),
        [("A1".to_owned(), "thread"), ("C5".to_owned(), "note")]
    );
    // And the file reads back after a save.
    let again = Workbook::from_bytes(&workbook.to_bytes().unwrap()).unwrap();
    assert_eq!(again.sheet(&name).unwrap().comments().unwrap(), comments);
}

#[test]
fn a_comment_excel_would_repair_is_refused_and_nothing_is_written() {
    let cases: [(&str, Action, &str); 12] = [
        ("empty", |ws| ws.add_note("B2", "Ann", "").unwrap(), "empty"),
        (
            "long",
            |ws| ws.add_note("B2", "Ann", &"x".repeat(32_768)).unwrap(),
            "32767",
        ),
        (
            "outside",
            |ws| ws.add_note("A1048577", "Ann", "x").unwrap(),
            "A1048577",
        ),
        (
            "note over thread",
            |ws| ws.add_note("C3", "Ann", "x").unwrap(),
            "threaded",
        ),
        (
            "thread over note",
            |ws| ws.add_thread("E5", "Ann", "x", None).unwrap(),
            "already holds",
        ),
        (
            "reply on a note",
            |ws| ws.reply("E5", "Ann", "x", None).unwrap(),
            "a note",
        ),
        (
            "resolve nothing",
            |ws| ws.resolve("Z9", true).unwrap(),
            "no comment thread",
        ),
        (
            "a day the month lacks",
            |ws| {
                let day = DateTime {
                    month: 2,
                    day: 31,
                    ..at(9, 0).unwrap()
                };
                ws.add_thread("D2", "Ann", "x", Some(day)).unwrap()
            },
            "not a date",
        ),
        (
            "hour 24",
            |ws| {
                let late = DateTime {
                    hour: 24,
                    ..at(9, 0).unwrap()
                };
                ws.add_thread("D2", "Ann", "x", Some(late)).unwrap()
            },
            "not a date",
        ),
        (
            "note without author",
            |ws| ws.add_note("D2", "", "x").unwrap(),
            "author",
        ),
        (
            "thread without author",
            |ws| ws.add_thread("D2", "", "x", None).unwrap(),
            "author",
        ),
        (
            "reply out of range",
            |ws| ws.remove_reply("C3", 2).unwrap(),
            "no reply 2",
        ),
    ];
    for (what, action, message) in cases {
        let mut workbook = open("excel/threads.xlsx");
        let before = parts_of(&workbook);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            action(&mut workbook.sheet_mut("Orders").unwrap())
        }));
        let panic = result.expect_err(what);
        let text = panic.downcast_ref::<String>().cloned().unwrap_or_default();
        assert!(text.contains(message), "{what}: {text}");
        assert_eq!(before, parts_of(&workbook), "{what}");
    }
}

#[test]
fn the_same_calls_write_the_same_bytes() {
    let make = || {
        let mut workbook = open("excel/threads.xlsx");
        let mut ws = workbook.sheet_mut("Orders").unwrap();
        ws.add_thread("D2", "Ann", "Hello", at(9, 0)).unwrap();
        ws.reply("D2", "Ann", "Hello", at(9, 0)).unwrap();
        workbook.to_bytes().unwrap()
    };
    assert_eq!(make(), make());
}

const NOTICE: &str = "[Threaded comment]\n\nYour version of Excel allows you to read this threaded comment; however, any edits to it will get removed if the file is opened in a newer version of Excel. Learn more: https://go.microsoft.com/fwlink/?linkid=870924\n\nComment:\n    First\nReply:\n    Second";

#[test]
fn a_thread_is_written_as_excel_writes_it_with_its_people_copy_and_ids() {
    let mut workbook = Workbook::new();
    let name = workbook.sheets().next().unwrap().name().to_owned();
    let mut ws = workbook.sheet_mut(&name).unwrap();
    let late = DateTime {
        millisecond: 450,
        ..at(9, 10).unwrap()
    };
    ws.add_thread("A1", "Ann", " First", Some(late)).unwrap();
    ws.add_thread("B2", "Ann", "Other", at(9, 11)).unwrap();
    ws.reply("A1", "Bob", "Second", at(9, 12)).unwrap();
    ws.edit_comment("A1", "First").unwrap();
    ws.add_note("C3", "Ann", " lead").unwrap();
    ws.add_note("D4", "Ann", "again").unwrap();
    let parts = parts_of(&workbook);
    let threaded = &parts["xl/threadedComments/threadedComment1.xml"];
    assert!(threaded.contains(r#"dT="2026-11-24T09:10:00.45""#));
    // Replies follow their thread, before the next one.
    let positions: Vec<usize> = ["First", "Second", "Other"]
        .map(|t| threaded.find(t).unwrap())
        .to_vec();
    assert!(positions.windows(2).all(|w| w[0] < w[1]));
    let persons = &parts["xl/persons/person.xml"];
    assert_eq!(persons.matches("<person ").count(), 2);
    let comments = &parts["xl/comments1.xml"];
    assert_eq!(comments.matches("<author>Ann</author>").count(), 1);
    assert!(comments.contains(NOTICE));
    // The copy carries the thread's id, in the revision namespace, as a bare run.
    let id = &threaded[threaded.find("id=\"{").unwrap() + 4..][..38];
    assert!(comments.contains(&format!("xr:uid=\"{id}\"")), "{id}");
    assert!(comments.contains("<text><t>[Threaded comment]"));
    assert!(comments.contains(r#"<t xml:space="preserve"> lead</t>"#));
    // The workbook names its people.
    assert!(parts["xl/_rels/workbook.xml.rels"].contains("relationships/person"));
    // A reopened thread reads back as open.
    let mut ws = workbook.sheet_mut(&name).unwrap();
    ws.resolve("A1", true).unwrap();
    assert!(
        parts_of(&workbook)["xl/threadedComments/threadedComment1.xml"].contains(r#"done="1""#)
    );
    workbook
        .sheet_mut(&name)
        .unwrap()
        .resolve("A1", false)
        .unwrap();
    assert!(!workbook.sheet(&name).unwrap().comments().unwrap()[0].resolved);
    assert!(
        parts_of(&workbook)["xl/threadedComments/threadedComment1.xml"].contains(r#"done="0""#)
    );
}

#[test]
fn a_reply_goes_after_its_thread_and_an_omitted_date_is_the_clock() {
    let mut workbook = open("excel/threads.xlsx");
    let mut ws = workbook.sheet_mut("Orders").unwrap();
    ws.reply("C3", "Ann", "Late reply", at(15, 0)).unwrap();
    ws.add_thread("D2", "Ann", "Clock", None).unwrap();
    let parts = parts_of(&workbook);
    let threaded = &parts["xl/threadedComments/threadedComment1.xml"];
    let (done, late, next) = (
        threaded.find("Done, see the updated list.").unwrap(),
        threaded.find("Late reply").unwrap(),
        threaded.find("Is this supplier").unwrap(),
    );
    assert!(done < late && late < next);
    let start = threaded.find("ref=\"D2\" dT=\"").unwrap() + 13;
    let stamp = &threaded[start..start + 22];
    assert!(
        stamp.starts_with("20") && stamp.as_bytes()[10] == b'T' && stamp.as_bytes()[19] == b'.',
        "{stamp}"
    );
}

#[test]
fn two_sheets_get_their_own_parts_and_blocks_of_shape_ids() {
    let mut workbook = Workbook::new();
    workbook.add_sheet("Other").unwrap();
    for name in ["Sheet1", "Other"] {
        workbook
            .sheet_mut(name)
            .unwrap()
            .add_note("B2", "Ann", "x")
            .unwrap();
    }
    let parts = parts_of(&workbook);
    assert!(parts["xl/drawings/vmlDrawing1.vml"].contains(r#"data="1""#));
    assert!(parts["xl/drawings/vmlDrawing1.vml"].contains("_x0000_s1025"));
    assert!(parts["xl/drawings/vmlDrawing2.vml"].contains(r#"data="2""#));
    assert!(parts["xl/drawings/vmlDrawing2.vml"].contains("_x0000_s2049"));
    assert!(parts.contains_key("xl/comments1.xml") && parts.contains_key("xl/comments2.xml"));
}

/// The style size and the anchor of the note shape on row `row` of a drawing.
fn note_box(vml: &str, row: u32) -> (String, String) {
    let at = vml.find(&format!("<x:Row>{row}</x:Row>")).unwrap();
    let shape = &vml[vml[..at].rfind("<v:shape ").unwrap()..at];
    let style = shape
        .split("style='")
        .nth(1)
        .unwrap()
        .split('\'')
        .next()
        .unwrap();
    let size: Vec<&str> = style
        .split(';')
        .map(str::trim)
        .filter(|part| part.starts_with("width:") || part.starts_with("height:"))
        .collect();
    let anchor = shape
        .split("<x:Anchor>")
        .nth(1)
        .unwrap()
        .split('<')
        .next()
        .unwrap();
    (
        size.join(";"),
        anchor.split_whitespace().collect::<Vec<_>>().join(" "),
    )
}

#[test]
fn a_note_box_is_sized_in_its_style_and_its_anchor_on_the_columns_it_crosses() {
    let mut workbook = Workbook::new();
    let name = workbook.sheets().next().unwrap().name().to_owned();
    let mut ws = workbook.sheet_mut(&name).unwrap();
    ws.add_note("A2", "Ann", "A long definition").unwrap();
    ws.add_thread("A4", "Ann", "Thread", at(8, 0)).unwrap();
    let vml = parts_of(&workbook)["xl/drawings/vmlDrawing1.vml"].clone();
    assert_eq!(
        note_box(&vml, 1),
        (
            "width:108pt;height:59.25pt".to_owned(),
            "1, 15, 0, 10, 3, 15, 4, 4".to_owned()
        )
    );
    // 300 by 150 points are 400 by 200 pixels: from 15 pixels into column B
    // (64 pixels each), 49 + 64 * 5 leaves 31 pixels of column H; from 10
    // pixels into row 1 (20 pixels each), 10 + 20 * 9 leaves 10 of row 11.
    let mut ws = workbook.sheet_mut(&name).unwrap();
    ws.set_note_size("A2", 300.0, 150.0).unwrap();
    let vml = parts_of(&workbook)["xl/drawings/vmlDrawing1.vml"].clone();
    assert_eq!(
        note_box(&vml, 1),
        (
            "width:300pt;height:150pt".to_owned(),
            "1, 15, 0, 10, 7, 31, 10, 10".to_owned()
        )
    );
    // The thread's note copy is sized too, on the widths the sheet gives:
    // column B 20 characters is 145 pixels, which the box ends in.
    let mut ws = workbook.sheet_mut(&name).unwrap();
    ws.set_column_width("B", 20.0).unwrap();
    ws.set_note_size("A4", 96.0, 45.0).unwrap();
    let vml = parts_of(&workbook)["xl/drawings/vmlDrawing1.vml"].clone();
    assert_eq!(
        note_box(&vml, 3),
        (
            "width:96pt;height:45pt".to_owned(),
            "1, 15, 2, 10, 1, 143, 5, 10".to_owned()
        )
    );
    // The note's text and the other shape stay as they were.
    assert_eq!(note_box(&vml, 1).0, "width:300pt;height:150pt");
    assert_eq!(
        read_sheet(&workbook, &name),
        ["A2 note Ann: A long definition", "A4 thread Ann: Thread"]
    );
    // Refused, with nothing changed: no note, a size out of range.
    let mut ws = workbook.sheet_mut(&name).unwrap();
    let no_note = ws.set_note_size("C3", 100.0, 50.0).unwrap_err().to_string();
    assert!(no_note.contains("C3 holds no note"), "{no_note}");
    for (width, height) in [(0.0, 50.0), (100.0, -1.0), (5000.0, 50.0), (f64::NAN, 50.0)] {
        let error = ws
            .set_note_size("A2", width, height)
            .unwrap_err()
            .to_string();
        assert!(error.contains("from above 0 to 4000 points"), "{error}");
    }
    assert_eq!(parts_of(&workbook)["xl/drawings/vmlDrawing1.vml"], vml);
}

fn read_sheet(workbook: &Workbook, name: &str) -> Vec<String> {
    workbook
        .sheet(name)
        .unwrap()
        .comments()
        .unwrap()
        .iter()
        .map(|c| {
            format!(
                "{} {} {}: {}",
                c.address,
                c.kind.as_str(),
                c.author.as_deref().unwrap_or("-"),
                c.text
            )
        })
        .collect()
}

#[test]
fn a_note_box_skips_hidden_columns_and_rows_and_the_rows_a_sheet_hides_by_default() {
    let mut workbook = Workbook::new();
    let name = workbook.sheets().next().unwrap().name().to_owned();
    let mut ws = workbook.sheet_mut(&name).unwrap();
    ws.add_note("A2", "Ann", "Hidden around").unwrap();
    ws.hide_columns("C:D").unwrap();
    ws.hide_rows("3:4").unwrap();
    // 150 by 45 points are 200 by 60 pixels. Across: 49 of B, C and D
    // hidden, 64 of E, 64 of F, 23 of G. Down: 10 of row 1, 20 of row 2,
    // rows 3 and 4 hidden, 20 of row 5, 10 of row 6.
    ws.set_note_size("A2", 150.0, 45.0).unwrap();
    let vml = parts_of(&workbook)["xl/drawings/vmlDrawing1.vml"].clone();
    assert_eq!(note_box(&vml, 1).1, "1, 15, 0, 10, 6, 23, 5, 10");

    // A sheet that hides the rows it does not write (zeroHeight): only rows
    // 1 to 3 and 5 are written, so row 4 counts 0 and the box ends in row 5.
    let mut workbook = Workbook::new();
    let mut ws = workbook.sheet_mut(&name).unwrap();
    ws.add_note("A2", "Ann", "Zero height").unwrap();
    ws.set_row_height("1:3", 15.0).unwrap();
    ws.set_row_height("5", 15.0).unwrap();
    let mut parts = package_parts(&workbook.to_bytes().unwrap());
    let sheet = String::from_utf8(parts["xl/worksheets/sheet1.xml"].clone()).unwrap();
    let at = sheet.find("<sheetFormatPr ").unwrap() + "<sheetFormatPr ".len();
    let sheet = format!("{}zeroHeight=\"1\" {}", &sheet[..at], &sheet[at..]);
    parts.insert("xl/worksheets/sheet1.xml".to_owned(), sheet.into_bytes());
    let entries: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    let mut workbook = Workbook::from_bytes(&zip_of(&entries)).unwrap();
    assert!(
        workbook
            .sheet(&name)
            .unwrap()
            .sheet_format()
            .unwrap()
            .zero_height
    );
    let mut ws = workbook.sheet_mut(&name).unwrap();
    ws.set_note_size("A2", 96.0, 45.0).unwrap();
    let vml = parts_of(&workbook)["xl/drawings/vmlDrawing1.vml"].clone();
    assert_eq!(note_box(&vml, 1).1, "1, 15, 0, 10, 3, 15, 4, 10");
}

#[test]
fn a_note_shape_without_style_or_anchor_gets_both_when_sized() {
    let mut workbook = Workbook::new();
    let name = workbook.sheets().next().unwrap().name().to_owned();
    let mut ws = workbook.sheet_mut(&name).unwrap();
    ws.add_note("A2", "Ann", "From elsewhere").unwrap();
    // The shape as a producer that writes neither (openpyxl writes no anchor).
    let mut parts = package_parts(&workbook.to_bytes().unwrap());
    let vml = String::from_utf8(parts["xl/drawings/vmlDrawing1.vml"].clone()).unwrap();
    let style_start = vml.find(" style='").unwrap();
    let style_end = style_start + 8 + vml[style_start + 8..].find('\'').unwrap() + 1;
    let vml = format!("{}{}", &vml[..style_start], &vml[style_end..]);
    let anchor_start = vml.find("<x:Anchor>").unwrap();
    let anchor_end = vml.find("</x:Anchor>").unwrap() + "</x:Anchor>".len();
    let vml = format!("{}{}", &vml[..anchor_start], &vml[anchor_end..]);
    assert!(!vml.contains("style='position") && !vml.contains("x:Anchor"));
    parts.insert("xl/drawings/vmlDrawing1.vml".to_owned(), vml.into_bytes());
    let entries: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    let mut workbook = Workbook::from_bytes(&zip_of(&entries)).unwrap();
    let mut ws = workbook.sheet_mut(&name).unwrap();
    ws.set_note_size("A2", 300.0, 150.0).unwrap();
    let vml = parts_of(&workbook)["xl/drawings/vmlDrawing1.vml"].clone();
    assert_eq!(
        note_box(&vml, 1),
        (
            "width:300pt;height:150pt".to_owned(),
            "1, 15, 0, 10, 7, 31, 10, 10".to_owned()
        )
    );
}

/// `workbook` saved, with `part` changed by `edit`, and opened again.
fn reopened_with(workbook: &Workbook, part: &str, edit: impl FnOnce(String) -> String) -> Workbook {
    let mut parts = package_parts(&workbook.to_bytes().unwrap());
    let text = String::from_utf8(parts[part].clone()).unwrap();
    parts.insert(part.to_owned(), edit(text).into_bytes());
    let entries: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    Workbook::from_bytes(&zip_of(&entries)).unwrap()
}

#[test]
fn a_note_box_takes_each_column_from_the_first_run_that_names_it() {
    let mut workbook = Workbook::new();
    let name = workbook.sheets().next().unwrap().name().to_owned();
    workbook
        .sheet_mut(&name)
        .unwrap()
        .add_note("A2", "Ann", "Runs out of order")
        .unwrap();
    // Out of order and overlapping, as a producer may write them: column E
    // is 20 characters (145 pixels) from the first run, B to J hidden by the
    // second.
    let mut workbook = reopened_with(&workbook, "xl/worksheets/sheet1.xml", |sheet| {
        sheet.replacen(
            "<sheetData",
            r#"<cols><col min="5" max="5" width="20.7109375" customWidth="1"/><col min="1" max="10" hidden="1"/></cols><sheetData"#,
            1,
        )
    });
    workbook
        .sheet_mut(&name)
        .unwrap()
        .set_note_size("A2", 96.0, 45.0)
        .unwrap();
    let vml = parts_of(&workbook)["xl/drawings/vmlDrawing1.vml"].clone();
    assert_eq!(note_box(&vml, 1).1, "1, 15, 0, 10, 4, 128, 3, 10");
}

#[test]
fn a_note_shape_whose_anchor_does_not_read_is_refused_and_left_as_it_was() {
    let mut workbook = Workbook::new();
    let name = workbook.sheets().next().unwrap().name().to_owned();
    workbook
        .sheet_mut(&name)
        .unwrap()
        .add_note("A2", "Ann", "Broken anchor")
        .unwrap();
    let mut workbook = reopened_with(&workbook, "xl/drawings/vmlDrawing1.vml", |vml| {
        let start = vml.find("<x:Anchor>").unwrap() + "<x:Anchor>".len();
        let end = vml.find("</x:Anchor>").unwrap();
        format!("{}{}", &vml[..start], &vml[end..])
    });
    let before = parts_of(&workbook)["xl/drawings/vmlDrawing1.vml"].clone();
    let error = workbook
        .sheet_mut(&name)
        .unwrap()
        .set_note_size("A2", 300.0, 150.0)
        .unwrap_err()
        .to_string();
    assert!(error.contains("not eight numbers"), "{error}");
    assert_eq!(parts_of(&workbook)["xl/drawings/vmlDrawing1.vml"], before);
}
