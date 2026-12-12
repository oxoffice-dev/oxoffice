//! Converting documents to PDF, read back with a real PDF parser: pages and
//! their sizes, where text lands, headers, footers, notes, tables, pictures,
//! fonts, links, outline, tags, PDF/A, metadata, determinism and the corpus.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use lopdf::Object;
use oxoffice_docx::paragraph::Alignment;
use oxoffice_docx::{
    CT_RPr, Document, Length, ListLevel, PdfConformance, PictureOptions, RenderOptions, StoryKind,
};
use oxoffice_docx_oxml::shared::ST_SectionType;
use oxoffice_render_test::fingerprint::Pixels;
use oxoffice_render_test::pdf::{Drawn, Element, Pdf};

use crate::support::{corpus_root, doc_with, doc_with_body, reopen};

/// One line of a page: the pieces on one baseline, in stream order, from
/// the left edge of its leftmost glyph to the right edge of its rightmost.
#[derive(Debug)]
struct Line {
    y: f64,
    text: String,
    left: f64,
    right: f64,
}

fn lines(pieces: &[Drawn]) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    for piece in pieces {
        match lines.last_mut() {
            Some(line) if (line.y - piece.y).abs() < 0.5 => {
                line.text.push_str(&piece.text);
                line.left = line.left.min(piece.x);
                line.right = line.right.max(piece.end);
            }
            _ => lines.push(Line {
                y: piece.y,
                text: piece.text.clone(),
                left: piece.x,
                right: piece.end,
            }),
        }
    }
    lines
}

/// The line of a page that holds `text`.
fn line_of(pdf: &Pdf, page: usize, text: &str) -> Line {
    lines(&pdf.drawn(page))
        .into_iter()
        .find(|line| line.text.contains(text))
        .unwrap_or_else(|| panic!("page {page} draws no line with {text:?}"))
}

/// Text without its white space, to compare text across line breaks and tabs.
fn squeeze(text: &str) -> String {
    text.chars().filter(|ch| !ch.is_whitespace()).collect()
}

/// The first page whose text holds `text`, white space aside.
fn page_with(pdf: &Pdf, text: &str) -> usize {
    (0..pdf.page_count())
        .find(|page| squeeze(&pdf.page_text(*page)).contains(&squeeze(text)))
        .unwrap_or_else(|| panic!("no page draws {text:?}"))
}

/// The text of a structure element and of the elements under it, read
/// through their marked content.
fn tagged_text(pdf: &Pdf, elements: &[Element], index: usize) -> String {
    let depth = elements[index].1;
    let below = elements[index + 1..]
        .iter()
        .take_while(|element| element.1 > depth);
    let mut pages: HashMap<usize, Vec<Drawn>> = HashMap::new();
    let mut text = String::new();
    for (page, mcid) in std::iter::once(&elements[index])
        .chain(below)
        .flat_map(|element| element.3.iter())
    {
        let drawn = pages.entry(*page).or_insert_with(|| pdf.drawn(*page));
        for piece in drawn.iter().filter(|piece| piece.mcid == Some(*mcid)) {
            text.push_str(&piece.text);
        }
    }
    text
}

// ---- Builders ----

/// The document converted with the bundled fonts only, whatever fonts the
/// machine has.
fn pdf_of(doc: &Document) -> Pdf {
    Pdf::read(
        &doc.to_pdf_deterministic()
            .expect("document converts to PDF"),
    )
}

/// A PNG of `width` by `height` RGB pixels, rows top first.
fn png(width: u32, height: u32, pixels: &[[u8; 3]]) -> Vec<u8> {
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFF_u32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    0xEDB8_8320 ^ (crc >> 1)
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend(kind);
        out.extend(data);
        let crc = crc32(&out[start..]);
        out.extend(crc.to_be_bytes());
    }
    let mut samples = Vec::new();
    for row in pixels.chunks(width as usize) {
        samples.push(0);
        samples.extend(row.iter().flatten());
    }
    let mut header = Vec::new();
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    header.extend([8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &header);
    let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&samples, 6);
    chunk(&mut out, b"IDAT", &compressed);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// A part of a corpus file, by its ZIP entry name.
fn corpus_part(name: &str, part: &str) -> Vec<u8> {
    let bytes = std::fs::read(corpus_root().join("files").join(name)).expect("corpus file");
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).expect("package is a ZIP");
    let mut data = Vec::new();
    zip.by_name(part)
        .expect("part is in the package")
        .read_to_end(&mut data)
        .expect("part inflates");
    data
}

// ---- Pages ----

#[test]
fn a_table_of_contents_entry_saved_by_libreoffice_keeps_its_title() {
    // LibreOffice writes the whole entry (number, tab, title, tab, page) as
    // the result of its PAGEREF; Word writes the page number alone.
    let entry = |result: &str| {
        format!(
            r#"<w:p><w:pPr><w:tabs><w:tab w:val="left" w:pos="720"/><w:tab w:val="right" w:pos="9000"/></w:tabs></w:pPr><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve">PAGEREF _Toc1 \h</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r>{result}</w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#
        )
    };
    let heading = r#"<w:p><w:bookmarkStart w:id="1" w:name="_Toc1"/><w:r><w:t>Motivation</w:t></w:r><w:bookmarkEnd w:id="1"/></w:p>"#;
    let libreoffice = entry("<w:t>1.1</w:t><w:tab/><w:t>Motivation</w:t><w:tab/><w:t>7</w:t>");
    let word = entry("<w:t>7</w:t>");
    // A level whose entry has no tab stop separates its parts with spaces.
    let spaced = entry("<w:t xml:space=\"preserve\">1.2 Research questions 9</w:t>");
    // The entry inside another field's result, closed in the same paragraph.
    let nested = format!(
        r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> QUOTE "x" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{}<w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
        entry("<w:t>1.3</w:t><w:tab/><w:t>Scope</w:t><w:tab/><w:t>8</w:t>")
            .split_once("</w:pPr>")
            .expect("an entry has paragraph properties")
            .1
            .trim_end_matches("</w:p>")
    );
    let pdf = pdf_of(&doc_with_body(&format!(
        "{libreoffice}{word}{spaced}{nested}{heading}"
    )));
    let lines: Vec<String> = lines(&pdf.drawn(0))
        .into_iter()
        .map(|line| squeeze(&line.text))
        .collect();
    assert_eq!(
        lines[..4],
        ["1.1Motivation7", "1", "1.2Researchquestions9", "1.3Scope8"],
        "the LibreOffice entries keep their stored text, the Word one gets the page"
    );
}

#[test]
fn a_page_break_just_before_a_next_page_section_break_adds_no_blank_page() {
    let section = r#"<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr>"#;
    let page_break = r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#;
    let doc = doc_with_body(&format!(
        r#"<w:p><w:r><w:t>First section</w:t></w:r></w:p>{page_break}<w:p><w:pPr>{section}</w:pPr></w:p><w:p><w:r><w:t>Second section</w:t></w:r></w:p>"#
    ));
    let pdf = pdf_of(&doc);
    assert_eq!(pdf.page_count(), 2, "the section break starts the page");
    assert_eq!(pdf.page_text(0), "First section");
    assert_eq!(pdf.page_text(1), "Second section");

    // Before a continuous section, which shares the page, the break keeps
    // its page.
    let continuous = section.replace("<w:pgSz", r#"<w:type w:val="continuous"/><w:pgSz"#);
    let doc = doc_with_body(&format!(
        r#"<w:p><w:r><w:t>First page</w:t></w:r></w:p>{page_break}<w:p><w:pPr>{section}</w:pPr></w:p><w:p><w:r><w:t>Second page</w:t></w:r></w:p><w:p><w:pPr>{continuous}</w:pPr></w:p><w:p><w:r><w:t>Third page</w:t></w:r></w:p>"#
    ));
    let pdf = pdf_of(&doc);
    assert_eq!(pdf.page_count(), 3);
    assert_eq!(pdf.page_text(0), "First page");
    assert_eq!(pdf.page_text(1), "Second page");
    assert_eq!(pdf.page_text(2), "Third page");

    // A section printing its endnotes at its end, with none to print, drops
    // the break too.
    let endnotes_at_end = section.replace(
        "<w:pgSz",
        r#"<w:endnotePr><w:pos w:val="sectEnd"/></w:endnotePr><w:pgSz"#,
    );
    let doc = doc_with_body(&format!(
        r#"<w:p><w:r><w:t>First section</w:t></w:r></w:p>{page_break}<w:p><w:pPr>{endnotes_at_end}</w:pPr></w:p><w:p><w:r><w:t>Second section</w:t></w:r></w:p>"#
    ));
    let pdf = pdf_of(&doc);
    assert_eq!(pdf.page_count(), 2);
    assert_eq!(pdf.page_text(1), "Second section");

    // Text after the page break, in the same section, still goes to the next
    // page, then the section break starts a third one.
    let doc = doc_with_body(&format!(
        r#"<w:p><w:r><w:t>First</w:t></w:r></w:p>{page_break}<w:p><w:r><w:t>After the break</w:t></w:r></w:p><w:p><w:pPr>{section}</w:pPr></w:p><w:p><w:r><w:t>Next section</w:t></w:r></w:p>"#
    ));
    let pdf = pdf_of(&doc);
    assert_eq!(pdf.page_count(), 3);
    assert_eq!(pdf.page_text(1), "After the break");
    assert_eq!(pdf.page_text(2), "Next section");
}

// A page break beside a drawing the text wraps around, just before a
// next-page section break, starts no page of its own either: wrapping the
// paragraph around the drawing breaks its lines again, and must not bring the
// break back.
#[test]
fn a_page_break_beside_a_wrapping_drawing_before_a_section_break_adds_no_blank_page() {
    let section = r#"<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr>"#;
    let drawing = |wrap: &str, offset: u32, height: u32| {
        format!(
            concat!(
                r#"<w:r><w:drawing><wp:anchor distT="0" distB="0" distL="114300" distR="114300" simplePos="0" "#,
                r#"relativeHeight="1" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1">"#,
                r#"<wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="column"><wp:posOffset>0</wp:posOffset></wp:positionH>"#,
                r#"<wp:positionV relativeFrom="paragraph"><wp:posOffset>{offset}</wp:posOffset></wp:positionV>"#,
                r#"<wp:extent cx="1828800" cy="{height}"/><wp:effectExtent l="0" t="0" r="0" b="0"/>"#,
                r#"{wrap}<wp:docPr id="7" name="Text Box"/><wp:cNvGraphicFramePr/>"#,
                r#"<a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">"#,
                r#"<a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">"#,
                r#"<wps:wsp xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:cNvSpPr txBox="1"/>"#,
                r#"<wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="{height}"/></a:xfrm>"#,
                r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></wps:spPr><wps:txbx><w:txbxContent>"#,
                r#"<w:p><w:r><w:t>Boxed</w:t></w:r></w:p></w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp>"#,
                r#"</a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>"#,
            ),
            wrap = wrap,
            offset = offset,
            height = height
        )
    };
    let square = drawing(r#"<wp:wrapSquare wrapText="bothSides"/>"#, 0, 2743200);
    // A drawing the text clears above and below, anchored in the break's
    // paragraph a little below it and reaching the bottom margin: the empty
    // paragraph holding the section break would start below it.
    let top_and_bottom = drawing("<wp:wrapTopAndBottom/>", 182880, 8046720);
    // The break in a paragraph of its own, and at the end of the text.
    for (first, page_break) in [
        (
            format!("<w:p>{square}<w:r><w:t>First section</w:t></w:r></w:p>"),
            r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#.to_owned(),
        ),
        (
            format!(
                r#"<w:p>{square}<w:r><w:t>First section</w:t><w:br w:type="page"/></w:r></w:p>"#
            ),
            String::new(),
        ),
        (
            "<w:p><w:r><w:t>First section</w:t></w:r></w:p>".to_owned(),
            format!(r#"<w:p><w:r><w:br w:type="page"/></w:r>{top_and_bottom}</w:p>"#),
        ),
    ] {
        let doc = doc_with_body(&format!(
            r#"{first}{page_break}<w:p><w:pPr>{section}</w:pPr></w:p><w:p><w:r><w:t>Second section</w:t></w:r></w:p>"#
        ));
        let pdf = pdf_of(&doc);
        assert_eq!(pdf.page_count(), 2, "{first}{page_break}");
        assert_eq!(page_with(&pdf, "Second section"), 1);
    }
}

// A section that prints its endnotes at its end keeps a page break before
// its section break: the break ends the text's page and the endnotes fill
// the page it opens, then the next section starts its own. No page is blank.
#[test]
fn a_page_break_before_a_section_printing_its_endnotes_opens_their_page() {
    let section = r#"<w:sectPr><w:endnotePr><w:pos w:val="sectEnd"/></w:endnotePr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr>"#;
    let mut doc = doc_with_body(&format!(
        r#"<w:p><w:r><w:t>First section</w:t></w:r></w:p><w:p><w:r><w:br w:type="page"/></w:r></w:p><w:p><w:pPr>{section}</w:pPr></w:p><w:p><w:r><w:t>Second section</w:t></w:r></w:p>"#
    ));
    let cited = doc.paragraph_story_location(0).unwrap().unwrap();
    doc.create_endnote(&cited, "Endnote text.").unwrap();
    let pdf = pdf_of(&reopen(&mut doc));
    assert_eq!(pdf.page_count(), 3);
    assert_eq!(page_with(&pdf, "First section"), 0);
    assert_eq!(page_with(&pdf, "Endnote text."), 1);
    assert_eq!(page_with(&pdf, "Second section"), 2);
}

// With even and odd headers on, Word keeps odd page numbers on right-hand
// pages: a next-page section whose numbering restarts at 1 after an odd page
// starts after an empty page (Word 16.115 on the Google thesis: an empty page
// 6 between "List of Figures" on page 5 and chapter 1, numbered 1). A
// restart that keeps the alternation, or none, adds nothing.
#[test]
fn a_restarted_odd_number_after_an_odd_page_starts_after_an_empty_page_with_even_and_odd_headers() {
    let section = r#"<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr>"#;
    let render = |restart: u32, even_and_odd: bool, start: Option<ST_SectionType>| {
        let mut doc = doc_with_body(&format!(
            r#"<w:p><w:r><w:t>Front</w:t></w:r></w:p><w:p><w:pPr>{section}</w:pPr></w:p><w:p><w:r><w:t>Chapter</w:t></w:r></w:p>"#
        ));
        let mut chapter = doc.section_mut(1).unwrap();
        chapter.set_page_number_start(restart).unwrap();
        if let Some(start) = start {
            chapter.set_break_type(start);
        }
        doc.set_even_and_odd_headers(even_and_odd).unwrap();
        doc.set_footer("Footer");
        pdf_of(&reopen(&mut doc))
    };
    let pages = |restart, even_and_odd| {
        let pdf = render(restart, even_and_odd, None);
        (pdf.page_count(), page_with(&pdf, "Chapter"))
    };
    // Front ends on page 1; the chapter restarts at 1, odd again.
    assert_eq!(pages(1, true), (3, 2), "an empty page 2 before the chapter");
    assert_eq!(pages(1, false), (2, 1), "only with even and odd headers");
    assert_eq!(pages(2, true), (2, 1), "an even restart alternates");
    // The empty page draws nothing, not even the footer the pages around
    // it have.
    let pdf = render(1, true, None);
    assert_eq!(pdf.page_text(1), "");
    assert!(pdf.page_text(2).contains("Footer"), "{}", pdf.page_text(2));
    // An even-page section keeps the physical rule: page 2 is even, so the
    // chapter starts there, numbered 1, with no empty page.
    let pdf = render(1, true, Some(ST_SectionType::EvenPage));
    assert_eq!((pdf.page_count(), page_with(&pdf, "Chapter")), (2, 1));
}

#[test]
fn the_blank_page_before_an_odd_page_section_draws_nothing() {
    // The first section has a footer on every page and a red border on its
    // first page; the blank page that sends the next section to page 3
    // shows neither.
    let section = r#"<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/><w:pgBorders w:display="firstPage"><w:top w:val="single" w:sz="24" w:space="24" w:color="FF0000"/><w:bottom w:val="single" w:sz="24" w:space="24" w:color="FF0000"/></w:pgBorders></w:sectPr>"#;
    let odd = section.replace("<w:pgSz", r#"<w:type w:val="oddPage"/><w:pgSz"#);
    let mut doc = doc_with_body(&format!(
        r#"<w:p><w:r><w:t>Body</w:t></w:r></w:p><w:p><w:pPr>{section}</w:pPr></w:p><w:p><w:r><w:t>Next</w:t></w:r></w:p><w:p><w:pPr>{odd}</w:pPr></w:p><w:p><w:r><w:t>Last</w:t></w:r></w:p>"#
    ));
    doc.set_footer("Footer");
    let doc = reopen(&mut doc);
    let pdf = pdf_of(&doc);
    assert_eq!(pdf.page_count(), 4);
    assert_eq!(pdf.page_text(1), "");
    let red = |page: usize| {
        let image = Pixels::decode(&doc.render_page_to_png(page, 72.0).unwrap().expect("page"));
        image
            .rgba
            .chunks(4)
            .filter(|pixel| pixel[..3] == [0xFF, 0, 0])
            .count()
    };
    assert!(red(0) > 0, "the first page has its border");
    assert_eq!(red(1), 0, "the blank page has none");
}

#[test]
fn the_blank_page_before_an_odd_page_section_has_its_size_and_no_page_colour() {
    let section = r#"<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr>"#;
    let landscape = r#"<w:sectPr><w:type w:val="oddPage"/><w:pgSz w:w="15840" w:h="12240" w:orient="landscape"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr>"#;
    let mut doc = doc_with_body(&format!(
        r#"<w:p><w:r><w:t>Body</w:t></w:r></w:p><w:p><w:pPr>{section}</w:pPr></w:p><w:p><w:r><w:t>Next</w:t></w:r></w:p><w:p><w:pPr>{landscape}</w:pPr></w:p><w:p><w:r><w:t>Last</w:t></w:r></w:p>"#
    ));
    // A green page colour on every page.
    let mut package =
        oxoffice_opc::OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    let xml = String::from_utf8(package.get_part("/word/document.xml").unwrap().to_vec()).unwrap();
    let xml = xml.replacen("<w:body>", r#"<w:background w:color="00FF00"/><w:body>"#, 1);
    package.set_part("/word/document.xml", xml.into_bytes());
    let mut bytes = Cursor::new(Vec::new());
    package.write_to(&mut bytes).unwrap();
    let doc = Document::from_bytes(&bytes.into_inner()).unwrap();
    let pdf = pdf_of(&doc);
    assert_eq!(pdf.page_count(), 4);
    // The blank page takes the size of the section it comes before.
    assert_eq!(pdf.page_size(1), (792.0, 612.0));
    let green = |page: usize| {
        Pixels::decode(&doc.render_page_to_png(page, 36.0).unwrap().expect("page"))
            .rgba
            .chunks(4)
            .filter(|pixel| pixel[..3] == [0, 0xFF, 0])
            .count()
    };
    assert!(
        green(0) > 0 && green(2) > 0,
        "the pages around it are green"
    );
    assert_eq!(green(1), 0, "the blank page is not");
}

#[test]
fn a_page_break_at_the_foot_of_a_full_page_before_a_section_break_stays_there() {
    // Lines of exactly 12 pt with no spacing: 53 of them leave room for one
    // more on a Letter page with one-inch margins.
    let exact =
        r#"<w:pPr><w:spacing w:before="0" w:after="0" w:line="240" w:lineRule="exact"/></w:pPr>"#;
    let filler: String = (1..=53)
        .map(|line| format!("<w:p>{exact}<w:r><w:t>Line {line}</w:t></w:r></w:p>"))
        .collect();
    let section = r#"<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr>"#;
    let doc = doc_with_body(&format!(
        r#"{filler}<w:p>{exact}<w:r><w:t>Last line</w:t><w:br w:type="page"/></w:r></w:p><w:p><w:pPr>{section}</w:pPr></w:p><w:p><w:r><w:t>Next section</w:t></w:r></w:p>"#
    ));
    let pdf = pdf_of(&doc);
    assert_eq!(pdf.page_count(), 2);
    assert!(
        pdf.page_text(0).ends_with("Last line"),
        "{}",
        pdf.page_text(0)
    );
    assert_eq!(pdf.page_text(1), "Next section");

    // The space after the last line, Normal's in a Word document, would end
    // below the foot: it goes with the break.
    let spaced = exact.replace(r#"w:after="0""#, r#"w:after="160""#);
    let doc = doc_with_body(&format!(
        r#"{filler}<w:p>{spaced}<w:r><w:t>Last line</w:t><w:br w:type="page"/></w:r></w:p><w:p><w:pPr>{section}</w:pPr></w:p><w:p><w:r><w:t>Next section</w:t></w:r></w:p>"#
    ));
    let pdf = pdf_of(&doc);
    assert_eq!(pdf.page_count(), 2);
    assert_eq!(pdf.page_text(1), "Next section");

    // With line numbers, what follows the break gets no number: the last
    // number is the last line's, drawn once.
    let numbered = section.replace("</w:sectPr>", r#"<w:lnNumType w:countBy="1"/></w:sectPr>"#);
    let doc = doc_with_body(&format!(
        r#"{filler}<w:p>{exact}<w:r><w:t>Last line</w:t><w:br w:type="page"/></w:r></w:p><w:p><w:pPr>{numbered}</w:pPr></w:p><w:p><w:r><w:t>Next section</w:t></w:r></w:p>"#
    ));
    let pdf = pdf_of(&doc);
    assert_eq!(pdf.page_count(), 2);
    let numbers: Vec<String> = lines(&pdf.drawn(0))
        .into_iter()
        .filter(|line| line.text.chars().all(|c| c.is_ascii_digit()))
        .map(|line| line.text)
        .collect();
    assert_eq!(
        numbers.last().map(String::as_str),
        Some("54"),
        "{numbers:?}"
    );
    assert_eq!(numbers.len(), 54, "{numbers:?}");
}

// ---- Where text lands ----

#[test]
fn text_lands_inside_the_margins_and_aligns_on_them() {
    let long = "Margins decide where every line of a paragraph starts and ends. ".repeat(5);
    let mut doc = doc_with(&["First line", long.trim_end()]);
    doc.add_paragraph("Right aligned")
        .alignment(Alignment::Right);
    doc.add_paragraph("Centred").alignment(Alignment::Center);
    // Top 1.5 in, right 3 in, bottom 1 in, left 2 in.
    doc.set_margins(
        Length::inches(1.5),
        Length::inches(3.0),
        Length::inches(1.0),
        Length::inches(2.0),
    );
    let pdf = pdf_of(&reopen(&mut doc));
    let (left, right) = (144.0, 612.0 - 216.0);
    let lines = lines(&pdf.drawn(0));

    assert_eq!(lines[0].text, "First line");
    assert!(
        (lines[0].left - left).abs() < 0.01,
        "starts at {}",
        lines[0].left
    );
    let below_top = 792.0 - 108.0 - lines[0].y;
    assert!(
        (0.0..14.0).contains(&below_top),
        "{below_top} pt below the top margin"
    );

    // The long paragraph wraps inside both margins and uses the width.
    let wrapped = &lines[1..lines.len() - 2];
    assert!(wrapped.len() >= 3, "{wrapped:?}");
    for line in wrapped {
        assert!((line.left - left).abs() < 0.01, "{line:?}");
        assert!(line.right <= right + 0.5, "{line:?}");
    }
    assert!(wrapped[0].right > right - 40.0, "{:?}", wrapped[0]);
    assert_eq!(
        squeeze(
            &wrapped
                .iter()
                .map(|line| line.text.as_str())
                .collect::<String>()
        ),
        squeeze(&long)
    );

    let aligned = &lines[lines.len() - 2];
    assert_eq!(aligned.text, "Right aligned");
    assert!((aligned.right - right).abs() < 0.5, "{aligned:?}");
    let centred = &lines[lines.len() - 1];
    assert_eq!(centred.text, "Centred");
    let middle = (centred.left + centred.right) / 2.0;
    assert!((middle - (left + right) / 2.0).abs() < 0.5, "{centred:?}");
}

// Word 16.115 reads left and right as start and end in a `w:bidi`
// paragraph: `jc="left"` and `jc="start"` end it at the right margin,
// `jc="right"` and `jc="end"` start it at the left one, `w:ind w:left` and
// `w:ind w:start` both indent it from the right, and a justified paragraph
// ends its last line on the right. Without `w:bidi`, Arabic text keeps the
// plain sides. The first-line indent is on the start side, the right.
#[test]
fn a_right_to_left_paragraph_reads_left_and_right_as_start_and_end() {
    let arabic = "مرحبا بالعالم";
    let long =
        "هذا نص عربي طويل يملأ أكثر من سطر واحد في الفقرة حتى نرى أين يبدأ كل سطر وأين ينتهي "
            .repeat(3);
    let cases = [
        ("left", "<w:bidi/><w:jc w:val=\"left\"/>", arabic),
        ("start", "<w:bidi/><w:jc w:val=\"start\"/>", arabic),
        ("right", "<w:bidi/><w:jc w:val=\"right\"/>", arabic),
        ("end", "<w:bidi/><w:jc w:val=\"end\"/>", arabic),
        ("plain", "", arabic),
        ("plain right", "<w:jc w:val=\"right\"/>", arabic),
        ("ind start", "<w:bidi/><w:ind w:start=\"1440\"/>", arabic),
        ("ind left", "<w:bidi/><w:ind w:left=\"1440\"/>", arabic),
        (
            "justified",
            "<w:bidi/><w:jc w:val=\"both\"/>",
            long.trim_end(),
        ),
        (
            "first line",
            "<w:bidi/><w:ind w:firstLine=\"720\"/>",
            long.trim_end(),
        ),
    ];
    // A list number in a bidi paragraph: Word's default list indent, the
    // number at 18 pt from the right margin, its text at 36 pt, as the
    // following lines.
    let numbered = format!(
        r#"<w:p><w:pPr><w:bidi/><w:ind w:left="720" w:hanging="360"/></w:pPr><w:r><w:rPr><w:rtl/></w:rPr><w:t>1.</w:t></w:r><w:r><w:rPr><w:rtl/></w:rPr><w:tab/><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,
        long.trim_end()
    );
    let mut body = String::new();
    for (_, ppr, text) in cases {
        body.push_str(&format!(
            r#"<w:p><w:pPr>{ppr}</w:pPr><w:r><w:rPr><w:rtl/></w:rPr><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#
        ));
    }
    body.push_str(&numbered);
    let pdf = pdf_of(&doc_with_body(&body));
    let lines = lines(&pdf.drawn(0));
    let (left, right) = (72.0, 540.0);
    let at = |index: usize| &lines[index];
    let near = |value: f64, expected: f64| (value - expected).abs() < 1.0;
    for (index, (name, ends_right)) in [
        ("left", true),
        ("start", true),
        ("right", false),
        ("end", false),
        ("plain", false),
        ("plain right", true),
    ]
    .into_iter()
    .enumerate()
    {
        let line = at(index);
        let edge = if ends_right {
            near(line.right, right)
        } else {
            near(line.left, left)
        };
        assert!(edge, "{name}: {line:?}");
    }
    for index in [6, 7] {
        assert!(
            near(at(index).right, right - 72.0),
            "{:?}: {:?}",
            cases[index].0,
            at(index)
        );
    }
    // The justified paragraph fills its lines, and its last line, wherever
    // it is in `lines`, ends on the right without reaching the left margin.
    let justified: Vec<&Line> = lines[8..]
        .iter()
        .take_while(|line| near(line.right, right))
        .collect();
    assert!(justified.len() >= 2, "{lines:#?}");
    // Its first line's trailing space hangs past the left margin.
    assert!(justified[0].left < left + 3.0, "{:?}", justified[0]);
    let last = justified.last().unwrap();
    assert!(last.left > left + 40.0, "the last justified line: {last:?}");
    // The first-line indent leaves 36 pt on the right of the first line.
    let first = &lines[8 + justified.len()];
    assert!(near(first.right, right - 36.0), "first line: {first:?}");
    assert!(near(lines[9 + justified.len()].right, right), "second line");
    // The numbered paragraph: the number at the hanging indent, its text
    // and the next line at the left (start) indent.
    let page = pdf.page_count() - 1;
    let drawn = pdf.drawn(page);
    let lines = self::lines(&drawn);
    // The number "1." may be drawn as two pieces, the digit and the stop.
    let number = drawn
        .iter()
        .rfind(|piece| piece.text == "1")
        .unwrap_or_else(|| panic!("the list number: {drawn:#?}"));
    let on_its_line = |piece: &&Drawn| (piece.y - number.y).abs() < 0.5;
    let is_number = |piece: &&Drawn| matches!(piece.text.trim(), "1" | "." | "1.");
    let number_end = drawn
        .iter()
        .filter(on_its_line)
        .filter(is_number)
        .map(|piece| piece.end)
        .fold(f64::MIN, f64::max);
    assert!(
        near(number_end, right - 18.0),
        "the number ends at {number_end:.1}"
    );
    let first_text = drawn
        .iter()
        .filter(on_its_line)
        .filter(|piece| !is_number(piece) && !piece.text.trim().is_empty())
        .map(|piece| piece.end)
        .fold(f64::MIN, f64::max);
    assert!(
        near(first_text, right - 36.0),
        "text after the number ends at {first_text:.1}"
    );
    let next = lines
        .iter()
        .find(|line| line.y < number.y - 0.5)
        .expect("a second numbered line");
    assert!(near(next.right, right - 36.0), "{next:?}");
}

// Word 16.115 measures every tab stop of a right-to-left paragraph from the
// right margin, whatever its indents, as it measures a left-to-right one's
// from the left margin: the text after a 2 in start stop ends 2 in from the
// right margin with a start indent, an end indent, both, or a hanging indent
// (its second stop too), the default stops are counted from there, a line
// after the first of a hanging indent does not stop at the hanging stop, and
// a decimal stop puts the number's decimal point on the stop (an integer's
// end, a point in a run of its own, as in a left-to-right paragraph).
#[test]
fn tab_stops_in_a_right_to_left_paragraph_are_measured_from_the_right_margin() {
    let rtl = |ppr: &str, runs: &str| {
        format!(
            r#"<w:p><w:pPr><w:bidi/>{ppr}<w:spacing w:before="0" w:after="120"/></w:pPr>{runs}</w:p>"#
        )
    };
    let text = |value: &str| format!(r#"<w:r><w:t xml:space="preserve">{value}</w:t></w:r>"#);
    let tab = r#"<w:r><w:tab/></w:r>"#;
    let stops = |stops: &[(&str, u32)]| {
        let stops = stops
            .iter()
            .map(|(kind, pos)| format!(r#"<w:tab w:val="{kind}" w:pos="{pos}"/>"#))
            .collect::<String>();
        format!("<w:tabs>{stops}</w:tabs>")
    };
    let start_stop = stops(&[("left", 2880)]);
    let mut body = String::new();
    for (case, indent) in [
        ("Plain", ""),
        ("Start", r#"<w:ind w:left="1440"/>"#),
        ("End", r#"<w:ind w:right="1440"/>"#),
        ("Both", r#"<w:ind w:left="720" w:right="1440"/>"#),
    ] {
        body.push_str(&rtl(
            &format!("{start_stop}{indent}"),
            &[
                text(&format!("{case}A")),
                tab.to_owned(),
                text(&format!("{case}B")),
            ]
            .concat(),
        ));
    }
    body.push_str(&rtl(
        &format!(
            r#"{}<w:ind w:left="720" w:hanging="360"/>"#,
            stops(&[("left", 2880), ("left", 5040)])
        ),
        &[
            text("HangA"),
            tab.to_owned(),
            text("HangB"),
            tab.to_owned(),
            text("HangC"),
        ]
        .concat(),
    ));
    body.push_str(&rtl(
        "",
        &[
            text("DefA"),
            tab.to_owned(),
            text("DefB"),
            tab.to_owned(),
            text("DefC"),
        ]
        .concat(),
    ));
    body.push_str(&rtl(
        r#"<w:ind w:left="1440" w:hanging="1080"/>"#,
        &[
            text("WrapA"),
            r#"<w:r><w:br/></w:r>"#.to_owned(),
            text("WrapB"),
            tab.to_owned(),
            text("WrapC"),
        ]
        .concat(),
    ));
    let decimal = stops(&[("decimal", 4320)]);
    body.push_str(&rtl(
        &decimal,
        &[text("NumA"), tab.to_owned(), text("12.50")].concat(),
    ));
    // An integer ends on the stop, and a number split across runs aligns as
    // one run does.
    body.push_str(&rtl(
        &decimal,
        &[text("IntA"), tab.to_owned(), text("7")].concat(),
    ));
    body.push_str(&rtl(
        &decimal,
        &[text("SplitA"), tab.to_owned(), text("34"), text(".75")].concat(),
    ));
    // Split after the point, and an Arabic word with a space of its own.
    body.push_str(&rtl(
        &decimal,
        &[text("TailA"), tab.to_owned(), text("12.5"), text("0")].concat(),
    ));
    body.push_str(&rtl(
        &decimal,
        &[
            text("WordA"),
            tab.to_owned(),
            text("\u{0631}\u{064a}\u{0627}\u{0644}"),
            text(" "),
        ]
        .concat(),
    ));
    body.push_str(&rtl(
        &decimal,
        &[
            text("BareA"),
            tab.to_owned(),
            text("\u{0631}\u{064a}\u{0627}\u{0644}"),
        ]
        .concat(),
    ));
    body.push_str(&format!(
        r#"<w:p><w:pPr>{decimal}</w:pPr>{}{tab}{}</w:p>"#,
        text("LtrA"),
        text("12.50")
    ));
    let pdf = pdf_of(&doc_with_body(&body));
    let drawn = pdf.drawn(0);
    let piece = |label: &str| {
        drawn
            .iter()
            .find(|piece| piece.text.trim() == label)
            .unwrap_or_else(|| panic!("{label} is not drawn: {drawn:#?}"))
    };
    let right = 540.0;
    for (label, from_right) in [
        ("PlainB", 144.0),
        ("StartB", 144.0),
        ("EndB", 144.0),
        ("BothB", 144.0),
        ("HangB", 144.0),
        ("HangC", 252.0),
        ("DefC", 72.0),
        ("WrapC", 108.0),
    ] {
        let end = piece(label).end;
        assert!(
            (end - (right - from_right)).abs() < 1.0,
            "{label} ends at {end:.1}, Word at {:.1}",
            right - from_right
        );
    }
    // The decimal point sits 216 pt from the margin the paragraph starts at:
    // 324 here and 288 in the left-to-right paragraph, so the number lies 36
    // pt further right.
    let shift = piece("12.50").x
        - drawn
            .iter()
            .rfind(|piece| piece.text.trim() == "12.50")
            .unwrap()
            .x;
    assert!((shift - 36.0).abs() < 0.5, "the number moves {shift:.1}");
    let integer = piece("7").end;
    assert!(
        (integer - 324.0).abs() < 0.5,
        "the integer ends at {integer:.1}"
    );
    let point = piece(".75").x;
    assert!(
        (point - 324.0).abs() < 0.5,
        "the split number's point is at {point:.1}"
    );
    let (split, whole) = (piece("12.5").x, piece("12.50").x);
    assert!(
        (split - whole).abs() < 0.5,
        "split after its point the number starts at {split:.1}, whole at {whole:.1}"
    );
    // A word with a space after it ends where it ends alone.
    let words = drawn
        .iter()
        .filter(|piece| piece.text.trim() == "\u{0631}\u{064a}\u{0627}\u{0644}")
        .map(|piece| piece.x)
        .collect::<Vec<_>>();
    assert!(
        words.len() == 2 && (words[0] - words[1]).abs() < 0.5,
        "the word starts at {words:.1?}"
    );
}

// Word and LibreOffice align a right-to-left paragraph on the right margin,
// with no alignment set and with the `jc="left"` (start) LibreOffice writes.
/// A paragraph holding one display equation, alone, under `ppr`.
fn display_equation(ppr: &str, equation: &str) -> String {
    format!(
        r#"<w:p>{ppr}<m:oMathPara xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><m:oMath>{equation}</m:oMath></m:oMathPara></w:p>"#
    )
}

/// Single line spacing and no space between paragraphs, so that baselines
/// step by line heights alone.
const TIGHT: &str =
    r#"<w:pPr><w:spacing w:before="0" w:after="0" w:line="240" w:lineRule="auto"/></w:pPr>"#;

fn tight(text: &str) -> String {
    format!(r#"<w:p>{TIGHT}<w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
}

/// The distance between the baselines of the lines holding `from` and `to`
/// on the first page.
fn baseline_step(pdf: &Pdf, from: &str, to: &str) -> f64 {
    line_of(pdf, 0, from).y - line_of(pdf, 0, to).y
}

// Word 16.115 gives a display equation in a paragraph of its own one line,
// as tall as the equation: "C=x" between two Cambria 11 paragraphs steps
// 13.0 and 12.75 pt, where two text lines step 12.75.
#[test]
fn a_display_equation_alone_in_its_paragraph_takes_one_line() {
    let body = [
        tight("Before"),
        display_equation(TIGHT, "<m:r><m:t>C=x</m:t></m:r>"),
        tight("After"),
        tight("Plain one"),
        tight("Plain two"),
        // A bookmark a PAGEREF targets leaves a marker after the equation,
        // or before it (the empty run beside it makes no item).
        tight("Marked before"),
        format!(
            r#"<w:p>{TIGHT}<m:oMathPara xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><m:oMath><m:r><m:t>C=x</m:t></m:r></m:oMath></m:oMathPara><w:bookmarkStart w:id="7" w:name="equation"/><w:bookmarkEnd w:id="7"/></w:p>"#
        ),
        tight("Marked after"),
        tight("Led before"),
        format!(
            r#"<w:p>{TIGHT}<w:bookmarkStart w:id="8" w:name="led"/><w:r><w:t></w:t></w:r><w:bookmarkEnd w:id="8"/><m:oMathPara xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><m:oMath><m:r><m:t>C=x</m:t></m:r></m:oMath></m:oMathPara></w:p>"#
        ),
        tight("Led after"),
        format!(
            r#"<w:p>{TIGHT}<w:r><w:t xml:space="preserve">See page </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGEREF equation \h </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>9</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:t xml:space="preserve"> and </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGEREF led \h </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>9</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#
        ),
    ]
    .concat();
    let pdf = pdf_of(&doc_with_body(&body));
    let line = baseline_step(&pdf, "Plain one", "Plain two");
    let step = baseline_step(&pdf, "Before", "After");
    assert!(
        (step - 2.0 * line).abs() < 1.0,
        "the equation paragraph takes {:.2} pt, a text line {line:.2}",
        step - line
    );
    let marked = baseline_step(&pdf, "Marked before", "Marked after");
    assert!(
        (marked - step).abs() < 0.01,
        "with a marker after it, the equation paragraph takes {:.2} pt, {:.2} without",
        marked - line,
        step - line
    );
    let led = baseline_step(&pdf, "Led before", "Led after");
    assert!(
        (led - step).abs() < 0.01,
        "with a marker before it, the equation paragraph takes {:.2} pt, {:.2} without",
        led - line,
        step - line
    );
    assert!(
        pdf.page_text(0).contains("See page 1 and 1"),
        "{}",
        pdf.page_text(0)
    );
}

// Text after a display equation in the same paragraph goes on a line of its
// own, below the equation, and so does text before it.
#[test]
fn text_around_a_display_equation_in_its_paragraph_takes_lines_of_its_own() {
    let body = [
        tight("Before"),
        format!(
            r#"<w:p>{TIGHT}<w:r><w:t>Lead</w:t></w:r><m:oMathPara xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><m:oMath><m:r><m:t>C=x</m:t></m:r></m:oMath></m:oMathPara><w:r><w:t>Tail</w:t></w:r></w:p>"#
        ),
        tight("After"),
        tight("Plain one"),
        tight("Plain two"),
    ]
    .concat();
    let pdf = pdf_of(&doc_with_body(&body));
    let line = baseline_step(&pdf, "Plain one", "Plain two");
    for (from, to, lines) in [
        ("Before", "Lead", 1.0),
        ("Lead", "Tail", 2.0),
        ("Tail", "After", 1.0),
    ] {
        let step = baseline_step(&pdf, from, to);
        assert!(
            (step - lines * line).abs() < 1.0,
            "{from} to {to}: {step:.2} pt, a text line {line:.2}"
        );
    }
}

/// One OfficeMath construct in Word's probes for equation sizes: a display
/// equation between "before" and "after" lines, then the same equation in a
/// line of text between "above" and "below" lines, all Cambria 11 on single
/// lines with no space between paragraphs.
struct MathProbe {
    /// Word 16.115's baseline steps: before to the equation, the equation to
    /// after, above to the inline line, the inline line to below.
    word: [f64; 4],
    /// Text drawn on the display equation's baseline.
    anchor: &'static str,
    omml: String,
}

impl MathProbe {
    /// oxoffice's four steps for this construct.
    fn steps(&self) -> [f64; 4] {
        let cambria = r#"<w:rPr><w:rFonts w:ascii="Cambria" w:hAnsi="Cambria"/></w:rPr>"#;
        let ppr = format!(
            r#"<w:pPr><w:spacing w:before="0" w:after="0" w:line="240" w:lineRule="auto"/>{cambria}</w:pPr>"#
        );
        let text =
            |text: &str| format!(r#"<w:r>{cambria}<w:t xml:space="preserve">{text}</w:t></w:r>"#);
        let line = |content: String| format!("<w:p>{ppr}{content}</w:p>");
        let body = [
            line(text("Before")),
            line(format!(
                r#"<m:oMathPara xmlns:m="{MATH_NS}"><m:oMath>{}</m:oMath></m:oMathPara>"#,
                self.omml
            )),
            line(text("After")),
            line(text("Above")),
            line(format!(
                r#"{}<m:oMath xmlns:m="{MATH_NS}">{}</m:oMath>{}"#,
                text("Inline "),
                self.omml,
                text(" end of line.")
            )),
            line(text("Below")),
        ]
        .concat();
        let pdf = pdf_of(&doc_with_body(&body));
        let (top, bottom) = (line_of(&pdf, 0, "Before").y, line_of(&pdf, 0, "After").y);
        let display = lines(&pdf.drawn(0))
            .into_iter()
            .find(|line| line.y < top && line.y > bottom && line.text.contains(self.anchor))
            .unwrap_or_else(|| panic!("no display line draws {:?}", self.anchor))
            .y;
        let (before, after) = steps_around_y(&pdf, "Before", display, "After");
        let (above, below) = steps_around(&pdf, "Above", "Inline", "Below");
        [before, after, above, below]
    }

    fn assert_within_a_point_of_word(&self) {
        let steps = self.steps();
        let labels = ["before", "after", "above", "below"];
        for ((label, ours), word) in labels.iter().zip(steps).zip(self.word) {
            assert!(
                (ours - word).abs() < 1.0,
                "{label}: {ours:.2} pt, Word {word:.2} (steps {steps:.2?}, Word {:.2?})",
                self.word
            );
        }
    }
}

const MATH_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

fn math_run(text: &str) -> String {
    format!("<m:r><m:t>{text}</m:t></m:r>")
}

fn math_fraction(numerator: &str, denominator: &str) -> String {
    format!("<m:f><m:num>{numerator}</m:num><m:den>{denominator}</m:den></m:f>")
}

fn math_script(kind: &str, base: &str, script: &str) -> String {
    let tag = if kind == "sSup" { "sup" } else { "sub" };
    format!("<m:{kind}><m:e>{base}</m:e><m:{tag}>{script}</m:{tag}></m:{kind}>")
}

fn math_nary(character: &str, location: &str, lower: &str, upper: &str, base: &str) -> String {
    format!(
        r#"<m:nary><m:naryPr><m:chr m:val="{character}"/><m:limLoc m:val="{location}"/></m:naryPr><m:sub>{lower}</m:sub><m:sup>{upper}</m:sup><m:e>{base}</m:e></m:nary>"#
    )
}

/// The steps into and out of the line whose baseline is at `y`.
fn steps_around_y(pdf: &Pdf, before: &str, y: f64, after: &str) -> (f64, f64) {
    (line_of(pdf, 0, before).y - y, y - line_of(pdf, 0, after).y)
}

// A sum with limits under and over: a display equation draws a large sign
// with its limits stacked; a line of text keeps the text-size sign and sets
// the limits beside it, so the line grows by about a point.
#[test]
fn a_sum_in_a_line_of_text_sets_its_limits_beside_a_text_size_sign() {
    let indexed = |base: &str| math_script("sSub", &math_run(base), &math_run("i"));
    for (word, base) in [
        ([25.50, 24.53, 13.50, 13.25], indexed("x")),
        (
            [25.50, 24.50, 13.75, 13.00],
            format!(
                r#"<m:d><m:dPr></m:dPr><m:e>{}{}{}{}{}</m:e></m:d>"#,
                indexed("h"),
                indexed("I"),
                math_run("+"),
                indexed("b"),
                indexed("B")
            ),
        ),
    ] {
        MathProbe {
            word,
            anchor: "S=",
            omml: format!(
                "{}{}",
                math_run("S="),
                math_nary(
                    "\u{2211}",
                    "undOvr",
                    &math_run("i=1"),
                    &math_run("N"),
                    &base
                )
            ),
        }
        .assert_within_a_point_of_word();
    }
}

// Word draws a display integral with a large sign, its limits beside it by
// the sign's ink.
#[test]
fn a_display_integral_draws_a_large_sign() {
    MathProbe {
        word: [21.78, 21.00, 15.75, 15.00],
        anchor: "F=",
        omml: format!(
            "{}{}",
            math_run("F="),
            math_nary(
                "\u{222b}",
                "subSup",
                &math_run("0"),
                &math_run("1"),
                &format!(
                    r#"{}<m:d><m:dPr></m:dPr><m:e>{}</m:e></m:d>{}"#,
                    math_run("f"),
                    math_run("t"),
                    math_run("dt")
                )
            )
        ),
    }
    .assert_within_a_point_of_word();
}

// A matrix is centred on the math axis, its brackets grown to cover it, in a
// display equation and in a line of text alike.
#[test]
fn a_matrix_is_centred_on_the_math_axis() {
    let rows = [["a", "b", "c"], ["d", "e", "f"], ["g", "h", "k"]]
        .iter()
        .map(|row| {
            format!(
                "<m:mr>{}</m:mr>",
                row.iter()
                    .map(|cell| format!("<m:e>{}</m:e>", math_run(cell)))
                    .collect::<String>()
            )
        })
        .collect::<String>();
    MathProbe {
        word: [25.50, 25.52, 25.50, 25.52],
        anchor: "A=",
        omml: format!(
            r#"{}<m:d><m:dPr><m:begChr m:val="["/><m:endChr m:val="]"/></m:dPr><m:e><m:m><m:mPr><m:mcs><m:mc><m:mcPr><m:count m:val="3"/><m:mcJc m:val="center"/></m:mcPr></m:mc></m:mcs></m:mPr>{rows}</m:m></m:e></m:d>"#,
            math_run("A=")
        ),
    }
    .assert_within_a_point_of_word();
}

// Fractions nested in a display equation keep their size; in a line of text
// each level goes one script size down.
#[test]
fn nested_fractions_keep_their_size_in_display_and_shrink_in_a_line_of_text() {
    MathProbe {
        word: [26.25, 26.50, 20.50, 20.25],
        anchor: "z=",
        omml: format!(
            "{}{}",
            math_run("z="),
            math_fraction(
                &math_fraction(&math_run("a"), &math_run("b")),
                &math_fraction(&math_run("c"), &math_run("d"))
            )
        ),
    }
    .assert_within_a_point_of_word();
}

// Scripts and a radical place their parts by the math constants, so that a
// line holding them is as tall as Word's.
#[test]
fn scripts_and_radicals_are_as_tall_as_in_word() {
    let squared = |base: &str| math_script("sSup", &math_run(base), &math_run("2"));
    for probe in [
        MathProbe {
            word: [13.00, 12.75, 13.00, 12.76],
            anchor: "C=x",
            omml: math_run("C=x"),
        },
        MathProbe {
            word: [15.75, 13.00, 15.53, 13.50],
            anchor: "r=",
            omml: format!(
                r#"{}<m:rad><m:radPr><m:degHide m:val="1"/></m:radPr><m:deg/><m:e>{}{}{}</m:e></m:rad>"#,
                math_run("r="),
                squared("x"),
                math_run("+"),
                squared("y")
            ),
        },
        MathProbe {
            word: [12.75, 13.00, 13.00, 12.74],
            anchor: "e",
            omml: math_script("sSup", &math_run("e"), &math_run("x")),
        },
    ] {
        probe.assert_within_a_point_of_word();
    }
}

// A radical's sign grows to cover a tall radicand, its top joining the rule
// over it, and its degree is set small, before the radicand and above the
// baseline.
#[test]
fn a_radical_sign_covers_a_tall_radicand_and_sets_its_degree_small() {
    let radical = |degree: &str, numerator: &str, denominator: &str| {
        let degree = if degree.is_empty() {
            r#"<m:radPr><m:degHide m:val="1"/></m:radPr><m:deg/>"#.to_owned()
        } else {
            format!("<m:deg>{}</m:deg>", math_run(degree))
        };
        format!(
            "<m:rad>{degree}<m:e>{}</m:e></m:rad>",
            math_fraction(&math_run(numerator), &math_run(denominator))
        )
    };
    let body = [
        tight("Before"),
        display_equation(
            TIGHT,
            &format!("{}{}", math_run("r="), radical("", "a", "b")),
        ),
        tight("Between"),
        display_equation(
            TIGHT,
            &format!("{}{}", math_run("s="), radical("3", "c", "d")),
        ),
        tight("After"),
    ]
    .concat();
    let doc = doc_with_body(&body);
    let drawn = pdf_of(&doc).drawn(0);
    let piece = |text: &str| {
        drawn
            .iter()
            .find(|piece| piece.text == text)
            .unwrap_or_else(|| panic!("{text} is drawn"))
            .clone()
    };
    let (equals, degree, radicand) = (piece("s="), piece("3"), piece("c"));
    assert!(
        degree.size < 0.7 * equals.size && degree.end <= radicand.x && degree.y > equals.y + 3.0,
        "degree {degree:?}, equation {equals:?}, radicand {radicand:?}"
    );
    let (sign, numerator, denominator) = (piece("\u{221a}"), piece("a"), piece("b"));
    // The top and bottom dark rows of the page image (four pixels a point),
    // in PDF points, over a band of columns, between the lines around the
    // first equation.
    let (above, below) = (piece("Before").y, piece("Between").y);
    let image = Pixels::decode(&doc.render_page_to_png(0, 288.0).unwrap().expect("page 0"));
    let height = f64::from(image.height) / 4.0;
    let ink_rows = |from: f64, to: f64| {
        let rows = (0..image.height)
            .filter(|y| {
                ((from * 4.0).ceil() as u32..(to * 4.0).floor() as u32).any(|x| {
                    let at = ((y * image.width + x) * 4) as usize;
                    image.rgba[at..at + 3].iter().all(|channel| *channel < 128)
                })
            })
            .map(|y| height - f64::from(y) / 4.0)
            .filter(|y| *y < above && *y > below + 1.0)
            .collect::<Vec<_>>();
        (rows[0], rows[rows.len() - 1])
    };
    let (sign_top, sign_bottom) = ink_rows(sign.x, sign.end);
    let (rule, radicand_bottom) = ink_rows(numerator.x, numerator.end.min(denominator.end));
    assert!(
        (sign_top - rule).abs() <= 1.5 && sign_bottom <= radicand_bottom + 1.0,
        "sign ink {sign_top:.1}..{sign_bottom:.1}, radicand {rule:.1}..{radicand_bottom:.1}"
    );
}

// A linear fraction in a line of text keeps its parts at the size of its
// slash; a stacked one sets them a script size down.
#[test]
fn a_linear_fraction_in_a_line_of_text_keeps_its_parts_at_the_slash_size() {
    let linear = r#"<m:f><m:fPr><m:type m:val="lin"/></m:fPr><m:num><m:r><m:t>p</m:t></m:r></m:num><m:den><m:r><m:t>q</m:t></m:r></m:den></m:f>"#;
    let body = tight_runs(&[
        r#"<w:r><w:t xml:space="preserve">Linear </w:t></w:r>"#.to_owned(),
        format!(r#"<m:oMath xmlns:m="{MATH_NS}">{linear}</m:oMath>"#),
        r#"<w:r><w:t xml:space="preserve"> stacked </w:t></w:r>"#.to_owned(),
        format!(
            r#"<m:oMath xmlns:m="{MATH_NS}">{}</m:oMath>"#,
            math_fraction(&math_run("m"), &math_run("n"))
        ),
    ]);
    let drawn = pdf_of(&doc_with_body(&body)).drawn(0);
    let size = |text: &str| {
        drawn
            .iter()
            .find(|piece| piece.text == text)
            .unwrap_or_else(|| panic!("{text} is drawn"))
            .size
    };
    let slash = size("/");
    for part in ["p", "q"] {
        assert!(
            (size(part) - slash).abs() < 0.01,
            "{part} at {:.2} pt, the slash at {slash:.2}",
            size(part)
        );
    }
    for part in ["m", "n"] {
        assert!(
            size(part) < 0.8 * slash,
            "{part} at {:.2} pt, the slash at {slash:.2}",
            size(part)
        );
    }
}

/// A paragraph of single lines holding these runs.
fn tight_runs(runs: &[String]) -> String {
    format!(r#"<w:p>{TIGHT}{}</w:p>"#, runs.concat())
}

/// A paragraph of exact 14 pt lines holding these runs.
fn exact(runs: &[String]) -> String {
    format!(
        r#"<w:p><w:pPr><w:spacing w:before="0" w:after="0" w:line="280" w:lineRule="exact"/></w:pPr>{}</w:p>"#,
        runs.concat()
    )
}

fn run_in(fonts: &str, text: &str) -> String {
    format!(
        r#"<w:r><w:rPr><w:rFonts {fonts}/></w:rPr><w:t xml:space="preserve">{text}</w:t></w:r>"#
    )
}

// A glyph the requested family's face lacks is drawn by a face that has it,
// and its line stays as tall as a line of the requested family: Word
// measures a line on the run's font, not on the font that rescued a glyph.
// MS Gothic and SimSun stand in as Carlito here; Noto Sans Symbols 2 and
// Noto Sans SC, which draw the box, the symbol and the Han character, are
// taller.
#[test]
fn a_glyph_drawn_by_a_fallback_face_leaves_its_line_as_tall_as_the_requested_font() {
    let gothic = r#"w:ascii="MS Gothic" w:hAnsi="MS Gothic" w:eastAsia="MS Gothic""#;
    let simsun = r#"w:ascii="SimSun" w:hAnsi="SimSun" w:eastAsia="SimSun""#;
    let body = [
        tight_runs(&[run_in(gothic, "Plain one")]),
        tight_runs(&[run_in(gothic, "Plain two")]),
        tight_runs(&[run_in(gothic, "\u{2612}"), run_in(gothic, " Boxed")]),
        tight_runs(&[run_in(gothic, "Below box")]),
        tight_runs(&[
            r#"<w:r><w:sym w:font="Wingdings 2" w:char="F054"/></w:r>"#.to_owned(),
            run_in(gothic, " Symbol"),
        ]),
        tight_runs(&[run_in(gothic, "Below symbol")]),
        tight_runs(&[run_in(simsun, "\u{4e2d}"), run_in(simsun, " Hanzi")]),
        tight_runs(&[run_in(gothic, "Below hanzi")]),
        tight_runs(&[
            format!(
                r#"<w:r><w:rPr><w:rFonts {gothic}/></w:rPr><w:fldChar w:fldCharType="begin"><w:ffData><w:checkBox><w:sizeAuto/><w:default w:val="1"/></w:checkBox></w:ffData></w:fldChar></w:r><w:r><w:rPr><w:rFonts {gothic}/></w:rPr><w:instrText xml:space="preserve"> FORMCHECKBOX </w:instrText></w:r><w:r><w:rPr><w:rFonts {gothic}/></w:rPr><w:fldChar w:fldCharType="end"/></w:r>"#
            ),
            run_in(gothic, " Checked"),
        ]),
        tight_runs(&[run_in(gothic, "Below check")]),
        exact(&[run_in(gothic, "Exact plain")]),
        exact(&[run_in(gothic, "\u{2612}"), run_in(gothic, " Exact boxed")]),
        exact(&[run_in(gothic, "Exact below")]),
    ]
    .concat();
    let mut doc = doc_with_body(&body);
    let marker = CT_RPr {
        font_ascii: Some("MS Gothic".to_owned()),
        font_hansi: Some("MS Gothic".to_owned()),
        ..Default::default()
    };
    let list = doc.add_list_definition(&[ListLevel::bullet()
        .level_text("\u{2612}")
        .marker_properties(marker)]);
    for text in ["Listed one", "Listed two"] {
        doc.add_paragraph(text).set_numbering(list, 0);
    }
    for text in ["Unlisted one", "Unlisted two"] {
        doc.add_paragraph(text);
    }
    let pdf = pdf_of(&doc);
    let line = baseline_step(&pdf, "Plain one", "Plain two");
    for (from, to) in [
        ("Plain two", "Boxed"),
        ("Boxed", "Below box"),
        ("Below box", "Symbol"),
        ("Symbol", "Below symbol"),
        ("Below symbol", "Hanzi"),
        ("Hanzi", "Below hanzi"),
        ("Below hanzi", "Checked"),
        ("Checked", "Below check"),
    ] {
        let step = baseline_step(&pdf, from, to);
        assert!(
            (step - line).abs() < 0.01,
            "{from} to {to}: {step:.2} pt, a line of the requested font {line:.2}"
        );
    }
    // An exact line keeps its baseline where a line of the requested font has it.
    for (from, to) in [
        ("Exact plain", "Exact boxed"),
        ("Exact boxed", "Exact below"),
    ] {
        let step = baseline_step(&pdf, from, to);
        assert!(
            (step - 14.0).abs() < 0.01,
            "{from} to {to}: {step:.2} pt on exact 14 pt lines"
        );
    }
    let listed = baseline_step(&pdf, "Listed one", "Listed two");
    let unlisted = baseline_step(&pdf, "Unlisted one", "Unlisted two");
    assert!(
        (listed - unlisted).abs() < 0.01,
        "list items with a box marker step {listed:.2} pt, plain paragraphs {unlisted:.2}"
    );
    for drawn in ["\u{2612}", "\u{4e2d}"] {
        assert!(pdf.page_text(0).contains(drawn), "{drawn} is not drawn");
    }
}

/// The baseline steps into and out of the line holding `middle`, between the
/// lines holding `before` and `after`.
fn steps_around(pdf: &Pdf, before: &str, middle: &str, after: &str) -> (f64, f64) {
    (
        baseline_step(pdf, before, middle),
        baseline_step(pdf, middle, after),
    )
}

// Word draws a run's Han characters from its `w:eastAsia` family even when
// its Latin text gives the run the ASCII slot, so a mixed run measures its
// Han on SimSun's stand-in (Carlito), as a run of Han alone does, and not on
// the Latin family (Times New Roman, standing in as Liberation Serif).
#[test]
fn han_in_a_mixed_run_measures_on_the_runs_east_asian_family() {
    let mixed = r#"w:ascii="Times New Roman" w:hAnsi="Times New Roman" w:eastAsia="SimSun""#;
    let times = r#"w:ascii="Times New Roman" w:hAnsi="Times New Roman""#;
    let body = [
        tight_runs(&[run_in(times, "Lead one")]),
        tight_runs(&[run_in(mixed, "Q3 \u{4e2d} Mixed")]),
        tight_runs(&[run_in(times, "Middle")]),
        tight_runs(&[
            run_in(times, "Q3 "),
            run_in(mixed, "\u{4e2d}"),
            run_in(times, " Split"),
        ]),
        tight_runs(&[run_in(times, "Tail")]),
    ]
    .concat();
    let pdf = pdf_of(&doc_with_body(&body));
    let mixed_steps = steps_around(&pdf, "Lead one", "Mixed", "Middle");
    let split_steps = steps_around(&pdf, "Middle", "Split", "Tail");
    assert!(
        (mixed_steps.0 - split_steps.0).abs() < 0.01
            && (mixed_steps.1 - split_steps.1).abs() < 0.01,
        "a mixed run steps {mixed_steps:.2?}, its Han in a run of its own {split_steps:.2?}"
    );
}

// An emphasis mark, a ruby or a combined layout over Han drawn by a fallback face stands on a
// line measured on the run's requested family, as the same annotation over
// Latin text of that family's stand-in does.
#[test]
fn an_annotated_run_drawn_by_a_fallback_face_measures_on_its_requested_font() {
    let simsun = r#"w:ascii="SimSun" w:hAnsi="SimSun" w:eastAsia="SimSun""#;
    let calibri = r#"w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Calibri""#;
    let emphasis = |fonts: &str, text: &str, label: &str| {
        tight_runs(&[
            format!(
                r#"<w:r><w:rPr><w:rFonts {fonts}/><w:em w:val="dot"/></w:rPr><w:t>{text}</w:t></w:r>"#
            ),
            run_in(fonts, label),
        ])
    };
    let ruby = |fonts: &str, text: &str, label: &str| {
        tight_runs(&[
            format!(
                r#"<w:ruby><w:rubyPr><w:rubyAlign w:val="center"/><w:hps w:val="10"/><w:hpsRaise w:val="20"/><w:hpsBaseText w:val="22"/><w:lid w:val="zh-CN"/></w:rubyPr><w:rt><w:r><w:rPr><w:sz w:val="10"/></w:rPr><w:t>ab</w:t></w:r></w:rt><w:rubyBase><w:r><w:rPr><w:rFonts {fonts}/></w:rPr><w:t>{text}</w:t></w:r></w:rubyBase></w:ruby>"#
            ),
            run_in(fonts, label),
        ])
    };
    let combined = |fonts: &str, text: &str, label: &str| {
        tight_runs(&[
            format!(
                r#"<w:r><w:rPr><w:rFonts {fonts}/><w:eastAsianLayout w:id="1" w:combine="1"/></w:rPr><w:t>{text}</w:t></w:r>"#
            ),
            run_in(fonts, label),
        ])
    };
    let body = [
        tight_runs(&[run_in(calibri, "First")]),
        emphasis(simsun, "\u{4e2d}", " Dotted han"),
        tight_runs(&[run_in(calibri, "Second")]),
        emphasis(calibri, "Q", " Dotted latin"),
        tight_runs(&[run_in(calibri, "Third")]),
        ruby(simsun, "\u{4e2d}", " Ruby han"),
        tight_runs(&[run_in(calibri, "Fourth")]),
        ruby(calibri, "Q", " Ruby latin"),
        tight_runs(&[run_in(calibri, "Fifth")]),
        combined(simsun, "\u{4e2d}\u{4e2d}", " Combined han"),
        tight_runs(&[run_in(calibri, "Sixth")]),
        combined(calibri, "QQ", " Combined latin"),
        tight_runs(&[run_in(calibri, "Seventh")]),
    ]
    .concat();
    let pdf = pdf_of(&doc_with_body(&body));
    for (han, latin) in [
        (
            ("First", "Dotted han", "Second"),
            ("Second", "Dotted latin", "Third"),
        ),
        (
            ("Third", "Ruby han", "Fourth"),
            ("Fourth", "Ruby latin", "Fifth"),
        ),
        (
            ("Fifth", "Combined han", "Sixth"),
            ("Sixth", "Combined latin", "Seventh"),
        ),
    ] {
        let han_steps = steps_around(&pdf, han.0, han.1, han.2);
        let latin_steps = steps_around(&pdf, latin.0, latin.1, latin.2);
        assert!(
            (han_steps.0 - latin_steps.0).abs() < 0.01
                && (han_steps.1 - latin_steps.1).abs() < 0.01,
            "{}: {han_steps:.2?}, over Latin {latin_steps:.2?}",
            han.1
        );
    }
}

/// Every glyph run the document draws, as (text, size, colour), and the
/// diagnostics of its layout.
fn laid_out_runs(doc: &Document) -> (Vec<(String, f64, oxoffice_layout::Color)>, Vec<String>) {
    let result = doc.layout_deterministic().expect("the document lays out");
    let mut runs = Vec::new();
    for page in &result.layout.pages {
        oxoffice_layout::walk(&page.elements, &mut |element, _| {
            if let oxoffice_layout::PositionedElement::Text(run) = element {
                runs.push((run.text.clone(), run.font_size, run.color));
            }
        });
    }
    let diagnostics = result
        .layout
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.message.clone())
        .collect();
    (runs, diagnostics)
}

const MATH: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

// A w:rPr that tracks an insertion is not formatting the layout draws, in a
// math run or in a construct's control properties: the equation still says
// it left something out.
#[test]
fn math_formatting_that_tracks_a_change_is_reported() {
    let tracked = r#"<w:rPr><w:ins w:id="1" w:author="A" w:date="2026-11-23T00:00:00Z"/></w:rPr>"#;
    for equation in [
        format!(r#"<m:r>{tracked}<m:t>x</m:t></m:r>"#),
        format!(
            r#"<m:sSup><m:sSupPr><m:ctrlPr>{tracked}</m:ctrlPr></m:sSupPr><m:e><m:r><m:t>x</m:t></m:r></m:e><m:sup><m:r><m:t>2</m:t></m:r></m:sup></m:sSup>"#
        ),
    ] {
        let body = format!(r#"<w:p><m:oMath xmlns:m="{MATH}">{equation}</m:oMath></w:p>"#);
        let (_, diagnostics) = laid_out_runs(&doc_with_body(&body));
        assert!(
            diagnostics
                .iter()
                .any(|message| message.contains("could not be rendered")),
            "{equation}: {diagnostics:?}"
        );
    }
}

// Word writes the size and colour of a whole equation in every run: the
// fraction rule takes them too, and a text fill declared above the equation
// colours its run.
#[test]
fn an_equation_whose_runs_all_carry_one_size_and_colour_draws_its_rules_so() {
    let red = r#"<w:rPr><w:color w:val="FF0000"/><w:sz w:val="32"/></w:rPr>"#;
    let body = format!(
        r#"<w:p><m:oMath xmlns:m="{MATH}"><m:f><m:num><m:r>{red}<m:t>a</m:t></m:r></m:num><m:den><m:r>{red}<m:t>b</m:t></m:r></m:den></m:f></m:oMath></w:p><w:p xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml"><m:oMath xmlns:m="{MATH}"><m:r><w:rPr><w14:textFill><w14:solidFill><w14:srgbClr w14:val="00FF00"/></w14:solidFill></w14:textFill></w:rPr><m:t>g</m:t></m:r></m:oMath></w:p>"#
    );
    let doc = doc_with_body(&body);
    let result = doc.layout_deterministic().expect("the document lays out");
    let mut rules = Vec::new();
    for page in &result.layout.pages {
        oxoffice_layout::walk(&page.elements, &mut |element, _| {
            if let oxoffice_layout::PositionedElement::Line { color, width, .. } = element {
                rules.push((*color, *width));
            }
        });
    }
    let red = |color: oxoffice_layout::Color| color.r > 0.99 && color.g < 0.01 && color.b < 0.01;
    assert!(
        !rules.is_empty() && rules.iter().all(|(color, _)| red(*color)),
        "{rules:?}"
    );
    // The rule of a 16 pt fraction against the 11 pt one of plain text.
    let plain = doc_with_body(&format!(
        r#"<w:p><m:oMath xmlns:m="{MATH}"><m:f><m:num><m:r><m:t>a</m:t></m:r></m:num><m:den><m:r><m:t>b</m:t></m:r></m:den></m:f></m:oMath></w:p>"#
    ));
    let plain = plain.layout_deterministic().expect("the document lays out");
    let mut plain_width = None;
    oxoffice_layout::walk(&plain.layout.pages[0].elements, &mut |element, _| {
        if let oxoffice_layout::PositionedElement::Line { width, .. } = element {
            plain_width = Some(*width);
        }
    });
    let plain_width = plain_width.expect("a plain fraction draws its rule");
    assert!(
        (rules[0].1 - plain_width * 16.0 / 11.0).abs() < 1e-6,
        "{rules:?} against {plain_width}"
    );
    // In a display group, each equation on its own: a red one beside a
    // plain one draws its rule red and the other black.
    let group = doc_with_body(&format!(
        r#"<w:p><m:oMathPara xmlns:m="{MATH}"><m:oMath><m:f><m:num><m:r>{red}<m:t>a</m:t></m:r></m:num><m:den><m:r>{red}<m:t>b</m:t></m:r></m:den></m:f></m:oMath><m:oMath><m:f><m:num><m:r><m:t>c</m:t></m:r></m:num><m:den><m:r><m:t>d</m:t></m:r></m:den></m:f></m:oMath></m:oMathPara></w:p>"#,
        red = r#"<w:rPr><w:color w:val="FF0000"/><w:sz w:val="32"/></w:rPr>"#
    ));
    let group = group.layout_deterministic().expect("the document lays out");
    let mut group_rules = Vec::new();
    oxoffice_layout::walk(&group.layout.pages[0].elements, &mut |element, _| {
        if let oxoffice_layout::PositionedElement::Line { color, .. } = element {
            group_rules.push(red(*color));
        }
    });
    assert_eq!(group_rules, [true, false]);
    let (runs, _) = laid_out_runs(&doc);
    let green = runs
        .iter()
        .find(|run| run.0.contains('g'))
        .unwrap_or_else(|| panic!("{runs:?}"))
        .2;
    assert!(
        green.g > 0.99 && green.r < 0.01 && green.b < 0.01,
        "{runs:?}"
    );
}

/// Where an equation of `body` (math markup inside `m:oMath`) draws: its
/// glyph runs as (text, left, baseline, right) and its rules as (start,
/// end), in page points, and the layout's diagnostics.
#[allow(clippy::type_complexity)]
fn equation_ink(
    body: &str,
) -> (
    Vec<(String, f64, f64, f64)>,
    Vec<((f64, f64), (f64, f64))>,
    Vec<String>,
) {
    let doc = doc_with_body(&format!(
        r#"<w:p><m:oMath xmlns:m="{MATH}">{body}</m:oMath></w:p>"#
    ));
    let result = doc.layout_deterministic().expect("the document lays out");
    let mut glyphs = Vec::new();
    let mut rules = Vec::new();
    oxoffice_layout::walk(
        &result.layout.pages[0].elements,
        &mut |element, transform| match element {
            oxoffice_layout::PositionedElement::Text(run) => {
                let start = transform.apply(run.origin);
                let end = transform.apply(oxoffice_layout::Point {
                    x: run.origin.x + run.advances.iter().sum::<f64>(),
                    y: run.origin.y,
                });
                glyphs.push((run.text.clone(), start.x, start.y, end.x));
            }
            oxoffice_layout::PositionedElement::Line { start, end, .. } => {
                let (start, end) = (transform.apply(*start), transform.apply(*end));
                rules.push(((start.x, start.y), (end.x, end.y)));
            }
            _ => {}
        },
    );
    let diagnostics = result
        .layout
        .diagnostics
        .iter()
        .map(|diagnostic| diagnostic.message.clone())
        .collect();
    (glyphs, rules, diagnostics)
}

fn glyph<'a>(glyphs: &'a [(String, f64, f64, f64)], text: &str) -> &'a (String, f64, f64, f64) {
    glyphs
        .iter()
        .find(|glyph| glyph.0 == text)
        .unwrap_or_else(|| panic!("{text} drawn: {glyphs:?}"))
}

const X: &str = "<m:e><m:r><m:t>x</m:t></m:r></m:e>";

// Each OfficeMath object Word writes is drawn, where Word draws it, with no
// diagnostic.
#[test]
fn a_function_draws_its_name_then_its_argument() {
    let (glyphs, _, diagnostics) = equation_ink(&format!(
        r#"<m:func><m:fName><m:r><m:rPr><m:sty m:val="p"/></m:rPr><m:t>log</m:t></m:r></m:fName>{X}</m:func>"#
    ));
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let (name, argument) = (glyph(&glyphs, "log"), glyph(&glyphs, "x"));
    assert!(argument.1 > name.3, "{glyphs:?}");
    assert!((argument.2 - name.2).abs() < 0.01, "{glyphs:?}");
}

#[test]
fn a_bar_is_drawn_over_or_under_its_base() {
    for (position, over) in [
        (r#"<m:pos m:val="top"/>"#, true),
        ("", false),
        ("<m:pos/>", false),
    ] {
        let (glyphs, rules, diagnostics) = equation_ink(&format!(
            r#"<m:bar><m:barPr>{position}</m:barPr>{X}</m:bar>"#
        ));
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let base = glyph(&glyphs, "x");
        let [(start, end)] = rules.as_slice() else {
            panic!("one rule: {rules:?}");
        };
        // Page y grows downward: a bar over the base is above its baseline
        // by more than an x-height, one under it below the baseline.
        assert!((start.1 - end.1).abs() < 0.01, "{rules:?}");
        assert!(
            if over {
                start.1 < base.2 - 5.0
            } else {
                start.1 > base.2
            },
            "{position}: {rules:?} against {base:?}"
        );
        assert!(
            start.0 <= base.1 + 0.01 && end.0 >= base.3 - 0.01,
            "{rules:?}"
        );
    }
}

#[test]
fn a_border_box_draws_the_sides_and_strikes_its_flags_ask_for() {
    let (_, rules, diagnostics) = equation_ink(&format!("<m:borderBox>{X}</m:borderBox>"));
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert_eq!(rules.len(), 4, "{rules:?}");
    let (_, rules, _) = equation_ink(&format!(
        r#"<m:borderBox><m:borderBoxPr><m:hideTop m:val="1"/><m:hideLeft m:val="1"/><m:strikeH m:val="1"/></m:borderBoxPr>{X}</m:borderBox>"#
    ));
    // Bottom, right and the horizontal strike.
    assert_eq!(rules.len(), 3, "{rules:?}");
}

#[test]
fn a_group_character_stretches_under_its_base() {
    let (glyphs, _, diagnostics) =
        equation_ink("<m:groupChr><m:e><m:r><m:t>a+b+c</m:t></m:r></m:e></m:groupChr>");
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let base = glyph(&glyphs, "a+b+c");
    let brace = glyph(&glyphs, "\u{23df}");
    assert!(brace.2 > base.2, "{glyphs:?}");
    assert!((brace.3 - brace.1) >= (base.3 - base.1) - 0.5, "{glyphs:?}");
}

#[test]
fn a_hidden_phantom_takes_the_room_of_its_base_and_draws_nothing() {
    let hidden = r#"<m:phant><m:phantPr><m:show m:val="0"/></m:phantPr><m:e><m:r><m:t>www</m:t></m:r></m:e></m:phant>"#;
    let (glyphs, _, diagnostics) = equation_ink(&format!(
        r#"<m:r><m:t>a</m:t></m:r>{hidden}<m:r><m:t>c</m:t></m:r>"#
    ));
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert!(glyphs.iter().all(|glyph| glyph.0 != "www"), "{glyphs:?}");
    let (shown, _, _) =
        equation_ink(r#"<m:r><m:t>a</m:t></m:r><m:r><m:t>www</m:t></m:r><m:r><m:t>c</m:t></m:r>"#);
    assert!(
        (glyph(&glyphs, "c").1 - glyph(&shown, "c").1).abs() < 0.5,
        "{glyphs:?} against {shown:?}"
    );
    // A shown phantom with no ascent (Word's smash) keeps its ink on the
    // baseline.
    let (smashed, _, _) = equation_ink(
        r#"<m:r><m:t>a</m:t></m:r><m:phant><m:phantPr><m:zeroAsc m:val="1"/></m:phantPr><m:e><m:r><m:t>X</m:t></m:r></m:e></m:phant>"#,
    );
    assert!(
        (glyph(&smashed, "X").2 - glyph(&smashed, "a").2).abs() < 0.01,
        "{smashed:?}"
    );
}

#[test]
fn the_rows_of_an_equation_array_align_on_their_marks() {
    let (glyphs, _, diagnostics) = equation_ink(
        r#"<m:eqArr><m:e><m:r><m:t>x&amp;=1</m:t></m:r></m:e><m:e><m:r><m:t>yyy&amp;=22</m:t></m:r></m:e></m:eqArr>"#,
    );
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let (first, second) = (glyph(&glyphs, "=1"), glyph(&glyphs, "=22"));
    assert!((first.1 - second.1).abs() < 0.01, "{glyphs:?}");
    assert!(second.2 > first.2, "{glyphs:?}");
    assert!(
        glyphs.iter().all(|glyph| !glyph.0.contains('&')),
        "{glyphs:?}"
    );
    // With no mark in any row, the rows are centred.
    let (glyphs, _, _) = equation_ink(
        r#"<m:eqArr><m:e><m:r><m:t>a</m:t></m:r></m:e><m:e><m:r><m:t>bbbbb</m:t></m:r></m:e></m:eqArr>"#,
    );
    let centre = |text: &str| {
        let glyph = glyph(&glyphs, text);
        (glyph.1 + glyph.3) / 2.0
    };
    assert!((centre("a") - centre("bbbbb")).abs() < 0.01, "{glyphs:?}");
}

#[test]
fn matrix_columns_align_their_cells_as_their_properties_say() {
    let matrix = |properties: &str| {
        equation_ink(&format!(
            r#"<m:m><m:mPr>{properties}</m:mPr><m:mr><m:e><m:r><m:t>a</m:t></m:r></m:e></m:mr><m:mr><m:e><m:r><m:t>bbbb</m:t></m:r></m:e></m:mr></m:m>"#
        ))
    };
    let (left, _, diagnostics) = matrix(
        r#"<m:mcs><m:mc><m:mcPr><m:count m:val="1"/><m:mcJc m:val="left"/></m:mcPr></m:mc></m:mcs>"#,
    );
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert!(
        (glyph(&left, "a").1 - glyph(&left, "bbbb").1).abs() < 0.01,
        "{left:?}"
    );
    let (centred, _, _) = matrix("");
    assert!(
        glyph(&centred, "a").1 > glyph(&centred, "bbbb").1 + 1.0,
        "{centred:?}"
    );
}

// A phonetic guide as Word writes it, inside a run, draws its base text in
// the line and its phonetic line above, as the same guide read in its
// paragraph does.
#[test]
fn a_ruby_inside_a_run_draws_as_a_ruby_in_its_paragraph() {
    let ruby = concat!(
        r#"<w:ruby><w:rubyPr><w:hps w:val="10"/><w:hpsRaise w:val="20"/><w:hpsBaseText w:val="22"/></w:rubyPr>"#,
        r#"<w:rt><w:r><w:rPr><w:sz w:val="10"/></w:rPr><w:t>grnd</w:t></w:r></w:rt>"#,
        r#"<w:rubyBase><w:r><w:t>Ground</w:t></w:r></w:rubyBase></w:ruby>"#,
    );
    let paragraph = |guide: &str| {
        format!(
            r#"<w:p><w:r><w:t xml:space="preserve">Before </w:t></w:r>{guide}<w:r><w:t xml:space="preserve"> after</w:t></w:r></w:p>"#
        )
    };
    let in_run = pdf_of(&doc_with_body(&paragraph(&format!("<w:r>{ruby}</w:r>"))));
    let pieces = in_run.drawn(0);
    let base = pieces
        .iter()
        .find(|piece| piece.text.starts_with("Before"))
        .expect("the line is drawn")
        .y;
    let on = |y: f64| {
        pieces
            .iter()
            .filter(|piece| (piece.y - y).abs() < 0.5)
            .map(|piece| piece.text.as_str())
            .collect::<String>()
    };
    assert_eq!(squeeze(&on(base)), "BeforeGroundafter");
    let phonetic = pieces
        .iter()
        .find(|piece| piece.text == "grnd")
        .expect("the phonetic line is drawn");
    assert!(
        phonetic.y > base,
        "the phonetic line is above its base: {pieces:?}"
    );
    let in_paragraph = pdf_of(&doc_with_body(&paragraph(ruby)));
    let drawn = |pdf: &Pdf| {
        pdf.drawn(0)
            .iter()
            .map(|piece| (piece.text.clone(), piece.x, piece.y))
            .collect::<Vec<_>>()
    };
    assert_eq!(drawn(&in_run), drawn(&in_paragraph));
}

// Emphasis marks and text combined or set vertically replace the plain text
// of their run, they do not come with it.
#[test]
fn emphasised_combined_and_vertical_text_is_drawn_once() {
    let body: String = [
        r#"<w:em w:val="dot"/>"#,
        r#"<w:eastAsianLayout w:id="1" w:combine="1"/>"#,
        r#"<w:eastAsianLayout w:id="2" w:vert="1"/>"#,
    ]
    .iter()
    .zip(["JQ", "VX", "WZ"])
    .map(|(properties, text)| {
        format!(r#"<w:p><w:r><w:rPr>{properties}</w:rPr><w:t>{text}</w:t></w:r></w:p>"#)
    })
    .collect();
    let drawn: String = pdf_of(&doc_with_body(&body))
        .drawn(0)
        .iter()
        .map(|piece| piece.text.as_str())
        .collect();
    for letter in "JQVXWZ".chars() {
        assert_eq!(drawn.matches(letter).count(), 1, "{letter} in {drawn:?}");
    }
}

// ---- Headers, footers and notes ----

#[test]
fn endnotes_are_drawn_below_a_table_that_ends_the_document() {
    let mut doc = doc_with(&["Has a note"]);
    let cited = doc.paragraph_story_location(0).unwrap().unwrap();
    doc.create_endnote(&cited, "Endnote text.").unwrap();
    {
        let mut table = doc.add_table(3, 2);
        for row in 0..3 {
            for column in 0..2 {
                let text = format!("cell {row}{column}");
                table.cell(row, column).unwrap().set_text(&text);
            }
        }
    }
    let pdf = pdf_of(&reopen(&mut doc));
    let last_row = line_of(&pdf, 0, "cell 20");
    let note = line_of(&pdf, 0, "Endnote text.");
    assert!(
        note.y < last_row.y,
        "endnote drawn over the table: its baseline {:.1} is above the last row at {:.1}",
        note.y,
        last_row.y
    );
}

// ---- Tables ----

// ---- Pictures ----

/// A paragraph anchoring, at the top left of the text area, a text box one
/// inch wide and `height` EMU tall holding `content`, with this `wps:bodyPr`.
fn text_box_of(height: u32, content: &str, body_pr: &str) -> String {
    format!(
        concat!(
            r#"<w:p><w:r><w:drawing><wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" "#,
            r#"relativeHeight="1" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1">"#,
            r#"<wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="margin"><wp:posOffset>0</wp:posOffset></wp:positionH>"#,
            r#"<wp:positionV relativeFrom="margin"><wp:posOffset>0</wp:posOffset></wp:positionV>"#,
            r#"<wp:extent cx="914400" cy="{height}"/><wp:effectExtent l="0" t="0" r="0" b="0"/><wp:wrapNone/>"#,
            r#"<wp:docPr id="7" name="Text Box"/><wp:cNvGraphicFramePr/>"#,
            r#"<a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">"#,
            r#"<a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">"#,
            r#"<wps:wsp xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:cNvSpPr txBox="1"/>"#,
            r#"<wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="{height}"/></a:xfrm>"#,
            r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></wps:spPr><wps:txbx><w:txbxContent>{content}"#,
            r#"</w:txbxContent></wps:txbx>{body_pr}</wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r></w:p>"#,
        ),
        height = height,
        content = content,
        body_pr = body_pr
    )
}

/// [`text_box_of`] holding `lines` paragraphs "Line 1", "Line 2"..., each one
/// line, with `after` twips of space after.
fn text_box_of_lines(height: u32, lines: usize, after: u32, body_pr: &str) -> String {
    let content = (1..=lines)
        .map(|line| format!(r#"<w:p><w:pPr><w:spacing w:before="0" w:after="{after}"/></w:pPr><w:r><w:t>Line {line}</w:t></w:r></w:p>"#))
        .collect::<String>();
    text_box_of(height, &content, body_pr)
}

// A paragraph in a text box has no source to map its runs to. One that holds a
// hyphen of its own between runs, and a run of digits, once stopped the render
// ("Auto was resolved"): digits give no direction, and the paragraph gave none.
#[test]
fn a_text_box_paragraph_whose_runs_split_at_a_hyphen_and_digits_is_drawn() {
    let runs = ["3", "-", "a"]
        .map(|text| format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#))
        .concat();
    // A STYLEREF field earlier in the body leaves a text with no letter
    // that says its direction in a paragraph that does not say its own.
    let field = concat!(
        r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
        r#"<w:r><w:instrText xml:space="preserve"> STYLEREF "Heading 1" </w:instrText></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>x</w:t></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#
    );
    let content = format!("<w:p>{runs}</w:p>");
    let body = format!("{field}{}", text_box_of(914400, &content, "<wps:bodyPr/>"));
    let lines = lines(&pdf_of(&doc_with_body(&body)).drawn(0));
    assert!(lines.iter().any(|line| line.text.contains("3-a")));
}

/// The lines a text box draws, by their text.
fn box_lines(body: &str) -> Vec<String> {
    let pdf = pdf_of(&doc_with_body(body));
    lines(&pdf.drawn(0))
        .into_iter()
        .map(|line| line.text)
        .collect()
}

// Word 16.115 draws a text box that keeps its size line by line: the first
// line that does not fit inside it, insets included, is hidden whole, and so
// is every line after it; nothing is cut at the edge (the newsletter's
// "Dates for your diary" box). A box that grows to fit its text shows it all,
// and so does vertical text, whose lines stand along the box's height and
// pile up across its width, one inch less the insets here.
#[test]
fn a_text_box_of_fixed_size_hides_the_lines_that_do_not_fit_whole() {
    let two = ["Line 1", "Line 2"].map(String::from).to_vec();
    let all = (1..=6)
        .map(|line| format!("Line {line}"))
        .collect::<Vec<_>>();
    // 0.65 inch: 46.8 pt, less 7.2 pt of insets, holds two lines of 11 pt
    // text (about 14.5 pt each), where the whole box would hold three.
    let fixed = r#"<wps:bodyPr><a:noAutofit/></wps:bodyPr>"#;
    assert_eq!(box_lines(&text_box_of_lines(594360, 6, 0, fixed)), two);
    // Without an autofit element the size is fixed too.
    assert_eq!(
        box_lines(&text_box_of_lines(594360, 6, 0, "<wps:bodyPr/>")),
        two
    );
    // The space between paragraphs counts: 0.55 inch less the insets holds
    // two lines, but not with 6 pt between them.
    assert_eq!(box_lines(&text_box_of_lines(502920, 6, 0, fixed)), two);
    assert_eq!(
        box_lines(&text_box_of_lines(502920, 6, 120, fixed)),
        ["Line 1"].map(String::from).to_vec()
    );

    let grows = r#"<wps:bodyPr><a:spAutoFit/></wps:bodyPr>"#;
    assert_eq!(box_lines(&text_box_of_lines(594360, 6, 0, grows)), all);
    let vertical = r#"<wps:bodyPr vert="vert270"><a:noAutofit/></wps:bodyPr>"#;
    // The turned text is hidden by the width: 57.6 pt hold three lines of
    // 14.5 pt, whatever the height, and a box that grows shows them all.
    let drawn = |height, body_pr: &str| {
        let pdf = pdf_of(&doc_with_body(&text_box_of_lines(height, 6, 0, body_pr)));
        // A line is drawn in two pieces, its word and its number.
        pdf.drawn(0)
            .iter()
            .filter(|piece| piece.text.starts_with("Line"))
            .count()
    };
    assert_eq!(drawn(594360, vertical), 3);
    assert_eq!(drawn(1828800, vertical), 3);
    let vertical_grows = r#"<wps:bodyPr vert="vert270"><a:spAutoFit/></wps:bodyPr>"#;
    assert_eq!(drawn(594360, vertical_grows), 6);
}

// A text box's text sits inside its insets: Word's 0.1 inch left and right
// and 0.05 inch top and bottom by default, or what `wps:bodyPr` says.
#[test]
fn a_text_box_text_keeps_its_insets_from_the_box_edges() {
    let first_line = |body_pr: &str| {
        let pdf = pdf_of(&doc_with_body(&text_box_of_lines(914400, 1, 0, body_pr)));
        let line = line_of(&pdf, 0, "Line 1");
        (line.left, line.y)
    };
    let (default_left, default_y) = first_line("<wps:bodyPr/>");
    assert!((default_left - (72.0 + 7.2)).abs() < 0.5, "{default_left}");
    let (left, y) = first_line(r#"<wps:bodyPr lIns="0" tIns="91440"/>"#);
    assert!((left - 72.0).abs() < 0.5, "{left}");
    // 0.1 inch of top inset rather than 0.05: the line is 3.6 pt lower.
    assert!((default_y - y - 3.6).abs() < 0.5, "{default_y} {y}");

    // The text wraps at the width inside the left and right insets.
    let words = "<w:p><w:r><w:t>one two three four five six seven eight nine ten</w:t></w:r></w:p>";
    let pdf = pdf_of(&doc_with_body(&text_box_of(
        914400,
        words,
        r#"<wps:bodyPr><a:spAutoFit/></wps:bodyPr>"#,
    )));
    let drawn = lines(&pdf.drawn(0));
    assert!(drawn.len() > 2, "{drawn:?}");
    for line in &drawn {
        assert!(line.right <= 72.0 + 72.0 - 7.2 + 0.5, "{line:?}");
    }
}

/// A run holding a drawing placed in line with text, one inch square, written
/// plainly (no `mc:AlternateContent`), whose graphic is `graphic`.
fn inline_drawing_run(id: u32, graphic: &str) -> String {
    format!(
        concat!(
            r#"<w:r><w:drawing xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing">"#,
            r#"<wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="914400" cy="914400"/>"#,
            r#"<wp:docPr id="{id}" name="Shape {id}"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">"#,
            r#"{graphic}</a:graphic></wp:inline></w:drawing></w:r>"#,
        ),
        id = id,
        graphic = graphic
    )
}

/// The `a:graphicData` of a Word text box holding `content`, filled with `fill`.
fn text_box_graphic(content: &str, fill: &str) -> String {
    format!(
        concat!(
            r#"<a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">"#,
            r#"<wps:wsp xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:cNvSpPr txBox="1"/>"#,
            r#"<wps:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="{fill}"/></a:solidFill></wps:spPr>"#,
            r#"<wps:txbx><w:txbxContent>{content}</w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp></a:graphicData>"#,
        ),
        content = content,
        fill = fill
    )
}

// Word draws a text box placed in line with text (`wp:inline`, written in
// `mc:AlternateContent` with a VML fallback) on the line that holds it: the
// box stands on the baseline, the line is as tall as the box, and the box's
// text sits inside it, within its insets.
#[test]
fn an_inline_text_box_draws_its_text_inside_its_extent_on_its_line() {
    let body = format!(
        concat!(
            r#"<w:p><w:r><w:t xml:space="preserve">Before </w:t></w:r>{}"#,
            r#"<w:r><w:t xml:space="preserve"> after</w:t></w:r></w:p>"#,
        ),
        crate::support::text_box_run(9, "<w:p><w:r><w:t>Boxed</w:t></w:r></w:p>")
    );
    let pdf = pdf_of(&doc_with_body(&body));
    let drawn = pdf.drawn(0);
    let piece = |text: &str| {
        drawn
            .iter()
            .find(|piece| piece.text.contains(text))
            .unwrap_or_else(|| panic!("page 0 draws no {text:?}: {drawn:?}"))
    };
    let (before, boxed, after) = (piece("Before"), piece("Boxed"), piece("after"));
    assert!((before.y - after.y).abs() < 0.5, "{before:?} {after:?}");
    // The box is one inch square, on the baseline: the first baseline is at
    // least one inch below the top margin, and the text after the box starts
    // one inch after the text before it.
    assert!(before.y <= 792.0 - 72.0 - 72.0 + 0.5, "{before:?}");
    assert!(after.x >= before.end + 72.0 - 0.5, "{before:?} {after:?}");
    // The box's text starts 0.1 inch inside its left edge and stands inside
    // the box, above the baseline.
    assert!(
        (boxed.x - (before.end + 7.2)).abs() < 4.0,
        "{before:?} {boxed:?}"
    );
    assert!(
        boxed.y > before.y + 36.0 && boxed.y < before.y + 72.0,
        "{before:?} {boxed:?}"
    );
}

// Other producers write an inline text box as a plain `w:drawing`, without
// the compatibility block: the same box, the same text.
#[test]
fn an_inline_text_box_written_without_its_fallback_draws_its_text() {
    let body = format!(
        "<w:p>{}</w:p>",
        inline_drawing_run(
            9,
            &text_box_graphic("<w:p><w:r><w:t>Boxed</w:t></w:r></w:p>", "FFFFFF")
        )
    );
    let pdf = pdf_of(&doc_with_body(&body));
    let boxed = pdf
        .drawn(0)
        .into_iter()
        .find(|piece| piece.text.contains("Boxed"))
        .expect("the box's text is drawn");
    assert!((boxed.x - (72.0 + 7.2)).abs() < 0.5, "{boxed:?}");
}

// The shapes of a group placed in line with text are not drawn yet; they
// must not be drawn as one box over the whole group either.
#[test]
fn an_inline_group_of_shapes_is_not_drawn_as_one_text_box() {
    let shape = text_box_graphic("<w:p><w:r><w:t>Grouped</w:t></w:r></w:p>", "0000FF")
        .replace(
            r#"<a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">"#,
            "",
        )
        .replace("</a:graphicData>", "");
    let group = format!(
        concat!(
            r#"<a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup">"#,
            r#"<wpg:wgp xmlns:wpg="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup">"#,
            r#"<wpg:cNvGrpSpPr/><wpg:grpSpPr/>{}</wpg:wgp></a:graphicData>"#,
        ),
        shape
    );
    let body = format!("<w:p>{}</w:p>", inline_drawing_run(9, &group));
    let drawn = pdf_of(&doc_with_body(&body)).drawn(0);
    assert!(
        drawn.iter().all(|piece| !piece.text.contains("Grouped")),
        "{drawn:?}"
    );
}

// Text boxes nested in text boxes weigh 16 each against the limit of 256 on
// nested Word owners, placed in line as when floating, wherever the inline
// reader finds them: a file that nests more is refused when it opens, never
// read until the stack runs out.
#[test]
fn inline_text_boxes_nested_past_the_owner_limit_are_refused_on_open() {
    let nested = |depth: u32, wrapper: Option<&str>| {
        let mut content = "<w:p><w:r><w:t>Core</w:t></w:r></w:p>".to_owned();
        for id in 0..depth {
            let graphic = text_box_graphic(&content, "FFFFFF");
            let mut run = inline_drawing_run(id + 1, &graphic);
            if let Some(wrapper) = wrapper {
                // The box's graphic inside an element only an anchor reads.
                run = run
                    .replace("<a:graphic ", &format!("<wp:{wrapper}><a:graphic "))
                    .replace("</a:graphic>", &format!("</a:graphic></wp:{wrapper}>"));
            }
            content = format!("<w:p>{run}</w:p>");
        }
        Document::from_bytes(&crate::support::docx_with_body(&content))
    };
    for (wrapper, depths) in [
        (None, &[17, 400][..]),
        (Some("wrapSquare"), &[17]),
        (Some("positionH"), &[17]),
    ] {
        assert!(nested(15, wrapper).is_ok(), "{wrapper:?}");
        for &depth in depths {
            let refused = nested(depth, wrapper).err().map(|error| error.to_string());
            assert!(
                refused
                    .as_deref()
                    .is_some_and(|message| message.contains("weighted limit 256")),
                "{wrapper:?} {depth}: {refused:?}"
            );
        }
    }
}

/// A paragraph that starts with a text box it must clear, Word's "top and
/// bottom" wrapping, anchored at the paragraph's top.
fn paragraph_below_its_text_box(text: &str) -> String {
    format!(
        concat!(
            r#"<w:p><w:r><w:drawing><wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" "#,
            r#"relativeHeight="1" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1">"#,
            r#"<wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="column"><wp:posOffset>0</wp:posOffset></wp:positionH>"#,
            r#"<wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV>"#,
            r#"<wp:extent cx="1828800" cy="1371600"/><wp:effectExtent l="0" t="0" r="0" b="0"/><wp:wrapTopAndBottom/>"#,
            r#"<wp:docPr id="7" name="Text Box"/><wp:cNvGraphicFramePr/>"#,
            r#"<a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">"#,
            r#"<a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">"#,
            r#"<wps:wsp xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:cNvSpPr txBox="1"/>"#,
            r#"<wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="1371600"/></a:xfrm>"#,
            r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></wps:spPr><wps:txbx><w:txbxContent>"#,
            r#"<w:p><w:r><w:t>Boxed</w:t></w:r></w:p></w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp>"#,
            r#"</a:graphicData></a:graphic></wp:anchor></w:drawing></w:r><w:r><w:t>{}</w:t></w:r></w:p>"#,
        ),
        text
    )
}

// The text box stays with the first part of a paragraph split across pages;
// the rest starts at the top of the next page, where the cursor is, so the
// paragraph after it is drawn below it, not over it. The newsletter's
// three-column pages showed it.
#[test]
fn the_rest_of_a_paragraph_below_a_text_box_starts_the_next_page() {
    let fillers = (1..=20)
        .map(|number| format!("<w:p><w:r><w:t>Filler {number}</w:t></w:r></w:p>"))
        .collect::<String>();
    let words = (1..=160)
        .map(|number| format!("word{number}"))
        .collect::<Vec<_>>()
        .join(" ");
    let body = format!(
        "{fillers}{}<w:p><w:r><w:t>After</w:t></w:r></w:p>",
        paragraph_below_its_text_box(&words)
    );
    let pdf = pdf_of(&doc_with_body(&body));
    assert_eq!(
        page_with(&pdf, "word1 "),
        0,
        "the paragraph starts on page 1"
    );
    assert_eq!(page_with(&pdf, "word160"), 1, "and ends on page 2");
    let rest = lines(&pdf.drawn(1));
    let after = line_of(&pdf, 1, "After");
    for line in rest.iter().filter(|line| line.text.contains("word")) {
        assert!(
            line.y > after.y + 1.0,
            "{:?} at {:.1} is not above the next paragraph at {:.1}",
            line.text,
            line.y,
            after.y
        );
    }
}

#[test]
fn pictures_are_drawn_once_at_their_size_with_their_pixels() {
    let pixels = [
        [255, 0, 0],
        [0, 255, 0],
        [0, 0, 255],
        [255, 255, 0],
        [0, 255, 255],
        [255, 0, 255],
    ];
    let jpeg = corpus_part("authored/contract.docx", "docProps/thumbnail.jpeg");
    let mut doc = doc_with(&["Above"]);
    let swatch = png(3, 2, &pixels);
    doc.add_picture(
        &swatch,
        "swatch.png",
        Length::inches(2.0),
        Length::inches(1.0),
    );
    doc.add_paragraph("Between");
    doc.add_picture(
        &jpeg,
        "photo.jpeg",
        Length::inches(1.0),
        Length::inches(1.0),
    );
    doc.add_paragraph("Below");
    let pdf = pdf_of(&reopen(&mut doc));
    assert_eq!(pdf.page_count(), 1);

    let pictures = pdf.pictures(0);
    assert_eq!(pictures.len(), 2, "{pictures:?}");
    let lines = lines(&pdf.drawn(0));
    let texts: Vec<&str> = lines.iter().map(|line| line.text.as_str()).collect();
    assert_eq!(texts, ["Above", "Between", "Below"]);

    // In the flow at the left margin, between the paragraphs around it.
    let [x, bottom, width, height] = pictures[0].rect;
    assert!((x - 72.0).abs() < 0.01, "{:?}", pictures[0].rect);
    assert!((width - 144.0).abs() < 0.01 && (height - 72.0).abs() < 0.01);
    assert!(bottom + height < lines[0].y && bottom > lines[1].y);
    assert_eq!(pictures[0].pixels, (3, 2));
    assert_eq!(
        pictures[0].data,
        pixels.concat(),
        "the samples are the PNG's"
    );

    // A JPEG keeps its bytes: no second lossy compression.
    assert_eq!(pictures[1].filter, "DCTDecode");
    assert!(
        pictures[1].data == jpeg,
        "the JPEG is stored as it was given"
    );
    let [_, bottom, width, height] = pictures[1].rect;
    assert!((width - 72.0).abs() < 0.01 && (height - 72.0).abs() < 0.01);
    assert!(bottom + height < lines[1].y && bottom > lines[2].y);
}

// ---- Links and outline ----

/// A document whose first paragraph links to bookmark `target`, and whose
/// third page starts with a "Results" heading bookmarked `results`.
fn doc_linking_to(target: &str) -> Document {
    let mut doc = Document::new();
    doc.add_paragraph("See ")
        .add_internal_hyperlink("the results", target, None);
    doc.add_paragraph("Method").page_break_before(true);
    doc.add_paragraph("Results")
        .style("Heading1")
        .page_break_before(true);
    let index = doc.content_count() - 1;
    let range = oxoffice_docx::RunRange {
        start: oxoffice_docx::RunPosition {
            body_index: index,
            run_index: 0,
        },
        end: oxoffice_docx::RunPosition {
            body_index: index,
            run_index: 1,
        },
    };
    doc.add_bookmark("results", range).unwrap();
    doc
}

#[test]
fn cross_references_with_h_and_hyperlink_fields_with_l_are_links_to_their_bookmark() {
    let doc = doc_with_body(concat!(
        r#"<w:p><w:r><w:t xml:space="preserve">See </w:t></w:r>"#,
        r#"<w:fldSimple w:instr=" REF results \h "><w:r><w:t>Results</w:t></w:r></w:fldSimple>"#,
        r#"<w:r><w:t xml:space="preserve"> on page </w:t></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
        r#"<w:r><w:instrText xml:space="preserve"> PAGEREF results \h </w:instrText></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>2</w:t></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
        r#"<w:r><w:t xml:space="preserve"> and in </w:t></w:r>"#,
        r#"<w:fldSimple w:instr=" HYPERLINK \l &quot;results&quot; "><w:r><w:t>the summary</w:t></w:r></w:fldSimple>"#,
        r#"<w:r><w:t xml:space="preserve">, but not </w:t></w:r>"#,
        r#"<w:fldSimple w:instr=" REF results "><w:r><w:t>Results</w:t></w:r></w:fldSimple>"#,
        r#"<w:r><w:t xml:space="preserve"> nor </w:t></w:r>"#,
        r#"<w:fldSimple w:instr=" REF nowhere \h "><w:r><w:t>Gone</w:t></w:r></w:fldSimple></w:p>"#,
        r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#,
        r#"<w:p><w:bookmarkStart w:id="0" w:name="results"/><w:r><w:t>Results</w:t></w:r>"#,
        r#"<w:bookmarkEnd w:id="0"/></w:p>"#,
    ));
    let pdf = pdf_of(&doc);
    let results = pdf.page_count() - 1;
    assert_eq!(results, 1);
    let links = pdf.internal_links(0);
    assert!(links.iter().all(|(page, ..)| *page == results), "{links:?}");
    let linked: Vec<String> = links
        .iter()
        .map(|(_, _, [left, bottom, right, top])| {
            pdf.drawn(0)
                .into_iter()
                .filter(|piece| {
                    piece.x >= left - 0.01
                        && piece.end <= right + 0.01
                        && piece.y > *bottom
                        && piece.y < *top
                })
                .map(|piece| piece.text)
                .collect()
        })
        .collect();
    // The two cross-references with `\h` and the hyperlink field, one piece
    // a word; neither the plain cross-reference nor the one to no bookmark.
    assert_eq!(linked.concat(), "Results2the summary", "{linked:?}");
}

#[test]
fn a_link_lands_after_the_second_page_break_of_a_paragraph() {
    let doc = doc_with_body(concat!(
        r#"<w:p><w:hyperlink w:anchor="annex"><w:r><w:t>Go to the annex</w:t></w:r></w:hyperlink></w:p>"#,
        r#"<w:p><w:r><w:t>First part.</w:t></w:r><w:r><w:br w:type="page"/></w:r>"#,
        r#"<w:r><w:t>Second part.</w:t></w:r><w:r><w:br w:type="page"/></w:r>"#,
        r#"<w:bookmarkStart w:id="0" w:name="annex"/><w:r><w:t>Annex text.</w:t></w:r>"#,
        r#"<w:bookmarkEnd w:id="0"/></w:p>"#,
    ));
    let pdf = pdf_of(&doc);
    let annex = page_with(&pdf, "Annex text.");
    assert_eq!(annex, 2);
    let links = pdf.internal_links(0);
    assert!(!links.is_empty(), "the link keeps its destination");
    assert!(links.iter().all(|(page, ..)| *page == annex), "{links:?}");
}

#[test]
fn a_page_reference_nested_in_a_table_of_contents_links_its_page_number() {
    let doc = doc_with_body(concat!(
        r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
        r#"<w:r><w:instrText xml:space="preserve"> TOC \o "1-3" </w:instrText></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r>"#,
        r#"<w:r><w:t xml:space="preserve">Results </w:t></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
        r#"<w:r><w:instrText xml:space="preserve"> PAGEREF results \h </w:instrText></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>2</w:t></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
        r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#,
        r#"<w:p><w:bookmarkStart w:id="0" w:name="results"/><w:r><w:t>Results</w:t></w:r>"#,
        r#"<w:bookmarkEnd w:id="0"/></w:p>"#,
    ));
    let pdf = pdf_of(&doc);
    let links = pdf.internal_links(0);
    assert!(!links.is_empty(), "the page number links to its bookmark");
    assert!(links.iter().all(|(page, ..)| *page == 1), "{links:?}");
}

#[test]
fn an_internal_hyperlink_goes_to_the_top_of_its_bookmark() {
    let doc = reopen(&mut doc_linking_to("results"));
    // One page's SVG has nowhere to land, so it draws no dead anchor.
    let svg = doc
        .render_page_to_svg_deterministic(0)
        .unwrap()
        .unwrap()
        .svg;
    assert!(!svg.contains("href=\"#"), "{svg}");
    // The bookmark's page draws its SVG with nothing left out.
    let bookmarked = doc.render_page_to_svg_deterministic(2).unwrap().unwrap();
    assert!(
        bookmarked
            .diagnostics
            .iter()
            .all(|diagnostic| !diagnostic.message.contains("omitted")),
        "{:?}",
        bookmarked.diagnostics
    );
    let pdf = pdf_of(&doc);
    assert!(pdf.links(0).is_empty(), "no URI link");
    let links = pdf.internal_links(0);
    assert!(!links.is_empty());
    let results = page_with(&pdf, "Results");
    assert_eq!(results, 2);
    let heading = line_of(&pdf, results, "Results");
    for (page, top, _) in &links {
        assert_eq!(*page, results, "{links:?}");
        assert!(
            *top > heading.y && *top < heading.y + 30.0,
            "the destination {top} is the top of the heading's line at {}",
            heading.y
        );
    }
    let covered: String = pdf
        .drawn(0)
        .into_iter()
        .filter(|piece| {
            links.iter().any(|(_, _, [left, bottom, right, top])| {
                piece.x >= left - 0.01
                    && piece.end <= right + 0.01
                    && piece.y > *bottom
                    && piece.y < *top
            })
        })
        .map(|piece| piece.text)
        .collect();
    assert_eq!(covered, "the results");
}

#[test]
fn headings_become_the_outline_with_their_levels_and_pages() {
    let mut doc = Document::new();
    doc.add_paragraph("Introduction").style("Heading1");
    doc.add_paragraph("Body text");
    doc.add_paragraph("Background").style("Heading2");
    doc.add_paragraph("Results")
        .style("Heading1")
        .page_break_before(true);
    doc.add_paragraph("Numbers").style("Heading3");
    let pdf = pdf_of(&reopen(&mut doc));
    let outline = pdf.outline();
    let outline: Vec<(&str, usize, usize)> = outline
        .iter()
        .map(|(title, depth, page)| (title.as_str(), *depth, *page))
        .collect();
    let expected = [
        ("Introduction", 0, 0),
        ("Background", 1, 0),
        ("Results", 0, 1),
        ("Numbers", 1, 1),
    ];
    assert_eq!(outline, expected);

    // Without a heading there is no outline at all.
    let pdf = pdf_of(&doc_with(&["Plain", "Paragraphs"]));
    assert!(pdf.catalog().get(b"Outlines").is_err());
}

#[test]
fn an_outline_entry_opens_the_page_its_heading_moved_to() {
    let mut doc = Document::new();
    for number in 1..=27 {
        doc.add_paragraph(&format!("Filler {number}"));
    }
    // Too little room is left for the heading and the paragraph it keeps
    // with, so both start the next page.
    doc.add_paragraph("Moved heading")
        .style("Heading1")
        .keep_with_next(true);
    doc.add_paragraph(&"A paragraph kept on one page. ".repeat(12))
        .keep_together(true);
    let pdf = pdf_of(&reopen(&mut doc));
    let drawn_on = page_with(&pdf, "Moved heading");
    assert_eq!(drawn_on, 1, "the heading starts the second page");
    let outline = pdf.outline();
    assert_eq!(outline.len(), 1, "{outline:?}");
    let (title, _, opens) = &outline[0];
    assert_eq!(title, "Moved heading");
    assert_eq!(
        *opens, drawn_on,
        "the outline opens page {opens} but the heading is drawn on page {drawn_on}"
    );
}

// ---- Fonts and scripts ----

#[test]
fn a_caller_font_draws_the_runs_of_its_family() {
    let mono = oxoffice_layout::bundled_fonts::bundled_font_data()
        .into_iter()
        .find(|(family, _)| *family == "Liberation Mono")
        .expect("Liberation Mono is bundled")
        .1;
    let mut doc = Document::new();
    doc.add_paragraph("Body ")
        .add_run("brand text")
        .font("Brand Sans");
    let doc = reopen(&mut doc);

    // Without the font, the run falls back to a bundled face, and says so.
    let (bytes, diagnostics) = doc
        .to_pdf_with_diagnostics(&[], RenderOptions::default())
        .unwrap();
    let fonts = Pdf::read(&bytes).embedded_fonts();
    assert!(
        fonts.iter().all(|font| font.0 != "LiberationMono"),
        "{fonts:?}"
    );
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.message.contains("'Brand Sans' substituted")),
        "{diagnostics:?}"
    );

    let fonts = [("Brand Sans", mono)];
    let options = RenderOptions::default();
    let pdf = Pdf::read(
        &doc.to_pdf_with_fonts_deterministic_and_options(&fonts, options)
            .unwrap(),
    );
    assert_eq!(pdf.page_text(0), "Body brand text");
    let fonts: Vec<String> = pdf
        .embedded_fonts()
        .into_iter()
        .map(|font| font.0)
        .collect();
    assert_eq!(fonts, ["Carlito", "LiberationMono"]);
}

#[test]
fn system_fonts_first_and_bundled_fonts_only_are_refused_together() {
    let options = RenderOptions::default()
        .with_system_fonts(true)
        .with_bundled_fonts_only(true);
    let error = doc_with(&["Text"])
        .to_pdf_with_options(options)
        .expect_err("the two switches exclude each other");
    assert!(error.to_string().contains("exclude each other"), "{error}");

    // The caller-font renders follow the same switches.
    let doc = doc_with(&["Text"]);
    let fonts: [(&str, &[u8]); 1] = [(
        "Caller",
        oxoffice_layout::bundled_fonts::LIBERATION_SANS_REGULAR,
    )];
    let raster = oxoffice_pdf::RasterOptions {
        dpi: 36.0,
        format: oxoffice_pdf::RasterFormat::Png {
            transparent_background: false,
        },
    };
    assert!(doc.to_pdf_with_fonts_and_options(&fonts, options).is_err());
    assert!(
        doc.render_page_to_png_with_fonts_and_options(0, 36.0, &fonts, options)
            .is_err()
    );
    assert!(
        doc.render_page_to_svg_with_fonts_and_options(0, &fonts, options)
            .is_err()
    );
    assert!(
        doc.render_pages_with_fonts_and_options(&[0], raster, &fonts, options)
            .is_err()
    );
    assert!(
        doc.render_all_pages_with_fonts_and_options(36.0, &fonts, options)
            .is_err()
    );
}

// ---- Tags, PDF/A and metadata ----

#[test]
fn ordinary_output_is_tagged_with_headings_paragraphs_tables_lists_and_figures() {
    let mut doc = Document::new();
    doc.add_paragraph("Quarterly results").style("Heading1");
    doc.add_paragraph("Revenue grew.");
    {
        let mut table = doc.add_table(2, 2);
        table.row(0).unwrap().header();
        table.cell(0, 0).unwrap().set_text("Region");
        table.cell(0, 1).unwrap().set_text("Revenue");
        table.cell(1, 0).unwrap().set_text("North");
        table.cell(1, 1).unwrap().set_text("1,402");
    }
    doc.add_bullet_list_item("First point", 0);
    let stories = doc.stories().unwrap();
    let body = stories
        .into_iter()
        .find(|story| story.kind() == StoryKind::Body)
        .unwrap();
    let options = PictureOptions {
        width: Length::inches(1.0),
        height: Length::inches(1.0),
        crop: None,
        anchor: None,
        name: None,
        description: Some("Revenue chart".to_owned()),
        title: None,
        decorative: false,
    };
    doc.add_picture_with_options(&body, &png(1, 1, &[[0, 0, 0]]), "dot.png", options)
        .unwrap();
    let pdf = pdf_of(&reopen(&mut doc));

    let mark_info = pdf.dict(pdf.catalog().get(b"MarkInfo").expect("MarkInfo"));
    assert_eq!(
        mark_info.get(b"Marked").and_then(Object::as_bool).ok(),
        Some(true)
    );
    assert!(pdf.page(0).get(b"StructParents").is_ok());

    let elements = pdf.structure();
    let roles: Vec<&str> = elements
        .iter()
        .map(|element| element.0.as_str())
        .filter(|role| !["P", "LBody"].contains(role))
        .collect();
    assert_eq!(
        roles,
        [
            "Document", "H1", "Table", "TR", "TH", "TH", "TR", "TD", "TD", "L", "LI", "Figure"
        ]
    );
    let text_of = |role: &str| -> Vec<String> {
        (0..elements.len())
            .filter(|index| elements[*index].0 == role)
            .map(|index| tagged_text(&pdf, &elements, index))
            .collect()
    };
    assert_eq!(text_of("H1"), ["Quarterly results"]);
    assert_eq!(text_of("TH"), ["Region", "Revenue"]);
    assert_eq!(text_of("TD"), ["North", "1,402"]);
    assert!(
        text_of("LI")[0].ends_with("First point"),
        "{:?}",
        text_of("LI")
    );
    let figure = elements
        .iter()
        .find(|element| element.0 == "Figure")
        .unwrap();
    assert_eq!(figure.2.as_deref(), Some("Revenue chart"));
    assert_eq!(
        figure.3.len(),
        1,
        "the figure owns the picture's marked content"
    );
}

#[test]
fn pdfa_output_refuses_a_link_it_cannot_archive() {
    let target = "file:///srv/share/budget.xlsx";
    let mut doc = Document::new();
    let relationship = doc.add_hyperlink_relationship(target);
    doc.add_paragraph("See ")
        .add_hyperlink("the budget", &relationship);
    let doc = reopen(&mut doc);
    match doc.to_pdfa_deterministic(PdfConformance::PdfA2b) {
        Err(oxoffice_docx::Error::Pdf(oxoffice_pdf::PdfError::ForbiddenAction { action })) => {
            assert_eq!(action, target)
        }
        Err(error) => panic!("expected a refusal of the file link, got {error}"),
        Ok(_) => panic!("expected a refusal of the file link, got a PDF"),
    }
    // An ordinary PDF keeps the link.
    let links = pdf_of(&doc).links(0);
    assert!(
        !links.is_empty() && links.iter().all(|(uri, _)| uri == target),
        "{links:?}"
    );
}

#[test]
fn title_author_subject_and_keywords_reach_the_document_information() {
    let title = "Rapport été 2026 – 東京";
    let mut doc = doc_with(&["Body"]);
    doc.set_title(title);
    doc.set_author("Zoë Martin");
    doc.set_subject("Quarterly review");
    doc.set_keywords("revenue, churn, Lyon");
    let pdf = pdf_of(&reopen(&mut doc));
    assert_eq!(pdf.info(b"Title").as_deref(), Some(title));
    assert_eq!(pdf.info(b"Author").as_deref(), Some("Zoë Martin"));
    assert_eq!(pdf.info(b"Subject").as_deref(), Some("Quarterly review"));
    assert_eq!(
        pdf.info(b"Keywords").as_deref(),
        Some("revenue, churn, Lyon")
    );
    assert_eq!(pdf.info(b"Producer").as_deref(), Some("oxoffice"));
    // Viewers show the title, not the file name, in their title bar.
    let preferences = pdf.dict(
        pdf.catalog()
            .get(b"ViewerPreferences")
            .expect("preferences"),
    );
    let display = preferences
        .get(b"DisplayDocTitle")
        .and_then(Object::as_bool);
    assert_eq!(display.ok(), Some(true));
    let xmp = pdf.xmp().expect("tagged output carries XMP metadata");
    let dc_title = format!("<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{title}</rdf:li>");
    assert!(xmp.contains(&dc_title), "{xmp}");
}

// ---- Determinism and other outputs ----

/// How many pixels of `rgb` the 72 DPI image of page 0 holds inside the box
/// of the drawn text `text`, from its baseline to its font size above it.
fn pixels_in_text_box(doc: &Document, text: &str, rgb: [u8; 3]) -> usize {
    let pdf = pdf_of(doc);
    let piece = pdf
        .drawn(0)
        .into_iter()
        .find(|piece| piece.text.contains(text))
        .unwrap_or_else(|| panic!("{text} is drawn"));
    let image = Pixels::decode(&doc.render_page_to_png(0, 72.0).unwrap().expect("page 0"));
    let height = f64::from(image.height);
    let mut count = 0;
    for y in (height - piece.y - piece.size * 0.7) as u32..(height - piece.y) as u32 {
        for x in piece.x as u32..piece.end as u32 {
            let at = ((y * image.width + x) * 4) as usize;
            if image.rgba[at..at + 3] == rgb {
                count += 1;
            }
        }
    }
    count
}

/// Pixels of `rgb` on page 0 between the end of the drawn piece holding
/// `before` and the start of the one holding `after`, on their text band.
fn pixels_between(doc: &Document, before: &str, after: &str, rgb: [u8; 3]) -> usize {
    let drawn = pdf_of(doc).drawn(0);
    let find = |text: &str| {
        drawn
            .iter()
            .find(|piece| piece.text.contains(text))
            .unwrap_or_else(|| panic!("{text} is drawn"))
            .clone()
    };
    let (before, after) = (find(before), find(after));
    let image = Pixels::decode(&doc.render_page_to_png(0, 72.0).unwrap().expect("page 0"));
    let height = f64::from(image.height);
    let mut count = 0;
    for y in (height - before.y - before.size * 0.7) as u32..(height - before.y) as u32 {
        for x in before.end.ceil() as u32..after.x.floor() as u32 {
            let at = ((y * image.width + x) * 4) as usize;
            if image.rgba[at..at + 3] == rgb {
                count += 1;
            }
        }
    }
    count
}

#[test]
fn a_tab_in_a_filled_run_is_filled_across_its_width() {
    // A shaded run, a highlighted one and a positional tab: Word fills the
    // gap a tab leaves with the run's fill, so the band runs unbroken.
    // A stop two inches in leaves a gap of over an inch after each label.
    let stop = r#"<w:pPr><w:tabs><w:tab w:val="left" w:pos="2880"/></w:tabs></w:pPr>"#;
    let doc = doc_with_body(&[
        r#"<w:p>STOP<w:r><w:rPr><w:shd w:val="clear" w:color="auto" w:fill="C6EFCE"/></w:rPr>"#,
        r#"<w:t>Shaded</w:t><w:tab/><w:t>Next</w:t></w:r></w:p>"#,
        r#"<w:p>STOP<w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr>"#,
        r#"<w:t>Marked</w:t><w:tab/><w:t>Then</w:t></w:r></w:p>"#,
        r#"<w:p>STOP<w:r><w:rPr><w:shd w:val="clear" w:color="auto" w:fill="FFC7CE"/></w:rPr>"#,
        r#"<w:t>Placed</w:t><w:ptab w:relativeTo="margin" w:alignment="right" w:leader="none"/>"#,
        r#"<w:t>Right</w:t></w:r></w:p>"#,
        // A tab in a field result takes the result's fill.
        r#"<w:p>STOP<w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
        r#"<w:r><w:instrText xml:space="preserve"> REF source </w:instrText></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r>"#,
        r#"<w:r><w:rPr><w:shd w:val="clear" w:color="auto" w:fill="E7E6E6"/></w:rPr><w:t>old</w:t></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
        r#"<w:p><w:bookmarkStart w:id="1" w:name="source"/><w:r><w:t>Alpha</w:t><w:tab/>"#,
        r#"<w:t>Omega</w:t></w:r><w:bookmarkEnd w:id="1"/></w:p>"#,
    ]
    .concat()
    .replace("STOP", stop));
    assert!(pixels_between(&doc, "Shaded", "Next", [0xC6, 0xEF, 0xCE]) > 100);
    assert!(pixels_between(&doc, "Marked", "Then", [0xFF, 0xFF, 0x00]) > 100);
    assert!(pixels_between(&doc, "Placed", "Right", [0xFF, 0xC7, 0xCE]) > 100);
    assert!(pixels_between(&doc, "Alpha", "Omega", [0xE7, 0xE6, 0xE6]) > 100);
}

#[test]
fn a_filled_tab_still_reaches_a_page_number_aligned_after_it() {
    // The number on a right stop takes its value after the line is laid out,
    // narrower than its stored "10": the tab's fill follows it, with no
    // white gap between the two.
    let fill = r#"<w:rPr><w:shd w:val="clear" w:color="auto" w:fill="C6EFCE"/></w:rPr>"#;
    let doc = doc_with_body(
        &[
            r#"<w:p><w:pPr><w:tabs><w:tab w:val="right" w:pos="5760"/></w:tabs></w:pPr>"#,
            r#"<w:r>FILL<w:t>Folio</w:t><w:tab/></w:r>"#,
            r#"<w:r>FILL<w:fldChar w:fldCharType="begin"/></w:r>"#,
            r#"<w:r>FILL<w:instrText xml:space="preserve"> PAGE </w:instrText></w:r>"#,
            r#"<w:r>FILL<w:fldChar w:fldCharType="separate"/></w:r><w:r>FILL<w:t>10</w:t></w:r>"#,
            r#"<w:r>FILL<w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
        ]
        .concat()
        .replace("FILL", fill),
    );
    assert!(pixels_between(&doc, "Folio", "1", [0xC6, 0xEF, 0xCE]) > 100);
    assert_eq!(pixels_between(&doc, "Folio", "1", [0xFF, 0xFF, 0xFF]), 0);
}

#[test]
fn a_ruby_base_and_its_annotation_paint_their_run_fills() {
    // Each run paints its own fill, and automatic text on a dark fill turns
    // white to stay readable. The model reads a ruby as a paragraph child.
    let doc = doc_with_body(concat!(
        r#"<w:p><w:ruby><w:rubyPr><w:rubyAlign w:val="center"/><w:hps w:val="12"/>"#,
        r#"<w:hpsRaise w:val="22"/><w:hpsBaseText w:val="24"/><w:lid w:val="ja-JP"/></w:rubyPr>"#,
        r#"<w:rt><w:r><w:rPr><w:shd w:val="clear" w:color="auto" w:fill="FFC7CE"/><w:sz w:val="12"/></w:rPr>"#,
        r#"<w:t>Above</w:t></w:r></w:rt>"#,
        r#"<w:rubyBase><w:r><w:rPr><w:shd w:val="clear" w:color="auto" w:fill="1F3864"/><w:sz w:val="24"/></w:rPr>"#,
        r#"<w:t>Ground</w:t></w:r></w:rubyBase></w:ruby></w:p>"#,
    ));
    assert!(pixels_in_text_box(&doc, "Ground", [0x1F, 0x38, 0x64]) > 20);
    assert_eq!(pixels_in_text_box(&doc, "Ground", [0, 0, 0]), 0);
    assert!(pixels_in_text_box(&doc, "Above", [0xFF, 0xC7, 0xCE]) > 5);
}

#[test]
fn a_solid_or_percentage_shading_paints_its_pattern_colour() {
    // A solid pattern paints its foreground colour, a percentage mixes it
    // into the fill: 25 % black over white is (191, 191, 191).
    let doc = doc_with_body(concat!(
        r#"<w:p><w:pPr><w:shd w:val="solid" w:color="C00000" w:fill="FFFFFF"/></w:pPr><w:r><w:t>Paragraph</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:rPr><w:shd w:val="pct25" w:color="000000" w:fill="FFFFFF"/></w:rPr><w:t>Quarter</w:t></w:r></w:p>"#,
        r#"<w:tbl><w:tblPr><w:tblW w:w="5000" w:type="pct"/></w:tblPr><w:tblGrid><w:gridCol w:w="9000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:shd w:val="solid" w:color="00B050" w:fill="auto"/></w:tcPr><w:p><w:r><w:t>Cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
        r#"<w:p><w:r><w:rPr><w:shd w:val="pct12" w:color="000000" w:fill="FFFFFF"/></w:rPr><w:t>Eighth</w:t></w:r></w:p>"#,
        r#"<w:tbl><w:tblPr><w:tblW w:w="5000" w:type="pct"/><w:shd w:val="clear" w:fill="FF00FF"/></w:tblPr><w:tblGrid><w:gridCol w:w="9000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>Table</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
        r#"<w:p/>"#,
        r#"<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="5000" w:type="pct"/><w:shd w:val="clear" w:fill="00FFFF"/></w:tblPr><w:tblGrid><w:gridCol w:w="9000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>Styled</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
        r#"<w:p/>"#,
    ));
    assert!(pixels_in_text_box(&doc, "Paragraph", [0xC0, 0x00, 0x00]) > 20);
    assert!(pixels_in_text_box(&doc, "Quarter", [191, 191, 191]) > 20);
    assert!(pixels_in_text_box(&doc, "Cell", [0x00, 0xB0, 0x50]) > 20);
    // pct12 stands for 12.5 %: 255 * 0.875 is 223.
    assert!(pixels_in_text_box(&doc, "Eighth", [223, 223, 223]) > 20);
    // The table's own shading fills a cell that has none.
    assert!(pixels_in_text_box(&doc, "Table", [0xFF, 0x00, 0xFF]) > 20);
    // So does it under a table style, over the style's own.
    assert!(pixels_in_text_box(&doc, "Styled", [0x00, 0xFF, 0xFF]) > 20);
}

#[test]
fn a_dark_highlight_paints_words_palette() {
    // Word's dark highlights are half intensity, not the CSS colours of the
    // same names (dark blue is 000080, not 00008B), and its greys are
    // 808080 and C0C0C0.
    let run = |value: &str| {
        format!(
            r#"<w:p><w:r><w:rPr><w:highlight w:val="{value}"/></w:rPr><w:t>{value}</w:t></w:r></w:p>"#
        )
    };
    let doc = doc_with_body(&[run("darkBlue"), run("darkGray"), run("lightGray")].concat());
    assert!(pixels_in_text_box(&doc, "darkBlue", [0x00, 0x00, 0x80]) > 20);
    assert!(pixels_in_text_box(&doc, "darkGray", [0x80, 0x80, 0x80]) > 20);
    assert!(pixels_in_text_box(&doc, "lightGray", [0xC0, 0xC0, 0xC0]) > 20);
}

#[test]
fn a_positional_tab_aligns_the_text_after_it_where_word_does() {
    // Letter, one-inch margins (72 and 540); the indented paragraphs have
    // one-inch indents (144 and 468). Positions as Word 16 draws them.
    let tab = |align: &str, relative: &str, leader: &str| {
        format!(
            r#"<w:r><w:ptab w:relativeTo="{relative}" w:alignment="{align}" w:leader="{leader}"/></w:r>"#
        )
    };
    let run = |text: &str| format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#);
    let indented = r#"<w:pPr><w:ind w:left="1440" w:right="1440"/></w:pPr>"#;
    let paragraph =
        |properties: &str, parts: &[String]| format!("<w:p>{properties}{}</w:p>", parts.concat());
    let doc = doc_with_body(
        &[
            paragraph(
                "",
                &[
                    run("Left"),
                    tab("center", "margin", "none"),
                    run("Middle"),
                    tab("right", "margin", "dot"),
                    run("Edge"),
                ],
            ),
            paragraph(
                indented,
                &[
                    run("One"),
                    tab("right", "margin", "none"),
                    run("ClampedRight"),
                ],
            ),
            paragraph(
                indented,
                &[
                    run("Two"),
                    tab("center", "indent", "hyphen"),
                    run("IndentCentre"),
                ],
            ),
            paragraph(
                "",
                &[
                    run("Text that runs well past the left edge"),
                    tab("left", "margin", "none"),
                    run("NextLine"),
                ],
            ),
            // A right-to-left paragraph measures from its start, the right
            // margin: the middle of the margins is the same.
            paragraph(
                r#"<w:pPr><w:bidi/><w:ind w:end="1440"/></w:pPr>"#,
                &[tab("center", "margin", "none"), run("RtlCentre")],
            ),
            paragraph(
                "",
                &[
                    run("A long sentence that runs well beyond the middle of this line"),
                    tab("center", "margin", "none"),
                    run("CentreBelow"),
                ],
            ),
        ]
        .concat(),
    );
    let drawn = pdf_of(&doc).drawn(0);
    let piece = |text: &str| {
        drawn
            .iter()
            .find(|piece| piece.text.contains(text))
            .unwrap_or_else(|| panic!("{text} is drawn: {drawn:?}"))
            .clone()
    };
    let near = |value: f64, expected: f64| (value - expected).abs() < 1.0;
    let middle = piece("Middle");
    assert!(near((middle.x + middle.end) / 2.0, 306.0), "{middle:?}");
    assert!(near(piece("Edge").end, 540.0));
    assert!(
        drawn.iter().any(|piece| piece.text.starts_with("....")),
        "{drawn:?}"
    );
    // A right tab relative to the margin still stops at the right indent.
    assert!(near(piece("ClampedRight").end, 468.0));
    // Relative to the indents: from the left indent to the right margin.
    let centre = piece("IndentCentre");
    assert!(near((centre.x + centre.end) / 2.0, 342.0), "{centre:?}");
    assert!(
        drawn.iter().any(|piece| piece.text.starts_with("----")),
        "{drawn:?}"
    );
    // A tab its line has passed takes the text to the next line, at its stop.
    let next = piece("NextLine");
    assert!(near(next.x, 72.0), "{next:?}");
    assert!(next.y < piece("past").y - 1.0);
    let rtl = piece("RtlCentre");
    assert!(near((rtl.x + rtl.end) / 2.0, 306.0), "{rtl:?}");
    let below = piece("CentreBelow");
    assert!(near((below.x + below.end) / 2.0, 306.0), "{below:?}");
    assert!(below.y < piece("beyond").y - 1.0);
}

#[test]
fn a_picture_wider_than_the_line_after_a_bookmark_start_keeps_its_line() {
    // A bookmark a PAGEREF points at puts a zero-width marker before the
    // picture. The picture is wider than the line, but the marker alone is no
    // cut: the picture stays on the paragraph's first line.
    let top = |bookmarked: bool| {
        let mut doc = Document::new();
        doc.add_picture(
            &png(4, 2, &[[0, 0, 255]; 8]),
            "wide.png",
            Length::inches(8.0),
            Length::inches(1.0),
        );
        let mut package =
            oxoffice_opc::OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
        let part = package.main_document_part().unwrap();
        let mut xml = String::from_utf8(package.get_part(&part).unwrap().to_vec()).unwrap();
        if bookmarked {
            let start = xml.find("<w:r>").unwrap();
            xml.insert_str(start, r#"<w:bookmarkStart w:id="9" w:name="_Ref9"/>"#);
            let end = xml.find("<w:sectPr").unwrap();
            xml.insert_str(
                end,
                concat!(
                    r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
                    r#"<w:r><w:instrText xml:space="preserve"> PAGEREF _Ref9 </w:instrText></w:r>"#,
                    r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r>"#,
                    r#"<w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
                ),
            );
        }
        package.set_part(&part, xml.into_bytes());
        let mut out = Cursor::new(Vec::new());
        package.write_to(&mut out).unwrap();
        let doc = Document::from_bytes(&out.into_inner()).unwrap();
        let layout = doc.layout_deterministic().unwrap();
        let mut top = None;
        oxoffice_layout::walk(&layout.layout.pages[0].elements, &mut |element, _| {
            if let oxoffice_layout::PositionedElement::Image { rect, .. } = element {
                top.get_or_insert(rect.y);
            }
        });
        top.expect("the picture is drawn")
    };
    assert_eq!(top(true), top(false));
}

// ---- Corpus ----

#[test]
fn a_caption_number_is_read_after_its_label() {
    let doc = doc_with_body(concat!(
        r#"<w:p><w:r><w:t xml:space="preserve">Table </w:t></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
        r#"<w:r><w:instrText xml:space="preserve"> SEQ Table \* ARABIC </w:instrText></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
        r#"<w:r><w:t xml:space="preserve">: Notation</w:t></w:r></w:p>"#,
    ));
    let pdf = pdf_of(&doc);
    // The number is drawn where it belongs on the line, after the label.
    let drawn = pdf.drawn(0);
    let label = drawn.iter().find(|piece| piece.text == "Table ").unwrap();
    let number = drawn.iter().find(|piece| piece.text == "1").unwrap();
    assert!(number.x >= label.end - 0.01, "{drawn:?}");
    let elements = pdf.structure();
    let paragraph = elements
        .iter()
        .position(|element| element.0 == "P")
        .unwrap();
    let read = tagged_text(&pdf, &elements, paragraph);
    assert_eq!(
        read, "Table 1: Notation",
        "the caption reads {read:?} in the tagged order"
    );
}

#[test]
fn a_caption_number_drawn_from_its_stored_result_is_read_after_its_label() {
    // A SEQ whose format the layout cannot apply keeps its stored result,
    // drawn from the field's own runs.
    let doc = doc_with_body(concat!(
        r#"<w:p><w:r><w:t xml:space="preserve">Table </w:t></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
        r#"<w:r><w:instrText xml:space="preserve"> SEQ Table \* Bogus </w:instrText></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>7</w:t></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
        r#"<w:r><w:t xml:space="preserve">: Notation</w:t></w:r></w:p>"#,
    ));
    let pdf = pdf_of(&doc);
    let elements = pdf.structure();
    let paragraph = elements
        .iter()
        .position(|element| element.0 == "P")
        .unwrap();
    let read = tagged_text(&pdf, &elements, paragraph);
    assert_eq!(read, "Table 7: Notation", "the caption reads {read:?}");
}

#[test]
fn a_hyperlink_wrapped_over_two_lines_is_one_tagged_link_holding_its_text() {
    let text = "the quarterly budget review with every regional figure, the forecast \
                for next year and the notes of the finance committee";
    let mut doc = Document::new();
    let relationship = doc.add_hyperlink_relationship("https://example.com/budget");
    let mut paragraph = doc.add_paragraph("Read ");
    paragraph.add_hyperlink(text, &relationship);
    paragraph.add_run(" before the meeting.");
    let pdf = pdf_of(&reopen(&mut doc));
    let links: Vec<Element> = pdf
        .structure()
        .into_iter()
        .filter(|(role, ..)| role == "Link")
        .collect();
    assert_eq!(links.len(), 1, "one link element for the whole hyperlink");
    let annotations: Vec<String> = pdf
        .page_ids()
        .into_iter()
        .take(1)
        .flat_map(|page| {
            let page = pdf.doc.get_dictionary(page).expect("page");
            let annots = pdf.resolve(page.get(b"Annots").expect("annotations"));
            annots.as_array().expect("an array").clone()
        })
        .map(|annotation| {
            let annotation = pdf.resolve(&annotation).as_dict().expect("annotation");
            let contents = annotation.get(b"Contents").expect("contents");
            lopdf::decode_text_string(contents).expect("text")
        })
        .collect();
    assert!(annotations.len() >= 2, "{annotations:?}");
    assert!(
        links[0].3.len() >= 2,
        "the text of both lines is in the link"
    );
    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    for contents in annotations {
        assert_eq!(words(&contents), words(text));
    }
}

#[test]
fn a_colour_value_that_is_not_hex_digits_paints_nothing_and_never_stops_the_render() {
    // A shading or a text colour read from the file unchecked, with a
    // character of more than one byte where a digit belongs.
    let doc = doc_with_body(concat!(
        r#"<w:p><w:r><w:rPr><w:shd w:val="clear" w:fill="Aé0000"/></w:rPr><w:t>Fill</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:rPr><w:color w:val="Aé0000"/></w:rPr><w:t>Colour</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:rPr><w:shd w:val="pct25" w:color="00FF00;x" w:fill="FF0000"/></w:rPr><w:t>Pattern</w:t></w:r></w:p>"#,
    ));
    // The page stays white behind the fill that is not a colour.
    assert_eq!(pixels_in_text_box(&doc, "Fill", [0xA0, 0x00, 0x00]), 0);
    assert!(pixels_in_text_box(&doc, "Fill", [0xFF, 0xFF, 0xFF]) > 20);
    // A foreground that is not a colour is automatic: black under a
    // pattern, so 25 % of it over red is BF0000 (not BF4000, a quarter of
    // the green the value starts with).
    assert!(pixels_in_text_box(&doc, "Pattern", [0xBF, 0x00, 0x00]) > 20);
    let html = doc.to_html_fragment();
    assert!(!html.contains("background-color:#A0"), "{html}");
}

#[test]
fn a_field_result_after_a_page_referenced_bookmark_is_read_in_place() {
    // A bookmark a PAGEREF points at records where it starts; the field
    // result right after that start is read after the text before it.
    let doc = doc_with_body(concat!(
        r#"<w:p><w:bookmarkStart w:id="1" w:name="source"/><w:r><w:t>Alpha</w:t></w:r>"#,
        r#"<w:bookmarkEnd w:id="1"/></w:p>"#,
        r#"<w:p><w:r><w:t xml:space="preserve">See </w:t></w:r>"#,
        r#"<w:bookmarkStart w:id="2" w:name="_Ref2"/>"#,
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
        r#"<w:r><w:instrText xml:space="preserve"> REF source </w:instrText></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>old</w:t></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="end"/></w:r><w:bookmarkEnd w:id="2"/>"#,
        r#"<w:r><w:t xml:space="preserve"> here</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
        r#"<w:r><w:instrText xml:space="preserve"> PAGEREF _Ref2 </w:instrText></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r>"#,
        r#"<w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
    ));
    let pdf = pdf_of(&doc);
    let elements = pdf.structure();
    let paragraph = elements
        .iter()
        .enumerate()
        .filter(|(_, element)| element.0 == "P")
        .nth(1)
        .unwrap()
        .0;
    let read = tagged_text(&pdf, &elements, paragraph);
    assert_eq!(read, "See Alpha here", "the paragraph reads {read:?}");
}

#[test]
fn a_link_lands_on_the_page_where_its_bookmark_starts_inside_a_paragraph() {
    let doc = doc_with_body(concat!(
        r#"<w:p><w:hyperlink w:anchor="results"><w:r><w:t>Go to the results</w:t></w:r></w:hyperlink></w:p>"#,
        r#"<w:p><w:r><w:t>The method comes first.</w:t></w:r><w:r><w:br w:type="page"/></w:r>"#,
        r#"<w:bookmarkStart w:id="0" w:name="results"/><w:r><w:t>Results come next.</w:t></w:r>"#,
        r#"<w:bookmarkEnd w:id="0"/></w:p>"#,
    ));
    let pdf = pdf_of(&doc);
    let results = page_with(&pdf, "Results come next.");
    assert_eq!(results, 1);
    let links = pdf.internal_links(0);
    assert!(!links.is_empty());
    let line = line_of(&pdf, results, "Results come next.");
    for (page, top, _) in &links {
        assert_eq!(*page, results, "not the page where the paragraph starts");
        assert!(
            *top > line.y && *top < line.y + 30.0,
            "the destination {top} is the top of the bookmark's line at {}",
            line.y
        );
    }
}

// A list marker named by a theme font is drawn in the theme's font: its
// level's run properties name `majorHAnsi` and nothing else.
#[test]
fn a_list_marker_with_a_theme_font_is_drawn_in_the_theme_font() {
    let mut doc = Document::new();
    doc.set_default_font_name_value(Some("Times New Roman"))
        .unwrap();
    let marker = CT_RPr {
        font_ascii_theme: Some("majorHAnsi".to_owned()),
        font_hansi_theme: Some("majorHAnsi".to_owned()),
        ..Default::default()
    };
    let list = doc.add_list_definition(&[ListLevel::bullet()
        .level_text("Q")
        .marker_properties(marker)]);
    doc.add_paragraph("Listed").set_numbering(list, 0);
    let pdf = pdf_of(&doc);
    let fonts: Vec<String> = pdf
        .embedded_fonts()
        .into_iter()
        .map(|font| font.0)
        .collect();
    // The body stays in the default font the document names.
    assert_eq!(fonts, ["Carlito", "LiberationSerif"]);
}

// A run of 160 000 spaces took over a minute to lay out (cost grew with the
// square of the run: each glyph cluster was found by a scan of the ones before
// it) and now takes well under a second. The bound is 100 times what the run
// takes in a debug-assertion build, so a load spike does not trip it and a
// return of the square does.
#[test]
fn a_long_run_of_spaces_lays_out_in_linear_time() {
    let mut doc = Document::new();
    doc.add_paragraph(&" ".repeat(160_000));
    let started = std::time::Instant::now();
    let pdf = doc.to_pdf_deterministic().unwrap();
    let elapsed = started.elapsed();
    assert!(!pdf.is_empty());
    assert!(elapsed.as_secs() < 20, "{elapsed:?} for 160 000 spaces");
}

// A font that is not installed is drawn by the bundled face that has its
// metrics when there is one (Helvetica, Courier), and else by the face of the
// class the font table gives it: serif for `w:family` roman, sans for swiss,
// fixed pitch for `w:pitch` fixed. Arial Narrow is Liberation Sans scaled to
// 82 % of its width.
#[test]
fn a_missing_font_falls_back_to_a_face_of_its_class() {
    use oxoffice_docx::FontDefinition;
    // (font, its font table record, the face that draws it, its name in the note)
    let cases = [
        ("Helvetica", None, "LiberationSans", "Liberation Sans"),
        (
            "Arial Narrow",
            None,
            "LiberationSansNarrow",
            "Liberation Sans Narrow",
        ),
        ("Courier", None, "LiberationMono", "Liberation Mono"),
        (
            "Bookman Old Style",
            Some(FontDefinition::new("Bookman Old Style").with_family("roman")),
            "LiberationSerif",
            "Liberation Serif",
        ),
        (
            "Gill Sans MT",
            Some(FontDefinition::new("Gill Sans MT").with_family("swiss")),
            "LiberationSans",
            "Liberation Sans",
        ),
        (
            "Fixedsys Excelsior",
            Some(FontDefinition::new("Fixedsys Excelsior").with_pitch("fixed")),
            "LiberationMono",
            "Liberation Mono",
        ),
        ("Nowhere Sans", None, "Carlito", "Carlito"),
    ];
    for (font, record, face, name) in cases {
        let mut doc = Document::new();
        if let Some(record) = record {
            doc.set_font(record).unwrap();
        }
        doc.add_paragraph("Text").add_run(" more").font(font);
        let doc = reopen(&mut doc);
        let (bytes, diagnostics) = doc
            .to_pdf_with_diagnostics(&[], RenderOptions::default())
            .unwrap();
        let fonts: Vec<String> = Pdf::read(&bytes)
            .embedded_fonts()
            .into_iter()
            .map(|f| f.0)
            .collect();
        assert!(fonts.iter().any(|f| f == face), "{font}: {fonts:?}");
        let note = format!("Font '{font}' substituted: selected '{name}'");
        assert!(
            diagnostics.iter().any(|d| d.message.starts_with(&note)),
            "{font}: {diagnostics:?}"
        );
    }
}

mod system {
    use super::*;

    // Word writes a w:rPr in every math run and an m:ctrlPr in every
    // construct's properties or at the end of an argument: the equation is drawn
    // whole, with no diagnostic, and a `∼` has a glyph with the bundled fonts.
    #[test]
    fn an_equation_with_the_run_formatting_word_writes_is_drawn_whole() {
        let cambria = r#"<w:rPr><w:rFonts w:ascii="Cambria Math" w:hAnsi="Cambria Math"/></w:rPr>"#;
        let body = format!(
            r#"<w:p><m:oMathPara xmlns:m="{MATH}"><m:oMath><m:sSub><m:sSubPr><m:ctrlPr>{cambria}</m:ctrlPr></m:sSubPr><m:e><m:r>{cambria}<m:t>y</m:t></m:r><m:ctrlPr>{cambria}</m:ctrlPr></m:e><m:sub><m:r>{cambria}<m:t>i</m:t></m:r></m:sub></m:sSub><m:r>{cambria}<m:t>∼⊤</m:t></m:r></m:oMath></m:oMathPara></w:p>"#
        );
        let doc = doc_with_body(&body);
        let (_, diagnostics) = laid_out_runs(&doc);
        assert!(
            diagnostics
                .iter()
                .all(|message| !message.contains("OfficeMath")),
            "{diagnostics:?}"
        );
        let pdf = pdf_of(&doc);
        let drawn = pdf.drawn(0);
        assert!(
            drawn.iter().any(|piece| piece.text.contains('∼')),
            "{drawn:#?}"
        );
        assert!(drawn.iter().all(|piece| piece.notdef == 0), "{drawn:#?}");
    }

    #[test]
    fn the_same_document_converts_to_the_same_bytes() {
        let build = || {
            let mut doc = Document::new();
            doc.set_title("Same bytes");
            doc.add_paragraph("Heading").style("Heading1");
            doc.add_paragraph("Plain and ").add_run("bold").bold(true);
            doc.add_table(2, 2).cell(1, 1).unwrap().set_text("cell");
            let dot = png(1, 1, &[[9, 9, 9]]);
            doc.add_picture(&dot, "dot.png", Length::inches(0.5), Length::inches(0.5));
            doc
        };
        // Two documents built apart, and the next session's copy.
        let first = build().to_pdf_deterministic().unwrap();
        assert!(
            first == build().to_pdf_deterministic().unwrap(),
            "two builds convert differently"
        );
        let mut doc = build();
        let reopened = reopen(&mut doc).to_pdf_deterministic().unwrap();
        assert!(first == reopened, "a reopened copy converts differently");
        let archived = doc.to_pdfa_deterministic(PdfConformance::PdfA2b).unwrap();
        let again = build()
            .to_pdfa_deterministic(PdfConformance::PdfA2b)
            .unwrap();
        assert!(archived == again, "two PDF/A builds differ");

        // to_pdf repeats itself on one machine too, and save_pdf writes its bytes.
        let plain = doc.to_pdf().unwrap();
        assert!(
            plain == build().to_pdf().unwrap(),
            "two builds convert differently through to_pdf"
        );
        let name = format!("oxoffice-docx-pdf-{}.pdf", std::process::id());
        let path = std::env::temp_dir().join(name);
        doc.save_pdf(&path).unwrap();
        let saved = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(saved == plain, "save_pdf wrote other bytes");
    }
}

/// A text box that keeps its sequence numbers is bound to the source it was
/// read from, whether its paragraph is in the body or in a content control,
/// so a document that needs the sequence inventory (a table of contents) says
/// nothing about the box and the box draws its text.
#[test]
fn a_text_box_of_a_document_with_a_table_of_contents_is_bound_to_its_source() {
    let run = |text: &str| format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#);
    let anchored = |id: u32, text: &str| {
        format!(
            concat!(
                r#"<w:r><w:drawing><wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" "#,
                r#"relativeHeight="1" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1" "#,
                r#"xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" "#,
                r#"xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">"#,
                r#"<wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="column"><wp:posOffset>2000000</wp:posOffset></wp:positionH>"#,
                r#"<wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV>"#,
                r#"<wp:extent cx="1828800" cy="914400"/><wp:wrapSquare wrapText="bothSides"/>"#,
                r#"<wp:docPr id="{id}" name="Text Box {id}"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">"#,
                r#"<a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp>"#,
                r#"<wps:cNvSpPr txBox="1"/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="914400"/></a:xfrm>"#,
                r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></wps:spPr><wps:txbx><w:txbxContent>"#,
                r#"<w:p>{text}</w:p></w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic>"#,
                r#"</wp:anchor></w:drawing></w:r>"#,
            ),
            id = id,
            text = text
        )
    };
    let field = |instruction: &str, result: &str| {
        format!(
            r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> {instruction} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{}<w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
            run(result)
        )
    };
    let toc = format!(
        r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-3" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{}</w:p><w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
        run("entry")
    );
    let boxed = anchored(1, &run("in the body box"));
    let in_control = anchored(2, &(run("in the control box ") + &field("SEQ Figure", "1")));
    let body = format!(
        r#"{toc}<w:p>{}{boxed}</w:p><w:sdt><w:sdtPr><w:alias w:val="c"/></w:sdtPr><w:sdtContent><w:p>{}{in_control}</w:p></w:sdtContent></w:sdt>"#,
        run("body "),
        run("control "),
    );
    let (runs, diagnostics) = laid_out_runs(&doc_with_body(&body));
    assert!(
        !diagnostics
            .iter()
            .any(|message| message.contains("text-box")),
        "{diagnostics:?}"
    );
    let text: String = runs.iter().map(|(text, ..)| text.as_str()).collect();
    assert!(text.contains("in the body box"), "{text}");
    assert!(text.contains("in the control box"), "{text}");
}
