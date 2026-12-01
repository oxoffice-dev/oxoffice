//! The edit map of `oxoffice xlsx edit`: a JSON array of the edits to make,
//! applied in order, all or nothing.
//!
//! One entry does one thing, told by its key: `value`, `formula` (with
//! `stored` and `spill`) or `date` of a `cell`; `style`, `number_format` or
//! `clear` of a `range`; `add_sheet`, `columns` (with `width`, or `autofit` with `min`, `max` and
//! `autofit_rows`), `rows` (with
//! `height`, or `autofit`) or `freeze`; and the sheets themselves: `add_sheet` (at a
//! position with `at`), `rename_sheet`, `remove_sheet`, `move_sheet` (to a
//! position with `to`) and `sheet_state`; and the grid of a sheet:
//! `insert_rows`, `delete_rows`, `insert_columns` and `delete_columns` (`"5:6"`,
//! `"C:D"`), and `copy_rows` (rows copied as a block, `"to"` the first row
//! of the copy); and the sheet the workbook opens on, `active_sheet`. An entry names the sheet it edits with `sheet`, a
//! name or a number from 1; without it, it edits the sheet of the entry
//! before it, and the first entry the first visible worksheet. A refusal
//! names the entry, counted from 0.

use oxoffice_xlsx::{
    AutofitOptions, CellInput, CellRange, Clear, DateValue, FormulaOptions, SheetState, Spill,
    StylePart, StylePatch, Workbook,
};
use serde_json::{Map, Value};

use crate::Result;

/// The sheet an entry names.
#[derive(Debug, PartialEq)]
enum SheetRef {
    Name(String),
    /// A position, from 1.
    Number(usize),
}

/// What one entry does.
#[derive(Debug, PartialEq)]
enum Operation {
    /// A sheet added, at a 0-based position or after the others.
    AddSheet {
        name: String,
        at: Option<usize>,
    },
    RenameSheet {
        sheet: SheetRef,
        to: String,
    },
    RemoveSheet(SheetRef),
    /// A sheet moved to a 0-based position.
    MoveSheet {
        sheet: SheetRef,
        to: usize,
    },
    SetState {
        sheet: SheetRef,
        state: SheetState,
    },
    /// The sheet the workbook opens on.
    ActiveSheet(SheetRef),
    ColumnWidth {
        columns: String,
        width: f64,
    },
    /// The rows fitted to their cells.
    AutofitRows(String),
    /// The columns fitted to their cells.
    Autofit {
        columns: String,
        options: AutofitOptions,
    },
    RowHeight {
        rows: String,
        height: f64,
    },
    Freeze(Option<String>),
    /// Rows or columns hidden, grouped, collapsed, reset or sized, in order.
    Lines {
        rows: bool,
        span: String,
        steps: Vec<Step>,
    },
    Merge {
        range: String,
        across: bool,
    },
    Unmerge(String),
    /// A split at `x`, `y` points, or no panes at all.
    Panes(Option<(f64, f64)>),
    /// Rows or columns inserted or deleted, as the selection of Excel names
    /// them (`5:6`, `C:D`).
    Grid {
        insert: bool,
        columns: bool,
        span: String,
    },
    /// A value, a formula or a date written into a cell.
    Write {
        cell: String,
        input: CellInput,
    },
    Style {
        range: String,
        patch: Box<StylePatch>,
    },
    Clear {
        range: String,
        what: Clear,
    },
    /// A note or a comment thread written, changed or removed.
    Comment {
        cell: String,
        operation: crate::comment::CommentOp,
    },
    /// A document property of the workbook: core, application or custom.
    Properties(crate::properties::PropertyOp),
    /// A name, a table, a validation or a conditional format.
    Object(crate::objects::ObjectOp),
    /// A hyperlink set or removed.
    Hyperlink(crate::hyperlink::HyperlinkOp),
    /// An autofilter, or the criterion of one of its columns.
    Filter(crate::filter::FilterOp),
    /// The rows of a range, a table or the filter, sorted.
    Sort(crate::sort::SortOp),
    /// The grid lines, the tab colour or the page setup of a sheet.
    Setup(crate::sheet_setup::SetupOp),
    /// The style of a cell given to other cells.
    CopyStyle(crate::style_copy::CopyStyle),
    /// Rows copied as a block.
    CopyRows(crate::copy_rows::CopyRows),
}

/// What an entry does to the rows or columns it names.
#[derive(Debug, PartialEq)]
enum Step {
    Size(f64),
    Hidden(bool),
    /// `true` groups, `false` ungroups.
    Group(bool),
    /// `true` collapses, `false` expands.
    Collapse(bool),
    Level(u8),
    Reset,
}

/// One entry of the map.
#[derive(Debug, PartialEq)]
pub(crate) struct Edit {
    sheet: Option<SheetRef>,
    operation: Operation,
}

/// The operations of an entry, by the key that names each.
const OPERATIONS: [&str; 22] = [
    "add_sheet",
    "rename_sheet",
    "remove_sheet",
    "move_sheet",
    "sheet_state",
    "active_sheet",
    "columns",
    "rows",
    "freeze",
    "merge",
    "unmerge",
    "panes",
    "insert_rows",
    "delete_rows",
    "insert_columns",
    "delete_columns",
    "value",
    "formula",
    "date",
    "style",
    "number_format",
    "clear",
];

pub(crate) fn parse(json: &str) -> Result<Vec<Edit>> {
    let value: Value =
        serde_json::from_str(json).map_err(|error| format!("the edit map is not JSON: {error}"))?;
    let Value::Array(entries) = value else {
        return Err("the edit map is an array of objects, one for each edit".into());
    };
    entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            parse_entry(entry).map_err(|message| format!("entry {index}: {message}").into())
        })
        .collect()
}

fn parse_entry(entry: &Value) -> std::result::Result<Edit, String> {
    let Value::Object(entry) = entry else {
        return Err("an entry is an object".to_owned());
    };
    let entry_sheet = || match entry.get("sheet") {
        None => Ok(None),
        Some(Value::String(name)) => Ok(Some(SheetRef::Name(name.clone()))),
        Some(Value::Number(number)) => match number.as_u64().filter(|number| *number >= 1) {
            Some(number) => Ok(Some(SheetRef::Number(number as usize))),
            None => Err("sheet is a name, or a number from 1".to_owned()),
        },
        Some(_) => Err("sheet is a name, or a number from 1".to_owned()),
    };
    if let Some(operation) = crate::properties::parse(entry)? {
        if entry.contains_key("sheet") {
            return Err(
                "sheet does not go with a document property: they are the workbook's".to_owned(),
            );
        }
        return Ok(Edit {
            sheet: None,
            operation: Operation::Properties(operation),
        });
    }
    if let Some((cell, runs)) = crate::rich_text::parse(entry)? {
        return Ok(Edit {
            sheet: entry_sheet()?,
            operation: Operation::Write {
                cell,
                input: CellInput::RichText(runs),
            },
        });
    }
    if let Some((cell, operation)) = crate::comment::parse(entry)? {
        return Ok(Edit {
            sheet: entry_sheet()?,
            operation: Operation::Comment { cell, operation },
        });
    }
    if let Some((operation, _)) = crate::objects::parse(entry)? {
        return Ok(Edit {
            sheet: entry_sheet()?,
            operation: Operation::Object(operation),
        });
    }
    if let Some(operation) = crate::hyperlink::parse(entry)? {
        return Ok(Edit {
            sheet: entry_sheet()?,
            operation: Operation::Hyperlink(operation),
        });
    }
    if let Some(operation) = crate::sort::parse(entry)? {
        return Ok(Edit {
            sheet: entry_sheet()?,
            operation: Operation::Sort(operation),
        });
    }
    if let Some(operation) = crate::filter::parse(entry)? {
        return Ok(Edit {
            sheet: entry_sheet()?,
            operation: Operation::Filter(operation),
        });
    }
    if let Some(operation) = crate::sheet_setup::parse(entry)? {
        return Ok(Edit {
            sheet: entry_sheet()?,
            operation: Operation::Setup(operation),
        });
    }
    if let Some(operation) = crate::style_copy::parse(entry)? {
        return Ok(Edit {
            sheet: entry_sheet()?,
            operation: Operation::CopyStyle(operation),
        });
    }
    if let Some(operation) = crate::copy_rows::parse(entry)? {
        return Ok(Edit {
            sheet: entry_sheet()?,
            operation: Operation::CopyRows(operation),
        });
    }
    let named: Vec<&str> = OPERATIONS
        .into_iter()
        .filter(|key| entry.contains_key(*key))
        .collect();
    let (operation, allowed): (Operation, &[&str]) = match named.as_slice() {
        [] => {
            return Err(
                "an entry names its operation: a cell and its value, formula, date or rich_text; a range and its style, number_format or clear; copy_style and its to; add_sheet, rename_sheet, remove_sheet, move_sheet, sheet_state, columns and width, rows and height, freeze, or insert_rows, delete_rows, insert_columns, delete_columns, copy_rows and its to"
                    .to_owned(),
            );
        }
        [one] => match *one {
            "add_sheet" => (
                Operation::AddSheet {
                    name: text(entry, "add_sheet")?,
                    at: position_from_one(entry, "at")?,
                },
                &["add_sheet", "at"],
            ),
            "rename_sheet" => {
                let Value::Object(names) = &entry["rename_sheet"] else {
                    return Err(
                        "rename_sheet is an object such as {\"from\": \"Old\", \"to\": \"New\"}"
                            .to_owned(),
                    );
                };
                if let Some(key) = names
                    .keys()
                    .find(|key| !["from", "to"].contains(&key.as_str()))
                {
                    return Err(format!("{key} does not go with rename_sheet: from and to"));
                }
                (
                    Operation::RenameSheet {
                        sheet: sheet_reference(names.get("from"), "from")?,
                        to: text(names, "to")?,
                    },
                    &["rename_sheet"],
                )
            }
            "remove_sheet" => (
                Operation::RemoveSheet(sheet_reference(entry.get("remove_sheet"), "remove_sheet")?),
                &["remove_sheet"],
            ),
            "move_sheet" => (
                Operation::MoveSheet {
                    sheet: sheet_reference(entry.get("move_sheet"), "move_sheet")?,
                    to: position_from_one(entry, "to")?
                        .ok_or("move_sheet takes its place in to, a number from 1")?,
                },
                &["move_sheet", "to"],
            ),
            "sheet_state" => (
                Operation::SetState {
                    sheet: sheet_reference(entry.get("sheet_state"), "sheet_state")?,
                    state: match text(entry, "state")?.as_str() {
                        "visible" => SheetState::Visible,
                        "hidden" => SheetState::Hidden,
                        "veryHidden" => SheetState::VeryHidden,
                        other => {
                            return Err(format!(
                                "state is \"visible\", \"hidden\" or \"veryHidden\", not {other:?}"
                            ));
                        }
                    },
                },
                &["sheet_state", "state"],
            ),
            "active_sheet" => (
                Operation::ActiveSheet(sheet_reference(entry.get("active_sheet"), "active_sheet")?),
                &["active_sheet"],
            ),
            "columns" if entry.contains_key("autofit") => {
                if flag(entry, "autofit")? != Some(true) {
                    return Err("autofit is true".to_owned());
                }
                let optional = |key: &str| -> std::result::Result<Option<f64>, String> {
                    entry
                        .contains_key(key)
                        .then(|| number(entry, key))
                        .transpose()
                };
                (
                    Operation::Autofit {
                        columns: text(entry, "columns")?,
                        options: AutofitOptions {
                            min: optional("min")?,
                            max: optional("max")?,
                            rows: entry
                                .contains_key("autofit_rows")
                                .then(|| text(entry, "autofit_rows"))
                                .transpose()?,
                        },
                    },
                    &["sheet", "columns", "autofit", "min", "max", "autofit_rows"],
                )
            }
            "columns" if has_layout_key(entry) => (
                lines(entry, "columns", "width", false)?,
                &[
                    "sheet", "columns", "width", "hidden", "group", "collapse", "level", "reset",
                ],
            ),
            "rows" if entry.contains_key("autofit") => {
                if flag(entry, "autofit")? != Some(true) {
                    return Err("autofit is true".to_owned());
                }
                (
                    Operation::AutofitRows(text(entry, "rows")?),
                    &["sheet", "rows", "autofit"],
                )
            }
            "rows" if has_layout_key(entry) => (
                lines(entry, "rows", "height", true)?,
                &[
                    "sheet", "rows", "height", "hidden", "group", "collapse", "level", "reset",
                ],
            ),
            "columns" => (
                Operation::ColumnWidth {
                    columns: text(entry, "columns")?,
                    width: number(entry, "width")?,
                },
                &["sheet", "columns", "width"],
            ),
            "rows" => (
                Operation::RowHeight {
                    rows: text(entry, "rows")?,
                    height: number(entry, "height")?,
                },
                &["sheet", "rows", "height"],
            ),
            "merge" => (
                Operation::Merge {
                    range: text(entry, "merge")?,
                    across: flag(entry, "across")?.unwrap_or(false),
                },
                &["sheet", "merge", "across"],
            ),
            "unmerge" => (
                Operation::Unmerge(text(entry, "unmerge")?),
                &["sheet", "unmerge"],
            ),
            "panes" => (
                Operation::Panes(match &entry["panes"] {
                    Value::Null => None,
                    Value::String(kind) if kind == "split" => {
                        Some((number(entry, "x")?, number(entry, "y")?))
                    }
                    _ => {
                        return Err(
                            "panes is \"split\" (with x and y, in points), or null".to_owned()
                        );
                    }
                }),
                &["sheet", "panes", "x", "y"],
            ),
            "freeze" => (
                Operation::Freeze(match &entry["freeze"] {
                    Value::Null => None,
                    Value::String(cell) => Some(cell.clone()),
                    _ => return Err("freeze is a cell such as \"B2\", or null".to_owned()),
                }),
                &["sheet", "freeze"],
            ),
            key @ ("insert_rows" | "delete_rows" | "insert_columns" | "delete_columns") => (
                Operation::Grid {
                    insert: key.starts_with("insert"),
                    columns: key.ends_with("columns"),
                    span: text(entry, key)?,
                },
                match key {
                    "insert_rows" => &["sheet", "insert_rows"],
                    "delete_rows" => &["sheet", "delete_rows"],
                    "insert_columns" => &["sheet", "insert_columns"],
                    _ => &["sheet", "delete_columns"],
                },
            ),
            "value" => (
                Operation::Write {
                    cell: text(entry, "cell")?,
                    input: CellInput::Value(match &entry["value"] {
                        Value::Null => oxoffice_xlsx::Value::Empty,
                        Value::Bool(boolean) => oxoffice_xlsx::Value::Boolean(*boolean),
                        Value::Number(number) => oxoffice_xlsx::Value::Number(
                            number.as_f64().ok_or("value is a number Excel holds")?,
                        ),
                        Value::String(text) => oxoffice_xlsx::Value::Text(text.clone()),
                        _ => {
                            return Err(
                                "value is a number, a string, true, false or null".to_owned()
                            );
                        }
                    }),
                },
                &["sheet", "cell", "value"],
            ),
            "formula" => (
                Operation::Write {
                    cell: text(entry, "cell")?,
                    input: CellInput::Formula(
                        text(entry, "formula")?,
                        FormulaOptions {
                            stored: flag(entry, "stored")?.unwrap_or(false),
                            spill: spill(entry)?,
                        },
                    ),
                },
                &["sheet", "cell", "formula", "stored", "spill"],
            ),
            "date" => {
                let date = text(entry, "date")?;
                let Some(value) = DateValue::parse(&date) else {
                    return Err(format!(
                        "date is YYYY-MM-DD, with a time HH:MM[:SS] after a space or a T, or a time alone, not {date:?}"
                    ));
                };
                (
                    Operation::Write {
                        cell: text(entry, "cell")?,
                        input: CellInput::Date(value),
                    },
                    &["sheet", "cell", "date"],
                )
            }
            "style" => (
                Operation::Style {
                    range: text(entry, "range")?,
                    patch: Box::new(style(&entry["style"])?),
                },
                &["sheet", "range", "style"],
            ),
            "number_format" => (
                Operation::Style {
                    range: text(entry, "range")?,
                    patch: Box::new(StylePatch {
                        number_format: Some(text(entry, "number_format")?),
                        ..StylePatch::default()
                    }),
                },
                &["sheet", "range", "number_format"],
            ),
            _ => (
                Operation::Clear {
                    range: text(entry, "range")?,
                    what: match text(entry, "clear")?.as_str() {
                        "contents" => Clear::Contents,
                        "formats" => Clear::Formats,
                        "all" => Clear::All,
                        other => {
                            return Err(format!(
                                "clear is \"contents\", \"formats\" or \"all\", not {other:?}"
                            ));
                        }
                    },
                },
                &["sheet", "range", "clear"],
            ),
        },
        several => {
            return Err(format!(
                "an entry does one thing, and this one has {}",
                several.join(" and ")
            ));
        }
    };
    if let Some(key) = entry.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(format!("{key} does not go with {}", named[0]));
    }
    let sheet = match entry.get("sheet") {
        None => None,
        Some(Value::String(name)) => Some(SheetRef::Name(name.clone())),
        Some(Value::Number(number)) => match number.as_u64().filter(|number| *number >= 1) {
            Some(number) => Some(SheetRef::Number(number as usize)),
            None => return Err("sheet is a name, or a number from 1".to_owned()),
        },
        Some(_) => return Err("sheet is a name, or a number from 1".to_owned()),
    };
    Ok(Edit { sheet, operation })
}

/// A sheet named by a name, or by a number from 1.
fn sheet_reference(value: Option<&Value>, key: &str) -> std::result::Result<SheetRef, String> {
    match value {
        Some(Value::String(name)) => Ok(SheetRef::Name(name.clone())),
        Some(Value::Number(number)) => match number.as_u64().filter(|number| *number >= 1) {
            Some(number) => Ok(SheetRef::Number(number as usize)),
            None => Err(format!("{key} is a sheet's name, or its number from 1")),
        },
        _ => Err(format!("{key} is a sheet's name, or its number from 1")),
    }
}

/// A position counted from 1 (the command line's), as 0-based, when the
/// entry has it.
fn position_from_one(
    entry: &Map<String, Value>,
    key: &str,
) -> std::result::Result<Option<usize>, String> {
    match entry.get(key) {
        None => Ok(None),
        Some(value) => match value.as_u64().filter(|position| *position >= 1) {
            Some(position) => Ok(Some(position as usize - 1)),
            None => Err(format!("{key} is a position, a number from 1")),
        },
    }
}

/// Whether a `rows` or `columns` entry says more than a size.
fn has_layout_key(entry: &Map<String, Value>) -> bool {
    ["hidden", "group", "collapse", "level", "reset"]
        .iter()
        .any(|key| entry.contains_key(*key))
}

/// The steps of a `rows` or `columns` entry: a size and `hidden` together,
/// or one of `group`, `collapse`, `level` and `reset`.
fn lines(
    entry: &Map<String, Value>,
    key: &str,
    size: &str,
    rows: bool,
) -> std::result::Result<Operation, String> {
    // The size is checked here, so that the entry's two writes cannot fail
    // halfway: what is left to refuse is the hiding, which goes first.
    let mut steps = Vec::new();
    if let Some(hidden) = flag(entry, "hidden")? {
        steps.push(Step::Hidden(hidden));
    }
    if entry.contains_key(size) {
        let (unit, most) = if rows {
            ("points", 409.5)
        } else {
            ("characters", 255.0)
        };
        let value = number(entry, size)?;
        if !value.is_finite() || value <= 0.0 || value > most {
            return Err(format!(
                "{size} is a number of {unit} above 0 and at most {most}"
            ));
        }
        steps.push(Step::Size(value));
    }
    let alone = ["group", "collapse", "level", "reset"];
    let named: Vec<&str> = alone
        .into_iter()
        .filter(|name| entry.contains_key(*name))
        .collect();
    if let [name, ..] = named.as_slice()
        && (named.len() > 1 || !steps.is_empty())
    {
        let other = named
            .get(1)
            .copied()
            .or_else(|| {
                steps.first().map(|_| {
                    if entry.contains_key(size) {
                        size
                    } else {
                        "hidden"
                    }
                })
            })
            .unwrap_or(name);
        return Err(format!("{other} does not go with {name}"));
    }
    match named.as_slice() {
        ["group"] => steps.push(Step::Group(
            flag(entry, "group")?.ok_or("group is true or false")?,
        )),
        ["collapse"] => steps.push(Step::Collapse(
            flag(entry, "collapse")?.ok_or("collapse is true or false")?,
        )),
        ["level"] => {
            let level = number(entry, "level")?;
            if level.fract() != 0.0 || !(0.0..=7.0).contains(&level) {
                return Err("level is a whole number from 0 to 7".to_owned());
            }
            steps.push(Step::Level(level as u8));
        }
        ["reset"] => {
            if flag(entry, "reset")? != Some(true) {
                return Err("reset is true".to_owned());
            }
            steps.push(Step::Reset);
        }
        _ => {}
    }
    Ok(Operation::Lines {
        rows,
        span: text(entry, key)?,
        steps,
    })
}

fn text(entry: &Map<String, Value>, key: &str) -> std::result::Result<String, String> {
    match entry.get(key) {
        Some(Value::String(text)) => Ok(text.clone()),
        _ => Err(format!("{key} is a string")),
    }
}

/// Where `"spill"` says a formula spills: `true` from its cell over its
/// result, a range (`"J2:J5"`) over that range, `false` or nothing not at
/// all.
fn spill(entry: &Map<String, Value>) -> std::result::Result<Option<Spill>, String> {
    match entry.get("spill") {
        None | Some(Value::Bool(false)) => Ok(None),
        Some(Value::Bool(true)) => Ok(Some(Spill::Anchor)),
        Some(Value::String(range)) => CellRange::parse(range)
            .map(|range| Some(Spill::Range(range)))
            .ok_or_else(|| {
                format!("spill is true, false or a range such as \"J2:J5\", not {range:?}")
            }),
        Some(_) => Err("spill is true, false or a range such as \"J2:J5\"".to_owned()),
    }
}

fn flag(entry: &Map<String, Value>, key: &str) -> std::result::Result<Option<bool>, String> {
    match entry.get(key) {
        None => Ok(None),
        Some(Value::Bool(flag)) => Ok(Some(*flag)),
        Some(_) => Err(format!("{key} is true or false")),
    }
}

/// The style of a `style` entry: an object of the parts it changes.
fn style(value: &Value) -> std::result::Result<StylePatch, String> {
    let Value::Object(parts) = value else {
        return Err("style is an object such as {\"bold\": true, \"fill\": \"FFFF00\"}".to_owned());
    };
    let mut patch = StylePatch::default();
    for key in parts.keys() {
        match key.as_str() {
            "bold" => patch.bold = flag(parts, key)?,
            "italic" => patch.italic = flag(parts, key)?,
            "underline" => patch.underline = flag(parts, key)?,
            "strike" => patch.strike = flag(parts, key)?,
            "wrap_text" => patch.wrap_text = flag(parts, key)?,
            "shrink_to_fit" => patch.shrink_to_fit = flag(parts, key)?,
            "indent" => patch.indent = Some(whole(parts, key)?),
            "text_rotation" => patch.text_rotation = Some(whole(parts, key)?),
            "reading_order" => patch.reading_order = Some(whole(parts, key)?),
            "locked" => patch.locked = flag(parts, key)?,
            "hidden" => patch.hidden = flag(parts, key)?,
            "font_vertical_align" => patch.font_vertical_align = Some(text(parts, key)?),
            "reset" => patch.reset = reset(parts, key)?,
            "border_diagonal_up" => patch.border_diagonal_up = flag(parts, key)?,
            "border_diagonal_down" => patch.border_diagonal_down = flag(parts, key)?,
            "font_size" => patch.font_size = Some(number(parts, key)?),
            "font_name" => patch.font_name = Some(text(parts, key)?),
            "font_color" => patch.font_color = Some(text(parts, key)?),
            "fill" => patch.fill = Some(text(parts, key)?),
            "border" => patch.border = Some(text(parts, key)?),
            "border_color" => patch.border_color = Some(text(parts, key)?),
            "border_left" => patch.border_left = Some(text(parts, key)?),
            "border_right" => patch.border_right = Some(text(parts, key)?),
            "border_top" => patch.border_top = Some(text(parts, key)?),
            "border_bottom" => patch.border_bottom = Some(text(parts, key)?),
            "border_diagonal" => patch.border_diagonal = Some(text(parts, key)?),
            "border_left_color" => patch.border_left_color = Some(text(parts, key)?),
            "border_right_color" => patch.border_right_color = Some(text(parts, key)?),
            "border_top_color" => patch.border_top_color = Some(text(parts, key)?),
            "border_bottom_color" => patch.border_bottom_color = Some(text(parts, key)?),
            "border_diagonal_color" => patch.border_diagonal_color = Some(text(parts, key)?),
            "horizontal" => patch.horizontal = Some(text(parts, key)?),
            "vertical" => patch.vertical = Some(text(parts, key)?),
            "number_format" => patch.number_format = Some(text(parts, key)?),
            other => {
                return Err(format!(
                    "{other} is not a part of a style: bold, italic, underline, strike, font_name, font_size, font_color, fill, border, border_color, border_left, border_right, border_top, border_bottom, border_diagonal (each with _color; border_diagonal_up, border_diagonal_down), horizontal, vertical, wrap_text, shrink_to_fit, indent, text_rotation, reading_order, number_format, font_vertical_align, locked, hidden or reset"
                ));
            }
        }
    }
    Ok(patch)
}

/// The parts a `reset` names.
fn reset(parts: &Map<String, Value>, key: &str) -> std::result::Result<Vec<StylePart>, String> {
    let names = StylePart::ALL.map(StylePart::as_str).join(", ");
    let Some(Value::Array(list)) = parts.get(key) else {
        return Err(format!("{key} is a list of the parts to put back: {names}"));
    };
    list.iter()
        .map(|name| {
            name.as_str()
                .and_then(StylePart::parse)
                .ok_or_else(|| format!("{key} names {name} but a part is one of {names}"))
        })
        .collect()
}

/// A whole number from 0; the range of each part is the style's own message.
fn whole(entry: &Map<String, Value>, key: &str) -> std::result::Result<u32, String> {
    match entry.get(key).and_then(Value::as_i64) {
        Some(number) if number < 0 => Err(format!("{key} is a whole number from 0, not {number}")),
        Some(number) => Ok(u32::try_from(number).unwrap_or(u32::MAX)),
        None => Err(format!("{key} is a whole number")),
    }
}

fn number(entry: &Map<String, Value>, key: &str) -> std::result::Result<f64, String> {
    match entry.get(key).and_then(Value::as_f64) {
        Some(number) => Ok(number),
        None => Err(format!("{key} is a number")),
    }
}

/// The 0-based position of the sheet `reference` names.
fn position(workbook: &Workbook, reference: &SheetRef) -> std::result::Result<usize, String> {
    match reference {
        SheetRef::Name(name) => {
            if let Some(sheet) = workbook.sheet(name) {
                return Ok(sheet.position());
            }
            // A name is read first; a number written as text is a position.
            match name.parse::<usize>() {
                Ok(number) => position(workbook, &SheetRef::Number(number)),
                Err(_) => Err(format!("no sheet is named {name:?}")),
            }
        }
        SheetRef::Number(number) => {
            let count = workbook.sheets().len();
            if (1..=count).contains(number) {
                Ok(number - 1)
            } else {
                Err(format!(
                    "the workbook has {count} sheet(s), and none is number {number}"
                ))
            }
        }
    }
}

/// The name of the sheet `reference` names.
fn named(workbook: &Workbook, reference: &SheetRef) -> std::result::Result<String, String> {
    let position = position(workbook, reference)?;
    Ok(workbook
        .sheet_at(position)
        .expect("a position just found")
        .name()
        .to_owned())
}

/// The relationship id of the sheet at `position`: what names it through
/// the changes that move sheets.
fn relationship_of(workbook: &Workbook, position: usize) -> Option<String> {
    workbook
        .sheet_at(position)
        .map(|sheet| sheet.relationship_id().to_owned())
}

/// Where the sheet `relationship` names is now; `fallback`, kept in range,
/// when it is gone.
fn position_of(workbook: &Workbook, relationship: Option<&str>, fallback: usize) -> usize {
    relationship
        .and_then(|id| {
            workbook
                .sheets()
                .find(|sheet| sheet.relationship_id() == id)
                .map(|sheet| sheet.position())
        })
        .unwrap_or_else(|| fallback.min(workbook.sheets().len().saturating_sub(1)))
}

/// Makes `edits` in `workbook`, in order; the first that is refused ends it,
/// named by its place in the map.
pub(crate) fn apply(workbook: &mut Workbook, edits: &[Edit]) -> Result<()> {
    // The first visible worksheet, as the commands that read cells take it.
    let mut current = workbook
        .sheets()
        .find(|sheet| {
            sheet.kind() == oxoffice_xlsx::SheetKind::Worksheet
                && sheet.state() == oxoffice_xlsx::SheetState::Visible
        })
        .map_or(0, |sheet| sheet.position());
    for (index, edit) in edits.iter().enumerate() {
        let refused = |message: String| format!("entry {index}: {message}");
        if let Some(reference) = &edit.sheet {
            current = position(workbook, reference).map_err(refused)?;
        }
        match &edit.operation {
            Operation::AddSheet { name, at } => {
                let count = workbook.sheets().len();
                if at.is_some_and(|at| at > count) {
                    return Err(refused(format!(
                        "at {} is past the end: the workbook has {count} sheets, numbered from 1",
                        at.unwrap_or(0) + 1
                    ))
                    .into());
                }
                let at = at.unwrap_or(count);
                current = workbook
                    .insert_sheet(name, at)
                    .map_err(|e| refused(e.to_string()))?
                    .position();
            }
            Operation::RenameSheet { sheet, to } => {
                let name = named(workbook, sheet).map_err(refused)?;
                workbook
                    .rename_sheet(&name, to)
                    .map_err(|e| refused(e.to_string()))?;
            }
            Operation::RemoveSheet(sheet) => {
                let name = named(workbook, sheet).map_err(refused)?;
                let keep = relationship_of(workbook, current);
                workbook
                    .remove_sheet(&name)
                    .map_err(|e| refused(e.to_string()))?;
                current = position_of(workbook, keep.as_deref(), current);
            }
            Operation::MoveSheet { sheet, to } => {
                let name = named(workbook, sheet).map_err(refused)?;
                let count = workbook.sheets().len();
                if *to >= count {
                    return Err(refused(format!(
                        "to {} is past the end: the workbook has {count} sheets, numbered from 1",
                        to + 1
                    ))
                    .into());
                }
                let keep = relationship_of(workbook, current);
                workbook
                    .move_sheet(&name, *to)
                    .map_err(|e| refused(e.to_string()))?;
                current = position_of(workbook, keep.as_deref(), current);
            }
            Operation::SetState { sheet, state } => {
                let name = named(workbook, sheet).map_err(refused)?;
                workbook
                    .set_sheet_state(&name, *state)
                    .map_err(|e| refused(e.to_string()))?;
            }
            Operation::ActiveSheet(sheet) => {
                let name = named(workbook, sheet).map_err(refused)?;
                workbook
                    .set_active_sheet(&name)
                    .map_err(|e| refused(e.to_string()))?;
            }
            Operation::Properties(properties) => {
                properties
                    .apply(workbook)
                    .map_err(|e| refused(e.to_string()))?;
            }
            Operation::Object(object) if !object.on_sheet() => {
                object
                    .apply_to_workbook(workbook)
                    .map_err(|e| refused(e.to_string()))?;
            }
            operation => {
                let mut sheet = workbook
                    .sheet_at_mut(current)
                    .ok_or_else(|| refused("the workbook has no sheet to edit".to_owned()))?;
                match operation {
                    Operation::ColumnWidth { columns, width } => {
                        sheet.set_column_width(columns, *width)
                    }
                    Operation::Autofit { columns, options } => {
                        sheet.autofit_columns(columns, options.clone()).map(|_| ())
                    }
                    Operation::AutofitRows(rows) => sheet.autofit_rows(rows).map(|_| ()),
                    Operation::RowHeight { rows, height } => sheet.set_row_height(rows, *height),
                    Operation::Freeze(cell) => sheet.freeze_panes(cell.as_deref()),
                    Operation::Lines { rows, span, steps } => {
                        steps.iter().try_for_each(|step| match (rows, step) {
                            (true, Step::Size(size)) => sheet.set_row_height(span, *size),
                            (false, Step::Size(size)) => sheet.set_column_width(span, *size),
                            (true, Step::Hidden(true)) => sheet.hide_rows(span),
                            (true, Step::Hidden(false)) => sheet.show_rows(span),
                            (false, Step::Hidden(true)) => sheet.hide_columns(span),
                            (false, Step::Hidden(false)) => sheet.show_columns(span),
                            (true, Step::Group(true)) => sheet.group_rows(span),
                            (true, Step::Group(false)) => sheet.ungroup_rows(span),
                            (false, Step::Group(true)) => sheet.group_columns(span),
                            (false, Step::Group(false)) => sheet.ungroup_columns(span),
                            (true, Step::Collapse(true)) => sheet.collapse_rows(span),
                            (true, Step::Collapse(false)) => sheet.expand_rows(span),
                            (false, Step::Collapse(true)) => sheet.collapse_columns(span),
                            (false, Step::Collapse(false)) => sheet.expand_columns(span),
                            (true, Step::Level(level)) => sheet.set_row_outline_level(span, *level),
                            (false, Step::Level(level)) => {
                                sheet.set_column_outline_level(span, *level)
                            }
                            (true, Step::Reset) => sheet.reset_row_height(span),
                            (false, Step::Reset) => sheet.reset_column_width(span),
                        })
                    }
                    Operation::Merge { range, across } => {
                        sheet.merge_cells(range, *across).map(|_| ())
                    }
                    Operation::Unmerge(range) => sheet.unmerge_cells(range).map(|_| ()),
                    Operation::Panes(Some((x, y))) => sheet.split_panes(*x, *y),
                    Operation::Panes(None) => sheet.remove_panes(),
                    Operation::Grid {
                        insert,
                        columns,
                        span,
                    } => match (insert, columns) {
                        (true, false) => sheet.insert_rows(span),
                        (false, false) => sheet.delete_rows(span),
                        (true, true) => sheet.insert_columns(span),
                        (false, true) => sheet.delete_columns(span),
                    },
                    Operation::Write { cell, input } => sheet.set_value(cell, input.clone()),
                    Operation::Style { range, patch } => sheet.set_style(range, patch),
                    Operation::Clear { range, what } => sheet.clear(range, *what),
                    Operation::Comment { cell, operation } => operation.apply(cell, &mut sheet),
                    Operation::Object(object) => object.apply_to_sheet(&mut sheet),
                    Operation::Hyperlink(link) => link.apply(&mut sheet),
                    Operation::Filter(filter) => filter.apply(&mut sheet),
                    Operation::Sort(sort) => sort.apply(&mut sheet),
                    Operation::Setup(setup) => setup.apply(&mut sheet),
                    Operation::CopyStyle(copy) => copy.apply(&mut sheet),
                    Operation::CopyRows(copy) => copy.apply(&mut sheet),
                    _ => unreachable!("a sheet's own operations are made above"),
                }
                .map_err(|e| refused(e.to_string()))?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_does_one_thing_and_a_refusal_names_it() {
        let parsed = parse(
            r#"[{"add_sheet": "Summary"},
                {"sheet": 2, "columns": "A:C", "width": 20},
                {"rows": "2:5", "height": 30.5},
                {"sheet": "Data", "freeze": "B2"},
                {"freeze": null}]"#,
        )
        .unwrap();
        assert_eq!(parsed.len(), 5);
        assert_eq!(parsed[1].sheet, Some(SheetRef::Number(2)));
        assert_eq!(
            parsed[3].operation,
            Operation::Freeze(Some("B2".to_owned()))
        );
        assert_eq!(parsed[4].operation, Operation::Freeze(None));

        let cells = parse(
            r#"[{"sheet": "Data", "cell": "B2", "value": 3},
                {"cell": "B3", "value": "3"},
                {"cell": "B4", "value": null},
                {"cell": "D2", "formula": "B2*C2", "spill": true},
                {"cell": "F2", "formula": "SORT(A2:A5)", "spill": "F2:F5"},
                {"cell": "E2", "date": "2026-01-05"},
                {"range": "A1:F1", "style": {"bold": true, "fill": "FFFF00", "font_size": 12}},
                {"range": "C2:C8", "number_format": "0.00"},
                {"range": "A20:B30", "clear": "contents"}]"#,
        )
        .unwrap();
        let operations: Vec<&Operation> = cells.iter().map(|edit| &edit.operation).collect();
        let write = |cell: &str, input| Operation::Write {
            cell: cell.to_owned(),
            input,
        };
        assert_eq!(
            operations[..4],
            [
                &write("B2", CellInput::from(3.0)),
                &write("B3", CellInput::from("3")),
                &write("B4", CellInput::Value(oxoffice_xlsx::Value::Empty)),
                &write(
                    "D2",
                    CellInput::Formula(
                        "B2*C2".to_owned(),
                        FormulaOptions {
                            stored: false,
                            spill: Some(Spill::Anchor)
                        }
                    )
                ),
            ]
        );
        assert_eq!(
            operations[4],
            &write(
                "F2",
                CellInput::Formula(
                    "SORT(A2:A5)".to_owned(),
                    FormulaOptions {
                        stored: false,
                        spill: Some(Spill::Range(CellRange::parse("F2:F5").unwrap()))
                    }
                )
            )
        );
        assert!(matches!(
            operations[5],
            Operation::Write {
                input: CellInput::Date(_),
                ..
            }
        ));
        assert_eq!(
            operations[6],
            &Operation::Style {
                range: "A1:F1".to_owned(),
                patch: Box::new(StylePatch {
                    bold: Some(true),
                    fill: Some("FFFF00".to_owned()),
                    font_size: Some(12.0),
                    ..StylePatch::default()
                })
            }
        );
        assert_eq!(
            operations[8],
            &Operation::Clear {
                range: "A20:B30".to_owned(),
                what: Clear::Contents
            }
        );

        let layout = parse(
            r#"[{"rows": "3:5", "hidden": true, "height": 30},
                {"rows": "3:8", "group": false},
                {"columns": "B:C", "collapse": true},
                {"columns": "B", "level": 2},
                {"rows": "3", "reset": true},
                {"merge": "A1:C2", "across": true},
                {"unmerge": "A1:C2"},
                {"panes": "split", "x": 120, "y": 40},
                {"panes": null}]"#,
        )
        .unwrap();
        assert_eq!(
            layout[0].operation,
            Operation::Lines {
                rows: true,
                span: "3:5".to_owned(),
                steps: vec![Step::Hidden(true), Step::Size(30.0)]
            }
        );
        assert_eq!(layout[7].operation, Operation::Panes(Some((120.0, 40.0))));
        assert_eq!(layout[8].operation, Operation::Panes(None));

        for (case, json, message) in [
            (
                "a group with a hidden",
                r#"[{"rows": "3", "group": true, "hidden": true}]"#,
                "entry 0: hidden does not go with group",
            ),
            (
                "a size that would fail after the hiding",
                r#"[{"rows": "3", "hidden": true, "height": 500}]"#,
                "entry 0: height is a number of points above 0 and at most 409.5",
            ),
            (
                "a level out of range",
                r#"[{"columns": "B", "level": 9}]"#,
                "entry 0: level is a whole number from 0 to 7",
            ),
            (
                "a split without its y",
                r#"[{"panes": "split", "x": 1}]"#,
                "entry 0: y is a number",
            ),
            ("not JSON", "[", "not JSON"),
            ("not an array", "{}", "an array of objects"),
            ("not an object", "[1]", "entry 0: an entry is an object"),
            (
                "no operation",
                r#"[{"sheet": 1}]"#,
                "entry 0: an entry names its operation",
            ),
            (
                "two operations",
                r#"[{"add_sheet": "A"}, {"columns": "A", "width": 1, "rows": "1", "height": 1}]"#,
                "entry 1: an entry does one thing, and this one has columns and rows",
            ),
            (
                "a key of another operation",
                r#"[{"freeze": "B2", "width": 3}]"#,
                "entry 0: width does not go with freeze",
            ),
            (
                "no width",
                r#"[{"columns": "A"}]"#,
                "entry 0: width is a number",
            ),
            (
                "a text width",
                r#"[{"columns": "A", "width": "20"}]"#,
                "entry 0: width is a number",
            ),
            (
                "a number as columns",
                r#"[{"columns": 3, "width": 2}]"#,
                "entry 0: columns is a string",
            ),
            (
                "freeze as a number",
                r#"[{"freeze": 2}]"#,
                "entry 0: freeze is a cell",
            ),
            (
                "sheet 0",
                r#"[{"sheet": 0, "freeze": "B2"}]"#,
                "entry 0: sheet is a name, or a number from 1",
            ),
            (
                "sheet true",
                r#"[{"sheet": true, "freeze": "B2"}]"#,
                "entry 0: sheet is a name, or a number from 1",
            ),
            (
                "a value and a formula",
                r#"[{"cell": "A1", "value": 1, "formula": "1"}]"#,
                "entry 0: an entry does one thing, and this one has value and formula",
            ),
            (
                "a value without its cell",
                r#"[{"value": 1}]"#,
                "entry 0: cell is a string",
            ),
            (
                "a value that is a list",
                r#"[{"cell": "A1", "value": [1]}]"#,
                "entry 0: value is a number, a string, true, false or null",
            ),
            (
                "a date that is not one",
                r#"[{"cell": "A1", "date": "5/1/2026"}]"#,
                "entry 0: date is YYYY-MM-DD",
            ),
            (
                "a style part that is not one",
                r#"[{"range": "A1", "style": {"colour": "FF0000"}}]"#,
                "entry 0: colour is not a part of a style",
            ),
            (
                "a reset of a part that is not one",
                r#"[{"range": "A1", "style": {"reset": ["colour"]}}]"#,
                "entry 0: reset names \"colour\" but a part is one of font, fill, border, alignment, protection, number_format",
            ),
            (
                "a reset that is not a list",
                r#"[{"range": "A1", "style": {"reset": "fill"}}]"#,
                "entry 0: reset is a list of the parts to put back",
            ),
            (
                "a clear of something else",
                r#"[{"range": "A1", "clear": "values"}]"#,
                "entry 0: clear is \"contents\", \"formats\" or \"all\"",
            ),
            (
                "a spill that is no range",
                r#"[{"cell": "A1", "formula": "1", "spill": "down"}]"#,
                "entry 0: spill is true, false or a range such as \"J2:J5\", not \"down\"",
            ),
            (
                "stored as text",
                r#"[{"cell": "A1", "formula": "1", "stored": "yes"}]"#,
                "entry 0: stored is true or false",
            ),
        ] {
            let error = parse(json).unwrap_err().to_string();
            assert!(error.contains(message), "{case}: {error}");
        }
    }
}
