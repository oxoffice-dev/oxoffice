//! The pages that hold a text, the pages that changed between two versions
//! and a contact sheet, on a document of several pages (bundled fonts).

use oxoffice_docx::{ContactSheetOptions, Document, PageTarget};

const SENTENCE: &str =
    "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor. ";

/// 120 paragraphs of about five lines each; paragraph 60 carries `middle`,
/// a bold run when `bold`.
fn document(middle: &str, bold: bool) -> Document {
    let mut doc = Document::new();
    for index in 0..120 {
        let text = format!("Paragraph {index}. {}", SENTENCE.repeat(5));
        let mut paragraph = doc.add_paragraph(&text);
        if index == 60 {
            paragraph.add_run(middle).set_bold(bold);
        }
    }
    doc.add_paragraph("the last words");
    doc
}

fn page_count(doc: &Document) -> usize {
    doc.layout_deterministic().unwrap().layout.pages.len()
}

fn pages_of(doc: &Document, target: PageTarget<'_>) -> Vec<usize> {
    let layout = doc.layout_deterministic().unwrap();
    doc.pages_holding(&layout, target).unwrap().pages
}

/// Width and height of a PNG from its header.
fn png_size(png: &[u8]) -> (u32, u32) {
    let read = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
    (read(16), read(20))
}

#[test]
fn a_text_and_a_body_index_name_the_pages_that_hold_them() {
    let doc = document("needle", false);
    let last_page = page_count(&doc);
    assert!(last_page >= 5, "{last_page} pages");
    let text = |text| PageTarget::Text {
        text,
        ignore_case: false,
    };
    assert_eq!(pages_of(&doc, text("Paragraph 0.")), [1]);
    assert_eq!(pages_of(&doc, text("the last words")), [last_page]);
    let middle = pages_of(&doc, text("needle"));
    assert!(middle.iter().all(|page| (2..last_page).contains(page)));
    assert_eq!(pages_of(&doc, PageTarget::BodyIndex(60)), middle);
    // A match in several items gives every page, ascending and once.
    let both = pages_of(&doc, text("Paragraph 1"));
    assert!(both.len() > 3 && both.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(pages_of(&doc, text("NEEDLE")).is_empty());
    assert_eq!(
        pages_of(
            &doc,
            PageTarget::Text {
                text: "NEEDLE",
                ignore_case: true
            }
        ),
        middle
    );
    let layout = doc.layout_deterministic().unwrap();
    assert!(
        doc.pages_holding(&layout, PageTarget::BodyIndex(500))
            .is_err()
    );
}

#[test]
fn only_the_pages_an_edit_changes_are_changed_whatever_the_edit() {
    let before = document("needle", false);
    let pages = page_count(&before);
    let unchanged = document("needle", false).changed_pages(&before).unwrap();
    assert!(unchanged.changed.is_empty());
    assert_eq!(
        (unchanged.page_count, unchanged.old_page_count),
        (pages, pages)
    );
    let middle = pages_of(&before, PageTarget::BodyIndex(60));
    // One word of the text, then the same text in bold: each moves the page
    // of the paragraph and no other.
    for after in [document("noodle", false), document("needle", true)] {
        let changes = after.changed_pages(&before).unwrap();
        assert_eq!(
            changes.changed.iter().map(|p| p + 1).collect::<Vec<_>>(),
            middle
        );
    }
    // Paragraphs added at the end: a different page count, the new pages changed.
    let mut longer = document("needle", false);
    for _ in 0..60 {
        longer.add_paragraph(&SENTENCE.repeat(5));
    }
    let changes = longer.changed_pages(&before).unwrap();
    assert_eq!(changes.old_page_count, pages);
    assert!(changes.page_count > pages);
    assert!(changes.changed.contains(&(pages)), "{changes:?}");
    assert!(changes.changed.contains(&(changes.page_count - 1)));
}

#[test]
fn a_contact_sheet_stays_within_its_size_cap_and_refuses_what_it_cannot_read() {
    let doc = document("needle", false);
    let pages = page_count(&doc);
    for (selection, cap) in [(None, 1000), (Some(&[0usize, 2][..]), 600)] {
        let sheet = doc
            .contact_sheet(
                selection,
                ContactSheetOptions {
                    max_width: cap,
                    max_height: cap,
                    ..ContactSheetOptions::default()
                },
            )
            .unwrap();
        let (width, height) = png_size(&sheet.png);
        assert_eq!((width, height), (sheet.width, sheet.height));
        assert!(width <= cap && height <= cap, "{width} x {height}");
        assert!(sheet.columns * sheet.rows >= selection.map_or(pages, <[_]>::len));
    }
    let few = doc
        .contact_sheet(
            Some(&[0, 1]),
            ContactSheetOptions {
                columns: 1,
                ..ContactSheetOptions::default()
            },
        )
        .unwrap();
    assert_eq!((few.columns, few.rows), (1, 2));
    let too_small = ContactSheetOptions {
        max_width: 40,
        max_height: 40,
        ..ContactSheetOptions::default()
    };
    assert!(doc.contact_sheet(None, too_small).is_err());
    assert!(
        doc.contact_sheet(Some(&[pages]), ContactSheetOptions::default())
            .is_err()
    );
}

#[test]
fn a_text_in_a_table_names_the_page_of_its_cell_not_every_page_of_the_table() {
    let rows = (0..200)
        .map(|row| {
            let text = if row == 199 {
                "LASTROW".to_owned()
            } else {
                format!("row {row}")
            };
            format!(
                "<w:tr><w:tc><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc>\
                 <w:tc><w:p><w:r><w:t>cell</w:t></w:r></w:p></w:tc></w:tr>"
            )
        })
        .collect::<String>();
    let table = format!(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/><w:gridCol w:w="4000"/></w:tblGrid>{rows}</w:tbl>"#
    );
    let doc = crate::support::doc_with_body(&format!(
        "<w:p><w:r><w:t>before</w:t></w:r></w:p>{table}<w:p><w:r><w:t>after</w:t></w:r></w:p>"
    ));
    let whole = pages_of(&doc, PageTarget::BodyIndex(1));
    assert!(whole.len() >= 3, "{whole:?}");
    let text = |text| PageTarget::Text {
        text,
        ignore_case: false,
    };
    assert_eq!(pages_of(&doc, text("LASTROW")), [*whole.last().unwrap()]);
    assert_eq!(pages_of(&doc, text("row 0")), [whole[0]]);
}

#[test]
fn a_text_inside_a_table_of_contents_control_names_the_page_of_its_entry() {
    // A table of contents control of 120 entries runs over pages, as Word
    // and Google Docs write it.
    let entries = (0..120)
        .map(|index| format!("<w:p><w:r><w:t>Entry {index}</w:t></w:r></w:p>"))
        .collect::<String>();
    let doc = crate::support::doc_with_body(&format!(
        r#"<w:sdt><w:sdtPr><w:id w:val="1"/></w:sdtPr><w:sdtContent>{entries}</w:sdtContent></w:sdt><w:p><w:r><w:t>after</w:t></w:r></w:p>"#
    ));
    let control = pages_of(&doc, PageTarget::BodyIndex(0));
    assert!(control.len() > 1, "{control:?}");
    let layout = doc.layout_deterministic().unwrap();
    let entry = |index| doc.paragraph_pages(&layout, index).unwrap().fragments[0].physical_page;
    let text = |text| PageTarget::Text {
        text,
        ignore_case: false,
    };
    assert_eq!(pages_of(&doc, text("Entry 119")), [entry(119)]);
    assert_eq!(pages_of(&doc, text("Entry 0")), [1]);
    assert_eq!(*control.last().unwrap(), entry(119));
}
