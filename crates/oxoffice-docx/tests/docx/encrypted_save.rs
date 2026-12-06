//! `Document::save_encrypted` refuses to replace the file the document was
//! opened from, as `save` does, unless asked.

#[cfg(feature = "agile-encryption")]
#[test]
fn save_encrypted_refuses_the_file_the_document_was_opened_from_unless_asked() {
    use std::fs;
    use std::path::Path;

    use oxoffice_docx::{Document, Error, SaveOptions};

    let dir = std::env::temp_dir().join(format!("oxoffice-docx-encrypted-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("report.docx");
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files/word/report.docx");
    fs::copy(source, &path).unwrap();
    let before = fs::read(&path).unwrap();
    let document = Document::open(&path).unwrap();
    assert!(matches!(
        document.save_encrypted(&path, "secret"),
        Err(Error::OverwritesSource { .. })
    ));
    assert_eq!(fs::read(&path).unwrap(), before);
    document
        .save_encrypted_with_options(
            &path,
            "secret",
            SaveOptions {
                overwrite_source: true,
            },
        )
        .unwrap();
    // The digest of an encrypted source is of the encrypted file.
    let opened = Document::open_encrypted(&path, "secret").unwrap();
    let options = SaveOptions {
        overwrite_source: true,
    };
    for _ in 0..2 {
        opened
            .save_encrypted_with_options(&path, "secret", options)
            .unwrap();
    }
    fs::write(&path, b"another writer").unwrap();
    assert!(matches!(
        opened.save_encrypted_with_options(&path, "secret", options),
        Err(Error::SourceChanged { .. })
    ));
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(feature = "agile-encryption")]
#[test]
fn save_keeps_the_password_the_document_was_opened_with_until_it_is_removed() {
    use std::fs;
    use std::path::Path;

    use oxoffice_docx::{Document, SaveOptions};

    let dir = std::env::temp_dir().join(format!("oxoffice-docx-keep-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let locked = dir.join("locked.docx");
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files/word/report.docx");
    Document::open(source)
        .unwrap()
        .save_encrypted(&locked, "secret")
        .unwrap();
    let mut document = Document::open_encrypted(&locked, "secret").unwrap();
    assert!(document.is_password_protected());
    let kept = dir.join("kept.docx");
    document.save(&kept).unwrap();
    assert!(
        fs::read(&kept)
            .unwrap()
            .starts_with(&[0xD0, 0xCF, 0x11, 0xE0])
    );
    assert!(Document::open_encrypted(&kept, "secret").is_ok());
    // Over the source too.
    document
        .save_with_options(
            &locked,
            SaveOptions {
                overwrite_source: true,
            },
        )
        .unwrap();
    assert!(Document::open_encrypted(&locked, "secret").is_ok());
    document.remove_password();
    assert!(!document.is_password_protected());
    let plain = dir.join("plain.docx");
    document.save(&plain).unwrap();
    assert!(fs::read(&plain).unwrap().starts_with(b"PK"));
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(feature = "agile-encryption")]
#[test]
fn a_document_opened_from_encrypted_bytes_is_saved_protected_and_a_new_password_replaces_it() {
    use std::fs;
    use std::path::Path;

    use oxoffice_docx::{Document, WordPackageClass};

    let dir = std::env::temp_dir().join(format!("oxoffice-docx-bytes-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files/word/report.docx");
    let bytes = Document::open(source)
        .unwrap()
        .to_encrypted_bytes("secret")
        .unwrap();
    let mut document = Document::from_encrypted_bytes(&bytes, "secret").unwrap();
    assert!(document.is_password_protected());
    let kept = dir.join("kept.docx");
    document.save(&kept).unwrap();
    assert!(Document::open_encrypted(&kept, "secret").is_ok());
    // A class save keeps it too.
    let template = dir.join("kept.dotx");
    document
        .save_as_package_class(&template, WordPackageClass::Template)
        .unwrap();
    assert!(
        fs::read(&template)
            .unwrap()
            .starts_with(&[0xD0, 0xCF, 0x11, 0xE0])
    );
    assert!(Document::open_encrypted(&template, "secret").is_ok());
    // The password of a save with a new one is the one later saves keep.
    document
        .save_encrypted(dir.join("fresh.docx"), "fresh")
        .unwrap();
    let later = dir.join("later.docx");
    document.save(&later).unwrap();
    assert!(Document::open_encrypted(&later, "fresh").is_ok());
    assert!(Document::open_encrypted(&later, "secret").is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(feature = "agile-encryption")]
#[test]
fn a_new_document_and_one_from_plain_bytes_keep_the_password_of_save_encrypted() {
    use std::fs;

    use oxoffice_docx::Document;

    let dir = std::env::temp_dir().join(format!("oxoffice-docx-new-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let from_bytes = Document::new().to_bytes().unwrap();
    for (name, mut document) in [
        ("new", Document::new()),
        ("bytes", Document::from_bytes(&from_bytes).unwrap()),
    ] {
        assert!(!document.is_password_protected(), "{name}");
        document
            .save_encrypted(dir.join(format!("{name}-first.docx")), "pw")
            .unwrap();
        assert!(document.is_password_protected(), "{name}");
        let later = dir.join(format!("{name}-later.docx"));
        document.save(&later).unwrap();
        assert!(Document::open_encrypted(&later, "pw").is_ok(), "{name}");
        document.remove_password();
        let plain = dir.join(format!("{name}-plain.docx"));
        document.save(&plain).unwrap();
        assert!(Document::open(&plain).is_ok(), "{name}");
    }
    let _ = fs::remove_dir_all(&dir);
}
