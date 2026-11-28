//! Formulas: every formula of the corpus, and one table per behaviour
//! (`tests/*.tsv`, a case per line, lines starting with `# ` are comments:
//! a case may start with `#REF!`).

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use oxoffice_xlsx_formula::{
    DefinedName, NameLookup, NameScope, check_stored, function, move_references, result_extent,
    to_displayed, to_stored, tokenize,
};
use quick_xml::events::Event;

/// The cases of a table: its lines but comments, split at tabs.
fn cases(table: &str) -> impl Iterator<Item = Vec<&str>> {
    table
        .lines()
        .filter(|line| !line.starts_with("# "))
        .map(|line| line.split('\t').collect())
}

/// The elements that hold a formula in the parts of a workbook.
const FORMULA_ELEMENTS: [&str; 7] = [
    "f",
    "definedName",
    "formula",
    "formula1",
    "formula2",
    "calculatedColumnFormula",
    "totalsRowFormula",
];

/// Every formula of a workbook, with the part it is in.
fn formulas_of(path: &Path) -> Vec<(String, String)> {
    let mut archive = zip::ZipArchive::new(File::open(path).unwrap()).unwrap();
    let mut found = Vec::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let part = entry.name().unwrap().into_owned();
        if !part.ends_with(".xml") {
            continue;
        }
        let mut xml = String::new();
        entry.read_to_string(&mut xml).unwrap();
        let mut reader = quick_xml::Reader::from_str(&xml);
        let mut text: Option<String> = None;
        loop {
            match reader.read_event().unwrap() {
                Event::Start(start) => {
                    let name = start.local_name();
                    let local = std::str::from_utf8(name.as_ref()).unwrap();
                    text = FORMULA_ELEMENTS.contains(&local).then(String::new);
                }
                Event::Text(value) => {
                    if let Some(text) = &mut text {
                        text.push_str(&value.decode().unwrap());
                    }
                }
                Event::GeneralRef(reference) => {
                    if let Some(text) = &mut text {
                        text.push(match reference.resolve_char_ref().unwrap() {
                            Some(c) => c,
                            None => match &*reference.decode().unwrap() {
                                "amp" => '&',
                                "lt" => '<',
                                "gt" => '>',
                                "quot" => '"',
                                "apos" => '\'',
                                other => panic!("entity {other} in {part}"),
                            },
                        });
                    }
                }
                Event::End(_) => {
                    if let Some(text) = text.take().filter(|text| !text.is_empty()) {
                        found.push((part.clone(), text));
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
    }
    found
}

fn corpus_workbooks() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files");
    let mut workbooks = Vec::new();
    for producer in fs::read_dir(root).unwrap() {
        for file in fs::read_dir(producer.unwrap().path()).unwrap() {
            let path = file.unwrap().path();
            if path
                .extension()
                .is_some_and(|extension| extension == "xlsx")
            {
                workbooks.push(path);
            }
        }
    }
    workbooks.sort();
    workbooks
}

#[test]
fn every_corpus_formula_comes_back_through_its_displayed_form() {
    let mut count = 0;
    let mut failures = Vec::new();
    for workbook in corpus_workbooks() {
        let name = workbook.file_name().unwrap().to_string_lossy().into_owned();
        for (part, formula) in formulas_of(&workbook) {
            count += 1;
            let tokens = tokenize(&formula).unwrap_or_default();
            let joined: String = tokens
                .iter()
                .map(|token| &formula[token.span.clone()])
                .collect();
            let back = to_stored(&to_displayed(&formula));
            if joined != formula || back.as_deref() != Ok(formula.as_str()) {
                failures.push(format!(
                    "{name} {part} {formula:?}: tokens {joined:?}, back {back:?}"
                ));
            } else if let Err(error) = check_stored(&formula) {
                failures.push(format!("{name} {part} {formula:?}: {error}"));
            }
        }
    }
    assert!(count > 400, "the walk found {count} formulas");
    assert!(
        failures.is_empty(),
        "{} formulas:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn the_lexer_tells_references_names_and_tables_apart() {
    for case in cases(include_str!("tokens.tsv")) {
        let [formula, kinds] = case[..] else {
            panic!("{case:?}")
        };
        let tokens = tokenize(formula).unwrap();
        let found: Vec<String> = tokens
            .iter()
            .map(|token| format!("{:?}", token.kind))
            .collect();
        assert_eq!(found.join(" "), kinds, "{formula}");
    }
}

#[test]
fn stored_and_displayed_forms_map_both_ways() {
    for case in cases(include_str!("forms.tsv")) {
        let [direction, stored, displayed] = case[..] else {
            panic!("{case:?}")
        };
        assert_eq!(to_stored(displayed).as_deref(), Ok(stored), "{displayed}");
        if direction == "both" {
            assert_eq!(to_displayed(stored), displayed, "{stored}");
            assert_eq!(check_stored(stored), Ok(()), "{stored}");
        }
    }
    // A formula this crate cannot read is shown as stored; a formula not in
    // its stored form is refused with that form.
    assert_eq!(to_displayed("SUM(A1"), "SUM(A1");
    assert_eq!(
        check_stored("XLOOKUP(A1,B:B,C:C)").unwrap_err().to_string(),
        "Excel stores this formula as `_xlfn.XLOOKUP(A1,B:B,C:C)` (at character 1)"
    );
}

#[test]
fn shared_formula_members_move_their_relative_references() {
    for case in cases(include_str!("moves.tsv")) {
        let [master, rows, columns, member] = case[..] else {
            panic!("{case:?}")
        };
        let (rows, columns) = (rows.parse().unwrap(), columns.parse().unwrap());
        assert_eq!(
            move_references(master, rows, columns).as_deref(),
            Ok(member),
            "{master}"
        );
    }
}

#[test]
fn a_result_is_as_large_as_its_formula_and_inputs_say() {
    let names = |scope: NameScope<'_>, name: &str| {
        let local = |sheet: &str| match (sheet, name) {
            ("Data" | "My data", "Local") => Some("$A$1:$C$3"),
            ("Data", "Inner") => Some("Other*2"),
            ("Data", "Other") => Some("$A$1:$A$5"),
            _ => None,
        };
        let workbook = match name {
            "Sales" => Some("Data!$B$2:$B$25"),
            "Rate" => Some("0.07"),
            "Loop" => Some("Loop+1"),
            "Calc" => Some("OFFSET(A1,0,0,B1)"),
            "Other" => Some("$A$1:$A$9"),
            "Outer" => Some("Other"),
            _ => None,
        };
        let (formula, sheet) = match scope {
            NameScope::Formula | NameScope::Workbook => (workbook?, None),
            NameScope::Sheet(sheet) => (local(sheet)?, Some(sheet)),
            NameScope::WithinSheet(sheet) => match local(sheet) {
                Some(formula) => (formula, Some(sheet)),
                None => (workbook?, None),
            },
        };
        Some(DefinedName {
            formula: formula.to_owned(),
            sheet: sheet.map(str::to_owned),
        })
    };
    for case in cases(include_str!("extents.tsv")) {
        let [formula, expected] = case[..] else {
            panic!("{case:?}")
        };
        let found = result_extent(formula, &names).map_or("-".to_owned(), |extent| {
            let bound = if extent.exact { "" } else { "<=" };
            format!("{bound}{}x{}", extent.shape.rows, extent.shape.columns)
        });
        assert_eq!(found, expected, "{formula}");
    }
}

/// The rows and columns of an A1 range or cell: `F2:F7`, `J2`.
fn range_shape(range: &str) -> (u32, u32) {
    let cell = |text: &str| {
        let letters = text
            .trim_start_matches('$')
            .split(|c: char| c.is_ascii_digit())
            .next()
            .unwrap();
        let column = letters.trim_end_matches('$').bytes().fold(0u32, |n, b| {
            n * 26 + u32::from(b.to_ascii_uppercase() - b'A') + 1
        });
        let row: u32 = text
            .trim_start_matches(|c: char| !c.is_ascii_digit())
            .parse()
            .unwrap();
        (row, column)
    };
    let (first, last) = range.split_once(':').unwrap_or((range, range));
    let ((r1, c1), (r2, c2)) = (cell(first), cell(last));
    (r1.abs_diff(r2) + 1, c1.abs_diff(c2) + 1)
}

/// Excel's own `ref` for each dynamic array of the corpus: an exact extent
/// must be it, a bound must hold it. The corpus holds `SORT` only, so this
/// guards exact shapes; the bounds are pinned by `extents.tsv` and the Mac
/// checks of the spec.
#[test]
fn every_dynamic_array_excel_saved_fits_the_extent_its_formula_gives() {
    let names = |_: NameScope<'_>, _: &str| None;
    let mut checked = 0;
    for workbook in corpus_workbooks() {
        let mut archive = zip::ZipArchive::new(File::open(&workbook).unwrap()).unwrap();
        for index in 0..archive.len() {
            let mut entry = archive.by_index(index).unwrap();
            let part = entry.name().unwrap().into_owned();
            if !part.starts_with("xl/worksheets/") || !part.ends_with(".xml") {
                continue;
            }
            let mut xml = String::new();
            entry.read_to_string(&mut xml).unwrap();
            let mut reader = quick_xml::Reader::from_str(&xml);
            // Inside a cell with `cm`, then inside its array formula, with
            // its range and text.
            let mut dynamic = false;
            let mut array: Option<(String, String)> = None;
            loop {
                match reader.read_event().unwrap() {
                    Event::Start(start) | Event::Empty(start) => {
                        let attribute = |name: &[u8]| {
                            start
                                .try_get_attribute(name)
                                .unwrap()
                                .map(|value| String::from_utf8_lossy(&value.value).into_owned())
                        };
                        match start.local_name().as_ref() {
                            b"c" => dynamic = attribute(b"cm").is_some(),
                            b"f" if dynamic && attribute(b"t").as_deref() == Some("array") => {
                                array = attribute(b"ref").map(|range| (range, String::new()));
                            }
                            _ => {}
                        }
                    }
                    Event::Text(text) => {
                        if let Some((_, formula)) = &mut array {
                            formula.push_str(&text.decode().unwrap());
                        }
                    }
                    Event::End(end) if end.local_name().as_ref() == b"f" => {
                        let Some((range, formula)) = array.take() else {
                            continue;
                        };
                        checked += 1;
                        let saved = range_shape(&range);
                        let fits = match result_extent(&formula, &names) {
                            None => true,
                            Some(extent) if extent.exact => {
                                (extent.shape.rows, extent.shape.columns) == saved
                            }
                            Some(extent) => {
                                saved.0 <= extent.shape.rows && saved.1 <= extent.shape.columns
                            }
                        };
                        assert!(fits, "{} {part} {formula} {range}", workbook.display());
                    }
                    Event::Eof => break,
                    _ => {}
                }
            }
        }
    }
    assert!(checked > 0, "no dynamic array in the corpus");
}

#[test]
fn names_that_nest_wide_and_deep_are_read_once_within_a_budget() {
    // Each name uses the next one 1,000 times, four deep: read once each.
    let wide = |_: NameScope<'_>, name: &str| {
        let level: usize = name.strip_prefix("Level")?.parse().ok()?;
        let formula = match level {
            4 => "A1:A3".to_owned(),
            _ => vec![format!("Level{}", level + 1); 1_000].join("+"),
        };
        Some(DefinedName {
            formula,
            sheet: None,
        })
    };
    // Each name uses 300 other names, none twice: past the budget.
    let fresh = |_: NameScope<'_>, name: &str| {
        let formula = match name.len() {
            ..12 => (0..300)
                .map(|n| format!("{name}_{n}"))
                .collect::<Vec<_>>()
                .join("+"),
            _ => "A1:A3".to_owned(),
        };
        Some(DefinedName {
            formula,
            sheet: None,
        })
    };
    let extent = |names: &NameLookup<'_>, formula| {
        result_extent(formula, names).map(|extent| (extent.shape.rows, extent.shape.columns))
    };
    assert_eq!(extent(&wide, "Level1"), Some((3, 1)));
    assert_eq!(extent(&fresh, "X"), None);
}

#[test]
fn the_syntax_check_refuses_what_excel_would_repair() {
    let nested = |levels| format!("{}1{}", "ABS(".repeat(levels), ")".repeat(levels));
    let arguments = |count| format!("SUM({})", vec!["1"; count].join(","));
    let long = format!("\"{}\"", "a".repeat(8_191));
    let generated = [
        (
            arguments(256),
            "a function takes at most 255 arguments, not 256 (at character 1)",
        ),
        (
            nested(65),
            "functions nest at most 64 levels deep (at character 257)",
        ),
        (
            long,
            "a formula holds at most 8,192 characters (at character 1)",
        ),
        (
            format!("SUM(1){}", "()".repeat(300)),
            "the formula nests too deeply (at character 517)",
        ),
    ];
    let table = cases(include_str!("refusals.tsv")).map(|case| (case[0].to_owned(), case[1]));
    for (formula, message) in table.chain(generated) {
        let error = to_stored(&formula).expect_err(&formula);
        assert_eq!(error.to_string(), message, "{formula}");
    }
    // Read from a file, any depth comes back as stored, on a small stack.
    let chained = format!("SUM(1){}", "()".repeat(100_000));
    let read = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || to_displayed(&chained) == chained)
        .unwrap();
    assert!(read.join().unwrap());
    for formula in [
        nested(64),
        arguments(255),
        "IF(A1,,)".to_owned(),
        "SHEET()".to_owned(),
        "FILTER(A1:A9,B1:B9)".to_owned(),
        "SUM((A1,B1),C1 D1)".to_owned(),
        "MyUdf(1,2,3,4,5)".to_owned(),
        "-@A1:A10%".to_owned(),
    ] {
        assert!(
            to_stored(&formula).is_ok(),
            "{formula}: {:?}",
            to_stored(&formula)
        );
    }
    let xlookup = function("xlookup").unwrap();
    assert_eq!(
        (
            xlookup.prefix.as_str(),
            xlookup.min_arguments,
            xlookup.max_arguments
        ),
        ("_xlfn.", 3, 6)
    );
    assert_eq!(function("_xlfn.SUM"), None);
}

/// A small deterministic generator (xorshift) for the random tests.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

/// A random displayed formula: references (3D, deleted, not in ASCII),
/// names, constants, operators, calls, LET and LAMBDA, `@` and `#`.
fn random_formula(random: &mut Random, depth: usize, parameters: &mut Vec<&'static str>) -> String {
    const LEAVES: [&str; 22] = [
        "A1",
        "$B$2",
        "C3:D4",
        "Jan:Dec!B2",
        "'Лист 1'!B2",
        "Лист1!Итого",
        "合計",
        "#REF!A1",
        "A:A",
        "2:3",
        "Rate",
        "Tbl[Col]",
        "Tbl[@Col]",
        "1",
        "2.5",
        "\"тест\"",
        "TRUE",
        "#N/A",
        "{1,2;3,4}",
        "A1#",
        "Data#",
        "SUM",
    ];
    if depth == 0 || random.below(4) == 0 {
        if !parameters.is_empty() && random.below(2) == 0 {
            return random.pick(parameters).to_owned();
        }
        return random.pick(&LEAVES).to_owned();
    }
    let depth = depth - 1;
    match random.below(10) {
        0 | 1 => {
            let left = random_formula(random, depth, parameters);
            let op = random.pick(&["+", "-", "*", "&", "<>", " ", ":", "^"]);
            format!("{left}{op}{}", random_formula(random, depth, parameters))
        }
        2 => format!("-{}", random_formula(random, depth, parameters)),
        3 => format!("({})", random_formula(random, depth, parameters)),
        4 => format!("@{}", random_formula(random, depth, parameters)),
        5 => format!("{}%", random_formula(random, depth, parameters)),
        6 => {
            let name = random.pick(&["SUM", "XLOOKUP", "FILTER", "IF", "CONCAT", "MyUdf"]);
            let count = match name {
                "XLOOKUP" | "IF" => 3,
                "FILTER" => 2,
                _ => 1 + random.below(3),
            };
            let args: Vec<String> = (0..count)
                .map(|_| random_formula(random, depth, parameters))
                .collect();
            format!("{name}({})", args.join(","))
        }
        7 => {
            let name = random.pick(&["x", "итог", "Rate"]);
            let value = random_formula(random, depth, parameters);
            parameters.push(name);
            let body = random_formula(random, depth, parameters);
            parameters.pop();
            format!("LET({name},{value},{body})")
        }
        8 => {
            parameters.extend(["x", "y"]);
            let body = random_formula(random, depth, parameters);
            parameters.truncate(parameters.len() - 2);
            let argument = random_formula(random, depth, parameters);
            format!("LAMBDA(x,[y],{body})({argument})")
        }
        _ => {
            let function = random.pick(&["SUM", "AVERAGE", "HSTACK(SUM,MAX)"]);
            format!("GROUPBY(A1:A3,B1:B3,{function})+BYROW(A1:B3,SUM)")
        }
    }
}

#[test]
fn random_formulas_come_back_through_their_displayed_form() {
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let mut checked = 0;
    for _ in 0..3_000 {
        let displayed = random_formula(&mut random, 4, &mut Vec::new());
        let Ok(stored) = to_stored(&displayed) else {
            continue;
        };
        checked += 1;
        let back = to_stored(&to_displayed(&stored));
        assert_eq!(back.as_deref(), Ok(stored.as_str()), "{displayed}");
        assert_eq!(check_stored(&stored), Ok(()), "{displayed}");
        assert!(move_references(&stored, 3, -2).is_ok(), "{stored}");
    }
    assert!(checked > 1_000, "{checked} formulas passed the check");
}

#[test]
fn no_text_makes_a_function_panic() {
    const PIECES: [&str; 30] = [
        "A", "b", "1", "$", ":", "!", "'", "\"", "[", "]", "#", "@", "(", ")", ",", ";", "{", "}",
        "+", " ", ".", "_", "Л", "合", "é", "?", "REF!", "_xl", "\n", "%",
    ];
    let mut random = Random(0xD1B5_4A32_D192_ED03);
    for _ in 0..20_000 {
        let length = 1 + random.below(12);
        let text: String = (0..length).map(|_| random.pick(&PIECES)).collect();
        let _ = tokenize(&text);
        let _ = to_stored(&text);
        let _ = check_stored(&text);
        let _ = move_references(&text, 1, -1);
        let _ = to_displayed(&text);
        let names = |_: NameScope<'_>, name: &str| {
            Some(DefinedName {
                formula: name.to_owned(),
                sheet: Some(name.to_owned()),
            })
        };
        let _ = result_extent(&text, &names);
    }
}

#[test]
fn sheets_tables_and_names_rewrite_the_references_that_follow_them() {
    use oxoffice_xlsx_formula::{Change, Order, rewrite};
    for case in cases(include_str!("sheets.tsv")) {
        let [change, home, order, formula, expected, lost] = case[..] else {
            panic!("{case:?}")
        };
        let order: Vec<&str> = order.split(',').collect();
        let parts: Vec<&str> = change.split(':').collect();
        let split = |text: &'_ str| -> (String, String) {
            let (a, b) = text.split_once('>').unwrap();
            (a.to_owned(), b.to_owned())
        };
        let (kind, rest) = (parts[0], &change[parts[0].len() + 1..]);
        let result = match kind {
            "rename" => {
                let (from, to) = split(rest);
                rewrite(
                    formula,
                    home,
                    &Order(&order),
                    &Change::RenameSheet {
                        from: &from,
                        to: &to,
                    },
                )
            }
            "remove" => rewrite(
                formula,
                home,
                &Order(&order),
                &Change::RemoveSheet { name: rest },
            ),
            "move" => {
                let (name, to) = rest.split_once('>').unwrap();
                rewrite(
                    formula,
                    home,
                    &Order(&order),
                    &Change::MoveSheet {
                        name,
                        to: to.parse().unwrap(),
                    },
                )
            }
            "rename_table" => {
                let (from, to) = split(rest);
                rewrite(
                    formula,
                    home,
                    &Order(&order),
                    &Change::RenameTable {
                        from: &from,
                        to: &to,
                    },
                )
            }
            "remove_table" => rewrite(
                formula,
                home,
                &Order(&order),
                &Change::RemoveTable { name: rest },
            ),
            "rename_column" => {
                let (table, names) = rest.split_once(':').unwrap();
                let (from, to) = split(names);
                rewrite(
                    formula,
                    home,
                    &Order(&order),
                    &Change::RenameTableColumn {
                        table,
                        from: &from,
                        to: &to,
                    },
                )
            }
            "delete_column" => {
                let (table, column) = rest.split_once(':').unwrap();
                rewrite(
                    formula,
                    home,
                    &Order(&order),
                    &Change::DeleteTableColumn { table, column },
                )
            }
            "rename_name" => {
                let (names, scope) = match rest.split_once('@') {
                    Some((names, scope)) => (names, Some(scope)),
                    None => (rest, None),
                };
                let (from, to) = split(names);
                rewrite(
                    formula,
                    home,
                    &Order(&order),
                    &Change::RenameName {
                        from: &from,
                        to: &to,
                        scope,
                    },
                )
            }
            other => panic!("{other}"),
        }
        .unwrap();
        assert_eq!(result.text, expected, "{change} {formula}");
        assert_eq!(
            result.lost,
            lost.parse::<usize>().unwrap(),
            "{change} {formula}"
        );
        assert_eq!(result.changed, result.text != formula, "{change} {formula}");
    }
}

#[test]
fn inserted_and_deleted_rows_and_columns_move_the_references_they_cross() {
    use oxoffice_xlsx_formula::{Change, Order, rewrite};
    for case in cases(include_str!("rows.tsv")) {
        let [change, home, formula, expected, lost] = case[..] else {
            panic!("{case:?}")
        };
        let [kind, sheet, first, count] = change.split(':').collect::<Vec<_>>()[..] else {
            panic!("{change}")
        };
        let (at, count) = (first.parse::<u32>().unwrap() - 1, count.parse().unwrap());
        let change = match kind {
            "insert_rows" => Change::InsertRows { sheet, at, count },
            "delete_rows" => Change::DeleteRows { sheet, at, count },
            "insert_columns" => Change::InsertColumns { sheet, at, count },
            "delete_columns" => Change::DeleteColumns { sheet, at, count },
            other => panic!("{other}"),
        };
        let result = rewrite(formula, home, &Order(&[]), &change).unwrap();
        assert_eq!(result.text, expected, "{kind} {sheet}:{first} {formula}");
        assert_eq!(result.lost, lost.parse::<usize>().unwrap(), "{formula}");
        assert_eq!(result.changed, result.text != formula, "{formula}");
    }
}

#[test]
fn a_names_relative_references_are_offsets_and_stay_while_its_absolute_ones_follow() {
    use oxoffice_xlsx_formula::{Change, Order, rewrite_name};
    let change = Change::InsertRows {
        sheet: "Budget",
        at: 4,
        count: 2,
    };
    let renamed = |formula: &str| {
        rewrite_name(formula, "", &Order(&[]), &change)
            .unwrap()
            .text
    };
    assert_eq!(renamed("Budget!B12"), "Budget!B12");
    assert_eq!(renamed("Budget!$B$12"), "Budget!$B$14");
    assert_eq!(
        renamed("Budget!$B$12:$C$20+Budget!B12:C20"),
        "Budget!$B$14:$C$22+Budget!B12:C20"
    );
    assert_eq!(renamed("Budget!B$12"), "Budget!B$14");
}
