//! `oxoffice pptx validate --fix -o OUT` writes the fixed deck, prints what it
//! fixed and left (as text or schema-1 JSON), exits 0 when nothing is left,
//! and refuses an OUT that names its input.

use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The corpus deck with the first paragraph of its first slide writing its
/// properties twice, identical copies.
fn faulty_deck(dir: &Path) -> PathBuf {
    let corpus =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files/powerpoint/deck.pptx");
    let mut source = zip::ZipArchive::new(Cursor::new(fs::read(corpus).unwrap())).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..source.len() {
        let mut entry = source.by_index(index).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if name == "ppt/slides/slide1.xml" {
            let xml = String::from_utf8(bytes).unwrap();
            bytes = xml
                .replacen("<a:p><a:r>", "<a:p><a:pPr algn=\"l\"/><a:r>", 1)
                .replacen("</a:r></a:p>", "</a:r><a:pPr algn=\"l\"/></a:p>", 1)
                .into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::DEFAULT)
            .unwrap();
        out.write_all(&bytes).unwrap();
    }
    let path = dir.join("faulty.pptx");
    fs::write(&path, out.finish().unwrap().into_inner()).unwrap();
    path
}

fn oxoffice(args: &[&std::ffi::OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args(args)
        .output()
        .expect("oxoffice runs")
}

mod system {
    use super::*;

    #[test]
    fn validate_fix_writes_the_fixed_deck_and_says_what_it_did() {
        let dir = std::env::temp_dir().join(format!("oxoffice-cli-fix-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let input = faulty_deck(&dir);
        let output = dir.join("fixed.pptx");
        let before = fs::read(&input).unwrap();

        let text = oxoffice(&[
            "pptx".as_ref(),
            "validate".as_ref(),
            input.as_os_str(),
            "--fix".as_ref(),
            "-o".as_ref(),
            output.as_os_str(),
        ]);
        let stdout = String::from_utf8_lossy(&text.stdout);
        assert!(text.status.success(), "{stdout}");
        assert!(
            stdout.starts_with("Fixed /ppt/slides/slide1.xml ")
                && stdout.contains(": dropped a:pPr, an identical copy of the first in its a:p\n")
                && stdout.ends_with(": 1 fixed, 0 left\n"),
            "{stdout}"
        );
        assert_eq!(fs::read(&input).unwrap(), before, "the input is kept");
        let check = oxoffice(&["pptx".as_ref(), "validate".as_ref(), output.as_os_str()]);
        assert!(check.status.success(), "the fixed deck validates");

        let json = oxoffice(&[
            "pptx".as_ref(),
            "validate".as_ref(),
            input.as_os_str(),
            "--fix".as_ref(),
            "-o".as_ref(),
            output.as_os_str(),
            "--json".as_ref(),
        ]);
        let record: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
        assert_eq!(record["schema"], 1);
        assert_eq!(record["valid"], true);
        assert_eq!(record["fixed"][0]["kind"], "repeated_xml_child");
        assert_eq!(record["fixed"][0]["rewrite"], "drop_identical_copy");
        assert_eq!(record["left"], serde_json::json!([]));

        // OUT naming the input, and -o without --fix, are refused.
        let over = oxoffice(&[
            "pptx".as_ref(),
            "validate".as_ref(),
            input.as_os_str(),
            "--fix".as_ref(),
            "-o".as_ref(),
            input.as_os_str(),
        ]);
        assert!(!over.status.success());
        assert!(
            String::from_utf8_lossy(&over.stderr).contains("the file it is read from"),
            "{}",
            String::from_utf8_lossy(&over.stderr)
        );
        assert_eq!(fs::read(&input).unwrap(), before, "the input is kept");
        let alone = oxoffice(&[
            "pptx".as_ref(),
            "validate".as_ref(),
            input.as_os_str(),
            "-o".as_ref(),
            output.as_os_str(),
        ]);
        assert!(!alone.status.success());
        let _ = fs::remove_dir_all(&dir);
    }
}
