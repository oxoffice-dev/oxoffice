//! A render that leaves a picture out says so in `--json`, naming the page or
//! slide, and `--strict` turns it into exit code 3 after the output is
//! written. A font substitution is not content left out.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use oxoffice_docx::{Document, Length};
use oxoffice_pptx::{Emu, Presentation};
use serde_json::Value;

const INCH: i64 = 914_400;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-left-out-{}", std::process::id()));
    fs::create_dir_all(&dir).expect("scratch folder");
    dir.join(name)
}

/// A PNG whose header reads but whose pixels do not decode.
fn undecodable_png() -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = Vec::new();
    header.extend(4_u32.to_be_bytes());
    header.extend(4_u32.to_be_bytes());
    header.extend([8, 0, 0, 0, 0]);
    for (kind, data) in [
        (&b"IHDR"[..], header.as_slice()),
        (b"IDAT", &[0xFF; 8]),
        (b"IEND", &[]),
    ] {
        bytes.extend((data.len() as u32).to_be_bytes());
        bytes.extend(kind);
        bytes.extend(data);
        bytes.extend([0; 4]);
    }
    bytes
}

/// A JPEG whose frame header claims 9000 x 9000 (81 Mpx): a PDF carries the
/// bytes as they are, an image render cannot decode it.
fn huge_jpeg() -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xC0, 0, 17, 8, 0x23, 0x28, 0x23, 0x28, 3];
    for component in 1..=3 {
        bytes.extend([component, 0x11, 0]);
    }
    bytes.extend([0xFF, 0xD9]);
    bytes
}

fn docx_with(name: &str, picture: &[u8]) -> PathBuf {
    let mut doc = Document::new();
    doc.add_picture(picture, "huge.jpg", Length::emu(INCH), Length::emu(INCH));
    let path = scratch(name);
    fs::write(&path, doc.to_bytes().unwrap()).unwrap();
    path
}

fn docx(name: &str, picture: bool) -> PathBuf {
    let mut doc = Document::new();
    doc.add_paragraph("Body ")
        .add_run("brand text")
        .font("Brand Sans");
    if picture {
        doc.add_picture(
            &undecodable_png(),
            "broken.png",
            Length::emu(INCH),
            Length::emu(INCH),
        );
    }
    let path = scratch(name);
    fs::write(&path, doc.to_bytes().unwrap()).unwrap();
    path
}

fn pptx(name: &str) -> PathBuf {
    let corpus =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files/powerpoint/deck.pptx");
    let mut prs = Presentation::open(corpus).unwrap();
    prs.add_picture(
        0,
        &undecodable_png(),
        "broken.png",
        Emu(0),
        Emu(0),
        Some(Emu(INCH)),
        Some(Emu(INCH)),
    )
    .unwrap();
    let path = scratch(name);
    fs::write(&path, prs.to_bytes().unwrap()).unwrap();
    path
}

/// The authored anchors workbook with its one image made undecodable.
fn xlsx(name: &str) -> PathBuf {
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus/files/authored/render-anchors.xlsx");
    let mut package = oxoffice_opc::OpcPackage::open(corpus).unwrap();
    package.set_part("/xl/media/image1.png", undecodable_png());
    let path = scratch(name);
    package.save(&path).unwrap();
    path
}

fn run(args: &[&str], input: &PathBuf, output: &str) -> (Output, PathBuf) {
    let out = scratch(output);
    let _ = fs::remove_file(&out);
    let result = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args(args)
        .arg(input)
        .args(["--to", "pdf", "--json", "--force", "-o"])
        .arg(&out)
        .output()
        .expect("oxoffice runs");
    (result, out)
}

fn notes(output: &Output) -> Vec<String> {
    let record: Value = serde_json::from_slice(&output.stdout).expect("a JSON record");
    record["diagnostics"]
        .as_array()
        .expect("a diagnostics list")
        .iter()
        .map(|note| note.as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_left_out_picture_is_named_in_the_json_and_strict_exits_3_after_writing() {
    // (command, input, expected start of the first note, notes)
    let cases = [
        (
            ["docx", "convert"],
            docx("left-out.docx", true),
            "page 1: picture ",
            1,
        ),
        (
            ["pptx", "convert"],
            pptx("left-out.pptx"),
            "slide 1: picture ",
            1,
        ),
        (
            ["xlsx", "convert"],
            xlsx("left-out.xlsx"),
            "page 1: picture `Picture 1` ",
            7,
        ),
    ];
    for (command, input, start, count) in cases {
        let (plain, _) = run(&command, &input, "plain.pdf");
        assert_eq!(plain.status.code(), Some(0), "{plain:?}");
        let found: Vec<String> = notes(&plain)
            .into_iter()
            .filter(|note| note.contains("left out of the render"))
            .collect();
        assert_eq!(found.len(), count, "{found:?}");
        assert!(found[0].starts_with(start), "{}", found[0]);

        let mut strict = command.to_vec();
        strict.push("--strict");
        let (output, out) = run(&strict, &input, "strict.pdf");
        assert_eq!(output.status.code(), Some(3), "{output:?}");
        assert!(out.exists(), "the output is written before the exit");
    }
}

#[test]
fn a_jpeg_over_64_megapixels_is_left_out_of_an_image_render_only() {
    let input = docx_with("huge.docx", &huge_jpeg());
    let left_out = |output: &Output| {
        notes(output)
            .into_iter()
            .filter(|note| note.contains("left out of the render"))
            .collect::<Vec<_>>()
    };
    // A PDF carries the JPEG as it is: no note, strict passes.
    let (pdf, _) = run(&["docx", "convert", "--strict"], &input, "huge.pdf");
    assert_eq!(pdf.status.code(), Some(0), "{pdf:?}");
    assert!(left_out(&pdf).is_empty(), "{:?}", left_out(&pdf));
    // A PNG render cannot decode it: a note, and --strict exits 3 after writing.
    let png = |extra: &[&str]| {
        let out = scratch("huge.png");
        let _ = fs::remove_file(&out);
        let mut command = Command::new(env!("CARGO_BIN_EXE_oxoffice"));
        command.args(["docx", "convert"]).arg(&input);
        command.args(["--to", "png", "--json", "--force", "-o"]);
        command.arg(&out).args(extra);
        (command.output().unwrap(), out)
    };
    let (plain, _) = png(&[]);
    assert_eq!(plain.status.code(), Some(0), "{plain:?}");
    let found = left_out(&plain);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("page 1: picture "), "{}", found[0]);
    assert!(found[0].contains("64 megapixels"), "{}", found[0]);
    let (strict, out) = png(&["--strict"]);
    assert_eq!(strict.status.code(), Some(3), "{strict:?}");
    assert!(out.exists());
}

/// `render --contact-sheet` and `render --changed-from`, with `--json --strict`,
/// carry the note and trip `--strict` as the other image renders do.
#[test]
fn a_contact_sheet_and_a_changed_from_render_report_a_left_out_picture_and_strict_exits_3() {
    // Another deck, so that the slide with the picture differs from it.
    let other_deck =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files/google/deck.pptx");
    let other_docx = scratch("sheet-before.docx");
    let mut other = Document::new();
    other.add_paragraph("A different text on the page.");
    fs::write(&other_docx, other.to_bytes().unwrap()).unwrap();
    // (command, file with the picture, a version whose page differs from it)
    let cases = [
        ("docx", docx("sheet.docx", true), other_docx),
        ("pptx", pptx("sheet.pptx"), other_deck),
    ];
    for (format, input, before) in cases {
        for extra in [
            vec!["--contact-sheet".to_owned()],
            vec!["--changed-from".to_owned(), before.display().to_string()],
        ] {
            let dir = scratch(&format!("{format}-views"));
            let result = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
                .args([format, "render"])
                .arg(&input)
                .args(["--json", "--strict", "--force", "-o"])
                .arg(&dir)
                .args(&extra)
                .output()
                .expect("oxoffice runs");
            let found: Vec<String> = notes(&result)
                .into_iter()
                .filter(|note| note.contains("left out of the render"))
                .collect();
            assert_eq!(found.len(), 1, "{format} {extra:?}: {found:?}");
            assert_eq!(
                result.status.code(),
                Some(3),
                "{format} {extra:?}: {result:?}"
            );
        }
    }
}

#[test]
fn a_font_substitution_alone_does_not_trip_strict() {
    let input = docx("substituted.docx", false);
    let (output, _) = run(&["docx", "convert", "--strict"], &input, "substituted.pdf");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(
        notes(&output)
            .iter()
            .any(|note| note.contains("'Brand Sans' substituted"))
    );
}
