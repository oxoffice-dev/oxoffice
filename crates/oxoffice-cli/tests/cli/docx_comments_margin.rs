//! `oxoffice docx convert --comments margin` and `render --comments margin`
//! print the comments in a pane on the right of each page; the default
//! prints none, and the option is refused where it cannot apply.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use oxoffice_docx::{Document, TextCommentOptions};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "oxoffice-cli-comments-margin-{}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("scratch folder");
    dir.join(name)
}

fn commented() -> PathBuf {
    let mut doc = Document::new();
    doc.add_paragraph("Hello brave world");
    doc.add_comment_on_text("brave", "Ada", "Which one?", TextCommentOptions::default())
        .unwrap();
    let path = scratch("commented.docx");
    doc.save(&path).unwrap();
    path
}

fn docx(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .arg("docx")
        .args(args)
        .output()
        .expect("run oxoffice")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// These run the CLI as a process.
mod system {
    use super::*;

    #[test]
    fn comments_margin_changes_the_render_only_when_asked() {
        let input = commented();
        let input = input.to_str().unwrap();
        let mut pdfs = Vec::new();
        for (name, extra) in [
            ("default.pdf", &[][..]),
            ("none.pdf", &["--comments", "none"][..]),
            ("margin.pdf", &["--comments", "margin"][..]),
        ] {
            let out = scratch(name);
            let mut args = vec![
                "convert",
                input,
                "--to",
                "pdf",
                "--bundled-fonts-only",
                "--force",
            ];
            args.extend(extra);
            args.extend(["-o", out.to_str().unwrap()]);
            let output = docx(&args);
            assert!(output.status.success(), "{name}: {}", stderr(&output));
            pdfs.push(fs::read(out).unwrap());
        }
        assert_eq!(pdfs[0], pdfs[1], "none is the default");
        assert_ne!(pdfs[0], pdfs[2], "margin draws the pane");

        let dir = scratch("pages");
        let output = docx(&[
            "render",
            input,
            "--comments",
            "margin",
            "--bundled-fonts-only",
            "--force",
            "-o",
            dir.to_str().unwrap(),
        ]);
        assert!(output.status.success(), "{}", stderr(&output));
    }

    #[test]
    fn comments_margin_is_refused_where_it_cannot_apply() {
        let input = commented();
        let input = input.to_str().unwrap();
        let html = scratch("out.html");
        let pdf = scratch("forms.pdf");
        for (args, message) in [
            (
                vec![
                    "convert",
                    input,
                    "--to",
                    "html",
                    "--comments",
                    "margin",
                    "-o",
                    html.to_str().unwrap(),
                ],
                "--comments applies only to PDF and image output",
            ),
            (
                vec![
                    "convert",
                    input,
                    "--to",
                    "pdf",
                    "--comments",
                    "margin",
                    "--fillable-forms",
                    "-o",
                    pdf.to_str().unwrap(),
                ],
                "comments in a margin and fillable forms exclude each other",
            ),
            (
                vec![
                    "convert",
                    input,
                    "--to",
                    "pdf",
                    "--comments",
                    "bubbles",
                    "-o",
                    pdf.to_str().unwrap(),
                ],
                "margin",
            ),
        ] {
            let output = docx(&args);
            assert!(!output.status.success(), "{args:?}");
            assert!(
                stderr(&output).contains(message),
                "{args:?}: {}",
                stderr(&output)
            );
        }
    }
}
