//! A save over the file the document was opened from, with
//! `overwrite_source`, needs that file to hold what the document was opened
//! from, or what the last save over it wrote.

use std::fs;
use std::path::Path;

use oxoffice_docx::{Document, Error, SaveOptions};

/// What someone else does to the source between the open and the save.
enum Elsewhere {
    Nothing,
    Rewrites,
    TouchesOnly,
    ReplacesByRename,
    Deletes,
}

#[test]
fn a_save_over_the_source_needs_the_file_to_hold_what_was_opened() {
    use Elsewhere::*;
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files/word");
    let original = fs::read(corpus.join("report.docx")).unwrap();
    let theirs = fs::read(corpus.join("letter.docx")).unwrap();
    let options = SaveOptions {
        overwrite_source: true,
    };
    for (name, change, refused) in [
        ("unchanged", Nothing, false),
        ("rewritten with other content", Rewrites, true),
        ("rewritten with the same bytes", TouchesOnly, false),
        ("replaced by a rename", ReplacesByRename, true),
        ("deleted", Deletes, false),
    ] {
        let dir = std::env::temp_dir().join(format!(
            "oxoffice-docx-changed-source-{}-{}",
            std::process::id(),
            name.replace(' ', "-")
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("report.docx");
        fs::write(&path, &original).unwrap();
        let mut document = Document::open(&path).unwrap();
        document.add_paragraph("edited");
        match change {
            Nothing => {}
            Rewrites => fs::write(&path, &theirs).unwrap(),
            TouchesOnly => fs::write(&path, &original).unwrap(),
            ReplacesByRename => {
                let staged = dir.join("theirs.tmp");
                fs::write(&staged, &theirs).unwrap();
                fs::rename(&staged, &path).unwrap();
            }
            Deletes => fs::remove_file(&path).unwrap(),
        }
        let saved = document.save_with_options(&path, options);
        if refused {
            assert!(matches!(saved, Err(Error::SourceChanged { .. })), "{name}");
            assert_eq!(fs::read(&path).unwrap(), theirs, "{name}");
        } else {
            saved.expect(name);
            assert!(Document::open(&path).is_ok(), "{name}");
            // The save is the new source: a second one passes.
            document.add_paragraph("edited again");
            document.save_with_options(&path, options).expect(name);
        }
        let _ = fs::remove_dir_all(&dir);
    }
}
