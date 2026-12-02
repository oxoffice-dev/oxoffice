//! The comments of a sheet, read only: notes, and Excel 365's threaded
//! comments with their replies and authors.
//!
//! Notes come from the `comments` part related to the sheet (its VML
//! shapes are kept, not read); threads from `threadedComments`, named by
//! `persons/person.xml`. Excel writes a copy of each thread among the notes
//! for older versions, its author `tc={thread id}`: that copy is not listed
//! a second time. Google Sheets, when it saves an `.xlsx` it did not convert,
//! writes each thread as a note in a text form of its own: such a note is the
//! thread it says (`comments_google`). Comments are ordered by cell, row by
//! row; replies by date.

use std::collections::{HashMap, HashSet};

use oxoffice_xlsx_oxml::CellRef;
use oxoffice_xlsx_oxml::comments::{Note, Person, ThreadedComment};

use crate::comments_google;
use crate::{Error, Result};

/// A note or a comment thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommentKind {
    /// A legacy comment: one text, no replies.
    Note,
    /// A threaded comment, with its replies: one of Excel's, or a note in the
    /// text form Google Sheets saves a thread in.
    Thread,
}

impl CommentKind {
    /// `note` or `thread`.
    pub fn as_str(self) -> &'static str {
        match self {
            CommentKind::Note => "note",
            CommentKind::Thread => "thread",
        }
    }
}

/// A note or a thread on a cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment {
    pub address: CellRef,
    pub kind: CommentKind,
    /// The name of whoever wrote it; `None` when the file names nobody
    /// (the notes of a converted Google spreadsheet, a thread typed in Excel
    /// that Google Sheets saved).
    pub author: Option<String>,
    /// When it was written, ISO 8601 as stored: threads only.
    pub date: Option<String>,
    pub text: String,
    /// The thread is resolved; a note never is.
    pub resolved: bool,
    /// The replies of a thread, by date.
    pub replies: Vec<Reply>,
}

/// A reply in a thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub author: Option<String>,
    pub date: Option<String>,
    pub text: String,
}

/// The cell a comment of `part` is on.
fn address(part: &str, reference: &str) -> Result<CellRef> {
    CellRef::parse(reference).ok_or_else(|| Error::MalformedPart {
        part: part.to_owned(),
        message: format!("a comment is on `{reference}`, not a cell"),
    })
}

fn author(name: &str) -> Option<String> {
    (!name.is_empty()).then(|| name.to_owned())
}

/// The comments of a sheet from its notes and threads (each with the part
/// it was read from), threads named by `persons`. With `google`, a note in the
/// form Google Sheets saves a thread in is that thread; without, it is the
/// note Excel shows.
pub(crate) fn merge(
    notes: Option<(String, Vec<Note>)>,
    threads: Option<(String, Vec<ThreadedComment>)>,
    persons: &[Person],
    google: bool,
) -> Result<Vec<Comment>> {
    let mut comments = Vec::new();
    let mut thread_ids = HashSet::new();
    if let Some((part, threads)) = threads {
        // Ids are GUIDs, compared in any case.
        // The first person of an id names it.
        let mut names: HashMap<String, &str> = HashMap::new();
        for person in persons {
            names
                .entry(person.id.to_ascii_lowercase())
                .or_insert(person.display_name.as_str());
        }
        let person = |id: &Option<String>| {
            let id = id.as_deref()?.to_ascii_lowercase();
            names.get(&id).and_then(|name| author(name))
        };
        let mut replies: HashMap<String, Vec<&ThreadedComment>> = HashMap::new();
        for reply in &threads {
            if let Some(parent) = &reply.parent_id {
                replies
                    .entry(parent.to_ascii_lowercase())
                    .or_default()
                    .push(reply);
            }
        }
        for root in threads.iter().filter(|comment| comment.parent_id.is_none()) {
            let id = root.id.to_ascii_lowercase();
            let mut replies = replies.remove(&id).unwrap_or_default();
            replies.sort_by(|a, b| a.date.cmp(&b.date));
            comments.push(Comment {
                address: address(&part, &root.reference)?,
                kind: CommentKind::Thread,
                author: person(&root.person_id),
                date: root.date.clone(),
                text: root.text.clone(),
                resolved: root.done,
                replies: replies
                    .into_iter()
                    .map(|reply| Reply {
                        author: person(&reply.person_id),
                        date: reply.date.clone(),
                        text: reply.text.clone(),
                    })
                    .collect(),
            });
            thread_ids.insert(id);
        }
    }
    if let Some((part, notes)) = notes {
        for note in notes {
            let copy_of = note
                .author
                .strip_prefix("tc=")
                .map(|id| id.to_ascii_lowercase());
            if copy_of.is_some_and(|id| thread_ids.contains(&id)) {
                continue;
            }
            let address = address(&part, &note.reference)?;
            let thread = google
                .then(|| comments_google::thread(&note.text))
                .flatten()
                .map(Vec::into_iter);
            if let Some(mut entries) = thread
                && let Some(first) = entries.next()
            {
                comments.push(Comment {
                    address,
                    kind: CommentKind::Thread,
                    author: first.author,
                    date: first.date,
                    text: first.text,
                    resolved: false,
                    replies: entries
                        .map(|reply| Reply {
                            author: reply.author,
                            date: reply.date,
                            text: reply.text,
                        })
                        .collect(),
                });
                continue;
            }
            comments.push(Comment {
                address,
                kind: CommentKind::Note,
                author: author(&note.author),
                date: None,
                text: note.text,
                resolved: false,
                replies: Vec::new(),
            });
        }
    }
    comments.sort_by_key(|comment| comment.address);
    Ok(comments)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_person_of_an_id_names_the_threads() {
        let person = |id: &str, name: &str| Person {
            id: id.to_owned(),
            display_name: name.to_owned(),
        };
        let thread = ThreadedComment {
            reference: "B2".to_owned(),
            id: "{T1}".to_owned(),
            parent_id: None,
            person_id: Some("{abc}".to_owned()),
            date: None,
            done: false,
            text: "Check".to_owned(),
        };
        let comments = merge(
            None,
            Some((
                "xl/threadedComments/threadedComment1.xml".to_owned(),
                vec![thread],
            )),
            &[person("{ABC}", "Alice"), person("{abc}", "Bob")],
            true,
        )
        .unwrap();
        assert_eq!(comments[0].author.as_deref(), Some("Alice"));
    }
}
