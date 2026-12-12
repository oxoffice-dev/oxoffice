//! Bookmarks in replaced, inserted and removed paragraphs.

use super::no_change::resolves_both_ways;
use super::*;

/// A heading holding these bookmarks, as (id, name).
fn heading_with(text: &str, marks: &[(u32, &str)]) -> String {
    let starts = marks
        .iter()
        .map(|(id, name)| format!(r#"<w:bookmarkStart w:id="{id}" w:name="{name}"/>"#))
        .collect::<String>();
    let ends = marks
        .iter()
        .map(|(id, _)| format!(r#"<w:bookmarkEnd w:id="{id}"/>"#))
        .collect::<String>();
    format!(
        r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr>{starts}<w:r><w:t>{text}</w:t></w:r>{ends}</w:p>"#
    )
}

// ---- A bookmark both versions hold ----
//
// No tracked change records a bookmark. A paragraph whose bookmarks differ is
// replaced whole, the insertion first, and a bookmark both versions hold is
// written once, outside the revision marks: its start in the insertion, its
// end in the deletion, so that Word's Reject All keeps it. Both resolutions
// keep it over the same text.

fn plain_paragraph(text: &str) -> String {
    format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>")
}

/// Check that a redline's part XML writes the bookmark `name` both versions
/// hold as Word's Reject All keeps it: its start in an inserted paragraph,
/// its end in a deleted one after it, or, for a point, both in the inserted
/// paragraph.
fn assert_shared_bookmark_layout(xml: &str, name: &str, point: bool) {
    let paragraphs = xml.split("</w:p>").collect::<Vec<_>>();
    // The revision marks on a paragraph's mark.
    let marked = |paragraph: &str, kind: &str| {
        paragraph.rfind("<w:pPr").is_some_and(|at| {
            paragraph[at..at + paragraph[at..].find("</w:pPr>").unwrap()]
                .contains(&format!("<w:{kind} "))
        })
    };
    let named = format!(r#"w:name="{name}""#);
    let start = paragraphs
        .iter()
        .position(|paragraph| paragraph.contains(&named))
        .unwrap_or_else(|| panic!("no start of {name}: {xml}"));
    let tag = &paragraphs[start][..paragraphs[start].find(&named).unwrap()];
    let tag = &tag[tag.rfind("<w:bookmarkStart").unwrap()..];
    let id = tag[tag.find(r#"w:id=""#).unwrap() + 6..]
        .split('"')
        .next()
        .unwrap();
    let end = paragraphs
        .iter()
        .position(|paragraph| paragraph.contains(&format!(r#"<w:bookmarkEnd w:id="{id}"/>"#)))
        .unwrap_or_else(|| panic!("no end of {name}: {xml}"));
    assert!(marked(paragraphs[start], "ins"), "{name} starts in: {xml}");
    if point {
        assert_eq!(end, start, "{name} is a point: {xml}");
    } else {
        // A story's last paragraph keeps its mark, unmarked: its deleted
        // content holds the end then.
        let ending = paragraphs[end];
        assert!(end > start, "{name} ends after the insertion: {xml}");
        assert!(
            !marked(ending, "ins") && (marked(ending, "del") || ending.contains("<w:del ")),
            "{name} ends in: {xml}"
        );
    }
}

/// The body index where each bookmark starts, by name.
fn bookmark_starts(doc: &Document) -> Vec<(String, usize)> {
    doc.bookmarks()
        .iter()
        .map(|bookmark| {
            (
                bookmark.name().unwrap_or_default().to_owned(),
                bookmark
                    .range()
                    .expect("a bookmark in the body")
                    .start
                    .body_index,
            )
        })
        .collect()
}

#[test]
fn a_heading_that_keeps_its_bookmark_and_gains_another_is_replaced_whole() {
    let original = || {
        doc_with_body(&format!(
            "{}{}{}",
            plain_paragraph("One"),
            heading_with("Heading", &[(1, "Kept")]),
            plain_paragraph("Two")
        ))
    };
    let edited = doc_with_body(&format!(
        "{}{}{}",
        plain_paragraph("One"),
        heading_with("Heading", &[(2, "Added"), (1, "Kept")]),
        plain_paragraph("Two")
    ));
    let mut doc = redline(original(), &edited);
    assert_eq!(revision_texts(&doc, RevisionKind::Deletion), ["Heading"]);
    assert_eq!(revision_texts(&doc, RevisionKind::Insertion), ["Heading"]);
    let names = |doc: &Document| {
        let mut names = bookmark_names(doc);
        names.sort();
        names
    };
    assert_eq!(
        names(&doc),
        ["Added", "Kept"],
        "each bookmark is written once"
    );
    assert_shared_bookmark_layout(&main_part_xml(&mut doc), "Kept", false);
    let copy = accepted(&mut doc);
    assert_eq!(texts(&copy), texts(&edited));
    assert_eq!(bookmark_starts(&copy), bookmark_starts(&edited));
    // As in Word, the end the deletion held lands just after the inserted
    // paragraph's mark.
    assert!(
        copy.bookmarks()
            .iter()
            .all(|bookmark| bookmark.text().trim_end_matches('\n') == "Heading")
    );
    let copy = rejected(&mut doc);
    assert_eq!(texts(&copy), texts(&original()));
    assert_eq!(bookmark_starts(&copy), [("Kept".to_owned(), 1)]);
}

#[test]
fn a_heading_replaced_whole_after_a_section_deleted_or_inserted_before_it_keeps_its_bookmark() {
    // The heading's bookmark names it on both sides: the deleted heading
    // pairs with the inserted one, not with the section before it, and the
    // bookmark written once across the two covers the heading alone.
    let section = format!(
        "{}{}",
        plain_paragraph("Section text."),
        plain_paragraph("More section text.")
    );
    let version = |section: &str, marks: &[(u32, &str)]| {
        format!(
            "{}{section}{}{}",
            plain_paragraph("One"),
            heading_with("Heading", marks),
            plain_paragraph("Two")
        )
    };
    for (original, edited) in [
        (
            version(&section, &[(1, "Kept")]),
            version("", &[(2, "Added"), (1, "Kept")]),
        ),
        (
            version("", &[(1, "Kept")]),
            version(&section, &[(2, "Added"), (1, "Kept")]),
        ),
    ] {
        let xml = compare_both_ways(&original, &edited);
        assert_shared_bookmark_layout(&xml, "Kept", false);
        let mut doc = doc_with_body(&original);
        doc.compare(&doc_with_body(&edited), AUTHOR, DATE).unwrap();
        let copy = rejected(&mut doc);
        let kept = copy
            .bookmarks()
            .into_iter()
            .find(|bookmark| bookmark.name() == Some("Kept"))
            .expect("the heading keeps its bookmark");
        assert_eq!(kept.text().trim_end_matches('\n'), "Heading");
    }
}

#[test]
fn a_paragraph_inserted_before_a_heading_that_gains_a_bookmark_is_compared() {
    // As a contents rebuilt after the insertion gives the heading a new
    // bookmark beside the one the producer wrote (Google's copy of #448).
    let original = || {
        doc_with_body(&format!(
            "{}{}{}",
            plain_paragraph("One"),
            heading_with("Future work", &[(1, "_hjerlw5ntnls")]),
            plain_paragraph("Two")
        ))
    };
    let edited = doc_with_body(&format!(
        "{}{}{}{}",
        plain_paragraph("One"),
        heading_with("Limitations", &[(2, "_Toc7")]),
        heading_with("Future work", &[(3, "_Toc8"), (1, "_hjerlw5ntnls")]),
        plain_paragraph("Two")
    ));
    let mut doc = redline(original(), &edited);
    let inserted = revision_texts(&doc, RevisionKind::Insertion);
    assert!(
        inserted.iter().any(|text| text == "Limitations"),
        "{inserted:?}"
    );
    let copy = accepted(&mut doc);
    assert_eq!(texts(&copy), texts(&edited));
    assert_eq!(bookmark_starts(&copy), bookmark_starts(&edited));
    let copy = rejected(&mut doc);
    assert_eq!(texts(&copy), texts(&original()));
    assert_eq!(bookmark_starts(&copy), [("_hjerlw5ntnls".to_owned(), 1)]);
}

#[test]
fn a_cell_paragraph_that_keeps_its_bookmark_and_gains_another_is_compared() {
    let table = |marks: &[(u32, &str)]| {
        doc_with_body(&format!(
            r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc>{}{}</w:tc></w:tr></w:tbl>{}"#,
            heading_with("Cell", marks),
            plain_paragraph("Below"),
            plain_paragraph("After")
        ))
    };
    let edited = table(&[(2, "Added"), (1, "Kept")]);
    let mut doc = redline(table(&[(1, "Kept")]), &edited);
    let copy = accepted(&mut doc);
    assert_eq!(texts(&copy), texts(&edited));
    let mut names = bookmark_names(&copy);
    names.sort();
    assert_eq!(names, ["Added", "Kept"]);
    let copy = rejected(&mut doc);
    assert_eq!(texts(&copy), texts(&table(&[(1, "Kept")])));
    assert_eq!(bookmark_names(&copy), ["Kept"]);
}

/// `xml` with these bookmarks, as (id, name), around the run that shows
/// `text`.
fn bookmarked_run(xml: &str, text: &str, marks: &[(u32, &str)]) -> String {
    let at = xml.find(&format!(">{text}</w:t>")).expect("the run's text");
    let start = xml[..at].rfind("<w:r>").expect("the run");
    let end = at + xml[at..].find("</w:r>").expect("the run's end") + "</w:r>".len();
    let starts = marks
        .iter()
        .map(|(id, name)| format!(r#"<w:bookmarkStart w:id="{id}" w:name="{name}"/>"#))
        .collect::<String>();
    let ends = marks
        .iter()
        .map(|(id, _)| format!(r#"<w:bookmarkEnd w:id="{id}"/>"#))
        .collect::<String>();
    format!(
        "{}{starts}{}{ends}{}",
        &xml[..start],
        &xml[start..end],
        &xml[end..]
    )
}

/// `xml` with these bookmarks, as (id, name), around the whole content of
/// the paragraph that shows `text`.
fn bookmarked_paragraph(xml: &str, text: &str, marks: &[(u32, &str)]) -> String {
    let at = xml
        .find(&format!(">{text}</w:t>"))
        .expect("the paragraph's text");
    let paragraph = xml[..at]
        .rfind("<w:p>")
        .into_iter()
        .chain(xml[..at].rfind("<w:p "))
        .max()
        .expect("the paragraph");
    let start = match xml[paragraph..at].find("</w:pPr>") {
        Some(properties) => paragraph + properties + "</w:pPr>".len(),
        None => paragraph + xml[paragraph..].find('>').expect("the paragraph's tag") + 1,
    };
    let end = at + xml[at..].find("</w:p>").expect("the paragraph's end");
    let starts = marks
        .iter()
        .map(|(id, name)| format!(r#"<w:bookmarkStart w:id="{id}" w:name="{name}"/>"#))
        .collect::<String>();
    let ends = marks
        .iter()
        .map(|(id, _)| format!(r#"<w:bookmarkEnd w:id="{id}"/>"#))
        .collect::<String>();
    format!(
        "{}{starts}{}{ends}{}",
        &xml[..start],
        &xml[start..end],
        &xml[end..]
    )
}

/// How many bookmark starts of the part ending with `suffix` take each name.
fn part_bookmark_counts(doc: &mut Document, suffix: &str, names: &[&str]) -> Vec<usize> {
    let xml = part_xml(doc, suffix);
    names
        .iter()
        .map(|name| xml.matches(&format!(r#"w:name="{name}""#)).count())
        .collect()
}

#[test]
fn a_footnote_paragraph_that_keeps_its_bookmark_and_gains_another_is_compared() {
    let document = |marks: &[(u32, &str)]| {
        let mut doc = doc_with_notes(&[("Text", Some("A note.")), ("After", None)]);
        with_part(&mut doc, "footnotes.xml", |xml| {
            bookmarked_paragraph(xml, "A note.", marks)
        })
    };
    let mut edited = document(&[(42, "Added"), (41, "Kept")]);
    let mut doc = redline(document(&[(41, "Kept")]), &edited);
    let names = ["Kept", "Added"];
    assert_eq!(
        part_bookmark_counts(&mut doc, "footnotes.xml", &names),
        [1, 1]
    );
    assert_shared_bookmark_layout(&part_xml(&mut doc, "footnotes.xml"), "Kept", false);
    let mut copy = accepted(&mut doc);
    assert_eq!(story_texts(&copy), story_texts(&edited));
    assert_eq!(
        part_bookmark_counts(&mut copy, "footnotes.xml", &names),
        part_bookmark_counts(&mut edited, "footnotes.xml", &names)
    );
    let mut copy = rejected(&mut doc);
    assert_eq!(story_texts(&copy), story_texts(&document(&[(41, "Kept")])));
    assert_eq!(
        part_bookmark_counts(&mut copy, "footnotes.xml", &names),
        [1, 0]
    );
}

#[test]
fn a_bookmark_held_under_another_id_is_refused_rather_than_written_twice() {
    // A header keeps the ids its producer wrote, which Word renumbers on a
    // save: the bookmark could not be written once.
    let document = |marks: &[(u32, &str)]| {
        let mut doc = doc_with(&["body"]);
        doc.set_header("Running title");
        with_part(&mut doc, "header1.xml", |xml| {
            bookmarked_run(xml, "Running title", marks)
        })
    };
    let mut doc = document(&[(1, "Kept")]);
    let error = doc
        .compare(&document(&[(2, "Added"), (7, "Kept")]), AUTHOR, DATE)
        .unwrap_err();
    assert!(error.to_string().contains("boundary structures"), "{error}");
}

#[test]
fn a_bookmark_inside_a_hyperlink_is_refused_rather_than_written_twice() {
    let document = |added: bool| {
        let (start, end) = if added {
            (
                r#"<w:bookmarkStart w:id="2" w:name="Added"/>"#,
                r#"<w:bookmarkEnd w:id="2"/>"#,
            )
        } else {
            ("", "")
        };
        doc_with_body(&format!(
            r#"{}<w:p>{start}<w:hyperlink w:anchor="Target"><w:bookmarkStart w:id="1" w:name="Kept"/><w:r><w:t>Linked</w:t></w:r><w:bookmarkEnd w:id="1"/></w:hyperlink>{end}</w:p>{}"#,
            plain_paragraph("One"),
            plain_paragraph("Two")
        ))
    };
    let mut doc = document(false);
    let error = doc.compare(&document(true), AUTHOR, DATE).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("boundary structures at body/paragraph[1]"),
        "{error}"
    );
}

#[test]
fn a_bookmark_half_inside_a_hyperlink_is_refused_rather_than_written_twice() {
    let document = |added: bool| {
        let (start, end) = if added {
            (
                r#"<w:bookmarkStart w:id="2" w:name="Added"/>"#,
                r#"<w:bookmarkEnd w:id="2"/>"#,
            )
        } else {
            ("", "")
        };
        doc_with_body(&format!(
            r#"{}<w:p>{start}<w:hyperlink w:anchor="Target"><w:bookmarkStart w:id="1" w:name="Kept"/><w:r><w:t>Linked</w:t></w:r></w:hyperlink><w:bookmarkEnd w:id="1"/>{end}</w:p>{}"#,
            plain_paragraph("One"),
            plain_paragraph("Two")
        ))
    };
    let mut doc = document(false);
    let error = doc.compare(&document(true), AUTHOR, DATE).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("boundary structures at body/paragraph[1]"),
        "{error}"
    );
}

#[test]
fn a_point_bookmark_both_versions_hold_after_text_in_a_replaced_paragraph_is_refused() {
    // Rejecting would leave it at the start of the restored paragraph, and
    // its position is all a point has.
    let paragraph = |added: &str| {
        doc_with_body(&format!(
            r#"{}<w:p>{added}<w:r><w:t xml:space="preserve">Hello </w:t></w:r><w:bookmarkStart w:id="1" w:name="B"/><w:bookmarkEnd w:id="1"/><w:r><w:t>world</w:t></w:r></w:p>{}"#,
            plain_paragraph("One"),
            plain_paragraph("Two")
        ))
    };
    let edited =
        paragraph(r#"<w:bookmarkStart w:id="2" w:name="Added"/><w:bookmarkEnd w:id="2"/>"#);
    let error = paragraph("")
        .compare(&edited, AUTHOR, DATE)
        .expect_err("the point cannot be kept after the text");
    assert!(error.to_string().contains("over the same text"), "{error}");
}

// ---- A bookmark start between body paragraphs ----
//
// Google Docs starts the `_Toc` bookmark of each heading before the heading
// paragraph, as a child of the body, and ends it inside the heading.

/// A heading whose bookmark starts before it, among the body's children.
fn body_marked_heading(text: &str, id: u32) -> String {
    format!(
        r#"<w:bookmarkStart w:id="{id}" w:name="_Toc{id}"/><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>{text}</w:t></w:r><w:bookmarkEnd w:id="{id}"/></w:p>"#
    )
}

/// Two sections whose headings start their bookmark before them, with
/// `section_a` in place of the first one's and `before_b` before the
/// second one's bookmark start.
fn sections(section_a: &str, before_b: &str) -> String {
    format!(
        "{}{section_a}{before_b}{}{}",
        plain_paragraph("First paragraph."),
        body_marked_heading("Section B", 2),
        plain_paragraph("Text of section B.")
    )
}

fn section_a() -> String {
    format!(
        "{}{}",
        body_marked_heading("Section A", 1),
        plain_paragraph("Text of section A.")
    )
}

/// The names of the bookmarks a main story starts, in order.
fn started_bookmarks(doc: &mut Document) -> Vec<String> {
    main_part_xml(doc)
        .split("<w:bookmarkStart ")
        .skip(1)
        .map(|tag| {
            let name = &tag[tag.find(r#"w:name=""#).unwrap() + 8..];
            name[..name.find('"').unwrap()].to_owned()
        })
        .collect()
}

/// Compare the bodies `original` and `edited`, check that accepting the
/// redline gives the edited text and bookmarks back and rejecting it the
/// original's, and return the redline's main story.
fn compare_both_ways(original: &str, edited: &str) -> String {
    let original = || doc_with_body(original);
    let mut edited = doc_with_body(edited);
    let mut doc = original();
    doc.compare(&edited, AUTHOR, DATE)
        .unwrap_or_else(|error| panic!("{error}"));
    let mut copy = accepted(&mut doc);
    assert_eq!(texts(&copy), texts(&edited));
    assert_eq!(started_bookmarks(&mut copy), started_bookmarks(&mut edited));
    let mut copy = rejected(&mut doc);
    assert_eq!(texts(&copy), texts(&original()));
    assert_eq!(
        started_bookmarks(&mut copy),
        started_bookmarks(&mut original())
    );
    main_part_xml(&mut doc)
}

fn plain_paragraphs(prefix: &str, count: usize) -> String {
    (1..=count)
        .map(|n| plain_paragraph(&format!("{prefix} {n}.")))
        .collect()
}

#[test]
fn paragraphs_inserted_or_deleted_before_a_body_level_bookmark_start_are_tracked() {
    // The paragraphs before the start carry their changes as those that end
    // the body do: the paragraph before them marks its mark, and the last
    // one keeps its own.
    for count in 1..=3 {
        let added = plain_paragraphs("Added", count);
        compare_both_ways(&sections(&section_a(), ""), &sections(&section_a(), &added));
        compare_both_ways(&sections(&section_a(), &added), &sections(&section_a(), ""));
    }
    // One paragraph on each side of the start, the second one in the
    // bookmark.
    let split = sections(&section_a(), &plain_paragraph("Added 1.")).replace(
        r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Section B"#,
        &format!(
            r#"{}<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Section B"#,
            plain_paragraph("Added 2.")
        ),
    );
    compare_both_ways(&sections(&section_a(), ""), &split);
}

#[test]
fn a_section_deleted_or_inserted_with_its_body_level_bookmark_start_is_tracked() {
    // The start goes into the heading, in a revision of its own, and goes
    // with it.
    let xml = compare_both_ways(&sections(&section_a(), ""), &sections("", ""));
    let heading = &xml[xml.find(r#"w:name="_Toc1""#).unwrap()..];
    assert!(
        xml[..xml.find(r#"w:name="_Toc1""#).unwrap()]
            .ends_with(r#"w16du:dateUtc="2026-11-21T09:00:00Z"><w:bookmarkStart w:id="1" "#)
            && heading.find("Section A") < heading.find("</w:p>"),
        "{xml}"
    );
    compare_both_ways(&sections("", ""), &sections(&section_a(), ""));
    // A heading alone, which keeps its mark for the paragraph before it.
    let heading = body_marked_heading("Section A", 1);
    compare_both_ways(&sections(&heading, ""), &sections("", ""));
    compare_both_ways(&sections("", ""), &sections(&heading, ""));
    // A bookmark that ends between paragraphs too, after the section text.
    let spanning = section_a()
        .replace(r#"<w:bookmarkEnd w:id="1"/>"#, "")
        .replace(
            "Text of section A.</w:t></w:r></w:p>",
            r#"Text of section A.</w:t></w:r></w:p><w:bookmarkEnd w:id="1"/>"#,
        );
    compare_both_ways(&sections(&spanning, ""), &sections("", ""));
    compare_both_ways(&sections("", ""), &sections(&spanning, ""));
}

#[test]
fn edits_beside_a_bookmark_start_between_paragraphs_of_a_block_control_are_tracked() {
    let control = |inner: &str| {
        format!(
            r#"<w:sdt><w:sdtPr><w:tag w:val="t"/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>{}"#,
            sections(inner, ""),
            plain_paragraph("After.")
        )
    };
    compare_both_ways(&control(&section_a()), &control(""));
    compare_both_ways(&control(""), &control(&section_a()));
    let added = format!("{}{}", section_a(), plain_paragraphs("Added", 2));
    compare_both_ways(&control(&section_a()), &control(&added));
}

#[test]
fn a_body_level_bookmark_start_with_no_paragraph_to_hold_it_is_refused() {
    // Its table goes, and no tracked change records the start itself.
    let table = r#"<w:bookmarkStart w:id="1" w:name="_Toc1"/><w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>Cell</w:t></w:r><w:bookmarkEnd w:id="1"/></w:p></w:tc></w:tr></w:tbl>"#;
    let error = doc_with_body(&sections(table, ""))
        .compare(&doc_with_body(&sections("", "")), AUTHOR, DATE)
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("cannot delete the bookmark start at body/raw[1]"),
        "{error}"
    );
}

#[test]
fn a_toc_bookmark_starting_between_paragraphs_renamed_and_renumbered_is_no_change() {
    // A rebuilt table of contents renames the heading bookmarks, and Word
    // renumbers the ids: the paired headings keep the original's.
    let renamed = |body: String| {
        body.replace(r#"w:id="1""#, r#"w:id="41""#)
            .replace("_Toc1", "_Toc77")
            .replace(r#"w:id="2""#, r#"w:id="42""#)
            .replace("_Toc2", "_Toc78")
    };
    let original = || doc_with_body(&sections(&section_a(), ""));
    for added in ["", &plain_paragraph("Added 1.")] {
        let edited = doc_with_body(&renamed(sections(&section_a(), added)));
        let mut doc = original();
        doc.compare(&edited, AUTHOR, DATE)
            .unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(started_bookmarks(&mut doc), ["_Toc1", "_Toc2"]);
        assert_eq!(kinds(&doc).len(), if added.is_empty() { 0 } else { 2 });
        assert_eq!(texts(&accepted(&mut doc)), texts(&edited));
        assert_eq!(texts(&rejected(&mut doc)), texts(&original()));
    }
}

/// A one-cell table.
fn one_cell_table(text: &str) -> String {
    format!(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#
    )
}

#[test]
fn edits_before_a_body_level_bookmark_start_with_no_paragraph_before_them_are_tracked() {
    // After a table, or at the start of the body, no paragraph before the
    // edit can carry its change: the start goes at the start of the heading
    // after it, which covers the same text.
    let section_b = format!(
        "{}{}",
        body_marked_heading("Section B", 2),
        plain_paragraph("Text of section B.")
    );
    let after_table = |edit: &str| {
        format!(
            "{}{}{edit}{section_b}",
            plain_paragraph("First paragraph."),
            one_cell_table("Cell")
        )
    };
    let at_start = |edit: &str| format!("{edit}{section_b}");
    for body in [&after_table as &dyn Fn(&str) -> String, &at_start] {
        for edit in [
            plain_paragraphs("Added", 1),
            plain_paragraphs("Added", 2),
            section_a(),
        ] {
            compare_both_ways(&body(""), &body(&edit));
            compare_both_ways(&body(&edit), &body(""));
        }
    }
    // Markers that end the body end the run after the table as the end of
    // the body does.
    let point_at_end = |edit: &str| {
        format!(
            r#"{}{}{edit}<w:bookmarkStart w:id="5" w:name="point"/><w:bookmarkEnd w:id="5"/>"#,
            plain_paragraph("First paragraph."),
            one_cell_table("Cell")
        )
    };
    let added = plain_paragraphs("Added", 1);
    compare_both_ways(&point_at_end(""), &point_at_end(&added));
    compare_both_ways(&point_at_end(&added), &point_at_end(""));
    // The same at the start of a block control.
    let control = |edit: &str| {
        format!(
            r#"<w:sdt><w:sdtPr><w:tag w:val="t"/></w:sdtPr><w:sdtContent>{edit}{section_b}</w:sdtContent></w:sdt>{}"#,
            plain_paragraph("After.")
        )
    };
    compare_both_ways(&control(""), &control(&section_a()));
    compare_both_ways(&control(&section_a()), &control(""));
}

#[test]
fn adjacent_sections_deleted_or_inserted_with_their_body_level_bookmark_starts_are_tracked() {
    let section = |name: &str, id: u32| {
        format!(
            "{}{}",
            body_marked_heading(&format!("Section {name}"), id),
            plain_paragraph(&format!("Text of section {name}."))
        )
    };
    let body = |middle: &str| {
        format!(
            "{}{middle}{}",
            plain_paragraph("First paragraph."),
            section("C", 3)
        )
    };
    let both = format!("{}{}", section("A", 1), section("B", 2));
    compare_both_ways(&body(&both), &body(""));
    compare_both_ways(&body(""), &body(&both));
}

#[test]
fn edits_beside_a_body_level_bookmark_marker_that_nothing_can_hold_are_refused() {
    // A section moved with its own (not generated) bookmark start: the moved
    // heading cannot hold the start.
    let named = |name: &str, text: &str| {
        format!(
            r#"<w:bookmarkStart w:id="9" w:name="{name}"/><w:p><w:r><w:t>{text}</w:t></w:r><w:bookmarkEnd w:id="9"/></w:p>{}"#,
            plain_paragraph("A long enough moved paragraph of text.")
        )
    };
    let moved = named("intro", "Moved heading");
    let rest = plain_paragraphs("Kept", 4);
    let original = format!("{moved}{rest}");
    let edited = format!("{rest}{moved}");
    let error = doc_with_body(&original)
        .compare(&doc_with_body(&edited), AUTHOR, DATE)
        .unwrap_err();
    assert!(
        error.to_string().contains("other than a moved one"),
        "{error}"
    );
    // Paragraphs inserted after a table and before a start both versions
    // hold, with no paragraph after the start.
    let body = |edit: &str| {
        format!(
            r#"{}{}{edit}<w:bookmarkStart w:id="2" w:name="_Toc2"/>{}{}"#,
            plain_paragraph("First paragraph."),
            one_cell_table("Cell"),
            one_cell_table("Second"),
            plain_paragraph("Last.")
        )
        .replacen(
            "<w:t>Second</w:t>",
            r#"<w:t>Second</w:t></w:r><w:bookmarkEnd w:id="2"/><w:r>"#,
            1,
        )
    };
    let error = doc_with_body(&body(""))
        .compare(
            &doc_with_body(&body(&plain_paragraphs("Added", 2))),
            AUTHOR,
            DATE,
        )
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("cannot insert the paragraphs before the bookmark marker at body/raw[2]"),
        "{error}"
    );
}

#[test]
fn a_bookmark_starting_between_paragraphs_in_one_version_and_inside_the_heading_in_the_other_is_refused()
 {
    let inside = sections(&section_a(), "").replace(
        r#"<w:bookmarkStart w:id="1" w:name="_Toc1"/><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr>"#,
        r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:bookmarkStart w:id="1" w:name="_Toc1"/>"#,
    );
    let error = doc_with_body(&sections(&section_a(), ""))
        .compare(&doc_with_body(&inside), AUTHOR, DATE)
        .unwrap_err();
    assert!(
        error.to_string().contains(
            "cannot compare the bookmark start at body/raw[1]: the other version holds the same bookmark inside a paragraph"
        ),
        "{error}"
    );
}

#[test]
fn a_bookmark_start_between_paragraphs_replaced_by_another_is_refused() {
    // A heading replaced with its own bookmark start, under another name:
    // the two starts pair, and nothing tracks a bookmark.
    let named = |name: &str, text: &str| {
        sections(
            &format!(
                r#"<w:bookmarkStart w:id="1" w:name="{name}"/><w:p><w:r><w:t>{text}</w:t></w:r><w:bookmarkEnd w:id="1"/></w:p>"#
            ),
            "",
        )
    };
    let error = doc_with_body(&named("a", "Old heading"))
        .compare(&doc_with_body(&named("x", "New heading")), AUTHOR, DATE)
        .unwrap_err();
    assert!(
        error.to_string().contains(
            "cannot replace the bookmark marker between paragraphs at body/raw[1] with another one"
        ),
        "{error}"
    );
}

#[test]
fn a_bookmark_end_between_paragraphs_written_another_way_is_the_same_marker() {
    // One producer closes a tag with ` />`, another with `/>`: the marker
    // is the same, and the text beside it is compared.
    let spanning = section_a()
        .replace(r#"<w:bookmarkEnd w:id="1"/>"#, "")
        .replace(
            "Text of section A.</w:t></w:r></w:p>",
            r#"Text of section A.</w:t></w:r></w:p><w:bookmarkEnd w:id="1"/>"#,
        );
    let spaced = spanning
        .replace(
            r#"<w:bookmarkEnd w:id="1"/>"#,
            r#"<w:bookmarkEnd w:id="1" />"#,
        )
        .replace("Text of section A.", "Text of the section A.");
    compare_both_ways(&sections(&spanning, ""), &sections(&spaced, ""));
}

#[test]
fn bookmark_markers_between_paragraphs_that_differ_in_an_attribute_are_not_the_same_marker() {
    let body = |last: &str| {
        format!(
            r#"<w:p><w:r><w:t>First paragraph.</w:t></w:r></w:p><w:bookmarkStart w:id="1" w:name="b" w:colFirst="0" w:colLast="{last}"/><w:bookmarkEnd w:id="1"/><w:p><w:r><w:t>Second paragraph.</w:t></w:r></w:p>"#
        )
    };
    let mut original = doc_with_body(&body("0"));
    let edited = doc_with_body(&body("1"));
    let error = original.compare(&edited, AUTHOR, DATE).unwrap_err();
    assert!(error.to_string().contains("bookmark marker"), "{error}");
}

#[test]
fn a_reference_field_follows_the_bookmark_it_names_when_that_is_renamed() {
    // A producer renames a bookmark and the fields that name it together.
    let version = |name: &str, tail: &str| {
        doc_with_body(&format!(
            r#"<w:p><w:bookmarkStart w:id="3" w:name="{name}"/><w:r><w:t>Target text.</w:t></w:r><w:bookmarkEnd w:id="3"/></w:p><w:p><w:r><w:t xml:space="preserve">See </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> REF {name} \h </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>Target text.</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p><w:p><w:r><w:t>{tail}</w:t></w:r></w:p>"#
        ))
    };
    for (from, to, case) in [("Alpha", "Beta", "renamed"), ("Alpha", "Alpha", "kept")] {
        resolves_both_ways(
            || version(from, "After."),
            || version(to, "After changed."),
            case,
        );
    }
}

#[test]
fn bookmarks_exchanging_their_names_with_the_fields_naming_them_are_refused_plainly() {
    // No tracked change records a bookmark, and no producer exchanges the
    // names of two: the comparison names the bookmark and writes nothing.
    let version = |first: &str, second: &str, tail: &str| {
        let target = |id: i32, name: &str, text: &str| {
            format!(
                r#"<w:p><w:bookmarkStart w:id="{id}" w:name="{name}"/><w:r><w:t>{text}</w:t></w:r><w:bookmarkEnd w:id="{id}"/></w:p>"#
            )
        };
        let reference = |name: &str, text: &str| {
            format!(
                r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> REF {name} \h </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>{text}</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#
            )
        };
        doc_with_body(&format!(
            "{}{}{}{}<w:p><w:r><w:t>{tail}</w:t></w:r></w:p>",
            target(1, first, "One."),
            target(2, second, "Two."),
            reference("Alpha", "One."),
            reference("Beta", "Two.")
        ))
    };
    let refused = version("Alpha", "Beta", "After.")
        .compare(&version("Beta", "Alpha", "After changed."), AUTHOR, DATE)
        .unwrap_err();
    assert!(refused.to_string().contains("bookmark"), "{refused}");
}
