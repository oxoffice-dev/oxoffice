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
fn a_package_class_saved_over_the_source_is_what_the_next_save_checks() {
    let dir =
        std::env::temp_dir().join(format!("oxoffice-docx-class-source-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("report.docx");
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files/word/report.docx"),
        &path,
    )
    .unwrap();
    let mut document = Document::open(&path).unwrap();
    document
        .save_as_package_class(&path, oxoffice_docx::WordPackageClass::Template)
        .unwrap();
    document
        .save_with_options(
            &path,
            SaveOptions {
                overwrite_source: true,
            },
        )
        .unwrap();
    let _ = fs::remove_dir_all(&dir);
}

mod system {
    use super::*;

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

    #[test]
    fn a_document_opened_from_flat_opc_saves_over_its_source_only_while_unchanged() {
        let dir =
            std::env::temp_dir().join(format!("oxoffice-docx-flat-source-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("report.xml");
        let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files/word");
        let report = Document::open(corpus.join("report.docx")).unwrap();
        report.save_flat_opc(&path).unwrap();
        let options = SaveOptions {
            overwrite_source: true,
        };
        let mut document = Document::open_flat_opc(&path).unwrap();
        document.save_with_options(&path, options).unwrap();
        document.save_with_options(&path, options).unwrap();
        fs::write(&path, b"another writer").unwrap();
        assert!(matches!(
            document.save_with_options(&path, options),
            Err(Error::SourceChanged { .. })
        ));
        let _ = fs::remove_dir_all(&dir);
    }
}
