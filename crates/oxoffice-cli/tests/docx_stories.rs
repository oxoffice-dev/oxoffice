//! `oxoffice docx count` counts a text by story kind, and `oxoffice docx text
//! --json` gives the style of the paragraphs of every story, on the Word and
//! Google Docs files of the corpus. The read commands keep their JSON keys,
//! and `oxoffice docx diff` shows what each producer changed in a corpus file
//! and nothing else.

use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use std::process::{Command, Output};

use oxoffice_opc::OpcPackage;
use serde_json::Value;

#[path = "support/snapshots.rs"]
mod snapshots;

use snapshots::{assert_keys, assert_snapshot, corpus, every_copy, snapshot_path};

fn report(producer: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/corpus/files")
        .join(producer)
        .join("report.docx")
}

fn docx(args: &[&str], file: &PathBuf) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .arg("docx")
        .arg(args[0])
        .arg(file)
        .args(&args[1..])
        .output()
        .expect("oxoffice runs")
}

fn json(output: &Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("JSON output")
}

#[test]
fn count_gives_each_story_kind_and_the_total() {
    for producer in ["word", "google"] {
        let file = report(producer);
        let record = json(&docx(&["count", "the", "--json"], &file));
        assert_eq!(record["text"], "the", "{producer}");
        assert_eq!(record["revision_view"], "accepted", "{producer}");
        let counts = record["counts"].as_object().unwrap();
        assert!(counts["body"].as_u64().unwrap() > 0, "{producer}: {record}");
        assert_eq!(counts["footer"], 1, "{producer}: 'the operations team'");
        let sum = counts
            .values()
            .map(|count| count.as_u64().unwrap())
            .sum::<u64>();
        assert_eq!(record["total"], sum, "{producer}");
        assert_eq!(
            record["outside_comments"], sum,
            "{producer}: 'the' is in no comment"
        );
        let finance = json(&docx(&["count", "finance", "--json"], &file));
        assert_eq!(
            (&finance["total"], &finance["outside_comments"]),
            (&serde_json::json!(1), &serde_json::json!(0)),
            "{producer}: the comment counts in the total only"
        );

        let plain = docx(&["count", "finance"], &file);
        assert!(plain.status.success(), "{producer}");
        assert_eq!(
            String::from_utf8(plain.stdout).unwrap(),
            "comment: 1\ntotal: 1\noutside comments: 0\n",
            "{producer}"
        );
    }
}

#[test]
fn count_of_an_absent_text_is_zero_and_of_an_empty_text_is_refused() {
    let file = report("word");
    let record = json(&docx(&["count", "not in the report", "--json"], &file));
    assert_eq!(record["total"], 0);
    assert!(record["counts"].as_object().unwrap().is_empty());
    assert!(!docx(&["count", ""], &file).status.success());
}

#[test]
fn text_json_gives_the_style_of_the_paragraphs_of_every_story() {
    for (producer, header_style) in [("word", Some("En-tte")), ("google", None)] {
        let record = json(&docx(&["text", "--json"], &report(producer)));
        let stories = record["stories"].as_array().unwrap();
        let header = stories
            .iter()
            .find(|story| story["kind"] == "header")
            .unwrap();
        assert_eq!(header["part_name"], "/word/header1.xml", "{producer}");
        let item = &header["items"][0];
        assert_eq!(item["kind"], "paragraph", "{producer}");
        assert_eq!(item["style"].as_str(), header_style, "{producer}");
        let comment = stories
            .iter()
            .find(|story| story["kind"] == "comment")
            .unwrap();
        assert!(comment["items"][0]["style"].is_null(), "{producer}");
        let heading = record["paragraphs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|paragraph| paragraph["text"] == "1. Highlights")
            .unwrap();
        assert!(heading["style"].is_string(), "{producer}");
    }
}

#[test]
fn text_json_gives_the_result_of_a_simple_field_in_its_run() {
    // "Page " and a PAGE field as Word writes it, and the same field typed
    // with tracked changes on, before the last section properties of the
    // Word report.
    let mut package =
        OpcPackage::from_reader(Cursor::new(fs::read(report("word")).unwrap())).unwrap();
    let main = String::from_utf8(package.get_part("/word/document.xml").unwrap().to_vec()).unwrap();
    let at = main.rfind("<w:sectPr").unwrap();
    let fields = concat!(
        r#"<w:p><w:r><w:t xml:space="preserve">Page </w:t></w:r>"#,
        r#"<w:fldSimple w:instr=" PAGE "><w:r><w:t>1</w:t></w:r></w:fldSimple></w:p>"#,
        r#"<w:p><w:r><w:t xml:space="preserve">Sheet </w:t></w:r>"#,
        r#"<w:ins w:id="901" w:author="A" w:date="2026-01-01T00:00:00Z">"#,
        r#"<w:fldSimple w:instr=" PAGE "><w:r><w:t>2</w:t></w:r></w:fldSimple>"#,
        r#"<w:r><w:t xml:space="preserve"> of 9</w:t></w:r></w:ins></w:p>"#,
    );
    package.set_part(
        "/word/document.xml",
        format!("{}{fields}{}", &main[..at], &main[at..]).into_bytes(),
    );
    let path = std::env::temp_dir().join(format!(
        "oxoffice-cli-simple-field-{}.docx",
        std::process::id()
    ));
    package.save(&path).unwrap();
    let record = json(&docx(&["text", "--json"], &path));
    let _ = fs::remove_file(&path);
    for (text, expected) in [
        ("Page 1", vec!["Page ", "1"]),
        ("Sheet 2 of 9", vec!["Sheet ", "2", " of 9"]),
    ] {
        let paragraph = record["paragraphs"]
            .as_array()
            .unwrap()
            .iter()
            .find(|paragraph| paragraph["text"] == text)
            .expect("the paragraph reads its field result");
        let runs = paragraph["runs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|run| run["text"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(runs, expected, "as Rust and Python read the runs");
    }
}

#[test]
fn a_header_table_reads_in_place_and_its_story_stays_one_json_entry() {
    // The Word report with a letterhead: a line, a one-row table, a line.
    let mut package =
        OpcPackage::from_reader(Cursor::new(fs::read(report("word")).unwrap())).unwrap();
    let header = package
        .parts
        .keys()
        .find(|part| part.starts_with("/word/header"))
        .expect("the report has a header")
        .clone();
    let line = |text: &str| format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>");
    let cell = |text: &str| format!("<w:tc>{}</w:tc>", line(text));
    package.set_part(
        &header,
        format!(
            concat!(
                r#"<w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">"#,
                r#"{}<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/><w:gridCol w:w="4000"/></w:tblGrid>"#,
                "<w:tr>{}{}</w:tr></w:tbl>{}</w:hdr>"
            ),
            line("Letterhead"),
            cell("Reference"),
            cell("NW-2026-114"),
            line("Confidential"),
        )
        .into_bytes(),
    );
    let path = std::env::temp_dir().join(format!(
        "oxoffice-cli-header-table-{}.docx",
        std::process::id()
    ));
    package.save(&path).unwrap();
    let plain = docx(&["text"], &path);
    let markdown_path = path.with_extension("md");
    let converted = Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args(["docx", "convert"])
        .arg(&path)
        .args(["--to", "md", "-o"])
        .arg(&markdown_path)
        .output()
        .expect("oxoffice runs");
    let record = json(&docx(&["text", "--json"], &path));
    let markdown = fs::read_to_string(&markdown_path).unwrap_or_default();
    let _ = fs::remove_file(&path);
    let _ = fs::remove_file(&markdown_path);
    assert!(
        converted.status.success(),
        "{}",
        String::from_utf8_lossy(&converted.stderr)
    );

    // Plain text and Markdown read the table where it sits.
    let in_order = |text: &str| {
        let at = |needle: &str| {
            text.find(needle)
                .unwrap_or_else(|| panic!("{needle}: {text}"))
        };
        at("Letterhead") < at("Reference")
            && at("Reference") < at("NW-2026-114")
            && at("NW-2026-114") < at("Confidential")
    };
    let plain = String::from_utf8(plain.stdout).unwrap();
    assert!(in_order(&plain), "{plain}");
    assert!(in_order(&markdown), "{markdown}");

    // JSON keeps one entry per story, its items in story order.
    let headers: Vec<&Value> = record["stories"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|story| story["part_name"] == header.as_str() && story["kind"] == "header")
        .collect();
    assert_eq!(headers.len(), 1, "{record}");
    let texts: Vec<&str> = headers[0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["text"].as_str().unwrap())
        .collect();
    assert_eq!(texts, ["Letterhead", "Confidential"]);
}

fn oxoffice(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_oxoffice"))
        .args(args)
        .output()
        .expect("oxoffice runs")
}

fn read_json(args: &[&str]) -> Value {
    json(&oxoffice(args))
}

fn path_of(file: &str) -> String {
    corpus(file).to_str().unwrap().to_owned()
}

#[test]
fn the_read_commands_keep_their_json_keys() {
    let contract = ["word/contract.docx", "google/contract.docx"].map(path_of);
    let report = path_of("word/report.docx");
    let text = contract
        .iter()
        .chain([&report])
        .map(|file| read_json(&["docx", "text", file, "--json"]))
        .collect::<Vec<_>>();
    assert_keys("docx-text", &text);
    let revisions = contract
        .iter()
        .map(|file| read_json(&["docx", "revision", "list", file, "--json"]))
        .collect::<Vec<_>>();
    assert_keys("docx-revision-list", &revisions);
    let comments = contract
        .iter()
        .map(|file| read_json(&["docx", "comment", "list", file, "--json"]))
        .collect::<Vec<_>>();
    assert_keys("docx-comment-list", &comments);
    let toc = path_of("google-docs/toc.docx");
    assert_keys(
        "docx-fields-list",
        &[read_json(&["docx", "fields", "list", &toc, "--json"])],
    );
    assert_keys(
        "docx-layout",
        &[
            read_json(&["docx", "layout", &report, "--json"]),
            read_json(&["docx", "layout", &toc, "--find", "Appendix", "--json"]),
        ],
    );
    // LibreOffice adds header and footer paragraphs and drops an empty one:
    // both kinds of row, with and without a side.
    let diff = read_json(&[
        "docx",
        "diff",
        &path_of("authored/report.docx"),
        &path_of("libreoffice/report.docx"),
        "--json",
    ]);
    assert!(diff["added"].as_u64().unwrap() > 0 && diff["removed"].as_u64().unwrap() > 0);
    assert_keys("docx-diff", &[diff]);
}

/// The families whose producer copies are compared with their source: the
/// report and the contract on a pull request, every family otherwise.
fn diffed_families() -> Vec<String> {
    if !every_copy() {
        return vec!["report".into(), "contract".into()];
    }
    let mut families = fs::read_dir(corpus("authored"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "docx"))
        .map(|path| path.file_stem().unwrap().to_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    families.sort();
    families
}

#[test]
fn a_producer_copy_differs_from_its_source_only_by_what_that_producer_changes() {
    let mut read = Vec::new();
    for family in diffed_families() {
        // A family co-edited in Word and Google Docs reaches Google Docs
        // through its Word copy (word-google/), the others from their
        // source (google/); each has one of the two.
        let google = ["google", "word-google"]
            .into_iter()
            .filter(|route| corpus(&format!("{route}/{family}.docx")).exists())
            .collect::<Vec<_>>();
        assert!(
            !google.is_empty(),
            "{family}: a google/ or word-google/ copy"
        );
        for producer in ["word"].into_iter().chain(google).chain(["libreoffice"]) {
            let copy = format!("{producer}/{family}.docx");
            assert!(
                corpus(&copy).exists(),
                "{copy}: every family has this producer's copy"
            );
            let diff = read_json(&[
                "docx",
                "diff",
                &path_of(&format!("authored/{family}.docx")),
                &path_of(&copy),
                "--json",
            ]);
            let short = |text: &Value| {
                text.as_str()
                    .map(|text| text.chars().take(40).collect::<String>())
                    .unwrap_or_else(|| "-".into())
            };
            let rows = diff["differences"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| {
                    format!(
                        "{} {}: {:?} -> {:?}",
                        row["change"].as_str().unwrap(),
                        row["story"].as_str().unwrap(),
                        short(&row["text_a"]),
                        short(&row["text_b"]),
                    )
                })
                .collect::<Vec<_>>();
            assert_snapshot(&format!("producer-diff/{producer}-{family}"), &rows);
            read.push(format!("{producer}-{family}.txt"));
        }
    }
    if every_copy() {
        // No snapshot is left behind by a copy that went.
        let mut kept = fs::read_dir(snapshot_path("producer-diff/x").parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect::<Vec<_>>();
        kept.sort();
        read.sort();
        assert_eq!(
            kept, read,
            "every producer-diff snapshot belongs to a corpus copy"
        );
    }
}

#[test]
fn a_comment_added_to_a_copy_is_the_one_difference() {
    let dir =
        std::env::temp_dir().join(format!("oxoffice-cli-diff-comment-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let source = path_of("google/report.docx");
    let edited = dir.join("edited.docx");
    let added = oxoffice(&[
        "docx",
        "comment",
        "add",
        &source,
        "--anchor",
        "Highlights",
        "--author",
        "Reviewer",
        "--text",
        "Check this figure",
        "--undated",
        "--output",
        edited.to_str().unwrap(),
    ]);
    assert!(
        added.status.success(),
        "{}",
        String::from_utf8_lossy(&added.stderr)
    );
    let diff = read_json(&["docx", "diff", &source, edited.to_str().unwrap(), "--json"]);
    let _ = fs::remove_dir_all(&dir);
    let rows = diff["differences"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{diff}");
    assert_eq!(
        (&rows[0]["change"], &rows[0]["story"], &rows[0]["text_b"]),
        (
            &serde_json::json!("added"),
            &serde_json::json!("comment"),
            &serde_json::json!("Check this figure")
        ),
        "{diff}"
    );
}

// Word, Google Docs and LibreOffice all rewrite the order of comments.xml:
// diff pairs comments by what identifies them, not by that order.
#[test]
fn comments_a_producer_reordered_are_no_difference() {
    let diff = read_json(&[
        "docx",
        "diff",
        &path_of("authored/contract.docx"),
        &path_of("google/contract.docx"),
        "--json",
    ]);
    let comments = diff["differences"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["story"] == "comment")
        .map(|row| {
            (
                row["change"].as_str().unwrap(),
                row["text_a"].as_str().unwrap_or(""),
            )
        })
        .collect::<Vec<_>>();
    assert!(
        comments.len() == 1
            && comments[0].0 == "removed"
            && comments[0].1.starts_with("Check with French counsel"),
        "only the resolved comment Google drops differs: {comments:?}"
    );
}

/// A table and a numbered paragraph holding each kind of change PR 2a reads:
/// `revision list` names each one.
#[test]
fn revision_list_names_every_table_and_numbering_change() {
    const MARKS: &str = r#"w:author="Ann" w:date="2026-11-20T09:00:00Z""#;
    let body = format!(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/><w:tblGridChange w:id="4"><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid></w:tblGridChange></w:tblGrid><w:tr><w:tblPrEx><w:jc w:val="center"/><w:tblPrExChange w:id="3" {MARKS}><w:tblPrEx/></w:tblPrExChange></w:tblPrEx><w:trPr><w:cantSplit/><w:trPrChange w:id="1" {MARKS}><w:trPr/></w:trPrChange></w:trPr><w:tc><w:tcPr><w:shd w:val="clear" w:color="auto" w:fill="FF0000"/><w:tcPrChange w:id="2" {MARKS}><w:tcPr/></w:tcPrChange></w:tcPr><w:p><w:r><w:t>a</w:t></w:r></w:p></w:tc><w:tc><w:tcPr><w:cellIns w:id="6" {MARKS}/></w:tcPr><w:p><w:r><w:t>b</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:p><w:r><w:t>c</w:t></w:r></w:p></w:tc><w:tc><w:tcPr><w:cellDel w:id="7" {MARKS}/></w:tcPr><w:p><w:r><w:t>d</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/><w:numberingChange w:id="5" {MARKS} w:original="1."/></w:numPr></w:pPr><w:r><w:t>item</w:t></w:r></w:p>"#
    );
    let mut package =
        OpcPackage::from_reader(Cursor::new(fs::read(report("word")).unwrap())).unwrap();
    let main = String::from_utf8(package.get_part("/word/document.xml").unwrap().to_vec()).unwrap();
    let (start, end) = (
        main.find("<w:body>").unwrap() + 8,
        main.rfind("<w:sectPr").unwrap(),
    );
    package.set_part(
        "/word/document.xml",
        format!("{}{body}{}", &main[..start], &main[end..]).into_bytes(),
    );
    let file = std::env::temp_dir().join(format!("oxoffice-cli-kinds-{}.docx", std::process::id()));
    let mut bytes = Cursor::new(Vec::new());
    package.write_to(&mut bytes).unwrap();
    fs::write(&file, bytes.into_inner()).unwrap();
    let listed = read_json(&["docx", "revision", "list", file.to_str().unwrap(), "--json"]);
    let kinds = listed["revisions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|revision| revision["kind"].as_str().unwrap())
        .collect::<Vec<_>>();
    let _ = fs::remove_file(&file);
    assert_eq!(
        kinds,
        [
            "table_grid_change",
            "table_property_exception_change",
            "row_property_change",
            "cell_property_change",
            "cell_insertion",
            "cell_deletion",
            "numbering_change",
        ]
    );
}

#[test]
fn fields_list_gives_one_line_per_field_with_its_place() {
    let output = oxoffice(&["docx", "fields", "list", &path_of("word/toc.docx")]);
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    let toc = text
        .lines()
        .find(|line| {
            line.split('\t')
                .nth(3)
                .is_some_and(|i| i.starts_with("TOC"))
        })
        .expect("the table of contents is listed");
    // number, kind, begin -> end, instruction, result
    let columns = toc.split('\t').collect::<Vec<_>>();
    assert_eq!((columns[0], columns[1]), ("0", "complex"));
    assert!(columns[2].starts_with("body#0/") && columns[2].contains(" -> body#0/"));
    let record = read_json(&[
        "docx",
        "fields",
        "list",
        &path_of("word/toc.docx"),
        "--json",
    ]);
    let fields = record["fields"].as_array().unwrap();
    assert_eq!(fields.len(), text.lines().count());
    assert_eq!(fields[0]["spans_paragraphs"], true);
    assert_eq!(fields[0]["anchor"]["start"]["story_kind"], "body");
}
