//! `show_gridlines`, `tab_color` and `page_setup`: the entries of the edit
//! map that give a sheet its grid lines, the colour of its tab and its paper,
//! orientation, scale or fit to pages.

use oxoffice_xlsx::{Orientation, PageSetupPatch, WorksheetMut};
use serde_json::{Map, Value};

/// The keys of the edit map that start one of these entries.
pub(crate) const KEYS: [&str; 3] = ["show_gridlines", "tab_color", "page_setup"];

/// The keys of a `page_setup` object.
const PAGE_KEYS: [&str; 5] = [
    "paper_size",
    "orientation",
    "scale",
    "fit_to_width",
    "fit_to_height",
];

/// What an entry does to a sheet.
#[derive(Debug, PartialEq)]
pub(crate) enum SetupOp {
    Gridlines(bool),
    TabColor(Option<String>),
    PageSetup(PageSetupPatch),
}

impl SetupOp {
    pub(crate) fn apply(&self, sheet: &mut WorksheetMut<'_>) -> oxoffice_xlsx::Result<()> {
        match self {
            SetupOp::Gridlines(show) => sheet.set_show_gridlines(*show),
            SetupOp::TabColor(color) => sheet.set_tab_color(color.as_deref()),
            SetupOp::PageSetup(patch) => sheet.set_page_setup(patch),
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

/// The entry of the edit map that sets the view or the page setup of a sheet.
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
