//! The hyperlink entries of the edit map and the JSON record of a hyperlink
//! (`cells --json`, `inspect --json`).

use oxoffice_xlsx::{Hyperlink, WorksheetMut};
use serde_json::{Map, Value, json};

/// The keys of the edit map that start a hyperlink entry.
pub(crate) const KEYS: [&str; 2] = ["hyperlink", "remove_hyperlink"];

/// What a hyperlink entry does.
#[derive(Debug, PartialEq)]
pub(crate) enum HyperlinkOp {
    Set { range: String, link: Hyperlink },
    Remove(String),
}

fn text(entry: &Map<String, Value>, key: &str) -> std::result::Result<String, String> {
    match entry.get(key) {
        Some(Value::String(text)) => Ok(text.clone()),
        _ => Err(format!("{key} is a string")),
    }
}

fn optional(entry: &Map<String, Value>, key: &str) -> std::result::Result<Option<String>, String> {
    match entry.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("{key} is a string")),
    }
}

/// The entry, when it is a hyperlink one.
pub(crate) fn parse(
    entry: &Map<String, Value>,
) -> std::result::Result<Option<HyperlinkOp>, String> {
    let named: Vec<&str> = KEYS
        .into_iter()
        .filter(|key| entry.contains_key(*key))
        .collect();
    let operation = match named.as_slice() {
        [] => return Ok(None),
        [one] => *one,
        several => {
            return Err(format!(
                "an entry does one thing, and this one has {}",
                several.join(" and ")
            ));
        }
    };
    let allowed: &[&str] = match operation {
        "hyperlink" => &["sheet", "target", "location", "tooltip", "display"],
        _ => &["sheet"],
    };
    if let Some(key) = entry
        .keys()
        .find(|key| *key != operation && !allowed.contains(&key.as_str()))
    {
        return Err(format!("{key} does not go with {operation}"));
    }
    Ok(Some(match operation {
        "hyperlink" => HyperlinkOp::Set {
            range: text(entry, "hyperlink")?,
            link: Hyperlink {
                range: String::new(),
                target: optional(entry, "target")?,
                location: optional(entry, "location")?,
                tooltip: optional(entry, "tooltip")?,
                display: optional(entry, "display")?,
            },
        },
        _ => HyperlinkOp::Remove(text(entry, "remove_hyperlink")?),
    }))
}

impl HyperlinkOp {
    pub(crate) fn apply(&self, sheet: &mut WorksheetMut<'_>) -> oxoffice_xlsx::Result<()> {
        match self {
            HyperlinkOp::Set { range, link } => sheet.set_hyperlink(range, link.clone()),
            HyperlinkOp::Remove(range) => sheet.remove_hyperlink(range),
        }
    }
}

/// The JSON record of a hyperlink: the cells it covers, where it leads, what
/// it shows.
pub fn record(link: &Hyperlink) -> Value {
    json!({
        "range": link.range,
        "target": link.target,
        "location": link.location,
        "tooltip": link.tooltip,
        "display": link.display,
    })
}
