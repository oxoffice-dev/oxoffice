//! Resolving changes by id, author and date, and what a resolution leaves in the XML.

use super::*;

/// One paragraph with a kept run, an insertion and a deletion, then a run
/// made bold, a paragraph centred, and a paragraph moved after `middle`.
/// The move leaves its paragraph marks in place.
const EVERY_KIND: &str = concat!(
    r#"<w:p><w:r><w:t xml:space="preserve">kept </w:t></w:r>"#,
    r#"<w:ins w:id="1" w:author="Ada" w:date="2026-01-01T00:00:00Z"><w:r><w:t>added</w:t></w:r></w:ins>"#,
    r#"<w:del w:id="2" w:author="Ben" w:date="2026-01-02T00:00:00Z"><w:r><w:delText>removed</w:delText></w:r></w:del></w:p>"#,
    r#"<w:p><w:r><w:rPr><w:b/><w:rPrChange w:id="3" w:author="Cy" w:date="2026-01-03T00:00:00Z"><w:rPr/></w:rPrChange></w:rPr><w:t>bolded</w:t></w:r></w:p>"#,
    r#"<w:p><w:pPr><w:jc w:val="center"/><w:pPrChange w:id="4" w:author="Dee"><w:pPr/></w:pPrChange></w:pPr><w:r><w:t>centred</w:t></w:r></w:p>"#,
    r#"<w:p><w:moveFrom w:id="5" w:author="Eve" w:date="2026-01-05T00:00:00Z"><w:r><w:t>travelling</w:t></w:r></w:moveFrom></w:p>"#,
    r#"<w:p><w:r><w:t>middle</w:t></w:r></w:p>"#,
    r#"<w:p><w:moveTo w:id="6" w:author="Eve" w:date="2026-01-05T00:00:00Z"><w:r><w:t>travelling</w:t></w:r></w:moveTo></w:p>"#,
);

/// Three insertions in one paragraph by two authors on three days.
const THREE_INSERTIONS: &str = concat!(
    r#"<w:p><w:ins w:id="10" w:author="Alice" w:date="2026-01-01T00:00:00Z"><w:r><w:t>Alpha</w:t></w:r></w:ins>"#,
    r#"<w:ins w:id="20" w:author="Bob" w:date="2026-01-02T00:00:00Z"><w:r><w:t>Bravo</w:t></w:r></w:ins>"#,
    r#"<w:ins w:id="30" w:author="Alice" w:date="2026-01-03T00:00:00Z"><w:r><w:t>Charlie</w:t></w:r></w:ins></w:p>"#,
);

// ---- Reading revisions ----

#[test]
fn the_text_of_a_document_shows_insertions_and_hides_deletions() {
    let mut doc = doc_with_body(EVERY_KIND);
    let doc = reopen(&mut doc);
    assert_eq!(doc.paragraph(0).unwrap().text(), "kept added");
    assert_eq!(
        texts(&doc),
        [
            "kept added",
            "bolded",
            "centred",
            "",
            "middle",
            "travelling"
        ]
    );
    assert!(doc.text().starts_with("kept added\nbolded\n"));
    assert_eq!(doc.text_report().revision_view, "accepted");
    let revisions = doc.revisions();
    assert_eq!(
        revisions[0]
            .insertion_paragraph()
            .map(|p| p.text())
            .as_deref(),
        Some("added")
    );
    assert!(revisions[1].insertion_paragraph().is_none(), "a deletion");
}

// ---- Accepting and rejecting ----

#[test]
fn one_revision_is_accepted_or_rejected_by_its_id() {
    let mut doc = doc_with_body(THREE_INSERTIONS);
    assert_eq!(doc.accept_revision_id(99).unwrap(), 0, "no such id");
    assert_eq!(doc.reject_revision_id(99).unwrap(), 0, "no such id");
    assert_eq!(doc.reject_revision_id(20).unwrap(), 1);
    assert_eq!(ids(&doc), [10, 30]);
    assert_eq!(doc.accept_revision_id(10).unwrap(), 1);
    let doc = reopen(&mut doc);
    assert_eq!(ids(&doc), [30]);
    assert_eq!(doc.text(), "AlphaCharlie\n");
}

/// Revision ids wider than 32 bits, as a producer writing a millisecond clock
/// puts them: the file opens, reads, resolves and saves.
const WIDE_ID: i64 = 1_778_776_725_727;

/// Every revision element that carries an id, each with a wide one.
fn wide_id_body() -> String {
    format!(
        concat!(
            r#"<w:p><w:r><w:t xml:space="preserve">end of the </w:t></w:r>"#,
            r#"<w:ins w:id="{a}" w:author="Ada" w:date="2026-01-01T00:00:00Z"><w:r><w:t>month</w:t></w:r></w:ins>"#,
            r#"<w:del w:id="{b}" w:author="Ben" w:date="2026-01-02T00:00:00Z"><w:r><w:delText> gone</w:delText></w:r></w:del>"#,
            r#"<w:r><w:t>.</w:t></w:r></w:p>"#,
            r#"<w:p><w:r><w:rPr><w:b/><w:rPrChange w:id="{c}" w:author="Cy"><w:rPr/></w:rPrChange></w:rPr><w:t>bolded</w:t></w:r></w:p>"#,
            r#"<w:p><w:pPr><w:jc w:val="center"/><w:pPrChange w:id="{d}" w:author="Dee"><w:pPr/></w:pPrChange></w:pPr><w:r><w:t>centred</w:t></w:r></w:p>"#,
        ),
        a = WIDE_ID,
        b = WIDE_ID + 1,
        c = WIDE_ID + 2,
        d = WIDE_ID + 3,
    )
}

#[test]
fn a_revision_id_wider_than_32_bits_is_read_listed_resolved_and_saved() {
    let mut doc = doc_with_body(&wide_id_body());
    let doc = reopen(&mut doc);
    assert_eq!(doc.paragraph(0).unwrap().text(), "end of the month.");
    let listed: Vec<i64> = doc.revisions().iter().map(|r| r.id()).collect();
    assert_eq!(listed, [WIDE_ID, WIDE_ID + 1, WIDE_ID + 2, WIDE_ID + 3]);

    let mut accepted = doc_with_body(&wide_id_body());
    assert_eq!(accepted.accept_revision_id(WIDE_ID + 1).unwrap(), 1);
    assert_eq!(reopen(&mut accepted).revisions().len(), 3);
    let mut rejected = doc_with_body(&wide_id_body());
    rejected.reject_revision_id(WIDE_ID).unwrap();
    assert_eq!(
        reopen(&mut rejected).paragraph(0).unwrap().text(),
        "end of the ."
    );

    let mut saved = doc_with_body(&wide_id_body());
    let xml = main_xml(&mut saved);
    for id in listed {
        assert!(
            xml.contains(&format!(r#"w:id="{id}""#)),
            "{id} kept verbatim"
        );
    }
}

/// A run made bold, a paragraph centred, a table given a width and a
/// section given a page size, each from no properties: Word writes the empty
/// prior value (`<w:rPr/>`), LibreOffice writes none (`EMPTY` is `></w:...>`
/// or `/>`).
fn changes_from_no_properties(word: bool, form: &str) -> String {
    let attributes = r#"w:author="Ada" w:date="2026-01-01T00:00:00Z""#;
    let change = |local: &str, id: u32, prior: &str| {
        if word {
            format!(r#"<w:{local}Change w:id="{id}" {attributes}><w:{prior}/></w:{local}Change>"#)
        } else if form == "/>" {
            format!(r#"<w:{local}Change w:id="{id}" {attributes}/>"#)
        } else {
            format!(r#"<w:{local}Change w:id="{id}" {attributes}></w:{local}Change>"#)
        }
    };
    format!(
        concat!(
            r#"<w:p><w:r><w:rPr><w:b/>{}</w:rPr><w:t>bolded</w:t></w:r></w:p>"#,
            r#"<w:p><w:pPr><w:jc w:val="center"/>{}</w:pPr><w:r><w:t>centred</w:t></w:r></w:p>"#,
            r#"<w:tbl><w:tblPr><w:tblW w:w="5000" w:type="pct"/>{}</w:tblPr>"#,
            r#"<w:tblGrid><w:gridCol w:w="9000"/></w:tblGrid>"#,
            r#"<w:tr><w:tc><w:p><w:r><w:t>cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
            r#"<w:p><w:pPr><w:sectPr><w:pgSz w:w="11906" w:h="16838"/>{}</w:sectPr></w:pPr>"#,
            r#"<w:r><w:t>sized</w:t></w:r></w:p>"#,
        ),
        change("rPr", 1, "rPr"),
        change("pPr", 2, "pPr"),
        change("tblPr", 3, "tblPr"),
        change("sectPr", 4, "sectPr"),
    )
}

#[test]
fn a_property_change_with_no_prior_value_resolves_as_one_from_no_properties() {
    for form in ["></w:...>", "/>"] {
        let resolved = |word: bool, accept: bool, id: Option<i64>| {
            let mut doc = doc_with_body(&changes_from_no_properties(word, form));
            let count = match (accept, id) {
                (true, None) => doc.accept_all(),
                (false, None) => doc.reject_all(),
                (true, Some(id)) => doc.accept_revision_id(id),
                (false, Some(id)) => doc.reject_revision_id(id),
            }
            .unwrap_or_else(|error| {
                panic!("{form} word={word} accept={accept} id={id:?}: {error}")
            });
            (count, main_part_xml(&mut reopen(&mut doc)))
        };
        // The changes left unresolved keep the form they were written in.
        let libreoffice_form = |(count, mut xml): (usize, String)| {
            for local in ["rPr", "pPr", "tblPr", "sectPr"] {
                let end = if form == "/>" {
                    "/>".to_owned()
                } else {
                    format!("></w:{local}Change>")
                };
                xml = xml.replace(&format!("><w:{local}/></w:{local}Change>"), &end);
            }
            (count, xml)
        };
        for accept in [true, false] {
            for id in [None, Some(1), Some(2), Some(3), Some(4)] {
                assert_eq!(
                    resolved(false, accept, id),
                    libreoffice_form(resolved(true, accept, id)),
                    "{form} accept={accept} id={id:?}"
                );
            }
        }

        let mut doc = doc_with_body(&changes_from_no_properties(false, form));
        assert_eq!(doc.reject_all().unwrap(), 4, "{form}");
        let doc = reopen(&mut doc);
        assert!(doc.revisions().is_empty(), "{form}");
        assert!(
            !doc.paragraph(0).unwrap().runs().any(|run| run.is_bold()),
            "{form}"
        );
        assert_eq!(doc.paragraph(1).unwrap().alignment(), None, "{form}");
    }
}

#[test]
fn a_range_marker_crossed_by_a_merge_does_not_stand_for_a_crossed_table() {
    // An inserted last paragraph mark cannot go; a bookmark start crossed
    // on the way changes nothing to that.
    let attributes = r#"w:author="Ada" w:date="2026-01-01T00:00:00Z""#;
    let body = |marker: &str| {
        format!(
            concat!(
                r#"<w:p><w:r><w:t>kept</w:t></w:r></w:p>"#,
                r#"<w:p><w:pPr><w:rPr><w:ins w:id="1" {0}/></w:rPr></w:pPr></w:p>{1}"#,
                r#"<w:p><w:pPr><w:rPr><w:ins w:id="2" {0}/></w:rPr></w:pPr></w:p>"#,
            ),
            attributes, marker
        )
    };
    let outcome = |marker: &str| {
        let mut doc = doc_with_body(&body(marker));
        doc.reject_all()
            .map(|_| texts(&reopen(&mut doc)))
            .map_err(|error| error.to_string())
    };
    assert_eq!(
        outcome(r#"<w:bookmarkStart w:id="7" w:name="mark"/>"#),
        outcome("")
    );
}

#[test]
fn revisions_are_resolved_by_author() {
    let mut doc = doc_with_body(THREE_INSERTIONS);
    assert_eq!(doc.accept_revisions_by_author("Nobody").unwrap(), 0);
    assert_eq!(doc.reject_revisions_by_author("Alice").unwrap(), 2);
    assert_eq!(ids(&doc), [20]);
    assert_eq!(doc.accept_revisions_by_author("Bob").unwrap(), 1);
    let doc = reopen(&mut doc);
    assert!(doc.revisions().is_empty());
    assert_eq!(doc.text(), "Bravo\n");
}

#[test]
fn revisions_are_resolved_by_an_inclusive_date_range_of_instants() {
    let mut doc = doc_with_body(THREE_INSERTIONS);
    let error = doc
        .accept_revisions_in_date_range("yesterday", "2026-01-02T00:00:00Z")
        .unwrap_err();
    assert!(error.to_string().contains("yesterday"), "{error}");
    let reversed =
        doc.reject_revisions_in_date_range("2026-01-03T00:00:00Z", "2026-01-01T00:00:00Z");
    assert!(reversed.is_err(), "a range that ends before it starts");
    assert_eq!(ids(&doc), [10, 20, 30], "a refused range resolves nothing");

    let day = "2026-01-02T00:00:00Z";
    assert_eq!(doc.accept_revisions_in_date_range(day, day).unwrap(), 1);
    assert_eq!(ids(&doc), [10, 30]);
    // The same instant as 2026-01-03T00:00:00Z, written with an offset.
    let offset = "2026-01-03T01:00:00+01:00";
    assert_eq!(
        doc.reject_revisions_in_date_range(offset, offset).unwrap(),
        1
    );
    assert_eq!(ids(&doc), [10]);
    assert_eq!(reopen(&mut doc).text(), "AlphaBravo\n");
}

const DELETED_MARK: &str = r#"<w:pPr><w:rPr><w:del w:id="1" w:author="Eve" w:date="2026-01-01T00:00:00Z"/></w:rPr></w:pPr>"#;

#[test]
fn an_element_with_its_own_default_namespace_moves_without_an_undeclaration() {
    // The first paragraph declares a default namespace; the run moved into
    // it holds an element that declares its own, so the run needs no
    // `xmlns=""`.
    let xml = accepted_main_part(&format!(
        r#"<w:p xmlns="urn:example:tasks">{DELETED_MARK}<w:r><w:t xml:space="preserve">one </w:t></w:r></w:p><w:p><w:r><w:t>two</w:t><extra xmlns="urn:example:extra"/></w:r></w:p>"#
    ));
    assert!(
        xml.contains(r#"<extra xmlns="urn:example:extra"/>"#),
        "{xml}"
    );
    assert!(!xml.contains(r#"xmlns="""#), "{xml}");
}

#[test]
fn an_element_taking_the_inherited_default_moves_with_an_undeclaration() {
    // The moved element has no prefix and no declaration: it takes no
    // namespace in its own paragraph, and keeps none in the first one.
    let xml = accepted_main_part(&format!(
        r#"<w:p xmlns="urn:example:tasks">{DELETED_MARK}<w:r><w:t xml:space="preserve">one </w:t></w:r></w:p><w:p><w:r><w:t>two</w:t></w:r><extra/></w:p>"#
    ));
    assert!(xml.contains(r#"<extra xmlns=""/>"#), "{xml}");
}

#[test]
fn an_element_taking_its_paragraph_default_keeps_it_when_moved() {
    // The moved element has no prefix and takes its paragraph's default
    // namespace: it keeps that namespace in the first paragraph.
    let xml = accepted_main_part(&format!(
        r#"<w:p>{DELETED_MARK}<w:r><w:t xml:space="preserve">one </w:t></w:r></w:p><w:p xmlns="urn:example:tasks"><w:r><w:t>two</w:t></w:r><extra/></w:p>"#
    ));
    assert!(
        xml.contains(r#"<extra xmlns="urn:example:tasks"/>"#),
        "{xml}"
    );
}

// ---- Empty texts written with an end tag ----
// A producer can write an empty text `<w:t></w:t>`, which reads as `<w:t/>`
// does. A deletion renames it `w:delText` and a rejection back `w:t`: its
// end tag with its start tag.

#[test]
fn an_empty_deleted_text_written_with_an_end_tag_is_rejected_as_text() {
    let mut doc = doc_with_body(concat!(
        r#"<w:p><w:r><w:t>Kept</w:t></w:r>"#,
        r#"<w:del w:id="1" w:author="Ada" w:date="2026-01-01T00:00:00Z"><w:r><w:delText></w:delText></w:r></w:del></w:p>"#,
    ));
    let mut doc = rejected(&mut doc);
    assert!(doc.revisions().is_empty());
    let xml = main_xml(&mut doc);
    assert!(xml.contains("<w:r><w:t></w:t></w:r>"), "{xml}");
}

/// A bookmark whose start and end sit in two deletions of one paragraph,
/// with kept text between them.
#[test]
fn a_bookmark_between_two_deletions_keeps_the_text_between_them_when_accepted() {
    let attributes = r#"w:author="Ada" w:date="2026-01-01T00:00:00Z""#;
    let body = format!(
        concat!(
            r#"<w:p><w:del w:id="1" {0}><w:r><w:delText>One </w:delText></w:r><w:bookmarkStart w:id="7" w:name="span"/></w:del>"#,
            r#"<w:r><w:t>kept text</w:t></w:r>"#,
            r#"<w:del w:id="2" {0}><w:bookmarkEnd w:id="7"/><w:r><w:delText> two</w:delText></w:r></w:del></w:p>"#,
        ),
        attributes
    );
    let mut doc = doc_with_body(&body);
    doc.accept_all().unwrap();
    let doc = reopen(&mut doc);
    assert_eq!(doc.text(), "kept text\n");
    let bookmarks = doc
        .bookmarks()
        .iter()
        .map(|bookmark| {
            (
                bookmark.name().unwrap_or_default().to_owned(),
                bookmark.text().to_owned(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(bookmarks, [("span".to_owned(), "kept text".to_owned())]);
}
