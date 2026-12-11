//! Every command of the three formats opens a password-protected input with
//! the password of `OXOFFICE_PASSWORD`, and `--encrypt` writes a protected
//! output with `OXOFFICE_NEW_PASSWORD`; a missing or a wrong password is
//! refused with a plain message.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn run(args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_oxoffice"));
    command
        .args(args)
        .env_remove("OXOFFICE_PASSWORD")
        .env_remove("OXOFFICE_NEW_PASSWORD");
    for (name, value) in env {
        command.env(name, value);
    }
    command.output().expect("oxoffice runs")
}

fn corpus(name: &str) -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus/files")
        .join(name);
    path.to_str().unwrap().to_owned()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// One format: a command that writes a file, a read command, a command that
/// writes again from the protected file. `{in}` is the input, `{out}` the
/// output.
struct Case {
    family: &'static str,
    extension: &'static str,
    first_write: &'static [&'static str],
    read: &'static str,
    first_shows: &'static str,
    second_write: &'static [&'static str],
    second_shows: &'static str,
}

const CASES: [Case; 3] = [
    Case {
        family: "docx",
        extension: "docx",
        first_write: &[
            "replace",
            "{corpus}word/report.docx",
            "-p",
            "Summary",
            "-v",
            "Overview",
        ],
        read: "text",
        first_shows: "Overview. Revenue",
        second_write: &["replace", "{in}", "-p", "Overview", "-v", "Digest"],
        second_shows: "Digest. Revenue",
    },
    Case {
        family: "pptx",
        extension: "pptx",
        first_write: &[
            "replace",
            "{corpus}powerpoint/deck.pptx",
            "-p",
            "Highlights",
            "-v",
            "Overview",
        ],
        read: "text",
        first_shows: "Overview",
        second_write: &["replace", "{in}", "-p", "Overview", "-v", "Digest"],
        second_shows: "Digest",
    },
    Case {
        family: "xlsx",
        extension: "xlsx",
        first_write: &["new", "--sheet", "Alpha"],
        read: "inspect",
        first_shows: "Alpha",
        second_write: &["edit", "{in}", "--map", "{edits}"],
        second_shows: "Beta",
    },
];

fn command_line(family: &str, template: &[&str], values: &[(&str, &str)]) -> Vec<String> {
    let mut args = vec![family.to_owned()];
    for part in template {
        let mut part = (*part).to_owned();
        for (key, value) in values {
            part = part.replace(key, value);
        }
        args.push(part);
    }
    args
}

fn run_owned(args: &[String], env: &[(&str, &str)]) -> Output {
    let borrowed: Vec<&str> = args.iter().map(String::as_str).collect();
    run(&borrowed, env)
}

#[test]
fn a_protected_input_is_written_with_the_same_password_unless_decrypt_is_given() {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-keep-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let dir_text = dir.to_str().unwrap().to_owned();
    let edits = format!("{dir_text}/edits.json");
    fs::write(&edits, r#"[{"add_sheet": "Beta"}]"#).unwrap();
    let corpus_dir = corpus("");
    let env = [("OXOFFICE_PASSWORD", "secret")];
    for case in CASES {
        let family = case.family;
        let locked = format!("{dir_text}/{family}-locked.{}", case.extension);
        let mut args = command_line(
            family,
            case.first_write,
            &[("{corpus}", &corpus_dir), ("{edits}", &edits)],
        );
        args.extend(["--encrypt".into(), "-o".into(), locked.clone()]);
        assert!(run_owned(&args, &env).status.success(), "{family}");

        let kept = format!("{dir_text}/{family}-kept.{}", case.extension);
        let mut args = command_line(
            family,
            case.second_write,
            &[("{in}", &locked), ("{edits}", &edits)],
        );
        args.extend(["-o".into(), kept.clone()]);
        let made = run_owned(&args, &env);
        assert!(made.status.success(), "{family}: {}", stderr(&made));
        assert!(
            fs::read(&kept)
                .unwrap()
                .starts_with(&[0xD0, 0xCF, 0x11, 0xE0]),
            "{family}: the output of a protected input is plain"
        );
        let shown = run(&[family, case.read, kept.as_str()], &env);
        assert!(shown.status.success(), "{family}: {}", stderr(&shown));
        assert!(stdout(&shown).contains(case.second_shows), "{family}");

        let plain = format!("{dir_text}/{family}-plain.{}", case.extension);
        let mut args = command_line(
            family,
            case.second_write,
            &[("{in}", &locked), ("{edits}", &edits)],
        );
        args.extend(["--decrypt".into(), "-o".into(), plain.clone()]);
        let made = run_owned(&args, &env);
        assert!(made.status.success(), "{family}: {}", stderr(&made));
        assert!(
            fs::read(&plain).unwrap().starts_with(b"PK"),
            "{family}: --decrypt wrote a protected file"
        );
        let shown = run(&[family, case.read, plain.as_str()], &[]);
        assert!(shown.status.success(), "{family}: {}", stderr(&shown));
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_existing_output_names_force_only_on_a_command_that_has_it() {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-exists-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let existing = dir.join("exists.docx");
    fs::write(&existing, b"x").unwrap();
    let existing = existing.to_str().unwrap();
    let source = format!("{}word/report.docx", corpus(""));
    // `replace` has no --force.
    let refused = run(
        &[
            "docx", "replace", &source, "-p", "Summary", "-v", "x", "-o", existing,
        ],
        &[],
    );
    assert!(!refused.status.success());
    assert!(
        stderr(&refused).contains("output already exists"),
        "{}",
        stderr(&refused)
    );
    assert!(
        !stderr(&refused).contains("--force"),
        "{}",
        stderr(&refused)
    );
    // `convert` has it.
    let refused = run(
        &["docx", "convert", &source, "-t", "md", "-o", existing],
        &[],
    );
    assert!(!refused.status.success());
    assert!(stderr(&refused).contains("--force"), "{}", stderr(&refused));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn encrypt_is_refused_for_an_output_that_is_not_a_document() {
    let dir =
        std::env::temp_dir().join(format!("oxoffice-cli-encrypt-text-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let output = dir.join("report.md");
    let source = format!("{}word/report.docx", corpus(""));
    let refused = run(
        &[
            "docx",
            "convert",
            &source,
            "-t",
            "md",
            "--encrypt",
            "-o",
            output.to_str().unwrap(),
        ],
        &[("OXOFFICE_PASSWORD", "secret")],
    );
    assert!(!refused.status.success());
    assert!(stderr(&refused).contains("--encrypt only protects a document or workbook"));
    assert!(!output.exists());
    let _ = fs::remove_dir_all(&dir);
}

fn is_protected(path: &str) -> bool {
    fs::read(path)
        .unwrap()
        .starts_with(&[0xD0, 0xCF, 0x11, 0xE0])
}

#[test]
fn fill_values_writes_a_protected_input_protected() {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-fill-kept-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let dir_text = dir.to_str().unwrap().to_owned();
    let form = format!("{}word/form.docx", corpus(""));
    let env = [("OXOFFICE_PASSWORD", "secret")];
    let locked = format!("{dir_text}/locked.docx");
    let made = run(
        &[
            "docx",
            "fill",
            &form,
            "--tag",
            "date_of_incorporation=2015-01-02",
            "--encrypt",
            "-o",
            &locked,
        ],
        &env,
    );
    assert!(made.status.success(), "{}", stderr(&made));
    let values = format!("{dir_text}/values.json");
    fs::write(&values, r#"{"date_of_incorporation": "2016-01-02"}"#).unwrap();
    for (name, extra) in [
        ("tag", ["--tag", "date_of_incorporation=2017-01-02"]),
        ("values", ["--values", values.as_str()]),
    ] {
        let out = format!("{dir_text}/{name}.docx");
        let filled = run(
            &["docx", "fill", &locked, extra[0], extra[1], "-o", &out],
            &env,
        );
        assert!(filled.status.success(), "{name}: {}", stderr(&filled));
        assert!(
            is_protected(&out),
            "fill --{name} wrote a protected input plain"
        );
        let plain = format!("{dir_text}/{name}-plain.docx");
        let filled = run(
            &[
                "docx",
                "fill",
                &locked,
                extra[0],
                extra[1],
                "--decrypt",
                "-o",
                &plain,
            ],
            &env,
        );
        assert!(filled.status.success(), "{name}: {}", stderr(&filled));
        assert!(
            !is_protected(&plain),
            "fill --{name} --decrypt wrote it protected"
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_protected_output_takes_the_class_its_extension_names() {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-class-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let dir_text = dir.to_str().unwrap().to_owned();
    let env = [("OXOFFICE_PASSWORD", "secret")];
    let corpus_dir = corpus("");

    let locked = format!("{dir_text}/locked.docx");
    let made = run(
        &[
            "docx",
            "replace",
            &format!("{corpus_dir}word/report.docx"),
            "-p",
            "Summary",
            "-v",
            "Overview",
            "--encrypt",
            "-o",
            &locked,
        ],
        &env,
    );
    assert!(made.status.success(), "{}", stderr(&made));
    for flag in [None, Some("--encrypt")] {
        let template = format!("{dir_text}/out{}.dotx", flag.unwrap_or(""));
        let mut args = vec![
            "docx", "replace", &locked, "-p", "Overview", "-v", "Digest", "-o", &template,
        ];
        args.extend(flag);
        let done = run(&args, &env);
        assert!(done.status.success(), "{}", stderr(&done));
        assert!(is_protected(&template));
        let opened = oxoffice_docx::Document::open_encrypted(&template, "secret").unwrap();
        assert_eq!(
            opened.package_class().unwrap(),
            oxoffice_docx::WordPackageClass::Template,
            "{flag:?}"
        );
    }

    let locked = format!("{dir_text}/locked.pptx");
    let made = run(
        &[
            "pptx",
            "replace",
            &format!("{corpus_dir}powerpoint/deck.pptx"),
            "-p",
            "Highlights",
            "-v",
            "Overview",
            "--encrypt",
            "-o",
            &locked,
        ],
        &env,
    );
    assert!(made.status.success(), "{}", stderr(&made));
    for flag in [None, Some("--encrypt")] {
        let show = format!("{dir_text}/out{}.ppsx", flag.unwrap_or(""));
        let mut args = vec![
            "pptx", "replace", &locked, "-p", "Overview", "-v", "Digest", "-o", &show,
        ];
        args.extend(flag);
        let done = run(&args, &env);
        assert!(done.status.success(), "{}", stderr(&done));
        let opened = oxoffice_pptx::Presentation::open_encrypted(&show, "secret").unwrap();
        assert_eq!(
            opened.package_class().unwrap(),
            oxoffice_pptx::PresentationPackageClass::Slideshow,
            "{flag:?}"
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn encrypt_and_decrypt_are_refused_on_a_command_that_writes_no_document() {
    let source = format!("{}word/report.docx", corpus(""));
    for flag in ["--encrypt", "--decrypt"] {
        let refused = run(&["docx", "text", &source, flag], &[]);
        assert_eq!(refused.status.code(), Some(2), "{flag}");
        assert!(
            stderr(&refused).contains(&format!("{flag} applies to a command that writes")),
            "{flag}: {}",
            stderr(&refused)
        );
        assert!(stdout(&refused).is_empty(), "{flag} ran the command");
    }
}

#[test]
fn encrypt_and_decrypt_are_both_refused_for_an_output_that_is_not_a_document() {
    let dir = std::env::temp_dir().join(format!("oxoffice-cli-decrypt-md-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let source = format!("{}word/report.docx", corpus(""));
    for flag in ["--encrypt", "--decrypt"] {
        let output = dir.join(format!("report{flag}.md"));
        let refused = run(
            &[
                "docx",
                "convert",
                &source,
                "-t",
                "md",
                flag,
                "-o",
                output.to_str().unwrap(),
            ],
            &[("OXOFFICE_PASSWORD", "secret")],
        );
        assert!(!refused.status.success(), "{flag}");
        assert!(
            stderr(&refused).contains(&format!("{flag} only")),
            "{flag}: {}",
            stderr(&refused)
        );
        assert!(!output.exists(), "{flag} wrote a file");
    }
    let _ = fs::remove_dir_all(&dir);
}

mod system {
    use super::*;

    #[test]
    fn encrypted_files_round_trip_through_a_read_and_a_write_command() {
        let dir =
            std::env::temp_dir().join(format!("oxoffice-cli-password-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let dir_text = dir.to_str().unwrap().to_owned();
        let edits = format!("{dir_text}/edits.json");
        fs::write(&edits, r#"[{"add_sheet": "Beta"}]"#).unwrap();
        let corpus_dir = corpus("");

        for case in CASES {
            let family = case.family;
            let locked = format!("{dir_text}/{family}-locked.{}", case.extension);
            let again = format!("{dir_text}/{family}-again.{}", case.extension);

            // Written protected by a command of the format.
            let mut args = command_line(
                family,
                case.first_write,
                &[("{corpus}", &corpus_dir), ("{edits}", &edits)],
            );
            args.extend(["--encrypt".into(), "-o".into(), locked.clone()]);
            let made = run_owned(&args, &[("OXOFFICE_PASSWORD", "secret")]);
            assert!(made.status.success(), "{family}: {}", stderr(&made));
            assert!(
                fs::read(&locked)
                    .unwrap()
                    .starts_with(&[0xD0, 0xCF, 0x11, 0xE0]),
                "{family}: not a protected file"
            );

            // Read with the password, refused without it, refused with another.
            let read_locked = [family, case.read, locked.as_str()];
            let shown = run(&read_locked, &[("OXOFFICE_PASSWORD", "secret")]);
            assert!(shown.status.success(), "{family}: {}", stderr(&shown));
            assert!(stdout(&shown).contains(case.first_shows), "{family}");
            if family == "docx" {
                // The commands that read the package themselves open it too.
                let json = run(
                    &["docx", "text", "--json", locked.as_str()],
                    &[("OXOFFICE_PASSWORD", "secret")],
                );
                assert!(json.status.success(), "{}", stderr(&json));
            }
            let missing = run(&read_locked, &[]);
            assert!(!missing.status.success(), "{family}");
            assert!(stderr(&missing).contains("OXOFFICE_PASSWORD"), "{family}");
            let wrong = run(&read_locked, &[("OXOFFICE_PASSWORD", "other")]);
            assert!(!wrong.status.success(), "{family}");
            assert_eq!(stderr(&wrong).trim(), "Error: invalid password", "{family}");

            // Written again from the protected file, under a new password.
            let mut args = command_line(
                family,
                case.second_write,
                &[("{in}", &locked), ("{edits}", &edits)],
            );
            args.extend(["--encrypt".into(), "-o".into(), again.clone()]);
            let env = [
                ("OXOFFICE_PASSWORD", "secret"),
                ("OXOFFICE_NEW_PASSWORD", "fresh"),
            ];
            let rewritten = run_owned(&args, &env);
            assert!(
                rewritten.status.success(),
                "{family}: {}",
                stderr(&rewritten)
            );
            let read_again = [family, case.read, again.as_str()];
            let old = run(&read_again, &[("OXOFFICE_PASSWORD", "secret")]);
            assert!(!old.status.success(), "{family}: the old password opens it");
            let shown = run(&read_again, &[("OXOFFICE_PASSWORD", "fresh")]);
            assert!(shown.status.success(), "{family}: {}", stderr(&shown));
            assert!(stdout(&shown).contains(case.second_shows), "{family}");

            // --encrypt with no password is refused and writes nothing.
            let refused_path = format!("{dir_text}/{family}-refused.{}", case.extension);
            let mut args = command_line(
                family,
                case.first_write,
                &[("{corpus}", &corpus_dir), ("{edits}", &edits)],
            );
            args.extend(["--encrypt".into(), "-o".into(), refused_path.clone()]);
            let refused = run_owned(&args, &[]);
            assert!(!refused.status.success(), "{family}");
            assert!(
                stderr(&refused).contains("--encrypt needs a password"),
                "{family}"
            );
            assert!(!Path::new(&refused_path).exists(), "{family}: wrote a file");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_password_variable_that_is_not_text_is_reported_as_such() {
        use std::os::unix::ffi::OsStrExt;
        let source = format!("{}word/report.docx", corpus(""));
        let target = std::env::temp_dir()
            .join(format!("oxoffice-cli-not-text-{}.docx", std::process::id()))
            .to_str()
            .unwrap()
            .to_owned();
        let output = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
            .args([
                "docx",
                "replace",
                &source,
                "-p",
                "Summary",
                "-v",
                "x",
                "--encrypt",
                "-o",
                &target,
            ])
            .env(
                "OXOFFICE_PASSWORD",
                std::ffi::OsStr::from_bytes(&[0xff, 0xfe]),
            )
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(
            stderr(&output).contains("OXOFFICE_PASSWORD environment variable is not valid UTF-8")
        );
    }
}
