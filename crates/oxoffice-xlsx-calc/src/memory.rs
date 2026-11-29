//! A workbook in memory: what the evaluator is tested over (feature `testing`).

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::{
    Area, Calc, CalcOptions, CellAddress, DateSystem, DefinedName, ErrorValue, FormulaKind,
    FormulaSource, NameScope, Outcome, Source, TableInfo, Value, number_to_text,
};

#[derive(Default)]
pub struct Memory {
    pub sheets: Vec<String>,
    pub cells: BTreeMap<CellAddress, Value>,
    pub formulas: BTreeMap<CellAddress, FormulaSource>,
    pub names: Vec<(String, String)>,
    pub tables: Vec<(String, TableInfo)>,
    pub merges: Vec<(usize, Area)>,
    /// The rows (sheet, 0-based row) hidden by hand, and those a filter hides.
    pub hidden_rows: Vec<(usize, u32)>,
    pub filtered_rows: Vec<(usize, u32)>,
    /// The protected sheets.
    pub protected_sheets: Vec<usize>,
}

pub fn at(reference: &str) -> CellAddress {
    let (sheet, cell) = match reference.split_once('!') {
        Some((sheet, cell)) => (sheet.parse::<usize>().expect("a sheet number"), cell),
        None => (0, reference),
    };
    let letters: String = cell.chars().take_while(char::is_ascii_alphabetic).collect();
    let row: u32 = cell[letters.len()..].parse().expect("a row");
    let column = letters.bytes().fold(0, |n, b| {
        n * 26 + u32::from(b.to_ascii_uppercase() - b'A') + 1
    });
    CellAddress::new(sheet, row - 1, column - 1)
}

pub fn area(reference: &str) -> Area {
    let (a, b) = reference.split_once(':').unwrap_or((reference, reference));
    let (a, b) = (at(a), at(b));
    Area {
        first_row: a.row,
        first_column: a.column,
        last_row: b.row,
        last_column: b.column,
    }
}

impl Memory {
    pub fn new(sheets: &[&str]) -> Memory {
        Memory {
            sheets: sheets.iter().map(|s| (*s).to_owned()).collect(),
            ..Memory::default()
        }
    }

    /// `A1=5`, `A2="x"`, `A3=TRUE`, `A4=#N/A`, `A5=f:A1+1` (a formula, no
    /// cached value), `1!B2=7` (the second sheet), several joined by `;`.
    pub fn set(&mut self, setup: &str) {
        for item in setup.split(';').filter(|item| !item.is_empty()) {
            let (cell, content) = item.split_once('=').expect("a cell and its content");
            let cell = at(cell.trim());
            match content.strip_prefix("f:") {
                Some(text) => {
                    self.formulas.insert(cell, plain(text));
                    self.cells.insert(cell, Value::Empty);
                }
                None => {
                    self.cells.insert(cell, parse_value(content));
                }
            }
        }
    }

    pub fn formula(&mut self, cell: &str, text: &str, kind: FormulaKind) {
        let cell = at(cell);
        self.formulas.insert(
            cell,
            FormulaSource {
                text: text.into(),
                kind,
            },
        );
        self.cells.entry(cell).or_insert(Value::Empty);
    }

    pub fn get(&self, cell: &str) -> Value {
        self.cells.get(&at(cell)).cloned().unwrap_or(Value::Empty)
    }

    /// Makes the outcome the stored state, as the facade does.
    pub fn apply(&mut self, outcome: &Outcome) {
        for (cell, value) in &outcome.values {
            if matches!(value, Value::Empty) {
                self.cells.remove(cell);
            } else {
                self.cells.insert(*cell, value.clone());
            }
        }
    }

    /// Builds the graph and calculates every formula.
    pub fn calculate(&mut self) -> (Calc, Outcome) {
        let mut calc = Calc::build(self);
        let outcome = calc.recalculate(self, &everything());
        self.apply(&outcome);
        (calc, outcome)
    }
}

pub fn plain(text: &str) -> FormulaSource {
    FormulaSource {
        text: text.into(),
        kind: FormulaKind::Plain,
    }
}

pub fn parse_value(content: &str) -> Value {
    if let Some(text) = content.strip_prefix('"').and_then(|c| c.strip_suffix('"')) {
        return Value::Text(text.to_owned());
    }
    match content {
        "TRUE" => Value::Bool(true),
        "FALSE" => Value::Bool(false),
        "" => Value::Empty,
        code if code.starts_with('#') => {
            Value::Error(ErrorValue::from_code(code).expect("an error code"))
        }
        number => Value::Number(number.parse().expect("a number")),
    }
}

/// A value as the tables write it.
pub fn show(value: &Value) -> String {
    match value {
        Value::Empty => "empty".to_owned(),
        Value::Number(number) => number_to_text(*number),
        Value::Text(text) => format!("\"{text}\""),
        Value::Bool(true) => "TRUE".to_owned(),
        Value::Bool(false) => "FALSE".to_owned(),
        Value::Error(error) => error.code().to_owned(),
        Value::Array(array) => {
            let rows: Vec<String> = (0..array.rows)
                .map(|row| {
                    (0..array.columns)
                        .map(|column| show(array.get(row, column)))
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .collect();
            format!("{{{}}}", rows.join(";"))
        }
    }
}

impl Source for Memory {
    fn sheet_names(&self) -> &[String] {
        &self.sheets
    }

    fn cells(&self, sheet: usize, area: Area, f: &mut dyn FnMut(CellAddress, &Value)) {
        let lo = CellAddress::new(sheet, area.first_row, 0);
        let hi = CellAddress::new(sheet, area.last_row, u32::MAX);
        for (cell, value) in self.cells.range(lo..=hi) {
            if (area.first_column..=area.last_column).contains(&cell.column) {
                f(*cell, value);
            }
        }
    }

    fn formulas(&self, f: &mut dyn FnMut(CellAddress, FormulaSource)) {
        for (cell, formula) in &self.formulas {
            f(*cell, formula.clone());
        }
    }

    fn formula(&self, at: CellAddress) -> Option<FormulaSource> {
        self.formulas.get(&at).cloned()
    }

    fn name(&self, _: NameScope<'_>, name: &str) -> Option<DefinedName> {
        self.names
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name))
            .map(|(_, formula)| DefinedName {
                formula: formula.clone(),
            })
    }

    fn table(&self, name: &str) -> Option<TableInfo> {
        self.tables
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name))
            .map(|(_, info)| info.clone())
    }

    fn date_system(&self) -> DateSystem {
        DateSystem::Date1900
    }

    fn row_hidden(&self, sheet: usize, row: u32) -> Option<crate::Hiding> {
        Some(if self.filtered_rows.contains(&(sheet, row)) {
            crate::Hiding::Filter
        } else if self.hidden_rows.contains(&(sheet, row)) {
            crate::Hiding::Manual
        } else {
            crate::Hiding::Shown
        })
    }

    fn merged(&self, sheet: usize, area: Area) -> bool {
        self.merges
            .iter()
            .any(|(s, m)| *s == sheet && m.intersects(&area))
    }

    fn protected(&self, sheet: usize) -> bool {
        self.protected_sheets.contains(&sheet)
    }
}

pub fn shared(text: &str) -> Arc<str> {
    text.into()
}

/// A clock and a seed that never change.
pub fn fixed() -> CalcOptions {
    CalcOptions {
        everything: false,
        now: Some(crate::DateTime {
            year: 2026,
            month: 11,
            day: 28,
            hour: 10,
            minute: 0,
            second: 0,
            millisecond: 0,
        }),
        seed: Some(7),
        utc_offset_minutes: 0,
    }
}

pub fn everything() -> CalcOptions {
    CalcOptions {
        everything: true,
        ..fixed()
    }
}
