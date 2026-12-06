//! `copy-rows`: rows copied like a block, inserted before another row or
//! written over rows (#846), and the entry of the edit map that does the
//! same.

use std::path::PathBuf;

use clap::Args;
use oxoffice_cli_support::ensure_output_paths_allowed;
use oxoffice_xlsx::{CopyRowsOptions, WorksheetMut};
use serde_json::{Map, Value, json};

use crate::{Output, OutputArgs, Result, sheet_or_first};

#[derive(Args)]
pub(crate) struct CopyRowsArgs {
    file: PathBuf,
    /// The rows to copy, as Excel's selection reads: `5`, `5:9`
    rows: String,
    /// The first row of the copy, such as `20`: the copy is inserted before it
    /// (every reference follows, as `insert-rows` does), or written over the
    /// rows from it with --overwrite
    #[arg(long, value_name = "ROW")]
    to: String,
    /// The sheet, by name or number from 1 (the first visible worksheet by default)
    #[arg(long)]
    sheet: Option<String>,
    /// Write the copy over the rows from --to, whole rows replaced, instead of
    /// inserting it before them
    #[arg(long)]
    overwrite: bool,
    /// Copy the formats only: inserted rows hold no value and no formula; rows
    /// written over keep their values and formulas and take the formats
    #[arg(long)]
    formats_only: bool,
    #[command(flatten)]
    output: OutputArgs,
}

pub(crate) fn run(args: CopyRowsArgs) -> Result<()> {
    let options = CopyRowsOptions {
        insert: !args.overwrite,
        contents: !args.formats_only,
    };
    let output: Output = args.output.into();
    ensure_output_paths_allowed(std::slice::from_ref(&output.path), &args.file, output.force)?;
    let mut workbook = crate::open_workbook(&args.file)?;
    let position = sheet_or_first(&workbook, args.sheet.as_deref())?.position();
    let mut sheet = workbook
        .sheet_at_mut(position)
        .expect("a position just found");
    sheet.copy_rows(&args.rows, &args.to, options)?;
    let name = sheet.name().to_owned();
    output.save(
        &mut workbook,
        "copy-rows",
        json!({
            "sheet": position + 1,
            "name": name,
            "rows": args.rows,
            "to": args.to,
            "insert": options.insert,
            "contents": options.contents,
        }),
    )
}

// The edit map -------------------------------------------------------------

/// What an entry of the edit map copies, and where.
#[derive(Debug, PartialEq)]
pub(crate) struct CopyRows {
    rows: String,
    to: String,
    options: CopyRowsOptions,
}

impl CopyRows {
    pub(crate) fn apply(&self, sheet: &mut WorksheetMut<'_>) -> oxoffice_xlsx::Result<()> {
        sheet.copy_rows(&self.rows, &self.to, self.options)
    }
}

/// The entry, when it is a `copy_rows` one.
pub(crate) fn parse(entry: &Map<String, Value>) -> std::result::Result<Option<CopyRows>, String> {
    if !entry.contains_key("copy_rows") {
        return Ok(None);
    }
    if let Some(other) = entry
        .keys()
        .find(|key| !["sheet", "copy_rows", "to", "insert", "contents"].contains(&key.as_str()))
    {
        return Err(format!("{other} does not go with copy_rows"));
    }
    let text = |key: &str| match entry.get(key) {
        Some(Value::String(text)) => Ok(text.clone()),
        _ => Err(format!(
            "{key} is a string: copy_rows is the rows to copy (\"5:9\"), to the first row of the copy (\"20\")"
        )),
    };
    let flag = |key: &str| match entry.get(key) {
        None => Ok(true),
        Some(Value::Bool(flag)) => Ok(*flag),
        Some(_) => Err(format!("{key} is true or false")),
    };
    Ok(Some(CopyRows {
        rows: text("copy_rows")?,
        to: text("to")?,
        options: CopyRowsOptions {
            insert: flag("insert")?,
            contents: flag("contents")?,
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(json: &str) -> Map<String, Value> {
        match serde_json::from_str(json).unwrap() {
            Value::Object(entry) => entry,
            _ => panic!("an object"),
        }
    }

    #[test]
    fn an_entry_names_the_rows_to_copy_where_and_how() {
        let copy = |insert, contents| CopyRows {
            rows: "5:9".to_owned(),
            to: "20".to_owned(),
            options: CopyRowsOptions { insert, contents },
        };
        assert_eq!(
            parse(&entry(r#"{"copy_rows": "5:9", "to": "20"}"#)).unwrap(),
            Some(copy(true, true))
        );
        assert_eq!(
            parse(&entry(
                r#"{"sheet": 2, "copy_rows": "5:9", "to": "20", "insert": false, "contents": false}"#
            ))
            .unwrap(),
            Some(copy(false, false))
        );
        assert_eq!(parse(&entry(r#"{"insert_rows": "5"}"#)).unwrap(), None);
        for (json, message) in [
            (r#"{"copy_rows": "5:9"}"#, "to is a string"),
            (r#"{"copy_rows": "5:9", "to": 20}"#, "to is a string"),
            (r#"{"copy_rows": 5, "to": "20"}"#, "copy_rows is a string"),
            (
                r#"{"copy_rows": "5", "to": "20", "insert": "no"}"#,
                "insert is true or false",
            ),
            (
                r#"{"copy_rows": "5", "to": "20", "range": "A1"}"#,
                "range does not go with copy_rows",
            ),
        ] {
            assert!(parse(&entry(json)).unwrap_err().contains(message), "{json}");
        }
    }
}
