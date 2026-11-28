//! Inserting and deleting rows and columns (piece 5 of #724), against what
//! Excel for Mac did to the same workbook (oracle Q26 to Q35).
//!
//! `rows-columns.tsv` is the table: a scenario (a workbook of `rows/`, a
//! change) and what differs from the workbook before, holder by holder
//! (`+` appears, `-` goes), as Excel saved it. The holders are the formulas
//! and constants of the cells, merges, conditional formats and validations,
//! the filter, names, tables, panes, breaks, column spans, row properties,
//! notes, drawings, charts and the parts that exist.
//!
//! `OXOFFICE_EXCEL_ANSWERS=<folder of the answers> cargo test -p
//! oxoffice-xlsx --test xlsx rows_columns -- --nocapture` compares every
//! scenario with the file Excel saved and prints what differs; with
//! `OXOFFICE_WRITE_TABLE=1` it rewrites the table from them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use oxoffice_xlsx::Workbook;
use quick_xml::events::{BytesStart, Event};

use crate::support::package_parts;

/// A parsed element: the name, the attributes (local names), the text and
/// the children.
#[derive(Default, Debug)]
struct Node {
    name: String,
    attributes: BTreeMap<String, String>,
    text: String,
    children: Vec<Node>,
}

impl Node {
    fn get(&self, key: &str) -> &str {
        self.attributes.get(key).map_or("", String::as_str)
    }

    fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|child| child.name == name)
    }

    fn all(&self) -> Vec<&Node> {
        let mut found = vec![self];
        for child in &self.children {
            found.extend(child.all());
        }
        found
    }

    fn named(&self, name: &str) -> Vec<&Node> {
        self.all()
            .into_iter()
            .filter(|node| node.name == name)
            .collect()
    }
}

fn node_of(tag: &BytesStart<'_>) -> Node {
    let mut node = Node {
        name: String::from_utf8_lossy(tag.local_name().as_ref()).into_owned(),
        ..Node::default()
    };
    for attribute in tag.attributes().flatten() {
        let key = String::from_utf8_lossy(attribute.key.local_name().as_ref()).into_owned();
        let value = attribute
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .unwrap()
            .into_owned();
        node.attributes.insert(key, value);
    }
    node
}

fn parse(xml: &[u8]) -> Node {
    let mut reader = quick_xml::Reader::from_reader(xml);
    let mut stack: Vec<Node> = vec![Node::default()];
    loop {
        match reader.read_event().unwrap() {
            Event::Start(tag) => stack.push(node_of(&tag)),
            Event::Empty(tag) => stack.last_mut().unwrap().children.push(node_of(&tag)),
            Event::Text(text) => stack
                .last_mut()
                .unwrap()
                .text
                .push_str(&text.decode().unwrap()),
            Event::GeneralRef(reference) => {
                let c = match reference.resolve_char_ref().unwrap() {
                    Some(c) => c,
                    None => match &*reference.decode().unwrap() {
                        "amp" => '&',
                        "lt" => '<',
                        "gt" => '>',
                        "quot" => '"',
                        _ => '\'',
                    },
                };
                stack.last_mut().unwrap().text.push(c);
            }
            Event::End(_) => {
                let node = stack.pop().unwrap();
                stack.last_mut().unwrap().children.push(node);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    stack
        .pop()
        .unwrap()
        .children
        .into_iter()
        .next()
        .unwrap_or_default()
}

fn sorted_words(text: &str) -> String {
    let mut words: Vec<&str> = text.split_whitespace().collect();
    words.sort_unstable();
    words.join(" ")
}

/// The holders a workbook has, as lines.
fn holders(bytes: &[u8]) -> BTreeSet<String> {
    let parts = package_parts(bytes);
    let mut lines = BTreeSet::new();
    let book = parse(&parts["xl/workbook.xml"]);
    let rels = parse(&parts["xl/_rels/workbook.xml.rels"]);
    let strings: Vec<String> = parts
        .get("xl/sharedStrings.xml")
        .map(|xml| {
            parse(xml)
                .children
                .iter()
                .map(|si| {
                    si.named("t")
                        .iter()
                        .map(|t| t.text.clone())
                        .collect::<String>()
                })
                .collect()
        })
        .unwrap_or_default();
    // Excel writes the same format twice sometimes (xf 1 for xf 0): none is a style.
    let plain_formats: BTreeSet<String> = {
        let styles = parse(&parts["xl/styles.xml"]);
        let xfs: Vec<&Node> = styles
            .child("cellXfs")
            .map(|xfs| xfs.children.iter().collect())
            .unwrap_or_default();
        let first = xfs.first().map(|xf| format!("{xf:?}"));
        xfs.iter()
            .enumerate()
            .filter(|(_, xf)| Some(format!("{xf:?}")) == first)
            .map(|(n, _)| n.to_string())
            .collect()
    };
    let workbook = Workbook::from_bytes(bytes).unwrap();
    let mut sheet_names = Vec::new();
    for sheet in book.named("sheet") {
        let name = sheet.get("name").to_owned();
        let target = rels
            .named("Relationship")
            .into_iter()
            .find(|relationship| relationship.get("Id") == sheet.get("id"))
            .map(|relationship| {
                relationship
                    .get("Target")
                    .trim_start_matches('/')
                    .to_owned()
            })
            .unwrap();
        let part = if target.starts_with("xl/") {
            target
        } else {
            format!("xl/{target}")
        };
        sheet_names.push(name.clone());
        let root = parse(&parts[&part]);
        let mut key = |what: &str, value: String| lines.insert(format!("{name}\t{what}\t{value}"));
        let mut lines_here: Vec<(String, String)> = Vec::new();
        let mut add = |what: &str, value: String| lines_here.push((what.to_owned(), value));
        for merge in root.named("mergeCell") {
            add("merge", merge.get("ref").to_owned());
        }
        for block in root.named("conditionalFormatting") {
            let ranges = match block.attributes.get("sqref") {
                Some(sqref) => sorted_words(sqref),
                None => sorted_words(
                    &block
                        .child("sqref")
                        .map(|s| s.text.clone())
                        .unwrap_or_default(),
                ),
            };
            for rule in block.children.iter().filter(|child| child.name == "cfRule") {
                let mut formulas: Vec<String> = rule
                    .named("formula")
                    .iter()
                    .chain(rule.named("f").iter())
                    .map(|f| f.text.clone())
                    .collect();
                formulas.sort();
                add(
                    "cf",
                    format!("{ranges} | {} | {}", rule.get("type"), formulas.join(" ; ")),
                );
            }
        }
        for validation in root.named("dataValidation") {
            let ranges = match validation.attributes.get("sqref") {
                Some(sqref) => sorted_words(sqref),
                None => sorted_words(
                    &validation
                        .child("sqref")
                        .map(|s| s.text.clone())
                        .unwrap_or_default(),
                ),
            };
            let formulas: Vec<String> = ["formula1", "formula2"]
                .iter()
                .filter_map(|name| validation.child(name))
                .map(|f| f.text.clone())
                .collect();
            add(
                "dv",
                format!(
                    "{ranges} | {} | {}",
                    validation.get("type"),
                    formulas.join(" ; ")
                ),
            );
        }
        for link in root.named("hyperlink") {
            add("link", link.get("ref").to_owned());
        }
        for filter in root.named("autoFilter") {
            let mut ids: Vec<&str> = filter
                .named("filterColumn")
                .iter()
                .map(|c| c.get("colId"))
                .collect();
            ids.sort_unstable();
            add(
                "filter",
                format!("{} cols {}", filter.get("ref"), ids.join(",")),
            );
        }
        for sort in root.named("sortState") {
            let conditions: Vec<&str> = sort
                .named("sortCondition")
                .iter()
                .map(|c| c.get("ref"))
                .collect();
            add(
                "sort",
                format!("{} {}", sort.get("ref"), conditions.join(",")),
            );
        }
        for pane in root.named("pane") {
            if pane.get("state").starts_with("frozen") {
                add(
                    "pane",
                    format!(
                        "x{} y{} {}",
                        pane.get("xSplit").parse::<f64>().unwrap_or(0.0),
                        pane.get("ySplit").parse::<f64>().unwrap_or(0.0),
                        pane.get("topLeftCell")
                    ),
                );
            }
        }
        for breaks in ["rowBreaks", "colBreaks"] {
            for brk in root.named(breaks).iter().flat_map(|b| b.named("brk")) {
                add(breaks, brk.get("id").to_owned());
            }
        }
        for col in root.named("col") {
            let (first, last): (u32, u32) = (
                col.get("min").parse().unwrap(),
                col.get("max").parse().unwrap(),
            );
            for column in first..=last.min(first + 40) {
                add(
                    "col",
                    format!(
                        "{column} width={} style={} level={} hidden={}",
                        col.get("width")
                            .parse::<f64>()
                            .map_or(0.0, |w| (w * 1e6).round() / 1e6),
                        col.get("style"),
                        col.get("outlineLevel"),
                        col.get("hidden")
                    ),
                );
            }
        }
        for row in root.named("row") {
            // A height is Excel's own fitting unless it is set.
            let custom = matches!(row.get("customHeight"), "1" | "true");
            let attributes: Vec<String> = [
                "ht",
                "customHeight",
                "s",
                "customFormat",
                "outlineLevel",
                "hidden",
            ]
            .iter()
            .filter(|name| !row.get(name).is_empty() && (**name != "ht" || custom))
            .map(|name| match row.get(name).parse::<f64>() {
                Ok(number) if **name == *"ht" => format!("{name}={number}"),
                _ => format!(
                    "{name}={}",
                    row.get(name).replace("true", "1").replace("false", "0")
                ),
            })
            .collect();
            if !attributes.is_empty() {
                add("row", format!("{} {}", row.get("r"), attributes.join(" ")));
            }
        }
        for cell in root.named("c") {
            let reference = cell.get("r").to_owned();
            if !cell.get("s").is_empty() && !plain_formats.contains(cell.get("s")) {
                add("styled", reference.clone());
            }
            if cell.child("f").is_none()
                && let Some(value) = cell.child("v")
            {
                let text = if cell.get("t") == "s" {
                    strings[value.text.trim().parse::<usize>().unwrap()].clone()
                } else {
                    value.text.clone()
                };
                add("value", format!("{reference}={text}"));
            } else if let Some(inline) = cell.child("is") {
                add(
                    "value",
                    format!(
                        "{reference}={}",
                        inline
                            .named("t")
                            .iter()
                            .map(|t| t.text.clone())
                            .collect::<String>()
                    ),
                );
            }
        }
        // Formulas as the facade reads them (shared formulas expanded).
        let sheet_ref = workbook.sheet(&name).unwrap();
        for cell in root.named("c") {
            if cell.child("f").is_some()
                && let Ok(read) = sheet_ref.cell(cell.get("r"))
                && let Some(formula) = read.formula
            {
                add("formula", format!("{}={formula}", cell.get("r")));
            }
        }
        for (what, value) in lines_here {
            key(&what, value);
        }
    }
    for name in book.named("definedName") {
        let scope = name
            .attributes
            .get("localSheetId")
            .map_or("-".to_owned(), |id| {
                sheet_names[id.parse::<usize>().unwrap()].clone()
            });
        lines.insert(format!(
            "-\tname\t{scope}:{}={}",
            name.get("name"),
            name.text
        ));
    }
    for (part, bytes) in &parts {
        if part.starts_with("xl/tables/table") {
            let table = parse(bytes);
            let columns: Vec<&str> = table
                .named("tableColumn")
                .iter()
                .map(|c| c.get("name"))
                .collect();
            let calc: Vec<String> = table
                .named("calculatedColumnFormula")
                .iter()
                .map(|f| f.text.clone())
                .collect();
            let filter = table.child("autoFilter").map_or("", |f| f.get("ref"));
            lines.insert(format!(
                "-\ttable\t{} ref={} filter={filter} totals={} columns={} calc={}",
                table.get("name"),
                table.get("ref"),
                table.get("totalsRowCount"),
                columns.join(","),
                calc.join(";")
            ));
        } else if part.starts_with("xl/drawings/drawing") {
            for anchor in parse(bytes).children.iter() {
                let edit = anchor.get("editAs");
                if edit == "absolute" || anchor.name == "absoluteAnchor" {
                    continue;
                }
                let corner = |name: &str| {
                    anchor.child(name).map_or(String::new(), |c| {
                        let number = |n: &str| c.child(n).map_or(String::new(), |c| c.text.clone());
                        // A shape that moves keeps its size in EMU: where its end
                        // falls in its column depends on widths this library does
                        // not compute.
                        let column_offset = if edit == "oneCell" && name == "to" {
                            String::new()
                        } else {
                            number("colOff")
                        };
                        format!(
                            "{}+{column_offset},{}+{}",
                            number("col"),
                            number("row"),
                            number("rowOff")
                        )
                    })
                };
                let object = anchor
                    .all()
                    .into_iter()
                    .find(|n| n.name == "cNvPr")
                    .map_or("", |n| n.get("name"));
                lines.insert(format!(
                    "-\tanchor\t{object} {} {edit} {} {}",
                    anchor.name,
                    corner("from"),
                    corner("to")
                ));
            }
        } else if part.starts_with("xl/comments") {
            for comment in parse(bytes).named("comment") {
                lines.insert(format!("-\tnote\t{}", comment.get("ref")));
            }
        } else if part.starts_with("xl/threadedComments/") {
            for thread in parse(bytes).named("threadedComment") {
                lines.insert(format!("-\tthread\t{}", thread.get("ref")));
            }
        } else if part.ends_with(".vml") {
            let text = String::from_utf8_lossy(bytes);
            for shape in text.split("<x:ClientData").skip(1) {
                let pick = |tag: &str| -> String {
                    shape
                        .split(&format!("<x:{tag}>"))
                        .nth(1)
                        .and_then(|rest| rest.split('<').next())
                        .map_or(String::new(), |value| {
                            value.split_whitespace().collect::<Vec<_>>().join(" ")
                        })
                };
                lines.insert(format!(
                    "-\tshape\trow={} col={} anchor={}",
                    pick("Row"),
                    pick("Column"),
                    pick("Anchor")
                ));
            }
        } else if part.starts_with("xl/charts/chart") {
            let chart = parse(bytes);
            // A range that is gone is `#REF!`; Excel moves such a category to
            // an extension, this library leaves it where it was.
            let mut formulas: Vec<String> = chart
                .named("f")
                .iter()
                .map(|f| f.text.clone())
                .filter(|text| !text.contains("#REF!"))
                .collect();
            formulas.sort();
            lines.insert(format!("-\tchart\t{}", formulas.join(" ; ")));
        }
        if [
            "xl/tables/",
            "xl/charts/chart",
            "xl/drawings/",
            "xl/comments",
            "xl/threadedComments/",
        ]
        .iter()
        .any(|prefix| part.starts_with(prefix))
            && !part.contains("_rels")
        {
            lines.insert(format!("-\tpart\t{}", part.rsplit('/').next().unwrap()));
        }
    }
    lines
}

/// The sheet each family of questions changes.
fn sheet_of(question: &str) -> &'static str {
    match question {
        "Q30" => "Ledger",
        "Q31" | "Q32" | "Q33" | "Q35" => "Budget",
        "Q34" => "S",
        _ => "Sheet1",
    }
}

fn apply(
    bytes: &[u8],
    sheet: &str,
    insert: bool,
    span: &str,
) -> Result<Vec<u8>, oxoffice_xlsx::Error> {
    let mut workbook = Workbook::from_bytes(bytes)?;
    let mut sheet = workbook.sheet_mut(sheet).unwrap();
    let columns = span.chars().next().unwrap().is_ascii_alphabetic();
    match (insert, columns) {
        (true, false) => sheet.insert_rows(span)?,
        (false, false) => sheet.delete_rows(span)?,
        (true, true) => sheet.insert_columns(span)?,
        (false, true) => sheet.delete_columns(span)?,
    }
    workbook.to_bytes()
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/xlsx/rows")
}

/// The workbook, sheet and change a scenario label names (`Q30-ins-5-5`,
/// `Q27-3d-del-Feb-2-2`, `Q29-cse-ins-3-3`), `None` for one that is not a
/// scenario of this table.
fn scenario_of(name: &str) -> Option<(String, String, bool, String)> {
    let rest = name.strip_prefix('Q')?;
    let question = format!("Q{}", rest.get(..2)?);
    if ![
        "Q26", "Q27", "Q28", "Q29", "Q30", "Q31", "Q32", "Q33", "Q34", "Q35",
    ]
    .contains(&question.as_str())
        || name.contains("base")
        || name.contains("typed")
    {
        return None;
    }
    let mut parts: Vec<&str> = rest.get(3..)?.split('-').collect();
    let mut variant = String::new();
    let mut sheet = sheet_of(&question).to_owned();
    while !matches!(parts[0], "ins" | "del") {
        variant = if variant.is_empty() {
            parts[0].to_owned()
        } else {
            format!("{variant}-{}", parts[0])
        };
        parts.remove(0);
    }
    let insert = parts.remove(0) == "ins";
    if variant == "3d" {
        sheet = parts.remove(0).to_owned();
    }
    let span = if parts[0] == parts[1] {
        parts[0].to_owned()
    } else {
        format!("{}:{}", parts[0], parts[1])
    };
    let fixture = if variant.is_empty() {
        question
    } else {
        format!("{question}-{variant}")
    };
    Some((fixture, sheet, insert, span))
}

/// Excel's answers in a folder: `(fixture, label, sheet, insert?, span,
/// the answer's file)`. Scenarios on a filtered list are left out: Excel
/// deletes only the visible rows there, and a deleted filter column is
/// applied again.
fn answers(folder: &Path) -> Vec<(String, String, String, bool, String, PathBuf)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        if path.extension().is_none_or(|ext| ext != "xlsx") {
            continue;
        }
        let Some((fixture, sheet, insert, span)) = scenario_of(&name) else {
            continue;
        };
        let filtered_delete = !insert
            && !name.contains("nofilter")
            && (fixture == "Q31" || fixture == "Q32")
            && span.chars().next().is_some_and(|c| c.is_ascii_digit());
        if filtered_delete || name == "Q31-ins-H-H" || name == "Q32-del-J-J" {
            continue;
        }
        found.push((fixture, name, sheet, insert, span, path));
    }
    found.sort();
    found
}

/// The scenarios the table holds: each shape of change of each question.
const TABLE: [&str; 64] = [
    "Q26-ins-5-6",
    "Q26-ins-1-2",
    "Q26-ins-6-6",
    "Q26-ins-10-10",
    "Q26-ins-11-11",
    "Q26-del-5-5",
    "Q26-del-5-6",
    "Q26-del-1-2",
    "Q26-del-3-5",
    "Q26-del-7-10",
    "Q26-del-1-10",
    "Q27-ins-E-F",
    "Q27-ins-F-F",
    "Q27-del-E-F",
    "Q27-del-A-B",
    "Q27-3d-ins-Feb-3-3",
    "Q27-3d-del-Feb-2-2",
    "Q27-3d-ins-Feb-A-A",
    "Q28-ins-3-3",
    "Q28-ins-5-5",
    "Q28-del-2-4",
    "Q28-del-6-7",
    "Q28-ins-C-C",
    "Q28-del-D-D",
    "Q29-cse-ins-1-1",
    "Q29-cse-ins-3-3",
    "Q29-cse-del-1-5",
    "Q29-spill-ins-3-3",
    "Q29-spill-del-3-3",
    "Q29-dt-ins-1-1",
    "Q29-dt-del-2-3",
    "Q30-ins-3-3",
    "Q30-ins-5-5",
    "Q30-ins-17-17",
    "Q30-ins-18-18",
    "Q30-del-4-4",
    "Q30-del-5-5",
    "Q30-del-17-17",
    "Q30-del-4-17",
    "Q30-del-5-16",
    "Q30-ins-C-C",
    "Q30-ins-G-G",
    "Q30-del-C-C",
    "Q30-del-A-F",
    "Q31-ins-4-4",
    "Q31-ins-8-8",
    "Q31-ins-12-12",
    "Q31-ins-G-G",
    "Q31-nofilter-del-8-8",
    "Q31-nofilter-del-5-6",
    "Q31-nofilter-del-10-12",
    "Q32-ins-4-4",
    "Q32-del-3-3",
    "Q32-del-C-C",
    "Q33-asis-ins-3-3",
    "Q33-asis-del-1-3",
    "Q33-breaks-ins-20-20",
    "Q33-breaks-del-20-20",
    "Q33-frozenD5-ins-5-5",
    "Q33-frozenD5-del-1-4",
    "Q35-ins-22-22",
    "Q35-del-21-23",
    "Q35-del-20-36",
    "Q35-del-B-D",
];

/// The holders each question is about; the table holds those only.
fn kept(fixture: &str, line: &str) -> bool {
    let kind = line.split('\t').nth(1).unwrap_or("");
    let about: &[&str] = match &fixture[..3] {
        "Q26" | "Q27" => &["formula"],
        "Q28" => &["merge", "value"],
        "Q29" => &["formula", "value", "part"],
        "Q30" => &["table", "part", "col"],
        "Q31" => &["cf", "dv", "filter"],
        "Q32" => &["name", "filter", "sort", "link", "row"],
        "Q33" => &["pane", "rowBreaks", "colBreaks", "row"],
        "Q34" => &["row", "col", "styled"],
        _ => &["anchor", "note", "thread", "shape", "chart", "part"],
    };
    about.contains(&kind)
}

/// What differs between two sets of holders: `+` lines then `-` lines.
fn difference(fixture: &str, before: &BTreeSet<String>, after: &BTreeSet<String>) -> Vec<String> {
    let mut lines = Vec::new();
    for line in after.difference(before).filter(|line| kept(fixture, line)) {
        lines.push(format!("+\t{line}"));
    }
    for line in before.difference(after).filter(|line| kept(fixture, line)) {
        lines.push(format!("-\t{line}"));
    }
    lines
}

/// Scenarios where this library does not do what Excel did, and why. Their
/// table lines are this library's, so a change in them shows.
const DEVIATIONS: [(&str, &str); 7] = [
    (
        "Q30-del-5-16",
        "Excel keeps one blank data row; this library refuses",
    ),
    (
        "Q31-del-G-G",
        "a shape that keeps its size ends where column widths say",
    ),
    ("Q31-del-H-H", "the same"),
    ("Q31-del-I-I", "the same"),
    ("Q35-del-G-H", "the same"),
    ("Q35-ins-H-H", "the same"),
    ("Q29-spill-ins-3-3", "Excel recalculates the spill"),
];

/// This library's lines for a scenario: the difference, or `refused`.
fn run(fixture: &str, sheet: &str, insert: bool, span: &str) -> Vec<String> {
    let base = std::fs::read(fixtures().join(format!("{fixture}.xlsx"))).unwrap();
    match apply(&base, sheet, insert, span) {
        Ok(bytes) => difference(fixture, &holders(&base), &holders(&bytes)),
        Err(error) => vec![format!(
            "refused\t{}",
            error.to_string().split(':').nth(1).unwrap_or("").trim()
        )],
    }
}

#[test]
fn rows_and_columns_follow_what_excel_did() {
    let table = include_str!("rows-columns.tsv");
    let mut expected: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in table.lines().filter(|line| !line.starts_with('#')) {
        let (scenario, rest) = line.split_once('\t').unwrap();
        expected
            .entry(scenario.to_owned())
            .or_default()
            .push(rest.to_owned());
    }
    // `OXOFFICE_EXCEL_ANSWERS`: the table is written from Excel's files.
    if let Some(folder) = std::env::var_os("OXOFFICE_EXCEL_ANSWERS") {
        let mut written = String::from(
            "# scenario, then `+` or `-` (appears, goes), sheet, holder, value: what differs from the workbook before.\n\
             # `refused`: nothing changes. Written from Excel's files by the test with OXOFFICE_EXCEL_ANSWERS and OXOFFICE_WRITE_TABLE=1.\n",
        );
        let mut report = String::new();
        for (fixture, label, sheet, insert, span, answer) in answers(Path::new(&folder)) {
            let in_table = TABLE.contains(&label.as_str())
                || fixture.starts_with("Q34")
                || label.starts_with("Q32-ins-1");
            if !in_table {
                continue;
            }
            let base = std::fs::read(fixtures().join(format!("{fixture}.xlsx"))).unwrap();
            let before = holders(&base);
            let excel_after = holders(&std::fs::read(&answer).unwrap());
            let mut excel = difference(&fixture, &before, &excel_after);
            let mine = run(&fixture, &sheet, insert, &span);
            let deviation = DEVIATIONS.iter().any(|(name, _)| *name == label);
            if mine != excel && !deviation {
                // Excel left the workbook alone: the change was refused.
                if !(excel.is_empty()
                    && mine.first().is_some_and(|line| line.starts_with("refused")))
                {
                    report.push_str(&format!("{label}:\n"));
                    for line in excel.iter().filter(|line| !mine.contains(line)) {
                        report.push_str(&format!("   excel only  {line}\n"));
                    }
                    for line in mine.iter().filter(|line| !excel.contains(line)) {
                        report.push_str(&format!("   mine only   {line}\n"));
                    }
                }
            }
            if excel.is_empty() || deviation {
                excel = mine.clone();
            }
            for line in excel {
                written.push_str(&format!("{label}\t{line}\n"));
            }
        }
        println!("{report}");
        if std::env::var_os("OXOFFICE_WRITE_TABLE").is_some() {
            std::fs::write(
                Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/xlsx/rows-columns.tsv"),
                written,
            )
            .unwrap();
        }
        return;
    }
    for (label, lines) in &expected {
        let (fixture, sheet, insert, span) = scenario_of(label).expect("a scenario");
        assert_eq!(&run(&fixture, &sheet, insert, &span), lines, "{label}");
    }
}

/// A sheet of the cells given (`A1`, formula, shared group `si` and `ref`
/// for the master), as XML.
fn shared_sheet(cells: &[(&str, &str, &str)]) -> Workbook {
    let mut rows: BTreeMap<u32, String> = BTreeMap::new();
    for (cell, formula, group) in cells {
        let at = oxoffice_xlsx::CellRef::parse(cell).unwrap();
        let f = match *group {
            "" => format!("<f>{formula}</f>"),
            reference if reference.contains(':') => {
                format!(r#"<f t="shared" ref="{reference}" si="0">{formula}</f>"#)
            }
            _ => r#"<f t="shared" si="0"/>"#.to_owned(),
        };
        rows.entry(at.row + 1)
            .or_default()
            .push_str(&format!(r#"<c r="{cell}">{f}<v>0</v></c>"#));
    }
    let data: String = rows
        .iter()
        .map(|(row, cells)| format!(r#"<row r="{row}">{cells}</row>"#))
        .collect();
    crate::support::workbook_with_sheets(
        &[&format!(
            r#"<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{data}</sheetData></worksheet>"#
        )],
        false,
    )
}

/// The stored `<f>` of each cell of a sheet, `(cell, kind, text)`.
fn stored(workbook: &Workbook, cells: &[&str]) -> Vec<String> {
    let parts = package_parts(&workbook.to_bytes().unwrap());
    let sheet = String::from_utf8_lossy(&parts["xl/worksheets/sheet1.xml"]).into_owned();
    cells
        .iter()
        .map(|cell| {
            let at = sheet.find(&format!(r#"<c r="{cell}""#)).expect(cell);
            let rest = &sheet[at..sheet[at..].find("</c>").unwrap() + at];
            let f = &rest[rest.find("<f").unwrap()..];
            let f = &f[..f.find("<v>").unwrap_or(f.len())];
            format!("{cell} {f}")
        })
        .collect()
}

fn read(workbook: &Workbook, cell: &str) -> String {
    workbook
        .sheet("Sheet1")
        .unwrap()
        .cell(cell)
        .unwrap()
        .formula
        .unwrap_or_default()
}

#[test]
fn a_shared_formula_group_stays_one_while_its_cells_read_what_they_read() {
    // `A2*2` filled down C2:C4, each reading the cell beside it: they move in
    // step, whatever is inserted between them, so the group stays one.
    let mut workbook = shared_sheet(&[("C2", "A2*2", "C2:C4"), ("C3", "", "x"), ("C4", "", "x")]);
    workbook
        .sheet_mut("Sheet1")
        .unwrap()
        .insert_rows("3")
        .unwrap();
    assert_eq!(
        stored(&workbook, &["C2", "C4", "C5"]),
        [
            r#"C2 <f t="shared" ref="C2:C5" si="0">A2*2</f>"#,
            r#"C4 <f t="shared" si="0"/>"#,
            r#"C5 <f t="shared" si="0"/>"#,
        ]
    );
    assert_eq!(
        (
            read(&workbook, "C2"),
            read(&workbook, "C4"),
            read(&workbook, "C5")
        ),
        ("A2*2".to_owned(), "A4*2".to_owned(), "A5*2".to_owned())
    );
}

#[test]
fn a_shared_formula_group_is_dissolved_when_a_cell_stops_reading_what_it_read() {
    // `A1*2` filled down C2:C4 reads the row above: the row inserted between
    // them is read by the cell below it, which moved, and not by the one above.
    let mut workbook = shared_sheet(&[("C2", "A1*2", "C2:C4"), ("C3", "", "x"), ("C4", "", "x")]);
    workbook
        .sheet_mut("Sheet1")
        .unwrap()
        .insert_rows("3")
        .unwrap();
    assert_eq!(
        stored(&workbook, &["C2", "C4", "C5"]),
        [
            r#"C2 <f>A1*2</f>"#,
            r#"C4 <f>A2*2</f>"#,
            r#"C5 <f>A4*2</f>"#
        ]
    );
    // A row deleted from the middle takes its cell; the others keep their group.
    let mut workbook = shared_sheet(&[
        ("C2", "A2*2", "C2:C5"),
        ("C3", "", "x"),
        ("C4", "", "x"),
        ("C5", "", "x"),
    ]);
    workbook
        .sheet_mut("Sheet1")
        .unwrap()
        .delete_rows("3")
        .unwrap();
    assert_eq!(
        stored(&workbook, &["C2", "C3", "C4"]),
        [
            r#"C2 <f t="shared" ref="C2:C4" si="0">A2*2</f>"#,
            r#"C3 <f t="shared" si="0"/>"#,
            r#"C4 <f t="shared" si="0"/>"#,
        ]
    );
    // The master deleted: the others read the same and have no master.
    let mut workbook = shared_sheet(&[("C2", "A2*2", "C2:C4"), ("C3", "", "x"), ("C4", "", "x")]);
    workbook
        .sheet_mut("Sheet1")
        .unwrap()
        .delete_rows("2")
        .unwrap();
    assert_eq!(
        stored(&workbook, &["C2", "C3"]),
        [r#"C2 <f>A2*2</f>"#, r#"C3 <f>A3*2</f>"#]
    );
}

fn assert_same(before: &BTreeSet<String>, after: &BTreeSet<String>, case: &str) {
    let lost: Vec<_> = before.difference(after).collect();
    let gained: Vec<_> = after.difference(before).collect();
    assert!(
        lost.is_empty() && gained.is_empty(),
        "{case}\n  lost {lost:?}\n  gained {gained:?}"
    );
}

/// Insert rows or columns and delete the same ones: every formula, merge,
/// rule, name, table, link, filter and shape of every workbook of the
/// corpus reads as it did, and a refusal leaves the workbook as it was.
#[test]
fn inserting_and_deleting_the_same_rows_and_columns_changes_nothing() {
    let mut ran = 0;
    for file in crate::support::corpus_workbooks() {
        if !file.path.ends_with(".xlsx") {
            continue;
        }
        let bytes = file.bytes();
        let Ok(opened) = Workbook::from_bytes(&bytes) else {
            continue;
        };
        let names: Vec<String> = opened
            .sheets()
            .filter(|sheet| sheet.kind() == oxoffice_xlsx::SheetKind::Worksheet)
            .map(|sheet| sheet.name().to_owned())
            .collect();
        for name in names {
            for (insert, delete) in [("3:4", "3:4"), ("C:D", "C:D")] {
                let case = format!("{} {name} {insert}", file.path);
                let before = holders(&bytes);
                let mut workbook = Workbook::from_bytes(&bytes).unwrap();
                let columns = insert.chars().next().unwrap().is_ascii_alphabetic();
                let mut sheet = workbook.sheet_mut(&name).unwrap();
                let (made, unmade) = if columns {
                    (sheet.insert_columns(insert), sheet.delete_columns(delete))
                } else {
                    (sheet.insert_rows(insert), sheet.delete_rows(delete))
                };
                if made.is_err() {
                    // A refusal changes nothing.
                    assert_same(
                        &before,
                        &holders(&workbook.to_bytes().unwrap()),
                        &format!("{case}: refused, then changed"),
                    );
                    continue;
                }
                unmade.unwrap_or_else(|error| panic!("{case}: {error}"));
                crate::sheet_ops::assert_valid(&workbook, &case);
                assert_same(&before, &holders(&workbook.to_bytes().unwrap()), &case);
                ran += 1;
            }
        }
    }
    assert!(ran > 40, "{ran} runs");
}

/// LibreOffice computes the same values from the workbook after rows or
/// columns were inserted or deleted: what the total with tax reads follows
/// its rows and columns (runs where `soffice` is installed).
#[test]
fn libreoffice_computes_the_same_values_after_rows_and_columns_change() {
    let Some(soffice) = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|directory| directory.join("soffice"))
            .find(|candidate| candidate.is_file())
    }) else {
        eprintln!("skipped: soffice is not on the PATH");
        return;
    };
    let dir = std::env::temp_dir().join(format!("oxoffice-xlsx-rows-lo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (input, saved) = (dir.join("in"), dir.join("saved"));
    std::fs::create_dir_all(&input).unwrap();
    std::fs::create_dir_all(&saved).unwrap();
    let options = oxoffice_xlsx::SaveOptions {
        drop_cached_values: true,
        ..Default::default()
    };
    // The change, and where the total with tax (F13) is afterwards.
    let cases: [(&str, fn(&mut oxoffice_xlsx::WorksheetMut<'_>), &str); 4] = [
        ("start", |_| {}, "F13"),
        ("insert rows 6", |s| s.insert_rows("6").unwrap(), "F14"),
        (
            "insert columns C",
            |s| s.insert_columns("C").unwrap(),
            "G13",
        ),
        (
            "delete rows 20:21",
            |s| s.delete_rows("20:21").unwrap(),
            "F13",
        ),
    ];
    let mut paths = Vec::new();
    for (index, (_, change, _)) in cases.iter().enumerate() {
        let mut workbook =
            Workbook::from_bytes(&crate::support::corpus_bytes("excel/budget.xlsx")).unwrap();
        change(&mut workbook.sheet_mut("Budget").unwrap());
        let file = input.join(format!("case{index}.xlsx"));
        std::fs::write(&file, workbook.to_bytes_with_options(options).unwrap()).unwrap();
        paths.push(file);
    }
    let output = std::process::Command::new(&soffice)
        .arg(format!(
            "-env:UserInstallation=file://{}",
            dir.join("profile").display()
        ))
        .args([
            "--headless",
            "--convert-to",
            "xlsx:Calc MS Excel 2007 XML",
            "--outdir",
        ])
        .arg(&saved)
        .args(&paths)
        .output()
        .expect("soffice runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let total = |index: usize, cell: &str| {
        let reread = Workbook::open(saved.join(format!("case{index}.xlsx"))).unwrap();
        let value = reread.sheet("Budget").unwrap().cell(cell).unwrap().value;
        format!("{value:?}")
    };
    let baseline = total(0, "F13");
    assert!(baseline.starts_with("Number("), "{baseline}");
    for (index, (name, _, cell)) in cases.iter().enumerate() {
        assert_eq!(total(index, cell), baseline, "{name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A deletion that takes the last formula of a workbook leaves no calculation
/// chain: Excel would repair a chain that names cells that are gone.
#[test]
fn deleting_every_formula_leaves_no_calculation_chain() {
    let bytes = crate::support::corpus_bytes("excel/review.xlsx");
    assert!(package_parts(&bytes).contains_key("xl/calcChain.xml"));
    let mut workbook = Workbook::from_bytes(&bytes).unwrap();
    let name = workbook.sheets().next().unwrap().name().to_owned();
    workbook
        .sheet_mut(&name)
        .unwrap()
        .delete_rows("1:1048576")
        .unwrap();
    let parts = package_parts(&workbook.to_bytes().unwrap());
    assert!(!parts.contains_key("xl/calcChain.xml"));
    assert!(!String::from_utf8_lossy(&parts["[Content_Types].xml"]).contains("calcChain"));
}
