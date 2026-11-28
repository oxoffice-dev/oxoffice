//! A `filterColumn` read as a [`Criterion`] and a [`Criterion`] written as
//! the children of a `filterColumn`.

use oxoffice_numfmt::{DateSystem, DateTime};
use oxoffice_xlsx_calc::number_to_text;
use oxoffice_xlsx_oxml::{Element, Node, prefix_of_name, qualified};

use super::{Comparison, Criterion, FilterOperator, Join};
use crate::{Error, Result, Value};

/// What a `filters` element lists: a text, or a day.
pub(super) enum Item {
    Text(String),
    Day(DateTime),
}

/// The element of a `filterColumn` that is its criterion: not `extLst`.
pub(super) fn criterion_element(column: &Element) -> Option<&Element> {
    column.elements().find(|child| !child.tag.is("extLst"))
}

/// The criterion a `filterColumn` holds, `None` when it holds none (the
/// column only keeps its buttons).
pub(super) fn read(column: &Element, system: DateSystem) -> Option<Criterion> {
    let child = criterion_element(column)?;
    let other = |kind: &str| {
        Some(Criterion::Other {
            kind: kind.to_owned(),
        })
    };
    match child.tag.local_name().as_str() {
        "filters" => {
            let blanks = child.tag.bool("blank").unwrap_or(false);
            let mut values = Vec::new();
            for item in child.elements() {
                match item.tag.local_name().as_str() {
                    "filter" => values.push(Value::Text(item.tag.get("val").unwrap_or_default())),
                    "dateGroupItem"
                        if item.tag.get("dateTimeGrouping").as_deref() == Some("day") =>
                    {
                        let part = |name: &str| item.tag.u32(name);
                        let day = DateTime {
                            year: part("year")? as i32,
                            month: part("month")?,
                            day: part("day")?,
                            hour: 0,
                            minute: 0,
                            second: 0,
                            millisecond: 0,
                        };
                        values.push(Value::Number(system.to_serial(day)?));
                    }
                    _ => return other("dateGroupItem"),
                }
            }
            if child
                .tag
                .get("calendarType")
                .is_some_and(|kind| kind != "gregorian")
            {
                return other("dateGroupItem");
            }
            Some(if values.is_empty() && blanks {
                Criterion::Blanks
            } else {
                Criterion::Values { values, blanks }
            })
        }
        "customFilters" => {
            let items: Vec<&Element> = child.elements_named("customFilter").collect();
            let join = if child.tag.bool("and").unwrap_or(false) {
                Join::And
            } else {
                Join::Or
            };
            let first = comparison(items.first()?)?;
            if items.len() == 1
                && first.operator == FilterOperator::NotEqual
                && first.operand == Value::Text(" ".to_owned())
            {
                return Some(Criterion::NonBlanks);
            }
            match items.len() {
                1 => Some(Criterion::Custom {
                    first,
                    second: None,
                }),
                2 => Some(Criterion::Custom {
                    first,
                    second: Some((join, comparison(items[1])?)),
                }),
                _ => other("customFilters"),
            }
        }
        name => other(name),
    }
}

/// A `customFilter`, its begins, ends and contains read back from the
/// wildcards Excel stores them as.
fn comparison(item: &Element) -> Option<Comparison> {
    let val = item.tag.get("val").unwrap_or_default();
    // The literal text a wildcard-free pattern stands for: `~` escapes `*`,
    // `?` and `~`, a bare `*` or `?` is a wildcard.
    let literal = |text: &str| -> Option<String> {
        let mut out = String::new();
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            match c {
                '~' => out.push(chars.next().filter(|n| matches!(n, '*' | '?' | '~'))?),
                '*' | '?' => return None,
                c => out.push(c),
            }
        }
        Some(out)
    };
    let (operator, operand) = match item.tag.get("operator").as_deref().unwrap_or("equal") {
        "equal" => {
            let (starts, ends) = (val.starts_with('*'), val.ends_with('*'));
            let inner = |from: usize, to: usize| literal(&val[from..to]);
            if val.len() > 2 && starts && ends && inner(1, val.len() - 1).is_some() {
                (
                    FilterOperator::Contains,
                    inner(1, val.len() - 1).unwrap_or_default(),
                )
            } else if val.len() > 1 && starts && !ends && inner(1, val.len()).is_some() {
                (
                    FilterOperator::EndsWith,
                    inner(1, val.len()).unwrap_or_default(),
                )
            } else if val.len() > 1 && ends && !starts && inner(0, val.len() - 1).is_some() {
                (
                    FilterOperator::BeginsWith,
                    inner(0, val.len() - 1).unwrap_or_default(),
                )
            } else {
                (FilterOperator::Equal, val)
            }
        }
        "notEqual" => match val
            .strip_prefix('*')
            .and_then(|rest| rest.strip_suffix('*'))
            .and_then(literal)
        {
            Some(rest) if val.len() > 2 => (FilterOperator::NotContains, rest),
            _ => (FilterOperator::NotEqual, val),
        },
        "lessThan" => (FilterOperator::Less, val),
        "lessThanOrEqual" => (FilterOperator::LessEqual, val),
        "greaterThan" => (FilterOperator::Greater, val),
        "greaterThanOrEqual" => (FilterOperator::GreaterEqual, val),
        _ => return None,
    };
    let numeric = operand
        .starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '+' | '.'))
        .then(|| operand.parse::<f64>().ok().filter(|n| n.is_finite()))
        .flatten();
    Some(Comparison {
        operator,
        operand: numeric.map_or(Value::Text(operand), Value::Number),
    })
}

/// What a comparison is as the file stores it: the `operator` (`equal` is
/// the default) and the `val`.
pub(super) fn stored(comparison: &Comparison) -> Result<(&'static str, String)> {
    let text = match &comparison.operand {
        Value::Number(number) if number.is_finite() => number_to_text(*number),
        Value::Text(text) => text.clone(),
        other => {
            return Err(Error::InvalidArgument(format!(
                "the operand of a comparison is a number or a text, not {other:?}"
            )));
        }
    };
    let wild = matches!(
        comparison.operator,
        FilterOperator::BeginsWith
            | FilterOperator::EndsWith
            | FilterOperator::Contains
            | FilterOperator::NotContains
    );
    if wild && !matches!(comparison.operand, Value::Text(_)) {
        return Err(Error::InvalidArgument(
            "begins with, ends with and contains take a text".to_owned(),
        ));
    }
    let escaped: String = text
        .chars()
        .flat_map(|c| {
            let escape = wild && matches!(c, '*' | '?' | '~');
            escape.then_some('~').into_iter().chain([c])
        })
        .collect();
    Ok(match comparison.operator {
        FilterOperator::Equal => ("equal", text),
        FilterOperator::NotEqual => ("notEqual", text),
        FilterOperator::Less => ("lessThan", text),
        FilterOperator::LessEqual => ("lessThanOrEqual", text),
        FilterOperator::Greater => ("greaterThan", text),
        FilterOperator::GreaterEqual => ("greaterThanOrEqual", text),
        FilterOperator::BeginsWith => ("equal", format!("{escaped}*")),
        FilterOperator::EndsWith => ("equal", format!("*{escaped}")),
        FilterOperator::Contains => ("equal", format!("*{escaped}*")),
        FilterOperator::NotContains => ("notEqual", format!("*{escaped}*")),
    })
}

fn custom_filter(prefix: &str, operator: &str, val: &str) -> Element {
    let mut element = Element::new(&qualified(prefix, "customFilter"));
    element
        .tag
        .set("operator", (operator != "equal").then_some(operator));
    element.tag.set("val", Some(val));
    element
}

/// The element a criterion is written as, under a `filterColumn` named with
/// `prefix`. `Other` is never written.
pub(super) fn write(criterion: &Criterion, prefix: &str, items: Vec<Item>) -> Result<Element> {
    Ok(match criterion {
        Criterion::Values { blanks, .. } => {
            let mut filters = Element::new(&qualified(prefix, "filters"));
            filters.tag.set_bool("blank", blanks.then_some(true));
            for item in items {
                let mut element;
                match item {
                    Item::Text(text) => {
                        element = Element::new(&qualified(prefix, "filter"));
                        element.tag.set("val", Some(&text));
                    }
                    Item::Day(day) => {
                        element = Element::new(&qualified(prefix, "dateGroupItem"));
                        element.tag.set("year", Some(&day.year.to_string()));
                        element.tag.set("month", Some(&day.month.to_string()));
                        element.tag.set("day", Some(&day.day.to_string()));
                        element.tag.set("dateTimeGrouping", Some("day"));
                    }
                }
                filters.children.push(Node::Element(element));
            }
            filters
        }
        Criterion::Blanks => {
            let mut filters = Element::new(&qualified(prefix, "filters"));
            filters.tag.set_bool("blank", Some(true));
            filters
        }
        Criterion::NonBlanks => {
            let mut custom = Element::new(&qualified(prefix, "customFilters"));
            custom
                .children
                .push(Node::Element(custom_filter(prefix, "notEqual", " ")));
            custom
        }
        Criterion::Custom { first, second } => {
            let mut custom = Element::new(&qualified(prefix, "customFilters"));
            let (operator, val) = stored(first)?;
            custom
                .children
                .push(Node::Element(custom_filter(prefix, operator, &val)));
            if let Some((join, second)) = second {
                custom
                    .tag
                    .set_bool("and", (*join == Join::And).then_some(true));
                let (operator, val) = stored(second)?;
                custom
                    .children
                    .push(Node::Element(custom_filter(prefix, operator, &val)));
            }
            custom
        }
        Criterion::Other { .. } => {
            return Err(Error::Refused(
                "a criterion of another kind (top 10, average, colour, icon, date) is read from a file, not written: set a values, custom or blanks criterion".to_owned(),
            ));
        }
    })
}

/// The prefix a `filterColumn` of `filter` is written with.
pub(super) fn prefix_of(filter: &Element) -> String {
    prefix_of_name(&filter.tag.name()).to_owned()
}
