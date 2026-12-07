//! Conversions to and from the web formats: `to_html`, `to_html_fragment` and
//! `to_markdown` with their diagnostics twins, and the `from_html` and
//! `from_markdown` readers with their template and image forms. Outputs are
//! read back the way a browser or a CommonMark reader would read them.

use std::collections::HashMap;
use std::io::Cursor;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use oxoffice_docx::paragraph::ParagraphRef;
use oxoffice_docx::run::RunRef;
use oxoffice_docx::{
    BreakKind, ChartData, ChartKind, Document, HtmlImageResource, Length, PictureOptions, StoryKind,
};
use oxoffice_docx_oxml::table::VMerge;
use oxoffice_opc::OpcPackage;
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use scraper::{ElementRef, Html, Selector};

use crate::support::{corpus_doc, doc_with, doc_with_body, reopen, texts};

/// A one-pixel PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

/// A 2000 by 1000 pixel PNG, wider than the text column of a new document.
const WIDE_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x07, 0xD0, 0x00, 0x00, 0x03, 0xE8, 0x01, 0x00, 0x00, 0x00, 0x00, 0xAE, 0x25, 0x58,
    0x07, 0x00, 0x00, 0x01, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0xED, 0xC1, 0x01, 0x0D, 0x00,
    0x00, 0x00, 0xC2, 0xA0, 0xF7, 0x4F, 0x6D, 0x0F, 0x07, 0x14, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0xB7, 0x01, 0xD4,
    0xA5, 0x00, 0x01, 0xEA, 0xB4, 0x17, 0x3F, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

/// A 1000 by 4000 pixel PNG, taller than the text of a page.
const TALL_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x03, 0xE8, 0x00, 0x00, 0x0F, 0xA0, 0x01, 0x00, 0x00, 0x00, 0x00, 0x41, 0x73, 0x0B,
    0x3C, 0x00, 0x00, 0x01, 0xFF, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0xED, 0xC1, 0x31, 0x01, 0x00,
    0x00, 0x00, 0xC2, 0xA0, 0xF5, 0x4F, 0x6D, 0x0C, 0x1F, 0xA0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x78, 0x1A, 0xB1, 0x29, 0x00, 0x01, 0x40, 0x49, 0x17, 0x8F, 0x00, 0x00, 0x00, 0x00,
    0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

/// One block as a CommonMark reader with GFM tables and strikethrough reads
/// it: the text of its inlines, delimiters and escapes resolved, raw HTML kept
/// as written.
#[derive(Debug, Clone, PartialEq)]
enum Read {
    Heading(usize, String),
    Paragraph(String),
    /// A list item whose text is not wrapped in a paragraph.
    Item(String),
    Code(String),
    Rule,
    Table(Vec<Vec<String>>),
}

/// The blocks a CommonMark reader reads from `markdown`, in order. Block
/// quotes are transparent: their paragraphs are listed.
fn read_markdown(markdown: &str) -> Vec<Read> {
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    let mut blocks = Vec::new();
    let mut text = String::new();
    let mut rows: Vec<Vec<String>> = Vec::new();
    for event in Parser::new_ext(markdown, options) {
        match event {
            Event::Text(t) | Event::Code(t) | Event::InlineHtml(t) | Event::Html(t) => {
                text.push_str(&t);
            }
            Event::SoftBreak | Event::HardBreak => text.push('\n'),
            Event::Rule => blocks.push(Read::Rule),
            Event::Start(Tag::TableHead | Tag::TableRow) => rows.push(Vec::new()),
            Event::End(TagEnd::TableCell) => rows
                .last_mut()
                .expect("a cell is in a row")
                .push(std::mem::take(&mut text)),
            Event::End(TagEnd::Table) => blocks.push(Read::Table(std::mem::take(&mut rows))),
            Event::End(TagEnd::Heading(level)) => {
                blocks.push(Read::Heading(level as usize, std::mem::take(&mut text)));
            }
            Event::End(TagEnd::Paragraph) => {
                blocks.push(Read::Paragraph(std::mem::take(&mut text)));
            }
            Event::End(TagEnd::Item) if !text.is_empty() => {
                blocks.push(Read::Item(std::mem::take(&mut text)));
            }
            Event::End(TagEnd::CodeBlock) => blocks.push(Read::Code(std::mem::take(&mut text))),
            _ => {}
        }
    }
    blocks
}

/// The marks a CommonMark reader puts on a stretch of text.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Marks {
    strong: bool,
    emphasis: bool,
    strike: bool,
}

/// The texts a CommonMark reader reads from `markdown`, each with its marks,
/// neighbours with the same marks joined.
fn markdown_marks(markdown: &str) -> Vec<(String, Marks)> {
    let mut marks = Marks::default();
    let mut texts: Vec<(String, Marks)> = Vec::new();
    for event in Parser::new_ext(markdown, Options::ENABLE_STRIKETHROUGH) {
        match event {
            Event::Start(Tag::Strong) => marks.strong = true,
            Event::End(TagEnd::Strong) => marks.strong = false,
            Event::Start(Tag::Emphasis) => marks.emphasis = true,
            Event::End(TagEnd::Emphasis) => marks.emphasis = false,
            Event::Start(Tag::Strikethrough) => marks.strike = true,
            Event::End(TagEnd::Strikethrough) => marks.strike = false,
            Event::Text(text) => match texts.last_mut() {
                Some((last, last_marks)) if *last_marks == marks => last.push_str(&text),
                _ => texts.push((text.to_string(), marks)),
            },
            _ => {}
        }
    }
    texts
}

/// The links and images a CommonMark reader reads from `markdown`, each as
/// `(is_image, text or alt text, destination)`.
fn markdown_targets(markdown: &str) -> Vec<(bool, String, String)> {
    let mut targets = Vec::new();
    let mut open: Option<(bool, String, String)> = None;
    for event in Parser::new_ext(markdown, Options::ENABLE_TABLES) {
        match event {
            Event::Start(Tag::Link { dest_url, .. }) => {
                open = Some((false, String::new(), dest_url.to_string()));
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                open = Some((true, String::new(), dest_url.to_string()));
            }
            Event::Text(t) | Event::Code(t) => {
                if let Some((_, text, _)) = open.as_mut() {
                    text.push_str(&t);
                }
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                targets.push(open.take().expect("a link or image is open"));
            }
            _ => {}
        }
    }
    targets
}

/// The text of an element as a reader sees it: its lines trimmed, the blank
/// ones between its blocks left out.
fn element_text(element: ElementRef<'_>) -> String {
    element
        .text()
        .collect::<String>()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn attributes(element: ElementRef<'_>) -> HashMap<String, String> {
    element
        .value()
        .attrs()
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

/// The elements `selector` picks in `html`, each as its text and its
/// attributes, as a browser parses them.
fn html_elements(html: &str, selector: &str) -> Vec<(String, HashMap<String, String>)> {
    let dom = Html::parse_fragment(html);
    let selector = Selector::parse(selector).expect("a valid selector");
    dom.select(&selector)
        .map(|element| (element_text(element), attributes(element)))
        .collect()
}

/// The texts of the elements `selector` picks in `html`.
fn html_texts(html: &str, selector: &str) -> Vec<String> {
    html_elements(html, selector)
        .into_iter()
        .map(|(text, _)| text)
        .collect()
}

/// The cell texts of each row of the first top-level table of `html`, as a
/// browser parses them.
fn html_table_rows(html: &str) -> Vec<Vec<(String, HashMap<String, String>)>> {
    let dom = Html::parse_fragment(html);
    let table = dom
        .select(&Selector::parse("table").unwrap())
        .next()
        .expect("the HTML holds a table");
    let rows = Selector::parse(":scope > tbody > tr, :scope > tr").unwrap();
    let cells = Selector::parse(":scope > td, :scope > th").unwrap();
    table
        .select(&rows)
        .map(|row| {
            row.select(&cells)
                .map(|cell| (element_text(cell), attributes(cell)))
                .collect()
        })
        .collect()
}

/// The first run of `paragraph` whose text is `text`.
fn run_with_text<'a>(paragraph: &'a ParagraphRef<'a>, text: &str) -> RunRef<'a> {
    paragraph
        .runs()
        .find(|run| run.text() == text)
        .unwrap_or_else(|| panic!("a run reads {text:?}"))
}

/// A 3x3 table whose cells read `r{row}{column}`, in a new document.
fn three_by_three(doc: &mut Document) -> oxoffice_docx::Table<'_> {
    let mut table = doc.add_table(3, 3);
    for row in 0..3 {
        for column in 0..3 {
            table
                .cell(row, column)
                .unwrap()
                .set_text(&format!("r{row}{column}"));
        }
    }
    table
}

/// Picture options of a 10 pt square with this alt text.
fn picture_options(description: Option<&str>) -> PictureOptions {
    PictureOptions {
        width: Length::pt(10.0),
        height: Length::pt(10.0),
        crop: None,
        anchor: None,
        name: None,
        description: description.map(str::to_owned),
        title: None,
        decorative: false,
    }
}

fn body_story(doc: &Document) -> oxoffice_docx::StoryId {
    doc.stories()
        .expect("stories are listed")
        .into_iter()
        .find(|story| story.kind() == StoryKind::Body)
        .expect("the document has a body")
}

// ---- Exports: page, fragment and Markdown ----

#[test]
fn headings_export_at_the_level_their_style_or_outline_level_gives() {
    let mut body = String::new();
    for level in 1..=6 {
        body.push_str(&format!(
            r#"<w:p><w:pPr><w:pStyle w:val="Heading{level}"/></w:pPr><w:r><w:t>Level {level}</w:t></w:r></w:p>"#
        ));
    }
    body.push_str(
        r#"<w:p><w:pPr><w:outlineLvl w:val="2"/></w:pPr><w:r><w:t>Outline three</w:t></w:r></w:p>"#,
    );
    body.push_str(r#"<w:p><w:r><w:t>Body</w:t></w:r></w:p>"#);
    let doc = reopen(&mut doc_with_body(&body));

    let html = doc.to_html_fragment();
    let mut expected = String::new();
    for level in 1..=6 {
        expected.push_str(&format!("<h{level}>Level {level}</h{level}>\n"));
    }
    expected.push_str("<h3>Outline three</h3>\n<p>Body</p>\n");
    assert_eq!(html, expected);

    let mut expected: Vec<Read> = (1..=6)
        .map(|level| Read::Heading(level, format!("Level {level}")))
        .collect();
    expected.push(Read::Heading(3, "Outline three".to_owned()));
    expected.push(Read::Paragraph("Body".to_owned()));
    assert_eq!(read_markdown(&doc.to_markdown()), expected);
}

#[test]
fn inline_formats_become_html_elements_and_markdown_spells_bold_italic_and_strike() {
    let mut doc = Document::new();
    {
        let mut paragraph = doc.add_paragraph("");
        paragraph.add_run("bold").bold(true);
        paragraph.add_run(" ");
        paragraph.add_run("italic").italic(true);
        paragraph.add_run(" ");
        paragraph.add_run("both").bold(true).italic(true);
        paragraph.add_run(" ");
        paragraph.add_run("under").underline(true);
        paragraph.add_run(" ");
        paragraph.add_run("strike").strike(true);
        paragraph.add_run(" x");
        paragraph.add_run("2").superscript();
        paragraph.add_run(" H");
        paragraph.add_run("2").subscript();
        paragraph.add_run("O ");
        paragraph.add_run("red").color("FF0000");
    }
    let doc = reopen(&mut doc);
    assert_eq!(
        doc.to_html_fragment(),
        "<p><strong>bold</strong> <em>italic</em> <strong><em>both</em></strong> <u>under</u> \
         <s>strike</s> x<sup>2</sup> H<sub>2</sub>O <span style=\"color:#FF0000\">red</span></p>\n"
    );
    // Markdown spells bold, italic and strikethrough; the other formats are
    // written as plain text.
    let markdown = doc.to_markdown();
    assert_eq!(
        read_markdown(&markdown),
        [Read::Paragraph(
            "bold italic both under strike x2 H2O red".to_owned()
        )]
    );
    // A space between two marked runs may take either side's marks.
    let marked: Vec<(String, Marks)> = markdown_marks(&markdown)
        .into_iter()
        .filter(|(text, _)| !text.trim().is_empty())
        .map(|(text, marks)| (text.trim().to_owned(), marks))
        .collect();
    let plain = Marks::default();
    assert_eq!(
        marked,
        [
            (
                "bold",
                Marks {
                    strong: true,
                    ..plain
                }
            ),
            (
                "italic",
                Marks {
                    emphasis: true,
                    ..plain
                }
            ),
            (
                "both",
                Marks {
                    strong: true,
                    emphasis: true,
                    ..plain
                }
            ),
            ("under", plain),
            (
                "strike",
                Marks {
                    strike: true,
                    ..plain
                }
            ),
            ("x2 H2O red", plain),
        ]
        .map(|(text, marks)| (text.to_owned(), marks)),
        "{markdown}"
    );
}

// ---- Escaping and sanitizing ----

#[test]
fn html_escapes_markup_so_a_browser_reads_back_the_text() {
    let lines = [
        "a < b && c > d",
        "\"double\" and 'single' quotes",
        "<script>alert(1)</script>",
        "&copy; is written as text",
    ];
    let doc = reopen(&mut doc_with(&lines));
    let html = doc.to_html_fragment();
    assert_eq!(html_texts(&html, "p"), lines);
    assert!(html_elements(&html, "script").is_empty(), "{html}");
    assert!(
        html.contains("<p>&lt;script&gt;alert(1)&lt;/script&gt;</p>"),
        "{html}"
    );
}

#[test]
fn markdown_escapes_an_entity_reference_written_as_text() {
    let line = "&copy; 2026, &#42; and &amp;";
    let doc = reopen(&mut doc_with(&[line]));
    let markdown = doc.to_markdown();
    assert_eq!(
        read_markdown(&markdown),
        [Read::Paragraph(line.to_owned())],
        "a CommonMark reader reads an entity reference written as text as another character: \
         {markdown:?}"
    );
    // An `&` that starts no reference is left as it is, at the end of a
    // paragraph too.
    let plain = reopen(&mut doc_with(&["R&D & sales", "Head of R&D"])).to_markdown();
    assert_eq!(plain.trim_end(), "R&D & sales\n\nHead of R&D");
}

#[test]
fn a_paragraph_starting_with_a_tab_stays_a_paragraph_in_markdown() {
    let doc = reopen(&mut doc_with(&[
        "\tIndented by a tab",
        "    Indented by four spaces",
        "Plain",
    ]));
    assert_eq!(texts(&doc)[0], "\tIndented by a tab");
    let markdown = doc.to_markdown();
    let read = read_markdown(&markdown);
    let paragraphs: Vec<String> = read
        .iter()
        .filter_map(|block| match block {
            Read::Paragraph(text) => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        paragraphs,
        [
            "\tIndented by a tab",
            "    Indented by four spaces",
            "Plain"
        ],
        "a paragraph that starts with a tab is read as a code block: {read:?}"
    );
}

#[test]
fn markdown_escapes_a_character_reference_in_split_runs_alt_text_and_links() {
    // Word splits runs around a word it flags: "&", "nbsp" and ";" in runs
    // of their own still make a reference once written one after another.
    let doc = reopen(&mut doc_with_body(
        r#"<w:p><w:r><w:t>&amp;</w:t></w:r><w:r><w:t>nbsp</w:t></w:r><w:r><w:t>;</w:t></w:r></w:p>"#,
    ));
    assert_eq!(
        read_markdown(&doc.to_markdown()),
        [Read::Paragraph("&nbsp;".to_owned())]
    );

    let mut doc = Document::new();
    let link = doc.add_hyperlink_relationship("https://example.com/?a=1&amp;b=2");
    doc.add_paragraph("See ")
        .add_hyperlink("&copy; terms", &link);
    let body = body_story(&doc);
    doc.add_picture_with_options(&body, PNG, "dot.png", picture_options(Some("&copy; logo")))
        .unwrap();
    let doc = reopen(&mut doc);
    let targets = markdown_targets(&doc.to_markdown());
    assert_eq!(
        targets[0],
        (
            false,
            "&copy; terms".to_owned(),
            "https://example.com/?a=1&amp;b=2".to_owned()
        )
    );
    assert_eq!(targets[1].1, "&copy; logo");
}

#[test]
fn a_break_that_clears_floats_keeps_its_side_in_html_and_rtf() {
    let doc = doc_with_body(concat!(
        r#"<w:p><w:r><w:t>a</w:t><w:br w:type="textWrapping" w:clear="left"/>"#,
        r#"<w:t>b</w:t><w:br w:type="textWrapping" w:clear="right"/>"#,
        r#"<w:t>c</w:t><w:br w:type="textWrapping" w:clear="all"/>"#,
        r#"<w:t>d</w:t><w:br/><w:t>e</w:t></w:r></w:p>"#,
    ));
    let styles: Vec<_> = html_elements(&doc.to_html_fragment(), "br")
        .into_iter()
        .map(|(_, attributes)| attributes.get("style").cloned())
        .collect();
    assert_eq!(
        styles,
        [
            Some("clear: left".to_owned()),
            Some("clear: right".to_owned()),
            Some("clear: both".to_owned()),
            None,
        ]
    );
    // RTF spells the side before the break, as LibreOffice reads it.
    let rtf = String::from_utf8(doc.to_rtf_bytes().unwrap().bytes).unwrap();
    assert!(
        rtf.contains(r"a\lbr1\line b\lbr2\line c\lbr3\line d\line e"),
        "{rtf}"
    );
    // Markdown has no side: each is a line break.
    assert_eq!(
        read_markdown(&doc.to_markdown()),
        [Read::Paragraph("a\nb\nc\nd\ne".to_owned())]
    );
}

#[test]
fn two_line_breaks_in_a_row_stay_one_paragraph_in_markdown() {
    let mut doc = Document::new();
    {
        let mut paragraph = doc.add_paragraph("");
        let mut run = paragraph.add_run("a");
        run.add_break(BreakKind::Line);
        run.add_break(BreakKind::Line);
        run.add_text("b");
    }
    let doc = reopen(&mut doc);
    let read = read_markdown(&doc.to_markdown());
    assert_eq!(read, [Read::Paragraph("a\n\nb".to_owned())]);
}

#[test]
fn a_described_picture_has_one_alt_attribute_in_epub() {
    let mut doc = Document::new();
    let body = body_story(&doc);
    doc.add_picture_with_options(&body, PNG, "dot.png", picture_options(Some("A red dot")))
        .unwrap();
    let body = body_story(&doc);
    doc.add_picture_with_options(&body, PNG, "plain.png", picture_options(Some("")))
        .unwrap();
    let doc = reopen(&mut doc);
    let epub = doc.to_epub_bytes().unwrap();
    let mut archive = zip::ZipArchive::new(Cursor::new(epub.bytes)).unwrap();
    let mut images = Vec::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let name = entry.name().unwrap().into_owned();
        if !name.ends_with(".xhtml") {
            continue;
        }
        let mut xhtml = String::new();
        std::io::Read::read_to_string(&mut entry, &mut xhtml).unwrap();
        images.extend(xhtml.match_indices("<img").map(|(at, _)| {
            let end = xhtml[at..].find('>').unwrap() + at;
            xhtml[at..=end].to_owned()
        }));
    }
    assert_eq!(images.len(), 2, "{images:?}");
    for (image, alt) in images.iter().zip(["alt=\"A red dot\"", "alt=\"\""]) {
        assert_eq!(image.matches(" alt=").count(), 1, "{image}");
        assert!(image.contains(alt), "{image}");
        assert!(image.ends_with(" style=\"max-width:100%\"/>"), "{image}");
    }
}

#[test]
fn links_keep_their_url_and_an_unsafe_scheme_keeps_only_its_text() {
    let mut doc = Document::new();
    let query = doc.add_hyperlink_relationship("https://example.com/a?b=c&d=e");
    doc.add_paragraph("See ").add_hyperlink("the query", &query);
    let parenthesis = doc.add_hyperlink_relationship("https://example.com/a_(b)");
    doc.add_paragraph("See ")
        .add_hyperlink("the parenthesis", &parenthesis);
    let mail = doc.add_hyperlink_relationship("mailto:team@example.com");
    doc.add_paragraph("Write to ")
        .add_hyperlink("the team", &mail);
    let script = doc.add_hyperlink_relationship("javascript:alert(1)");
    doc.add_paragraph("Do not ")
        .add_hyperlink("run this", &script);
    let doc = reopen(&mut doc);
    assert_eq!(
        doc.hyperlink_url(&script).as_deref(),
        Some("javascript:alert(1)")
    );

    let html = doc.to_html_fragment();
    let links: Vec<(String, Option<String>)> = html_elements(&html, "a")
        .into_iter()
        .map(|(text, attributes)| (text, attributes.get("href").cloned()))
        .collect();
    let expected = [
        ("the query", "https://example.com/a?b=c&d=e"),
        ("the parenthesis", "https://example.com/a_(b)"),
        ("the team", "mailto:team@example.com"),
    ];
    assert_eq!(
        links,
        expected.map(|(text, url)| (text.to_owned(), Some(url.to_owned())))
    );
    assert_eq!(html_texts(&html, "p")[3], "Do not run this");
    assert!(!html.contains("javascript"), "{html}");

    let markdown = doc.to_markdown();
    assert_eq!(
        markdown_targets(&markdown),
        expected.map(|(text, url)| (false, text.to_owned(), url.to_owned()))
    );
    assert_eq!(
        read_markdown(&markdown)[3],
        Read::Paragraph("Do not run this".to_owned())
    );
    assert!(!markdown.contains("javascript"), "{markdown}");
}

#[test]
fn values_from_the_file_cannot_inject_markup_into_html_attributes() {
    let doc = reopen(&mut doc_with_body(concat!(
        r#"<w:p><w:pPr><w:shd w:val="clear" w:fill="00FF00;background:url(x)"/></w:pPr>"#,
        r#"<w:r><w:rPr><w:rFonts w:ascii="Arial&quot; onmouseover=&quot;alert(1)"/>"#,
        r#"<w:color w:val="red;} body{display:none}"/>"#,
        r#"<w:shd w:val="clear" w:fill="FF0000&quot; onclick=&quot;steal()"/></w:rPr><w:t>hostile</w:t></w:r>"#,
        r#"<w:r><w:rPr><w:rFonts w:ascii="Arial"/><w:color w:val="FF0000"/>"#,
        r#"<w:shd w:val="clear" w:fill="FFFF00"/></w:rPr><w:t>safe</w:t></w:r></w:p>"#,
    )));
    // The hostile values reach the document model...
    let paragraph = doc.paragraph(0).unwrap();
    let hostile = run_with_text(&paragraph, "hostile");
    assert!(hostile.font_name().unwrap().contains("onmouseover"));
    assert!(hostile.color().unwrap().contains("display:none"));
    assert!(hostile.shading_fill().unwrap().contains("onclick"));
    let html = doc.to_html_fragment();
    // ...the well-formed values are written...
    assert!(
        html.contains(
            "<span style=\"font-family:&#39;Arial&#39;;color:#FF0000;background-color:#FFFF00\">safe</span>"
        ),
        "{html}"
    );
    // ...and the hostile ones add no attribute and no declaration.
    for (text, attributes) in html_elements(&html, "*") {
        for (name, value) in &attributes {
            assert!(
                name == "style" && !value.contains("url(") && !value.contains("display"),
                "{text:?} carries {name}={value:?}"
            );
        }
    }
    assert_eq!(html_texts(&html, "p"), ["hostilesafe"]);

    // A single-quoted attribute hands a literal quote to the reader (and no
    // other character the font check refuses); a save writes it as &quot;,
    // which reads back as the same quote.
    let mut quoted = doc_with_body(concat!(
        r#"<w:p><w:r><w:rPr><w:rFonts w:ascii='Arial" onmouseover="steal'/></w:rPr>"#,
        r#"<w:t>quoted</w:t></w:r></w:p>"#,
    ));
    let paragraph = quoted.paragraph(0).unwrap();
    assert_eq!(
        run_with_text(&paragraph, "quoted").font_name(),
        Some("Arial\" onmouseover=\"steal")
    );
    let html = quoted.to_html_fragment();
    for (text, attributes) in html_elements(&html, "*") {
        for name in attributes.keys() {
            assert_eq!(name, "style", "{text:?} carries {name}: {html}");
        }
    }
    assert_eq!(html_texts(&html, "p"), ["quoted"]);
    let quoted = reopen(&mut quoted);
    let paragraph = quoted.paragraph(0).unwrap();
    assert_eq!(
        run_with_text(&paragraph, "quoted").font_name(),
        Some("Arial\" onmouseover=\"steal")
    );
}

#[test]
fn tracked_changes_and_content_controls_export_as_what_the_text_readers_read() {
    let tracked = concat!(
        r#"<w:p><w:r><w:t xml:space="preserve">Keep </w:t></w:r>"#,
        r#"<w:ins w:id="1" w:author="Ada"><w:r><w:t>added</w:t></w:r></w:ins>"#,
        r#"<w:del w:id="2" w:author="Ada"><w:r><w:delText>removed</w:delText></w:r></w:del></w:p>"#,
        r#"<w:tbl><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid>"#,
        r#"<w:tr><w:tc><w:p><w:r><w:t>KEPT</w:t></w:r></w:p></w:tc></w:tr>"#,
        r#"<w:tr><w:trPr><w:del w:id="3" w:author="Ada"/></w:trPr><w:tc><w:p><w:r><w:t>GONE</w:t></w:r></w:p></w:tc></w:tr>"#,
        r#"</w:tbl><w:p><w:r><w:t>End</w:t></w:r></w:p>"#,
    );
    let doc = reopen(&mut doc_with_body(tracked));
    let mut accepted = reopen(&mut doc_with_body(tracked));
    assert_eq!(accepted.accept_all().unwrap(), 3);
    let accepted = reopen(&mut accepted);
    let html = doc.to_html_fragment();
    let markdown = doc.to_markdown();
    assert_eq!(html, accepted.to_html_fragment());
    assert_eq!(markdown, accepted.to_markdown());
    assert!(html.starts_with("<p>Keep added</p>\n"), "{html}");
    assert_eq!(html_texts(&html, "td"), ["KEPT"]);
    for gone in ["removed", "GONE"] {
        assert!(!html.contains(gone) && !markdown.contains(gone), "{gone}");
    }

    // A block, a run and a cell control are written as what they wrap.
    let controlled = doc_with_body(concat!(
        r#"<w:sdt><w:sdtPr><w:alias w:val="Block"/><w:tag w:val="block"/></w:sdtPr><w:sdtContent>"#,
        r#"<w:p><w:r><w:t>In a block control</w:t></w:r></w:p></w:sdtContent></w:sdt>"#,
        r#"<w:p><w:r><w:t xml:space="preserve">Inline </w:t></w:r><w:sdt><w:sdtPr><w:tag w:val="run"/></w:sdtPr>"#,
        r#"<w:sdtContent><w:r><w:rPr><w:b/></w:rPr><w:t>control</w:t></w:r></w:sdtContent></w:sdt></w:p>"#,
        r#"<w:tbl><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:sdt><w:sdtPr><w:tag w:val="cell"/></w:sdtPr>"#,
        r#"<w:sdtContent><w:tc><w:p><w:r><w:t>In a cell control</w:t></w:r></w:p></w:tc></w:sdtContent></w:sdt></w:tr></w:tbl>"#,
    ));
    let plain = doc_with_body(concat!(
        r#"<w:p><w:r><w:t>In a block control</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t xml:space="preserve">Inline </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>control</w:t></w:r></w:p>"#,
        r#"<w:tbl><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr>"#,
        r#"<w:tc><w:p><w:r><w:t>In a cell control</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
    ));
    let controlled = reopen(&mut { controlled });
    let html = controlled.to_html_fragment();
    assert_eq!(html, reopen(&mut { plain }).to_html_fragment());
    assert!(
        html.starts_with("<p>In a block control</p>\n<p>Inline <strong>control</strong></p>\n"),
        "{html}"
    );
    assert_eq!(
        read_markdown(&controlled.to_markdown()),
        [
            Read::Paragraph("In a block control".to_owned()),
            Read::Paragraph("Inline control".to_owned()),
            Read::Table(vec![vec!["In a cell control".to_owned()]]),
        ]
    );
}

#[test]
fn fields_export_their_cached_results() {
    let mut doc = doc_with_body(concat!(
        r#"<w:p><w:r><w:t xml:space="preserve">Page </w:t></w:r>"#,
        r#"<w:fldSimple w:instr=" PAGE "><w:r><w:t>7</w:t></w:r></w:fldSimple>"#,
        r#"<w:r><w:t xml:space="preserve"> of </w:t></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> NUMPAGES </w:instrText></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>9</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
    ));
    doc.add_paragraph("By ")
        .add_run("")
        .add_field("AUTHOR", "Ada Lovelace")
        .unwrap();
    let doc = reopen(&mut doc);
    let html = doc.to_html_fragment();
    assert_eq!(html, "<p>Page 7 of 9</p>\n<p>By Ada Lovelace</p>\n");
    let markdown = doc.to_markdown();
    assert_eq!(
        read_markdown(&markdown),
        [
            Read::Paragraph("Page 7 of 9".to_owned()),
            Read::Paragraph("By Ada Lovelace".to_owned()),
        ]
    );
    for instruction in ["PAGE", "NUMPAGES", "AUTHOR"] {
        assert!(!markdown.contains(instruction), "{markdown}");
    }
}

#[test]
fn line_breaks_tabs_and_page_breaks_keep_their_place() {
    let mut doc = Document::new();
    {
        let mut paragraph = doc.add_paragraph("");
        let mut run = paragraph.add_run("line1");
        run.add_break(BreakKind::Line);
        run.add_text("line2");
        run.add_tab();
        run.add_text("tabbed");
    }
    {
        let mut paragraph = doc.add_paragraph("");
        let mut run = paragraph.add_run("before break");
        run.add_break(BreakKind::Page);
        run.add_text("after break");
    }
    let doc = reopen(&mut doc);

    let html = doc.to_html_fragment();
    assert!(html.starts_with("<p>line1<br>line2"), "{html}");
    let first = &html_texts(&html, "p")[0];
    let between = first
        .strip_prefix("line1line2")
        .and_then(|rest| rest.strip_suffix("tabbed"))
        .unwrap_or_else(|| panic!("{first:?}"));
    assert!(
        !between.is_empty() && between.chars().all(char::is_whitespace),
        "the tab is written as space: {between:?}"
    );
    let before = html
        .find("before break")
        .expect("text before the page break");
    let rule = html.find("<hr").expect("a rule for the page break");
    let after = html.find("after break").expect("text after the page break");
    assert!(before < rule && rule < after, "{html}");

    // A hard line break is two spaces and a new line, a page break a
    // thematic break between blank lines.
    let markdown = doc.to_markdown();
    assert_eq!(
        markdown,
        "line1  \nline2\ttabbed\n\nbefore break\n\n---\n\nafter break\n\n"
    );
    assert_eq!(
        read_markdown(&markdown),
        [
            Read::Paragraph("line1\nline2\ttabbed".to_owned()),
            Read::Paragraph("before break".to_owned()),
            Read::Rule,
            Read::Paragraph("after break".to_owned()),
        ]
    );
}

// ---- Pictures ----

// ---- Tables ----

#[test]
fn merged_cells_become_spans_in_html_and_keep_their_text_in_markdown() {
    let mut doc = Document::new();
    {
        let mut table = three_by_three(&mut doc);
        table.merge_cells((0, 1), (0, 2)).unwrap();
        table.merge_cells((1, 0), (2, 0)).unwrap();
    }
    {
        let mut table = doc.add_table(1, 2);
        table.cell(0, 0).unwrap().set_text("outer");
        table
            .cell(0, 1)
            .unwrap()
            .add_table(1, 1)
            .cell(0, 0)
            .unwrap()
            .set_text("inner");
    }
    let doc = reopen(&mut doc);
    let table = doc.table(0).unwrap();
    assert_eq!(table.cell(0, 1).unwrap().grid_span(), Some(2));
    assert!(matches!(
        table.row(2).unwrap().cell(0).unwrap().v_merge(),
        Some(VMerge::Continue)
    ));

    let html = doc.to_html_fragment();
    // Each cell as its text, its column span and its row span.
    type Spanned = (String, Option<String>, Option<String>);
    let cells: Vec<Vec<Spanned>> = html_table_rows(&html)
        .into_iter()
        .map(|row| {
            row.into_iter()
                .map(|(text, attributes)| {
                    (
                        text,
                        attributes.get("colspan").cloned(),
                        attributes.get("rowspan").cloned(),
                    )
                })
                .collect()
        })
        .collect();
    let cell = |text: &str, colspan: Option<&str>, rowspan: Option<&str>| {
        (
            text.to_owned(),
            colspan.map(str::to_owned),
            rowspan.map(str::to_owned),
        )
    };
    assert_eq!(
        cells,
        [
            vec![cell("r00", None, None), cell("r01\nr02", Some("2"), None)],
            vec![
                cell("r10\nr20", None, Some("2")),
                cell("r11", None, None),
                cell("r12", None, None),
            ],
            vec![cell("r21", None, None), cell("r22", None, None)],
        ]
    );
    // A nested table stays inside its cell.
    assert_eq!(html_texts(&html, "td td"), ["inner"]);

    // Markdown keeps a merged cell's text in its first column.
    let read = read_markdown(&doc.to_markdown());
    let Read::Table(rows) = &read[0] else {
        panic!("{read:?}")
    };
    let rows: Vec<Vec<&str>> = rows
        .iter()
        .map(|row| row.iter().map(String::as_str).collect())
        .collect();
    assert_eq!(
        rows,
        [
            ["r00", "r01 r02", ""],
            ["r10 r20", "r11", "r12"],
            ["", "r21", "r22"],
        ]
    );
}

/// A table of three grid columns whose rows are `rows`, each a row's XML
/// inside `w:tr`.
fn three_column_table(rows: &[&str]) -> String {
    format!(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid>{}</w:tbl><w:p/>"#,
        rows.iter()
            .map(|row| format!("<w:tr>{row}</w:tr>"))
            .collect::<String>()
    )
}

/// A cell holding `text`, with `properties` inside its `w:tcPr`.
fn table_cell(properties: &str, text: &str) -> String {
    format!(r#"<w:tc><w:tcPr>{properties}</w:tcPr><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc>"#)
}

#[test]
fn markdown_places_cells_by_grid_column_and_aligns_columns_by_their_header() {
    let header = format!(
        "{}{}",
        table_cell(r#"<w:gridSpan w:val="2"/>"#, "A")
            .replace("<w:p>", r#"<w:p><w:pPr><w:jc w:val="center"/></w:pPr>"#),
        table_cell("", "B").replace("<w:p>", r#"<w:p><w:pPr><w:jc w:val="right"/></w:pPr>"#)
    );
    let omitted = format!(
        r#"<w:trPr><w:gridBefore w:val="1"/></w:trPr>{}{}"#,
        table_cell("", "x"),
        table_cell("", "y")
    );
    let doc = reopen(&mut doc_with_body(&three_column_table(&[
        &header, &omitted,
    ])));
    let markdown = doc.to_markdown();
    let read = read_markdown(&markdown);
    let Read::Table(rows) = &read[0] else {
        panic!("{read:?}")
    };
    assert_eq!(rows[0], ["A", "", "B"]);
    assert_eq!(rows[1], ["", "x", "y"]);
    assert_eq!(
        markdown.lines().nth(1),
        Some("| :---: | --- | ---: |"),
        "{markdown}"
    );
}

// ---- Charts ----

#[test]
fn charts_export_as_data_tables_and_an_unreadable_chart_is_diagnosed() {
    // Word's manual: a line chart with a title.
    let manual = corpus_doc("word/manual.docx");
    let (html, diagnostics) = manual.to_html_fragment_with_diagnostics();
    assert_eq!(diagnostics, Vec::<String>::new());
    assert_eq!(
        html_texts(&html, "p.chart-title"),
        ["Runtime by temperature"]
    );
    let data = html_elements(&html, "table.chart-data tr");
    assert_eq!(data.len(), 8);
    assert_eq!(
        html_texts(&html, "table.chart-data th"),
        ["", "Standard model (h)", "Extended battery (h)"]
    );
    assert_eq!(
        html_texts(&html, "table.chart-data td")[..3],
        ["-20 °C", "5.1", "9"]
    );
    let read = read_markdown(&manual.to_markdown());
    let title = read
        .iter()
        .position(|block| *block == Read::Paragraph("Runtime by temperature".to_owned()))
        .expect("the chart title is a paragraph");
    let Read::Table(rows) = &read[title + 1] else {
        panic!("{read:?}")
    };
    assert_eq!(rows[0], ["", "Standard model (h)", "Extended battery (h)"]);
    assert_eq!(rows[1], ["-20 °C", "5.1", "9"]);
    assert_eq!(rows.len(), 8);

    // A chart part without a chart is left out and reported.
    let mut doc = doc_with(&["Intro"]);
    let data = ChartData {
        categories: vec!["Q1".into()],
        series: vec![("Sales".into(), vec![1.5])],
        ..Default::default()
    };
    doc.add_chart(ChartKind::Bar, Length::pt(200.0), Length::pt(100.0), &data)
        .unwrap();
    let mut package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    let relationship = package
        .get_part_rels("/word/document.xml")
        .unwrap()
        .items
        .iter()
        .find(|rel| rel.rel_type.ends_with("/chart"))
        .expect("a chart relationship")
        .clone();
    package.set_part(
        &OpcPackage::resolve_rel_target("/word/document.xml", &relationship.target),
        br#"<?xml version="1.0" encoding="UTF-8"?><c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"/>"#.to_vec(),
    );
    let mut bytes = Cursor::new(Vec::new());
    package.write_to(&mut bytes).unwrap();
    let broken = Document::from_bytes(&bytes.into_inner()).unwrap();
    let (html, diagnostics) = broken.to_html_with_diagnostics();
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert!(
        diagnostics[0].starts_with(&format!(
            "chart relationship {}: chart table omitted",
            relationship.id
        )),
        "{diagnostics:?}"
    );
    assert!(!html.contains("chart-data"), "{html}");
    assert_eq!(html_texts(&html, "p")[0], "Intro");
    assert_eq!(broken.to_html_fragment_with_diagnostics().1, diagnostics);
    assert_eq!(broken.to_markdown_with_diagnostics().1, diagnostics);
}

// ---- Stories other than the body ----

#[test]
fn rtf_odt_and_epub_report_bookmarks_between_paragraphs_as_dropped_bookmarks() {
    // Google Docs writes a heading bookmark's start between paragraphs; a
    // table cell can hold one too.
    let doc = reopen(&mut doc_with_body(concat!(
        r#"<w:bookmarkStart w:id="1" w:name="_Toc1"/><w:p><w:r><w:t>Title</w:t></w:r><w:bookmarkEnd w:id="1"/></w:p>"#,
        r#"<w:tbl><w:tr><w:tc><w:bookmarkStart w:id="2" w:name="Cell"/><w:p><w:r><w:t>In cell</w:t></w:r></w:p>"#,
        r#"<w:bookmarkEnd w:id="2"/></w:tc></w:tr><w:tr><w:tc><w:sdt><w:sdtContent>"#,
        r#"<w:bookmarkStart w:id="3" w:name="InControl"/><w:p><w:r><w:t>c</w:t></w:r><w:bookmarkEnd w:id="3"/></w:p>"#,
        r#"</w:sdtContent></w:sdt></w:tc></w:tr></w:tbl><w:p/>"#,
    )));
    let check = |messages: Vec<String>, format: &str| {
        let bookmarks = messages
            .iter()
            .filter(|message| message.starts_with("bookmark marker") && message.contains(format))
            .count();
        // The body start and the end inside its paragraph, the cell's start
        // and end, and the start in the cell's control and its end.
        assert_eq!(bookmarks, 6, "{format}: {messages:?}");
        assert!(
            !messages.iter().any(|message| {
                message.starts_with("unmodelled body XML")
                    || message.starts_with("unmodelled table-cell XML")
            }),
            "{format}: {messages:?}"
        );
    };
    check(
        doc.to_rtf_bytes()
            .unwrap()
            .diagnostics
            .into_iter()
            .map(|d| d.message)
            .collect(),
        "RTF",
    );
    check(
        doc.to_odt_bytes()
            .unwrap()
            .diagnostics
            .into_iter()
            .map(|d| d.message)
            .collect(),
        "ODT",
    );
    check(
        doc.to_epub_bytes()
            .unwrap()
            .diagnostics
            .into_iter()
            .map(|d| d.message)
            .collect(),
        "EPUB",
    );
}

/// The XHTML of every chapter of an EPUB, joined.
fn epub_chapters(bytes: Vec<u8>) -> String {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut chapters = String::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        if entry.name().unwrap().ends_with(".xhtml") {
            std::io::Read::read_to_string(&mut entry, &mut chapters).unwrap();
        }
    }
    chapters
}

#[test]
fn shading_and_highlight_export_as_the_pdf_paints_them() {
    let doc = doc_with_body(concat!(
        // A percentage pattern mixes its colour into the fill: 25 % black
        // over white is BFBFBF.
        r#"<w:p><w:pPr><w:shd w:val="pct25" w:color="000000" w:fill="FFFFFF"/></w:pPr>"#,
        r#"<w:r><w:rPr><w:shd w:val="clear" w:color="auto" w:fill="C6EFCE"/></w:rPr><w:t xml:space="preserve">Done </w:t></w:r>"#,
        r#"<w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr><w:t xml:space="preserve">Marked </w:t></w:r>"#,
        // The highlight is drawn over the shading, in Word's dark blue, and
        // automatic text turns white on it.
        r#"<w:r><w:rPr><w:highlight w:val="darkBlue"/><w:shd w:val="clear" w:fill="FFC7CE"/></w:rPr><w:t xml:space="preserve">Both </w:t></w:r>"#,
        // A solid pattern paints its foreground colour.
        r#"<w:r><w:rPr><w:shd w:val="solid" w:color="1F3864" w:fill="FFFFFF"/></w:rPr><w:t>Solid</w:t></w:r></w:p>"#,
        r#"<w:tbl><w:tblPr><w:shd w:val="clear" w:fill="E7E6E6"/></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid>"#,
        r#"<w:tr><w:tc><w:p><w:r><w:t>Table</w:t></w:r></w:p></w:tc>"#,
        r#"<w:tc><w:tcPr><w:shd w:val="pct25" w:color="FF0000" w:fill="FFFFFF"/></w:tcPr><w:p><w:r><w:t>Cell</w:t></w:r></w:p></w:tc></w:tr>"#,
        r#"<w:tr><w:tc><w:tcPr><w:shd w:val="clear" w:fill="1F3864"/></w:tcPr><w:p><w:r><w:t>Dark</w:t></w:r></w:p></w:tc>"#,
        r#"<w:tc><w:p><w:r><w:t>Plain</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
        // A cell's own automatic shading replaces the table's dark one.
        r#"<w:tbl><w:tblPr><w:shd w:val="clear" w:fill="1F3864"/></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid>"#,
        r#"<w:tr><w:tc><w:tcPr><w:shd w:val="clear" w:fill="auto"/></w:tcPr><w:p><w:r><w:t>Own</w:t></w:r></w:p></w:tc>"#,
        r#"<w:tc><w:p><w:r><w:t>Inherited</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
    ));
    let styles = |html: &str, selector: &str| -> HashMap<String, String> {
        html_elements(html, selector)
            .into_iter()
            .map(|(text, attributes)| {
                (
                    text.trim().to_owned(),
                    attributes.get("style").cloned().unwrap_or_default(),
                )
            })
            .collect()
    };
    let (html, diagnostics) = doc.to_html_fragment_with_diagnostics();
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let epub = doc.to_epub_bytes().unwrap();
    assert!(
        !epub
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("shading")
                || diagnostic.message.contains("highlight")),
        "{:?}",
        epub.diagnostics
    );
    for html in [html, epub_chapters(epub.bytes)] {
        let paragraph = &html_elements(&html, "p")[0].1["style"];
        assert!(paragraph.contains("background-color:#BFBFBF"), "{html}");
        let runs = styles(&html, "span");
        assert_eq!(runs["Done"], "background-color:#C6EFCE", "{html}");
        assert_eq!(runs["Marked"], "background-color:#FFFF00", "{html}");
        assert_eq!(
            runs["Both"], "color:#FFFFFF;background-color:#000080",
            "{html}"
        );
        assert_eq!(
            runs["Solid"], "color:#FFFFFF;background-color:#1F3864",
            "{html}"
        );
        let table = &html_elements(&html, "table")[0].1["style"];
        assert!(table.contains("background-color:#E7E6E6"), "{html}");
        let cells = styles(&html, "td");
        assert!(cells["Cell"].contains("background-color:#FFBFBF"), "{html}");
        // Automatic text on a dark cell is white, on the table's light
        // shading it stays black.
        let cell_runs = styles(&html, "td span");
        assert_eq!(cell_runs["Dark"], "color:#FFFFFF", "{html}");
        assert!(!cell_runs.contains_key("Plain"), "{html}");
        assert!(!cell_runs.contains_key("Own"), "{html}");
        assert_eq!(cell_runs["Inherited"], "color:#FFFFFF", "{html}");
    }

    // RTF writes the fill drawn behind each run as its highlight colour,
    // ODT as its background.
    let rtf = String::from_utf8(doc.to_rtf_bytes().unwrap().bytes).unwrap();
    // The colour table, then each run's `\highlightN` naming its entry.
    let table = rtf
        .split_once(r"{\colortbl;")
        .and_then(|(_, rest)| rest.split_once('}'))
        .map(|(table, _)| table)
        .unwrap_or_else(|| panic!("a colour table in {rtf}"));
    let entries = table.split(';').collect::<Vec<_>>();
    for (colour, text) in [
        (r"\red198\green239\blue206", "Done"),
        (r"\red255\green255\blue0", "Marked"),
        (r"\red0\green0\blue128", "Both"),
        (r"\red31\green56\blue100", "Solid"),
    ] {
        let index = entries
            .iter()
            .position(|entry| *entry == colour)
            .unwrap_or_else(|| panic!("{colour} in {table}"))
            + 1;
        let run = rtf
            .split('{')
            .find(|group| group.contains(text))
            .unwrap_or_else(|| panic!("{text} in {rtf}"));
        assert!(
            run.contains(&format!(r"\highlight{index} "))
                || run.contains(&format!(r"\highlight{index}\")),
            "{text}: {run}"
        );
    }
    assert!(!rtf.contains(r"\red255\green199\blue206"), "{rtf}");
    let odt = doc.to_odt_bytes().unwrap();
    assert!(
        !odt.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("shading")
                || diagnostic.message.contains("highlight")),
        "{:?}",
        odt.diagnostics
    );
    let mut archive = zip::ZipArchive::new(Cursor::new(odt.bytes)).unwrap();
    let mut content = String::new();
    std::io::Read::read_to_string(&mut archive.by_name("content.xml").unwrap(), &mut content)
        .unwrap();
    for colour in ["#C6EFCE", "#FFFF00", "#000080", "#1F3864"] {
        assert!(
            content.contains(&format!("fo:background-color=\"{colour}\"")),
            "{colour} in {content}"
        );
    }
    assert!(!content.contains("#FFC7CE"), "{content}");
}

#[test]
fn epub_reports_a_table_shading_colour_it_cannot_carry() {
    let doc = doc_with_body(concat!(
        r#"<w:tbl><w:tblPr><w:shd w:val="clear" w:fill="4472C4" w:themeFill="accent1"/></w:tblPr>"#,
        r#"<w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>Cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
    ));
    let epub = doc.to_epub_bytes().unwrap();
    assert!(
        epub.diagnostics.iter().any(|diagnostic| diagnostic.message
            == "table shading theme colour or invalid colour was simplified during EPUB export"),
        "{:?}",
        epub.diagnostics
    );
    assert!(epub_chapters(epub.bytes).contains("background-color:#4472C4"));
}

#[test]
fn a_shaded_epub_list_item_keeps_its_shading() {
    let mut doc = Document::new();
    let definition = doc
        .add_numbering_definition(&[oxoffice_docx::ListLevel::decimal()])
        .unwrap();
    let list = doc.add_numbering_instance(definition, &[]).unwrap();
    doc.add_paragraph("Shaded")
        .numbering(list, 0)
        .shading("C6EFCE");
    doc.add_paragraph("Plain").numbering(list, 0);
    let chapters = epub_chapters(doc.to_epub_bytes().unwrap().bytes);
    assert!(
        chapters.contains(r##"<li style="background-color:#C6EFCE">Shaded"##),
        "{chapters}"
    );
    assert!(chapters.contains("<li>Plain"), "{chapters}");
}

#[test]
fn a_chicago_list_numbered_through_its_style_gets_its_marks_in_epub_and_legal_numbering_does_not() {
    let mut doc = Document::new();
    let definition = doc
        .add_numbering_definition(&[oxoffice_docx::ListLevel::new(
            oxoffice_docx::ListNumberFormat::Chicago,
        )])
        .unwrap();
    let list = doc.add_numbering_instance(definition, &[]).unwrap();
    doc.link_style_to_numbering("Heading2", list, 0).unwrap();
    for item in ["One", "Two"] {
        doc.add_paragraph(item).style("Heading2");
    }
    let chapters = epub_chapters(doc.to_epub_bytes().unwrap().bytes);
    let marks = html_elements(&chapters, "li[style]")
        .into_iter()
        .map(|(_, attributes)| attributes["style"].clone())
        .collect::<Vec<_>>();
    assert_eq!(
        marks,
        ["list-style-type:'*. '", "list-style-type:'\u{2020}. '"],
        "{chapters}"
    );

    // A legal level shows its numbers as decimal ones, as layout does.
    let mut legal = Document::new();
    let definition = legal
        .add_numbering_definition(&[oxoffice_docx::ListLevel::new(
            oxoffice_docx::ListNumberFormat::Chicago,
        )
        .level_text("%1)")
        .legal_numbering(true)])
        .unwrap();
    let list = legal.add_numbering_instance(definition, &[]).unwrap();
    legal.add_paragraph("One").numbering(list, 0);
    let epub = legal.to_epub_bytes().unwrap();
    // Its own marker text is not written, which is reported.
    assert!(
        epub.diagnostics.iter().any(|diagnostic| diagnostic.message
            == "custom list marker text was replaced by EPUB list semantics"),
        "{:?}",
        epub.diagnostics
    );
    let chapters = epub_chapters(epub.bytes);
    assert!(!chapters.contains("list-style-type:'"), "{chapters}");
    assert!(chapters.contains("<ol>"), "{chapters}");
}

#[test]
fn chicago_list_marks_are_written_as_the_pdf_draws_them() {
    let mut doc = Document::new();
    let definition = doc
        .add_numbering_definition(&[oxoffice_docx::ListLevel::new(
            oxoffice_docx::ListNumberFormat::Chicago,
        )])
        .unwrap();
    let list = doc.add_numbering_instance(definition, &[]).unwrap();
    for item in ["One", "Two", "Three", "Four", "Five"] {
        doc.add_paragraph(item).numbering(list, 0);
    }
    let marks = ["*.", "\u{2020}.", "\u{2021}.", "\u{a7}.", "**."];

    // HTML and EPUB: an ordered list whose items each carry their mark.
    let html = doc.to_html_fragment();
    assert_eq!(html_elements(&html, "ol").len(), 1, "{html}");
    let items = html_elements(&html, "li");
    for ((_, attributes), mark) in items.iter().zip(marks) {
        assert_eq!(
            attributes["style"],
            format!("list-style-type:'{mark} '"),
            "{html}"
        );
    }
    assert_eq!(items.len(), 5, "{html}");
    let epub = doc.to_epub_bytes().unwrap();
    assert!(
        !epub
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.path.ends_with("numbering/format")
                || diagnostic.path.ends_with("numbering/marker")),
        "{:?}",
        epub.diagnostics
    );
    let chapters = epub_chapters(epub.bytes);
    let items = html_elements(&chapters, "li[style]");
    assert_eq!(items.len(), 5, "{chapters}");
    for ((_, attributes), mark) in items.iter().zip(marks) {
        assert_eq!(
            attributes["style"],
            format!("list-style-type:'{mark} '"),
            "{chapters}"
        );
    }

    // Markdown has no list for them: each item is a paragraph led by its
    // mark, escaped where Markdown would read it as emphasis.
    let markdown = doc.to_markdown();
    assert_eq!(
        read_markdown(&markdown),
        [
            Read::Paragraph("*. One".to_owned()),
            Read::Paragraph("\u{2020}. Two".to_owned()),
            Read::Paragraph("\u{2021}. Three".to_owned()),
            Read::Paragraph("\u{a7}. Four".to_owned()),
            Read::Paragraph("**. Five".to_owned()),
        ],
        "{markdown}"
    );
}

#[test]
fn internal_links_and_their_bookmarks_survive_a_round_trip_through_html_markdown_and_mhtml() {
    let doc = reopen(&mut doc_with_body(concat!(
        r#"<w:p><w:bookmarkStart w:id="1" w:name="goal"/><w:r><w:t>Goal</w:t></w:r><w:bookmarkEnd w:id="1"/></w:p>"#,
        r#"<w:p><w:r><w:t xml:space="preserve">Intro </w:t></w:r><w:bookmarkStart w:id="2" w:name="_Toc12"/><w:r><w:t>Heading</w:t></w:r><w:bookmarkEnd w:id="2"/></w:p>"#,
        r#"<w:p><w:r><w:t xml:space="preserve">See </w:t></w:r><w:hyperlink w:anchor="goal"><w:r><w:t>the goal</w:t></w:r></w:hyperlink>"#,
        r#"<w:r><w:t xml:space="preserve"> and </w:t></w:r><w:hyperlink w:anchor="_Toc12"><w:r><w:t>the heading</w:t></w:r></w:hyperlink></w:p>"#,
        // A name another tool wrote, with a letter a Markdown link escapes.
        r#"<w:p><w:bookmarkStart w:id="3" w:name="résultats"/><w:r><w:t>Results</w:t></w:r><w:bookmarkEnd w:id="3"/>"#,
        r#"<w:r><w:t xml:space="preserve"> </w:t></w:r><w:hyperlink w:anchor="résultats"><w:r><w:t>the results</w:t></w:r></w:hyperlink></w:p>"#,
    )));
    let check = |read: &Document, format: &str| {
        let mut links = read
            .links()
            .into_iter()
            .map(|link| (link.text, link.anchor, link.rel_id))
            .collect::<Vec<_>>();
        links.sort();
        assert_eq!(
            links,
            [
                ("the goal".to_owned(), Some("goal".to_owned()), None),
                ("the heading".to_owned(), Some("_Toc12".to_owned()), None),
                ("the results".to_owned(), Some("résultats".to_owned()), None),
            ],
            "{format}"
        );
        let mut names = read
            .bookmarks()
            .iter()
            .filter_map(|bookmark| bookmark.name().map(str::to_owned))
            .collect::<Vec<_>>();
        names.sort();
        assert_eq!(names, ["_Toc12", "goal", "résultats"], "{format}");
        // Exported again, each anchor is back at its place (the read runs
        // carry the template's font, written as spans).
        let mut html = read
            .to_html_fragment()
            .replace("</span>", "")
            .replace("<u>", "")
            .replace("</u>", "");
        while let Some(start) = html.find("<span") {
            let end = start + html[start..].find('>').unwrap();
            html.replace_range(start..=end, "");
        }
        for expected in [
            r#"<a id="goal"></a>Goal"#,
            r#"Intro <a id="_Toc12"></a>Heading"#,
            r##"<a href="#goal">the goal</a>"##,
        ] {
            assert!(html.contains(expected), "{format}: {expected} in {html}");
        }
    };
    let html = Document::from_html(&doc.to_html()).unwrap();
    assert!(
        !html
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("link")),
        "{:?}",
        html.diagnostics
    );
    check(&html.document, "HTML");
    let markdown = Document::from_markdown(&doc.to_markdown()).unwrap();
    assert!(
        !markdown
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("raw Markdown HTML")),
        "{:?}",
        markdown.diagnostics
    );
    check(&markdown.document, "Markdown");
    let mhtml = Document::from_mhtml_bytes(&doc.to_mhtml_bytes().unwrap().bytes).unwrap();
    check(&mhtml.document, "MHTML");

    // A heading, a list item or a legacy named anchor that a link targets is
    // a bookmark, whatever tool named it (pandoc writes `getting-started`);
    // an id no link targets is not. A link to an id no element has, or to
    // one on a block the import does not keep, says so.
    let read = Document::from_html(concat!(
        r#"<h2 id="getting-started">Start</h2><p><a name="old"></a>Old</p><p id="unlinked">Plain</p>"#,
        r#"<ul><li id="item">Item</li></ul><div id="block"><p>Block</p></div>"#,
        r#"<p><a id="Dup"></a>One <a id="dup"></a>Two</p>"#,
        r##"<p><a href="#getting-started">up</a> <a href="#old">old</a> <a href="#item">item</a>"##,
        r##" <a href="#dup">dup</a> <a href="#top">top</a> <a href="#block">block</a></p>"##,
    ))
    .unwrap();
    let mut names = read
        .document
        .bookmarks()
        .iter()
        .filter_map(|bookmark| bookmark.name().map(str::to_owned))
        .collect::<Vec<_>>();
    names.sort();
    // One bookmark per name, as Word compares them, the first one kept.
    assert_eq!(names, ["Dup", "getting-started", "item", "old"]);
    let links = read
        .document
        .links()
        .into_iter()
        .map(|link| (link.text, link.anchor, link.rel_id))
        .collect::<Vec<_>>();
    assert_eq!(
        links,
        [
            ("up".to_owned(), Some("getting-started".to_owned()), None),
            ("old".to_owned(), Some("old".to_owned()), None),
            ("item".to_owned(), Some("item".to_owned()), None),
            ("dup".to_owned(), Some("dup".to_owned()), None),
            ("block".to_owned(), Some("block".to_owned()), None),
        ]
    );
    assert!(texts(&read.document).last().unwrap().contains(" top "));
    let messages = read
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.message.as_str())
        .collect::<Vec<_>>();
    assert!(
        messages.contains(
            &"dropped HTML link to an id no element of the input has and retained anchor text"
        ),
        "{messages:?}"
    );
    assert!(
        messages.contains(
            &"HTML link target `block` is on an element the import does not keep, so its links point to no bookmark"
        ),
        "{messages:?}"
    );

    // Raw HTML in an image's alternate text is not an anchor: the import
    // goes on, with its diagnostic.
    let read = Document::from_markdown(r#"![<a id="x"></a>](p.png) text"#).unwrap();
    assert!(read.document.bookmarks().is_empty());

    // A fragment inserted in a document keeps a name the document holds.
    let mut doc = reopen(&mut doc_with_body(
        r#"<w:p><w:bookmarkStart w:id="1" w:name="Kept"/><w:r><w:t>Kept</w:t></w:r><w:bookmarkEnd w:id="1"/><w:bookmarkStart w:id="2" w:name="Other"/><w:bookmarkEnd w:id="2"/></w:p>"#,
    ));
    let end = doc.paragraph_story_location(0).unwrap().unwrap();
    doc.insert_html_fragment(
        &end,
        // A link to the document's own bookmark, which no element of the
        // fragment carries, stays a link to it.
        r##"<p><a id="kept"></a>Again <a id="fresh"></a>New</p><p><a href="#fresh">to new</a> <a href="#Other">back</a></p>"##,
        &[],
    )
    .unwrap();
    let mut names = doc
        .bookmarks()
        .iter()
        .filter_map(|bookmark| bookmark.name().map(str::to_owned))
        .collect::<Vec<_>>();
    names.sort();
    assert_eq!(names, ["Kept", "Other", "fresh"]);
    assert_eq!(
        doc.links()
            .into_iter()
            .map(|link| (link.anchor, link.rel_id))
            .collect::<Vec<_>>(),
        [
            (Some("fresh".to_owned()), None),
            (Some("Other".to_owned()), None)
        ]
    );
}

#[test]
fn a_link_anchor_lands_at_its_bookmark_after_wrappers_and_across_a_deleted_mark() {
    let doc = reopen(&mut doc_with_body(concat!(
        r#"<w:p><w:hyperlink w:anchor="here"><w:r><w:t>here</w:t></w:r></w:hyperlink>"#,
        r#"<w:hyperlink w:anchor="first"><w:r><w:t>first</w:t></w:r></w:hyperlink>"#,
        r#"<w:hyperlink w:anchor="second"><w:r><w:t>second</w:t></w:r></w:hyperlink>"#,
        r#"<w:hyperlink w:anchor="inside"><w:r><w:t>inside</w:t></w:r></w:hyperlink></w:p>"#,
        // A smart tag and a simple field before the bookmark hold runs the
        // exports write; a bookmark inside a custom XML element too.
        r#"<w:p><w:r><w:t xml:space="preserve">A </w:t></w:r>"#,
        r#"<w:smartTag w:uri="u" w:element="e"><w:r><w:t xml:space="preserve">B </w:t></w:r><w:r><w:t xml:space="preserve">C </w:t></w:r></w:smartTag>"#,
        r#"<w:fldSimple w:instr=" DATE "><w:r><w:t xml:space="preserve">D </w:t></w:r></w:fldSimple>"#,
        r#"<w:r><w:t xml:space="preserve">E </w:t></w:r><w:bookmarkStart w:id="1" w:name="here"/><w:r><w:t>HERE</w:t></w:r><w:bookmarkEnd w:id="1"/>"#,
        r#"<w:customXml w:uri="u" w:element="x"><w:r><w:t xml:space="preserve"> F</w:t></w:r><w:bookmarkStart w:id="4" w:name="inside"/><w:r><w:t>INSIDE</w:t></w:r><w:bookmarkEnd w:id="4"/></w:customXml></w:p>"#,
        // A paragraph whose mark is deleted joins the next one, and keeps
        // its bookmark.
        r#"<w:p><w:pPr><w:rPr><w:del w:id="9" w:author="Ada" w:date="2020-01-01T00:00:00Z"/></w:rPr></w:pPr>"#,
        r#"<w:bookmarkStart w:id="2" w:name="first"/><w:r><w:t xml:space="preserve">FIRST </w:t></w:r><w:bookmarkEnd w:id="2"/></w:p>"#,
        r#"<w:p><w:r><w:t xml:space="preserve">Then </w:t></w:r><w:bookmarkStart w:id="3" w:name="second"/><w:r><w:t>SECOND</w:t></w:r><w:bookmarkEnd w:id="3"/></w:p>"#,
        // A bookmark inside an inline content control and inside a tracked
        // insertion.
        r#"<w:p><w:hyperlink w:anchor="control"><w:r><w:t>control</w:t></w:r></w:hyperlink>"#,
        r#"<w:hyperlink w:anchor="inserted"><w:r><w:t>inserted</w:t></w:r></w:hyperlink></w:p>"#,
        r#"<w:p><w:sdt><w:sdtPr><w:tag w:val="t"/></w:sdtPr><w:sdtContent><w:r><w:t xml:space="preserve">G </w:t></w:r>"#,
        r#"<w:bookmarkStart w:id="5" w:name="control"/><w:r><w:t>CONTROL</w:t></w:r><w:bookmarkEnd w:id="5"/></w:sdtContent></w:sdt>"#,
        r#"<w:r><w:t xml:space="preserve"> H </w:t></w:r>"#,
        r#"<w:ins w:id="6" w:author="Ada" w:date="2020-01-01T00:00:00Z"><w:r><w:t xml:space="preserve">I </w:t></w:r>"#,
        r#"<w:bookmarkStart w:id="7" w:name="inserted"/><w:r><w:t>INSERTED</w:t></w:r><w:bookmarkEnd w:id="7"/></w:ins>"#,
        r#"<w:r><w:t xml:space="preserve"> J</w:t></w:r></w:p>"#,
    )));
    let anchored = [
        r#"A B C D E <a id="here"></a>HERE"#,
        r#" F<a id="inside"></a>INSIDE"#,
        r#"<a id="first"></a>FIRST Then <a id="second"></a>SECOND"#,
        r#"G <a id="control"></a>CONTROL H I <a id="inserted"></a>INSERTED J"#,
    ];
    let html = doc.to_html_fragment();
    let markdown = doc.to_markdown();
    for (format, output) in [("HTML", &html), ("Markdown", &markdown)] {
        for expected in anchored {
            assert!(
                output.contains(expected),
                "{format}: {expected} in {output}"
            );
        }
        // Each anchor once: an HTML id is unique.
        for name in ["here", "inside", "first", "second", "control", "inserted"] {
            assert_eq!(
                output.matches(&format!(r#"<a id="{name}">"#)).count(),
                1,
                "{format}: {name} in {output}"
            );
        }
    }
    assert!(html.contains(r##"<a href="#first">first</a>"##), "{html}");
    assert!(markdown.contains("[first](#first)"), "{markdown}");
}

#[test]
fn internal_links_reach_their_bookmark_in_both_exports() {
    let doc = reopen(&mut doc_with_body(concat!(
        r#"<w:p><w:bookmarkStart w:id="1" w:name="goal"/><w:r><w:t>Goal</w:t></w:r><w:bookmarkEnd w:id="1"/>"#,
        r#"<w:bookmarkStart w:id="2" w:name="_GoBack"/><w:bookmarkEnd w:id="2"/></w:p>"#,
        r#"<w:p><w:r><w:t xml:space="preserve">See </w:t></w:r><w:hyperlink w:anchor="goal">"#,
        r#"<w:r><w:t>the goal</w:t></w:r></w:hyperlink></w:p>"#,
    )));
    let html = doc.to_html_fragment();
    assert!(html.contains(r##"<a id="goal"></a>Goal"##), "{html}");
    assert!(
        html.contains(r##"See <a href="#goal">the goal</a>"##),
        "{html}"
    );
    // A bookmark no link targets gets no anchor.
    assert!(!html.contains("_GoBack"), "{html}");
    let markdown = doc.to_markdown();
    assert!(
        markdown.contains(r##"<a id="goal"></a>Goal"##),
        "{markdown}"
    );
    assert!(markdown.contains("See [the goal](#goal)"), "{markdown}");
    assert!(!markdown.contains("_GoBack"), "{markdown}");

    // EPUB parts chapters and drops the anchor, as it reports: no dead link.
    let epub = doc.to_epub_bytes().unwrap();
    assert!(
        epub.diagnostics
            .iter()
            .any(|d| d.message == "internal hyperlink anchor was dropped during EPUB export"),
        "{:?}",
        epub.diagnostics
            .iter()
            .map(|d| &d.message)
            .collect::<Vec<_>>()
    );
    let mut archive = zip::ZipArchive::new(Cursor::new(epub.bytes)).unwrap();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let mut text = String::new();
        std::io::Read::read_to_string(&mut entry, &mut text).ok();
        assert!(!text.contains("href=\"#goal\""), "{text}");
    }
}

#[test]
fn links_to_bookmarks_in_cells_after_links_and_missing_ones_read_right() {
    let mut doc = doc_with_body(concat!(
        // A bookmark right after an external link, and a link to a
        // bookmark that does not exist.
        r#"<w:p><w:hyperlink r:id="rIdSite"><w:r><w:t>site</w:t></w:r></w:hyperlink>"#,
        r#"<w:bookmarkStart w:id="1" w:name="after"/><w:r><w:t>After</w:t></w:r><w:bookmarkEnd w:id="1"/></w:p>"#,
        r#"<w:p><w:hyperlink w:anchor="after"><w:r><w:t>to after</w:t></w:r></w:hyperlink>"#,
        r#"<w:hyperlink w:anchor="nowhere"><w:r><w:t xml:space="preserve"> lost</w:t></w:r></w:hyperlink></w:p>"#,
        // A link and its bookmark in table cells, the row in a content control,
        // and a bookmark in a deleted row.
        r#"<w:tbl><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:sdt><w:sdtContent><w:tr><w:tc>"#,
        r#"<w:p><w:bookmarkStart w:id="2" w:name="cell"/><w:r><w:t>In cell</w:t></w:r><w:bookmarkEnd w:id="2"/></w:p>"#,
        r#"<w:p><w:hyperlink w:anchor="cell"><w:r><w:t>to cell</w:t></w:r></w:hyperlink></w:p></w:tc></w:tr></w:sdtContent></w:sdt>"#,
        r#"<w:tr><w:trPr><w:del w:id="9" w:author="A" w:date="2026-01-01T00:00:00Z"/></w:trPr><w:tc>"#,
        r#"<w:p><w:bookmarkStart w:id="4" w:name="gone"/><w:r><w:t>Gone</w:t></w:r><w:bookmarkEnd w:id="4"/></w:p></w:tc></w:tr></w:tbl>"#,
        r#"<w:p><w:hyperlink w:anchor="gone"><w:r><w:t>to gone</w:t></w:r></w:hyperlink></w:p>"#,
        // A bookmark inside a link's text, and a link to it.
        r#"<w:p><w:hyperlink r:id="rIdSite"><w:r><w:t>ab</w:t></w:r><w:bookmarkStart w:id="3" w:name="mid"/>"#,
        r#"<w:r><w:t>cd</w:t></w:r><w:bookmarkEnd w:id="3"/></w:hyperlink></w:p>"#,
        r#"<w:p><w:hyperlink w:anchor="mid"><w:r><w:t>to mid</w:t></w:r></w:hyperlink></w:p>"#,
        // An external link with an anchor keeps it as its fragment.
        r#"<w:p><w:hyperlink r:id="rIdSite" w:anchor="part"><w:r><w:t>deep</w:t></w:r></w:hyperlink></w:p>"#,
    ));
    let bytes = doc.to_bytes().unwrap();
    let mut package = OpcPackage::from_reader(Cursor::new(bytes)).unwrap();
    let part = package.main_document_part().unwrap();
    let mut rels = package.get_part_rels(&part).cloned().unwrap_or_default();
    rels.items.push(oxoffice_opc::relationship::Relationship {
        id: "rIdSite".to_owned(),
        rel_type: oxoffice_opc::relationship::rel_types::HYPERLINK.to_owned(),
        target: "https://example.com/".to_owned(),
        target_mode: Some("External".to_owned()),
    });
    package.set_part_rels(&part, rels);
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    let doc = Document::from_bytes(&out.into_inner()).unwrap();

    let html = doc.to_html_fragment();
    assert!(
        html.contains(r##"<a href="https://example.com/">site</a><a id="after"></a>After"##),
        "the anchor is not nested in the link: {html}"
    );
    assert!(
        html.contains(r##"<a href="#after">to after</a>"##),
        "{html}"
    );
    assert!(
        !html.contains("#nowhere") && html.contains(" lost"),
        "{html}"
    );
    assert!(html.contains(r##"<a id="cell"></a>In cell"##), "{html}");
    assert!(html.contains(r##"<a href="#cell">to cell</a>"##), "{html}");
    assert!(
        !html.contains("#gone") && html.contains("to gone"),
        "{html}"
    );
    assert!(
        html.contains(concat!(
            r##"<a href="https://example.com/">ab</a><a id="mid"></a>"##,
            r##"<a href="https://example.com/">cd</a>"##
        )),
        "an anchor inside a link's text parts the link: {html}"
    );
    assert!(
        html.contains(r##"<a href="https://example.com/#part">deep</a>"##),
        "{html}"
    );
    let markdown = doc.to_markdown();
    assert!(markdown.contains("[to after](#after)"), "{markdown}");
    assert!(!markdown.contains("#nowhere"), "{markdown}");
    assert!(
        markdown.contains("[deep](https://example.com/#part)"),
        "{markdown}"
    );
}

// ---- Equations ----

const MATH_NAMESPACE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

#[test]
fn equations_reach_both_exports_in_their_place() {
    let doc = reopen(&mut doc_with_body(&format!(
        concat!(
            r#"<w:p><w:r><w:t xml:space="preserve">Let </w:t></w:r>"#,
            r#"<m:oMath xmlns:m="{ns}"><m:r><m:t>x=1</m:t></m:r></m:oMath>"#,
            r#"<w:r><w:t xml:space="preserve"> hold.</w:t></w:r></w:p>"#,
            r#"<w:p><m:oMathPara xmlns:m="{ns}"><m:oMath><m:f><m:num><m:r><m:t>a</m:t></m:r></m:num>"#,
            r#"<m:den><m:r><m:t>b</m:t></m:r></m:den></m:f></m:oMath></m:oMathPara></w:p>"#,
        ),
        ns = MATH_NAMESPACE
    )));
    assert_eq!(doc.paragraph(0).unwrap().equations().count(), 1);

    let (html, diagnostics) = doc.to_html_fragment_with_diagnostics();
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let inline = html.find("<math").expect("the inline equation is MathML");
    assert!(
        html.find("Let ").unwrap() < inline && inline < html.find(" hold.").unwrap(),
        "the equation stays between the words around it: {html}"
    );
    assert!(
        html.contains("<p><math display=\"block\""),
        "the display equation is a block: {html}"
    );
    assert!(html.contains("<mfrac>"), "{html}");

    let (markdown, diagnostics) = doc.to_markdown_with_diagnostics();
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert!(
        markdown.contains("Let $x=1$ hold.") || markdown.contains("Let $x = 1$ hold."),
        "{markdown}"
    );
    assert!(markdown.contains("$$\\frac{a}{b}$$"), "{markdown}");

    // EPUB writes MathML too, and names the documents that hold it.
    let epub = doc.to_epub_bytes().unwrap();
    assert!(
        !epub.diagnostics.iter().any(|diagnostic| {
            diagnostic.message.contains("equation") || diagnostic.path.contains("/xml[")
        }),
        "{:?}",
        epub.diagnostics
            .iter()
            .map(|diagnostic| format!("{} {}", diagnostic.path, diagnostic.message))
            .collect::<Vec<_>>()
    );
    let mut archive = zip::ZipArchive::new(Cursor::new(epub.bytes)).unwrap();
    let mut chapters = String::new();
    let mut package = String::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut text = String::new();
        if name.ends_with(".opf") {
            std::io::Read::read_to_string(&mut entry, &mut package).unwrap();
        } else if name.ends_with(".xhtml") && !name.ends_with("nav.xhtml") {
            std::io::Read::read_to_string(&mut entry, &mut text).unwrap();
            chapters.push_str(&text);
        }
    }
    assert_eq!(chapters.matches("<math").count(), 2, "{chapters}");
    assert!(chapters.contains("<math display=\"block\""), "{chapters}");
    assert!(package.contains("properties=\"mathml\""), "{package}");

    // RTF and ODT write them too, in their own math, and drop none.
    let rtf = doc.to_rtf_bytes().unwrap();
    let odt = doc.to_odt_bytes().unwrap();
    let messages = rtf
        .diagnostics
        .iter()
        .map(|d| d.message.as_str())
        .chain(odt.diagnostics.iter().map(|d| d.message.as_str()))
        .collect::<Vec<_>>();
    assert!(
        !messages.iter().any(
            |message| message.contains("equation") && message.contains("dropped")
                || message.contains("left out of the")
        ),
        "{messages:?}"
    );
    assert_eq!(
        String::from_utf8(rtf.bytes)
            .unwrap()
            .matches(r"{\*\moMath ")
            .count(),
        2
    );

    // MHTML holds the same HTML and no longer reports the equations dropped.
    let mhtml = doc.to_mhtml_bytes().unwrap();
    assert!(
        !mhtml
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("equation")),
        "{:?}",
        mhtml
            .diagnostics
            .iter()
            .map(|diagnostic| &diagnostic.message)
            .collect::<Vec<_>>()
    );
}

#[test]
fn equations_of_tracked_and_table_paragraphs_reach_both_exports() {
    let equation =
        format!(r#"<m:oMath xmlns:m="{MATH_NAMESPACE}"><m:r><m:t>y</m:t></m:r></m:oMath>"#);
    let doc = reopen(&mut doc_with_body(&format!(
        concat!(
            // A tracked insertion before the equation: the accepted view
            // keeps the equation after the inserted text.
            r#"<w:p><w:ins w:id="1" w:author="A" w:date="2026-01-01T00:00:00Z"><w:r><w:t xml:space="preserve">Then </w:t></w:r></w:ins>"#,
            "{eq}",
            r#"<w:r><w:t xml:space="preserve"> grows.</w:t></w:r></w:p>"#,
            r#"<w:tbl><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t xml:space="preserve">cell </w:t></w:r>{eq}</w:p></w:tc></w:tr></w:tbl>"#,
            r#"<w:p/>"#,
        ),
        eq = equation
    )));
    let html = doc.to_html_fragment();
    let math = html.find("<math").expect("{html}");
    assert!(
        html.find("Then ").unwrap() < math && math < html.find(" grows.").unwrap(),
        "{html}"
    );
    assert_eq!(html.matches("<math").count(), 2, "{html}");
    let markdown = doc.to_markdown();
    assert!(markdown.contains("Then $y$ grows."), "{markdown}");
    assert!(markdown.contains("| cell $y$ |"), "{markdown}");
}

#[test]
fn every_equation_of_the_word_paper_reaches_both_exports() {
    let doc = corpus_doc("word/paper.docx");
    let count: usize = doc
        .paragraphs()
        .iter()
        .map(|paragraph| {
            paragraph
                .equations()
                .map(|equation| match equation {
                    oxoffice_docx_oxml::math::OfficeMath::Inline(_) => 1,
                    oxoffice_docx_oxml::math::OfficeMath::Display(display) => {
                        display.equations.len()
                    }
                })
                .sum::<usize>()
        })
        .sum();
    assert!(count >= 11, "{count}");
    let (html, diagnostics) = doc.to_html_fragment_with_diagnostics();
    assert_eq!(html.matches("<math").count(), count, "{diagnostics:?}");
    let (markdown, _) = doc.to_markdown_with_diagnostics();
    let (inline, display): (usize, usize) = doc
        .paragraphs()
        .iter()
        .flat_map(|paragraph| paragraph.equations().cloned().collect::<Vec<_>>())
        .map(|equation| match equation {
            oxoffice_docx_oxml::math::OfficeMath::Inline(_) => (1, 0),
            oxoffice_docx_oxml::math::OfficeMath::Display(display) => (0, display.equations.len()),
        })
        .fold((0, 0), |(a, b), (c, d)| (a + c, b + d));
    // Unescaped dollars: two per inline equation, four per display one.
    let dollars = markdown
        .match_indices('$')
        .filter(|(at, _)| !markdown[..*at].ends_with('\\'))
        .count();
    assert_eq!(dollars, 2 * inline + 4 * display, "{markdown}");
}

/// Each equation of a document as MathML, one per `m:oMath`, in order.
fn equations_as_mathml(doc: &Document) -> Vec<String> {
    use oxoffice_docx_oxml::math::{MathArgument, OfficeMath};
    doc.paragraphs()
        .iter()
        .flat_map(|paragraph| paragraph.equations().cloned().collect::<Vec<_>>())
        .flat_map(|equation| match equation {
            OfficeMath::Inline(math) => vec![math],
            OfficeMath::Display(display) => display.equations,
        })
        .map(|math| {
            // Two neighbouring runs that differ only in their character
            // formatting (the math font), which RTF does not carry, are one
            // identifier.
            oxoffice_docx::equation_to_mathml(&MathArgument::new(math.expressions))
                .value
                .replace("</mi><mi>", "")
        })
        .collect()
}

#[test]
fn text_around_an_equation_keeps_its_place_in_rtf() {
    let mut doc = Document::new();
    let mut paragraph = doc.add_paragraph("Let ");
    paragraph
        .add_equation(oxoffice_docx_oxml::math::OfficeMath::inline(
            oxoffice_docx::equation_from_latex(r"x=\frac{1}{2}")
                .unwrap()
                .value
                .expressions,
        ))
        .unwrap();
    paragraph.add_run(" hold.");
    let rtf = doc.to_rtf_bytes().unwrap().bytes;
    let read = Document::from_rtf_bytes(&rtf).unwrap().document;
    let paragraph = read.paragraph(0).unwrap();
    assert_eq!(paragraph.equations().count(), 1);
    assert_eq!(equations_as_mathml(&read), equations_as_mathml(&doc));
    // The equation sits between the two texts.
    let markdown = read.to_markdown();
    assert!(markdown.starts_with("Let $"), "{markdown}");
    assert!(markdown.trim_end().ends_with("$ hold."), "{markdown}");
}

#[test]
fn every_equation_of_the_word_paper_survives_an_odt_round_trip() {
    let doc = corpus_doc("word/paper.docx");
    let expected = equations_as_mathml(&doc);
    let written = doc.to_odt_bytes().unwrap();
    // MathML loses what it does not model, reported as the HTML export
    // reports it; no equation is left out.
    assert!(
        !written.diagnostics.iter().any(|diagnostic| {
            diagnostic.message.contains("left out of the")
                || diagnostic.message.contains("dropped") && diagnostic.message.contains("equation")
        }),
        "{:?}",
        written.diagnostics
    );
    // One formula object per equation, listed in the manifest.
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(written.bytes.clone())).unwrap();
    let mut manifest = String::new();
    std::io::Read::read_to_string(
        &mut archive.by_name("META-INF/manifest.xml").unwrap(),
        &mut manifest,
    )
    .unwrap();
    assert_eq!(
        manifest
            .matches("application/vnd.oasis.opendocument.formula")
            .count(),
        expected.len()
    );
    for number in 1..=expected.len() {
        let mut object = String::new();
        std::io::Read::read_to_string(
            &mut archive
                .by_name(&format!("Object {number}/content.xml"))
                .unwrap(),
            &mut object,
        )
        .unwrap();
        assert!(
            object.contains("<math xmlns=\"http://www.w3.org/1998/Math/MathML\">"),
            "{object}"
        );
    }
    let read = Document::from_odt_bytes(&written.bytes).unwrap();
    assert!(
        !read
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("formula")
                || diagnostic.message.contains("object")),
        "{:?}",
        read.diagnostics
    );
    assert_eq!(equations_as_mathml(&read.document), expected);
    // A display group stays one: alone in its paragraph.
    let displays = |doc: &Document| {
        doc.paragraphs()
            .iter()
            .flat_map(|paragraph| paragraph.equations().cloned().collect::<Vec<_>>())
            .filter(|equation| matches!(equation, oxoffice_docx_oxml::math::OfficeMath::Display(_)))
            .count()
    };
    assert_eq!(displays(&read.document), displays(&doc));
}

#[test]
fn a_formula_libreoffice_writes_reads_as_an_equation() {
    let mut doc = Document::new();
    doc.add_paragraph("Let ")
        .add_equation(oxoffice_docx_oxml::math::OfficeMath::inline(
            oxoffice_docx::equation_from_latex("x=1")
                .unwrap()
                .value
                .expressions,
        ))
        .unwrap();
    let odt = doc.to_odt_bytes().unwrap().bytes;
    // The formula as LibreOffice writes it: `display="block"` whatever its
    // place, and its StarMath source beside the MathML.
    let libreoffice = concat!(
        r#"<?xml version="1.0" encoding="UTF-8"?><math xmlns="http://www.w3.org/1998/Math/MathML" display="block">"#,
        r#"<semantics><mrow><mi>x</mi><mo>=</mo><mn>1</mn></mrow>"#,
        r#"<annotation encoding="StarMath 5.0">x=1</annotation></semantics></math>"#,
    );
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(odt)).unwrap();
    let mut output = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut bytes).unwrap();
        if name == "Object 1/content.xml" {
            bytes = libreoffice.as_bytes().to_vec();
        }
        output
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut output, &bytes).unwrap();
    }
    let odt = output.finish().unwrap().into_inner();
    let read = Document::from_odt_bytes(&odt).unwrap();
    assert!(
        !read
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("display")),
        "{:?}",
        read.diagnostics
    );
    assert!(matches!(
        read.document
            .paragraph(0)
            .unwrap()
            .equations()
            .collect::<Vec<_>>()[..],
        [oxoffice_docx_oxml::math::OfficeMath::Inline(_)]
    ));
    assert_eq!(
        equations_as_mathml(&read.document),
        equations_as_mathml(&doc)
    );
}

/// `odt` with each entry passed through `edit` (name, bytes), and the
/// entries of `extra` added.
fn odt_edited(
    odt: &[u8],
    edit: impl Fn(&str, Vec<u8>) -> Vec<u8>,
    extra: &[(&str, &[u8])],
) -> Vec<u8> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(odt)).unwrap();
    let mut output = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut bytes).unwrap();
        output
            .start_file(name.as_str(), zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut output, &edit(&name, bytes)).unwrap();
    }
    for (name, bytes) in extra {
        output
            .start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut output, bytes).unwrap();
    }
    output.finish().unwrap().into_inner()
}

#[test]
fn an_object_that_is_not_a_formula_reads_as_its_replacement_image() {
    let odt = corpus_doc("word/paper.docx").to_odt_bytes().unwrap().bytes;
    let pictures = |odt: &[u8]| {
        Document::from_odt_bytes(odt)
            .unwrap()
            .document
            .pictures()
            .unwrap()
            .len()
    };
    let expected = pictures(&odt);
    assert!(expected > 0);
    // A chart in the package, then an object linked outside it, beside the
    // image that replaces it.
    for target in ["./Object 99", "../outside.ods"] {
        let edited = odt_edited(
            &odt,
            |name, bytes| {
                if name != "content.xml" {
                    return bytes;
                }
                let xml = String::from_utf8(bytes).unwrap();
                assert!(xml.contains("<draw:image "), "{xml}");
                xml.replacen(
                    "<draw:image ",
                    &format!(r#"<draw:object xlink:href="{target}"/><draw:image "#),
                    1,
                )
                .into_bytes()
            },
            &[(
                "Object 99/content.xml",
                br#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"/>"#,
            )],
        );
        assert_eq!(pictures(&edited), expected, "{target}");
    }
}

/// The equation `body` (OfficeMath XML) through MathML and back: the one
/// expression read, after checking that nothing was reported and that it
/// writes the same MathML again.
fn through_mathml(body: &str) -> oxoffice_docx::MathExpression {
    let equation = oxoffice_docx::CT_OMath::from_xml(
        format!(r#"<m:oMath xmlns:m="{MATH_NAMESPACE}">{body}</m:oMath>"#).as_bytes(),
    )
    .unwrap();
    let argument = oxoffice_docx::MathArgument::new(equation.expressions.clone());
    let written = oxoffice_docx::equation_to_mathml(&argument).value;
    let read = oxoffice_docx::equation_from_mathml(&written).unwrap();
    assert!(
        read.diagnostics.is_empty(),
        "{written}: {:?}",
        read.diagnostics
    );
    assert_eq!(
        oxoffice_docx::equation_to_mathml(&read.value).value,
        written,
        "{body}"
    );
    let [expression] = read.value.expressions.as_slice() else {
        panic!("{written} reads as {:?}", read.value.expressions);
    };
    expression.clone()
}

const MATH_X: &str = "<m:e><m:r><m:t>x</m:t></m:r></m:e>";

#[test]
fn a_border_box_read_from_mathml_keeps_its_sides_and_strikes() {
    for body in [
        format!("<m:borderBox>{MATH_X}</m:borderBox>"),
        format!(
            r#"<m:borderBox><m:borderBoxPr><m:hideTop m:val="1"/><m:hideLeft m:val="1"/><m:strikeBLTR m:val="1"/></m:borderBoxPr>{MATH_X}</m:borderBox>"#
        ),
        format!(
            r#"<m:borderBox><m:borderBoxPr><m:hideTop m:val="1"/><m:hideBot m:val="1"/><m:hideLeft m:val="1"/><m:hideRight m:val="1"/></m:borderBoxPr>{MATH_X}</m:borderBox>"#
        ),
    ] {
        let expression = through_mathml(&body);
        assert!(
            matches!(expression, oxoffice_docx::MathExpression::BorderBox(_)),
            "{body}: {expression:?}"
        );
    }
}

#[test]
fn a_group_character_read_from_mathml_keeps_its_character_and_side() {
    for body in [
        format!("<m:groupChr>{MATH_X}</m:groupChr>"),
        format!(
            r#"<m:groupChr><m:groupChrPr><m:chr m:val="→"/><m:pos m:val="top"/></m:groupChrPr>{MATH_X}</m:groupChr>"#
        ),
    ] {
        let expression = through_mathml(&body);
        assert!(
            matches!(expression, oxoffice_docx::MathExpression::GroupCharacter(_)),
            "{body}: {expression:?}"
        );
    }
}

// Another producer's vector accent, an arrow marked as an accent, stays an
// accent; a rounded box or a circle reads as a box, and a strike alone keeps
// the sides hidden.
#[test]
fn accents_and_enclosures_from_other_producers_keep_their_meaning() {
    let read = |mathml: &str| {
        let read = oxoffice_docx::equation_from_mathml(&format!(
            r#"<math xmlns="http://www.w3.org/1998/Math/MathML">{mathml}</math>"#
        ))
        .unwrap();
        let [expression] = read.value.expressions.as_slice() else {
            panic!("{mathml} reads as {:?}", read.value.expressions);
        };
        expression.clone()
    };
    let vector = read(r#"<mover accent="true"><mi>v</mi><mo>→</mo></mover>"#);
    assert!(
        matches!(&vector, oxoffice_docx::MathExpression::Accent(accent) if accent.character == "\u{20d7}"),
        "{vector:?}"
    );
    for notation in ["roundedbox", "circle"] {
        let boxed = read(&format!(
            r#"<menclose notation="{notation}"><mi>x</mi></menclose>"#
        ));
        assert!(
            matches!(&boxed, oxoffice_docx::MathExpression::BorderBox(border)
                if [border.hide_top, border.hide_bottom, border.hide_left, border.hide_right] == [None; 4]),
            "{notation}: {boxed:?}"
        );
    }
    let struck = read(r#"<menclose notation="horizontalstrike"><mi>x</mi></menclose>"#);
    assert!(
        matches!(&struck, oxoffice_docx::MathExpression::BorderBox(border)
            if border.hide_top == Some(true) && border.strike_horizontal == Some(true)),
        "{struck:?}"
    );
    let wrapped = read(
        r#"<semantics><mphantom><mi>x</mi></mphantom><annotation encoding="StarMath 5.0">phantom x</annotation></semantics>"#,
    );
    assert!(
        matches!(wrapped, oxoffice_docx::MathExpression::Phantom(_)),
        "{wrapped:?}"
    );
}

#[test]
fn every_officemath_object_reaches_mathml_and_latex() {
    let x = "<m:e><m:r><m:t>x</m:t></m:r></m:e>";
    for (body, mathml, latex) in [
        (
            format!(r#"<m:func><m:fName><m:r><m:rPr><m:sty m:val="p"/></m:rPr><m:t>log</m:t></m:r></m:fName>{x}</m:func>"#),
            "<mi mathvariant=\"normal\">log</mi></mrow><mo>\u{2061}</mo><mrow><mi>x</mi>",
            "\\mathrm{log}\\,x",
        ),
        (
            format!(r#"<m:bar><m:barPr><m:pos m:val="top"/></m:barPr>{x}</m:bar>"#),
            "<mover accent=\"true\"><mrow><mi>x</mi></mrow><mo>\u{203e}</mo></mover>",
            "\\overline{x}",
        ),
        (
            format!("<m:bar>{x}</m:bar>"),
            "<munder accentunder=\"true\"><mrow><mi>x</mi></mrow><mo>_</mo></munder>",
            "\\underline{x}",
        ),
        (
            format!(r#"<m:box><m:boxPr><m:opEmu m:val="1"/></m:boxPr>{x}</m:box>"#),
            "<mrow><mi>x</mi></mrow>",
            "{x}",
        ),
        (
            format!("<m:borderBox>{x}</m:borderBox>"),
            "<menclose notation=\"box\"><mrow><mi>x</mi></mrow></menclose>",
            "\\boxed{x}",
        ),
        (
            format!("<m:groupChr>{x}</m:groupChr>"),
            "<munder><mrow><mi>x</mi></mrow><mo stretchy=\"true\">\u{23df}</mo></munder>",
            "\\underbrace{x}",
        ),
        (
            format!(r#"<m:phant><m:phantPr><m:show m:val="0"/></m:phantPr>{x}</m:phant>"#),
            "<mphantom><mrow><mi>x</mi></mrow></mphantom>",
            "\\phantom{x}",
        ),
        (
            "<m:eqArr><m:e><m:r><m:t>x&amp;=1</m:t></m:r></m:e><m:e><m:r><m:t>y&amp;=2</m:t></m:r></m:e></m:eqArr>".to_owned(),
            "<mtable columnalign=\"right left\"><mtr><mtd><mi>x</mi></mtd><mtd>",
            "\\begin{aligned}x&=1\\\\y&=2\\end{aligned}",
        ),
        (
            "<m:eqArr><m:e><m:r><m:t>x</m:t></m:r></m:e><m:e><m:r><m:t>y</m:t></m:r></m:e></m:eqArr>".to_owned(),
            "<mtable><mtr><mtd><mi>x</mi></mtd></mtr><mtr><mtd><mi>y</mi></mtd></mtr></mtable>",
            "\\begin{gathered}x\\\\y\\end{gathered}",
        ),
    ] {
        let equation = oxoffice_docx::CT_OMath::from_xml(
            format!(r#"<m:oMath xmlns:m="{MATH_NAMESPACE}">{body}</m:oMath>"#).as_bytes(),
        )
        .unwrap();
        let argument = oxoffice_docx::MathArgument::new(equation.expressions.clone());
        let converted = oxoffice_docx::equation_to_mathml(&argument);
        assert!(converted.diagnostics.is_empty(), "{body}: {:?}", converted.diagnostics);
        assert!(converted.value.contains(mathml), "{body}: {}", converted.value);
        let converted = oxoffice_docx::equation_to_latex(&argument);
        assert!(converted.diagnostics.is_empty(), "{body}: {:?}", converted.diagnostics);
        assert_eq!(converted.value, latex, "{body}");
    }
}

// A math run's own colour and size, which the layout draws, reach MathML as
// its style; LaTeX says it leaves them out.
#[test]
fn a_math_run_colour_and_size_reach_mathml_and_are_reported_by_latex() {
    let equation = oxoffice_docx::CT_OMath::from_xml(
        format!(
            r#"<m:oMath xmlns:m="{MATH_NAMESPACE}" xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><m:r><w:rPr><w:color w:val="ff0000"/><w:sz w:val="32"/></w:rPr><m:t>x</m:t></m:r><m:r><w:rPr><w:rFonts w:ascii="Cambria Math"/></w:rPr><m:t>y</m:t></m:r></m:oMath>"#
        )
        .as_bytes(),
    )
    .unwrap();
    let argument = oxoffice_docx::MathArgument::new(equation.expressions.clone());
    let mathml = oxoffice_docx::equation_to_mathml(&argument);
    assert!(
        mathml.value.contains(
            r##"<mstyle mathcolor="#FF0000" mathsize="16pt"><mi>x</mi></mstyle><mi>y</mi>"##
        ),
        "{}",
        mathml.value
    );
    let latex = oxoffice_docx::equation_to_latex(&argument);
    assert!(
        latex
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message == "OfficeMath run colour and size were discarded"),
        "{:?}",
        latex.diagnostics
    );
}

#[test]
fn equation_content_outside_the_supported_subset_is_reported() {
    // A tracked insertion around a math run is kept as preserved XML, not as
    // a typed expression.
    let func = concat!(
        r#"<w:ins w:id="9" w:author="A" w:date="2026-01-01T00:00:00Z">"#,
        r#"<m:r><m:t>sin x</m:t></m:r></w:ins>"#
    );
    let doc = reopen(&mut doc_with_body(&format!(
        concat!(
            r#"<w:p><m:oMath xmlns:m="{ns}">{func}<m:r><m:t>=0</m:t></m:r></m:oMath></w:p>"#,
            r#"<w:p><m:oMath xmlns:m="{ns}">{func}</m:oMath></w:p>"#,
        ),
        ns = MATH_NAMESPACE,
        func = func
    )));
    let (html, diagnostics) = doc.to_html_fragment_with_diagnostics();
    assert!(
        diagnostics.iter().any(|message| message
            == "equation 1 written as MathML without its content outside the supported subset"),
        "{diagnostics:?}"
    );
    assert!(
        diagnostics
            .iter()
            .any(|message| message.starts_with("equation 2 left out of the MathML")),
        "{diagnostics:?}"
    );
    assert_eq!(html.matches("<math").count(), 1, "{html}");
    let (markdown, diagnostics) = doc.to_markdown_with_diagnostics();
    assert!(
        diagnostics
            .iter()
            .any(|message| message.starts_with("equation 2 left out of the LaTeX")),
        "{diagnostics:?}"
    );
    assert_eq!(markdown.matches('$').count(), 2, "{markdown}");
}

#[test]
fn equations_in_wrappers_and_tracked_changes_reach_both_exports_in_their_place() {
    let equation = |text: &str| {
        format!(r#"<m:oMath xmlns:m="{MATH_NAMESPACE}"><m:r><m:t>{text}</m:t></m:r></m:oMath>"#)
    };
    let date = r#"w:author="A" w:date="2026-01-01T00:00:00Z""#;
    let doc = reopen(&mut doc_with_body(&format!(
        concat!(
            // In a smart tag.
            r#"<w:p><w:smartTag w:uri="urn:u" w:element="e"><w:r><w:t xml:space="preserve">tag </w:t></w:r>{y}</w:smartTag>"#,
            r#"<w:r><w:t xml:space="preserve"> end</w:t></w:r></w:p>"#,
            // In a tracked insertion, and a deleted one left out.
            r#"<w:p><w:ins w:id="1" {date}><w:r><w:t xml:space="preserve">new </w:t></w:r>{z}</w:ins>"#,
            r#"<w:del w:id="2" {date}>{q}</w:del><w:r><w:t xml:space="preserve"> kept</w:t></w:r></w:p>"#,
            // In a paragraph whose mark is deleted: it joins the next one.
            r#"<w:p><w:pPr><w:rPr><w:del w:id="3" {date}/></w:rPr></w:pPr>"#,
            r#"<w:r><w:t xml:space="preserve">first </w:t></w:r>{a}</w:p>"#,
            r#"<w:p><w:r><w:t xml:space="preserve"> second</w:t></w:r></w:p>"#,
            // Document text with a dollar.
            r#"<w:p><w:r><w:t xml:space="preserve">costs $5 if </w:t></w:r>{x}</w:p>"#,
        ),
        y = equation("y"),
        z = equation("z"),
        q = equation("q"),
        a = equation("a"),
        x = equation("x"),
        date = date,
    )));
    let markdown = doc.to_markdown();
    for line in [
        "tag $y$ end",
        "new $z$ kept",
        "first $a$ second",
        "costs \\$5 if $x$",
    ] {
        assert!(markdown.contains(line), "{line}: {markdown}");
    }
    assert!(!markdown.contains("$q$"), "{markdown}");
    let html = doc.to_html_fragment();
    assert_eq!(html.matches("<math").count(), 4, "{html}");
    assert!(
        html.find("tag ").unwrap() < html.find("<mi>y</mi>").unwrap(),
        "{html}"
    );
    assert!(
        html.find("first ").unwrap() < html.find("<mi>a</mi>").unwrap(),
        "{html}"
    );
}

/// A document whose body holds this raw XML, with the math namespace
/// declared on the document root, as Word writes it, not on each equation.
fn doc_with_math_body(body: &str) -> Document {
    let mut doc = doc_with_body(body);
    let bytes = doc.to_bytes().unwrap();
    let mut package = OpcPackage::from_reader(Cursor::new(bytes)).unwrap();
    let part = package.main_document_part().unwrap();
    let xml = String::from_utf8(package.get_part(&part).unwrap().to_vec()).unwrap();
    let xml = xml.replacen(
        "<w:document ",
        &format!(r#"<w:document xmlns:m="{MATH_NAMESPACE}" "#),
        1,
    );
    package.set_part(&part, xml.into_bytes());
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    Document::from_bytes(&out.into_inner()).unwrap()
}

#[test]
fn equations_word_writes_in_wrappers_fields_and_display_groups_reach_both_exports() {
    let doc = doc_with_math_body(concat!(
        // In a smart tag, `m` declared on the root only.
        r#"<w:p><w:smartTag w:uri="urn:u" w:element="e"><w:r><w:t xml:space="preserve">tag </w:t></w:r>"#,
        r#"<m:oMath><m:r><m:t>y</m:t></m:r></m:oMath></w:smartTag></w:p>"#,
        // In a simple field's result.
        r#"<w:p><w:fldSimple w:instr=" QUOTE x "><w:r><w:t xml:space="preserve">field </w:t></w:r>"#,
        r#"<m:oMath><m:r><m:t>f</m:t></m:r></m:oMath></w:fldSimple></w:p>"#,
        // A centred display group.
        r#"<w:p><m:oMathPara><m:oMathParaPr><m:jc m:val="center"/></m:oMathParaPr>"#,
        r#"<m:oMath><m:r><m:t>d</m:t></m:r></m:oMath></m:oMathPara></w:p>"#,
        // After a two-run field, in a tracked insertion: the field's result
        // stays, before the equation.
        r#"<w:p><w:ins w:id="5" w:author="A" w:date="2026-01-01T00:00:00Z"><w:fldSimple w:instr=" QUOTE a ">"#,
        r#"<w:r><w:t>1</w:t></w:r><w:r><w:t>2</w:t></w:r></w:fldSimple>"#,
        r#"<m:oMath><m:r><m:t>z</m:t></m:r></m:oMath><w:r><w:t>C</w:t></w:r></w:ins></w:p>"#,
        // The same after a run: the equation keeps its place in the line.
        r#"<w:p><w:r><w:t>A</w:t></w:r><w:ins w:id="6" w:author="A" w:date="2026-01-01T00:00:00Z">"#,
        r#"<w:fldSimple w:instr=" QUOTE b "><w:r><w:t>34</w:t></w:r></w:fldSimple>"#,
        r#"<m:oMath><m:r><m:t>w</m:t></m:r></m:oMath><w:r><w:t>D</w:t></w:r></w:ins></w:p>"#,
    ));
    let (markdown, diagnostics) = doc.to_markdown_with_diagnostics();
    assert!(markdown.contains("tag $y$"), "{markdown}");
    assert!(markdown.contains("field $f$"), "{markdown}");
    assert!(markdown.contains("$$d$$"), "{markdown}");
    assert!(
        diagnostics
            .iter()
            .any(|message| message == "display group of equation 3: its justification was left out"),
        "{diagnostics:?}"
    );
    // Both exports place it before the run that follows it.
    assert!(markdown.contains("12$z$C"), "{markdown}");
    assert!(markdown.contains("A34$w$D"), "{markdown}");
    let html = doc.to_html_fragment();
    assert_eq!(html.matches("<math").count(), 5, "{html}");
    assert!(html.contains(">A34<math"), "{html}");
    assert!(html.contains(">12<math"), "{html}");
    assert!(html.contains("<mi>z</mi></math>C</p>"), "{html}");
}

// ---- Corpus ----

// ---- Round trips ----

// ---- Imports ----

#[test]
fn html_import_maps_headings_formats_and_table_spans() {
    let result = Document::from_html(concat!(
        "<h1>Title</h1><h3>Section</h3>",
        "<p>a <b>bold</b> <i>italic</i> <u>under</u> <s>struck</s> x<sup>2</sup> H<sub>2</sub>O ",
        "<span style=\"color:#ff0000\">red</span> <mark>marked</mark></p>",
        "<table><tr><td rowspan=\"2\">a</td><td colspan=\"2\">b</td></tr><tr><td>c</td><td>e</td></tr></table>",
    ))
    .unwrap();
    assert_eq!(result.diagnostics, []);
    let doc = reopen(&mut { result.document });
    assert_eq!(texts(&doc)[..2], ["Title", "Section"]);
    assert_eq!(doc.paragraph(0).unwrap().style_id(), Some("Heading1"));
    assert_eq!(doc.paragraph(1).unwrap().style_id(), Some("Heading3"));
    let paragraph = doc.paragraph(2).unwrap();
    assert!(run_with_text(&paragraph, "bold").is_bold());
    assert!(run_with_text(&paragraph, "italic").is_italic());
    assert!(run_with_text(&paragraph, "under").is_underline());
    assert!(run_with_text(&paragraph, "struck").is_strike());
    let raised: Vec<Option<String>> = paragraph
        .runs()
        .filter(|run| run.text() == "2")
        .map(|run| run.vert_align().map(str::to_owned))
        .collect();
    assert_eq!(
        raised,
        [Some("superscript".to_owned()), Some("subscript".to_owned())]
    );
    assert_eq!(run_with_text(&paragraph, "red").color(), Some("FF0000"));
    assert_eq!(
        run_with_text(&paragraph, "marked").shading_fill(),
        Some("FFFF00")
    );
    assert!(!run_with_text(&paragraph, "a ").is_bold());

    let table = doc.table(0).unwrap();
    let first = table.row(0).unwrap();
    assert!(matches!(
        first.cell(0).unwrap().v_merge(),
        Some(VMerge::Restart)
    ));
    assert_eq!(first.cell(1).unwrap().grid_span(), Some(2));
    let second = table.row(1).unwrap();
    assert!(matches!(
        second.cell(0).unwrap().v_merge(),
        Some(VMerge::Continue)
    ));
    let second_texts: Vec<String> = (0..second.cell_count())
        .map(|index| second.cell(index).unwrap().text())
        .collect();
    assert_eq!(second_texts, ["", "c", "e"]);
}

#[test]
fn html_import_drops_scripts_handlers_and_unsafe_links_and_says_so() {
    let result = Document::from_html(concat!(
        "<p onclick=\"steal()\">Hello <script>evil()</script>",
        "<a href=\"javascript:alert(2)\">js</a> <a href=\"https://example.com/x\">ok</a></p>",
        "<iframe src=\"https://example.com/frame\">framed</iframe>",
    ))
    .unwrap();
    let reported: Vec<(&str, &str)> = result
        .diagnostics
        .iter()
        .map(|diagnostic| (diagnostic.location.as_str(), diagnostic.message.as_str()))
        .collect();
    assert_eq!(
        reported,
        [
            ("html/body/p[1]/script[1]", "dropped HTML script"),
            (
                "html/body/p[1]/a[1]",
                "dropped HTML link target and retained anchor text"
            ),
            ("html/body/iframe[1]", "dropped HTML iframe content"),
        ]
    );
    let doc = reopen(&mut { result.document });
    assert_eq!(texts(&doc), ["Hello js ok"]);
    let xml = doc.part_xml("word/document.xml").unwrap();
    for dropped in ["evil", "steal", "javascript", "framed"] {
        assert!(!xml.contains(dropped), "{dropped} reached the document");
    }
    let paragraph = doc.paragraph(0).unwrap();
    let urls: Vec<Option<String>> = paragraph
        .hyperlink_spans()
        .into_iter()
        .map(|(_, _, relationship)| doc.hyperlink_url(relationship.expect("a relationship")))
        .collect();
    assert_eq!(urls, [Some("https://example.com/x".to_owned())]);
}

#[test]
fn html_import_embeds_inline_and_supplied_images_and_keeps_the_alt_text_of_missing_ones() {
    let html = format!(
        "<p>a <img src=\"data:image/png;base64,{}\" alt=\"inline dot\"> b \
         <img src=\"dot.png\" alt=\"named dot\" width=\"20\" height=\"20\"> c \
         <img src=\"missing.png\" alt=\"gone\"></p>",
        BASE64.encode(PNG)
    );
    let supplied = [HtmlImageResource {
        source: "dot.png",
        bytes: PNG,
        filename: "dot.png",
    }];
    let result = Document::from_html_with_options(&html, None, &supplied).unwrap();
    let reported: Vec<(&str, &str)> = result
        .diagnostics
        .iter()
        .map(|diagnostic| (diagnostic.location.as_str(), diagnostic.message.as_str()))
        .collect();
    assert_eq!(
        reported,
        [(
            "html/body/p[1]/img[3]",
            "dropped unresolved HTML image `missing.png` and retained alternate text"
        )]
    );
    let doc = reopen(&mut { result.document });
    let pictures: Vec<(Option<String>, bool, String)> = doc
        .pictures()
        .unwrap()
        .into_iter()
        .map(|picture| {
            (
                picture.description,
                picture.bytes == PNG,
                picture.content_type,
            )
        })
        .collect();
    assert_eq!(
        pictures,
        [
            (Some("inline dot".to_owned()), true, "image/png".to_owned()),
            (Some("named dot".to_owned()), true, "image/png".to_owned()),
        ]
    );
    assert_eq!(
        texts(&doc)[0].split_whitespace().collect::<Vec<_>>(),
        ["a", "b", "c", "gone"]
    );

    // Without the supplied bytes, a named image is dropped the same way.
    let plain = Document::from_html("<p><img src=\"dot.png\" alt=\"named dot\"></p>").unwrap();
    assert_eq!(texts(&plain.document), ["named dot"]);
    assert!(plain.document.pictures().unwrap().is_empty());
    assert_eq!(plain.diagnostics.len(), 1);
}

#[test]
fn html_pictures_wider_than_the_text_column_are_scaled_down_to_it_and_never_up() {
    let column = 5_943_600_i64; // 6.5 in, the text column of a new document
    let html = format!(
        "<p><img src=\"data:image/png;base64,{png}\" width=\"1000\" height=\"500\" alt=\"wide\"></p>\
         <p><img src=\"data:image/png;base64,{png}\" width=\"100\" height=\"50\" alt=\"fits\"></p>\
         <p><img src=\"data:image/png;base64,{png}\" style=\"width: 1200px; height: 600px\" alt=\"css\"></p>\
         <p><img src=\"data:image/png;base64,{png}\" style=\"width: 150px\" alt=\"css fits\"></p>\
         <p><img src=\"data:image/png;base64,{wide}\" alt=\"natural\"></p>",
        png = BASE64.encode(PNG),
        wide = BASE64.encode(WIDE_PNG)
    );
    let doc = reopen(&mut Document::from_html(&html).unwrap().document);
    let sizes: Vec<(i64, i64)> = doc
        .pictures()
        .unwrap()
        .into_iter()
        .map(|picture| (picture.width, picture.height))
        .collect();
    assert_eq!(
        sizes,
        [
            (column, column / 2),
            (100 * 9525, 50 * 9525),
            (column, column / 2),
            (150 * 9525, 150 * 9525),
            (column, column / 2),
        ]
    );
}

/// The sizes (EMU) of the pictures of `html`, in order, read from the saved document.
fn picture_sizes(html: &str) -> Vec<(i64, i64)> {
    let doc = reopen(&mut Document::from_html(html).unwrap().document);
    doc.pictures()
        .unwrap()
        .into_iter()
        .map(|picture| (picture.width, picture.height))
        .collect()
}

fn wide(attributes: &str) -> String {
    format!(
        "<img src=\"data:image/png;base64,{}\" {attributes}>",
        BASE64.encode(WIDE_PNG)
    )
}

const COLUMN: i64 = 5_943_600;

#[test]
fn an_html_picture_given_in_a_percentage_takes_that_share_of_its_room() {
    let html = format!(
        "<p>{}</p><p>{}</p>",
        wide("width=\"100%\""),
        wide("style=\"width: 50%\"")
    );
    assert_eq!(
        picture_sizes(&html),
        [(COLUMN, COLUMN / 2), (COLUMN / 2, COLUMN / 4)]
    );
}

#[test]
fn an_html_picture_size_reads_every_css_unit_and_the_style_wins_over_the_attribute() {
    let html = format!(
        "<p>{}</p><p>{}</p><p>{}</p><p>{}</p><p>{}</p>",
        wide("style=\"width: 1in\""),
        wide("style=\"width: 2.54cm\""),
        wide("style=\"width: 25.4mm\""),
        wide("width=\"100\" style=\"width: 200px\""),
        wide("style=\"width: 1400px\""),
    );
    let sizes = picture_sizes(&html);
    assert_eq!(sizes[0], (914_400, 457_200));
    assert_eq!(sizes[1], (914_400, 457_200));
    assert_eq!(sizes[2], (914_400, 457_200));
    assert_eq!(sizes[3], (200 * 9525, 100 * 9525));
    // Above 1000 pt it is read, then fitted to the column.
    assert_eq!(sizes[4], (COLUMN, COLUMN / 2));
}

#[test]
fn an_html_picture_size_that_cannot_be_read_is_reported_and_the_picture_kept() {
    let html = format!("<p>{}</p>", wide("width=\"wide\" style=\"height: 3em\""));
    let result = Document::from_html(&html).unwrap();
    let reported: Vec<_> = result
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.property.clone().unwrap_or_default())
        .collect();
    assert_eq!(
        reported,
        ["width", "style height"],
        "{:?}",
        result.diagnostics
    );
    let doc = reopen(&mut { result.document });
    let picture = &doc.pictures().unwrap()[0];
    assert_eq!((picture.width, picture.height), (COLUMN, COLUMN / 2));
}

#[test]
fn html_pictures_in_a_table_fit_their_cell() {
    let html = format!(
        "<table><tr><td>{}</td><td>{}</td></tr></table>",
        wide(""),
        wide("")
    );
    // Two cells of 9360 / 2 twips, less the 108 twips of margin on each side.
    let cell = (4680 - 216) * 635;
    assert_eq!(picture_sizes(&html), [(cell, cell / 2), (cell, cell / 2)]);
}

#[test]
fn html_pictures_fit_the_column_of_a_template_with_two_columns() {
    let mut template = Document::new();
    template.set_columns(2, Length::inches(0.5));
    let template = reopen(&mut template);
    let html = format!("<p>{}</p>", wide(""));
    let result = Document::from_html_with_options(&html, Some(&template), &[]).unwrap();
    let doc = reopen(&mut { result.document });
    // (9360 - 720) / 2 twips.
    let column = 4320 * 635;
    assert_eq!(
        doc.pictures().unwrap()[0].width,
        column,
        "{:?}",
        doc.pictures().unwrap()[0].height
    );
}

#[test]
fn html_inserted_in_a_section_fits_that_section_not_the_last() {
    let mut doc = doc_with(&["first", "second"]);
    doc.insert_section(1).unwrap();
    // The last section is landscape and wide.
    doc.set_page_size(Length::inches(11.0), Length::inches(8.5));
    let mut doc = reopen(&mut doc);
    let items = doc.story_items(&body_story(&doc)).unwrap();
    let at = items[0].location().clone();
    doc.insert_html_fragment(&at, &format!("<p>{}</p>", wide("")), &[])
        .unwrap();
    let doc = reopen(&mut doc);
    assert_eq!(doc.pictures().unwrap()[0].width, COLUMN);
}

#[test]
fn html_inserted_in_a_cell_fits_the_grid_columns_the_cell_spans() {
    let cell = |properties: &str, text: &str| {
        format!("<w:tc>{properties}<w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc>")
    };
    let row =
        |properties: &str, cells: &[String]| format!("<w:tr>{properties}{}</w:tr>", cells.concat());
    let table = |properties: &str, columns: &[i32], rows: &str| {
        let grid: String = columns
            .iter()
            .map(|width| format!(r#"<w:gridCol w:w="{width}"/>"#))
            .collect();
        let grid = if grid.is_empty() {
            grid
        } else {
            format!("<w:tblGrid>{grid}</w:tblGrid>")
        };
        format!("<w:tbl><w:tblPr>{properties}</w:tblPr>{grid}{rows}</w:tbl>")
    };
    let control =
        |content: &str| format!("<w:sdt><w:sdtPr/><w:sdtContent>{content}</w:sdtContent></w:sdt>");
    let bare =
        |first: &str, second: &str| table("", &[], &row("", &[cell("", first), cell("", second)]));
    // No cell gives its own width.
    let body = [
        // An unequal grid, the second cell spanning its last two columns.
        table(
            "",
            &[2000, 1000, 6360],
            &row(
                "",
                &[
                    cell("", "a"),
                    cell(r#"<w:tcPr><w:gridSpan w:val="2"/></w:tcPr>"#, "b"),
                ],
            ),
        ),
        // No grid and a width; neither, which takes the text column (9360
        // twips).
        table(
            r#"<w:tblW w:w="6000" w:type="dxa"/>"#,
            &[],
            &row("", &[cell("", "c"), cell("", "d")]),
        ),
        bare("e", "f"),
        // A row that starts after the first grid column.
        table(
            "",
            &[1000, 2000, 6360],
            &row(
                r#"<w:trPr><w:gridBefore w:val="1"/></w:trPr>"#,
                &[cell("", "g"), cell("", "h")],
            ),
        ),
        // A row a content control holds (a repeating section), and a cell
        // one holds.
        table(
            "",
            &[2000, 7360],
            &control(&row("", &[cell("", "i"), cell("", "j")])),
        ),
        table(
            "",
            &[1500, 7860],
            &row("", &[control(&cell("", "k")), cell("", "l")]),
        ),
        // A 3000-twip cell holding two tables with no grid and no width, the
        // second in a block control.
        table(
            "",
            &[3000, 6360],
            &row(
                "",
                &[
                    format!(
                        "<w:tc>{}{}<w:p/></w:tc>",
                        bare("m", "n"),
                        control(&bare("o", "p"))
                    ),
                    cell("", "q"),
                ],
            ),
        ),
        "<w:p/>".to_owned(),
    ]
    .concat();
    let mut doc = doc_with_body(&body);
    let labels = ["a", "b", "c", "e", "g", "h", "i", "j", "k", "l", "m", "o"];
    for label in labels {
        let at = doc
            .stories()
            .unwrap()
            .into_iter()
            .filter(|story| story.kind() == StoryKind::TableCell)
            .find_map(|story| {
                doc.story_items(&story)
                    .unwrap()
                    .into_iter()
                    .find(|item| item.text().unwrap().as_deref() == Some(label))
                    .map(|item| item.location().clone())
            })
            .unwrap_or_else(|| panic!("no cell holds {label}"));
        doc.insert_html_fragment(&at, &format!("<p>{}</p>", wide("")), &[])
            .unwrap();
    }
    let doc = reopen(&mut doc);
    let widths: Vec<i64> = doc
        .pictures()
        .unwrap()
        .iter()
        .map(|picture| picture.width)
        .collect();
    // Each less the 108 twips of cell margin on each side.
    let room = |twips: i64| (twips - 216) * 635;
    // A nested cell shares the text of its 3000-twip cell.
    let nested = room((3000 - 216) / 2);
    assert_eq!(
        widths,
        [
            room(2000),
            room(1000 + 6360),
            room(6000 / 2),
            room(9360 / 2),
            room(2000),
            room(6360),
            room(2000),
            room(7360),
            room(1500),
            room(7860),
            nested,
            nested,
        ]
    );
}

#[test]
fn html_pictures_in_a_list_item_and_a_quote_leave_room_for_the_indent() {
    let html = format!(
        "<ul><li>{}</li></ul><blockquote><p>{}</p></blockquote>",
        wide(""),
        wide("")
    );
    let sizes = picture_sizes(&html);
    assert!(sizes[0].0 < COLUMN, "{sizes:?}");
    assert!(sizes[1].0 < COLUMN, "{sizes:?}");
    assert_eq!(sizes[0].1 * 2, sizes[0].0);
}

#[test]
fn a_picture_taller_than_the_text_is_scaled_down_to_its_height() {
    let html = format!(
        "<p><img src=\"data:image/png;base64,{}\"></p>",
        BASE64.encode(TALL_PNG)
    );
    // 9 in of text between the margins of a Letter page.
    let text_height = 9 * 914_400;
    let [(width, height)] = picture_sizes(&html)[..] else {
        panic!("one picture");
    };
    assert_eq!(height, text_height);
    assert_eq!(width, text_height / 4);
}

#[test]
fn markdown_pictures_wider_than_the_text_column_are_scaled_down_keeping_their_ratio() {
    let markdown = format!("![big](data:image/png;base64,{})", BASE64.encode(WIDE_PNG));
    let doc = reopen(&mut Document::from_markdown(&markdown).unwrap().document);
    let sizes: Vec<(i64, i64)> = doc
        .pictures()
        .unwrap()
        .into_iter()
        .map(|picture| (picture.width, picture.height))
        .collect();
    assert_eq!(sizes, [(5_943_600, 2_971_800)]);
}

#[test]
fn markdown_import_reads_commonmark_and_locates_what_it_drops_in_the_source() {
    let markdown = concat!(
        "# Head\n\n",
        "Some **bold**, *it*, ~~gone~~ and `code` with [a link](https://example.com/x), ",
        "[bad](javascript:alert(1)) and <span>raw</span>.\n\n",
        "> quoted\n\n",
        "```\nfenced\n```\n\n",
        "| A | B |\n| --- | --- |\n| 1 | x\\|y |\n",
    );
    let result = Document::from_markdown(markdown).unwrap();
    let dropped: Vec<(&str, &str)> = result
        .diagnostics
        .iter()
        .map(|diagnostic| {
            let (start, end) = diagnostic
                .location
                .strip_prefix("bytes ")
                .and_then(|range| range.split_once(".."))
                .unwrap_or_else(|| panic!("{diagnostic:?}"));
            (
                &markdown[start.parse::<usize>().unwrap()..end.parse::<usize>().unwrap()],
                diagnostic.message.as_str(),
            )
        })
        .collect();
    assert_eq!(
        dropped,
        [
            (
                "[bad](javascript:alert(1))",
                "dropped HTML link target and retained anchor text"
            ),
            ("<span>", "dropped raw Markdown HTML"),
            ("</span>", "dropped raw Markdown HTML"),
        ]
    );

    let doc = reopen(&mut { result.document });
    assert_eq!(
        texts(&doc),
        [
            "Head",
            "Some bold, it, gone and code with a link, bad and raw.",
            "quoted",
            "fenced\n"
        ]
    );
    let styles: Vec<Option<String>> = doc
        .paragraphs()
        .iter()
        .map(|paragraph| paragraph.style_id().map(str::to_owned))
        .collect();
    assert_eq!(
        styles,
        [
            Some("Heading1".to_owned()),
            None,
            Some("Quote".to_owned()),
            Some("HTMLPreformatted".to_owned()),
        ]
    );
    let body = doc.paragraph(1).unwrap();
    assert!(run_with_text(&body, "bold").is_bold());
    assert!(run_with_text(&body, "it").is_italic());
    assert!(run_with_text(&body, "gone").is_strike());
    assert_eq!(run_with_text(&body, "code").style_id(), Some("HTMLCode"));
    let urls: Vec<Option<String>> = body
        .hyperlink_spans()
        .into_iter()
        .map(|(_, _, relationship)| doc.hyperlink_url(relationship.expect("a relationship")))
        .collect();
    assert_eq!(urls, [Some("https://example.com/x".to_owned())]);
    let table = doc.table(0).unwrap();
    assert_eq!(table.cell(0, 1).unwrap().text(), "B");
    assert_eq!(table.cell(1, 1).unwrap().text(), "x|y");
}

const M_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";
const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

/// `math` (OMML whose root declares `m` and `w`) as the only equation of a
/// paragraph, written to RTF and read back: the RTF, what writing it
/// reported, and the OMML read back.
fn equation_through_rtf(math: &str) -> (String, Vec<String>, String) {
    use oxoffice_docx_oxml::math::{CT_OMath, CT_OMathPara, OfficeMath};
    let equation = if math.starts_with("<m:oMathPara") {
        OfficeMath::Display(CT_OMathPara::from_xml(math.as_bytes()).unwrap())
    } else {
        OfficeMath::Inline(CT_OMath::from_xml(math.as_bytes()).unwrap())
    };
    let mut doc = Document::new();
    doc.add_paragraph("").add_equation(equation).unwrap();
    let written = doc.to_rtf_bytes().unwrap();
    let rtf = String::from_utf8(written.bytes).unwrap();
    let read = Document::from_rtf_bytes(rtf.as_bytes()).unwrap();
    assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
    let equation = read
        .document
        .paragraph(0)
        .unwrap()
        .equations()
        .next()
        .cloned()
        .unwrap();
    let xml = String::from_utf8(equation.to_xml().unwrap()).unwrap();
    let reported = written
        .diagnostics
        .into_iter()
        .map(|diagnostic| diagnostic.message)
        .collect();
    (rtf, reported, xml)
}

/// The OMML `math` as the typed model writes it back, without the
/// `xml:space` the RTF reader puts on every math text.
fn omml(math: &str) -> String {
    use oxoffice_docx_oxml::math::{CT_OMath, CT_OMathPara, OfficeMath};
    let equation = if math.starts_with("<m:oMathPara") {
        OfficeMath::Display(CT_OMathPara::from_xml(math.as_bytes()).unwrap())
    } else {
        OfficeMath::Inline(CT_OMath::from_xml(math.as_bytes()).unwrap())
    };
    without_space_preserve(&String::from_utf8(equation.to_xml().unwrap()).unwrap())
}

fn without_space_preserve(xml: &str) -> String {
    xml.replace(r#" xml:space="preserve""#, "")
}

#[test]
fn a_break_of_a_math_run_survives_rtf_and_its_alignment_point_is_reported() {
    // A display group aligned on `=`, its second line broken before `+`
    // and aligned at the first operator.
    let lines = |equals: &str, plus: &str| {
        format!(
            concat!(
                r#"<m:oMathPara xmlns:m="{m}" xmlns:w="{w}"><m:oMath><m:r><m:t>x</m:t></m:r>"#,
                r#"<m:r>{equals}<m:t>=</m:t></m:r><m:r><m:t>1</m:t></m:r></m:oMath><m:oMath>"#,
                r#"<m:r>{plus}<m:t>+</m:t></m:r><m:r><m:t>y</m:t></m:r></m:oMath></m:oMathPara>"#
            ),
            m = M_NS,
            w = W_NS,
            equals = equals,
            plus = plus,
        )
    };
    let aligned_break = r#"<m:rPr><m:brk m:alnAt="1"/></m:rPr>"#;
    let aligned = lines("<m:rPr><m:aln/></m:rPr>", aligned_break);
    let (rtf, reported, xml) = equation_through_rtf(&aligned);
    // The break in its run, as Word writes it; the alignment point, which
    // Word neither draws nor writes in a Word file at hand, reported.
    assert!(rtf.contains(r"{\mr\mscr0\msty2\mbrk0 +}"), "{rtf}");
    assert!(!rtf.contains(r"\maln"), "{rtf}");
    assert_eq!(reported.len(), 1, "{reported:?}");
    assert!(reported[0].contains("m:aln of a math run"), "{reported:?}");
    assert_eq!(
        without_space_preserve(&xml),
        omml(&lines("", aligned_break))
    );
    // A break with no alignment, or aligned elsewhere: no Word file shows
    // its number, reported.
    for other in ["<m:brk/>", r#"<m:brk m:alnAt="2"/>"#] {
        let (rtf, reported, xml) =
            equation_through_rtf(&lines("", &format!("<m:rPr>{other}</m:rPr>")));
        assert!(!rtf.contains(r"\mbrk"), "{rtf}");
        assert!(
            reported
                .iter()
                .any(|message| message.contains("m:brk of a math run")),
            "{other}: {reported:?}"
        );
        assert_eq!(without_space_preserve(&xml), omml(&lines("", "")));
    }
    // Written as a group of its own before the run, they are reported and
    // left out by the reader, not read as an element of the equation.
    let rtf = r"{\rtf1\ansi {\mmath{\*\moMath {\mr\mscr0\msty2 x}{\maln on}{\mr\mscr0\msty2 =}{\mbrk}{\mr\mscr0\msty2 1}}}\par}";
    let read = Document::from_rtf_bytes(rtf.as_bytes()).unwrap();
    let equation = read
        .document
        .paragraph(0)
        .unwrap()
        .equations()
        .next()
        .cloned()
        .unwrap();
    let xml = String::from_utf8(equation.to_xml().unwrap()).unwrap();
    assert!(!xml.contains("m:aln") && !xml.contains("m:brk"), "{xml}");
    for word in [r"\maln", r"\mbrk"] {
        assert!(
            read.diagnostics
                .iter()
                .any(|diagnostic| diagnostic.message.contains(word)),
            "{word}: {:?}",
            read.diagnostics
        );
    }
}

#[test]
fn an_equation_the_rtf_reader_cannot_rebuild_keeps_its_text() {
    // A run with no equation around it, and a run straight in a display
    // group: neither is OMML.
    for equation in [r"{\mmath {\mr x}}", r"{\mmath{\*\moMathPara {\mr x}}}"] {
        let rtf = format!(r"{{\rtf1\ansi Let {equation} hold.\par}}");
        let read = Document::from_rtf_bytes(rtf.as_bytes()).unwrap();
        let paragraph = read.document.paragraph(0).unwrap();
        assert_eq!(paragraph.text(), "Let x hold.", "{equation}");
        assert_eq!(paragraph.equations().count(), 0);
        assert!(
            read.diagnostics
                .iter()
                .any(|diagnostic| diagnostic.message.contains("could not be read")),
            "{:?}",
            read.diagnostics
        );
    }
}

/// A fraction as Word writes it: each run with its `w:rPr`, the construct
/// with its control properties; `formatting` and `control` replace them.
fn word_fraction(formatting: &str, coloured: &str, control: &str) -> String {
    format!(
        concat!(
            r#"<m:oMath xmlns:m="{m}" xmlns:w="{w}"><m:f><m:fPr>{control}</m:fPr>"#,
            r#"<m:num><m:r>{formatting}<m:t>x</m:t></m:r></m:num>"#,
            r#"<m:den><m:r>{coloured}<m:t>2</m:t></m:r></m:den></m:f></m:oMath>"#
        ),
        m = M_NS,
        w = W_NS,
        formatting = formatting,
        coloured = coloured,
        control = control,
    )
}

#[test]
fn an_equation_with_the_run_formatting_word_writes_survives_rtf_and_odt_round_trips() {
    use oxoffice_docx_oxml::math::{CT_OMath, OfficeMath};
    let font = r#"<w:rFonts w:ascii="Cambria Math" w:hAnsi="Cambria Math"/><w:i/>"#;
    let formatting = format!("<w:rPr>{font}</w:rPr>");
    let coloured = format!(r#"<w:rPr>{font}<w:color w:val="C00000"/></w:rPr>"#);
    let control = format!("<m:ctrlPr>{formatting}</m:ctrlPr>");
    let math = word_fraction(&formatting, &coloured, &control);
    // RTF: the OMML reads back whole but for the run formatting, which is
    // the math font's own; only the colour is reported.
    let (_, reported, xml) = equation_through_rtf(&math);
    assert_eq!(
        reported,
        vec![
            "equation 1 written in RTF without its character formatting of its math runs"
                .to_owned()
        ]
    );
    assert_eq!(
        without_space_preserve(&xml),
        omml(&word_fraction("", "", ""))
    );
    // ODT: the MathML reads back the same, nothing reported left out: the
    // math font and italic are MathML's own.
    let math = word_fraction(&formatting, &formatting, &control);
    let mut doc = Document::new();
    doc.add_paragraph("")
        .add_equation(OfficeMath::Inline(
            CT_OMath::from_xml(math.as_bytes()).unwrap(),
        ))
        .unwrap();
    let written = doc.to_odt_bytes().unwrap();
    assert!(written.diagnostics.is_empty(), "{:?}", written.diagnostics);
    let read = Document::from_odt_bytes(&written.bytes).unwrap();
    assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
    assert_eq!(
        equations_as_mathml(&read.document),
        equations_as_mathml(&doc)
    );
}

#[test]
fn a_formula_whose_mathml_cannot_be_read_is_reported_once() {
    let mut doc = Document::new();
    doc.add_paragraph("Let ")
        .add_equation(oxoffice_docx_oxml::math::OfficeMath::inline(
            oxoffice_docx::equation_from_latex("x=1")
                .unwrap()
                .value
                .expressions,
        ))
        .unwrap();
    let odt = doc.to_odt_bytes().unwrap().bytes;
    // A formula object whose MathML is not well formed, and no replacement
    // image in its frame.
    let broken = odt_edited(
        &odt,
        |name, bytes| {
            if name == "Object 1/content.xml" {
                br#"<math xmlns="http://www.w3.org/1998/Math/MathML"><mi>x</math>"#.to_vec()
            } else {
                bytes
            }
        },
        &[],
    );
    let read = Document::from_odt_bytes(&broken).unwrap();
    let frame: Vec<_> = read
        .diagnostics
        .iter()
        .filter(|diagnostic| format!("{diagnostic:?}").contains("draw:frame"))
        .collect();
    assert_eq!(frame.len(), 1, "{:?}", read.diagnostics);
    assert!(
        format!("{:?}", frame[0]).contains("is not a formula this reader reads"),
        "{frame:?}"
    );
    assert_eq!(read.document.paragraph(0).unwrap().equations().count(), 0);
}

#[test]
fn an_equation_after_a_link_is_not_part_of_the_link() {
    let mut doc = Document::new();
    let link = doc.add_hyperlink_relationship("https://example.com/");
    let mut paragraph = doc.add_paragraph("");
    paragraph.add_hyperlink("see", &link);
    let expressions = oxoffice_docx::equation_from_latex("y").unwrap().value;
    paragraph
        .add_equation(oxoffice_docx_oxml::math::OfficeMath::inline(
            expressions.expressions.clone(),
        ))
        .unwrap();
    paragraph.add_run(" here");
    let html = doc.to_html_fragment();
    assert!(html.contains("see</a><math"), "{html}");
    let markdown = doc.to_markdown();
    assert!(
        markdown.contains("[see](https://example.com/)$y$ here"),
        "{markdown}"
    );
}

#[test]
fn spaces_at_the_edges_of_a_math_run_survive_an_rtf_round_trip() {
    let math = format!(
        concat!(
            r#"<m:oMath xmlns:m="{m}" xmlns:w="{w}"><m:r><m:t>x</m:t></m:r>"#,
            r#"<m:r><m:rPr><m:nor/></m:rPr><m:t xml:space="preserve"> if </m:t></m:r>"#,
            r#"<m:r><m:t>y</m:t></m:r><m:r><m:rPr><m:nor/></m:rPr><m:t xml:space="preserve"> </m:t></m:r>"#,
            r#"<m:r><m:t>z</m:t></m:r></m:oMath>"#
        ),
        m = M_NS,
        w = W_NS,
    );
    let (_, _, xml) = equation_through_rtf(&math);
    assert!(
        xml.contains(r#"<m:t xml:space="preserve"> if </m:t>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<m:t xml:space="preserve"> </m:t>"#),
        "{xml}"
    );
}

#[test]
fn a_delimiter_shape_survives_an_rtf_round_trip() {
    let math = format!(
        concat!(
            r#"<m:oMath xmlns:m="{m}"><m:d><m:dPr><m:begChr m:val="["/><m:shp m:val="match"/></m:dPr>"#,
            r#"<m:e><m:r><m:t>x</m:t></m:r></m:e></m:d></m:oMath>"#
        ),
        m = "http://schemas.openxmlformats.org/officeDocument/2006/math"
    );
    let mut doc = Document::new();
    doc.add_paragraph("Let ")
        .add_equation(oxoffice_docx_oxml::math::OfficeMath::Inline(
            oxoffice_docx_oxml::math::CT_OMath::from_xml(math.as_bytes()).unwrap(),
        ))
        .unwrap();
    let written = doc.to_rtf_bytes().unwrap();
    let rtf = String::from_utf8(written.bytes).unwrap();
    assert!(rtf.contains(r"{\mshp match}"), "{rtf}");
    let read = Document::from_rtf_bytes(rtf.as_bytes()).unwrap().document;
    let equation = read
        .paragraph(0)
        .unwrap()
        .equations()
        .next()
        .cloned()
        .unwrap();
    let xml = String::from_utf8(equation.to_xml().unwrap()).unwrap();
    assert!(xml.contains(r#"<m:shp m:val="match"/>"#), "{xml}");
    assert!(!xml.contains("<m:shp><m:r>"), "{xml}");
}
