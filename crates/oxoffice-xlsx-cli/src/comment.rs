//! `comment`: write a note or a comment thread (piece 6 of #724), and the
//! entries of the edit map that do the same.

use std::path::{Path, PathBuf};

use oxoffice_cli_support::ensure_output_paths_allowed;
use oxoffice_xlsx::{DateTime, DateValue, WorksheetMut};
use serde_json::{Map, Value, json};

use crate::layout::edit_sheet;
use crate::{Output, OutputArgs, Result};

/// The author a comment has when none is given.
pub(crate) const DEFAULT_AUTHOR: &str = "oxoffice";

/// What a comment command or map entry does to a cell.
#[derive(Debug, PartialEq)]
pub(crate) enum CommentOp {
    /// A note, its box `size` (width, height in points) when given.
    Note {
        author: String,
        text: String,
        size: Option<(f64, f64)>,
    },
    Thread {
        author: String,
        text: String,
        at: Option<DateTime>,
        size: Option<(f64, f64)>,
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
            CommentOp::Note { author, text, size } => {
                sheet.add_note(cell, author, text)?;
                size.map_or(Ok(()), |(width, height)| {
                    sheet.set_note_size(cell, width, height)
                })
            }
            CommentOp::Thread {
                author,
                text,
                at,
                size,
            } => {
                sheet.add_thread(cell, author, text, *at)?;
                size.map_or(Ok(()), |(width, height)| {
                    sheet.set_note_size(cell, width, height)
                })
            }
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
        "comment" => &["text", "author", "thread", "at", "width", "height"],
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
            let number = |key: &str| match entry.get(key) {
                None => Ok(None),
                Some(value) => value
                    .as_f64()
                    .map(Some)
                    .ok_or_else(|| format!("{key} is a number of points")),
            };
            let size = note_size(number("width")?, number("height")?)?;
            if thread {
                CommentOp::Thread {
                    author,
                    text,
                    at: at()?,
                    size,
                }
            } else if entry.contains_key("at") {
                return Err("at goes with a thread: a note has no date".to_owned());
            } else {
                CommentOp::Note { author, text, size }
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

/// The size of a note's box: a width and a height, or neither.
pub(crate) fn note_size(
    width: Option<f64>,
    height: Option<f64>,
) -> std::result::Result<Option<(f64, f64)>, String> {
    match (width, height) {
        (Some(width), Some(height)) => {
            oxoffice_xlsx::check_note_size(width, height).map_err(|error| error.to_string())?;
            Ok(Some((width, height)))
        }
        (None, None) => Ok(None),
        _ => Err("a note's box takes a width and a height, both in points".to_owned()),
    }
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
    size: (Option<f64>, Option<f64>),
    output: OutputArgs,
) -> Result<()> {
    if at.is_some() && !matches!(action, "thread" | "reply") {
        return Err(format!("--at goes with thread and reply, not {action}").into());
    }
    let size = note_size(size.0, size.1)?;
    if size.is_some() && !matches!(action, "add" | "thread") {
        return Err(format!("--width and --height go with add and thread, not {action}").into());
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
            size,
        },
        "thread" => CommentOp::Thread {
            author: author.to_owned(),
            text: need("thread")?,
            at,
            size,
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

/// `repair-threads FILE`.
pub(crate) fn repair(file: &Path, output: OutputArgs) -> Result<()> {
    let output: Output = output.into();
    ensure_output_paths_allowed(std::slice::from_ref(&output.path), file, output.force)?;
    let mut workbook = crate::open_workbook(file)?;
    let repaired = workbook.repair_threads()?;
    output.save(
        &mut workbook,
        "repair-threads",
        json!({"repaired": repaired}),
    )
}
