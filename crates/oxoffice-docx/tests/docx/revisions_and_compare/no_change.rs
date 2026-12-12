//! Differences of writing that are no change, and held paragraphs whose change is refused.

use super::*;

/// A document with one paragraph per id of `links`, each a hyperlink through
/// that relationship id, the last one followed by the text `tail`, and one
/// relationship to `address` per distinct id.
fn doc_with_links(links: &[&str], address: &str, tail: &str) -> Document {
    let body = links
        .iter()
        .enumerate()
        .map(|(index, id)| {
            format!(
                r#"<w:p><w:hyperlink xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="{id}"><w:r><w:t>site {index}</w:t></w:r></w:hyperlink>{}</w:p>"#,
                if index + 1 == links.len() && !tail.is_empty() {
                    format!(r#"<w:r><w:t xml:space="preserve">{tail}</w:t></w:r>"#)
                } else {
                    String::new()
                }
            )
        })
        .collect::<String>();
    let mut doc = doc_with_body(&body);
    let mut package =
        oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(doc.to_bytes().unwrap()))
            .unwrap();
    let relationships = package.get_or_create_part_rels("/word/document.xml");
    let mut ids = links.to_vec();
    ids.dedup();
    for id in ids {
        relationships.items.push(oxoffice_opc::Relationship {
            id: id.to_owned(),
            rel_type:
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink"
                    .to_owned(),
            target: address.to_owned(),
            target_mode: Some("External".to_owned()),
        });
    }
    let mut out = std::io::Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    Document::from_bytes(&out.into_inner()).unwrap()
}

#[test]
fn links_reaching_one_address_through_other_relationships_are_no_change() {
    const SITE: &str = "https://example.com/";
    for (original, edited) in [
        (
            &["rIdShared", "rIdShared"][..],
            &["rIdShared", "rIdOther"][..],
        ),
        (&["rIdA", "rIdB"][..], &["rIdC", "rIdC"][..]),
    ] {
        let mut doc = redline(
            doc_with_links(original, SITE, ""),
            &doc_with_links(edited, SITE, ""),
        );
        assert_eq!(kinds(&doc), [], "{original:?} against {edited:?}");
        let urls = |doc: &Document| {
            doc.links()
                .into_iter()
                .map(|link| link.url)
                .collect::<Vec<_>>()
        };
        assert_eq!(urls(&doc), [Some(SITE.to_owned()), Some(SITE.to_owned())]);
        assert_eq!(urls(&accepted(&mut doc)), urls(&rejected(&mut doc)));
    }
}

/// A document with a header and a footer and the text `body`, their
/// relationships under the ids `ids` (header, footer) in place of the ones
/// the writer allocates, as Word numbers them again on every save.
fn doc_with_story_ids(body: &str, ids: [&str; 2]) -> Document {
    let mut doc = doc_with(&[body]);
    doc.set_header("Head");
    doc.set_footer("Foot");
    let mut package =
        oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(doc.to_bytes().unwrap()))
            .unwrap();
    let mut renamed = Vec::new();
    for relationship in &mut package.get_or_create_part_rels("/word/document.xml").items {
        let id = if relationship.rel_type.ends_with("/header") {
            ids[0]
        } else if relationship.rel_type.ends_with("/footer") {
            ids[1]
        } else {
            continue;
        };
        renamed.push((std::mem::replace(&mut relationship.id, id.to_owned()), id));
    }
    let mut xml =
        String::from_utf8(package.get_part("/word/document.xml").unwrap().to_vec()).unwrap();
    for (old, new) in renamed {
        xml = xml.replace(&format!(r#"r:id="{old}""#), &format!(r#"r:id="{new}""#));
    }
    package.set_part("/word/document.xml", xml.into_bytes());
    let mut out = std::io::Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    Document::from_bytes(&out.into_inner()).unwrap()
}

#[test]
fn a_header_and_footer_reached_through_other_relationship_ids_are_no_change() {
    // Word numbers the relationship ids of the stories again on every save.
    // The same parts under other ids are the same stories, with or without
    // an edit next to them.
    for (original, edited) in [("Body.", "Body."), ("Body text.", "Body changed.")] {
        resolves_both_ways(
            || doc_with_story_ids(original, ["rId10", "rId11"]),
            || doc_with_story_ids(edited, ["rId20", "rId10"]),
            &format!("{original} against {edited}"),
        );
    }
    let mut doc = redline(
        doc_with_story_ids("Body.", ["rId10", "rId11"]),
        &doc_with_story_ids("Body.", ["rId20", "rId10"]),
    );
    assert_eq!(kinds(&doc), []);
    assert_eq!(texts(&accepted(&mut doc)), ["Body."]);
}

#[test]
fn a_header_relationship_no_section_refers_to_is_ignored() {
    // Word can leave the relationship of a header it no longer uses behind,
    // here to a part the package lacks.
    let with_orphan = |body: &str| {
        let mut doc = doc_with_story_ids(body, ["rId10", "rId11"]);
        let mut package =
            oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(doc.to_bytes().unwrap()))
                .unwrap();
        package
            .get_or_create_part_rels("/word/document.xml")
            .items
            .push(oxoffice_opc::Relationship {
                id: "rId30".to_owned(),
                rel_type:
                    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/header"
                        .to_owned(),
                target: "header9.xml".to_owned(),
                target_mode: None,
            });
        let mut out = std::io::Cursor::new(Vec::new());
        package.write_to(&mut out).unwrap();
        Document::from_bytes(&out.into_inner()).unwrap()
    };
    resolves_both_ways(
        || doc_with_story_ids("Body text.", ["rId10", "rId11"]),
        || with_orphan("Body changed."),
        "orphan header relationship",
    );
}

#[test]
fn a_notes_part_holding_only_separators_is_no_note() {
    // Word writes the part of the notes with its two separators in one save
    // and leaves it out in another: neither holds a note.
    let separators_only = |body: &str| {
        let mut doc = doc_with_notes(&[(body, Some("A note."))]);
        let mut doc = with_part_edited(&mut doc, "word/footnotes.xml", |xml| {
            let start = xml.find(r#"<w:footnote w:id="#).expect("the note");
            let end = start + xml[start..].find("</w:footnote>").unwrap() + "</w:footnote>".len();
            format!("{}{}", &xml[..start], &xml[end..])
        });
        with_part_edited(&mut doc, "word/document.xml", |xml| {
            let reference = xml.find("<w:footnoteReference").expect("the reference");
            let start = xml[..reference].rfind("<w:r>").expect("its run");
            let end = reference + xml[reference..].find("</w:r>").unwrap() + "</w:r>".len();
            format!("{}{}", &xml[..start], &xml[end..])
        })
    };
    // A note of a type no one writes is a note, and refused, not dropped.
    let odd_note = |body: &str| {
        let mut doc = separators_only(body);
        with_part_edited(&mut doc, "word/footnotes.xml", |xml| {
            xml.replacen(
                "</w:footnotes>",
                r#"<w:footnote w:type="odd" w:id="7"><w:p><w:r><w:t>Odd.</w:t></w:r></w:p></w:footnote></w:footnotes>"#,
                1,
            )
        })
    };
    let absent = |body: &str| doc_with(&[body]);
    for (original, edited) in [
        (
            &odd_note as &dyn Fn(&str) -> Document,
            &absent as &dyn Fn(&str) -> Document,
        ),
        (&absent, &odd_note),
    ] {
        let refused = original("Body text.")
            .compare(&edited("Body changed."), AUTHOR, DATE)
            .unwrap_err();
        assert!(refused.to_string().contains("footnote"), "{refused}");
    }
    for (original, edited, case) in [
        (
            &separators_only as &dyn Fn(&str) -> Document,
            &absent as &dyn Fn(&str) -> Document,
            "part then none",
        ),
        (&absent, &separators_only, "none then part"),
    ] {
        resolves_both_ways(|| original("Body text."), || edited("Body changed."), case);
    }
}

// ---- Comparing editors' files ----
// A comparison of the corpus report costs seconds in a debug build, so these
// tests compare once and read the redline back through its resolved copy.

#[test]
fn a_held_paragraph_whose_dropped_value_changed_keeps_the_refusal() {
    // Automatic spacing turned from on to off: the held paragraph changed,
    // and the comparison may not replace it.
    let body = |value: &str| {
        doc_with_body(&format!(
            concat!(
                r#"<w:p><w:r><w:t>Term.</w:t></w:r></w:p>"#,
                r#"<w:p><w:pPr><w:spacing w:beforeAutospacing="{}"/></w:pPr><w:r><w:t xml:space="preserve">Kept </w:t></w:r>"#,
                r#"<w:ins w:id="1" w:author="Earlier" w:date="2026-01-01T00:00:00Z"><w:r><w:t>clause.</w:t></w:r></w:ins></w:p>"#,
            ),
            value
        ))
    };
    let mut original = body("on");
    let error = original.compare(&body("0"), AUTHOR, DATE).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("holds an existing tracked revision"),
        "{error}"
    );
    // Two spellings of on are the same value: the held paragraph is unchanged.
    let mut original = body("on");
    original.compare(&body("1"), AUTHOR, DATE).unwrap();
    // A value the reader drops by design: the residual keeps it.
    let body = |properties: &str| {
        doc_with_body(&format!(
            concat!(
                r#"<w:p><w:r><w:t>Term.</w:t></w:r></w:p>"#,
                r#"<w:p><w:pPr>{}</w:pPr><w:r><w:t xml:space="preserve">Kept </w:t></w:r>"#,
                r#"<w:ins w:id="1" w:author="Earlier" w:date="2026-01-01T00:00:00Z"><w:r><w:t>clause.</w:t></w:r></w:ins></w:p>"#,
            ),
            properties
        ))
    };
    let mut original = body(r#"<w:jc w:val="bogus"/>"#);
    let error = original.compare(&body(""), AUTHOR, DATE).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("holds an existing tracked revision"),
        "{error}"
    );
}

#[test]
fn a_held_paragraph_written_with_other_indentation_compares_unchanged() {
    // Blank text between elements is indentation, and an empty `w:rPr` is
    // no run properties: a save writes neither.
    let body = |gap: &str, empty: &str| {
        doc_with_body(&format!(
            concat!(
                r#"<w:p><w:r><w:t>Term.</w:t></w:r></w:p>"#,
                r#"<w:p><w:r>{1}<w:t xml:space="preserve">Kept </w:t></w:r>{0}"#,
                r#"<w:ins w:id="1" w:author="Earlier" w:date="2026-01-01T00:00:00Z"><w:r><w:t>clause.</w:t></w:r></w:ins></w:p>"#,
            ),
            gap, empty
        ))
    };
    let mut original = body("\n    ", "<w:rPr/>");
    original.compare(&body("", ""), AUTHOR, DATE).unwrap();
}

#[test]
fn a_held_paragraph_with_indentation_and_a_value_written_another_way_compares_unchanged() {
    // Both differences at once: the save drops the indentation between the
    // elements and writes `w:val="0"` as `false`; the residual is the same.
    let body = |gap: &str, off: &str| {
        doc_with_body(&format!(
            concat!(
                r#"<w:p><w:r><w:t>Term.</w:t></w:r></w:p>"#,
                r#"<w:p>{0}<w:r><w:rPr><w:rtl w:val="{1}"/></w:rPr><w:t xml:space="preserve">Kept </w:t></w:r>{0}"#,
                r#"<w:ins w:id="1" w:author="Earlier" w:date="2026-01-01T00:00:00Z"><w:r><w:t>clause.</w:t></w:r></w:ins>{0}</w:p>"#,
            ),
            gap, off
        ))
    };
    let mut original = body("\n    ", "0");
    original.compare(&body("", "false"), AUTHOR, DATE).unwrap();
}

#[test]
fn a_held_paragraph_whose_blank_math_text_changed_keeps_the_refusal() {
    // Blank text is content in a math run: the held paragraph changed, and
    // the comparison may not replace it.
    let body = |text: &str| {
        doc_with_body(&format!(
            concat!(
                r#"<w:p><w:ins w:id="1" w:author="Earlier" w:date="2026-01-01T00:00:00Z">"#,
                r#"<w:r><w:t>Area </w:t></w:r></w:ins>"#,
                r#"<m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">"#,
                r#"<m:r><m:t xml:space="preserve">{}</m:t></m:r></m:oMath></w:p>"#,
            ),
            text
        ))
    };
    let mut original = body(" ");
    let error = original.compare(&body("  "), AUTHOR, DATE).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("holds an existing tracked revision"),
        "{error}"
    );
}

// ---- LibreOffice files and final tables ----

// A textless run whose properties are written `<w:rPr></w:rPr>`, as
// LibreOffice writes its empty paragraphs, reads as the run the model writes
// back.
#[test]
fn an_empty_run_written_by_libreoffice_does_not_block_the_comparison() {
    let body = r#"<w:p><w:r><w:t>first</w:t></w:r></w:p><w:p><w:pPr><w:rPr></w:rPr></w:pPr><w:r><w:rPr></w:rPr></w:r></w:p>"#;
    let mut edited = doc_with_body(body);
    edited.add_paragraph("added");
    let mut doc = redline(doc_with_body(body), &edited);
    assert!(
        kinds(&doc)
            .iter()
            .all(|kind| *kind == RevisionKind::Insertion),
        "only the added paragraph is a change: {:?}",
        kinds(&doc)
    );
    assert_eq!(texts(&accepted(&mut doc)), ["first", "", "added"]);
}

// LibreOffice writes `<w:rPr></w:rPr>` on its runs, here on the run that
// closes its table of contents in the paragraph after the entries: it reads
// as `<w:rPr/>`, which carries no formatting, so the field's end keeps its
// place among the run's children.
#[test]
fn a_field_closed_by_a_run_with_empty_properties_does_not_block_the_comparison() {
    let body = concat!(
        r#"<w:p><w:pPr><w:pStyle w:val="TOC1"/><w:rPr></w:rPr></w:pPr>"#,
        r#"<w:r><w:fldChar w:fldCharType="begin"></w:fldChar></w:r>"#,
        r#"<w:r><w:rPr><w:webHidden/></w:rPr><w:instrText xml:space="preserve"> TOC \z \o &quot;1-3&quot; \u \h</w:instrText></w:r>"#,
        r#"<w:r><w:rPr><w:webHidden/></w:rPr><w:fldChar w:fldCharType="separate"/></w:r>"#,
        r#"<w:hyperlink w:anchor="_Toc217000001">"#,
        r#"<w:r><w:rPr><w:webHidden/></w:rPr><w:fldChar w:fldCharType="begin"></w:fldChar></w:r>"#,
        r#"<w:r><w:rPr><w:webHidden/></w:rPr><w:instrText xml:space="preserve">PAGEREF _Toc217000001 \h</w:instrText></w:r>"#,
        r#"<w:r><w:rPr><w:webHidden/></w:rPr><w:fldChar w:fldCharType="separate"/></w:r>"#,
        r#"<w:r><w:rPr><w:webHidden/></w:rPr><w:t>1</w:t><w:tab/><w:t>Introduction</w:t><w:tab/><w:t>1</w:t></w:r>"#,
        r#"<w:r><w:rPr><w:webHidden/></w:rPr><w:fldChar w:fldCharType="end"/></w:r></w:hyperlink></w:p>"#,
        r#"<w:p><w:pPr><w:rPr></w:rPr></w:pPr><w:r><w:rPr></w:rPr></w:r>"#,
        r#"<w:r><w:rPr></w:rPr><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
    );
    for spelling in [
        "<w:rPr></w:rPr>",
        "<w:rPr>\n</w:rPr>",
        "<w:rPr><w:rFonts/></w:rPr>",
    ] {
        let body = body.replace("<w:rPr></w:rPr>", spelling);
        let original = texts(&doc_with_body(&body));
        let mut edited = doc_with_body(&body);
        edited.add_paragraph("Added");
        let edited = reopen(&mut edited);
        let mut doc = redline(doc_with_body(&body), &edited);
        assert_eq!(revision_texts(&doc, RevisionKind::Insertion), ["Added"]);
        assert!(
            !kinds(&doc).contains(&RevisionKind::Deletion),
            "{:?}",
            kinds(&doc)
        );
        let mut expected = original.clone();
        expected.push("Added".to_owned());
        assert_eq!(texts(&accepted(&mut doc)), expected);
        assert_eq!(texts(&rejected(&mut doc)), original);
    }
}

// Google Docs writes `<w:tcPr/>` in every cell and LibreOffice
// `<w:trPr></w:trPr>` in every row: empty properties are no formatting.
#[test]
fn empty_row_and_cell_properties_compare_as_no_formatting() {
    let table = |row: &str, cell: &str| {
        doc_with_body(&format!(
            r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr>{row}<w:tc>{cell}<w:p><w:r><w:t>cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/>"#
        ))
    };
    for (original, edited) in [
        (table("<w:trPr/>", "<w:tcPr/>"), table("", "")),
        (
            table("", ""),
            table("<w:trPr></w:trPr>", "<w:tcPr></w:tcPr>"),
        ),
    ] {
        let mut doc = original;
        let diagnostics = doc.compare(&edited, AUTHOR, DATE).unwrap();
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert!(doc.revisions().is_empty());
    }
}

// ---- Equations ----

const MATH_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

/// The main story as saved.
pub(super) fn main_xml(doc: &mut Document) -> String {
    let bytes = doc.to_bytes().expect("document saves");
    String::from_utf8(crate::support::package_parts(&bytes)["word/document.xml"].clone())
        .expect("main part is UTF-8")
}

/// The text of every `m:t` of the main story, in order.
fn math_texts(doc: &mut Document) -> Vec<String> {
    main_xml(doc)
        .split("<m:t")
        .skip(1)
        .filter(|rest| rest.starts_with(['>', ' ']))
        .map(|rest| {
            let content = &rest[rest.find('>').map_or(rest.len(), |end| end + 1)..];
            content
                .split("</m:t>")
                .next()
                .unwrap_or_default()
                .to_owned()
        })
        .collect()
}

// Empty paragraph properties that hold only an attribute, then an equation
// at the same run boundary: the equation still reads as itself once the
// comparison's check leaves those properties out.
#[test]
fn an_equation_after_empty_paragraph_properties_is_no_change() {
    let body = format!(
        concat!(
            r#"<w:p><w:pPr xmlns:x="urn:x" x:a="1"/><m:oMath xmlns:m="{}"><m:f><m:fPr><m:ctrlPr><w:rPr><w:i/></w:rPr></m:ctrlPr></m:fPr>"#,
            r#"<m:num><m:r><m:t>1</m:t></m:r></m:num><m:den><m:r><m:t>2</m:t></m:r></m:den></m:f></m:oMath></w:p>"#,
            r#"<w:p><w:r><w:t>small</w:t></w:r></w:p>"#,
        ),
        MATH_NS
    );
    let mut edited = doc_with_body(&body);
    assert_eq!(
        edited
            .replace_all(&HashMap::from([("small", "large")]))
            .unwrap(),
        1
    );
    let edited = reopen(&mut edited);
    let mut doc = redline(doc_with_body(&body), &edited);
    assert_eq!(revision_texts(&doc, RevisionKind::Deletion), ["small"]);
    assert_eq!(math_texts(&mut accepted(&mut doc)), ["1", "2"]);
}

#[test]
fn a_comparison_tracks_a_break_that_only_changes_where_its_text_restarts() {
    // The clear is part of the break: a break that starts clearing the
    // floats is a change, as a page break replacing a line break is.
    let body = |br: &str| {
        doc_with_body(&format!(
            "<w:p><w:r><w:t>x</w:t>{br}<w:t>y</w:t></w:r></w:p>"
        ))
    };
    let cleared = r#"<w:br w:type="textWrapping" w:clear="all"/>"#;
    let doc = redline(body("<w:br/>"), &body(cleared));
    let xml = doc.part_xml("word/document.xml").unwrap();
    assert!(xml.contains("<w:delText>x</w:delText><w:br/>"), "{xml}");
    assert!(xml.contains(&format!("<w:t>x</w:t>{cleared}")), "{xml}");
    let doc = redline(body(cleared), &body(cleared));
    let xml = doc.part_xml("word/document.xml").unwrap();
    assert!(!xml.contains("<w:ins") && !xml.contains("<w:del"), "{xml}");
}

#[test]
fn a_changed_section_keeps_one_kept_child_under_any_prefix() {
    // `w:formProt` is kept as written: the redline holds it once in the
    // section and once in its `w:sectPrChange`, whatever the prefix.
    let body = |margin: u32| {
        crate::support::docx_with_body(&format!(
            concat!(
                r#"<w:p><w:pPr><w:sectPr><w:pgSz w:w="12240" w:h="15840"/>"#,
                r#"<w:pgMar w:top="{0}" w:right="1440" w:bottom="1440" w:left="1440"/>"#,
                r#"<w:formProt w:val="false"/></w:sectPr></w:pPr><w:r><w:t>Body</w:t></w:r></w:p>"#,
            ),
            margin
        ))
    };
    let edited = Document::from_bytes(&body(1000)).unwrap();
    let prefixed =
        oxoffice_xml_test::rewrite_package(&body(1440), oxoffice_xml_test::Writing::OtherPrefixes)
            .unwrap()
            .0;
    for (name, bytes) in [("w", body(1440)), ("other prefixes", prefixed)] {
        let mut original = Document::from_bytes(&bytes).unwrap();
        original.compare(&edited, AUTHOR, DATE).unwrap();
        let saved = original.to_bytes().unwrap();
        let part = crate::support::package_parts(&saved)["word/document.xml"].clone();
        let xml = String::from_utf8(part).unwrap();
        assert_eq!(xml.matches(":formProt").count(), 2, "{name}: {xml}");
    }
}

#[test]
fn a_held_revision_written_with_other_markup_spacing_compares_unchanged() {
    // Space inside the end tags of a tracked deletion is how it is written,
    // not what it holds; the paragraph's `w:val="0"` is also read as `false`.
    let body = |end: &str, off: &str| {
        doc_with_body(&format!(
            concat!(
                r#"<w:p><w:r><w:t>Term.</w:t></w:r></w:p>"#,
                r#"<w:p><w:r><w:rPr><w:rtl w:val="{1}"/></w:rPr><w:t xml:space="preserve">Kept </w:t></w:r>"#,
                r#"<w:del w:id="1" w:author="Earlier" w:date="2026-01-01T00:00:00Z"><w:r><w:delText>four</w:delText{0}></w:r{0}></w:del{0}></w:p>"#,
            ),
            end, off
        ))
    };
    let mut original = body("\n  ", "0");
    original.compare(&body("", "false"), AUTHOR, DATE).unwrap();
}

/// `original` compared with `edited` by run and by word: the redline
/// resolves to either version.
pub(super) fn resolves_both_ways(
    original: impl Fn() -> Document,
    edited: impl Fn() -> Document,
    case: &str,
) {
    for granularity in [ComparisonGranularity::Run, ComparisonGranularity::Word] {
        let options = ComparisonOptions {
            granularity,
            ..ComparisonOptions::default()
        };
        let mut doc = original();
        doc.compare_with_options(&edited(), AUTHOR, DATE, &options)
            .unwrap_or_else(|error| panic!("{case}, {granularity:?}: {error}"));
        let mut doc = reopen(&mut doc);
        assert_eq!(
            story_texts(&accepted(&mut doc)),
            story_texts(&edited()),
            "{case}, {granularity:?}"
        );
        assert_eq!(
            story_texts(&rejected(&mut doc)),
            story_texts(&original()),
            "{case}, {granularity:?}"
        );
    }
}

#[test]
fn proofing_marks_written_on_one_side_only_are_no_change() {
    // Word writes its spelling and grammar marks anew on each check: a mark
    // around replaced words, or around words one version alone marks, is
    // no difference and does not block the comparison. The original's marks
    // stay where they are.
    let marked = |words: &str, tail: &str| {
        format!(
            r#"<w:p><w:proofErr w:type="gramStart"/><w:r><w:t>{words}</w:t></w:r><w:proofErr w:type="gramEnd"/><w:r><w:t xml:space="preserve"> {tail}</w:t></w:r></w:p>"#
        )
    };
    let unmarked = |words: &str, tail: &str| {
        format!(
            r#"<w:p><w:r><w:t>{words}</w:t></w:r><w:r><w:t xml:space="preserve"> {tail}</w:t></w:r></w:p>"#
        )
    };
    for (case, original, edited) in [
        (
            "marked words replaced",
            marked("Normal page", "footer") + &plain("Kept."),
            unmarked("Odd page", "footer") + &plain("Kept."),
        ),
        (
            "mark dropped, other paragraph edited",
            marked("Normal page", "footer") + &plain("Kept."),
            unmarked("Normal page", "footer") + &plain("Changed."),
        ),
        (
            "mark added, other paragraph edited",
            unmarked("Normal page", "footer") + &plain("Kept."),
            marked("Normal page", "footer") + &plain("Changed."),
        ),
    ] {
        resolves_both_ways(|| doc_with_body(&original), || doc_with_body(&edited), case);
        // The original's marks stay in the redline as they were written.
        let marks = |xml: &str| {
            xml.match_indices("<w:proofErr ")
                .map(|(at, _)| xml[at..].split_once("/>").unwrap().0.to_owned())
                .collect::<Vec<_>>()
        };
        let mut doc = doc_with_body(&original);
        doc.compare(&doc_with_body(&edited), AUTHOR, DATE).unwrap();
        assert_eq!(marks(&main_xml(&mut doc)), marks(&original), "{case}");
    }
}

#[test]
fn note_separators_written_again_by_word_are_no_change() {
    // Word gives the separator paragraphs of the notes part new revision and
    // paragraph ids on every save, and writers format their paragraphs and
    // runs another way (a font hint or a language on the mark, none at all):
    // an edit elsewhere still compares. What the separator holds is still
    // seen.
    const SPACING: &str = r#"<w:pPr><w:spacing w:after="0"/></w:pPr>"#;
    let separators = |body: &str, written_again: bool, paragraph: &str, run: &str| {
        let mut doc = doc_with_notes(&[(body, Some("A note."))]);
        with_part_edited(&mut doc, "word/footnotes.xml", |xml| {
            let xml = xml.replacen(
                "<w:footnotes ",
                r#"<w:footnotes xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" "#,
                1,
            );
            ["separator", "continuationSeparator"]
                .into_iter()
                .fold(xml, |xml, kind| {
                    let owner = xml.find(&format!(r#"w:type="{kind}""#)).expect(kind);
                    let paragraph_at = owner + xml[owner..].find("<w:p").unwrap() + "<w:p".len();
                    let identities = if written_again {
                        r#" w14:paraId="4C94623E" w:rsidR="00CC2905""#
                    } else {
                        ""
                    };
                    let (head, tail) = xml[paragraph_at..].split_once('>').unwrap();
                    let tail =
                        tail.replacen(&format!("<w:{kind}/>"), &format!("{run}<w:{kind}/>"), 1);
                    format!(
                        "{}{identities}{head}>{paragraph}{tail}",
                        &xml[..paragraph_at]
                    )
                })
        })
    };
    let original = || separators("Body text.", false, SPACING, "");
    for (case, paragraph, run) in [
        ("identities only", SPACING, ""),
        (
            "font hint on the mark",
            r#"<w:pPr><w:spacing w:after="0"/><w:rPr><w:rFonts w:hint="eastAsia"/></w:rPr></w:pPr>"#,
            "",
        ),
        (
            "language and size on the mark",
            r#"<w:pPr><w:spacing w:after="0"/><w:rPr><w:lang w:val="fr-FR"/><w:sz w:val="40"/></w:rPr></w:pPr>"#,
            "",
        ),
        ("no paragraph properties", "", ""),
        ("empty paragraph properties", "<w:pPr/>", ""),
        (
            "run properties",
            SPACING,
            r#"<w:rPr><w:noProof/><w:rFonts w:hint="eastAsia"/></w:rPr>"#,
        ),
    ] {
        let edited = || separators("Body changed.", true, paragraph, run);
        assert!(
            part_xml(&mut edited(), "footnotes.xml").contains("00CC2905"),
            "the separators are written again"
        );
        resolves_both_ways(original, edited, case);
    }
    // Nothing against a mark that holds only a hint, and the other way.
    const HINT_ONLY: &str = r#"<w:pPr><w:rPr><w:rFonts w:hint="eastAsia"/></w:rPr></w:pPr>"#;
    for (case, from, to) in [
        ("hint-only properties against none", "", HINT_ONLY),
        ("none against hint-only properties", HINT_ONLY, ""),
    ] {
        resolves_both_ways(
            || separators("Body text.", false, from, ""),
            || separators("Body changed.", true, to, ""),
            case,
        );
    }
    // A separator that holds text is not the same separator.
    let text = || separators("Body changed.", true, SPACING, r#"<w:t>Note:</w:t>"#);
    let refused = original().compare(&text(), AUTHOR, DATE).unwrap_err();
    assert!(refused.to_string().contains("shell changed"), "{refused}");
}

#[test]
fn body_content_after_the_section_properties_compares() {
    // A producer may write body content after the body's section
    // properties, which Word reads as body content: an edit before or after
    // them compares, and the redline ends the body with them.
    let version = |before: &str, after: &str| {
        let mut doc = doc_with_body(&format!(
            "{}{}",
            plain(&format!("Alpha {before}")),
            plain("Middle.")
        ));
        let after = after.to_owned();
        with_part(&mut doc, "document.xml", move |xml| {
            let start = xml.find("<w:sectPr").unwrap();
            let end = xml.find("</w:sectPr>").unwrap() + "</w:sectPr>".len();
            let section = &xml[start..end];
            let trailing = if after == "alternate" {
                r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice Requires="w14"><w:p><w:r><w:t>Choice paragraph</w:t></w:r></w:p></mc:Choice><mc:Fallback><w:p><w:r><w:t>Fallback paragraph</w:t></w:r></w:p></mc:Fallback></mc:AlternateContent>"#.to_owned()
            } else {
                plain(&format!("Trailing {after}"))
            };
            format!("{}{section}{trailing}{}", &xml[..start], &xml[end..])
        })
    };
    for (case, edited_before, edited_after, trailing) in [
        ("edit before", "CHANGED", "gamma", "gamma"),
        ("edit after", "beta", "CHANGED", "gamma"),
        (
            "alternate content after",
            "CHANGED",
            "alternate",
            "alternate",
        ),
    ] {
        let original = || version("beta", trailing);
        let edited = || version(edited_before, edited_after);
        resolves_both_ways(original, edited, case);
        let mut doc = original();
        doc.compare(&edited(), AUTHOR, DATE).unwrap();
        assert!(
            main_xml(&mut doc).ends_with("</w:sectPr></w:body></w:document>"),
            "{case}"
        );
    }
}
