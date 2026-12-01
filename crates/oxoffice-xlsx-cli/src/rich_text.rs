//! Rich text on the command line: the `rich_text` entry of the edit map, and
//! the `runs` of a rich cell in `cells --json`.

use oxoffice_xlsx::{Cell, Color, Font, RichRun};
use serde_json::{Map, Value, json};

/// The parts of a run that set its font, the keys of a `style` entry.
const FONT_KEYS: &str = "bold, italic, underline, strike, vertical_align, font_name, font_size, font_color, family, charset or scheme";

/// The entry, when it is a rich text one: the cell and its runs.
pub(crate) fn parse(
    entry: &Map<String, Value>,
) -> std::result::Result<Option<(String, Vec<RichRun>)>, String> {
    let Some(runs) = entry.get("rich_text") else {
        return Ok(None);
    };
    if let Some(key) = entry
        .keys()
        .find(|key| !["sheet", "cell", "rich_text"].contains(&key.as_str()))
    {
        return Err(format!(
            "{key} does not go with rich_text: a cell and its runs"
        ));
    }
    let Some(Value::String(cell)) = entry.get("cell") else {
        return Err("cell is a string such as \"B2\"".to_owned());
    };
    let Value::Array(runs) = runs else {
        return Err(
            "rich_text is an array of runs, each a string or an object such as {\"text\": \"bold\", \"bold\": true}"
                .to_owned(),
        );
    };
    let runs = runs
        .iter()
        .map(run)
        .collect::<std::result::Result<_, _>>()?;
    Ok(Some((cell.clone(), runs)))
}

fn run(value: &Value) -> std::result::Result<RichRun, String> {
    let parts = match value {
        Value::String(text) => return Ok(RichRun::new(text.clone())),
        Value::Object(parts) => parts,
        _ => return Err("a run is a string, or an object with its text".to_owned()),
    };
    let flag = |key: &str| match &parts[key] {
        Value::Bool(flag) => Ok(*flag),
        _ => Err(format!("{key} is true or false")),
    };
    let text = |key: &str| match &parts[key] {
        Value::String(text) => Ok(text.clone()),
        _ => Err(format!("{key} is a string")),
    };
    let whole = |key: &str| match parts[key].as_u64().and_then(|n| u32::try_from(n).ok()) {
        Some(number) => Ok(number),
        None => Err(format!("{key} is a whole number")),
    };
    let (mut run_text, mut font) = (None, Font::default());
    let (mut family, mut charset, mut scheme) = (None, None, None);
    for key in parts.keys() {
        match key.as_str() {
            "text" => run_text = Some(text(key)?),
            "bold" => font.bold = flag(key)?,
            "italic" => font.italic = flag(key)?,
            "strike" => font.strike = flag(key)?,
            "underline" => {
                font.underline = match &parts[key] {
                    Value::Bool(true) => Some("single".to_owned()),
                    Value::Bool(false) => None,
                    Value::String(style) => Some(style.clone()),
                    _ => {
                        return Err(
                            "underline is true, false, or a style such as \"double\"".into()
                        );
                    }
                }
            }
            "vertical_align" => font.vertical_align = Some(text(key)?),
            "font_name" => font.name = Some(text(key)?),
            "font_size" => {
                font.size = Some(
                    parts[key]
                        .as_f64()
                        .ok_or_else(|| "font_size is a number".to_owned())?,
                );
            }
            "font_color" => font.color = Some(Color::from_hex(&text(key)?)),
            "family" => family = Some(whole(key)?),
            "charset" => charset = Some(whole(key)?),
            "scheme" => scheme = Some(text(key)?),
            other => {
                return Err(format!("{other} is not a part of a run: text, {FONT_KEYS}"));
            }
        }
    }
    let text = run_text.ok_or_else(|| "a run has its text: {\"text\": \"...\"}".to_owned())?;
    let mut run = RichRun::new(text).with_font(font);
    (run.family, run.charset, run.scheme) = (family, charset, scheme);
    Ok(run)
}

/// `record`, the JSON of `cell`, with its `runs` when it is rich text; with
/// `compact` each run is flat, under the keys of a `rich_text` entry's run.
pub(crate) fn with_runs(cell: &Cell, mut record: Value, compact: bool) -> Value {
    if !cell.runs.is_empty() {
        record["runs"] = cell
            .runs
            .iter()
            .map(|run| {
                if compact {
                    return compact_run(run);
                }
                json!({
                    "text": run.text,
                    "font": crate::json::font(&run.font),
                    "family": run.family,
                    "charset": run.charset,
                    "scheme": run.scheme,
                })
            })
            .collect();
    }
    record
}

fn compact_run(run: &oxoffice_xlsx::RichRun) -> Value {
    let mut record = Map::new();
    record.insert("text".to_owned(), json!(run.text));
    oxoffice_xlsx::style_json::compact_run_font(&run.font, &mut record);
    for (key, value) in [
        ("family", json!(run.family)),
        ("charset", json!(run.charset)),
        ("scheme", json!(run.scheme)),
    ] {
        if !value.is_null() {
            record.insert(key.to_owned(), value);
        }
    }
    Value::Object(record)
}
