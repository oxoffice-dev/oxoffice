//! Bookmarks in replaced, inserted and removed paragraphs.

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
