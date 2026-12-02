//! The text Google Sheets writes a comment thread in: what it saves in the
//! notes of an `.xlsx` it did not convert, and what it reads a note as a
//! thread from.
//!
//! ```text
//! ======
//! ID#doco.<id>
//! Jane Doe    (2026-12-02 15:15:40)
//! Hello from a thread
//! ------
//! ID#doco.<id>
//! John Roe    (2026-12-02 15:21:55)
//! Hello from a reply
//! ```
//!
//! The `ID#` lines are optional and the dates UTC. oxoffice writes the note
//! copy of a thread in this form (Google ignores `threadedComments`), and
//! reads a note in this form as the thread it was. Google's form is documented
//! nowhere we found; what is here was seen in files it saved (#878):
//!
//! - it cuts a text at every line of six dashes or six equals signs, whatever
//!   follows, but not when a space comes before them: the writer puts one, the
//!   reader takes it off;
//! - it reads a date at the first bracket of its line: a name with brackets
//!   loses its date. The writer gives a name look-alikes of them, the reader
//!   gives them back;
//! - several threads on one cell are written one after the other, each with
//!   its `======`, the newest first.

use crate::comments_write::days_in;

const OPENING: &str = "======";
const REPLY: &str = "------";
/// What a bracket in a name is written as: ornaments that names do not have.
const BRACKETS: [(char, char); 2] = [('(', '\u{2768}'), (')', '\u{2769}')];
/// What is between a name and its date.
const GAP: &str = "    ";
/// What a name starts with that is the id of a thread: nobody's. Google
/// takes it from the author of an Excel copy.
const THREAD_ID: &str = "tc=";
/// The address in the notice Excel writes in the copy of a thread, the same in
/// every language.
const NOTICE_LINK: &str = "https://go.microsoft.com/fwlink/?linkid=870924";
/// What Excel writes in the copy of a thread in each of its languages: the
/// title, the labels of the comment and of a reply, and whether the text of a
/// reply is indented. Read from a file Excel for Mac 16.115 saved in each; a
/// no-break space is a space here.
const LANGUAGES: [(&str, &str, &str, bool); 28] = [
    ("[Threaded comment]", "Comment:", "Reply:", true),
    ("[Commentaire à thread]", "Commentaire :", "Réponse :", true),
    (
        "[Commentaire lié à un fil de discussion]",
        "Commentaire :",
        "Réponse :",
        true,
    ),
    ("[Kommentarthread]", "Kommentar:", "Antwort:", true),
    ("[Comentario encadenado]", "Comentario:", "Respuesta:", true),
    ("[Commento in thread]", "Commento:", "Rispondi:", false),
    ("[Comentário encadeado]", "Comentário:", "Responder:", true),
    ("[Comentário por tópicos]", "Comentário:", "Resposta:", true),
    ("[Opmerkingenthread]", "Opmerking:", "Beantwoorden:", true),
    ("[Trådet kommentar]", "Kommentar:", "Besvar:", true),
    ("[Kommentartråd]", "Kommentar:", "Svar:", true),
    ("[Trådad kommentar]", "Kommentar:", "Svar:", true),
    ("[Kommenttiketju]", "Kommentti:", "Vastaus:", true),
    (
        "[Komentarz podzielony na wątki]",
        "Komentarz:",
        "Odpowiedź:",
        true,
    ),
    ("[Komentář ve vlákně]", "Komentář:", "Odpověď:", true),
    ("[Zreťazený komentár]", "Komentár:", "Odpovedať:", true),
    (
        "[Témakörökbe rendezett megjegyzés]",
        "Megjegyzés:",
        "Válasz:",
        true,
    ),
    ("[Σχόλιο σε νήμα]", "Σχόλιο:", "Απάντηση:", true),
    ("[Цепочка примечаний]", "Комментарий:", "Ответить:", true),
    ("[Yorum yazışması]", "Açıklama:", "Yanıtla:", true),
    ("[تعليق مترابط]", "التعليق:", "الرد:", true),
    ("[הערה משורשרת]", "הערה:", "תשובה:", true),
    ("[ข้อคิดเห็นแบบเธรด]", "ข้อคิดเห็น:", "ตอบกลับ:", true),
    ("[Komentar beralur]", "Komentar:", "Balas:", false),
    ("[スレッド化されたコメント]", "コメント:", "返信:", false),
    ("[스레드 댓글]", "댓글:", "답글:", true),
    ("[线程批注]", "注释:", "答复:", true),
    ("[對話串註解]", "註解:", "回覆:", true),
];
/// The date of an entry when neither it nor one before it has one.
const NO_DATE: &str = "1970-01-01T00:00:00.00";

/// A comment of a thread: its first one or a reply.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Entry {
    /// Google's id for it, without `ID#`.
    pub(crate) id: Option<String>,
    /// `None` when the file says nobody.
    pub(crate) author: Option<String>,
    /// As `dT` is written: `2026-12-02T15:15:40.00`.
    pub(crate) date: Option<String>,
    pub(crate) text: String,
}

/// A date to the second, the only part the form keeps.
pub(crate) fn to_the_second(date: &str) -> &str {
    date.get(..19).unwrap_or(date)
}

/// `2026-12-02 15:15:40` as `dT` is written, when it is a date and a time.
fn stored_date(shown: &str) -> Option<String> {
    let bytes = shown.as_bytes();
    let shape = b"0000-00-00 00:00:00";
    let fits = bytes.len() == shape.len()
        && bytes.iter().zip(shape).all(|(byte, shape)| match shape {
            b'0' => byte.is_ascii_digit(),
            _ => byte == shape,
        });
    if !fits {
        return None;
    }
    let number = |range: std::ops::Range<usize>| shown[range].parse::<u32>().unwrap_or(u32::MAX);
    let (year, month) = (number(0..4), number(5..7));
    let valid = year >= 1
        && (1..=12).contains(&month)
        && (1..=days_in(year as i32, month)).contains(&number(8..10))
        && number(11..13) < 24
        && number(14..16) < 60
        && number(17..19) < 60;
    valid.then(|| format!("{}T{}.00", &shown[..10], &shown[11..]))
}

/// The name and the date of a line that has both.
fn header(line: &str) -> Option<(&str, String)> {
    let (name, date) = line.strip_suffix(')')?.rsplit_once('(')?;
    Some((name.strip_suffix(GAP)?, stored_date(date)?))
}

/// Whether Google would take the line, without its spaces, for a separator.
fn is_rule(line: &str) -> bool {
    [OPENING, REPLY].contains(&line.trim_matches(' '))
}

/// A text with the line ends of the form, whatever wrote it.
pub(crate) fn unix_lines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// A text as a copy has it: no line of it separates two comments.
fn guarded(text: &str) -> String {
    let lines: Vec<String> = unix_lines(text)
        .split('\n')
        .map(|line| {
            let space = if is_rule(line) { " " } else { "" };
            format!("{space}{line}")
        })
        .collect();
    lines.join("\n")
}

/// The text `lines` of a copy say.
fn unguarded(lines: &[&str]) -> String {
    let lines: Vec<&str> = lines
        .iter()
        .map(|line| {
            line.strip_prefix(' ')
                .filter(|_| is_rule(line))
                .unwrap_or(line)
        })
        .collect();
    lines.join("\n")
}

/// An entry that starts at `at`, without its text, and the line after its
/// name.
fn entry_at(lines: &[&str], at: usize) -> Option<(Entry, usize)> {
    // A line with a date is the name, whatever it starts with.
    let line = lines.get(at)?;
    let id = line.strip_prefix("ID#").filter(|_| header(line).is_none());
    let at = at + usize::from(id.is_some());
    let (name, date) = header(lines.get(at)?)?;
    let name = BRACKETS
        .iter()
        .fold(name.to_owned(), |name, (bracket, written)| {
            name.replace(*written, &bracket.to_string())
        });
    let entry = Entry {
        id: id.map(str::to_owned),
        author: (!name.is_empty() && !name.starts_with(THREAD_ID)).then_some(name),
        date: Some(date),
        text: String::new(),
    };
    Some((entry, at + 1))
}

/// The entries of a text in Google's form, as written, thread by thread;
/// `None` for any other text.
fn threads(text: &str) -> Option<Vec<Vec<Entry>>> {
    let text = unix_lines(text);
    let lines: Vec<&str> = text.split('\n').collect();
    if lines[0] != OPENING {
        return None;
    }
    let (mut entry, mut start) = entry_at(&lines, 1)?;
    let mut found = vec![Vec::new()];
    let mut at = start;
    while at < lines.len() {
        // A line of dashes no name and date come after is a line of the text.
        if [OPENING, REPLY].contains(&lines[at])
            && let Some((next, next_start)) = entry_at(&lines, at + 1)
        {
            entry.text = unguarded(&lines[start..at]);
            found.last_mut()?.push(std::mem::replace(&mut entry, next));
            if lines[at] == OPENING {
                found.push(Vec::new());
            }
            start = next_start;
            at = start;
        } else {
            at += 1;
        }
    }
    entry.text = unguarded(&lines[start.min(lines.len())..]);
    found.last_mut()?.push(entry);
    Some(found)
}

/// The text of the comments in the notice Excel writes in the copy of a
/// thread, the first one first; `None` for any other text.
///
/// The notice is in the language of the Excel that saved it: it is known by
/// its link. Each comment follows a label on its own line, its first line
/// indented in most languages (four spaces by Excel, a tab by Google). In a
/// language whose labels are not known, nothing says which line is a label:
/// the replies stay in the text of the first comment.
fn notice_comments(text: &str) -> Option<Vec<String>> {
    let lines: Vec<&str> = text.split('\n').collect();
    if !lines[0].starts_with('[') {
        return None;
    }
    let notice = lines.iter().position(|line| line.contains(NOTICE_LINK))?;
    let indented = |line: &str| {
        line.strip_prefix(GAP)
            .or_else(|| line.strip_prefix('\t'))
            .map(str::to_owned)
    };
    // In one spacing: French puts a no-break space before the colon.
    let spaced = |line: &str| line.split_whitespace().collect::<Vec<_>>().join(" ");
    let first = (notice + 1..lines.len()).find(|at| !lines[*at].trim().is_empty())?;
    let (title, label) = (spaced(lines[0]), spaced(lines[first]));
    let text_after = lines.get(first + 1)?;
    // The language by its title, else by the label when only one reply goes
    // with it (another version of Excel may have another title).
    let by_title = LANGUAGES
        .iter()
        .find(|language| language.0 == title && language.1 == label);
    let language = by_title.or_else(|| {
        let mut same = LANGUAGES.iter().filter(|language| language.1 == label);
        let found = same.next()?;
        same.all(|other| other.2 == found.2).then_some(found)
    });
    if language.is_none() && !(label.ends_with([':', '\u{ff1a}']) && indented(text_after).is_some())
    {
        return None;
    }
    let mut starts = vec![first];
    if let Some((_, _, reply, reply_indented)) = language {
        // The line after a label is a text, whatever it says.
        let mut at = first + 2;
        while let Some(next) = lines.get(at + 1) {
            let label = !lines[at].starts_with([' ', '\t']) && spaced(lines[at]) == *reply;
            if label && (!reply_indented || indented(next).is_some()) {
                starts.push(at);
                at += 1;
            }
            at += 1;
        }
    }
    let ends = starts[1..].iter().copied().chain([lines.len()]);
    Some(
        starts
            .iter()
            .zip(ends)
            .map(|(start, end)| {
                let text = lines[start + 1];
                let mut comment = indented(text).unwrap_or_else(|| text.to_owned());
                for line in &lines[start + 2..end] {
                    comment.push('\n');
                    comment.push_str(line);
                }
                comment
            })
            .collect(),
    )
}

/// The thread a note in Google's form holds: its first comment, then its
/// replies by date. `None` when the note is not in that form.
///
/// A thread typed in Excel and saved by Google is one entry of nobody whose
/// text is Excel's notice: it is taken apart into its comments, whose authors
/// (and the dates of the replies) the file no longer has. Several threads on
/// the cell are one here, as Excel has one on a cell: the oldest, the comments
/// of the others its replies.
pub(crate) fn thread(text: &str) -> Option<Vec<Entry>> {
    let mut threads = threads(text)?;
    threads.sort_by(|a, b| a[0].date.cmp(&b[0].date));
    let mut thread = Vec::new();
    for entry in threads.into_iter().flatten() {
        let comments = match entry.author {
            None => notice_comments(&entry.text),
            Some(_) => None,
        };
        let Some(comments) = comments else {
            thread.push(entry);
            continue;
        };
        for (at, text) in comments.into_iter().enumerate() {
            thread.push(if at == 0 {
                Entry {
                    text,
                    ..entry.clone()
                }
            } else {
                Entry {
                    text,
                    ..Entry::default()
                }
            });
        }
    }
    thread[1..].sort_by(|a, b| a.date.cmp(&b.date));
    Some(thread)
}

/// Gives each entry the id the thread's copy `before` has for it.
pub(crate) fn keep_ids(entries: &mut [Entry], before: &str) {
    let mut known = thread(before).unwrap_or_default();
    for entry in entries {
        let same = known.iter().position(|old| {
            let second =
                |date: &Option<String>| date.as_deref().map(to_the_second).map(str::to_owned);
            old.id.is_some()
                && old.author == entry.author
                && second(&old.date) == second(&entry.date)
        });
        if let Some(at) = same {
            entry.id = known.remove(at).id;
        }
    }
}

/// The copy of the thread `id` in Google's form.
pub(crate) fn write(id: &str, entries: &[Entry]) -> String {
    let nobody = format!("{THREAD_ID}{id}");
    let mut text = OPENING.to_owned();
    let mut date = NO_DATE;
    for (at, entry) in entries.iter().enumerate() {
        if at > 0 {
            text.push('\n');
            text.push_str(REPLY);
        }
        if let Some(id) = &entry.id {
            text.push_str("\nID#");
            text.push_str(id);
        }
        // A date no header can hold is as none.
        date = entry
            .date
            .as_deref()
            .filter(|date| stored_date(&to_the_second(date).replace('T', " ")).is_some())
            .unwrap_or(date);
        let author = entry.author.as_deref().unwrap_or(&nobody);
        let author = BRACKETS.iter().fold(
            author.replace(['\r', '\n'], " "),
            |name, (bracket, written)| name.replace(*bracket, &written.to_string()),
        );
        text.push_str(&format!(
            "\n{author}{GAP}({})\n{}",
            to_the_second(date).replace('T', " "),
            guarded(&entry.text)
        ));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const DATE: &str = "2026-12-02T15:15:40.00";
    const ID: &str = "{6E2A9C41-7B3D-4F5E-9A0B-1C2D3E4F5A01}";

    fn entry(author: &str, date: &str, text: &str) -> Entry {
        Entry {
            id: None,
            author: (!author.is_empty()).then(|| author.to_owned()),
            date: (!date.is_empty()).then(|| date.to_owned()),
            text: text.to_owned(),
        }
    }

    #[test]
    fn a_thread_written_reads_back_whatever_its_texts_and_names() {
        let late = "2026-12-02T15:21:55.00";
        let threads = [
            vec![entry("Jane Doe", DATE, "Hello")],
            vec![
                entry("Jane Doe", DATE, "Line one\n\nLine three\n"),
                entry("John Roe", late, "  Reply\nin two lines"),
            ],
            vec![
                entry("Jane (QA) Doe", DATE, "Before\n------\nAfter\n======"),
                entry("John    (Roe)", late, "------\n ======\nID#x\n------ "),
            ],
            vec![entry(
                "Jane Doe",
                DATE,
                "See:\n------\nJohn Roe    (2026-12-02 09:15:00)\nquoted",
            )],
            vec![
                entry("", DATE, "Nobody's"),
                entry("John Roe", late, "Reply"),
            ],
            vec![
                entry("ID#7 Jane", DATE, "Hello"),
                entry("ID#8 John", late, "Reply"),
            ],
        ];
        for entries in threads {
            assert_eq!(thread(&write(ID, &entries)), Some(entries));
        }
    }

    #[test]
    fn a_line_of_dashes_is_text_whatever_the_line_ends() {
        let text = "a\n------\nJohn Roe    (2026-12-01 09:15:00)\nquoted";
        for end in ["\r\n", "\r"] {
            let written = write(ID, &[entry("Jane Doe", DATE, &text.replace('\n', end))]);
            assert_eq!(thread(&written), Some(vec![entry("Jane Doe", DATE, text)]));
        }
    }

    #[test]
    fn the_form_is_the_one_google_writes_with_the_ids_it_gave() {
        let before = "======\nID#doco.A\nJane Doe    (2026-12-02 15:15:40)\nHello\n------\nID#doco.B\nJohn Roe    (2026-12-02 15:21:55)\nReply";
        let mut entries = thread(before).unwrap();
        assert_eq!(entries[1].id.as_deref(), Some("doco.B"));
        assert_eq!(write(ID, &entries), before);
        // An entry keeps its id when its text changes or another one goes.
        for entry in &mut entries {
            entry.id = None;
        }
        entries.remove(0);
        entries[0].text = "Changed".to_owned();
        entries.push(entry("Jane Doe", "2026-12-03T08:00:00.12", "New"));
        // The same second as Jane's, but not hers.
        entries.push(entry("Ann", DATE, "At the same time"));
        keep_ids(&mut entries, before);
        assert_eq!(entries.pop().unwrap().id, None);
        assert_eq!(
            write(ID, &entries),
            "======\nID#doco.B\nJohn Roe    (2026-12-02 15:21:55)\nChanged\n------\nJane Doe    (2026-12-03 08:00:00)\nNew"
        );
    }

    #[test]
    fn a_comment_without_author_or_date_is_written_as_one_google_reads() {
        let entries = [
            entry("", "", "First"),
            entry("Jane\nDoe", DATE, "Second"),
            entry("John Roe", "noon", "Third"),
        ];
        assert_eq!(
            write(ID, &entries),
            format!(
                "======\ntc={ID}    (1970-01-01 00:00:00)\nFirst\n------\nJane Doe    (2026-12-02 15:15:40)\nSecond\n------\nJohn Roe    (2026-12-02 15:15:40)\nThird"
            )
        );
    }

    #[test]
    fn no_line_of_a_text_and_no_bracket_of_a_name_is_taken_for_googles_own() {
        let entries = [entry(
            "Jane (QA) Doe",
            DATE,
            "Before\n------\n ======\nAfter",
        )];
        assert_eq!(
            write(ID, &entries),
            "======\nJane \u{2768}QA\u{2769} Doe    (2026-12-02 15:15:40)\nBefore\n ------\n  ======\nAfter"
        );
        // Google itself writes the name as it is.
        let google = "======\nJane (QA) Doe    (2026-12-02 15:15:40)\nBefore\n------\nAfter";
        let expected = entry("Jane (QA) Doe", DATE, "Before\n------\nAfter");
        assert_eq!(thread(google), Some(vec![expected]));
    }

    #[test]
    fn several_threads_on_a_cell_are_one_that_starts_with_the_oldest() {
        let text = "======\nID#doco.B\nJohn Roe    (2026-12-02 15:21:55)\nNew\n======\nID#doco.A\nJane Doe    (2026-12-02 15:15:40)\nOld\n------\nJane Doe    (2026-12-02 16:00:00)\nLast";
        let read: Vec<String> = thread(text)
            .unwrap()
            .into_iter()
            .map(|entry| entry.text)
            .collect();
        assert_eq!(read, ["Old", "New", "Last"]);
    }

    #[test]
    fn a_note_that_only_looks_like_the_form_is_no_thread() {
        for text in [
            "",
            "======",
            "======\nTitle\n------\nBody",
            "======\nJane Doe (2026-12-02 15:15:40)\nthree spaces are missing",
            "======\nJane Doe    (2026-13-02 15:15:40)\nno such month",
            "======\nJane Doe    (2026-02-29 15:15:40)\nno such day",
            "======\nJane Doe    (0000-01-01 00:00:00)\nno such year",
            "======\nJane Doe    (2026-12-02)\nno time",
            "======\nID#doco.A\nJane Doe\nno date",
            "Jane Doe    (2026-12-02 15:15:40)\nno line before",
            "See\n======\nJane Doe    (2026-12-02 15:15:40)\ntext before",
            "====== \nJane Doe    (2026-12-02 15:15:40)\nnot the line",
        ] {
            assert_eq!(thread(text), None, "{text}");
        }
    }

    #[test]
    fn an_excel_thread_google_saved_is_taken_apart_without_its_authors() {
        let notice = |title: &str, body: &str| {
            format!("[{title}]\n\nA notice. {NOTICE_LINK}\n\n{body}").replace('\n', "\r\n")
        };
        let texts = |body: &str, title: &str| -> Vec<String> {
            let text = format!(
                "======\nID#doco.A\ntc={ID}    (2026-12-02 15:15:40)\n{}\n------\nID#doco.B\nJane Doe    (2026-12-02 15:21:55)\nFrom Google",
                notice(title, body)
            );
            let entries = thread(&text).unwrap();
            let last = entries.last().unwrap();
            assert_eq!(last.author.as_deref(), Some("Jane Doe"));
            assert_eq!(last.text, "From Google");
            assert_eq!(entries[0].date.as_deref(), Some(DATE));
            let recovered = &entries[..entries.len() - 1];
            assert!(recovered.iter().all(|entry| entry.author.is_none()));
            assert!(recovered[1..].iter().all(|entry| entry.date.is_none()));
            recovered.iter().map(|entry| entry.text.clone()).collect()
        };
        assert_eq!(
            texts(
                "Comment:\n    First\n\nNote:\n    indented\nReply:\n    One\nmore\nReply:\n    Two",
                "Threaded comment"
            ),
            ["First\n\nNote:\n    indented", "One\nmore", "Two"]
        );
        assert_eq!(
            texts(
                "Commentaire\u{a0}:\n    First\nRéponse\u{a0}:\n    One",
                "Commentaire à thread"
            ),
            ["First", "One"]
        );
        // Each language by its own labels; some do not indent every text.
        for (title, comment, reply, reply_indented) in LANGUAGES {
            let gap = if reply_indented { GAP } else { "" };
            let body = format!(
                "{comment}\n    First\nconfig:\n    key: 1\n{reply}\n{gap}One\n{reply}\n{gap}Two"
            );
            let title = title.trim_matches(['[', ']']);
            let expected = ["First\nconfig:\n    key: 1", "One", "Two"];
            assert_eq!(texts(&body, title), expected, "{title}");
        }
        assert_eq!(
            texts("Commento:\nFirst\nRispondi:\nOne", "Commento in thread"),
            ["First", "One"]
        );
        // Another title: the label says the language when it is of one only.
        assert_eq!(
            texts("Commento:\nFirst\nRispondi:\nOne", "x"),
            ["First", "One"]
        );
        // A text that is the label itself.
        assert_eq!(
            texts("コメント:\n    返信:\n返信:\n返信:\n返信:\nOne\n返信:", "x"),
            ["返信:", "返信:", "One\n返信:"]
        );
        assert_eq!(
            texts("Commento:\nRispondi:\nRispondi:\nRispondi:\nb", "x"),
            ["Rispondi:", "Rispondi:\nb"]
        );
        // A line like a label, where the text after one is indented.
        assert_eq!(texts("Comment:\n    a\nReply:\nb", "x"), ["a\nReply:\nb"]);
        // No guess otherwise: every line stays.
        for body in [
            "Kommentar:\n    First\nAntwort:\n    One",
            "Label:\n    First\nconfig:\n    key: 1",
        ] {
            let whole = body.split_once("\n    ").unwrap().1;
            assert_eq!(texts(body, "x"), [whole]);
        }
        // As Google writes the notice: no empty line, a tab.
        assert_eq!(
            texts("Comment:\n\tFirst\nReply:\n\tOne", "Threaded comment"),
            ["First", "One"]
        );
        // A text of nobody's that is no notice is the comment.
        let plain = format!("======\ntc={ID}    (2026-12-02 15:15:40)\nPlain");
        assert_eq!(thread(&plain), Some(vec![entry("", DATE, "Plain")]));
        // Nor is the notice somebody quotes.
        let quote = format!("[x]\n{NOTICE_LINK}\nComment:\n    First");
        let quoted = format!("======\nJane Doe    (2026-12-02 15:15:40)\n{quote}");
        assert_eq!(thread(&quoted), Some(vec![entry("Jane Doe", DATE, &quote)]));
    }
}
