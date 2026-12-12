//! Simple and complex fields in changed paragraphs.

use super::*;

// ---- A whole paragraph's simple field ----
//
// Word never writes `w:fldSimple`, and a `w:fldSimple` cannot carry a
// revision mark of its own: a paragraph inserted or deleted whole writes its
// simple field as a complex field, all of it in one `w:ins` or `w:del`, as
// Word's own deletion does. Resolving the paragraph then leaves no field.

/// A paragraph that shows `Page 1` through a simple `PAGE` field.
pub(super) const PAGE_LINE: &str = r#"<w:p><w:r><w:t xml:space="preserve">Page </w:t></w:r><w:fldSimple w:instr=" PAGE "><w:r><w:t>1</w:t></w:r></w:fldSimple></w:p>"#;

pub(super) fn plain(text: &str) -> String {
    format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>")
}

/// The name, without its leading slash, of the saved part ending with `suffix`.
fn part_name(package: &oxoffice_opc::OpcPackage, suffix: &str) -> String {
    package
        .zip_entries()
        .unwrap()
        .into_iter()
        .map(|(name, _)| name)
        .find(|name| name.ends_with(suffix))
        .unwrap_or_else(|| panic!("no part ends with {suffix}"))
}

/// The XML of the saved part ending with `suffix`.
pub(super) fn part_xml(doc: &mut Document, suffix: &str) -> String {
    let package =
        oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(doc.to_bytes().unwrap()))
            .unwrap();
    let name = part_name(&package, suffix);
    String::from_utf8(package.get_part(&format!("/{name}")).unwrap().to_vec()).unwrap()
}

/// `doc` saved with the part ending with `suffix` rewritten by `edit`, as
/// another producer would write it.
pub(super) fn with_part(
    doc: &mut Document,
    suffix: &str,
    edit: impl FnOnce(&str) -> String,
) -> Document {
    let mut package =
        oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(doc.to_bytes().unwrap()))
            .unwrap();
    let name = format!("/{}", part_name(&package, suffix));
    let xml = String::from_utf8(package.get_part(&name).unwrap().to_vec()).unwrap();
    let edited = edit(&xml);
    assert_ne!(edited, xml, "the edit changes {name}");
    package.set_part(&name, edited.into_bytes());
    let mut out = std::io::Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    Document::from_bytes(&out.into_inner()).unwrap()
}

/// Whether this part XML holds a field of either form.
fn holds_field(xml: &str) -> bool {
    xml.contains("fldSimple") || xml.contains("fldChar")
}

#[test]
fn a_paragraph_with_a_simple_field_added_to_a_word_2019_file_is_compared() {
    // Word 2019 declares a default namespace on the document root that no
    // name uses, and the edited copy, from another producer, does not: the
    // inserted field's facts are read under the bindings they use only.
    let without = format!("{}{}", plain("Before."), plain("After."));
    let with = format!("{}{PAGE_LINE}{}", plain("Before."), plain("After."));
    let mut original = doc_with_body(&without);
    let original = with_part(&mut original, "document.xml", |xml| {
        xml.replacen(
            "<w:document ",
            r#"<w:document xmlns="http://schemas.microsoft.com/office/tasks/2019/documenttasks" "#,
            1,
        )
    });
    let mut doc = redline(original, &doc_with_body(&with));
    let copy = accepted(&mut doc);
    assert_eq!(texts(&copy), ["Before.", "Page 1", "After."]);
    assert_eq!(field_instructions(&copy), ["PAGE"]);
    let copy = rejected(&mut doc);
    assert_eq!(texts(&copy), ["Before.", "After."]);
}

/// Compare `original` with `edited` both ways, and check that each redline
/// resolves to the side it should, with a field in the part ending with
/// `suffix` only on the side `field` says.
pub(super) fn check_both_ways(
    original: impl Fn() -> Document,
    edited: impl Fn() -> Document,
    suffix: &str,
    field: [bool; 2],
) {
    for (from, to, held) in [
        (
            &original as &dyn Fn() -> Document,
            &edited as &dyn Fn() -> Document,
            field,
        ),
        (&edited, &original, [field[1], field[0]]),
    ] {
        let mut doc = redline(from(), &to());
        let mut copy = accepted(&mut doc);
        assert_eq!(part_texts(&mut copy, suffix), part_texts(&mut to(), suffix));
        assert_eq!(holds_field(&part_xml(&mut copy, suffix)), held[1]);
        let mut copy = rejected(&mut doc);
        assert_eq!(
            part_texts(&mut copy, suffix),
            part_texts(&mut from(), suffix)
        );
        assert_eq!(holds_field(&part_xml(&mut copy, suffix)), held[0]);
    }
}

/// The text of each `w:p` of the saved part ending with `suffix`, read from
/// its `w:t` elements; the part holds no pending deletion.
pub(super) fn part_texts(doc: &mut Document, suffix: &str) -> Vec<String> {
    let xml = part_xml(doc, suffix);
    assert!(!xml.contains("<w:del "), "resolved: {xml}");
    let starts = xml
        .match_indices("<w:p")
        .map(|(at, _)| at)
        .filter(|at| matches!(xml.as_bytes().get(at + 4), Some(b'>' | b' ')));
    starts
        .map(|at| {
            let paragraph = &xml[at..];
            let paragraph = &paragraph[..paragraph.find("</w:p>").unwrap_or(paragraph.len())];
            paragraph
                .match_indices("<w:t")
                .filter_map(|(at, _)| {
                    let text = &paragraph[at + 4..];
                    let text = match text.as_bytes().first() {
                        Some(b'>') => &text[1..],
                        Some(b' ') => &text[text.find('>')? + 1..],
                        _ => return None,
                    };
                    Some(&text[..text.find("</w:t>")?])
                })
                .collect::<String>()
        })
        .collect()
}

#[test]
fn a_simple_field_paragraph_in_a_footnote_a_comment_or_a_cell_is_tracked_whole() {
    let note = |page: bool| {
        let mut doc = doc_with_notes(&[("Claim.", Some("Source.")), ("After.", None)]);
        if page {
            with_part(&mut doc, "footnotes.xml", |xml| {
                let at = xml.find("Source.").unwrap();
                let end = at + xml[at..].find("</w:footnote>").unwrap();
                format!("{}{PAGE_LINE}{}", &xml[..end], &xml[end..])
            })
        } else {
            reopen(&mut doc)
        }
    };
    check_both_ways(
        || note(false),
        || note(true),
        "footnotes.xml",
        [false, true],
    );

    let comment = |page: bool| {
        let mut doc = doc_with(&["Claim.", "After."]);
        let range = oxoffice_docx::RunRange {
            start: oxoffice_docx::RunPosition {
                body_index: 0,
                run_index: 0,
            },
            end: oxoffice_docx::RunPosition {
                body_index: 0,
                run_index: 1,
            },
        };
        doc.add_comment_with_date(
            range,
            "Ada",
            None,
            "Note.",
            oxoffice_docx::CommentDate::Undated,
        )
        .unwrap();
        if page {
            with_part(&mut doc, "comments.xml", |xml| {
                xml.replacen("</w:comment>", &format!("{PAGE_LINE}</w:comment>"), 1)
            })
        } else {
            reopen(&mut doc)
        }
    };
    check_both_ways(
        || comment(false),
        || comment(true),
        "comments.xml",
        [false, true],
    );

    // First and last paragraph of a kept cell.
    let cell = |content: &str| {
        doc_with_body(&format!(
            r#"<w:tbl><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc>{content}</w:tc></w:tr></w:tbl>{}"#,
            plain("After.")
        ))
    };
    check_both_ways(
        || cell(&plain("Cell.")),
        || cell(&format!("{PAGE_LINE}{}", plain("Cell."))),
        "document.xml",
        [false, true],
    );
    check_both_ways(
        || cell(&plain("Cell.")),
        || cell(&format!("{}{PAGE_LINE}", plain("Cell."))),
        "document.xml",
        [false, true],
    );
}

#[test]
fn a_simple_field_paragraph_in_a_content_control_is_tracked_whole() {
    // First and last paragraph of a block content control.
    let control = |content: &str| {
        doc_with_body(&format!(
            r#"<w:sdt><w:sdtPr><w:alias w:val="Box"/></w:sdtPr><w:sdtContent>{content}</w:sdtContent></w:sdt>{}"#,
            plain("After.")
        ))
    };
    check_both_ways(
        || control(&plain("Inside.")),
        || control(&format!("{PAGE_LINE}{}", plain("Inside."))),
        "document.xml",
        [false, true],
    );
    check_both_ways(
        || control(&plain("Inside.")),
        || control(&format!("{}{PAGE_LINE}", plain("Inside."))),
        "document.xml",
        [false, true],
    );
}

#[test]
fn a_simple_field_the_reader_keeps_raw_keeps_a_refusal_when_its_paragraph_goes_whole() {
    // A simple field with an empty instruction is kept as raw XML, with no
    // complex form to take: the comparison refuses its paragraph and writes
    // nothing, rather than leave its shell.
    let raw = r#"<w:p><w:r><w:t>x</w:t></w:r><w:fldSimple w:instr=" "><w:r><w:t>1</w:t></w:r></w:fldSimple></w:p>"#;
    let after = plain("After.");
    for (original, edited) in [
        (after.clone(), format!("{raw}{after}")),
        (format!("{raw}{after}"), after.clone()),
    ] {
        let mut doc = doc_with_body(&original);
        doc.compare(&doc_with_body(&edited), AUTHOR, DATE)
            .expect_err("refused");
        assert!(doc.revisions().is_empty());
        assert_eq!(texts(&reopen(&mut doc)), texts(&doc_with_body(&original)));
    }
}

#[test]
fn a_simple_field_inside_a_hyperlink_is_tracked_whole_with_its_paragraph() {
    let linked = r#"<w:p><w:hyperlink w:anchor="_Top"><w:r><w:t xml:space="preserve">Page </w:t></w:r><w:fldSimple w:instr=" PAGE "><w:r><w:t>1</w:t></w:r></w:fldSimple></w:hyperlink></w:p>"#;
    let after = plain("After.");
    // Inserted and deleted whole, before a paragraph and as the last one.
    check_both_ways(
        || doc_with_body(&after),
        || doc_with_body(&format!("{linked}{after}")),
        "document.xml",
        [false, true],
    );
    check_both_ways(
        || doc_with_body(&plain("Before.")),
        || doc_with_body(&format!("{}{linked}", plain("Before."))),
        "document.xml",
        [false, true],
    );
    // Paired, its hyperlink pointing elsewhere: written as a deleted and an
    // inserted paragraph.
    let relinked = linked.replace("_Top", "_Bottom");
    check_both_ways(
        || doc_with_body(&format!("{linked}{after}")),
        || doc_with_body(&format!("{relinked}{after}")),
        "document.xml",
        [true, true],
    );
    // The field, from begin to end, in one wrapper inside the hyperlink.
    let mut doc = redline(
        doc_with_body(&after),
        &doc_with_body(&format!("{linked}{after}")),
    );
    let xml = main_part_xml(&mut doc);
    assert!(!xml.contains("fldSimple"), "{xml}");
    let link = &xml[xml.find("<w:hyperlink").unwrap()..xml.find("</w:hyperlink>").unwrap()];
    let field = &link
        [link.find(r#"fldCharType="begin""#).unwrap()..link.rfind(r#"fldCharType="end""#).unwrap()];
    assert!(
        !field.contains("<w:ins ") && !field.contains("</w:ins>"),
        "{xml}"
    );
}

#[test]
fn a_simple_field_nested_in_another_is_tracked_whole_with_its_paragraph() {
    // The nested field is written as a complex field too, in the result of
    // the outer one: Word nests complex fields only.
    let nested = r#"<w:p><w:r><w:t xml:space="preserve">Page </w:t></w:r><w:fldSimple w:instr=" IF 1 = 1 "><w:fldSimple w:instr=" PAGE "><w:r><w:t>1</w:t></w:r></w:fldSimple></w:fldSimple></w:p>"#;
    let after = plain("After.");
    // Inserted before a paragraph, and as the last paragraph of the body.
    check_both_ways(
        || doc_with_body(&after),
        || doc_with_body(&format!("{nested}{after}")),
        "document.xml",
        [false, true],
    );
    check_both_ways(
        || doc_with_body(&plain("Before.")),
        || doc_with_body(&format!("{}{nested}", plain("Before."))),
        "document.xml",
        [false, true],
    );
    // Paired, its text now linked: written as a deleted and an inserted
    // paragraph.
    let linked = nested.replace(
        r#"<w:r><w:t xml:space="preserve">Page </w:t></w:r>"#,
        r#"<w:hyperlink w:anchor="_Top"><w:r><w:t xml:space="preserve">Page </w:t></w:r></w:hyperlink>"#,
    );
    check_both_ways(
        || doc_with_body(&format!("{nested}{after}")),
        || doc_with_body(&format!("{linked}{after}")),
        "document.xml",
        [true, true],
    );
    // Both fields from the first begin to the last end in one wrapper.
    let mut doc = redline(
        doc_with_body(&after),
        &doc_with_body(&format!("{nested}{after}")),
    );
    let xml = main_part_xml(&mut doc);
    assert!(!xml.contains("fldSimple"), "{xml}");
    let field = &xml
        [xml.find(r#"fldCharType="begin""#).unwrap()..xml.rfind(r#"fldCharType="end""#).unwrap()];
    assert!(
        !field.contains("<w:ins ") && !field.contains("</w:ins>"),
        "{xml}"
    );
    assert_eq!(field.matches(r#"fldCharType="begin""#).count(), 2, "{xml}");
    assert!(
        field.find(" IF 1 = 1 ").unwrap() < field.find(" PAGE ").unwrap(),
        "{xml}"
    );
    // Deleted, every text of both fields is deleted text, which Word
    // requires.
    let mut doc = redline(
        doc_with_body(&format!("{nested}{after}")),
        &doc_with_body(&after),
    );
    let xml = main_part_xml(&mut doc);
    let field = &xml
        [xml.find(r#"fldCharType="begin""#).unwrap()..xml.rfind(r#"fldCharType="end""#).unwrap()];
    assert_eq!(field.matches("<w:delInstrText").count(), 2, "{xml}");
    assert!(
        !field.contains("<w:instrText") && !field.contains("<w:t>") && !field.contains("<w:t "),
        "{xml}"
    );
}

/// A document of these Heading 1 paragraphs under a table of contents that
/// `rebuild_toc` filled, so that its page numbers are simple `PAGEREF` fields.
fn rebuilt_toc(headings: &[&str]) -> Document {
    let mut doc = Document::new();
    for heading in headings {
        doc.add_paragraph(heading).style("Heading1");
    }
    doc.insert_toc(0, 1).unwrap();
    doc.rebuild_toc().unwrap();
    reopen(&mut doc)
}

#[test]
fn a_rebuilt_table_of_contents_removed_whole_keeps_its_simple_page_fields() {
    // The table of contents is carried: replaced whole inside its own field,
    // its simple fields are written as before.
    let with_toc = || rebuilt_toc(&["Scope", "Method"]);
    let without = || {
        let mut doc = Document::new();
        for heading in ["Scope", "Method"] {
            doc.add_paragraph(heading).style("Heading1");
        }
        reopen(&mut doc)
    };
    let mut doc = redline(with_toc(), &without());
    assert!(part_xml(&mut doc, "document.xml").contains("PAGEREF"));
    assert!(part_xml(&mut doc, "document.xml").contains("<w:fldSimple"));
    assert_eq!(texts(&accepted(&mut doc)), texts(&without()));
    assert_eq!(texts(&rejected(&mut doc)), texts(&with_toc()));
}

#[test]
fn a_changed_field_holding_a_nested_field_is_deleted_as_deleted_text() {
    // The outer instruction changes: the field is deleted and inserted
    // whole, and the deletion holds the nested field's text too.
    let field = |known: &str| {
        format!(
            r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> IF "</w:instrText></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> MERGEFIELD Name </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>Smith</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:instrText xml:space="preserve">" = "Smith" "{known}" "Unknown" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>{known}</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#
        )
    };
    let edited = doc_with_body(&field("Yes"));
    let mut doc = redline(doc_with_body(&field("Known")), &edited);
    let xml = main_part_xml(&mut doc);
    let deletions = xml
        .split("<w:del ")
        .skip(1)
        .map(|tail| &tail[..tail.find("</w:del>").unwrap()])
        .collect::<Vec<_>>();
    assert!(
        deletions
            .iter()
            .any(|deletion| deletion.matches("<w:delInstrText").count() == 3),
        "the deletion holds both instructions: {xml}"
    );
    for deletion in deletions {
        assert!(
            !deletion.contains("<w:instrText")
                && !deletion.contains("<w:t>")
                && !deletion.contains("<w:t "),
            "{xml}"
        );
    }
    assert!(xml.contains("MERGEFIELD"), "{xml}");
    assert_eq!(texts(&accepted(&mut doc)), texts(&edited));
    assert_eq!(
        texts(&rejected(&mut doc)),
        texts(&doc_with_body(&field("Known")))
    );
}

#[test]
fn text_added_to_the_result_of_a_field_is_compared_by_words() {
    let field = |shown: &str| {
        format!(
            concat!(
                r#"<w:p><w:r><w:t xml:space="preserve">Page </w:t></w:r>"#,
                r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
                r#"<w:r><w:instrText>PAGE</w:instrText></w:r>"#,
                r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r>"#,
                r#"<w:r><w:t xml:space="preserve">{}</w:t></w:r>"#,
                r#"<w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
            ),
            shown
        )
    };
    let word = ComparisonOptions {
        granularity: ComparisonGranularity::Word,
        ..Default::default()
    };
    let (original, edited) = (
        doc_with_body(&field("1")),
        doc_with_body(&field("1       ")),
    );
    let mut doc = original;
    doc.compare_with_options(&edited, AUTHOR, DATE, &word)
        .unwrap();
    assert_eq!(texts(&accepted(&mut doc)), texts(&edited));
    assert_eq!(
        texts(&rejected(&mut doc)),
        texts(&doc_with_body(&field("1")))
    );
}

#[test]
fn a_field_whose_result_changes_beside_a_nested_field_is_compared() {
    // The result of the outer field starts after its own separate, not
    // after the one of a field nested in its instruction, and ends at its
    // own end, not at the one of a field nested in its result.
    let begin = r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r>"#;
    let separate = r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r>"#;
    let end = r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#;
    let instruction = |text: &str| {
        format!(r#"<w:r><w:instrText xml:space="preserve">{text}</w:instrText></w:r>"#)
    };
    let text = |text: &str| format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#);
    let merge = format!(
        "{begin}{}{separate}{}{end}",
        instruction(" MERGEFIELD Name "),
        text("Smith")
    );
    let in_instruction = |shown: &str| {
        format!(
            "<w:p>{begin}{}{merge}{}{separate}{}{end}</w:p>",
            instruction(r#" IF ""#),
            instruction(r#"" = "Smith" "Known" "Unknown" "#),
            text(shown)
        )
    };
    let in_result = |shown: &str| {
        format!(
            "<w:p>{begin}{}{separate}{}{merge}{end}</w:p>",
            instruction(" QUOTE "),
            text(shown)
        )
    };
    for field in [&in_instruction as &dyn Fn(&str) -> String, &in_result] {
        let (original, edited) = (field("Unknown"), field("Known"));
        let mut doc = redline(doc_with_body(&original), &doc_with_body(&edited));
        assert_eq!(texts(&accepted(&mut doc)), texts(&doc_with_body(&edited)));
        assert_eq!(texts(&rejected(&mut doc)), texts(&doc_with_body(&original)));
    }
}

#[test]
fn a_simple_field_nested_through_a_control_in_another_keeps_a_refusal_when_its_paragraph_goes_whole()
 {
    // Nested through an inline content control, it would stay a simple
    // field inside the deletion, whose text Word requires as deleted text.
    let nested = r#"<w:p><w:fldSimple w:instr=" IF 1 = 1 "><w:sdt><w:sdtPr/><w:sdtContent><w:fldSimple w:instr=" PAGE "><w:r><w:t>1</w:t></w:r></w:fldSimple></w:sdtContent></w:sdt></w:fldSimple></w:p>"#;
    let after = plain("After.");
    for (original, edited) in [
        (after.clone(), format!("{nested}{after}")),
        (format!("{nested}{after}"), after.clone()),
    ] {
        let mut doc = doc_with_body(&original);
        let error = doc
            .compare(&doc_with_body(&edited), AUTHOR, DATE)
            .expect_err("refused");
        assert!(error.to_string().contains("simple field nested"), "{error}");
        assert!(doc.revisions().is_empty());
    }
}
