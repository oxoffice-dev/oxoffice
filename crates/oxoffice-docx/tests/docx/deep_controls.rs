//! Block content controls nested far below the nesting limit compare in
//! time and memory that grow with the depth, not with its power of two.

use crate::support::{doc_with_body, docx_with_body, texts};
use oxoffice_docx::Document;

const AUTHOR: &str = "Author";
const DATE: &str = "2026-01-01T00:00:00Z";

/// `depth` block content controls, one inside the other, around a paragraph.
fn nested_controls(depth: usize, text: &str) -> String {
    let open: String = (1..=depth)
        .map(|id| format!("<w:sdt><w:sdtPr><w:id w:val=\"{id}\"/></w:sdtPr><w:sdtContent>"))
        .collect();
    format!(
        "{open}<w:p><w:r><w:t>{text}</w:t></w:r></w:p>{}",
        "</w:sdtContent></w:sdt>".repeat(depth)
    )
}

/// The signature a nested control hands to the one around it was escaped
/// again at each level, so its size doubled with the depth: 20 levels took
/// over a hundred megabytes, 30 levels aborted the process.
#[test]
fn a_comparison_through_deeply_nested_controls_stays_small() {
    let mut original = doc_with_body(&nested_controls(32, "alpha beta"));
    let edited = doc_with_body(&nested_controls(32, "alpha gamma"));
    original
        .compare(&edited, AUTHOR, DATE)
        .expect("the nested controls compare");
    assert!(texts(&original).concat().contains("gamma"));
}

/// Controls nested 200 deep, as `D_sdt200` of the hostile catalogue has them, read, compare and save within the
/// stack of a test thread (8 MiB, `.cargo/config.toml`) at opt-level 0. Each level keeps in its frames only what the
/// walk needs once it has gone down: the work that settles a comparison, or that reads the control, is done in
/// functions of their own that return first.
#[test]
fn controls_nested_200_deep_read_compare_and_save_at_opt_level_0() {
    let mut original = doc_with_body(&nested_controls(200, "alpha beta"));
    let edited = doc_with_body(&nested_controls(200, "alpha gamma"));
    assert!(texts(&original).concat().contains("beta"));
    original
        .compare(&edited, AUTHOR, DATE)
        .expect("the nested controls compare");
    assert!(texts(&original).concat().contains("gamma"));
    let saved = original.to_bytes().expect("the compared document saves");
    assert!(!saved.is_empty());
}

/// The nesting of the controls is bounded by a refusal at the read: 256 levels open, one more does not, so a file
/// nested ten thousand deep never reaches the recursive walks.
#[test]
fn controls_nested_past_the_limit_are_refused_at_read() {
    let opens = |depth| Document::from_bytes(&docx_with_body(&nested_controls(depth, "alpha")));
    assert!(opens(256).is_ok(), "256 levels open");
    let refused = opens(257).err().expect("257 levels are refused");
    assert!(
        refused.to_string().contains("content-control nesting"),
        "the refusal names the nesting: {refused}"
    );
    assert!(opens(10_000).is_err(), "ten thousand levels are refused");
}
