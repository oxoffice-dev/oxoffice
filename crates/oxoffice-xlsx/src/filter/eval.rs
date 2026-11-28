//! Whether a cell passes a criterion.

use std::collections::HashSet;

use oxoffice_numfmt::DateSystem;
use oxoffice_xlsx_calc::{Criterion as Matcher, Value as CalcValue};

use super::xml::stored;
use super::{Comparison, Criterion, Join};
use crate::recalc::from_cell;
use crate::{Cell, Error, Result, Value};

/// A criterion ready to test cells.
pub(super) enum Compiled {
    Values {
        /// The displayed texts that pass, in lower case.
        texts: HashSet<String>,
        numbers: Vec<f64>,
        blanks: bool,
    },
    Custom {
        first: Test,
        second: Option<(Join, Test)>,
    },
    Blanks,
    NonBlanks,
}

/// A comparison ready to test a cell.
pub(super) struct Test {
    matcher: Matcher,
    /// An equality to a number: a text cell is never equal to it (COUNTIF
    /// would read the text as a number).
    numeric_equal: bool,
}

impl Test {
    fn matches(&self, cell: Option<&Cell>) -> bool {
        if self.numeric_equal && cell.is_some_and(|cell| matches!(cell.value, Value::Text(_))) {
            return false;
        }
        let value = cell.map_or(CalcValue::Empty, |cell| from_cell(&cell.value));
        self.matcher.matches(&value)
    }
}

/// The `COUNTIF` criterion a comparison stands for.
fn matcher(comparison: &Comparison, system: DateSystem) -> Result<Test> {
    let (operator, val) = stored(comparison)?;
    let prefix = match operator {
        "notEqual" => "<>",
        "lessThan" => "<",
        "lessThanOrEqual" => "<=",
        "greaterThan" => ">",
        "greaterThanOrEqual" => ">=",
        _ => "=",
    };
    let numeric_equal = prefix == "=" && matches!(comparison.operand, Value::Number(_));
    let matcher =
        Matcher::new(&CalcValue::Text(format!("{prefix}{val}")), system).map_err(|_| {
            Error::InvalidArgument(format!(
                "a text of a comparison is at most 255 characters, not {}",
                val.chars().count()
            ))
        })?;
    Ok(Test {
        matcher,
        numeric_equal,
    })
}

pub(super) fn compile(criterion: &Criterion, system: DateSystem) -> Result<Compiled> {
    Ok(match criterion {
        Criterion::Values { values, blanks } => {
            let mut texts = HashSet::new();
            let mut numbers = Vec::new();
            for value in values {
                match value {
                    Value::Text(text) => {
                        texts.insert(text.to_lowercase());
                    }
                    Value::Number(number) => numbers.push(*number),
                    other => {
                        return Err(Error::InvalidArgument(format!(
                            "a value of a filter read from a file is a text or a number, not {other:?}"
                        )));
                    }
                }
            }
            Compiled::Values {
                texts,
                numbers,
                blanks: *blanks,
            }
        }
        Criterion::Custom { first, second } => Compiled::Custom {
            first: matcher(first, system)?,
            second: second
                .as_ref()
                .map(|(join, second)| Ok::<_, Error>((*join, matcher(second, system)?)))
                .transpose()?,
        },
        Criterion::Blanks => Compiled::Blanks,
        Criterion::NonBlanks => Compiled::NonBlanks,
        Criterion::Other { kind } => {
            return Err(Error::Refused(format!("a {kind} criterion is not applied")));
        }
    })
}

/// An empty cell, or one that shows nothing.
fn blank(cell: Option<&Cell>) -> bool {
    cell.is_none_or(|cell| match &cell.value {
        Value::Empty => true,
        Value::Text(text) => text.is_empty(),
        _ => false,
    })
}

/// Whether `cell` (`None`: no cell is written there) passes.
pub(super) fn passes(compiled: &Compiled, cell: Option<&Cell>) -> bool {
    match compiled {
        Compiled::Blanks => blank(cell),
        Compiled::NonBlanks => !blank(cell),
        Compiled::Values {
            texts,
            numbers,
            blanks,
        } => match cell {
            _ if blank(cell) => *blanks,
            None => false,
            Some(cell) => {
                texts.contains(&cell.text.to_lowercase())
                    || matches!(cell.value, Value::Number(x) if numbers.iter().any(|&n| {
                        n == x
                            || (cell.datetime.is_some() && n.floor() == x.floor())
                    }))
            }
        },
        Compiled::Custom { first, second } => {
            let first = first.matches(cell);
            match second {
                None => first,
                Some((Join::And, second)) => first && second.matches(cell),
                Some((Join::Or, second)) => first || second.matches(cell),
            }
        }
    }
}

/// What a column that holds a filter other than the ones applied is called
/// in a message.
pub(super) fn kind_name(kind: &str) -> &str {
    match kind {
        "top10" => "top 10",
        "dynamicFilter" => "dynamic (average or date)",
        "colorFilter" => "colour",
        "iconFilter" => "icon",
        "dateGroupItem" => "date",
        other => other,
    }
}
