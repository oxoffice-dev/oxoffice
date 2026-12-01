//! Text: lengths and positions are counted in UTF-16 units, as Excel counts
//! them; `TEXT` is `oxoffice-numfmt` (en-US).

use oxoffice_numfmt::{FormatOptions, NumberFormat};
use oxoffice_xlsx_formula::ErrorValue;

use super::criteria::Pattern;
use super::{eager, number_or};
use crate::eval::text_of;
use crate::registry::{Arg, ArgKind::*, Env, Registry};
use crate::value::{Value, number_to_text, text_to_number_at};

/// The longest text a cell holds, in UTF-16 units.
const MAX_TEXT: usize = 32_767;

pub(super) fn register(registry: &mut Registry) {
    eager(registry, ("CONCAT", 1, 254), &[Range], concat);
    eager(registry, ("CONCATENATE", 1, 255), &[Scalar], concatenate);
    eager(
        registry,
        ("TEXTJOIN", 3, 254),
        &[Array, Scalar, Array],
        textjoin,
    );
    eager(registry, ("LEFT", 1, 2), &[Scalar, Number], |_, a| {
        edge(a, true)
    });
    eager(registry, ("RIGHT", 1, 2), &[Scalar, Number], |_, a| {
        edge(a, false)
    });
    eager(registry, ("MID", 3, 3), &[Scalar, Number, Number], mid);
    eager(registry, ("LEN", 1, 1), &[Scalar], |_, a| {
        match text(a, 0) {
            Ok(t) => Value::Number(t.encode_utf16().count() as f64),
            Err(e) => Value::Error(e),
        }
    });
    eager(registry, ("LOWER", 1, 1), &[Scalar], |_, a| {
        map_text(a, |t| t.chars().map(simple_lower).collect())
    });
    eager(registry, ("UPPER", 1, 1), &[Scalar], |_, a| {
        map_text(a, |t| t.chars().map(simple_upper).collect())
    });
    eager(registry, ("TRIM", 1, 1), &[Scalar], |_, a| {
        map_text(a, |t| {
            t.split(' ')
                .filter(|w| !w.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        })
    });
    eager(
        registry,
        ("SUBSTITUTE", 3, 4),
        &[Scalar, Scalar, Scalar, Number],
        substitute,
    );
    eager(
        registry,
        ("FIND", 2, 3),
        &[Scalar, Scalar, Number],
        |_, a| position(a, false),
    );
    eager(
        registry,
        ("SEARCH", 2, 3),
        &[Scalar, Scalar, Number],
        |_, a| position(a, true),
    );
    eager(registry, ("TEXT", 2, 2), &[Scalar, Scalar], format_text);
    eager(registry, ("VALUE", 1, 1), &[Scalar], value);
}

/// The text of a coerced argument.
fn text(args: &[Arg], at: usize) -> Result<String, ErrorValue> {
    match args.get(at) {
        Some(Arg::Value(value)) | Some(Arg::Direct(value)) => text_of(value),
        _ => Ok(String::new()),
    }
}

fn map_text(args: &[Arg], f: impl Fn(&str) -> String) -> Value {
    match text(args, 0) {
        Ok(t) => Value::Text(f(&t)),
        Err(e) => Value::Error(e),
    }
}

/// A text of at most [`MAX_TEXT`] units, else `#VALUE!`.
fn bounded(text: String) -> Value {
    if text.encode_utf16().count() > MAX_TEXT {
        Value::Error(ErrorValue::Value)
    } else {
        Value::Text(text)
    }
}

/// The lower case of a character, its first character when it has several
/// (`İ` gives `i`, as Excel).
pub(super) fn simple_lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn simple_upper(c: char) -> char {
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(one), None) => one,
        _ => c,
    }
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn from_units(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

/// `CONCAT`: the references and arrays joined in order, empty cells as
/// nothing.
fn concat(_: &Env, args: &[Arg]) -> Value {
    let mut joined = String::new();
    for arg in args {
        match arg {
            Arg::Cells(values) => {
                for value in values {
                    match text_of(value) {
                        Ok(t) => joined.push_str(&t),
                        Err(e) => return Value::Error(e),
                    }
                }
            }
            Arg::Direct(value) | Arg::Value(value) => match text_of(value) {
                Ok(t) => joined.push_str(&t),
                Err(e) => return Value::Error(e),
            },
            Arg::Number(n) => joined.push_str(&number_to_text(*n)),
            Arg::Missing | Arg::Array(_) => {}
        }
    }
    bounded(joined)
}

fn concatenate(_: &Env, args: &[Arg]) -> Value {
    let mut joined = String::new();
    for at in 0..args.len() {
        match text(args, at) {
            Ok(t) => joined.push_str(&t),
            Err(e) => return Value::Error(e),
        }
    }
    bounded(joined)
}

/// `TEXTJOIN(delimiter, ignore_empty, text1, ...)` over the elements of the
/// ranges and arrays, row by row.
fn textjoin(env: &Env, args: &[Arg]) -> Value {
    let mut delimiters = Vec::new();
    match args.first() {
        Some(Arg::Array(array)) => {
            for value in &array.data {
                match text_of(value) {
                    Ok(t) => delimiters.push(t),
                    Err(e) => return Value::Error(e),
                }
            }
        }
        _ => delimiters.push(String::new()),
    }
    let ignore_empty = match args.get(1) {
        Some(Arg::Value(value)) => match super::logic::truthy(value, env.conv()) {
            Ok(b) => b,
            Err(e) => return Value::Error(e),
        },
        _ => false,
    };
    let mut parts = Vec::new();
    for arg in &args[2..] {
        match arg {
            Arg::Array(array) => {
                for value in &array.data {
                    match text_of(value) {
                        Ok(t) => parts.push(t),
                        Err(e) => return Value::Error(e),
                    }
                }
            }
            _ => parts.push(String::new()),
        }
    }
    if ignore_empty {
        parts.retain(|part| !part.is_empty());
    }
    // The delimiters repeat in turn between the parts.
    let mut joined = String::new();
    for (at, part) in parts.iter().enumerate() {
        if at > 0 {
            joined.push_str(&delimiters[(at - 1) % delimiters.len()]);
        }
        joined.push_str(part);
    }
    bounded(joined)
}

/// `LEFT` and `RIGHT`: `n` characters (1 when not written) from one end;
/// Excel counts a pair of surrogates as one here and as two in `LEN` and
/// `MID`.
fn edge(args: &[Arg], left: bool) -> Value {
    let t: Vec<char> = match text(args, 0) {
        Ok(t) => t.chars().collect(),
        Err(e) => return Value::Error(e),
    };
    let n = number_or(args, 1, 1.0).trunc();
    if n < 0.0 {
        return Value::Error(ErrorValue::Value);
    }
    let n = (n as usize).min(t.len());
    Value::Text(
        if left { &t[..n] } else { &t[t.len() - n..] }
            .iter()
            .collect(),
    )
}

fn mid(_: &Env, args: &[Arg]) -> Value {
    let t = match text(args, 0) {
        Ok(t) => units(&t),
        Err(e) => return Value::Error(e),
    };
    let (start, length) = (
        number_or(args, 1, 0.0).trunc(),
        number_or(args, 2, 0.0).trunc(),
    );
    if start < 1.0 || length < 0.0 {
        return Value::Error(ErrorValue::Value);
    }
    let start = (start - 1.0).min(t.len() as f64) as usize;
    let end = (start as f64 + length).min(t.len() as f64) as usize;
    Value::Text(from_units(&t[start..end]))
}

/// `SUBSTITUTE(text, old, new, [instance])`: case-sensitive; one instance or
/// all.
fn substitute(_: &Env, args: &[Arg]) -> Value {
    let (subject, old, new) = match (text(args, 0), text(args, 1), text(args, 2)) {
        (Ok(a), Ok(b), Ok(c)) => (a, b, c),
        (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => return Value::Error(e),
    };
    if old.is_empty() {
        return Value::Text(subject);
    }
    if args.len() < 4 {
        return bounded(subject.replace(&old, &new));
    }
    let instance = number_or(args, 3, 0.0).trunc();
    if instance < 1.0 {
        return Value::Error(ErrorValue::Value);
    }
    let mut seen = 0.0;
    let mut result = String::new();
    let mut rest = subject.as_str();
    while let Some(at) = rest.find(&old) {
        seen += 1.0;
        result.push_str(&rest[..at]);
        if seen == instance {
            result.push_str(&new);
        } else {
            result.push_str(&old);
        }
        rest = &rest[at + old.len()..];
    }
    result.push_str(rest);
    bounded(result)
}

/// `FIND` (exact) and `SEARCH` (no case, with wildcards): the 1-based
/// position in UTF-16 units.
fn position(args: &[Arg], search: bool) -> Value {
    let (needle, haystack) = match (text(args, 0), text(args, 1)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return Value::Error(e),
    };
    let start = number_or(args, 2, 1.0).trunc();
    let length = haystack.encode_utf16().count();
    if start < 1.0 || start > (length + 1) as f64 || (search && length == 0) {
        return Value::Error(ErrorValue::Value);
    }
    let start = start as usize - 1;
    // The characters with the UTF-16 offset each starts at.
    let mut chars = Vec::new();
    let mut offsets = Vec::new();
    let mut offset = 0;
    for c in haystack.chars() {
        chars.push(c);
        offsets.push(offset);
        offset += c.len_utf16();
    }
    let from = offsets
        .iter()
        .position(|o| *o >= start)
        .unwrap_or(chars.len());
    let found = if search {
        Pattern::for_search(&needle).find(&chars, from)
    } else {
        let needle: Vec<char> = needle.chars().collect();
        (from..=chars.len()).find(|at| chars[*at..].starts_with(&needle))
    };
    match found {
        Some(at) => Value::Number((offsets.get(at).copied().unwrap_or(offset) + 1) as f64),
        None => Value::Error(ErrorValue::Value),
    }
}

/// `TEXT(value, format)`: a number (also numeric text) through the format
/// code, text through its text section.
fn format_text(env: &Env, args: &[Arg]) -> Value {
    let code = match text(args, 1) {
        Ok(code) => code,
        Err(e) => return Value::Error(e),
    };
    let Some(Arg::Value(value)) = args.first() else {
        return Value::Error(ErrorValue::Value);
    };
    if code.is_empty() {
        return Value::Text(String::new());
    }
    let Ok(format) = NumberFormat::parse(&code) else {
        return Value::Error(ErrorValue::Value);
    };
    let options = FormatOptions::default().with_date_system(env.date_system);
    let number = match value {
        Value::Number(n) => Some(*n),
        Value::Empty => Some(0.0),
        Value::Text(t) => text_to_number_at(t, env.date_system, env.now.year),
        _ => None,
    };
    let shown = match (number, value) {
        (Some(n), _) => format.format_number(n, &options),
        (None, Value::Text(t)) => format.format_text(t),
        (None, other) => {
            return match text_of(other) {
                Ok(t) => Value::Text(t),
                Err(e) => Value::Error(e),
            };
        }
    };
    if shown.overflow {
        Value::Error(ErrorValue::Value)
    } else {
        Value::Text(shown.text)
    }
}

fn value(env: &Env, args: &[Arg]) -> Value {
    match args.first() {
        Some(Arg::Value(Value::Number(n))) => Value::Number(*n),
        Some(Arg::Value(Value::Empty)) => Value::Number(0.0),
        Some(Arg::Value(Value::Text(t))) => {
            match text_to_number_at(t, env.date_system, env.now.year) {
                Some(n) => Value::Number(n),
                None => Value::Error(ErrorValue::Value),
            }
        }
        _ => Value::Error(ErrorValue::Value),
    }
}
