//! `show_gridlines`, `tab_color`, `page_setup`, `print_area` and
//! `print_titles`: the entries of the edit map that give a sheet its grid
//! lines, the colour of its tab, its paper, orientation, scale or fit to
//! pages, its headers and footers, and what it prints.

use oxoffice_xlsx::{HeaderFooterPatch, Orientation, PageSetupPatch, WorksheetMut};
use serde_json::{Map, Value};

/// The keys of the edit map that start one of these entries.
pub(crate) const KEYS: [&str; 5] = [
    "show_gridlines",
    "tab_color",
    "page_setup",
    "print_area",
    "print_titles",
];

/// The keys of a `page_setup` object.
const PAGE_KEYS: [&str; 15] = [
    "paper_size",
    "orientation",
    "scale",
    "fit_to_width",
    "fit_to_height",
    "odd_header",
    "odd_footer",
    "even_header",
    "even_footer",
    "first_header",
    "first_footer",
    "different_odd_even",
    "different_first",
    "scale_with_doc",
    "align_with_margins",
];

/// What an entry does to a sheet.
#[derive(Debug, PartialEq)]
pub(crate) enum SetupOp {
    Gridlines(bool),
    TabColor(Option<String>),
    PageSetup(PageSetupPatch),
    /// The ranges, one string with commas between them, or none to clear.
    PrintArea(Option<String>),
    /// The rows and the columns repeated; both none clears.
    PrintTitles {
        rows: Option<String>,
        columns: Option<String>,
    },
}

impl SetupOp {
    pub(crate) fn apply(&self, sheet: &mut WorksheetMut<'_>) -> oxoffice_xlsx::Result<()> {
        match self {
            SetupOp::Gridlines(show) => sheet.set_show_gridlines(*show),
            SetupOp::TabColor(color) => sheet.set_tab_color(color.as_deref()),
            SetupOp::PageSetup(patch) => sheet.set_page_setup(patch),
            SetupOp::PrintArea(ranges) => sheet.set_print_area(ranges.as_deref()),
            SetupOp::PrintTitles { rows, columns } => {
                sheet.set_print_titles(rows.as_deref(), columns.as_deref())
            }
        }
    }
}

fn pages(setup: &Map<String, Value>, key: &str) -> std::result::Result<Option<u32>, String> {
    match setup.get(key) {
        None => Ok(None),
        Some(value) => value
            .as_u64()
            .and_then(|number| u32::try_from(number).ok())
            .map(Some)
            .ok_or_else(|| format!("{key} is a whole number")),
    }
}

fn text(setup: &Map<String, Value>, key: &str) -> std::result::Result<Option<String>, String> {
    match setup.get(key) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("{key} is a string, \"\" removes it")),
    }
}

fn flag(setup: &Map<String, Value>, key: &str) -> std::result::Result<Option<bool>, String> {
    match setup.get(key) {
        None => Ok(None),
        Some(Value::Bool(flag)) => Ok(Some(*flag)),
        Some(_) => Err(format!("{key} is true or false")),
    }
}

/// A string, or a list of strings joined with commas.
fn ranges(value: &Value, key: &str) -> std::result::Result<String, String> {
    match value {
        Value::String(text) => Ok(text.clone()),
        Value::Array(items) => items
            .iter()
            .map(|item| item.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()
            .map(|items| items.join(","))
            .ok_or_else(|| format!("{key} is a range such as \"A1:B10\", or a list of them")),
        _ => Err(format!(
            "{key} is a range such as \"A1:B10\", or a list of them"
        )),
    }
}

/// The titles of a `print_titles` object: a string, or null for none.
fn title(titles: &Map<String, Value>, key: &str) -> std::result::Result<Option<String>, String> {
    match titles.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!(
            "{key} is a span such as \"1:2\" (rows) or \"A:B\" (columns)"
        )),
    }
}

/// The entry of the edit map that sets the view, the page setup or the print
/// area and titles of a sheet.
pub(crate) fn parse(entry: &Map<String, Value>) -> std::result::Result<Option<SetupOp>, String> {
    let named: Vec<&str> = KEYS
        .into_iter()
        .filter(|key| entry.contains_key(*key))
        .collect();
    let key = match named.as_slice() {
        [] => return Ok(None),
        [one] => *one,
        several => {
            return Err(format!(
                "an entry does one thing, and this one has {}",
                several.join(" and ")
            ));
        }
    };
    if let Some(other) = entry.keys().find(|k| *k != key && *k != "sheet") {
        return Err(format!("{other} does not go with {key}"));
    }
    let operation = match (key, &entry[key]) {
        ("show_gridlines", Value::Bool(show)) => SetupOp::Gridlines(*show),
        ("show_gridlines", _) => return Err("show_gridlines is true or false".to_owned()),
        ("tab_color", Value::Null) => SetupOp::TabColor(None),
        ("tab_color", Value::String(color)) => SetupOp::TabColor(Some(color.clone())),
        ("tab_color", _) => {
            return Err("tab_color is a colour such as \"1F77B4\", or null".to_owned());
        }
        ("print_area", Value::Null) => SetupOp::PrintArea(None),
        ("print_area", value) => SetupOp::PrintArea(Some(ranges(value, "print_area")?)),
        ("print_titles", Value::Null) => SetupOp::PrintTitles {
            rows: None,
            columns: None,
        },
        ("print_titles", Value::Object(titles)) => {
            if let Some(other) = titles
                .keys()
                .find(|k| !["rows", "columns"].contains(&k.as_str()))
            {
                return Err(format!(
                    "{other} does not go with print_titles: rows, columns"
                ));
            }
            let (rows, columns) = (title(titles, "rows")?, title(titles, "columns")?);
            if rows.is_none() && columns.is_none() {
                return Err(
                    "print_titles names the rows or the columns to repeat, or is null to clear them"
                        .to_owned(),
                );
            }
            SetupOp::PrintTitles { rows, columns }
        }
        ("print_titles", _) => {
            return Err(
                "print_titles is an object such as {\"rows\": \"1:2\", \"columns\": \"A:B\"}, or null"
                    .to_owned(),
            );
        }
        (_, Value::Object(setup)) => {
            if let Some(other) = setup.keys().find(|k| !PAGE_KEYS.contains(&k.as_str())) {
                return Err(format!(
                    "{other} does not go with page_setup: {}",
                    PAGE_KEYS.join(", ")
                ));
            }
            if setup.is_empty() {
                return Err(format!(
                    "page_setup names what to set: {}",
                    PAGE_KEYS.join(", ")
                ));
            }
            let orientation = match setup.get("orientation") {
                None => None,
                Some(Value::String(name)) => Some(Orientation::from_name(name).ok_or_else(|| {
                    format!("orientation is \"portrait\", \"landscape\" or \"default\", not {name:?}")
                })?),
                Some(_) => return Err("orientation is a string".to_owned()),
            };
            SetupOp::PageSetup(PageSetupPatch {
                paper_size: pages(setup, "paper_size")?,
                orientation,
                scale: pages(setup, "scale")?,
                fit_to_width: pages(setup, "fit_to_width")?,
                fit_to_height: pages(setup, "fit_to_height")?,
                header_footer: HeaderFooterPatch {
                    odd_header: text(setup, "odd_header")?,
                    odd_footer: text(setup, "odd_footer")?,
                    even_header: text(setup, "even_header")?,
                    even_footer: text(setup, "even_footer")?,
                    first_header: text(setup, "first_header")?,
                    first_footer: text(setup, "first_footer")?,
                    different_odd_even: flag(setup, "different_odd_even")?,
                    different_first: flag(setup, "different_first")?,
                    scale_with_doc: flag(setup, "scale_with_doc")?,
                    align_with_margins: flag(setup, "align_with_margins")?,
                },
            })
        }
        _ => {
            return Err(format!(
                "page_setup is an object such as {{\"paper_size\": 9, \"orientation\": \"landscape\"}}: {}",
                PAGE_KEYS.join(", ")
            ));
        }
    };
    Ok(Some(operation))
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
    fn an_entry_sets_the_view_or_the_page_setup_and_a_refusal_says_what_to_write() {
        let parsed = parse(&entry(
            r#"{"sheet": "Data", "page_setup": {"paper_size": 9, "orientation": "landscape", "fit_to_width": 1, "fit_to_height": 0}}"#,
        ))
        .unwrap();
        assert_eq!(
            parsed,
            Some(SetupOp::PageSetup(PageSetupPatch {
                paper_size: Some(9),
                orientation: Some(Orientation::Landscape),
                scale: None,
                fit_to_width: Some(1),
                fit_to_height: Some(0),
                header_footer: HeaderFooterPatch::default(),
            }))
        );
        for (json, expected) in [
            (
                r#"{"show_gridlines": false}"#,
                Some(SetupOp::Gridlines(false)),
            ),
            (r#"{"tab_color": null}"#, Some(SetupOp::TabColor(None))),
            (
                r##"{"tab_color": "#1F77B4"}"##,
                Some(SetupOp::TabColor(Some("#1F77B4".to_owned()))),
            ),
            (r#"{"cell": "A1", "value": 1}"#, None),
            (
                r#"{"page_setup": {"odd_header": "&CReport", "even_footer": "", "different_odd_even": true}}"#,
                Some(SetupOp::PageSetup(PageSetupPatch {
                    header_footer: HeaderFooterPatch {
                        odd_header: Some("&CReport".to_owned()),
                        even_footer: Some(String::new()),
                        different_odd_even: Some(true),
                        ..HeaderFooterPatch::default()
                    },
                    ..PageSetupPatch::default()
                })),
            ),
            (
                r#"{"print_area": "A1:B10"}"#,
                Some(SetupOp::PrintArea(Some("A1:B10".to_owned()))),
            ),
            (
                r#"{"print_area": ["A1:B10", "D1:E10"]}"#,
                Some(SetupOp::PrintArea(Some("A1:B10,D1:E10".to_owned()))),
            ),
            (r#"{"print_area": null}"#, Some(SetupOp::PrintArea(None))),
            (
                r#"{"print_titles": {"rows": "1:2", "columns": null}}"#,
                Some(SetupOp::PrintTitles {
                    rows: Some("1:2".to_owned()),
                    columns: None,
                }),
            ),
            (
                r#"{"print_titles": null}"#,
                Some(SetupOp::PrintTitles {
                    rows: None,
                    columns: None,
                }),
            ),
        ] {
            assert_eq!(parse(&entry(json)).unwrap(), expected, "{json}");
        }
        for (json, message) in [
            (
                r#"{"show_gridlines": "no"}"#,
                "show_gridlines is true or false",
            ),
            (r#"{"tab_color": 3}"#, "tab_color is a colour"),
            (r#"{"page_setup": {}}"#, "page_setup names what to set"),
            (r#"{"page_setup": 9}"#, "page_setup is an object"),
            (
                r#"{"page_setup": {"paper": 9}}"#,
                "paper does not go with page_setup",
            ),
            (
                r#"{"page_setup": {"scale": 80.5}}"#,
                "scale is a whole number",
            ),
            (
                r#"{"page_setup": {"orientation": "sideways"}}"#,
                "orientation is \"portrait\"",
            ),
            (
                r#"{"page_setup": {"odd_header": 3}}"#,
                "odd_header is a string",
            ),
            (
                r#"{"page_setup": {"different_first": "yes"}}"#,
                "different_first is true or false",
            ),
            (r#"{"print_area": 3}"#, "print_area is a range"),
            (r#"{"print_area": ["A1", 3]}"#, "print_area is a range"),
            (r#"{"print_titles": {}}"#, "print_titles names the rows"),
            (r#"{"print_titles": "1:2"}"#, "print_titles is an object"),
            (
                r#"{"print_titles": {"row": "1:2"}}"#,
                "row does not go with print_titles",
            ),
            (r#"{"print_titles": {"rows": 1}}"#, "rows is a span such as"),
            (
                r#"{"tab_color": "FF0000", "show_gridlines": true}"#,
                "an entry does one thing",
            ),
            (
                r#"{"show_gridlines": true, "width": 3}"#,
                "width does not go with show_gridlines",
            ),
        ] {
            let error = parse(&entry(json)).unwrap_err();
            assert!(error.contains(message), "{json}: {error}");
        }
    }
}
