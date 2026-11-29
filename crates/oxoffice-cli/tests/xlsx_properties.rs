//! Document properties from the command line: set, typed and removed by the
//! edit map, read in `inspect --json`; a refusal writes nothing.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::{Value, json};

fn oxoffice(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .arg("xlsx")
        .args(args)
        .output()
        .expect("oxoffice runs")
}

fn inspect(path: &str) -> Value {
    let output = oxoffice(&["inspect", path, "--json"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

/// `map` applied to `book`, written to `out`.
fn edit(book: &str, map: &str, out: &str, dir: &Path) -> Output {
    let file = dir.join("map.json");
    fs::write(&file, map).unwrap();
    oxoffice(&["edit", book, "--map", file.to_str().unwrap(), "-o", out])
}

#[test]
fn properties_are_set_typed_read_and_removed_from_the_edit_map() {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-xlsx-props-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let (book, edited, again) = (path("book.xlsx"), path("edited.xlsx"), path("again.xlsx"));
    assert!(
        oxoffice(&["new", "--sheet", "Data", "-o", &book])
            .status
            .success()
    );

    let set = r#"[
      {"core_properties": {"title": "Q3", "author": "Ada", "keywords": "budget", "modified": "2026-12-01 10:30"}},
      {"app_properties": {"company": "Acme", "manager": "Grace"}},
      {"custom_property": "Project", "value": "Falcon"},
      {"custom_property": "Revision", "value": 3},
      {"custom_property": "Due", "date": "2026-12-01"}
    ]"#;
    let run = edit(&book, set, &edited, &dir);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let record = inspect(&edited);
    let metadata = &record["metadata"];
    assert_eq!(
        (
            &metadata["title"],
            &metadata["creator"],
            &metadata["keywords"],
            &metadata["subject"]
        ),
        (&json!("Q3"), &json!("Ada"), &json!("budget"), &Value::Null)
    );
    assert_eq!(metadata["modified"], "2026-12-01T10:30:00Z");
    assert_eq!(record["app_properties"]["company"], "Acme");
    assert_eq!(record["app_properties"]["manager"], "Grace");
    // Each new property takes the first free pid, from 2.
    let expected = json!([
        {"name": "Project", "type": "text", "value": "Falcon", "pid": 2},
        {"name": "Revision", "type": "integer", "value": 3, "pid": 3},
        {"name": "Due", "type": "date", "value": "2026-12-01T00:00:00Z", "pid": 4},
    ]);
    assert_eq!(record["custom_properties"], expected);

    let remove = r#"[{"core_properties": {"title": null}}, {"remove_custom_property": "Project"}, {"remove_custom_property": "Nothing"}]"#;
    assert!(edit(&edited, remove, &again, &dir).status.success());
    let record = inspect(&again);
    assert_eq!(record["metadata"]["title"], Value::Null);
    assert_eq!(record["custom_properties"].as_array().unwrap().len(), 2);

    let refusals = [
        r#"[{"core_properties": {"modified": "yesterday"}}]"#,
        r#"[{"sheet": 1, "core_properties": {"title": "x"}}]"#,
        r#"[{"custom_property": "N", "value": 3000000000}]"#,
        r#"[{"custom_property": "N"}]"#,
    ];
    let refused = path("refused.xlsx");
    for refusal in refusals {
        let run = edit(&book, refusal, &refused, &dir);
        assert!(!run.status.success(), "{refusal}");
        assert!(
            String::from_utf8_lossy(&run.stderr).contains("entry 0"),
            "{refusal}"
        );
        assert!(!Path::new(&refused).exists(), "{refusal}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// A change of the sheet list rewrites the application part (Excel's lists of
/// sheet names go); an application property set after it is still written.
#[test]
fn an_application_property_is_set_after_a_sheet_is_added() {
    let dir = std::env::temp_dir().join(format!(
        "oxoffice-cli-xlsx-props-sheet-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let book =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files/excel/budget.xlsx");
    let out = dir.join("out.xlsx").to_str().unwrap().to_owned();
    let map = r#"[{"app_properties": {"company": "A"}}, {"add_sheet": "Extra"}, {"app_properties": {"manager": "B"}}]"#;
    let run = edit(book.to_str().unwrap(), map, &out, &dir);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let app = &inspect(&out)["app_properties"];
    assert_eq!(
        (&app["company"], &app["manager"]),
        (&json!("A"), &json!("B"))
    );
    let _ = fs::remove_dir_all(&dir);
}
