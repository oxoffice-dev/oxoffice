//! Footnotes and endnotes: added, moved, removed and resolved with their reference.

use super::*;

/// Each body paragraph's text with its footnote references shown as
/// `[note text]`, whatever their ids.
fn noted_texts(doc: &Document) -> Vec<String> {
    let notes = doc.footnotes().into_iter().collect::<HashMap<_, _>>();
    doc.paragraphs()
        .iter()
        .map(|paragraph| {
            let mut text = String::new();
            for run in paragraph.runs() {
                for item in run.items() {
                    match item {
                        RunItemRef::Text(part) => text.push_str(part),
                        RunItemRef::FootnoteReference(id) => {
                            let note = notes.get(&id).map_or("?", |note| note.trim());
                            text.push_str(&format!("[{note}]"));
                        }
                        _ => {}
                    }
                }
            }
            text
        })
        .collect()
}

/// A new document holding these paragraphs, each with its footnote if any,
/// the notes created in paragraph order as Word numbers them when it saves.
fn doc_with_notes_in_order(paragraphs: &[(&str, Option<&str>)]) -> Document {
    let mut doc = Document::new();
    let ids = paragraphs
        .iter()
        .map(|(_, note)| note.map(|note| doc.add_footnote(note)))
        .collect::<Vec<_>>();
    for ((text, _), id) in paragraphs.iter().zip(ids) {
        let mut paragraph = doc.add_paragraph(text);
        if let Some(id) = id {
            paragraph.add_footnote_ref(id);
        }
    }
    doc
}

#[test]
fn a_note_added_before_others_is_the_only_note_change() {
    // Word numbers notes by position: the new first note takes the id of
    // the old first one, and every later note moves up one.
    let sections = [
        ("One.", Some("A")),
        ("Two.", Some("B")),
        ("Three.", Some("C")),
    ];
    let edited = doc_with_notes_in_order(&[
        ("Zero.", Some("N")),
        ("One.", Some("A")),
        ("Two.", Some("B")),
        ("Three.", Some("C")),
    ]);
    let mut doc = redline(doc_with_notes_in_order(&sections), &edited);
    assert_eq!(
        revision_texts(&doc, RevisionKind::Deletion),
        Vec::<String>::new()
    );
    let inserted = revision_texts(&doc, RevisionKind::Insertion);
    assert!(
        !inserted
            .iter()
            .any(|text| ["A", "B", "C"].contains(&text.as_str())),
        "an unchanged note is not revised: {inserted:?}"
    );
    assert_eq!(
        noted_texts(&accepted(&mut doc)),
        ["Zero.[N]", "One.[A]", "Two.[B]", "Three.[C]"]
    );
    assert_eq!(
        noted_texts(&rejected(&mut doc)),
        ["One.[A]", "Two.[B]", "Three.[C]"]
    );
}

/// Two body paragraphs, an endnote at the end of each listed one.
fn doc_with_endnotes(at: &[usize]) -> Document {
    let mut doc = Document::new();
    doc.add_paragraph("Claim one.");
    doc.add_paragraph("Claim two.");
    for &index in at {
        let location = doc
            .paragraph_story_location(index)
            .expect("paragraph location resolves")
            .expect("paragraph exists");
        doc.create_endnote(&location, "Source")
            .expect("endnote is created");
    }
    doc
}

/// Each endnote reference of the body: its paragraph and the endnote id.
fn endnote_references(doc: &Document) -> Vec<(usize, i32)> {
    let mut references = Vec::new();
    for (index, paragraph) in doc.paragraphs().iter().enumerate() {
        for run in paragraph.runs() {
            for item in run.items() {
                if let RunItemRef::EndnoteReference(id) = item {
                    references.push((index, id));
                }
            }
        }
    }
    references
}

#[test]
fn a_moved_footnote_reference_with_footnotes_ignored_is_refused() {
    // Ignored notes keep the original's, so the moved reference cannot get
    // its own note: the redline would name one note from both places.
    let mut doc = doc_with_notes(&[("Claim one.", Some("Source")), ("Claim two.", None)]);
    let edited = doc_with_notes(&[("Claim one.", None), ("Claim two.", Some("Source"))]);
    let options = ComparisonOptions {
        ignored_stories: vec![ComparisonStoryKind::Footnote],
        ..Default::default()
    };
    let error = doc
        .compare_with_options(&edited, AUTHOR, DATE, &options)
        .unwrap_err();
    assert!(
        error.to_string().contains("footnote") && error.to_string().contains("moved"),
        "{error}"
    );
    assert!(doc.revisions().is_empty());
}

/// A new document holding these paragraphs, each with a footnote when the
/// first note is given and an endnote when the second is. The notes of each
/// kind are created in paragraph order, as Word numbers them when it saves.
fn doc_with_both_notes(paragraphs: &[(&str, Option<&str>, Option<&str>)]) -> Document {
    let mut doc = Document::new();
    for (text, footnote, _) in paragraphs {
        let id = footnote.map(|note| doc.add_footnote(note));
        let mut paragraph = doc.add_paragraph(text);
        if let Some(id) = id {
            paragraph.add_footnote_ref(id);
        }
    }
    for (index, (_, _, endnote)) in paragraphs.iter().enumerate() {
        if let Some(note) = endnote {
            let location = doc
                .paragraph_story_location(index)
                .expect("paragraph location resolves")
                .expect("paragraph exists");
            doc.create_endnote(&location, note)
                .expect("endnote is created");
        }
    }
    doc
}

/// A new document holding these paragraphs, each with its endnote if any,
/// created in paragraph order.
pub(super) fn doc_with_endnote_texts(paragraphs: &[(&str, Option<&str>)]) -> Document {
    doc_with_both_notes(
        &paragraphs
            .iter()
            .map(|&(text, note)| (text, None, note))
            .collect::<Vec<_>>(),
    )
}

/// The text of endnote `id`, or `?` when the document has none.
fn endnote_text(doc: &Document, id: i32) -> String {
    let Some(story) = doc.endnote_story(id).expect("endnote lookup succeeds") else {
        return "?".to_owned();
    };
    doc.story_items(&story)
        .expect("endnote story reads")
        .iter()
        .map(|item| item.text().expect("endnote item reads").unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

/// Each body paragraph's text with its note references shown where they sit,
/// whatever their ids: a footnote as `[text]`, an endnote as `{text}`.
fn note_marked_texts(doc: &Document) -> Vec<String> {
    let footnotes = doc.footnotes().into_iter().collect::<HashMap<_, _>>();
    doc.paragraphs()
        .iter()
        .map(|paragraph| {
            let mut text = String::new();
            for run in paragraph.runs() {
                for item in run.items() {
                    match item {
                        RunItemRef::Text(part) => text.push_str(part),
                        RunItemRef::FootnoteReference(id) => {
                            let note = footnotes.get(&id).map_or("?", |note| note.trim());
                            text.push_str(&format!("[{note}]"));
                        }
                        RunItemRef::EndnoteReference(id) => {
                            text.push_str(&format!("{{{}}}", endnote_text(doc, id)));
                        }
                        _ => {}
                    }
                }
            }
            text
        })
        .collect()
}

/// The texts of every normal footnote and endnote the document holds, in
/// file order, so that a note left behind without its reference shows.
fn held_note_texts(doc: &Document) -> (Vec<String>, Vec<String>) {
    let footnotes = doc
        .footnotes()
        .into_iter()
        .map(|(_, text)| text.trim().to_owned())
        .collect();
    let endnotes = doc
        .stories()
        .expect("stories are listed")
        .into_iter()
        .filter(|story| story.kind() == StoryKind::Endnote)
        .map(|story| {
            doc.story_items(&story)
                .expect("endnote story reads")
                .iter()
                .map(|item| item.text().expect("endnote item reads").unwrap_or_default())
                .collect::<Vec<_>>()
                .join("\n")
                .trim()
                .to_owned()
        })
        .collect();
    (footnotes, endnotes)
}

/// The redline of `original` into `edited`, checked: accepting it gives the
/// edited version and rejecting it the original, each body paragraph with
/// its notes, and the notes each version holds.
fn checked_note_redline(original: Document, edited: &Document) -> Document {
    let wanted = |doc: &Document| (note_marked_texts(doc), held_note_texts(doc));
    let (before, after) = (wanted(&original), wanted(edited));
    let mut doc = redline(original, edited);
    assert_eq!(wanted(&accepted(&mut doc)), after, "accepting the redline");
    assert_eq!(wanted(&rejected(&mut doc)), before, "rejecting the redline");
    doc
}

#[test]
fn the_first_endnote_of_a_document_creates_its_endnotes_part() {
    // The original has no endnotes part: accepting creates it, rejecting
    // leaves none.
    let original = doc_with_endnote_texts(&[("Claim one.", None), ("Claim two.", None)]);
    let edited = doc_with_endnote_texts(&[("Claim one.", None), ("Claim two.", Some("A"))]);
    let mut doc = checked_note_redline(original, &edited);
    assert_eq!(
        endnote_parts(&mut accepted(&mut doc)),
        ["word/endnotes.xml"]
    );
    assert!(endnote_parts(&mut rejected(&mut doc)).is_empty());
}

/// The names of the endnotes parts of the saved package.
fn endnote_parts(doc: &mut Document) -> Vec<String> {
    crate::support::package_parts(&doc.to_bytes().expect("document saves"))
        .into_keys()
        .filter(|name| name.contains("endnotes"))
        .collect()
}

#[test]
fn a_paragraph_moved_with_its_endnote_is_compared() {
    let document = |swapped: bool| {
        let paragraphs = [("Claim.", Some("Source")), ("Other.", None)];
        let mut ordered = paragraphs.to_vec();
        if swapped {
            ordered.reverse();
        }
        doc_with_endnote_texts(&ordered)
    };
    checked_note_redline(document(false), &document(true));
}

#[test]
fn a_table_replaced_whole_with_the_endnote_it_holds_is_compared() {
    // A column added replaces the table whole: its endnote reference is
    // deleted with the old table and inserted with the new one.
    let document = |columns: usize| {
        let mut doc = doc_with_endnote_texts(&[("Cell.", Some("Source")), ("After.", None)]);
        with_part(&mut doc, "document.xml", |xml| {
            // The paragraph holding the endnote reference.
            let at = xml.find("<w:endnoteReference").expect("endnote reference");
            let start = xml[..at]
                .rfind("<w:p>")
                .max(xml[..at].rfind("<w:p "))
                .expect("its paragraph");
            let end = start + xml[start..].find("</w:p>").expect("its end") + "</w:p>".len();
            let grid = "<w:gridCol w:w=\"2000\"/>".repeat(columns);
            let extra = "<w:tc><w:p><w:r><w:t>More.</w:t></w:r></w:p></w:tc>".repeat(columns - 1);
            format!(
                "{}<w:tbl><w:tblPr/><w:tblGrid>{grid}</w:tblGrid><w:tr><w:tc>{}</w:tc>{extra}</w:tr></w:tbl>{}",
                &xml[..start],
                &xml[start..end],
                &xml[end..]
            )
        })
    };
    // The cells, the endnote references and the notes held.
    let shape = |doc: &mut Document| {
        let xml = main_part_xml(doc);
        (
            xml.matches("<w:tc>").count() + xml.matches("<w:tc ").count(),
            xml.matches("<w:endnoteReference ").count(),
            held_note_texts(doc),
        )
    };
    let (mut original, mut edited) = (document(1), document(2));
    let (before, after) = (shape(&mut original), shape(&mut edited));
    assert_eq!(before, (1, 1, (Vec::new(), vec!["Source".to_owned()])));
    let mut doc = redline(original, &edited);
    // Both tables are in the redline, each with its own reference.
    assert_eq!(shape(&mut doc).1, 2);
    assert_eq!(shape(&mut accepted(&mut doc)), after);
    assert_eq!(shape(&mut rejected(&mut doc)), before);
}

#[test]
fn endnotes_ignored_keep_the_original_endnotes() {
    // The edited version rewrites the endnote and the body: ignoring
    // endnotes compares the body and keeps the original's endnote whole.
    let mut doc = doc_with_endnote_texts(&[("Claim one.", Some("Source")), ("Claim two.", None)]);
    let edited =
        doc_with_endnote_texts(&[("Claim one.", Some("Other")), ("Claim two, edited.", None)]);
    let options = ComparisonOptions {
        ignored_stories: vec![ComparisonStoryKind::Endnote],
        ..Default::default()
    };
    let diagnostics = doc
        .compare_with_options(&edited, AUTHOR, DATE, &options)
        .expect("comparison");
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let mut doc = reopen(&mut doc);
    assert_eq!(
        note_marked_texts(&accepted(&mut doc)),
        ["Claim one.{Source}", "Claim two, edited."]
    );
    assert_eq!(
        note_marked_texts(&rejected(&mut doc)),
        ["Claim one.{Source}", "Claim two."]
    );
}

#[test]
fn an_endnote_the_original_lacks_is_refused_while_endnotes_are_ignored() {
    // The original holds endnotes, but not the one the edited version adds.
    let mut doc = doc_with_endnotes(&[0]);
    let options = ComparisonOptions {
        ignored_stories: vec![ComparisonStoryKind::Endnote],
        ..Default::default()
    };
    let edited = doc_with_endnotes(&[0, 1]);
    let (_, added) = endnote_references(&edited)[1];
    let error = doc
        .compare_with_options(&edited, AUTHOR, DATE, &options)
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        format!("ignored endnotes cannot supply reference {added}")
    );
    assert!(doc.revisions().is_empty());
}

#[test]
fn a_moved_endnote_reference_with_endnotes_ignored_is_refused() {
    // Ignored endnotes keep the original's, so the moved reference cannot
    // get its own endnote: the redline would name one endnote from both
    // places.
    let mut doc = doc_with_endnote_texts(&[("Claim one.", Some("Source")), ("Claim two.", None)]);
    let edited = doc_with_endnote_texts(&[("Claim one.", None), ("Claim two.", Some("Source"))]);
    let options = ComparisonOptions {
        ignored_stories: vec![ComparisonStoryKind::Endnote],
        ..Default::default()
    };
    let error = doc
        .compare_with_options(&edited, AUTHOR, DATE, &options)
        .unwrap_err();
    assert!(
        error.to_string().contains("endnote") && error.to_string().contains("moved"),
        "{error}"
    );
    assert!(doc.revisions().is_empty());
}

/// `doc` saved with `edit` applied to the XML of `part`, a package path
/// such as `word/endnotes.xml`, then reopened: markup Word writes that the
/// facade would not.
pub(super) fn with_part_edited(
    doc: &mut Document,
    part: &str,
    edit: impl FnOnce(&str) -> String,
) -> Document {
    let bytes = doc.to_bytes().expect("document saves");
    let mut package =
        oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(bytes)).expect("package opens");
    let name = format!("/{part}");
    let xml = std::str::from_utf8(package.get_part(&name).expect("part exists"))
        .expect("part is UTF-8")
        .to_owned();
    package.set_part(&name, edit(&xml).into_bytes());
    let mut out = std::io::Cursor::new(Vec::new());
    package.write_to(&mut out).expect("package writes");
    Document::from_bytes(&out.into_inner()).expect("edited document opens")
}

/// `xml` with `edit` applied to the content of its note `<w:{owner} w:id="{id}">`.
pub(super) fn with_note_edited(
    xml: &str,
    owner: &str,
    id: i32,
    edit: impl FnOnce(&str) -> String,
) -> String {
    let start = xml
        .find(&format!(r#"<w:{owner} w:id="{id}""#))
        .expect("note owner");
    let open = start + xml[start..].find('>').expect("owner start tag") + 1;
    let close = open
        + xml[open..]
            .find(&format!("</w:{owner}>"))
            .expect("owner end tag");
    format!(
        "{}{}{}",
        &xml[..open],
        edit(&xml[open..close]),
        &xml[close..]
    )
}

/// `xml` with every run wrapped in its own tracked insertion, ids from `id`.
fn runs_inserted(xml: &str, id: &mut i32) -> String {
    let mut out = String::new();
    let mut rest = xml;
    while let Some(start) = ["<w:r>", "<w:r "]
        .iter()
        .filter_map(|tag| rest.find(tag))
        .min()
    {
        let end = start + rest[start..].find("</w:r>").expect("run end") + "</w:r>".len();
        out.push_str(&rest[..start]);
        out.push_str(&format!(
            r#"<w:ins w:id="{id}" w:author="{AUTHOR}" w:date="{DATE}">{}</w:ins>"#,
            &rest[start..end]
        ));
        *id += 1;
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// `doc` with note `id` of this kind (`footnote` or `endnote`) inserted as
/// Word tracks a note typed with track changes on: its reference run and
/// every run of the note in a tracked insertion, the note's paragraph mark
/// inserted.
fn with_tracked_note_insertion(doc: &mut Document, owner: &str, id: i32) -> Document {
    let mut revision = 900;
    let reference = format!(r#"<w:{owner}Reference w:id="{id}"/></w:r>"#);
    let mut doc = with_part_edited(doc, "word/document.xml", |xml| {
        let end = xml.find(&reference).expect("note reference") + reference.len();
        let start = xml[..end].rfind("<w:r>").expect("reference run");
        format!(
            "{}{}{}",
            &xml[..start],
            runs_inserted(&xml[start..end], &mut revision),
            &xml[end..]
        )
    });
    with_part_edited(&mut doc, &format!("word/{owner}s.xml"), |xml| {
        with_note_edited(xml, owner, id, |content| {
            let content = runs_inserted(content, &mut revision);
            content.replacen(
                "<w:p>",
                &format!(
                    r#"<w:p><w:pPr><w:rPr><w:ins w:id="{revision}" w:author="{AUTHOR}" w:date="{DATE}"/></w:rPr></w:pPr>"#
                ),
                1,
            )
        })
    })
}

#[test]
fn rejecting_a_tracked_footnote_insertion_removes_the_footnote_whole() {
    // The footnote twin of the endnote case above.
    let mut doc = doc_with_notes_in_order(&[("Claim one.", Some("A")), ("Claim two.", Some("B"))]);
    let id = doc.footnotes().last().expect("second footnote").0;
    let mut doc = with_tracked_note_insertion(&mut doc, "footnote", id);
    let wanted = |doc: &Document| (note_marked_texts(doc), held_note_texts(doc));
    assert_eq!(
        wanted(&accepted(&mut doc)),
        (
            vec!["Claim one.[A]".to_owned(), "Claim two.[B]".to_owned()],
            (vec!["A".to_owned(), "B".to_owned()], vec![])
        )
    );
    assert_eq!(
        wanted(&rejected(&mut doc)),
        (
            vec!["Claim one.[A]".to_owned(), "Claim two.".to_owned()],
            (vec!["A".to_owned()], vec![])
        )
    );
}

#[test]
fn a_tracked_change_in_a_text_box_of_an_added_note_resolves_with_the_note() {
    // The added note holds a text box, and the text box a tracked insertion
    // of its own, in both the DrawingML and the VML copy. Accepting keeps
    // the note, rejecting removes it whole, and one revision alone is a
    // partial selection of the note, for either kind.
    for owner in ["footnote", "endnote"] {
        let (original, mut edited) = if owner == "footnote" {
            (
                doc_with_notes_in_order(&[("Claim one.", Some("A")), ("Claim two.", None)]),
                doc_with_notes_in_order(&[("Claim one.", Some("A")), ("Claim two.", Some("B"))]),
            )
        } else {
            (
                doc_with_endnote_texts(&[("Claim one.", Some("A")), ("Claim two.", None)]),
                doc_with_endnote_texts(&[("Claim one.", Some("A")), ("Claim two.", Some("B"))]),
            )
        };
        let part = format!("word/{owner}s.xml");
        let inside = "<w:r><w:t>Inside</w:t></w:r>";
        let edited = with_part_edited(&mut edited, &part, |xml| {
            with_note_edited(xml, owner, 3, |content| {
                let text_box = crate::support::text_box_run(7, &format!("<w:p>{inside}</w:p>"));
                content.replacen("</w:p>", &format!("{text_box}</w:p>"), 1)
            })
        });
        let mut doc = redline(original, &edited);
        let mut doc = with_part_edited(&mut doc, &part, |xml| {
            xml.replace(
                inside,
                &format!(
                    r#"<w:ins w:id="901" w:author="{AUTHOR}" w:date="{DATE}">{inside}</w:ins>"#
                ),
            )
        });
        let mark = |text: &str| {
            if owner == "footnote" {
                format!("[{text}]")
            } else {
                format!("{{{text}}}")
            }
        };
        let notes = |texts: &[&str]| {
            let texts = texts.iter().map(|text| (*text).to_owned()).collect();
            if owner == "footnote" {
                (texts, vec![])
            } else {
                (vec![], texts)
            }
        };
        let wanted = |doc: &Document| (note_marked_texts(doc), held_note_texts(doc));
        let note_part = |doc: &Document| doc.part_xml(&part).expect("note part reads");
        let copy = accepted(&mut doc);
        assert_eq!(
            wanted(&copy),
            (
                vec![
                    format!("Claim one.{}", mark("A")),
                    format!("Claim two.{}", mark("B"))
                ],
                notes(&["A", "B"])
            ),
            "{owner}"
        );
        assert!(
            copy.story_revisions().expect("revisions").is_empty(),
            "{owner}"
        );
        let xml = note_part(&copy);
        assert_eq!(xml.matches(">Inside<").count(), 2, "{owner}: {xml}");
        // Footnotes leave the VML copy's insertion in the part, outside
        // the revisions they list; endnotes resolve every copy, as the body.
        if owner == "endnote" {
            assert!(!xml.contains("<w:ins "), "{xml}");
        }
        let copy = rejected(&mut doc);
        assert_eq!(
            wanted(&copy),
            (
                vec![format!("Claim one.{}", mark("A")), "Claim two.".to_owned()],
                notes(&["A"])
            ),
            "{owner}"
        );
        assert!(!note_part(&copy).contains("Inside"), "{owner}");
        let ids = doc
            .story_revisions()
            .expect("revisions")
            .iter()
            .map(|revision| revision.id())
            .collect::<std::collections::BTreeSet<_>>();
        assert!(ids.contains(&901), "{owner}: {ids:?}");
        for id in ids {
            for accept in [true, false] {
                let mut copy = reopen(&mut doc);
                let error = if accept {
                    copy.accept_revision_id(id)
                } else {
                    copy.reject_revision_id(id)
                }
                .unwrap_err();
                assert!(
                    error
                        .to_string()
                        .contains(&format!("partial {owner} custody selection")),
                    "{owner} {id}: {error}"
                );
            }
        }
    }
}

/// Each body paragraph's text with its references to notes of this kind
/// (`footnote` or `endnote`), `[+]` to one holding a paragraph and `[-]`
/// to one holding none; how many normal notes of that kind the part holds;
/// and every story's paragraph texts. Read from the saved XML: the note
/// readers skip a note written self-closing.
fn referenced_notes(
    doc: &mut Document,
    owner: &str,
) -> (Vec<String>, usize, Vec<(StoryKind, String)>) {
    let package = crate::support::package_parts(&doc.to_bytes().unwrap());
    let xml = String::from_utf8_lossy(&package[&format!("word/{owner}s.xml")]).into_owned();
    let notes = xml
        .split(&format!("<w:{owner} "))
        .skip(1)
        .filter(|note| !note[..note.find('>').unwrap()].contains("w:type="))
        .map(|note| {
            let id = note.split(r#"w:id=""#).nth(1).unwrap();
            let id = id[..id.find('"').unwrap()].parse::<i32>().unwrap();
            (id, note.contains("<w:p"))
        })
        .collect::<HashMap<_, _>>();
    let mut texts = Vec::new();
    for paragraph in doc.paragraphs() {
        let mut text = String::new();
        for run in paragraph.runs() {
            for item in run.items() {
                match item {
                    RunItemRef::Text(part) => text.push_str(part),
                    RunItemRef::FootnoteReference(id) | RunItemRef::EndnoteReference(id) => {
                        text.push_str(if notes[&id] { "[+]" } else { "[-]" });
                    }
                    _ => {}
                }
            }
        }
        texts.push(text);
    }
    (texts, notes.len(), story_texts(doc))
}

#[test]
fn a_note_with_no_paragraph_in_one_version_is_compared_whole() {
    // A note written with nothing inside, self-closing or open and empty,
    // added or removed with its reference, or both versions' note empty in
    // one and holding a paragraph in the other: the note goes whole, its
    // custody pair at block level when it has no paragraph to hold it.
    for owner in ["footnote", "endnote"] {
        for written in [String::from("/>"), format!(">\n  </w:{owner}>")] {
            let version = |second: Option<&str>| {
                let paragraphs = [("Claim.", Some("Source.")), ("Two.", second)];
                let mut doc = if owner == "footnote" {
                    doc_with_notes(&paragraphs)
                } else {
                    doc_with_endnote_texts(&paragraphs)
                };
                if second != Some("") {
                    return doc;
                }
                with_part(&mut doc, &format!("{owner}s.xml"), |xml| {
                    let start = xml.rfind(&format!("<w:{owner} ")).unwrap();
                    let open = start + xml[start..].find('>').unwrap();
                    let end = xml.rfind(&format!("</w:{owner}>")).unwrap() + owner.len() + 5;
                    format!("{}{written}{}", &xml[..open], &xml[end..])
                })
            };
            for (case, from, to) in [
                ("added", None, Some("")),
                ("removed", Some(""), None),
                ("emptied", Some("Text."), Some("")),
                ("filled", Some(""), Some("Text.")),
            ] {
                let (mut original, mut edited) = (version(from), version(to));
                let case = format!("{owner} {written:?} {case}");
                let mut doc = redline(reopen(&mut original), &edited);
                let report = doc.validate().unwrap();
                assert!(report.is_valid(), "{case}: {:?}", report.findings);
                for (outcome, mut resolved, wanted) in [
                    ("accepted", accepted(&mut doc), &mut edited),
                    ("rejected", rejected(&mut doc), &mut original),
                ] {
                    assert_eq!(
                        referenced_notes(&mut resolved, owner),
                        referenced_notes(wanted, owner),
                        "{case} {outcome}"
                    );
                }
            }
        }
    }
}
