//! `filter`: the autofilter of a sheet or a table (piece 10a of #724), its
//! criteria and the rows it hides, and the entries of the edit map that
//! write them.

use std::io::{self, Write};
use std::path::PathBuf;

use clap::{Args, Subcommand};
use oxoffice_cli_support::{ensure_output_paths_allowed, json_envelope};
use oxoffice_xlsx::{
    Col, Comparison, Criterion, FilterOperator, Join, Target, Value, WorksheetMut,
};
use serde_json::{Map, json};

use crate::{Output, OutputArgs, Result, sheet_or_first};

/// The sheet and the table a filter command is about.
#[derive(Args)]
pub(crate) struct At {
    /// The sheet, by name or number from 1 (the first visible worksheet by default)
    #[arg(long)]
    sheet: Option<String>,
    /// The filter of this table instead of the sheet's
    #[arg(long)]
    table: Option<String>,
}

/// The criterion of `filter where`: one of the groups below.
#[derive(Args)]
pub(crate) struct CriterionArgs {
    /// The checked items, separated by commas (a number is a number)
    #[arg(long, value_name = "A,B")]
    values: Option<String>,
    /// With --values: the empty cells pass too
    #[arg(long)]
    blanks: bool,
    #[arg(long, value_name = "V")]
    equals: Option<String>,
    #[arg(long, value_name = "V")]
    not_equals: Option<String>,
    #[arg(long, value_name = "V")]
    gt: Option<String>,
    #[arg(long, value_name = "V")]
    ge: Option<String>,
    #[arg(long, value_name = "V")]
    lt: Option<String>,
    #[arg(long, value_name = "V")]
    le: Option<String>,
    #[arg(long, value_name = "TEXT")]
    begins: Option<String>,
    #[arg(long, value_name = "TEXT")]
    ends: Option<String>,
    #[arg(long, value_name = "TEXT")]
    contains: Option<String>,
    #[arg(long, value_name = "TEXT")]
    not_contains: Option<String>,
    /// Two comparisons both pass
    #[arg(long, conflicts_with = "or")]
    and: bool,
    /// Either of two comparisons passes
    #[arg(long)]
    or: bool,
    /// Only the empty cells pass
    #[arg(long)]
    blanks_only: bool,
    /// Everything but the empty cells passes
    #[arg(long)]
    non_blanks: bool,
}

#[derive(Subcommand)]
#[allow(clippy::large_enum_variant)]
pub(crate) enum FilterCommand {
    /// Put an autofilter on a range: its first row is the header, no row is hidden
    ///
    /// Python: `Worksheet.set_autofilter`.
    Set {
        /// The range with its header row, such as A1:F20
        range: String,
        #[command(flatten)]
        at: At,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// List the filter: its range, the criterion of each column, the rows it hides
    ///
    /// Python: `Worksheet.autofilter`.
    Show {
        #[command(flatten)]
        at: At,
        #[arg(long)]
        json: bool,
    },
    /// Remove the filter and show its rows (a collapsed group stays collapsed)
    ///
    /// Python: `Worksheet.remove_autofilter`.
    Remove {
        #[command(flatten)]
        at: At,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Filter a column and hide the rows that do not pass
    ///
    /// The column is a letter, or --header with the text of its header cell.
    /// Two comparisons (--gt, --lt...) take --and or --or; a filter of another
    /// kind (top 10, average, colour, icon, date) is listed, kept, and never
    /// written.
    ///
    /// Values not known to be current are calculated first; a formula in the column that cannot be calculated (a
    /// function not computed yet, or calculation set to manual) is refused, naming its cell.
    ///
    /// Python: `Worksheet.set_filter`.
    Where {
        /// The column letter, such as C
        column: Option<String>,
        /// The column by the text of its header cell
        #[arg(long)]
        header: Option<String>,
        #[command(flatten)]
        criterion: CriterionArgs,
        #[command(flatten)]
        at: At,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Take the criterion off a column, or off every column
    ///
    /// Python: `Worksheet.clear_filter`.
    Clear {
        column: Option<String>,
        #[arg(long)]
        header: Option<String>,
        #[command(flatten)]
        at: At,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Apply the filter again: the rows that pass show, the others hide
    ///
    /// Python: `Worksheet.reapply_filter`.
    Reapply {
        #[command(flatten)]
        at: At,
        #[command(flatten)]
        output: OutputArgs,
    },
}

fn column<'a>(letter: &'a Option<String>, header: &'a Option<String>) -> Result<Col<'a>> {
    match (letter, header) {
        (Some(letter), None) => Ok(Col::Letter(letter)),
        (None, Some(header)) => Ok(Col::Header(header)),
        _ => Err("name the column by its letter, or by --header".into()),
    }
}

/// A number when the text reads as one, else the text.
fn operand(text: &str) -> Value {
    text.parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())
        .map_or_else(|| Value::Text(text.to_owned()), Value::Number)
}

fn criterion(args: &CriterionArgs) -> Result<Criterion> {
    let comparisons: Vec<Comparison> = [
        (&args.equals, FilterOperator::Equal),
        (&args.not_equals, FilterOperator::NotEqual),
        (&args.gt, FilterOperator::Greater),
        (&args.ge, FilterOperator::GreaterEqual),
        (&args.lt, FilterOperator::Less),
        (&args.le, FilterOperator::LessEqual),
        (&args.begins, FilterOperator::BeginsWith),
        (&args.ends, FilterOperator::EndsWith),
        (&args.contains, FilterOperator::Contains),
        (&args.not_contains, FilterOperator::NotContains),
    ]
    .into_iter()
    .filter_map(|(text, operator)| {
        text.as_deref().map(|text| Comparison {
            operator,
            operand: operand(text),
        })
    })
    .collect();
    let kinds = usize::from(args.values.is_some())
        + usize::from(!comparisons.is_empty())
        + usize::from(args.blanks_only)
        + usize::from(args.non_blanks);
    if kinds != 1 {
        return Err("give one criterion: --values, a comparison (--equals, --gt, --begins...), --blanks-only or --non-blanks".into());
    }
    if let Some(values) = &args.values {
        return Ok(Criterion::Values {
            values: values.split(',').map(operand).collect(),
            blanks: args.blanks,
        });
    }
    if args.blanks_only {
        return Ok(Criterion::Blanks);
    }
    if args.non_blanks {
        return Ok(Criterion::NonBlanks);
    }
    let mut comparisons = comparisons.into_iter();
    let first = comparisons.next().expect("a comparison");
    let second = match comparisons.next() {
        None => None,
        Some(_) if comparisons.len() > 0 => {
            return Err("a custom filter has at most two comparisons".into());
        }
        Some(second) => match (args.and, args.or) {
            (true, _) => Some((Join::And, second)),
            (_, true) => Some((Join::Or, second)),
            _ => return Err("two comparisons take --and or --or".into()),
        },
    };
    Ok(Criterion::Custom { first, second })
}

/// The letters of a 0-based column.
fn letters(column: u32) -> String {
    oxoffice_xlsx::CellRef::new(0, column)
        .to_string()
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .to_owned()
}

fn target(at: &At) -> Target<'_> {
    at.table.as_deref().map_or(Target::Sheet, Target::Table)
}

/// Opens `file`, edits the sheet `at` names, writes the result.
fn edit(
    file: &PathBuf,
    at: &At,
    output: OutputArgs,
    change: impl FnOnce(&mut WorksheetMut<'_>) -> Result<serde_json::Value>,
) -> Result<()> {
    let output: Output = output.into();
    ensure_output_paths_allowed(std::slice::from_ref(&output.path), file, output.force)?;
    let mut workbook = crate::open_workbook(file)?;
    let position = sheet_or_first(&workbook, at.sheet.as_deref())?.position();
    let mut sheet = workbook
        .sheet_at_mut(position)
        .expect("a position just found");
    let mut detail = change(&mut sheet)?;
    detail["sheet"] = json!(position + 1);
    output.save(&mut workbook, "filter", detail)
}

fn outcome(action: &str, outcome: oxoffice_xlsx::FilterOutcome) -> serde_json::Value {
    json!({"action": action, "shown": outcome.shown, "hidden": outcome.hidden})
}

pub(crate) fn run(file: PathBuf, command: FilterCommand) -> Result<()> {
    match command {
        FilterCommand::Set { range, at, output } => edit(&file, &at, output, |sheet| {
            sheet.set_autofilter(&range)?;
            Ok(json!({"action": "set", "range": range}))
        }),
        FilterCommand::Show { at, json } => show(&file, &at, json),
        FilterCommand::Remove { at, output } => edit(&file, &at, output, |sheet| {
            Ok(outcome("remove", sheet.remove_autofilter(target(&at))?))
        }),
        FilterCommand::Where {
            column: letter,
            header,
            criterion: args,
            at,
            output,
        } => {
            let criterion = criterion(&args)?;
            edit(&file, &at, output, |sheet| {
                let column = column(&letter, &header)?;
                Ok(outcome(
                    "where",
                    sheet.set_filter(target(&at), column, criterion)?,
                ))
            })
        }
        FilterCommand::Clear {
            column: letter,
            header,
            at,
            output,
        } => edit(&file, &at, output, |sheet| {
            let column = if letter.is_some() || header.is_some() {
                Some(column(&letter, &header)?)
            } else {
                None
            };
            Ok(outcome("clear", sheet.clear_filter(target(&at), column)?))
        }),
        FilterCommand::Reapply { at, output } => edit(&file, &at, output, |sheet| {
            Ok(outcome("reapply", sheet.reapply_filter(target(&at))?))
        }),
    }
}

/// A criterion as the text `show` prints and the JSON `criterion` object.
fn criterion_json(criterion: &Criterion) -> serde_json::Value {
    let value = |value: &Value| match value {
        Value::Number(number) => json!(number),
        Value::Text(text) => json!(text),
        other => json!(format!("{other:?}")),
    };
    let comparison = |comparison: &Comparison| json!({"operator": format!("{:?}", comparison.operator), "operand": value(&comparison.operand)});
    match criterion {
        Criterion::Values { values, blanks } => {
            json!({"kind": "values", "values": values.iter().map(value).collect::<Vec<_>>(), "blanks": blanks})
        }
        Criterion::Custom { first, second } => json!({
            "kind": "custom",
            "first": comparison(first),
            "join": second.as_ref().map(|(join, _)| format!("{join:?}")),
            "second": second.as_ref().map(|(_, second)| comparison(second)),
        }),
        Criterion::Blanks => json!({"kind": "blanks"}),
        Criterion::NonBlanks => json!({"kind": "non_blanks"}),
        Criterion::Other { kind } => json!({"kind": "other", "other": kind}),
    }
}

fn show(file: &PathBuf, at: &At, as_json: bool) -> Result<()> {
    let workbook = crate::open_workbook(file)?;
    let sheet = sheet_or_first(&workbook, at.sheet.as_deref())?;
    let filter = sheet.autofilter(target(at))?;
    let hidden: Vec<u32> = match &filter {
        Some(filter) => sheet
            .hidden_rows()?
            .into_iter()
            .filter(|row| (filter.range.first.row + 1..=filter.range.last.row).contains(&row.row))
            .map(|row| row.row + 1)
            .collect(),
        None => Vec::new(),
    };
    let mut out = io::stdout().lock();
    if as_json {
        let record = json_envelope(json!({
            "sheet": sheet.position() + 1,
            "filter": filter.as_ref().map(|filter| json!({
                "range": filter.range.to_string(),
                "columns": filter.columns.iter().map(|column| json!({
                    "column": letters(column.column),
                    "header": column.header,
                    "criterion": criterion_json(&column.criterion),
                })).collect::<Vec<_>>(),
                "hidden_rows": hidden,
            })),
        }))?;
        writeln!(out, "{}", serde_json::to_string_pretty(&record)?)?;
        return Ok(());
    }
    let Some(filter) = filter else {
        writeln!(out, "no filter")?;
        return Ok(());
    };
    writeln!(out, "{}!{}", sheet.name(), filter.range)?;
    for column in &filter.columns {
        writeln!(
            out,
            "{} {}: {}",
            letters(column.column),
            column.header.as_deref().unwrap_or(""),
            criterion_json(&column.criterion)
        )?;
    }
    let rows: Vec<String> = hidden.iter().map(ToString::to_string).collect();
    writeln!(out, "hidden rows: {}", rows.join(", "))?;
    Ok(())
}

// The edit map -------------------------------------------------------------

/// What an entry of the edit map does to a filter.
#[derive(Debug, PartialEq)]
pub(crate) enum FilterOp {
    Set(String),
    Remove(Option<String>),
    Where {
        table: Option<String>,
        column: String,
        criterion: Option<Criterion>,
    },
}

type Entry = Map<String, serde_json::Value>;

fn number_or_text(value: &serde_json::Value, key: &str) -> std::result::Result<Value, String> {
    match value {
        serde_json::Value::Number(number) => number
            .as_f64()
            .map(Value::Number)
            .ok_or_else(|| format!("{key} is a number or a string")),
        serde_json::Value::String(text) => Ok(Value::Text(text.clone())),
        _ => Err(format!("{key} is a number or a string")),
    }
}

/// The entry as a filter operation, `None` when it is not one.
pub(crate) fn parse(entry: &Entry) -> std::result::Result<Option<FilterOp>, String> {
    let table = match entry.get("table") {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(name)) => Some(name.clone()),
        Some(_) => return Err("table is a string".to_owned()),
    };
    let allow = |keys: &[&str]| -> std::result::Result<(), String> {
        match entry
            .keys()
            .find(|key| !keys.contains(&key.as_str()) && *key != "sheet")
        {
            Some(key) => Err(format!("{key} does not go with this filter entry")),
            None => Ok(()),
        }
    };
    if let Some(range) = entry.get("autofilter") {
        allow(&["autofilter"])?;
        let range = range
            .as_str()
            .ok_or("autofilter is a range such as \"A1:F20\"")?;
        return Ok(Some(FilterOp::Set(range.to_owned())));
    }
    let Some(column) = entry.get("filter") else {
        return Ok(None);
    };
    let Some(column) = column.as_str() else {
        allow(&["filter", "table"])?;
        if column.is_null() {
            return Ok(Some(FilterOp::Remove(table)));
        }
        return Err("filter is a column such as \"C\", or null to remove the filter".to_owned());
    };
    let comparison_keys = [
        ("eq", FilterOperator::Equal),
        ("ne", FilterOperator::NotEqual),
        ("gt", FilterOperator::Greater),
        ("ge", FilterOperator::GreaterEqual),
        ("lt", FilterOperator::Less),
        ("le", FilterOperator::LessEqual),
        ("begins", FilterOperator::BeginsWith),
        ("ends", FilterOperator::EndsWith),
        ("contains", FilterOperator::Contains),
        ("not_contains", FilterOperator::NotContains),
    ];
    let mut allowed = vec![
        "filter",
        "table",
        "clear",
        "values",
        "blanks",
        "blanks_only",
        "non_blanks",
    ];
    let mut keys = Vec::new();
    for (key, _) in comparison_keys {
        keys.push(key.to_owned());
        keys.push(format!("and_{key}"));
        keys.push(format!("or_{key}"));
    }
    allowed.extend(keys.iter().map(String::as_str));
    allow(&allowed)?;
    let flag = |key: &str| {
        entry
            .get(key)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    };
    let mut found: Vec<(Option<Join>, Comparison)> = Vec::new();
    for (key, operator) in comparison_keys {
        for (join, name) in [
            (None, key.to_owned()),
            (Some(Join::And), format!("and_{key}")),
            (Some(Join::Or), format!("or_{key}")),
        ] {
            if let Some(value) = entry.get(&name) {
                found.push((
                    join,
                    Comparison {
                        operator,
                        operand: number_or_text(value, &name)?,
                    },
                ));
            }
        }
    }
    let criterion = if flag("clear") {
        if found.len() + usize::from(entry.contains_key("values")) > 0 {
            return Err("clear takes no criterion".to_owned());
        }
        None
    } else if let Some(values) = entry.get("values") {
        let items = values.as_array().ok_or("values is a list")?;
        Some(Criterion::Values {
            values: items
                .iter()
                .map(|item| number_or_text(item, "values"))
                .collect::<std::result::Result<_, _>>()?,
            blanks: flag("blanks"),
        })
    } else if flag("blanks_only") {
        Some(Criterion::Blanks)
    } else if flag("non_blanks") {
        Some(Criterion::NonBlanks)
    } else {
        match found.as_slice() {
            [(None, first)] => Some(Criterion::Custom {
                first: first.clone(),
                second: None,
            }),
            [(None, first), (Some(join), second)] => Some(Criterion::Custom {
                first: first.clone(),
                second: Some((*join, second.clone())),
            }),
            _ => {
                return Err(
                    "a filter entry has \"clear\", \"values\", \"blanks_only\", \"non_blanks\", or one comparison (\"gt\"...) and at most one more (\"and_lt\", \"or_lt\"...)"
                        .to_owned(),
                );
            }
        }
    };
    Ok(Some(FilterOp::Where {
        table,
        column: column.to_owned(),
        criterion,
    }))
}

impl FilterOp {
    pub(crate) fn apply(&self, sheet: &mut WorksheetMut<'_>) -> oxoffice_xlsx::Result<()> {
        match self {
            FilterOp::Set(range) => sheet.set_autofilter(range),
            FilterOp::Remove(table) => sheet
                .remove_autofilter(table.as_deref().map_or(Target::Sheet, Target::Table))
                .map(|_| ()),
            FilterOp::Where {
                table,
                column,
                criterion,
            } => {
                let target = table.as_deref().map_or(Target::Sheet, Target::Table);
                match criterion {
                    Some(criterion) => sheet
                        .set_filter(target, Col::Letter(column), criterion.clone())
                        .map(|_| ()),
                    None => sheet
                        .clear_filter(target, Some(Col::Letter(column)))
                        .map(|_| ()),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(json: &str) -> std::result::Result<Option<FilterOp>, String> {
        let serde_json::Value::Object(map) = serde_json::from_str(json).unwrap() else {
            panic!("an object");
        };
        parse(&map)
    }

    #[test]
    fn an_entry_is_a_filter_a_criterion_a_clear_or_a_removal() {
        let comparison = |operator, operand: Value| Comparison { operator, operand };
        let cases = [
            (
                r#"{"autofilter": "A1:F20"}"#,
                Some(FilterOp::Set("A1:F20".to_owned())),
            ),
            (
                r#"{"filter": "C", "values": ["a", 2], "blanks": true, "table": "T"}"#,
                Some(FilterOp::Where {
                    table: Some("T".to_owned()),
                    column: "C".to_owned(),
                    criterion: Some(Criterion::Values {
                        values: vec![Value::Text("a".to_owned()), Value::Number(2.0)],
                        blanks: true,
                    }),
                }),
            ),
            (
                r#"{"filter": "C", "gt": 100, "and_lt": 500}"#,
                Some(FilterOp::Where {
                    table: None,
                    column: "C".to_owned(),
                    criterion: Some(Criterion::Custom {
                        first: comparison(FilterOperator::Greater, Value::Number(100.0)),
                        second: Some((
                            Join::And,
                            comparison(FilterOperator::Less, Value::Number(500.0)),
                        )),
                    }),
                }),
            ),
            (
                r#"{"filter": "C", "clear": true}"#,
                Some(FilterOp::Where {
                    table: None,
                    column: "C".to_owned(),
                    criterion: None,
                }),
            ),
            (r#"{"filter": null}"#, Some(FilterOp::Remove(None))),
            (r#"{"cell": "A1", "value": 1}"#, None),
        ];
        for (json, expected) in cases {
            assert_eq!(entry(json).unwrap(), expected, "{json}");
        }
        let refused = [
            (r#"{"filter": "C", "gt": 1, "lt": 2}"#, "at most one more"),
            (
                r#"{"filter": "C", "clear": true, "gt": 1}"#,
                "clear takes no criterion",
            ),
            (r#"{"filter": "C", "width": 1}"#, "width does not go with"),
            (r#"{"filter": 3}"#, "filter is a column"),
        ];
        for (json, message) in refused {
            let error = entry(json).unwrap_err();
            assert!(error.contains(message), "{json}: {error}");
        }
    }
}
