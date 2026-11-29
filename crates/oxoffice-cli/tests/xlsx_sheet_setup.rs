//! `oxoffice xlsx edit` gives a sheet its grid lines, its tab colour and its
//! page setup, and `inspect --json` reads them back.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::{Value, json};

fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-xlsx-setup-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch folder");
    dir
}

fn oxoffice(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .arg("xlsx")
        .args(args)
        .output()
        .expect("oxoffice runs")
}

#[test]
fn edit_sets_the_view_and_the_page_setup_and_inspect_reads_them_back() {
    let dir = scratch();
    let (source, map, out) = (
        dir.join("source.xlsx"),
        dir.join("map.json"),
        dir.join("out.xlsx"),
    );
    let path = |path: &PathBuf| path.to_str().unwrap().to_owned();
    assert!(
        oxoffice(&[
            "new",
            "--sheet",
            "Data",
            "--sheet",
            "Other",
            "-o",
            &path(&source)
        ])
        .status
        .success()
    );
    let edit = |edits: Value| {
        fs::write(&map, edits.to_string()).unwrap();
        oxoffice(&[
            "edit",
            &path(&source),
            "--map",
            &path(&map),
            "-o",
            &path(&out),
            "--force",
        ])
    };

    let output = edit(json!([
        {"sheet": "Data", "show_gridlines": false},
        {"tab_color": "#1F77B4"},
        {"page_setup": {"paper_size": 9, "orientation": "landscape", "fit_to_width": 1, "fit_to_height": 0}},
        {"sheet": "Other", "page_setup": {"scale": 80}},
    ]));
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let inspected = oxoffice(&["inspect", "--json", &path(&out)]);
    let record: Value = serde_json::from_slice(&inspected.stdout).unwrap();
    let sheets = &record["sheets"];
    let read = |sheet: usize| {
        let setup = &sheets[sheet]["page_setup"];
        (
            sheets[sheet]["show_gridlines"].clone(),
            sheets[sheet]["tab_color"].clone(),
            json!([
                setup["paper_size"],
                setup["orientation"],
                setup["scale"],
                setup["fit_to_page"],
                setup["fit_to_width"],
                setup["fit_to_height"]
            ]),
        )
    };
    assert_eq!(
        read(0),
        (
            json!(false),
            json!("1F77B4"),
            json!([9, "landscape", 100, true, 1, 0])
        )
    );
    assert_eq!(
        read(1),
        (
            json!(true),
            json!(null),
            json!([1, "default", 80, false, 1, 1])
        )
    );

    // A refusal names the entry, counted from 0, and writes nothing.
    fs::remove_file(&out).unwrap();
    for (edits, message) in [
        (
            json!([{"tab_color": "red"}]),
            "entry 0: tab_color is a colour of six hex digits",
        ),
        (
            json!([{"show_gridlines": true}, {"page_setup": {"scale": 5}}]),
            "entry 1: scale is a percent from 10 to 400",
        ),
        (
            json!([{"page_setup": {"scale": 80, "fit_to_width": 1}}]),
            "entry 0: a sheet is scaled (scale) or fitted",
        ),
        (
            json!([{"page_setup": {"colour": 1}}]),
            "entry 0: colour does not go with page_setup",
        ),
    ] {
        let output = edit(edits.clone());
        assert_eq!(output.status.code(), Some(1), "{edits}");
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(message), "{edits}: {error}");
        assert!(!out.exists(), "{edits}");
    }
    let _ = fs::remove_dir_all(&dir);
}
