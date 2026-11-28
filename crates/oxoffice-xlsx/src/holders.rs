//! The registry of holders (M3 of #724): every place a reference or a
//! sheet name lives in a workbook, and what a change does to it.
//!
//! The registry is `holders.toml`, read once. A `[[part]]` classifies the
//! parts of a package by content type; a `[[holder]]` names an element of
//! a kind of part (by its local name), an attribute of it or its text, what
//! the value is ([`Holds`]) and an [`Action`] for each kind of change: a
//! rename, a removal, a reorder or an insert, rows, columns. The sheet
//! operations are driven by it, and a test walks every part of every corpus
//! workbook so that a value that reads as a reference and has no entry
//! fails. A piece that rewrites another change (rows and columns, names,
//! tables) fills its column in the file and reads the same registry.

use std::sync::OnceLock;

/// What a change does to a holder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// The value follows the change.
    Rewritten,
    /// The value goes with the part or the sheet it is in.
    Removed,
    /// The value stays as it is: what Excel does.
    Kept,
    /// The change is refused when the value names the sheet.
    Refuses,
    /// Nothing to do.
    Unaffected,
    /// Not written yet.
    Todo,
}

impl Action {
    fn parse(text: &str) -> Option<Action> {
        Some(match text {
            "rewritten" => Action::Rewritten,
            "removed" => Action::Removed,
            "kept" => Action::Kept,
            "refuses" => Action::Refuses,
            "unaffected" => Action::Unaffected,
            "todo" => Action::Todo,
            _ => return None,
        })
    }
}

/// What the value of a holder is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holds {
    /// A formula as stored.
    Formula,
    /// A hyperlink's target: a reference or a name, with a sheet prefix or not.
    Location,
    /// The name of a sheet.
    SheetName,
    /// The `sheetId` of a sheet.
    SheetId,
    /// A 0-based position among the tabs.
    SheetIndex,
    Area,
    Cell,
    /// A drawing or VML anchor, a row or a column of one.
    Anchor,
    ColumnName,
    /// A flag of a view.
    Flag,
    /// The `[Book.xlsx]Sheet1!PivotTable1` a pivot chart reads.
    PivotSource,
    /// The `id` of a table.
    TableId,
    /// The name of a table or a defined name.
    Name,
    /// Looks like a reference and is not one.
    NotAReference,
}

impl Holds {
    fn parse(text: &str) -> Option<Holds> {
        Some(match text {
            "formula" => Holds::Formula,
            "location" => Holds::Location,
            "sheet-name" => Holds::SheetName,
            "sheet-id" => Holds::SheetId,
            "sheet-index" => Holds::SheetIndex,
            "area" => Holds::Area,
            "cell" => Holds::Cell,
            "anchor" => Holds::Anchor,
            "column-name" => Holds::ColumnName,
            "flag" => Holds::Flag,
            "pivot-source" => Holds::PivotSource,
            "table-id" => Holds::TableId,
            "name" => Holds::Name,
            "not-a-reference" => Holds::NotAReference,
            _ => return None,
        })
    }
}

/// One holder: an element of a kind of part, its attribute or its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    /// The kind of part (`worksheet`, `chart`, `table`...), see [`Part`].
    pub part: String,
    /// The local name of the element.
    pub element: String,
    /// The attribute, or `None` for the text of the element.
    pub attribute: Option<String>,
    pub holds: Holds,
    pub rename: Action,
    pub remove: Action,
    /// Reordering or inserting a sheet.
    pub moves: Action,
    pub rows: Action,
    pub columns: Action,
}

/// A kind of part and the content types that make a part of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub kind: String,
    pub content_types: Vec<String>,
}

/// The holders and the part kinds. See the [module](self).
#[derive(Debug)]
pub struct Registry {
    pub parts: Vec<Part>,
    pub holders: Vec<Holder>,
}

impl Registry {
    /// The kind of part a content type makes (`none` for a part that holds
    /// no reference), `None` when the registry does not know it.
    pub fn kind_of(&self, content_type: &str) -> Option<&str> {
        self.parts
            .iter()
            .find(|part| {
                part.content_types
                    .iter()
                    .any(|known| known.eq_ignore_ascii_case(content_type))
            })
            .map(|part| part.kind.as_str())
    }

    /// The holders of a kind of part.
    pub fn holders_of<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a Holder> {
        self.holders
            .iter()
            .filter(move |holder| holder.part == kind)
    }
}

/// The registry of `holders.toml`.
pub fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        parse(include_str!("../holders.toml")).expect("holders.toml is a valid registry")
    })
}

/// The lines of a table, `key` and the values it gives.
type Entries = Vec<(String, Vec<String>)>;

/// Reads the registry: `[[part]]` and `[[holder]]` tables whose lines are
/// `key = "text"` or `key = ["text", ...]`.
fn parse(text: &str) -> Result<Registry, String> {
    let mut registry = Registry {
        parts: Vec::new(),
        holders: Vec::new(),
    };
    let mut table: Option<(&str, Entries)> = None;
    let mut tables = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix("[[").and_then(|l| l.strip_suffix("]]")) {
            tables.extend(table.take());
            table = Some((name, Vec::new()));
            continue;
        }
        let (key, value) = line
            .split_once(" = ")
            .ok_or_else(|| format!("line {}: `key = value` expected", number + 1))?;
        let values =
            if let Some(list) = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
                list.split(',')
                    .map(|item| unquote(item.trim()))
                    .collect::<Option<Vec<_>>>()
            } else {
                unquote(value).map(|single| vec![single])
            }
            .ok_or_else(|| format!("line {}: a quoted text expected", number + 1))?;
        table
            .as_mut()
            .ok_or_else(|| format!("line {}: a value outside a table", number + 1))?
            .1
            .push((key.to_owned(), values));
    }
    tables.extend(table);
    for (name, entries) in tables {
        let get = |key: &str| {
            entries
                .iter()
                .find(|(entry, _)| entry == key)
                .map(|(_, values)| values.as_slice())
        };
        let one = |key: &str| -> Result<&str, String> {
            match get(key) {
                Some([value]) => Ok(value),
                _ => Err(format!("a [[{name}]] has no single `{key}`")),
            }
        };
        match name {
            "part" => registry.parts.push(Part {
                kind: one("kind")?.to_owned(),
                content_types: get("content_types").unwrap_or_default().to_vec(),
            }),
            "holder" => {
                let action = |key: &str| {
                    Action::parse(one(key)?).ok_or_else(|| format!("`{key}` is not an action"))
                };
                registry.holders.push(Holder {
                    part: one("part")?.to_owned(),
                    element: one("element")?.to_owned(),
                    attribute: one("attr").ok().map(str::to_owned),
                    holds: Holds::parse(one("holds")?)
                        .ok_or_else(|| "`holds` is not a kind of value".to_owned())?,
                    rename: action("rename")?,
                    remove: action("remove")?,
                    moves: action("move")?,
                    rows: action("rows")?,
                    columns: action("columns")?,
                });
            }
            other => return Err(format!("unknown table [[{other}]]")),
        }
    }
    Ok(registry)
}

fn unquote(text: &str) -> Option<String> {
    text.strip_prefix('"')?.strip_suffix('"').map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registry_reads_and_every_sheet_change_has_its_action() {
        let registry = registry();
        assert!(registry.holders.len() > 50);
        for holder in &registry.holders {
            let name = format!("{}/{}@{:?}", holder.part, holder.element, holder.attribute);
            // Every change is written.
            for action in [
                holder.rename,
                holder.remove,
                holder.moves,
                holder.rows,
                holder.columns,
            ] {
                assert_ne!(action, Action::Todo, "{name}");
            }
            // A holder of a part kind the registry knows.
            assert!(
                registry.parts.iter().any(|part| part.kind == holder.part)
                    || holder.part == "relationship",
                "{name}"
            );
        }
        assert_eq!(
            registry
                .kind_of("application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml"),
            Some("table")
        );
    }
}
