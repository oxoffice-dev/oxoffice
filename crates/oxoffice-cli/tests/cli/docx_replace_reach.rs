//! `oxoffice docx replace` refuses a placeholder left out of its
//! replacement's reach, names where it is left and writes nothing, and
//! publishes with `--allow-unreached`, on the Word and Google Docs files of
//! the corpus.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use oxoffice_opc::OpcPackage;

/// ACME once in a plain paragraph, then cut by the edge of a content control.
const SPLIT: &str = r#"<w:p><w:r><w:t>ACME plain</w:t></w:r></w:p><w:p><w:r><w:t>AC</w:t></w:r><w:sdt><w:sdtContent><w:r><w:t>ME control</w:t></w:r></w:sdtContent></w:sdt></w:p>"#;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "oxoffice-cli-replace-reach-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch folder");
        Self(dir)
    }

    /// The corpus report of `producer` with the split ACME before its last
    /// section properties.
    fn split_report(&self, producer: &str) -> PathBuf {
        self.report_with(producer, SPLIT, producer)
    }

    /// The corpus report of `producer` with `body` before its last section
    /// properties, saved as `name`.
    fn report_with(&self, producer: &str, body: &str, name: &str) -> PathBuf {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/corpus/files")
            .join(producer)
            .join("report.docx");
        let mut package = OpcPackage::from_reader(Cursor::new(fs::read(source).unwrap())).unwrap();
        let main =
            String::from_utf8(package.get_part("/word/document.xml").unwrap().to_vec()).unwrap();
        let at = main.rfind("<w:sectPr").unwrap();
        package.set_part(
            "/word/document.xml",
            format!("{}{body}{}", &main[..at], &main[at..]).into_bytes(),
        );
        let path = self.0.join(format!("{name}.docx"));
        package.save(&path).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn oxoffice(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args(args)
        .output()
        .expect("oxoffice runs")
}

#[test]
fn replace_refuses_a_placeholder_left_out_of_reach_and_writes_nothing() {
    let scratch = Scratch::new("refused");
    for producer in ["word", "google"] {
        let input = scratch.split_report(producer);
        let output = scratch.0.join(format!("{producer}-out.docx"));
        let (input, output) = (input.to_str().unwrap(), output.to_str().unwrap());
        let refused = oxoffice(&[
            "docx", "replace", input, "-p", "ACME", "-v", "Globex", "-o", output,
        ]);
        assert!(!refused.status.success(), "{producer}");
        let message = String::from_utf8_lossy(&refused.stderr);
        assert!(
            message.contains(
                "1 occurrence(s) of \"ACME\" left after its replacement, out of its reach: \
                 /word/document.xml: \"ACME control\""
            ) && message.contains("--allow-unreached"),
            "{producer}: {message}"
        );
        assert!(
            !Path::new(output).exists(),
            "{producer}: nothing is written"
        );

        let allowed = oxoffice(&[
            "docx",
            "replace",
            input,
            "-p",
            "ACME",
            "-v",
            "Globex",
            "--expect",
            "1",
            "--allow-unreached",
            "-o",
            output,
        ]);
        assert!(
            allowed.status.success(),
            "{producer}: {}",
            String::from_utf8_lossy(&allowed.stderr)
        );
        let left = oxoffice(&["docx", "count", output, "ACME"]);
        assert_eq!(
            String::from_utf8(left.stdout).unwrap(),
            "body: 1\ntotal: 1\noutside comments: 1\n"
        );
    }
}

#[test]
fn replace_map_names_the_pair_left_out_of_reach() {
    let scratch = Scratch::new("map");
    let input = scratch.split_report("word");
    let map = scratch.0.join("pairs.json");
    fs::write(
        &map,
        r#"[{"placeholder": "Northwind", "value": "Southwind", "expect": 1},
            {"placeholder": "ACME", "value": "Globex"}]"#,
    )
    .unwrap();
    let output = scratch.0.join("out.docx");
    let refused = oxoffice(&[
        "docx",
        "replace",
        input.to_str().unwrap(),
        "--map",
        map.to_str().unwrap(),
        "-o",
        output.to_str().unwrap(),
    ]);
    assert!(!refused.status.success());
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("pair 2: 1 occurrence(s) of \"ACME\"")
    );
    assert!(!output.exists());
}

#[test]
fn replace_map_with_a_wrong_count_writes_nothing_and_leaves_the_input_as_it_was() {
    let scratch = Scratch::new("count");
    let input = scratch.split_report("google");
    let before = fs::read(&input).unwrap();
    let map = scratch.0.join("pairs.json");
    fs::write(
        &map,
        r#"[{"placeholder": "ACME plain", "value": "Globex plain", "expect": 1},
            {"placeholder": "Northwind", "value": "Southwind", "expect": 7}]"#,
    )
    .unwrap();
    let output = scratch.0.join("out.docx");
    let refused = oxoffice(&[
        "docx",
        "replace",
        input.to_str().unwrap(),
        "--map",
        map.to_str().unwrap(),
        "-o",
        output.to_str().unwrap(),
    ]);
    assert!(!refused.status.success());
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(
        stderr.contains("pair 2: expected 7 replacement(s) of \"Northwind\", found 1"),
        "{stderr}"
    );
    assert!(!output.exists(), "the first pair is not published alone");
    assert_eq!(fs::read(&input).unwrap(), before);
}

#[test]
fn allow_unreached_with_regex_leaves_a_match_across_an_edge_and_names_it() {
    let scratch = Scratch::new("regex");
    let input = scratch.split_report("word");
    let output = scratch.0.join("out.docx");
    let usage = oxoffice(&[
        "docx",
        "replace",
        input.to_str().unwrap(),
        "-p",
        "AC.E",
        "-v",
        "Globex",
        "--regex",
        "--allow-unreached",
        "-o",
        output.to_str().unwrap(),
    ]);
    let stderr = String::from_utf8_lossy(&usage.stderr);
    assert!(usage.status.success(), "{stderr}");
    assert!(
        stderr.contains("Warning: pair 1: the match \"ACME\" in the paragraph \"ACME control\" runs across the edge of a content control; left as it is"),
        "{stderr}"
    );
    assert!(
        String::from_utf8_lossy(&usage.stdout).contains("Replaced 1 occurrence(s)"),
        "the plain ACME is replaced"
    );
    assert!(output.exists());
}

#[test]
fn replace_on_a_document_the_check_cannot_read_points_at_allow_unreached() {
    let scratch = Scratch::new("unreadable");
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/files/word/report.docx");
    let mut package = OpcPackage::from_reader(Cursor::new(fs::read(source).unwrap())).unwrap();
    package.remove_part("/word/header1.xml").unwrap();
    let input = scratch.0.join("no-header.docx");
    package.save(&input).unwrap();
    let output = scratch.0.join("out.docx");
    let (input, output) = (input.to_str().unwrap(), output.to_str().unwrap());
    let refused = oxoffice(&[
        "docx", "replace", input, "-p", "Summary", "-v", "Overview", "-o", output,
    ]);
    assert!(!refused.status.success());
    assert!(
        String::from_utf8_lossy(&refused.stderr)
            .contains("cannot be checked, as a story does not read")
            && String::from_utf8_lossy(&refused.stderr).contains("--allow-unreached"),
        "{}",
        String::from_utf8_lossy(&refused.stderr)
    );
    assert!(!Path::new(output).exists());
    let allowed = oxoffice(&[
        "docx",
        "replace",
        input,
        "-p",
        "Summary",
        "-v",
        "Overview",
        "--allow-unreached",
        "-o",
        output,
    ]);
    assert!(
        allowed.status.success(),
        "{}",
        String::from_utf8_lossy(&allowed.stderr)
    );
}

/// With `--track-author`, each whole match is written as a deletion and its
/// value as an insertion by that author, dated as the flags say: accepting
/// them gives the untracked replacement, rejecting them the input. The date
/// flags need an author and exclude each other; a refusal writes nothing.
#[test]
fn replace_with_a_track_author_writes_tracked_changes() {
    let scratch = Scratch::new("tracked");
    let map = scratch.0.join("pairs.json");
    fs::write(
        &map,
        r#"[{"placeholder": "previous quarter", "value": "previous term", "expect": 1},
            {"placeholder": "Support response times", "value": "Support reply times", "expect": 1}]"#,
    )
    .unwrap();
    let map = map.to_str().unwrap();
    const AT: &str = "2026-11-27T10:00:00Z";
    // The replacement's own arguments, its tracking flags, and the
    // revisions written (kind, text) at the date given, or the refusal.
    type Case<'a> = (
        &'a [&'a str],
        &'a [&'a str],
        Result<&'a [(&'a str, &'a str)], &'a str>,
    );
    let cases: [Case; 7] = [
        (
            &[
                "-p",
                "previous quarter",
                "-v",
                "previous term",
                "--expect",
                "1",
            ],
            &["--track-author", "Rev", "--track-timestamp", AT],
            Ok(&[
                ("deletion", "previous quarter"),
                ("insertion", "previous term"),
            ]),
        ),
        (
            &[
                "--regex",
                "-p",
                r"grew by (\d+) %",
                "-v",
                "grew by $1 percent",
            ],
            &["--track-author", "Rev", "--track-undated"],
            Ok(&[
                ("deletion", "grew by 12 %"),
                ("insertion", "grew by 12 percent"),
            ]),
        ),
        (
            &["--map", map],
            &["--track-author", "Rev", "--track-timestamp", AT],
            Ok(&[
                ("deletion", "Support response times"),
                ("insertion", "Support reply times"),
                ("deletion", "previous quarter"),
                ("insertion", "previous term"),
            ]),
        ),
        (
            &["-p", "quarter", "-v", "term"],
            &["--track-author", "Rev", "--track-timestamp", "27/11/2026"],
            Err("timestamp"),
        ),
        (
            &["-p", "quarter", "-v", "term"],
            &["--track-timestamp", AT],
            Err("--track-author"),
        ),
        (
            &["-p", "quarter", "-v", "term"],
            &["--track-undated"],
            Err("--track-author"),
        ),
        (
            &["-p", "quarter", "-v", "term"],
            &[
                "--track-author",
                "Rev",
                "--track-timestamp",
                AT,
                "--track-undated",
            ],
            Err("cannot be used with"),
        ),
    ];
    for producer in ["word", "google"] {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/corpus/files")
            .join(producer)
            .join("report.docx");
        let source = source.to_str().unwrap();
        // The input's text, read once for every case that compares with it.
        let source_text = oxoffice(&["docx", "text", source]).stdout;
        for (case, (replace, track, outcome)) in cases.iter().enumerate() {
            let path = |name: &str| scratch.0.join(format!("{producer}-{case}-{name}.docx"));
            let (tracked, plain, accepted, rejected) = (
                path("tracked"),
                path("plain"),
                path("accepted"),
                path("rejected"),
            );
            let [tracked, plain, accepted, rejected] =
                [&tracked, &plain, &accepted, &rejected].map(|path| path.to_str().unwrap());
            let args = [
                &["docx", "replace", source][..],
                replace,
                track,
                &["--json", "-o", tracked],
            ]
            .concat();
            let replaced = oxoffice(&args);
            let stderr = String::from_utf8_lossy(&replaced.stderr);
            let expected = match outcome {
                Err(message) => {
                    assert!(!replaced.status.success(), "{producer} {case}");
                    assert!(stderr.contains(message), "{producer} {case}: {stderr}");
                    assert!(!Path::new(tracked).exists(), "{producer} {case}");
                    continue;
                }
                Ok(expected) => expected,
            };
            assert!(replaced.status.success(), "{producer} {case}: {stderr}");
            let record: serde_json::Value = serde_json::from_slice(&replaced.stdout).unwrap();
            let ids = record["revision_ids"].as_array().unwrap().clone();
            let listed: serde_json::Value = serde_json::from_slice(
                &oxoffice(&["docx", "revision", "list", tracked, "--json"]).stdout,
            )
            .unwrap();
            let date = if track.contains(&AT) {
                serde_json::json!(AT)
            } else {
                serde_json::Value::Null
            };
            let written = listed["revisions"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|revision| ids.contains(&revision["id"]))
                .map(|revision| {
                    assert_eq!(revision["author"], "Rev", "{producer} {case}");
                    assert_eq!(revision["timestamp"], date, "{producer} {case}");
                    (
                        revision["kind"].as_str().unwrap().to_owned(),
                        revision["text"].as_str().unwrap().to_owned(),
                    )
                })
                .collect::<Vec<_>>();
            let expected = expected
                .iter()
                .map(|(kind, text)| (kind.to_string(), text.to_string()))
                .collect::<Vec<_>>();
            assert_eq!(written, expected, "{producer} {case}");
            let text = |path: &str| oxoffice(&["docx", "text", path]).stdout;
            let untracked = [&["docx", "replace", source][..], replace, &["-o", plain]].concat();
            assert!(oxoffice(&untracked).status.success(), "{producer} {case}");
            assert!(
                oxoffice(&["docx", "revision", "accept", tracked, "-o", accepted])
                    .status
                    .success()
            );
            assert!(
                oxoffice(&["docx", "revision", "reject", tracked, "-o", rejected])
                    .status
                    .success()
            );
            assert_eq!(text(accepted), text(plain), "{producer} {case}: accepted");
            assert_eq!(text(rejected), source_text, "{producer} {case}: rejected");
        }
    }
}

#[test]
fn replace_with_regex_refuses_a_match_across_the_edge_of_a_control_and_writes_nothing() {
    let scratch = Scratch::new("regex-straddle");
    let input = scratch.split_report("word");
    let output = scratch.0.join("out.docx");
    let refused = oxoffice(&[
        "docx",
        "replace",
        input.to_str().unwrap(),
        "--regex",
        "-p",
        "AC.E",
        "-v",
        "Globex",
        "-o",
        output.to_str().unwrap(),
    ]);
    assert!(!refused.status.success());
    let message = String::from_utf8_lossy(&refused.stderr);
    assert!(
        message.contains("pair 1: ") && message.contains("content control"),
        "{message}"
    );
    assert!(!output.exists());
}

#[test]
fn replace_with_regex_refuses_a_match_across_the_edge_of_a_complex_field_and_writes_nothing() {
    let scratch = Scratch::new("regex-field");
    // ACME once in a plain paragraph, then cut by the start of a PAGE field
    // whose result reads "ME x".
    let input = scratch.report_with(
        "word",
        concat!(
            r#"<w:p><w:r><w:t>ACME plain</w:t></w:r></w:p><w:p><w:r><w:t>AC</w:t></w:r>"#,
            r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> PAGE </w:instrText></w:r>"#,
            r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>ME x</w:t></w:r>"#,
            r#"<w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
        ),
        "field",
    );
    let output = scratch.0.join("out.docx");
    let refused = oxoffice(&[
        "docx",
        "replace",
        input.to_str().unwrap(),
        "--regex",
        "-p",
        "AC.E",
        "-v",
        "Globex",
        "-o",
        output.to_str().unwrap(),
    ]);
    assert!(!refused.status.success());
    let message = String::from_utf8_lossy(&refused.stderr);
    assert!(
        message.contains("pair 1: the match \"ACME\"") && message.contains("edge of a field"),
        "{message}"
    );
    assert!(!output.exists());
}

#[test]
fn allow_unreached_with_every_occurrence_out_of_reach_says_so_and_writes_nothing() {
    let scratch = Scratch::new("all-unreached");
    let cut = SPLIT
        .split_once("</w:p>")
        .map(|(_, cut)| cut)
        .expect("the cut paragraph");
    let input = scratch.report_with("word", cut, "cut");
    let output = scratch.0.join("out.docx");
    let refused = oxoffice(&[
        "docx",
        "replace",
        input.to_str().unwrap(),
        "-p",
        "ACME",
        "-v",
        "Globex",
        "--allow-unreached",
        "-o",
        output.to_str().unwrap(),
    ]);
    assert!(!refused.status.success());
    let message = String::from_utf8_lossy(&refused.stderr);
    assert!(
        message.contains(
            "pair 1: the 1 occurrence(s) of \"ACME\" are all out of the replacement's reach"
        ) && message.contains("--expect 0"),
        "{message}"
    );
    assert!(!output.exists());
}

/// "ZX1" as the result of a PAGE field, and in plain text.
const FIELD_AND_PLAIN: &str = concat!(
    r#"<w:p><w:r><w:t xml:space="preserve">Page </w:t></w:r>"#,
    r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText> PAGE </w:instrText></w:r>"#,
    r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>ZX1</w:t></w:r>"#,
    r#"<w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
    r#"<w:p><w:r><w:t>ZX1 plain</w:t></w:r></w:p>"#,
);

#[test]
fn allow_unreached_leaves_a_field_result_names_it_and_replaces_the_others_with_or_without_regex() {
    let scratch = Scratch::new("allow-field");
    let input = scratch.report_with("word", FIELD_AND_PLAIN, "field");
    let input = input.to_str().unwrap();
    let named = "Warning: pair 1: the match \"ZX1\" in the paragraph \"Page ZX1\" is the result of a field; left as it is";
    let run = |pattern: &[&str], extra: &[&str], name: &str| {
        let output = scratch.0.join(format!("{name}.docx"));
        let mut args = vec!["docx", "replace", input];
        args.extend_from_slice(pattern);
        args.extend_from_slice(&["-v", "Done", "-o", output.to_str().unwrap()]);
        args.extend_from_slice(extra);
        (oxoffice(&args), output)
    };
    // Refused by default, naming the way out, and nothing written.
    let (refused, output) = run(&["--regex", "-p", r"ZX\d"], &[], "regex-refused");
    let message = String::from_utf8_lossy(&refused.stderr);
    assert!(
        !refused.status.success()
            && message.contains(
                "pair 1: the match \"ZX1\" in the paragraph \"Page ZX1\" is the result of a field"
            )
            && message
                .contains("pass --allow-unreached to leave it as it is and replace the others"),
        "{message}"
    );
    assert!(!output.exists());
    let (refused, output) = run(&["-p", "ZX1"], &[], "literal-refused");
    let message = String::from_utf8_lossy(&refused.stderr);
    assert!(
        !refused.status.success() && message.contains("pass --allow-unreached"),
        "{message}"
    );
    assert!(!output.exists());
    // Allowed, with or without --regex, tracked or not: the plain ZX1 is
    // replaced, the field's is left, out of the count, and named.
    for (pattern, extra, name) in [
        (&["--regex", "-p", r"ZX\d"][..], &[][..], "regex"),
        (&["-p", "ZX1"][..], &[][..], "literal"),
        (
            &["--regex", "-p", r"ZX\d"][..],
            &["--track-author", "Rev"][..],
            "tracked",
        ),
    ] {
        let mut extra = extra.to_vec();
        extra.extend_from_slice(&["--allow-unreached", "--json"]);
        let (allowed, output) = run(pattern, &extra, name);
        let stderr = String::from_utf8_lossy(&allowed.stderr);
        assert!(allowed.status.success(), "{name}: {stderr}");
        assert_eq!(stderr.matches(named).count(), 1, "{name}: {stderr}");
        let data: serde_json::Value = serde_json::from_slice(&allowed.stdout).unwrap();
        assert_eq!(data["pairs"][0]["count"], 1, "{name}: {data}");
        assert_eq!(data["total_count"], 1, "{name}");
        let left = data["left"].as_array().expect("a left list");
        assert_eq!(left.len(), 1, "{name}: {data}");
        assert_eq!(left[0]["index"], 0);
        assert_eq!(left[0]["text"], "ZX1");
        assert_eq!(left[0]["paragraph"], "Page ZX1");
        assert_eq!(left[0]["place"], "is the result of a field");
        if name != "tracked" {
            let text = String::from_utf8_lossy(
                &oxoffice(&["docx", "text", output.to_str().unwrap()]).stdout,
            )
            .into_owned();
            assert!(
                text.contains("Page ZX1") && text.contains("Done plain"),
                "{name}: {text}"
            );
        }
    }
}

/// A new document whose body is `body`, saved as `name` in `scratch`: no
/// other text, so a pattern such as `\d+` meets only what `body` holds.
fn new_with(scratch: &Scratch, body: &str, name: &str) -> PathBuf {
    let bytes = oxoffice_docx::Document::new().to_bytes().unwrap();
    let mut package = OpcPackage::from_reader(Cursor::new(bytes)).unwrap();
    let main = String::from_utf8(package.get_part("/word/document.xml").unwrap().to_vec()).unwrap();
    let at = main.rfind("<w:sectPr").unwrap();
    package.set_part(
        "/word/document.xml",
        format!("{}{body}{}", &main[..at], &main[at..]).into_bytes(),
    );
    let path = scratch.0.join(format!("{name}.docx"));
    package.save(&path).unwrap();
    path
}

/// One entry of a table of contents as Word writes it: the heading and a
/// tab in a hyperlink, with the PAGEREF of the page number inside it.
fn word_toc_entry(heading: &str, page: &str) -> String {
    let hidden = "<w:rPr><w:noProof/><w:webHidden/></w:rPr>";
    format!(
        concat!(
            r#"<w:hyperlink w:anchor="_Toc{heading}" w:history="1"><w:r><w:t>{heading}</w:t></w:r>"#,
            r#"<w:r>{hidden}<w:tab/></w:r><w:r>{hidden}<w:fldChar w:fldCharType="begin"/></w:r>"#,
            r#"<w:r>{hidden}<w:instrText xml:space="preserve"> PAGEREF _Toc{heading} \h </w:instrText></w:r>"#,
            r#"<w:r>{hidden}<w:fldChar w:fldCharType="separate"/></w:r><w:r>{hidden}<w:t>{page}</w:t></w:r>"#,
            r#"<w:r>{hidden}<w:fldChar w:fldCharType="end"/></w:r></w:hyperlink>"#,
        ),
        heading = heading,
        hidden = hidden,
        page = page,
    )
}

/// A table of contents as Word writes it, in its block control: the TOC
/// field opens in the first entry's paragraph and ends in a paragraph of
/// its own. Then its two headings and "Version 1".
fn word_toc() -> String {
    format!(
        concat!(
            r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="Table of Contents"/></w:docPartObj></w:sdtPr><w:sdtContent>"#,
            r#"<w:p><w:pPr><w:pStyle w:val="TOC1"/></w:pPr><w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
            r#"<w:r><w:instrText xml:space="preserve"> TOC \o "1-3" \h \z \u </w:instrText></w:r>"#,
            r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r>{}</w:p>"#,
            r#"<w:p><w:pPr><w:pStyle w:val="TOC1"/></w:pPr>{}</w:p>"#,
            r#"<w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p></w:sdtContent></w:sdt>"#,
            r#"<w:p><w:bookmarkStart w:id="901" w:name="_TocIntro"/><w:r><w:t>Intro</w:t></w:r><w:bookmarkEnd w:id="901"/></w:p>"#,
            r#"<w:p><w:bookmarkStart w:id="902" w:name="_TocMethods"/><w:r><w:t>Methods</w:t></w:r><w:bookmarkEnd w:id="902"/></w:p>"#,
            r#"<w:p><w:r><w:t>Version 1</w:t></w:r></w:p>"#,
        ),
        word_toc_entry("Intro", "3"),
        word_toc_entry("Methods", "5"),
    )
}

#[test]
fn the_page_numbers_of_a_word_table_of_contents_are_refused_or_left_and_named() {
    let scratch = Scratch::new("word-toc");
    let input = new_with(&scratch, &word_toc(), "toc");
    let input = input.to_str().unwrap();
    let text = |path: &Path| {
        String::from_utf8_lossy(&oxoffice(&["docx", "text", path.to_str().unwrap()]).stdout)
            .into_owned()
    };
    let output = scratch.0.join("refused.docx");
    let refused = oxoffice(&[
        "docx",
        "replace",
        input,
        "--regex",
        "-p",
        r"\d+",
        "-v",
        "N",
        "-o",
        output.to_str().unwrap(),
    ]);
    let message = String::from_utf8_lossy(&refused.stderr);
    assert!(
        !refused.status.success()
            && message.contains(
                "pair 1: the match \"3\" in the paragraph \"Intro\t3\" is the result of a field"
            ),
        "{message}"
    );
    assert!(!output.exists());
    // Allowed: every page number is left, named, and unchanged; only the
    // plain digit is replaced.
    let output = scratch.0.join("allowed.docx");
    let allowed = oxoffice(&[
        "docx",
        "replace",
        input,
        "--regex",
        "-p",
        r"\d+",
        "-v",
        "N",
        "--allow-unreached",
        "--json",
        "-o",
        output.to_str().unwrap(),
    ]);
    let stderr = String::from_utf8_lossy(&allowed.stderr);
    assert!(allowed.status.success(), "{stderr}");
    let data: serde_json::Value = serde_json::from_slice(&allowed.stdout).unwrap();
    assert_eq!(data["total_count"], 1, "{data}");
    let left = data["left"]
        .as_array()
        .expect("a left list")
        .iter()
        .map(|left| {
            (
                left["text"].as_str().unwrap().to_owned(),
                left["paragraph"].as_str().unwrap().to_owned(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        left,
        [
            ("3".to_owned(), "Intro\t3".to_owned()),
            ("5".to_owned(), "Methods\t5".to_owned())
        ]
    );
    for named in [
        "\"3\" in the paragraph \"Intro\t3\"",
        "\"5\" in the paragraph \"Methods\t5\"",
    ] {
        assert!(stderr.contains(named), "{stderr}");
    }
    let written = text(&output);
    assert!(
        written.contains("Intro\t3")
            && written.contains("Methods\t5")
            && written.contains("Version N"),
        "{written}"
    );
    // The entries are copies of the headings: replaced with them.
    let output = scratch.0.join("heading.docx");
    let renamed = oxoffice(&[
        "docx",
        "replace",
        input,
        "-p",
        "Intro",
        "-v",
        "Introduction",
        "--expect",
        "2",
        "-o",
        output.to_str().unwrap(),
    ]);
    assert!(
        renamed.status.success(),
        "{}",
        String::from_utf8_lossy(&renamed.stderr)
    );
    assert!(text(&output).contains("Introduction\t3"));
}

mod system {
    use super::*;

    #[test]
    fn a_match_in_the_result_of_a_field_that_spans_paragraphs_is_refused() {
        let scratch = Scratch::new("ref-spans");
        let body = concat!(
            r#"<w:p><w:r><w:t xml:space="preserve">See </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
            r#"<w:r><w:instrText xml:space="preserve"> REF quote \h </w:instrText></w:r>"#,
            r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>ACME said</w:t></w:r></w:p>"#,
            r#"<w:p><w:r><w:t>ACME again</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
        );
        let input = new_with(&scratch, body, "ref");
        for regex in [false, true] {
            let output = scratch.0.join(format!("out-{regex}.docx"));
            let mut args = vec!["docx", "replace", input.to_str().unwrap()];
            if regex {
                args.push("--regex");
            }
            args.extend_from_slice(&["-p", "ACME", "-v", "Globex", "-o", output.to_str().unwrap()]);
            let refused = oxoffice(&args);
            let message = String::from_utf8_lossy(&refused.stderr);
            assert!(!refused.status.success(), "{regex}: {message}");
            let named = if regex {
                message.contains("the match \"ACME\" in the paragraph \"See ACME said\" is the result of a field (and 1 more)")
            } else {
                message.contains("See ACME said") && message.contains("ACME again")
            };
            assert!(named, "{regex}: {message}");
            assert!(!output.exists());
        }
    }
}
