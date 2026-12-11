//! Rich text from the command line: written by the edit map, read as `runs`
//! in `cells --json` (only on a rich cell); a refusal writes nothing.

use std::fs;
use std::process::{Command, Output};

use serde_json::Value;

fn oxoffice(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .arg("xlsx")
        .args(args)
        .output()
        .expect("oxoffice runs")
}

#[test]
fn rich_text_is_written_by_the_edit_map_and_read_as_runs_on_a_rich_cell_only() {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-xlsx-rich-{}", std::process::id()));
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
          {"cell": "A1", "rich_text": ["plain ", {"text": "bold red", "bold": true, "font_color": "C00000", "underline": "double", "font_size": 12, "family": 2, "charset": 134, "scheme": "minor"}]},
          {"cell": "A2", "value": "plain"}
        ]"#,
    )
    .unwrap();
    let run = oxoffice(&["edit", book_arg, "--map", map_arg, "-o", edited_arg]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let output = oxoffice(&["cells", edited_arg, "A1:A2", "--json"]);
    let cells: Value = serde_json::from_slice(&output.stdout).unwrap();
    let runs = &cells["cells"][0]["runs"];
    assert_eq!(cells["cells"][0]["value"], "plain bold red");
    assert_eq!(runs[0]["text"], "plain ");
    assert_eq!(runs[0]["font"]["bold"], false);
    assert_eq!(runs[1]["text"], "bold red");
    assert_eq!(runs[1]["font"]["bold"], true);
    assert_eq!(runs[1]["font"]["underline"], "double");
    assert_eq!(runs[1]["font"]["size"], 12.0);
    assert_eq!(runs[1]["font"]["color"]["rgb"], "C00000");
    assert_eq!(
        (&runs[1]["family"], &runs[1]["scheme"]),
        (&Value::from(2), &Value::from("minor"))
    );
    assert_eq!(runs[1]["charset"], 134);
    assert!(runs[0]["family"].is_null() && runs[0]["charset"].is_null());
    assert!(cells["cells"][1].get("runs").is_none());

    // Compact: a run is flat, under the keys of a rich_text entry's run.
    let compact = oxoffice(&["cells", edited_arg, "A1:A2", "--json", "--compact"]);
    let compact: Value = serde_json::from_slice(&compact.stdout).unwrap();
    assert_eq!(
        compact["cells"][0]["runs"],
        serde_json::json!([
            {"text": "plain "},
            {"text": "bold red", "bold": true, "font_color": "C00000", "underline": "double",
             "font_size": 12.0, "family": 2, "charset": 134, "scheme": "minor"},
        ])
    );

    // A run that is not one is refused, naming the entry, and nothing is written.
    fs::write(&map, r#"[{"cell": "A1", "rich_text": [{"bold": true}]}]"#).unwrap();
    let again = dir.join("again.xlsx");
    let refused = oxoffice(&[
        "edit",
        book_arg,
        "--map",
        map_arg,
        "-o",
        again.to_str().unwrap(),
    ]);
    assert!(!refused.status.success());
    let message = String::from_utf8_lossy(&refused.stderr);
    assert!(
        message.contains("entry 0") && message.contains("its text"),
        "{message}"
    );
    assert!(!again.exists());
}
