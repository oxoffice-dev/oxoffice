//! Files that Word opens and that a producer wrote with a harmless quirk: a
//! byte order mark, a numbering id written twice, a cell spanning no column.
//! A file compares with itself.

use std::io::Cursor;

use oxoffice_docx::ListLevel;
use oxoffice_opc::OpcPackage;

use super::*;

fn with_parts(doc: &mut Document, edit: impl FnOnce(&mut OpcPackage)) -> Document {
    let mut package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    edit(&mut package);
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    Document::from_bytes(&out.into_inner()).unwrap()
}

#[test]
fn a_file_whose_parts_start_with_a_byte_order_mark_compares_with_itself() {
    let mut doc = doc_with(&["one", "two"]);
    doc.set_header("head");
    let mut bom_parts = || {
        with_parts(&mut doc, |package| {
            let names = package
                .parts
                .keys()
                .filter(|name| name.starts_with("/word/") && name.ends_with(".xml"))
                .cloned()
                .collect::<Vec<_>>();
            for name in names {
                let mut bytes = b"\xEF\xBB\xBF".to_vec();
                bytes.extend_from_slice(package.get_part(&name).unwrap());
                package.set_part(&name, bytes);
            }
        })
    };
    let mut original = bom_parts();
    let edited = bom_parts();
    original.compare(&edited, AUTHOR, DATE).unwrap();
    assert_eq!(texts(&original), ["one", "two"]);
}

#[test]
fn a_numbering_part_repeating_an_instance_id_takes_the_first_and_is_kept() {
    // Two lists, a decimal one and a bullet one; the part then writes the
    // bullet instance again under the decimal one's id, as a producer does.
    let mut doc = Document::new();
    let decimal = doc
        .add_numbering_definition(&[ListLevel::decimal().level_text("%1.")])
        .unwrap();
    let bullet = doc
        .add_numbering_definition(&[ListLevel::bullet()])
        .unwrap();
    let list = doc.add_numbering_instance(decimal, &[]).unwrap();
    let other = doc.add_numbering_instance(bullet, &[]).unwrap();
    doc.add_paragraph("item").numbering(list, 0);
    let repeat = |doc: &mut Document| {
        with_parts(doc, |package| {
            let xml = String::from_utf8(package.get_part("/word/numbering.xml").unwrap().to_vec())
                .unwrap();
            let last = xml.rfind("</w:num>").unwrap() + "</w:num>".len();
            let start = xml.rfind(&format!(r#"<w:num w:numId="{other}""#)).unwrap();
            let copy = xml[start..last].replace(
                &format!(r#"w:numId="{other}""#),
                &format!(r#"w:numId="{list}""#),
            );
            let repeated = format!("{}{copy}{}", &xml[..last], &xml[last..]);
            package.set_part("/word/numbering.xml", repeated.into_bytes());
        })
    };
    let mut original = repeat(&mut doc);
    let edited = repeat(&mut doc);
    assert_eq!(
        original.numbering_instance(list).unwrap().definition_id,
        decimal
    );
    let layout = original.layout_deterministic().unwrap();
    let marker = layout
        .document_body_paragraph_numbering(original.content_index_of_paragraph(0).unwrap())
        .unwrap()
        .marker_text
        .clone();
    assert_eq!(marker, "1.");
    let before =
        crate::support::package_parts(&original.to_bytes().unwrap())["word/numbering.xml"].clone();
    original.compare(&edited, AUTHOR, DATE).unwrap();
    let after =
        crate::support::package_parts(&original.to_bytes().unwrap())["word/numbering.xml"].clone();
    assert_eq!(after, before);
    assert_eq!(
        String::from_utf8_lossy(&after).matches("<w:num ").count(),
        3
    );
    // A list edit is no longer refused for the repeated id.
    original
        .add_numbering_definition(&[ListLevel::decimal()])
        .unwrap();
}

#[test]
fn a_cell_spanning_no_column_reads_as_one_column_wide() {
    let body = r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:gridSpan w:val="0"/></w:tcPr><w:p><w:r><w:t>a</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>b</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#;
    let mut original = doc_with_body(body);
    let edited = doc_with_body(body);
    original.compare(&edited, AUTHOR, DATE).unwrap();
    assert_eq!(original.tables()[0].row(0).unwrap().cell_count(), 2);
}

#[test]
fn a_changed_run_keeps_its_unmodelled_child_as_written_when_the_roots_declare_other_namespaces() {
    // Two versions whose part roots declare different namespaces, as two
    // producers write them: a changed run's unmodelled child (here VML)
    // is written with no declaration its destination already makes.
    let picture = |color: &str, text: &str| {
        format!(
            r#"<w:p><w:r><w:pict><v:rect style="width:10pt;height:10pt" fillcolor="{color}"/></w:pict></w:r><w:r><w:t>{text}</w:t></w:r></w:p>"#
        )
    };
    let root = |xml: &str, extra: bool| {
        let mut declarations = String::new();
        if !xml.contains("xmlns:v=") {
            declarations.push_str(r#" xmlns:v="urn:schemas-microsoft-com:vml""#);
        }
        if extra {
            declarations.push_str(
                r#" xmlns:cx2="http://schemas.microsoft.com/office/drawing/2015/10/21/chartex""#,
            );
        }
        declarations
    };
    let build = |story: &str, color: &str, text: &str, extra: bool| {
        let (mut doc, suffix, tag) = if story == "body" {
            (doc_with(&["Body."]), "document.xml", "<w:document")
        } else {
            let mut doc = doc_with(&["Body."]);
            doc.set_header("Running title");
            (doc, "header1.xml", "<w:hdr")
        };
        super::fields::with_part(&mut doc, suffix, |xml| {
            let close = if story == "body" {
                "<w:sectPr"
            } else {
                "</w:hdr>"
            };
            let at = xml.find(close).unwrap();
            let xml = format!("{}{}{}", &xml[..at], picture(color, text), &xml[at..]);
            xml.replacen(tag, &format!("{tag}{}", root(&xml, extra)), 1)
        })
    };
    for story in ["body", "header"] {
        super::no_change::resolves_both_ways(
            || build(story, "red", "As of April 10", false),
            || build(story, "blue", "As of May 1", true),
            story,
        );
    }
}

#[test]
fn runs_with_properties_written_twice_or_after_their_content_compare() {
    // Word reads a run's `w:rPr` copies before its content merged and
    // ignores one after it. (original run, edited run): each compares, its
    // redline accepts to what the edited file shows and rejects to what the
    // original shows, a copy after content kept after it.
    let trailing = |text: &str| format!(r#"<w:r><w:t>{text}</w:t><w:rPr><w:b/></w:rPr></w:r>"#);
    let doubled = |text: &str| {
        format!(
            r#"<w:r><w:rPr><w:color w:val="0563C1"/></w:rPr><w:rPr><w:b/></w:rPr><w:lastRenderedPageBreak/><w:t>{text}</w:t></w:r>"#
        )
    };
    let rows = [
        (trailing("hello world"), trailing("hello there")),
        (
            trailing("hello world"),
            "<w:r><w:t>hello there</w:t></w:r>".to_owned(),
        ),
        (
            "<w:r><w:t>hello world</w:t></w:r>".to_owned(),
            trailing("hello there"),
        ),
        (
            trailing("hello world"),
            "<w:r><w:rPr><w:b/></w:rPr><w:t>hello world</w:t></w:r>".to_owned(),
        ),
        (doubled("hello world"), doubled("hello there")),
    ];
    // What Word shows of the paragraph's run, and whether a `w:rPr` follows
    // its text.
    let seen = |doc: &mut Document| {
        let paragraph = doc.paragraph(0).unwrap();
        let run = paragraph.run(0).unwrap();
        let shown = (
            paragraph.text(),
            run.is_bold(),
            run.color().map(str::to_owned),
        );
        (shown, main_xml(doc).contains("</w:t><w:rPr>"))
    };
    for (original, edited) in rows {
        let paragraph = |run: &str| doc_with_body(&format!("<w:p>{run}</w:p>"));
        let mut doc = redline(paragraph(&original), &paragraph(&edited));
        assert_eq!(
            seen(&mut accepted(&mut doc)),
            seen(&mut paragraph(&edited)),
            "{edited}"
        );
        assert_eq!(
            seen(&mut rejected(&mut doc)),
            seen(&mut paragraph(&original)),
            "{original}"
        );
    }
}

#[test]
fn comments_and_fields_on_runs_with_repeated_or_trailing_properties_compare() {
    // (case, original, edited): the redline accepts to what the edited file
    // shows and rejects to what the original shows, character by character,
    // a comment and a field included. Word reads a run's `w:rPr` copies
    // before its content merged and ignores one after it.
    const COPIES: &str = r#"<w:rPr><w:color w:val="0563C1"/></w:rPr><w:rPr><w:b/></w:rPr>"#;
    const SENTENCE: &str = "The quick brown fox jumps over the lazy dog";
    let sentence = |run: &str| doc_with_body(&format!("<w:p>{run}</w:p>"));
    let trailing = format!(r#"<w:r><w:t>{SENTENCE}</w:t><w:rPr><w:b/></w:rPr></w:r>"#);
    let doubled = format!(r#"<w:r>{COPIES}<w:t>{SENTENCE}</w:t></w:r>"#);
    let commented = |run: &str| {
        let mut doc = sentence(run);
        doc.add_comment_on_text("fox", "Ada", "Note.", Default::default())
            .unwrap();
        reopen(&mut doc)
    };
    let field = |result: &str| {
        let runs = [
            r#"<w:fldChar w:fldCharType="begin"/>"#.to_owned(),
            r#"<w:instrText xml:space="preserve"> PAGE </w:instrText>"#.to_owned(),
            r#"<w:fldChar w:fldCharType="separate"/>"#.to_owned(),
            format!("<w:t>{result}</w:t>"),
            r#"<w:fldChar w:fldCharType="end"/>"#.to_owned(),
            r#"<w:t xml:space="preserve"> pages</w:t>"#.to_owned(),
        ];
        sentence(
            &runs
                .iter()
                .map(|inner| format!("<w:r>{COPIES}{inner}</w:r>"))
                .collect::<String>(),
        )
    };
    let rows = [
        (
            "a comment on a run with a w:rPr after its text",
            sentence(&trailing),
            commented(&trailing),
        ),
        (
            "a comment on a run with two w:rPr",
            sentence(&doubled),
            commented(&doubled),
        ),
        ("a field whose runs hold two w:rPr", field("1"), field("2")),
    ];
    // Each character of the first paragraph with the formatting Word shows.
    let shown = |doc: &Document| {
        let paragraph = doc.paragraph(0).unwrap();
        (0..paragraph.run_count())
            .flat_map(|index| {
                let run = paragraph.run(index).unwrap();
                let format = (run.is_bold(), run.color().map(str::to_owned));
                run.text()
                    .chars()
                    .map(move |character| (character, format.clone()))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    };
    for (case, original, edited) in rows {
        let before = shown(&original);
        let mut doc = redline(original, &edited);
        let accepted = accepted(&mut doc);
        assert_eq!(shown(&accepted), shown(&edited), "{case}");
        assert_eq!(accepted.comments().len(), edited.comments().len(), "{case}");
        assert_eq!(
            field_instructions(&accepted),
            field_instructions(&edited),
            "{case}"
        );
        assert_eq!(shown(&rejected(&mut doc)), before, "{case}");
    }
}
