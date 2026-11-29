//! `oxoffice xlsx edit` gives a sheet its grid lines, its tab colour and its page setup, and `inspect --json` reads
//! them back.

use std::fs;
use std::process::{Command, Output};

use serde_json::{Value, json};

fn oxoffice(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .arg("xlsx")
        .args(args)
        .output()
        .expect("oxoffice runs")
}

#[test]
fn edit_sets_the_view_and_the_page_setup_and_inspect_reads_them_back() {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-xlsx-setup-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let (source, map, out) = (path("source.xlsx"), path("map.json"), path("out.xlsx"));
    assert!(oxoffice(&["new", "-o", &source]).status.success());
    let edit = |edits: Value| {
        fs::write(&map, edits.to_string()).unwrap();
        oxoffice(&["edit", &source, "--map", &map, "-o", &out, "--force"])
    };

    let page =
        json!({"paper_size": 9, "orientation": "landscape", "fit_to_width": 1, "fit_to_height": 0});
    let output =
        edit(json!([{"show_gridlines": false}, {"tab_color": "#1F77B4"}, {"page_setup": page}]));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let record: Value =
        serde_json::from_slice(&oxoffice(&["inspect", "--json", &out]).stdout).unwrap();
    let sheet = &record["sheets"][0];
    let setup = &sheet["page_setup"];
    assert_eq!(
        (&sheet["show_gridlines"], &sheet["tab_color"]),
        (&json!(false), &json!("1F77B4"))
    );
    assert_eq!(
        (
            &setup["paper_size"],
            &setup["orientation"],
            &setup["fit_to_page"],
            &setup["fit_to_width"],
            &setup["fit_to_height"]
        ),
        (
            &json!(9),
            &json!("landscape"),
            &json!(true),
            &json!(1),
            &json!(0)
        )
    );

    // A refusal names the entry, counted from 0, and writes nothing.
    fs::remove_file(&out).unwrap();
    let output = edit(json!([{"show_gridlines": true}, {"page_setup": {"scale": 5}}]));
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("entry 1: scale is a percent from 10 to 400"),
        "{error}"
    );
    assert!(!dir.join("out.xlsx").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn edit_sets_headers_the_print_area_and_titles_and_the_active_sheet_and_names_a_refused_entry() {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-xlsx-print-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let (source, map, out) = (path("source.xlsx"), path("map.json"), path("out.xlsx"));
    assert!(oxoffice(&["new", "-o", &source]).status.success());
    let edit = |edits: Value| {
        fs::write(&map, edits.to_string()).unwrap();
        oxoffice(&["edit", &source, "--map", &map, "-o", &out, "--force"])
    };

    let output = edit(json!([
        {"add_sheet": "Summary"},
        {"page_setup": {"odd_header": "&CReport", "different_first": true}},
        {"print_area": ["A1:B10", "D1:E10"]},
        {"print_titles": {"rows": "1:1", "columns": "A:A"}},
        {"active_sheet": "Summary"},
    ]));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let record: Value =
        serde_json::from_slice(&oxoffice(&["inspect", "--json", &out]).stdout).unwrap();
    let setup = &record["sheets"][1]["page_setup"];
    assert_eq!(
        [
            &record["active_sheet"],
            &setup["header_footer"]["odd_header"],
            &setup["header_footer"]["different_first"],
            &setup["print_area"],
            &setup["print_titles"],
        ],
        [
            &json!("Summary"),
            &json!("&CReport"),
            &json!(true),
            &json!("Summary!$A$1:$B$10,Summary!$D$1:$E$10"),
            &json!("Summary!$A:$A,Summary!$1:$1"),
        ]
    );

    // A refusal names the entry, counted from 0, and writes nothing.
    fs::remove_file(&out).unwrap();
    let hidden = json!([
        {"add_sheet": "B"},
        {"sheet_state": "B", "state": "hidden"},
        {"active_sheet": "B"},
    ]);
    let output = edit(hidden);
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("entry 2: the sheet \"B\" is hidden"),
        "{error}"
    );
    assert!(!dir.join("out.xlsx").exists());
    let _ = fs::remove_dir_all(&dir);
}
