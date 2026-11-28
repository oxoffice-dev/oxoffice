//! Whether a cell passes a criterion.

use std::collections::HashSet;

use oxoffice_numfmt::DateSystem;
use oxoffice_xlsx_calc::{Criterion as Matcher, Value as CalcValue, number_to_text};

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
        first: Matcher,
        second: Option<(Join, Matcher)>,
    },
    Blanks,
    NonBlanks,
}

/// The `COUNTIF` criterion a comparison stands for.
fn matcher(comparison: &Comparison, system: DateSystem) -> Result<Matcher> {
    let (operator, val) = stored(comparison)?;
    let prefix = match operator {
        "notEqual" => "<>",
        "lessThan" => "<",
        "lessThanOrEqual" => "<=",
        "greaterThan" => ">",
        "greaterThanOrEqual" => ">=",
        _ => "=",
    };
    Matcher::new(&CalcValue::Text(format!("{prefix}{val}")), system).map_err(|_| {
        Error::InvalidArgument(format!(
            "a text of a comparison is at most 255 characters, not {}",
            val.chars().count()
        ))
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
                    Value::Boolean(boolean) => {
                        texts.insert(if *boolean { "true" } else { "false" }.to_owned());
                    }
                    other => {
                        return Err(Error::InvalidArgument(format!(
                            "a value of a filter is a text, a number or a boolean, not {other:?}"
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
                            || number_to_text(n) == cell.text
                    }))
            }
        },
        Compiled::Custom { first, second } => {
            let value = cell.map_or(CalcValue::Empty, |cell| from_cell(&cell.value));
            let first = first.matches(&value);
            match second {
                None => first,
                Some((Join::And, second)) => first && second.matches(&value),
                Some((Join::Or, second)) => first || second.matches(&value),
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
