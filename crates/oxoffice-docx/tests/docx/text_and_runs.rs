//! Runs and their text: run formatting, adding, editing, splitting and
//! removing runs, breaks and whitespace, unicode text, find and replace, and
//! hyperlinks read and edited as text.

use std::collections::HashMap;

use oxoffice_docx::{
    Document, FieldEvaluationContext, HdrFtrType, ParagraphItemRef, ParagraphRef, ReplaceOptions,
    ReplacementCountMismatch, RunFontSlot, RunItemRef, StoryItemKind, StoryKind, UnderlineStyle,
};

use crate::support::{
    doc_with, doc_with_body, docx_with_body, package_parts, reopen, text_box_run, texts,
};

/// The texts of the runs of body paragraph `index`, in order.
fn run_texts(doc: &Document, index: usize) -> Vec<String> {
    let paragraph = doc.paragraph(index).expect("paragraph exists");
    paragraph.runs().map(|run| run.text()).collect()
}

/// The text items (text, tabs and breaks) of run `run` of `paragraph`, as
/// short labels.
fn run_items(paragraph: &ParagraphRef<'_>, run: usize) -> Vec<String> {
    paragraph
        .run(run)
        .expect("run exists")
        .items()
        .filter_map(|item| match item {
            RunItemRef::Text(text) => Some(format!("text:{text}")),
            RunItemRef::Tab => Some("tab".to_owned()),
            RunItemRef::Break(kind) => Some(format!("break:{kind:?}")),
            _ => None,
        })
        .collect()
}

// ---- Run formatting ----

#[test]
fn character_toggles_survive_a_save() {
    let mut doc = Document::new();
    let mut paragraph = doc.add_paragraph("");
    paragraph.add_run("bold").bold(true);
    paragraph.add_run("italic").italic(true);
    paragraph.add_run("underline").underline(true);
    paragraph.add_run("strike").strike(true);
    paragraph.add_run("double strike").double_strike(true);
    paragraph.add_run("caps").all_caps(true);
    paragraph.add_run("small caps").small_caps(true);
    paragraph.add_run("hidden").hidden(true);

    let doc = reopen(&mut doc);
    let paragraph = doc.paragraph(0).unwrap();
    let run = |index| paragraph.run(index).unwrap();
    assert_eq!(run(0).bold_value(), Some(true));
    assert_eq!(run(1).italic_value(), Some(true));
    assert!(run(2).is_underline());
    assert_eq!(run(3).strike_value(), Some(true));
    assert_eq!(run(4).double_strike_value(), Some(true));
    assert_eq!(run(5).all_caps_value(), Some(true));
    assert_eq!(run(6).small_caps_value(), Some(true));
    assert_eq!(run(7).hidden_value(), Some(true));
    // All caps is a display property: the stored text keeps its case.
    assert_eq!(run(5).text(), "caps");
    // No toggle leaks to a neighbour.
    assert_eq!(run(1).bold_value(), None);
    assert_eq!(run(0).italic_value(), None);
}

#[test]
fn colour_highlight_size_and_font_survive_a_save_and_unknown_highlights_are_refused() {
    let mut doc = Document::new();
    let mut paragraph = doc.add_paragraph("");
    let mut run = paragraph
        .add_run("styled")
        .color("C00000")
        .size(14.5)
        .font("Georgia");
    assert!(run.set_highlight_value(Some("yellow")));
    paragraph.add_run("shaded").highlight("FFFF00");
    let mut unknown = paragraph.add_run("unknown");
    assert!(!unknown.set_highlight_value(Some("chartreuse")));

    let doc = reopen(&mut doc);
    let paragraph = doc.paragraph(0).unwrap();
    let styled = paragraph.run(0).unwrap();
    assert_eq!(styled.color(), Some("C00000"));
    assert_eq!(styled.size(), Some(14.5));
    assert_eq!(styled.font_name(), Some("Georgia"));
    assert_eq!(styled.highlight_color(), Some("yellow"));
    // The `highlight` builder writes a shading fill, not a Word highlight.
    let shaded = paragraph.run(1).unwrap();
    assert_eq!(shaded.highlight_color(), None);
    assert_eq!(shaded.shading_fill(), Some("FFFF00"));
    assert_eq!(shaded.highlight().as_deref(), Some("FFFF00"));
    // A name Word does not know is refused, not written.
    assert_eq!(paragraph.run(2).unwrap().highlight(), None);
}

#[test]
fn superscript_subscript_and_underline_styles_survive_a_save() {
    let mut doc = Document::new();
    let mut paragraph = doc.add_paragraph("");
    paragraph.add_run("H");
    paragraph.add_run("2").subscript();
    paragraph.add_run("O x");
    paragraph.add_run("2").superscript();
    paragraph
        .add_run("double")
        .underline_style(UnderlineStyle::Double);
    paragraph
        .add_run("wave")
        .underline_style(UnderlineStyle::Wave);

    let doc = reopen(&mut doc);
    let paragraph = doc.paragraph(0).unwrap();
    assert_eq!(paragraph.text(), "H2O x2doublewave");
    assert_eq!(paragraph.run(1).unwrap().vert_align(), Some("subscript"));
    assert_eq!(paragraph.run(3).unwrap().vert_align(), Some("superscript"));
    assert_eq!(paragraph.run(0).unwrap().vert_align(), None);
    // Codes are the ones language bindings use: 3 double, 11 wave.
    assert_eq!(paragraph.run(4).unwrap().underline_code_value(), Some(3));
    assert_eq!(paragraph.run(5).unwrap().underline_code_value(), Some(11));
}

#[test]
fn heavy_and_long_underline_styles_are_read_and_kept() {
    // The heavy and long values of ST_Underline, with the WdUnderline code
    // bindings use.
    for (value, code) in [
        ("dottedHeavy", 20),
        ("dashedHeavy", 23),
        ("dashDotHeavy", 25),
        ("dashDotDotHeavy", 26),
        ("wavyHeavy", 27),
        ("dashLong", 39),
        ("wavyDouble", 43),
        ("dashLongHeavy", 55),
    ] {
        let mut doc = doc_with_body(&format!(
            r#"<w:p><w:r><w:rPr><w:u w:val="{value}"/></w:rPr><w:t>styled</w:t></w:r></w:p>"#
        ));
        let paragraph = doc.paragraph(0).unwrap();
        let run = paragraph.run(0).unwrap();
        assert!(run.is_underline(), "{value}");
        assert_eq!(run.underline_code_value(), Some(code), "{value}");
        assert!(doc.to_html_fragment().contains("<u>"), "{value} in HTML");
        let reopened = reopen(&mut doc);
        let xml = reopened.part_xml("word/document.xml").unwrap();
        assert!(
            xml.contains(&format!(r#"w:u w:val="{value}""#)),
            "{value}: {xml}"
        );
    }
    // Through the typed style.
    let mut doc = Document::new();
    doc.add_paragraph("")
        .add_run("double wave")
        .underline_style(UnderlineStyle::WavyDouble);
    let reopened = reopen(&mut doc);
    assert_eq!(
        reopened
            .paragraph(0)
            .unwrap()
            .run(0)
            .unwrap()
            .underline_code_value(),
        Some(43)
    );
    // And through the binding's code.
    let mut doc = Document::new();
    doc.add_paragraph("").add_run("long");
    doc.paragraph_mut(0)
        .unwrap()
        .run_mut(0)
        .unwrap()
        .set_underline_code_value(Some(39));
    let reopened = reopen(&mut doc);
    assert!(
        reopened
            .part_xml("word/document.xml")
            .unwrap()
            .contains(r#"w:u w:val="dashLong""#)
    );
}

// ---- Adding, editing, splitting and removing runs ----

#[test]
fn splitting_at_a_run_edge_or_outside_it_changes_nothing() {
    let mut doc = doc_with(&["abc"]);
    let before = doc.to_bytes().unwrap();
    // The edges give the boundary before and after the run.
    assert_eq!(doc.split_run(0, 0, 0).unwrap(), 0);
    assert_eq!(doc.split_run(0, 0, 3).unwrap(), 1);
    // Body index, run index and character offset each out of range.
    assert!(doc.split_run(1, 0, 1).is_err());
    assert!(doc.split_run(0, 1, 1).is_err());
    assert!(doc.split_run(0, 0, 4).is_err());
    assert_eq!(doc.to_bytes().unwrap(), before);
}

#[test]
fn removing_a_run_drops_only_its_text() {
    let mut doc = Document::new();
    let mut paragraph = doc.add_paragraph("");
    paragraph.add_run("keep ");
    paragraph.add_run("drop ").bold(true);
    paragraph.add_run("keep");

    doc.paragraph_mut(0).unwrap().remove_run(1).unwrap();
    assert!(doc.paragraph_mut(0).unwrap().remove_run(5).is_err());
    let doc = reopen(&mut doc);
    assert_eq!(run_texts(&doc, 0), ["keep ", "keep"]);
}

// ---- Breaks, tabs and whitespace ----

#[test]
fn paragraph_text_setter_turns_tabs_and_line_feeds_into_tab_and_break_items() {
    let mut doc = doc_with(&["old"]);
    doc.paragraph_mut(0).unwrap().set_text("a\tb\nc").unwrap();
    let doc = reopen(&mut doc);
    let paragraph = doc.paragraph(0).unwrap();
    assert_eq!(paragraph.run_count(), 1);
    assert_eq!(
        run_items(&paragraph, 0),
        ["text:a", "tab", "text:b", "break:Line", "text:c"]
    );
}

/// The body of `doc` once saved, between `w:body` and the section
/// properties, without revision-save ids or repeated `w:` bindings.
fn saved_body(doc: &mut Document) -> String {
    let bytes = doc.to_bytes().expect("document saves");
    let xml = String::from_utf8(package_parts(&bytes)["word/document.xml"].clone()).unwrap();
    let start = xml.find("<w:body>").expect("body start") + "<w:body>".len();
    let end = xml.find("<w:sectPr").expect("section properties");
    let mut body = xml[start..end].to_owned();
    while let Some(at) = body.find(" w:rsid") {
        let close = body[at + 1..].find('"').unwrap() + at + 1;
        let close = body[close + 1..].find('"').unwrap() + close + 2;
        body.replace_range(at..close, "");
    }
    body.replace(
        r#" xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#,
        "",
    )
}

/// Set the text of the paragraph `body` holds and return the saved body.
fn body_after_set_text(body: &str, text: &str) -> String {
    let mut doc = doc_with_body(body);
    doc.paragraph_mut(0).unwrap().set_text(text).unwrap();
    saved_body(&mut doc)
}

#[test]
fn paragraph_text_setter_keeps_an_empty_heading_bookmark_empty_with_its_attributes() {
    // A heading as Google Docs writes it: a table of contents bookmark from
    // before the paragraph to after its text, an empty `_heading` bookmark
    // at its start. A tab stop of the paragraph is not content.
    let body = body_after_set_text(
        concat!(
            r#"<w:bookmarkStart w:colFirst="0" w:colLast="0" w:name="_Toc1" w:id="1"/>"#,
            r#"<w:p><w:pPr><w:tabs><w:tab w:val="left" w:pos="720"/></w:tabs></w:pPr>"#,
            r#"<w:bookmarkStart w:colFirst="0" w:colLast="0" w:name="_heading=h.x" w:id="2"/>"#,
            r#"<w:bookmarkEnd w:id="2"/><w:r><w:t>Old heading</w:t></w:r><w:bookmarkEnd w:id="1"/>"#,
            r#"<w:r><w:rPr><w:rtl w:val="false"/></w:rPr></w:r></w:p>"#,
        ),
        "New heading",
    );
    assert_eq!(
        body,
        concat!(
            r#"<w:bookmarkStart w:colFirst="0" w:colLast="0" w:name="_Toc1" w:id="1"/>"#,
            r#"<w:p><w:pPr><w:tabs><w:tab w:val="left" w:pos="720"/></w:tabs></w:pPr>"#,
            r#"<w:bookmarkStart w:colFirst="0" w:colLast="0" w:name="_heading=h.x" w:id="2"/>"#,
            r#"<w:bookmarkEnd w:id="2"/><w:r><w:t>New heading</w:t></w:r><w:bookmarkEnd w:id="1"/></w:p>"#,
        )
    );
}

#[test]
fn paragraph_text_setter_keeps_an_empty_bookmark_after_the_text_when_it_was_not_at_the_start() {
    // Word's `_GoBack` between two runs, and an empty bookmark after the text.
    let body = body_after_set_text(
        concat!(
            r#"<w:p><w:r><w:t>one </w:t></w:r><w:bookmarkStart w:id="0" w:name="_GoBack"/>"#,
            r#"<w:bookmarkEnd w:id="0"/><w:r><w:t>two</w:t></w:r>"#,
            r#"<w:bookmarkStart w:id="5" w:name="tail"/><w:bookmarkEnd w:id="5"/></w:p>"#,
        ),
        "three",
    );
    assert_eq!(
        body,
        concat!(
            r#"<w:p><w:r><w:t>three</w:t></w:r><w:bookmarkStart w:id="0" w:name="_GoBack"/>"#,
            r#"<w:bookmarkEnd w:id="0"/><w:bookmarkStart w:id="5" w:name="tail"/>"#,
            r#"<w:bookmarkEnd w:id="5"/></w:p>"#,
        )
    );
}

#[test]
fn paragraph_text_setter_keeps_a_bookmark_that_only_touches_the_paragraph_edge_off_the_text() {
    // One range ends at the start of the paragraph, another starts after
    // its text; both continue in the neighbouring paragraphs. The one that
    // covers the text keeps covering it, with its own attributes.
    let mut doc = doc_with_body(concat!(
        r#"<w:p><w:r><w:t>before</w:t></w:r><w:bookmarkStart w:id="1" w:name="up"/></w:p>"#,
        r#"<w:p><w:bookmarkEnd w:id="1"/><w:bookmarkStart w:id="3" w:name="inner"/>"#,
        r#"<w:r><w:t>old</w:t></w:r><w:bookmarkEnd w:id="3" w:displacedByCustomXml="next"/>"#,
        r#"<w:bookmarkStart w:id="2" w:name="down"/></w:p>"#,
        r#"<w:p><w:r><w:t>after</w:t></w:r><w:bookmarkEnd w:id="2"/></w:p>"#,
    ));
    doc.paragraph_mut(1).unwrap().set_text("new").unwrap();
    let body = saved_body(&mut doc);
    assert!(
        body.contains(concat!(
            r#"<w:p><w:bookmarkEnd w:id="1"/><w:bookmarkStart w:id="3" w:name="inner"/>"#,
            r#"<w:r><w:t>new</w:t></w:r><w:bookmarkEnd w:id="3" w:displacedByCustomXml="next"/>"#,
            r#"<w:bookmarkStart w:id="2" w:name="down"/></w:p>"#,
        )),
        "{body}"
    );
}

#[test]
fn paragraph_text_setter_keeps_empty_comment_and_permission_ranges_empty() {
    // The paragraph's own attributes, as Word writes them, come first.
    let mut doc = doc_with_body(concat!(
        r#"<w:p w:rsidR="00AB12CD" w:rsidRDefault="00AB12CD"><w:permStart w:id="4" w:edGrp="everyone"/>"#,
        r#"<w:permEnd w:id="4"/><w:commentRangeStart w:id="7"/><w:commentRangeEnd w:id="7"/>"#,
        r#"<w:r><w:commentReference w:id="7"/></w:r><w:r><w:t>old</w:t></w:r></w:p>"#,
    ));
    doc.paragraph_mut(0).unwrap().set_text("new").unwrap();
    let body = saved_body(&mut doc);
    assert!(
        body.starts_with(concat!(
            r#"<w:p><w:permStart w:id="4" w:edGrp="everyone"/>"#,
            r#"<w:permEnd w:id="4"/><w:commentRangeStart w:id="7"/><w:commentRangeEnd w:id="7"/>"#,
            r#"<w:r><w:t>new</w:t></w:r><w:r><w:commentReference w:id="7"/></w:r></w:p>"#,
        )),
        "{body}"
    );
}

#[test]
fn paragraph_text_setter_lets_ranges_crossing_a_paragraph_without_content_take_in_the_new_text() {
    // The middle paragraph holds only the end of one range, the start of
    // another and a run without text.
    let mut doc = doc_with_body(concat!(
        r#"<w:p><w:r><w:t>before</w:t></w:r><w:bookmarkStart w:id="1" w:name="up"/></w:p>"#,
        r#"<w:p><w:bookmarkEnd w:id="1"/><w:bookmarkStart w:id="2" w:name="down"/>"#,
        r#"<w:r><w:rPr><w:b/></w:rPr></w:r></w:p>"#,
        r#"<w:p><w:r><w:t>after</w:t></w:r><w:bookmarkEnd w:id="2"/></w:p>"#,
    ));
    doc.paragraph_mut(1).unwrap().set_text("new").unwrap();
    let body = saved_body(&mut doc);
    assert!(
        body.contains(concat!(
            r#"<w:p><w:bookmarkStart w:id="2" w:name="down"/><w:r><w:t>new</w:t></w:r>"#,
            r#"<w:bookmarkEnd w:id="1"/></w:p>"#,
        )),
        "{body}"
    );
}

#[test]
fn paragraph_text_setter_keeps_a_range_around_runs_without_text_off_the_new_text() {
    // An empty bookmark around a run without text, one starting after the
    // text but before Google's trailing empty run, and an empty permission
    // range between two texts whose id is no 32-bit number.
    let mut doc = doc_with_body(concat!(
        r#"<w:p><w:bookmarkStart w:id="1" w:name="e"/><w:r><w:rPr/></w:r><w:bookmarkEnd w:id="1"/>"#,
        r#"<w:r><w:t>one</w:t></w:r><w:permStart w:id="3000000001" w:edGrp="everyone"/>"#,
        r#"<w:permEnd w:id="3000000001"/><w:r><w:t>two</w:t></w:r>"#,
        r#"<w:bookmarkStart w:id="2" w:name="d"/><w:r><w:rPr><w:rtl w:val="false"/></w:rPr></w:r></w:p>"#,
        r#"<w:p><w:r><w:t>next</w:t></w:r><w:bookmarkEnd w:id="2"/></w:p>"#,
    ));
    doc.paragraph_mut(0).unwrap().set_text("new").unwrap();
    let body = saved_body(&mut doc);
    assert!(
        body.starts_with(concat!(
            r#"<w:p><w:bookmarkStart w:id="1" w:name="e"/><w:bookmarkEnd w:id="1"/>"#,
            r#"<w:r><w:t>new</w:t></w:r><w:permStart w:id="3000000001" w:edGrp="everyone"/>"#,
            r#"<w:permEnd w:id="3000000001"/><w:bookmarkStart w:id="2" w:name="d"/></w:p>"#,
        )),
        "{body}"
    );
}

#[test]
fn paragraph_text_setter_with_empty_text_keeps_each_range_start_before_its_end() {
    // A comment around the text and an empty bookmark after it: with no new
    // run, both sides of the text share one place.
    let body = body_after_set_text(
        concat!(
            r#"<w:p><w:commentRangeStart w:id="3"/><w:r><w:t>a</w:t></w:r>"#,
            r#"<w:bookmarkStart w:id="1" w:name="g"/><w:bookmarkEnd w:id="1"/>"#,
            r#"<w:commentRangeEnd w:id="3"/><w:r><w:commentReference w:id="3"/></w:r></w:p>"#,
        ),
        "",
    );
    assert_eq!(
        body,
        concat!(
            r#"<w:p><w:commentRangeStart w:id="3"/><w:bookmarkStart w:id="1" w:name="g"/>"#,
            r#"<w:bookmarkEnd w:id="1"/><w:commentRangeEnd w:id="3"/>"#,
            r#"<w:r><w:commentReference w:id="3"/></w:r></w:p>"#,
        )
    );
}

#[test]
fn paragraph_text_setter_keeps_a_bookmark_of_a_text_box_once() {
    // A text box is written twice, as a DrawingML choice and its VML
    // fallback, each holding the bookmark.
    let text_box = text_box_run(
        1,
        r#"<w:p><w:bookmarkStart w:id="9" w:name="box"/><w:r><w:t>box</w:t></w:r><w:bookmarkEnd w:id="9"/></w:p>"#,
    );
    let body = body_after_set_text(
        &format!(r#"<w:p><w:r><w:t>old </w:t></w:r>{text_box}</w:p>"#),
        "new",
    );
    assert_eq!(
        body,
        concat!(
            r#"<w:p><w:bookmarkStart w:id="9" w:name="box"/><w:r><w:t>new</w:t></w:r>"#,
            r#"<w:bookmarkEnd w:id="9"/></w:p>"#,
        )
    );
}

#[test]
fn story_text_turns_a_windows_line_ending_into_one_break() {
    let mut doc = doc_with(&["old"]);
    let location = doc
        .story_items(&doc.stories().unwrap()[0])
        .unwrap()
        .into_iter()
        .next()
        .expect("the body paragraph")
        .location()
        .clone();
    doc.set_story_text(&location, "c\r\nd").unwrap();
    let doc = reopen(&mut doc);
    assert_eq!(
        texts(&doc),
        ["c\nd"],
        "as the paragraph text setter writes it"
    );
}

#[test]
fn counting_and_checked_replacement_see_non_breaking_hyphens_and_positional_tabs() {
    let mut doc =
        doc_with_body(r#"<w:p><w:r><w:t>co</w:t><w:noBreakHyphen/><w:t>op</w:t></w:r></w:p>"#);
    assert_eq!(doc.count_text("co-op").unwrap(), [(StoryKind::Body, 1)]);
    assert!(doc.count_text("coop").unwrap().is_empty());
    // "coop" is not in the document, so nothing is left out of reach.
    assert_eq!(
        doc.try_replace_all_checked(&[("coop", "X", None)], ReplaceOptions::default())
            .unwrap()
            .map(|report| report.counts),
        Ok(vec![0])
    );
    assert_eq!(
        doc.try_replace_all_checked(&[("co-op", "partner", None)], ReplaceOptions::default())
            .unwrap()
            .map(|report| report.counts),
        Ok(vec![1])
    );
    assert_eq!(texts(&doc), ["partner"]);
}

#[test]
fn a_footer_positional_tab_reads_as_a_tab_and_goes_with_a_new_text() {
    // Word's built-in footers put the page number after a right-aligned
    // positional tab.
    let mut doc = doc_with(&["body"]);
    doc.set_raw_footer_with_images(
        concat!(
            r#"<w:ftr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">"#,
            r#"<w:p><w:r><w:t>Confidential</w:t>"#,
            r#"<w:ptab w:relativeTo="margin" w:alignment="right" w:leader="none"/>"#,
            r#"<w:t>Page 1</w:t></w:r></w:p></w:ftr>"#,
        )
        .as_bytes()
        .to_vec(),
        &[],
        HdrFtrType::Default,
    );
    let footer = doc
        .stories()
        .unwrap()
        .into_iter()
        .find(|story| story.kind() == StoryKind::Footer)
        .expect("the footer is a story");
    let paragraph = doc
        .story_items(&footer)
        .unwrap()
        .into_iter()
        .find(|item| item.kind() == StoryItemKind::Paragraph)
        .expect("the footer has a paragraph");
    assert_eq!(
        paragraph.text().unwrap().as_deref(),
        Some("Confidential\tPage 1")
    );
    let location = paragraph.location().clone();
    assert_eq!(
        doc.count_text("Confidential\tPage").unwrap(),
        [(StoryKind::Footer, 1)]
    );
    doc.set_story_text(&location, "Draft").unwrap();
    let doc = reopen(&mut doc);
    let footer = doc
        .stories()
        .unwrap()
        .into_iter()
        .find(|story| story.kind() == StoryKind::Footer)
        .unwrap();
    let text = doc
        .story_items(&footer)
        .unwrap()
        .into_iter()
        .find(|item| item.kind() == StoryItemKind::Paragraph)
        .unwrap()
        .text()
        .unwrap();
    assert_eq!(text.as_deref(), Some("Draft"));
    let xml = doc
        .part_xml(footer.part_name().trim_start_matches('/'))
        .unwrap();
    assert!(
        !xml.contains("ptab"),
        "the tab goes with the old text: {xml}"
    );
}

#[test]
fn an_updated_field_result_drops_the_old_non_breaking_hyphen() {
    for body in [
        concat!(
            r#"<w:p><w:fldSimple w:instr=" DOCPROPERTY Title ">"#,
            r#"<w:r><w:t>co</w:t><w:noBreakHyphen/><w:t>op</w:t></w:r>"#,
            r#"</w:fldSimple></w:p>"#,
        ),
        concat!(
            r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
            r#"<w:r><w:instrText xml:space="preserve"> DOCPROPERTY Title </w:instrText></w:r>"#,
            r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r>"#,
            r#"<w:r><w:t>co</w:t><w:noBreakHyphen/><w:t>op</w:t></w:r>"#,
            r#"<w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
        ),
    ] {
        let mut doc = doc_with_body(body);
        assert_eq!(texts(&doc), ["co-op"]);
        doc.set_title("Partner");
        doc.update_fields(&FieldEvaluationContext::default())
            .unwrap();
        let doc = reopen(&mut doc);
        assert_eq!(texts(&doc), ["Partner"], "{body}");
    }
}

#[test]
fn a_paragraph_holding_a_non_breaking_hyphen_and_a_positional_tab_lays_out() {
    // The layout counts each as one character of the run text.
    let doc = doc_with_body(concat!(
        r#"<w:p><w:r><w:t>co</w:t><w:noBreakHyphen/><w:t>op</w:t>"#,
        r#"<w:ptab w:relativeTo="margin" w:alignment="right" w:leader="none"/>"#,
        r#"<w:t>page 2</w:t></w:r></w:p>"#,
    ));
    let result = doc.layout().expect("the document lays out");
    assert_eq!(result.layout.pages.len(), 1);
}

/// The text of each line of the first page, top to bottom.
fn first_page_lines(doc: &Document) -> Vec<String> {
    fn collect(elements: &[oxoffice_layout::PositionedElement], out: &mut Vec<(f64, String)>) {
        for element in elements {
            match element {
                oxoffice_layout::PositionedElement::MarkedContent { children, .. } => {
                    collect(children, out)
                }
                oxoffice_layout::PositionedElement::Text(run) => {
                    match out
                        .iter_mut()
                        .find(|(y, _)| (*y - run.origin.y).abs() < 1.0)
                    {
                        Some((_, line)) => line.push_str(&run.text),
                        None => out.push((run.origin.y, run.text.clone())),
                    }
                }
                _ => {}
            }
        }
    }
    let result = doc.layout_deterministic().expect("the document lays out");
    let mut lines = Vec::new();
    collect(&result.layout.pages[0].elements, &mut lines);
    lines.into_iter().map(|(_, line)| line).collect()
}

#[test]
fn a_word_wider_than_the_line_is_broken_where_it_overflows() {
    // Word breaks a word with no break opportunity at the character that
    // overflows the line, whether it is one run or split across several, and
    // when automatic hyphenation finds no point that fits the line.
    let word = "Pneumonoultramicroscopicsilicovolcanoconiosis".repeat(4);
    let long = format!("{}internationalization", "q".repeat(150));
    // A decomposed "é": its accent never starts a line.
    let accented = "e\u{301}".repeat(120);
    let very_long = word.repeat(12);
    let run = |text: &str| {
        format!(r#"<w:r><w:rPr><w:lang w:val="en-US"/></w:rPr><w:t>{text}</w:t></w:r>"#)
    };
    for (runs, text, hyphenate) in [
        (vec![run(&word)], &word, false),
        (
            vec![run(&word[..50]), run(&word[50..51]), run(&word[51..])],
            &word,
            false,
        ),
        (vec![run(&long)], &long, true),
        (vec![run(&accented)], &accented, false),
        // Many lines' worth: the rest is cut into line-wide pieces at once.
        (vec![run(&very_long)], &very_long, false),
    ] {
        let mut doc = doc_with_body(&format!("<w:p>{}</w:p>", runs.concat()));
        if hyphenate {
            doc.set_auto_hyphenation(true).unwrap();
        }
        let result = doc.layout_deterministic().expect("the document lays out");
        let page = &result.layout.pages[0];
        let mut ends = Vec::new();
        oxoffice_layout::walk(&page.elements, &mut |element, _| {
            if let oxoffice_layout::PositionedElement::Text(run) = element {
                ends.push(run.origin.x + run.advances.iter().sum::<f64>());
            }
        });
        // Letter paper and one-inch margins.
        assert_eq!(page.width, 612.0);
        assert!(ends.iter().all(|end| *end <= 540.01), "{ends:?}");
        let lines = first_page_lines(&doc);
        assert!(lines.len() > 1, "{lines:?}");
        assert!(
            lines.iter().all(|line| !line.starts_with('\u{301}')),
            "{lines:?}"
        );
        // A hyphen the hyphenation adds is not part of the word.
        assert_eq!(&lines.concat().replace('-', ""), text);
        // Where Word breaks the full-width word (checked in Word 16).
        if text == &word {
            assert!(lines[0].ends_with("coniosisPneum"), "{lines:?}");
            assert!(lines[1].starts_with("onoultramicroscopic"), "{lines:?}");
        }
    }
}

#[test]
fn a_word_wider_than_its_cell_or_line_is_broken_between_graphemes() {
    // In a one-inch cell Word breaks the word inside the cell, one run or two.
    let cell = |content: &str| {
        format!(
            concat!(
                r#"<w:tbl><w:tblPr><w:tblW w:w="1440" w:type="dxa"/><w:tblLayout w:type="fixed"/></w:tblPr>"#,
                r#"<w:tblGrid><w:gridCol w:w="1440"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcW w:w="1440" w:type="dxa"/>"#,
                r#"</w:tcPr><w:p>{}</w:p></w:tc></w:tr></w:tbl>"#
            ),
            content
        )
    };
    let run = |text: &str| format!(r#"<w:r><w:t>{text}</w:t></w:r>"#);
    for content in [
        run("Pneumonoultramicroscopic"),
        [run("Pneumonoultra"), run("microscopic")].concat(),
    ] {
        let doc = doc_with_body(&cell(&content));
        assert_eq!(first_page_lines(&doc), ["Pneumonoultra", "microscopic"]);
    }
    // Decomposed text shapes into fewer glyphs than characters, so the cut is
    // estimated from the mean advance: narrow letters first, wide ones after,
    // and the line still fills to the margin.
    let skewed = format!("e\u{301}{}{}", "i".repeat(300), "M".repeat(3000));
    let doc = doc_with_body(&format!("<w:p>{}</w:p>", run(&skewed)));
    let result = doc.layout_deterministic().expect("the document lays out");
    let mut first_line_end = 0.0_f64;
    oxoffice_layout::walk(&result.layout.pages[0].elements, &mut |element, _| {
        if let oxoffice_layout::PositionedElement::Text(run) = element
            && run.text.starts_with('e')
        {
            first_line_end = run.origin.x + run.advances.iter().sum::<f64>();
        }
    });
    assert!(
        first_line_end > 520.0,
        "the first line ends at {first_line_end}"
    );
    // A flag is two regional indicators: a line narrower than one flag holds
    // a whole flag, never one indicator,
    // whatever the width left.
    let flags = "\u{1F1EB}\u{1F1F7}".repeat(8);
    for right in (9100..9340).step_by(40) {
        let doc = doc_with_body(&format!(
            r#"<w:p><w:pPr><w:ind w:right="{right}"/></w:pPr>{}</w:p>"#,
            run(&flags)
        ));
        let lines = first_page_lines(&doc);
        assert!(lines.len() > 1, "{lines:?}");
        assert!(
            lines.iter().all(|line| line.chars().count() % 2 == 0),
            "{lines:?}"
        );
        assert_eq!(lines.concat(), flags);
    }
}

#[test]
fn a_field_marker_between_two_words_leaves_the_break_between_them() {
    // A bookmark a PAGEREF points at puts a zero-width marker where it
    // starts. It must not join the word after it to the space before it.
    let ends_on_first_word = (0..12).any(|width| {
        let filler = format!("{}{}", "word ".repeat(16), "i".repeat(width));
        let doc = doc_with_body(&format!(
            concat!(
                r#"<w:p><w:r><w:t xml:space="preserve">{} foo </w:t></w:r>"#,
                r#"<w:bookmarkStart w:id="1" w:name="_Ref1"/>"#,
                r#"<w:r><w:t xml:space="preserve">barbarbar and more words to wrap.</w:t></w:r>"#,
                r#"<w:bookmarkEnd w:id="1"/></w:p>"#,
                r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
                r#"<w:r><w:instrText xml:space="preserve"> PAGEREF _Ref1 </w:instrText></w:r>"#,
                r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r>"#,
                r#"<w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
            ),
            filler
        ));
        first_page_lines(&doc)
            .iter()
            .any(|line| line.trim_end().ends_with("foo"))
    });
    assert!(
        ends_on_first_word,
        "no line breaks between foo and the marker after it"
    );
}

// ---- Unicode ----

#[test]
fn right_to_left_and_east_asian_run_properties_survive_a_save() {
    let mut doc = Document::new();
    let mut paragraph = doc.add_paragraph("");
    let mut run = paragraph.add_run("مرحبا");
    run.set_rtl_value(Some(true));
    run.set_complex_script_value(Some(true));
    run.set_bold_cs_value(Some(true));
    run.set_size_cs_value(Some(16.0));
    run.set_language_bidi_value(Some("ar-SA"));
    run.set_slot_font(RunFontSlot::ComplexScript, Some("Arial"));
    let mut run = paragraph.add_run("東京 Tokyo");
    run.set_slot_font(RunFontSlot::Ascii, Some("Calibri"));
    run.set_slot_font(RunFontSlot::EastAsia, Some("MS Mincho"));
    run.set_language_east_asia_value(Some("ja-JP"));

    let doc = reopen(&mut doc);
    let paragraph = doc.paragraph(0).unwrap();
    let run = paragraph.run(0).unwrap();
    assert_eq!(run.text(), "مرحبا");
    assert_eq!(run.rtl_value(), Some(true));
    assert_eq!(run.complex_script_value(), Some(true));
    assert_eq!(run.bold_cs_value(), Some(true));
    assert_eq!(run.size_cs(), Some(16.0));
    assert_eq!(run.language_bidi(), Some("ar-SA"));
    assert_eq!(run.slot_font(RunFontSlot::ComplexScript), Some("Arial"));
    // The complex-script bold leaves the Latin bold alone.
    assert_eq!(run.bold_value(), None);

    let run = paragraph.run(1).unwrap();
    assert_eq!(run.text(), "東京 Tokyo");
    assert_eq!(run.slot_font(RunFontSlot::Ascii), Some("Calibri"));
    assert_eq!(run.slot_font(RunFontSlot::EastAsia), Some("MS Mincho"));
    assert_eq!(run.language_east_asia(), Some("ja-JP"));
}

// ---- Find and replace ----

#[test]
fn counted_replacement_runs_pairs_in_order_and_reports_each_count() {
    let mut doc = doc_with(&["cat and dog"]);
    let counts = doc
        .try_replace_all_expected(&[("cat", "dog", Some(1)), ("dog", "wolf", Some(2))])
        .unwrap()
        .unwrap();
    // The second pair sees the dog the first pair wrote.
    assert_eq!(counts, [1, 2]);
    assert_eq!(texts(&doc), ["wolf and wolf"]);
    assert_eq!(
        doc.try_replace_all_expected(&[]).unwrap().unwrap(),
        Vec::<usize>::new()
    );
}

#[test]
fn counted_replacement_changes_nothing_when_a_count_is_wrong() {
    let mut doc = doc_with(&["{{a}} {{b}} {{b}}"]);
    let before = doc.to_bytes().unwrap();
    let mismatch = doc
        .try_replace_all_expected(&[("{{a}}", "A", Some(1)), ("{{b}}", "B", Some(1))])
        .unwrap()
        .unwrap_err();
    assert_eq!(
        mismatch,
        ReplacementCountMismatch {
            index: 1,
            placeholder: "{{b}}".to_owned(),
            expected: 1,
            found: 2,
            unreached: 0,
            near_misses: Vec::new(),
        }
    );
    // The first pair matched, and is not applied either.
    assert_eq!(texts(&doc), ["{{a}} {{b}} {{b}}"]);
    assert_eq!(doc.to_bytes().unwrap(), before);
}

#[test]
fn regex_replacement_supports_capture_groups_and_refuses_a_bad_pattern() {
    let mut doc = doc_with(&["Due 2026-11-21 and 2027-01-05."]);
    assert_eq!(
        doc.replace_regex(r"(\d{4})-(\d{2})-(\d{2})", "$3/$2/$1")
            .unwrap(),
        2
    );
    assert_eq!(texts(&doc), ["Due 21/11/2026 and 05/01/2027."]);

    let before = doc.to_bytes().unwrap();
    let error = doc.replace_regex("(", "x").unwrap_err();
    assert!(error.to_string().contains("invalid regex"), "{error}");
    assert_eq!(doc.to_bytes().unwrap(), before);
}

#[test]
fn a_replacement_holding_a_break_or_a_tab_writes_them_as_items() {
    let mut doc =
        doc_with_body(r#"<w:p><w:r><w:t>Main St</w:t><w:br/><w:t>Paris</w:t></w:r></w:p>"#);
    assert_eq!(
        doc.replace_text("Main St\nParis", "Main St\nLyon").unwrap(),
        1
    );
    assert_eq!(doc.replace_text("Lyon", "Lyon\t69001").unwrap(), 1);
    let doc = reopen(&mut doc);
    assert_eq!(texts(&doc), ["Main St\nLyon\t69001"]);
    let xml = doc.part_xml("word/document.xml").unwrap();
    assert!(
        xml.contains("<w:t>Main St</w:t><w:br/><w:t>Lyon</w:t><w:tab/><w:t>69001</w:t>"),
        "a break and a tab as Word draws them: {xml}"
    );
}

/// A body with `<w:br {attributes}/>` in a run, in the result of a simple
/// field and in the result of a complex field, after a paragraph to edit.
fn doc_with_breaks(attributes: &str) -> Document {
    doc_with_body(&format!(
        concat!(
            r#"<w:p><w:r><w:t>Edit me</w:t></w:r></w:p>"#,
            r#"<w:p><w:r><w:t>before</w:t><w:br {a}/><w:t>after</w:t></w:r></w:p>"#,
            r#"<w:p><w:fldSimple w:instr=" DOCPROPERTY Title ">"#,
            r#"<w:r><w:t>simple</w:t><w:br {a}/><w:t>result</w:t></w:r>"#,
            r#"</w:fldSimple></w:p>"#,
            r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
            r#"<w:r><w:instrText xml:space="preserve"> DOCPROPERTY Title </w:instrText></w:r>"#,
            r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r>"#,
            r#"<w:r><w:t>complex</w:t><w:br {a}/><w:t>result</w:t></w:r>"#,
            r#"<w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
        ),
        a = attributes
    ))
}

/// The kind and clear of every `w:br` of `xml`, defaults filled in: a break
/// without a type is a line break, one without a clear clears nothing.
fn break_kinds_and_clears(xml: &str) -> Vec<(String, String)> {
    xml.match_indices("<w:br")
        .map(|(start, _)| {
            let tag = &xml[start..start + xml[start..].find('>').unwrap()];
            let attribute = |name: &str, default: &str| {
                tag.find(&format!(" w:{name}=\""))
                    .map(|at| {
                        let value = &tag[at + name.len() + 5..];
                        value[..value.find('"').unwrap()].to_owned()
                    })
                    .unwrap_or_else(|| default.to_owned())
            };
            (
                attribute("type", "textWrapping"),
                attribute("clear", "none"),
            )
        })
        .collect()
}

#[test]
fn a_break_keeps_where_its_text_restarts_through_an_edit_and_a_reopen() {
    // `w:clear` says where the text after the break restarts beside a
    // float. A page or column break keeps it too: the file had it.
    for (attributes, kind, clear) in [
        (
            r#"w:type="textWrapping" w:clear="all""#,
            "textWrapping",
            "all",
        ),
        (r#"w:clear="left""#, "textWrapping", "left"),
        (
            r#"w:clear="right" w:type="textWrapping""#,
            "textWrapping",
            "right",
        ),
        (r#"w:type="page" w:clear="all""#, "page", "all"),
        (r#"w:type="column" w:clear="left""#, "column", "left"),
    ] {
        // An edit of another paragraph, and an edit of the text around the
        // breaks the search reaches.
        let mut doc = doc_with_breaks(attributes);
        doc.paragraph_mut(0).unwrap().add_run(", edited");
        doc.paragraph_mut(3).unwrap().add_run(", edited");
        for (from, to) in [("before", "Before"), ("simple", "Simple")] {
            assert_eq!(
                doc.replace_text(from, to).unwrap(),
                1,
                "{attributes}: {from}"
            );
        }
        let doc = reopen(&mut doc);
        let xml = doc.part_xml("word/document.xml").unwrap();
        assert_eq!(
            break_kinds_and_clears(&xml),
            vec![(kind.to_owned(), clear.to_owned()); 3],
            "{attributes}: the run and both field results keep the break: {xml}"
        );
        // The edited run and simple field result are written from the
        // model, in Word's spelling; the complex field result keeps its
        // source bytes, even when its paragraph is edited.
        let written = format!(r#"<w:br w:type="{kind}" w:clear="{clear}"/>"#);
        for text in ["Before", "Simple"] {
            let expected = format!("<w:t>{text}</w:t>{written}");
            assert!(xml.contains(&expected), "{attributes}: {expected}: {xml}");
        }
        let source = format!("<w:t>complex</w:t><w:br {attributes}/>");
        assert!(xml.contains(&source), "{attributes}: {source}: {xml}");
    }
}

// ---- Producer files ----

// ---- Hyperlinks as text ----

#[test]
fn a_hyperlink_run_reads_back_its_text_and_url() {
    let mut doc = doc_with(&["See "]);
    doc.append_hyperlink("the docs", "https://example.com/docs?a=1&b=2");
    doc.last_paragraph_mut().unwrap().add_run(" for more.");

    let doc = reopen(&mut doc);
    assert_eq!(texts(&doc), ["See the docs for more."]);
    let links = doc.links();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].text, "the docs");
    assert_eq!(
        links[0].url.as_deref(),
        Some("https://example.com/docs?a=1&b=2")
    );
    let paragraph = doc.paragraph(0).unwrap();
    let link = paragraph
        .items()
        .find_map(|item| match item {
            ParagraphItemRef::Hyperlink(link) => Some(link),
            _ => None,
        })
        .expect("a hyperlink item");
    assert_eq!(link.text(), "the docs");
    let rel_id = link.relationship_id().expect("an external link");
    assert_eq!(
        doc.hyperlink_url(rel_id).as_deref(),
        Some("https://example.com/docs?a=1&b=2")
    );
}

#[test]
fn splitting_a_hyperlink_run_keeps_both_halves_in_the_link() {
    let mut doc = Document::new();
    doc.append_hyperlink("click here", "https://example.com/");
    doc.split_run(0, 0, 5).unwrap();

    let doc = reopen(&mut doc);
    assert_eq!(run_texts(&doc, 0), ["click", " here"]);
    let links = doc.links();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].text, "click here");
}

#[test]
fn removing_a_hyperlink_keeps_its_text_as_plain_text() {
    let mut doc = doc_with(&["Go "]);
    doc.append_hyperlink("home", "https://example.com/");
    let body = doc
        .stories()
        .unwrap()
        .into_iter()
        .find(|story| story.kind() == StoryKind::Body)
        .expect("a body story");
    doc.remove_hyperlink(&body, 0).unwrap();

    let doc = reopen(&mut doc);
    assert!(doc.links().is_empty());
    assert_eq!(texts(&doc), ["Go home"]);
    // Word's Remove Hyperlink also drops the Hyperlink character style.
    assert_eq!(doc.paragraph(0).unwrap().run(1).unwrap().style_id(), None);
}

#[test]
fn replace_all_rewrites_a_placeholder_found_only_in_a_text_box_fallback() {
    // Word writes a text box twice; replacement rewrites the VML copy in
    // mc:Fallback without counting it, so nothing is counted here.
    let body = r#"<w:p><w:r><mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:v="urn:schemas-microsoft-com:vml"><mc:Choice Requires="wps"><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="914400" cy="914400"/><wp:docPr id="80" name="Text Box 80"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:cNvSpPr txBox="1"/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="914400"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></wps:spPr><wps:txbx><w:txbxContent><w:p><w:r><w:t>plain box</w:t></w:r></w:p></w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:inline></w:drawing></mc:Choice><mc:Fallback><w:pict><v:shape id="tb80"><v:textbox><w:txbxContent><w:p><w:r><w:t>{name} box</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict></mc:Fallback></mc:AlternateContent></w:r></w:p>"#;
    let mut doc = doc_with_body(body);
    let replaced = doc
        .replace_all(&HashMap::from([("{name}", "Bob"), ("other", "x")]))
        .unwrap();
    assert_eq!(replaced, 0, "the fallback copy is not counted");
    let bytes = doc.to_bytes().unwrap();
    let package = oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(bytes)).unwrap();
    let main = String::from_utf8(package.get_part("/word/document.xml").unwrap().to_vec()).unwrap();
    assert!(main.contains("Bob box"), "the fallback copy is rewritten");
    assert!(
        !main
            .chars()
            .any(|c| ('\u{100000}'..='\u{10FFFD}').contains(&c)),
        "no private marker is left"
    );
}

// ---- Find and isolate a span ----

fn runs_text(doc: &Document, index: usize, runs: std::ops::Range<usize>) -> String {
    let paragraph = doc.paragraph(index).unwrap();
    runs.map(|run| paragraph.run(run).unwrap().text()).collect()
}

#[test]
fn isolating_an_empty_or_outside_span_is_refused_and_changes_nothing() {
    let mut doc = doc_with(&["alpha beta"]);
    let before = doc.to_bytes().unwrap();
    for (start, end) in [(3, 3), (5, 40), (40, 41)] {
        assert!(
            doc.paragraph_mut(0)
                .unwrap()
                .isolate_span(oxoffice_docx::TextSpan { start, end })
                .is_err(),
            "{start}..{end}"
        );
    }
    assert_eq!(doc.to_bytes().unwrap(), before);
}

#[test]
fn isolate_span_keeps_the_insertion_and_the_control_around_their_runs() {
    let body = r#"<w:p><w:r><w:t xml:space="preserve">say AC</w:t></w:r><w:ins w:id="1" w:author="a" w:date="2026-01-01T00:00:00Z"><w:r><w:t xml:space="preserve">ME now</w:t></w:r></w:ins></w:p><w:p><w:r><w:t xml:space="preserve">say AC</w:t></w:r><w:sdt><w:sdtPr><w:tag w:val="probe"/></w:sdtPr><w:sdtContent><w:r><w:t xml:space="preserve">ME now</w:t></w:r></w:sdtContent></w:sdt></w:p>"#;
    let mut doc = doc_with_body(body);
    for index in [0, 1] {
        let span = doc.paragraph(index).unwrap().find_text("ACME", 0).unwrap();
        doc.paragraph_mut(index)
            .unwrap()
            .isolate_span(span)
            .unwrap();
    }
    let doc = reopen(&mut doc);
    let insertions = doc
        .story_revisions()
        .unwrap()
        .iter()
        .map(|revision| revision.text().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(insertions, ["ME now"], "one insertion, all its text");
    let controls = doc
        .content_controls()
        .iter()
        .map(|control| control.text())
        .collect::<Vec<_>>();
    assert_eq!(controls, ["ME now"], "one control, all its text");
}

#[test]
fn a_match_refused_at_a_tab_does_not_hide_the_next_one() {
    let doc = doc_with_body(r#"<w:p><w:r><w:t>a</w:t><w:tab/><w:t>aa</w:t></w:r></w:p>"#);
    let paragraph = doc.paragraph(0).unwrap();
    assert_eq!(
        paragraph
            .find_text("aa", 0)
            .map(|span| (span.start, span.end)),
        Some((1, 3))
    );
    assert_eq!(paragraph.find_text("aa", 1), None);
}

#[test]
fn isolate_span_does_not_split_off_what_shows_nothing() {
    let body = r#"<w:p><w:r><w:lastRenderedPageBreak/><w:t>John</w:t></w:r><w:r><w:t xml:space="preserve"> and </w:t></w:r><w:r><w:pict><v:rect xmlns:v="urn:schemas-microsoft-com:vml" style="width:10pt;height:10pt"/></w:pict><w:t>Ann</w:t></w:r></w:p>"#;
    let mut doc = doc_with_body(body);
    let john = doc.paragraph(0).unwrap().find_text("John", 0).unwrap();
    let runs = doc.paragraph_mut(0).unwrap().isolate_span(john).unwrap();
    assert_eq!(runs, 0..1, "the page break mark stays in the run");
    let ann = doc.paragraph(0).unwrap().find_text("Ann", 0).unwrap();
    let runs = doc.paragraph_mut(0).unwrap().isolate_span(ann).unwrap();
    assert_eq!(runs, 3..4, "the picture goes to a run of its own");
    assert_eq!(runs_text(&doc, 0, runs), "Ann");
    let doc = reopen(&mut doc);
    assert_eq!(doc.paragraph(0).unwrap().run_count(), 4);
    assert_eq!(doc.paragraph(0).unwrap().text(), "John and Ann");
}

/// The saved XML of the body run whose text element reads exactly `text`.
fn saved_run_holding(doc: &mut Document, text: &str) -> String {
    let bytes = doc.to_bytes().unwrap();
    let package = oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(bytes)).unwrap();
    let main = String::from_utf8(package.get_part("/word/document.xml").unwrap().to_vec()).unwrap();
    let at = main
        .find(&format!(">{text}</w:t>"))
        .unwrap_or_else(|| panic!("no text element {text:?}"));
    let start = main[..at]
        .rfind("<w:r>")
        .or(main[..at].rfind("<w:r "))
        .unwrap();
    let end = at + main[at..].find("</w:r>").unwrap();
    main[start..end].to_owned()
}

#[test]
fn isolate_span_leaves_a_picture_between_texts_or_ending_its_run_outside() {
    let pict = r#"<w:pict><v:rect xmlns:v="urn:schemas-microsoft-com:vml" style="width:10pt;height:10pt"/></w:pict>"#;
    let body = format!(
        "<w:p><w:r><w:t>left</w:t>{pict}<w:t>right</w:t></w:r></w:p>\
         <w:p><w:r><w:t>Ann</w:t>{pict}</w:r></w:p>\
         <w:p><w:r><w:rPr><w:i/></w:rPr><w:t>Name:</w:t><w:tab/>{pict}<w:t>John</w:t></w:r></w:p>"
    );
    let mut doc = doc_with_body(&body);
    for (index, word, runs_after) in [(0, "right", 2), (1, "Ann", 2), (2, "John", 2)] {
        let span = doc.paragraph(index).unwrap().find_text(word, 0).unwrap();
        let runs = doc
            .paragraph_mut(index)
            .unwrap()
            .isolate_span(span)
            .unwrap();
        assert_eq!(runs.len(), 1, "{word}");
        assert_eq!(runs_text(&doc, index, runs), word, "{word}");
        assert_eq!(
            doc.paragraph(index).unwrap().run_count(),
            runs_after,
            "{word}: the picture is in the other run"
        );
        assert!(
            !saved_run_holding(&mut doc, word).contains("w:pict"),
            "{word}: the picture is outside the span's run"
        );
    }
    // Each picture is kept once, where it was among the texts.
    let bytes = doc.to_bytes().unwrap();
    let package = oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(bytes)).unwrap();
    let main = String::from_utf8(package.get_part("/word/document.xml").unwrap().to_vec()).unwrap();
    let order = [
        "left", "w:pict", "right", "Ann", "w:pict", "Name:", "w:tab", "w:pict", "John",
    ];
    let mut from = 0;
    for mark in order {
        let at = main[from..]
            .find(mark)
            .unwrap_or_else(|| panic!("{mark} after byte {from}"));
        from += at + mark.len();
    }
    assert_eq!(main.matches("<w:pict>").count(), 3);
    let doc = reopen(&mut doc);
    assert_eq!(texts(&doc), ["leftright", "Ann", "Name:\tJohn"]);
    assert_eq!(
        doc.paragraph(2).unwrap().run(1).unwrap().italic_value(),
        Some(true),
        "the span's run keeps the run properties"
    );
}

#[test]
fn run_measures_written_with_a_unit_open() {
    // Character spacing and fitText are twips; size, kerning and position
    // half-points. Each takes a universal measure in Transitional.
    let doc = crate::support::doc_with_body(concat!(
        r#"<w:p><w:r><w:rPr><w:spacing w:val="1pt"/><w:kern w:val="8pt"/><w:position w:val="-1pt"/>"#,
        r#"<w:sz w:val="12pt"/><w:fitText w:val="1in" w:id="5"/></w:rPr><w:t>Measured</w:t></w:r></w:p>"#,
    ));
    let paragraph = doc.paragraph(0).unwrap();
    let run = paragraph.run(0).unwrap();
    assert_eq!(run.size(), Some(12.0));
    assert_eq!(run.character_spacing().map(|twips| twips.0), Some(20));
    assert_eq!(run.position(), Some(-2));
    assert_eq!(run.kern(), Some(8.0));
    assert_eq!(run.fit_text().map(|fit| fit.val.0), Some(1440));

    // A text scale written as a percent opens too.
    let doc = crate::support::doc_with_body(
        r#"<w:p><w:r><w:rPr><w:w w:val="150%"/></w:rPr><w:t>Wide</w:t></w:r></w:p>"#,
    );
    assert_eq!(doc.paragraph(0).unwrap().text(), "Wide");
}

/// A phonetic guide as Word writes it, inside a run that carries an rsid and
/// its own properties, between two runs of text.
const RUBY_IN_A_RUN: &str = concat!(
    r#"<w:p><w:r><w:t xml:space="preserve">Before </w:t></w:r>"#,
    r#"<w:r w:rsidR="00AB12CD"><w:rPr><w:b/></w:rPr><w:ruby><w:rubyPr><w:hps w:val="10"/>"#,
    r#"<w:lid w:val="ja-JP"/></w:rubyPr><w:rt><w:r><w:t>ぐらうんど</w:t></w:r></w:rt>"#,
    r#"<w:rubyBase><w:r><w:t>Ground</w:t></w:r></w:rubyBase></w:ruby></w:r>"#,
    r#"<w:r><w:t xml:space="preserve"> after</w:t></w:r></w:p>"#,
);

#[test]
fn a_ruby_in_a_run_with_the_empty_properties_libreoffice_writes_reads_as_a_guide() {
    for properties in ["<w:rPr></w:rPr>", "<w:rPr/>", ""] {
        let body = RUBY_IN_A_RUN.replace(
            "<w:rPr><w:b/></w:rPr><w:ruby>",
            &format!("{properties}<w:ruby>"),
        );
        let mut doc = crate::support::doc_with_body(&body);
        assert!(doc.paragraph(0).unwrap().ruby(0).is_some(), "{properties}");
        let doc = reopen(&mut doc);
        assert_eq!(
            doc.paragraph(0).unwrap().text(),
            "Before Ground after",
            "{properties}"
        );
    }
}

#[test]
fn a_ruby_run_whose_attribute_holds_a_greater_than_sign_keeps_its_properties() {
    let body = RUBY_IN_A_RUN.replace(
        r#"w:rsidR="00AB12CD""#,
        r#"w:rsidR="00AB12CD" w:rsidRPr="a>b""#,
    );
    let doc = crate::support::doc_with_body(&body);
    let ruby = doc
        .paragraph(0)
        .unwrap()
        .ruby(0)
        .cloned()
        .expect("the guide is read");
    let run = ruby.run.expect("the guide remembers its run");
    assert_eq!(run.attributes[1], ("rsidRPr".to_owned(), "a>b".to_owned()));
    assert_eq!(run.properties.and_then(|rpr| rpr.bold), Some(true));
}

#[test]
fn an_inserted_ruby_in_a_run_is_the_content_of_its_insertion() {
    let body = RUBY_IN_A_RUN
        .replace(
            r#"<w:r w:rsidR="00AB12CD">"#,
            r#"<w:ins w:id="7" w:author="A" w:date="2026-11-23T00:00:00Z"><w:r w:rsidR="00AB12CD">"#,
        )
        .replace("</w:ruby></w:r>", "</w:ruby></w:r></w:ins>");
    let mut doc = crate::support::doc_with_body(&body);
    let revisions = doc.story_revisions().unwrap();
    assert_eq!(revisions.len(), 1);
    assert_eq!(revisions[0].text(), "Ground");
    assert_eq!(doc.accept_all().unwrap(), 1);
    let doc = reopen(&mut doc);
    assert_eq!(doc.paragraph(0).unwrap().text(), "Before Ground after");
    let xml = doc.part_xml("word/document.xml").unwrap();
    assert!(xml.contains("<w:ruby>") && !xml.contains("w:ins"), "{xml}");
}

#[test]
fn a_run_holding_a_ruby_and_text_stays_a_run() {
    let body = RUBY_IN_A_RUN.replace(
        r#"<w:rPr><w:b/></w:rPr><w:ruby>"#,
        r#"<w:rPr><w:b/></w:rPr><w:t>x</w:t><w:ruby>"#,
    );
    let doc = crate::support::doc_with_body(&body);
    let paragraph = doc.paragraph(0).unwrap();
    assert!(paragraph.ruby(0).is_none());
    assert_eq!(paragraph.text(), "Before x after");
}

#[test]
fn run_measures_with_a_unit_pass_the_checked_paragraph_route() {
    let mut doc = doc_with(&["Old"]);
    let location = doc.paragraph_story_location(0).unwrap().unwrap();
    let paragraph = |size: &str| {
        format!(
            r#"<w:p xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:r><w:rPr><w:sz w:val="{size}"/></w:rPr><w:t>New</w:t></w:r></w:p>"#
        )
    };
    assert!(
        doc.replace_paragraph_xml(&location, &paragraph("-1pt"))
            .is_err()
    );
    doc.replace_paragraph_xml(&location, &paragraph("12pt"))
        .unwrap();
    assert_eq!(doc.paragraph(0).unwrap().run(0).unwrap().size(), Some(12.0));
}

#[test]
fn a_raw_carriage_return_in_saved_text_reads_as_a_line_feed_everywhere() {
    // A part written with Windows line ends holds a raw CR LF inside w:t,
    // which every XML reader reads as one line feed; a CR written as a
    // reference stays one.
    let doc = doc_with_body(concat!(
        "<w:p><w:r><w:t>one\r\ntwo\rthree&#13;four</w:t></w:r></w:p>",
        r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
        "<w:r><w:instrText xml:space=\"preserve\"> REF a\r\nb </w:instrText></w:r>",
        r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>r</w:t></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
    ));
    let expected = "one\ntwo\nthree\rfour";
    assert_eq!(texts(&doc)[0], expected);
    let story = doc.story_paragraphs().unwrap();
    assert_eq!(story[0].text, expected);
    let mut instruction = None;
    for run in doc.paragraphs()[1].runs() {
        for item in run.items() {
            if let RunItemRef::Field(field) = item {
                instruction = Some(field.instruction().to_owned());
            }
        }
    }
    assert_eq!(instruction.as_deref().map(str::trim), Some("REF a\nb"));
}

#[test]
fn an_infallible_setter_drops_a_character_xml_cannot_carry_and_the_document_saves() {
    let bad = "a\u{7}b\u{FFFE}";
    let mut doc = doc_with(&["first"]);
    doc.add_paragraph(bad);
    doc.insert_paragraph(0, bad);
    doc.add_bullet_list_item(bad, 0);
    doc.add_numbered_list_item(bad, 0);
    doc.set_header(bad);
    doc.set_footer(bad);
    doc.set_first_page_header(bad);
    doc.set_first_page_footer(bad);
    doc.append_hyperlink(bad, "https://example.org/\u{7}");
    let relationship = doc.add_hyperlink_relationship("https://example.com/\u{7}");
    let footnote = doc.add_footnote(bad);
    doc.set_title(bad);
    doc.set_author(bad);
    doc.set_subject(bad);
    doc.set_keywords(bad);
    {
        let mut paragraph = doc.paragraph_mut(1).unwrap();
        paragraph.add_ruby(bad, bad);
        paragraph.add_run_inheriting_mark(bad);
        paragraph.add_hyperlink(bad, &relationship);
        paragraph.add_internal_hyperlink(bad, bad, Some(bad));
        paragraph.set_style(bad);
        paragraph.set_shading_pattern(bad, bad, bad);
        paragraph.set_border_all(oxoffice_docx::BorderStyle::Single, 4, bad);
        paragraph.set_border_bottom_with_space(oxoffice_docx::BorderStyle::Single, 4, 2, bad);
        paragraph.set_border_value(
            oxoffice_docx::ParagraphBorderEdge::Left,
            Some((oxoffice_docx::BorderStyle::Single, 4, bad)),
        );
        paragraph.mark().set_font_value(Some(bad));
        paragraph.mark().set_color_value(Some(bad));
        let mut run = paragraph.add_run(bad);
        run.add_text(bad);
        run.add_symbol('\u{7}');
        run.add_symbol_char(bad, 0xF020);
        run.set_font(bad);
        run.set_slot_font(RunFontSlot::ComplexScript, Some(bad));
        run.set_shading_value(Some(bad));
        run.add_picture(
            bad,
            oxoffice_docx::Length::pt(10.0),
            oxoffice_docx::Length::pt(10.0),
        );
        run.set_slot_theme_font(RunFontSlot::EastAsia, Some(bad));
        run.set_font_hint(Some(bad));
        run.set_language(bad);
        run.set_language_east_asia_value(Some(bad));
        run.set_language_bidi_value(Some(bad));
        run.set_color(bad);
        run.set_color_theme(Some(bad), None, None);
        run.set_highlight(bad);
        run.set_style(bad);
    }
    doc.paragraph_mut(2)
        .unwrap()
        .run_mut(0)
        .unwrap()
        .set_text(bad);
    {
        let mut table = doc.add_table(1, 1);
        table.set_style(bad);
        table.set_borders(oxoffice_docx::BorderStyle::Single, 4, bad);
        let mut cell = table.cell(0, 0).unwrap();
        cell.set_text(bad);
        cell.add_paragraph(bad);
        cell.set_shading(bad);
        cell.add_picture(
            bad,
            oxoffice_docx::Length::pt(10.0),
            oxoffice_docx::Length::pt(10.0),
        );
    }
    {
        let mut paragraph = doc.paragraph_mut(3).unwrap();
        paragraph.set_shading(bad);
        paragraph.set_shading_fill_value(Some(bad));
    }
    doc.section_mut(0).unwrap().set_text_direction(bad);
    assert_eq!(doc.replace_text("first", bad).unwrap(), 1);
    assert!(doc.replace_all(&HashMap::from([("ab", bad)])).unwrap() > 0);

    let saved = doc.to_bytes().expect("the document saves");
    let doc = Document::from_bytes(&saved).unwrap();
    assert_eq!(texts(&doc)[0], "ab");
    assert_eq!(doc.paragraph(2).unwrap().run(0).unwrap().text(), "ab");
    assert_eq!(doc.header_text().as_deref(), Some("ab"));
    assert!(
        doc.footnotes()
            .iter()
            .any(|(id, text)| *id == footnote && text.trim() == "ab")
    );
    assert_eq!(doc.title(), Some("ab"));
    assert_eq!(doc.tables()[0].cell(0, 0).unwrap().text(), "ab\nab\n");
}

#[test]
fn a_checked_setter_refuses_a_character_xml_cannot_carry_and_changes_nothing() {
    let bad = "a\u{7}b";
    let mut doc = doc_with(&["first"]);
    doc.add_table(1, 1);
    let body = doc
        .stories()
        .unwrap()
        .into_iter()
        .find(|story| story.kind() == StoryKind::Body)
        .unwrap();
    let before = doc.to_bytes().unwrap();
    let refusals = [
        doc.paragraph_mut(0).unwrap().set_text(bad).err(),
        doc.paragraph_mut(0)
            .unwrap()
            .add_hyperlink_with_tooltip(bad, "rId1", None)
            .err(),
        doc.table_mut(0).unwrap().set_caption(Some(bad)).err(),
        doc.table_mut(0).unwrap().set_description(Some(bad)).err(),
        doc.set_text_watermark(bad).err(),
        doc.add_style(oxoffice_docx::StyleBuilder::paragraph("Bad", bad))
            .err(),
        doc.add_style(oxoffice_docx::StyleBuilder::paragraph(bad, "Bad"))
            .err(),
        doc.add_style(oxoffice_docx::StyleBuilder::paragraph("Font", "Font").font(bad))
            .err(),
        doc.set_style(oxoffice_docx::StyleBuilder::paragraph("Normal", "Normal").font(bad))
            .err(),
        doc.add_hyperlink_to_story(&body, bad, "https://example.org/")
            .err(),
        doc.add_hyperlink_to_story(&body, "link", "https://example.org/\u{7}")
            .err(),
        doc.add_numbering_definition(&[oxoffice_docx::ListLevel::decimal().level_text(bad)])
            .err(),
    ];
    for (index, refusal) in refusals.into_iter().enumerate() {
        let message = refusal
            .unwrap_or_else(|| panic!("setter {index} accepts U+0007"))
            .to_string();
        assert!(message.contains("U+0007"), "setter {index}: {message}");
    }
    let font = doc
        .add_style(oxoffice_docx::StyleBuilder::paragraph("Font", "Font").font(bad))
        .unwrap_err()
        .to_string();
    assert!(
        font.contains("style Font") && font.contains("w:rFonts/@w:ascii"),
        "the refusal names the value: {font}"
    );
    assert_eq!(doc.to_bytes().unwrap(), before);
}

#[test]
fn a_header_image_background_drops_a_character_xml_cannot_carry() {
    const PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let mut doc = doc_with(&["body"]);
    doc.set_header_image_with_background(
        PNG,
        "logo.png",
        oxoffice_docx::Length::pt(10.0),
        oxoffice_docx::Length::pt(10.0),
        "00\u{7}0000",
    );
    doc.to_bytes().expect("the document saves");
}

#[test]
fn an_unmodelled_empty_element_keeps_its_end_tag_through_a_save_and_an_edit() {
    let kept = r#"<x:k xmlns:x="urn:oxoffice:test"></x:k>"#;
    let page = "<w:lastRenderedPageBreak></w:lastRenderedPageBreak>";
    let plain = "<w:p><w:r><w:t>Alpha</w:t></w:r></w:p>";
    // The first paragraph, what the settings part gains, the part to read.
    let places = [
        (
            format!("<w:p><w:r><w:t>Alpha</w:t>{kept}</w:r></w:p>"),
            "",
            "document",
            kept,
        ),
        (
            format!("<w:p><w:r><w:rPr>{kept}</w:rPr><w:t>Alpha</w:t></w:r></w:p>"),
            "",
            "document",
            kept,
        ),
        (
            format!("<w:p><w:pPr>{kept}</w:pPr><w:r><w:t>Alpha</w:t></w:r></w:p>"),
            "",
            "document",
            kept,
        ),
        (format!("{plain}{kept}"), "", "document", kept),
        (
            format!("<w:p><w:r><w:t>Alpha</w:t>{page}<w:t>beta</w:t></w:r></w:p>"),
            "",
            "document",
            page,
        ),
        (plain.to_owned(), kept, "settings", kept),
    ];
    // A save, an edit of the other paragraph, of its own, of the settings,
    // and a Flat OPC round trip.
    type Edit = fn(&mut Document);
    let edits: [(&str, Edit); 5] = [
        ("save", |_| {}),
        ("other", |doc| {
            assert_eq!(doc.replace_text("Omega", "Edited").unwrap(), 1)
        }),
        ("own", |doc| {
            assert_eq!(doc.replace_text("Alpha", "Edited").unwrap(), 1)
        }),
        ("settings", |doc| doc.set_track_revisions(true).unwrap()),
        ("flat", |doc| {
            *doc = Document::from_flat_opc_bytes(&doc.to_flat_opc_bytes().unwrap()).unwrap();
        }),
    ];
    for (paragraph, settings, part, element) in &places {
        let body = format!("{paragraph}<w:p><w:r><w:t>Omega</w:t></w:r></w:p>");
        let parts = oxoffice_xml_test::package_parts(&docx_with_body(&body)).unwrap();
        let parts = parts.into_iter().map(|(name, data)| {
            let data = match name.as_str() {
                "word/settings.xml" => String::from_utf8(data)
                    .unwrap()
                    .replace("</w:settings>", &format!("{settings}</w:settings>"))
                    .into_bytes(),
                _ => data,
            };
            (name, data)
        });
        let bytes = oxoffice_xml_test::write_package(&parts.collect::<Vec<_>>());
        for (label, edit) in &edits {
            let mut doc = Document::from_bytes(&bytes).unwrap();
            edit(&mut doc);
            let xml = doc.part_xml(&format!("word/{part}.xml")).unwrap();
            assert!(
                xml.contains(element),
                "{paragraph} {settings} {label}: {xml}"
            );
        }
    }
}

/// ACME once in a plain paragraph, then cut by the edge of a content control.
const ACME_CUT_BY_A_CONTROL: &str = r#"<w:p><w:r><w:t>ACME plain</w:t></w:r></w:p><w:p><w:r><w:t>AC</w:t></w:r><w:sdt><w:sdtContent><w:r><w:t>ME control</w:t></w:r></w:sdtContent></w:sdt></w:p>"#;

#[test]
fn a_match_across_the_edge_of_a_content_control_is_refused_and_nothing_changes() {
    let refusals =
        |name: &str, refused: oxoffice_docx::Result<usize>, doc: &Document, text: &str| {
            let error = refused.expect_err(name).to_string();
            assert!(
                error.contains("ACME") && error.contains("content control"),
                "{name}: {error}"
            );
            assert_eq!(doc.text(), text, "{name}: the document is unchanged");
        };
    let mut doc = doc_with_body(ACME_CUT_BY_A_CONTROL);
    let text = doc.text();
    let refused = doc.try_replace_text("ACME", "Globex");
    refusals("try_replace_text", refused, &doc, &text);
    let refused = doc.replace_all(&HashMap::from([("ACME", "Globex")]));
    refusals("replace_all", refused, &doc, &text);
    let refused = doc.replace_all_regex(&[("AC.E".to_owned(), "Globex".to_owned())]);
    refusals("replace_all_regex", refused, &doc, &text);
    let refused = doc.replace_regex("AC.E", "Globex");
    refusals("replace_regex", refused, &doc, &text);

    let pairs = [("none", "x", Some(0)), ("ACME", "Globex", None)];
    let error = doc
        .try_replace_all_expected(&pairs)
        .expect_err("a straddling match is refused")
        .to_string();
    assert!(error.starts_with("pair 2: "), "{error}");
    let error = doc
        .try_replace_all_regex_expected(&[("none", "x", Some(0)), ("AC.E", "Globex", None)])
        .expect_err("a straddling match is refused")
        .to_string();
    assert!(error.starts_with("pair 2: "), "{error}");
    assert_eq!(doc.text(), text);
}

#[test]
fn replace_text_refuses_a_match_across_the_edge_of_a_content_control() {
    let mut doc = doc_with_body(ACME_CUT_BY_A_CONTROL);
    let text = doc.text();
    let error = doc
        .replace_text("ACME", "Globex")
        .expect_err("a straddling match is refused")
        .to_string();
    assert!(
        error.contains("ACME") && error.contains("content control"),
        "{error}"
    );
    assert_eq!(doc.text(), text, "the plain match is not replaced either");
}

#[test]
fn a_scoped_replacement_refuses_a_match_across_the_edge_of_a_content_control() {
    let mut doc = doc_with_body(ACME_CUT_BY_A_CONTROL);
    let text = doc.text();
    let cut = doc
        .story_paragraphs()
        .unwrap()
        .into_iter()
        .find(|paragraph| paragraph.text == "ACME control")
        .expect("the paragraph the control cuts");
    for expected in [None, Some(1)] {
        let error = doc
            .try_replace_text_at(&cut.location, "ACME", "Globex", expected)
            .expect_err("a straddling match is refused")
            .to_string();
        assert!(
            error.starts_with("the match \"ACME\"") && error.contains("content control"),
            "{expected:?}: {error}"
        );
        assert_eq!(doc.text(), text, "{expected:?}: the document is unchanged");
    }
    let owned = Document::from_bytes(&doc.to_bytes().unwrap()).unwrap();
    let Err(error) = owned.try_replace_text_at_owned(&cut.location, "ACME", "Globex", None) else {
        panic!("the owned route refuses it too");
    };
    assert!(error.to_string().contains("content control"), "{error}");
}

/// A complex field `instruction` whose result reads `result`, as Word writes
/// it: begin, instruction, separate, result runs, end.
fn complex_field(instruction: &str, result: &str) -> String {
    format!(
        concat!(
            r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
            r#"<w:r><w:instrText xml:space="preserve"> {instruction} </w:instrText></w:r>"#,
            r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r>"#,
            r#"<w:r><w:t xml:space="preserve">{result}</w:t></w:r>"#,
            r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
        ),
        instruction = instruction,
        result = result,
    )
}

#[test]
fn a_match_across_the_edge_of_a_complex_field_is_refused_on_every_route() {
    // ACME once in a plain paragraph, then cut by the start of a PAGE field
    // whose result reads "ME x".
    let body = format!(
        r#"<w:p><w:r><w:t>ACME plain</w:t></w:r></w:p><w:p><w:r><w:t>AC</w:t></w:r>{}</w:p>"#,
        complex_field("PAGE", "ME x")
    );
    let mut doc = doc_with_body(&body);
    assert_eq!(texts(&doc), ["ACME plain", "ACME x"]);
    let text = doc.text();
    let refused = |name: &str, error: String, doc: &Document| {
        assert!(
            error.contains("\"ACME\"") && error.contains("edge of a field"),
            "{name}: {error}"
        );
        assert_eq!(doc.text(), text, "{name}: the document is unchanged");
    };
    let error = doc.try_replace_text("ACME", "Globex").unwrap_err();
    refused("try_replace_text", error.to_string(), &doc);
    let error = doc.replace_text("ACME", "Globex").unwrap_err();
    refused("replace_text", error.to_string(), &doc);
    let error = doc
        .replace_all(&HashMap::from([("ACME", "Globex")]))
        .unwrap_err();
    refused("replace_all", error.to_string(), &doc);
    let error = doc
        .replace_all_regex(&[("AC.E".to_owned(), "Globex".to_owned())])
        .unwrap_err();
    refused("replace_all_regex", error.to_string(), &doc);
    let error = doc
        .try_replace_all_regex_expected(&[("none", "x", Some(0)), ("AC.E", "Globex", None)])
        .unwrap_err()
        .to_string();
    assert!(error.starts_with("pair 2: "), "{error}");
    refused("try_replace_all_regex_expected", error, &doc);
    let cut = doc
        .story_paragraphs()
        .unwrap()
        .into_iter()
        .find(|paragraph| paragraph.text == "ACME x")
        .expect("the paragraph the field cuts");
    let error = doc
        .try_replace_text_at(&cut.location, "ACME", "Globex", None)
        .unwrap_err();
    refused("try_replace_text_at", error.to_string(), &doc);
}

#[test]
fn a_match_in_the_result_of_a_complex_field_is_refused_as_a_field_result() {
    let body = format!(
        r#"<w:p><w:r><w:t xml:space="preserve">Page </w:t></w:r>{}<w:r><w:t xml:space="preserve"> of </w:t></w:r>{}</w:p>"#,
        complex_field("PAGE", "1"),
        complex_field("NUMPAGES", "3")
    );
    let mut doc = doc_with_body(&body);
    assert_eq!(texts(&doc), ["Page 1 of 3"]);
    let text = doc.text();
    let error = doc
        .try_replace_text("Page 1 of 3", "Page 2 of 3")
        .unwrap_err()
        .to_string();
    assert!(error.contains("edge of a field"), "{error}");
    let error = doc.try_replace_text("3", "4").unwrap_err().to_string();
    assert!(
        error.starts_with(
            "the match \"3\" in the paragraph \"Page 1 of 3\" is the result of a field"
        ) && error.contains("a field's result is the field's own, which Word may compute again"),
        "{error}"
    );
    let error = doc.replace_regex(r"\d", "N").unwrap_err().to_string();
    assert!(error.contains("is the result of a field"), "{error}");
    assert_eq!(doc.text(), text, "the document is unchanged");
    // The text around the fields is still replaced.
    assert_eq!(doc.try_replace_text("Page", "Sheet").unwrap(), 1);
    assert_eq!(texts(&doc), ["Sheet 1 of 3"]);
}

#[test]
fn a_field_without_a_result_does_not_cut_a_match_and_a_hidden_result_does_not_join_one() {
    // An index entry has no result: the word it sits in is still replaced.
    let mut doc = doc_with_body(concat!(
        r#"<w:p><w:r><w:t>Intro</w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
        r#"<w:r><w:instrText xml:space="preserve"> XE "intro" </w:instrText></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:t>duction</w:t></w:r></w:p>"#,
    ));
    assert_eq!(doc.try_replace_text("Introduction", "Preface").unwrap(), 1);
    assert_eq!(texts(&doc), ["Preface"]);
    // "BC" is not in the text a reader sees, "ABXCD": it is not matched
    // across the field's result.
    let mut doc = doc_with_body(&format!(
        r#"<w:p><w:r><w:t>AB</w:t></w:r>{}<w:r><w:t>CD</w:t></w:r></w:p>"#,
        complex_field("PAGE", "X")
    ));
    assert_eq!(texts(&doc), ["ABXCD"]);
    assert_eq!(doc.try_replace_text("BC", "Z").unwrap(), 0);
    assert_eq!(texts(&doc), ["ABXCD"]);
}

/// One entry of a table of contents as Word writes it: the heading's text
/// and a tab in a hyperlink to its bookmark, with the PAGEREF of its page
/// number inside the hyperlink too.
fn word_toc_entry(heading: &str, page: &str) -> String {
    format!(
        concat!(
            r#"<w:hyperlink w:anchor="_Toc{heading}" w:history="1">"#,
            r#"<w:r><w:rPr><w:rStyle w:val="Hyperlink"/><w:noProof/></w:rPr><w:t>{heading}</w:t></w:r>"#,
            r#"<w:r><w:rPr><w:noProof/><w:webHidden/></w:rPr><w:tab/></w:r>"#,
            r#"<w:r><w:rPr><w:noProof/><w:webHidden/></w:rPr><w:fldChar w:fldCharType="begin"/></w:r>"#,
            r#"<w:r><w:rPr><w:noProof/><w:webHidden/></w:rPr><w:instrText xml:space="preserve"> PAGEREF _Toc{heading} \h </w:instrText></w:r>"#,
            r#"<w:r><w:rPr><w:noProof/><w:webHidden/></w:rPr></w:r>"#,
            r#"<w:r><w:rPr><w:noProof/><w:webHidden/></w:rPr><w:fldChar w:fldCharType="separate"/></w:r>"#,
            r#"<w:r><w:rPr><w:noProof/><w:webHidden/></w:rPr><w:t>{page}</w:t></w:r>"#,
            r#"<w:r><w:rPr><w:noProof/><w:webHidden/></w:rPr><w:fldChar w:fldCharType="end"/></w:r>"#,
            r#"</w:hyperlink>"#,
        ),
        heading = heading,
        page = page,
    )
}

/// A table of contents as Word writes it, in its "Table of Contents" block
/// control: the TOC field opens in the first entry's paragraph and ends in
/// a paragraph of its own, so the model holds no `Field` for it, nor for the
/// PAGEREF of the first entry. Then the two headings, and "Version 1".
fn word_toc_document() -> Document {
    let entry = |heading: &str, page: &str, field_start: &str| {
        format!(
            r#"<w:p><w:pPr><w:pStyle w:val="TOC1"/><w:tabs><w:tab w:val="right" w:leader="dot" w:pos="9350"/></w:tabs></w:pPr>{field_start}{}</w:p>"#,
            word_toc_entry(heading, page)
        )
    };
    let toc_start = concat!(
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
        r#"<w:r><w:instrText xml:space="preserve"> TOC \o "1-3" \h \z \u </w:instrText></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r>"#,
    );
    let heading = |id: usize, text: &str| {
        format!(
            r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:bookmarkStart w:id="{id}" w:name="_Toc{text}"/><w:r><w:t>{text}</w:t></w:r><w:bookmarkEnd w:id="{id}"/></w:p>"#
        )
    };
    doc_with_body(&format!(
        concat!(
            r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="Table of Contents"/><w:docPartUnique/></w:docPartObj></w:sdtPr><w:sdtContent>"#,
            r#"<w:p><w:pPr><w:pStyle w:val="TOCHeading"/></w:pPr><w:r><w:t>Contents</w:t></w:r></w:p>"#,
            "{}{}",
            r#"<w:p><w:r><w:rPr><w:b/><w:noProof/></w:rPr><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
            r#"</w:sdtContent></w:sdt>"#,
            "{}{}",
            r#"<w:p><w:r><w:t>Version 1</w:t></w:r></w:p>"#,
        ),
        entry("Intro", "3", toc_start),
        entry("Methods", "5", ""),
        heading(1, "Intro"),
        heading(2, "Methods"),
    ))
}

#[test]
fn the_page_numbers_of_a_table_of_contents_as_word_writes_it_are_field_results() {
    use oxoffice_docx::ReplacementRefusal;
    let doc = word_toc_document();
    let before = texts(&doc);
    assert_eq!(
        before,
        [
            "Contents",
            "Intro\t3",
            "Methods\t5",
            "",
            "Intro",
            "Methods",
            "Version 1"
        ]
    );
    // Refused by default, both page numbers named, the first entry's first.
    for regex in [r"\d+", r"\d"] {
        let mut doc = word_toc_document();
        match doc
            .try_replace_all_regex_checked(&[(regex, "N", None)], ReplaceOptions::default())
            .unwrap()
        {
            Err(ReplacementRefusal::Uneditable(uneditable)) => {
                let named = uneditable
                    .matches
                    .iter()
                    .map(|left| (left.text.as_str(), left.paragraph.as_str()))
                    .collect::<Vec<_>>();
                assert_eq!(named, [("3", "Intro\t3"), ("5", "Methods\t5")]);
            }
            other => panic!("{regex}: {other:?}"),
        }
        assert_eq!(texts(&doc), before, "{regex}: the document is unchanged");
        let error = doc.replace_regex(regex, "N").unwrap_err().to_string();
        assert!(
            error.starts_with(
                "the match \"3\" in the paragraph \"Intro\t3\" is the result of a field"
            ),
            "{error}"
        );
        assert_eq!(texts(&doc), before);
    }
    let mut doc = word_toc_document();
    assert!(matches!(
        doc.try_replace_all_checked(&[("3", "three", None)], ReplaceOptions::default())
            .unwrap(),
        Err(ReplacementRefusal::Unreached(_))
    ));
    assert_eq!(texts(&doc), before);
    // Allowed: every page number is left and named, and nothing else in the
    // table of contents is edited.
    let allowed = ReplaceOptions {
        allow_unreached: true,
    };
    let mut doc = word_toc_document();
    let report = doc
        .try_replace_all_regex_checked(&[(r"\d+", "N", None)], allowed)
        .unwrap()
        .unwrap();
    assert_eq!(report.counts, [1]);
    let left = report
        .left
        .iter()
        .map(|left| (left.index, left.text.as_str(), left.paragraph.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(left, [(0, "3", "Intro\t3"), (0, "5", "Methods\t5")]);
    let mut after = before.clone();
    after[6] = "Version N".into();
    assert_eq!(texts(&doc), after);
    let mut doc = word_toc_document();
    let report = doc
        .try_replace_all_checked(&[("3", "three", None)], allowed)
        .unwrap()
        .unwrap();
    assert_eq!(report.counts, [0]);
    assert_eq!(report.left.len(), 1, "{:?}", report.left);
    assert_eq!(texts(&doc), before);
    // The entries are copies of the headings: replaced with them.
    let mut doc = word_toc_document();
    assert_eq!(doc.try_replace_text("Intro", "Introduction").unwrap(), 2);
    assert_eq!(texts(&doc)[1], "Introduction\t3");
    assert_eq!(texts(&doc)[4], "Introduction");
    let mut doc = word_toc_document();
    let report = doc
        .try_replace_all_regex_checked(&[("Meth(ods)", "Way$1", None)], ReplaceOptions::default())
        .unwrap()
        .unwrap();
    assert_eq!(report.counts, [2]);
    assert_eq!(texts(&doc)[2], "Wayods\t5");
}

#[test]
fn a_match_across_the_edge_of_a_field_left_open_at_the_end_of_its_paragraph_is_refused() {
    // "See " before the TOC field, "Intro" its first entry: "See Intro"
    // would move the entry out of the field.
    let mut doc = doc_with_body(&format!(
        concat!(
            r#"<w:p><w:r><w:t xml:space="preserve">See </w:t></w:r>"#,
            r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
            r#"<w:r><w:instrText xml:space="preserve"> TOC \o "1-3" \h </w:instrText></w:r>"#,
            r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r>{}</w:p>"#,
            r#"<w:p><w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:t xml:space="preserve"> after</w:t></w:r></w:p>"#,
        ),
        word_toc_entry("Intro", "3"),
    ));
    let before = texts(&doc);
    assert_eq!(before, ["See Intro\t3", " after"]);
    let error = doc
        .try_replace_text("See Intro", "X")
        .unwrap_err()
        .to_string();
    assert!(
        error.starts_with("the match \"See Intro\" in the paragraph \"See Intro\t3\" runs across the edge of a field"),
        "{error}"
    );
    let error = doc.replace_regex("e+ I", "X").unwrap_err().to_string();
    assert!(error.contains("runs across the edge of a field"), "{error}");
    assert_eq!(texts(&doc), before);
    // Inside the entry, and after the field's end, text is replaced.
    assert_eq!(doc.try_replace_text("Intro", "Start").unwrap(), 1);
    assert_eq!(doc.try_replace_text("after", "later").unwrap(), 1);
    assert_eq!(texts(&doc), ["See Start\t3", " later"]);
}

/// "See " and a REF whose result, "ACME said", runs over three paragraphs:
/// "ACME said", "ACME again" in a paragraph with no field mark, and "ACME
/// last" before the field's end.
#[test]
fn a_cell_inside_the_result_of_a_field_that_spans_a_table_is_a_field_result() {
    // A REF opened before a table and ended after it: its result holds the
    // table, as a DATABASE field's does.
    let body = concat!(
        r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
        r#"<w:r><w:instrText xml:space="preserve"> REF quote \h </w:instrText></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>See</w:t></w:r></w:p>"#,
        r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr>"#,
        r#"<w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc>"#,
        r#"<w:tcPr><w:tcW w:w="4000" w:type="dxa"/></w:tcPr>"#,
        r#"<w:p><w:r><w:t>ACME in a cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
        r#"<w:p><w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
        r#"<w:r><w:t xml:space="preserve"> and ACME</w:t></w:r></w:p>"#,
    );
    let mut doc = doc_with_body(body);
    let before = doc.to_bytes().unwrap();
    for tracked in [false, true] {
        let changes = oxoffice_docx::TrackedChanges::new(
            "Rev",
            oxoffice_docx::RevisionDate::At("2026-11-27T10:00:00Z"),
        )
        .unwrap();
        if tracked {
            doc.start_tracked_changes(&changes).unwrap();
        }
        let error = match doc.try_replace_text_in_cell((0, 0, 0), None, "ACME", "Globex", None) {
            Ok(found) => panic!("tracked {tracked}: the cell is in the REF's result: {found:?}"),
            Err(error) => error.to_string(),
        };
        assert!(
            error.starts_with(
                "the match \"ACME\" in the paragraph \"ACME in a cell\" is the result of a field"
            ),
            "tracked {tracked}: {error}"
        );
        // The in-place cell route Python takes.
        let error = match doc.replace_cell_text_in_block(0, (0, 0), "ACME", "Globex", None) {
            Ok(found) => panic!("tracked {tracked}: in place: {found:?}"),
            Err(error) => error.to_string(),
        };
        assert!(
            error.contains("is the result of a field"),
            "tracked {tracked}: {error}"
        );
        if tracked {
            doc.stop_tracked_changes();
        }
        assert_eq!(doc.to_bytes().unwrap(), before, "tracked {tracked}");
    }
}

const REF_OVER_PARAGRAPHS: &str = concat!(
    r#"<w:p><w:r><w:t xml:space="preserve">See </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
    r#"<w:r><w:instrText xml:space="preserve"> REF quote \h </w:instrText></w:r>"#,
    r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>ACME said</w:t></w:r></w:p>"#,
    r#"<w:p><w:r><w:t>ACME again</w:t></w:r></w:p>"#,
    r#"<w:p><w:r><w:t>ACME last</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
    r#"<w:r><w:t xml:space="preserve"> and ACME</w:t></w:r></w:p>"#,
);

#[test]
fn thousands_of_fields_never_closed_leave_a_replacement_fast_and_right() {
    // A broken or hostile file: a table of contents opens, then every
    // paragraph opens fields it never closes, thousands in all, so the text
    // after them is a field's code. The walks carry the open fields over
    // every paragraph. (The cost per open field is checked in the oxml
    // crate, without the whole-document checks of a debug build.)
    const PARAGRAPHS: usize = 750;
    const BEGINS_PER_PARAGRAPH: usize = 4;
    let begins = r#"<w:fldChar w:fldCharType="begin"/>"#.repeat(BEGINS_PER_PARAGRAPH);
    let mut body = String::from(concat!(
        r#"<w:p><w:r><w:t>Plain</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/>"#,
        r#"<w:instrText xml:space="preserve"> TOC \o "1-3" </w:instrText>"#,
        r#"<w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>Contents</w:t></w:r></w:p>"#,
    ));
    body.push_str(
        &format!(r#"<w:p><w:r>{begins}</w:r><w:r><w:t>Entry</w:t></w:r></w:p>"#).repeat(PARAGRAPHS),
    );
    let mut doc = doc_with_body(&body);
    let started = std::time::Instant::now();
    let report = doc
        .try_replace_all_checked(
            &[
                ("Contents", "Index", None),
                ("Plain", "Clear", None),
                ("Entry", "Item", None),
            ],
            ReplaceOptions {
                allow_unreached: true,
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(report.counts, [1, 1, 0]);
    assert_eq!(report.left.len(), PARAGRAPHS);
    assert!(report.left.iter().all(|left| left.in_field_result()));
    let last = doc
        .story_paragraphs()
        .unwrap()
        .into_iter()
        .last()
        .expect("the last paragraph");
    let error = doc
        .try_replace_text_at(&last.location, "Entry", "Item", None)
        .unwrap_err()
        .to_string();
    assert!(error.contains("is the result of a field"), "{error}");
    let elapsed = started.elapsed();
    let texts = texts(&doc);
    assert_eq!(texts[..2], ["Clear", "Index"]);
    assert!(texts[2..].iter().all(|text| text == "Entry"));
    assert!(elapsed.as_secs() < 60, "{elapsed:?}");
}

#[test]
fn the_result_of_a_field_that_spans_paragraphs_is_a_field_result_on_every_route() {
    use oxoffice_docx::ReplacementRefusal;
    let mut doc = doc_with_body(REF_OVER_PARAGRAPHS);
    let before = texts(&doc);
    assert_eq!(
        before,
        ["See ACME said", "ACME again", "ACME last and ACME"]
    );
    let error = doc
        .try_replace_text("ACME", "Globex")
        .unwrap_err()
        .to_string();
    assert!(
        error.starts_with(
            "the match \"ACME\" in the paragraph \"See ACME said\" is the result of a field"
        ) && error.contains("(and 2 more)"),
        "{error}"
    );
    let error = doc.replace_regex("AC.E", "Globex").unwrap_err().to_string();
    assert!(error.contains("is the result of a field"), "{error}");
    assert_eq!(texts(&doc), before);
    // A scoped replacement in the paragraph without a field mark knows it
    // is in the field's result, owned or not.
    let middle = doc
        .story_paragraphs()
        .unwrap()
        .into_iter()
        .find(|paragraph| paragraph.text == "ACME again")
        .expect("the middle paragraph");
    let error = doc
        .try_replace_text_at(&middle.location, "ACME", "Globex", None)
        .unwrap_err()
        .to_string();
    assert!(
        error.starts_with(
            "the match \"ACME\" in the paragraph \"ACME again\" is the result of a field"
        ),
        "{error}"
    );
    let owned = Document::from_bytes(&doc.to_bytes().unwrap()).unwrap();
    let Err(error) = owned.try_replace_text_at_owned(&middle.location, "ACME", "Globex", None)
    else {
        panic!("the owned route refuses it too");
    };
    assert!(
        error.to_string().contains("is the result of a field"),
        "{error}"
    );
    // Tracked, under a session.
    let changes = oxoffice_docx::TrackedChanges::new(
        "Rev",
        oxoffice_docx::RevisionDate::At("2026-11-27T10:00:00Z"),
    )
    .unwrap();
    let mut session = doc.track_changes(&changes);
    let error = session
        .try_replace_text_at(&middle.location, "ACME", "Globex", None)
        .expect_err("the middle paragraph is in the REF's result")
        .to_string();
    assert!(error.contains("is the result of a field"), "{error}");
    assert!(session.revision_ids().is_empty());
    drop(session);
    assert_eq!(texts(&doc), before);
    // Allowed: the three in the result are left and named, the one after the
    // field's end is replaced.
    let report = doc
        .try_replace_all_regex_checked(
            &[("ACME", "Globex", None)],
            ReplaceOptions {
                allow_unreached: true,
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(report.counts, [1]);
    let left = report
        .left
        .iter()
        .map(|left| left.paragraph.as_str())
        .collect::<Vec<_>>();
    assert_eq!(left, ["See ACME said", "ACME again", "ACME last and ACME"]);
    assert_eq!(
        texts(&doc),
        ["See ACME said", "ACME again", "ACME last and Globex"]
    );
    // The literal batch refuses what it leaves.
    let mut doc = doc_with_body(REF_OVER_PARAGRAPHS);
    assert!(matches!(
        doc.try_replace_all_checked(&[("ACME", "Globex", None)], ReplaceOptions::default())
            .unwrap(),
        Err(ReplacementRefusal::Unreached(_))
    ));
    assert_eq!(texts(&doc), before);
}

/// A body as Word writes it, its identifiers on every paragraph and run, a
/// bookmark and proofing marks: a REF whose begin, code and separator a
/// tracked insertion holds, whose result runs over a plain paragraph and a
/// table to its end, and a paragraph after the field.
const REF_BEGUN_IN_AN_INSERTION: &str = concat!(
    r#"<w:p w:rsidR="00A1B2C3" w:rsidRDefault="00A1B2C3">"#,
    r#"<w:r w:rsidR="00A1B2C3"><w:t xml:space="preserve">See </w:t></w:r>"#,
    r#"<w:ins w:id="1" w:author="Ann" w:date="2026-11-27T09:00:00Z">"#,
    r#"<w:r w:rsidR="00D4E5F6"><w:fldChar w:fldCharType="begin"/></w:r>"#,
    r#"<w:r w:rsidR="00D4E5F6"><w:instrText xml:space="preserve"> REF quote \h </w:instrText></w:r>"#,
    r#"<w:r w:rsidR="00D4E5F6"><w:fldChar w:fldCharType="separate"/></w:r>"#,
    r#"<w:r w:rsidR="00D4E5F6"><w:t>ACME said</w:t></w:r></w:ins></w:p>"#,
    r#"<w:p w:rsidR="00A1B2C3" w:rsidRDefault="00A1B2C3"><w:bookmarkStart w:id="0" w:name="_bm"/>"#,
    r#"<w:proofErr w:type="spellStart"/><w:r w:rsidR="00A1B2C3"><w:t>ACME again</w:t></w:r>"#,
    r#"<w:proofErr w:type="spellEnd"/><w:bookmarkEnd w:id="0"/></w:p>"#,
    r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr>"#,
    r#"<w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr w:rsidR="00A1B2C3"><w:tc>"#,
    r#"<w:tcPr><w:tcW w:w="4000" w:type="dxa"/></w:tcPr><w:p w:rsidR="00A1B2C3" w:rsidRDefault="00A1B2C3">"#,
    r#"<w:r w:rsidR="00A1B2C3"><w:t>ACME in a cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
    r#"<w:p w:rsidR="00A1B2C3" w:rsidRDefault="00A1B2C3"><w:r w:rsidR="00A1B2C3"><w:t>ACME last</w:t></w:r>"#,
    r#"<w:r w:rsidR="00A1B2C3"><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
    r#"<w:p w:rsidR="00A1B2C3" w:rsidRDefault="00A1B2C3"><w:r w:rsidR="00A1B2C3"><w:t>ACME after</w:t></w:r></w:p>"#,
);

#[test]
fn a_field_begun_in_a_tracked_insertion_holds_the_paragraphs_after_it_on_every_scoped_route() {
    // The scoped routes read the paragraphs before their target with a
    // cheap look before each walk: the look must see the marks inside the
    // insertion, among Word's identifiers.
    let mut doc = doc_with_body(REF_BEGUN_IN_AN_INSERTION);
    let before = doc.to_bytes().unwrap();
    let paragraphs = doc.story_paragraphs().unwrap();
    let location = |text: &str| {
        paragraphs
            .iter()
            .find(|paragraph| paragraph.text == text)
            .unwrap_or_else(|| panic!("the paragraph {text:?}"))
            .location
            .clone()
    };
    let middle = location("ACME again");
    let after = location("ACME after");
    let in_place = doc
        .direct_body_item_location(1)
        .unwrap()
        .expect("the middle paragraph has a location");
    let block = oxoffice_docx::ControlBlock {
        slot: 1,
        owner_index: 0,
        item_index: 0,
    };
    let changes = oxoffice_docx::TrackedChanges::new(
        "Rev",
        oxoffice_docx::RevisionDate::At("2026-11-27T10:00:00Z"),
    )
    .unwrap();
    for tracked in [false, true] {
        if tracked {
            doc.start_tracked_changes(&changes).unwrap();
        }
        let error = doc
            .try_replace_text_at(&middle, "ACME", "Globex", None)
            .expect_err("the middle paragraph is in the REF's result")
            .to_string();
        assert!(
            error.starts_with(
                "the match \"ACME\" in the paragraph \"ACME again\" is the result of a field"
            ),
            "tracked {tracked}: {error}"
        );
        // The in-place routes Python takes.
        let error = doc
            .replace_text_in_block(&in_place, block, "ACME", "Globex", None)
            .expect_err("in place, the middle paragraph is in the REF's result")
            .to_string();
        assert!(
            error.contains("is the result of a field"),
            "tracked {tracked}: {error}"
        );
        let error = doc
            .try_replace_text_in_cell((0, 0, 0), None, "ACME", "Globex", None)
            .expect_err("the cell is in the REF's result")
            .to_string();
        assert!(
            error.starts_with(
                "the match \"ACME\" in the paragraph \"ACME in a cell\" is the result of a field"
            ),
            "tracked {tracked}: {error}"
        );
        let error = doc
            .replace_cell_text_in_block(0, (0, 0), "ACME", "Globex", None)
            .expect_err("in place, the cell is in the REF's result")
            .to_string();
        assert!(
            error.contains("is the result of a field"),
            "tracked {tracked}: {error}"
        );
        if tracked {
            doc.stop_tracked_changes();
        }
        assert_eq!(doc.to_bytes().unwrap(), before, "tracked {tracked}");
    }
    // After the field's end, text is replaced.
    assert_eq!(
        doc.try_replace_text_at(&after, "ACME", "Globex", None)
            .unwrap()
            .unwrap(),
        1
    );
}

#[test]
fn a_cell_after_a_field_left_open_in_the_cell_before_it_is_a_field_result() {
    // A REF begun in cell A1 and never closed: B1 is in its result, as the
    // whole-document walk reads it, on every cell route.
    let body = concat!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr>"#,
        r#"<w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid><w:tr>"#,
        r#"<w:tc><w:tcPr><w:tcW w:w="2000" w:type="dxa"/></w:tcPr><w:p>"#,
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
        r#"<w:r><w:instrText xml:space="preserve"> REF x </w:instrText></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r>"#,
        r#"<w:r><w:t xml:space="preserve">foo A1</w:t></w:r></w:p></w:tc>"#,
        r#"<w:tc><w:tcPr><w:tcW w:w="2000" w:type="dxa"/></w:tcPr>"#,
        r#"<w:p><w:r><w:t xml:space="preserve">foo B1</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
        r#"<w:p><w:r><w:t xml:space="preserve">foo after</w:t></w:r></w:p>"#,
    );
    let mut doc = doc_with_body(body);
    let before = doc.to_bytes().unwrap();
    let changes = oxoffice_docx::TrackedChanges::new(
        "Rev",
        oxoffice_docx::RevisionDate::At("2026-11-27T10:00:00Z"),
    )
    .unwrap();
    for tracked in [false, true] {
        if tracked {
            doc.start_tracked_changes(&changes).unwrap();
        }
        let error = doc
            .try_replace_text_in_cell((0, 0, 1), None, "foo", "bar", None)
            .expect_err("B1 is in the REF's result")
            .to_string();
        assert!(
            error.starts_with(
                "the match \"foo\" in the paragraph \"foo B1\" is the result of a field"
            ),
            "tracked {tracked}: {error}"
        );
        // The in-place cell route Python takes.
        let error = doc
            .replace_cell_text_in_block(0, (0, 1), "foo", "bar", None)
            .expect_err("in place, B1 is in the REF's result")
            .to_string();
        assert!(
            error.contains("is the result of a field"),
            "tracked {tracked}: {error}"
        );
        if tracked {
            doc.stop_tracked_changes();
        }
        assert_eq!(doc.to_bytes().unwrap(), before, "tracked {tracked}");
    }
}

#[test]
fn a_field_mark_written_with_a_character_reference_reads_as_its_kind() {
    // `&#x62;egin` is "begin", as an XML reader reads it.
    let mut doc = doc_with_body(&REF_OVER_PARAGRAPHS.replacen(
        r#"w:fldCharType="begin""#,
        r#"w:fldCharType="&#x62;egin""#,
        1,
    ));
    let before = texts(&doc);
    let middle = doc
        .story_paragraphs()
        .unwrap()
        .into_iter()
        .find(|paragraph| paragraph.text == "ACME again")
        .expect("the middle paragraph");
    let error = doc
        .try_replace_text_at(&middle.location, "ACME", "Globex", None)
        .unwrap_err()
        .to_string();
    assert!(
        error.starts_with(
            "the match \"ACME\" in the paragraph \"ACME again\" is the result of a field"
        ),
        "{error}"
    );
    let error = doc
        .try_replace_text("ACME", "Globex")
        .unwrap_err()
        .to_string();
    assert!(error.contains("is the result of a field"), "{error}");
    assert_eq!(texts(&doc), before);
}

#[test]
fn a_field_inside_a_hyperlink_in_the_result_of_another_field_is_a_field_result() {
    // A REF whose result holds "Sec " and a PAGE field inside a hyperlink:
    // the model holds neither as one `Field`.
    let mut doc = doc_with_body(&format!(
        concat!(
            r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
            r#"<w:r><w:instrText xml:space="preserve"> REF x \h </w:instrText></w:r>"#,
            r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r>"#,
            r#"<w:hyperlink w:anchor="x"><w:r><w:t xml:space="preserve">Sec </w:t></w:r>{}</w:hyperlink>"#,
            r#"<w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:t xml:space="preserve"> 7</w:t></w:r></w:p>"#,
        ),
        complex_field("PAGE", "4"),
    ));
    let before = texts(&doc);
    assert_eq!(before, ["Sec 4 7"]);
    let error = doc
        .replace_all_regex(&[(r"\d".into(), "N".into())])
        .unwrap_err()
        .to_string();
    assert!(
        error.starts_with("the match \"4\" in the paragraph \"Sec 4 7\" is the result of a field"),
        "{error}"
    );
    let error = doc.try_replace_text("Sec", "Part").unwrap_err().to_string();
    assert!(error.contains("is the result of a field"), "{error}");
    assert_eq!(texts(&doc), before);
    assert_eq!(doc.try_replace_text("7", "8").unwrap(), 1);
    assert_eq!(texts(&doc), ["Sec 4 8"]);
}

#[test]
fn a_simple_field_result_is_replaced_in_the_paragraph_and_refused_inside_a_control_or_an_insertion()
{
    let field =
        r#"<w:fldSimple w:instr=" MERGEFIELD Name "><w:r><w:t>ACME</w:t></w:r></w:fldSimple>"#;
    let dear = r#"<w:r><w:t xml:space="preserve">Dear </w:t></w:r>"#;
    // Directly in the paragraph, the result is replaced, literal and regex.
    for regex in [false, true] {
        let mut doc = doc_with_body(&format!("<w:p>{dear}{field}</w:p>"));
        let count = if regex {
            doc.replace_all_regex(&[("AC.E".into(), "Globex".into())])
                .unwrap()
        } else {
            doc.try_replace_text("ACME", "Globex").unwrap()
        };
        assert_eq!(count, 1);
        assert_eq!(texts(&doc), ["Dear Globex"]);
    }
    // Inside a content control or a tracked insertion, the replacement does
    // not write through the wrapper into the field: refused as a field
    // result, the document unchanged.
    for wrapped in [
        format!("<w:sdt><w:sdtContent>{field}</w:sdtContent></w:sdt>"),
        format!(r#"<w:ins w:id="7" w:author="A" w:date="2026-01-01T00:00:00Z">{field}</w:ins>"#),
    ] {
        let mut doc = doc_with_body(&format!("<w:p>{dear}{wrapped}</w:p>"));
        assert_eq!(texts(&doc), ["Dear ACME"]);
        let error = doc
            .try_replace_text("ACME", "Globex")
            .unwrap_err()
            .to_string();
        assert!(
            error.starts_with(
                "the match \"ACME\" in the paragraph \"Dear ACME\" is the result of a field"
            ),
            "{wrapped}: {error}"
        );
        let error = doc
            .replace_all_regex(&[("AC.E".into(), "Globex".into())])
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("is the result of a field"),
            "{wrapped}: {error}"
        );
        assert_eq!(texts(&doc), ["Dear ACME"]);
    }
}

/// "Chapter 2, page " then a PAGE field whose result is "1", and "Version 1"
/// in plain text: a digit in a field's result among two that can be replaced.
fn page_and_version() -> Document {
    doc_with_body(&format!(
        r#"<w:p><w:r><w:t xml:space="preserve">Chapter 2, page </w:t></w:r>{}</w:p><w:p><w:r><w:t>Version 1</w:t></w:r></w:p>"#,
        complex_field("PAGE", "1")
    ))
}

#[test]
fn a_batch_refuses_a_match_in_a_field_result_by_default_and_leaves_and_names_it_when_allowed() {
    use oxoffice_docx::ReplacementRefusal;
    let refusal = "pair 1: the match \"1\" in the paragraph \"Chapter 2, page 1\" is the result of a field; a field's result is the field's own, which Word may compute again, and the replacement cannot edit it, so nothing was replaced";
    let named =
        "pair 1: the match \"1\" in the paragraph \"Chapter 2, page 1\" is the result of a field";
    let allowed = ReplaceOptions {
        allow_unreached: true,
    };
    // Refused by default, the document unchanged.
    let mut doc = page_and_version();
    let before = texts(&doc);
    match doc
        .try_replace_all_regex_checked(&[(r"\d", "N", None)], ReplaceOptions::default())
        .unwrap()
    {
        Err(ReplacementRefusal::Uneditable(uneditable)) => {
            assert_eq!(uneditable.to_string(), refusal);
            assert_eq!(uneditable.matches.len(), 1);
        }
        other => panic!("{other:?}"),
    }
    match doc
        .replace_all_regex_with(&[(r"\d".into(), "N".into())], ReplaceOptions::default())
        .unwrap()
    {
        Err(ReplacementRefusal::Uneditable(uneditable)) => {
            assert_eq!(uneditable.to_string(), refusal["pair 1: ".len()..]);
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        doc.try_replace_all_checked(&[("1", "one", None)], ReplaceOptions::default())
            .unwrap(),
        Err(ReplacementRefusal::Unreached(_))
    ));
    assert_eq!(texts(&doc), before);
    // Allowed: the two plain digits are replaced, the field's "1" is left as
    // it is, out of the count, and named once.
    let check = |report: oxoffice_docx::ReplacementReport, count: usize, doc: &Document| {
        assert_eq!(report.counts, [count]);
        assert_eq!(report.left.len(), 1, "{:?}", report.left);
        let left = &report.left[0];
        assert_eq!(
            (left.index, left.text.as_str(), left.paragraph.as_str()),
            (0, "1", "Chapter 2, page 1")
        );
        assert_eq!(left.place(), "is the result of a field");
        assert!(left.in_field_result());
        assert_eq!(left.to_string(), named);
        let fields = doc.fields().unwrap();
        assert_eq!(fields.len(), 1, "the PAGE field is kept");
    };
    let mut doc = page_and_version();
    let report = doc
        .try_replace_all_regex_checked(&[(r"\d", "N", Some(2))], allowed)
        .unwrap()
        .unwrap();
    check(report, 2, &doc);
    assert_eq!(texts(&doc), ["Chapter N, page 1", "Version N"]);
    let mut doc = page_and_version();
    let report = doc
        .replace_all_regex_with(&[(r"\d".into(), "N".into())], allowed)
        .unwrap()
        .unwrap();
    check(report, 2, &doc);
    assert_eq!(texts(&doc), ["Chapter N, page 1", "Version N"]);
    // The literal batch keeps its rule, and leaves and names the same match.
    let mut doc = page_and_version();
    let report = doc
        .try_replace_all_checked(&[("1", "one", None)], allowed)
        .unwrap()
        .unwrap();
    check(report, 1, &doc);
    assert_eq!(texts(&doc), ["Chapter 2, page 1", "Version one"]);
    // A refusal with no way out does not offer one.
    let mut doc = page_and_version();
    let error = doc.replace_regex(r"\d", "N").unwrap_err().to_string();
    assert!(!error.contains("allow"), "{error}");
}

#[test]
fn a_refused_match_names_the_placeholders_of_replace_all_as_the_caller_wrote_them() {
    let mut doc = doc_with_body(
        r#"<w:p><w:r><w:t xml:space="preserve">Dear {name}, AC</w:t></w:r><w:sdt><w:sdtContent><w:r><w:t>ME</w:t></w:r></w:sdtContent></w:sdt></w:p>"#,
    );
    let error = doc
        .replace_all(&HashMap::from([("{name}", "Bob"), ("ACME", "Globex")]))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains(
            "in the paragraph \"Dear {name}, ACME\" runs across the edge of a content control"
        ),
        "{error}"
    );
    assert!(
        !error.contains(|c: char| ('\u{100000}'..='\u{10FFFD}').contains(&c)),
        "{error}"
    );
}

#[test]
fn a_refused_match_names_an_empty_control_and_counts_a_text_box_once() {
    let mut doc = doc_with_body(
        r#"<w:p><w:r><w:t>AC</w:t></w:r><w:sdt><w:sdtContent/></w:sdt><w:r><w:t>ME</w:t></w:r></w:p>"#,
    );
    let error = doc.try_replace_text("ACME", "Globex").unwrap_err();
    assert!(
        error.to_string().contains("edge of a content control"),
        "{error}"
    );
    let cut = r#"<w:p><w:r><w:t>AC</w:t></w:r><w:sdt><w:sdtContent><w:r><w:t>ME</w:t></w:r></w:sdtContent></w:sdt></w:p>"#;
    let mut doc = doc_with_body(&format!("<w:p>{}</w:p>", text_box_run(81, cut)));
    let error = doc.try_replace_text("ACME", "Globex").unwrap_err();
    assert!(
        error.to_string().contains("content control") && !error.to_string().contains("more"),
        "{error}"
    );
}

#[test]
fn a_match_inside_one_stretch_is_still_replaced_beside_a_control() {
    let mut doc = doc_with_body(
        r#"<w:p><w:r><w:t>ACME plain</w:t></w:r></w:p><w:p><w:sdt><w:sdtContent><w:r><w:t>ACME control</w:t></w:r></w:sdtContent></w:sdt></w:p>"#,
    );
    assert_eq!(doc.try_replace_text("ACME", "Globex").unwrap(), 2);
}
