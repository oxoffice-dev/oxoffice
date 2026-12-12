//! Removed paragraph marks at the end of a body, cell or control.

use super::*;

#[test]
fn a_paragraph_merged_on_rejection_keeps_its_properties_when_formatting_is_ignored() {
    // A bookmark start between the paragraphs makes the paragraph before the
    // inserted heading carry the insertion on its mark. Rejecting it in Word
    // merges that paragraph into the heading's mark, so the heading records
    // the paragraph's own properties in a change, formatting ignored or not.
    let before =
        r#"<w:p><w:pPr><w:jc w:val="both"/></w:pPr><w:r><w:t>Body text.</w:t></w:r></w:p>"#;
    let next = r#"<w:bookmarkStart w:id="54" w:name="_Toc23"/><w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t>Future work</w:t></w:r><w:bookmarkEnd w:id="54"/></w:p>"#;
    let inserted = r#"<w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t>Limitations</w:t></w:r></w:p>"#;
    let original = || doc_with_body(&format!("{before}{next}"));
    let edited = doc_with_body(&format!("{before}{inserted}{next}"));
    let options = ComparisonOptions {
        ignore_formatting: true,
        ..Default::default()
    };
    let mut doc = original();
    doc.compare_with_options(&edited, AUTHOR, DATE, &options)
        .unwrap();
    let xml = main_part_xml(&mut doc);
    let heading = &xml[..xml.find("Limitations").unwrap()];
    let heading = &heading[heading
        .rfind("<w:p>")
        .into_iter()
        .chain(heading.rfind("<w:p "))
        .max()
        .unwrap()..];
    assert!(
        heading.contains("<w:pPrChange") && heading.contains(r#"<w:jc w:val="both"/>"#),
        "{xml}"
    );
    assert_eq!(texts(&accepted(&mut doc)), texts(&edited));
    let mut copy = rejected(&mut doc);
    assert_eq!(texts(&copy), texts(&original()));
    let xml = main_part_xml(&mut copy);
    let body = &xml[..xml.find("Body text.").unwrap()];
    let body = &body[body
        .rfind("<w:p>")
        .into_iter()
        .chain(body.rfind("<w:p "))
        .max()
        .unwrap()..];
    assert!(!body.contains("Heading2"), "{xml}");
}

#[test]
fn a_last_paragraph_deleted_after_a_restyled_one_keeps_the_original_formatting_when_it_is_ignored()
{
    // The paragraph before carries the deletion on its mark, and accepting
    // merges the last one into it: with formatting ignored, it keeps the
    // original's properties on both sides, as the paragraph itself does.
    let original = doc_with_body(&format!("{}{}", plain("Intro"), plain("Gone")));
    let edited = doc_with_body(
        r#"<w:p><w:pPr><w:jc w:val="center"/></w:pPr><w:r><w:t>Intro</w:t></w:r></w:p>"#,
    );
    let options = ComparisonOptions {
        ignore_formatting: true,
        ..Default::default()
    };
    let mut doc = original;
    doc.compare_with_options(&edited, AUTHOR, DATE, &options)
        .unwrap();
    let xml = main_part_xml(&mut doc);
    assert!(
        !xml.contains("center") && !xml.contains("pPrChange"),
        "{xml}"
    );
    let mut copy = accepted(&mut doc);
    assert_eq!(texts(&copy), ["Intro"]);
    assert!(!main_part_xml(&mut copy).contains("center"));
}

/// A content control tagged `goog_rdk_<n>` holding `content`, as Google Docs
/// wraps a suggestion's runs or a comment's start (inline), or paragraphs
/// (block, locked).
fn google_control(n: u32, content: &str) -> String {
    let lock = if content.starts_with("<w:p>") {
        r#"<w:lock w:val="contentLocked"/>"#
    } else {
        ""
    };
    format!(
        r#"<w:sdt><w:sdtPr>{lock}<w:id w:val="{n}"/><w:tag w:val="goog_rdk_{n}"/></w:sdtPr><w:sdtContent>{content}</w:sdtContent></w:sdt>"#
    )
}

/// A shape to resolve: its name, its story (`body`, `header` or `footnote`),
/// its XML there, the revision id resolved alone if any, and what it gives
/// (the text report, then each content control as `tag{its paragraphs}` and
/// the bookmarks left) or the refusal it meets.
type ResolutionRow = (
    &'static str,
    &'static str,
    String,
    Option<i64>,
    Result<String, &'static str>,
);

#[test]
fn a_removed_final_mark_stays_and_a_paragraph_removed_whole_takes_its_emptied_controls() {
    // Google Docs suggestions that remove paragraph marks, as deletions to
    // accept and as insertions to reject, in the body, a header or a
    // footnote, by every revision or by the mark's id alone. The last mark
    // of a story stays and its removed content goes; a paragraph that goes
    // whole takes the inline controls the resolution leaves empty, leaves the
    // comment marks they or its removed text hold at block level, and takes
    // a comment it holds whole; a removed last mark of a block control merges
    // across the plain controls after it, the merge kept in the first one.
    let deleted_as = |id: u32, content: &str| {
        format!(r#"<w:del w:id="{id}" w:author="A" w:date="{DATE}">{content}</w:del>"#)
    };
    let removed_as = |id: u32, content: &str| {
        format!(
            r#"<w:p><w:pPr><w:rPr><w:del w:id="{id}" w:author="A" w:date="{DATE}"/></w:rPr></w:pPr>{content}</w:p>"#
        )
    };
    let deleted = |content: &str| deleted_as(2, content);
    let removed = |content: &str| removed_as(1, content);
    let gone = "<w:r><w:delText>gone</w:delText></w:r>";
    let start =
        |id: u32| google_control(200 + id, &format!(r#"<w:commentRangeStart w:id="{id}"/>"#));
    let end = |id: u32| {
        format!(r#"<w:commentRangeEnd w:id="{id}"/><w:r><w:commentReference w:id="{id}"/></w:r>"#)
    };
    let (before, after) = (plain("Before."), plain("After."));
    // After., where the comments 0 and 1 end.
    let after_ends = format!(
        "<w:p><w:r><w:t>After.</w:t></w:r>{}{}</w:p>",
        end(0),
        end(1)
    );
    let wrapped = google_control(101, &deleted(gone));
    let final_paragraph = format!("{before}{}", removed(&deleted(gone)));
    let kept_and_removed = format!("{}{}", plain("Kept."), removed(&deleted(gone)));
    // Paragraphs each in a block control, as Google Docs writes a suggestion
    // deleting from one paragraph into another: the marks of the first two
    // removed, the text of the second.
    let chain_with = |inside_first: &str, between: &str, inside_last: &str| {
        format!(
            "{}{between}{}{}",
            google_control(
                100,
                &format!(
                    "{}{inside_first}",
                    removed_as(
                        11,
                        &format!("<w:r><w:t>Kept.</w:t></w:r>{}", deleted_as(12, gone))
                    )
                )
            ),
            google_control(101, &removed_as(21, &deleted_as(22, gone))),
            google_control(
                102,
                &format!(
                    r#"<w:p>{}<w:r><w:t xml:space="preserve"> Also.</w:t></w:r>{inside_last}</w:p>"#,
                    deleted_as(32, gone)
                )
            ),
        )
    };
    let chain = chain_with("", "", "");
    let rows: Vec<ResolutionRow> = vec![
        (
            "the body's last paragraph",
            "body",
            final_paragraph.clone(),
            None,
            Ok("Before.\n\n".into()),
        ),
        (
            "the body's last mark alone, by its id",
            "body",
            final_paragraph,
            Some(1),
            Ok("Before.\n\n".into()),
        ),
        (
            "the last paragraph of a block control ending the body",
            "body",
            format!("{before}{}", google_control(100, &kept_and_removed)),
            None,
            Ok("Before.\nKept.\n\ngoog_rdk_100{Kept.|}\n".into()),
        ),
        (
            "the last paragraph of a control in a control ending the body",
            "body",
            format!(
                "{before}{}",
                google_control(100, &google_control(105, &kept_and_removed))
            ),
            None,
            Ok("Before.\nKept.\n\ngoog_rdk_100{Kept.|}\ngoog_rdk_105{Kept.|}\n".into()),
        ),
        (
            "the last paragraph of a cell",
            "body",
            format!("{before}{}{after}", one_cell_table(&kept_and_removed)),
            None,
            Ok("Before.\nKept.\t\t\nAfter.\n".into()),
        ),
        (
            "the last paragraph of a header",
            "header",
            kept_and_removed.clone(),
            None,
            Ok("Before.\n--- header (/word/header1.xml) ---\nKept.\n\n".into()),
        ),
        (
            "the last paragraph of a footnote",
            "footnote",
            kept_and_removed.clone(),
            None,
            Ok("Before.\n--- footnote (/word/footnotes.xml) ---\nKept.\n\n".into()),
        ),
        (
            "a block control's last mark before a table, its text kept",
            "body",
            format!(
                "{before}{}{}{after}",
                google_control(100, &removed("<w:r><w:t>Kept.</w:t></w:r>")),
                one_cell_table(&plain("Cell.")),
            ),
            None,
            Ok("Before.\nKept.\nCell.\t\nAfter.\ngoog_rdk_100{Kept.}\n".into()),
        ),
        (
            "a paragraph before a table and one ending the body after it, their text kept",
            "body",
            format!(
                "{before}{}{}{}",
                removed("<w:r><w:t>Kept.</w:t></w:r>"),
                one_cell_table(&plain("Cell.")),
                removed("<w:r><w:t>Last.</w:t></w:r>"),
            ),
            None,
            Ok("Before.\nKept.\nCell.\t\nLast.\n".into()),
        ),
        (
            "a chain of block controls ending a cell",
            "body",
            format!(
                "{before}{}{after}",
                one_cell_table(&format!(
                    "{}{}",
                    google_control(
                        100,
                        &removed(&format!("<w:r><w:t>Kept.</w:t></w:r>{}", deleted(gone)))
                    ),
                    google_control(101, &removed(&deleted(gone))),
                ))
            ),
            None,
            Ok("Before.\nKept.\t\nAfter.\ngoog_rdk_100{Kept.}\n".into()),
        ),
        (
            "a chain of block controls",
            "body",
            format!("{before}{chain}{after}"),
            None,
            Ok("Before.\nKept. Also.\nAfter.\ngoog_rdk_100{Kept. Also.}\n".into()),
        ),
        (
            "a chain of block controls in a cell",
            "body",
            format!("{before}{}{after}", one_cell_table(&chain)),
            None,
            Ok("Before.\nKept. Also.\t\nAfter.\ngoog_rdk_100{Kept. Also.}\n".into()),
        ),
        (
            "comment starts in nested inline controls, one ending elsewhere",
            "body",
            format!(
                "{before}{}<w:p><w:r><w:t>After.</w:t></w:r>{}</w:p>",
                google_control(
                    100,
                    &removed(&google_control(
                        101,
                        &format!(
                            r#"<w:del w:id="3" w:author="A" w:date="{DATE}"/>{}{}"#,
                            start(0),
                            deleted(&format!(
                                "{}{}{gone}{}{}<w:r><w:rPr><w:b/></w:rPr></w:r>",
                                start(1),
                                start(2),
                                end(0),
                                end(1)
                            ))
                        )
                    )),
                ),
                end(2)
            ),
            None,
            Ok("Before.\nAfter.\n--- comment (/word/comments.xml) ---\nNote\n".into()),
        ),
        (
            "a block control's only paragraph, its text in an inline control",
            "body",
            format!("{before}{}{after}", google_control(100, &removed(&wrapped))),
            None,
            Ok("Before.\nAfter.\n".into()),
        ),
        (
            "inline controls outside and inside the deletion",
            "body",
            format!(
                "{before}{}{after}",
                google_control(
                    100,
                    &removed(&google_control(101, &deleted(&google_control(102, gone))))
                )
            ),
            None,
            Ok("Before.\nAfter.\n".into()),
        ),
        (
            "comment starts in inline controls, outside and inside the deletion",
            "body",
            format!(
                "{before}{}{after_ends}",
                google_control(
                    100,
                    &removed(&format!(
                        "{}{}",
                        start(0),
                        google_control(101, &deleted(&format!("{}{gone}", start(1))))
                    )),
                )
            ),
            None,
            Ok("Before.\nAfter.\n--- comment (/word/comments.xml) ---\nNote\nNote\n".into()),
        ),
        (
            "a comment whose end and mark the deletion holds",
            "body",
            format!(
                "{before}{}{after}",
                google_control(
                    100,
                    &removed(&format!(
                        "{}{}",
                        start(0),
                        deleted(&format!("{gone}{}", end(0)))
                    )),
                )
            ),
            None,
            Ok("Before.\nAfter.\n".into()),
        ),
        (
            "a comment ending in a link the deletion holds",
            "body",
            format!(
                concat!(
                    r#"<w:p><w:commentRangeStart w:id="0"/><w:r><w:t>Before.</w:t></w:r></w:p>{}"#,
                    r#"<w:p><w:r><w:t>After.</w:t></w:r><w:r><w:commentReference w:id="0"/></w:r></w:p>"#
                ),
                google_control(
                    100,
                    &removed(&deleted(&format!(
                        r#"<w:hyperlink w:anchor="_top">{gone}<w:commentRangeEnd w:id="0"/></w:hyperlink>"#
                    ))),
                )
            ),
            None,
            Ok("Before.\nAfter.\n--- comment (/word/comments.xml) ---\nNote\n".into()),
        ),
        (
            "a block control ending the body",
            "body",
            format!("{before}{}", google_control(100, &removed(&wrapped))),
            None,
            Ok("Before.\n".into()),
        ),
        (
            "a paragraph before a table",
            "body",
            format!(
                "{before}{}{}{after_ends}",
                removed(&format!("{}{}{wrapped}", start(0), start(1))),
                one_cell_table(&plain("Cell.")),
            ),
            None,
            Ok("Before.\nCell.\t\nAfter.\n--- comment (/word/comments.xml) ---\nNote\nNote\n".into()),
        ),
        (
            "a paragraph removed whole, its bookmark start beside the deletion that holds the end",
            "body",
            format!(
                r#"{before}{}{after}"#,
                removed(&format!(
                    r#"<w:bookmarkStart w:id="9" w:name="heading"/>{}"#,
                    deleted(
                        r#"<w:r><w:delText>gone</w:delText></w:r><w:bookmarkEnd w:id="9"/>"#
                    )
                ))
            ),
            None,
            Ok("Before.\nAfter.\n".into()),
        ),
        (
            "a merged paragraph that keeps text, its bookmark end inside the deletion",
            "body",
            format!(
                "{before}{}{after}",
                removed(&format!(
                    r#"<w:bookmarkStart w:id="9" w:name="span"/><w:r><w:t>Kept.</w:t></w:r>{}"#,
                    deleted(r#"<w:r><w:delText>gone</w:delText></w:r><w:bookmarkEnd w:id="9"/>"#)
                ))
            ),
            None,
            Ok("Before.\nKept.After.\nbookmarks: span\n".into()),
        ),
        (
            "a paragraph removed whole before a table, its bookmark start beside the deletion that holds the end",
            "body",
            format!(
                "{before}{}{}{after}",
                removed(&format!(
                    r#"<w:bookmarkStart w:id="9" w:name="heading"/>{}"#,
                    deleted(r#"<w:r><w:delText>gone</w:delText></w:r><w:bookmarkEnd w:id="9"/>"#)
                )),
                one_cell_table(&plain("Cell.")),
            ),
            None,
            Ok("Before.\nCell.\t\nAfter.\n".into()),
        ),
        (
            "a bookmark end and a table removed whole after a control's last paragraph",
            "body",
            format!(
                r#"<w:p><w:bookmarkStart w:id="9" w:name="span"/><w:r><w:t>Before.</w:t></w:r></w:p>{}{after}"#,
                google_control(
                    100,
                    &format!(
                        r#"{}<w:bookmarkEnd w:id="9"/><w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:trPr><w:del w:id="5" w:author="A" w:date="{DATE}"/></w:trPr><w:tc>{}</w:tc></w:tr></w:tbl>"#,
                        removed("<w:r><w:t>Kept.</w:t></w:r>"),
                        removed_as(6, &deleted_as(7, "<w:r><w:delText>cell</w:delText></w:r>")),
                    )
                )
            ),
            None,
            Ok("Before.\nKept.After.\ngoog_rdk_100{Kept.After.}\nbookmarks: span\n".into()),
        ),
        (
            "a control removed whole after a control's last paragraph, ending a cell",
            "body",
            format!(
                "{before}{}{after}",
                one_cell_table(&google_control(
                    100,
                    &format!(
                        "{}{}",
                        removed("<w:r><w:t>Kept.</w:t></w:r>"),
                        google_control(
                            103,
                            &removed(&format!(
                                r#"<w:bookmarkStart w:id="7" w:name="inside"/>{}<w:bookmarkEnd w:id="7"/>"#,
                                deleted(gone)
                            ))
                        )
                    )
                ))
            ),
            None,
            Ok("Before.\nKept.\t\nAfter.\ngoog_rdk_100{Kept.}\n".into()),
        ),
        (
            "range markers between and inside chained controls",
            "body",
            format!(
                r#"<w:p><w:bookmarkStart w:id="8" w:name="first"/><w:r><w:t>Before.</w:t></w:r></w:p>{}{after}"#,
                chain_with(
                    r#"<w:bookmarkEnd w:id="8"/><w:commentRangeStart w:id="0"/>"#,
                    r#"<w:bookmarkStart w:id="9" w:name="second"/>"#,
                    &format!(r#"<w:bookmarkEnd w:id="9"/>{}"#, end(0)),
                )
            ),
            None,
            Ok("Before.\nKept. Also.\nAfter.\n--- comment (/word/comments.xml) ---\nNote\ngoog_rdk_100{Kept. Also.}\nbookmarks: first, second\n".into()),
        ),
        (
            "the first control's mark alone, by its id, then the rest",
            "body",
            format!("{before}{chain}{after}"),
            Some(11),
            Ok("Before.\nKept. Also.\nAfter.\ngoog_rdk_100{Kept. Also.}\n".into()),
        ),
        (
            "a paragraph that keeps text before a block control",
            "body",
            format!(
                "{before}{}{}{after}",
                removed("<w:r><w:t>Kept.</w:t></w:r>"),
                google_control(100, &plain("Inside.")),
            ),
            None,
            Err(
                "cannot remove the mark of a paragraph that keeps text before a block content control",
            ),
        ),
        (
            "a table of contents after a control's last mark",
            "body",
            format!(
                "{before}{}{}{after}",
                google_control(
                    100,
                    &removed(&format!("<w:r><w:t>Kept.</w:t></w:r>{}", deleted(gone)))
                ),
                concat!(
                    r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="Table of Contents"/>"#,
                    r#"<w:docPartUnique/></w:docPartObj></w:sdtPr><w:sdtContent>"#,
                    r#"<w:p><w:r><w:t>Contents</w:t></w:r></w:p></w:sdtContent></w:sdt>"#
                ),
            ),
            None,
            Err("the block content control after it has properties of its own"),
        ),
    ];
    for (name, story, xml, scope, outcome) in rows {
        let inserted = xml
            .replace("w:delText", "w:t")
            .replace("<w:del ", "<w:ins ")
            .replace("</w:del>", "</w:ins>");
        for (xml, accept) in [(xml, true), (inserted, false)] {
            let mut doc = match story {
                "body" => {
                    let mut base = doc_with(&["x"]);
                    for _ in 0..xml.matches("<w:commentReference ").count() {
                        base.add_comment_on_text("x", "A", "Note", Default::default())
                            .unwrap();
                    }
                    Document::from_bytes(&with_body(base.to_bytes().unwrap(), &xml)).unwrap()
                }
                "header" => {
                    let mut doc = doc_with(&["Before."]);
                    doc.set_header("Head.");
                    with_part(&mut doc, "header1.xml", |part| {
                        let open = part.find("<w:hdr").unwrap();
                        let open = open + part[open..].find('>').unwrap() + 1;
                        let close = part.rfind("</w:hdr>").unwrap();
                        format!("{}{xml}{}", &part[..open], &part[close..])
                    })
                }
                _ => {
                    let mut doc = Document::new();
                    let id = doc.add_footnote("Note.");
                    doc.add_paragraph("Before.").add_footnote_ref(id);
                    with_part(&mut doc, "footnotes.xml", |part| {
                        with_note_edited(part, "footnote", id, |_| xml.clone())
                    })
                }
            };
            let resolved = match (scope, accept) {
                (Some(id), true) => doc.accept_revision_id(id),
                (Some(id), false) => doc.reject_revision_id(id),
                (None, true) => doc.accept_all(),
                (None, false) => doc.reject_all(),
            };
            let text = match (resolved, &outcome) {
                (Err(error), Err(refusal)) => {
                    assert!(error.to_string().contains(refusal), "{name}: {error}");
                    continue;
                }
                (Err(error), Ok(_)) => panic!("{name}: {error}"),
                (Ok(_), Err(_)) => panic!("{name}: resolved"),
                (Ok(_), Ok(text)) => text,
            };
            let mut doc = reopen(&mut doc);
            if let Some(id) = scope {
                // That mark alone: the other changes stay tracked.
                let left = ids(&doc);
                assert!(!left.is_empty() && !left.contains(&id), "{name}: {left:?}");
                if accept {
                    doc.accept_all()
                } else {
                    doc.reject_all()
                }
                .unwrap();
            }
            let mut doc = reopen(&mut doc);
            // Each bookmark and comment range starts once and ends once.
            let xml = main_xml(&mut doc);
            for kind in ["bookmark", "commentRange"] {
                let ids = |marker: &str| {
                    let mut ids = xml
                        .split(&format!("<w:{kind}{marker} "))
                        .skip(1)
                        .map(|rest| {
                            rest.split("w:id=\"")
                                .nth(1)
                                .unwrap()
                                .split('"')
                                .next()
                                .unwrap()
                        })
                        .collect::<Vec<_>>();
                    ids.sort_unstable();
                    ids
                };
                let starts = ids("Start");
                assert!(
                    starts.windows(2).all(|pair| pair[0] != pair[1]),
                    "{name}: {xml}"
                );
                assert_eq!(starts, ids("End"), "{name}: {xml}");
            }
            // The text, then which controls hold it and the bookmarks left.
            let mut shape = doc.text_report().text;
            for control in doc.content_controls() {
                let tag = control.tag().unwrap_or_default();
                shape.push_str(&format!("{tag}{{{}}}\n", control.text().replace('\n', "|")));
            }
            let bookmarks = bookmark_names(&doc);
            if !bookmarks.is_empty() {
                shape.push_str(&format!("bookmarks: {}\n", bookmarks.join(", ")));
            }
            assert_eq!(&shape, text, "{name}");
            assert!(doc.revisions().is_empty(), "{name}");
            // Errors, and warnings such as a bookmark id used twice; not
            // the empty paragraphs and the missing title and author.
            let findings = doc
                .validate()
                .expect("validation runs")
                .findings
                .into_iter()
                .map(|finding| finding.message)
                .filter(|message| {
                    !message.contains("empty paragraph") && !message.starts_with("Missing document")
                })
                .collect::<Vec<_>>();
            assert_eq!(findings, Vec::<String>::new(), "{name}");
        }
    }
}
