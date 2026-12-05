//! `diff` with the form: where the text did not change, the resolved run
//! formatting, paragraph style, numbering, alignment and indentation.

use oxoffice_docx::{Alignment, DiffOptions, Document, FormChange, diff};

type Format = dyn Fn(&mut oxoffice_docx::Run<'_>);
type Runs<'a> = Vec<(&'a str, &'a Format)>;

/// One paragraph made of runs, each `(text, how it is formatted)`.
fn document(paragraphs: &[&[(&str, &Format)]]) -> Document {
    let mut doc = Document::new();
    for runs in paragraphs {
        let mut paragraph = doc.add_paragraph("");
        for (text, format) in *runs {
            let mut run = paragraph.add_run(text);
            format(&mut run);
        }
    }
    doc
}

fn plain(_: &mut oxoffice_docx::Run<'_>) {}

fn form(old: &Document, new: &Document) -> Vec<FormChange> {
    diff(old, new, &DiffOptions { form: true }).unwrap().form
}

/// The changes as `part start-end key old -> new` lines.
fn lines(changes: &[FormChange]) -> Vec<String> {
    changes.iter().map(FormChange::to_line).collect()
}

#[test]
fn run_formatting_changes_are_reported_on_character_ranges() {
    let bold: &Format = &|run| run.set_bold(true);
    let italic: &Format = &|run| run.set_italic(true);
    let red: &Format = &|run| run.set_color("FF0000");
    let big: &Format = &|run| run.set_size(18.0);
    let sup: &Format = &|run| run.set_superscript();
    let highlight: &Format = &|run| {
        run.set_highlight_value(Some("yellow"));
    };
    let plain: &Format = &plain;
    let cases: Vec<(&str, Runs, Runs, Vec<&str>)> = vec![
        (
            "bold on a word",
            vec![("Hello brave world", plain)],
            vec![("Hello ", plain), ("brave", bold), (" world", plain)],
            vec!["[1] chars 6-11  bold false -> true"],
        ),
        (
            "two adjacent runs with the same change are one range",
            vec![("Hello ", plain), ("brave world", plain)],
            vec![("Hello ", plain), ("brave ", bold), ("world", bold)],
            vec!["[1] chars 6-17  bold false -> true"],
        ),
        (
            "the same look in more runs is no change",
            vec![("Hello brave", bold)],
            vec![("Hello ", bold), ("brave", bold)],
            vec![],
        ),
        (
            "colour, size, superscript and highlight",
            vec![("abcd", plain)],
            vec![("a", red), ("b", big), ("c", sup), ("d", highlight)],
            vec![
                "[1] chars 0-1  color null -> \"FF0000\"",
                "[1] chars 1-2  size 11 -> 18",
                "[1] chars 2-3  vertical_align null -> \"superscript\"",
                "[1] chars 3-4  highlight null -> \"yellow\"",
            ],
        ),
        (
            "a bold and an italic lost together",
            vec![("ab", bold), ("cd", italic)],
            vec![("abcd", plain)],
            vec![
                "[1] chars 0-2  bold true -> false",
                "[1] chars 2-4  italic true -> false",
            ],
        ),
    ];
    for (name, old, new, expected) in cases {
        let old_doc = document(&[&old]);
        let new_doc = document(&[&new]);
        assert_eq!(lines(&form(&old_doc, &new_doc)), expected, "{name}");
    }
}

#[test]
fn paragraph_properties_are_resolved_not_compared_by_id() {
    let mut old = Document::new();
    old.add_paragraph("Title");
    old.add_paragraph("item");
    old.add_paragraph("body");
    let mut new = Document::new();
    new.add_paragraph("Title").set_style("Heading1");
    new.add_numbered_list_item("item", 1);
    new.add_paragraph("body").set_alignment(Alignment::Center);
    let got = lines(&form(&old, &new));
    assert!(
        got[0].starts_with("[1] paragraph  style \"normal\" -> \"heading 1\""),
        "{got:?}"
    );
    assert!(
        got[1].starts_with("[1] chars 0-5  bold false -> true"),
        "the style's run look is resolved: {got:?}"
    );
    assert!(
        got[2].contains("list_format null -> ") && got[2].contains("list_level null -> 1"),
        "{got:?}"
    );
    assert_eq!(
        got.last().unwrap(),
        "[3] paragraph  alignment \"left\" -> \"center\""
    );
}

#[test]
fn a_changed_text_lists_no_form_and_the_form_is_opt_in() {
    let bold: &dyn Fn(&mut oxoffice_docx::Run<'_>) = &|run| run.set_bold(true);
    let old = document(&[&[("same", &plain)], &[("old text", &plain)]]);
    let new = document(&[&[("same", bold)], &[("new text", bold)]]);
    let with = diff(&old, &new, &DiffOptions { form: true }).unwrap();
    assert_eq!(lines(&with.form), vec!["[1] chars 0-4  bold false -> true"]);
    assert_eq!(with.summary.form, Some(1));
    assert_eq!(with.summary.total(), 2);
    let without = diff(&old, &new, &DiffOptions::default()).unwrap();
    assert!(without.form.is_empty());
    assert_eq!(without.summary.form, None);
    assert_eq!(without.summary.total(), 1);
    assert!(!without.to_json().contains("\"form\""));
}

#[test]
fn paragraphs_pair_by_the_text_alignment_not_by_position() {
    let bold: &Format = &|run| run.set_bold(true);
    let old = document(&[&[("first", &plain)], &[("second", &plain)]]);
    let new = document(&[
        &[("inserted", &plain)],
        &[("first", &plain)],
        &[("second", bold)],
    ]);
    assert_eq!(
        lines(&form(&old, &new)),
        vec!["[2 -> 3] chars 0-6  bold false -> true"]
    );
}
