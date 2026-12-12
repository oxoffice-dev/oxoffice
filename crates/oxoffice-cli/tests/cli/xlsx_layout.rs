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

#[test]
fn columns_autofit_writes_the_width_the_cells_need_and_says_it() {
    let dir =
        std::env::temp_dir().join(format!("oxoffice-cli-xlsx-autofit-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let (start, set, fitted) = (path("a.xlsx"), path("b.xlsx"), path("c.xlsx"));
    run(&["new", "-o", &start]);
    run(&["set", &start, "A1", "00000000000000000000", "-o", &set]);
    let output = run(&[
        "columns", &set, "A:B", "autofit", "--min", "5", "-o", &fitted,
    ]);
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("A 20"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let grid: Value = serde_json::from_slice(&run(&["grid", "--json", &fitted]).stdout).unwrap();
    assert!(grid["sheets"][0]["columns"][0]["width"].as_f64().unwrap() > 20.0);
}

#[test]
fn columns_width_counts_the_digit_of_the_normal_font() {
    use std::io::{Read, Write};

    let dir = std::env::temp_dir().join(format!("oxoffice-cli-xlsx-digit-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let (start, arial, sized) = (path("a.xlsx"), path("b.xlsx"), path("c.xlsx"));
    run(&["new", "-o", &start]);
    // The new workbook with Arial 12 as its Normal font: a 9-pixel digit, not 7.
    let mut source = zip::ZipArchive::new(fs::File::open(&start).unwrap()).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for index in 0..source.len() {
        let mut entry = source.by_index(index).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        if name == "xl/styles.xml" {
            data = String::from_utf8(data)
                .unwrap()
                .replace(
                    r#"<sz val="11"/><color theme="1"/><name val="Calibri"/>"#,
                    r#"<sz val="12"/><color theme="1"/><name val="Arial"/>"#,
                )
                .into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(&data).unwrap();
    }
    fs::write(&arial, out.finish().unwrap().into_inner()).unwrap();
    run(&["columns", &arial, "A", "width", "10", "-o", &sized]);
    let grid: Value = serde_json::from_slice(&run(&["grid", "--json", &sized]).stdout).unwrap();
    let column = &grid["sheets"][0]["columns"][0];
    assert_eq!(column["stored_width"], 10.5546875);
    assert_eq!(column["width"], 10.0);
}

mod system {
    use super::*;

    #[test]
    fn rows_autofit_gives_a_wrapped_row_its_height() {
        let dir =
            std::env::temp_dir().join(format!("oxoffice-cli-xlsx-rowfit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
        let (start, set, fitted) = (path("a.xlsx"), path("b.xlsx"), path("c.xlsx"));
        run(&["new", "-o", &start]);
        run(&["set", &start, "A1", "a\nb\nc", "-o", &set]);
        let map = path("map.json");
        fs::write(&map, r#"[{"range": "A1", "style": {"wrap_text": true}}]"#).unwrap();
        run(&["edit", &set, "--map", &map, "-o", &start, "--force"]);
        let output = run(&["rows", &start, "1:2", "autofit", "-o", &fitted]);
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("1 47.25"),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        // The same fit as an entry of `edit`, which was built and never applied.
        fs::write(&map, r#"[{"rows": "1:2", "autofit": true}]"#).unwrap();
        let output = run(&["edit", &start, "--map", &map, "-o", &fitted, "--force"]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let grid: Value =
            serde_json::from_slice(&run(&["grid", "--json", &fitted]).stdout).unwrap();
        assert_eq!(grid["sheets"][0]["rows"][0]["height"], 47.25);
    }
}
