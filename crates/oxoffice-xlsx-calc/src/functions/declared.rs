//! Which of the lookup, date, information and dynamic-array functions are
//! volatile or read cells their arguments do not name (the arity is checked
//! for every function by the test of `functions/mod.rs`).

use crate::registry::Registry;

const NAMES: [&str; 51] = [
    "VLOOKUP",
    "HLOOKUP",
    "XLOOKUP",
    "INDEX",
    "MATCH",
    "CHOOSE",
    "ROW",
    "COLUMN",
    "OFFSET",
    "INDIRECT",
    "DATE",
    "DAY",
    "MONTH",
    "YEAR",
    "TODAY",
    "NOW",
    "EDATE",
    "EOMONTH",
    "WEEKDAY",
    "ISBLANK",
    "ISERROR",
    "ISERR",
    "ISNONTEXT",
    "ISFORMULA",
    "ISREF",
    "FORMULATEXT",
    "ISNA",
    "ISNUMBER",
    "ISTEXT",
    "ISLOGICAL",
    "NA",
    "N",
    "SORT",
    "SORTBY",
    "FILTER",
    "UNIQUE",
    "SEQUENCE",
    "TRANSPOSE",
    "LET",
    "TEXTSPLIT",
    "EXPAND",
    "LAMBDA",
    "ISOMITTED",
    "MAP",
    "BYROW",
    "BYCOL",
    "REDUCE",
    "SCAN",
    "MAKEARRAY",
    "GROUPBY",
    "PIVOTBY",
];

const VOLATILE: [&str; 4] = ["TODAY", "NOW", "OFFSET", "INDIRECT"];

#[test]
fn the_volatile_and_dynamic_functions_are_the_ones_of_the_spec() {
    let registry = Registry::tier1();
    let mut failures = Vec::new();
    for name in NAMES {
        let Some(row) = registry.get(name) else {
            failures.push(format!("{name}: not registered"));
            continue;
        };
        if row.volatile != VOLATILE.contains(&name) {
            failures.push(format!("{name}: volatile is {}", row.volatile));
        }
        if row.dynamic != matches!(name, "OFFSET" | "INDIRECT") {
            failures.push(format!("{name}: dynamic is {}", row.dynamic));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
