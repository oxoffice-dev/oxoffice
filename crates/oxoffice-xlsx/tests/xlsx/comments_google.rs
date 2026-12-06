//! Threads that Google Sheets saved as notes in an `.xlsx` it did not
//! convert: read as the threads they were, and answered, edited and resolved
//! as threads of Excel whose copy Google reads. The parts are written by hand
//! after what Google saved (a file it saved holds the account of whoever did).

use std::collections::BTreeMap;

use oxoffice_xlsx::{CommentKind, DateTime, DiffOptions, Workbook, diff};

use crate::support::{corpus_bytes, package_parts, zip_of};

const HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;

/// `excel/review.xlsx` (notes on E5, G9 and A14) with the comments of Google:
/// a thread with a reply, a thread typed in a French Excel and answered in
/// Google, and an ordinary note with lines like theirs.
fn google_saved() -> Vec<u8> {
    let notes = [
        (
            "E5",
            0,
            "======\nID#doco.A\nJane Doe    (2026-12-02 09:10:00)\nIs the price right?\nIt looks high.\n------\nID#doco.B\nJohn Roe    (2026-12-02 09:20:00)\nYes",
        ),
        (
            "G9",
            0,
            "======\nID#doco.C\ntc={94CFD93F-3127-4648-97F1-7FC2760A76D5}    (2026-12-02 09:30:00)\n[Commentaire à thread]\n\nVotre version. En savoir plus\u{a0}: https://go.microsoft.com/fwlink/?linkid=870924\n\nCommentaire\u{a0}:\n    Typed in Excel\nRéponse\u{a0}:\n    Answered in Excel\n------\nID#doco.D\nJane Doe    (2026-12-02 09:40:00)\nAnswered in Google",
        ),
        ("A14", 1, "======\nStock\n------\nCount again"),
    ];
    let notes: String = notes
        .iter()
        .map(|(cell, author, text)| {
            format!(
                r#"<comment authorId="{author}" ref="{cell}"><text><t xml:space="preserve">{text}</t></text></comment>"#
            )
        })
        .collect();
    let comments = format!(
        r#"{HEAD}<comments xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:xr="http://schemas.microsoft.com/office/spreadsheetml/2014/revision"><authors><author></author><author>Jane Doe</author></authors><commentList>{notes}</commentList><extLst><ext uri="GoogleSheetsCustomDataVersion2"><go:sheetsCustomData xmlns:go="http://customooxmlschemas.google.com/" r:id="rId1" roundtripDataSignature="AMtx7mhAAAA=="/></ext></extLst></comments>"#
    );
    let relationships = format!(
        r#"{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://customschemas.google.com/relationships/workbookmetadata" Target="commentsmeta0"/></Relationships>"#
    );
    let mut parts = package_parts(&corpus_bytes("excel/review.xlsx"));
    let types = String::from_utf8(parts["[Content_Types].xml"].clone())
        .unwrap()
        .replace(
            "</Types>",
            r#"<Override ContentType="application/binary" PartName="/xl/commentsmeta0"/></Types>"#,
        );
    parts.insert("[Content_Types].xml".to_owned(), types.into_bytes());
    parts.insert("xl/comments1.xml".to_owned(), comments.into_bytes());
    parts.insert(
        "xl/_rels/comments1.xml.rels".to_owned(),
        relationships.into_bytes(),
    );
    parts.insert("xl/commentsmeta0".to_owned(), b"private".to_vec());
    let entries: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    zip_of(&entries)
}

fn open() -> Workbook {
    Workbook::from_bytes(&google_saved()).unwrap()
}

fn parts_of(workbook: &Workbook) -> BTreeMap<String, String> {
    package_parts(&workbook.to_bytes().unwrap())
        .into_iter()
        .map(|(name, bytes)| (name, String::from_utf8_lossy(&bytes).into_owned()))
        .collect()
}

/// A comment in one line, each reply after ` / `: `cell kind author date: text`.
fn lines(workbook: &Workbook) -> Vec<String> {
    let who = |author: &Option<String>, date: &Option<String>| {
        format!(
            "{} {}",
            author.as_deref().unwrap_or("-"),
            date.as_deref().map_or("-", |date| &date[11..19])
        )
    };
    let comments = workbook.sheet("Orders").unwrap().comments().unwrap();
    comments
        .iter()
        .map(|comment| {
            let mut line = format!(
                "{} {} {}{}: {}",
                comment.address,
                comment.kind.as_str(),
                who(&comment.author, &comment.date),
                if comment.resolved { " resolved" } else { "" },
                comment.text
            );
            for reply in &comment.replies {
                line.push_str(&format!(
                    " / {}: {}",
                    who(&reply.author, &reply.date),
                    reply.text
                ));
            }
            line
        })
        .collect()
}

fn at(hour: u32) -> Option<DateTime> {
    Some(DateTime {
        year: 2026,
        month: 12,
        day: 3,
        hour,
        minute: 0,
        second: 0,
        millisecond: 0,
    })
}

const E5: &str =
    "E5 thread Jane Doe 09:10:00: Is the price right?\nIt looks high. / John Roe 09:20:00: Yes";
const G9: &str = "G9 thread - 09:30:00: Typed in Excel / - -: Answered in Excel / Jane Doe 09:40:00: Answered in Google";
const A14: &str = "A14 note Jane Doe -: ======\nStock\n------\nCount again";

#[test]
fn notes_google_saved_read_as_the_threads_they_were() {
    assert_eq!(lines(&open()), [E5, G9, A14]);
}

#[test]
fn a_reply_makes_the_thread_one_of_excel_again_with_a_copy_google_reads() {
    let mut workbook = open();
    let mut ws = workbook.sheet_mut("Orders").unwrap();
    ws.reply("E5", "Ann", "Thanks", at(8)).unwrap();
    assert_eq!(
        lines(&workbook),
        [
            format!("{E5} / Ann 08:00:00: Thanks"),
            G9.to_owned(),
            A14.to_owned()
        ]
    );
    let parts = parts_of(&workbook);
    let threaded = &parts["xl/threadedComments/threadedComment1.xml"];
    assert_eq!(threaded.matches("<threadedComment ").count(), 3);
    assert_eq!(threaded.matches(" parentId=").count(), 2);
    assert!(threaded.contains(r#"ref="E5" dT="2026-12-02T09:10:00.00""#));
    let persons = &parts["xl/persons/person.xml"];
    for name in ["Jane Doe", "John Roe", "Ann"] {
        assert!(
            persons.contains(&format!("displayName=\"{name}\"")),
            "{name}"
        );
    }
    // Excel ties the note to the thread by its author and its uid.
    let id = &threaded[threaded.find(" id=\"{").unwrap() + 5..][..38];
    let comments = &parts["xl/comments1.xml"];
    assert!(comments.contains(&format!("<author>tc={id}</author>")));
    assert!(comments.contains(&format!(
        "<comment authorId=\"2\" ref=\"E5\" xr:uid=\"{id}\"><text><t xml:space=\"preserve\">======\nID#doco.A\nJane Doe    (2026-12-02 09:10:00)\nIs the price right?\nIt looks high.\n------\nID#doco.B\nJohn Roe    (2026-12-02 09:20:00)\nYes\n------\nAnn    (2026-12-03 08:00:00)\nThanks</t></text></comment>"
    )));
    // The comments nobody touched, and the shapes, are as Google wrote them.
    let before = parts_of(&open());
    let rest = |text: &str| {
        let (from, to) = ("<comment authorId=\"0\" ref=\"G9\"", "</commentList>");
        text[text.find(from).unwrap()..text.find(to).unwrap()].to_owned()
    };
    assert_eq!(rest(&before["xl/comments1.xml"]), rest(comments));
    assert_eq!(
        before["xl/drawings/vmlDrawing1.vml"],
        parts["xl/drawings/vmlDrawing1.vml"]
    );
}

#[test]
fn authors_google_lost_stay_unknown_when_the_thread_is_answered() {
    let mut workbook = open();
    let mut ws = workbook.sheet_mut("Orders").unwrap();
    ws.reply("G9", "Ann", "Thanks", at(8)).unwrap();
    assert_eq!(lines(&workbook)[1], format!("{G9} / Ann 08:00:00: Thanks"));
    let parts = parts_of(&workbook);
    let threaded = &parts["xl/threadedComments/threadedComment1.xml"];
    // Excel's form for nobody: without a personId it drops every thread.
    assert_eq!(
        threaded
            .matches(r#"personId="{00000000-0000-0000-0000-000000000000}""#)
            .count(),
        2
    );
    assert_eq!(threaded.matches(" personId=").count(), 4);
    assert_eq!(threaded.matches(" dT=").count(), 3);
    assert_eq!(
        parts["xl/persons/person.xml"].matches("<person ").count(),
        2
    );
    // And the copy, once Google has saved it as a plain note, says the same.
    let id = &threaded[threaded.find(" id=\"{").unwrap() + 5..][..38];
    assert!(parts["xl/comments1.xml"].contains(&format!(
        "======\nID#doco.C\ntc={id}    (2026-12-02 09:30:00)\nTyped in Excel\n------\ntc={id}    (2026-12-02 09:30:00)\nAnswered in Excel\n------\nID#doco.D\nJane Doe    (2026-12-02 09:40:00)\nAnswered in Google"
    )));
}

#[test]
fn a_google_thread_is_edited_resolved_shortened_and_removed() {
    let mut workbook = open();
    let mut ws = workbook.sheet_mut("Orders").unwrap();
    ws.edit_comment("E5", "Is it?").unwrap();
    ws.remove_reply("G9", 1).unwrap();
    assert_eq!(
        lines(&workbook),
        [
            "E5 thread Jane Doe 09:10:00: Is it? / John Roe 09:20:00: Yes",
            "G9 thread - 09:30:00: Typed in Excel / - -: Answered in Excel",
            A14,
        ]
    );
    let mut workbook = open();
    let mut ws = workbook.sheet_mut("Orders").unwrap();
    ws.resolve("E5", true).unwrap();
    ws.resolve("G9", true).unwrap();
    // The copy is the thread in Google's form, no longer Excel's notice.
    let comments = &parts_of(&workbook)["xl/comments1.xml"];
    assert!(!comments.contains("fwlink"), "{comments}");
    assert!(comments.contains("(2026-12-02 09:30:00)\nTyped in Excel\n------\ntc={"));
    let mut ws = workbook.sheet_mut("Orders").unwrap();
    ws.remove_comment("G9").unwrap();
    assert_eq!(
        lines(&workbook),
        [
            E5.replace("09:10:00:", "09:10:00 resolved:"),
            A14.to_owned()
        ]
    );
}

#[test]
fn a_note_like_the_form_stays_a_note_and_a_refusal_writes_nothing() {
    type Action = fn(&mut oxoffice_xlsx::WorksheetMut<'_>) -> oxoffice_xlsx::Result<()>;
    let before = parts_of(&open());
    let refused: [(Action, &str); 4] = [
        (|ws| ws.reply("A14", "Ann", "x", None), "holds a note"),
        (|ws| ws.remove_reply("E5", 1), "has 1 replies"),
        (|ws| ws.add_note("E5", "Ann", "x"), "threaded comment"),
        (|ws| ws.add_thread("G9", "Ann", "x", None), "already holds"),
    ];
    for (action, message) in refused {
        let mut workbook = open();
        let error = action(&mut workbook.sheet_mut("Orders").unwrap()).unwrap_err();
        assert!(error.to_string().contains(message), "{error}");
        assert_eq!(parts_of(&workbook), before, "{message}");
    }
    let mut workbook = open();
    let mut ws = workbook.sheet_mut("Orders").unwrap();
    ws.edit_comment("A14", "Count").unwrap();
    assert_eq!(lines(&workbook)[2], "A14 note Jane Doe -: Count");
}

#[test]
fn googles_private_part_goes_with_the_last_comment() {
    let private = |workbook: &Workbook| {
        let parts = parts_of(workbook);
        parts.contains_key("xl/commentsmeta0")
            || parts.contains_key("xl/_rels/comments1.xml.rels")
            || parts["[Content_Types].xml"].contains("commentsmeta0")
    };
    let mut workbook = open();
    let mut ws = workbook.sheet_mut("Orders").unwrap();
    ws.remove_comment("E5").unwrap();
    ws.remove_comment("G9").unwrap();
    assert!(private(&workbook));
    let mut ws = workbook.sheet_mut("Orders").unwrap();
    ws.remove_comment("A14").unwrap();
    assert!(!private(&workbook));

    let mut workbook = open();
    let mut ws = workbook.sheet_mut("Orders").unwrap();
    ws.delete_rows("1:20").unwrap();
    assert!(!private(&workbook));

    let mut workbook = open();
    workbook.add_sheet("Other").unwrap();
    workbook.remove_sheet("Orders").unwrap();
    assert!(!private(&workbook));
}

#[test]
fn a_save_by_google_alone_is_no_change_of_the_replies() {
    // The threads as Excel has them, with hundredths of a second and authors.
    let mut excel = Workbook::from_bytes(&corpus_bytes("excel/review.xlsx")).unwrap();
    let mut ws = excel.sheet_mut("Orders").unwrap();
    for cell in ["E5", "G9"] {
        ws.remove_comment(cell).unwrap();
    }
    let time = |hour, minute| {
        Some(DateTime {
            day: 2,
            minute,
            millisecond: 450,
            ..at(hour).unwrap()
        })
    };
    ws.add_thread(
        "E5",
        "Jane Doe",
        "Is the price right?\nIt looks high.",
        time(9, 10),
    )
    .unwrap();
    ws.reply("E5", "John Roe", "Yes", time(9, 20)).unwrap();
    ws.add_thread("G9", "John Roe", "Typed in Excel", time(7, 0))
        .unwrap();
    ws.reply("G9", "Jane Doe", "Answered in Excel", time(7, 10))
        .unwrap();
    let found = diff(&excel, &open(), &DiffOptions::default()).unwrap();
    let replies: Vec<_> = found
        .comments
        .iter()
        .filter(|change| change.address.to_string() != "A14")
        .map(|change| (change.kind.as_str(), change.new.as_deref()))
        .collect();
    assert_eq!(replies, [("reply_added", Some("Answered in Google"))]);
}

/// The comment changes between two versions of a thread on E5 whose replies
/// are `(author, date, text)`; `None` is what Google lost.
fn reply_changes(old: &[Said<'_>], new: &[Said<'_>]) -> Vec<String> {
    let version = |replies: &[Said<'_>]| {
        let mut text = "======\nJane Doe    (2026-12-02 09:00:00)\nPrice?".to_owned();
        for (author, minute, reply) in replies {
            let author = author.unwrap_or("tc={94CFD93F-3127-4648-97F1-7FC2760A76D5}");
            text.push_str(&format!(
                "\n------\n{author}    (2026-12-02 09:{minute}:00)\n{reply}"
            ));
        }
        let mut workbook = Workbook::new();
        let name = workbook.sheets().next().unwrap().name().to_owned();
        workbook
            .sheet_mut(&name)
            .unwrap()
            .add_note("E5", "x", &text)
            .unwrap();
        workbook
    };
    let found = diff(&version(old), &version(new), &DiffOptions::default()).unwrap();
    (found.comments.iter())
        .map(|change| {
            format!(
                "{} {} {}",
                change.kind.as_str(),
                change.author.as_deref().unwrap_or("-"),
                change.date.as_deref().map_or("-", |date| &date[14..16])
            )
        })
        .collect()
}

type Said<'a> = (Option<&'a str>, u32, &'a str);

#[test]
fn replies_with_the_same_text_are_told_apart_by_author_date_and_number() {
    let nobody = (None, 10, "OK");
    let jane = (Some("Jane Doe"), 10, "OK");
    // One old reply stands for one new reply, the one closest to it.
    assert_eq!(
        reply_changes(&[nobody], &[nobody, jane]),
        ["reply_added Jane Doe 10"]
    );
    assert_eq!(
        reply_changes(&[jane, nobody], &[nobody]),
        ["reply_removed Jane Doe 10"]
    );
    assert_eq!(reply_changes(&[nobody], &[jane]), [""; 0]);
    let john = (Some("John Roe"), 10, "OK");
    assert_eq!(
        reply_changes(&[jane], &[john]),
        ["reply_removed Jane Doe 10", "reply_added John Roe 10"]
    );
    let later = (Some("Jane Doe"), 20, "OK");
    assert_eq!(
        reply_changes(&[jane], &[later]),
        ["reply_removed Jane Doe 10", "reply_added Jane Doe 20"]
    );
}

#[test]
fn line_ends_that_google_changed_are_no_change() {
    let version = |end: &str| {
        let mut workbook = Workbook::new();
        let name = workbook.sheets().next().unwrap().name().to_owned();
        let mut ws = workbook.sheet_mut(&name).unwrap();
        ws.add_thread("B2", "Jane Doe", &format!("One{end}two"), at(8))
            .unwrap();
        ws.reply("B2", "John Roe", &format!("Three{end}four"), at(9))
            .unwrap();
        workbook
    };
    let found = diff(&version("\r\n"), &version("\n"), &DiffOptions::default()).unwrap();
    assert!(found.comments.is_empty(), "{:?}", found.comments);
}

#[test]
fn the_same_thread_taken_up_twice_has_an_id_of_its_own() {
    let text = "======\nJane Doe    (2026-12-02 09:00:00)\nPrice?";
    let mut workbook = open();
    let mut ws = workbook.sheet_mut("Orders").unwrap();
    for author in ["Ann", "Bob"] {
        ws.insert_rows("1:2").unwrap();
        ws.add_note("B2", "x", text).unwrap();
        ws.reply("B2", author, "OK", at(8)).unwrap();
    }
    ws.remove_comment("B2").unwrap();
    let expected = "B4 thread Jane Doe 09:00:00: Price? / Ann 08:00:00: OK";
    assert_eq!(lines(&workbook)[0], expected);

    let mut workbook = open();
    for _ in 0..2 {
        let mut ws = workbook.sheet_mut("Orders").unwrap();
        ws.insert_rows("1:2").unwrap();
        ws.add_note("B2", "x", text).unwrap();
        workbook.repair_threads().unwrap();
    }
    let mut ws = workbook.sheet_mut("Orders").unwrap();
    ws.reply("B2", "Bob", "OK", at(8)).unwrap();
    assert_eq!(lines(&workbook)[1], "B4 thread Jane Doe 09:00:00: Price?");
}

/// A workbook with a thread on E5 and two replies, the later one first in the
/// file, its parts changed by `change`.
fn threaded(change: impl Fn(&str, String) -> String) -> Workbook {
    let mut workbook = Workbook::from_bytes(&corpus_bytes("excel/review.xlsx")).unwrap();
    let mut ws = workbook.sheet_mut("Orders").unwrap();
    for cell in ["E5", "G9", "A14"] {
        ws.remove_comment(cell).unwrap();
    }
    ws.add_thread("E5", "Jane Doe", "Why?", at(8)).unwrap();
    ws.reply("E5", "John Roe", "Late", at(12)).unwrap();
    ws.reply("E5", "Ann", "Early", at(9)).unwrap();
    let mut parts = package_parts(&workbook.to_bytes().unwrap());
    for (name, bytes) in &mut parts {
        if name.contains("omment") && name.ends_with(".xml") {
            let text = String::from_utf8(bytes.clone()).unwrap();
            *bytes = change(name, text).into_bytes();
        }
    }
    let entries: Vec<(&str, &[u8])> = (parts.iter())
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    Workbook::from_bytes(&zip_of(&entries)).unwrap()
}

#[test]
fn replies_are_numbered_by_date_whatever_their_order_in_the_file() {
    let mut workbook = threaded(|_, text| text);
    let mut ws = workbook.sheet_mut("Orders").unwrap();
    ws.remove_reply("E5", 0).unwrap();
    let left = "E5 thread Jane Doe 08:00:00: Why? / John Roe 12:00:00: Late";
    assert_eq!(lines(&workbook), [left]);
}

#[test]
fn a_copy_is_found_by_its_author_or_its_uid_in_any_case() {
    // The id of the thread in the copy: `{...}` after `tc=` and after `xr:uid="`.
    let after = |text: &str, before: &str| {
        let start = text.find(before).unwrap() + before.len();
        text[start..start + 38].to_owned()
    };
    for by_author in [true, false] {
        let mut workbook = threaded(|name, text| {
            if !name.starts_with("xl/comments") {
                return text;
            }
            let id = after(&text, "xr:uid=\"");
            assert_eq!(id, after(&text, "<author>tc="));
            let (uid, author) = (format!(" xr:uid=\"{id}\""), format!("<author>tc={id}"));
            if by_author {
                text.replace(&uid, "")
                    .replace(&author, &author.to_lowercase())
            } else {
                text.replace(&uid, &uid.to_lowercase())
                    .replace(&author, "<author>Ann")
            }
        });
        let mut ws = workbook.sheet_mut("Orders").unwrap();
        ws.reply("E5", "Bob", "Thanks", at(13)).unwrap();
        let comments = &parts_of(&workbook)["xl/comments1.xml"];
        assert_eq!(comments.matches("<comment ").count(), 1, "{comments}");
        assert!(comments.contains("Thanks"), "{comments}");
    }
}

#[test]
fn repair_settles_on_threads_that_share_an_id_or_lost_their_first_comment() {
    // The same thread written twice, on two cells.
    let mut workbook = threaded(|name, text| {
        if name.starts_with("xl/comments") {
            return text;
        }
        let start = text.find("<threadedComment ").unwrap();
        let end = text.find("</threadedComment>").unwrap() + "</threadedComment>".len();
        let second = text[start..end]
            .replace("\"E5\"", "\"G9\"")
            .replace("Why?", "Other");
        text.replace(
            "</ThreadedComments>",
            &format!("{second}</ThreadedComments>"),
        )
    });
    assert_eq!(workbook.repair_threads().unwrap(), 0);
    let comments = &parts_of(&workbook)["xl/comments1.xml"];
    assert!(comments.contains("Why?") && !comments.contains("Other"));

    // Replies without their thread, and a note Google saved a thread in.
    let mut workbook = threaded(|name, text| {
        if name.starts_with("xl/comments") {
            return text;
        }
        let start = text.find("<threadedComment ").unwrap();
        let end = text.find("</threadedComment>").unwrap() + "</threadedComment>".len();
        text.replace(&text[start..end], "")
    });
    assert_eq!(workbook.repair_threads().unwrap(), 1);
    assert_eq!(workbook.repair_threads().unwrap(), 0);
}

#[test]
fn notes_whose_author_the_part_does_not_list_stay_theirs() {
    let saved = package_parts(&google_saved());
    let comments = String::from_utf8(saved["xl/comments1.xml"].clone()).unwrap();
    let authors = "<authors><author></author><author>Jane Doe</author></authors>";
    // No list at all, and one that is too short.
    for fewer in ["", "<authors><author></author></authors>"] {
        let open = || {
            let mut parts = saved.clone();
            let without = comments.replace(authors, fewer);
            assert_ne!(comments, without);
            parts.insert("xl/comments1.xml".to_owned(), without.into_bytes());
            let entries: Vec<(&str, &[u8])> = (parts.iter())
                .map(|(name, data)| (name.as_str(), data.as_slice()))
                .collect();
            Workbook::from_bytes(&zip_of(&entries)).unwrap()
        };
        let note = A14.replace("Jane Doe", "-");
        let answer = " / Ann 08:00:00: Thanks";
        for (cell, expected) in [
            ("E5", [format!("{E5}{answer}"), G9.to_owned(), note.clone()]),
            ("G9", [E5.to_owned(), format!("{G9}{answer}"), note.clone()]),
        ] {
            let mut workbook = open();
            let mut ws = workbook.sheet_mut("Orders").unwrap();
            ws.reply(cell, "Ann", "Thanks", at(8)).unwrap();
            assert_eq!(lines(&workbook), expected);
        }
        let mut workbook = open();
        assert_eq!(workbook.repair_threads().unwrap(), 2);
        assert_eq!(lines(&workbook), [E5, G9, note.as_str()]);
        let mut workbook = open();
        let mut ws = workbook.sheet_mut("Orders").unwrap();
        ws.add_note("A1", "Ann", "New").unwrap();
        assert_eq!(lines(&workbook), ["A1 note Ann -: New", E5, G9, &note]);
    }
}

#[test]
fn repair_makes_every_thread_google_saved_one_of_excel_again() {
    let mut workbook = open();
    assert_eq!(workbook.repair_threads().unwrap(), 2);
    assert_eq!(lines(&workbook), [E5, G9, A14]);
    let parts = parts_of(&workbook);
    let threaded = &parts["xl/threadedComments/threadedComment1.xml"];
    assert_eq!(threaded.matches("<threadedComment ").count(), 5);
    let comments = &parts["xl/comments1.xml"];
    assert!(!comments.contains("fwlink"), "{comments}");
    // The note is as it was.
    let before = &parts_of(&open())["xl/comments1.xml"];
    let note = &before[before.find(r#"<comment authorId="1" ref="A14""#).unwrap()..];
    assert!(comments.contains(&note[..note.find("</comment>").unwrap()]));
    // And nothing is left to do.
    assert_eq!(workbook.repair_threads().unwrap(), 0);
    assert_eq!(parts_of(&workbook), parts);
}

#[test]
fn repair_writes_the_copies_excel_put_its_notice_in_and_nothing_else() {
    let mut workbook = Workbook::from_bytes(&corpus_bytes("excel/threads.xlsx")).unwrap();
    let threads = |workbook: &Workbook| {
        (workbook.sheets())
            .flat_map(|sheet| sheet.comments().unwrap())
            .collect::<Vec<_>>()
    };
    let (read, before) = (threads(&workbook), parts_of(&workbook));
    let count = (read.iter())
        .filter(|comment| comment.kind == CommentKind::Thread)
        .count();
    assert!(count > 1);
    assert_eq!(workbook.repair_threads().unwrap(), count);
    assert_eq!(threads(&workbook), read);
    let after = parts_of(&workbook);
    // The workbook also asks for a calculation, as after any edit.
    let changed: Vec<&String> = (before.keys())
        .filter(|name| {
            ["drawing", "omment", "persons", "sheets/"]
                .iter()
                .any(|part| name.contains(part))
        })
        .filter(|name| before.get(*name) != after.get(*name))
        .collect();
    assert_eq!(changed, ["xl/comments1.xml"]);
    assert!(!after["xl/comments1.xml"].contains("fwlink"));
    assert_eq!(after["xl/comments1.xml"].matches("======\n").count(), count);
}

#[test]
fn repair_gives_a_thread_its_copy_back_but_not_beside_another_note() {
    let threads = |cells: [&str; 3]| {
        let mut workbook = Workbook::new();
        let name = workbook.sheets().next().unwrap().name().to_owned();
        let mut ws = workbook.sheet_mut(&name).unwrap();
        for cell in cells {
            ws.add_thread(cell, "Jane Doe", "Why?", at(8)).unwrap();
        }
        package_parts(&workbook.to_bytes().unwrap())
    };
    let mut parts = threads(["B2", "C3", "D4"]);
    let comments = String::from_utf8(parts["xl/comments1.xml"].clone()).unwrap();
    // B2 has no copy, C3 a note of somebody's, D4 a copy that says less.
    let copy = |cell: &str| {
        let start = comments.find(&format!("<comment ref=\"{cell}\"")).unwrap();
        let end = start + comments[start..].find("</comment>").unwrap() + "</comment>".len();
        comments[start..end].to_owned()
    };
    let note = r#"<comment ref="C3" authorId="0" shapeId="0"><text><t>Mine</t></text></comment>"#;
    let changed = (comments.replace(&copy("B2"), ""))
        .replace(&copy("C3"), note)
        .replace(&copy("D4"), &copy("D4").replace("Why?", "Old"))
        .replacen("<author>tc={", "<author>Ann {", 1);
    parts.insert("xl/comments1.xml".to_owned(), changed.into_bytes());
    let entries: Vec<(&str, &[u8])> = (parts.iter())
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    let mut workbook = Workbook::from_bytes(&zip_of(&entries)).unwrap();
    assert_eq!(workbook.repair_threads().unwrap(), 2);
    let comments = &parts_of(&workbook)["xl/comments1.xml"];
    assert_eq!(comments.matches("<comment ").count(), 3, "{comments}");
    assert!(comments.contains(note), "{comments}");
    let written = "======\nJane Doe    (2026-12-03 08:00:00)\nWhy?";
    assert_eq!(comments.matches(written).count(), 2, "{comments}");
    assert_eq!(workbook.repair_threads().unwrap(), 0);
}

#[test]
fn repair_covers_every_sheet_or_changes_nothing() {
    let text = "======\nJane Doe    (2026-12-02 09:00:00)\nPrice?";
    let mut workbook = Workbook::new();
    workbook.add_sheet("Other").unwrap();
    let names: Vec<String> = (workbook.sheets())
        .map(|sheet| sheet.name().to_owned())
        .collect();
    for name in &names {
        let mut ws = workbook.sheet_mut(name).unwrap();
        ws.add_note("B2", "x", text).unwrap();
    }
    let saved = package_parts(&workbook.to_bytes().unwrap());
    assert_eq!(workbook.repair_threads().unwrap(), 2);
    let parts = parts_of(&workbook);
    assert!(parts.contains_key("xl/threadedComments/threadedComment2.xml"));
    // One person for both.
    let persons = &parts["xl/persons/person.xml"];
    assert_eq!(persons.matches("<person ").count(), 1);

    let mut broken = saved;
    broken.insert("xl/comments2.xml".to_owned(), b"<comments".to_vec());
    let entries: Vec<(&str, &[u8])> = (broken.iter())
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    let mut workbook = Workbook::from_bytes(&zip_of(&entries)).unwrap();
    let before = parts_of(&workbook);
    workbook.repair_threads().unwrap_err();
    assert_eq!(parts_of(&workbook), before);
}

#[test]
fn googles_threads_follow_their_cells_and_keep_the_ids_google_knows_them_by() {
    let mut workbook = open();
    let mut ws = workbook.sheet_mut("Orders").unwrap();
    ws.insert_rows("1:2").unwrap();
    ws.insert_columns("A").unwrap();
    ws.delete_rows("16").unwrap();
    assert_eq!(
        lines(&workbook),
        [E5.replacen("E5", "F7", 1), G9.replacen("G9", "H11", 1)]
    );
    let comments = &parts_of(&workbook)["xl/comments1.xml"];
    for id in ["doco.A", "doco.B", "doco.C", "doco.D"] {
        assert!(comments.contains(&format!("ID#{id}\n")), "{id}");
    }
}

#[test]
fn the_threads_a_repair_would_change_are_counted_without_changing_anything() {
    let mut damaged = threaded(|name, text| {
        if name.starts_with("xl/comments") {
            return text;
        }
        let start = text.find("<threadedComment ").unwrap();
        let end = text.find("</threadedComment>").unwrap() + "</threadedComment>".len();
        text.replace(&text[start..end], "")
    });
    let before = damaged.to_bytes().unwrap();
    assert_eq!(damaged.threads_needing_repair().unwrap(), 1);
    assert_eq!(
        damaged.to_bytes().unwrap(),
        before,
        "a count changes nothing"
    );
    assert_eq!(damaged.repair_threads().unwrap(), 1);
    assert_eq!(damaged.threads_needing_repair().unwrap(), 0);
    assert_eq!(Workbook::new().threads_needing_repair().unwrap(), 0);
}
