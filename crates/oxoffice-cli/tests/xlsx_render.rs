//! `oxoffice xlsx convert` and `render`: a workbook as PDF or page images,
//! never over an existing file, every refusal an exit code 1 with a message.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn corpus(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus/files")
        .join(name)
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "oxoffice-cli-xlsx-render-{}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn oxoffice(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .arg("xlsx")
        .args(args)
        .output()
        .expect("oxoffice runs")
}

fn page_count(pdf: &[u8]) -> usize {
    String::from_utf8_lossy(pdf)
        .matches("/Type /Page\n")
        .count()
}

#[test]
fn convert_writes_a_pdf_and_render_the_pages_asked_as_images() {
    let dir = folder("smoke");
    let review = corpus("excel/review.xlsx");
    let review = review.to_str().unwrap();
    let pdf = dir.join("review.pdf");
    let output = oxoffice(&["convert", review, "-t", "pdf", "-o", pdf.to_str().unwrap()]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let bytes = std::fs::read(&pdf).unwrap();
    assert!(bytes.starts_with(b"%PDF-") && page_count(&bytes) == 2);

    let images = dir.join("pages");
    let output = oxoffice(&[
        "render",
        review,
        "-o",
        images.to_str().unwrap(),
        "--pages",
        "2",
        "--dpi",
        "36",
    ]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let png = std::fs::read(images.join("review_page2.png")).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    assert_eq!(std::fs::read_dir(&images).unwrap().count(), 1);
}

#[test]
fn a_render_that_cannot_be_made_exits_with_one_and_says_how_to_go_on() {
    let dir = folder("refusals");
    let multi = corpus("authored/multi.xlsx");
    let multi = multi.to_str().unwrap();
    let out = dir.join("out.pdf");
    let out = out.to_str().unwrap();
    for (args, message) in [
        (
            vec!["convert", multi, "-t", "pdf", "-o", out, "--sheet", "Rates"],
            "no sheet to print: Rates (hidden)",
        ),
        (
            vec!["convert", multi, "-t", "pdf", "-o", out, "--sheet", "Nope"],
            "there is no sheet named Nope",
        ),
        (
            vec!["convert", multi, "-t", "png", "-o", out, "--pages", "99"],
            "page 99 does not exist: the render has 7 pages",
        ),
        (
            vec!["convert", multi, "-t", "gif", "-o", out],
            "Unknown format: gif",
        ),
    ] {
        let output = oxoffice(&args);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(message), "{args:?}: {stderr}");
    }
    assert!(!Path::new(out).exists(), "a refusal writes nothing");
    // An output that exists is kept unless --force, and the input never goes.
    std::fs::write(out, b"kept").unwrap();
    let output = oxoffice(&["convert", multi, "-t", "pdf", "-o", out]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(std::fs::read(out).unwrap(), b"kept");
    let output = oxoffice(&["convert", multi, "-t", "pdf", "-o", multi, "--force"]);
    assert_eq!(output.status.code(), Some(1));
}
