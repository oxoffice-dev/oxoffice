//! A file that is not there is named by the path as given, in every format.

use std::process::Command;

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
            stderr.contains(&format!("Error: {path}: No such file or directory")),
            "{format}: {stderr}"
        );
    }
}
