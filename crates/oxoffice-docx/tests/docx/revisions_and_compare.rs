//! Tracked changes: the track revisions setting, reading revisions (kind,
//! author, date, story, text), accepting and rejecting them, and comparing two
//! versions of a document into a redline that resolves back to either one.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use oxoffice_docx::{
    Alignment, BodyItemRef, ComparisonGranularity, ComparisonOptions, ComparisonStoryKind,
    Document, RenderOptions, RevisionKind, RevisionStyle, RevisionView, RunItemRef, StoryKind,
    StoryParagraph, StyleBuilder, ValidationSeverity,
};

use crate::support::{doc_with, doc_with_body, reopen, texts, with_body};

mod block_controls;
mod bookmarks;
mod comments;
mod contents;
mod edited_copies;
mod empty_elements;
mod fields;
mod links;
mod lists;
mod moves;
mod no_change;
mod notes;
mod options;
mod producer_files;
mod removed_marks;
mod resolving;
mod table_changes;
mod text_boxes;
mod thesis;

use block_controls::one_cell_table;
use contents::{bookmark_names, field_instructions};
use edited_copies::validation_errors;
use fields::{PAGE_LINE, check_both_ways, part_texts, part_xml, plain, with_part};
use moves::main_part_xml;
use no_change::main_xml;
use notes::{doc_with_endnote_texts, with_note_edited, with_part_edited};
use thesis::story_texts;

const AUTHOR: &str = "Reviewer";
const DATE: &str = "2026-11-21T09:00:00Z";

/// A new document holding these paragraphs, each with its footnote if any.
fn doc_with_notes(paragraphs: &[(&str, Option<&str>)]) -> Document {
    let mut doc = Document::new();
    for (text, note) in paragraphs {
        let id = note.map(|note| doc.add_footnote(note));
        let mut paragraph = doc.add_paragraph(text);
        if let Some(id) = id {
            paragraph.add_footnote_ref(id);
        }
    }
    doc
}

/// `original` with the tracked changes that turn it into `edited`, by
/// [`AUTHOR`] at [`DATE`]. The comparison reports no diagnostic.
fn redline(mut original: Document, edited: &Document) -> Document {
    let diagnostics = original.compare(edited, AUTHOR, DATE).expect("comparison");
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    reopen(&mut original)
}

/// A saved copy of `doc` with every revision accepted, as the next session sees it.
fn accepted(doc: &mut Document) -> Document {
    let mut copy = reopen(doc);
    copy.accept_all().expect("accept all");
    reopen(&mut copy)
}

/// A saved copy of `doc` with every revision rejected, as the next session sees it.
fn rejected(doc: &mut Document) -> Document {
    let mut copy = reopen(doc);
    copy.reject_all().expect("reject all");
    reopen(&mut copy)
}

fn kinds(doc: &Document) -> Vec<RevisionKind> {
    doc.revisions()
        .iter()
        .map(|revision| revision.kind())
        .collect()
}

fn ids(doc: &Document) -> Vec<i64> {
    doc.revisions()
        .iter()
        .map(|revision| revision.id())
        .collect()
}

/// The text of the story revisions of this kind, in order.
fn revision_texts(doc: &Document, kind: RevisionKind) -> Vec<String> {
    doc.story_revisions()
        .expect("story revisions")
        .into_iter()
        .filter(|revision| revision.kind() == kind && !revision.text().is_empty())
        .map(|revision| revision.text().to_owned())
        .collect()
}

// ---- The track revisions setting ----

#[test]
fn the_tracking_settings_are_unset_on_a_new_document_and_survive_a_save() {
    let mut doc = Document::new();
    assert_eq!(doc.track_revisions(), None);
    assert_eq!(doc.do_not_track_moves(), None);
    assert_eq!(doc.do_not_track_formatting(), None);

    doc.set_track_revisions(true).unwrap();
    doc.set_do_not_track_moves(true).unwrap();
    doc.set_do_not_track_formatting(true).unwrap();
    let mut doc = reopen(&mut doc);
    assert_eq!(doc.track_revisions(), Some(true));
    assert_eq!(doc.do_not_track_moves(), Some(true));
    assert_eq!(doc.do_not_track_formatting(), Some(true));

    doc.set_track_revisions(false).unwrap();
    assert_eq!(reopen(&mut doc).track_revisions(), Some(false));
    assert_eq!(doc.remove_track_revisions().unwrap(), Some(false));
    assert_eq!(reopen(&mut doc).track_revisions(), None);
}

/// `body` with every revision accepted, and the main part the resolution
/// wrote.
fn accepted_main_part(body: &str) -> String {
    let mut doc = doc_with_body(body);
    doc.accept_all().expect("accept all");
    main_part_xml(&mut doc)
}

/// A table of one row of `cells`, its grid, row and cell properties and
/// what follows its first cell given, then an empty paragraph.
fn table(grid: &str, row: &str, cell: &str, more: &str) -> String {
    format!(
        r#"<w:tbl><w:tblPr/><w:tblGrid>{grid}</w:tblGrid><w:tr>{row}<w:tc><w:tcPr>{cell}</w:tcPr><w:p><w:r><w:t>first</w:t></w:r></w:p></w:tc>{more}</w:tr></w:tbl><w:p/>"#
    )
}

fn change(kind: &str, id: i32, prior: &str) -> String {
    format!(r#"<w:{kind} w:id="{id}" w:author="{AUTHOR}" w:date="{DATE}">{prior}</w:{kind}>"#)
}
