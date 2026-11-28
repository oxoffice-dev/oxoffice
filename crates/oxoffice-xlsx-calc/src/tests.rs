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

#[test]
fn a_chain_of_a_million_formulas_neither_overflows_nor_recurses() {
    let mut memory = Memory::new(&["Sheet1"]);
    memory.set("A1=1");
    for row in 2..=1_000_000u32 {
        memory.formula(
            &format!("A{row}"),
            &format!("A{}+1", row - 1),
            FormulaKind::Plain,
        );
    }
    let mut calc = Calc::build(&memory);
    let outcome = calc.recalculate(&memory, &everything());
    memory.apply(&outcome);
    assert_eq!(show(&memory.get("A1000000")), "1000000");
    let outcome = edit(&mut memory, &mut calc, "A1", Value::Number(5.0));
    assert_eq!(outcome.values.len(), 999_999);
    assert_eq!(show(&memory.get("A1000000")), "1000004");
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
    let mut registry = Registry::stub();
    registry.add(FunctionDef {
        name: "RANDX",
        min: 0,
        max: 0,
        args: &[],
        volatile: true,
        dynamic: false,
        body: Body::Eager(|env, _| Value::Number(env.random())),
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
    assert!(outcome.values.is_empty(), "{:?}", outcome.values);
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
