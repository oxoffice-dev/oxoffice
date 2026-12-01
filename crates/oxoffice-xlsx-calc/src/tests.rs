//! The graph: what an edit dirties, what is pruned, cycles, skips, shared
//! groups, spills, and the pieces only a registry with more functions shows.

use std::sync::Arc;

use crate::eval::{Operand, Res};
use crate::memory::{Memory, at, everything, fixed, show};
use crate::registry::{ArgKind, Body, FunctionDef};
use crate::{Calc, CalcOptions, FormulaKind, Registry, SkipReason, Value};

fn values(outcome: &crate::Outcome) -> Vec<String> {
    outcome
        .values
        .iter()
        .map(|(cell, value)| format!("{}:{}", name(*cell), show(value)))
        .collect()
}

fn name(cell: crate::CellAddress) -> String {
    let mut letters = String::new();
    let mut column = cell.column + 1;
    while column > 0 {
        letters.insert(0, (b'A' + ((column - 1) % 26) as u8) as char);
        column = (column - 1) / 26;
    }
    format!("{letters}{}", cell.row + 1)
}

/// Writes `cell` (a number) as an edit does, then calculates what it dirtied.
fn edit(memory: &mut Memory, calc: &mut Calc, cell: &str, value: Value) -> crate::Outcome {
    memory.cells.insert(at(cell), value);
    calc.mark_dirty(&[at(cell)]);
    let outcome = calc.recalculate_dirty(memory, &fixed());
    memory.apply(&outcome);
    outcome
}

#[test]
fn an_edit_calculates_what_reads_it_and_nothing_else() {
    // (cells, edit, values that change)
    let cases: [(&str, (&str, f64), &[&str]); 4] = [
        (
            "A1=1;B1=f:A1+1;C1=f:B1+1;D1=f:A2+1;A2=5",
            ("A1", 10.0),
            &["B1:11", "C1:12"],
        ),
        (
            "A1=1;B1=f:SUM(A1:A3);C1=f:SUM(B:B)",
            ("A2", 4.0),
            &["B1:5", "C1:5"],
        ),
        ("A1=1;B1=f:SUM(A:A)", ("A1", 1.0), &[]),
        ("A1=1;B1=f:ABS(A1)", ("Z9", 3.0), &[]),
    ];
    for (cells, (cell, value), expected) in cases {
        let mut memory = Memory::new(&["Sheet1"]);
        memory.set(cells);
        let (mut calc, _) = memory.calculate();
        let outcome = edit(&mut memory, &mut calc, cell, Value::Number(value));
        assert_eq!(values(&outcome), expected, "{cells}, {cell}");
    }
}

#[test]
fn a_called_lambda_is_calculated_again_when_what_its_body_reads_changes() {
    // (cells, values that change when A1 becomes 10)
    let cases: [(&str, &[&str]); 2] = [
        ("A1=1;B1=f:A1+1;C1=f:LAMBDA(x,x+B1)(0)", &["B1:11", "C1:11"]),
        ("A1=1;B1=f:LAMBDA(x,x+A1)(0)", &["B1:10"]),
    ];
    for (cells, expected) in cases {
        let mut memory = Memory::new(&["Sheet1"]);
        memory.set(cells);
        let (mut calc, _) = memory.calculate();
        let outcome = edit(&mut memory, &mut calc, "A1", Value::Number(10.0));
        assert_eq!(values(&outcome), expected, "{cells}");
    }
    // A body that reads its own cell is a cycle; one that does not, is not.
    let mut memory = Memory::new(&["Sheet1"]);
    memory.set("A1=f:LAMBDA(x,x+A1)(1);B1=f:LAMBDA(x,x+1)(1)");
    let (_, outcome) = memory.calculate();
    let skipped: Vec<String> = outcome.skipped.iter().map(|s| name(s.cell)).collect();
    assert_eq!(skipped, ["A1"]);
    assert_eq!(show(&memory.get("B1")), "2");
}

#[test]
fn a_formula_whose_precedents_did_not_change_is_not_calculated() {
    // C1 holds a value its formula does not give: only a calculation would
    // replace it.
    let mut memory = Memory::new(&["Sheet1"]);
    memory.set("A1=5;B1=f:IF(A1>0,1,0);C1=f:B1+1;D1=f:C1+1");
    let (mut calc, _) = memory.calculate();
    memory.cells.insert(at("C1"), Value::Number(999.0));
    memory.cells.insert(at("D1"), Value::Number(998.0));
    let outcome = edit(&mut memory, &mut calc, "A1", Value::Number(6.0));
    assert_eq!(values(&outcome), Vec::<String>::new());
    assert_eq!(show(&memory.get("C1")), "999");
    let outcome = edit(&mut memory, &mut calc, "A1", Value::Number(-1.0));
    assert_eq!(values(&outcome), ["B1:0", "C1:1", "D1:2"]);
}

#[test]
fn a_cycle_is_never_given_a_value_and_what_reads_it_is_skipped() {
    let mut memory = Memory::new(&["Sheet1"]);
    memory.set("A1=f:B1+1;B1=f:A1+1;C1=f:A1+5;D1=f:D1+1;E1=f:IF(FALSE,E1,7);F1=f:SUM(1,2)");
    let (calc, outcome) = memory.calculate();
    let reason = |cell: &str| {
        outcome
            .skipped
            .iter()
            .find(|s| s.cell == at(cell))
            .map(|s| s.reason.clone())
    };
    assert_eq!(reason("A1"), Some(SkipReason::Cycle));
    assert_eq!(reason("B1"), Some(SkipReason::Cycle));
    assert_eq!(reason("D1"), Some(SkipReason::Cycle));
    assert_eq!(reason("C1"), Some(SkipReason::DependsOnSkipped));
    assert_eq!((reason("E1"), reason("F1")), (None, None));
    assert_eq!(show(&memory.get("E1")), "7");
    let mut cycles: Vec<Vec<String>> = outcome
        .cycles
        .iter()
        .map(|c| {
            let mut names: Vec<String> = c.iter().map(|cell| name(*cell)).collect();
            names.sort();
            names
        })
        .collect();
    cycles.sort();
    assert_eq!(cycles, [vec!["A1", "B1"], vec!["D1"]]);
    assert_eq!(calc.skipped().len(), 4);
}

#[test]
fn a_formula_that_reads_a_pending_cell_twice_waits_for_it_once_and_is_no_cycle() {
    // (cells, the cell checked, its value): the reader comes before what it
    // reads in the order of the sheet (left on the row, or above), or after.
    let cases: [(&str, &str, &str); 10] = [
        ("P1=f:1+0;A1=f:IF(P1=1,1,IF(P1=2,2,3))", "A1", "1"),
        ("P1=f:2+0;B2=f:IF(P1=1,1,IF(P1=2,2,3))", "B2", "2"),
        ("P5=f:1+0;A1=f:IF(P5=1,1,IF(P5=2,2,3))", "A1", "1"),
        ("P1=f:1+0;R1=f:IF(P1=1,1,IF(P1=2,2,3))", "R1", "1"),
        ("B1=f:2+0;A1=f:B1*B1", "A1", "4"),
        ("B1=f:2+0;B2=3;A1=f:SUM(B1:B2)+B1", "A1", "7"),
        ("C1=f:1+0;B1=f:C1+1;A1=f:B1+C1+B1+C1", "A1", "6"),
        ("B1=f:2+0;A1=f:IF(B1>1,B1,B1)+SUM(B1,B1)", "A1", "6"),
        ("C1=f:1+0;B1=f:C1+1;A1=f:B1+C1", "A1", "3"),
        ("C1=f:1+0;B1=f:C1+1;A1=f:C1+B1", "A1", "3"),
    ];
    let mut failures = Vec::new();
    for (cells, cell, expected) in cases {
        let mut memory = Memory::new(&["Sheet1"]);
        memory.set(cells);
        let (_, outcome) = memory.calculate();
        let got = show(&memory.get(cell));
        if !outcome.cycles.is_empty() || !outcome.skipped.is_empty() || got != expected {
            failures.push(format!(
                "{cells}: {cell} is {got}, cycles {:?}, skipped {}",
                outcome
                    .cycles
                    .iter()
                    .map(|c| c.iter().map(|a| name(*a)).collect::<Vec<_>>())
                    .collect::<Vec<_>>(),
                outcome.skipped.len()
            ));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn a_pending_choice_makes_the_formula_wait_for_the_choice_and_not_for_the_branches() {
    // (cells, A1, A2): the placeholder of the pending B1 would take the
    // branch that reads A2, which reads A1; B1's value takes the other.
    let cases: [(&str, &str, &str); 7] = [
        ("B1=f:5+0;A1=f:IF(B1=0,A2,0);A2=f:A1+1", "0", "1"),
        ("A1=f:IF(B1=0,A2,0);A2=f:A1+1;B1=f:5+0", "0", "1"),
        ("B1=f:5+0;A1=f:IFS(B1=0,A2,TRUE,0);A2=f:A1+1", "0", "1"),
        ("B1=f:2+0;A1=f:CHOOSE(B1,A2,0);A2=f:A1+1", "0", "1"),
        ("B1=f:5+0;A1=f:SWITCH(B1,0,A2,9);A2=f:A1+1", "9", "10"),
        // the sum of two pending reads waits for the first, then the second
        ("B1=f:2+0;C1=f:B1+1;A1=f:B1+C1+B1;A2=f:A1+1", "7", "8"),
        // the branch that is taken does read A2: a cycle
        ("B1=f:0+0;A1=f:IF(B1=0,A2,0);A2=f:A1+1", "empty", "empty"),
    ];
    let mut failures = Vec::new();
    for (cells, a1, a2) in cases {
        let mut memory = Memory::new(&["Sheet1"]);
        memory.set(cells);
        let (_, outcome) = memory.calculate();
        let cycle = a1 == "empty";
        if outcome.cycles.is_empty() == cycle
            || show(&memory.get("A1")) != a1
            || show(&memory.get("A2")) != a2
        {
            failures.push(format!(
                "{cells}: A1 {}, A2 {}, {} cycles",
                show(&memory.get("A1")),
                show(&memory.get("A2")),
                outcome.cycles.len()
            ));
        }
    }
    // The spill of a cell that reads it back is waited for only when the
    // choice takes it: `reader = IF(B1=0,SUM(anchor#),0)`, `anchor` a
    // spill sized by the reader.
    for (reader, anchor) in [("A1", "C1"), ("C1", "A1")] {
        let mut memory = Memory::new(&["Sheet1"]);
        memory.set("B1=f:5+0");
        memory.formula(
            reader,
            &format!("IF(B1=0,SUM({anchor}#),0)"),
            FormulaKind::Plain,
        );
        memory.formula(
            anchor,
            &format!("SEQUENCE({reader}+2)"),
            FormulaKind::Dynamic { range: None },
        );
        let (_, outcome) = memory.calculate();
        if !outcome.cycles.is_empty() || show(&memory.get(reader)) != "0" {
            failures.push(format!(
                "{reader} reads the spill of {anchor}: {}, {} cycles",
                show(&memory.get(reader)),
                outcome.cycles.len()
            ));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn a_cycle_met_through_a_formula_that_reads_two_cells_skips_that_cycle_only() {
    let mut memory = Memory::new(&["Sheet1"]);
    memory.set("A1=f:B1+C1;B1=f:C1+1;C1=f:B1+1;D1=f:2+0;E1=f:D1+D1");
    let (_, outcome) = memory.calculate();
    let mut cycles: Vec<Vec<String>> = outcome
        .cycles
        .iter()
        .map(|c| c.iter().map(|cell| name(*cell)).collect())
        .collect();
    cycles.iter_mut().for_each(|c| c.sort());
    assert_eq!(cycles, [vec!["B1", "C1"]]);
    let skipped: Vec<_> = outcome
        .skipped
        .iter()
        .map(|s| (name(s.cell), s.reason.clone()))
        .collect();
    assert_eq!(
        skipped,
        [
            ("A1".to_owned(), SkipReason::DependsOnSkipped),
            ("B1".to_owned(), SkipReason::Cycle),
            ("C1".to_owned(), SkipReason::Cycle),
        ]
    );
    assert_eq!(shown(&memory, &["D1", "E1"]), ["2", "4"]);
}

#[test]
fn what_reads_a_skipped_formula_keeps_its_old_value() {
    let mut memory = Memory::new(&["Sheet1"]);
    memory.set("A1=5;B1=f:A1+1;C1=f:B1+1");
    memory.cells.insert(at("B1"), Value::Number(6.0));
    memory.cells.insert(at("C1"), Value::Number(7.0));
    memory.formula("D1", "MYFUNCTION(A1)", FormulaKind::Plain);
    memory.formula("B2", "D1+1", FormulaKind::Plain);
    memory.formula("B3", "SUM(A1:B2)", FormulaKind::Plain);
    let (mut calc, outcome) = memory.calculate();
    let skipped: Vec<_> = outcome
        .skipped
        .iter()
        .map(|s| (name(s.cell), s.reason.clone()))
        .collect();
    assert_eq!(
        skipped,
        [
            (
                "D1".to_owned(),
                SkipReason::UnknownFunction("MYFUNCTION".to_owned())
            ),
            ("B2".to_owned(), SkipReason::DependsOnSkipped),
            ("B3".to_owned(), SkipReason::DependsOnSkipped),
        ]
    );
    // An edit upstream does not calculate them either; the rest is calculated.
    let outcome = edit(&mut memory, &mut calc, "A1", Value::Number(9.0));
    assert_eq!(values(&outcome), ["B1:10", "C1:11"]);
    assert_eq!(outcome.skipped.len(), 3);
    // The formula is replaced by one the evaluator knows: its dependents follow.
    calc.update(at("D1"), Some("ABS(A1)"));
    let outcome = calc.recalculate_dirty(&memory, &fixed());
    assert_eq!(values(&outcome), ["D1:9", "B2:10", "B3:29"]);
    assert!(outcome.skipped.is_empty());
}

#[test]
fn a_shared_group_is_one_parse_and_each_member_reads_at_its_offset() {
    let mut memory = Memory::new(&["Sheet1"]);
    memory.set("A1=1;A2=2;A3=3");
    for row in 1..=3 {
        memory.formula(
            &format!("B{row}"),
            "A1*2+$A$1",
            FormulaKind::Shared { master: at("B1") },
        );
    }
    let (mut calc, outcome) = memory.calculate();
    assert_eq!(values(&outcome), ["B1:3", "B2:5", "B3:7"]);
    assert_eq!(calc.trees_len(), 1);
    let outcome = edit(&mut memory, &mut calc, "A2", Value::Number(10.0));
    assert_eq!(values(&outcome), ["B2:21"]);
}

/// A chain of `length` formulas, `forward` (each reads the cell above, the
/// first cell holds the constant) or reversed (each reads the cell below);
/// calculated whole, then after an edit of the constant.
fn chain(length: u32, forward: bool) {
    let mut memory = Memory::new(&["Sheet1"]);
    let (head, tail) = if forward {
        (format!("A{length}"), "A1".to_owned())
    } else {
        ("A1".to_owned(), format!("A{length}"))
    };
    memory.set(&format!("{tail}=1"));
    for row in 1..=length {
        let (cell, reads) = if forward {
            (row, row.wrapping_sub(1))
        } else {
            (row, row + 1)
        };
        if (forward && row == 1) || (!forward && row == length) {
            continue;
        }
        memory.formula(
            &format!("A{cell}"),
            &format!("A{reads}+1"),
            FormulaKind::Plain,
        );
    }
    let mut calc = Calc::build(&memory);
    let outcome = calc.recalculate(&memory, &everything());
    memory.apply(&outcome);
    assert_eq!(show(&memory.get(&head)), length.to_string());
    let outcome = edit(&mut memory, &mut calc, &tail, Value::Number(5.0));
    assert_eq!(outcome.values.len(), length as usize - 1);
    assert_eq!(show(&memory.get(&head)), (length + 4).to_string());
}

#[test]
fn a_chain_read_from_its_far_end_neither_overflows_nor_recurses() {
    // Each formula reads the cell below: the stack holds the whole chain.
    chain(100_000, false);
}

/// The scaling check: `cargo test --release -p oxoffice-xlsx-calc -- --ignored`.
#[test]
#[ignore = "scaling: a million formulas"]
fn a_chain_of_a_million_formulas_is_calculated_in_both_directions() {
    chain(1_000_000, true);
    chain(1_000_000, false);
}

/// Rows `1..=length`, each (every `stride`th one) counting the cells below it
/// up to a constant at the end: every formula waits for all that follow it.
fn reverse_totals(length: u32, stride: u32) -> Memory {
    let mut memory = Memory::new(&["Sheet1"]);
    let mut cells: Vec<String> = (1..=length)
        .map(|row| match row % stride == 1 % stride {
            true => format!("A{row}=f:COUNT(A{}:A{})", row + 1, length + 1),
            false => format!("A{row}=5"),
        })
        .collect();
    cells.push(format!("A{}=7", length + 1));
    memory.set(&cells.join(";"));
    memory
}

#[test]
fn a_total_that_waits_for_every_total_below_it_is_calculated_and_not_a_cycle() {
    // (rows, a formula every n rows)
    for (length, stride) in [(300, 1), (300, 2), (301, 3)] {
        let mut memory = reverse_totals(length, stride);
        let (_, outcome) = memory.calculate();
        assert!(outcome.cycles.is_empty() && outcome.skipped.is_empty());
        let wrong: Vec<u32> = (1..=length)
            .filter(|row| row % stride == 1 % stride)
            .filter(|row| show(&memory.get(&format!("A{row}"))) != (length + 1 - row).to_string())
            .collect();
        assert!(wrong.is_empty(), "{length} rows every {stride}: {wrong:?}");
    }
}

#[test]
fn what_a_thousand_totals_wait_for_is_held_once_and_not_for_each_of_them() {
    // Each of the thousand waits for all that follow it, in a column of
    // formulas or with data between them: the cells kept to visit were half a
    // million (a hundred and twenty-five thousand with a formula every 2nd row).
    for stride in [1, 2, 4] {
        let mut memory = reverse_totals(1000, stride);
        crate::calc::PEAK_TO_VISIT.with(|peak| peak.set(0));
        let (_, outcome) = memory.calculate();
        assert!(outcome.cycles.is_empty() && outcome.skipped.is_empty());
        let peak = crate::calc::PEAK_TO_VISIT.with(std::cell::Cell::get);
        assert!(peak <= 2000, "{peak} to visit held at once, every {stride}");
    }
}

#[test]
fn a_dynamic_array_spills_and_what_reads_the_spill_follows_it() {
    let mut memory = Memory::new(&["Sheet1"]);
    memory.set("A1=1;A2=2;A3=3;E1=10;F1=f:SUM(C1#)");
    memory.formula("C1", "A1:A3*E1", FormulaKind::Dynamic { range: None });
    let (mut calc, outcome) = memory.calculate();
    assert_eq!(show(&memory.get("C3")), "30");
    assert_eq!(show(&memory.get("F1")), "60");
    assert_eq!(outcome.spills.len(), 1);
    assert_eq!(outcome.spills[0].new, Some(crate::memory::area("C1:C3")));
    // A change of the spill's values reaches what reads the spill.
    let outcome = edit(&mut memory, &mut calc, "E1", Value::Number(1.0));
    assert_eq!(values(&outcome), ["C1:1", "F1:6", "C2:2", "C3:3"]);
    // A spill that shrinks empties the cells it leaves.
    let dynamic = |text: &str, range: &str| crate::FormulaSource {
        text: text.into(),
        kind: FormulaKind::Dynamic {
            range: Some(crate::memory::area(range)),
        },
    };
    calc.update_source(at("C1"), Some(dynamic("A1:A2*E1", "C1:C3")));
    let outcome = calc.recalculate_dirty(&memory, &fixed());
    memory.apply(&outcome);
    assert_eq!(
        values(&outcome),
        ["C1:1", "F1:3", "C3:empty"]
            .map(String::from)
            .to_vec()
            .into_iter()
            .filter(|v| v != "C1:1")
            .collect::<Vec<_>>()
    );
    assert_eq!(outcome.spills[0].new, Some(crate::memory::area("C1:C2")));
    // One that meets a value is #SPILL! and writes nothing.
    memory
        .cells
        .insert(at("C3"), Value::Text("in the way".to_owned()));
    calc.update_source(at("C1"), Some(dynamic("A1:A3*E1", "C1:C2")));
    let outcome = calc.recalculate_dirty(&memory, &fixed());
    memory.apply(&outcome);
    assert_eq!(show(&memory.get("C1")), "#SPILL!");
    assert_eq!(show(&memory.get("C3")), "\"in the way\"");
    assert_eq!(outcome.spills[0].new, None);
}

fn test_registry() -> Arc<Registry> {
    let mut registry = Registry::tier1();
    registry.add(FunctionDef {
        name: "RANDX",
        min: 0,
        max: 0,
        args: &[],
        volatile: true,
        dynamic: false,
        // A new value at each calculation, whatever the seed.
        body: Body::Eager(|_, _| {
            static CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            Value::Number(CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) as f64)
        }),
    });
    // `PEEK(n)` reads A(n): a cell its text does not name.
    registry.add(FunctionDef {
        name: "PEEK",
        min: 1,
        max: 1,
        args: &[ArgKind::Any],
        volatile: false,
        dynamic: true,
        body: Body::Lazy(|eval, args| -> Res<Operand> {
            let Value::Number(row) = eval.scalar_expr(args[0].as_ref())? else {
                return Ok(Operand::Value(Value::Error(
                    oxoffice_xlsx_formula::ErrorValue::Value,
                )));
            };
            let sheet = eval.home.sheet as usize;
            let value = eval.cell_value(sheet, row as u32 - 1, 0)?;
            Ok(Operand::Value(value))
        }),
    });
    Arc::new(registry)
}

#[test]
fn a_volatile_formula_waits_for_an_explicit_calculation_and_a_dynamic_read_is_a_precedent() {
    let mut memory = Memory::new(&["Sheet1"]);
    memory.set("A1=1;A2=2;B1=f:RANDX();B2=f:PEEK(2);B3=f:B2+1");
    let mut calc = Calc::build_with(&memory, test_registry());
    let outcome = calc.recalculate(&memory, &everything());
    memory.apply(&outcome);
    assert_eq!(show(&memory.get("B3")), "3");
    let first = memory.get("B1");
    let outcome = edit(&mut memory, &mut calc, "A1", Value::Number(9.0));
    assert!(
        outcome.values.is_empty() && outcome.computed == 0,
        "{:?}",
        outcome.values
    );
    // The cell PEEK read, found while evaluating, now dirties it.
    let outcome = edit(&mut memory, &mut calc, "A2", Value::Number(40.0));
    assert_eq!(values(&outcome), ["B2:40", "B3:41"]);
    let options = CalcOptions {
        seed: Some(99),
        ..fixed()
    };
    let outcome = calc.recalculate(&memory, &options);
    assert_eq!(outcome.values.len(), 1);
    assert_ne!(outcome.values[0].1, first);
}

fn shown(memory: &Memory, cells: &[&str]) -> Vec<String> {
    cells.iter().map(|cell| show(&memory.get(cell))).collect()
}

#[test]
fn what_reads_a_cell_of_an_array_formula_follows_it() {
    let array = |memory: &mut Memory| {
        memory.formula(
            "E1",
            "A1:A3*2",
            FormulaKind::Array {
                range: crate::memory::area("E1:E3"),
            },
        );
    };
    // Whole, with the readers before and after the array in the order of the cells.
    let mut memory = Memory::new(&["Sheet1"]);
    memory.set("A1=1;A2=20;A3=30;B1=f:E2+1;G2=f:E2+1;G4=f:SUM(E3:E3)");
    array(&mut memory);
    let (mut calc, _) = memory.calculate();
    assert_eq!(shown(&memory, &["B1", "G2", "G4"]), ["41", "41", "60"]);
    // And on an edit.
    let outcome = edit(&mut memory, &mut calc, "A2", Value::Number(100.0));
    assert_eq!(values(&outcome), ["B1:201", "E2:200", "G2:201"]);
    let outcome = edit(&mut memory, &mut calc, "A3", Value::Number(5.0));
    assert_eq!(values(&outcome), ["E3:10", "G4:10"]);
}

#[test]
fn a_spill_that_grows_calculates_what_reads_the_cells_it_covers_now() {
    let mut memory = Memory::new(&["Sheet1"]);
    memory.set("A1=1;A2=2;A3=3;A4=4;A5=5;A6=6;E1=10;F1=f:SUM(C5:C6)");
    memory.formula("C1", "A1:A2*E1", FormulaKind::Dynamic { range: None });
    let (mut calc, _) = memory.calculate();
    assert_eq!(show(&memory.get("F1")), "0");
    // F1 names neither C1 nor what C1 filled.
    calc.update_source(
        at("C1"),
        Some(crate::FormulaSource {
            text: "A1:A6*E1".into(),
            kind: FormulaKind::Dynamic {
                range: Some(crate::memory::area("C1:C2")),
            },
        }),
    );
    let outcome = calc.recalculate_dirty(&memory, &fixed());
    memory.apply(&outcome);
    assert_eq!(shown(&memory, &["C5", "C6", "F1"]), ["50", "60", "110"]);
}

#[test]
fn a_spill_over_a_hundred_thousand_cells_reaches_every_reader() {
    let mut memory = Memory::new(&["Sheet1"]);
    memory.set("E1=1;F1=f:SUM(C120000:C130000)");
    for row in 1..=130_000 {
        memory
            .cells
            .insert(at(&format!("A{row}")), Value::Number(1.0));
    }
    memory.formula("C1", "A1:A130000*E1", FormulaKind::Dynamic { range: None });
    let (mut calc, _) = memory.calculate();
    assert_eq!(show(&memory.get("F1")), "10001");
    edit(&mut memory, &mut calc, "E1", Value::Number(2.0));
    assert_eq!(show(&memory.get("F1")), "20002");
}

#[test]
fn an_empty_element_of_an_array_result_is_a_zero() {
    let mut memory = Memory::new(&["Sheet1"]);
    memory.set("A1=1;A3=3");
    memory.formula("C1", "A1:A3", FormulaKind::Dynamic { range: None });
    memory.formula(
        "E1",
        "A1:A3",
        FormulaKind::Array {
            range: crate::memory::area("E1:E3"),
        },
    );
    memory.formula("G2", "A2:A3", FormulaKind::Plain);
    memory.calculate();
    assert_eq!(shown(&memory, &["C2", "E2", "G2"]), ["0", "0", "0"]);
}

#[test]
fn a_spill_is_written_where_nothing_stands_in_its_way() {
    use crate::memory::area;
    // (case, cells, merged, formula text, old range, expected anchor, expected C2)
    let cases = [
        ("free", "", None, "A1:A2*10", "10", "20"),
        (
            "a value in the way",
            "C2=\"x\"",
            None,
            "A1:A2*10",
            "#SPILL!",
            "\"x\"",
        ),
        (
            "a formula in the way",
            "C2=f:1+1",
            None,
            "A1:A2*10",
            "#SPILL!",
            "2",
        ),
        (
            "a merge in the way",
            "",
            Some("C2:D2"),
            "A1:A2*10",
            "#SPILL!",
            "empty",
        ),
        ("the edge of the sheet", "", None, "A1:A2*10", "10", "20"),
    ];
    for (case, cells, merge, text, anchor, below) in cases {
        let mut memory = Memory::new(&["Sheet1"]);
        memory.set("A1=1;A2=2");
        memory.set(cells);
        if let Some(merge) = merge {
            memory.merges.push((0, area(merge)));
        }
        let mut place = "C1";
        match case {
            "the edge of the sheet" => {
                place = "XFD1";
                memory.formula(place, "A1:B2*10", FormulaKind::Dynamic { range: None });
            }
            _ => memory.formula("C1", text, FormulaKind::Dynamic { range: None }),
        }
        memory.calculate();
        if case == "the edge of the sheet" {
            assert_eq!(show(&memory.get(place)), "#SPILL!", "{case}");
            continue;
        }
        assert_eq!(
            (show(&memory.get("C1")), show(&memory.get("C2"))),
            (anchor.to_owned(), below.to_owned()),
            "{case}"
        );
    }
    // Two spills over the same cell, neither formula in the other's way: the
    // first in the order of the cells keeps it, the second is blocked.
    let mut memory = Memory::new(&["Sheet1"]);
    memory.set("A1=1;A2=2;A3=3");
    memory.formula("C2", "A1:A3*10", FormulaKind::Dynamic { range: None });
    memory.formula("B3", "{1,2,3}", FormulaKind::Dynamic { range: None });
    memory.calculate();
    assert_eq!(
        shown(&memory, &["C2", "C3", "B3", "D3"]),
        ["10", "20", "#SPILL!", "empty"]
    );
    // A formula in the way blocks it too.
    let mut memory = Memory::new(&["Sheet1"]);
    memory.set("A1=1;A2=2");
    memory.formula("C1", "A1:A2*10", FormulaKind::Dynamic { range: None });
    memory.formula("C2", "A1:A2*100", FormulaKind::Dynamic { range: None });
    memory.calculate();
    assert_eq!(shown(&memory, &["C1", "C2"]), ["#SPILL!", "100"]);
    // Blocked, then freed: the value in the way goes and the spill is written.
    let mut memory = Memory::new(&["Sheet1"]);
    memory.set("A1=1;A2=2;C2=\"x\"");
    memory.formula("C1", "A1:A2*10", FormulaKind::Dynamic { range: None });
    let (mut calc, _) = memory.calculate();
    assert_eq!(show(&memory.get("C1")), "#SPILL!");
    memory.cells.remove(&at("C2"));
    calc.mark_dirty(&[at("C2")]);
    // C1 does not read C2: it is calculated again as an edit of its formula says.
    calc.update_source(at("C1"), memory.formulas.get(&at("C1")).cloned());
    let outcome = calc.recalculate_dirty(&memory, &fixed());
    memory.apply(&outcome);
    assert_eq!(shown(&memory, &["C1", "C2"]), ["10", "20"]);
}

#[test]
fn a_formula_replaced_is_no_longer_dirtied_by_what_it_read() {
    let mut memory = Memory::new(&["Sheet1"]);
    memory.set("A1=1;C1=5;B1=f:A1+1");
    let (mut calc, _) = memory.calculate();
    calc.update(at("B1"), Some("C1+1"));
    let outcome = calc.recalculate_dirty(&memory, &fixed());
    memory.apply(&outcome);
    assert_eq!(show(&memory.get("B1")), "6");
    let outcome = edit(&mut memory, &mut calc, "A1", Value::Number(9.0));
    assert_eq!(outcome.computed, 0);
}

#[test]
fn a_formula_that_a_changed_precedent_may_still_change_waits_for_it() {
    // E1 reads B1 (unchanged by the edit) and D1 (behind C1, which changes).
    let mut memory = Memory::new(&["Sheet1"]);
    memory.set("A1=1;B1=f:A1*0;C1=f:A1+1;D1=f:C1+1;E1=f:B1+D1");
    let (mut calc, _) = memory.calculate();
    assert_eq!(show(&memory.get("E1")), "3");
    let outcome = edit(&mut memory, &mut calc, "A1", Value::Number(10.0));
    assert_eq!(values(&outcome), ["C1:11", "D1:12", "E1:12"]);
}

#[test]
fn the_edges_of_a_dynamic_read_are_replaced_not_piled_up() {
    let mut memory = Memory::new(&["Sheet1"]);
    memory.set("A1=1;A2=2;B1=f:PEEK(A1)");
    let mut calc = Calc::build_with(&memory, test_registry());
    let outcome = calc.recalculate(&memory, &everything());
    memory.apply(&outcome);
    let edges = calc.index_edges();
    // The same reads again add nothing; reads that move are replaced, and
    // the ones nothing reads any more are dropped once they are many.
    for step in 0..6_000u32 {
        edit(
            &mut memory,
            &mut calc,
            "A1",
            Value::Number(f64::from(1 + step % 2)),
        );
    }
    assert!(
        calc.index_edges() < edges + 5_000,
        "{} edges",
        calc.index_edges()
    );
}

#[test]
fn isformula_follows_the_formulas_an_edit_adds_and_removes() {
    let mut memory = Memory::new(&["Sheet1"]);
    memory.set("A1=5;B1=f:ISFORMULA(A1);C1=f:FORMULATEXT(A1)");
    let (mut calc, _) = memory.calculate();
    assert_eq!(show(&memory.get("B1")), "FALSE");
    assert_eq!(show(&memory.get("C1")), "#N/A");
    for (formula, expected) in [
        (Some("A2+1"), ["TRUE", "\"=A2+1\""]),
        (None, ["FALSE", "#N/A"]),
    ] {
        let source = formula.map(crate::memory::plain);
        match &source {
            Some(source) => memory.formulas.insert(at("A1"), source.clone()),
            None => memory.formulas.remove(&at("A1")),
        };
        calc.update_source(at("A1"), source);
        let outcome = calc.recalculate_dirty(&memory, &fixed());
        memory.apply(&outcome);
        assert_eq!(
            [show(&memory.get("B1")), show(&memory.get("C1"))],
            expected,
            "{formula:?}"
        );
    }
}

// Proposed, Q45 is not answered yet: the cells a spill or an array formula
// fills hold a formula (ISFORMULA TRUE), and FORMULATEXT of one is left out.
#[test]
fn isformula_is_true_in_the_cells_a_spill_and_an_array_formula_fill() {
    let mut memory = Memory::new(&["Sheet1", "Sheet2"]);
    memory.set("A1=1;A2=2;A3=3;A4=4;A5=5");
    memory.formula("C1", "A1:A3*10", FormulaKind::Dynamic { range: None });
    memory.formula(
        "E1",
        "A1:A3",
        FormulaKind::Array {
            range: crate::memory::area("E1:E3"),
        },
    );
    // A spill on the first sheet: its cells are not the second sheet's.
    memory.formula("M1", "A1:A5*10", FormulaKind::Dynamic { range: None });
    for row in 1..=4 {
        memory.set(&format!(
            "G{row}=f:ISFORMULA(C{row});H{row}=f:ISFORMULA(E{row})"
        ));
    }
    memory.set("1!K1=f:ISFORMULA(Sheet1!M4);1!K2=f:ISFORMULA(M4)");
    let (mut calc, _) = memory.calculate();
    let shown = |memory: &Memory, column: &str| -> Vec<String> {
        (1..=4)
            .map(|row| show(&memory.get(&format!("{column}{row}"))))
            .collect()
    };
    assert_eq!(shown(&memory, "G"), ["TRUE", "TRUE", "TRUE", "FALSE"]);
    assert_eq!(shown(&memory, "H"), ["TRUE", "TRUE", "TRUE", "FALSE"]);
    assert_eq!(show(&memory.get("1!K1")), "TRUE");
    assert_eq!(show(&memory.get("1!K2")), "FALSE");
    // The cells a spill leaves are not its any more.
    let shorter = crate::FormulaSource {
        text: "A1:A2*10".into(),
        kind: FormulaKind::Dynamic {
            range: Some(crate::memory::area("C1:C3")),
        },
    };
    calc.update_source(at("C1"), Some(shorter));
    let outcome = calc.recalculate_dirty(&memory, &fixed());
    memory.apply(&outcome);
    assert_eq!(shown(&memory, "G"), ["TRUE", "TRUE", "FALSE", "FALSE"]);
}

#[test]
fn formulatext_moves_the_formula_of_a_shared_group_member_and_skips_what_it_cannot_write() {
    let mut memory = Memory::new(&["Sheet1"]);
    memory.set("A1=1;A2=2");
    // A shared group over two columns and two rows, master B1.
    for cell in ["B1", "B2", "C1", "C2"] {
        memory.formula(
            cell,
            "A1*2+$A$1+A$1",
            FormulaKind::Shared { master: at("B1") },
        );
    }
    memory.formula(
        "E1",
        "A1:A2",
        FormulaKind::Array {
            range: crate::memory::area("E1:E2"),
        },
    );
    for (row, cell) in ["B1", "B2", "C1", "C2", "E1", "E2"].iter().enumerate() {
        memory.set(&format!("G{}=f:FORMULATEXT({cell})", row + 1));
    }
    let (_, outcome) = memory.calculate();
    let shown: Vec<String> = (1..=4)
        .map(|row| show(&memory.get(&format!("G{row}"))))
        .collect();
    assert_eq!(
        shown,
        [
            "\"=A1*2+$A$1+A$1\"",
            "\"=A2*2+$A$1+A$1\"",
            "\"=B1*2+$A$1+B$1\"",
            "\"=B2*2+$A$1+B$1\"",
        ]
    );
    // An array formula's text is shown in braces by Excel: not guessed
    // (proposed, Q45 is not answered yet).
    let skipped: Vec<String> = outcome.skipped.iter().map(|s| name(s.cell)).collect();
    assert_eq!(skipped, ["G5", "G6"]);
}

#[test]
fn formulatext_is_n_a_for_a_formula_over_8192_characters_and_shows_one_at_the_limit() {
    let mut memory = Memory::new(&["Sheet1", "Sheet2"]);
    // `1+1+...+11` of 8,192 characters, and one more.
    let at_limit = format!("{}11", "1+".repeat(4095));
    let over = format!("{}111", "1+".repeat(4095));
    assert_eq!((at_limit.len(), over.len()), (8192, 8193));
    memory.formula("A1", &at_limit, FormulaKind::Plain);
    memory.formula("A2", &over, FormulaKind::Plain);
    memory.set("C1=f:FORMULATEXT(A1);C2=f:FORMULATEXT(A2)");
    memory.calculate();
    // (not assert_eq: a failure would print the whole text)
    assert!(show(&memory.get("C1")) == format!("\"={at_limit}\""));
    assert_eq!(show(&memory.get("C2")), "#N/A");
}

#[test]
fn formulatext_on_a_protected_sheet_keeps_its_old_value() {
    let mut memory = Memory::new(&["Sheet1", "Sheet2"]);
    memory.set(
        "A1=f:1+1;1!A1=f:1+1;C1=f:FORMULATEXT(A1);C2=f:FORMULATEXT(Sheet2!A1);C3=f:FORMULATEXT(B1)",
    );
    memory.protected_sheets.push(1);
    let (_, outcome) = memory.calculate();
    assert_eq!(show(&memory.get("C1")), "\"=1+1\"");
    // A cell without a formula is #N/A there too.
    assert_eq!(show(&memory.get("C3")), "#N/A");
    let skipped: Vec<String> = outcome.skipped.iter().map(|s| name(s.cell)).collect();
    assert_eq!(skipped, ["C2"]);
}
