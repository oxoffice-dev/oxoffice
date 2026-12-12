//! `oxoffice docx text` with one unreadable story part keeps every other
//! story and names the part it left out, on stderr and in the JSON record.

use std::io::Cursor;
use std::process::Command;

use oxoffice_opc::OpcPackage;

mod system {
    use super::*;

    #[test]
    fn text_with_a_truncated_header_keeps_the_footer_and_names_the_header() {
        let mut doc = oxoffice_docx::Document::new();
        doc.add_paragraph("Body");
        doc.set_header("Head");
        doc.set_footer("Foot");
        let mut package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
        let header = "/word/header1.xml".to_owned();
        let xml = package.get_part(&header).unwrap().to_vec();
        let at = xml.windows(5).position(|w| w == b"Head<").unwrap();
        package.set_part(&header, xml[..at + 2].to_vec());
        let dir =
            std::env::temp_dir().join(format!("oxoffice-cli-text-partial-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cut.docx");
        package.save(&path).unwrap();

        let text = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
            .args(["docx", "text"])
            .arg(&path)
            .output()
            .unwrap();
        assert!(text.status.success());
        let stdout = String::from_utf8_lossy(&text.stdout);
        let stderr = String::from_utf8_lossy(&text.stderr);
        assert!(stdout.contains("Foot"), "{stdout}");
        assert!(stderr.contains(&header), "{stderr}");

        let json = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
            .args(["docx", "text", "--json"])
            .arg(&path)
            .output()
            .unwrap();
        let record: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
        assert_eq!(record["scope"], "partial");
        assert!(String::from_utf8_lossy(&json.stdout).contains("Foot"));
        // The record names the part it left out, as the warning does.
        let left_out = record["left_out"].as_array().expect("a left_out list");
        assert_eq!(left_out.len(), 1, "{left_out:?}");
        assert!(
            left_out[0]
                .as_str()
                .is_some_and(|reason| reason.starts_with(&format!("part {header} "))),
            "{left_out:?}"
        );
        assert!(
            stderr.contains(&format!("Warning: story left out: part {header} ")),
            "{stderr}"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
