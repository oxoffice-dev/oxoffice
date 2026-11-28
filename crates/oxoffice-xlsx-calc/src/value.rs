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
    // Plain digits from 1E-10 to 1E+17, as measured (oracle Q4: 1E+15,
    // 123456789012345000 and 1.5E-10 are plain, 1.25E+20 and 1E+21
    // scientific); where the plain form ends between 1E+18 and 1E+20, and
    // below 1E-10, is not measured.
    let body = if (-10..=17).contains(&exponent) {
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
    text_to_number_at(text, system, current_year())
}

/// [`text_to_number`] with the year a date written without one (`1/2`, the
/// 2nd of January) takes: the year of the calculation's clock.
pub fn text_to_number_at(text: &str, system: DateSystem, year: i32) -> Option<f64> {
    let trimmed = text.trim_matches(' ');
    plain_number(trimmed)
        .or_else(|| month_name_date(trimmed, system, year))
        .or_else(|| date_text(trimmed, system, year))
}

/// A date written with an en-US month name, full or three letters, in
/// either order: `31 Jan 2026`, `Jan 31, 2026`, `31-January-2026`, `Jan 31`
/// (this year), `Jan 2026` (the 1st).
fn month_name_date(text: &str, system: DateSystem, year: i32) -> Option<f64> {
    const MONTHS: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    let parts: Vec<&str> = text
        .split([' ', ',', '-'])
        .filter(|part| !part.is_empty())
        .collect();
    let named = parts.iter().position(|part| {
        let lower = part.to_ascii_lowercase();
        lower.len() >= 3
            && MONTHS
                .iter()
                .any(|m| *m == lower || (lower.len() == 3 && m.starts_with(&lower)))
    })?;
    let month = MONTHS
        .iter()
        .position(|m| m.starts_with(&parts[named].to_ascii_lowercase()))? as u32
        + 1;
    let numbers: Vec<&str> = parts
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != named)
        .map(|(_, part)| *part)
        .collect();
    let number = |part: &str| -> Option<u32> {
        (part.len() <= 4 && part.bytes().all(|b| b.is_ascii_digit())).then(|| part.parse().ok())?
    };
    let (day, mut year) = match numbers.as_slice() {
        [d, y] if named < 2 && matches!(y.len(), 2 | 4) => (number(d)?, number(y)?),
        [n] if n.len() == 4 => (1, number(n)?),
        [d] => (number(d)?, year as u32),
        _ => return None,
    };
    if year < 100 {
        year += if year < 30 { 2000 } else { 1900 };
    }
    system.to_serial(DateTime {
        year: year as i32,
        month,
        day,
        hour: 0,
        minute: 0,
        second: 0,
        millisecond: 0,
    })
}

pub(crate) fn current_year() -> i32 {
    crate::calc::system_time(0).year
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

fn date_text(text: &str, system: DateSystem, year: i32) -> Option<f64> {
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
                [m, d] if date.contains('/') => (year as u32, number(m)?, number(d)?),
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

/// The letter an accented one is ordered with: Excel puts `é` between `e`
/// and `f`. Latin-1 and Latin Extended-A.
fn base_letter(c: char) -> char {
    const GROUPS: [(&str, char); 20] = [
        ("àáâãäåāăą", 'a'),
        ("çćĉċč", 'c'),
        ("ďđ", 'd'),
        ("èéêëēĕėęě", 'e'),
        ("ĝğġģ", 'g'),
        ("ĥħ", 'h'),
        ("ìíîïĩīĭįı", 'i'),
        ("ĵ", 'j'),
        ("ķ", 'k'),
        ("ĺļľŀł", 'l'),
        ("ñńņňŉ", 'n'),
        ("òóôõöøōŏő", 'o'),
        ("ŕŗř", 'r'),
        ("śŝşš", 's'),
        ("ţťŧ", 't'),
        ("ùúûüũūŭůűų", 'u'),
        ("ŵ", 'w'),
        ("ýÿŷ", 'y'),
        ("źżž", 'z'),
        ("ß", 's'),
    ];
    GROUPS
        .iter()
        .find(|(accented, _)| accented.contains(c))
        .map_or(c, |(_, base)| *base)
}

/// The primary order of a character: symbols, then digits, then letters,
/// an accented letter with its base letter.
fn primary(c: char) -> (u8, u32) {
    if c.is_alphabetic() {
        (2, u32::from(base_letter(c)))
    } else if c.is_numeric() {
        (1, u32::from(c))
    } else {
        (0, u32::from(c))
    }
}

/// How Excel orders two texts, as far as measured (oracle Q3: `"a"<"B"`,
/// `"10"<"9"`); the rest is a documented rule: case does not count, accented
/// letters order with their base letter (`é` before `f`), `ß` is `ss` (oracle
/// Q3: `"ß"="SS"`), symbols come before
/// digits and digits before letters; texts equal in that order are ordered by
/// their lower-case characters. Equality is exact, apart from case.
fn compare_text(a: &str, b: &str) -> Ordering {
    let fold = |text: &str| text.to_lowercase().replace('ß', "ss");
    let (a, b) = (fold(a), fold(b));
    a.chars()
        .map(primary)
        .cmp(b.chars().map(primary))
        .then_with(|| a.cmp(&b))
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
            // Numbers that differ by more than the 15th digit order as they
            // are: only the close ones are rounded (it formats the number).
            if x == y {
                Ordering::Equal
            } else if (x - y).abs() > 1e-13 * x.abs().max(y.abs()) {
                x.total_cmp(y)
            } else {
                (fifteen_digits(*x) + 0.0).total_cmp(&(fifteen_digits(*y) + 0.0))
            }
        }
        (Value::Text(x), Value::Text(y)) => compare_text(x, y),
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        _ => rank(&a).cmp(&rank(&b)),
    }
}

fn sort_rank(value: &Value) -> u8 {
    match value {
        Value::Number(_) => 0,
        Value::Text(_) => 1,
        Value::Bool(_) => 2,
        Value::Error(_) => 3,
        _ => 4,
    }
}

/// How `SORT`, `SORTBY` and the sort of a sheet order two values: numbers,
/// then text, then booleans, then errors (all equal to each other), empty
/// cells last whichever the direction; `descending` reverses all but the
/// empty cells. Texts compare as `compare` does; with `case_sensitive`, texts
/// that differ only by case put the lower case first.
pub fn sort_order(a: &Value, b: &Value, descending: bool, case_sensitive: bool) -> Ordering {
    let (x, y) = (sort_rank(a), sort_rank(b));
    if x == 4 || y == 4 {
        return x.cmp(&y);
    }
    let order = if x != y {
        x.cmp(&y)
    } else if x == 3 {
        Ordering::Equal
    } else {
        let order = compare(a, b);
        match (a, b) {
            (Value::Text(p), Value::Text(q)) if case_sensitive && order.is_eq() => {
                // Equal letters: at the first character that differs, the lower
                // case comes first when only the case differs; any other
                // difference (`ß` against `ss`) is by code, so the order is total.
                p.chars().zip(q.chars()).find(|(c, d)| c != d).map_or_else(
                    || p.cmp(q),
                    |(c, d)| {
                        if !c.to_lowercase().eq(d.to_lowercase()) {
                            p.cmp(q)
                        } else if c.is_lowercase() {
                            Ordering::Less
                        } else {
                            Ordering::Greater
                        }
                    },
                )
            }
            _ => order,
        }
    };
    if descending { order.reverse() } else { order }
}

fn empty_like(other: &Value) -> Value {
    match other {
        Value::Text(_) => Value::Text(String::new()),
        Value::Bool(_) => Value::Bool(false),
        _ => Value::Number(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_ordered_without_case_and_with_accents_beside_their_letter() {
        use std::cmp::Ordering::{Equal, Greater, Less};
        for (a, b, expected) in [
            ("a", "B", Less),
            ("B", "a", Greater),
            ("A", "a", Equal),
            ("é", "f", Less),
            ("f", "é", Greater),
            ("e", "é", Less),
            ("é", "E", Greater),
            ("a", "é", Less),
            ("ß", "SS", Equal),
            ("{", "a", Less),
            ("a", "{", Greater),
            ("1", "a", Less),
            ("10", "9", Less),
            ("abc", "ab", Greater),
        ] {
            assert_eq!(compare_text(a, b), expected, "{a:?} {b:?}");
        }
    }

    #[test]
    fn the_year_of_the_clock_is_the_calendar_year() {
        assert!(current_year() >= 2026);
    }
}
