//! `oxoffice xlsx text`, `csv`, `cells`, `comments` and `grid` read what the facade
//! reads: displayed texts as tab-separated rows, Markdown tables or schema-1
//! records; a sheet as CSV; the cells of a range with their formulas and
//! styles; notes and threads. Sheets are named or numbered from 1.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};

fn corpus(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus/files")
        .join(name)
}

fn oxoffice(args: &[&str]) -> Output {
    let output = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args(args)
        .output()
        .expect("oxoffice runs");
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn stdout(args: &[&str]) -> String {
    String::from_utf8(oxoffice(args).stdout).unwrap()
}

#[test]
fn text_prints_displayed_texts_as_rows_markdown_or_records() {
    let dates = corpus("excel/dates1904.xlsx");
    let dates = dates.to_str().unwrap();
    assert!(stdout(&["xlsx", "text", dates]).starts_with(
        "# Dates\nDescription\tValue\tPlus 30 days\nSerial zero\t1904-01-01\t1904-01-31\n"
    ));
    let markdown = stdout(&["xlsx", "text", "--markdown", "--sheet", "1", dates]);
    assert!(
        markdown.starts_with("## Dates\n\n|   | A | B | C |\n| --- | --- | --- | --- |\n| 1 | Description | Value | Plus 30 days |\n"),
        "{markdown}"
    );
    let threads = corpus("excel/threads.xlsx");
    let record: Value = serde_json::from_str(&stdout(&[
        "xlsx",
        "text",
        "--json",
        threads.to_str().unwrap(),
    ]))
    .unwrap();
    let orders = &record["sheets"][0];
    assert_eq!(
        (
            &record["schema"],
            &record["date1904"],
            &orders["sheet"],
            &orders["used_range"]
        ),
        (&json!(1), &json!(false), &json!(1), &json!("A1:G40"))
    );
    let cells = orders["cells"].as_array().unwrap();
    assert_eq!(
        cells.iter().find(|cell| cell["ref"] == "F3").unwrap(),
        &json!({"ref": "F3", "type": "number", "value": 12816.21, "text": "12,816.21",
                "formula": "D3*E3", "stale": false})
    );
    assert_eq!(
        cells[0],
        json!({"ref": "A1", "type": "text", "value": "Item", "text": "Item"})
    );
    assert_eq!(orders["comments"][1]["author"], "Reviewer");
    // A cell of an array formula's range is stale with its formula.
    let multi = corpus("authored/multi.xlsx");
    let record: Value = serde_json::from_str(&stdout(&[
        "xlsx",
        "text",
        "--json",
        "--sheet",
        "Q1 Forecast",
        multi.to_str().unwrap(),
    ]))
    .unwrap();
    let cells = record["sheets"][0]["cells"].as_array().unwrap();
    assert_eq!(
        cells.iter().find(|cell| cell["ref"] == "D3").unwrap(),
        &json!({"ref": "D3", "type": "number", "value": 11960.0, "text": "11,960.00", "stale": true})
    );
    assert_eq!(
        orders["comments"][0]["replies"][1]["text"],
        "Done, see the updated list."
    );
}

#[test]
fn csv_writes_one_sheet_to_the_standard_output_or_a_file() {
    let multi = corpus("excel/multi.xlsx");
    let multi = multi.to_str().unwrap();
    // The first visible worksheet by default.
    assert!(stdout(&["xlsx", "csv", multi]).starts_with("Regional sales summary,,,,,,\r\n"));
    let raw = stdout(&[
        "xlsx",
        "csv",
        multi,
        "--sheet",
        "Sales",
        "--raw",
        "--delimiter",
        "tab",
    ]);
    assert!(
        raw.starts_with("Region\tMonth\tUnits\tRevenue\tShipped\r\nNorth\t46023\t"),
        "{raw}"
    );
    let folder = std::env::temp_dir().join(format!("oxoffice-xlsx-csv-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let out = folder.join("sales.csv");
    let out = out.to_str().unwrap();
    oxoffice(&["xlsx", "csv", multi, "--sheet", "2", "--bom", "-o", out]);
    let written = std::fs::read_to_string(out).unwrap();
    assert!(
        written.starts_with("\u{feff}Region,Month,Units"),
        "{written}"
    );
    let again = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args(["xlsx", "csv", multi, "-o", out])
        .output()
        .unwrap();
    assert_eq!(again.status.code(), Some(1));
    oxoffice(&["xlsx", "csv", multi, "-o", out, "--force"]);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn cells_prints_a_range_with_formulas_and_styles() {
    let multi = corpus("excel/multi.xlsx");
    let multi = multi.to_str().unwrap();
    assert_eq!(
        stdout(&["xlsx", "cells", multi, "'Q1 Forecast'!D2:F3"]),
        "D2\t10,680.00\t=B2:B7*C2:C7\nF2\t640\t=SORT(B2:B7,,-1)\nD3\t11,960.00\nF3\t120\n"
    );
    let record: Value = serde_json::from_str(&stdout(&[
        "xlsx", "cells", "--json", multi, "F2", "--sheet", "3",
    ]))
    .unwrap();
    let cell = &record["cells"][0];
    assert_eq!(
        (
            &cell["stored_formula"],
            &cell["formula_kind"],
            &cell["array_range"],
            &cell["number_format"]
        ),
        (
            &json!("_xlfn._xlws.SORT(B2:B7,,-1)"),
            &json!("array"),
            &json!("F2:F7"),
            &json!("General")
        )
    );
    let budget = corpus("excel/budget.xlsx");
    let record: Value = serde_json::from_str(&stdout(&[
        "xlsx",
        "cells",
        "--json",
        budget.to_str().unwrap(),
        "Budget!A1:B2",
    ]))
    .unwrap();
    let style = &record["cells"][0]["style"];
    assert_eq!(
        (
            &style["font"]["name"],
            &style["fill"]["foreground"]["rgb"],
            &record["merged"]
        ),
        (&json!("Cambria"), &json!("0F766E"), &json!(["A1:J1"]))
    );
}

#[test]
fn comments_print_notes_and_threads() {
    let threads = corpus("google/threads.xlsx");
    let threads = threads.to_str().unwrap();
    let text = stdout(&["xlsx", "comments", threads]);
    assert!(
        text.starts_with("Orders!C3 (thread) Corpus Author: The dates should follow the delivery calendar.\n  reply Corpus Author: Agreed"),
        "{text}"
    );
    assert!(
        text.contains("Orders!E5 (note) unknown: The price differs"),
        "{text}"
    );
    let record: Value =
        serde_json::from_str(&stdout(&["xlsx", "comments", "--json", threads])).unwrap();
    assert_eq!(
        record["sheets"][0]["comments"][4],
        json!({"ref": "F10", "kind": "thread", "author": "Corpus Author", "date": "2026-11-27T19:42:56.00",
               "text": "The total looks too high.", "resolved": true,
               "replies": [{"author": "Corpus Author", "date": "2026-11-27T19:43:08.00", "text": "It includes the freight."}]})
    );
}

#[test]
fn a_chartsheet_is_listed_by_its_kind_and_refused_for_its_cells() {
    use std::io::{Read, Write};

    // excel/review.xlsx with its only sheet related as a chartsheet.
    let mut source =
        zip::ZipArchive::new(std::fs::File::open(corpus("excel/review.xlsx")).unwrap()).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for index in 0..source.len() {
        let mut entry = source.by_index(index).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        if name == "xl/_rels/workbook.xml.rels" {
            data = String::from_utf8(data)
                .unwrap()
                .replace("relationships/worksheet", "relationships/chartsheet")
                .into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(&data).unwrap();
    }
    let folder = std::env::temp_dir().join(format!("oxoffice-xlsx-chart-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let chart = folder.join("chart.xlsx");
    std::fs::write(&chart, out.finish().unwrap().into_inner()).unwrap();
    let chart = chart.to_str().unwrap();
    // A read of its cells is refused.
    for args in [
        vec!["xlsx", "csv", chart],
        vec!["xlsx", "csv", chart, "--sheet", "1"],
        vec!["xlsx", "cells", chart, "A1", "--sheet", "1"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            error.contains("is a chartsheet: it holds no cells to read")
                || error.contains("the workbook has no visible worksheet"),
            "{args:?}: {error}"
        );
    }
    // The workbook's text lists it with its kind and no cells.
    assert_eq!(stdout(&["xlsx", "text", chart]), "# Orders (chartsheet)\n");
    assert_eq!(
        stdout(&["xlsx", "text", "--markdown", "--sheet", "1", chart]),
        "## Orders (chartsheet)\n"
    );
    let record: Value = serde_json::from_str(&stdout(&["xlsx", "text", "--json", chart])).unwrap();
    let sheet = &record["sheets"][0];
    assert_eq!(
        (
            &sheet["kind"],
            &sheet["used_range"],
            &sheet["cells"],
            &sheet["comments"]
        ),
        (&json!("chartsheet"), &Value::Null, &json!([]), &json!([]))
    );
    assert_eq!(stdout(&["xlsx", "comments", chart]), "");
    // inspect lists it, with no used range.
    let record: Value =
        serde_json::from_str(&stdout(&["xlsx", "inspect", "--json", chart])).unwrap();
    assert_eq!(
        (
            &record["sheets"][0]["kind"],
            &record["sheets"][0]["used_range"]
        ),
        (&json!("chartsheet"), &Value::Null)
    );
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn grid_prints_widths_heights_and_the_rows_a_filter_hides() {
    let budget = corpus("excel/budget.xlsx");
    let budget = budget.to_str().unwrap();
    let record: Value =
        serde_json::from_str(&stdout(&["xlsx", "grid", "--json", "--sheet", "1", budget])).unwrap();
    let sheet = &record["sheets"][0];
    assert_eq!(sheet["format"]["default_row_height"], json!(15.0));
    assert_eq!(sheet["columns"][0]["first"], "A");
    assert_eq!(sheet["columns"][0]["width"], json!(24.0));
    assert_eq!(sheet["columns"][1]["last"], "F");
    let rows = sheet["rows"].as_array().unwrap();
    assert_eq!(
        (
            &rows[0]["row"],
            &rows[0]["height"],
            &rows[0]["custom_height"]
        ),
        (&json!(1), &json!(30.0), &json!(true))
    );
    let hidden: Vec<(i64, &str)> = rows
        .iter()
        .filter(|row| row["hidden"] == true)
        .map(|row| {
            (
                row["row"].as_i64().unwrap(),
                row["hidden_by"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        hidden,
        [(6, "filter"), (7, "filter"), (8, "filter"), (10, "filter")]
    );
    let text = stdout(&["xlsx", "grid", "--sheet", "1", budget]);
    assert!(text.contains("  column A\twidth 24\t\n"), "{text}");
    assert!(
        text.contains("  row 6\theight default\thidden by filter\n"),
        "{text}"
    );
}

#[test]
fn cells_lists_the_styled_cells_with_no_value_only_with_styled() {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-xlsx-styled-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let map = path("edits.json");
    std::fs::write(
        &map,
        json!([
            {"cell": "A1", "value": "Name"},
            {"range": "A2:B3", "style": {"border": "thin", "fill": "F2F2F2"}},
            {"merge": "A2:B3"},
        ])
        .to_string(),
    )
    .unwrap();
    let (blank, table) = (path("blank.xlsx"), path("table.xlsx"));
    oxoffice(&["xlsx", "new", "-o", &blank]);
    oxoffice(&["xlsx", "edit", &blank, "--map", &map, "-o", &table]);
    assert_eq!(stdout(&["xlsx", "cells", &table, "A1:Z50"]), "A1\tName\n");
    assert_eq!(
        stdout(&["xlsx", "cells", "--styled", &table, "A1:Z50"]),
        "A1\tName\nA2\t\nB2\t\nA3\t\nB3\t\n"
    );
    // Whole columns are clipped to the used range that holds them.
    let record: Value = serde_json::from_str(&stdout(&[
        "xlsx", "cells", "--styled", "--json", &table, "B:B",
    ]))
    .unwrap();
    let cells = record["cells"].as_array().unwrap();
    assert_eq!(
        (
            cells.len(),
            &cells[0]["ref"],
            &cells[0]["style"]["border"]["left"]["style"]
        ),
        (2, &json!("B2"), &json!("thin"))
    );
    // The merge over the empty body meets the rectangle that holds it, not
    // the one clipped to the values.
    let plain: Value =
        serde_json::from_str(&stdout(&["xlsx", "cells", "--json", &table, "B:B"])).unwrap();
    assert_eq!(
        (&record["merged"], &plain["merged"]),
        (&json!(["A2:B3"]), &json!([]))
    );
    let record: Value =
        serde_json::from_str(&stdout(&["xlsx", "inspect", "--json", &table])).unwrap();
    let sheet = &record["sheets"][0];
    assert_eq!(
        (&sheet["used_range"], &sheet["used_range_including_styled"]),
        (&json!("A1"), &json!("A1:B3"))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A workbook made by `new` and one edit map, in a directory of its own.
fn edited_workbook(name: &str, map: Value) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (book, edited, map_path) = (dir.join("b.xlsx"), dir.join("e.xlsx"), dir.join("m.json"));
    oxoffice(&[
        "xlsx",
        "new",
        "--sheet",
        "Data",
        "-o",
        book.to_str().unwrap(),
    ]);
    std::fs::write(&map_path, map.to_string()).unwrap();
    oxoffice(&[
        "xlsx",
        "edit",
        book.to_str().unwrap(),
        "--map",
        map_path.to_str().unwrap(),
        "-o",
        edited.to_str().unwrap(),
    ]);
    edited
}

#[test]
fn compact_cells_keep_what_says_something_one_cell_a_line_and_the_style_writes_back() {
    let style = json!({
        "bold": true, "fill": "FFE699", "border": "thin", "border_color": "808080",
        "number_format": "0.00", "horizontal": "center", "font_color": "C00000",
    });
    let book = edited_workbook(
        "compact",
        json!([
            {"cell": "A1", "value": 0},
            {"cell": "B1", "value": false},
            {"cell": "A2", "formula": "A1+1"},
            {"range": "A1:B1", "style": style},
            {"range": "A3", "style": {"italic": true}},
            // The style an edit map entry takes is the record the compact cell says.
            {"range": "C1", "style": style},
            {"copy_style": "A1:B1", "to": "A5:D6"},
        ]),
    );
    let book = book.to_str().unwrap();
    let compact = stdout(&[
        "xlsx",
        "cells",
        book,
        "A1:D6",
        "--json",
        "--compact",
        "--styled",
    ]);
    // One cell a line inside the envelope.
    assert!(
        compact.starts_with("{\n  \"cells\": [\n    {\"ref\":\"A1\""),
        "{compact}"
    );
    assert_eq!(
        compact
            .lines()
            .filter(|line| line.starts_with("    {"))
            .count(),
        13
    );
    assert!(
        !compact.contains("null") && !compact.contains("\"stale\":false"),
        "{compact}"
    );
    let record: Value = serde_json::from_str(&compact).unwrap();
    let cell = |reference: &str| {
        record["cells"]
            .as_array()
            .unwrap()
            .iter()
            .find(|cell| cell["ref"] == reference)
            .unwrap()
            .clone()
    };
    // 0 and false are values.
    assert_eq!(
        (cell("A1")["value"].clone(), cell("B1")["value"].clone()),
        (json!(0.0), json!(false))
    );
    // A formula keeps its formula, an empty cell its type and its text only.
    assert_eq!(cell("A2")["formula"], "A1+1");
    assert_eq!(
        cell("A3").as_object().unwrap().keys().collect::<Vec<_>>(),
        ["ref", "style", "text", "type"]
    );
    // The compact style is what the full one says, flat.
    let full: Value =
        serde_json::from_str(&stdout(&["xlsx", "cells", book, "A1", "--json"])).unwrap();
    assert_eq!(full["cells"][0]["style"]["font"]["bold"], true);
    assert_eq!(
        full["cells"][0]["style"]["fill"]["foreground"]["rgb"],
        "FFE699"
    );
    let flat = &cell("A1")["style"];
    assert_eq!(
        (&flat["bold"], &flat["fill"], &flat["border"]),
        (&json!(true), &json!("FFE699"), &json!("thin"))
    );
    // It writes back: C1 was written from the edit map's keys, and says the same as A1.
    assert_eq!(cell("C1")["style"], cell("A1")["style"]);
    // The copy of a range tiled A1:B1 over A5:D6.
    for (target, source) in [("A5", "A1"), ("B6", "B1"), ("C5", "A1"), ("D6", "B1")] {
        assert_eq!(cell(target)["style"], cell(source)["style"], "{target}");
    }
}

#[test]
fn compact_goes_with_json_only() {
    let output = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args(["xlsx", "cells", "no.xlsx", "A1", "--compact"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--json"));
}
