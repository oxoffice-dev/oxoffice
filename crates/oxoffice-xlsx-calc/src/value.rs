//! Values, and the conversions between them Excel does: text to number,
//! number to text, comparison.

use std::cmp::Ordering;
use std::sync::Arc;

use oxoffice_numfmt::{DateSystem, DateTime};
use oxoffice_xlsx_formula::ErrorValue;

/// What a cell, an operand or a result holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Empty,
    Number(f64),
    Text(String),
    Bool(bool),
    Error(ErrorValue),
    /// Rows by columns, at most [`MAX_ARRAY`] elements; never nested.
    Array(Arc<ArrayValue>),
}

/// The most elements an array holds: beyond it a cell is skipped.
pub const MAX_ARRAY: usize = 4_000_000;

/// A rectangular array, row-major.
#[derive(Clone, Debug, PartialEq)]
pub struct ArrayValue {
    pub rows: usize,
    pub columns: usize,
    pub data: Vec<Value>,
}

impl ArrayValue {
    pub fn get(&self, row: usize, column: usize) -> &Value {
        &self.data[row * self.columns + column]
    }

    /// The element `broadcast` gives at `(row, column)` of a larger result:
    /// a one-row or one-column array repeats, a missing element is `#N/A`.
    pub fn broadcast(&self, row: usize, column: usize) -> Value {
        let row = if self.rows == 1 { 0 } else { row };
        let column = if self.columns == 1 { 0 } else { column };
        if row < self.rows && column < self.columns {
            self.get(row, column).clone()
        } else {
            Value::Error(ErrorValue::Na)
        }
    }
}

impl Value {
    pub(crate) fn array(rows: usize, columns: usize, data: Vec<Value>) -> Value {
        Value::Array(Arc::new(ArrayValue {
            rows,
            columns,
            data,
        }))
    }

    /// The same value for the purpose of change pruning: same type, the
    /// number the same to the last bit.
    pub fn same_as(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Number(a), Value::Number(b)) => a.to_bits() == b.to_bits(),
            (a, b) => a == b,
        }
    }
}

/// A number as `&` and the text functions write it: General at 15
/// significant digits, with no column width to cut it.
pub fn number_to_text(number: f64) -> String {
    if number == 0.0 {
        return "0".to_owned();
    }
    let sign = if number < 0.0 { "-" } else { "" };
    let scientific = format!("{:.14e}", number.abs());
    let (mantissa, exponent) = scientific.split_once('e').expect("an exponent");
    let exponent: i32 = exponent.parse().expect("an exponent");
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let digits = digits.trim_end_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    let body = if (-6..=14).contains(&exponent) {
        if exponent >= 0 {
            let int_len = exponent as usize + 1;
            let mut int: String = digits.chars().take(int_len).collect();
            while int.len() < int_len {
                int.push('0');
            }
            let frac = digits.get(int_len..).unwrap_or("");
            if frac.is_empty() {
                int
            } else {
                format!("{int}.{frac}")
            }
        } else {
            format!("0.{}{digits}", "0".repeat((-exponent - 1) as usize))
        }
    } else {
        let (first, rest) = digits.split_at(1);
        let point = if rest.is_empty() {
            String::new()
        } else {
            format!(".{rest}")
        };
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{first}{point}E{sign}{:02}", exponent.abs())
    };
    format!("{sign}{body}")
}

/// A number rounded to 15 significant digits, as comparisons see it.
pub(crate) fn fifteen_digits(number: f64) -> f64 {
    if number == 0.0 || !number.is_finite() {
        return number;
    }
    format!("{number:.14e}").parse().unwrap_or(number)
}

/// The number text stands for, as arithmetic reads it (en-US): decimal and
/// scientific text with surrounding spaces, a sign, a currency sign,
/// thousands separators, `%`; or a date or a time. `None` for anything else.
pub fn text_to_number(text: &str, system: DateSystem) -> Option<f64> {
    let trimmed = text.trim_matches(' ');
    plain_number(trimmed).or_else(|| date_text(trimmed, system))
}

fn plain_number(text: &str) -> Option<f64> {
    let mut rest = text;
    let mut negative = false;
    if let Some(inner) = rest.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
        negative = true;
        rest = inner;
    }
    if let Some(r) = rest.strip_prefix(['-', '+']) {
        negative ^= rest.starts_with('-');
        rest = r;
    }
    rest = rest.strip_prefix('$').unwrap_or(rest);
    if let Some(r) = rest.strip_prefix(['-', '+']) {
        negative ^= rest.starts_with('-');
        rest = r;
    }
    let (rest, percent) = match rest.strip_suffix('%') {
        Some(r) => (r.trim_end_matches(' '), true),
        None => (rest, false),
    };
    let (mantissa, exponent) = match rest.find(['e', 'E']) {
        Some(at) => (&rest[..at], Some(&rest[at + 1..])),
        None => (rest, None),
    };
    let (int, frac) = match mantissa.split_once('.') {
        Some((int, frac)) => (int, Some(frac)),
        None => (mantissa, None),
    };
    if int.is_empty() && frac.is_none_or(str::is_empty) {
        return None;
    }
    if frac.is_some_and(|f| !f.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let grouped = int.contains(',');
    if grouped {
        let groups: Vec<&str> = int.split(',').collect();
        let sound = (1..=3).contains(&groups[0].len())
            && groups[1..].iter().all(|g| g.len() == 3)
            && groups.iter().all(|g| g.bytes().all(|b| b.is_ascii_digit()));
        if !sound {
            return None;
        }
    } else if !int.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut clean: String = int.chars().filter(|c| *c != ',').collect();
    if clean.is_empty() {
        clean.push('0');
    }
    if let Some(frac) = frac {
        clean.push('.');
        clean.push_str(frac);
    }
    if let Some(exponent) = exponent {
        let digits = exponent.strip_prefix(['-', '+']).unwrap_or(exponent);
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        clean.push('e');
        clean.push_str(exponent);
    }
    let mut number: f64 = clean.parse().ok()?;
    if !number.is_finite() {
        return None;
    }
    if percent {
        number /= 100.0;
    }
    Some(if negative { -number } else { number })
}

fn date_text(text: &str, system: DateSystem) -> Option<f64> {
    let (date, time) = match text.split_once(' ') {
        Some((date, time)) if date.contains(['-', '/']) => (Some(date), Some(time.trim())),
        _ if text.contains([':']) => (None, Some(text)),
        _ => (Some(text), None),
    };
    let number = |part: &str| -> Option<u32> {
        (!part.is_empty() && part.len() <= 4 && part.bytes().all(|b| b.is_ascii_digit()))
            .then(|| part.parse().ok())?
    };
    let (year, month, day) = match date {
        Some(date) => {
            let parts: Vec<&str> = date.split(['-', '/']).collect();
            match parts.as_slice() {
                [y, m, d] if y.len() == 4 => (number(y)?, number(m)?, number(d)?),
                [m, d, y] if date.contains('/') => (number(y)?, number(m)?, number(d)?),
                _ => return None,
            }
        }
        None => match system {
            DateSystem::Date1900 => (1899, 12, 31),
            DateSystem::Date1904 => (1904, 1, 1),
        },
    };
    let (mut hour, mut minute, mut second) = (0, 0, 0);
    if let Some(time) = time {
        let upper = time.to_ascii_uppercase();
        let (clock, meridiem) = match upper.strip_suffix("PM") {
            Some(c) => (c.trim(), Some(true)),
            None => match upper.strip_suffix("AM") {
                Some(c) => (c.trim(), Some(false)),
                None => (upper.as_str(), None),
            },
        };
        let mut parts = clock.split(':');
        hour = number(parts.next()?)?;
        minute = number(parts.next()?)?;
        if let Some(part) = parts.next() {
            second = number(part.split('.').next()?)?;
        }
        if parts.next().is_some() {
            return None;
        }
        match meridiem {
            Some(pm) if (1..=12).contains(&hour) => hour = hour % 12 + if pm { 12 } else { 0 },
            Some(_) => return None,
            None => {}
        }
    }
    system.to_serial(DateTime {
        year: year as i32,
        month,
        day,
        hour,
        minute,
        second,
        millisecond: 0,
    })
}

/// The order Excel gives two values that are not errors: numbers, then
/// text, then booleans; numbers equal to 15 significant digits are equal,
/// text is compared without regard to case; an empty cell is 0, `""` or
/// `FALSE`, whichever the other side is.
pub(crate) fn compare(a: &Value, b: &Value) -> Ordering {
    fn rank(value: &Value) -> u8 {
        match value {
            Value::Number(_) => 0,
            Value::Text(_) => 1,
            _ => 2,
        }
    }
    let (a, b) = match (a, b) {
        (Value::Empty, Value::Empty) => return Ordering::Equal,
        (Value::Empty, other) => (empty_like(other), other.clone()),
        (other, Value::Empty) => (other.clone(), empty_like(other)),
        (a, b) => (a.clone(), b.clone()),
    };
    match (&a, &b) {
        (Value::Number(x), Value::Number(y)) => {
            (fifteen_digits(*x) + 0.0).total_cmp(&(fifteen_digits(*y) + 0.0))
        }
        (Value::Text(x), Value::Text(y)) => x.to_lowercase().cmp(&y.to_lowercase()),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        _ => rank(&a).cmp(&rank(&b)),
    }
}

fn empty_like(other: &Value) -> Value {
    match other {
        Value::Text(_) => Value::Text(String::new()),
        Value::Bool(_) => Value::Bool(false),
        _ => Value::Number(0.0),
    }
}
