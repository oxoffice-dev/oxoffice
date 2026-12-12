//! The space between paragraphs on the page: contextual spacing, HTML auto
//! spacing, and what a page top keeps; and where a break, a page break
//! paragraph and a floating table leave what follows (bundled fonts).

use std::io::Cursor;

use oxoffice_docx::{CompatibilityOption, Document, RenderOptions, RevisionView};
use oxoffice_opc::OpcPackage;

use crate::support::{doc_with_body, text_box_run, texts};

/// The baseline of the first glyph run of each paragraph text, in order, in
/// page points (the page grows downward).
fn baselines(doc: &Document, texts: &[&str]) -> Vec<f64> {
    placed(doc, texts).into_iter().map(|(_, y)| y).collect()
}

/// The page (from 0) and baseline of the first glyph run of each text.
fn placed(doc: &Document, texts: &[&str]) -> Vec<(usize, f64)> {
    let result = doc.layout_deterministic().expect("the document lays out");
    let mut found = vec![None; texts.len()];
    for (index, page) in result.layout.pages.iter().enumerate() {
        oxoffice_layout::walk(&page.elements, &mut |element, transform| {
            if let oxoffice_layout::PositionedElement::Text(run) = element {
                for (slot, text) in found.iter_mut().zip(texts) {
                    if slot.is_none() && run.text.starts_with(text) {
                        *slot = Some((index, transform.apply(run.origin).y));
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
    steps_in(Story::Body, ppr, styles, additive)
}

/// Where the paragraphs live: the body, a header, a table cell or a text box.
#[derive(Clone, Copy, Debug)]
enum Story {
    Body,
    Header,
    Cell,
    TextBox,
}

/// A document whose `story` holds these paragraphs; the body has a word of
/// its own when the story is another.
fn document_with(story: Story, paragraphs: &str) -> Document {
    match story {
        Story::Body => doc_with_body(paragraphs),
        Story::Cell => doc_with_body(&format!(
            concat!(
                r#"<w:tbl><w:tblPr><w:tblW w:w="5000" w:type="dxa"/></w:tblPr>"#,
                r#"<w:tblGrid><w:gridCol w:w="5000"/></w:tblGrid><w:tr><w:tc>"#,
                r#"<w:tcPr><w:tcW w:w="5000" w:type="dxa"/></w:tcPr>{}</w:tc></w:tr></w:tbl><w:p/>"#
            ),
            paragraphs
        )),
        // Four inches square, so that three paragraphs fit.
        Story::TextBox => doc_with_body(&format!(
            "<w:p>{}</w:p>",
            text_box_run(1, paragraphs).replace("914400", "3657600")
        )),
        Story::Header => {
            let mut doc = doc_with_body("<w:p><w:r><w:t>Body</w:t></w:r></w:p>");
            doc.set_header("x");
            let mut package =
                OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
            let xml =
                String::from_utf8(package.get_part("/word/header1.xml").unwrap().to_vec()).unwrap();
            let open = xml.find("<w:hdr").unwrap();
            let start = open + xml[open..].find('>').unwrap() + 1;
            let end = xml.rfind("</w:hdr>").unwrap();
            let xml = format!("{}{paragraphs}{}", &xml[..start], &xml[end..]);
            package.set_part("/word/header1.xml", xml.into_bytes());
            let mut out = Cursor::new(Vec::new());
            package.write_to(&mut out).unwrap();
            Document::from_bytes(&out.into_inner()).unwrap()
        }
    }
}

fn steps_in(story: Story, ppr: [&str; 3], styles: [&str; 3], additive: bool) -> (f64, f64) {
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
    let mut doc = document_with(story, &body);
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

const STORIES: [Story; 4] = [Story::Body, Story::Header, Story::Cell, Story::TextBox];

#[test]
fn contextual_spacing_and_auto_spacing_hold_in_every_story() {
    let auto = r#"<w:spacing w:before="100" w:beforeAutospacing="1" w:after="100" w:afterAutospacing="1"/>"#;
    for story in STORIES {
        // A paragraph asking for it loses the 8 pt after it above a neighbour
        // of its style, wherever the paragraphs are.
        let (open, _) = steps_in(story, [AFTER_8; 3], [""; 3], false);
        let (shut, _) = steps_in(story, [CONTEXTUAL; 3], [""; 3], false);
        assert!(close(open - shut, 8.0), "{story:?}: {open} {shut}");
        // 14 pt between two auto spaced paragraphs, against the 5 pt written.
        let (auto_step, _) = steps_in(story, [auto; 3], [""; 3], false);
        let five = r#"<w:spacing w:before="100" w:after="100"/>"#;
        let (five_step, _) = steps_in(story, [five; 3], [""; 3], false);
        assert!(
            close(auto_step - five_step, 9.0),
            "{story:?}: {auto_step} {five_step}"
        );
        // The first paragraph of a story keeps no auto space before it.
        let top = |ppr: &str| {
            let doc = document_with(story, &paragraph("Alpha", ppr));
            baselines(&doc, &["Alpha"])[0]
        };
        assert!(
            close(top(auto), top(r#"<w:spacing w:before="0"/>"#)),
            "{story:?}: {} {}",
            top(auto),
            top(r#"<w:spacing w:before="0"/>"#)
        );
    }
}

#[test]
fn contextual_spacing_lets_a_keep_with_next_chain_fit_the_page() {
    // A paragraph leaves 43 pt of the 648 pt page. A chain of two lines
    // needs about 28 pt when contextual spacing drops the 30 pt between
    // them, and about 58 pt when it does not: the chain stays on page 1 in
    // the first case and moves to page 2 in the second.
    let tall = r#"<w:p><w:pPr><w:spacing w:before="0" w:after="0" w:line="12100" w:lineRule="exact"/></w:pPr><w:r><w:t>Tall</w:t></w:r></w:p>"#;
    let first =
        |ppr: &str| format!("<w:keepNext/><w:spacing w:before=\"0\" w:after=\"600\"/>{ppr}");
    let page_of_chain = |ppr: &str| {
        let body = format!(
            "{tall}{}{}",
            paragraph("Alpha", &first(ppr)),
            paragraph(
                "Bravo",
                &format!("<w:spacing w:before=\"0\" w:after=\"0\"/>{ppr}")
            )
        );
        let doc = doc_with_body(&body);
        placed(&doc, &["Alpha"])[0].0
    };
    assert_eq!(page_of_chain("<w:contextualSpacing/>"), 0);
    assert_eq!(page_of_chain(""), 1);
}

fn page_break_paragraph() -> &'static str {
    r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#
}

#[test]
fn a_paragraph_holding_a_page_break_leaves_no_line_on_the_next_page() {
    // The mark of the paragraph stays on the page of the break, so the next
    // paragraph starts where one with `pageBreakBefore` does.
    let heading = |ppr: &str| paragraph("Heading", ppr);
    let on_page_two = |body: String, split: bool| {
        let mut doc = doc_with_body(&body);
        if split {
            doc.set_compatibility_option(CompatibilityOption::SplitPgBreakAndParaMark, true)
                .unwrap();
        }
        let (page, y) = placed(&doc, &["Heading"])[0];
        assert_eq!(page, 1);
        y
    };
    let with_break = |split: bool| {
        on_page_two(
            format!(
                "{}{}{}",
                paragraph("First", ""),
                page_break_paragraph(),
                heading("")
            ),
            split,
        )
    };
    let before = on_page_two(
        format!(
            "{}{}",
            paragraph("First", ""),
            heading("<w:pageBreakBefore/>")
        ),
        false,
    );
    assert!(
        close(with_break(false), before),
        "{} {before}",
        with_break(false)
    );
    // A document that splits the mark from the break draws its line.
    assert!(with_break(true) - before > 10.0);
}

#[test]
fn a_break_that_sits_directly_in_the_paragraph_is_a_break_everywhere() {
    // Invalid, but Word breaks there: the line, the page or the column. It
    // reads as the run that holds it, so the text, the render and a
    // replacement across it agree, and the file is written with the run.
    let paragraph_with = |brk: &str, kind: &str| {
        format!(
            r#"<w:p><w:r><w:t>Lineone</w:t></w:r><w:br{kind}/>{brk}<w:r><w:t>Linetwo</w:t></w:r></w:p>"#
        )
    };
    let step = |body: &str| {
        let found = placed(&doc_with_body(body), &["Lineone", "Linetwo"]);
        (found[1].0 - found[0].0, found[1].1 - found[0].1)
    };
    let in_run = step(
        r#"<w:p><w:r><w:t>Lineone</w:t></w:r><w:r><w:br/></w:r><w:r><w:t>Linetwo</w:t></w:r></w:p>"#,
    );
    assert!(in_run.0 == 0 && in_run.1 > 10.0, "{in_run:?}");
    assert_eq!(step(&paragraph_with("", "")), in_run);
    // A page break starts the next page; each kind lands where it does in a run.
    for kind in [r#" w:type="page""#, r#" w:type="column""#] {
        let in_run = step(&format!(
            r#"<w:p><w:r><w:t>Lineone</w:t></w:r><w:r><w:br{kind}/></w:r><w:r><w:t>Linetwo</w:t></w:r></w:p>"#
        ));
        assert_eq!(step(&paragraph_with("", kind)), in_run, "{kind}");
    }
    assert_eq!(step(&paragraph_with("", r#" w:type="page""#)).0, 1);
    let mut doc = doc_with_body(&paragraph_with("", ""));
    assert_eq!(texts(&doc)[0], "Lineone\nLinetwo");
    assert_eq!(doc.replace_text("Lineone", "One").unwrap(), 1);
    assert_eq!(texts(&doc)[0], "One\nLinetwo");
    let package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    let part = package.main_document_part().unwrap();
    let xml = String::from_utf8(package.get_part(&part).unwrap().to_vec()).unwrap();
    assert!(xml.contains("<w:r><w:br/></w:r>"), "{xml}");
}

#[test]
fn a_bare_break_reads_like_the_run_that_would_hold_it_wherever_it_sits() {
    const INS: &str = r#"<w:ins w:id="1" w:author="a" w:date="2024-01-01T00:00:00Z">"#;
    let one = "<w:r><w:t>Lineone</w:t></w:r>";
    let two = "<w:r><w:t>Linetwo</w:t></w:r>";
    let link = r#"<w:hyperlink w:anchor="x"><w:r><w:t>Lineone</w:t></w:r></w:hyperlink>"#;
    // (what is written, the same break in its run), each in a paragraph.
    let cases = [
        (
            "the end tag",
            format!("{one}<w:br></w:br>{two}"),
            format!("{one}<w:r><w:br/></w:r>{two}"),
        ),
        (
            "the start",
            format!("<w:br/>{two}"),
            format!("<w:r><w:br/></w:r>{two}"),
        ),
        (
            "the end",
            format!("{one}<w:br/>"),
            format!("{one}<w:r><w:br/></w:r>"),
        ),
        (
            "clear",
            format!(r#"{one}<w:br w:clear="all"/>{two}"#),
            format!(r#"{one}<w:r><w:br w:clear="all"/></w:r>{two}"#),
        ),
        (
            "a hyperlink",
            format!("{link}<w:br/>{two}"),
            format!("{link}<w:r><w:br/></w:r>{two}"),
        ),
        (
            "an insertion",
            format!("{one}{INS}<w:br/></w:ins>{two}"),
            format!("{one}{INS}<w:r><w:br/></w:r></w:ins>{two}"),
        ),
        (
            "an insertion, end tag",
            format!("{one}{INS}<w:br></w:br></w:ins>{two}"),
            format!("{one}{INS}<w:r><w:br/></w:r></w:ins>{two}"),
        ),
    ];
    for (what, bare, wrapped) in cases {
        let read = |inner: &str| {
            let doc = doc_with_body(&format!("<w:p>{inner}</w:p>"));
            let text = texts(&doc)[0].clone();
            (text, doc)
        };
        let (bare_text, bare_doc) = read(&bare);
        let (wrapped_text, wrapped_doc) = read(&wrapped);
        assert!(wrapped_text.contains('\n'), "{what}: {wrapped_text:?}");
        assert_eq!(bare_text, wrapped_text, "{what}");
        let step = |doc: &Document| {
            let found = placed(doc, &["Linetwo"]);
            (found[0].0, found[0].1)
        };
        if bare.contains("Linetwo") {
            assert_eq!(step(&bare_doc), step(&wrapped_doc), "{what}");
        }
    }
}

#[test]
fn a_bare_break_in_a_revision_follows_the_revision() {
    // A deletion is read apart from an insertion: its break is a row of its own.
    let open =
        |tag: &str| format!(r#"<w:{tag} w:id="1" w:author="a" w:date="2024-01-01T00:00:00Z">"#);
    let text_after = |tag: &str, brk: &str, reject: bool| {
        let mut doc = doc_with_body(&format!(
            r#"<w:p><w:r><w:t>Lineone</w:t></w:r>{}{brk}</w:{tag}><w:r><w:t>Linetwo</w:t></w:r></w:p>"#,
            open(tag)
        ));
        if reject {
            doc.reject_all().unwrap();
        } else {
            doc.accept_all().unwrap();
        }
        texts(&doc)[0].clone()
    };
    for brk in ["<w:br/>", "<w:r><w:br/></w:r>"] {
        assert_eq!(text_after("del", brk, true), "Lineone\nLinetwo", "{brk}");
        assert_eq!(text_after("del", brk, false), "LineoneLinetwo", "{brk}");
        assert_eq!(text_after("ins", brk, false), "Lineone\nLinetwo", "{brk}");
        assert_eq!(text_after("ins", brk, true), "LineoneLinetwo", "{brk}");
    }
}

/// The pages that draw a glyph run starting with this text, and the left
/// edge of the first.
fn pages_with(doc: &Document, text: &str) -> (Vec<usize>, f64) {
    let result = doc.layout_deterministic().expect("the document lays out");
    let (mut pages, mut left) = (Vec::new(), None);
    for (index, page) in result.layout.pages.iter().enumerate() {
        oxoffice_layout::walk(&page.elements, &mut |element, transform| {
            if let oxoffice_layout::PositionedElement::Text(run) = element
                && run.text.starts_with(text)
            {
                pages.push(index);
                left.get_or_insert(transform.apply(run.origin).x);
            }
        });
    }
    (pages, left.unwrap_or_else(|| panic!("{text} is drawn")))
}

#[test]
fn a_floating_table_taller_than_the_page_flows_over_the_pages_and_what_follows_follows_it() {
    let row = |text: &str, header: bool| {
        format!(
            concat!(
                r#"<w:tr><w:trPr><w:trHeight w:val="5000" w:hRule="exact"/>{}</w:trPr>"#,
                r#"<w:tc><w:tcPr><w:tcW w:w="5000" w:type="dxa"/></w:tcPr>"#,
                r#"<w:p><w:r><w:t>{}</w:t></w:r></w:p></w:tc></w:tr>"#
            ),
            if header { "<w:tblHeader/>" } else { "" },
            text
        )
    };
    let table = |x: u32, header: bool| {
        format!(
            concat!(
                r#"<w:tbl><w:tblPr><w:tblpPr w:horzAnchor="page" w:vertAnchor="page" "#,
                r#"w:tblpX="{}" w:tblpY="2280"/>"#,
                r#"<w:tblW w:w="5000" w:type="dxa"/></w:tblPr><w:tblGrid><w:gridCol w:w="5000"/></w:tblGrid>"#,
                "{}{}{}</w:tbl>"
            ),
            x,
            row("Rowone", header),
            row("Rowtwo", false),
            row("Rowthree", false)
        )
    };
    let doc = doc_with_body(&format!("{}{}", table(2000, false), paragraph("After", "")));
    // Three rows of 250 pt do not fit the 648 pt page from 114 pt down.
    let found = placed(&doc, &["Rowone", "Rowtwo", "Rowthree", "After"]);
    assert_eq!(
        found.iter().map(|(page, _)| *page).collect::<Vec<_>>(),
        [0, 0, 1, 1],
        "{found:?}"
    );
    assert!(found[3].1 > found[2].1, "{found:?}");
    // The left edge it asked for holds on every page.
    let at = |x: u32| {
        let doc = doc_with_body(&table(x, false));
        (pages_with(&doc, "Rowone").1, pages_with(&doc, "Rowthree").1)
    };
    let (first, second) = (at(2000), at(4000));
    assert!(close(second.0 - first.0, 100.0), "{first:?} {second:?}");
    assert!(close(second.1 - first.1, 100.0), "{first:?} {second:?}");
    // A header row repeats where the rows go on.
    let doc = doc_with_body(&table(2000, true));
    assert_eq!(pages_with(&doc, "Rowone").0, [0, 1]);
}

/// A drawing anchored in a story paragraph, wrapped with `wrap` (the inside of
/// the `wp:wrap...` element's tag), `x` from the column and `y` from the
/// paragraph, in EMU.
fn floating_object(id: u32, width: u32, height: u32, x: i32, y: i32, wrap: &str) -> String {
    format!(
        concat!(
            r#"<w:r><w:drawing><wp:anchor xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" "#,
            r#"distT="0" distB="0" distL="114300" distR="114300" simplePos="0" relativeHeight="{id}" "#,
            r#"behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/>"#,
            r#"<wp:positionH relativeFrom="column"><wp:posOffset>{x}</wp:posOffset></wp:positionH>"#,
            r#"<wp:positionV relativeFrom="paragraph"><wp:posOffset>{y}</wp:posOffset></wp:positionV>"#,
            r#"<wp:extent cx="{width}" cy="{height}"/><{wrap}/>"#,
            r#"<wp:docPr id="{id}" name="Box {id}"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">"#,
            r#"<a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">"#,
            r#"<wps:wsp xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:cNvSpPr/>"#,
            r#"<wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{width}" cy="{height}"/></a:xfrm>"#,
            r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></wps:spPr><wps:bodyPr/></wps:wsp>"#,
            r#"</a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>"#,
        ),
        id = id,
        width = width,
        height = height,
        x = x,
        y = y,
        wrap = wrap,
    )
}

#[test]
fn a_header_paragraph_above_an_object_that_wraps_it_still_lays_out() {
    // The wide object hangs 20 pt above the second paragraph, over the first;
    // the first flows below it, which moves the second and the object down,
    // off the first, and the first flows back: the header has no fixed point.
    let object = |id: u32, width: u32, height: u32, x: i32, y: i32| {
        floating_object(
            id,
            width,
            height,
            x,
            y,
            r#"wp:wrapSquare wrapText="bothSides""#,
        )
    };
    let header = format!(
        concat!(
            r#"<w:p><w:ins w:id="1" w:author="A" w:date="2026-01-01T00:00:00Z">{}"#,
            r#"<w:r><w:t>Header one has words enough to need a second line when it is narrowed</w:t></w:r></w:ins></w:p>"#,
            r#"<w:p><w:del w:id="2" w:author="A" w:date="2026-01-01T00:00:00Z">{}"#,
            r#"<w:r><w:delText>Header two</w:delText></w:r></w:del></w:p>"#,
        ),
        object(1, 652145, 648335, -908050, -320040),
        object(2, 7210425, 1130935, -600710, -257175),
    );
    let doc = document_with(Story::Header, &header);
    let options = RenderOptions::default().with_revision_view(RevisionView::Tracked);
    let result = doc
        .layout_with_options(options)
        .expect("the document lays out");
    assert!(!result.layout.pages.is_empty());
    // The state drawn is the tall one, where the first paragraph flows below
    // the object: the body starts under the header, which the short state
    // would leave far above.
    let mut body_y = None;
    for page in &result.layout.pages {
        oxoffice_layout::walk(&page.elements, &mut |element, transform| {
            if let oxoffice_layout::PositionedElement::Text(run) = element
                && run.text.starts_with("Body")
            {
                body_y.get_or_insert(transform.apply(run.origin).y);
            }
        });
    }
    let body_y = body_y.expect("the body is drawn");
    assert!(body_y > 150.0, "{body_y}");
}

/// The page and the left edge of the first glyph run of each text.
fn left_edges(doc: &Document, texts: &[&str]) -> Vec<(usize, f64)> {
    let result = doc.layout_deterministic().expect("the document lays out");
    let mut found = vec![None; texts.len()];
    for (index, page) in result.layout.pages.iter().enumerate() {
        oxoffice_layout::walk(&page.elements, &mut |element, transform| {
            if let oxoffice_layout::PositionedElement::Text(run) = element {
                for (slot, text) in found.iter_mut().zip(texts) {
                    if slot.is_none() && run.text.starts_with(text) {
                        *slot = Some((index, transform.apply(run.origin).x));
                    }
                }
            }
        });
    }
    found
        .into_iter()
        .zip(texts)
        .map(|(x, text)| x.unwrap_or_else(|| panic!("{text} is drawn")))
        .collect()
}

#[test]
fn a_continuous_section_that_changes_the_margins_continues_on_the_page() {
    // (left, top) margins in twips of the first section and of the continuous
    // one, which Word draws on the same page: the new left margin applies
    // from the break, the new top margin from the next page.
    let section = |left: u32, top: u32, kind: &str| {
        format!(
            concat!(
                r#"<w:sectPr>{}<w:pgSz w:w="12240" w:h="15840"/>"#,
                r#"<w:pgMar w:top="{}" w:right="1440" w:bottom="1440" w:left="{}" "#,
                r#"w:header="720" w:footer="720" w:gutter="0"/></w:sectPr>"#
            ),
            kind, top, left
        )
    };
    let body = |first: (u32, u32), second: (u32, u32)| {
        format!(
            concat!(
                r#"<w:p><w:pPr>{}</w:pPr><w:r><w:t>Alpha</w:t></w:r></w:p>"#,
                r#"<w:p><w:pPr>{}</w:pPr><w:r><w:t>Bravo</w:t></w:r></w:p>"#,
                r#"<w:p><w:r><w:t>Charlie</w:t></w:r></w:p>"#
            ),
            section(first.0, first.1, ""),
            section(second.0, second.1, r#"<w:type w:val="continuous"/>"#)
        )
    };
    let edges =
        |first, second| left_edges(&doc_with_body(&body(first, second)), &["Alpha", "Bravo"]);
    // Narrower left margin: same page, 36 pt left of the first.
    let narrow = edges((1440, 1440), (720, 1440));
    assert_eq!((narrow[0].0, narrow[1].0), (0, 0), "{narrow:?}");
    assert!(close(narrow[0].1 - narrow[1].1, 36.0), "{narrow:?}");
    // A wider top margin does not start a page either.
    let taller = edges((1440, 1440), (1440, 2880));
    assert_eq!((taller[0].0, taller[1].0), (0, 0), "{taller:?}");
}

/// The page, left edge and baseline of the first glyph run of each text.
fn placements(doc: &Document, texts: &[&str]) -> Vec<(usize, f64, f64)> {
    let result = doc.layout_deterministic().expect("the document lays out");
    let mut found = vec![None; texts.len()];
    for (index, page) in result.layout.pages.iter().enumerate() {
        oxoffice_layout::walk(&page.elements, &mut |element, transform| {
            if let oxoffice_layout::PositionedElement::Text(run) = element {
                for (slot, text) in found.iter_mut().zip(texts) {
                    if slot.is_none() && run.text == *text {
                        let origin = transform.apply(run.origin);
                        *slot = Some((index, origin.x, origin.y));
                    }
                }
            }
        });
    }
    found
        .into_iter()
        .zip(texts)
        .map(|(place, text)| place.unwrap_or_else(|| panic!("{text} is drawn")))
        .collect()
}

/// A case of the column balancing table: columns, left margin in twips of
/// the column section, items, whether Word balances, and the column each
/// item lands in.
type ColumnCase = (u32, u32, usize, bool, &'static [usize]);

#[test]
fn a_continuous_section_that_changes_the_columns_balances_them_on_the_page() {
    // A section of one column, then a continuous one of `columns`, ended by
    // its break in an empty paragraph, then a continuous one-column section
    // ("After"). Word keeps one page and balances the columns before the
    // second break, the first column the longer; the empty paragraph of the
    // break takes no room. `noColumnBalance` keeps them unbalanced.
    let section = |columns: u32, left: u32, kind: &str| {
        format!(
            concat!(
                r#"<w:sectPr>{}<w:pgSz w:w="12240" w:h="15840"/>"#,
                r#"<w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="{}" "#,
                r#"w:header="720" w:footer="720" w:gutter="0"/>"#,
                r#"<w:cols w:num="{}" w:space="720"/></w:sectPr>"#
            ),
            kind, left, columns
        )
    };
    let continuous = r#"<w:type w:val="continuous"/>"#;
    let table: [ColumnCase; 5] = [
        (2, 1440, 6, true, &[0, 0, 0, 1, 1, 1]),
        (2, 1440, 5, true, &[0, 0, 0, 1, 1]),
        (2, 1440, 6, false, &[0; 6]),
        (3, 1440, 6, true, &[0, 0, 1, 1, 2, 2]),
        // New margins with the columns: the columns start at the new left
        // margin.
        (2, 720, 4, true, &[0, 0, 1, 1]),
    ];
    for (columns, left, items, balance, expected) in table {
        let case = (columns, left, items, balance);
        let names = (1..=items).map(|n| format!("Item{n}")).collect::<Vec<_>>();
        let mut body = format!(
            r#"<w:p><w:pPr>{}</w:pPr><w:r><w:t>Title</w:t></w:r></w:p>"#,
            section(1, 1440, "")
        );
        for name in &names {
            body.push_str(&format!(r#"<w:p><w:r><w:t>{name}</w:t></w:r></w:p>"#));
        }
        body.push_str(&format!(
            r#"<w:p><w:pPr>{}</w:pPr></w:p><w:p><w:r><w:t>After</w:t></w:r></w:p>{}"#,
            section(columns, left, continuous),
            section(1, 1440, continuous)
        ));
        let mut doc = doc_with_body(&body);
        if !balance {
            doc.set_compatibility_option(CompatibilityOption::NoColumnBalance, true)
                .expect("the setting is written");
        }
        let mut texts = names.iter().map(String::as_str).collect::<Vec<_>>();
        texts.extend(["Title", "After"]);
        let placed = placements(&doc, &texts);
        assert!(
            placed.iter().all(|place| place.0 == 0),
            "{case:?} {placed:?}"
        );
        // The column of an item is the rank of its left edge among them.
        let mut lefts = placed[..items]
            .iter()
            .map(|place| place.1)
            .collect::<Vec<_>>();
        lefts.sort_by(f64::total_cmp);
        lefts.dedup_by(|a, b| close(*a, *b));
        let got = placed[..items]
            .iter()
            .map(|place| lefts.iter().position(|x| close(*x, place.1)).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(got, expected, "{case:?} {placed:?}");
        assert!(
            close(lefts[0], f64::from(left) / 20.0),
            "{case:?} {lefts:?}"
        );
        // Every column starts below the title, at the same height.
        let title = placed[items];
        for column in 0..lefts.len() {
            let first = expected.iter().position(|&other| other == column).unwrap();
            assert!(
                placed[first].2 > title.2 && close(placed[first].2, placed[0].2),
                "{case:?} {placed:?}"
            );
        }
        // "After" starts one line below the longest column.
        let after = placed[items + 1];
        let line = placed[1].2 - placed[0].2;
        let lowest = placed[..items]
            .iter()
            .map(|place| place.2)
            .fold(0.0, f64::max);
        assert!(close(after.2 - lowest, line), "{case:?} {placed:?}");
    }
}

#[test]
fn a_band_of_columns_that_runs_past_its_page_balances_on_the_last() {
    // Two columns of 120 items fill two pages, then balance on the third,
    // above "After".
    let section = |columns: u32, kind: &str| {
        format!(
            concat!(
                r#"<w:sectPr>{}<w:pgSz w:w="12240" w:h="15840"/>"#,
                r#"<w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" "#,
                r#"w:header="720" w:footer="720" w:gutter="0"/>"#,
                r#"<w:cols w:num="{}" w:space="720"/></w:sectPr>"#
            ),
            kind, columns
        )
    };
    let names = (1..=120).map(|n| format!("Item{n}")).collect::<Vec<_>>();
    let mut body = format!(
        r#"<w:p><w:pPr>{}</w:pPr><w:r><w:t>Title</w:t></w:r></w:p>"#,
        section(1, "")
    );
    for name in &names {
        body.push_str(&format!(r#"<w:p><w:r><w:t>{name}</w:t></w:r></w:p>"#));
    }
    let continuous = r#"<w:type w:val="continuous"/>"#;
    body.push_str(&format!(
        r#"<w:p><w:pPr>{}</w:pPr></w:p><w:p><w:r><w:t>After</w:t></w:r></w:p>{}"#,
        section(2, continuous),
        section(1, continuous)
    ));
    let mut texts = names.iter().map(String::as_str).collect::<Vec<_>>();
    texts.push("After");
    let placed = placements(&doc_with_body(&body), &texts);
    let last_page = placed[119].0;
    let last = placed[..120]
        .iter()
        .filter(|place| place.0 == last_page)
        .collect::<Vec<_>>();
    assert!(last_page > 0 && last.len() < 60, "{placed:?}");
    // The pages before hold full columns; the first column of the last page
    // holds half of its items, or one more.
    let left = last[0].1;
    let first_column = last.iter().filter(|place| close(place.1, left)).count();
    assert!(
        first_column * 2 == last.len() || first_column * 2 == last.len() + 1,
        "{first_column} of {}",
        last.len()
    );
    assert_eq!(placed[120].0, last_page, "{placed:?}");
}

#[test]
fn a_paragraph_that_breaks_across_the_columns_of_a_band_goes_on_at_its_top() {
    // One long paragraph in two columns below a title, then "After". On the
    // page of "After", the columns start at the same height (the band's top
    // on the first page, the page's on the next), hold as many lines, or the
    // first one more, and end above "After".
    let section = |columns: u32, kind: &str| {
        format!(
            concat!(
                r#"<w:sectPr>{}<w:pgSz w:w="12240" w:h="15840"/>"#,
                r#"<w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" "#,
                r#"w:header="720" w:footer="720" w:gutter="0"/>"#,
                r#"<w:cols w:num="{}" w:space="720"/></w:sectPr>"#
            ),
            kind, columns
        )
    };
    let continuous = r#"<w:type w:val="continuous"/>"#;
    // (words, page of "After")
    for (count, last_page) in [(150, 0), (500, 0), (1150, 1), (1500, 2)] {
        let words = (1..=count)
            .map(|n| format!("w{n}"))
            .collect::<Vec<_>>()
            .join(" ");
        let body = format!(
            concat!(
                r#"<w:p><w:pPr>{}</w:pPr><w:r><w:t>Title</w:t></w:r></w:p>"#,
                r#"<w:p><w:r><w:t>{}</w:t></w:r></w:p>"#,
                r#"<w:p><w:pPr>{}</w:pPr></w:p><w:p><w:r><w:t>After</w:t></w:r></w:p>{}"#
            ),
            section(1, ""),
            words,
            section(2, continuous),
            section(1, continuous)
        );
        let result = doc_with_body(&body)
            .layout_deterministic()
            .expect("the document lays out");
        assert_eq!(result.layout.pages.len(), last_page + 1, "{count}");
        // The baselines of the lines of each column, and of "Title" and
        // "After", on the page of "After".
        let (mut title, mut after, mut columns) = (None, None, [Vec::new(), Vec::new()]);
        oxoffice_layout::walk(
            &result.layout.pages[last_page].elements,
            &mut |element, transform| {
                if let oxoffice_layout::PositionedElement::Text(run) = element {
                    let origin = transform.apply(run.origin);
                    if run.text == "Title" {
                        title = Some(origin.y);
                    } else if run.text == "After" {
                        after = Some(origin.y);
                    } else if run.text.starts_with('w') {
                        let column = &mut columns[usize::from(origin.x > 306.0)];
                        if !column.iter().any(|y| close(*y, origin.y)) {
                            column.push(origin.y);
                        }
                    }
                }
            },
        );
        let after = after.expect("After is drawn");
        let tops = columns
            .each_ref()
            .map(|lines| lines.iter().copied().fold(f64::MAX, f64::min));
        let bottoms = columns
            .each_ref()
            .map(|lines| lines.iter().copied().fold(0.0, f64::max));
        let lines = columns.each_ref().map(Vec::len);
        let case = (count, tops, bottoms, lines, after);
        assert!(close(tops[0], tops[1]), "{case:?}");
        assert!(title.is_none_or(|title| tops[0] > title), "{case:?}");
        assert!(lines[0] == lines[1] || lines[0] == lines[1] + 1, "{case:?}");
        assert!(after > bottoms[0] && after > bottoms[1], "{case:?}");
    }
}

/// A drawn line: from, to, width.
type DrawnLine = ((f64, f64), (f64, f64), f64);

/// The lines of the first page in this colour.
fn lines_of_colour(doc: &Document, rgb: (f64, f64, f64)) -> Vec<DrawnLine> {
    let result = doc.layout_deterministic().expect("the document lays out");
    let mut found = Vec::new();
    oxoffice_layout::walk(
        &result.layout.pages[0].elements,
        &mut |element, transform| {
            if let oxoffice_layout::PositionedElement::Line {
                start,
                end,
                width,
                color,
                ..
            } = element
                && (color.r, color.g, color.b) == rgb
            {
                let (start, end) = (transform.apply(*start), transform.apply(*end));
                found.push(((start.x, start.y), (end.x, end.y), *width));
            }
        },
    );
    found
}

#[test]
fn a_compound_border_is_drawn_as_its_bands_wherever_borders_go() {
    let border = |tag: &str, val: &str, colour: &str| {
        format!(r#"<w:{tag} w:val="{val}" w:sz="24" w:space="24" w:color="{colour}"/>"#)
    };
    let section = format!(
        r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/><w:pgBorders w:offsetFrom="page">{}{}{}{}</w:pgBorders></w:sectPr>"#,
        border("top", "thinThickMediumGap", "FF0000"),
        border("left", "thinThickMediumGap", "FF0000"),
        border("bottom", "thickThinMediumGap", "FF0000"),
        border("right", "thickThinMediumGap", "FF0000"),
    );
    let doc = doc_with_body(&format!(
        concat!(
            r#"<w:p><w:pPr><w:pBdr>{}</w:pBdr></w:pPr><w:r><w:t>Framed</w:t></w:r></w:p>"#,
            r#"<w:tbl><w:tblPr><w:tblBorders>{}</w:tblBorders></w:tblPr><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid>"#,
            r#"<w:tr><w:tc><w:p><w:r><w:t>Cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
            r#"<w:p><w:pPr>{}</w:pPr></w:p>"#,
        ),
        border("top", "thinThickMediumGap", "00FF00"),
        border("top", "thinThickMediumGap", "0000FF"),
        section,
    ));
    let close = |a: f64, b: f64| (a - b).abs() < 0.01;
    // The page frame: the thick bands are outside, as Word draws them, the
    // frame's outer edge on the page's `space`, each band shorter than the one
    // outside it by its offset.
    let red = lines_of_colour(&doc, (1.0, 0.0, 0.0));
    assert_eq!(red.len(), 8, "{red:?}");
    let across = |lines: &[DrawnLine], low: f64, high: f64| {
        lines
            .iter()
            .filter(|line| line.0.1 == line.1.1 && line.0.1 > low && line.0.1 < high)
            .copied()
            .collect::<Vec<_>>()
    };
    let top = across(&red, 0.0, 100.0);
    assert!(
        top.iter()
            .any(|l| close(l.0.1, 25.44) && close(l.2, 2.88) && close(l.0.0, 24.0))
    );
    assert!(
        top.iter()
            .any(|l| close(l.0.1, 29.04) && close(l.2, 1.44) && close(l.0.0, 28.32))
    );
    let bottom = across(&red, 700.0, 900.0);
    assert!(
        bottom
            .iter()
            .any(|l| close(l.0.1, 841.9 - 25.44) && close(l.2, 2.88))
    );
    assert!(
        bottom
            .iter()
            .any(|l| close(l.0.1, 841.9 - 29.04) && close(l.2, 1.44))
    );
    // The sides of the frame: the thick bands outside on the left and on the
    // right as well.
    let right_edge = 595.3;
    let upright = |x: f64, width: f64| {
        red.iter()
            .any(|l| l.0.0 == l.1.0 && close(l.0.0, x) && close(l.2, width))
    };
    assert!(upright(25.44, 2.88) && upright(29.04, 1.44));
    assert!(upright(right_edge - 25.44, 2.88) && upright(right_edge - 29.04, 1.44));
    // A paragraph and a table edge take the same bands: the thick one first,
    // the thin one 3.6 pt below its centre.
    for rgb in [(0.0, 1.0, 0.0), (0.0, 0.0, 1.0)] {
        let mut lines = lines_of_colour(&doc, rgb);
        lines.sort_by(|a, b| b.2.total_cmp(&a.2));
        assert_eq!(lines.len(), 2, "{rgb:?}: {lines:?}");
        let (thick, thin) = (lines[0], lines[1]);
        assert!(
            close(thick.2, 2.88) && close(thin.2, 1.44),
            "{rgb:?}: {lines:?}"
        );
        assert!(close(thin.0.1 - thick.0.1, 3.6), "{rgb:?}: {lines:?}");
    }
    // The table's bands sit above its first line of text.
    let cell = baselines(&doc, &["Cell"])[0];
    let blue = lines_of_colour(&doc, (0.0, 0.0, 1.0));
    assert!(
        blue.iter().all(|l| l.0.1 + l.2 / 2.0 < cell - 5.0),
        "{blue:?} {cell}"
    );
    // The row below a table's top edge starts after all its bands: 5.76 pt for
    // this edge where a single one of the same size takes 3.
    let cell_baseline = |val: &str| {
        let doc = doc_with_body(&format!(
            concat!(
                r#"<w:tbl><w:tblPr><w:tblBorders>{}</w:tblBorders></w:tblPr><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid>"#,
                r#"<w:tr><w:tc><w:p><w:r><w:t>Cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/>"#,
            ),
            border("top", val, "0000FF"),
        ));
        baselines(&doc, &["Cell"])[0]
    };
    assert!(
        close(
            cell_baseline("thinThickMediumGap") - cell_baseline("single"),
            2.76
        ),
        "{} {}",
        cell_baseline("thinThickMediumGap"),
        cell_baseline("single")
    );
    // A double edge of a cell is its two lines, three times its size in all.
    let doc = doc_with_body(&format!(
        concat!(
            r#"<w:tbl><w:tblPr><w:tblBorders>{}</w:tblBorders></w:tblPr><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid>"#,
            r#"<w:tr><w:tc><w:p><w:r><w:t>Cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/>"#,
        ),
        border("top", "double", "0000FF"),
    ));
    let lines = lines_of_colour(&doc, (0.0, 0.0, 1.0));
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines.iter().all(|line| close(line.2, 3.0)), "{lines:?}");
    assert!(close((lines[0].0.1 - lines[1].0.1).abs(), 6.0), "{lines:?}");
}

/// A line two cells share is drawn once, by the edge that wins on it (ECMA-376
/// 17.4.66): the heavier by width times style number, then the darker.
#[test]
fn a_line_two_cells_share_is_drawn_once_by_the_winning_edge() {
    let tc = |borders: &str, text: &str| {
        format!(
            r#"<w:tc><w:tcPr><w:tcBorders>{borders}</w:tcBorders></w:tcPr><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc>"#
        )
    };
    let edge = |tag: &str, val: &str, sz: u32, colour: &str| {
        format!(r#"<w:{tag} w:val="{val}" w:sz="{sz}" w:color="{colour}"/>"#)
    };
    // A 2 x 2 table; A and B, then C, set the edges the case gives.
    let table = |a: &str, b: &str, c: &str| {
        doc_with_body(&format!(
            concat!(
                r#"<w:tbl><w:tblPr><w:tblBorders>{}{}</w:tblBorders></w:tblPr>"#,
                r#"<w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/></w:tblGrid>"#,
                r#"<w:tr>{}{}</w:tr><w:tr>{}{}</w:tr></w:tbl><w:p/>"#
            ),
            edge("insideV", "single", 4, "000000"),
            edge("insideH", "single", 4, "000000"),
            tc(a, "A"),
            tc(b, "B"),
            tc(c, "C"),
            tc("", "D"),
        ))
    };
    let counts = |doc: &Document, rgb: (f64, f64, f64)| {
        let lines = lines_of_colour(doc, rgb);
        let upright = lines.iter().filter(|l| l.0.0 == l.1.0).count();
        let widest = lines.iter().map(|l| l.2).fold(0.0, f64::max);
        (upright, lines.len() - upright, widest)
    };
    let (red, blue) = ((1.0, 0.0, 0.0), (0.0, 0.0, 170.0 / 255.0));
    // (A's edge, B's edge, C's edge, the winner's colour and what it draws:
    // vertical lines, horizontal lines, widest), the other draws nothing.
    let cases = [
        // The wider of two vertical edges.
        (
            edge("right", "single", 24, "FF0000"),
            edge("left", "single", 8, "0000AA"),
            String::new(),
            (red, (1, 0, 3.0)),
            blue,
        ),
        // The same width: the darker colour.
        (
            edge("right", "single", 8, "FF0000"),
            edge("left", "single", 8, "0000AA"),
            String::new(),
            (blue, (1, 0, 1.0)),
            red,
        ),
        // A double edge outweighs a single one of its size, below it.
        (
            edge("bottom", "double", 8, "FF0000"),
            String::new(),
            edge("top", "single", 8, "0000AA"),
            (red, (0, 2, 1.0)),
            blue,
        ),
    ];
    for (a, b, c, (colour, expected), loser) in cases {
        let doc = table(&a, &b, &c);
        assert_eq!(counts(&doc, colour), expected, "{a} {b} {c}");
        assert_eq!(
            counts(&doc, loser).0 + counts(&doc, loser).1,
            0,
            "{a} {b} {c}"
        );
    }
    // A cell's own edge beats the table's, though the table's is darker.
    let doc = table(&edge("right", "single", 4, "FF0000"), "", "");
    assert_eq!(counts(&doc, red), (1, 0, 0.5));
    assert_eq!(counts(&doc, (0.0, 0.0, 0.0)).0, 1);
    // Without a conflict the inside lines are drawn once each: one vertical
    // line in each of the two rows, one horizontal line for each column.
    let doc = table("", "", "");
    assert_eq!(counts(&doc, (0.0, 0.0, 0.0)), (2, 2, 0.5));
}

#[test]
fn the_paragraphs_of_a_note_are_spaced_like_those_of_the_body() {
    let distance = |after: u32, before: u32| {
        let mut doc = doc_with_body("<w:p><w:r><w:t>Body</w:t></w:r></w:p>");
        let location = doc.paragraph_story_location(0).unwrap().unwrap();
        doc.create_footnote(&location, "Firstnote").unwrap();
        let mut package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
        let xml =
            String::from_utf8(package.get_part("/word/footnotes.xml").unwrap().to_vec()).unwrap();
        let at = xml.find("Firstnote").unwrap();
        let start = xml[..at]
            .rfind("<w:p>")
            .or_else(|| xml[..at].rfind("<w:p "))
            .unwrap();
        let end = at + xml[at..].find("</w:p>").unwrap() + "</w:p>".len();
        let first = xml[start..end].replacen(
            "<w:p>",
            &format!(r#"<w:p><w:pPr><w:spacing w:before="0" w:after="{after}"/></w:pPr>"#),
            1,
        );
        let xml = format!(
            r#"{}{first}<w:p><w:pPr><w:spacing w:before="{before}" w:after="0"/></w:pPr><w:r><w:t>Secondnote</w:t></w:r></w:p>{}"#,
            &xml[..start],
            &xml[end..]
        );
        package.set_part("/word/footnotes.xml", xml.into_bytes());
        let mut out = Cursor::new(Vec::new());
        package.write_to(&mut out).unwrap();
        let doc = Document::from_bytes(&out.into_inner()).unwrap();
        let found = baselines(&doc, &["Firstnote", "Secondnote"]);
        found[1] - found[0]
    };
    let close = |a: f64, b: f64| (a - b).abs() < 0.01;
    let flush = distance(0, 0);
    assert!(close(distance(400, 0), flush + 20.0), "{flush}");
    assert!(close(distance(0, 300), flush + 15.0), "{flush}");
    // The larger of the two, not their sum.
    assert!(close(distance(400, 300), flush + 20.0), "{flush}");
}

#[test]
fn a_no_wrap_cell_widens_its_column_in_an_autofit_table() {
    let table = |no_wrap: &str| {
        doc_with_body(&format!(
            concat!(
                r#"<w:tbl><w:tblPr><w:tblW w:w="9000" w:type="dxa"/></w:tblPr>"#,
                r#"<w:tblGrid><w:gridCol w:w="1000"/><w:gridCol w:w="8000"/></w:tblGrid><w:tr>"#,
                r#"<w:tc><w:tcPr>{}</w:tcPr><w:p><w:r><w:t>Alpha Bravo Charlie Delta</w:t></w:r></w:p></w:tc>"#,
                r#"<w:tc><w:tcPr><w:tcW w:w="8000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>Other</w:t></w:r></w:p></w:tc>"#,
                r#"</w:tr></w:tbl>"#,
            ),
            no_wrap
        ))
    };
    let on_one_line = |doc: &Document| {
        let found = placed(doc, &["Alpha", "Delta"]);
        (found[1].1 - found[0].1).abs() < 0.01
    };
    assert!(
        !on_one_line(&table("")),
        "the column wraps its words without the switch"
    );
    assert!(
        on_one_line(&table("<w:noWrap/>")),
        "and holds the line with it"
    );
    // Two cells whose longest lines do not fit the text width together share
    // it: the table does not run off the page.
    let word = |letter: &str| letter.repeat(60);
    let wide = doc_with_body(&format!(
        concat!(
            r#"<w:tbl><w:tblPr><w:tblW w:w="9000" w:type="dxa"/></w:tblPr>"#,
            r#"<w:tblGrid><w:gridCol w:w="4500"/><w:gridCol w:w="4500"/></w:tblGrid><w:tr>"#,
            r#"<w:tc><w:tcPr><w:noWrap/></w:tcPr><w:p><w:r><w:t>{}</w:t></w:r></w:p></w:tc>"#,
            r#"<w:tc><w:tcPr><w:noWrap/></w:tcPr><w:p><w:r><w:t>{}</w:t></w:r></w:p></w:tc>"#,
            r#"</w:tr></w:tbl>"#,
        ),
        word("A"),
        word("W")
    ));
    let edges = left_edges(&wide, &["AAAA", "WWWW"]);
    // The text width of the default page ends at 540 pt, the second column
    // starts well before it.
    assert!(
        edges[1].1 > edges[0].1 + 100.0 && edges[1].1 < 400.0,
        "{edges:?}"
    );
}

#[test]
fn header_text_with_no_channel_left_beside_an_object_starts_below_it() {
    // An object as wide as the text keeps it off the whole band: Word starts
    // the line below the object, where a narrow object leaves a channel and
    // the line stays beside it. Never one word per line. The object hangs
    // 20 pt above the paragraph it is anchored in, over the first.
    let rows = [
        ("square", r#"wp:wrapSquare wrapText="bothSides""#),
        ("through", r#"wp:wrapThrough wrapText="bothSides""#),
    ];
    let line_of = |wrap: &str, width: u32| {
        let header = format!(
            concat!(
                r#"<w:p><w:r><w:t>Alpha bravo charlie delta</w:t></w:r></w:p>"#,
                r#"<w:p>{}<w:r><w:t>Second</w:t></w:r></w:p>"#,
            ),
            floating_object(1, width, 762_000, -914_400, -254_000, wrap),
        );
        let doc = document_with(Story::Header, &header);
        let y = baselines(&doc, &["Alpha", "bravo", "charlie", "delta"]);
        assert!(
            y.iter().all(|line| (line - y[0]).abs() < 0.01),
            "{wrap} {width}: the words share one line: {y:?}"
        );
        y[0]
    };
    for (name, wrap) in rows {
        let beside = line_of(wrap, 914_400);
        let below = line_of(wrap, 7_000_000);
        assert!(
            below > beside + 40.0,
            "{name}: a full width object puts the line below it ({below}), a narrow one beside ({beside})"
        );
    }
}

/// Word wraps the text of the body around the objects of a header that ask
/// for it, and starts it below one as wide as the text.
#[test]
fn an_object_of_the_header_that_wraps_pushes_the_body_below_it() {
    // A full width object 100 pt tall in the header, at its top.
    let body_line = |wrap: &str| {
        let header = format!(
            r#"<w:p>{}<w:r><w:t>Head</w:t></w:r></w:p>"#,
            floating_object(1, 7_000_000, 1_270_000, 0, 0, wrap),
        );
        baselines(&document_with(Story::Header, &header), &["Body"])[0]
    };
    let free = body_line("wp:wrapNone");
    for wrap in [
        r#"wp:wrapSquare wrapText="bothSides""#,
        r#"wp:wrapThrough wrapText="bothSides""#,
        "wp:wrapTopAndBottom",
    ] {
        let pushed = body_line(wrap);
        // The header starts 36 pt down, the object is 100 pt tall.
        assert!(pushed > 36.0 + 100.0, "{wrap}: the body is at {pushed}");
        assert!(free < 100.0, "no wrap leaves the body at {free}");
    }
}

/// An object in a band of its own across the text, 20 pt above its paragraph
/// at the top of the page, is put at the top margin and not above it.
#[test]
fn a_top_and_bottom_object_is_not_placed_above_the_top_margin() {
    let text_line = |y: i32| {
        let body = format!(
            r#"<w:p>{}<w:r><w:t>Below</w:t></w:r></w:p>"#,
            floating_object(1, 914_400, 1_270_000, 0, y, "wp:wrapTopAndBottom"),
        );
        baselines(&doc_with_body(&body), &["Below"])[0]
    };
    let at_margin = text_line(0);
    // Above the margin, 20 pt, it is brought down to it: the text is as low.
    assert!(
        (text_line(-254_000) - at_margin).abs() < 0.01,
        "{} {at_margin}",
        text_line(-254_000)
    );
    // Below the margin it keeps its place, 20 pt down: the line fits above it.
    assert!(text_line(254_000) < at_margin - 20.0);
}

/// A float taller than the page leaves the text where it was: pushing the
/// line below it would draw the line off the page.
#[test]
fn a_float_taller_than_the_page_does_not_push_the_body_text_off_it() {
    let body = format!(
        r#"<w:p>{}<w:r><w:t>Below</w:t></w:r></w:p>"#,
        floating_object(
            1,
            7_000_000,
            20_000_000,
            0,
            0,
            r#"wp:wrapSquare wrapText="bothSides""#
        ),
    );
    let line = baselines(&doc_with_body(&body), &["Below"])[0];
    assert!(line < 792.0, "the text is drawn at {line}");
}

/// A paragraph that starts above a float as wide as the text keeps no line
/// in the float's band: the lines the band reaches start below it, as the first
/// line of a paragraph does, and the text goes on below.
#[test]
fn lines_after_the_first_start_below_a_float_that_leaves_no_channel() {
    let words = (1..=120)
        .map(|n| format!("word{n}"))
        .collect::<Vec<_>>()
        .join(" ");
    for wrap in [
        r#"wp:wrapSquare wrapText="bothSides""#,
        r#"wp:wrapThrough wrapText="bothSides""#,
    ] {
        // The paragraph starts at 72 pt; the object is 100 pt tall, 45 pt in.
        let body = format!(
            r#"<w:p>{}<w:r><w:t>{words}</w:t></w:r></w:p>"#,
            floating_object(1, 7_000_000, 1_270_000, 0, 571_500, wrap),
        );
        let result = doc_with_body(&body).layout_deterministic().unwrap();
        let mut baselines = Vec::new();
        oxoffice_layout::walk(
            &result.layout.pages[0].elements,
            &mut |element, transform| {
                if let oxoffice_layout::PositionedElement::Text(run) = element {
                    baselines.push(transform.apply(run.origin).y);
                }
            },
        );
        let (top, bottom) = (72.0 + 45.0, 72.0 + 45.0 + 100.0);
        let inside: Vec<_> = baselines
            .iter()
            .filter(|y| **y > top && **y < bottom)
            .collect();
        assert!(inside.is_empty(), "{wrap}: lines in the band: {inside:?}");
        assert!(baselines.iter().any(|y| *y <= top), "{wrap}: lines above");
        assert!(
            baselines.iter().any(|y| *y >= bottom),
            "{wrap}: lines below"
        );
    }
}

#[test]
fn header_text_stays_beside_an_object_unless_its_channel_is_under_a_point() {
    // The text is 468 pt wide and the object keeps 9 pt of space on its right,
    // so a width of 459 pt less the channel leaves exactly that channel.
    let first_line = |channel_pt: f64| {
        let width = ((468.0 - 9.0 - channel_pt) * 12_700.0).round() as u32;
        let header = format!(
            r#"<w:p>{}<w:r><w:t>Alpha bravo</w:t></w:r></w:p>"#,
            floating_object(
                1,
                width,
                762_000,
                0,
                0,
                r#"wp:wrapSquare wrapText="bothSides""#
            ),
        );
        baselines(&document_with(Story::Header, &header), &["A"])[0]
    };
    let beside = first_line(300.0);
    // (channel in points, the line starts below the object)
    for (channel, below) in [(0.5, true), (0.9, true), (1.1, false), (1.5, false)] {
        let line = first_line(channel);
        assert_eq!(
            line > beside + 40.0,
            below,
            "a channel of {channel} pt: the line is at {line}, beside the object at {beside}"
        );
    }
}
