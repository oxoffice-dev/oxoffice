//! `oxoffice xlsx merge`, `rows`, `columns`, `outline` and `panes` write the
//! layout of a sheet, and `grid --json` reads it back.

use std::fs;
use std::process::Command;

use serde_json::Value;

fn oxoffice(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .arg("xlsx")
        .args(args)
        .output()
        .expect("oxoffice runs")
}

fn run(args: &[&str]) -> std::process::Output {
    let output = oxoffice(args);
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

#[test]
fn layout_commands_write_a_copy_that_grid_reads_back() {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-xlsx-layout-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let (start, set, merged, rows, panes) = (
        path("a.xlsx"),
        path("b.xlsx"),
        path("c.xlsx"),
        path("d.xlsx"),
        path("e.xlsx"),
    );
    run(&["new", "-o", &start]);
    run(&["set", &start, "A1", "x", "-o", &set]);
    run(&["set", &set, "B1", "lost", "-o", &start, "--force"]);

    let output = run(&["merge", &start, "A1:C1", "-o", &merged]);
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("1 cells lost their values (B1)"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    run(&["rows", &merged, "3:5", "group", "-o", &rows]);
    run(&["rows", &rows, "3:5", "collapse", "-o", &panes, "--force"]);
    run(&["columns", &panes, "C", "hide", "-o", &start, "--force"]);
    run(&["panes", &start, "split", "60", "30", "-o", &set, "--force"]);

    let grid: Value = serde_json::from_slice(&run(&["grid", "--json", &set]).stdout).unwrap();
    let sheet = &grid["sheets"][0];
    assert_eq!(sheet["panes"]["type"], "split");
    assert_eq!(sheet["format"]["outline_level_row"], 1);
    assert_eq!(sheet["columns"][0]["hidden"], true);
    let hidden: Vec<_> = sheet["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["hidden"] == true)
        .map(|row| row["row"].as_u64().unwrap())
        .collect();
    assert_eq!(hidden, [3, 4, 5]);

    let refused = oxoffice(&["rows", &set, "3:5", "frobnicate", "-o", &path("f.xlsx")]);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("not an action of rows"));
}
