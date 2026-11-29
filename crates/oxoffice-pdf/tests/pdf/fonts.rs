//! Embedded fonts: a font program is declared as the kind of outlines it
//! holds, TrueType or CFF; a face without outlines is left out.

use std::sync::Arc;

use lopdf::Dictionary;
use oxoffice_layout::{
    Color, FontData, FontId, GlyphRun, LayoutResult, PageFrame, Point, PositionedElement,
};
use oxoffice_pdf::{PdfConformance, PdfError, PdfOptions};

use crate::support::{PAGE_HEIGHT, PAGE_WIDTH, Pdf, layout, run};

/// A subset of Noto Sans CJK SC with CFF outlines (`OTTO`), test data of the
/// system fallback.
const CFF_FONT: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../oxoffice-layout/tests/fixtures/OxofficeNamedTest.otf"
));
const CFF: FontId = FontId(2);

/// A run of `text` in the CFF font.
fn cff_run(text: &str, origin: Point) -> PositionedElement {
    let face = ttf_parser::Face::parse(CFF_FONT, 0).unwrap();
    let size = 12.0;
    let scale = size / f64::from(face.units_per_em());
    let glyph_ids: Vec<u16> = text
        .chars()
        .map(|ch| face.glyph_index(ch).expect("the subset covers the text").0)
        .collect();
    let advances = glyph_ids
        .iter()
        .map(|glyph| {
            f64::from(
                face.glyph_hor_advance(ttf_parser::GlyphId(*glyph))
                    .unwrap_or(0),
            ) * scale
        })
        .collect();
    PositionedElement::Text(GlyphRun {
        origin,
        font_id: CFF,
        font_size: size,
        glyph_ids,
        advances,
        text: text.to_owned(),
        source: None,
        color: Color::BLACK,
        bold: false,
        italic: false,
        field_kind: None,
        field_source: None,
        note: None,
        note_reference_source: None,
        tab_aligned: None,
    })
}

/// A page drawing a run in Liberation Sans and one in the CFF font.
fn both_fonts() -> LayoutResult {
    let base = layout(vec![Vec::new()]);
    let mut fonts = base.fonts.clone();
    fonts.push(FontData {
        id: CFF,
        family: "Oxoffice Named Test".to_owned(),
        data: Arc::from(CFF_FONT),
        face_index: 0,
        bold: false,
        italic: false,
        variations: Vec::new(),
        synthetic_bold: false,
        synthetic_italic: false,
    });
    let page = PageFrame::new(
        1,
        PAGE_WIDTH,
        PAGE_HEIGHT,
        vec![
            run("Liberation", Point { x: 72.0, y: 100.0 }, 12.0),
            cff_run("猫犬Abc", Point { x: 72.0, y: 130.0 }),
        ],
    );
    LayoutResult::new(vec![Arc::new(page)], fonts, None, Vec::new())
}

/// The descendant CID font of each Type0 font of the first page, by the
/// family its base font names.
fn cid_fonts(read: &Pdf) -> Vec<(String, &Dictionary)> {
    let page = read
        .doc
        .get_object(read.page_ids()[0])
        .unwrap()
        .as_dict()
        .unwrap();
    let fonts = read.dict(read.dict(page, b"Resources"), b"Font");
    fonts
        .iter()
        .map(|(_, font)| {
            let font = read.resolve(font).as_dict().unwrap();
            let descendant = read
                .resolve(&font.get(b"DescendantFonts").unwrap().as_array().unwrap()[0])
                .as_dict()
                .unwrap();
            let name = descendant.get(b"BaseFont").unwrap().as_name().unwrap();
            (String::from_utf8_lossy(name).into_owned(), descendant)
        })
        .collect()
}

#[test]
fn a_cff_font_is_embedded_as_a_cff_program_and_a_truetype_font_as_truetype() {
    let read = Pdf::read(&oxoffice_pdf::render_to_pdf(&both_fonts()));
    let fonts = cid_fonts(&read);
    assert_eq!(fonts.len(), 2);
    for (name, cid) in fonts {
        let descriptor = read.dict(cid, b"FontDescriptor");
        let subtype = cid.get(b"Subtype").unwrap().as_name().unwrap();
        if name.contains("Oxoffice") {
            assert_eq!(subtype, b"CIDFontType0", "{name}");
            assert!(
                cid.get(b"CIDToGIDMap").is_err(),
                "{name}: CIDs address glyphs"
            );
            assert!(descriptor.get(b"FontFile2").is_err(), "{name}");
            let file = descriptor.get(b"FontFile3").expect("a CFF program");
            let stream = read.resolve(file).as_stream().unwrap();
            assert_eq!(
                stream.dict.get(b"Subtype").unwrap().as_name().unwrap(),
                b"CIDFontType0C"
            );
            // A bare CFF table: version 1.0 and its header size, not an
            // OpenType font.
            let program = read.stream(file);
            assert_eq!(program[..3], [1, 0, 4], "{name}");
            // CID-keyed: its Top DICT opens with the ROS operator (12 30),
            // so the CIDs the content stream shows address its glyphs.
            assert!(
                top_dict(&program).windows(2).any(|op| op == [12, 30]),
                "{name}"
            );
        } else {
            assert_eq!(subtype, b"CIDFontType2", "{name}");
            assert!(cid.get(b"CIDToGIDMap").is_ok(), "{name}");
            assert!(descriptor.get(b"FontFile3").is_err(), "{name}");
            let program = read.stream(descriptor.get(b"FontFile2").unwrap());
            assert_eq!(program[..4], [0, 1, 0, 0], "{name}: a TrueType font");
        }
    }
}

/// The Top DICT of a CFF program: the one entry of its Top DICT INDEX,
/// after its header and its Name INDEX.
fn top_dict(cff: &[u8]) -> &[u8] {
    // An INDEX: a count, an offset size, count + 1 offsets, then the data.
    let index = |at: usize| -> (usize, usize, usize) {
        let count = usize::from(u16::from_be_bytes([cff[at], cff[at + 1]]));
        let size = usize::from(cff[at + 2]);
        let offset = |i: usize| {
            cff[at + 3 + i * size..at + 3 + (i + 1) * size]
                .iter()
                .fold(0usize, |value, byte| value << 8 | usize::from(*byte))
        };
        let data = at + 3 + (count + 1) * size - 1;
        (data + offset(0), data + offset(1), data + offset(count))
    };
    let header = usize::from(cff[2]);
    let (_, _, names_end) = index(header);
    let (start, end, _) = index(names_end);
    &cff[start..end]
}

/// A colour bitmap face (`CBDT`/`CBLC`, no outlines), test data of the
/// system fallback: it has a picture for U+1F4DD and nothing to embed.
const BITMAP_FONT: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../oxoffice-layout/tests/fixtures/OxofficeColourEmojiTest.ttf"
));

/// A page drawing a run in Liberation Sans and the memo emoji in the bitmap face.
fn bitmap_face_layout() -> LayoutResult {
    let base = layout(vec![Vec::new()]);
    let mut fonts = base.fonts.clone();
    let bitmap = FontId(3);
    fonts.push(FontData {
        id: bitmap,
        family: "Oxoffice Colour Emoji Test".to_owned(),
        data: Arc::from(BITMAP_FONT),
        face_index: 0,
        bold: false,
        italic: false,
        variations: Vec::new(),
        synthetic_bold: false,
        synthetic_italic: false,
    });
    let face = ttf_parser::Face::parse(BITMAP_FONT, 0).unwrap();
    let emoji = PositionedElement::Text(GlyphRun {
        font_id: bitmap,
        glyph_ids: vec![face.glyph_index('\u{1F4DD}').unwrap().0],
        advances: vec![12.0],
        text: "\u{1F4DD}".to_owned(),
        ..match run("x", Point { x: 130.0, y: 100.0 }, 12.0) {
            PositionedElement::Text(run) => run,
            _ => unreachable!(),
        }
    });
    let page = PageFrame::new(
        1,
        PAGE_WIDTH,
        PAGE_HEIGHT,
        vec![run("Liberation", Point { x: 72.0, y: 100.0 }, 12.0), emoji],
    );
    LayoutResult::new(vec![Arc::new(page)], fonts, None, Vec::new())
}

#[test]
fn a_colour_bitmap_face_is_left_out_of_a_pdf_and_refused_by_an_archival_one() {
    let layout = bitmap_face_layout();

    for bytes in [
        oxoffice_pdf::render_to_pdf(&layout),
        oxoffice_pdf::render_to_pdf_checked(&layout).expect("the PDF is written"),
    ] {
        let read = Pdf::read(&bytes);
        let fonts = cid_fonts(&read);
        assert_eq!(fonts.len(), 1, "only the face with outlines is embedded");
        assert!(fonts[0].0.contains("LiberationSans"), "{}", fonts[0].0);
        assert_eq!(read.drawn_text(&read.page_content(0)), "Liberation");
    }

    assert_eq!(
        oxoffice_pdf::render_to_pdf_with_options(&layout, PdfOptions::new(PdfConformance::PdfA2b)),
        Err(PdfError::MissingEmbeddedFont { font_id: 3 })
    );
}
