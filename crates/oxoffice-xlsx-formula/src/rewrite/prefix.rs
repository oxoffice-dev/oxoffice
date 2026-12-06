//! The sheet prefix of a reference token: `Sheet1!`, `'Q1 data'!`,
//! `Jan:Dec!`, `'Jan 1:Dec 1'!`, `[1]Sheet1!` (external, never ours), and
//! how Excel quotes a sheet name.

use crate::lexer::{TokenKind, tokenize};
use crate::reference::{MAX_COLUMNS, MAX_ROWS, starts_with_ignore_case};

/// The prefix a token starts with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Prefix {
    /// Another workbook's: `[1]Sheet1!A1`.
    External,
    /// Sheets of this workbook; `end` is just after the `!`. `last` is the
    /// second sheet of a 3D span.
    Sheets {
        end: usize,
        first: String,
        last: Option<String>,
    },
}

/// The prefix of `token`, `None` when it has none (or only the `#REF!` of a
/// removed sheet).
pub(super) fn parse_prefix(token: &str) -> Option<Prefix> {
    if token.starts_with('[') {
        // `[1]Sheet1!A1` and `[1]!Name` belong to another workbook. A table
        // reference without its table (`[Amount]`) is no prefix at all.
        let close = token.find(']')?;
        return (token[close + 1..].contains('!') && !token[1..close].contains('['))
            .then_some(Prefix::External);
    }
    if starts_with_ignore_case(token, "#REF!") {
        return None;
    }
    let (end, text) = if token.starts_with('\'') {
        let mut at = 1;
        let mut text = String::new();
        loop {
            let found = token[at..].find('\'')?;
            text.push_str(&token[at..at + found]);
            at += found + 1;
            if token[at..].starts_with('\'') {
                text.push('\'');
                at += 1;
            } else {
                break;
            }
        }
        if !token[at..].starts_with('!') {
            return None;
        }
        (at + 1, text)
    } else {
        // Before any bracket: a column name may hold a `!`.
        let limit = token.find('[').unwrap_or(token.len());
        let bang = token[..limit].find('!')?;
        (bang + 1, token[..bang].to_owned())
    };
    if text.is_empty() {
        return None;
    }
    // A sheet name holds none of `[ ] \ /`: a prefix that does names another
    // workbook, as Excel displays a link (`'[1]Q1 data'!A1`,
    // `'C:\dir\[Book.xlsx]Sheet1'!A1`, `'C:\dir\Book.xlsx'!Rate`).
    if text.contains(['[', ']', '\\', '/']) {
        return Some(Prefix::External);
    }
    Some(match text.split_once(':') {
        Some((first, last)) => Prefix::Sheets {
            end,
            first: first.to_owned(),
            last: Some(last.to_owned()),
        },
        None => Prefix::Sheets {
            end,
            first: text,
            last: None,
        },
    })
}

/// The prefix `first!` or `first:last!`, quoted when Excel quotes it.
pub(super) fn format_prefix(first: &str, last: Option<&str>) -> String {
    match last {
        None => format!("{}!", quote_sheet_name(first)),
        Some(last) => {
            if needs_quotes(first) || needs_quotes(last) {
                format!(
                    "'{}:{}'!",
                    first.replace('\'', "''"),
                    last.replace('\'', "''")
                )
            } else {
                format!("{first}:{last}!")
            }
        }
    }
}

/// Whether a sheet name is written between quotes in a formula, as Excel
/// writes it (oracle Q20, 39 names): a name that does not start
/// with a letter or `_`, holds anything but letters, digits, `_` and `.`,
/// reads as a cell (`A1`, `Q1`) or a row-column address (`R`, `C`, `R1C1`),
/// or is `TRUE` or `FALSE`.
pub fn needs_quotes(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return true;
    };
    if !(first.is_alphabetic() || first == '_')
        || !name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.'))
    {
        return true;
    }
    name.eq_ignore_ascii_case("true")
        || name.eq_ignore_ascii_case("false")
        || is_a1_cell(name)
        || is_r1c1(name)
}

fn is_a1_cell(name: &str) -> bool {
    let letters = name.bytes().take_while(u8::is_ascii_alphabetic).count();
    let digits = &name[letters..];
    if !(1..=3).contains(&letters)
        || digits.is_empty()
        || digits.len() > 7
        || !digits.bytes().all(|byte| byte.is_ascii_digit())
    {
        return false;
    }
    let column = name[..letters].bytes().fold(0u32, |sum, byte| {
        sum * 26 + u32::from(byte.to_ascii_uppercase() - b'A') + 1
    });
    let row: u32 = digits.parse().unwrap_or(0);
    column <= MAX_COLUMNS && (1..=MAX_ROWS).contains(&row)
}

/// `R`, `C`, `RC`, `R1`, `C1`, `R1C1`, in any case: a row part and a column
/// part, each a letter and digits, one at least.
fn is_r1c1(name: &str) -> bool {
    let bytes = name.as_bytes();
    let mut at = 0;
    for letter in *b"rc" {
        if bytes
            .get(at)
            .is_some_and(|b| b.to_ascii_lowercase() == letter)
        {
            at += 1;
            while bytes.get(at).is_some_and(u8::is_ascii_digit) {
                at += 1;
            }
        }
    }
    at > 0 && at == bytes.len()
}

/// `name` as it is written before the `!`: between quotes (a quote doubled)
/// when [`needs_quotes`], as it is otherwise.
pub fn quote_sheet_name(name: &str) -> String {
    if needs_quotes(name) {
        format!("'{}'", name.replace('\'', "''"))
    } else {
        name.to_owned()
    }
}

/// The 3D spans a formula holds, as the names of their first and last
/// sheets (`Jan:Dec!B2` gives `("Jan", "Dec")`). A formula that cannot be
/// read has none.
pub fn sheet_spans(formula: &str) -> Vec<(String, String)> {
    let Ok(tokens) = tokenize(formula) else {
        return Vec::new();
    };
    tokens
        .iter()
        .filter(|token| token.kind == TokenKind::Reference)
        .filter_map(|token| match parse_prefix(&formula[token.span.clone()]) {
            Some(Prefix::Sheets {
                first,
                last: Some(last),
                ..
            }) => Some((first, last)),
            _ => None,
        })
        .collect()
}

/// The sheets of this workbook a formula names, with their prefix as written
/// (`Sheet1!A1`, `'Q1 data'!B2`, `Jan:Dec!B2`, `Budget!Totals`): each name
/// once per use, a 3D span giving both ends. A sheet of another workbook
/// (`[1]Sheet1!A1`, `'[1]Q1 data'!A1`, `'C:\dir\[Book.xlsx]Sheet1'!A1`) and
/// a removed one (`#REF!A1`) are not named. A formula that cannot be read
/// names none.
pub fn sheet_names(formula: &str) -> Vec<String> {
    let Ok(tokens) = tokenize(formula) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for token in tokens
        .iter()
        .filter(|token| matches!(token.kind, TokenKind::Reference | TokenKind::Name))
    {
        if let Some(Prefix::Sheets { first, last, .. }) = parse_prefix(&formula[token.span.clone()])
        {
            names.push(first);
            names.extend(last);
        }
    }
    names
}

/// The first of `sheets` that `formula` writes without the quotes its name
/// needs, just before a `!` (`Q1 data!A1`, which reads as the intersection
/// of `Q1` and `data!A1`, or `Q1-data!A1`, a subtraction), outside a text,
/// a table reference and a quoted prefix, and not as the end of a longer
/// name. Only a name that splits into several tokens unquoted (a space, a
/// `-`, any character but letters, digits, `_` and `.`) is looked for. A
/// formula that cannot be read gives none.
pub fn unquoted_sheet<'a>(
    formula: &str,
    sheets: impl IntoIterator<Item = &'a str>,
) -> Option<&'a str> {
    let name_char = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.');
    let mut split = sheets
        .into_iter()
        .filter(|name| !name.chars().all(name_char))
        .peekable();
    split.peek()?;
    let tokens = tokenize(formula).ok()?;
    // What cannot hold the name unquoted is blanked with `[`, which no sheet
    // name holds: texts, table references and quoted references.
    let mut plain = String::with_capacity(formula.len());
    for token in &tokens {
        let text = &formula[token.span.clone()];
        if matches!(token.kind, TokenKind::Text | TokenKind::StructuredReference)
            || text.starts_with('\'')
        {
            plain.push('[');
        } else {
            plain.push_str(text);
        }
    }
    let plain = plain.to_lowercase();
    split.find(|name| {
        let needle = format!("{}!", name.to_lowercase());
        plain
            .match_indices(&needle)
            .any(|(at, _)| !plain[..at].chars().next_back().is_some_and(name_char))
    })
}
