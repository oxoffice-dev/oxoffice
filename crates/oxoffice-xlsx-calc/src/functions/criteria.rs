//! The criteria of `COUNTIF`, `SUMIF`, `AVERAGEIF` and their `...IFS` forms,
//! and the wildcards `SEARCH` shares: a number, text, or an operator prefix
//! (`=`, `<>`, `<`, `<=`, `>`, `>=`), `*` `?` `~`, case-insensitive.

use std::collections::HashMap;

use oxoffice_xlsx_formula::{ErrorValue, Expr};

use crate::eval::{Abort, Conv, Eval, Operand, Res};
use crate::value::{Value, compare, fifteen_digits, text_to_number_at};
use crate::{Area, SkipReason};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

enum Target {
    Number(f64),
    Text(Pattern),
    Bool(bool),
    Error(ErrorValue),
    /// `"="`: an empty cell.
    Blank,
    /// `"<>"`: anything but an empty cell.
    NotBlank,
    /// `""`: an empty cell or an empty text.
    EmptyText,
    /// `">"` and its kin with nothing to compare to.
    Never,
}

pub(crate) struct Matcher {
    op: Op,
    target: Target,
}

impl Matcher {
    /// The test a criterion value stands for.
    pub(crate) fn new(criterion: &Value, system: Conv) -> Result<Matcher, ErrorValue> {
        if matches!(criterion, Value::Text(text) if text.encode_utf16().count() > 255) {
            return Err(ErrorValue::Value);
        }
        let eq = |target| Matcher { op: Op::Eq, target };
        Ok(match criterion {
            Value::Number(n) => eq(Target::Number(*n)),
            Value::Bool(b) => eq(Target::Bool(*b)),
            Value::Error(e) => eq(Target::Error(*e)),
            Value::Empty | Value::Array(_) => eq(Target::Number(0.0)),
            Value::Text(text) => {
                let (op, rest) = split_operator(text);
                let target = if rest.is_empty() {
                    match op {
                        None => Target::EmptyText,
                        Some(Op::Eq) => Target::Blank,
                        Some(Op::Ne) => Target::NotBlank,
                        Some(_) => Target::Never,
                    }
                } else if let Some(n) = text_to_number_at(rest, system.system, system.year) {
                    Target::Number(n)
                } else if rest.eq_ignore_ascii_case("TRUE") {
                    Target::Bool(true)
                } else if rest.eq_ignore_ascii_case("FALSE") {
                    Target::Bool(false)
                } else if let Some(error) = ErrorValue::from_code(&rest.to_ascii_uppercase()) {
                    Target::Error(error)
                } else if matches!(op, None | Some(Op::Eq | Op::Ne)) {
                    Target::Text(Pattern::new(rest))
                } else {
                    Target::Text(Pattern::literal(rest))
                };
                Matcher {
                    op: op.unwrap_or(Op::Eq),
                    target,
                }
            }
        })
    }

    pub(crate) fn matches(&self, cell: &Value, system: Conv) -> bool {
        let negate = self.op == Op::Ne;
        match &self.target {
            Target::Never => false,
            Target::Blank => matches!(cell, Value::Empty),
            Target::NotBlank => !matches!(cell, Value::Empty),
            Target::EmptyText => match cell {
                Value::Empty => true,
                Value::Text(text) => text.is_empty(),
                _ => false,
            },
            Target::Number(target) => {
                let found = match cell {
                    Value::Number(x) => Some(*x),
                    Value::Text(text) if self.op == Op::Eq => {
                        text_to_number_at(text, system.system, system.year)
                    }
                    _ => None,
                };
                match found {
                    Some(x) => {
                        let order =
                            (fifteen_digits(x) + 0.0).total_cmp(&(fifteen_digits(*target) + 0.0));
                        self.op.holds(order)
                    }
                    None => negate,
                }
            }
            Target::Bool(target) => match cell {
                Value::Bool(b) => self.op.holds(b.cmp(target)),
                _ => negate,
            },
            Target::Error(target) => match cell {
                Value::Error(e) => (e == target) != negate,
                _ => negate,
            },
            Target::Text(pattern) => match cell {
                Value::Text(text) => match self.op {
                    Op::Eq => pattern.full(text),
                    Op::Ne => !pattern.full(text),
                    op => op.holds(compare(
                        &Value::Text(text.clone()),
                        &Value::Text(pattern.text.clone()),
                    )),
                },
                _ => negate,
            },
        }
    }

    /// Whether an empty cell passes (what the cells outside the stored ones
    /// of a range do).
    pub(super) fn accepts_empty(&self, system: Conv) -> bool {
        self.matches(&Value::Empty, system)
    }
}

impl Op {
    fn holds(self, order: std::cmp::Ordering) -> bool {
        match self {
            Op::Eq => order.is_eq(),
            Op::Ne => order.is_ne(),
            Op::Lt => order.is_lt(),
            Op::Le => order.is_le(),
            Op::Gt => order.is_gt(),
            Op::Ge => order.is_ge(),
        }
    }
}

fn split_operator(text: &str) -> (Option<Op>, &str) {
    for (prefix, op) in [
        ("<>", Op::Ne),
        ("<=", Op::Le),
        (">=", Op::Ge),
        ("=", Op::Eq),
        ("<", Op::Lt),
        (">", Op::Gt),
    ] {
        if let Some(rest) = text.strip_prefix(prefix) {
            return (Some(op), rest);
        }
    }
    (None, text)
}

// Wildcards -------------------------------------------------------------

#[derive(Clone, PartialEq, Eq)]
enum Token {
    Literal(char),
    One,
    Many,
}

/// Text with `?`, `*` and `~` escapes, matched without regard to case.
pub(super) struct Pattern {
    tokens: Vec<Token>,
    /// The text as written, for the comparisons that do not use wildcards.
    text: String,
}

impl Pattern {
    /// A criterion's pattern: `~` escapes `?`, `*` and `~`.
    pub(super) fn new(text: &str) -> Pattern {
        Pattern::build(text, false)
    }

    /// `SEARCH`'s pattern: `~` escapes any character and is dropped at the end.
    pub(super) fn for_search(text: &str) -> Pattern {
        Pattern::build(text, true)
    }

    fn build(text: &str, any_escape: bool) -> Pattern {
        let mut tokens = Vec::new();
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            tokens.push(match c {
                '?' => Token::One,
                '*' => Token::Many,
                '~' if any_escape => match chars.next() {
                    Some(next) => Token::Literal(next),
                    None => break,
                },
                '~' if matches!(chars.peek(), Some('?' | '*' | '~')) => {
                    Token::Literal(chars.next().expect("a peeked character"))
                }
                c => Token::Literal(c),
            });
        }
        Pattern {
            tokens,
            text: text.to_owned(),
        }
    }

    fn literal(text: &str) -> Pattern {
        Pattern {
            tokens: text.chars().map(Token::Literal).collect(),
            text: text.to_owned(),
        }
    }

    /// Whether the whole text matches.
    pub(super) fn full(&self, text: &str) -> bool {
        let chars: Vec<char> = text.chars().collect();
        match_tokens(&self.tokens, &chars)
    }

    /// The index in `chars` of the first match at or after `from`.
    pub(super) fn find(&self, chars: &[char], from: usize) -> Option<usize> {
        let mut open = self.tokens.clone();
        open.push(Token::Many);
        (from..=chars.len()).find(|&at| match_tokens(&open, &chars[at..]))
    }
}

fn fold(c: char) -> char {
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(one), None) => one,
        _ => c,
    }
}

/// Glob matching with the two-pointer walk: no backtracking blow-up.
fn match_tokens(pattern: &[Token], text: &[char]) -> bool {
    let (mut p, mut t) = (0, 0);
    let mut resume: Option<(usize, usize)> = None;
    while t < text.len() {
        match pattern.get(p) {
            Some(Token::Many) => {
                resume = Some((p, t));
                p += 1;
            }
            Some(Token::One) => {
                p += 1;
                t += 1;
            }
            Some(Token::Literal(c)) if fold(*c) == fold(text[t]) => {
                p += 1;
                t += 1;
            }
            _ => match resume {
                Some((star, at)) => {
                    resume = Some((star, at + 1));
                    p = star + 1;
                    t = at + 1;
                }
                None => return false,
            },
        }
    }
    pattern[p..].iter().all(|token| *token == Token::Many)
}

// Ranges ----------------------------------------------------------------

static EMPTY: Value = Value::Empty;

/// The stored cells of an area, by position inside it.
pub(super) struct Grid {
    pub rows: u32,
    pub columns: u32,
    cells: HashMap<(u32, u32), Value>,
    /// Rows and columns up to the last stored cell.
    pub used_rows: u32,
    pub used_columns: u32,
}

impl Grid {
    pub(super) fn load(eval: &mut Eval<'_, '_>, sheet: usize, area: Area) -> Res<Grid> {
        let mut grid = Grid {
            rows: area.rows(),
            columns: area.columns(),
            cells: HashMap::new(),
            used_rows: 0,
            used_columns: 0,
        };
        for (row, column, value) in eval.read_cells(sheet, area)? {
            let (r, c) = (row - area.first_row, column - area.first_column);
            grid.used_rows = grid.used_rows.max(r + 1);
            grid.used_columns = grid.used_columns.max(c + 1);
            grid.cells.insert((r, c), value);
        }
        Ok(grid)
    }

    pub(super) fn at(&self, row: u32, column: u32) -> &Value {
        self.cells.get(&(row, column)).unwrap_or(&EMPTY)
    }
}

/// The one area an argument names, or the error that is the call's value.
pub(super) fn area_of(
    eval: &mut Eval<'_, '_>,
    expr: Option<&Expr>,
) -> Res<Result<(usize, Area), ErrorValue>> {
    let Some(expr) = expr else {
        return Ok(Err(ErrorValue::Value));
    };
    Ok(match eval.eval(expr)? {
        Operand::Ref(areas) => match areas.as_slice() {
            [one] => Ok(*one),
            _ => Err(ErrorValue::Value),
        },
        Operand::Value(Value::Error(error)) => Err(error),
        Operand::Value(_) => Err(ErrorValue::Value),
    })
}

/// The area of `sheet` starting where `from` does and as large as `rows` by
/// `columns`, cut at the edge of the sheet.
pub(super) fn resized(from: Area, rows: u32, columns: u32) -> Area {
    Area {
        first_row: from.first_row,
        first_column: from.first_column,
        last_row: (from.first_row + rows - 1).min(oxoffice_xlsx_formula::MAX_ROWS - 1),
        last_column: (from.first_column + columns - 1).min(oxoffice_xlsx_formula::MAX_COLUMNS - 1),
    }
}

/// Calls `visit(row, column)` for each position of a `rows` by `columns`
/// block where every grid passes its matcher; returns how many positions
/// outside the stored cells pass too (all grids empty there).
pub(super) fn each_match(
    tests: &[(&Grid, &Matcher)],
    shape: (u32, u32),
    extra: &[&Grid],
    system: Conv,
    mut visit: impl FnMut(u32, u32),
) -> Res<u64> {
    let used_rows = tests
        .iter()
        .map(|(grid, _)| grid.used_rows)
        .chain(extra.iter().map(|grid| grid.used_rows))
        .max()
        .unwrap_or(0)
        .min(shape.0);
    let used_columns = tests
        .iter()
        .map(|(grid, _)| grid.used_columns)
        .chain(extra.iter().map(|grid| grid.used_columns))
        .max()
        .unwrap_or(0)
        .min(shape.1);
    if u64::from(used_rows) * u64::from(used_columns) > crate::value::MAX_ARRAY as u64 {
        return Err(Abort(SkipReason::TooLarge));
    }
    for row in 0..used_rows {
        for column in 0..used_columns {
            if tests
                .iter()
                .all(|(grid, matcher)| matcher.matches(grid.at(row, column), system))
            {
                visit(row, column);
            }
        }
    }
    let outside = if tests
        .iter()
        .all(|(_, matcher)| matcher.accepts_empty(system))
    {
        u64::from(shape.0) * u64::from(shape.1) - u64::from(used_rows) * u64::from(used_columns)
    } else {
        0
    };
    Ok(outside)
}
