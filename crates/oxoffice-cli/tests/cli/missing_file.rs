//! A file that is not there is named by the path as given, in every format.

use std::process::Command;

/// A copy of a corpus file in a scratch folder of its own.
fn copy_of(corpus: &str, scratch: &str) -> std::path::PathBuf {
    let dir =
        std::env::temp_dir().join(format!("oxoffice-missing-{scratch}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("scratch folder");
    let path = dir.join(std::path::Path::new(corpus).file_name().unwrap());
    std::fs::copy(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/corpus/files")
            .join(corpus),
        &path,
    )
    .expect("copy of a corpus file");
    path
}

mod system {
    use super::*;

    #[test]
    fn a_missing_input_is_named_by_the_path_as_given() {
        for (format, command, path) in [
            ("docx", "validate", "missing/never.docx"),
            ("pptx", "text", "missing/never.pptx"),
            ("xlsx", "text", "missing/never.xlsx"),
        ] {
            let output = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
                .args([format, command, path])
                .output()
                .expect("the CLI runs");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(!output.status.success(), "{format}");
            assert!(
                stderr.contains(&format!("Error: {path}: "))
                    && (stderr.contains("No such file") || stderr.contains("cannot find")),
                "{format}: {stderr}"
            );
        }
    }

    #[test]
    fn an_output_that_cannot_be_written_is_named_by_the_path_as_given() {
        let report = copy_of("word/report.docx", "out-docx");
        let deck = copy_of("powerpoint/deck.pptx", "out-pptx");
        let mut cases = vec![
            (
                "docx",
                report.clone(),
                "missing/out.docx".to_owned(),
                "not there",
            ),
            (
                "pptx",
                deck.clone(),
                "missing/out.pptx".to_owned(),
                "not there",
            ),
        ];
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let locked = report.parent().unwrap().join("locked");
            std::fs::create_dir_all(&locked).unwrap();
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
            // Root writes anywhere: the case is only meaningful for others.
            if std::fs::File::create(locked.join("probe")).is_err() {
                let target = locked.join("out.docx");
                cases.push((
                    "docx",
                    report.clone(),
                    target.display().to_string(),
                    "Permission denied",
                ));
                let target = locked.join("out.pptx");
                cases.push((
                    "pptx",
                    deck.clone(),
                    target.display().to_string(),
                    "Permission denied",
                ));
            }
        }
        for (format, input, output_path, reason) in &cases {
            let output = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
                .args([*format, "replace"])
                .arg(input)
                .args(["-p", "a", "-v", "b", "-o", output_path])
                .output()
                .expect("the CLI runs");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(!output.status.success(), "{format} {output_path}: {stderr}");
            let said = if *reason == "not there" {
                stderr.contains("No such file") || stderr.contains("cannot find")
            } else {
                stderr.contains(reason)
            };
            assert!(
                said && stderr.contains(&format!("{output_path}: ")),
                "{format} {output_path}: {stderr}"
            );
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let locked = report.parent().unwrap().join("locked");
            let _ = std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755));
        }
        let _ = std::fs::remove_dir_all(report.parent().unwrap());
        let _ = std::fs::remove_dir_all(deck.parent().unwrap());
    }

    #[test]
    fn a_directory_given_as_a_document_is_named_by_the_path_as_given() {
        let dir = std::env::temp_dir().join(format!("oxoffice-dir-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let shown = dir.display().to_string();
        let output = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
            .args(["docx", "validate", &shown])
            .output()
            .expect("the CLI runs");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success());
        assert!(
            stderr.contains(&format!("{shown}: Is a directory")),
            "{stderr}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
