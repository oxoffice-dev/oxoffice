//! Renaming and removing a table, renaming and dropping one of its columns,
//! in structured references: `Expenses[Amount]`,
//! `Expenses[[#This Row],[Quantity]]`, `Expenses[[Date]:[Amount]]`,
//! `Expenses[#Totals]`.

use std::ops::Range;

use super::prefix::{Prefix, parse_prefix};

/// A structured reference token cut up: where its table name is and where
/// each column it names is, by range, with the column's name as written
/// without escapes.
struct Parts {
    table: Range<usize>,
    columns: Vec<(Range<usize>, String)>,
}

fn parts(token: &str) -> Option<Parts> {
    let start = match parse_prefix(token) {
        Some(Prefix::Sheets { end, .. }) => end,
        Some(Prefix::External) => return None,
        None => 0,
    };
    let open = start + token[start..].find('[')?;
    let table = start..open;
    let mut columns = Vec::new();
    // Items are the `[...]` inside, or the one text of `T[col]`.
    let inner = open + 1..token.len().checked_sub(1)?;
    if !token.ends_with(']') || inner.start > inner.end {
        return None;
    }
    let content = &token[inner.clone()];
    if content.starts_with('[') {
        let mut at = 0;
        while at < content.len() {
            match content.as_bytes()[at] {
                b'[' => {
                    let mut end = at + 1;
                    let mut text = String::new();
                    let mut chars = content[end..].char_indices();
                    let mut closed = None;
                    while let Some((index, c)) = chars.next() {
                        match c {
                            '\'' => {
                                if let Some((_, escaped)) = chars.next() {
                                    text.push(escaped);
                                }
                            }
                            ']' => {
                                closed = Some(end + index);
                                break;
                            }
                            c => text.push(c),
                        }
                    }
                    let close = closed?;
                    if !content[at + 1..close].starts_with('#') {
                        columns.push((inner.start + at + 1..inner.start + close, text));
                    }
                    end = close + 1;
                    at = end;
                }
                _ => at += 1,
            }
        }
    } else if !content.starts_with('#') && !content.is_empty() {
        let mut text = String::new();
        let mut chars = content.chars();
        while let Some(c) = chars.next() {
            if c == '\'' {
                if let Some(escaped) = chars.next() {
                    text.push(escaped);
                }
            } else {
                text.push(c);
            }
        }
        columns.push((inner.clone(), text));
    }
    Some(Parts { table, columns })
}

fn same(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

/// A column name as a structured reference writes it: `[`, `]`, `#` and
/// `'` take a `'` before them.
fn escape(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if matches!(c, '[' | ']' | '#' | '\'') {
            out.push('\'');
        }
        out.push(c);
    }
    out
}

pub(super) fn rename(source: &str, from: &str, to: &str) -> Option<String> {
    let parts = parts(source)?;
    same(&source[parts.table.clone()], from).then(|| {
        format!(
            "{}{to}{}",
            &source[..parts.table.start],
            &source[parts.table.end..]
        )
    })
}

pub(super) fn remove(source: &str, name: &str, lost: &mut usize) -> Option<String> {
    let parts = parts(source)?;
    same(&source[parts.table], name).then(|| {
        *lost += 1;
        "#REF!".to_owned()
    })
}

pub(super) fn rename_column(source: &str, table: &str, from: &str, to: &str) -> Option<String> {
    let parts = parts(source)?;
    if !same(&source[parts.table.clone()], table) {
        return None;
    }
    let mut out = source.to_owned();
    let mut changed = false;
    for (range, text) in parts.columns.iter().rev() {
        if same(text, from) {
            out.replace_range(range.clone(), &escape(to));
            changed = true;
        }
    }
    changed.then_some(out)
}

pub(super) fn delete_column(
    source: &str,
    table: &str,
    column: &str,
    lost: &mut usize,
) -> Option<String> {
    let parts = parts(source)?;
    (same(&source[parts.table.clone()], table)
        && parts.columns.iter().any(|(_, text)| same(text, column)))
    .then(|| {
        *lost += 1;
        "#REF!".to_owned()
    })
}
