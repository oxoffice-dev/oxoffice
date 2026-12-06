//! `sort`: the rows of a range, a table or the sheet's filter ordered by
//! one or more columns (piece 10b of #724), and the entry of the edit map
//! that does the same.

use std::path::PathBuf;

use clap::Args;
use oxoffice_cli_support::ensure_output_paths_allowed;
use oxoffice_xlsx::{ColumnKey, SortKey, SortSpec, Target, WorksheetMut};
use serde_json::{Map, json};

use crate::{Output, OutputArgs, Result, sheet_or_first};

#[derive(Args)]
pub(crate) struct SortArgs {
    file: PathBuf,
    /// The rows to sort, such as A1:F20: exactly this range, never widened
    /// (not with --table or --filter)
    #[arg(conflicts_with_all = ["table", "filter"])]
    range: Option<String>,
    /// A column to sort by, the main one first: a letter, or name=TEXT for
    /// the text of a header cell; add :desc for descending (`C:desc`)
    #[arg(long = "by", value_name = "COLUMN[:desc]", required = true)]
    by: Vec<String>,
    /// The first row of the range is a header and stays (a table and a
    /// filter always have one: it is required for them)
    #[arg(long)]
    header: bool,
    /// Lower case before upper case at equal letters
    #[arg(long)]
    case_sensitive: bool,
    /// Sort the body of this table
    #[arg(long, conflicts_with = "filter")]
    table: Option<String>,
    /// Sort the body of the sheet's autofilter
    #[arg(long)]
    filter: bool,
    /// The sheet, by name or number from 1 (the first visible worksheet by default)
    #[arg(long)]
    sheet: Option<String>,
    #[command(flatten)]
    output: OutputArgs,
}

/// A key as `--by` spells it: `C`, `C:desc`, `name=Amount:asc`.
fn key(text: &str) -> std::result::Result<SortKey, String> {
    let lower = text.to_ascii_lowercase();
    let (column, descending) = if lower.ends_with(":desc") {
        (&text[..text.len() - 5], true)
    } else if lower.ends_with(":asc") {
        (&text[..text.len() - 4], false)
    } else {
        (text, false)
    };
    let column = match column.split_once('=') {
        Some((name, header)) if name.eq_ignore_ascii_case("name") && !header.is_empty() => {
            ColumnKey::Header(header.to_owned())
        }
        Some(_) => return Err(format!("{text:?}: a header is spelled name=TEXT")),
        None if column.is_empty() => return Err("a column is a letter such as C".to_owned()),
        None => ColumnKey::Letter(column.to_owned()),
    };
    Ok(SortKey { column, descending })
}

fn keys(texts: &[String]) -> std::result::Result<Vec<SortKey>, String> {
    texts.iter().map(|text| key(text)).collect()
}

pub(crate) fn run(args: SortArgs) -> Result<()> {
    let spec = SortSpec {
        keys: keys(&args.by)?,
        header: args.header,
        case_sensitive: args.case_sensitive,
    };
    let range = match (&args.range, &args.table, args.filter) {
        (Some(_), _, _) | (None, Some(_), _) | (None, None, true) => args.range.as_deref(),
        _ => return Err("name what to sort: a RANGE, --table NAME or --filter".into()),
    };
    let target = match (range, args.table.as_deref()) {
        (Some(range), _) => Target::Range(range),
        (None, Some(table)) => Target::Table(table),
        (None, None) => Target::Sheet,
    };
    let output: Output = args.output.into();
    ensure_output_paths_allowed(std::slice::from_ref(&output.path), &args.file, output.force)?;
    let mut workbook = crate::open_workbook(&args.file)?;
    let position = sheet_or_first(&workbook, args.sheet.as_deref())?.position();
    let mut sheet = workbook
        .sheet_at_mut(position)
        .expect("a position just found");
    let done = sheet.sort(target, &spec)?;
    output.save(
        &mut workbook,
        "sort",
        json!({"sheet": position + 1, "moved": done.moved, "rows": done.rows}),
    )
}

// The edit map -------------------------------------------------------------

/// What an entry of the edit map sorts.
#[derive(Debug, PartialEq)]
pub(crate) struct SortOp {
    range: Option<String>,
    table: Option<String>,
    spec: SortSpec,
}

type Entry = Map<String, serde_json::Value>;

/// The entry as a sort, `None` when it is not one. `"sort"` is the range, or
/// `true` with `"table"` (a name) or `"filter": true` in its place.
pub(crate) fn parse(entry: &Entry) -> std::result::Result<Option<SortOp>, String> {
    let Some(what) = entry.get("sort") else {
        return Ok(None);
    };
    if let Some(key) = entry.keys().find(|key| {
        ![
            "sort",
            "by",
            "header",
            "case_sensitive",
            "table",
            "filter",
            "sheet",
        ]
        .contains(&key.as_str())
    }) {
        return Err(format!("{key} does not go with a sort entry"));
    }
    let flag = |name: &str| match entry.get(name) {
        None => Ok(false),
        Some(serde_json::Value::Bool(flag)) => Ok(*flag),
        Some(_) => Err(format!("{name} is true or false")),
    };
    let table = match entry.get("table") {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::String(name)) => Some(name.clone()),
        Some(_) => return Err("table is a table name".to_owned()),
    };
    let (range, filter) = match what {
        serde_json::Value::String(range) => (Some(range.clone()), flag("filter")?),
        serde_json::Value::Bool(true) => (None, flag("filter")?),
        _ => {
            return Err(
                "sort is a range such as \"A1:F20\", or true with \"table\" or \"filter\": true"
                    .to_owned(),
            );
        }
    };
    match (&range, &table, filter) {
        (Some(_), None, false) | (None, Some(_), false) | (None, None, true) => {}
        _ => {
            return Err("a sort names one of a range, a \"table\" or \"filter\": true".to_owned());
        }
    }
    let by = entry
        .get("by")
        .and_then(serde_json::Value::as_array)
        .filter(|by| !by.is_empty())
        .ok_or("by is a list of keys, such as [{\"column\": \"C\", \"descending\": true}]")?;
    let keys = by
        .iter()
        .map(|item| {
            let serde_json::Value::Object(item) = item else {
                return Err(
                    "a key is an object: {\"column\": \"C\"} or {\"header\": \"Amount\"}"
                        .to_owned(),
                );
            };
            if let Some(extra) = item
                .keys()
                .find(|key| !["column", "header", "descending"].contains(&key.as_str()))
            {
                return Err(format!("{extra} does not go in a key"));
            }
            let column = match (item.get("column"), item.get("header")) {
                (Some(serde_json::Value::String(letter)), None) => {
                    ColumnKey::Letter(letter.clone())
                }
                (None, Some(serde_json::Value::String(text))) => ColumnKey::Header(text.clone()),
                _ => return Err("a key names its column (\"C\") or its \"header\"".to_owned()),
            };
            let descending = match item.get("descending") {
                None => false,
                Some(serde_json::Value::Bool(flag)) => *flag,
                Some(_) => return Err("descending is true or false".to_owned()),
            };
            Ok(SortKey { column, descending })
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(Some(SortOp {
        range,
        table,
        spec: SortSpec {
            keys,
            header: flag("header")?,
            case_sensitive: flag("case_sensitive")?,
        },
    }))
}

impl SortOp {
    pub(crate) fn apply(&self, sheet: &mut WorksheetMut<'_>) -> oxoffice_xlsx::Result<()> {
        let target = match (&self.range, &self.table) {
            (Some(range), _) => Target::Range(range),
            (None, Some(table)) => Target::Table(table),
            (None, None) => Target::Sheet,
        };
        sheet.sort(target, &self.spec).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(json: &str) -> std::result::Result<Option<SortOp>, String> {
        let serde_json::Value::Object(map) = serde_json::from_str(json).unwrap() else {
            panic!("an object");
        };
        parse(&map)
    }

    #[test]
    fn a_key_is_a_letter_or_a_header_with_its_direction() {
        for (text, expected) in [
            ("C", (ColumnKey::Letter("C".into()), false)),
            ("c:DESC", (ColumnKey::Letter("c".into()), true)),
            (
                "name=Unit price:desc",
                (ColumnKey::Header("Unit price".into()), true),
            ),
            ("NAME=a:b", (ColumnKey::Header("a:b".into()), false)),
        ] {
            let key = key(text).unwrap();
            assert_eq!((key.column, key.descending), expected, "{text}");
        }
        assert!(key("x=y").is_err() && key(":desc").is_err());
    }

    #[test]
    fn an_entry_sorts_a_range_a_table_or_the_filter() {
        let by = r#""by": [{"column": "C", "descending": true}, {"header": "Name"}]"#;
        let op = entry(&format!(r#"{{"sort": "A1:F20", {by}, "header": true}}"#))
            .unwrap()
            .unwrap();
        assert_eq!(op.range.as_deref(), Some("A1:F20"));
        assert!(op.spec.header && !op.spec.case_sensitive);
        assert_eq!(op.spec.keys.len(), 2);
        assert_eq!(op.spec.keys[1].column, ColumnKey::Header("Name".into()));
        let table = entry(&format!(
            r#"{{"sort": true, "table": "T", {by}, "header": true}}"#
        ))
        .unwrap()
        .unwrap();
        assert_eq!(table.table.as_deref(), Some("T"));
        let filter = entry(&format!(
            r#"{{"sort": true, "filter": true, {by}, "header": true}}"#
        ))
        .unwrap()
        .unwrap();
        assert_eq!((filter.range, filter.table), (None, None));
        assert_eq!(entry(r#"{"cell": "A1", "value": 1}"#).unwrap(), None);
        for (json, message) in [
            (r#"{"sort": "A1:F20"}"#, "by is a list"),
            (r#"{"sort": true, "by": [{"column": "C"}]}"#, "names one of"),
            (
                r#"{"sort": "A1:B2", "table": "T", "by": [{"column": "C"}]}"#,
                "names one of",
            ),
            (
                r#"{"sort": "A1:B2", "by": [{"column": "C", "x": 1}]}"#,
                "does not go in a key",
            ),
            (r#"{"sort": "A1:B2", "by": [{}]}"#, "names its column"),
            (
                r#"{"sort": "A1:B2", "by": [{"column": "C"}], "width": 1}"#,
                "width does not go",
            ),
        ] {
            let error = entry(json).unwrap_err();
            assert!(error.contains(message), "{json}: {error}");
        }
    }
}
