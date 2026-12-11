//! `oxoffice pptx footer` shares the defaults of `Presentation.set_header_footer`,
//! and `oxoffice pptx slide import` takes the destination layout.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use oxoffice_pptx::Presentation;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "oxoffice-cli-footer-import-{}-{name}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch folder");
    dir
}

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args(args)
        .output()
        .expect("oxoffice runs")
}

fn path(path: &Path) -> &str {
    path.to_str().expect("UTF-8 path")
}

fn corpus_deck() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files/powerpoint/deck.pptx")
}

#[test]
fn the_footer_command_shows_the_slide_number_unless_told_otherwise() {
    let dir = scratch("footer");
    let deck = corpus_deck();
    let (default, off) = (dir.join("default.pptx"), dir.join("off.pptx"));

    let output = run(&["pptx", "footer", path(&deck), "-o", path(&default)]);
    assert!(output.status.success(), "{output:?}");
    let output = run(&[
        "pptx",
        "footer",
        path(&deck),
        "--slide-number=false",
        "-o",
        path(&off),
    ]);
    assert!(output.status.success(), "{output:?}");

    // The Python call with its defaults.
    let mut python = Presentation::open(&deck).unwrap();
    python
        .set_header_footer(
            &oxoffice_pptx::HeaderFooter {
                slide_number: true,
                ..Default::default()
            },
            true,
        )
        .unwrap();

    let default = Presentation::open(&default).unwrap();
    let off = Presentation::open(&off).unwrap();
    for slide in 0..default.len() {
        assert_eq!(
            default.slide_header_footer(slide),
            python.slide_header_footer(slide),
            "slide {slide}"
        );
    }
    let numbered = (0..default.len())
        .filter(|&slide| {
            default
                .slide_header_footer(slide)
                .is_some_and(|hf| hf.slide_number)
        })
        .count();
    assert!(numbered > 0, "the default shows the slide number");
    assert!(
        (0..off.len()).all(|slide| !off
            .slide_header_footer(slide)
            .is_some_and(|hf| hf.slide_number)),
        "--slide-number=false shows none"
    );
}

#[test]
fn slide_import_takes_the_destination_layout() {
    let dir = scratch("import");
    let deck = corpus_deck();
    let source = Presentation::open(&deck).unwrap();
    let own = source
        .slide_layout_index(0)
        .and_then(|layout| source.layout_name(layout))
        .expect("the first slide has a named layout")
        .to_owned();
    let layout = (0..source.layout_count())
        .filter_map(|layout| source.layout_name(layout))
        .find(|name| *name != own)
        .expect("the deck has another layout")
        .to_owned();
    let output = dir.join("out.pptx");

    let imported = run(&[
        "pptx",
        "slide",
        "import",
        path(&deck),
        path(&deck),
        "--slides",
        "1",
        "--layout",
        &layout,
        "-o",
        path(&output),
    ]);
    assert!(imported.status.success(), "{imported:?}");
    let result = Presentation::open(&output).unwrap();
    assert_eq!(result.len(), source.len() + 1);
    let name = |slide: usize| {
        result
            .slide_layout_index(slide)
            .and_then(|layout| result.layout_name(layout))
    };
    assert_eq!(name(source.len()), Some(layout.as_str()));

    // Without it the slide takes the layout named like its own.
    let default = dir.join("default.pptx");
    let imported = run(&[
        "pptx",
        "slide",
        "import",
        path(&deck),
        path(&deck),
        "--slides",
        "1",
        "-o",
        path(&default),
    ]);
    assert!(imported.status.success(), "{imported:?}");
    let result = Presentation::open(&default).unwrap();
    assert_eq!(
        result
            .slide_layout_index(source.len())
            .and_then(|layout| result.layout_name(layout)),
        Some(own.as_str())
    );
}
