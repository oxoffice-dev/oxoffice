//! Document properties from the command line: set, typed and removed by the
//! edit map, read in `inspect --json`; a refusal writes nothing.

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

fn inspect(path: &str) -> Value {
    let output = oxoffice(&["inspect", path, "--json"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn properties_are_set_typed_read_and_removed_from_the_edit_map() {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-xlsx-props-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let (book, edited, again, map) = (
        path("book.xlsx"),
        path("edited.xlsx"),
        path("again.xlsx"),
        path("e.json"),
    );
    assert!(
        oxoffice(&["new", "--sheet", "Data", "-o", &book])
            .status
            .success()
    );

    fs::write(
        &map,
        r#"[
          {"core_properties": {"title": "Q3", "author": "Ada", "keywords": "budget", "modified": "2026-12-01 10:30"}},
          {"app_properties": {"company": "Acme", "manager": "Grace"}},
          {"custom_property": "Project", "value": "Falcon"},
          {"custom_property": "Budget", "value": 12.5},
          {"custom_property": "Revision", "value": 3},
          {"custom_property": "Approved", "value": true},
          {"custom_property": "Due", "date": "2026-12-01"}
        ]"#,
    )
    .unwrap();
    let run = oxoffice(&["edit", &book, "--map", &map, "-o", &edited]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let record = inspect(&edited);
    let metadata = &record["metadata"];
    assert_eq!(metadata["title"], "Q3");
    assert_eq!(metadata["creator"], "Ada");
    assert_eq!(metadata["keywords"], "budget");
    assert_eq!(metadata["modified"], "2026-12-01T10:30:00Z");
    assert_eq!(metadata["subject"], Value::Null);
    assert_eq!(record["app_properties"]["company"], "Acme");
    assert_eq!(record["app_properties"]["manager"], "Grace");
    let custom: Vec<(String, String, Value)> = record["custom_properties"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["name"].as_str().unwrap().into(),
                p["type"].as_str().unwrap().into(),
                p["value"].clone(),
            )
        })
        .collect();
    let expected = [
        ("Project", "text", Value::from("Falcon")),
        ("Budget", "number", Value::from(12.5)),
        ("Revision", "integer", Value::from(3)),
        ("Approved", "boolean", Value::from(true)),
        ("Due", "date", Value::from("2026-12-01T00:00:00Z")),
    ];
    assert_eq!(custom.len(), expected.len());
    for ((name, kind, value), (want_name, want_kind, want_value)) in custom.iter().zip(expected) {
        assert_eq!(
            (name.as_str(), kind.as_str(), value),
            (want_name, want_kind, &want_value)
        );
    }

    fs::write(
        &map,
        r#"[{"core_properties": {"title": null, "creator": "Grace"}}, {"remove_custom_property": "Project"}, {"remove_custom_property": "Nothing"}]"#,
    )
    .unwrap();
    assert!(
        oxoffice(&["edit", &edited, "--map", &map, "-o", &again])
            .status
            .success()
    );
    let record = inspect(&again);
    assert_eq!(record["metadata"]["title"], Value::Null);
    assert_eq!(record["metadata"]["creator"], "Grace");
    assert_eq!(record["custom_properties"].as_array().unwrap().len(), 4);

    let refusals = [
        r#"[{"core_properties": {"colour": "red"}}]"#,
        r#"[{"core_properties": {"modified": "yesterday"}}]"#,
        r#"[{"sheet": 1, "core_properties": {"title": "x"}}]"#,
        r#"[{"app_properties": {"pages": "3"}}]"#,
        r#"[{"custom_property": "N", "value": 3000000000}]"#,
        r#"[{"custom_property": "N"}]"#,
    ];
    let refused = path("refused.xlsx");
    for refusal in refusals {
        fs::write(&map, refusal).unwrap();
        let run = oxoffice(&["edit", &book, "--map", &map, "-o", &refused]);
        assert!(!run.status.success(), "{refusal}");
        assert!(
            String::from_utf8_lossy(&run.stderr).contains("entry 0"),
            "{refusal}"
        );
        assert!(!std::path::Path::new(&refused).exists(), "{refusal}");
    }
    let _ = fs::remove_dir_all(&dir);
}
