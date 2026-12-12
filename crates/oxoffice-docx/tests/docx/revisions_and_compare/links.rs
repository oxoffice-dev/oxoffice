//! Paragraphs that are one link, tracked as a hyperlink field.

use super::no_change::resolves_both_ways;
use super::*;

// ---- Hyperlinks of whole paragraphs ----
//
// A hyperlink of a paragraph inserted or deleted whole is written as one
// HYPERLINK complex field in a wrapper of its own, as Word writes it: Word
// keeps an emptied w:hyperlink element when it resolves the paragraph away.

/// A paragraph linking `text` to the bookmark `Target`.
fn linked_line(text: &str) -> String {
    format!(
        r#"<w:p><w:hyperlink w:anchor="Target" w:history="1"><w:r><w:rPr><w:rStyle w:val="Hyperlink"/></w:rPr><w:t>{text}</w:t></w:r></w:hyperlink></w:p>"#
    )
}

/// The XML of the one `w:ins` or `w:del` holding the field whose instruction
/// starts with `HYPERLINK`, in `xml`.
fn hyperlink_field_wrapper<'a>(xml: &'a str, kind: &str) -> &'a str {
    let instruction = xml.find(">HYPERLINK").expect("a HYPERLINK field");
    let start = xml[..instruction].rfind(&format!("<w:{kind} ")).unwrap();
    let end = xml[instruction..].find(&format!("</w:{kind}>")).unwrap() + instruction;
    &xml[start..end]
}

/// `doc` saved with an external hyperlink relationship `id` to `address`
/// added to its main part.
fn with_link_relationship(doc: &mut Document, id: &str, address: &str) -> Document {
    with_part_link_relationship(doc, "/word/document.xml", id, address)
}

/// `doc` saved with an external hyperlink relationship `id` to `address`
/// added to its part `part`.
fn with_part_link_relationship(
    doc: &mut Document,
    part: &str,
    id: &str,
    address: &str,
) -> Document {
    let mut package =
        oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(doc.to_bytes().unwrap()))
            .unwrap();
    package
        .get_or_create_part_rels(part)
        .items
        .push(oxoffice_opc::Relationship {
            id: id.to_owned(),
            rel_type:
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink"
                    .to_owned(),
            target: address.to_owned(),
            target_mode: Some("External".to_owned()),
        });
    let mut out = std::io::Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    Document::from_bytes(&out.into_inner()).unwrap()
}

#[test]
fn an_address_link_of_a_whole_paragraph_keeps_its_address_tooltip_and_frame() {
    const SITE: &str = "https://example.com/a?b=1&c=2";
    let link = |id: &str, text: &str| {
        format!(
            r#"<w:p><w:hyperlink xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="{id}" w:tooltip="Say &quot;hi&quot; \ bye" w:tgtFrame="_blank" w:history="1"><w:r><w:t>{text}</w:t></w:r></w:hyperlink></w:p>"#
        )
    };
    // The kept link reaches the address through rIdKept in both versions;
    // the other link reaches it through its own relationship (rIdNew), or
    // a new address (rIdElse), both only in the version holding it.
    let kept = link("rIdKept", "Kept link.");
    let build = |body: &str| {
        let mut doc = doc_with_body(body);
        let mut doc = with_link_relationship(&mut doc, "rIdKept", SITE);
        let mut doc = with_link_relationship(&mut doc, "rIdNew", SITE);
        with_link_relationship(&mut doc, "rIdElse", "https://example.org/")
    };
    for (id, address) in [("rIdNew", SITE), ("rIdElse", "https://example.org/")] {
        let added = link(id, "Added link.");
        // Before a paragraph, and as the last one.
        for (without, with) in [
            (
                format!("{kept}{}", plain("After.")),
                format!("{kept}{added}{}", plain("After.")),
            ),
            (kept.clone(), format!("{kept}{added}")),
        ] {
            for (from, to, kind) in [(&without, &with, "ins"), (&with, &without, "del")] {
                let mut doc = redline(build(from), &build(to));
                let xml = main_part_xml(&mut doc);
                assert_eq!(xml.matches("<w:hyperlink").count(), 1, "{xml}");
                let field = hyperlink_field_wrapper(&xml, kind);
                let instruction = format!(
                    r#"HYPERLINK "{}" \o "Say \"hi\" \\ bye" \t "_blank""#,
                    address.replace('&', "&amp;")
                );
                assert!(field.contains(&instruction), "{instruction} in {xml}");
                let links = |doc: &mut Document| {
                    let mut links = doc
                        .links()
                        .into_iter()
                        .map(|link| link.url)
                        .collect::<Vec<_>>();
                    links.sort();
                    links
                };
                assert_eq!(
                    texts(&accepted(&mut doc)),
                    texts(&build(to)),
                    "{from} -> {to}"
                );
                assert_eq!(texts(&rejected(&mut doc)), texts(&build(from)));
                assert_eq!(
                    links(&mut accepted(&mut doc)).len(),
                    links(&mut build(to)).len()
                );
            }
        }
    }
}

#[test]
fn a_linked_paragraph_in_a_note_a_comment_a_header_a_cell_or_a_control_is_tracked_as_a_field() {
    let line = linked_line("See the target.");
    let target = r#"<w:p><w:bookmarkStart w:id="0" w:name="Target"/><w:r><w:t>Target.</w:t></w:r><w:bookmarkEnd w:id="0"/></w:p>"#;
    let held = |xml: &str| xml.contains("HYPERLINK");
    let note = |linked: bool| {
        let mut doc = doc_with_notes(&[("Claim.", Some("Source.")), ("After.", None)]);
        if linked {
            with_part(&mut doc, "footnotes.xml", |xml| {
                let at = xml.find("Source.").unwrap();
                let end = at + xml[at..].find("</w:footnote>").unwrap();
                format!("{}{line}{}", &xml[..end], &xml[end..])
            })
        } else {
            reopen(&mut doc)
        }
    };
    let comment = |linked: bool| {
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
        if linked {
            with_part(&mut doc, "comments.xml", |xml| {
                xml.replacen("</w:comment>", &format!("{line}</w:comment>"), 1)
            })
        } else {
            reopen(&mut doc)
        }
    };
    // A link to an address, through the comment part's own relationship,
    // which both versions hold.
    let addressed = |linked: bool| {
        let mut doc = comment(false);
        let mut doc = with_part_link_relationship(
            &mut doc,
            "/word/comments.xml",
            "rIdSite",
            "https://example.com/",
        );
        if linked {
            with_part(&mut doc, "comments.xml", |xml| {
                xml.replacen(
                    "</w:comment>",
                    r#"<w:p><w:hyperlink xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rIdSite"><w:r><w:t>Site.</w:t></w:r></w:hyperlink></w:p></w:comment>"#,
                    1,
                )
            })
        } else {
            doc
        }
    };
    let header = |linked: bool| {
        let mut doc = doc_with(&["Body."]);
        doc.set_header("Running title");
        if linked {
            with_part(&mut doc, "header1.xml", |xml| {
                xml.replacen("</w:hdr>", &format!("{line}</w:hdr>"), 1)
            })
        } else {
            reopen(&mut doc)
        }
    };
    for (owner, suffix) in [
        (&note as &dyn Fn(bool) -> Document, "footnotes.xml"),
        (&comment, "comments.xml"),
        (&addressed, "comments.xml"),
        (&header, "header1.xml"),
    ] {
        for (from, to) in [(false, true), (true, false)] {
            let mut doc = redline(owner(from), &owner(to));
            let xml = part_xml(&mut doc, suffix);
            assert!(held(&xml) && !xml.contains("<w:hyperlink"), "{xml}");
            assert!(!part_xml(&mut accepted(&mut doc), suffix).contains("<w:hyperlink"));
            assert_eq!(
                part_texts(&mut accepted(&mut doc), suffix),
                part_texts(&mut owner(to), suffix)
            );
            assert_eq!(
                part_texts(&mut rejected(&mut doc), suffix),
                part_texts(&mut owner(from), suffix)
            );
        }
    }

    let cell = |content: &str| {
        doc_with_body(&format!(
            r#"<w:tbl><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc>{content}</w:tc></w:tr></w:tbl>{target}"#
        ))
    };
    let control = |content: &str| {
        doc_with_body(&format!(
            r#"<w:sdt><w:sdtPr><w:alias w:val="Box"/></w:sdtPr><w:sdtContent>{content}</w:sdtContent></w:sdt>{target}"#
        ))
    };
    for owner in [&cell as &dyn Fn(&str) -> Document, &control] {
        // First and last paragraph of a kept cell or control.
        for with in [
            format!("{line}{}", plain("Inside.")),
            format!("{}{line}", plain("Inside.")),
        ] {
            let mut doc = redline(owner(&plain("Inside.")), &owner(&with));
            let xml = main_part_xml(&mut doc);
            assert!(held(&xml) && !xml.contains("<w:hyperlink"), "{xml}");
            check_both_ways(
                || owner(&plain("Inside.")),
                || owner(&with),
                "document.xml",
                [false, true],
            );
        }
    }
}

#[test]
fn a_whole_paragraph_link_no_field_can_carry_is_refused() {
    // w:docLocation has no HYPERLINK switch: the comparison refuses rather
    // than drop it, and writes nothing.
    let located = r#"<w:p><w:hyperlink w:anchor="Target" w:docLocation="table"><w:r><w:t>See.</w:t></w:r></w:hyperlink></w:p>"#;
    let after = plain("After.");
    for (original, edited) in [
        (after.clone(), format!("{located}{after}")),
        (format!("{located}{after}"), after.clone()),
    ] {
        let mut doc = doc_with_body(&original);
        let error = doc
            .compare(&doc_with_body(&edited), AUTHOR, DATE)
            .expect_err("refused");
        assert!(error.to_string().contains("w:docLocation"), "{error}");
        assert!(doc.revisions().is_empty());
        assert_eq!(texts(&reopen(&mut doc)), texts(&doc_with_body(&original)));
    }
}

#[test]
fn a_link_written_as_a_hyperlink_in_one_version_and_as_a_field_in_the_other_compares() {
    // Word writes the same link as a w:hyperlink or as a HYPERLINK complex
    // field according to how it was made; a table cell holds either.
    const SITE: &str = "https://example.com/a";
    let element = |id: &str| {
        format!(
            r#"<w:hyperlink xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="{id}"><w:r><w:t>Open source</w:t></w:r></w:hyperlink>"#
        )
    };
    let field = format!(
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>HYPERLINK "{SITE}" \h</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>Open source</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#
    );
    let build = |link: &str, tail: &str, container: &str| {
        let line = format!("<w:p>{link}</w:p>");
        let line = match container {
            "cell" => format!(
                r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc>{line}</w:tc></w:tr></w:tbl>"#
            ),
            "control" => format!(
                r#"<w:sdt><w:sdtPr><w:id w:val="5"/></w:sdtPr><w:sdtContent>{line}</w:sdtContent></w:sdt>"#
            ),
            // A paragraph and a table before the replaced last paragraph.
            "control with a table" => format!(
                r#"<w:sdt><w:sdtPr><w:id w:val="5"/></w:sdtPr><w:sdtContent><w:p><w:r><w:t>Before.</w:t></w:r></w:p><w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>Cell.</w:t></w:r></w:p></w:tc></w:tr></w:tbl>{line}</w:sdtContent></w:sdt>"#
            ),
            _ => line,
        };
        let tail = if tail.is_empty() {
            String::new()
        } else {
            format!("<w:p><w:r><w:t>{tail}</w:t></w:r></w:p>")
        };
        let mut doc = doc_with_body(&format!("{line}{tail}"));
        with_link_relationship(&mut doc, "rIdSite", SITE)
    };
    // A table that ends the body, whose cell gains a paragraph after the one
    // whose link is written another way: that paragraph is not the last of
    // its cell, whatever ends the body.
    let growing = |link: &str, extra: bool| {
        let extra = if extra {
            "<w:p><w:r><w:t>Added.</w:t></w:r></w:p>"
        } else {
            ""
        };
        let mut doc = doc_with_body(&format!(
            r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc><w:p>{link}</w:p>{extra}</w:tc></w:tr></w:tbl>"#
        ));
        with_link_relationship(&mut doc, "rIdSite", SITE)
    };
    for (original, edited, case) in [
        (element("rIdSite"), field.clone(), "hyperlink then field"),
        (field.clone(), element("rIdSite"), "field then hyperlink"),
    ] {
        resolves_both_ways(
            || growing(&original, false),
            || growing(&edited, true),
            &format!("{case}, the cell gains a paragraph"),
        );
    }
    // The last paragraph of a story, a cell or a control holds a mark that
    // nothing can delete or insert, with or without a paragraph after it.
    for container in ["body", "cell", "control", "control with a table"] {
        for tail in ["After.", ""] {
            for (original, edited, case) in [
                (element("rIdSite"), field.clone(), "hyperlink then field"),
                (field.clone(), element("rIdSite"), "field then hyperlink"),
            ] {
                let edited_tail = if tail.is_empty() {
                    ""
                } else {
                    "After changed."
                };
                resolves_both_ways(
                    || build(&original, tail, container),
                    || build(&edited, edited_tail, container),
                    &format!("{case}, in a {container}, tail {tail:?}"),
                );
            }
        }
    }
}

#[test]
fn the_last_paragraph_of_a_note_a_comment_or_a_header_written_as_a_link_or_a_field_compares() {
    // The same class in the stories that end with a paragraph mark of their
    // own: the link written as an element or as a field is no change of text.
    let element =
        r#"<w:p><w:hyperlink w:anchor="Target"><w:r><w:t>See.</w:t></w:r></w:hyperlink></w:p>"#;
    let field = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>HYPERLINK \l "Target"</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>See.</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#;
    let note = |link: &str| {
        let mut doc = doc_with_notes(&[("Claim.", Some("Source.")), ("After.", None)]);
        with_part(&mut doc, "footnotes.xml", |xml| {
            let at = xml.find("Source.").unwrap();
            let end = at + xml[at..].find("</w:footnote>").unwrap();
            format!("{}{link}{}", &xml[..end], &xml[end..])
        })
    };
    let comment = |link: &str| {
        let mut doc = doc_with(&["Claim.", "After."]);
        let at = |run_index| oxoffice_docx::RunPosition {
            body_index: 0,
            run_index,
        };
        let range = oxoffice_docx::RunRange {
            start: at(0),
            end: at(1),
        };
        doc.add_comment_with_date(
            range,
            "Ada",
            None,
            "Note.",
            oxoffice_docx::CommentDate::Undated,
        )
        .unwrap();
        with_part(&mut doc, "comments.xml", |xml| {
            xml.replacen("</w:comment>", &format!("{link}</w:comment>"), 1)
        })
    };
    let header = |link: &str| {
        let mut doc = doc_with(&["Body."]);
        doc.set_header("Running title");
        with_part(&mut doc, "header1.xml", |xml| {
            xml.replacen("</w:hdr>", &format!("{link}</w:hdr>"), 1)
        })
    };
    let text_box = |link: &str| {
        doc_with_body(&format!(
            "<w:p><w:r><w:t>Boxed </w:t></w:r>{}</w:p>{}",
            crate::support::text_box_run(7, link),
            plain("After")
        ))
    };
    for (story, build) in [
        ("note", &note as &dyn Fn(&str) -> Document),
        ("comment", &comment),
        ("header", &header),
        ("text box", &text_box),
    ] {
        for (original, edited) in [(element, field), (field, element)] {
            resolves_both_ways(|| build(original), || build(edited), story);
            // A producer's second `w:pPr`, the same on both sides, stays
            // after the properties of the one mark.
            let doubled = |paragraph: &str| {
                paragraph.replacen(
                    "<w:p>",
                    r#"<w:p><w:pPr><w:jc w:val="left"/></w:pPr><w:pPr><w:spacing w:before="0"/></w:pPr>"#,
                    1,
                )
            };
            resolves_both_ways(
                || build(&doubled(original)),
                || build(&doubled(edited)),
                &format!("{story}, two w:pPr"),
            );
        }
    }
}
