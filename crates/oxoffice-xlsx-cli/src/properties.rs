//! The document property entries of the edit map and the JSON records of a
//! workbook's properties (`inspect --json`), named as the PowerPoint
//! command line names them.
//!
//! `{"core_properties": {"title": "Q3", "author": "Ada", "keywords": null}}`
//! sets the fields it names and removes one set to `null` or `""`: `title`,
//! `creator` (or `author`), `subject`, `description`, `keywords`,
//! `last_modified_by`, `category`, `content_status`, `identifier`,
//! `language`, `revision`, `version`, and the dates `created`, `modified`
//! and `last_printed` (`YYYY-MM-DD`, with a time `HH:MM[:SS]` after a space
//! or a `T`, in UTC). `{"app_properties": {"company": "Acme", "manager":
//! "Ada"}}` sets those two. `{"custom_property": "Project", "value":
//! "Falcon"}` sets a text, number (an integer of 32 bits, or a float) or
//! true/false custom property, `"date": "2026-12-01"` a date one, and
//! `{"remove_custom_property": "Project"}` removes one, a name the workbook
//! lacks being nothing to remove.

use oxoffice_xlsx::{
    AppProperties, CoreProperties, CustomProperty, CustomPropertyValue, DateValue, Workbook,
};
use serde_json::{Map, Value, json};

/// The keys of the edit map that start a property entry.
pub(crate) const KEYS: [&str; 4] = [
    "core_properties",
    "app_properties",
    "custom_property",
    "remove_custom_property",
];

/// The core fields an entry names, `author` being `creator`.
const CORE_FIELDS: [&str; 15] = [
    "title",
    "creator",
    "subject",
    "description",
    "keywords",
    "last_modified_by",
    "created",
    "modified",
    "category",
    "content_status",
    "identifier",
    "language",
    "last_printed",
    "revision",
    "version",
];

/// The fields of the core properties that hold a date.
const DATES: [&str; 3] = ["created", "modified", "last_printed"];

/// What a property entry does.
#[derive(Debug, PartialEq)]
pub(crate) enum PropertyOp {
    /// Core fields set (`Some`) or removed (`None`).
    Core(Vec<(&'static str, Option<String>)>),
    /// The manager and the company, each set or removed, or left alone.
    App {
        manager: Option<Option<String>>,
        company: Option<Option<String>>,
    },
    Custom {
        name: String,
        value: CustomPropertyValue,
    },
    RemoveCustom(String),
}

/// A text, or `null` for none; an empty text is none too.
fn optional_text(value: &Value, key: &str) -> std::result::Result<Option<String>, String> {
    match value {
        Value::Null => Ok(None),
        Value::String(text) => Ok(Some(text.clone()).filter(|text| !text.is_empty())),
        _ => Err(format!("{key} is a string, or null to remove it")),
    }
}

/// `text` as the UTC W3CDTF date a property holds.
fn utc(text: &str) -> Option<String> {
    let text = text.strip_suffix('Z').unwrap_or(text);
    Some(match DateValue::parse(text)? {
        DateValue::Date { year, month, day } => format!("{year:04}-{month:02}-{day:02}T00:00:00Z"),
        DateValue::DateTime(at) => format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            at.year, at.month, at.day, at.hour, at.minute, at.second
        ),
        _ => return None,
    })
}

fn date(value: &Value, key: &str) -> std::result::Result<String, String> {
    value.as_str().and_then(utc).ok_or_else(|| {
        format!("{key} is YYYY-MM-DD, with a time HH:MM[:SS] after a space or a T, in UTC")
    })
}

/// The entry, when it is a property one.
pub(crate) fn parse(entry: &Map<String, Value>) -> std::result::Result<Option<PropertyOp>, String> {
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
        "custom_property" => &["custom_property", "value", "date"],
        _ => &[operation],
    };
    if let Some(key) = entry.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(format!("{key} does not go with {operation}"));
    }
    let fields = |key: &str| match &entry[key] {
        Value::Object(fields) => Ok(fields),
        _ => Err(format!("{key} is an object of the fields to set")),
    };
    Ok(Some(match operation {
        "core_properties" => {
            let fields = fields(operation)?;
            if fields.contains_key("author") && fields.contains_key("creator") {
                return Err("author and creator are the same field: name one".to_owned());
            }
            let mut changes = Vec::new();
            for (key, value) in fields {
                let field = match key.as_str() {
                    "author" => "creator",
                    other => CORE_FIELDS
                        .iter()
                        .find(|field| **field == other)
                        .ok_or_else(|| {
                            format!(
                                "{key} is not a core property: {}, or author for creator",
                                CORE_FIELDS.join(", ")
                            )
                        })?,
                };
                let value = optional_text(value, key)?;
                let value = match value {
                    Some(text) if DATES.contains(&field) => Some(date(&Value::String(text), key)?),
                    other => other,
                };
                changes.push((field, value));
            }
            if changes.is_empty() {
                return Err("core_properties names a field to set".to_owned());
            }
            PropertyOp::Core(changes)
        }
        "app_properties" => {
            let fields = fields(operation)?;
            if let Some(key) = fields
                .keys()
                .find(|key| !["company", "manager"].contains(&key.as_str()))
            {
                return Err(format!(
                    "{key} is not an application property an edit sets: company or manager"
                ));
            }
            if fields.is_empty() {
                return Err("app_properties names company or manager".to_owned());
            }
            let field = |key: &str| {
                fields
                    .get(key)
                    .map(|value| optional_text(value, key))
                    .transpose()
            };
            PropertyOp::App {
                manager: field("manager")?,
                company: field("company")?,
            }
        }
        "custom_property" => {
            let Value::String(name) = &entry["custom_property"] else {
                return Err("custom_property is the name of the property, a string".to_owned());
            };
            if name.is_empty() {
                return Err("custom_property is the name of the property, not empty".to_owned());
            }
            let value = match (entry.get("value"), entry.get("date")) {
                (Some(_), Some(_)) => return Err("a custom property takes a value or a date, not both".to_owned()),
                (None, None) => return Err("a custom property takes a value, or a date".to_owned()),
                (None, Some(text)) => CustomPropertyValue::FileTime(date(text, "date")?),
                (Some(Value::String(text)), None) => CustomPropertyValue::Lpwstr(text.clone()),
                (Some(Value::Bool(flag)), None) => CustomPropertyValue::Bool(*flag),
                (Some(Value::Number(number)), None) => match number.as_i64() {
                    Some(integer) => CustomPropertyValue::I4(i32::try_from(integer).map_err(|_| {
                        format!("{integer} does not fit 32 bits: write it as a float, such as {integer}.0")
                    })?),
                    None => CustomPropertyValue::R8(number.as_f64().filter(|number| number.is_finite()).ok_or_else(
                        || "value is a finite number".to_owned(),
                    )?),
                },
                (Some(_), None) => return Err("value is a string, a number or true or false".to_owned()),
            };
            PropertyOp::Custom {
                name: name.clone(),
                value,
            }
        }
        _ => match &entry["remove_custom_property"] {
            Value::String(name) if !name.is_empty() => PropertyOp::RemoveCustom(name.clone()),
            _ => return Err("remove_custom_property is the name of the property".to_owned()),
        },
    }))
}

impl PropertyOp {
    pub(crate) fn apply(&self, workbook: &mut Workbook) -> oxoffice_xlsx::Result<()> {
        match self {
            PropertyOp::Core(changes) => {
                let mut core = workbook.core_properties().cloned().unwrap_or_default();
                for (name, (_, slot)) in CORE_FIELDS.into_iter().zip(core.named_fields_mut()) {
                    if let Some((_, value)) = changes.iter().find(|(field, _)| *field == name) {
                        *slot = value.clone();
                    }
                }
                workbook.set_core_properties(core)
            }
            PropertyOp::App { manager, company } => {
                let mut app = workbook
                    .application_properties()
                    .cloned()
                    .unwrap_or_default();
                if let Some(manager) = manager {
                    app.manager = manager.clone();
                }
                if let Some(company) = company {
                    app.company = company.clone();
                }
                workbook.set_application_properties(app)
            }
            PropertyOp::Custom { name, value } => {
                let held = workbook.custom_property(name);
                let value = match (value, held.map(|held| &held.value)) {
                    // A text keeps the kind of string the property has.
                    (CustomPropertyValue::Lpwstr(text), Some(CustomPropertyValue::Lpstr(_))) => {
                        CustomPropertyValue::Lpstr(text.clone())
                    }
                    (value, _) => value.clone(),
                };
                let (pid, fmtid) = match held {
                    Some(held) => (held.pid, held.fmtid.clone()),
                    None => (
                        (2..)
                            .find(|pid| workbook.custom_properties().iter().all(|p| p.pid != *pid))
                            .unwrap_or(2),
                        "{D5CDD505-2E9C-101B-9397-08002B2CF9AE}".to_owned(),
                    ),
                };
                workbook.set_custom_property(CustomProperty {
                    fmtid,
                    pid,
                    name: Some(name.clone()),
                    value,
                })
            }
            PropertyOp::RemoveCustom(name) => workbook.remove_custom_property(name).map(|_| ()),
        }
    }
}

/// The core properties of `inspect --json`, as `oxoffice pptx inspect --json`
/// names them.
pub fn metadata(core: Option<&CoreProperties>) -> Value {
    let core = core.cloned().unwrap_or_default();
    let mut record = Map::new();
    for (name, (_, value)) in CORE_FIELDS.into_iter().zip(core.named_fields()) {
        record.insert(name.to_owned(), json!(value));
    }
    Value::Object(record)
}

/// The application properties a workbook says of itself.
pub fn application(app: Option<&AppProperties>) -> Value {
    json!({
        "application": app.and_then(|app| app.application.as_deref()),
        "application_version": app.and_then(|app| app.application_version.as_deref()),
        "company": app.and_then(|app| app.company.as_deref()),
        "manager": app.and_then(|app| app.manager.as_deref()),
        "template": app.and_then(|app| app.template.as_deref()),
    })
}

/// The custom properties, in the order the file has them, each with the
/// type of its value.
pub fn custom(properties: &[CustomProperty]) -> Value {
    Value::Array(
        properties
            .iter()
            .map(|property| {
                let (kind, value) = match &property.value {
                    CustomPropertyValue::Lpstr(text) | CustomPropertyValue::Lpwstr(text) => {
                        ("text", json!(text))
                    }
                    CustomPropertyValue::I4(number) => ("integer", json!(number)),
                    CustomPropertyValue::R8(number) => ("number", json!(number)),
                    CustomPropertyValue::Bool(flag) => ("boolean", json!(flag)),
                    CustomPropertyValue::FileTime(text) => ("date", json!(text)),
                    CustomPropertyValue::Empty => ("empty", Value::Null),
                    CustomPropertyValue::Raw(_) => ("other", Value::Null),
                };
                json!({"name": property.name, "type": kind, "value": value, "pid": property.pid})
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(workbook: &mut Workbook, name: &str, value: CustomPropertyValue) {
        let op = PropertyOp::Custom {
            name: name.to_owned(),
            value,
        };
        op.apply(workbook).unwrap();
    }

    #[test]
    fn a_text_set_on_an_ansi_text_property_keeps_its_kind_and_a_new_one_takes_the_first_free_pid() {
        let mut workbook = Workbook::new();
        let old = CustomProperty {
            fmtid: "{D5CDD505-2E9C-101B-9397-08002B2CF9AE}".to_owned(),
            pid: 3,
            name: Some("Old".to_owned()),
            value: CustomPropertyValue::Lpstr("a".to_owned()),
        };
        workbook.set_custom_property(old).unwrap();
        set(
            &mut workbook,
            "Old",
            CustomPropertyValue::Lpwstr("b".to_owned()),
        );
        set(
            &mut workbook,
            "New",
            CustomPropertyValue::Lpwstr("c".to_owned()),
        );
        let held = |name: &str| workbook.custom_property(name).unwrap().clone();
        assert_eq!(
            held("Old").value,
            CustomPropertyValue::Lpstr("b".to_owned())
        );
        assert_eq!((held("Old").pid, held("New").pid), (3, 2));
        assert_eq!(
            held("New").value,
            CustomPropertyValue::Lpwstr("c".to_owned())
        );
    }
}
