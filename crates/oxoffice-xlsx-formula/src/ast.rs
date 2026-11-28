//! The public parse tree of a formula: what an evaluator reads.
//!
//! [`Formula::parse`] reads the stored form and lowers the parser's tree to
//! [`Expr`]: references resolved to their sheet scope and area, future
//! function names without their prefix, `_xlfn.SINGLE(x)` as [`Expr::At`] and
//! `_xlfn.ANCHORARRAY(x)` as [`Expr::Spill`]. Parentheses are dropped: they
//! only group.

use crate::SyntaxError;
use crate::lexer::TokenKind;
use crate::parser::{Node, Parsed, parse};
use crate::reference::{MAX_COLUMNS, MAX_ROWS, Part, Target, target, target_start};

/// An error value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorValue {
    Null,
    DivZero,
    Value,
    Ref,
    Name,
    Num,
    Na,
    GettingData,
    Spill,
    Calc,
    Field,
    Blocked,
    Unknown,
    Connect,
    Busy,
    Python,
}

const CODES: [(&str, ErrorValue); 16] = [
    ("#NULL!", ErrorValue::Null),
    ("#DIV/0!", ErrorValue::DivZero),
    ("#VALUE!", ErrorValue::Value),
    ("#REF!", ErrorValue::Ref),
    ("#NAME?", ErrorValue::Name),
    ("#NUM!", ErrorValue::Num),
    ("#N/A", ErrorValue::Na),
    ("#GETTING_DATA", ErrorValue::GettingData),
    ("#SPILL!", ErrorValue::Spill),
    ("#CALC!", ErrorValue::Calc),
    ("#FIELD!", ErrorValue::Field),
    ("#BLOCKED!", ErrorValue::Blocked),
    ("#UNKNOWN!", ErrorValue::Unknown),
    ("#CONNECT!", ErrorValue::Connect),
    ("#BUSY!", ErrorValue::Busy),
    ("#PYTHON!", ErrorValue::Python),
];

impl ErrorValue {
    /// The error a code names (`#N/A`), in any case.
    pub fn from_code(code: &str) -> Option<ErrorValue> {
        CODES
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(code))
            .map(|(_, error)| *error)
    }

    /// The code, as a cell shows it.
    pub fn code(self) -> &'static str {
        CODES
            .iter()
            .find(|(_, error)| *error == self)
            .map_or("#VALUE!", |(code, _)| code)
    }
}

/// A row or a column of a reference: its 0-based index and whether it is
/// absolute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bound {
    pub index: u32,
    pub absolute: bool,
}

impl Bound {
    fn of(part: &Part) -> Bound {
        Bound {
            index: part.index,
            absolute: part.absolute,
        }
    }

    fn moved(self, by: i64, limit: u32) -> Option<u32> {
        if self.absolute || by == 0 {
            return Some(self.index);
        }
        let index = i64::from(self.index).checked_add(by)?;
        (0..i64::from(limit))
            .contains(&index)
            .then_some(index as u32)
    }
}

/// Whether an area is whole columns, whole rows or neither.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whole {
    No,
    Columns,
    Rows,
}

/// The cells a reference names, as written: relative parts move with the
/// cell the formula is read at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AreaRef {
    pub rows: (Bound, Bound),
    pub columns: (Bound, Bound),
    pub whole: Whole,
}

/// A rectangle of cells, 0-based, first and last inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rect {
    pub first_row: u32,
    pub first_column: u32,
    pub last_row: u32,
    pub last_column: u32,
}

impl Rect {
    pub fn cell(row: u32, column: u32) -> Rect {
        Rect {
            first_row: row,
            first_column: column,
            last_row: row,
            last_column: column,
        }
    }

    pub fn contains(&self, row: u32, column: u32) -> bool {
        (self.first_row..=self.last_row).contains(&row)
            && (self.first_column..=self.last_column).contains(&column)
    }

    pub fn rows(&self) -> u32 {
        self.last_row - self.first_row + 1
    }

    pub fn columns(&self) -> u32 {
        self.last_column - self.first_column + 1
    }

    pub fn is_cell(&self) -> bool {
        self.first_row == self.last_row && self.first_column == self.last_column
    }

    pub fn intersects(&self, other: &Rect) -> bool {
        self.first_row <= other.last_row
            && other.first_row <= self.last_row
            && self.first_column <= other.last_column
            && other.first_column <= self.last_column
    }

    /// The smallest rectangle holding both.
    pub fn bounding(&self, other: &Rect) -> Rect {
        Rect {
            first_row: self.first_row.min(other.first_row),
            first_column: self.first_column.min(other.first_column),
            last_row: self.last_row.max(other.last_row),
            last_column: self.last_column.max(other.last_column),
        }
    }

    /// What both hold, if anything.
    pub fn intersection(&self, other: &Rect) -> Option<Rect> {
        self.intersects(other).then(|| Rect {
            first_row: self.first_row.max(other.first_row),
            first_column: self.first_column.max(other.first_column),
            last_row: self.last_row.min(other.last_row),
            last_column: self.last_column.min(other.last_column),
        })
    }
}

impl AreaRef {
    /// The rectangle this area names in a cell `rows` below and `columns`
    /// right of the one it was written for; `None` when a part leaves the
    /// grid.
    pub fn resolve(&self, rows: i64, columns: i64) -> Option<Rect> {
        let r1 = self.rows.0.moved(rows, MAX_ROWS)?;
        let r2 = self.rows.1.moved(rows, MAX_ROWS)?;
        let c1 = self.columns.0.moved(columns, MAX_COLUMNS)?;
        let c2 = self.columns.1.moved(columns, MAX_COLUMNS)?;
        Some(Rect {
            first_row: r1.min(r2),
            last_row: r1.max(r2),
            first_column: c1.min(c2),
            last_column: c1.max(c2),
        })
    }

    /// Whether any part moves with the cell.
    pub fn is_relative(&self) -> bool {
        !(self.rows.0.absolute
            && self.rows.1.absolute
            && self.columns.0.absolute
            && self.columns.1.absolute)
    }

    fn of(target: &Target) -> Option<AreaRef> {
        let whole_rows = (
            Bound {
                index: 0,
                absolute: true,
            },
            Bound {
                index: MAX_ROWS - 1,
                absolute: true,
            },
        );
        let whole_columns = (
            Bound {
                index: 0,
                absolute: true,
            },
            Bound {
                index: MAX_COLUMNS - 1,
                absolute: true,
            },
        );
        Some(match target {
            Target::Cell { column, row } => AreaRef {
                rows: (Bound::of(row), Bound::of(row)),
                columns: (Bound::of(column), Bound::of(column)),
                whole: Whole::No,
            },
            Target::Area { first, last } => AreaRef {
                rows: (Bound::of(&first.1), Bound::of(&last.1)),
                columns: (Bound::of(&first.0), Bound::of(&last.0)),
                whole: Whole::No,
            },
            Target::Columns(a, b) => AreaRef {
                rows: whole_rows,
                columns: (Bound::of(a), Bound::of(b)),
                whole: Whole::Columns,
            },
            Target::Rows(a, b) => AreaRef {
                rows: (Bound::of(a), Bound::of(b)),
                columns: whole_columns,
                whole: Whole::Rows,
            },
            Target::Deleted => return None,
        })
    }
}

/// The sheet a reference or a name is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The sheet of the formula.
    Home,
    Sheet(String),
    /// `Jan:Dec!B2`: the sheets between the two, in tab order.
    Span(String, String),
    /// The sheet was deleted (`#REF!A1`).
    Deleted,
    /// `[1]Sheet1!A1`: a sheet of another workbook.
    External(u32, String),
}

/// A reference to cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reference {
    pub scope: Scope,
    pub area: AreaRef,
}

/// A defined name, as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameRef {
    pub scope: Scope,
    pub name: String,
}

/// What a structured reference takes of its table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableItem {
    All,
    Data,
    Headers,
    Totals,
    ThisRow,
}

/// `Table1[[#This Row],[Qty]:[Price]]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableRef {
    /// `None` inside the table itself (`[Qty]`).
    pub table: Option<String>,
    /// The items named; none means the data.
    pub items: Vec<TableItem>,
    /// The first and last column named.
    pub columns: Option<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrefixOp {
    Minus,
    Plus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Concat,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

/// A formula's expression.
#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Number(f64),
    Text(String),
    Bool(bool),
    Error(ErrorValue),
    /// An array constant: rows of constants.
    Array(Vec<Vec<Expr>>),
    Ref(Reference),
    Name(NameRef),
    TableRef(TableRef),
    Prefix {
        op: PrefixOp,
        x: Box<Expr>,
    },
    Percent(Box<Expr>),
    Binary {
        op: BinaryOp,
        l: Box<Expr>,
        r: Box<Expr>,
    },
    /// `x:y` of two references.
    RangeOp(Box<Expr>, Box<Expr>),
    /// `x,y` outside a call.
    Union(Vec<Expr>),
    /// `x y`.
    Intersect(Box<Expr>, Box<Expr>),
    /// `x#`
    Spill(Box<Expr>),
    /// `@x`
    At(Box<Expr>),
    /// `NAME(args)`: the name in capitals without `_xlfn.`; an empty
    /// argument is `None`.
    Call {
        name: String,
        args: Vec<Option<Expr>>,
    },
    /// A called LAMBDA: `LAMBDA(x,x+1)(2)`.
    Invoke {
        callee: Box<Expr>,
        args: Vec<Option<Expr>>,
    },
}

/// A formula read from its stored text.
#[derive(Clone, Debug, PartialEq)]
pub struct Formula {
    pub root: Expr,
}

impl Formula {
    /// Reads `stored`, a formula as a file holds it (no `=`).
    pub fn parse(stored: &str) -> Result<Formula, SyntaxError> {
        let parsed = parse(stored, false)?;
        let root = lower(&parsed, &parsed.root);
        Ok(Formula { root })
    }
}

fn lower(parsed: &Parsed<'_>, node: &Node) -> Expr {
    match node {
        Node::Leaf(index) => leaf(parsed, *index),
        Node::Paren { inner, .. } => lower(parsed, inner),
        Node::Prefix { op, operand } => {
            let x = Box::new(lower(parsed, operand));
            match parsed.token(*op) {
                "-" => Expr::Prefix {
                    op: PrefixOp::Minus,
                    x,
                },
                "+" => Expr::Prefix {
                    op: PrefixOp::Plus,
                    x,
                },
                _ => Expr::At(x),
            }
        }
        Node::Postfix { operand, op } => {
            let x = Box::new(lower(parsed, operand));
            if parsed.token(*op) == "%" {
                Expr::Percent(x)
            } else {
                Expr::Spill(x)
            }
        }
        Node::Operation { first, rest } => operation(parsed, first, rest),
        Node::Array { open, close } => array(parsed, *open, *close),
        Node::Call { name, args, .. } => call(parsed, *name, args),
        Node::Invoke { callee, args, .. } => Expr::Invoke {
            callee: Box::new(lower(parsed, callee)),
            args: lower_args(parsed, args),
        },
    }
}

fn lower_args(parsed: &Parsed<'_>, args: &[Option<Node>]) -> Vec<Option<Expr>> {
    args.iter()
        .map(|arg| arg.as_ref().map(|node| lower(parsed, node)))
        .collect()
}

fn operation(parsed: &Parsed<'_>, first: &Node, rest: &[(usize, Node)]) -> Expr {
    let mut left = lower(parsed, first);
    let Some((op, _)) = rest.first() else {
        return left;
    };
    // A chain joins operators of one strength: a union is one list.
    if parsed.kind(*op) == TokenKind::Comma {
        let mut items = vec![left];
        items.extend(rest.iter().map(|(_, node)| lower(parsed, node)));
        return Expr::Union(items);
    }
    for (op, node) in rest {
        let right = Box::new(lower(parsed, node));
        let l = Box::new(left);
        left = if parsed.kind(*op) == TokenKind::Whitespace {
            Expr::Intersect(l, right)
        } else {
            let binary = match parsed.token(*op) {
                ":" => {
                    left = Expr::RangeOp(l, right);
                    continue;
                }
                "+" => BinaryOp::Add,
                "-" => BinaryOp::Sub,
                "*" => BinaryOp::Mul,
                "/" => BinaryOp::Div,
                "^" => BinaryOp::Pow,
                "&" => BinaryOp::Concat,
                "=" => BinaryOp::Eq,
                "<>" => BinaryOp::Ne,
                "<" => BinaryOp::Lt,
                "<=" => BinaryOp::Le,
                ">" => BinaryOp::Gt,
                _ => BinaryOp::Ge,
            };
            Expr::Binary {
                op: binary,
                l,
                r: right,
            }
        };
    }
    left
}

fn call(parsed: &Parsed<'_>, name: usize, args: &[Option<Node>]) -> Expr {
    let written = parsed.token(name);
    let bare = ["_xlfn._xlws.", "_xlfn."]
        .iter()
        .find_map(|prefix| written.strip_prefix(prefix))
        .unwrap_or(written);
    let upper = bare.to_ascii_uppercase();
    let mut args = lower_args(parsed, args);
    match (upper.as_str(), args.len()) {
        ("SINGLE", 1) if args[0].is_some() => Expr::At(Box::new(args.remove(0).expect("one"))),
        ("ANCHORARRAY", 1) if args[0].is_some() => {
            Expr::Spill(Box::new(args.remove(0).expect("one")))
        }
        _ => Expr::Call { name: upper, args },
    }
}

/// A number written in a formula: Excel keeps its first 15 significant
/// digits and zeros the rest (`1.000000000000001` is 1, `123456789012345678`
/// is 123456789012345000), as it reads the formula (oracle Q3, Q4).
fn literal(text: &str) -> f64 {
    let (mantissa, exponent) = match text.find(['e', 'E']) {
        Some(at) => text.split_at(at),
        None => (text, ""),
    };
    let mut significant = 0;
    let cut: String = mantissa
        .chars()
        .map(|c| {
            if c.is_ascii_digit() && (c != '0' || significant > 0) {
                significant += 1;
                if significant > 15 {
                    return '0';
                }
            }
            c
        })
        .collect();
    format!("{cut}{exponent}").parse().unwrap_or(f64::NAN)
}

fn leaf(parsed: &Parsed<'_>, index: usize) -> Expr {
    let text = parsed.token(index);
    match parsed.kind(index) {
        TokenKind::Number => Expr::Number(literal(text)),
        TokenKind::Text => Expr::Text(text[1..text.len() - 1].replace("\"\"", "\"")),
        TokenKind::Boolean => Expr::Bool(text.eq_ignore_ascii_case("TRUE")),
        TokenKind::Error => Expr::Error(ErrorValue::from_code(text).unwrap_or(ErrorValue::Value)),
        TokenKind::Reference => reference(text),
        TokenKind::Name => name(text),
        TokenKind::StructuredReference => structured(text),
        _ => Expr::Error(ErrorValue::Value),
    }
}

/// A sheet name without its quotes.
fn unquote(name: &str) -> String {
    match name.strip_prefix('\'').and_then(|n| n.strip_suffix('\'')) {
        Some(inner) => inner.replace("''", "'"),
        None => name.to_owned(),
    }
}

/// The scope a prefix (`Sheet1!`, `'Q1 data'!`, `Jan:Dec!`, `[1]Sheet1!`,
/// `#REF!`) names.
fn scope(prefix: &str) -> Scope {
    let Some(name) = prefix.strip_suffix('!') else {
        return Scope::Home;
    };
    if name.is_empty() {
        return Scope::Home;
    }
    if name.eq_ignore_ascii_case("#REF") {
        return Scope::Deleted;
    }
    if let Some(rest) = name.strip_prefix('[')
        && let Some((number, sheet)) = rest.split_once(']')
        && let Ok(number) = number.parse()
    {
        return Scope::External(number, unquote(sheet));
    }
    let name = unquote(name);
    match name.split_once(':') {
        Some((first, last)) => Scope::Span(first.to_owned(), last.to_owned()),
        None => Scope::Sheet(name),
    }
}

fn reference(text: &str) -> Expr {
    let start = target_start(text);
    let Some(parsed) = target(text) else {
        return Expr::Error(ErrorValue::Ref);
    };
    let scope = scope(&text[..start]);
    match AreaRef::of(&parsed) {
        Some(area) if scope != Scope::Deleted => Expr::Ref(Reference { scope, area }),
        _ => Expr::Error(ErrorValue::Ref),
    }
}

fn name(text: &str) -> Expr {
    let start = target_start(text);
    let name = &text[start..];
    let name = name.strip_prefix("_xlpm.").unwrap_or(name);
    Expr::Name(NameRef {
        scope: scope(&text[..start]),
        name: name.to_owned(),
    })
}

/// A column name with its `'` escapes removed.
fn unescape(name: &str) -> String {
    let mut out = String::new();
    let mut chars = name.chars();
    while let Some(c) = chars.next() {
        if c == '\'' {
            if let Some(next) = chars.next() {
                out.push(next);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The bracketed groups of a structured reference's body, with what
/// follows each (`,`, `:` or nothing).
fn groups(body: &str) -> Vec<(String, Option<char>)> {
    let mut groups = Vec::new();
    let mut chars = body.chars().peekable();
    let outer = body.starts_with("[[");
    if outer {
        chars.next();
    }
    while let Some(c) = chars.next() {
        if c != '[' {
            continue;
        }
        let mut text = String::new();
        while let Some(c) = chars.next() {
            if c == '\'' {
                text.push(c);
                if let Some(next) = chars.next() {
                    text.push(next);
                }
            } else if c == ']' {
                break;
            } else {
                text.push(c);
            }
        }
        let separator = match chars.peek() {
            Some(',') | Some(':') => chars.next(),
            _ => None,
        };
        groups.push((text, separator));
    }
    groups
}

fn structured(text: &str) -> Expr {
    let at = text.find('[').unwrap_or(text.len());
    let table = (at > 0).then(|| text[..at].to_owned());
    let mut items = Vec::new();
    let mut named: Vec<String> = Vec::new();
    for (group, _) in groups(&text[at..]) {
        let lower = group.to_ascii_lowercase();
        let item = match lower.as_str() {
            "#all" => Some(TableItem::All),
            "#data" => Some(TableItem::Data),
            "#headers" => Some(TableItem::Headers),
            "#totals" => Some(TableItem::Totals),
            "#this row" => Some(TableItem::ThisRow),
            _ => None,
        };
        match item {
            Some(item) => items.push(item),
            None => {
                let column = group.strip_prefix('@').unwrap_or(&group);
                if group.starts_with('@') {
                    items.push(TableItem::ThisRow);
                }
                named.push(unescape(column));
            }
        }
    }
    let columns = match named.as_slice() {
        [] => None,
        [one] => Some((one.clone(), one.clone())),
        [first, .., last] => Some((first.clone(), last.clone())),
    };
    Expr::TableRef(TableRef {
        table,
        items,
        columns,
    })
}

fn array(parsed: &Parsed<'_>, open: usize, close: usize) -> Expr {
    let mut rows: Vec<Vec<Expr>> = vec![Vec::new()];
    let mut negative = false;
    for index in open + 1..close {
        match parsed.kind(index) {
            TokenKind::Whitespace | TokenKind::Comma => {}
            TokenKind::Semicolon => rows.push(Vec::new()),
            TokenKind::Operator => negative = parsed.token(index) == "-",
            _ => {
                let mut value = leaf(parsed, index);
                if negative && let Expr::Number(number) = &mut value {
                    *number = -*number;
                }
                negative = false;
                rows.last_mut().expect("a row").push(value);
            }
        }
    }
    Expr::Array(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(text: &str) -> Expr {
        Formula::parse(text).expect("a formula").root
    }

    #[test]
    fn the_tree_resolves_references_names_and_future_functions() {
        let Expr::Call { name, args } = parsed("_xlfn._xlws.SORT('My Sheet'!$A$1:B2,1)") else {
            panic!("a call");
        };
        assert_eq!(name, "SORT");
        let Some(Expr::Ref(reference)) = &args[0] else {
            panic!("a reference");
        };
        assert_eq!(reference.scope, Scope::Sheet("My Sheet".to_owned()));
        assert_eq!(
            reference.area.resolve(0, 0),
            Some(Rect {
                first_row: 0,
                first_column: 0,
                last_row: 1,
                last_column: 1
            })
        );
        // B2 moves with the cell, $A$1 does not.
        assert_eq!(
            reference
                .area
                .resolve(1, 1)
                .map(|r| (r.first_row, r.last_row)),
            Some((0, 2))
        );
        assert!(matches!(parsed("_xlfn.SINGLE(A1)"), Expr::At(_)));
        assert!(matches!(parsed("_xlfn.ANCHORARRAY(A1)"), Expr::Spill(_)));
        assert!(matches!(
            parsed("Jan:Dec!B2"),
            Expr::Ref(Reference {
                scope: Scope::Span(..),
                ..
            })
        ));
        assert!(matches!(
            parsed("[1]Sheet1!A1"),
            Expr::Ref(Reference {
                scope: Scope::External(1, _),
                ..
            })
        ));
        assert_eq!(parsed("Sheet1!#REF!"), Expr::Error(ErrorValue::Ref));
        assert_eq!(
            parsed("{1,-2;\"a\",TRUE}"),
            Expr::Array(vec![
                vec![Expr::Number(1.0), Expr::Number(-2.0)],
                vec![Expr::Text("a".to_owned()), Expr::Bool(true)],
            ])
        );
    }

    #[test]
    fn a_structured_reference_names_its_table_items_and_columns() {
        let Expr::TableRef(table) = parsed("Expenses[[#This Row],[Qty]:[Price]]") else {
            panic!("a table reference");
        };
        assert_eq!(table.table.as_deref(), Some("Expenses"));
        assert_eq!(table.items, vec![TableItem::ThisRow]);
        assert_eq!(table.columns, Some(("Qty".to_owned(), "Price".to_owned())));
        let Expr::TableRef(whole) = parsed("T[#Headers]") else {
            panic!("a table reference");
        };
        assert_eq!(
            (whole.items, whole.columns),
            (vec![TableItem::Headers], None)
        );
    }

    #[test]
    fn a_number_keeps_its_first_15_significant_digits() {
        for (text, expected) in [
            ("123456789012345678", 123456789012345000.0),
            ("1.000000000000001", 1.0),
            ("1.00000000000001", 1.00000000000001),
            ("0.000000000000000123456789012345678", 1.23456789012345e-16),
            ("1E+21", 1e21),
        ] {
            assert_eq!(parsed(text), Expr::Number(expected), "{text}");
        }
    }

    #[test]
    fn a_chain_of_operators_is_applied_from_the_left() {
        let Expr::Binary { op, l, .. } = parsed("1-2-3") else {
            panic!("a subtraction");
        };
        assert_eq!(op, BinaryOp::Sub);
        assert!(matches!(
            *l,
            Expr::Binary {
                op: BinaryOp::Sub,
                ..
            }
        ));
        assert!(matches!(parsed("A1:B2 B1:C3"), Expr::Intersect(..)));
        assert!(matches!(parsed("(A1,B2)"), Expr::Union(items) if items.len() == 2));
    }
}
