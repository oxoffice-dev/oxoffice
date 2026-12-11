//! The space between paragraphs on the page: contextual spacing, HTML auto
//! spacing, and what a page top keeps (bundled fonts).

use oxoffice_docx::{CompatibilityOption, Document};

use crate::support::doc_with_body;

/// The baseline of the first glyph run of each paragraph text, in order, in
/// page points (the page grows downward).
fn baselines(doc: &Document, texts: &[&str]) -> Vec<f64> {
    let result = doc.layout_deterministic().expect("the document lays out");
    let mut found = vec![None; texts.len()];
    for page in &result.layout.pages {
        oxoffice_layout::walk(&page.elements, &mut |element, transform| {
            if let oxoffice_layout::PositionedElement::Text(run) = element {
                for (slot, text) in found.iter_mut().zip(texts) {
                    if slot.is_none() && run.text.starts_with(text) {
                        *slot = Some(transform.apply(run.origin).y);
                    }
                }
            }
        });
    }
    found
        .into_iter()
        .zip(texts)
        .map(|(y, text)| y.unwrap_or_else(|| panic!("{text} is drawn")))
        .collect()
}

fn paragraph(text: &str, ppr: &str) -> String {
    format!("<w:p><w:pPr>{ppr}</w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>")
}

const AFTER_8: &str = r#"<w:spacing w:before="0" w:after="160"/>"#;
const CONTEXTUAL: &str = r#"<w:spacing w:before="0" w:after="160"/><w:contextualSpacing/>"#;
const NAMES: [&str; 3] = ["Alpha", "Bravo", "Charlie"];

/// The distance from the first to the second paragraph, and from the second
/// to the third, of three paragraphs written with these properties.
fn steps(ppr: [&str; 3], styles: [&str; 3], additive: bool) -> (f64, f64) {
    let body: String = NAMES
        .iter()
        .zip(ppr.iter().zip(styles))
        .map(|(name, (ppr, style))| {
            let style = if style.is_empty() {
                String::new()
            } else {
                format!(r#"<w:pStyle w:val="{style}"/>"#)
            };
            paragraph(name, &format!("{style}{ppr}"))
        })
        .collect();
    let mut doc = doc_with_body(&body);
    if additive {
        doc.set_compatibility_option(CompatibilityOption::DoNotUseHTMLParagraphAutoSpacing, true)
            .unwrap();
    }
    let y = baselines(&doc, &NAMES);
    (y[1] - y[0], y[2] - y[1])
}

fn close(left: f64, right: f64) -> bool {
    (left - right).abs() < 0.05
}

#[test]
fn contextual_spacing_drops_the_space_between_paragraphs_of_one_style() {
    let (plain, contextual) = (AFTER_8, CONTEXTUAL);
    let (open, _) = steps([plain, plain, plain], ["", "", ""], false);
    // A line, and the 8 pt after it.
    let line = open - 8.0;
    assert!(line > 8.0, "{line}");

    let table = [
        // (properties, styles, steps, what it shows)
        (
            [contextual, contextual, contextual],
            ["", "", ""],
            (line, line),
            "all three",
        ),
        // The space after drops only where the paragraph that has it asks.
        (
            [contextual, plain, plain],
            ["", "", ""],
            (line, open),
            "first only",
        ),
        (
            [plain, contextual, plain],
            ["", "", ""],
            (open, line),
            "second only",
        ),
        // Another style keeps the space on both sides.
        (
            [contextual, contextual, contextual],
            ["", "Other", ""],
            (open, open),
            "a paragraph of another style between",
        ),
    ];
    for (ppr, styles, (first, second), what) in table {
        let (one, two) = steps(ppr, styles, false);
        assert!(
            close(one, first) && close(two, second),
            "{what}: {one} {two}, want {first} {second}"
        );
    }
}

#[test]
fn contextual_spacing_leaves_the_space_before_a_larger_neighbour_alone() {
    // The space before drops with the flag too: 12 pt before the second
    // paragraph, which asks, goes; the first paragraph's 8 pt after goes
    // only when it asks as well.
    let before = r#"<w:spacing w:before="240" w:after="160"/>"#;
    let (without, _) = steps([AFTER_8, before, AFTER_8], ["", "", ""], false);
    let asking = r#"<w:spacing w:before="240" w:after="160"/><w:contextualSpacing/>"#;
    let (second_asks, _) = steps([AFTER_8, asking, AFTER_8], ["", "", ""], false);
    // Without it the gap is the larger of 8 and 12; with it, the 12 goes and
    // the first paragraph's 8 remains.
    assert!(close(without - second_asks, 4.0), "{without} {second_asks}");
}

#[test]
fn html_auto_spacing_is_14_points_between_paragraphs() {
    let auto = r#"<w:spacing w:before="100" w:beforeAutospacing="1" w:after="100" w:afterAutospacing="1"/>"#;
    let literal = r#"<w:spacing w:before="100" w:after="100"/>"#;
    let (auto_step, _) = steps([auto, auto, auto], ["", "", ""], false);
    let (literal_step, _) = steps([literal, literal, literal], ["", "", ""], false);
    // The larger of the two facing spaces: 14 pt, against 5 pt.
    assert!(
        close(auto_step - literal_step, 9.0),
        "{auto_step} {literal_step}"
    );
    // A document that asks for fixed spacing keeps the values it wrote, and
    // sums them.
    let (fixed_step, _) = steps([auto, auto, auto], ["", "", ""], true);
    let (literal_sum, _) = steps([literal, literal, literal], ["", "", ""], true);
    assert!(close(fixed_step, literal_sum), "{fixed_step} {literal_sum}");
}

#[test]
fn html_auto_spacing_is_not_added_above_the_first_paragraph_of_a_story() {
    let auto = r#"<w:spacing w:before="100" w:beforeAutospacing="1"/>"#;
    let at_top = |ppr: &str| {
        let doc = doc_with_body(&paragraph("Top", ppr));
        baselines(&doc, &["Top"])[0]
    };
    assert!(close(at_top(auto), at_top(r#"<w:spacing w:before="0"/>"#)));
}

#[test]
fn the_space_before_the_first_paragraph_of_the_document_is_kept() {
    let top = |before: u32| {
        let ppr = format!(r#"<w:spacing w:before="{before}"/>"#);
        let doc = doc_with_body(&paragraph("Top", &ppr));
        baselines(&doc, &["Top"])[0]
    };
    assert!(close(top(480) - top(0), 24.0), "{} {}", top(480), top(0));
}

#[test]
fn the_space_before_a_paragraph_at_the_top_of_a_later_page_is_dropped() {
    // A paragraph 640 pt tall leaves no room on the page for the next one,
    // which starts page 2 with 24 pt before it and lands where one without
    // the space does.
    let tall = r#"<w:p><w:pPr><w:spacing w:before="0" w:after="0" w:line="12800" w:lineRule="exact"/></w:pPr><w:r><w:t>Tall</w:t></w:r></w:p>"#;
    let on_page_two = |before: u32| {
        let ppr = format!(r#"<w:spacing w:before="{before}"/>"#);
        let doc = doc_with_body(&format!("{tall}{}", paragraph("Second", &ppr)));
        assert_eq!(doc.layout_deterministic().unwrap().layout.pages.len(), 2);
        baselines(&doc, &["Second"])[0]
    };
    assert!(close(on_page_two(480), on_page_two(0)));
}
