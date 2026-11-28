//! One table of formulas and the value each gives (`semantics.tsv`), with
//! the oracle question that pins each rule.

use oxoffice_xlsx_calc::memory::{Memory, at, show};
use oxoffice_xlsx_calc::{Area, CellAddress, FormulaKind, Value};

#[test]
fn every_formula_of_the_table_gives_its_value() {
    let mut failures = Vec::new();
    for line in include_str!("semantics.tsv")
        .lines()
        .filter(|l| !l.starts_with('#'))
    {
        let case: Vec<&str> = line.split('\t').collect();
        let [_question, mode, cells, formula, expected] = case.as_slice() else {
            panic!("a case has five fields: {line}");
        };
        let mut memory = Memory::new(&["Sheet1", "Sheet2", "Sheet3"]);
        if *cells != "-" {
            memory.set(cells);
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

/// The rows and columns of an expected array (`{1,2;3,4}`), 1 by 1 else.
fn shape(expected: &str) -> (usize, usize) {
    if !expected.starts_with('{') {
        return (1, 1);
    }
    let rows: Vec<&str> = expected.trim_matches(['{', '}']).split(';').collect();
    (rows.len(), rows[0].split(',').count())
}
