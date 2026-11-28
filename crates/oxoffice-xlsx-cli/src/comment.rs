//! `comment`: write a note or a comment thread (piece 6 of #724), and the
//! entries of the edit map that do the same.

use std::path::PathBuf;

use oxoffice_xlsx::{DateTime, DateValue, WorksheetMut};
use serde_json::{Map, Value, json};

use crate::layout::edit_sheet;
use crate::{OutputArgs, Result};

/// The author a comment has when none is given.
pub(crate) const DEFAULT_AUTHOR: &str = "oxoffice";

/// What a comment command or map entry does to a cell.
#[derive(Debug, PartialEq)]
pub(crate) enum CommentOp {
    Note {
        author: String,
        text: String,
    },
    Thread {
        author: String,
        text: String,
        at: Option<DateTime>,
    },
    Reply {
        author: String,
        text: String,
        at: Option<DateTime>,
    },
    Edit(String),
    Resolve(bool),
    Remove,
    RemoveReply(usize),
}

/// The date and time `--at` writes, `2026-11-23 09:10` or `2026-11-23T09:10:00`.
pub(crate) fn parse_at(text: &str) -> std::result::Result<DateTime, String> {
    match DateValue::parse(text) {
        Some(DateValue::DateTime(at)) => Ok(at),
        Some(DateValue::Date { year, month, day }) => Ok(DateTime {
            year,
            month,
            day,
            hour: 0,
            minute: 0,
            second: 0,
            millisecond: 0,
        }),
        _ => Err(format!(
            "at is YYYY-MM-DD with a time HH:MM[:SS] after a space or a T, not {text:?}"
        )),
    }
}

impl CommentOp {
    pub(crate) fn apply(
        &self,
        cell: &str,
        sheet: &mut WorksheetMut<'_>,
    ) -> oxoffice_xlsx::Result<()> {
        match self {
            CommentOp::Note { author, text } => sheet.add_note(cell, author, text),
            CommentOp::Thread { author, text, at } => sheet.add_thread(cell, author, text, *at),
            CommentOp::Reply { author, text, at } => sheet.reply(cell, author, text, *at),
            CommentOp::Edit(text) => sheet.edit_comment(cell, text),
            CommentOp::Resolve(resolved) => sheet.resolve(cell, *resolved),
            CommentOp::Remove => sheet.remove_comment(cell),
            CommentOp::RemoveReply(index) => sheet.remove_reply(cell, *index),
        }
    }
}

/// The keys of the edit map that start a comment entry.
pub(crate) const KEYS: [&str; 6] = [
    "comment",
    "reply",
    "edit_comment",
    "resolve",
    "remove_comment",
    "remove_reply",
];

fn text(entry: &Map<String, Value>, key: &str) -> std::result::Result<String, String> {
    match entry.get(key) {
        Some(Value::String(text)) => Ok(text.clone()),
        _ => Err(format!("{key} is a string")),
    }
}

/// The comment entry of the edit map, with the cell it is on.
pub(crate) fn parse(
    entry: &Map<String, Value>,
) -> std::result::Result<Option<(String, CommentOp)>, String> {
    let named: Vec<&str> = KEYS
        .into_iter()
        .filter(|key| entry.contains_key(*key))
        .collect();
    let key = match named.as_slice() {
        [] => return Ok(None),
        [one] => *one,
        several => {
            return Err(format!(
                "an entry does one thing, and this one has {}",
                several.join(" and ")
            ));
        }
    };
    let allowed: &[&str] = match key {
        "comment" => &["text", "author", "thread", "at"],
        "reply" => &["text", "author", "at"],
        "edit_comment" => &["text"],
        "resolve" => &["resolved"],
        "remove_reply" => &["index"],
        _ => &[],
    };
    if let Some(other) = entry
        .keys()
        .find(|k| *k != key && *k != "sheet" && !allowed.contains(&k.as_str()))
    {
        return Err(format!("{other} does not go with {key}"));
    }
    let author = || match entry.get("author") {
        None => Ok(DEFAULT_AUTHOR.to_owned()),
        Some(Value::String(author)) => Ok(author.clone()),
        Some(_) => Err("author is a string".to_owned()),
    };
    let at = || match entry.get("at") {
        None => Ok(None),
        Some(Value::String(at)) => parse_at(at).map(Some),
        Some(_) => Err("at is a string".to_owned()),
    };
    let operation = match key {
        "comment" => {
            let thread = match entry.get("thread") {
                None => false,
                Some(Value::Bool(flag)) => *flag,
                Some(_) => return Err("thread is true or false".to_owned()),
            };
            let (author, text) = (author()?, text(entry, "text")?);
            if thread {
                CommentOp::Thread {
                    author,
                    text,
                    at: at()?,
                }
            } else if entry.contains_key("at") {
                return Err("at goes with a thread: a note has no date".to_owned());
            } else {
                CommentOp::Note { author, text }
            }
        }
        "reply" => CommentOp::Reply {
            author: author()?,
            text: text(entry, "text")?,
            at: at()?,
        },
        "edit_comment" => CommentOp::Edit(text(entry, "text")?),
        "resolve" => CommentOp::Resolve(match entry.get("resolved") {
            None => true,
            Some(Value::Bool(flag)) => *flag,
            Some(_) => return Err("resolved is true or false".to_owned()),
        }),
        "remove_reply" => CommentOp::RemoveReply(
            entry
                .get("index")
                .and_then(Value::as_u64)
                .ok_or("index is a whole number, from 0")? as usize,
        ),
        _ => CommentOp::Remove,
    };
    Ok(Some((text(entry, key)?, operation)))
}

/// `comment FILE ACTION CELL [TEXT]`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run(
    file: PathBuf,
    action: &str,
    cell: &str,
    text: Option<String>,
    author: &str,
    sheet: Option<&str>,
    at: Option<&str>,
    output: OutputArgs,
) -> Result<()> {
    if at.is_some() && !matches!(action, "thread" | "reply") {
        return Err(format!("--at goes with thread and reply, not {action}").into());
    }
    if text.is_some() && matches!(action, "resolve" | "reopen" | "remove") {
        return Err(format!("{action} takes no text").into());
    }
    let at = at.map(parse_at).transpose()?;
    let need = |what: &str| -> Result<String> {
        text.clone()
            .ok_or_else(|| format!("{what} takes the text: comment FILE {action} CELL TEXT").into())
    };
    let operation = match action {
        "add" => CommentOp::Note {
            author: author.to_owned(),
            text: need("add")?,
        },
        "thread" => CommentOp::Thread {
            author: author.to_owned(),
            text: need("thread")?,
            at,
        },
        "reply" => CommentOp::Reply {
            author: author.to_owned(),
            text: need("reply")?,
            at,
        },
        "edit" => CommentOp::Edit(need("edit")?),
        "resolve" => CommentOp::Resolve(true),
        "reopen" => CommentOp::Resolve(false),
        "remove" => CommentOp::Remove,
        other => {
            return Err(format!(
                "{other:?} is not an action of comment: add (a note), thread, reply, edit, resolve, reopen or remove"
            )
            .into());
        }
    };
    edit_sheet(&file, sheet, output, |sheet, _, _| {
        operation.apply(cell, sheet)?;
        Ok(json!({"action": action, "cell": cell}))
    })
}
