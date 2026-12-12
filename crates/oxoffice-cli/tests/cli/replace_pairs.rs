//! `oxoffice docx replace` and `oxoffice pptx replace` refuse a pair that
//! matches nothing unless the caller says none is expected, and number the
//! pairs of their errors from 1.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn scratch(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("oxoffice-cli-pairs-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch folder");
    dir
}

/// The two families with a file whose text holds "Hello" and no "Nowhere".
fn inputs(dir: &Path) -> [(&'static str, PathBuf); 2] {
    let mut doc = oxoffice_docx::Document::new();
    doc.add_paragraph("Hello world");
    let docx = dir.join("in.docx");
    doc.save(&docx).unwrap();
    let pptx = dir.join("in.pptx");
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files/powerpoint/deck.pptx"),
        &pptx,
    )
    .unwrap();
    [("docx", docx), ("pptx", pptx)]
}

fn replace(family: &str, input: &Path, extra: &[&str], output: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args([family, "replace"])
        .arg(input)
        .args(extra)
        .arg("-o")
        .arg(output)
        .output()
        .expect("oxoffice runs")
}

fn text(family: &str, input: &Path) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args([family, "text"])
        .arg(input)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn a_pair_that_matches_nothing_is_refused_unless_zero_is_expected() {
    let dir = scratch("zero");
    for (family, input) in inputs(&dir) {
        let output = dir.join(format!("out-{family}"));
        let refused = replace(family, &input, &["-p", "Nowhere-text", "-v", "x"], &output);
        let message = String::from_utf8_lossy(&refused.stderr);
        assert!(!refused.status.success(), "{family}");
        assert!(
            message.contains("pair 1: no replacements found for \"Nowhere-text\""),
            "{family}: {message}"
        );
        assert!(!output.exists(), "{family}: nothing is written");

        let allowed = replace(
            family,
            &input,
            &["-p", "Nowhere-text", "-v", "x", "--expect", "0"],
            &output,
        );
        assert!(
            allowed.status.success(),
            "{family}: {}",
            String::from_utf8_lossy(&allowed.stderr)
        );
        assert!(!text(family, &output).is_empty(), "{family}");
    }
}

mod system {
    use super::*;

    #[test]
    fn the_pairs_of_a_map_error_count_from_one() {
        let dir = scratch("number");
        for (family, input) in inputs(&dir) {
            let map = dir.join(format!("{family}.json"));
            // The first pair expects zero (always met), the second matches nothing.
            fs::write(
                &map,
                r#"[{"placeholder": "Nowhere-one", "value": "x", "expect": 0},
                {"placeholder": "Nowhere-two", "value": "y"}]"#,
            )
            .unwrap();
            let output = dir.join(format!("out-{family}"));
            let refused = replace(family, &input, &["--map", map.to_str().unwrap()], &output);
            let message = String::from_utf8_lossy(&refused.stderr);
            assert!(
                message.contains("pair 2: no replacements found for \"Nowhere-two\""),
                "{family}: {message}"
            );
            // The hint is the one a map takes: --expect conflicts with --map.
            if family == "docx" {
                assert!(
                    message.contains("\"expect\": 0 in the map") && !message.contains("--expect"),
                    "{message}"
                );
            }

            fs::write(
                &map,
                r#"[{"placeholder": "Nowhere-one", "value": "x", "expect": 0},
                {"placeholder": "Nowhere-two", "value": "y", "expect": 3}]"#,
            )
            .unwrap();
            let refused = replace(family, &input, &["--map", map.to_str().unwrap()], &output);
            let message = String::from_utf8_lossy(&refused.stderr);
            assert!(
                message.contains("pair 2: expected 3 replacement(s) of \"Nowhere-two\""),
                "{family}: {message}"
            );

            fs::write(&map, r#"[{"placeholder": "a", "value": "x"}, 5]"#).unwrap();
            let refused = replace(family, &input, &["--map", map.to_str().unwrap()], &output);
            let message = String::from_utf8_lossy(&refused.stderr);
            assert!(
                message.contains("pair 2 is not an object"),
                "{family}: {message}"
            );
        }
    }
}
