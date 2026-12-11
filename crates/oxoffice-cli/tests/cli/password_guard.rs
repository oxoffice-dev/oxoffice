//! A command opens and saves a document only through the open and save
//! helper of its format, so that the password reaches every command. This
//! scans the sources of the three format CLI crates for a direct open or
//! save outside those helpers.

use std::fs;
use std::path::Path;

/// The functions that own the open and the save of a format.
const HELPERS: [&str; 6] = [
    "open_document",
    "open_package",
    "open_presentation",
    "open_workbook",
    "output_bytes",
    "save_workbook",
];

/// What opens or saves a document: a direct call of the facade or a read of
/// the package, a line marked `guard: allow` excepted.
const DIRECT: [&str; 17] = [
    "Document::open(",
    "Document::from_bytes(",
    "Presentation::open(",
    "Presentation::from_bytes(",
    "Workbook::open(",
    "Workbook::from_bytes(",
    "OpcPackage::",
    "zip::",
    ".to_bytes(",
    ".to_bytes_for_path(",
    ".to_encrypted_bytes(",
    ".save_with_options(",
    ".save_encrypted",
    ".save_as_package_class(",
    "workbook.save(",
    "presentation.save(",
    "document.save(",
];

fn function_name(line: &str) -> Option<&str> {
    let line = line.trim_start();
    let line = line.strip_prefix("pub(crate) ").unwrap_or(line);
    let line = line.strip_prefix("pub ").unwrap_or(line);
    let rest = line.strip_prefix("fn ")?;
    rest.split(['(', '<']).next()
}

fn scan(dir: &Path, found: &mut Vec<String>) {
    for entry in fs::read_dir(dir).expect("source folder") {
        let path = entry.unwrap().path();
        if path.is_dir() {
            scan(&path, found);
            continue;
        }
        if path.extension().is_none_or(|extension| extension != "rs") {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap();
        let mut current = "";
        let mut previous = "";
        for (number, line) in text.lines().enumerate() {
            if let Some(name) = function_name(line) {
                current = name;
            }
            let code = line.split("//").next().unwrap_or("");
            let allowed = HELPERS.contains(&current)
                || line.contains("guard: allow")
                || previous.contains("guard: allow");
            if !allowed && DIRECT.iter().any(|pattern| code.contains(pattern)) {
                found.push(format!(
                    "{}:{}: {}",
                    path.display(),
                    number + 1,
                    line.trim()
                ));
            }
            previous = line;
        }
    }
}

#[test]
fn no_command_opens_or_saves_outside_the_helper_of_its_format() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut found = Vec::new();
    for name in [
        "oxoffice-docx-cli",
        "oxoffice-pptx-cli",
        "oxoffice-xlsx-cli",
    ] {
        scan(&crates.join(name).join("src"), &mut found);
    }
    assert!(
        found.is_empty(),
        "open or save through the helper of the format, so that the password reaches the command (or mark a line `guard: allow` with its reason):\n{}",
        found.join("\n")
    );
}
