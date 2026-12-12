//! Elements written self-closing or with nothing inside.

use super::*;

// ---- Owners written self-closing ----
// Google Docs leaves empty inline content controls written `<w:sdtContent/>`
// in ordinary paragraphs. An owner written self-closing reads as an empty
// one, keeps that form while nothing is written in it, and gets an end tag
// when the redline writes in it.

/// A paragraph holding an inline content control as Google Docs writes it,
/// with `inside` as its text, or empty and self-closing.
fn paragraph_with_control(word: &str, inside: Option<&str>) -> String {
    let content = inside.map_or("<w:sdtContent/>".to_owned(), |text| {
        format!("<w:sdtContent><w:r><w:t>{text}</w:t></w:r></w:sdtContent>")
    });
    format!(
        concat!(
            r#"<w:p><w:r><w:t xml:space="preserve">Alpha beta </w:t></w:r>"#,
            r#"<w:sdt><w:sdtPr><w:tag w:val="goog_rdk_1"/><w:id w:val="1"/></w:sdtPr>{}</w:sdt>"#,
            r#"<w:r><w:t>{}.</w:t></w:r></w:p>"#
        ),
        content, word
    )
}

/// Compare the body `original` with the body `edited` both ways, at every
/// granularity: each redline resolves to the body it goes to once accepted
/// and to the one it comes from once rejected, and `check` reads its main
/// part.
fn check_paragraphs_both_ways(original: &str, edited: &str, check: impl Fn(&str, bool)) {
    for (from, to, forward) in [(original, edited, true), (edited, original, false)] {
        for granularity in [
            ComparisonGranularity::Run,
            ComparisonGranularity::Word,
            ComparisonGranularity::Character,
        ] {
            let context = format!("{granularity:?}, forward {forward}");
            let mut doc = doc_with_body(from);
            let options = ComparisonOptions {
                granularity,
                ..Default::default()
            };
            let diagnostics = doc
                .compare_with_options(&doc_with_body(to), AUTHOR, DATE, &options)
                .unwrap_or_else(|error| panic!("{context}: {error}"));
            assert!(diagnostics.is_empty(), "{context}: {diagnostics:?}");
            let mut doc = reopen(&mut doc);
            check(&main_xml(&mut doc), forward);
            assert_eq!(
                texts(&accepted(&mut doc)),
                texts(&doc_with_body(to)),
                "{context}"
            );
            assert_eq!(
                texts(&rejected(&mut doc)),
                texts(&doc_with_body(from)),
                "{context}"
            );
        }
    }
}

#[test]
fn a_changed_paragraph_holding_an_empty_control_written_self_closing_is_compared() {
    // The control stays as Google Docs wrote it.
    check_paragraphs_both_ways(
        &paragraph_with_control("gamma", None),
        &paragraph_with_control("delta", None),
        |xml, _| assert!(xml.contains("<w:sdtContent/></w:sdt>"), "{xml}"),
    );
    // Nested in a control that holds text.
    let nested = |word: &str| {
        paragraph_with_control(word, Some("kept")).replace(
            "<w:sdtContent><w:r>",
            "<w:sdtContent><w:sdt><w:sdtPr/><w:sdtContent/></w:sdt><w:r>",
        )
    };
    check_paragraphs_both_ways(&nested("gamma"), &nested("delta"), |xml, _| {
        assert!(xml.contains("<w:sdtPr/><w:sdtContent/></w:sdt>"), "{xml}");
    });
}

#[test]
fn text_typed_in_an_empty_control_written_self_closing_is_tracked_inside_it() {
    for word in ["gamma", "delta"] {
        check_paragraphs_both_ways(
            &paragraph_with_control("gamma", None),
            &paragraph_with_control(word, Some("new")),
            |xml, forward| {
                let content = xml
                    .split_once("<w:sdtContent>")
                    .and_then(|(_, rest)| rest.split_once("</w:sdtContent>"))
                    .map_or("", |(content, _)| content);
                let tag = if forward { "<w:ins " } else { "<w:del " };
                assert!(
                    content.starts_with(tag) && content.contains(">new<"),
                    "{xml}"
                );
            },
        );
    }
}

/// Whether the last `local` Word owner of `xml` is written self-closing.
fn last_owner_is_self_closing(xml: &str, local: &str) -> bool {
    let start = xml
        .rfind(&format!("<w:{local} "))
        .unwrap_or_else(|| panic!("{local} owner in {xml}"));
    let end = start + xml[start..].find('>').expect("owner start tag");
    xml[..end].ends_with('/')
}

#[test]
fn a_changed_paragraph_holding_an_empty_revision_is_compared() {
    // An empty insertion or deletion marks nothing, and a tracked paragraph
    // mark is left as it was by an edit of the text: the paragraph compares,
    // and the earlier revision stays and resolves with the new ones.
    let mark = r#"<w:ins w:id="5" w:author="Earlier" w:date="2026-01-01T00:00:00Z"/>"#;
    for (properties, inside) in [
        ("", mark),
        (
            "",
            r#"<w:del w:id="5" w:author="Earlier" w:date="2026-01-01T00:00:00Z"></w:del>"#,
        ),
        (&*format!("<w:pPr><w:rPr>{mark}</w:rPr></w:pPr>"), ""),
    ] {
        let version = |word: &str| {
            doc_with_body(&format!(
                r#"<w:p>{properties}<w:r><w:t xml:space="preserve">Alpha {word} </w:t></w:r>{inside}<w:r><w:t>gamma.</w:t></w:r></w:p>{}"#,
                plain("Tail.")
            ))
        };
        let mut doc = redline(version("beta"), &version("delta"));
        assert!(
            main_part_xml(&mut doc).contains(r#"w:id="5""#),
            "{properties}{inside}"
        );
        assert_eq!(
            story_texts(&accepted(&mut doc)),
            story_texts(&accepted(&mut version("delta"))),
            "{properties}{inside}"
        );
        assert_eq!(
            story_texts(&rejected(&mut doc)),
            story_texts(&rejected(&mut version("beta"))),
            "{properties}{inside}"
        );
    }
}

#[test]
fn a_container_empty_in_one_version_reads_as_holding_one_empty_paragraph() {
    // No tracked change records a block control, a header, a footer, a text
    // box or a note itself, and the last mark of their content cannot be
    // taken out: one holding nothing in one version reads as holding one
    // empty paragraph, which the resolution giving that version back leaves.
    // A comment may hold nothing: its parts are replaced whole, exactly.
    let control = |content: &str| {
        doc_with_body(&format!(
            r#"<w:sdt><w:sdtPr><w:id w:val="5"/></w:sdtPr><w:sdtContent>{content}</w:sdtContent></w:sdt>{}"#,
            plain("After")
        ))
    };
    let story = |footer: bool, content: &str| {
        let mut doc = doc_with(&["Body."]);
        let (part, root) = if footer {
            doc.set_footer("Foot");
            ("footer1.xml", "w:ftr")
        } else {
            doc.set_header("Head");
            ("header1.xml", "w:hdr")
        };
        with_part(&mut doc, part, |xml| {
            let open = xml.find(&format!("<{root}")).unwrap();
            let open = open + xml[open..].find('>').unwrap() + 1;
            let close = xml.find(&format!("</{root}>")).unwrap();
            format!("{}{content}{}", &xml[..open], &xml[close..])
        })
    };
    let header = |content: &str| story(false, content);
    // A header with the main namespace as its only, default, namespace.
    let bare_header = |content: &str| {
        let mut doc = doc_with(&["Body."]);
        doc.set_header("Head");
        with_part(&mut doc, "header1.xml", |_| {
            let main = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
            format!(r#"<hdr xmlns="{main}">{}</hdr>"#, content.replace("w:", ""))
        })
    };
    let footer = |content: &str| story(true, content);
    let text_box = |content: &str| {
        doc_with_body(&format!(
            "<w:p><w:r><w:t>Boxed </w:t></w:r>{}</w:p>{}",
            crate::support::text_box_run(7, content),
            plain("After")
        ))
    };
    // A note whose reference sits in a tracked change is not paired by id,
    // so it is compared in place, as a story.
    let note = |content: &str| {
        let mut doc = doc_with_notes(&[("Claim.", Some("Source.")), ("Two.", Some("Old"))]);
        let mut doc = with_part_edited(&mut doc, "word/document.xml", |xml| {
            let reference = r#"<w:footnoteReference w:id="2"/></w:r>"#;
            let end = xml.find(reference).unwrap() + reference.len();
            let start = xml[..end].rfind("<w:r>").unwrap();
            format!(
                r#"{}<w:ins w:id="90" w:author="Ada" w:date="{DATE}">{}</w:ins>{}"#,
                &xml[..start],
                &xml[start..end],
                &xml[end..]
            )
        });
        with_part_edited(&mut doc, "word/footnotes.xml", |xml| {
            with_note_edited(xml, "footnote", 3, |_| content.to_owned())
        })
    };
    let comment = |content: &str| {
        let mut doc = doc_with(&["Hello brave world"]);
        doc.add_comment_on_text("brave", "Ada", "Note", Default::default())
            .unwrap();
        // Without paragraphs, its entries keyed by them go.
        for (part, entry) in [
            (
                "word/commentsExtended.xml",
                r#"<w15:commentEx w15:paraId="00000001" w15:done="0"/>"#,
            ),
            (
                "word/commentsIds.xml",
                r#"<w16cid:commentId w16cid:paraId="00000001" w16cid:durableId="00000001"/>"#,
            ),
        ] {
            doc = with_part_edited(&mut doc, part, |xml| xml.replace(entry, ""));
        }
        let mut doc = with_part_edited(&mut doc, "word/commentsExtensible.xml", |xml| {
            let start = xml.find("<w16cex:commentExtensible ").unwrap();
            let end = start + xml[start..].find('>').unwrap() + 1;
            format!("{}{}", &xml[..start], &xml[end..])
        });
        with_part_edited(&mut doc, "word/comments.xml", |xml| {
            let open = xml.find("<w:comment ").unwrap();
            let open = open + xml[open..].find('>').unwrap() + 1;
            let close = xml.find("</w:comment>").unwrap();
            format!("{}{content}{}", &xml[..open], &xml[close..])
        })
    };
    let inside = r#"<w:p><w:pPr><w:jc w:val="center"/></w:pPr><w:r><w:t>Inside</w:t></w:r></w:p>"#;
    // The versions as another writer writes them: the fill takes the prefix
    // (or the default namespace) the container is written with, and a
    // container written self-closing, or holding white space, is filled.
    use oxoffice_xml_test::Writing::{DefaultNamespace, EmptySelfClosed, OtherPrefixes};
    let written = |mut doc: Document, writing: Option<_>| match writing {
        Some(writing) => {
            let bytes = doc.to_bytes().unwrap();
            let rewritten = oxoffice_xml_test::rewrite_package(&bytes, writing)
                .unwrap()
                .0;
            Document::from_bytes(&rewritten).unwrap()
        }
        None => doc,
    };
    let (plain_only, closed, every) = (
        &[None][..],
        &[None, Some(EmptySelfClosed)][..],
        &[
            None,
            Some(OtherPrefixes),
            Some(DefaultNamespace),
            Some(EmptySelfClosed),
        ][..],
    );
    for (case, version, empty, writings) in [
        (
            "control",
            &control as &dyn Fn(&str) -> Document,
            "<w:p/>",
            every,
        ),
        ("header", &header, "<w:p/>", every),
        ("bare header", &bare_header, "<w:p/>", plain_only),
        ("footer", &footer, "<w:p/>", plain_only),
        ("text box", &text_box, "<w:p/>", closed),
        ("note", &note, "<w:p/>", plain_only),
        ("comment", &comment, "", plain_only),
    ] {
        let resolved = |content: &str| {
            version(if content.trim().is_empty() {
                empty
            } else {
                content
            })
        };
        for (from, to) in [("", inside), (inside, ""), ("\n ", inside)] {
            for &writing in writings {
                // White space holds no empty element to write another way.
                if from == "\n " && writing.is_some() {
                    continue;
                }
                let case = format!("{case}, {from:?} to {to:?}, {writing:?}");
                let mut doc = redline(
                    written(version(from), writing),
                    &written(version(to), writing),
                );
                assert_eq!(validation_errors(&doc), Vec::<String>::new(), "{case}");
                assert_eq!(
                    story_texts(&accepted(&mut doc)),
                    story_texts(&resolved(to)),
                    "{case}"
                );
                assert_eq!(
                    story_texts(&rejected(&mut doc)),
                    story_texts(&resolved(from)),
                    "{case}"
                );
            }
        }
    }
    // A control both versions leave empty stays as written, and a field
    // after it, in a paragraph added whole, is read where it sits.
    let original = control("");
    let edited = doc_with_body(&format!(
        r#"<w:sdt><w:sdtPr><w:id w:val="5"/></w:sdtPr><w:sdtContent></w:sdtContent></w:sdt>{PAGE_LINE}{}"#,
        plain("After")
    ));
    let mut doc = redline(control(""), &edited);
    assert!(main_part_xml(&mut doc).contains("<w:sdtContent></w:sdtContent>"));
    assert_eq!(story_texts(&accepted(&mut doc)), story_texts(&edited));
    assert_eq!(story_texts(&rejected(&mut doc)), story_texts(&original));
}

#[test]
fn an_empty_text_box_comment_or_note_written_self_closing_is_compared_around() {
    const EMPTY_BOX: &str = concat!(
        r#"<w:r><w:pict xmlns:v="urn:schemas-microsoft-com:vml"><v:shape id="box" style="width:120pt;height:40pt">"#,
        r#"<v:textbox><w:txbxContent/></v:textbox></v:shape></w:pict></w:r>"#
    );
    // Each pair of versions differs by the text of a paragraph around the
    // empty owner, which `part` keeps self-closing once compared.
    let in_body = |text: &str| doc_with_body(&format!("<w:p>{EMPTY_BOX}</w:p>{}", plain(text)));
    let in_header = |text: &str| {
        let mut doc = doc_with(&["Body."]);
        doc.set_header(text);
        with_part(&mut doc, "header1.xml", |xml| {
            xml.replacen("<w:r>", &format!("{EMPTY_BOX}<w:r>"), 1)
        })
    };
    let commented = |text: &str| {
        let mut doc = doc_with(&["Claim.", text]);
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
            let start = xml.find("<w:comment ").unwrap();
            let open = start + xml[start..].find('>').unwrap();
            let end = xml.find("</w:comment>").unwrap() + "</w:comment>".len();
            format!("{}/>{}", &xml[..open], &xml[end..])
        })
    };
    let noted = |owner: &str, text: &str| {
        let paragraphs = [("Claim.", Some("Source.")), (text, None)];
        let mut doc = if owner == "footnote" {
            doc_with_notes(&paragraphs)
        } else {
            doc_with_endnote_texts(&paragraphs)
        };
        with_part(&mut doc, &format!("{owner}s.xml"), |xml| {
            let start = xml.rfind(&format!("<w:{owner} ")).unwrap();
            let open = start + xml[start..].find('>').unwrap();
            let end = xml.rfind(&format!("</w:{owner}>")).unwrap() + owner.len() + 5;
            format!("{}/>{}", &xml[..open], &xml[end..])
        })
    };
    let version = |part: &str, text: &str| match part {
        "document.xml" => in_body(text),
        "header1.xml" => in_header(text),
        "comments.xml" => commented(text),
        notes => noted(notes.trim_end_matches("s.xml"), text),
    };
    for (part, owner) in [
        ("document.xml", "txbxContent"),
        ("header1.xml", "txbxContent"),
        ("comments.xml", "comment"),
        ("footnotes.xml", "footnote"),
        ("endnotes.xml", "endnote"),
    ] {
        let mut doc = redline(version(part, "Before."), &version(part, "After."));
        let package = crate::support::package_parts(&doc.to_bytes().unwrap());
        let xml = String::from_utf8_lossy(&package[&format!("word/{part}")]).into_owned();
        if owner == "txbxContent" {
            assert!(xml.contains("<w:txbxContent/>"), "{part}: {xml}");
        } else {
            assert!(last_owner_is_self_closing(&xml, owner), "{part}: {xml}");
        }
        assert_eq!(
            story_texts(&accepted(&mut doc)),
            story_texts(&version(part, "After.")),
            "{part}"
        );
        assert_eq!(
            story_texts(&rejected(&mut doc)),
            story_texts(&version(part, "Before.")),
            "{part}"
        );
    }
}

#[test]
fn a_paragraph_holding_an_empty_text_written_with_an_end_tag_is_compared() {
    let before = r#"<w:p><w:r><w:t>Before</w:t></w:r></w:p>"#;
    let holding = |word: &str| {
        format!(r#"<w:p><w:r><w:t></w:t></w:r><w:r><w:t>Alpha {word}</w:t></w:r></w:p>"#)
    };
    // The paragraph deleted, or inserted.
    check_paragraphs_both_ways(&format!("{before}{}", holding("beta")), before, |_, _| {});
    // A paragraph inserted before it while its text changes.
    check_paragraphs_both_ways(
        &format!("{before}{}", holding("beta")),
        &format!("{before}{before}{}", holding("gamma")),
        |_, _| {},
    );
}

// ---- Empty paragraphs, in every form a producer writes them ----

#[test]
fn an_empty_paragraph_compares_whichever_way_it_is_written() {
    let text = |text: &str| format!(r#"<w:p><w:r><w:t>{text}</w:t></w:r></w:p>"#);
    let edited_body = format!("{}{}", text("Mid CHANGED."), text("Moved"));
    for form in [
        "<w:p/>",
        "<w:p></w:p>",
        "<w:p> </w:p>",
        r#"<w:p w:rsidR="00A00001"></w:p>"#,
        "<w:p><w:pPr></w:pPr></w:p>",
    ] {
        let original_body = format!("{form}{}{}", text("Mid."), text("Moved"));
        for granularity in [
            ComparisonGranularity::Run,
            ComparisonGranularity::Word,
            ComparisonGranularity::Character,
        ] {
            let context = format!("{form}, {granularity:?}");
            let mut doc = doc_with_body(&original_body);
            let options = ComparisonOptions {
                granularity,
                ..Default::default()
            };
            doc.compare_with_options(&doc_with_body(&edited_body), AUTHOR, DATE, &options)
                .unwrap_or_else(|error| panic!("{context}: {error}"));
            let wanted = texts(&reopen(&mut doc_with_body(&edited_body)));
            assert_eq!(texts(&accepted(&mut doc)), wanted, "{context}");
            let original = texts(&reopen(&mut doc_with_body(&original_body)));
            assert_eq!(texts(&rejected(&mut doc)), original, "{context}");
        }
    }
}

// ---- What Word reads the same, written another way ----

/// Each pair is written differently by two producers where Word reads the
/// same thing, beside an edit: it compares both ways at every granularity.
#[test]
fn a_producers_other_writing_of_markers_and_properties_compares_both_ways() {
    let text = |text: &str| format!(r#"<w:p><w:r><w:t>{text}</w:t></w:r></w:p>"#);
    // A bookmark that starts in a heading and ends after it, between
    // paragraphs, its start closed with ` />` by the second producer.
    let bookmarked = |close: &str, intro: &str| {
        format!(
            r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:bookmarkStart w:id="0" w:name="OLE_LINK5"{close}><w:r><w:t>Administration</w:t></w:r></w:p><w:bookmarkEnd w:id="0"/>{}"#,
            text(intro)
        )
    };
    // A paragraph with a second `w:pPr`, which Word does not read: it goes
    // with the paragraph inserted, deleted or replaced whole.
    let listed = |level: u8, words: &str| {
        format!(
            r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="{level}"/><w:numId w:val="1"/></w:numPr></w:pPr><w:pPr><w:spacing w:before="0" w:after="0"/></w:pPr><w:r><w:t>{words}</w:t></w:r></w:p>"#
        )
    };
    // An empty paragraph whose mark gains fonts.
    let marked = |properties: &str| {
        format!(
            "{}<w:p><w:pPr>{properties}</w:pPr></w:p>{}",
            text("Before."),
            text("After.")
        )
    };
    let rows = [
        (bookmarked("/", "Intro."), bookmarked(" /", "Intro text.")),
        (
            format!("{}{}", listed(0, "one"), listed(0, "two")),
            format!(
                "{}{}{}",
                listed(0, "one"),
                listed(1, "new"),
                listed(0, "two")
            ),
        ),
        (
            format!("{}{}", listed(0, "test"), listed(0, "two")),
            format!("{}{}", listed(0, "other words here"), listed(0, "two")),
        ),
        // The story's last paragraph, which keeps its mark.
        (
            format!("{}{}", listed(0, "one"), listed(0, "test")),
            format!("{}{}", listed(0, "one"), listed(0, "other words here")),
        ),
        (
            marked(r#"<w:pStyle w:val="Body"/><w:rPr><w:b/></w:rPr>"#),
            marked(
                r#"<w:spacing w:after="0"/><w:rPr><w:rFonts w:ascii="Arial Narrow" w:hAnsi="Arial Narrow"/><w:sz w:val="18"/></w:rPr>"#,
            ),
        ),
    ];
    for (original, edited) in rows {
        check_paragraphs_both_ways(&original, &edited, |_, _| {});
    }
    // A last paragraph whose second `w:pPr` differs keeps one mark, which
    // cannot hold both: refused, naming it.
    let mut original = doc_with_body(&listed(0, "test"));
    let edited = doc_with_body(
        &listed(0, "other words here").replace(r#"w:before="0""#, r#"w:before="240""#),
    );
    let error = original.compare(&edited, AUTHOR, DATE).unwrap_err();
    assert!(
        error.to_string().contains("second paragraph properties"),
        "{error}"
    );
}
