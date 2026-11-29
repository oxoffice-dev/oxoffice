//! Hyperlinks from the command line: set and removed by the edit map, read
//! in `cells --json` and `inspect --json`; a refusal writes nothing.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::Value;

fn oxoffice(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .arg("xlsx")
        .args(args)
        .output()
        .expect("oxoffice runs")
}

fn json_of(args: &[&str]) -> Value {
    let output = oxoffice(args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn links_are_set_read_and_removed_from_the_edit_map() {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("oxoffice-cli-xlsx-links-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let (book, edited, map) = (
        dir.join("book.xlsx"),
        dir.join("edited.xlsx"),
        dir.join("e.json"),
    );
    let (book_arg, edited_arg, map_arg) = (
        book.to_str().unwrap(),
        edited.to_str().unwrap(),
        map.to_str().unwrap(),
    );
    assert!(
        oxoffice(&["new", "--sheet", "Data", "-o", book_arg])
            .status
            .success()
    );
    fs::write(
        &map,
        r#"[
          {"cell": "A1", "value": "Ann"}, {"cell": "B1", "value": "ann@example.org"},
          {"hyperlink": "B1", "target": "mailto:ann@example.org", "tooltip": "Write"},
          {"hyperlink": "A1:A2", "location": "Data!C3", "display": "Ann"},
          {"hyperlink": "C1", "location": "Data!C3"},
          {"remove_hyperlink": "C1"}
        ]"#,
    )
    .unwrap();
    let run = oxoffice(&["edit", book_arg, "--map", map_arg, "-o", edited_arg]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );

    let cells = json_of(&["cells", edited_arg, "A1:B1", "--json"]);
    assert_eq!(cells["cells"][0]["hyperlink"]["location"], "Data!C3");
    assert_eq!(cells["cells"][0]["hyperlink"]["range"], "A1:A2");
    assert_eq!(
        cells["cells"][1]["hyperlink"]["target"],
        "mailto:ann@example.org"
    );
    assert_eq!(cells["cells"][1]["hyperlink"]["tooltip"], "Write");
    let inspect = json_of(&["inspect", "--json", edited_arg]);
    assert_eq!(
        inspect["sheets"][0]["objects"]["hyperlinks"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // A refused entry is named, and nothing is written.
    let refused = dir.join("refused.xlsx");
    fs::write(&map, r#"[{"hyperlink": "A1", "location": "Nowhere!A1"}]"#).unwrap();
    let run = oxoffice(&[
        "edit",
        book_arg,
        "--map",
        map_arg,
        "-o",
        refused.to_str().unwrap(),
    ]);
    assert!(!run.status.success());
    assert!(String::from_utf8_lossy(&run.stderr).contains("not a sheet of the workbook"));
    assert!(!refused.exists());
    fs::remove_dir_all(&dir).ok();
}
