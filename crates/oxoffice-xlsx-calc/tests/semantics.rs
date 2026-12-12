//! The tables of formulas and the value each gives (`semantics.tsv`, and one
//! per group of functions), with the oracle question that pins each rule:
//! `Qn` is answered by Excel, `open:Qn` is the value proposed until it is,
//! `-` is the code, ECMA-376 or Microsoft's documentation.

use oxoffice_xlsx_calc::memory::{Memory, at, show};
use oxoffice_xlsx_calc::{Area, CellAddress, FormulaKind, Value};

const TABLES: [&str; 8] = [
    include_str!("semantics.tsv"),
    include_str!("functions_math.tsv"),
    include_str!("functions_aggregates.tsv"),
    include_str!("functions_logic.tsv"),
    include_str!("functions_text.tsv"),
    include_str!("functions_excel_math_logic.tsv"),
    include_str!("functions_excel_aggregates.tsv"),
    include_str!("functions_excel_text.tsv"),
];

/// The rows and columns of an expected array (`{1,2;3,4}`), 1 by 1 else.
fn shape(expected: &str) -> (usize, usize) {
    if !expected.starts_with('{') {
        return (1, 1);
    }
    let rows: Vec<&str> = expected.trim_matches(['{', '}']).split(';').collect();
    (rows.len(), rows[0].split(',').count())
}

mod system {
    use super::*;

    #[test]
    fn every_formula_of_the_table_gives_its_value() {
        let mut failures = Vec::new();
        for line in TABLES
            .iter()
            .flat_map(|table| table.lines())
            .filter(|l| !l.starts_with('#') && !l.is_empty())
        {
            let case: Vec<&str> = line.split('\t').collect();
            let [_question, mode, cells, formula, expected] = case.as_slice() else {
                panic!("a case has five fields: {line}");
            };
            let mut memory = Memory::new(&["Sheet1", "Sheet2", "Sheet3"]);
            if *cells != "-" {
                let (hidden, cells): (Vec<&str>, Vec<&str>) = cells
                    .split(';')
                    .partition(|item| item.starts_with("hidden="));
                for row in hidden {
                    memory
                        .hidden_rows
                        .push((0, row[7..].parse::<u32>().expect("a row") - 1));
                }
                memory.set(&cells.join(";"));
            }
            // An array formula covers the shape the expected value has.
            let (rows, columns) = shape(expected);
            let kind = match *mode {
                "plain" => FormulaKind::Plain,
                "array" => FormulaKind::Array {
                    range: Area {
                        first_row: 0,
                        first_column: 25,
                        last_row: rows as u32 - 1,
                        last_column: 24 + columns as u32,
                    },
                },
                _ => FormulaKind::Dynamic { range: None },
            };
            memory.formula("Z1", formula, kind.clone());
            let (_, outcome) = memory.calculate();
            let got = if *expected == "skipped" {
                if outcome.skipped.iter().any(|s| s.cell == at("Z1")) {
                    "skipped".to_owned()
                } else {
                    show(&memory.get("Z1"))
                }
            } else if !expected.starts_with('{') {
                show(&memory.get("Z1"))
            } else {
                let (rows, columns) = match outcome.spills.iter().find(|s| s.anchor == at("Z1")) {
                    Some(spill) => spill
                        .new
                        .map_or((1, 1), |n| (n.rows() as usize, n.columns() as usize)),
                    None => (rows, columns),
                };
                let table: Vec<String> = (0..rows)
                    .map(|row| {
                        (0..columns)
                            .map(|column| {
                                show(
                                    &memory
                                        .cells
                                        .get(&CellAddress::new(0, row as u32, 25 + column as u32))
                                        .cloned()
                                        .unwrap_or(Value::Empty),
                                )
                            })
                            .collect::<Vec<_>>()
                            .join(",")
                    })
                    .collect();
                format!("{{{}}}", table.join(";"))
            };
            if &got != expected {
                failures.push(format!("{formula}  [{cells}]: {got}, expected {expected}"));
            }
        }
        assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    }
}
