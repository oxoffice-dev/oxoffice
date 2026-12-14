//! `oxoffice docx validate --fix -o OUT` writes the fixed document, prints
//! what it fixed and left (as text or schema-1 JSON), exits 0 when nothing is
//! left, and refuses an OUT that names its input.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use oxoffice_opc::OpcPackage;

/// A corpus document with a first paragraph that writes a `w:br` directly
/// in the `w:p`, as PHPWord does.
fn stray_break_document(dir: &Path) -> PathBuf {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus/files/word/contract.docx");
    let mut package = OpcPackage::from_reader(Cursor::new(std::fs::read(source).unwrap())).unwrap();
    let xml = String::from_utf8(package.get_part("/word/document.xml").unwrap().to_vec()).unwrap();
    let xml = xml.replacen(
        "<w:body>",
        "<w:body><w:p><w:r><w:t>Before</w:t></w:r><w:br/><w:r><w:t>After</w:t></w:r></w:p>",
        1,
    );
    package.set_part("/word/document.xml", xml.into_bytes());
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    let path = dir.join("stray-break.docx");
    std::fs::write(&path, out.into_inner()).unwrap();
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
    fn validate_fix_writes_the_fixed_document_and_says_what_it_did() {
        let dir =
            std::env::temp_dir().join(format!("oxoffice-cli-docx-fix-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = stray_break_document(&dir);
        let output = dir.join("fixed.docx");
        let before = std::fs::read(&input).unwrap();
        let fix = |json: bool| {
            let mut args = vec![
                "docx".as_ref(),
                "validate".as_ref(),
                input.as_os_str(),
                "--fix".as_ref(),
                "-o".as_ref(),
                output.as_os_str(),
            ];
            if json {
                args.push("--json".as_ref());
            }
            oxoffice(&args)
        };

        let text = fix(false);
        let stdout = String::from_utf8_lossy(&text.stdout);
        assert!(text.status.success(), "{stdout}");
        assert!(
            stdout
                .starts_with("Fixed /word/document.xml /w:document[1]/w:body[1]/w:p[1]/w:br[2]: ")
                && stdout.ends_with(": 1 fixed, 0 left\n"),
            "{stdout}"
        );
        assert_eq!(std::fs::read(&input).unwrap(), before, "the input is kept");
        let check = oxoffice(&["docx".as_ref(), "validate".as_ref(), output.as_os_str()]);
        assert!(check.status.success(), "the fixed document validates");

        let json = fix(true);
        let record: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
        assert_eq!(record["valid"], true);
        assert_eq!(record["fixed"][0]["rewrite"], "wrap_in_run");
        assert_eq!(record["left"], serde_json::json!([]));

        let refused = oxoffice(&[
            "docx".as_ref(),
            "validate".as_ref(),
            input.as_os_str(),
            "--fix".as_ref(),
            "-o".as_ref(),
            input.as_os_str(),
        ]);
        let stderr = String::from_utf8_lossy(&refused.stderr);
        assert!(!refused.status.success());
        assert!(
            stderr.contains("refusing to write the fixed document over"),
            "{stderr}"
        );
        assert_eq!(std::fs::read(&input).unwrap(), before, "the input is kept");
        std::fs::remove_dir_all(&dir).ok();
    }
}
