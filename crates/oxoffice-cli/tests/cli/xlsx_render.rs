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
fn render_keeps_an_image_that_exists_unless_forced() {
    let dir = folder("keep");
    let review = corpus("excel/review.xlsx");
    let review = review.to_str().unwrap();
    let folder = dir.to_str().unwrap();
    let args = [
        "render", review, "-o", folder, "--pages", "1", "--dpi", "36",
    ];
    assert!(oxoffice(&args).status.success());
    let image = dir.join("review_page1.png");
    std::fs::write(&image, b"kept").unwrap();
    let output = oxoffice(&args);
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("output already exists"));
    assert_eq!(std::fs::read(&image).unwrap(), b"kept");
    let forced = oxoffice(&[&args[..], &["--force"]].concat());
    assert!(forced.status.success());
    assert!(std::fs::read(&image).unwrap().starts_with(b"\x89PNG"));
}

#[test]
fn locale_sets_how_numbers_are_written_and_an_unknown_one_names_the_known() {
    let dir = folder("locale");
    let budget = corpus("authored/budget.xlsx");
    let budget = budget.to_str().unwrap();
    let make = |name: &str, locale: &[&str]| {
        let pdf = dir.join(name);
        let output = oxoffice(
            &[
                &["convert", budget, "-t", "pdf", "-o", pdf.to_str().unwrap()][..],
                locale,
            ]
            .concat(),
        );
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        std::fs::read(&pdf).unwrap()
    };
    let default = make("default.pdf", &[]);
    assert_eq!(default, make("en.pdf", &["--locale", "en-US"]));
    assert_ne!(default, make("fr.pdf", &["--locale", "fr_fr"]));
    for command in [
        &["convert", budget, "-t", "pdf", "--locale", "klingon"][..],
        &["render", budget, "--locale", "klingon"][..],
    ] {
        let output = oxoffice(command);
        assert_eq!(output.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(
                "unknown locale `klingon`: the supported ones are en-US, en-GB, fr-FR, de-DE"
            ),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let images = dir.join("pages");
    let output = oxoffice(&[
        "render",
        budget,
        "-o",
        images.to_str().unwrap(),
        "--pages",
        "1",
        "--dpi",
        "36",
        "--locale",
        "de-DE",
    ]);
    assert!(output.status.success());
}

#[test]
fn a_workbook_that_asks_for_a_calculation_is_rendered_calculated_with_its_formula_rules() {
    let dir = folder("calculated");
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let run = |args: &[&str]| {
        let output = oxoffice(args);
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        output
    };
    run(&["new", "-o", &path("a.xlsx")]);
    let map = path("edits.json");
    std::fs::write(
        &map,
        r#"[{"cell": "A1", "value": 21}, {"cell": "B1", "formula": "A1*2"},
            {"conditional_format": "B1", "rule": "expression", "formula": "B1>40",
             "style": {"fill": "00B050"}}]"#,
    )
    .unwrap();
    // The cached values are dropped, as openpyxl leaves them.
    run(&[
        "edit",
        &path("a.xlsx"),
        "--map",
        &map,
        "--drop-cached-values",
        "-o",
        &path("b.xlsx"),
    ]);
    let output = run(&[
        "convert",
        &path("b.xlsx"),
        "-t",
        "pdf",
        "-o",
        &path("b.pdf"),
    ]);
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(
        !said.contains("producer cached") && !said.contains("not applied"),
        "{said}"
    );
    assert!(std::fs::read(path("b.pdf")).unwrap().starts_with(b"%PDF-"));
}

mod system {
    use super::*;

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
            (
                vec!["convert", multi, "-t", "png", "-o", out, "--pages", "0"],
                "invalid one-based range component: \"0\"",
            ),
            (
                vec!["convert", multi, "-t", "png", "-o", out, "--pages", "3-1"],
                "invalid one-based range component: \"3-1\"",
            ),
            (
                vec!["convert", multi, "-t", "png", "-o", out, "--pages", ","],
                "invalid one-based range component: \"\"",
            ),
            (
                vec!["convert", multi, "-t", "png", "-o", out, "--dpi", "601"],
                "from above 0 to 600, not 601",
            ),
            (
                vec![
                    "convert",
                    multi,
                    "-t",
                    "pdf",
                    "-o",
                    out,
                    "--date",
                    "yesterday",
                ],
                "the date \"yesterday\" is not ISO 8601",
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

    #[test]
    fn json_names_the_files_made_with_their_sizes_and_pages_as_docx_does() {
        let dir = folder("json");
        let review = corpus("excel/review.xlsx");
        let review = review.to_str().unwrap();
        let pdf = dir.join("review.pdf");
        let output = oxoffice(&[
            "convert",
            review,
            "-t",
            "pdf",
            "-o",
            pdf.to_str().unwrap(),
            "--date",
            "2027-03-04",
            "--json",
        ]);
        assert!(output.status.success());
        let record: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(record["schema"], 1);
        assert_eq!(record["format"], "pdf");
        assert_eq!(record["outputs"][0]["pages"], serde_json::json!([1, 2]));
        assert_eq!(
            record["outputs"][0]["bytes"],
            std::fs::metadata(&pdf).unwrap().len()
        );
        // Images: one file for each page, the resolution named.
        let images = dir.join("pages");
        let output = oxoffice(&[
            "render",
            review,
            "-o",
            images.to_str().unwrap(),
            "--dpi",
            "36",
            "--json",
        ]);
        let record: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(record["format"], "png");
        assert_eq!(record["dpi"], 36.0);
        assert_eq!(record["outputs"][1]["pages"], serde_json::json!([2]));
    }
}
