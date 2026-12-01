//! `copy_style`: the entry of the edit map that gives the cells of `to` the
//! whole style of one cell of the workbook, on another sheet too
//! (`"Template!A1"`), or of a range the target tiles (`"A5:H5"` for
//! `"A20:H22"`).

use oxoffice_xlsx::WorksheetMut;
use serde_json::{Map, Value};

/// The style of `from` given to the cells of `to`.
#[derive(Debug, PartialEq)]
pub(crate) struct CopyStyle {
    from: String,
    to: String,
}

impl CopyStyle {
    pub(crate) fn apply(&self, sheet: &mut WorksheetMut<'_>) -> oxoffice_xlsx::Result<()> {
        sheet.copy_style(&self.from, &self.to)
    }
}

/// The entry, when it is a `copy_style` one.
pub(crate) fn parse(entry: &Map<String, Value>) -> std::result::Result<Option<CopyStyle>, String> {
    if !entry.contains_key("copy_style") {
        return Ok(None);
    }
    if let Some(other) = entry
        .keys()
        .find(|key| !["sheet", "copy_style", "to"].contains(&key.as_str()))
    {
        return Err(format!("{other} does not go with copy_style"));
    }
    let text = |key: &str| match entry.get(key) {
        Some(Value::String(text)) => Ok(text.clone()),
        _ => Err(format!(
            "{key} is a string: copy_style is the cell or range whose style is copied (\"A1\", \"Template!A5:H5\"), to the range that takes it (\"B2:B10\")"
        )),
    };
    Ok(Some(CopyStyle {
        from: text("copy_style")?,
        to: text("to")?,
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
    fn an_entry_names_the_cell_to_copy_and_the_range_that_takes_it() {
        assert_eq!(
            parse(&entry(
                r#"{"sheet": "Data", "copy_style": "'My Sheet'!A1", "to": "B2:B10"}"#
            ))
            .unwrap(),
            Some(CopyStyle {
                from: "'My Sheet'!A1".to_owned(),
                to: "B2:B10".to_owned()
            })
        );
        assert_eq!(
            parse(&entry(r#"{"range": "A1", "clear": "all"}"#)).unwrap(),
            None
        );
        for (json, message) in [
            (r#"{"copy_style": "A1"}"#, "to is a string"),
            (r#"{"copy_style": 1, "to": "B1"}"#, "copy_style is a string"),
            (
                r#"{"copy_style": "A1", "to": "B1", "range": "C1"}"#,
                "range does not go with copy_style",
            ),
        ] {
            assert!(parse(&entry(json)).unwrap_err().contains(message), "{json}");
        }
    }
}
