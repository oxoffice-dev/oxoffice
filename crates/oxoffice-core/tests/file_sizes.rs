//! The check that no Rust file grows past the size at which it is split
//! (`specs/2026-11-21-code-inspection-and-refactoring.md`).

use std::fs;
use std::path::{Path, PathBuf};

const LIMIT: usize = 6_000;

/// The files allowed past the limit, each with its own limit and the reason.
const LARGER: &[(&str, usize)] = &[
    // PyO3 allows one `#[pymethods]` block per class: it grows with the API.
    ("crates/oxoffice-docx-py/src/document/methods.rs", 8_000),
    // To split: its smaller classes can move to their own modules.
    ("crates/oxoffice-pptx-py/src/presentation.rs", 6_300),
];

fn rust_files(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("a source folder is readable") {
        let path = entry.expect("a source entry is readable").path();
        if path.is_dir() {
            rust_files(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
}

#[test]
fn no_rust_file_is_past_the_size_at_which_it_is_split() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for entry in fs::read_dir(root.join("crates")).expect("crates/ is readable") {
        let krate = entry.expect("a crate entry is readable").path();
        for folder in ["src", "tests", "examples", "benches"] {
            let folder = krate.join(folder);
            if folder.is_dir() {
                rust_files(&folder, &mut files);
            }
        }
    }
    assert!(files.len() > 100, "the walk found {} files", files.len());
    let mut wrong = Vec::new();
    let mut seen = 0;
    for path in files {
        let relative = path
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let lines = fs::read_to_string(&path)
            .expect("a source file is UTF-8")
            .lines()
            .count();
        let larger = LARGER.iter().find(|(name, _)| *name == relative);
        seen += usize::from(larger.is_some());
        let limit = larger.map_or(LIMIT, |(_, limit)| *limit);
        if lines > limit {
            wrong.push(format!(
                "{relative}: {lines} lines, over {limit}: split it into modules by pure moves"
            ));
        } else if larger.is_some() && lines <= LIMIT {
            wrong.push(format!(
                "{relative}: {lines} lines, no longer over {LIMIT}: take it out of LARGER"
            ));
        }
    }
    assert_eq!(
        seen,
        LARGER.len(),
        "a file of LARGER is gone: take it out of the list"
    );
    assert!(
        wrong.is_empty(),
        "{}\nhow to split a file: \
         specs/2026-11-21-code-inspection-and-refactoring.md, checked by \
         scripts/check_pure_move.py",
        wrong.join("\n")
    );
}
