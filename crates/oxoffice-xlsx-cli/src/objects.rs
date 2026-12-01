//! Names, tables, validations and conditional formats at the command line
//! (piece 7 of #724): the read commands, their JSON records and the entries
//! of the edit map that write them.

use std::io::{self, Write};
use std::path::Path;

use oxoffice_cli_support::json_envelope;
use oxoffice_xlsx::{
    ConditionalFormat, ConditionalFormatOptions, DefinedName, ErrorStyle, NameOptions, NameScope,
    Operator, Rule, StylePatch, Table, TableOptions, TextMatch, Validation, ValidationKind,
    Workbook,
};
use serde_json::{Map, Value, json};

use crate::Result;

/// The keys of the edit map that start an entry of this module.
pub(crate) const KEYS: [&str; 15] = [
    "define_name",
    "remove_name",
    "rename_name",
    "add_table",
    "resize_table",
    "rename_table",
    "rename_table_column",
    "table_style",
    "set_totals_row",
    "table_total",
    "remove_table",
    "validation",
    "remove_validation",
    "conditional_format",
    "remove_conditional_format",
];

/// What one entry of this module does.
#[derive(Debug, PartialEq)]
pub(crate) enum ObjectOp {
    DefineName {
        name: String,
        refers_to: String,
        scope: Option<String>,
        options: NameOptions,
    },
    RemoveName {
        name: String,
        scope: Option<String>,
    },
    RenameName {
        from: String,
        to: String,
        scope: Option<String>,
    },
    AddTable {
        name: String,
        range: String,
        options: TableOptions,
    },
    ResizeTable {
        name: String,
        range: String,
    },
    RenameTable {
        from: String,
        to: String,
    },
    RenameTableColumn {
        table: String,
        from: String,
        to: String,
    },
    TableStyle {
        name: String,
        style: Option<String>,
    },
    TableTotal {
        table: String,
        column: String,
        total: oxoffice_xlsx::TableTotal,
    },
    TotalsRow {
        name: String,
        on: bool,
    },
    RemoveTable(String),
    SetValidation {
        range: String,
        rule: Validation,
    },
    RemoveValidation(String),
    AddConditionalFormat {
        range: String,
        rule: Rule,
        style: Box<StylePatch>,
        options: ConditionalFormatOptions,
    },
    RemoveConditionalFormat {
        range: String,
        priority: Option<u32>,
    },
}

type Entry = Map<String, Value>;

fn text(entry: &Entry, key: &str) -> std::result::Result<String, String> {
    match entry.get(key) {
        Some(Value::String(text)) => Ok(text.clone()),
        _ => Err(format!("{key} is a string")),
    }
}

fn optional_text(entry: &Entry, key: &str) -> std::result::Result<Option<String>, String> {
    match entry.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("{key} is a string")),
    }
}

fn flag(entry: &Entry, key: &str, default: bool) -> std::result::Result<bool, String> {
    match entry.get(key) {
        None => Ok(default),
        Some(Value::Bool(flag)) => Ok(*flag),
        Some(_) => Err(format!("{key} is true or false")),
    }
}

/// A value of a rule: a string, or a number written as text.
fn value_text(value: &Value, key: &str) -> std::result::Result<String, String> {
    match value {
        Value::String(text) => Ok(text.clone()),
        Value::Number(number) => Ok(number.to_string()),
        _ => Err(format!("{key} is a string or a number")),
    }
}

fn optional_value(entry: &Entry, key: &str) -> std::result::Result<Option<String>, String> {
    entry
        .get(key)
        .map(|value| value_text(value, key))
        .transpose()
}

fn operator(entry: &Entry) -> std::result::Result<Option<Operator>, String> {
    optional_text(entry, "operator")?
        .map(|name| {
            Operator::parse(&name).ok_or_else(|| {
                format!(
                    "operator is between, notBetween, equal, notEqual, lessThan, lessThanOrEqual, greaterThan or greaterThanOrEqual, not {name:?}"
                )
            })
        })
        .transpose()
}

fn style(entry: &Entry) -> std::result::Result<StylePatch, String> {
    let Some(parts) = entry.get("style") else {
        return Ok(StylePatch::default());
    };
    let Value::Object(parts) = parts else {
        return Err("style is an object such as {\"bold\": true, \"fill\": \"FFC7CE\"}".to_owned());
    };
    let mut patch = StylePatch::default();
    for key in parts.keys() {
        let flag = |key: &str| match parts.get(key) {
            Some(Value::Bool(flag)) => Ok(Some(*flag)),
            _ => Err(format!("{key} is true or false")),
        };
        match key.as_str() {
            "bold" => patch.bold = flag(key)?,
            "italic" => patch.italic = flag(key)?,
            "underline" => patch.underline = flag(key)?,
            "strike" => patch.strike = flag(key)?,
            "font_color" => patch.font_color = Some(text(parts, key)?),
            "fill" => patch.fill = Some(text(parts, key)?),
            "border" => patch.border = Some(text(parts, key)?),
            "border_color" => patch.border_color = Some(text(parts, key)?),
            "border_left" => patch.border_left = Some(text(parts, key)?),
            "border_right" => patch.border_right = Some(text(parts, key)?),
            "border_top" => patch.border_top = Some(text(parts, key)?),
            "border_bottom" => patch.border_bottom = Some(text(parts, key)?),
            "border_left_color" => patch.border_left_color = Some(text(parts, key)?),
            "border_right_color" => patch.border_right_color = Some(text(parts, key)?),
            "border_top_color" => patch.border_top_color = Some(text(parts, key)?),
            "border_bottom_color" => patch.border_bottom_color = Some(text(parts, key)?),
            "number_format" => patch.number_format = Some(text(parts, key)?),
            other => {
                return Err(format!(
                    "{other} is not a part of a conditional format's style: bold, italic, underline, strike, font_color, fill, border, border_color, border_left, border_right, border_top, border_bottom (each with _color), number_format"
                ));
            }
        }
    }
    Ok(patch)
}

fn validation(entry: &Entry) -> std::result::Result<Validation, String> {
    let kind = text(entry, "type")?;
    let kind = ValidationKind::parse(&kind).ok_or_else(|| {
        format!("type is any, whole, decimal, list, date, time, textLength or custom, not {kind:?}")
    })?;
    let mut rule = Validation {
        kind,
        ..Validation::default()
    };
    if let Some(Value::Array(bounds)) = entry.get("between") {
        let [first, second] = bounds.as_slice() else {
            return Err("between is two values: [0, 500]".to_owned());
        };
        rule.operator = Operator::Between;
        rule.value1 = value_text(first, "between")?;
        rule.value2 = Some(value_text(second, "between")?);
    }
    if let Some(operator) = operator(entry)? {
        rule.operator = operator;
    }
    if let Some(value) = optional_value(entry, "value")? {
        rule.value1 = value;
    }
    if let Some(value) = optional_value(entry, "value2")? {
        rule.value2 = Some(value);
    }
    rule.allow_blank = flag(entry, "allow_blank", rule.allow_blank)?;
    rule.show_dropdown = flag(entry, "dropdown", rule.show_dropdown)?;
    rule.show_input_message = flag(entry, "show_input", rule.show_input_message)?;
    rule.show_error_message = flag(entry, "show_error", rule.show_error_message)?;
    if let Some(style) = optional_text(entry, "error_style")? {
        rule.error_style = ErrorStyle::parse(&style)
            .ok_or_else(|| format!("error_style is stop, warning or information, not {style:?}"))?;
    }
    rule.input_title = optional_text(entry, "input_title")?;
    rule.input_message = optional_text(entry, "input_message")?;
    rule.error_title = optional_text(entry, "error_title")?;
    rule.error_message = optional_text(entry, "error_message")?;
    Ok(rule)
}

fn conditional_rule(entry: &Entry) -> std::result::Result<Rule, String> {
    let kind = text(entry, "rule")?;
    let number = |key: &str, default: u32| match entry.get(key) {
        None => Ok(default),
        Some(value) => value
            .as_u64()
            .and_then(|number| u32::try_from(number).ok())
            .ok_or_else(|| format!("{key} is a whole number")),
    };
    Ok(match kind.as_str() {
        "cellIs" => Rule::CellIs {
            operator: operator(entry)?.ok_or("cellIs needs an operator")?,
            value1: optional_value(entry, "value")?.ok_or("cellIs needs a value")?,
            value2: optional_value(entry, "value2")?,
        },
        "expression" => Rule::Expression {
            formula: text(entry, "formula")?,
        },
        "containsText" | "notContainsText" | "beginsWith" | "endsWith" => Rule::Text {
            matching: TextMatch::parse(&kind).expect("a text rule"),
            text: text(entry, "text")?,
        },
        "duplicateValues" => Rule::Duplicates,
        "uniqueValues" => Rule::Unique,
        "top10" => Rule::Top {
            rank: number("rank", 10)?,
            percent: flag(entry, "percent", false)?,
            bottom: flag(entry, "bottom", false)?,
        },
        "aboveAverage" => Rule::Average {
            below: flag(entry, "below", false)?,
            equal: flag(entry, "equal", false)?,
        },
        "colorScale" => match entry.get("colors") {
            Some(Value::Array(colors)) => Rule::ColorScale {
                colors: colors
                    .iter()
                    .map(|color| value_text(color, "colors"))
                    .collect::<std::result::Result<_, _>>()?,
                threshold_type: threshold_type(entry)?,
                thresholds: thresholds(entry)?,
            },
            _ => return Err("colorScale needs colors: [\"F8696B\", \"63BE7B\"]".to_owned()),
        },
        "dataBar" => Rule::DataBar {
            color: text(entry, "color")?,
            threshold_type: threshold_type(entry)?,
            thresholds: thresholds(entry)?,
        },
        "iconSet" => Rule::IconSet {
            icons: text(entry, "icons")?,
            threshold_type: threshold_type(entry)?,
            thresholds: thresholds(entry)?,
            reverse: flag(entry, "reverse", false)?,
            show_value: flag(entry, "show_value", true)?,
        },
        other => {
            return Err(format!(
                "rule is cellIs, expression, containsText, notContainsText, beginsWith, endsWith, duplicateValues, uniqueValues, top10, aboveAverage, colorScale, dataBar or iconSet, not {other:?}"
            ));
        }
    })
}

/// The `threshold_type` of a colour scale, a data bar or an icon set,
/// `percent` when the entry gives none.
fn threshold_type(entry: &Map<String, Value>) -> std::result::Result<String, String> {
    Ok(optional_text(entry, "threshold_type")?.unwrap_or_else(|| "percent".to_owned()))
}

/// The `thresholds` of a colour scale, a data bar or an icon set, none when
/// the entry gives none.
fn thresholds(entry: &Map<String, Value>) -> std::result::Result<Vec<String>, String> {
    match entry.get("thresholds") {
        None => Ok(Vec::new()),
        Some(Value::Array(values)) => values
            .iter()
            .map(|value| value_text(value, "thresholds"))
            .collect(),
        Some(_) => Err("thresholds is a list: [33, 67]".to_owned()),
    }
}

/// The keys an entry may carry besides its operation key.
fn allowed(operation: &str, rule: Option<&str>) -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = vec!["sheet"];
    match operation {
        "define_name" => keys.extend(["refers_to", "scope", "hidden", "comment"]),
        "remove_name" => keys.push("scope"),
        "rename_name" => keys.extend(["to", "scope"]),
        "add_table" => keys.extend([
            "range",
            "style",
            "totals_row",
            "first_column",
            "last_column",
            "row_stripes",
            "column_stripes",
        ]),
        "resize_table" => keys.push("range"),
        "rename_table" => keys.push("to"),
        "rename_table_column" => keys.extend(["from", "to"]),
        "table_style" => keys.push("style"),
        "set_totals_row" => keys.push("on"),
        "table_total" => keys.extend(["column", "function"]),
        "validation" => keys.extend([
            "type",
            "operator",
            "value",
            "value2",
            "between",
            "allow_blank",
            "dropdown",
            "show_input",
            "show_error",
            "error_style",
            "input_title",
            "input_message",
            "error_title",
            "error_message",
        ]),
        "remove_conditional_format" => keys.push("priority"),
        "conditional_format" => {
            keys.extend(["rule", "style", "stop_if_true"]);
            keys.extend(match rule {
                Some("cellIs") => &["operator", "value", "value2"][..],
                Some("expression") => &["formula"][..],
                Some("containsText" | "notContainsText" | "beginsWith" | "endsWith") => {
                    &["text"][..]
                }
                Some("top10") => &["rank", "percent", "bottom"][..],
                Some("aboveAverage") => &["below", "equal"][..],
                Some("colorScale") => &["colors", "thresholds", "threshold_type"][..],
                Some("dataBar") => &["color", "thresholds", "threshold_type"][..],
                Some("iconSet") => &[
                    "icons",
                    "thresholds",
                    "threshold_type",
                    "reverse",
                    "show_value",
                ][..],
                _ => &[][..],
            });
        }
        _ => {}
    }
    keys
}

/// The entry, when its operation is one of this module's.
pub(crate) fn parse(
    entry: &Entry,
) -> std::result::Result<Option<(ObjectOp, Option<Value>)>, String> {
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
    let rule_name = entry.get("rule").and_then(Value::as_str);
    let allowed = allowed(operation, rule_name);
    if let Some(key) = entry
        .keys()
        .find(|key| *key != operation && !allowed.contains(&key.as_str()))
    {
        return Err(format!("{key} does not go with {operation}"));
    }
    let scope = optional_text(entry, "scope")?;
    let op = match operation {
        "define_name" => ObjectOp::DefineName {
            name: text(entry, "define_name")?,
            refers_to: text(entry, "refers_to")?,
            scope,
            options: NameOptions {
                hidden: flag(entry, "hidden", false)?,
                comment: optional_text(entry, "comment")?,
            },
        },
        "remove_name" => ObjectOp::RemoveName {
            name: text(entry, "remove_name")?,
            scope,
        },
        "rename_name" => ObjectOp::RenameName {
            from: text(entry, "rename_name")?,
            to: text(entry, "to")?,
            scope,
        },
        "add_table" => ObjectOp::AddTable {
            name: text(entry, "add_table")?,
            range: text(entry, "range")?,
            options: TableOptions {
                style: optional_text(entry, "style")?,
                totals_row: flag(entry, "totals_row", false)?,
                show_first_column: flag(entry, "first_column", false)?,
                show_last_column: flag(entry, "last_column", false)?,
                show_row_stripes: flag(entry, "row_stripes", true)?,
                show_column_stripes: flag(entry, "column_stripes", false)?,
            },
        },
        "resize_table" => ObjectOp::ResizeTable {
            name: text(entry, "resize_table")?,
            range: text(entry, "range")?,
        },
        "rename_table" => ObjectOp::RenameTable {
            from: text(entry, "rename_table")?,
            to: text(entry, "to")?,
        },
        "rename_table_column" => ObjectOp::RenameTableColumn {
            table: text(entry, "rename_table_column")?,
            from: text(entry, "from")?,
            to: text(entry, "to")?,
        },
        "table_style" => ObjectOp::TableStyle {
            name: text(entry, "table_style")?,
            style: optional_text(entry, "style")?,
        },
        "table_total" => ObjectOp::TableTotal {
            table: text(entry, "table_total")?,
            column: text(entry, "column")?,
            total: oxoffice_xlsx::TableTotal::parse(&text(entry, "function")?)
                .map_err(|error| error.to_string())?,
        },
        "set_totals_row" => ObjectOp::TotalsRow {
            name: text(entry, "set_totals_row")?,
            on: flag(entry, "on", true)?,
        },
        "remove_table" => ObjectOp::RemoveTable(text(entry, "remove_table")?),
        "validation" => ObjectOp::SetValidation {
            range: text(entry, "validation")?,
            rule: validation(entry)?,
        },
        "remove_validation" => ObjectOp::RemoveValidation(text(entry, "remove_validation")?),
        "conditional_format" => ObjectOp::AddConditionalFormat {
            range: text(entry, "conditional_format")?,
            rule: conditional_rule(entry)?,
            style: Box::new(style(entry)?),
            options: ConditionalFormatOptions {
                stop_if_true: flag(entry, "stop_if_true", false)?,
            },
        },
        _ => ObjectOp::RemoveConditionalFormat {
            range: text(entry, "remove_conditional_format")?,
            priority: match entry.get("priority") {
                None => None,
                Some(value) => Some(
                    value
                        .as_u64()
                        .and_then(|number| u32::try_from(number).ok())
                        .ok_or("priority is a whole number")?,
                ),
            },
        },
    };
    Ok(Some((op, entry.get("sheet").cloned())))
}

impl ObjectOp {
    /// Whether the operation is made on a sheet (else on the workbook).
    pub(crate) fn on_sheet(&self) -> bool {
        !matches!(
            self,
            ObjectOp::DefineName { .. } | ObjectOp::RemoveName { .. } | ObjectOp::RenameName { .. }
        )
    }

    /// Makes a workbook operation.
    pub(crate) fn apply_to_workbook(&self, workbook: &mut Workbook) -> oxoffice_xlsx::Result<()> {
        fn scope(sheet: &Option<String>) -> NameScope<'_> {
            sheet
                .as_deref()
                .map_or(NameScope::Workbook, NameScope::Sheet)
        }
        match self {
            ObjectOp::DefineName {
                name,
                refers_to,
                scope: sheet,
                options,
            } => workbook.define_name(name, refers_to, scope(sheet), options.clone()),
            ObjectOp::RemoveName { name, scope: sheet } => workbook.remove_name(name, scope(sheet)),
            ObjectOp::RenameName {
                from,
                to,
                scope: sheet,
            } => workbook.rename_name(from, to, scope(sheet)),
            _ => unreachable!("a sheet's operations are made on the sheet"),
        }
    }

    /// Makes a sheet's operation.
    pub(crate) fn apply_to_sheet(
        &self,
        sheet: &mut oxoffice_xlsx::WorksheetMut<'_>,
    ) -> oxoffice_xlsx::Result<()> {
        match self {
            ObjectOp::AddTable {
                name,
                range,
                options,
            } => sheet.add_table(name, range, options.clone()),
            ObjectOp::ResizeTable { name, range } => sheet.resize_table(name, range),
            ObjectOp::RenameTable { from, to } => sheet.rename_table(from, to),
            ObjectOp::RenameTableColumn { table, from, to } => {
                sheet.rename_table_column(table, from, to)
            }
            ObjectOp::TableStyle { name, style } => sheet.set_table_style(name, style.as_deref()),
            ObjectOp::TableTotal {
                table,
                column,
                total,
            } => sheet.set_table_total(table, column, total),
            ObjectOp::TotalsRow { name, on } => sheet.set_totals_row(name, *on),
            ObjectOp::RemoveTable(name) => sheet.remove_table(name),
            ObjectOp::SetValidation { range, rule } => sheet.set_validation(range, rule.clone()),
            ObjectOp::RemoveValidation(range) => sheet.remove_validation(range),
            ObjectOp::AddConditionalFormat {
                range,
                rule,
                style,
                options,
            } => {
                sheet.add_conditional_format_with(range, rule.clone(), (**style).clone(), *options)
            }
            ObjectOp::RemoveConditionalFormat { range, priority } => {
                sheet.remove_conditional_format(range, *priority)
            }
            _ => unreachable!("a workbook's operations are made on the workbook"),
        }
    }
}

pub fn name(name: &DefinedName) -> Value {
    json!({
        "name": name.name,
        "scope": name.scope,
        "refers_to": name.refers_to,
        "hidden": name.hidden,
        "comment": name.comment,
    })
}

pub fn table(table: &Table) -> Value {
    json!({
        "name": table.name,
        "sheet": table.sheet,
        "range": table.range,
        "header_row": table.header_row,
        "totals_row": table.totals_row,
        "style": table.style,
        "columns": table.columns.iter().map(|column| json!({
            "name": column.name,
            "formula": column.formula,
            "total": column.total,
        })).collect::<Vec<_>>(),
    })
}

pub fn validation_record(rule: &Validation) -> Value {
    json!({
        "range": rule.range,
        "type": rule.kind.as_str(),
        "operator": rule.operator.as_str(),
        "value": rule.value1,
        "value2": rule.value2,
        "allow_blank": rule.allow_blank,
        "dropdown": rule.show_dropdown,
        "show_input": rule.show_input_message,
        "show_error": rule.show_error_message,
        "error_style": rule.error_style.as_str(),
        "input_title": rule.input_title,
        "input_message": rule.input_message,
        "error_title": rule.error_title,
        "error_message": rule.error_message,
    })
}

fn rule_record(rule: &Rule) -> Value {
    match rule {
        Rule::CellIs {
            operator,
            value1,
            value2,
        } => {
            json!({"rule": "cellIs", "operator": operator.as_str(), "value": value1, "value2": value2})
        }
        Rule::Expression { formula } => json!({"rule": "expression", "formula": formula}),
        Rule::Text { matching, text } => json!({"rule": matching.as_str(), "text": text}),
        Rule::Duplicates => json!({"rule": "duplicateValues"}),
        Rule::Unique => json!({"rule": "uniqueValues"}),
        Rule::Top {
            rank,
            percent,
            bottom,
        } => json!({"rule": "top10", "rank": rank, "percent": percent, "bottom": bottom}),
        Rule::Average { below, equal } => {
            json!({"rule": "aboveAverage", "below": below, "equal": equal})
        }
        Rule::ColorScale {
            colors,
            threshold_type,
            thresholds,
        } => json!({
            "rule": "colorScale", "colors": colors, "threshold_type": threshold_type,
            "thresholds": thresholds
        }),
        Rule::DataBar {
            color,
            threshold_type,
            thresholds,
        } => json!({
            "rule": "dataBar", "color": color, "threshold_type": threshold_type,
            "thresholds": thresholds
        }),
        Rule::IconSet {
            icons,
            threshold_type,
            thresholds,
            reverse,
            show_value,
        } => json!({
            "rule": "iconSet", "icons": icons, "threshold_type": threshold_type,
            "thresholds": thresholds, "reverse": reverse, "show_value": show_value
        }),
        Rule::Other { kind } => json!({"rule": "other", "kind": kind}),
    }
}

pub fn conditional_format(format: &ConditionalFormat) -> Value {
    let style = &format.style;
    let mut record = rule_record(&format.rule);
    let object = record.as_object_mut().expect("a rule record is an object");
    object.insert("range".to_owned(), json!(format.range));
    object.insert("priority".to_owned(), json!(format.priority));
    object.insert("stop_if_true".to_owned(), json!(format.stop_if_true));
    object.insert(
        "style".to_owned(),
        json!({
            "bold": style.bold,
            "italic": style.italic,
            "underline": style.underline,
            "strike": style.strike,
            "font_color": style.font_color,
            "fill": style.fill,
            "border_left": style.border_left,
            "border_left_color": style.border_left_color,
            "border_right": style.border_right,
            "border_right_color": style.border_right_color,
            "border_top": style.border_top,
            "border_top_color": style.border_top_color,
            "border_bottom": style.border_bottom,
            "border_bottom_color": style.border_bottom_color,
            "number_format": style.number_format,
        }),
    );
    record
}

/// The records of a sheet's tables, validations and conditional formats.
pub fn sheet_objects(sheet: &oxoffice_xlsx::Worksheet<'_>) -> Value {
    json!({
        "tables": sheet.tables().iter().map(table).collect::<Vec<_>>(),
        "validations": sheet.validations().iter().map(validation_record).collect::<Vec<_>>(),
        "conditional_formats": sheet.conditional_formats().iter().map(conditional_format).collect::<Vec<_>>(),
        "hyperlinks": sheet.hyperlinks().unwrap_or_default().iter().map(crate::hyperlink::record).collect::<Vec<_>>(),
    })
}

pub(crate) fn names_command(file: &Path, as_json: bool) -> Result<()> {
    let workbook = crate::open_workbook(file)?;
    let names = workbook.names();
    let mut out = io::stdout().lock();
    if as_json {
        let record = json_envelope(json!({"names": names.iter().map(name).collect::<Vec<_>>()}))?;
        writeln!(out, "{}", serde_json::to_string_pretty(&record)?)?;
        return Ok(());
    }
    for defined in &names {
        let mut notes = Vec::new();
        if let Some(scope) = &defined.scope {
            notes.push(format!("sheet {scope}"));
        }
        if defined.hidden {
            notes.push("hidden".to_owned());
        }
        let notes = if notes.is_empty() {
            String::new()
        } else {
            format!(" ({})", notes.join(", "))
        };
        writeln!(out, "{}{notes} = {}", defined.name, defined.refers_to)?;
    }
    Ok(())
}

pub(crate) fn tables_command(file: &Path, as_json: bool) -> Result<()> {
    let workbook = crate::open_workbook(file)?;
    let mut tables = Vec::new();
    for sheet in workbook.sheets() {
        tables.extend(sheet.tables());
    }
    let mut out = io::stdout().lock();
    if as_json {
        let record =
            json_envelope(json!({"tables": tables.iter().map(table).collect::<Vec<_>>()}))?;
        writeln!(out, "{}", serde_json::to_string_pretty(&record)?)?;
        return Ok(());
    }
    for table in &tables {
        let columns: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
        writeln!(
            out,
            "{} ({}!{}{}) {}",
            table.name,
            table.sheet,
            table.range,
            if table.totals_row { ", totals row" } else { "" },
            columns.join(" | ")
        )?;
    }
    Ok(())
}
