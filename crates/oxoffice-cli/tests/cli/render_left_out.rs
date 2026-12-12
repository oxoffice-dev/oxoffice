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

/// A real 8200 x 8200 grayscale JPEG (67 Mpx, over the 64 Mpx full-decode
/// limit), flat black, one channel, so that it encodes quickly
/// (colour and sampling are covered by the oxoffice-pdf unit tests).
fn large_jpeg() -> Vec<u8> {
    let mut bytes = Vec::new();
    jpeg_encoder::Encoder::new(&mut bytes, 90)
        .encode_image(FlatBlack(8200))
        .expect("a JPEG");
    bytes
}

struct FlatBlack(u16);

impl jpeg_encoder::ImageBuffer for FlatBlack {
    fn get_jpeg_color_type(&self) -> jpeg_encoder::JpegColorType {
        jpeg_encoder::JpegColorType::Luma
    }
    fn width(&self) -> u16 {
        self.0
    }
    fn height(&self) -> u16 {
        self.0
    }
    fn fill_buffers(&self, _y: u16, buffers: &mut [Vec<u8>; 4]) {
        let width = usize::from(self.0);
        buffers[0].extend(std::iter::repeat_n(0, width));
    }
}

/// A real 8 x 8 JPEG whose frame header claims 30000 x 30000. Progressive: its
/// DCT coefficients alone would take 5 GB, over the strip decode's ceiling.
/// Baseline: the 20 bytes of scan cannot hold the blocks it declares.
fn beyond_the_ceiling_jpeg(progressive: bool) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = jpeg_encoder::Encoder::new(&mut bytes, 80);
    encoder.set_progressive(progressive);
    encoder
        .encode(&[128; 8 * 8 * 3], 8, 8, jpeg_encoder::ColorType::Rgb)
        .unwrap();
    let sof = bytes
        .windows(2)
        .position(|pair| pair == [0xFF, if progressive { 0xC2 } else { 0xC0 }])
        .unwrap();
    bytes[sof + 5..sof + 9].copy_from_slice(&[0x75, 0x30, 0x75, 0x30]);
    bytes
}

struct Rendered {
    dark_pixels: usize,
}

/// Counts the near-black pixels of a rendered PNG, or of every page file
/// (`name-1.png`, ...) a multi-page render wrote next to `path`.
fn image_bytes(path: &Path) -> Rendered {
    let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
    let mut files = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|file| {
            file.extension().is_some_and(|extension| extension == "png")
                && file
                    .file_stem()
                    .is_some_and(|name| name.to_string_lossy().starts_with(&stem))
        })
        .collect::<Vec<_>>();
    files.sort();
    assert!(!files.is_empty(), "no image written for {}", path.display());
    let mut dark_pixels = 0;
    for file in files {
        let mut reader = png::Decoder::new(std::io::BufReader::new(fs::File::open(file).unwrap()))
            .read_info()
            .unwrap();
        let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buffer).unwrap();
        dark_pixels += buffer[..info.buffer_size()]
            .chunks_exact(info.color_type.samples())
            .filter(|pixel| pixel[0] < 20 && pixel[1] < 20 && pixel[2] < 20)
            .count();
    }
    Rendered { dark_pixels }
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
    pptx_with(name, &undecodable_png())
}

fn pptx_with(name: &str, picture: &[u8]) -> PathBuf {
    let corpus =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files/powerpoint/deck.pptx");
    let mut prs = Presentation::open(corpus).unwrap();
    prs.add_picture(
        0,
        picture,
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
    xlsx_with(name, &undecodable_png())
}

fn xlsx_with(name: &str, picture: &[u8]) -> PathBuf {
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus/files/authored/render-anchors.xlsx");
    let mut package = oxoffice_opc::OpcPackage::open(corpus).unwrap();
    package.set_part("/xl/media/image1.png", picture.to_vec());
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
fn a_jpeg_over_64_megapixels_is_drawn_and_one_over_the_ceiling_or_with_a_lying_header_is_left_out()
{
    let left_out = |output: &Output| {
        notes(output)
            .into_iter()
            .filter(|note| note.contains("left out of the render"))
            .collect::<Vec<_>>()
    };
    let png = |family: &str, input: &PathBuf, name: &str, extra: &[&str]| {
        let out = scratch(name);
        let _ = fs::remove_file(&out);
        let mut command = Command::new(env!("CARGO_BIN_EXE_oxoffice"));
        command.args([family, "convert"]).arg(input);
        command.args(["--to", "png", "--json", "--force", "-o"]);
        command.arg(&out).args(extra);
        (command.output().unwrap(), out)
    };
    // 8200 x 8200 (67 Mpx) is drawn: no note, strict passes, the black shows.
    // The same render path serves pptx and xlsx (unit-tested in oxoffice-pdf).
    let input = docx_with("large.docx", &large_jpeg());
    let (strict, out) = png("docx", &input, "large.png", &["--strict"]);
    assert_eq!(strict.status.code(), Some(0), "{strict:?}");
    assert!(left_out(&strict).is_empty(), "{strict:?}");
    let dark = image_bytes(&out).dark_pixels;
    assert!(dark > 1000, "not drawn: {dark} dark pixels");
    // A progressive JPEG whose coefficients pass the ceiling, and a baseline
    // header that declares more blocks than its file holds: a note each, and
    // --strict exits 3 after writing. A PDF carries them as they are.
    for (name, progressive) in [("progressive", true), ("baseline", false)] {
        let input = docx_with(
            &format!("huge-{name}.docx"),
            &beyond_the_ceiling_jpeg(progressive),
        );
        let (plain, _) = png("docx", &input, "huge.png", &[]);
        assert_eq!(plain.status.code(), Some(0), "{name}: {plain:?}");
        let found = left_out(&plain);
        assert_eq!(found.len(), 1, "{name}: {found:?}");
        assert!(found[0].starts_with("page 1: picture "), "{}", found[0]);
        assert!(found[0].contains("64 megapixels"), "{}", found[0]);
        let (strict, out) = png("docx", &input, "huge-strict.png", &["--strict"]);
        assert_eq!(strict.status.code(), Some(3), "{name}: {strict:?}");
        assert!(out.exists());
        let (pdf, _) = run(&["docx", "convert", "--strict"], &input, "huge.pdf");
        assert_eq!(pdf.status.code(), Some(0), "{name}: {pdf:?}");
        assert!(left_out(&pdf).is_empty(), "{:?}", left_out(&pdf));
    }
}

mod system {
    use super::*;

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
}
