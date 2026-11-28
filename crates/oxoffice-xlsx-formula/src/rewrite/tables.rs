//! Renaming and removing a table, renaming and dropping one of its columns,
//! in structured references: `Expenses[Amount]`,
//! `Expenses[[#This Row],[Quantity]]`, `Expenses[[Date]:[Amount]]`,
//! `Expenses[#Totals]`.

use std::ops::Range;

use super::prefix::{Prefix, parse_prefix};

/// A structured reference token cut up: where its table name is and where
/// each column it names is, by range, with the column's name as written
/// without escapes.
struct Parts {
    table: Range<usize>,
    columns: Vec<(Range<usize>, String)>,
}

fn parts(token: &str) -> Option<Parts> {
    let start = match parse_prefix(token) {
        Some(Prefix::Sheets { end, .. }) => end,
        Some(Prefix::External) => return None,
        None => 0,
    };
    let open = start + token[start..].find('[')?;
    let table = start..open;
    let mut columns = Vec::new();
    // Items are the `[...]` inside, or the one text of `T[col]`.
    let inner = open + 1..token.len().checked_sub(1)?;
    if !token.ends_with(']') || inner.start > inner.end {
        return None;
    }
    let content = &token[inner.clone()];
    if content.starts_with('[') {
        let mut at = 0;
        while at < content.len() {
            match content.as_bytes()[at] {
                b'[' => {
                    let mut end = at + 1;
                    let mut text = String::new();
                    let mut chars = content[end..].char_indices();
                    let mut closed = None;
                    while let Some((index, c)) = chars.next() {
                        match c {
                            '\'' => {
                                if let Some((_, escaped)) = chars.next() {
                                    text.push(escaped);
                                }
                            }
                            ']' => {
                                closed = Some(end + index);
                                break;
                            }
                            c => text.push(c),
                        }
                    }
                    let close = closed?;
                    if !content[at + 1..close].starts_with('#') {
                        columns.push((inner.start + at + 1..inner.start + close, text));
                    }
                    end = close + 1;
                    at = end;
                }
                _ => at += 1,
            }
        }
    } else if !content.starts_with('#') && !content.is_empty() {
        let mut text = String::new();
        let mut chars = content.chars();
        while let Some(c) = chars.next() {
            if c == '\'' {
                if let Some(escaped) = chars.next() {
                    text.push(escaped);
                }
            } else {
                text.push(c);
            }
        }
        columns.push((inner.clone(), text));
    }
    Some(Parts { table, columns })
}

/// The structured reference to a column's data: `Sales[Qty]`, with the
/// column in brackets of its own when its name needs them
/// (`Sales[[Qty (m), net]]`) and escaped as a reference is.
pub fn column_reference(table: &str, column: &str) -> String {
    if needs_own_brackets(column) {
        format!("{table}[[{}]]", escape(column))
    } else {
        format!("{table}[{}]", escape(column))
    }
}

fn same(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

/// A column name as a structured reference writes it: `[`, `]`, `#`, `@`
/// and `'` take a `'` before them (Q41, proposed).
fn escape(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if matches!(c, '[' | ']' | '#' | '@' | '\'') {
            out.push('\'');
        }
        out.push(c);
    }
    out
}

/// Whether a column name written alone in `Table[...]` needs its own
/// brackets (`Table[[a,b]]`): it holds one of the characters Excel lists as
/// special (Q41, proposed), or starts or ends with a space.
fn needs_own_brackets(name: &str) -> bool {
    name.starts_with(' ')
        || name.ends_with(' ')
        || name.chars().any(|c| {
            matches!(
                c,
                '\t' | '\n'
                    | '\r'
                    | ','
                    | ':'
                    | '.'
                    | '['
                    | ']'
                    | '#'
                    | '\''
                    | '"'
                    | '{'
                    | '}'
                    | '$'
                    | '^'
                    | '&'
                    | '*'
                    | '+'
                    | '='
                    | '-'
                    | '>'
                    | '<'
                    | '/'
                    | '@'
            )
        })
}

pub(super) fn rename(source: &str, from: &str, to: &str) -> Option<String> {
    let parts = parts(source)?;
    same(&source[parts.table.clone()], from).then(|| {
        format!(
            "{}{to}{}",
            &source[..parts.table.start],
            &source[parts.table.end..]
        )
    })
}

pub(super) fn remove(source: &str, name: &str, lost: &mut usize) -> Option<String> {
    let parts = parts(source)?;
    same(&source[parts.table], name).then(|| {
        *lost += 1;
        "#REF!".to_owned()
    })
}

/// A reference to the totals row of the table `name` (`T[#Totals]`,
/// `T[[#Totals],[Qty]]`) after that row was deleted: `#REF!`.
pub(super) fn remove_totals(source: &str, name: &str, lost: &mut usize) -> Option<String> {
    source
        .to_lowercase()
        .contains("[#totals]")
        .then(|| remove(source, name, lost))?
}

pub(super) fn rename_column(source: &str, table: &str, from: &str, to: &str) -> Option<String> {
    let parts = parts(source)?;
    if !same(&source[parts.table.clone()], table) {
        return None;
    }
    let mut out = source.to_owned();
    let mut changed = false;
    for (range, text) in parts.columns.iter().rev() {
        if same(text, from) {
            let single = source.as_bytes().get(range.start.wrapping_sub(1)) == Some(&b'[')
                && range.start.wrapping_sub(1) == parts.table.end
                && source.ends_with(']')
                && range.end + 1 == source.len();
            if single && needs_own_brackets(to) {
                out.replace_range(
                    range.start - 1..range.end + 1,
                    &format!("[[{}]]", escape(to)),
                );
            } else {
                out.replace_range(range.clone(), &escape(to));
            }
            changed = true;
        }
    }
    changed.then_some(out)
}

pub(super) fn delete_column(
    source: &str,
    table: &str,
    column: &str,
    lost: &mut usize,
) -> Option<String> {
    let parts = parts(source)?;
    (same(&source[parts.table.clone()], table)
        && parts.columns.iter().any(|(_, text)| same(text, column)))
    .then(|| {
        *lost += 1;
        "#REF!".to_owned()
    })
}

/// Where a table is, for [`to_range`]: its cells, its columns and the row
/// of the formula when it is known (`[#This Row]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableShape<'a> {
    pub name: &'a str,
    /// The sheet the table is on.
    pub sheet: &'a str,
    /// The 0-based cells of the whole table, header and totals included.
    pub first_row: u32,
    pub last_row: u32,
    pub first_column: u32,
    pub last_column: u32,
    pub header: bool,
    pub totals: bool,
    /// The names of the columns, in order.
    pub columns: &'a [String],
    /// The 0-based row of the formula being rewritten, when it is in the
    /// table's rows: what `[#This Row]` reads. Without it that reference
    /// becomes `#REF!`.
    pub row: Option<u32>,
}

/// The pieces of a structured reference: its table and, in order, the items
/// between brackets (`#Data`, `Qty`) with the separator before each.
struct Items {
    table: Range<usize>,
    items: Vec<(char, String)>,
}

fn items(token: &str) -> Option<Items> {
    let start = match parse_prefix(token) {
        Some(Prefix::Sheets { end, .. }) => end,
        Some(Prefix::External) => return None,
        None => 0,
    };
    let open = start + token[start..].find('[')?;
    if !token.ends_with(']') || open + 1 > token.len() - 1 {
        return None;
    }
    let content = &token[open + 1..token.len() - 1];
    let mut items = Vec::new();
    if content.starts_with('[') {
        let mut chars = content.chars();
        let mut separator = ',';
        while let Some(c) = chars.next() {
            match c {
                '[' => {
                    let mut text = String::new();
                    let mut closed = false;
                    while let Some(c) = chars.next() {
                        match c {
                            '\'' => text.extend(chars.next()),
                            ']' => {
                                closed = true;
                                break;
                            }
                            c => text.push(c),
                        }
                    }
                    if !closed {
                        return None;
                    }
                    items.push((separator, text));
                }
                ',' | ':' => separator = c,
                ' ' => {}
                _ => return None,
            }
        }
    } else if !content.is_empty() {
        let mut text = String::new();
        let mut chars = content.chars();
        while let Some(c) = chars.next() {
            if c == '\'' {
                text.extend(chars.next());
            } else {
                text.push(c);
            }
        }
        items.push((',', text));
    }
    Some(Items {
        table: start..open,
        items,
    })
}

fn cell(column: u32, row: u32, absolute: bool) -> String {
    let mut name = String::new();
    let mut n = column + 1;
    while n > 0 {
        n -= 1;
        name.insert(0, char::from(b'A' + (n % 26) as u8));
        n /= 26;
    }
    if absolute {
        format!("${name}${}", row + 1)
    } else {
        format!("{name}{}", row + 1)
    }
}

/// `token`, a reference to the table `shape`, as the plain range it names
/// (what Convert to Range leaves): absolute for a whole column or area,
/// relative for `[#This Row]`. The sheet is named when `home` is another
/// one. A reference it cannot place becomes `#REF!`.
pub(super) fn to_range(
    source: &str,
    is_name: bool,
    home: &str,
    shape: &TableShape<'_>,
    lost: &mut usize,
) -> Option<String> {
    let (table, items) = if is_name {
        (source, Vec::new())
    } else {
        let parsed = items(source)?;
        (&source[parsed.table.clone()], parsed.items)
    };
    if !same(table, shape.name) {
        return None;
    }
    let first_data = shape.first_row + u32::from(shape.header);
    let last_data = shape.last_row.saturating_sub(u32::from(shape.totals));
    let mut specials: Vec<String> = Vec::new();
    let mut columns: Vec<u32> = Vec::new();
    let mut span = false;
    for (separator, text) in &items {
        if text.starts_with('#') {
            specials.push(text.to_lowercase());
            continue;
        }
        let Some(index) = shape.columns.iter().position(|name| same(name, text)) else {
            *lost += 1;
            return Some("#REF!".to_owned());
        };
        if *separator == ':' {
            span = true;
        }
        columns.push(index as u32);
    }
    let rows = match specials.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] | ["#data"] => Some((first_data, last_data, true)),
        ["#all"] => Some((shape.first_row, shape.last_row, true)),
        ["#headers"] if shape.header => Some((shape.first_row, shape.first_row, true)),
        ["#totals"] if shape.totals => Some((shape.last_row, shape.last_row, true)),
        ["#headers", "#data"] if shape.header => Some((shape.first_row, last_data, true)),
        ["#data", "#totals"] if shape.totals => Some((first_data, shape.last_row, true)),
        ["#this row"] => shape.row.map(|row| (row, row, false)),
        _ => None,
    };
    let (Some((first_row, last_row, absolute)), true) = (rows, columns.len() < 3) else {
        *lost += 1;
        return Some("#REF!".to_owned());
    };
    let (first, last) = match columns[..] {
        [] => (0, shape.last_column - shape.first_column),
        [one] => (one, one),
        [a, b] if span => (a.min(b), a.max(b)),
        _ => {
            *lost += 1;
            return Some("#REF!".to_owned());
        }
    };
    let (first, last) = (shape.first_column + first, shape.first_column + last);
    let from = cell(first, first_row, absolute);
    let to = cell(last, last_row, absolute);
    let area = if from == to {
        from
    } else {
        format!("{from}:{to}")
    };
    Some(if same(home, shape.sheet) {
        area
    } else {
        format!("{}!{area}", super::prefix::quote_sheet_name(shape.sheet))
    })
}

#[cfg(test)]
mod tests {
    use super::super::{Change, Order, rewrite};
    use super::*;

    fn run(formula: &str, home: &str, row: Option<u32>, change: Change<'_>) -> String {
        let _ = row;
        rewrite(formula, home, &Order(&["Data", "Other"]), &change)
            .unwrap()
            .text
    }

    #[test]
    fn a_renamed_column_is_written_the_way_excel_writes_its_name() {
        let rename = |formula: &str, to: &str| {
            run(
                formula,
                "Data",
                None,
                Change::RenameTableColumn {
                    table: "Sales",
                    from: "Qty",
                    to,
                },
            )
        };
        for (formula, to, expected) in [
            ("SUM(Sales[Qty])", "Quantity", "SUM(Sales[Quantity])"),
            ("SUM(Sales[Qty])", "a,b", "SUM(Sales[[a,b]])"),
            ("SUM(Sales[Qty])", "Qty (m)", "SUM(Sales[Qty (m)])"),
            ("SUM(Sales[Qty])", "Qty [m]", "SUM(Sales[[Qty '[m']]])"),
            ("SUM(Sales[Qty])", "@Qty", "SUM(Sales[['@Qty]])"),
            (
                "Sales[[#This Row],[Qty]]*2",
                "Qty#",
                "Sales[[#This Row],[Qty'#]]*2",
            ),
        ] {
            assert_eq!(rename(formula, to), expected, "{formula} -> {to}");
        }
    }

    #[test]
    fn a_table_converted_to_a_range_reads_the_cells_it_named() {
        let columns = ["Name".to_owned(), "Qty".to_owned(), "Price".to_owned()];
        let shape = |row| TableShape {
            name: "Sales",
            sheet: "Data",
            first_row: 0,
            last_row: 4,
            first_column: 0,
            last_column: 2,
            header: true,
            totals: true,
            columns: &columns,
            row,
        };
        for (formula, home, row, expected) in [
            ("SUM(Sales[Qty])", "Data", None, "SUM($B$2:$B$4)"),
            ("SUM(Sales[Qty])", "Other", None, "SUM(Data!$B$2:$B$4)"),
            ("Sales[#Headers]", "Data", None, "$A$1:$C$1"),
            ("Sales[[#Totals],[Qty]]", "Data", None, "$B$5"),
            ("Sales[#All]", "Data", None, "$A$1:$C$5"),
            ("Sales[[Qty]:[Price]]", "Data", None, "$B$2:$C$4"),
            ("Sales[[#This Row],[Qty]]*2", "Data", Some(2), "B3*2"),
            ("Sales[[#This Row],[Qty]]*2", "Data", None, "#REF!*2"),
            ("SUM(Sales)", "Data", None, "SUM($A$2:$C$4)"),
            ("SUM(Sales[Gone])", "Data", None, "SUM(#REF!)"),
        ] {
            assert_eq!(
                run(formula, home, row, Change::TableToRange(&shape(row))),
                expected,
                "{formula}"
            );
        }
    }
}
