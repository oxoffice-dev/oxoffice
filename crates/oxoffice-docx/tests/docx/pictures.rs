//! Pictures and other drawings: inserting a picture inline or floating (size,
//! alt text, crop, position) in the body, a table cell, a header or a footer;
//! reading pictures back, replacing, resizing and removing them; charts and
//! their legend; watermarks; text boxes and background images; the media
//! parts and relationships of the saved package; and the pictures, shapes and
//! charts of the corpus files.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use oxoffice_docx::{
    ChartData, ChartKind, ContentControlTypePayload, Document, DrawingHorizontalAlignment,
    DrawingHorizontalRelativeFrom, DrawingVerticalAlignment, DrawingVerticalRelativeFrom,
    DrawingWrap, Error, HdrFtrType, HeaderFooterKind, ImageWatermarkOptions, LegendPosition,
    LegendSettings, Length, PictureAnchor, PictureCrop, PictureOccurrence, PictureOptions,
    RevisionKind, RunItemRef, StoryId, StoryItemKind, StoryKind, StoryRunPosition,
    TextBoxDirection, TextBoxOptions, TextWatermarkOptions,
};
use oxoffice_opc::{OpcPackage, Relationship};

use crate::support::{doc_with, doc_with_body, reopen, texts};

const EMU_PER_INCH: i64 = 914_400;
const IMAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";
const CHART: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart";

// ---- Builders ----

/// The CRC-32 a PNG chunk ends with, over its type and data.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// A valid grey PNG of `width` by `height` pixels that declares no
/// resolution. `grey` is the pixel value, so pictures built with different
/// values differ in their bytes.
fn png(width: u32, height: u32, grey: u8) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
        out.extend(u32::try_from(data.len()).unwrap().to_be_bytes());
        let start = out.len();
        out.extend(kind);
        out.extend(data);
        let crc = crc32(&out[start..]);
        out.extend(crc.to_be_bytes());
    }
    let mut header = Vec::new();
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    // 8-bit greyscale, deflate, no filter method, no interlace.
    header.extend([8, 0, 0, 0, 0]);
    let mut rows = Vec::new();
    for _ in 0..height {
        rows.push(0);
        rows.extend(std::iter::repeat_n(grey, width as usize));
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &header);
    chunk(
        &mut out,
        b"IDAT",
        &miniz_oxide::deflate::compress_to_vec_zlib(&rows, 6),
    );
    chunk(&mut out, b"IEND", &[]);
    out
}

/// A JPEG of `width` by `height` pixels at `dpi` dots per inch, as far as a
/// reader measures it: a JFIF density, then a baseline frame header.
fn jpeg(width: u16, height: u16, dpi: u16) -> Vec<u8> {
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
    out.extend(b"JFIF\0");
    // Version 1.1, density in dots per inch.
    out.extend([1, 1, 1]);
    out.extend(dpi.to_be_bytes());
    out.extend(dpi.to_be_bytes());
    out.extend([0, 0]);
    // Baseline frame: 8 bits, height, width, one component.
    out.extend([0xFF, 0xC0, 0x00, 0x0B, 8]);
    out.extend(height.to_be_bytes());
    out.extend(width.to_be_bytes());
    out.extend([1, 1, 0x11, 0]);
    out.extend([0xFF, 0xD9]);
    out
}

/// The body story of a document.
fn body(doc: &Document) -> StoryId {
    doc.stories()
        .unwrap()
        .into_iter()
        .find(|story| story.kind() == StoryKind::Body)
        .expect("a body story")
}

/// The default header of the first section.
fn header_story(doc: &Document) -> StoryId {
    doc.section_story(0, HeaderFooterKind::Header, HdrFtrType::Default)
        .unwrap()
        .expect("a default header")
        .story()
        .clone()
}

/// The texts of the paragraphs of a story, in order: a picture paragraph
/// reads as an empty line.
fn story_lines(doc: &Document, story: &StoryId) -> Vec<String> {
    doc.story_items(story)
        .unwrap()
        .iter()
        .filter(|item| item.kind() == StoryItemKind::Paragraph)
        .map(|item| item.text().unwrap().unwrap_or_default())
        .collect()
}

/// The pictures of the headers, in order.
fn header_pictures(doc: &Document) -> Vec<PictureOccurrence> {
    doc.pictures()
        .unwrap()
        .into_iter()
        .filter(|picture| picture.location.story().kind() == StoryKind::Header)
        .collect()
}

/// Picture options with only a size.
fn sized(width: Length, height: Length) -> PictureOptions {
    PictureOptions {
        width,
        height,
        crop: None,
        anchor: None,
        name: None,
        description: None,
        title: None,
        decorative: false,
    }
}

/// A floating placement at the top left of the column, in front of the
/// text, with no wrapping and no distances.
fn floating() -> PictureAnchor {
    PictureAnchor {
        horizontal_relative_from: DrawingHorizontalRelativeFrom::Column,
        horizontal_offset: Length::emu(0),
        horizontal_alignment: None,
        vertical_relative_from: DrawingVerticalRelativeFrom::Paragraph,
        vertical_offset: Length::emu(0),
        vertical_alignment: None,
        wrap: DrawingWrap::None,
        distance_top: Length::emu(0),
        distance_bottom: Length::emu(0),
        distance_left: Length::emu(0),
        distance_right: Length::emu(0),
        relative_height: 1,
        behind_text: false,
    }
}

/// What the runs of body paragraph `index` show, in order: each text, and
/// each drawing as `[kind inline|floating width x height]` in EMU.
fn shown(doc: &Document, index: usize) -> Vec<String> {
    let paragraph = doc.paragraph(index).expect("paragraph exists");
    let mut out = Vec::new();
    for run in paragraph.runs() {
        for item in run.items() {
            match item {
                RunItemRef::Text(text) => out.push(text.to_owned()),
                RunItemRef::Drawing(drawing) => out.push(format!(
                    "[{:?} {} {}x{}]",
                    drawing.kind(),
                    if drawing.is_inline() {
                        "inline"
                    } else {
                        "floating"
                    },
                    drawing.width().map_or(0, |width| width.to_emu()),
                    drawing.height().map_or(0, |height| height.to_emu()),
                )),
                _ => {}
            }
        }
    }
    out
}

/// The root of a raw header or footer part (`w:hdr` or `w:ftr`) holding
/// `children`, with the namespaces a picture paragraph needs.
fn raw_story(root: &str, children: &str) -> Vec<u8> {
    format!(
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
            r#"<w:{root} xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#,
            r#" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#,
            r#" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing""#,
            r#" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#,
            r#" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture">"#,
            "{children}</w:{root}>"
        ),
        root = root,
        children = children
    )
    .into_bytes()
}

/// Where the linked picture of `doc_with_linked_picture` points, as Word
/// writes a picture inserted with "Link to File".
const LINKED_ADDRESS: &str = "file:///C:/Images/logo.png";

/// A document whose first paragraph reads "Logos: ", then shows a one-inch
/// picture linked to `LINKED_ADDRESS` (no media part), then reads " end".
fn doc_with_linked_picture() -> Document {
    let doc = doc_with_body(concat!(
        r#"<w:p><w:r><w:t xml:space="preserve">Logos: </w:t></w:r><w:r><w:drawing>"#,
        r#"<wp:inline xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing""#,
        r#" distT="0" distB="0" distL="0" distR="0"><wp:extent cx="914400" cy="914400"/>"#,
        r#"<wp:docPr id="1" name="Linked logo"/>"#,
        r#"<a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">"#,
        r#"<a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture">"#,
        r#"<pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture">"#,
        r#"<pic:nvPicPr><pic:cNvPr id="1" name="logo.png"/><pic:cNvPicPr/></pic:nvPicPr>"#,
        r#"<pic:blipFill><a:blip xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#,
        r#" r:link="rIdLinked"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>"#,
        r#"<pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="914400"/></a:xfrm>"#,
        r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic>"#,
        r#"</a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#,
        r#"<w:r><w:t xml:space="preserve"> end</w:t></w:r></w:p>"#
    ))
    .to_bytes()
    .expect("document saves");
    let mut package = OpcPackage::from_reader(Cursor::new(doc)).expect("package opens");
    package
        .get_or_create_part_rels("/word/document.xml")
        .items
        .push(Relationship {
            id: "rIdLinked".into(),
            rel_type: IMAGE.into(),
            target: LINKED_ADDRESS.into(),
            target_mode: Some("External".into()),
        });
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).expect("package writes");
    Document::from_bytes(&out.into_inner()).expect("document with a linked picture opens")
}

/// The values of one attribute in XML, in document order: `values(xml, "r:embed")`.
fn values<'a>(xml: &'a str, attribute: &str) -> Vec<&'a str> {
    let pattern = format!(" {attribute}=\"");
    xml.split(&pattern)
        .skip(1)
        .map(|tail| tail.split('"').next().expect("a closed attribute value"))
        .collect()
}

/// The first `name` element of XML, from its start tag to its end tag.
/// `v:shape` is not `v:shapetype`.
fn element<'a>(xml: &'a str, name: &str) -> &'a str {
    let open = format!("<{name}");
    let start = xml
        .match_indices(&open)
        .map(|(at, _)| at)
        .find(|at| matches!(xml.as_bytes()[at + open.len()], b' ' | b'>' | b'/'))
        .unwrap_or_else(|| panic!("no <{name}> in {xml}"));
    let end_tag = format!("</{name}>");
    let end = start
        + xml[start..]
            .find(&end_tag)
            .unwrap_or_else(|| panic!("<{name}> is not closed"))
        + end_tag.len();
    &xml[start..end]
}

/// Every ZIP entry of a package, by name, as stored.
fn zip_entries(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).expect("package is a ZIP");
    (0..zip.len())
        .map(|index| {
            let mut entry = zip.by_index(index).expect("ZIP entry reads");
            let mut data = Vec::new();
            entry.read_to_end(&mut data).expect("ZIP entry inflates");
            (entry.name().expect("ZIP entry name").into_owned(), data)
        })
        .collect()
}

/// A saved document as the next reader sees it: every ZIP entry as stored,
/// and the relationships and content types the package layer reads from
/// them.
struct Saved {
    entries: BTreeMap<String, Vec<u8>>,
    package: OpcPackage,
}

impl Saved {
    fn of(doc: &mut Document) -> Self {
        Self::read(&doc.to_bytes().expect("document saves"))
    }

    fn read(bytes: &[u8]) -> Self {
        Self {
            entries: zip_entries(bytes),
            package: OpcPackage::from_reader(Cursor::new(bytes)).expect("package opens"),
        }
    }

    /// The bytes of a part, named with or without its leading slash.
    fn part(&self, name: &str) -> Option<&[u8]> {
        self.entries
            .get(name.trim_start_matches('/'))
            .map(Vec::as_slice)
    }

    fn xml(&self, name: &str) -> String {
        let bytes = self
            .part(name)
            .unwrap_or_else(|| panic!("{name} is not saved"));
        String::from_utf8(bytes.to_vec()).expect("XML part is UTF-8")
    }

    /// The media entries, by name.
    fn media(&self) -> BTreeMap<&str, &[u8]> {
        self.entries
            .iter()
            .filter(|(name, _)| name.starts_with("word/media/"))
            .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
            .collect()
    }

    fn content_type(&self, part: &str) -> Option<&str> {
        let part = format!("/{}", part.trim_start_matches('/'));
        self.package.content_types.content_type_for(&part)
    }

    /// The relationships of one type a part owns: id to target part name.
    fn relationships(&self, owner: &str, kind: &str) -> BTreeMap<String, String> {
        let owner = format!("/{}", owner.trim_start_matches('/'));
        self.package
            .get_part_rels(&owner)
            .map(|relationships| {
                relationships
                    .items
                    .iter()
                    .filter(|relationship| relationship.rel_type == kind)
                    .map(|relationship| {
                        (
                            relationship.id.clone(),
                            OpcPackage::resolve_rel_target(&owner, &relationship.target),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The bytes each `r:embed` of a part shows, in document order, each
    /// found through that part's own image relationships.
    fn shown_images(&self, owner: &str) -> Vec<Vec<u8>> {
        let relationships = self.relationships(owner, IMAGE);
        values(&self.xml(owner), "r:embed")
            .into_iter()
            .map(|id| {
                let target = relationships
                    .get(id)
                    .unwrap_or_else(|| panic!("{owner}: r:embed {id} names no image relationship"));
                self.part(target)
                    .unwrap_or_else(|| panic!("{owner}: {id} targets {target}, which is not saved"))
                    .to_vec()
            })
            .collect()
    }
}

// ---- Inserting and reading back ----

#[test]
fn a_picture_at_native_size_takes_the_resolution_the_image_declares_or_72_dpi() {
    let mut doc = Document::new();
    // 144 x 72 pixels that declare no resolution: 2 x 1 inches at 72 dpi.
    doc.add_picture_auto(&png(144, 72, 0), "plain.png").unwrap();
    // 288 x 144 pixels declared at 144 dpi: 2 x 1 inches too.
    let photo = jpeg(288, 144, 144);
    doc.add_picture_auto(&photo, "photo.jpg").unwrap();
    let mut doc = reopen(&mut doc);

    let pictures: Vec<_> = doc
        .pictures()
        .unwrap()
        .into_iter()
        .map(|picture| (picture.width, picture.height, picture.content_type))
        .collect();
    assert_eq!(
        pictures,
        [
            (2 * EMU_PER_INCH, EMU_PER_INCH, "image/png".to_owned()),
            (2 * EMU_PER_INCH, EMU_PER_INCH, "image/jpeg".to_owned()),
        ]
    );
    // The JPEG is stored as a JPEG, under its own extension and content type.
    let saved = Saved::of(&mut doc);
    let (name, _) = saved
        .media()
        .into_iter()
        .find(|(_, bytes)| *bytes == photo.as_slice())
        .expect("the JPEG is saved");
    assert!(name.ends_with(".jpeg") || name.ends_with(".jpg"), "{name}");
    assert_eq!(saved.content_type(name), Some("image/jpeg"));
}

#[test]
fn a_picture_that_cannot_be_written_is_refused_without_a_change() {
    let mut doc = doc_with(&["unchanged"]);
    let before = doc.to_bytes().unwrap();
    let image = png(2, 2, 0);
    let inch = Length::inches(1.0);

    match doc.add_picture_auto(b"not an image", "broken.bin") {
        Err(Error::UnavailableImageDimensions { filename }) => assert_eq!(filename, "broken.bin"),
        other => panic!(
            "expected unavailable dimensions, got {:?}",
            other.map(|_| ())
        ),
    }
    assert_eq!(doc.to_bytes().unwrap(), before, "add_picture_auto");

    let story = body(&doc);
    assert!(
        doc.add_picture_to_story(&story, b"not an image", "fake.png", inch, inch)
            .is_err()
    );
    let position = StoryRunPosition {
        location: doc.paragraph_story_location(0).unwrap().unwrap(),
        run_index: 0,
    };
    assert!(
        doc.insert_picture_at(&position, b"\x89PNG\r\n\x1a\ncut", "cut.png", None, None)
            .is_err()
    );
    // One side given and the other left to the image.
    assert!(
        doc.insert_picture_to_story(&story, None, &image, "p.png", Some(inch), None)
            .is_err()
    );
    assert_eq!(doc.to_bytes().unwrap(), before, "story picture calls");

    let crop = |left, top, right, bottom| PictureOptions {
        crop: Some(PictureCrop {
            left,
            top,
            right,
            bottom,
        }),
        ..sized(inch, inch)
    };
    let cases = [
        ("a zero width", sized(Length::emu(0), inch)),
        (
            "a control character in the title",
            PictureOptions {
                title: Some("bad\u{1}title".into()),
                ..sized(inch, inch)
            },
        ),
        ("a crop over the whole width", crop(60_000, 0, 40_000, 0)),
        ("a negative crop", crop(0, -1, 0, 0)),
        (
            "a negative wrap distance",
            PictureOptions {
                anchor: Some(PictureAnchor {
                    distance_left: Length::pt(-1.0),
                    ..floating()
                }),
                ..sized(inch, inch)
            },
        ),
    ];
    for (case, options) in cases {
        let story = body(&doc);
        assert!(
            doc.add_picture_with_options(&story, &image, "p.png", options)
                .is_err(),
            "{case} is accepted"
        );
        assert_eq!(doc.to_bytes().unwrap(), before, "{case} changed the file");
    }
    assert!(doc.pictures().unwrap().is_empty());
}

// ---- Alt text and placement ----

#[test]
fn a_floating_picture_keeps_its_position_wrap_distances_and_crop() {
    let mut doc = doc_with(&["Text that flows around the picture."]);
    let story = body(&doc);
    let options = PictureOptions {
        crop: Some(PictureCrop {
            left: 10_000,
            top: 5_000,
            right: 20_000,
            bottom: 0,
        }),
        anchor: Some(PictureAnchor {
            horizontal_relative_from: DrawingHorizontalRelativeFrom::Margin,
            horizontal_offset: Length::pt(18.0),
            vertical_offset: Length::pt(6.0),
            wrap: DrawingWrap::Square,
            distance_top: Length::pt(2.0),
            distance_bottom: Length::pt(3.0),
            distance_left: Length::pt(4.0),
            distance_right: Length::pt(5.0),
            relative_height: 7,
            ..floating()
        }),
        ..sized(Length::pt(72.0), Length::pt(36.0))
    };
    doc.add_picture_with_options(&story, &png(4, 4, 30), "float.png", options)
        .unwrap();
    let mut doc = reopen(&mut doc);
    // The crop is drawn: 72 by 36 pt shows 70 % of the image's width and 95 %
    // of its height, so the image is 102.9 by 37.9 pt.
    let rects = drawn(&doc);
    assert_eq!(rects.len(), 1, "{rects:?}");
    assert_eq!((rects[0][2], rects[0][3]), (103, 38), "{rects:?}");

    let pictures = doc.pictures().unwrap();
    assert_eq!(pictures.len(), 1);
    assert!(pictures[0].anchored);
    assert_eq!((pictures[0].width, pictures[0].height), (914_400, 457_200));
    assert!(doc.images()[0].is_anchor);
    assert_eq!(shown(&doc, 1), ["[Image floating 914400x457200]"]);
    // No reader gives the position back: the saved drawing carries it, in
    // EMU (12,700 a point) and thousandths of a percent.
    let xml = Saved::of(&mut doc).xml("word/document.xml");
    let anchor = element(&xml, "wp:anchor");
    for expected in [
        r#"<wp:positionH relativeFrom="margin"><wp:posOffset>228600</wp:posOffset></wp:positionH>"#,
        r#"<wp:positionV relativeFrom="paragraph"><wp:posOffset>76200</wp:posOffset></wp:positionV>"#,
        "<wp:wrapSquare ",
        r#"distT="25400""#,
        r#"distB="38100""#,
        r#"distL="50800""#,
        r#"distR="63500""#,
        r#"relativeHeight="7""#,
        r#"behindDoc="0""#,
        r#"<a:srcRect l="10000" t="5000" r="20000" b="0"/>"#,
    ] {
        assert!(anchor.contains(expected), "{expected} is not in {anchor}");
    }
}

/// Where the layout draws each text of `doc`, first occurrence, as (x, y).
fn text_origins(doc: &Document) -> BTreeMap<String, (f64, f64)> {
    let result = doc.layout().unwrap();
    let mut origins = BTreeMap::new();
    for page in &result.layout.pages {
        oxoffice_layout::walk(&page.elements, &mut |element, _| {
            if let oxoffice_layout::PositionedElement::Text(run) = element {
                origins
                    .entry(run.text.trim().to_owned())
                    .or_insert((run.origin.x, run.origin.y));
            }
        });
    }
    origins
}

#[test]
fn a_clearing_break_restarts_the_text_below_the_floats_on_its_side() {
    // A square-wrapped picture, an inch square at the left or the right of
    // the column, then a paragraph beside it whose break says where "after"
    // restarts: below the picture, or on the next line beside it.
    let margin_left = 72.0;
    let picture_bottom = 72.0 + 72.0;
    for (side, alignment) in [
        ("left", DrawingHorizontalAlignment::Left),
        ("right", DrawingHorizontalAlignment::Right),
    ] {
        let mut doc = Document::new();
        let story = body(&doc);
        let options = PictureOptions {
            anchor: Some(PictureAnchor {
                horizontal_alignment: Some(alignment),
                wrap: DrawingWrap::Square,
                ..floating()
            }),
            ..sized(Length::pt(72.0), Length::pt(72.0))
        };
        doc.add_picture_with_options(&story, &png(4, 4, 30), "float.png", options)
            .unwrap();
        let bytes = doc.to_bytes().unwrap();
        for clear in ["left", "right", "all", "none"] {
            let mut package = OpcPackage::from_reader(Cursor::new(bytes.clone())).unwrap();
            let part = package.main_document_part().unwrap();
            let xml = String::from_utf8(package.get_part(&part).unwrap().to_vec()).unwrap();
            let at = xml.find("<w:sectPr").unwrap();
            let xml = format!(
                concat!(
                    r#"{}<w:p><w:r><w:t>beside</w:t>"#,
                    r#"<w:br w:type="textWrapping" w:clear="{}"/><w:t>after</w:t></w:r></w:p>{}"#,
                ),
                &xml[..at],
                clear,
                &xml[at..]
            );
            package.set_part(&part, xml.into_bytes());
            let mut out = Cursor::new(Vec::new());
            package.write_to(&mut out).unwrap();
            let doc = Document::from_bytes(&out.into_inner()).unwrap();

            let origins = text_origins(&doc);
            let (beside, after) = (origins["beside"], origins["after"]);
            let case = format!("picture on the {side}, clear {clear}: {origins:?}");
            assert!(beside.1 < picture_bottom, "{case}");
            if clear == side || clear == "all" {
                assert!(after.1 > picture_bottom, "below the picture: {case}");
                assert!((after.0 - margin_left).abs() < 0.01, "{case}");
            } else {
                assert!(after.1 < picture_bottom, "beside the picture: {case}");
                assert!(after.1 > beside.1, "on the next line: {case}");
            }
            if side == "left" {
                assert!(beside.0 >= margin_left + 72.0, "{case}");
            }
        }
    }
}

#[test]
fn an_anchor_without_side_distances_keeps_text_an_eighth_of_an_inch_away() {
    // Word reads an absent `distL` or `distR` as 114,300 EMU, 9 points, so
    // oxoffice writes every distance, zero included.
    let mut doc = Document::new();
    let story = body(&doc);
    let options = PictureOptions {
        anchor: Some(PictureAnchor {
            wrap: DrawingWrap::Square,
            ..floating()
        }),
        ..sized(Length::pt(72.0), Length::pt(72.0))
    };
    doc.add_picture_with_options(&story, &png(4, 4, 30), "float.png", options)
        .unwrap();
    doc.add_paragraph("beside");
    let bytes = doc.to_bytes().unwrap();
    let mut package = OpcPackage::from_reader(Cursor::new(bytes)).unwrap();
    let part = package.main_document_part().unwrap();
    let xml = String::from_utf8(package.get_part(&part).unwrap().to_vec()).unwrap();
    assert!(
        xml.contains(r#"distT="0" distB="0" distL="0" distR="0""#),
        "{xml}"
    );
    let zero = Document::from_bytes(&doc.to_bytes().unwrap()).unwrap();
    assert!((text_origins(&zero)["beside"].0 - 144.0).abs() < 0.01);

    // The same anchor without its distances, as another producer may write it.
    let xml = xml.replace(r#" distT="0" distB="0" distL="0" distR="0""#, "");
    package.set_part(&part, xml.into_bytes());
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    let mut doc = Document::from_bytes(&out.into_inner()).unwrap();
    assert!((text_origins(&doc)["beside"].0 - 153.0).abs() < 0.01);
    // An edit elsewhere keeps the anchor as it was, so Word reads the same.
    assert_eq!(doc.replace_text("beside", "Beside").unwrap(), 1);
    let doc = reopen(&mut doc);
    let xml = doc.part_xml("word/document.xml").unwrap();
    assert!(!xml.contains("distL="), "{xml}");
    assert!((text_origins(&doc)["Beside"].0 - 153.0).abs() < 0.01);
    // Even a resize of the picture keeps its anchor's source bytes.
    let mut doc = doc;
    let relationship = doc.pictures().unwrap().remove(0).relationship_id;
    assert_eq!(
        doc.set_picture_size(&relationship, Length::pt(72.0), Length::pt(72.0))
            .unwrap(),
        1
    );
    let doc = reopen(&mut doc);
    let xml = doc.part_xml("word/document.xml").unwrap();
    assert!(!xml.contains("distL="), "{xml}");
    assert!((text_origins(&doc)["Beside"].0 - 153.0).abs() < 0.01);
}

#[test]
fn a_floating_picture_can_be_aligned_and_sent_behind_the_text() {
    let (aligned, front, back) = (png(2, 2, 1), png(2, 2, 2), png(2, 2, 3));
    let mut doc = doc_with(&["Text"]);
    let story = body(&doc);
    let options = PictureOptions {
        anchor: Some(PictureAnchor {
            horizontal_alignment: Some(DrawingHorizontalAlignment::Right),
            vertical_relative_from: DrawingVerticalRelativeFrom::Page,
            vertical_alignment: Some(DrawingVerticalAlignment::Bottom),
            wrap: DrawingWrap::Tight,
            behind_text: true,
            ..floating()
        }),
        ..sized(Length::inches(1.0), Length::inches(1.0))
    };
    doc.add_picture_with_options(&story, &aligned, "aligned.png", options)
        .unwrap();
    // The older call puts its picture first in the body.
    doc.add_anchored_image(
        &front,
        "front.png",
        Length::inches(1.0),
        Length::inches(0.5),
        false,
    );
    doc.add_anchored_image(
        &back,
        "back.png",
        Length::inches(1.0),
        Length::inches(0.5),
        true,
    );
    let mut doc = reopen(&mut doc);

    let pictures = doc.pictures().unwrap();
    let order: Vec<_> = pictures
        .iter()
        .map(|picture| picture.bytes.clone())
        .collect();
    assert_eq!(order, [back, front, aligned]);
    assert!(pictures.iter().all(|picture| picture.anchored));
    let sizes: Vec<_> = pictures
        .iter()
        .take(2)
        .map(|picture| (picture.width, picture.height))
        .collect();
    assert_eq!(sizes, [(EMU_PER_INCH, EMU_PER_INCH / 2); 2]);
    let xml = Saved::of(&mut doc).xml("word/document.xml");
    assert_eq!(values(&xml, "behindDoc"), ["1", "0", "1"]);
    let anchor = &xml[xml.rfind("<wp:anchor").unwrap()..];
    for expected in [
        r#"<wp:positionH relativeFrom="column"><wp:align>right</wp:align></wp:positionH>"#,
        r#"<wp:positionV relativeFrom="page"><wp:align>bottom</wp:align></wp:positionV>"#,
        "<wp:wrapTight ",
    ] {
        assert!(anchor.contains(expected), "{expected} is not in {anchor}");
    }
}

#[test]
fn a_picture_inserted_between_two_runs_sits_between_their_texts() {
    let mut doc = Document::new();
    doc.add_paragraph("left ").add_run("right");
    let position = StoryRunPosition {
        location: doc.paragraph_story_location(0).unwrap().unwrap(),
        run_index: 1,
    };
    doc.insert_picture_at(&position, &png(3, 2, 50), "mid.png", None, None)
        .unwrap();
    let doc = reopen(&mut doc);

    assert_eq!(texts(&doc), ["left right"]);
    // 3 x 2 pixels at 72 dpi: 1/24 x 1/36 inch.
    assert_eq!(
        shown(&doc, 0),
        ["left ", "[Image inline 38100x25400]", "right"]
    );
}

#[test]
fn a_picture_inserted_after_a_paragraph_lands_right_after_it() {
    let mut doc = doc_with(&["first", "second"]);
    let after = doc.paragraph_story_location(0).unwrap().unwrap();
    let story = body(&doc);
    doc.insert_picture_to_story(
        &story,
        Some(&after),
        &png(3, 2, 60),
        "p.png",
        Some(Length::inches(1.5)),
        Some(Length::inches(1.0)),
    )
    .unwrap();
    let doc = reopen(&mut doc);

    assert_eq!(texts(&doc), ["first", "", "second"]);
    assert_eq!(shown(&doc, 1), ["[Image inline 1371600x914400]"]);
}

#[test]
fn a_picture_inserted_after_a_linked_picture_is_the_occurrence_returned() {
    let seal = png(3, 3, 23);
    let mut doc = doc_with_linked_picture();
    let returned = doc
        .insert_picture_with_options_at(
            &StoryRunPosition {
                location: doc.paragraph_story_location(0).unwrap().unwrap(),
                run_index: 2,
            },
            &seal,
            "seal.png",
            Some(Length::inches(1.0)),
            Some(Length::inches(1.0)),
            Some(PictureOptions {
                description: Some("Seal".into()),
                ..sized(Length::inches(1.0), Length::inches(1.0))
            }),
        )
        .unwrap();
    assert!(
        returned.external_url.is_none() && returned.bytes == seal,
        "the occurrence returned is not the picture inserted: {:?} {:?}",
        returned.external_url,
        returned.description
    );
    let doc = reopen(&mut doc);
    let pictures = doc.pictures().unwrap();
    assert_eq!(pictures.len(), 2);
    assert_eq!(returned, pictures[1]);
    assert_eq!(returned.ordinal, 1);
    assert_eq!(returned.description.as_deref(), Some("Seal"));
    assert!(pictures[0].external_url.is_some(), "the link stays first");
}

#[test]
fn a_floating_picture_with_alt_text_inserted_after_a_header_paragraph_reads_back_where_returned() {
    let logo = png(4, 2, 33);
    let mut doc = doc_with(&["Body"]);
    doc.set_raw_header_with_images(
        raw_story(
            "hdr",
            "<w:p><w:r><w:t>Northwind</w:t></w:r></w:p><w:p><w:r><w:t>Second line</w:t></w:r></w:p>",
        ),
        &[],
        HdrFtrType::Default,
    );
    let header = header_story(&doc);
    let first = doc.story_items(&header).unwrap()[0].location().clone();
    let options = PictureOptions {
        description: Some("Northwind logo".into()),
        title: Some("Logo".into()),
        anchor: Some(PictureAnchor {
            horizontal_relative_from: DrawingHorizontalRelativeFrom::Margin,
            horizontal_alignment: Some(DrawingHorizontalAlignment::Right),
            behind_text: true,
            ..floating()
        }),
        ..sized(Length::inches(1.0), Length::inches(0.5))
    };
    let returned = doc
        .insert_picture_to_story_with_options(
            &header,
            Some(&first),
            &logo,
            "logo.png",
            Some(Length::inches(1.0)),
            Some(Length::inches(0.5)),
            Some(options),
        )
        .unwrap();
    let mut doc = reopen(&mut doc);

    let pictures = header_pictures(&doc);
    assert_eq!(pictures.len(), 1);
    let picture = &pictures[0];
    assert_eq!(
        picture.location, returned,
        "the location returned holds the picture"
    );
    assert_eq!(picture.bytes, logo);
    assert!(picture.anchored);
    assert_eq!(picture.description.as_deref(), Some("Northwind logo"));
    assert_eq!(picture.title.as_deref(), Some("Logo"));
    assert_eq!((picture.width, picture.height), (914_400, 457_200));
    let header = header_story(&doc);
    assert_eq!(story_lines(&doc, &header), ["Northwind", "", "Second line"]);
    let part = header.part_name().to_owned();
    let saved = Saved::of(&mut doc);
    assert_eq!(saved.shown_images(&part), [logo]);
    let anchor = element(&saved.xml(&part), "wp:anchor").to_owned();
    for expected in [
        r#"<wp:positionH relativeFrom="margin"><wp:align>right</wp:align></wp:positionH>"#,
        r#"behindDoc="1""#,
    ] {
        assert!(anchor.contains(expected), "{expected} is not in {anchor}");
    }
    assert!(saved.relationships("word/document.xml", IMAGE).is_empty());
}

#[test]
fn a_footer_picture_is_related_from_the_footer_part() {
    let image = png(5, 1, 80);
    let mut doc = doc_with(&["Body"]);
    doc.set_footer_image(
        &image,
        "signature.png",
        Length::inches(2.5),
        Length::inches(0.5),
    );
    let mut doc = reopen(&mut doc);

    let pictures = doc.pictures().unwrap();
    assert_eq!(pictures.len(), 1);
    let picture = &pictures[0];
    let story = picture.location.story();
    assert_eq!(story.kind(), StoryKind::Footer);
    assert_eq!((picture.width, picture.height), (2_286_000, 457_200));
    assert_eq!(
        doc.image_data_for_story(story, &picture.relationship_id)
            .unwrap(),
        image
    );
    // The main part has no such relationship: the footer part owns it.
    assert_eq!(doc.image_data(&picture.relationship_id), None);
    let footer = story.part_name().to_owned();
    let saved = Saved::of(&mut doc);
    assert_eq!(saved.shown_images(&footer), [image]);
    assert!(saved.relationships("word/document.xml", IMAGE).is_empty());
}

#[test]
fn a_header_picture_is_replaced_through_its_header_story() {
    let (logo, new_logo) = (png(4, 2, 90), png(6, 3, 100));
    let mut doc = doc_with(&["Body"]);
    doc.set_header("Northwind");
    let header = header_story(&doc);
    doc.add_picture_to_story(
        &header,
        &logo,
        "logo.png",
        Length::inches(1.0),
        Length::inches(0.5),
    )
    .unwrap();
    let mut doc = reopen(&mut doc);
    let picture = header_pictures(&doc).remove(0);
    assert_eq!(picture.bytes, logo);

    doc.replace_image_for_story(
        picture.location.story(),
        &picture.relationship_id,
        &new_logo,
    )
    .unwrap();
    let mut doc = reopen(&mut doc);

    let pictures = doc.pictures().unwrap();
    assert_eq!(pictures.len(), 1);
    assert_eq!(pictures[0].location.story().kind(), StoryKind::Header);
    assert_eq!(pictures[0].bytes, new_logo);
    assert_eq!((pictures[0].width, pictures[0].height), (914_400, 457_200));
    let header = header_story(&doc);
    let first = doc.story_items(&header).unwrap()[0].text().unwrap();
    assert_eq!(first.as_deref(), Some("Northwind"));
    let saved = Saved::of(&mut doc);
    let media: Vec<_> = saved.media().into_values().collect();
    assert_eq!(media, [new_logo.as_slice()], "the old logo is gone");
}

// ---- Header and footer image calls ----

#[test]
fn a_first_page_header_image_shows_on_the_first_page_only() {
    let cover = png(6, 3, 44);
    let mut doc = doc_with(&["Body"]);
    doc.set_header("Every page");
    doc.set_first_page_header_image(
        &cover,
        "cover.png",
        Length::inches(2.0),
        Length::inches(1.0),
    );
    let mut doc = reopen(&mut doc);

    assert_eq!(doc.section(0).unwrap().different_first_page(), Some(true));
    let first = doc
        .section_story(0, HeaderFooterKind::Header, HdrFtrType::First)
        .unwrap()
        .expect("a first-page header");
    let pictures = header_pictures(&doc);
    assert_eq!(pictures.len(), 1);
    assert_eq!(pictures[0].location.story(), first.story());
    assert_eq!(pictures[0].bytes, cover);
    assert_eq!(
        (pictures[0].width, pictures[0].height),
        (1_828_800, 914_400)
    );
    assert_eq!(doc.header_text().as_deref(), Some("Every page"));
    let first_part = first.story().part_name().to_owned();
    let default_part = header_story(&doc).part_name().to_owned();
    assert_ne!(first_part, default_part);
    let saved = Saved::of(&mut doc);
    assert_eq!(saved.shown_images(&first_part), [cover]);
    assert!(saved.shown_images(&default_part).is_empty());
    assert!(saved.relationships("word/document.xml", IMAGE).is_empty());
}

// ---- Replacing and resizing ----

#[test]
fn replacing_a_png_with_a_jpeg_stores_it_as_a_jpeg() {
    let photo = jpeg(40, 30, 96);
    let mut doc = doc_with(&["Photo"]);
    doc.add_picture(
        &png(4, 3, 5),
        "draft.png",
        Length::inches(4.0),
        Length::inches(3.0),
    );
    let mut doc = reopen(&mut doc);
    let relationship = doc.pictures().unwrap()[0].relationship_id.clone();

    doc.replace_image(&relationship, &photo).unwrap();
    let mut doc = reopen(&mut doc);

    let pictures = doc.pictures().unwrap();
    assert_eq!(pictures[0].bytes, photo);
    assert_eq!(pictures[0].content_type, "image/jpeg");
    let saved = Saved::of(&mut doc);
    assert_eq!(saved.shown_images("word/document.xml"), [photo]);
    let media = saved.media();
    assert_eq!(media.len(), 1, "{:?}", media.keys());
    let (name, _) = media.first_key_value().unwrap();
    assert!(name.ends_with(".jpeg") || name.ends_with(".jpg"), "{name}");
    assert_eq!(saved.content_type(name), Some("image/jpeg"));
}

#[test]
fn resizing_one_occurrence_leaves_the_pictures_that_share_its_media_alone() {
    let image = png(2, 2, 42);
    let mut doc = doc_with(&["Pictures"]);
    let relationship = doc.embed_image(&image, "shared.png");
    for _ in 0..2 {
        doc.add_paragraph("").add_run("").add_picture(
            &relationship,
            Length::inches(1.0),
            Length::inches(1.0),
        );
    }
    let mut doc = reopen(&mut doc);
    let pictures = doc.pictures().unwrap();

    doc.set_picture_size_at(&pictures[1], Length::inches(2.0), Length::inches(0.5))
        .unwrap();
    // The occurrence read before the change no longer matches the document.
    let changed = doc.to_bytes().unwrap();
    assert!(
        doc.set_picture_size_at(&pictures[1], Length::inches(3.0), Length::inches(0.5))
            .is_err()
    );
    assert_eq!(doc.to_bytes().unwrap(), changed);
    let doc = reopen(&mut doc);

    let after: Vec<_> = doc
        .pictures()
        .unwrap()
        .iter()
        .map(|picture| (picture.width, picture.height, picture.bytes == image))
        .collect();
    assert_eq!(
        after,
        [(914_400, 914_400, true), (1_828_800, 457_200, true)]
    );
}

#[test]
fn replacing_or_resizing_with_invalid_input_is_refused_without_a_change() {
    let mut doc = doc_with(&["Figure"]);
    doc.add_picture(
        &png(2, 2, 7),
        "p.png",
        Length::inches(1.0),
        Length::inches(1.0),
    );
    let mut doc = reopen(&mut doc);
    let picture = doc.pictures().unwrap().remove(0);
    let relationship = picture.relationship_id.as_str();
    let before = doc.to_bytes().unwrap();
    let inch = Length::inches(1.0);

    assert!(doc.replace_image(relationship, b"not an image").is_err());
    assert!(doc.replace_image("rId404", &png(1, 1, 1)).is_err());
    assert!(
        doc.set_picture_size(relationship, Length::emu(0), inch)
            .is_err()
    );
    assert!(doc.set_picture_size("rId404", inch, inch).is_err());
    assert!(
        doc.set_picture_size_at(&picture, inch, Length::inches(-1.0))
            .is_err()
    );
    assert_eq!(doc.to_bytes().unwrap(), before);
}

// ---- Removing ----

// ---- Background images and text boxes ----

#[test]
fn a_text_box_shows_its_text_after_its_anchor_paragraph() {
    let mut doc = doc_with(&["Body"]);
    let story = body(&doc);
    let options = TextBoxOptions {
        width: Length::inches(2.0),
        height: Length::inches(1.0),
        anchor: PictureAnchor {
            wrap: DrawingWrap::TopAndBottom,
            ..floating()
        },
        rotation_degrees: 15.0,
        text_direction: TextBoxDirection::Vertical,
        fill_color: Some("D9EAF7".into()),
    };
    let before = doc.to_bytes().unwrap();
    let refused = TextBoxOptions {
        fill_color: Some("blue".into()),
        ..options.clone()
    };
    assert!(doc.add_text_box_to_story(&story, "x", refused).is_err());
    assert_eq!(doc.to_bytes().unwrap(), before);
    doc.add_text_box_to_story(&story, "Boxed quote", options)
        .unwrap();
    let mut doc = reopen(&mut doc);

    let paragraphs: Vec<_> = doc
        .story_paragraphs()
        .unwrap()
        .into_iter()
        .map(|paragraph| (paragraph.location.story().kind(), paragraph.text))
        .collect();
    assert_eq!(
        paragraphs,
        [
            (StoryKind::Body, "Body".to_owned()),
            (StoryKind::Body, String::new()),
            (StoryKind::TextBox, "Boxed quote".to_owned()),
        ]
    );
    // No reader gives the shape back: the saved drawing carries its size,
    // fill, rotation (60,000ths of a degree) and text direction, and the
    // fallback for older readers its text.
    let xml = Saved::of(&mut doc).xml("word/document.xml");
    let shape = element(&xml, "wps:wsp");
    for expected in [
        r#"<a:xfrm rot="900000">"#,
        r#"<a:ext cx="1828800" cy="914400"/>"#,
        r#"<a:srgbClr val="D9EAF7"/>"#,
        r#"vert="vert""#,
    ] {
        assert!(shape.contains(expected), "{expected} is not in {shape}");
    }
    assert!(xml.contains("<wp:wrapTopAndBottom"), "{xml}");
    assert_eq!(xml.matches(">Boxed quote</w:t>").count(), 2, "{xml}");
}

// ---- Charts ----

#[test]
fn each_chart_kind_reads_back_with_its_kind_and_data() {
    let data = ChartData {
        categories: vec!["Été".into(), "Hiver".into(), "冬".into()],
        series: vec![
            ("North".into(), vec![1.5, -2.0, 3.25]),
            ("South".into(), vec![0.0, 4.0, 1e6]),
        ],
        ..ChartData::default()
    };
    let shares = ChartData {
        series: vec![("Share".into(), vec![50.0, 30.0, 20.0])],
        ..data.clone()
    };
    let points = ChartData {
        categories: vec!["1".into(), "2.5".into(), "4".into()],
        ..data.clone()
    };
    // Excel's XlChartType values: a bar chart is drawn as clustered columns,
    // a line has no markers and a scatter has markers only, as in python-pptx.
    let cases = [
        (ChartKind::Bar, 51, &data),
        (ChartKind::Line, 4, &data),
        (ChartKind::LineMarkers, 65, &data),
        (ChartKind::Pie, 5, &shares),
        (ChartKind::Doughnut, -4120, &shares),
        (ChartKind::Area, 1, &data),
        (ChartKind::Radar, 81, &data),
        (ChartKind::Scatter, -4169, &points),
        (ChartKind::ScatterLines, 74, &points),
    ];
    let mut doc = doc_with(&["Charts"]);
    for (kind, _, data) in &cases {
        doc.add_chart(*kind, Length::inches(4.0), Length::inches(3.0), data)
            .unwrap_or_else(|e| panic!("{kind:?}: {e}"));
    }
    let doc = reopen(&mut doc);

    let expected: Vec<_> = cases
        .iter()
        .map(|(_, code, data)| (Some(*code), (*data).clone()))
        .collect();
    assert_eq!(doc.charts().unwrap(), expected);

    // The kind alone, read from the chart's own block and part, agrees.
    let mut doc = doc;
    for (index, (kind, _, _)) in cases.iter().enumerate() {
        assert_eq!(doc.chart_kind_in_block(index + 1), Some(*kind));
        assert_eq!(doc.chart_kind(index + 1).unwrap(), *kind);
    }
    assert_eq!(doc.chart_kind_in_block(0), None);
    assert!(doc.chart_kind(0).is_err());
}

#[test]
fn a_chart_kind_is_read_as_chart_data_reads_it_for_every_shape_of_paragraph() {
    let mut doc = doc_with(&["Intro"]);
    for kind in [ChartKind::Bar, ChartKind::Line] {
        doc.add_chart(
            kind,
            Length::inches(4.0),
            Length::inches(3.0),
            &two_categories(),
        )
        .unwrap();
    }
    let bytes = doc.to_bytes().unwrap();
    let package = OpcPackage::from_reader(Cursor::new(bytes.clone())).unwrap();
    let xml = String::from_utf8(package.get_part("/word/document.xml").unwrap().to_vec()).unwrap();
    let body = &xml[xml.find("<w:body>").unwrap() + 8..xml.find("<w:sectPr").unwrap()];
    let paragraphs: Vec<_> = body.split_inclusive("</w:p>").collect();
    let inner = |p: &str| {
        p.strip_prefix("<w:p>")
            .unwrap()
            .strip_suffix("</w:p>")
            .unwrap()
            .to_owned()
    };
    let (intro, bar, line) = (paragraphs[0], paragraphs[1], paragraphs[2]);

    // Both drawings name the first chart part.
    let mut shared = OpcPackage::from_reader(Cursor::new(bytes.clone())).unwrap();
    let relationships = shared.get_part_rels_mut("/word/document.xml").unwrap();
    let first = relationships
        .items
        .iter()
        .find(|r| r.rel_type == CHART)
        .unwrap()
        .target
        .clone();
    for relationship in relationships
        .items
        .iter_mut()
        .filter(|r| r.rel_type == CHART)
    {
        relationship.target = first.clone();
    }
    let mut out = Cursor::new(Vec::new());
    shared.write_to(&mut out).unwrap();
    let shared = out.into_inner();

    // (shape, bytes, the kind the block answers for each paragraph, None
    // where the paragraph takes the route of `chart_data`)
    let two_in_one = format!("<w:p>{}{}</w:p>", inner(bar), inner(line));
    let in_control = format!("<w:sdt><w:sdtContent>{bar}</w:sdtContent></w:sdt>{line}");
    let cases = [
        (
            "one chart each",
            bytes.clone(),
            vec![None, Some(ChartKind::Bar), Some(ChartKind::Line)],
        ),
        (
            "shared chart part",
            shared,
            vec![None, Some(ChartKind::Bar), Some(ChartKind::Bar)],
        ),
        (
            "two charts in a paragraph",
            crate::support::with_body(bytes.clone(), &format!("{intro}{two_in_one}")),
            vec![None, None],
        ),
        (
            "a chart in a block control",
            crate::support::with_body(bytes, &format!("{intro}{in_control}")),
            vec![None, None, Some(ChartKind::Line)],
        ),
    ];
    for (shape, bytes, in_block) in cases {
        let mut doc = Document::from_bytes(&bytes).unwrap();
        assert_eq!(doc.paragraphs().len(), in_block.len(), "{shape}");
        for (index, expected) in in_block.into_iter().enumerate() {
            assert_eq!(
                doc.chart_kind_in_block(index),
                expected,
                "{shape}, paragraph {index}"
            );
            assert_eq!(
                doc.chart_kind(index).map_err(|e| e.to_string()),
                doc.chart_data(index)
                    .map(|(kind, _)| kind)
                    .map_err(|e| e.to_string()),
                "{shape}, paragraph {index}"
            );
        }
    }
}

#[test]
fn a_chart_inserted_after_a_paragraph_lands_right_after_it() {
    let series = |name: &str| ChartData {
        categories: vec!["a".into(), "b".into()],
        series: vec![(name.into(), vec![1.0, 2.0])],
        ..ChartData::default()
    };
    let (width, height) = (Length::inches(4.0), Length::inches(3.0));
    let mut doc = doc_with(&["Intro", "Outro"]);
    doc.add_chart(ChartKind::Line, width, height, &series("Late"))
        .unwrap();
    let before = doc.to_bytes().unwrap();
    assert!(
        doc.add_chart_after(9, ChartKind::Pie, width, height, &series("Nowhere"))
            .is_err()
    );
    assert_eq!(doc.to_bytes().unwrap(), before);
    doc.add_chart_after(0, ChartKind::Pie, width, height, &series("Early"))
        .unwrap();
    let mut doc = reopen(&mut doc);

    assert_eq!(texts(&doc), ["Intro", "", "Outro", ""]);
    let charts: Vec<_> = doc
        .charts()
        .unwrap()
        .into_iter()
        .map(|(kind, data)| (kind, data.series[0].0.clone()))
        .collect();
    assert_eq!(
        charts,
        [(Some(5), "Early".to_owned()), (Some(4), "Late".to_owned())]
    );
    // Each chart has a part of its own.
    let saved = Saved::of(&mut doc);
    let targets: Vec<_> = saved
        .relationships("word/document.xml", CHART)
        .into_values()
        .collect();
    assert_eq!(targets.len(), 2);
    assert_ne!(targets[0], targets[1]);
}

#[test]
fn the_chart_legend_can_be_moved_or_shown_and_survives_a_save() {
    let two = ChartData {
        categories: vec!["a".into(), "b".into()],
        series: vec![("s".into(), vec![1.0, 2.0]), ("t".into(), vec![3.0, 4.0])],
        ..ChartData::default()
    };
    let one = ChartData {
        series: vec![two.series[0].clone()],
        ..two.clone()
    };
    let mut doc = doc_with(&["Intro"]);
    doc.add_chart(
        ChartKind::Bar,
        Length::inches(4.0),
        Length::inches(3.0),
        &two,
    )
    .unwrap();
    doc.add_chart(
        ChartKind::Line,
        Length::inches(4.0),
        Length::inches(3.0),
        &one,
    )
    .unwrap();
    let mut doc = reopen(&mut doc);
    // A new chart shows its legend at the right when it has several series.
    let at_right = |visible| LegendSettings {
        visible,
        position: LegendPosition::Right,
        overlay: false,
    };
    assert_eq!(doc.chart_legend(1).unwrap(), at_right(true));
    assert_eq!(doc.chart_legend(2).unwrap(), at_right(false));
    // A paragraph without a chart has no legend.
    assert!(doc.chart_legend(0).is_err());

    doc.set_chart_legend(1, None, Some(LegendPosition::Bottom), Some(true))
        .unwrap();
    doc.set_chart_legend(2, Some(true), Some(LegendPosition::Top), None)
        .unwrap();
    let doc = reopen(&mut doc);

    assert_eq!(
        doc.chart_legend(1).unwrap(),
        LegendSettings {
            visible: true,
            position: LegendPosition::Bottom,
            overlay: true,
        }
    );
    assert_eq!(
        doc.chart_legend(2).unwrap(),
        LegendSettings {
            visible: true,
            position: LegendPosition::Top,
            overlay: false,
        }
    );
    let kept: Vec<_> = doc.charts().unwrap().into_iter().map(|(_, d)| d).collect();
    assert_eq!(kept, [two, one]);
}

/// The text of every saved embedded workbook: its shared strings and sheets.
fn embedded_workbooks(saved: &Saved) -> Vec<String> {
    saved
        .entries
        .iter()
        .filter(|(name, _)| name.starts_with("word/embeddings/") && name.ends_with(".xlsx"))
        .map(|(_, bytes)| {
            let book = OpcPackage::from_reader(Cursor::new(bytes.as_slice()))
                .expect("embedded workbook opens");
            ["/xl/sharedStrings.xml", "/xl/worksheets/sheet1.xml"]
                .iter()
                .filter_map(|name| book.get_part(name))
                .map(|xml| String::from_utf8_lossy(xml).into_owned())
                .collect()
        })
        .collect()
}

/// The paragraph index of the one chart of `doc`.
fn chart_paragraph(doc: &Document) -> usize {
    let found: Vec<_> = (0..doc.paragraph_count())
        .filter(|index| doc.chart_data(*index).is_ok())
        .collect();
    assert_eq!(found.len(), 1, "one chart paragraph: {found:?}");
    found[0]
}

fn two_categories() -> ChartData {
    ChartData {
        categories: vec!["a".into(), "b".into()],
        series: vec![("s".into(), vec![1.0, 2.0])],
        ..ChartData::default()
    }
}

#[test]
fn replaced_chart_data_reaches_the_cache_and_the_workbook_and_keeps_the_formatting() {
    let mut corpus = crate::support::corpus_doc("word/manual.docx");
    let paragraph = chart_paragraph(&corpus);
    let (kind, old) = corpus.chart_data(paragraph).unwrap();
    // The document as saved before any replacement, the same for every count.
    let before = Saved::of(&mut corpus);
    let chart_name = "word/charts/chart1.xml";
    let formatting = |saved: &Saved| {
        let xml = saved.xml(chart_name);
        ["<c:spPr>", "<a:solidFill>", "<c:dLbls>", "<c:marker>"].map(|tag| xml.matches(tag).count())
    };
    // Everything around the series (plot, axes, legend, text properties).
    let around_series = |saved: &Saved| {
        let xml = saved.xml(chart_name);
        let end = xml.rfind("</c:ser>").expect("a series") + "</c:ser>".len();
        format!("{}{}", &xml[..xml.find("<c:ser>").unwrap()], &xml[end..])
    };
    // The same series count, one more, and one fewer when there are several.
    let mut counts = vec![old.series.len(), old.series.len() + 1];
    if old.series.len() > 1 {
        counts.push(old.series.len() - 1);
    }
    for count in counts {
        let mut doc = crate::support::corpus_doc("word/manual.docx");
        let replacement = ChartData {
            categories: vec!["Lyon".into(), "Nantes".into(), "Brest".into()],
            series: (0..count)
                .map(|index| (format!("Serie {index}"), vec![7.5, 3.0, 0.25]))
                .collect(),
            ..old.clone()
        };
        doc.replace_chart_data(paragraph, &replacement).unwrap();
        let mut doc = reopen(&mut doc);

        let (new_kind, new) = doc.chart_data(paragraph).unwrap();
        assert_eq!(new_kind, kind, "{count} series");
        assert_eq!(new.categories, replacement.categories, "{count} series");
        assert_eq!(new.series, replacement.series, "{count} series");
        let after = Saved::of(&mut doc);
        assert_eq!(
            around_series(&after),
            around_series(&before),
            "{count} series"
        );
        if count == old.series.len() {
            assert_eq!(formatting(&after), formatting(&before));
        }
        let books = embedded_workbooks(&after);
        assert_eq!(books.len(), 1);
        for expected in ["Lyon", "Nantes", "Brest", "Serie 0", "7.5", "0.25"] {
            assert!(
                books[0].contains(expected),
                "{expected} is not in {}",
                books[0]
            );
        }
        // The old categories are gone from the chart cache.
        let chart = after.xml(chart_name);
        for gone in &old.categories {
            assert!(
                !chart.contains(&format!(">{gone}<")),
                "{gone} is still there"
            );
        }
    }
}

#[test]
fn a_chart_shared_by_two_drawings_is_copied_before_its_data_changes() {
    let mut doc = doc_with(&["Intro"]);
    for kind in [ChartKind::Bar, ChartKind::Line] {
        doc.add_chart(
            kind,
            Length::inches(4.0),
            Length::inches(3.0),
            &two_categories(),
        )
        .unwrap();
    }
    // Both drawings name the first chart part.
    let mut package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    let relationships = package.get_part_rels_mut("/word/document.xml").unwrap();
    let first = relationships
        .items
        .iter()
        .find(|r| r.rel_type == CHART)
        .unwrap()
        .target
        .clone();
    for relationship in relationships
        .items
        .iter_mut()
        .filter(|r| r.rel_type == CHART)
    {
        relationship.target = first.clone();
    }
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    let mut doc = Document::from_bytes(&out.into_inner()).unwrap();

    let replacement = ChartData {
        categories: vec!["x".into(), "y".into(), "z".into()],
        series: vec![("new".into(), vec![9.0, 8.0, 7.0])],
        ..ChartData::default()
    };
    doc.replace_chart_data(2, &replacement).unwrap();
    let mut doc = reopen(&mut doc);

    assert_eq!(doc.chart_data(1).unwrap().1, two_categories());
    assert_eq!(doc.chart_data(2).unwrap().1.series, replacement.series);
    let saved = Saved::of(&mut doc);
    let targets: std::collections::BTreeSet<_> = saved
        .relationships("word/document.xml", CHART)
        .into_values()
        .collect();
    assert_eq!(targets.len(), 2, "each drawing has its own chart part");
    let books = embedded_workbooks(&saved);
    // Only the copy's workbook holds the new data.
    assert_eq!(books.iter().filter(|b| b.contains(">new<")).count(), 1);
}

#[test]
fn a_workbook_two_charts_share_is_copied_before_one_chart_data_changes() {
    let mut doc = doc_with(&["Intro"]);
    for kind in [ChartKind::Bar, ChartKind::Line] {
        doc.add_chart(
            kind,
            Length::inches(4.0),
            Length::inches(3.0),
            &two_categories(),
        )
        .unwrap();
    }
    // Each chart keeps its chart part, but both name the first workbook.
    let mut package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    let embedded = |package: &mut OpcPackage, chart: &str| {
        package
            .get_part_rels_mut(chart)
            .unwrap()
            .items
            .iter()
            .position(|r| r.target.contains("embeddings"))
            .unwrap()
    };
    let first = embedded(&mut package, "/word/charts/chart1.xml");
    let shared = package
        .get_part_rels("/word/charts/chart1.xml")
        .unwrap()
        .items[first]
        .target
        .clone();
    let second = embedded(&mut package, "/word/charts/chart2.xml");
    package
        .get_part_rels_mut("/word/charts/chart2.xml")
        .unwrap()
        .items[second]
        .target = shared.clone();
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    let mut doc = Document::from_bytes(&out.into_inner()).unwrap();
    let before = Saved::of(&mut doc);
    let shared_name = OpcPackage::resolve_rel_target("/word/charts/chart1.xml", &shared)
        .trim_start_matches('/')
        .to_owned();

    let replacement = ChartData {
        categories: vec!["x".into(), "y".into(), "z".into()],
        series: vec![("new".into(), vec![9.0, 8.0, 7.0])],
        ..ChartData::default()
    };
    doc.replace_chart_data(2, &replacement).unwrap();
    let mut doc = reopen(&mut doc);

    assert_eq!(doc.chart_data(1).unwrap().1, two_categories());
    assert_eq!(doc.chart_data(2).unwrap().1.series, replacement.series);
    let after = Saved::of(&mut doc);
    // The first chart and the workbook it reads are byte for byte as they were.
    assert!(before.part(&shared_name).is_some());
    assert_eq!(
        after.part("word/charts/chart1.xml"),
        before.part("word/charts/chart1.xml")
    );
    assert_eq!(after.part(&shared_name), before.part(&shared_name));
    // The edited chart reads a workbook of its own.
    let books = embedded_workbooks(&after);
    assert_eq!(books.iter().filter(|b| b.contains(">new<")).count(), 1);
}

#[test]
fn a_chart_linked_to_a_workbook_outside_the_document_is_refused() {
    let mut doc = doc_with(&["Intro"]);
    doc.add_chart(
        ChartKind::Bar,
        Length::inches(4.0),
        Length::inches(3.0),
        &two_categories(),
    )
    .unwrap();
    let mut package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    for relationship in &mut package
        .get_part_rels_mut("/word/charts/chart1.xml")
        .unwrap()
        .items
    {
        relationship.target_mode = Some("External".into());
        relationship.target = "file:///C:/data/book.xlsx".into();
    }
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    let mut doc = Document::from_bytes(&out.into_inner()).unwrap();
    let before = doc.to_bytes().unwrap();

    let error = doc
        .replace_chart_data(1, &two_categories())
        .unwrap_err()
        .to_string();
    assert!(error.contains("outside the document"), "{error}");
    assert_eq!(doc.to_bytes().unwrap(), before);
}

#[test]
fn chart_data_that_cannot_be_drawn_is_refused_without_a_change() {
    let valid = ChartData {
        categories: vec!["a".into(), "b".into()],
        series: vec![("s".into(), vec![1.0, 2.0])],
        ..ChartData::default()
    };
    let cases = [
        (
            "no category",
            ChartKind::Bar,
            Length::inches(4.0),
            ChartData {
                categories: Vec::new(),
                series: vec![("s".into(), Vec::new())],
                ..ChartData::default()
            },
        ),
        (
            "more values than categories",
            ChartKind::Bar,
            Length::inches(4.0),
            ChartData {
                series: vec![("s".into(), vec![1.0, 2.0, 3.0])],
                ..valid.clone()
            },
        ),
        (
            "a text category on a scatter chart",
            ChartKind::Scatter,
            Length::inches(4.0),
            valid.clone(),
        ),
        (
            "a zero width",
            ChartKind::Bar,
            Length::emu(0),
            valid.clone(),
        ),
    ];
    let mut doc = doc_with(&["Intro"]);
    let before = doc.to_bytes().unwrap();
    for (case, kind, width, data) in cases {
        assert!(
            doc.add_chart(kind, width, Length::inches(3.0), &data)
                .is_err(),
            "{case} is accepted"
        );
        assert_eq!(doc.to_bytes().unwrap(), before, "{case} changed the file");
    }
    assert!(doc.charts().unwrap().is_empty());
}

#[test]
fn the_image_list_leaves_out_charts() {
    let data = ChartData {
        categories: vec!["a".into()],
        series: vec![("s".into(), vec![1.0])],
        ..ChartData::default()
    };
    let mut doc = doc_with(&["Intro"]);
    doc.add_picture(
        &png(2, 2, 9),
        "p.png",
        Length::inches(1.0),
        Length::inches(1.0),
    );
    doc.add_chart(
        ChartKind::Bar,
        Length::inches(4.0),
        Length::inches(3.0),
        &data,
    )
    .unwrap();
    let doc = reopen(&mut doc);

    let pictures: Vec<_> = doc
        .pictures()
        .unwrap()
        .into_iter()
        .map(|picture| picture.relationship_id)
        .collect();
    assert_eq!(pictures.len(), 1);
    let images: Vec<_> = doc
        .images()
        .into_iter()
        .map(|image| image.embed_id)
        .collect();
    assert!(images.contains(&pictures[0]), "{images:?}");
    assert!(
        images.iter().all(|id| !id.is_empty()),
        "images() lists a drawing that shows no picture: {images:?}"
    );
    // A chart listed under an id of its own is still not a picture.
    assert_eq!(images, pictures);
}

// ---- Watermarks ----

#[test]
fn an_image_watermark_shows_its_picture_from_the_header() {
    let image = png(6, 4, 200);
    let mut doc = doc_with(&["Body"]);
    doc.set_image_watermark(&image, "mark.png", Length::inches(3.0), Length::inches(2.0))
        .unwrap();
    let mut doc = reopen(&mut doc);

    assert_eq!(texts(&doc), ["Body"]);
    let header = header_story(&doc).part_name().to_owned();
    let saved = Saved::of(&mut doc);
    let xml = saved.xml(&header);
    // A VML shape whose image comes through the header's own relationship.
    let shape = element(&xml, "v:shape");
    let ids = values(shape, "r:id");
    assert_eq!(ids.len(), 1, "{shape}");
    let relationships = saved.relationships(&header, IMAGE);
    let target = relationships
        .get(ids[0])
        .unwrap_or_else(|| panic!("{} is not an image relationship of {header}", ids[0]));
    assert_eq!(saved.part(target), Some(image.as_slice()));
    assert!(shape.contains("width:216pt;height:144pt"), "{shape}");
}

#[test]
fn watermark_settings_out_of_range_are_refused_without_a_change() {
    let mut doc = doc_with(&["Body"]);
    let before = doc.to_bytes().unwrap();
    let image = png(2, 2, 1);
    let text = |options: TextWatermarkOptions| options;
    let picture = ImageWatermarkOptions {
        width: Length::inches(4.0),
        height: Length::inches(2.0),
        rotation_degrees: 0.0,
        opacity: 0.5,
    };
    let text_cases = [
        (
            "an opacity over one",
            text(TextWatermarkOptions {
                opacity: 1.5,
                ..TextWatermarkOptions::default()
            }),
        ),
        (
            "a colour that is not hexadecimal",
            text(TextWatermarkOptions {
                color: "grey".into(),
                ..TextWatermarkOptions::default()
            }),
        ),
        (
            "a zero height",
            text(TextWatermarkOptions {
                height: Length::emu(0),
                ..TextWatermarkOptions::default()
            }),
        ),
    ];
    for (case, options) in text_cases {
        assert!(
            doc.set_text_watermark_for(0, HdrFtrType::Default, "DRAFT", options.clone())
                .is_err(),
            "text watermark with {case} is accepted"
        );
        assert!(
            doc.set_drawingml_text_watermark_for(
                0,
                HdrFtrType::Default,
                "DRAFT",
                options,
                Length::pt(40.0)
            )
            .is_err(),
            "DrawingML text watermark with {case} is accepted"
        );
        assert_eq!(doc.to_bytes().unwrap(), before, "{case} changed the file");
    }
    let picture_cases = [
        (
            "a negative opacity",
            &image[..],
            ImageWatermarkOptions {
                opacity: -0.1,
                ..picture.clone()
            },
        ),
        (
            "a zero width",
            &image[..],
            ImageWatermarkOptions {
                width: Length::emu(0),
                ..picture.clone()
            },
        ),
        (
            "bytes that are not an image",
            b"not an image".as_slice(),
            picture.clone(),
        ),
    ];
    for (case, bytes, options) in picture_cases {
        assert!(
            doc.set_drawingml_image_watermark_for(
                0,
                HdrFtrType::Default,
                bytes,
                "mark.png",
                options
            )
            .is_err(),
            "image watermark with {case} is accepted"
        );
        assert_eq!(doc.to_bytes().unwrap(), before, "{case} changed the file");
    }
    assert!(
        doc.set_image_watermark(&image, "mark.png", Length::inches(1.0), Length::emu(0))
            .is_err()
    );
    assert_eq!(doc.to_bytes().unwrap(), before, "set_image_watermark");
}

// ---- The corpus ----

const LINKED_IMAGE: &str = "file:///C:/Images/logo.png";

/// `bytes` with the first picture of `part` linked ("Link to File"): its
/// blip names an External image relationship with `r:link`, and its media
/// part is gone. Returns the bytes and the linked relationship id.
fn link_first_picture(bytes: Vec<u8>, part: &str) -> (Vec<u8>, String) {
    let mut package = OpcPackage::from_reader(Cursor::new(bytes)).unwrap();
    let xml = String::from_utf8(package.get_part(part).unwrap().to_vec()).unwrap();
    let start = xml.find("r:embed=\"").unwrap() + "r:embed=\"".len();
    let embedded = xml[start..start + xml[start..].find('"').unwrap()].to_owned();
    let relationships = package.get_part_rels_mut(part).unwrap();
    let media = relationships.get_by_id(&embedded).unwrap().target.clone();
    relationships
        .items
        .retain(|relationship| relationship.id != embedded);
    let linked = relationships.add_external(
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image",
        LINKED_IMAGE,
    );
    package.remove_part(&OpcPackage::resolve_rel_target(part, &media));
    package.set_part(
        part,
        xml.replace(
            &format!("r:embed=\"{embedded}\""),
            &format!("r:link=\"{linked}\""),
        )
        .into_bytes(),
    );
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    (out.into_inner(), linked)
}

/// A document whose only picture is linked.
fn linked_picture_document() -> Document {
    let mut doc = Document::new();
    doc.add_paragraph("Logo ");
    doc.add_picture(
        &png(2, 2, 9),
        "logo.png",
        Length::inches(1.0),
        Length::inches(1.0),
    );
    let (bytes, _) = link_first_picture(doc.to_bytes().unwrap(), "/word/document.xml");
    Document::from_bytes(&bytes).unwrap()
}

#[test]
fn a_picture_control_takes_the_linked_picture_it_holds() {
    let mut doc = Document::new();
    doc.add_picture(
        &png(2, 2, 9),
        "logo.png",
        Length::inches(1.0),
        Length::inches(1.0),
    );
    let mut package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    let main = String::from_utf8(package.get_part("/word/document.xml").unwrap().to_vec()).unwrap();
    let start = main.rfind("<w:p>").or_else(|| main.rfind("<w:p ")).unwrap();
    let end = main[start..].find("</w:p>").unwrap() + start + "</w:p>".len();
    let wrapped = format!(
        "{}<w:sdt><w:sdtPr><w:tag w:val=\"logo\"/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>{}",
        &main[..start],
        &main[start..end],
        &main[end..]
    );
    package.set_part("/word/document.xml", wrapped.into_bytes());
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    let (bytes, linked) = link_first_picture(out.into_inner(), "/word/document.xml");
    let mut doc = Document::from_bytes(&bytes).unwrap();
    let location = doc
        .story_item_snapshots()
        .unwrap()
        .into_iter()
        .find(|item| {
            item.location().item_kind() == StoryItemKind::ContentControl && item.is_direct_child()
        })
        .map(|item| item.location().clone())
        .expect("the control");
    doc.set_content_control_type(
        &location,
        ContentControlTypePayload::Picture {
            relationship_id: linked,
        },
    )
    .unwrap();
    let doc = reopen(&mut doc);
    assert_eq!(
        doc.pictures().unwrap()[0].external_url.as_deref(),
        Some(LINKED_IMAGE)
    );
}

#[test]
fn a_removed_picture_leaves_a_document_saved_as_a_template() {
    let mut doc = doc_with(&["Body"]);
    doc.add_picture(
        &png(2, 2, 66),
        "gone.png",
        Length::inches(1.0),
        Length::inches(1.0),
    );
    let mut doc = reopen(&mut doc);
    let picture = doc.pictures().unwrap().remove(0);
    doc.remove_content_at(&picture.location).unwrap();
    let path = std::env::temp_dir().join(format!(
        "oxoffice-removed-picture-{}.dotx",
        std::process::id()
    ));
    doc.save(&path).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    let package = OpcPackage::from_reader(Cursor::new(bytes)).unwrap();
    assert!(
        !package
            .parts
            .keys()
            .any(|part| part.starts_with("/word/media/"))
    );
    let images = package
        .get_part_rels("/word/document.xml")
        .map_or(0, |relationships| {
            relationships.get_all_by_type(IMAGE).len()
        });
    assert_eq!(images, 0);
}

// ---- Linked pictures in a comparison ----

/// `original` redlined into `edited`, saved and reopened.
fn compared(mut original: Document, edited: &Document) -> Document {
    let diagnostics = original
        .compare(edited, "Reviewer", "2026-11-21T09:00:00Z")
        .unwrap();
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    reopen(&mut original)
}

/// The External addresses of the pictures of `doc`, saved with every
/// revision accepted, or rejected.
fn resolved_picture_addresses(doc: &mut Document, accept: bool) -> Vec<Option<String>> {
    let mut copy = reopen(doc);
    if accept {
        copy.accept_all().unwrap();
    } else {
        copy.reject_all().unwrap();
    }
    reopen(&mut copy)
        .pictures()
        .unwrap()
        .into_iter()
        .map(|picture| picture.external_url)
        .collect()
}

#[test]
fn a_linked_picture_added_in_a_comparison_keeps_its_address() {
    // The original holds hyperlinks, one under the relationship id of the
    // linked picture of the edited version.
    let edited = linked_picture_document();
    let linked = edited.pictures().unwrap()[0].relationship_id.clone();
    let mut original = Document::new();
    let mut links = Vec::new();
    while !links.contains(&linked) {
        assert!(links.len() < 10, "{linked} is a hyperlink id: {links:?}");
        links.push(
            original.add_hyperlink_relationship(&format!("https://example.com/{}", links.len())),
        );
    }
    let mut paragraph = original.add_paragraph("Logo ");
    for (index, link) in links.iter().enumerate() {
        paragraph.add_hyperlink(&format!("site {index} "), link);
    }
    let mut doc = compared(original, &edited);
    let pictures = doc.pictures().unwrap();
    assert_eq!(pictures.len(), 1);
    assert_eq!(pictures[0].external_url.as_deref(), Some(LINKED_IMAGE));
    assert_eq!(
        resolved_picture_addresses(&mut doc, true),
        [Some(LINKED_IMAGE.to_owned())]
    );
    assert_eq!(resolved_picture_addresses(&mut doc, false), []);
}

/// Where a relationship of [`pictures_document`] points.
#[derive(Clone, Copy)]
enum PictureTarget {
    /// A media part of this name holding a PNG of this grey.
    Media(&'static str, u8),
    /// An External address.
    Address(&'static str),
}

/// Where [`pictures_document`] puts its pictures.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Placement {
    Body,
    /// The default header.
    Header,
}

/// A document holding one picture paragraph per `(attribute, relationship
/// id)` of `pictures` (`r:embed` or `r:link`) where `placement` says, then
/// a text paragraph, with the image relationships of `relationships`.
fn pictures_document(
    placement: Placement,
    pictures: &[(&str, &str)],
    relationships: &[(&str, PictureTarget)],
) -> Document {
    let in_header = placement == Placement::Header;
    let body = pictures
        .iter()
        .enumerate()
        .map(|(index, (attribute, id))| {
            format!(
                concat!(
                    r#"<w:p><w:r><w:drawing>"#,
                    r#"<wp:inline xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing">"#,
                    r#"<wp:extent cx="91440" cy="91440"/><wp:docPr id="{n}" name="Picture {n}"/>"#,
                    r#"<a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">"#,
                    r#"<a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture">"#,
                    r#"<pic:pic xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture">"#,
                    r#"<pic:nvPicPr><pic:cNvPr id="{n}" name="Picture {n}"/><pic:cNvPicPr/></pic:nvPicPr>"#,
                    r#"<pic:blipFill><a:blip xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" {attribute}="{id}"/></pic:blipFill><pic:spPr/></pic:pic>"#,
                    r#"</a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
                ),
                n = index + 1,
                attribute = attribute,
                id = id
            )
        })
        .collect::<String>()
        + "<w:p><w:r><w:t>end</w:t></w:r></w:p>";
    let mut doc = if in_header {
        let mut doc = doc_with(&["body"]);
        doc.set_header("header");
        doc
    } else {
        doc_with_body(&body)
    };
    let mut package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    let owner = if in_header {
        let owner = package
            .parts
            .keys()
            .find(|name| name.starts_with("/word/header"))
            .cloned()
            .expect("a header part");
        let xml = String::from_utf8(package.get_part(&owner).unwrap().to_vec()).unwrap();
        let start = xml.find("<w:p>").or_else(|| xml.find("<w:p ")).unwrap();
        let end = xml.rfind("</w:hdr>").unwrap();
        package.set_part(
            &owner,
            format!("{}{body}{}", &xml[..start], &xml[end..]).into_bytes(),
        );
        owner
    } else {
        "/word/document.xml".to_owned()
    };
    package.content_types.add_default("png", "image/png");
    for (id, target) in relationships {
        let relationships = package.get_or_create_part_rels(&owner);
        match target {
            PictureTarget::Media(name, grey) => {
                relationships.add_with_id(id, IMAGE, &format!("media/{name}"));
                package.set_part(&format!("/word/media/{name}"), png(2, 2, *grey));
            }
            PictureTarget::Address(address) => relationships.items.push(Relationship {
                id: (*id).to_owned(),
                rel_type: IMAGE.to_owned(),
                target: (*address).to_owned(),
                target_mode: Some("External".to_owned()),
            }),
        }
    }
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    Document::from_bytes(&out.into_inner()).unwrap()
}

/// The story and kind of each revision of `doc`, every story included.
fn story_revision_kinds(doc: &Document) -> Vec<(StoryKind, RevisionKind)> {
    doc.story_revisions()
        .unwrap()
        .into_iter()
        .map(|revision| (revision.story().kind(), revision.kind()))
        .collect()
}

/// The bytes or address each picture of the saved `doc` shows, in order,
/// with every revision accepted or rejected.
fn resolved_pictures(doc: &mut Document, accept: bool) -> Vec<String> {
    let mut copy = reopen(doc);
    if accept {
        copy.accept_all().unwrap();
    } else {
        copy.reject_all().unwrap();
    }
    picture_payloads(&mut reopen(&mut copy))
}

/// The bytes (as their length and sum) or address each picture of `doc` shows.
fn picture_payloads(doc: &mut Document) -> Vec<String> {
    let package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    let mut owners = package
        .parts
        .keys()
        .filter(|name| name == &"/word/document.xml" || name.starts_with("/word/header"))
        .cloned()
        .collect::<Vec<_>>();
    owners.sort();
    let mut payloads = Vec::new();
    for owner in owners {
        let xml = String::from_utf8(package.get_part(&owner).unwrap().to_vec()).unwrap();
        for piece in xml.split("<a:blip ").skip(1) {
            let at = piece
                .find("r:embed=\"")
                .or_else(|| piece.find("r:link=\""))
                .unwrap();
            let rest = &piece[at..];
            let rest = &rest[rest.find('"').unwrap() + 1..];
            let id = &rest[..rest.find('"').unwrap()];
            let relationship = package
                .get_part_rels(&owner)
                .and_then(|relationships| relationships.get_by_id(id))
                .unwrap_or_else(|| panic!("{owner}: {id} names no relationship"));
            payloads.push(if relationship.target_mode.as_deref() == Some("External") {
                relationship.target.clone()
            } else {
                let bytes = package
                    .get_part(&OpcPackage::resolve_rel_target(
                        &owner,
                        &relationship.target,
                    ))
                    .unwrap();
                format!(
                    "{} bytes, sum {}",
                    bytes.len(),
                    bytes.iter().map(|&byte| u64::from(byte)).sum::<u64>()
                )
            });
        }
    }
    payloads
}

/// The pictures and relationships of one version for [`pictures_document`].
type Version<'a> = (&'a [(&'a str, &'a str)], &'a [(&'a str, PictureTarget)]);

#[test]
fn pictures_reaching_the_same_image_through_other_relationships_are_no_change() {
    use PictureTarget::{Address, Media};
    const SITE: &str = "https://images.example/logo.png";
    for placement in [Placement::Body, Placement::Header] {
        let cases: [[Version; 2]; 4] = [
            // One shared embedded image against one relationship each, to
            // one media part and to two equal ones.
            [
                (
                    &[("r:embed", "rIdShared"), ("r:embed", "rIdShared")],
                    &[("rIdShared", Media("one.png", 40))],
                ),
                (
                    &[("r:embed", "rIdShared"), ("r:embed", "rIdOther")],
                    &[
                        ("rIdShared", Media("one.png", 40)),
                        ("rIdOther", Media("two.png", 40)),
                    ],
                ),
            ],
            // The other way round.
            [
                (
                    &[("r:embed", "rIdA"), ("r:embed", "rIdB")],
                    &[
                        ("rIdA", Media("one.png", 40)),
                        ("rIdB", Media("one.png", 40)),
                    ],
                ),
                (
                    &[("r:embed", "rIdC"), ("r:embed", "rIdC")],
                    &[("rIdC", Media("one.png", 40))],
                ),
            ],
            // One shared linked address against one relationship each, and
            // the other way round.
            [
                (
                    &[("r:link", "rIdShared"), ("r:link", "rIdShared")],
                    &[("rIdShared", Address(SITE))],
                ),
                (
                    &[("r:link", "rIdShared"), ("r:link", "rIdOther")],
                    &[("rIdShared", Address(SITE)), ("rIdOther", Address(SITE))],
                ),
            ],
            [
                (
                    &[("r:link", "rIdA"), ("r:link", "rIdB")],
                    &[("rIdA", Address(SITE)), ("rIdB", Address(SITE))],
                ),
                (
                    &[("r:link", "rIdC"), ("r:link", "rIdC")],
                    &[("rIdC", Address(SITE))],
                ),
            ],
        ];
        for (
            index,
            [
                (pictures, relationships),
                (edited_pictures, edited_relationships),
            ],
        ) in cases.into_iter().enumerate()
        {
            let original = pictures_document(placement, pictures, relationships);
            let edited = pictures_document(placement, edited_pictures, edited_relationships);
            let mut doc = compared(original, &edited);
            assert_eq!(
                story_revision_kinds(&doc),
                [],
                "case {index}, {placement:?}"
            );
            let shown = picture_payloads(&mut doc);
            assert_eq!(shown.len(), 2);
            assert_eq!(shown[0], shown[1], "case {index}, {placement:?}");
        }
    }
}

#[test]
fn a_copied_chart_keeps_its_own_chart_part_once_accepted() {
    let data = ChartData {
        categories: vec!["Q1".into(), "Q2".into()],
        series: vec![("s".into(), vec![1.0, 2.0])],
        ..ChartData::default()
    };
    let with_charts = |count: usize| {
        let mut doc = doc_with(&["sales"]);
        for _ in 0..count {
            doc.add_chart(
                ChartKind::Bar,
                Length::inches(4.0),
                Length::inches(3.0),
                &data,
            )
            .unwrap();
        }
        reopen(&mut doc)
    };
    // The copy's relationship listed after the chart's, and before it.
    for copy_first in [false, true] {
        let mut edited = with_charts(2);
        if copy_first {
            let mut package =
                OpcPackage::from_reader(Cursor::new(edited.to_bytes().unwrap())).unwrap();
            let relationships = package.get_part_rels_mut("/word/document.xml").unwrap();
            let charts = relationships
                .items
                .iter()
                .enumerate()
                .filter(|(_, relationship)| relationship.rel_type == CHART)
                .map(|(index, _)| index)
                .collect::<Vec<_>>();
            relationships.items.swap(charts[0], charts[1]);
            let mut out = Cursor::new(Vec::new());
            package.write_to(&mut out).unwrap();
            edited = Document::from_bytes(&out.into_inner()).unwrap();
        }
        let mut doc = compared(with_charts(1), &edited);
        assert!(
            story_revision_kinds(&doc)
                .iter()
                .all(|(_, kind)| *kind == RevisionKind::Insertion),
            "copy first {copy_first}: {:?}",
            story_revision_kinds(&doc)
        );
        let mut accepted = reopen(&mut doc);
        accepted.accept_all().unwrap();
        let package =
            OpcPackage::from_reader(Cursor::new(reopen(&mut accepted).to_bytes().unwrap()))
                .unwrap();
        let mut targets = package
            .get_part_rels("/word/document.xml")
            .unwrap()
            .get_all_by_type(CHART)
            .into_iter()
            .map(|relationship| relationship.target.clone())
            .collect::<Vec<_>>();
        targets.sort();
        targets.dedup();
        assert_eq!(targets.len(), 2, "copy first {copy_first}: {targets:?}");
    }
}

/// The parts and relationship targets of the saved `doc`, by ZIP entry name.
fn saved_entries(doc: &mut Document) -> BTreeMap<String, String> {
    crate::support::package_parts(&doc.to_bytes().unwrap())
        .into_iter()
        .map(|(name, bytes)| (name, String::from_utf8_lossy(&bytes).into_owned()))
        .collect()
}

#[test]
fn removed_content_leaves_no_chart_link_or_note_link_behind() {
    // A chart (and its embedded workbook) cut out of the body.
    let mut doc = doc_with(&["kept"]);
    let data = ChartData {
        categories: vec!["Q1".into(), "Q2".into()],
        series: vec![("s".into(), vec![1.0, 2.0])],
        ..ChartData::default()
    };
    doc.add_chart(
        ChartKind::Bar,
        Length::inches(4.0),
        Length::inches(3.0),
        &data,
    )
    .unwrap();
    let mut doc = reopen(&mut doc);
    let body = doc
        .stories()
        .unwrap()
        .into_iter()
        .find(|s| s.kind() == StoryKind::Body)
        .unwrap();
    let chart = doc.story_items(&body).unwrap()[1].location().clone();
    doc.remove_content_at(&chart).unwrap();
    let entries = saved_entries(&mut doc);
    assert!(
        !entries
            .keys()
            .any(|name| name.contains("chart") || name.contains("embeddings")),
        "{:?}",
        entries.keys().collect::<Vec<_>>()
    );
    // A link cut out of the body.
    let mut doc = doc_with(&["kept", ""]);
    doc.append_hyperlink("site", "https://gone.example/");
    let mut doc = reopen(&mut doc);
    let body = doc
        .stories()
        .unwrap()
        .into_iter()
        .find(|s| s.kind() == StoryKind::Body)
        .unwrap();
    let linked = doc.story_items(&body).unwrap()[1].location().clone();
    doc.remove_content_at(&linked).unwrap();
    assert!(!saved_entries(&mut doc)["word/_rels/document.xml.rels"].contains("gone.example"));
    // A footnote holding a link, removed.
    let mut doc = doc_with(&["noted"]);
    let id = doc.add_footnote("note");
    let mut doc = reopen(&mut doc);
    let mut package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    let notes =
        String::from_utf8(package.get_part("/word/footnotes.xml").unwrap().to_vec()).unwrap();
    let at = notes.rfind("</w:p>").unwrap();
    package.set_part(
        "/word/footnotes.xml",
        format!(
            r#"{}<w:hyperlink xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rIdNoteLink"><w:r><w:t>link</w:t></w:r></w:hyperlink>{}"#,
            &notes[..at],
            &notes[at..]
        )
        .into_bytes(),
    );
    package
        .get_or_create_part_rels("/word/footnotes.xml")
        .items
        .push(Relationship {
            id: "rIdNoteLink".into(),
            rel_type:
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink"
                    .into(),
            target: "https://note.example/".into(),
            target_mode: Some("External".into()),
        });
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    let mut doc = Document::from_bytes(&out.into_inner()).unwrap();
    doc.remove_footnote(id).unwrap();
    let entries = saved_entries(&mut doc);
    assert!(
        !entries
            .get("word/_rels/footnotes.xml.rels")
            .is_some_and(|rels| rels.contains("note.example"))
    );
}

#[test]
fn a_raw_header_replaced_on_a_reopened_file_leaves_no_old_picture() {
    let header = |rid: &str| {
        format!(
            r#"<w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:v="urn:schemas-microsoft-com:vml"><w:p><w:r><w:pict><v:shape style="width:10pt;height:10pt"><v:imagedata r:id="{rid}"/></v:shape></w:pict></w:r></w:p></w:hdr>"#
        )
        .into_bytes()
    };
    let mut doc = doc_with(&["body"]);
    doc.set_raw_header_with_images(
        header("rIdA"),
        &[("rIdA", &png(2, 2, 10), "first.png")],
        HdrFtrType::Default,
    );
    let mut doc = reopen(&mut doc);
    doc.set_raw_header_with_images(
        header("rIdB"),
        &[("rIdB", &png(2, 2, 20), "second.png")],
        HdrFtrType::Default,
    );
    let media: Vec<_> = saved_entries(&mut doc)
        .into_keys()
        .filter(|name| name.starts_with("word/media/"))
        .collect();
    assert_eq!(media.len(), 1, "{media:?}");
}

#[test]
fn a_cut_picture_comes_back_after_its_other_occurrence_goes() {
    // Two pictures share one relationship, as Word writes a duplicated one.
    let picture = |name: &str| {
        format!(
            concat!(
                r#"<w:p>"#,
                r#"<w:r><w:drawing><wp:inline><wp:extent cx="91440" cy="91440"/><wp:docPr id="{id}" name="{name}"/>"#,
                r#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture">"#,
                r#"<pic:pic><pic:nvPicPr><pic:cNvPr id="{id}" name="{name}"/><pic:cNvPicPr/></pic:nvPicPr>"#,
                r#"<pic:blipFill><a:blip r:embed="rIdShared"/></pic:blipFill><pic:spPr/></pic:pic>"#,
                r#"</a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
            ),
            id = if name == "first" { 1 } else { 2 },
            name = name
        )
    };
    let mut doc = doc_with_body(&format!(
        "{}{}<w:p><w:r><w:t>end</w:t></w:r></w:p>",
        picture("first"),
        picture("second")
    ));
    let mut package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    package.set_part("/word/media/shared.png", png(2, 2, 40));
    package.content_types.add_default("png", "image/png");
    package
        .get_or_create_part_rels("/word/document.xml")
        .add_with_id("rIdShared", IMAGE, "media/shared.png");
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    let mut doc = Document::from_bytes(&out.into_inner()).unwrap();
    let story = doc
        .stories()
        .unwrap()
        .into_iter()
        .find(|s| s.kind() == StoryKind::Body)
        .unwrap();
    let first = doc.story_items(&story).unwrap()[0].location().clone();
    let fragment = doc.remove_content_at(&first).unwrap();
    {
        let mut paragraph = doc.paragraph_mut(0).expect("the second picture");
        let runs = paragraph.runs().count();
        for run in (0..runs).rev() {
            paragraph.remove_run(run).unwrap();
        }
    }
    for _ in 0..2 {
        doc.to_bytes().unwrap();
    }
    let story = doc
        .stories()
        .unwrap()
        .into_iter()
        .find(|s| s.kind() == StoryKind::Body)
        .unwrap();
    doc.insert_content(&oxoffice_docx::ContentLocation::end(story), fragment)
        .expect("the cut picture comes back");
    assert!(saved_entries(&mut doc).contains_key("word/media/shared.png"));
}

/// `doc` with each body picture as the result of an `INCLUDEPICTURE` field.
fn as_included_pictures(doc: Document) -> Document {
    as_included_first_pictures(doc, usize::MAX)
}

/// `doc` with its first `count` pictures shown as the results of
/// INCLUDEPICTURE fields, the others left plain.
fn as_included_first_pictures(doc: Document, count: usize) -> Document {
    let mut doc = doc;
    let mut package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    let xml = String::from_utf8(package.get_part("/word/document.xml").unwrap().to_vec()).unwrap();
    let xml = xml
        .replacen(
            "<w:p><w:r><w:drawing>",
            r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> INCLUDEPICTURE "logo.png" \* MERGEFORMAT </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:drawing>"#,
            count,
        )
        .replacen(
            "</w:drawing></w:r></w:p>",
            r#"</w:drawing></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
            count,
        );
    assert!(xml.contains("INCLUDEPICTURE"), "{xml}");
    package.set_part("/word/document.xml", xml.into_bytes());
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    Document::from_bytes(&out.into_inner()).unwrap()
}

#[test]
fn a_picture_shown_by_a_field_result_is_resized_with_the_plain_ones() {
    // The first picture is the result of an INCLUDEPICTURE field, the second
    // a plain drawing of the same image: a resize by relationship reaches both.
    let mut doc = as_included_first_pictures(
        pictures_document(
            Placement::Body,
            &[("r:embed", "rIdShared"), ("r:embed", "rIdShared")],
            &[("rIdShared", PictureTarget::Media("one.png", 40))],
        ),
        1,
    );
    assert_eq!(
        doc.set_picture_size("rIdShared", Length::emu(182_880), Length::emu(91_440))
            .unwrap(),
        2
    );
    let doc = reopen(&mut doc);
    let xml = doc.part_xml("word/document.xml").unwrap();
    assert!(xml.contains("INCLUDEPICTURE"), "{xml}");
    assert_eq!(xml.matches(r#"cx="182880""#).count(), 2, "{xml}");
    // Only field results: the walk still finds them.
    let mut doc = as_included_pictures(pictures_document(
        Placement::Body,
        &[("r:embed", "rIdShared")],
        &[("rIdShared", PictureTarget::Media("one.png", 40))],
    ));
    assert_eq!(
        doc.set_picture_size("rIdShared", Length::emu(182_880), Length::emu(91_440))
            .unwrap(),
        1
    );
}

#[test]
fn pictures_shown_by_include_picture_fields_are_compared_by_what_they_show() {
    // Each picture is the result of an INCLUDEPICTURE field: the comparison
    // renumbers the drawings it writes, which is no change.
    use PictureTarget::Media;
    // The same image through another relationship: no change.
    let original = as_included_pictures(pictures_document(
        Placement::Body,
        &[("r:embed", "rIdShared"), ("r:embed", "rIdShared")],
        &[("rIdShared", Media("one.png", 40))],
    ));
    let edited = as_included_pictures(pictures_document(
        Placement::Body,
        &[("r:embed", "rIdShared"), ("r:embed", "rIdOther")],
        &[
            ("rIdShared", Media("one.png", 40)),
            ("rIdOther", Media("two.png", 40)),
        ],
    ));
    let mut doc = compared(original, &edited);
    assert_eq!(story_revision_kinds(&doc), []);
    let shown = picture_payloads(&mut doc);
    assert_eq!(shown[0], shown[1]);
    // Another image.
    let original = || {
        as_included_pictures(pictures_document(
            Placement::Body,
            &[("r:embed", "rId5")],
            &[("rId5", Media("one.png", 40))],
        ))
    };
    let mut edited = as_included_pictures(pictures_document(
        Placement::Body,
        &[("r:embed", "rId5")],
        &[("rId5", Media("one.png", 90))],
    ));
    let mut doc = compared(original(), &edited);
    assert_eq!(
        resolved_pictures(&mut doc, true),
        picture_payloads(&mut edited)
    );
    assert_eq!(
        resolved_pictures(&mut doc, false),
        picture_payloads(&mut original())
    );
}

// ---- SVG, and pictures the render cannot draw ----

const SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><rect width="2" height="2" fill="red"/></svg>"#;

/// The text of one part of the saved `doc`.
fn saved_part(doc: &mut Document, name: &str) -> String {
    let package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    String::from_utf8(package.get_part(name).unwrap().to_vec()).unwrap()
}

/// The PDF of `doc` and the notes that say content was left out.
fn render_notes(doc: &Document) -> (Vec<u8>, Vec<String>) {
    let (pdf, notes) = doc
        .to_pdf_with_diagnostics(&[], oxoffice_docx::RenderOptions::default())
        .unwrap();
    let notes = notes
        .into_iter()
        .filter(|note| note.is_left_out())
        .map(|note| note.message)
        .collect();
    (pdf, notes)
}

fn has_image(pdf: &[u8]) -> bool {
    String::from_utf8_lossy(pdf).contains("/Subtype /Image")
}

#[test]
fn an_added_svg_is_written_as_word_writes_it_and_renders_without_a_note() {
    let mut doc = Document::new();
    doc.add_picture(
        SVG,
        "logo.svg",
        Length::emu(EMU_PER_INCH),
        Length::emu(EMU_PER_INCH),
    );
    let mut doc = reopen(&mut doc);
    let body = saved_part(&mut doc, "/word/document.xml");
    assert!(
        body.contains("{96DAC541-7B7A-43D3-8B79-37D633B846F1}"),
        "{body}"
    );
    assert!(body.contains("svgBlip"), "{body}");
    let package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    // The PNG fallback is numbered first, the SVG second, both under the
    // ordinary image relationship type.
    assert!(package.get_part("/word/media/image1.png").is_some());
    assert_eq!(package.get_part("/word/media/image2.svg"), Some(SVG));
    let rels = package.get_part_rels("/word/document.xml").unwrap();
    assert_eq!(
        rels.items
            .iter()
            .filter(|rel| rel.rel_type == IMAGE)
            .count(),
        2
    );
    assert_eq!(
        package
            .content_types
            .content_type_for("/word/media/image2.svg"),
        Some("image/svg+xml")
    );
    // The fallback is 192 dpi at the displayed size: 192 px for one inch.
    let png = package.get_part("/word/media/image1.png").unwrap();
    assert_eq!(&png[16..24], &[0, 0, 0, 192, 0, 0, 0, 192]);
    let (pdf, notes) = render_notes(&doc);
    assert!(notes.is_empty(), "{notes:?}");
    assert!(has_image(&pdf));
}

#[test]
fn a_picture_with_only_an_svg_blip_is_drawn_from_the_svg() {
    let mut doc = Document::new();
    doc.add_picture(
        SVG,
        "logo.svg",
        Length::emu(EMU_PER_INCH),
        Length::emu(EMU_PER_INCH),
    );
    let mut doc = reopen(&mut doc);
    let mut package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    let body = saved_part(&mut doc, "/word/document.xml");
    let start = body.find("<a:blip ").expect("a blip");
    let end = body[start..].find('>').unwrap() + start;
    let stripped = format!("{}<a:blip{}", &body[..start], &body[end..]);
    package.set_part("/word/document.xml", stripped.into_bytes());
    let mut bytes = Cursor::new(Vec::new());
    package.write_to(&mut bytes).unwrap();
    let doc = Document::from_bytes(&bytes.into_inner()).unwrap();
    let (pdf, notes) = render_notes(&doc);
    assert!(notes.is_empty(), "{notes:?}");
    assert!(has_image(&pdf));
    // Drawn at the size it is shown (one inch, 192 dpi), not the 2 px the SVG declares.
    let pictures = oxoffice_render_test::pdf::Pdf::read(&pdf).pictures(0);
    assert_eq!(pictures.len(), 1);
    assert_eq!(pictures[0].pixels, (192, 192), "{:?}", pictures[0].pixels);
}

#[test]
fn a_picture_the_render_cannot_decode_is_named_with_its_page_and_why() {
    let mut broken = png(4, 4, 90);
    let idat = broken.windows(4).position(|w| w == b"IDAT").unwrap() + 4;
    broken[idat..idat + 6].fill(0xFF);
    let mut doc = Document::new();
    doc.add_picture(
        &broken,
        "broken.png",
        Length::emu(EMU_PER_INCH),
        Length::emu(EMU_PER_INCH),
    );
    let doc = reopen(&mut doc);
    let (_, notes) = render_notes(&doc);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].starts_with("page 1: picture `Picture` (rId"),
        "{}",
        notes[0]
    );
    assert!(notes[0].contains("left out of the render"), "{}", notes[0]);
}

/// Every PNG under `word/media` as (width, height), and how many SVG parts
/// the saved `doc` holds and how many relationships point at one.
fn media_audit(doc: &mut Document) -> (Vec<(u32, u32)>, usize, usize) {
    let package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    let entries = package.zip_entries().unwrap();
    let mut pngs = Vec::new();
    let mut svg_parts = 0;
    let mut svg_rels = 0;
    for (name, data) in &entries {
        if name.starts_with("word/media/") && name.ends_with(".png") {
            let side = |at: usize| u32::from_be_bytes(data[at..at + 4].try_into().unwrap());
            pngs.push((side(16), side(20)));
        } else if name.starts_with("word/media/") && name.ends_with(".svg") {
            svg_parts += 1;
        } else if name.ends_with(".rels") {
            svg_rels += String::from_utf8_lossy(data).matches(".svg\"").count();
        }
    }
    (pngs, svg_parts, svg_rels)
}

/// An SVG added through any route is written in the full form: a PNG fallback
/// at 192 dpi of the displayed size, an SVG part that a relationship reaches.
#[test]
fn an_svg_added_anywhere_gets_a_fallback_at_its_displayed_size() {
    let wide = Length::emu(2 * EMU_PER_INCH);
    let high = Length::emu(EMU_PER_INCH);
    type Route = (&'static str, fn(&mut Document, Length, Length), (u32, u32));
    let routes: [Route; 4] = [
        (
            "body",
            |doc, w, h| {
                doc.add_picture(SVG, "a.svg", w, h);
            },
            (384, 192),
        ),
        (
            "header",
            |doc, w, h| doc.set_header_image(SVG, "a.svg", w, h),
            (384, 192),
        ),
        (
            "watermark",
            |doc, w, h| {
                doc.set_drawingml_image_watermark_for(
                    0,
                    HdrFtrType::Default,
                    SVG,
                    "a.svg",
                    ImageWatermarkOptions {
                        width: w,
                        height: h,
                        rotation_degrees: 0.0,
                        opacity: 1.0,
                    },
                )
                .unwrap();
            },
            (384, 192),
        ),
        (
            "background",
            |doc, _, _| {
                doc.add_background_image(SVG, "a.svg");
            },
            // Letter paper, 8.5 x 11 in.
            (1632, 2112),
        ),
    ];
    for (route, add, size) in routes {
        let mut doc = Document::new();
        add(&mut doc, wide, high);
        let mut doc = reopen(&mut doc);
        let (pngs, svg_parts, svg_rels) = media_audit(&mut doc);
        assert_eq!(pngs, vec![size], "{route}");
        assert_eq!((svg_parts, svg_rels), (1, 1), "{route}");
    }
}

/// Replacing the picture of an SVG picture keeps the pair whole or drops it.
#[test]
fn replacing_an_svg_picture_writes_a_new_pair_or_drops_the_svg() {
    let other_svg: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"><rect width="4" height="2" fill="blue"/></svg>"#;
    let rel_of_png = |doc: &mut Document| {
        let body = saved_part(doc, "/word/document.xml");
        let at = body.find("r:embed=\"").unwrap() + 9;
        body[at..body[at..].find('"').unwrap() + at].to_string()
    };
    for (replacement, svg_kept) in [(other_svg, true), (&png(4, 4, 90)[..], false)] {
        let mut doc = Document::new();
        doc.add_picture(
            SVG,
            "a.svg",
            Length::emu(2 * EMU_PER_INCH),
            Length::emu(EMU_PER_INCH),
        );
        let mut doc = reopen(&mut doc);
        let rel = rel_of_png(&mut doc);
        doc.replace_image(&rel, replacement).unwrap();
        let mut doc = reopen(&mut doc);
        let body = saved_part(&mut doc, "/word/document.xml");
        assert_eq!(body.contains("svgBlip"), svg_kept, "{body}");
        let (_, svg_parts, svg_rels) = media_audit(&mut doc);
        assert_eq!(
            (svg_parts, svg_rels),
            (svg_kept as usize, svg_kept as usize)
        );
        if svg_kept {
            let package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
            let held = package
                .zip_entries()
                .unwrap()
                .into_iter()
                .find(|(name, _)| name.ends_with(".svg"))
                .unwrap();
            assert_eq!(&held.1[..], other_svg);
        }
        let (_, notes) = render_notes(&doc);
        assert!(notes.is_empty(), "{notes:?}");
    }
}

/// Word 365 writes an extension list in `wp:docPr` before every picture: the
/// blip's own emptied list goes, the one of `wp:docPr` stays.
#[test]
fn dropping_an_svg_leaves_the_extension_list_of_the_drawing_properties() {
    let mut doc = Document::new();
    doc.add_picture(
        SVG,
        "a.svg",
        Length::emu(2 * EMU_PER_INCH),
        Length::emu(EMU_PER_INCH),
    );
    let mut doc = reopen(&mut doc);
    let body = saved_part(&mut doc, "/word/document.xml");
    let at = body.find("r:embed=\"").unwrap() + 9;
    let rel = body[at..body[at..].find('"').unwrap() + at].to_string();
    let creation = "<a:extLst><a:ext uri=\"{FF2B5EF4-FFF2-40B4-BE49-F238E27FC236}\"><a16:creationId xmlns:a16=\"http://schemas.microsoft.com/office/drawing/2014/main\" id=\"{00000000-0000-0000-0000-000000000001}\"/></a:ext></a:extLst>";
    let start = body.find("<wp:docPr").unwrap();
    let tag_end = start + body[start..].find("/>").unwrap();
    let with_creation = format!(
        "{}>{creation}</wp:docPr>{}",
        &body[..tag_end],
        &body[tag_end + 2..]
    );
    let mut package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    package.set_part("/word/document.xml", with_creation.into_bytes());
    let mut bytes = Cursor::new(Vec::new());
    package.write_to(&mut bytes).unwrap();
    let mut doc = Document::from_bytes(&bytes.into_inner()).unwrap();
    doc.replace_image(&rel, &png(4, 4, 90)).unwrap();
    let mut doc = reopen(&mut doc);
    let body = saved_part(&mut doc, "/word/document.xml");
    assert!(!body.contains("svgBlip"), "{body}");
    assert_eq!(body.matches("extLst").count(), 2, "{body}");
    assert!(body.contains("creationId"), "{body}");
}

/// An SVG embedded before its size is known (`embed_image`, then a run's
/// `add_picture`) takes its PNG fallback from the size it is shown at: 192 dpi
/// of 2 x 1 in.
#[test]
fn an_svg_embedded_before_its_size_is_known_gets_a_fallback_at_the_size_it_is_shown() {
    let mut doc = Document::new();
    let relationship = doc.embed_image(SVG, "a.svg");
    doc.add_paragraph("").add_run("").add_picture(
        &relationship,
        Length::emu(2 * EMU_PER_INCH),
        Length::emu(EMU_PER_INCH),
    );
    let mut doc = reopen(&mut doc);
    let (pngs, svg_parts, svg_rels) = media_audit(&mut doc);
    assert_eq!(pngs, vec![(384, 192)]);
    assert_eq!((svg_parts, svg_rels), (1, 1));
    let body = saved_part(&mut doc, "/word/document.xml");
    assert!(body.contains("svgBlip"), "{body}");
}

/// A raster picture that takes an SVG becomes the pair Word writes.
#[test]
fn replacing_a_raster_picture_by_an_svg_writes_the_png_and_svg_pair() {
    let mut doc = Document::new();
    doc.add_picture(
        &png(4, 4, 90),
        "dot.png",
        Length::emu(2 * EMU_PER_INCH),
        Length::emu(EMU_PER_INCH),
    );
    let mut doc = reopen(&mut doc);
    let body = saved_part(&mut doc, "/word/document.xml");
    assert!(!body.contains("svgBlip"));
    let at = body.find("r:embed=\"").unwrap() + 9;
    let rel = body[at..body[at..].find('"').unwrap() + at].to_string();
    doc.replace_image(&rel, SVG).unwrap();
    let mut doc = reopen(&mut doc);
    let body = saved_part(&mut doc, "/word/document.xml");
    assert!(body.contains("svgBlip"), "{body}");
    let (pngs, svg_parts, svg_rels) = media_audit(&mut doc);
    assert_eq!(pngs, vec![(384, 192)]);
    assert_eq!((svg_parts, svg_rels), (1, 1));
    let (_, notes) = render_notes(&doc);
    assert!(notes.is_empty(), "{notes:?}");
}

/// A grey PNG, `side` pixels square, black on its left half and white on its right.
fn halves_png(side: u32) -> Vec<u8> {
    let mut data = png(side, side, 0);
    // The rows of `png` are all one grey: rebuild the IDAT with two.
    let mut rows = Vec::new();
    for _ in 0..side {
        rows.push(0);
        rows.extend((0..side).map(|x| if x < side / 2 { 0 } else { 255 }));
    }
    let idat = data.windows(4).position(|w| w == b"IDAT").unwrap() - 4;
    let old = u32::from_be_bytes(data[idat..idat + 4].try_into().unwrap()) as usize;
    let mut chunk = Vec::new();
    let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&rows, 6);
    chunk.extend(u32::try_from(compressed.len()).unwrap().to_be_bytes());
    chunk.extend(b"IDAT");
    chunk.extend(&compressed);
    chunk.extend(crc32(&chunk[4..]).to_be_bytes());
    data.splice(idat..idat + old + 12, chunk);
    data
}

#[test]
fn a_png_over_the_decode_limit_is_drawn_at_the_size_it_is_shown_in_both_outputs() {
    // 4100 x 4100 pixels are 64.1 MiB at four bytes a pixel, over the limit;
    // the picture is one inch square: black on its left, white on its right.
    let mut doc = Document::new();
    doc.add_picture(
        &halves_png(4100),
        "big.png",
        Length::emu(EMU_PER_INCH),
        Length::emu(EMU_PER_INCH),
    );
    let doc = reopen(&mut doc);
    let pdf = doc.to_pdf_deterministic().unwrap();
    let pictures = oxoffice_render_test::pdf::Pdf::read(&pdf).pictures(0);
    assert_eq!(pictures.len(), 1);
    // 300 dpi of one inch, not one pixel and not the 4100 stored.
    assert_eq!(pictures[0].pixels, (300, 300));
    assert_eq!((pictures[0].data[0], pictures[0].data[299]), (0, 255));
    // A page image at 72 dpi: the picture is the inch under the 1 inch margins.
    let layout = doc.layout_deterministic().unwrap();
    let page = oxoffice_pdf::render_page_to_png(&layout.layout, 0, 72.0).unwrap();
    let pixels = oxoffice_render_test::fingerprint::Pixels::decode(&page);
    let at = |x: u32, y: u32| pixels.rgba[((y * pixels.width + x) * 4) as usize];
    assert!(at(85, 110) < 40, "left of the picture: {}", at(85, 110));
    assert!(at(130, 110) > 215, "right of the picture: {}", at(130, 110));
}

// ---- Pictures in text boxes and in VML ----

const NS_DECLS: &str = concat!(
    r#"xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" "#,
    r#"xmlns:w10="urn:schemas-microsoft-com:office:word" "#,
    r#"xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" "#,
    r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" "#,
    r#"xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture""#,
);

/// A document whose body is `body` with `{rid}` replaced by the relationship
/// of a 16 by 16 pixel PNG the package carries, as one the body names. The
/// body's elements carry the namespaces they use.
fn doc_with_picture_body(body: &str) -> Document {
    doc_with_image_body(&png(16, 16, 90), body)
}

/// [`doc_with_picture_body`] with this image.
fn doc_with_image_body(image: &[u8], body: &str) -> Document {
    let mut doc = Document::new();
    doc.add_picture(
        image,
        "photo.png",
        Length::emu(EMU_PER_INCH),
        Length::emu(EMU_PER_INCH),
    );
    let mut doc = reopen(&mut doc);
    let xml = saved_part(&mut doc, "/word/document.xml");
    let at = xml.find("r:embed=\"").unwrap() + "r:embed=\"".len();
    let rid = &xml[at..at + xml[at..].find('"').unwrap()];
    let body = body.replace("{rid}", rid).replace("{ns}", NS_DECLS);
    let bytes = crate::support::with_body(doc.to_bytes().unwrap(), &body);
    Document::from_bytes(&bytes).unwrap()
}

/// The page-0 pictures' rectangles (left, bottom, width, height), rounded.
fn drawn(doc: &Document) -> Vec<[i64; 4]> {
    let pdf = doc.to_pdf_deterministic().unwrap();
    oxoffice_render_test::pdf::Pdf::read(&pdf)
        .pictures(0)
        .iter()
        .map(|p| p.rect.map(|v| v.round() as i64))
        .collect()
}

fn inline_picture(rid: &str, cx: i64, cy: i64) -> String {
    cropped_inline_picture(rid, cx, cy, "")
}

/// [`inline_picture`] with `crop`, the attributes of its `a:srcRect`.
fn cropped_inline_picture(rid: &str, cx: i64, cy: i64, crop: &str) -> String {
    let source = if crop.is_empty() {
        String::new()
    } else {
        format!("<a:srcRect {crop}/>")
    };
    format!(
        concat!(
            r#"<w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/>"#,
            r#"<wp:docPr id="9" name="Picture 9"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture">"#,
            r#"<pic:pic><pic:nvPicPr><pic:cNvPr id="0" name="p"/><pic:cNvPicPr/></pic:nvPicPr>"#,
            r#"<pic:blipFill><a:blip r:embed="{rid}"/>{source}<a:stretch><a:fillRect/></a:stretch></pic:blipFill>"#,
            r#"<pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr>"#,
            r#"</pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing>"#,
        ),
        rid = rid,
        cx = cx,
        cy = cy,
        source = source,
    )
}

// Word 16.115 shows the first line of a text box of fixed size whole, however
// tall: a picture of the box's own inner height, with the line's descent under
// it, is drawn (bench file 8c010ff2c5). The lines after it that do not fit
// stay hidden.
#[test]
fn a_text_box_always_shows_its_first_line() {
    // A one inch box holds 64.8 pt of text; the picture is that high.
    let run = crate::support::text_box_run(
        7,
        &format!(
            "<w:p><w:r>{}</w:r></w:p>",
            inline_picture("{rid}", 822_960, 822_960)
        ),
    );
    let doc = doc_with_picture_body(&format!(
        "<w:p {{ns}}><w:r><w:t>Body</w:t></w:r>{run}</w:p>"
    ));
    let rects = drawn(&doc);
    assert_eq!(rects.len(), 1, "{rects:?}");
    assert_eq!((rects[0][2], rects[0][3]), (65, 65), "{rects:?}");
}

fn vml(style: &str, extra: &str) -> String {
    format!(
        r##"<w:pict><v:shapetype id="_x0000_t75" coordsize="21600,21600" o:spt="75"><v:path o:extrusionok="f"/></v:shapetype><v:shape id="_x0000_i1025" type="#_x0000_t75" style="{style}"><v:imagedata r:id="{{rid}}" o:title=""/>{extra}</v:shape></w:pict>"##
    )
}

fn paragraph_with(inner: &str) -> String {
    format!("<w:p {{ns}}><w:r>{inner}</w:r></w:p>")
}

#[test]
fn a_vml_picture_in_the_body_is_drawn_at_the_size_its_style_gives() {
    // 90 pt by 45 pt, in line with the text, as Word writes a pasted photo.
    let doc = doc_with_picture_body(&paragraph_with(&vml("width:90pt;height:45pt", "")));
    let rects = drawn(&doc);
    assert_eq!(rects.len(), 1, "{rects:?}");
    assert_eq!((rects[0][2], rects[0][3]), (90, 45), "{rects:?}");
}

#[test]
fn a_vml_object_preview_is_drawn_like_a_vml_picture() {
    let object = format!(
        r#"<w:object w:dxaOrig="2000" w:dyaOrig="1000">{}</w:object>"#,
        vml("width:100pt;height:50pt", "")
            .replace("<w:pict>", "")
            .replace("</w:pict>", "")
    );
    let doc = doc_with_picture_body(&paragraph_with(&object));
    let rects = drawn(&doc);
    assert_eq!(rects.len(), 1, "{rects:?}");
    assert_eq!((rects[0][2], rects[0][3]), (100, 50), "{rects:?}");
}

#[test]
fn a_floating_vml_picture_sits_where_its_style_puts_it() {
    // 100 pt right of the page edge and 200 pt below its top; the first
    // inch of the style units is `in`, the second `cm`, to read every unit.
    let style = "position:absolute;margin-left:100pt;margin-top:200pt;width:1in;height:2.54cm;\
                 z-index:251659264;mso-position-horizontal-relative:page;\
                 mso-position-vertical-relative:page";
    let doc = doc_with_picture_body(&paragraph_with(&vml(style, r#"<w10:wrap type="none"/>"#)));
    let rects = drawn(&doc);
    assert_eq!(rects.len(), 1, "{rects:?}");
    let [left, bottom, width, height] = rects[0];
    assert_eq!((width, height), (72, 72), "{rects:?}");
    assert_eq!(left, 100, "{rects:?}");
    // PDF points count from the bottom: Letter is 792 pt high.
    assert_eq!(792 - bottom - height, 200, "{rects:?}");
}

#[test]
fn a_vml_picture_with_a_style_without_size_is_left_to_the_diagnostic() {
    let doc = doc_with_picture_body(&paragraph_with(&vml("position:absolute", "")));
    assert!(drawn(&doc).is_empty());
}

#[test]
fn a_vml_picture_in_a_table_cell_and_in_a_text_box_is_drawn() {
    let picture = vml("width:30pt;height:30pt", "");
    let cell = format!(
        "<w:tbl {{ns}}><w:tblPr><w:tblW w:w=\"0\" w:type=\"auto\"/></w:tblPr><w:tblGrid><w:gridCol w:w=\"4000\"/></w:tblGrid>\
         <w:tr><w:tc><w:tcPr><w:tcW w:w=\"4000\" w:type=\"dxa\"/></w:tcPr><w:p><w:r>{picture}</w:r></w:p></w:tc></w:tr></w:tbl><w:p/>"
    );
    assert_eq!(drawn(&doc_with_picture_body(&cell)).len(), 1);

    let boxed = crate::support::text_box_run(7, &format!("<w:p><w:r>{picture}</w:r></w:p>"));
    let doc = doc_with_picture_body(&format!("<w:p {{ns}}>{boxed}</w:p>"));
    assert_eq!(drawn(&doc).len(), 1);
}

#[test]
fn a_vml_picture_the_render_cannot_decode_is_named_in_the_left_out_notes() {
    let mut broken = png(4, 4, 90);
    let idat = broken.windows(4).position(|w| w == b"IDAT").unwrap() + 4;
    broken[idat..idat + 6].fill(0xFF);
    let doc = doc_with_image_body(&broken, &paragraph_with(&vml("width:30pt;height:30pt", "")));
    let (_, notes) = render_notes(&doc);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].starts_with("page 1: picture (rId"), "{notes:?}");
}

#[test]
fn an_image_watermark_is_drawn_once_though_its_header_holds_a_vml_picture() {
    let mut doc = doc_with(&["Body"]);
    doc.set_image_watermark(
        &png(6, 4, 200),
        "mark.png",
        Length::inches(3.0),
        Length::inches(2.0),
    )
    .unwrap();
    let doc = reopen(&mut doc);
    let rects = drawn(&doc);
    assert_eq!(rects.len(), 1, "{rects:?}");
}

#[test]
fn a_centred_picture_wider_than_its_line_starts_at_the_left_edge() {
    // 600 pt in a 468 pt line: Word does not push it out to the left too.
    let doc = doc_with_picture_body(&format!(
        r#"<w:p {{ns}}><w:pPr><w:jc w:val="center"/></w:pPr><w:r>{}</w:r></w:p>"#,
        vml("width:600pt;height:20pt", "")
    ));
    let rects = drawn(&doc);
    assert_eq!(rects.len(), 1, "{rects:?}");
    assert_eq!(rects[0][0], 72, "{rects:?}");
}

/// What the render makes of one VML picture that follows a line of text.
#[derive(Debug, PartialEq)]
struct Seen {
    /// Left, bottom, width and height of the picture, rounded.
    rect: [i64; 4],
    /// The picture's size in pixels.
    pixels: (i64, i64),
    /// Whether the picture is painted before the text.
    behind: bool,
    /// Where the text starts, rounded.
    text_x: i64,
}

fn seen(style: &str, imagedata: &str, wrap: &str) -> Option<Seen> {
    let picture = format!(
        r##"<w:pict><v:shape id="_x0000_s1026" type="#_x0000_t75" style="{style}"><v:imagedata r:id="{{rid}}" {imagedata}/>{wrap}</v:shape></w:pict>"##
    );
    let doc = doc_with_picture_body(&format!(
        "<w:p {{ns}}><w:r><w:t>Beside</w:t></w:r><w:r>{picture}</w:r></w:p>"
    ));
    let pdf = oxoffice_render_test::pdf::Pdf::read(&doc.to_pdf_deterministic().unwrap());
    let pictures = pdf.pictures(0);
    let [picture] = pictures.as_slice() else {
        assert!(pictures.is_empty(), "{} pictures", pictures.len());
        return None;
    };
    let content = pdf.doc.get_page_content(pdf.page_ids()[0]);
    let operations = lopdf::content::Content::decode(&content)
        .unwrap()
        .operations;
    let first = |names: &[&str]| {
        operations
            .iter()
            .position(|operation| names.contains(&operation.operator.as_str()))
    };
    let text = pdf
        .drawn(0)
        .into_iter()
        .find(|run| run.text.starts_with("Beside"))
        .unwrap();
    Some(Seen {
        rect: picture.rect.map(|value| value.round() as i64),
        pixels: picture.pixels,
        behind: first(&["Do"]) < first(&["Tj", "TJ"]),
        text_x: text.x.round() as i64,
    })
}

// The style of a VML picture is read as Word reads it: `z-index` below zero sends it behind the text, `w10:wrap` makes the
// text flow around it, `mso-position-horizontal` centres it, and a hidden
// shape draws nothing.
#[test]
fn a_vml_picture_follows_its_layer_wrap_alignment_and_visibility() {
    let float = "position:absolute;margin-top:100pt;width:100pt;height:50pt;\
                 mso-position-horizontal-relative:page;mso-position-vertical-relative:page";
    let square = r#"<w10:wrap type="square"/>"#;
    type Row = (
        &'static str,
        String,
        &'static str,
        &'static str,
        Option<Seen>,
    );
    let rows: Vec<Row> = vec![
        (
            "in front of the text",
            format!("{float};margin-left:100pt;z-index:5"),
            "",
            "",
            Some(Seen { rect: [100, 0, 100, 50], pixels: (16, 16), behind: false, text_x: 72 }),
        ),
        (
            "behind the text",
            format!("{float};margin-left:100pt;z-index:-5"),
            "",
            "",
            Some(Seen { rect: [100, 0, 100, 50], pixels: (16, 16), behind: true, text_x: 72 }),
        ),
        (
            "wrapped square",
            "position:absolute;margin-left:0;width:100pt;height:50pt;mso-position-horizontal-relative:margin".into(),
            "",
            square,
            Some(Seen { rect: [72, 0, 100, 50], pixels: (16, 16), behind: false, text_x: 181 }),
        ),
        (
            "centred on the page",
            format!("{float};mso-position-horizontal:center"),
            "",
            "",
            Some(Seen { rect: [256, 0, 100, 50], pixels: (16, 16), behind: false, text_x: 72 }),
        ),
        ("hidden", "width:50pt;height:50pt;visibility:hidden".into(), "", "", None),
        ("not displayed", "width:50pt;height:50pt;display:none".into(), "", "", None),
    ];
    for (name, style, imagedata, wrap, expected) in rows {
        let mut got = seen(&style, imagedata, wrap);
        // The page height is not what a row is about: its bottom edge is.
        if let Some(seen) = got.as_mut() {
            seen.rect[1] = 0;
        }
        assert_eq!(got, expected, "{name}");
    }
}

#[test]
fn a_vml_picture_is_no_listed_picture_and_listing_pictures_does_not_fail() {
    // The pict stays in its run as written; `pictures()` lists the pictures
    // the document can replace and extract, which a VML one is not.
    let doc = doc_with_picture_body(&paragraph_with(&vml("width:30pt;height:30pt", "")));
    assert_eq!(drawn(&doc).len(), 1);
    assert!(doc.pictures().unwrap().is_empty());
}

#[test]
fn a_logo_in_a_header_is_drawn_where_it_is_and_the_watermark_once() {
    let mut doc = doc_with(&["Body"]);
    doc.set_image_watermark(
        &png(6, 4, 200),
        "mark.png",
        Length::inches(3.0),
        Length::inches(2.0),
    )
    .unwrap();
    let mut package = OpcPackage::from_reader(Cursor::new(doc.to_bytes().unwrap())).unwrap();
    let header = package
        .parts
        .keys()
        .find(|name| name.starts_with("/word/header"))
        .cloned()
        .expect("a header part");
    let mut xml = String::from_utf8(package.get_part(&header).unwrap().to_vec()).unwrap();
    let rid = {
        let at = xml.find("r:id=\"").unwrap() + "r:id=\"".len();
        xml[at..at + xml[at..].find('"').unwrap()].to_owned()
    };
    let logo = format!(
        r##"<w:r><w:pict xmlns:v="urn:schemas-microsoft-com:vml"><v:shape id="_x0000_i1025" type="#_x0000_t75" style="width:30pt;height:20pt"><v:imagedata r:id="{rid}"/></v:shape></w:pict></w:r>"##
    );
    let at = xml.find("</w:p>").unwrap();
    xml.insert_str(at, &logo);
    package.set_part(&header, xml.into_bytes());
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    let doc = Document::from_bytes(&out.into_inner()).unwrap();
    let mut rects = drawn(&doc);
    rects.sort();
    // The logo is 30 by 20 pt at the left margin; the watermark is 216 by 144.
    assert_eq!(rects.len(), 2, "{rects:?}");
    let sizes: Vec<_> = rects.iter().map(|rect| (rect[2], rect[3])).collect();
    assert!(
        sizes.contains(&(30, 20)) && sizes.contains(&(216, 144)),
        "{rects:?}"
    );
    let logo = rects.iter().find(|rect| rect[2] == 30).unwrap();
    assert_eq!(logo[0], 72, "{rects:?}");
}

// A cropped picture shows the part of the image its source rectangle names,
// over its whole box: the image is drawn larger than the box, offset by the
// cropped sides, and the box clips it. DrawingML (`a:srcRect`, thousandths of
// a percent) and VML (`cropleft`, a fraction, `5%` or 65536ths) say the same
// crop, and the same rectangle is drawn. Left 25 %, top 50 % of a 100 by 50 pt
// picture: the image is 133.3 by 100 pt, 33.3 pt left of the box.
#[test]
fn a_cropped_picture_is_drawn_larger_than_its_box_whichever_way_the_crop_is_written() {
    let vml_crop = |style: &str, attributes: &str| {
        paragraph_with(&format!(
            r##"<w:pict><v:shape id="_x0000_i1025" type="#_x0000_t75" style="{style}"><v:imagedata r:id="{{rid}}" {attributes}/></v:shape></w:pict>"##
        ))
    };
    let drawing = |crop: &str| {
        format!(
            "<w:p {{ns}}><w:r>{}</w:r></w:p>",
            cropped_inline_picture("{rid}", 1_270_000, 635_000, crop)
        )
    };
    let inline = "width:100pt;height:50pt";
    let floating = "position:absolute;margin-left:100pt;margin-top:200pt;width:100pt;height:50pt;\
                    mso-position-horizontal-relative:page;mso-position-vertical-relative:page";
    const PAGE: &str = "mso-position-horizontal-relative:page;mso-position-vertical-relative:page";
    let (whole, cut) = ([72, 670, 100, 50], [39, 670, 133, 100]);
    let rows = [
        ("DrawingML inline", drawing(r#"l="25000" t="50000""#), cut),
        (
            "VML fraction",
            vml_crop(inline, r#"cropleft="0.25" croptop="0.5""#),
            cut,
        ),
        (
            "VML percent",
            vml_crop(inline, r#"cropleft="25%" croptop="50%""#),
            cut,
        ),
        (
            "VML 65536ths",
            vml_crop(inline, r#"cropleft="16384f" croptop="32768f""#),
            cut,
        ),
        (
            "VML floating",
            vml_crop(floating, r#"cropleft="0.25" croptop="0.5""#),
            [67, 542, 133, 100],
        ),
        (
            "VML negative side",
            vml_crop(inline, r#"cropbottom="-32768f""#),
            [72, 687, 100, 33],
        ),
        (
            "VML in a group",
            paragraph_with(&format!(
                r##"<w:pict><v:group style="position:absolute;margin-left:100pt;margin-top:200pt;width:200pt;height:100pt;{PAGE}" coordsize="200,100"><v:shape id="_x0000_s1" type="#_x0000_t75" style="position:absolute;left:20;top:10;width:100;height:50"><v:imagedata r:id="{{rid}}" cropleft="0.25" croptop="0.5"/></v:shape></v:group></w:pict>"##
            )),
            [87, 532, 133, 100],
        ),
        ("a DrawingML crop of nothing", drawing(r#"l="0""#), whole),
        (
            "sides that leave nothing",
            drawing(r#"l="60000" r="40000""#),
            whole,
        ),
    ];
    for (name, body, expected) in rows {
        let rects = drawn(&doc_with_picture_body(&body));
        assert_eq!(rects, [expected], "{name}");
    }
}

// A crop is a clip: what the image shows beyond the picture's box is not
// drawn, and a negative side leaves the box blank where the image stops. The
// pixels of the page say it, because the PDF reports the whole image's
// rectangle, not the clipped one. A 100 by 50 pt box at (72, 72) with l 25 % and
// t 50 %: the image reaches 33 pt left of the box and 50 pt above it.
#[test]
fn a_cropped_picture_is_clipped_to_its_box_whichever_way_the_crop_is_written() {
    let vml = |style: &str, attributes: &str| {
        paragraph_with(&format!(
            r##"<w:pict><v:shape id="_x0000_i1025" type="#_x0000_t75" style="{style}"><v:imagedata r:id="{{rid}}" {attributes}/></v:shape></w:pict>"##
        ))
    };
    let drawing = |crop: &str| {
        format!(
            "<w:p {{ns}}><w:r>{}</w:r></w:p>",
            cropped_inline_picture("{rid}", 1_270_000, 635_000, crop)
        )
    };
    let floating_style = "position:absolute;margin-left:100pt;margin-top:200pt;width:100pt;height:50pt;\
                          mso-position-horizontal-relative:page;mso-position-vertical-relative:page";
    let floating_drawing = {
        let mut doc = doc_with(&["x"]);
        let story = body(&doc);
        let options = PictureOptions {
            crop: Some(PictureCrop {
                left: 25_000,
                top: 50_000,
                right: 0,
                bottom: 0,
            }),
            anchor: Some(floating()),
            ..sized(Length::pt(100.0), Length::pt(50.0))
        };
        doc.add_picture_with_options(&story, &png(16, 16, 90), "float.png", options)
            .unwrap();
        reopen(&mut doc)
    };
    let in_a_group = doc_with_picture_body(&paragraph_with(
        r##"<w:pict><v:group style="position:absolute;margin-left:100pt;margin-top:200pt;width:200pt;height:100pt;mso-position-horizontal-relative:page;mso-position-vertical-relative:page" coordsize="200,100"><v:shape id="_x0000_s1" type="#_x0000_t75" style="position:absolute;left:20;top:10;width:100;height:50"><v:imagedata r:id="{rid}" cropleft="0.25" croptop="0.5"/></v:shape></v:group></w:pict>"##,
    ));
    // (name, document, box left and top in pt)
    let crops_in_the_box = [
        ("VML in a group", in_a_group, (120, 210)),
        (
            "DrawingML inline",
            doc_with_picture_body(&drawing(r#"l="25000" t="50000""#)),
            (72, 72),
        ),
        ("DrawingML floating", floating_drawing, (72, 72)),
        (
            "VML inline",
            doc_with_picture_body(&vml(
                "width:100pt;height:50pt",
                r#"cropleft="0.25" croptop="0.5""#,
            )),
            (72, 72),
        ),
        (
            "VML floating",
            doc_with_picture_body(&vml(floating_style, r#"cropleft="0.25" croptop="0.5""#)),
            (100, 200),
        ),
    ];
    for (name, doc, (x, y)) in crops_in_the_box {
        let page = pixels(&doc);
        assert!(page(x + 50, y + 25) < 215, "{name}: in the box");
        assert!(page(x - 15, y + 25) > 240, "{name}: image left of the box");
        assert!(page(x + 50, y - 15) > 240, "{name}: image above the box");
    }

    // Crop, rotation and opacity on a floating picture: turned half a way
    // round about the centre of its box, the box still clips, so the image
    // shows neither left of nor above the box (where the crop put it) nor
    // right of or below it (where the rotation sends it).
    let floating_turned = concat!(
        r#"<w:p {ns}><w:r><w:drawing><wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="1" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1">"#,
        r#"<wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="page"><wp:posOffset>1270000</wp:posOffset></wp:positionH>"#,
        r#"<wp:positionV relativeFrom="page"><wp:posOffset>2540000</wp:posOffset></wp:positionV><wp:extent cx="1270000" cy="635000"/><wp:wrapNone/>"#,
        r#"<wp:docPr id="9" name="Picture 9"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture">"#,
        r#"<pic:pic><pic:nvPicPr><pic:cNvPr id="0" name="p"/><pic:cNvPicPr/></pic:nvPicPr>"#,
        r#"<pic:blipFill><a:blip r:embed="{rid}"><a:alphaModFix amt="50000"/></a:blip><a:srcRect l="25000" t="50000"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>"#,
        r#"<pic:spPr><a:xfrm rot="10800000"><a:off x="0" y="0"/><a:ext cx="1270000" cy="635000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr>"#,
        r#"</pic:pic></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r></w:p>"#,
    );
    let turned = pixels(&doc_with_picture_body(floating_turned));
    assert!(turned(150, 225) < 215, "in the box");
    for (name, x, y) in [
        ("left", 85, 225),
        ("above", 150, 185),
        ("right", 215, 225),
        ("below", 150, 265),
    ] {
        assert!(turned(x, y) > 240, "image {name} of the box");
    }

    // A negative side makes room: 25 % of blank on the left of a 100 pt box
    // shrinks the image to 80 pt, which starts 20 pt in.
    let padded = pixels(&doc_with_picture_body(&drawing(r#"l="-25000""#)));
    assert!(
        padded(82, 97) > 240,
        "blank where the image has not started"
    );
    assert!(padded(142, 97) < 215, "the image");
}

/// The page-0 pixel (red channel) at a point in pt of a 72 dpi page.
fn pixels(doc: &Document) -> impl Fn(i64, i64) -> u8 + use<> {
    let layout = doc.layout_deterministic().unwrap();
    let page = oxoffice_pdf::render_page_to_png(&layout.layout, 0, 72.0).unwrap();
    let pixels = oxoffice_render_test::fingerprint::Pixels::decode(&page);
    move |x, y| pixels.rgba[((y as u32 * pixels.width + x as u32) * 4) as usize]
}

/// What a page draws that is not text: the kind, the box on the page in points
/// from its top-left corner, the fill as `RRGGBB` and opacity, and the
/// outline's weight.
type Painted = (&'static str, [i64; 4], Option<String>, Option<f64>);

fn painted(doc: &Document) -> Vec<Painted> {
    use oxoffice_layout::{Paint, PositionedElement};
    let result = doc.layout().unwrap();
    let mut out = Vec::new();
    oxoffice_layout::walk(
        &result.layout.pages[0].elements,
        &mut |element, transform| {
            let round = |rect: oxoffice_layout::Rect| {
                let rect = transform.transform_rect_bbox(rect);
                [rect.x, rect.y, rect.width, rect.height].map(|value| value.round() as i64)
            };
            match element {
                PositionedElement::Path(path) => {
                    let fill = path.fill.as_ref().and_then(|paint| match paint {
                        Paint::Solid(color) => Some(format!(
                            "{:02X}{:02X}{:02X}@{:.1}",
                            (color.r * 255.0).round() as u8,
                            (color.g * 255.0).round() as u8,
                            (color.b * 255.0).round() as u8,
                            color.a
                        )),
                        _ => None,
                    });
                    let kind = if path.path.commands.iter().any(|command| {
                        matches!(command, oxoffice_layout::PathCommand::CurveTo { .. })
                    }) {
                        "curve"
                    } else {
                        "box"
                    };
                    out.push((
                        kind,
                        round(path.path.bounds().unwrap()),
                        fill,
                        path.stroke.as_ref().map(|stroke| stroke.width),
                    ));
                }
                PositionedElement::Image { rect, .. } => {
                    out.push(("image", round(*rect), None, None))
                }
                PositionedElement::Line {
                    start, end, width, ..
                } => out.push((
                    "line",
                    round(oxoffice_layout::Rect {
                        x: start.x.min(end.x),
                        y: start.y.min(end.y),
                        width: (end.x - start.x).abs(),
                        height: (end.y - start.y).abs(),
                    }),
                    None,
                    Some(*width),
                )),
                _ => {}
            }
        },
    );
    out
}

// A VML shape is drawn with the fill and the outline its attributes say (white
// and black at 0.75 pt when they say nothing), turned and flipped by its
// style; the shapes of a group are placed by the group's `coordsize` and
// `coordorigin`, and a hidden or an unfilled and unstroked shape draws nothing.
#[test]
fn vml_shapes_are_drawn_with_their_fill_outline_turn_and_group_space() {
    let page = "mso-position-horizontal-relative:page;mso-position-vertical-relative:page";
    let pict = |inner: &str| paragraph_with(&format!("<w:pict>{inner}</w:pict>"));
    let rows: Vec<(&str, String, Vec<Painted>)> = vec![
        (
            "a filled rectangle without outline",
            pict(r##"<v:rect style="width:100pt;height:50pt" fillcolor="#FF0000" stroked="f"/>"##),
            vec![("box", [72, 72, 100, 50], Some("FF0000@1.0".into()), None)],
        ),
        (
            "an oval with a named fill and the default outline",
            pict(&format!(
                r#"<v:oval style="position:absolute;margin-left:100pt;margin-top:200pt;width:40pt;height:30pt;{page}" fillcolor="gray"/>"#
            )),
            vec![(
                "curve",
                [100, 200, 40, 30],
                Some("808080@1.0".into()),
                Some(0.75),
            )],
        ),
        (
            "a translucent rounded rectangle with a heavy outline",
            pict(
                r##"<v:roundrect style="width:60pt;height:60pt" strokecolor="#0000FF" strokeweight="2pt"><v:fill color="#00FF00" opacity="0.5"/></v:roundrect>"##,
            ),
            vec![(
                "curve",
                [72, 72, 60, 60],
                Some("00FF00@0.5".into()),
                Some(2.0),
            )],
        ),
        (
            "a rectangle turned by a quarter",
            pict(
                r##"<v:rect style="width:100pt;height:50pt;rotation:90" fillcolor="#000000" stroked="f"/>"##,
            ),
            // About its centre (122, 97): 50 wide and 100 high.
            vec![("box", [97, 47, 50, 100], Some("000000@1.0".into()), None)],
        ),
        (
            "a group places its shapes by its coordinate space",
            pict(&format!(
                r##"<v:group style="position:absolute;margin-left:100pt;margin-top:100pt;width:200pt;height:100pt;{page}" coordsize="2000,1000" coordorigin="0,0"><v:rect style="position:absolute;left:1000;top:500;width:500;height:250" fillcolor="#112233" stroked="f"/><v:oval style="position:absolute;left:0;top:0;width:200;height:200" fillcolor="#445566" stroked="f"/></v:group>"##
            )),
            vec![
                ("box", [200, 150, 50, 25], Some("112233@1.0".into()), None),
                ("curve", [100, 100, 20, 20], Some("445566@1.0".into()), None),
            ],
        ),
        (
            "a group with an origin away from zero",
            pict(&format!(
                r##"<v:group style="position:absolute;margin-left:0pt;margin-top:0pt;width:100pt;height:100pt;{page}" coordsize="100,100" coordorigin="-10,-10"><v:rect style="position:absolute;left:0;top:0;width:10;height:10" fillcolor="#FFFFFF" stroked="f"/></v:group>"##
            )),
            vec![("box", [10, 10, 10, 10], Some("FFFFFF@1.0".into()), None)],
        ),
        (
            "a group turned a quarter turns its shapes about its centre",
            pict(&format!(
                r##"<v:group style="position:absolute;margin-left:100pt;margin-top:100pt;width:200pt;height:100pt;rotation:90;{page}" coordsize="2000,1000"><v:rect style="position:absolute;left:0;top:0;width:1000;height:1000" fillcolor="#010101" stroked="f"/></v:group>"##
            )),
            vec![("box", [150, 50, 100, 100], Some("010101@1.0".into()), None)],
        ),
        (
            "a group flipped across turns its shapes about its centre",
            pict(&format!(
                r##"<v:group style="position:absolute;margin-left:100pt;margin-top:100pt;width:200pt;height:100pt;flip:x;{page}" coordsize="2000,1000"><v:rect style="position:absolute;left:0;top:0;width:1000;height:1000" fillcolor="#020202" stroked="f"/></v:group>"##
            )),
            vec![("box", [200, 100, 100, 100], Some("020202@1.0".into()), None)],
        ),
        (
            "a picture in a group",
            pict(&format!(
                r##"<v:group style="position:absolute;margin-left:100pt;margin-top:100pt;width:200pt;height:100pt;{page}" coordsize="2000,1000"><v:shape id="_x0000_s1" type="#_x0000_t75" style="position:absolute;left:0;top:0;width:1000;height:500"><v:imagedata r:id="{{rid}}"/></v:shape></v:group>"##
            )),
            vec![("image", [100, 100, 100, 50], None, None)],
        ),
        (
            "a hidden group hides its shapes",
            pict(&format!(
                r##"<v:group style="position:absolute;margin-left:0pt;margin-top:0pt;width:200pt;height:100pt;{page}" coordsize="2000,1000"><v:group style="position:absolute;left:0;top:0;width:1000;height:1000;visibility:hidden" coordsize="100,100"><v:rect style="position:absolute;left:0;top:0;width:50;height:50" fillcolor="#030303" stroked="f"/></v:group><v:rect style="position:absolute;left:1000;top:0;width:100;height:100" fillcolor="#040404" stroked="f"/></v:group>"##
            )),
            vec![("box", [100, 0, 10, 10], Some("040404@1.0".into()), None)],
        ),
        (
            "a shape without left and top sits at the origin of its group",
            pict(&format!(
                r##"<v:group style="position:absolute;margin-left:100pt;margin-top:100pt;width:100pt;height:100pt;{page}" coordsize="100,100" coordorigin="50,50"><v:rect style="position:absolute;width:10;height:10" fillcolor="#050505" stroked="f"/></v:group>"##
            )),
            vec![("box", [100, 100, 10, 10], Some("050505@1.0".into()), None)],
        ),
        (
            "a freeform path is scaled from its own coordinate size",
            pict(&format!(
                r##"<v:shape style="position:absolute;margin-left:100pt;margin-top:100pt;width:80pt;height:40pt;{page}" coordsize="200,100" path="m,l200,l200,100l,100x" fillcolor="#060606" stroked="f"/>"##
            )),
            vec![("box", [100, 100, 80, 40], Some("060606@1.0".into()), None)],
        ),
        (
            "a freeform without a path takes the path of its shape type",
            pict(&format!(
                r##"<v:shapetype id="_x0000_t5" coordsize="21600,21600" path="m10800,l,21600r21600,xe"/><v:shape type="#_x0000_t5" style="position:absolute;margin-left:100pt;margin-top:100pt;width:60pt;height:40pt;{page}" fillcolor="#070707" stroked="f"/>"##
            )),
            vec![("box", [100, 100, 60, 40], Some("070707@1.0".into()), None)],
        ),
        (
            "a freeform with curves and a path that says no fill",
            pict(&format!(
                r##"<v:shape style="position:absolute;margin-left:100pt;margin-top:100pt;width:80pt;height:40pt;{page}" coordsize="100,100" path="m0,100c30,0,70,0,100,100nfe"/>"##
            )),
            vec![("curve", [100, 100, 80, 40], None, Some(0.75))],
        ),
        (
            "a polyline and a curve of a group",
            pict(&format!(
                r##"<v:group style="position:absolute;margin-left:100pt;margin-top:100pt;width:100pt;height:100pt;{page}" coordsize="100,100"><v:polyline points="0,0 100,0 100,100" fillcolor="#080808" stroked="f"/><v:curve from="0,50" control1="20,0" control2="80,0" to="100,50" filled="f"/></v:group>"##
            )),
            vec![
                ("box", [100, 100, 100, 100], Some("080808@1.0".into()), None),
                ("curve", [100, 100, 100, 50], None, Some(0.75)),
            ],
        ),
        (
            "relative path commands move from the current point",
            pict(&format!(
                r##"<v:shape style="position:absolute;margin-left:100pt;margin-top:100pt;width:80pt;height:40pt;{page}" coordsize="100,100" path="m50,50r50,50"/>"##
            )),
            vec![(
                "box",
                [140, 120, 40, 20],
                Some("FFFFFF@1.0".into()),
                Some(0.75),
            )],
        ),
        (
            "a relative curve starts from the current point too",
            pict(&format!(
                r##"<v:shape style="position:absolute;margin-left:100pt;margin-top:100pt;width:80pt;height:40pt;{page}" coordsize="100,100" path="m50,50v10,0,20,0,50,50" filled="f"/>"##
            )),
            vec![("curve", [140, 120, 40, 20], None, Some(0.75))],
        ),
        (
            "a shape of an unknown preset type draws nothing",
            pict(
                r##"<v:shape type="#_x0000_t9" style="width:60pt;height:40pt" fillcolor="#090909"/>"##,
            ),
            vec![],
        ),
        (
            "a hidden rectangle",
            pict(
                r##"<v:rect style="width:100pt;height:50pt;visibility:hidden" fillcolor="#FF0000"/>"##,
            ),
            vec![],
        ),
        (
            "a rectangle neither filled nor outlined",
            pict(r#"<v:rect style="width:100pt;height:50pt" filled="f" stroked="f"/>"#),
            vec![],
        ),
    ];
    for (name, body, expected) in rows {
        assert_eq!(painted(&doc_with_picture_body(&body)), expected, "{name}");
    }
}

// A fill that is a gradient is drawn as one (its first stop where VML's angle
// starts it), a dashed outline is dashed in widths of its stroke, and the text
// of a `v:textbox` is drawn in the shape's box less its inset, whether the
// shape is alone or in a group. What the render cannot draw is named.
#[test]
fn vml_gradients_dashes_and_text_boxes_are_drawn_and_what_is_not_is_named() {
    use oxoffice_layout::{Paint, PositionedElement};
    let page = "mso-position-horizontal-relative:page;mso-position-vertical-relative:page";
    let body = format!(
        r##"<w:p {{ns}}><w:r><w:pict><v:rect style="position:absolute;margin-left:100pt;margin-top:100pt;width:100pt;height:40pt;{page}" fillcolor="#FF0000" strokecolor="#00FF00" strokeweight="2pt"><v:fill type="gradient" color2="#0000FF" angle="0"/><v:stroke dashstyle="shortdash"/></v:rect></w:pict></w:r></w:p><w:p {{ns}}><w:r><w:pict><v:shape type="#_x0000_t202" style="position:absolute;margin-left:300pt;margin-top:300pt;width:150pt;height:60pt;{page}" filled="f" stroked="f"><v:textbox inset="10pt,20pt,5pt,5pt"><w:txbxContent><w:p><w:r><w:t>Alone</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict></w:r></w:p><w:p {{ns}}><w:r><w:pict><v:group style="position:absolute;margin-left:300pt;margin-top:400pt;width:200pt;height:50pt;{page}" coordsize="200,50"><v:rect style="position:absolute;left:100;top:0;width:100;height:50" filled="f" stroked="f"><v:textbox inset="0,0,0,0"><w:txbxContent><w:p><w:r><w:t>Grouped</w:t></w:r></w:p></w:txbxContent></v:textbox></v:rect></v:group></w:pict></w:r></w:p><w:p {{ns}}><w:r><w:pict><v:shape style="width:60pt;height:40pt" path="m0,0at0,0,100,100,0,0x"/></w:pict></w:r></w:p><w:p {{ns}}><w:r><w:pict><v:shape style="width:60pt;height:40pt"><v:fill type="tile" r:id="{{rid}}"/></v:shape></w:pict></w:r></w:p>"##
    );
    let doc = doc_with_picture_body(&body);
    let result = doc.layout().unwrap();
    let (mut gradient, mut dash, mut texts) = (None, None, Vec::new());
    oxoffice_layout::walk(
        &result.layout.pages[0].elements,
        &mut |element, transform| match element {
            PositionedElement::Path(path) => {
                if let Some(Paint::Linear {
                    start, end, stops, ..
                }) = &path.fill
                {
                    gradient = Some((
                        transform.apply(*start),
                        transform.apply(*end),
                        stops.len(),
                        stops[0].color,
                    ));
                }
                dash = dash
                    .take()
                    .or(path.stroke.as_ref().and_then(|s| s.dash.clone()));
            }
            PositionedElement::Text(run) => {
                let origin = transform.apply(run.origin);
                texts.push((
                    run.text.clone(),
                    origin.x.round() as i64,
                    origin.y.round() as i64,
                ));
            }
            _ => {}
        },
    );
    let (start, end, count, first) = gradient.expect("a gradient fill");
    // Angle 0 runs from the top (the second colour) to the bottom.
    assert_eq!((start.x.round(), end.x.round()), (150.0, 150.0));
    assert!(start.y < end.y);
    assert_eq!(count, 2);
    assert_eq!((first.r, first.g, first.b), (0.0, 0.0, 1.0));
    // `shortdash` is 3 widths painted and 1 not, of a 2 pt stroke.
    assert_eq!(dash, Some(vec![6.0, 2.0]));
    let find = |text: &str| {
        texts
            .iter()
            .find(|t| t.0 == text)
            .unwrap_or_else(|| panic!("{texts:?}"))
    };
    // The inset puts the text 10 pt from the left and 20 pt from the top.
    let alone = find("Alone");
    assert!(alone.1 == 310 && (320..340).contains(&alone.2), "{texts:?}");
    let grouped = find("Grouped");
    assert_eq!(grouped.1, 400, "{texts:?}");
    assert!((400..420).contains(&grouped.2), "{texts:?}");
    let (_, notes) = render_notes(&doc);
    assert!(
        notes
            .iter()
            .any(|note| note.contains("VML shape") && note.contains("arcs")),
        "{notes:?}"
    );
    assert!(
        notes
            .iter()
            .any(|note| note.contains("VML shape") && note.contains("picture or a pattern")),
        "{notes:?}"
    );
}

// A DrawingML text box paints what its shape properties say: an outline with
// its width and dash, a gradient fill; one with neither is the filled
// rectangle it was, and `a:noFill` in `a:ln` is no outline. It does in line
// with the text as it does floating.
#[test]
fn a_drawingml_text_box_is_drawn_with_its_outline_gradient_and_dash() {
    use oxoffice_layout::{Paint, PositionedElement};
    let extent = r#"<wp:extent cx="1270000" cy="635000"/>"#;
    let graphic = |properties: &str| {
        format!(
            r#"<wp:docPr id="1" name="Text Box 1"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:cNvSpPr txBox="1"/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="635000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{properties}</wps:spPr><wps:txbx><w:txbxContent><w:p><w:r><w:t>Inside</w:t></w:r></w:p></w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic>"#
        )
    };
    let namespaces = r#"xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape""#;
    let floating = |properties: &str| {
        format!(
            r#"<w:p {{ns}}><w:r><w:drawing {namespaces}><wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="1" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="page"><wp:posOffset>1270000</wp:posOffset></wp:positionH><wp:positionV relativeFrom="page"><wp:posOffset>1270000</wp:posOffset></wp:positionV>{extent}<wp:wrapNone/>{}</wp:anchor></w:drawing></w:r></w:p>"#,
            graphic(properties)
        )
    };
    let inline = |properties: &str| {
        format!(
            r#"<w:p {{ns}}><w:r><w:drawing {namespaces}><wp:inline distT="0" distB="0" distL="0" distR="0">{extent}{}</wp:inline></w:drawing></w:r></w:p>"#,
            graphic(properties)
        )
    };
    let outline = r#"<a:ln w="25400"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill><a:prstDash val="sysDash"/></a:ln>"#;
    let gradient = r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="00FF00"/></a:gs><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs></a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill>"#;
    type Look = (&'static str, Option<(f64, Option<Vec<f64>>)>);
    let rows: Vec<(&str, String, Option<Look>)> = vec![
        (
            "outline and dash, floating",
            floating(outline),
            Some(("none", Some((2.0, Some(vec![6.0, 2.0]))))),
        ),
        (
            "outline and dash, in line",
            inline(outline),
            Some(("none", Some((2.0, Some(vec![6.0, 2.0]))))),
        ),
        (
            "a custom dash",
            floating(
                r#"<a:ln w="25400"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill><a:custDash><a:ds d="300000" sp="100000"/></a:custDash></a:ln>"#,
            ),
            Some(("none", Some((2.0, Some(vec![6.0, 2.0]))))),
        ),
        (
            "gradient, floating",
            floating(gradient),
            Some(("linear", None)),
        ),
        (
            "gradient and outline",
            floating(&format!("{gradient}{outline}")),
            Some(("linear", Some((2.0, Some(vec![6.0, 2.0]))))),
        ),
        ("no outline", floating(r#"<a:ln><a:noFill/></a:ln>"#), None),
    ];
    for (name, body, expected) in rows {
        let doc = doc_with_picture_body(&body);
        let result = doc.layout().unwrap();
        let mut found: Option<Look> = None;
        oxoffice_layout::walk(&result.layout.pages[0].elements, &mut |element, _| {
            if let PositionedElement::Path(path) = element {
                let fill = match &path.fill {
                    Some(Paint::Linear { .. }) => "linear",
                    _ => "none",
                };
                found = Some((
                    fill,
                    path.stroke
                        .as_ref()
                        .map(|stroke| (stroke.width, stroke.dash.clone())),
                ));
            }
        });
        assert_eq!(found, expected, "{name}");
    }
}

/// A floating DrawingML text box of `preset` at (100 pt, 100 pt), 100 by 50 pt,
/// with these shape properties.
fn wps_text_box(preset: &str, properties: &str) -> String {
    format!(
        r#"<w:p {{ns}}><w:r><w:drawing xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="1" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="page"><wp:posOffset>1270000</wp:posOffset></wp:positionH><wp:positionV relativeFrom="page"><wp:posOffset>1270000</wp:posOffset></wp:positionV><wp:extent cx="1270000" cy="635000"/><wp:wrapNone/><wp:docPr id="1" name="Text Box 1"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:cNvSpPr txBox="1"/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="635000"/></a:xfrm><a:prstGeom prst="{preset}"><a:avLst/></a:prstGeom>{properties}</wps:spPr><wps:txbx><w:txbxContent><w:p><w:r><w:t>Inside</w:t></w:r></w:p></w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r></w:p>"#
    )
}

// A DrawingML text box takes theme colours and transparency in its outline,
// gradient and fill, and its outline and fill follow its preset geometry.
#[test]
fn a_drawingml_text_box_takes_theme_colours_alpha_and_any_preset() {
    use oxoffice_layout::{Paint, PathCommand, PositionedElement};
    // What is drawn: the paths (curves counted), the first fill colour or
    // gradient stop, the stroke's colour alpha, width and dash.
    #[derive(Debug, PartialEq)]
    struct Drawn {
        paths: usize,
        curves: bool,
        fill_is_black: Option<bool>,
        fill_alpha: Option<f64>,
        stops: usize,
        stroke: Option<(f64, f64, bool)>,
    }
    let drawn = |preset: &str, properties: &str| {
        let result = doc_with_picture_body(&wps_text_box(preset, properties))
            .layout()
            .unwrap();
        let mut found = Drawn {
            paths: 0,
            curves: false,
            fill_is_black: None,
            fill_alpha: None,
            stops: 0,
            stroke: None,
        };
        let black = |c: oxoffice_layout::Color| c.r + c.g + c.b == 0.0;
        oxoffice_layout::walk(
            &result.layout.pages[0].elements,
            &mut |element, _| match element {
                PositionedElement::FilledRect { color, .. } => {
                    found.fill_is_black = Some(black(*color));
                    found.fill_alpha = Some((color.a * 100.0).round() / 100.0);
                }
                PositionedElement::Path(path) => {
                    found.paths += 1;
                    found.curves |= path
                        .path
                        .commands
                        .iter()
                        .any(|c| matches!(c, PathCommand::CurveTo { .. }));
                    match &path.fill {
                        Some(Paint::Solid(color)) => found.fill_is_black = Some(black(*color)),
                        Some(Paint::Linear { stops, .. }) => {
                            found.stops = stops.len();
                            found.fill_is_black = Some(black(stops[0].color));
                        }
                        _ => {}
                    }
                    if let Some(stroke) = &path.stroke
                        && let Paint::Solid(color) = &stroke.paint
                    {
                        assert!(!black(*color), "the theme colour is resolved");
                        found.stroke = Some((
                            (color.a * 100.0).round() / 100.0,
                            stroke.width,
                            stroke.dash.is_some(),
                        ));
                    }
                }
                _ => {}
            },
        );
        found
    };
    let rows = [
        (
            "an outline of a theme colour and its alpha",
            drawn(
                "rect",
                r#"<a:ln w="25400"><a:solidFill><a:schemeClr val="accent1"><a:alpha val="50000"/></a:schemeClr></a:solidFill></a:ln>"#,
            ),
            Drawn {
                paths: 1,
                curves: false,
                fill_is_black: None,
                fill_alpha: None,
                stops: 0,
                stroke: Some((0.5, 2.0, false)),
            },
        ),
        (
            "a gradient with a theme stop",
            drawn(
                "rect",
                r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:schemeClr val="accent2"><a:lumMod val="75000"/></a:schemeClr></a:gs><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs></a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill>"#,
            ),
            Drawn {
                paths: 1,
                curves: false,
                fill_is_black: Some(false),
                fill_alpha: None,
                stops: 2,
                stroke: None,
            },
        ),
        (
            "a fill of a theme colour",
            drawn(
                "rect",
                r#"<a:solidFill><a:schemeClr val="accent3"/></a:solidFill>"#,
            ),
            Drawn {
                paths: 0,
                curves: false,
                fill_is_black: Some(false),
                fill_alpha: Some(1.0),
                stops: 0,
                stroke: None,
            },
        ),
        (
            "a fill of a bare colour with alpha keeps it",
            drawn(
                "rect",
                r#"<a:solidFill><a:srgbClr val="FFCC00"><a:alpha val="50000"/></a:srgbClr></a:solidFill>"#,
            ),
            Drawn {
                paths: 0,
                curves: false,
                fill_is_black: Some(false),
                fill_alpha: Some(0.5),
                stops: 0,
                stroke: None,
            },
        ),
        (
            "a colour that does not resolve leaves its part out",
            drawn(
                "rect",
                r#"<a:ln w="25400"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>"#,
            ),
            Drawn {
                paths: 0,
                curves: false,
                fill_is_black: None,
                fill_alpha: None,
                stops: 0,
                stroke: None,
            },
        ),
        (
            "a preset the geometry does not know draws no body",
            drawn(
                "notAShape",
                r#"<a:solidFill><a:srgbClr val="FFCC00"/></a:solidFill>"#,
            ),
            Drawn {
                paths: 0,
                curves: false,
                fill_is_black: None,
                fill_alpha: None,
                stops: 0,
                stroke: None,
            },
        ),
        (
            "an ellipse follows its geometry",
            drawn(
                "ellipse",
                r#"<a:solidFill><a:srgbClr val="FFCC00"/></a:solidFill><a:ln w="25400"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:ln>"#,
            ),
            Drawn {
                paths: 1,
                curves: true,
                fill_is_black: Some(false),
                fill_alpha: None,
                stops: 0,
                stroke: Some((1.0, 2.0, false)),
            },
        ),
        (
            "a dashed line",
            drawn(
                "line",
                r#"<a:ln w="25400"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill><a:prstDash val="dash"/></a:ln>"#,
            ),
            Drawn {
                paths: 1,
                curves: false,
                fill_is_black: None,
                fill_alpha: None,
                stops: 0,
                stroke: Some((1.0, 2.0, true)),
            },
        ),
    ];
    for (name, found, expected) in rows {
        assert_eq!(found, expected, "{name}");
    }
}

// A preset whose paths are not all filled or stroked (an arc's filled sector
// has no outline, its curve no fill) is drawn that way.
#[test]
fn a_preset_leaves_unfilled_and_unstroked_the_paths_it_says_so_of() {
    use oxoffice_layout::PositionedElement;
    let properties = r#"<a:solidFill><a:srgbClr val="FFCC00"/></a:solidFill><a:ln w="25400"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:ln>"#;
    let result = doc_with_picture_body(&wps_text_box("arc", properties))
        .layout()
        .unwrap();
    // (filled, stroked) of each path drawn.
    let mut drawn = Vec::new();
    oxoffice_layout::walk(&result.layout.pages[0].elements, &mut |element, _| {
        if let PositionedElement::Path(path) = element {
            drawn.push((path.fill.is_some(), path.stroke.is_some()));
        }
    });
    assert_eq!(drawn, vec![(true, false), (false, true)]);
}

// The faces of a preset that Word shades (the lid of a `can`) take a lighter
// or darker fill than its body, by the factors LibreOffice uses.
#[test]
fn a_preset_shades_the_fill_of_the_paths_that_lighten_or_darken_it() {
    use oxoffice_layout::{Paint, PositionedElement};
    let properties = r#"<a:solidFill><a:srgbClr val="FFCC00"/></a:solidFill>"#;
    // The fill of each filled path, in percent per channel.
    let fills = |preset: &str| {
        let result = doc_with_picture_body(&wps_text_box(preset, properties))
            .layout()
            .unwrap();
        let mut fills = Vec::new();
        oxoffice_layout::walk(&result.layout.pages[0].elements, &mut |element, _| {
            if let PositionedElement::Path(path) = element
                && let Some(Paint::Solid(color)) = &path.fill
            {
                fills.push([color.r, color.g, color.b].map(|c| (c * 100.0).round() as i32));
            }
        });
        fills
    };
    // The body as written, the lid two fifths of the way to white.
    assert_eq!(fills("can"), vec![[100, 80, 0], [100, 88, 40]]);
    // The front, the side a fifth of the way to black, the top a fifth to white.
    assert_eq!(
        fills("cube"),
        vec![[100, 80, 0], [80, 64, 0], [100, 84, 20]]
    );
}

// The document's colour map (`w:clrSchemeMapping`) says which theme colour
// `tx1`, `bg1`... stand for: a dark mapping swaps them, for a shape and for a
// chart alike.
#[test]
fn the_colour_map_of_the_document_decides_what_tx1_and_bg1_are() {
    use oxoffice_layout::{Paint, PositionedElement};
    let mapped = |mapping: &str, mut doc: Document| {
        let bytes = doc.to_bytes().unwrap();
        let mut package = OpcPackage::from_reader(std::io::Cursor::new(bytes)).unwrap();
        let settings = String::from_utf8(package.get_part("/word/settings.xml").unwrap().to_vec())
            .unwrap()
            .replace("</w:settings>", &format!("{mapping}</w:settings>"));
        package.set_part("/word/settings.xml", settings.into_bytes());
        // A chart gets a title in `tx1`, which it does not write itself.
        if let Some(chart) = package.get_part("/word/charts/chart1.xml") {
            let chart = String::from_utf8(chart.to_vec()).unwrap().replacen(
                "<c:chart>",
                r#"<c:chart><c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:rPr><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></a:rPr><a:t>Sales</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>"#,
                1,
            );
            package.set_part("/word/charts/chart1.xml", chart.into_bytes());
        }
        let mut out = std::io::Cursor::new(Vec::new());
        package.write_to(&mut out).unwrap();
        Document::from_bytes(&out.into_inner()).unwrap()
    };
    let dark = r#"<w:clrSchemeMapping xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" w:bg1="dark1" w:t1="light1" w:bg2="dark2" w:t2="light2" w:accent1="accent1" w:accent2="accent2" w:accent3="accent3" w:accent4="accent4" w:accent5="accent5" w:accent6="accent6" w:hyperlink="hyperlink" w:followedHyperlink="followedHyperlink"/>"#;
    let standard = dark.replace(
        r#"w:bg1="dark1" w:t1="light1""#,
        r#"w:bg1="light1" w:t1="dark1""#,
    );
    // The brightness of the first colour a shape of `tx1` outlines with.
    let outline = |mapping: &str| {
        let body = wps_text_box(
            "rect",
            r#"<a:ln w="25400"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill></a:ln>"#,
        );
        let result = mapped(mapping, doc_with_picture_body(&body))
            .layout()
            .unwrap();
        let mut brightness = None;
        oxoffice_layout::walk(&result.layout.pages[0].elements, &mut |element, _| {
            if let PositionedElement::Path(path) = element
                && let Some(stroke) = &path.stroke
                && let Paint::Solid(color) = &stroke.paint
            {
                brightness = Some(color.r + color.g + color.b);
            }
        });
        brightness.expect("an outline")
    };
    let (usual, swapped) = (outline(&standard), outline(dark));
    assert!(usual < 1.0, "tx1 is the dark colour: {usual}");
    assert!(swapped > 2.0, "tx1 is the light colour: {swapped}");
    // The darkest text colour of a chart's title.
    let labels = |mapping: &str| {
        let mut doc = doc_with(&["Chart"]);
        let data = ChartData {
            categories: vec!["a".into(), "b".into()],
            series: vec![("S".into(), vec![1.0, 2.0])],
            ..ChartData::default()
        };
        doc.add_chart(
            ChartKind::Line,
            Length::inches(4.0),
            Length::inches(3.0),
            &data,
        )
        .unwrap();
        let result = mapped(mapping, doc).layout().unwrap();
        let mut darkest = f64::MAX;
        oxoffice_layout::walk(&result.layout.pages[0].elements, &mut |element, _| {
            if let PositionedElement::Text(run) = element
                && run.text.contains("Sales")
            {
                darkest = darkest.min(run.color.r + run.color.g + run.color.b);
            }
        });
        darkest
    };
    let (usual, swapped) = (labels(&standard), labels(dark));
    assert!(usual < 1.5, "the chart title is dark: {usual}");
    assert!(
        swapped > usual + 1.0,
        "and light under a dark map: {swapped}"
    );
}

// The gradient a `v:fill` makes follows its angle, focus, `colors` and focus
// position, and a dashed outline its `dashstyle`, a name or lengths in widths.
#[test]
fn vml_gradients_and_dashes_follow_the_attributes_of_the_fill_and_the_stroke() {
    use oxoffice_layout::{Paint, PositionedElement};
    let hex = |color: oxoffice_layout::Color| {
        format!(
            "{:02X}{:02X}{:02X}",
            (color.r * 255.0).round() as u8,
            (color.g * 255.0).round() as u8,
            (color.b * 255.0).round() as u8
        )
    };
    let sign = |value: f64| {
        if value.abs() < 1e-6 {
            0
        } else {
            value.signum() as i32
        }
    };
    // The first fill paint (its kind, direction or centre, and stops) and the
    // first stroke dash of a 100 by 40 pt box at (72, 72).
    type Drawn = ((String, Vec<(f64, String)>), Option<Vec<f64>>);
    let draw = |fill: &str, stroke: &str| -> Drawn {
        let body = paragraph_with(&format!(
            r##"<w:pict><v:rect style="width:100pt;height:40pt" fillcolor="#FF0000" strokecolor="#00AA00" strokeweight="2pt"><v:fill {fill}/>{stroke}</v:rect></w:pict>"##
        ));
        let result = doc_with_picture_body(&body).layout().unwrap();
        let (mut paint, mut dash) = (None, None);
        oxoffice_layout::walk(
            &result.layout.pages[0].elements,
            &mut |element, transform| {
                let PositionedElement::Path(path) = element else {
                    return;
                };
                if paint.is_none() {
                    paint = path.fill.as_ref().map(|fill| match fill {
                        Paint::Linear {
                            start, end, stops, ..
                        } => {
                            let (start, end) = (transform.apply(*start), transform.apply(*end));
                            (
                                format!(
                                    "linear {} {}",
                                    sign(end.x - start.x),
                                    sign(end.y - start.y)
                                ),
                                stops.iter().map(|s| (s.offset, hex(s.color))).collect(),
                            )
                        }
                        Paint::Radial { center, stops, .. } => {
                            let at = transform.apply(*center);
                            (
                                format!("radial {} {}", at.x.round(), at.y.round()),
                                stops.iter().map(|s| (s.offset, hex(s.color))).collect(),
                            )
                        }
                        Paint::Solid(color) => (format!("solid {}", hex(*color)), Vec::new()),
                        _ => ("other".to_owned(), Vec::new()),
                    });
                }
                dash = dash
                    .take()
                    .or(path.stroke.as_ref().and_then(|s| s.dash.clone()));
            },
        );
        (paint.expect("a filled path"), dash)
    };
    let gradient = |attributes: &str| {
        draw(
            &format!(r##"type="gradient" color2="#0000FF" {attributes}"##),
            "",
        )
        .0
    };
    // Angle 0 runs from the top, where the second colour is, to the bottom.
    let two = |first: &str, second: &str| vec![(0.0, first.to_owned()), (1.0, second.to_owned())];
    let rows = [
        (
            "angle 0",
            r#"angle="0""#,
            "linear 0 1",
            two("0000FF", "FF0000"),
        ),
        (
            "angle 90",
            r#"angle="90""#,
            "linear 1 0",
            two("0000FF", "FF0000"),
        ),
        (
            "angle 180",
            r#"angle="180""#,
            "linear 0 -1",
            two("0000FF", "FF0000"),
        ),
        (
            "a negative angle swaps the colours",
            r#"angle="-45""#,
            "linear -1 1",
            two("FF0000", "0000FF"),
        ),
        (
            "a focus of 100 % swaps them",
            r#"focus="100%""#,
            "linear 0 1",
            two("FF0000", "0000FF"),
        ),
        (
            "a focus of 50 % is axial",
            r#"focus="50%""#,
            "linear 0 1",
            vec![
                (0.0, "FF0000".into()),
                (0.5, "0000FF".into()),
                (1.0, "FF0000".into()),
            ],
        ),
        (
            "colors give the stops",
            r#"colors="0 red;.5 yellow;1 blue""#,
            "linear 0 1",
            vec![
                (0.0, "FF0000".into()),
                (0.5, "FFFF00".into()),
                (1.0, "0000FF".into()),
            ],
        ),
    ];
    for (name, attributes, direction, stops) in rows {
        assert_eq!(
            gradient(attributes),
            (direction.to_owned(), stops),
            "{name}"
        );
    }
    // The point is a quarter in and three quarters down; the second colour is
    // there, the first at the edge.
    let radial = draw(
        r##"type="gradientRadial" color2="#0000FF" focusposition=".25,.75""##,
        "",
    )
    .0;
    assert_eq!(
        radial,
        ("radial 97 102".to_owned(), two("0000FF", "FF0000"))
    );
    let dashes = [
        (
            "a named dash",
            r#"<v:stroke dashstyle="dot"/>"#,
            Some(vec![2.0, 6.0]),
        ),
        (
            "lengths in widths",
            r#"<v:stroke dashstyle="4 2"/>"#,
            Some(vec![8.0, 4.0]),
        ),
        ("solid", r#"<v:stroke dashstyle="solid"/>"#, None),
    ];
    for (name, stroke, expected) in dashes {
        assert_eq!(draw("", stroke).1, expected, "{name}");
    }
}

// The text of a `v:textbox` keeps its tables, and its shape grows to the text
// when either the shape or the text box says so (Word writes it on the text
// box): then no line is hidden for want of room.
#[test]
fn a_vml_text_box_draws_its_tables_and_all_its_lines_when_it_fits_its_text() {
    use oxoffice_layout::PositionedElement;
    let page = "mso-position-horizontal-relative:page;mso-position-vertical-relative:page";
    let lines = (1..=8)
        .map(|n| format!("<w:p><w:r><w:t>Line{n}</w:t></w:r></w:p>"))
        .collect::<String>();
    let table = r#"<w:tbl><w:tblPr><w:tblW w:w="3000" w:type="dxa"/></w:tblPr><w:tblGrid><w:gridCol w:w="1500"/><w:gridCol w:w="1500"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcW w:w="1500" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>CellA</w:t></w:r></w:p></w:tc><w:tc><w:tcPr><w:tcW w:w="1500" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>CellB</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/>"#;
    let drawn = |shape_style: &str, text_box_style: &str, content: &str| {
        let body = paragraph_with(&format!(
            r##"<w:pict><v:shape type="#_x0000_t202" style="position:absolute;margin-left:100pt;margin-top:100pt;width:150pt;height:40pt;{shape_style};{page}" filled="f" stroked="f"><v:textbox style="{text_box_style}"><w:txbxContent>{content}</w:txbxContent></v:textbox></v:shape></w:pict>"##
        ));
        let result = doc_with_picture_body(&body).layout().unwrap();
        let mut text = String::new();
        oxoffice_layout::walk(&result.layout.pages[0].elements, &mut |element, _| {
            if let PositionedElement::Text(run) = element {
                text.push_str(&run.text);
            }
        });
        text
    };
    let with_table = drawn(
        "mso-fit-shape-to-text:t",
        "",
        &format!("<w:p><w:r><w:t>Before</w:t></w:r></w:p>{table}"),
    );
    assert!(
        ["Before", "CellA", "CellB"]
            .iter()
            .all(|word| with_table.contains(word)),
        "{with_table}"
    );
    let all = |text: &str| (1..=8).all(|n| text.contains(&format!("Line{n}")));
    assert!(
        !all(&drawn("", "", &lines)),
        "a fixed box hides the lines that do not fit"
    );
    assert!(
        all(&drawn("mso-fit-shape-to-text:t", "", &lines)),
        "on the shape"
    );
    assert!(
        all(&drawn("", "mso-fit-shape-to-text:t", &lines)),
        "on the text box"
    );
}

#[test]
fn a_floating_vml_picture_may_start_before_the_page_edge() {
    let style = "position:absolute;margin-left:-20pt;margin-top:-10pt;width:100pt;height:50pt;\
                 mso-position-horizontal-relative:page;mso-position-vertical-relative:page";
    let rects = drawn(&doc_with_picture_body(&paragraph_with(&vml(style, ""))));
    assert_eq!(rects.len(), 1, "{rects:?}");
    assert_eq!(rects[0][0], -20, "{rects:?}");
    assert_eq!(792 - rects[0][1] - rects[0][3], -10, "{rects:?}");
}

// A line holding only objects smaller than the paragraph mark keeps the mark's
// height, as in Word: two rules of 1.1 pt, each filling a line, are a line
// of 13 to 14 pt apart, not 1.1 pt. A thin picture does the same.
#[test]
fn a_line_of_thin_objects_keeps_the_height_of_the_paragraph_mark() {
    let rule = r##"<w:pict><v:rect style="width:468pt;height:1.1pt" filled="f"/></w:pict>"##;
    let rules = painted(&doc_with_picture_body(&paragraph_with(&format!(
        "{rule}</w:r><w:r>{rule}"
    ))));
    assert_eq!(rules.len(), 2, "{rules:?}");
    assert!(rules[1].1[1] - rules[0].1[1] >= 12, "{rules:?}");

    let picture = vml("width:468pt;height:1pt", "");
    let pictures = drawn(&doc_with_picture_body(&paragraph_with(&format!(
        "{picture}</w:r><w:r>{picture}"
    ))));
    assert_eq!(pictures.len(), 2, "{pictures:?}");
    assert!(pictures[0][1] - pictures[1][1] >= 12, "{pictures:?}");
}

// A VML picture the render cannot place is named in the left-out notes, not
// dropped silently; a hidden one is not left out, it is not shown.
#[test]
fn a_vml_picture_without_a_usable_size_or_image_id_is_named_in_the_left_out_notes() {
    let rows = [
        (
            "no size",
            "position:absolute",
            r#"r:id="{rid}""#,
            Some("no width and height"),
        ),
        (
            "em units",
            "width:5em;height:3em",
            r#"r:id="{rid}""#,
            Some("no width and height"),
        ),
        (
            "percent",
            "width:50%;height:50%",
            r#"r:id="{rid}""#,
            Some("no width and height"),
        ),
        (
            "only o:relid",
            "width:30pt;height:30pt",
            r#"o:relid="rId9""#,
            Some("o:relid"),
        ),
        (
            "hidden",
            "width:30pt;height:30pt;visibility:hidden",
            r#"r:id="{rid}""#,
            None,
        ),
        ("sized", "width:30pt;height:30pt", r#"r:id="{rid}""#, None),
    ];
    for (name, style, imagedata, note) in rows {
        let picture = format!(
            r##"<w:pict><v:shape id="_x0000_i1025" type="#_x0000_t75" style="{style}"><v:imagedata {imagedata}/></v:shape></w:pict>"##
        );
        let doc = doc_with_picture_body(&paragraph_with(&picture));
        let (_, notes) = render_notes(&doc);
        match note {
            Some(text) => {
                assert_eq!(notes.len(), 1, "{name}: {notes:?}");
                assert!(
                    notes[0].contains("VML picture") && notes[0].contains(text),
                    "{name}: {notes:?}"
                );
            }
            None => assert!(notes.is_empty(), "{name}: {notes:?}"),
        }
    }
}

// A `v:line` goes from its `from` to its `to` whichever way that points, and
// the `w:pict` it is in is written back as read after an edit elsewhere.
#[test]
fn a_vml_line_keeps_its_direction_and_the_pict_is_written_back_as_read() {
    let page = "mso-position-horizontal-relative:page;mso-position-vertical-relative:page";
    let group = |from: &str, to: &str| {
        format!(
            r##"<w:pict><v:group style="position:absolute;margin-left:100pt;margin-top:100pt;width:100pt;height:100pt;{page}" coordsize="100,100"><v:line from="{from}" to="{to}" strokecolor="#000000"/></v:group></w:pict>"##
        )
    };
    let rows = [
        ("down and right", "0,0", "100,100", [100, 100, 200, 200]),
        ("down and left", "100,0", "0,100", [200, 100, 100, 200]),
        ("up and left", "100,100", "0,0", [200, 200, 100, 100]),
        ("up and right", "0,100", "100,0", [100, 200, 200, 100]),
    ];
    for (name, from, to, expected) in rows {
        let doc = doc_with_picture_body(&paragraph_with(&group(from, to)));
        let result = doc.layout().unwrap();
        let mut lines = Vec::new();
        oxoffice_layout::walk(
            &result.layout.pages[0].elements,
            &mut |element, transform| {
                if let oxoffice_layout::PositionedElement::Line { start, end, .. } = element {
                    let (start, end) = (transform.apply(*start), transform.apply(*end));
                    lines.push([start.x, start.y, end.x, end.y].map(|value| value.round() as i64));
                }
            },
        );
        assert_eq!(lines, [expected], "{name}");
    }

    let pict = group("0,0", "100,100");
    let mut doc = doc_with_picture_body(&paragraph_with(&pict));
    doc.add_paragraph("edited elsewhere");
    let xml = saved_part(&mut doc, "/word/document.xml");
    assert!(xml.contains(&pict), "{xml}");
}

// A `w:pict` can hold several pictures: each floating one is drawn where its
// own style puts it, and what the render cannot place is named in a note, as
// is a shape whose style gives no size in a unit it reads (`em` and `%` are
// no length it can convert).
#[test]
fn every_picture_of_a_pict_is_drawn_and_a_shape_that_cannot_be_sized_is_named() {
    const PAGE: &str = "mso-position-horizontal-relative:page;mso-position-vertical-relative:page";
    let picture = |style: &str| {
        format!(
            r##"<v:shape type="#_x0000_t75" style="{style}"><v:imagedata r:id="{{rid}}"/></v:shape>"##
        )
    };
    let floating = |left: u32, top: u32, width: u32, height: u32| {
        picture(&format!(
            "position:absolute;margin-left:{left}pt;margin-top:{top}pt;width:{width}pt;height:{height}pt;{PAGE}"
        ))
    };
    let pict = |inner: &str| paragraph_with(&format!("<w:pict>{inner}</w:pict>"));
    // (name, body, the pictures drawn as [left, bottom, width, height], the
    // note's words, or none)
    let rows = [
        (
            "two floating pictures",
            pict(&format!(
                "{}{}",
                floating(100, 100, 50, 50),
                floating(300, 200, 60, 40)
            )),
            vec![[100, 642, 50, 50], [300, 552, 60, 40]],
            None,
        ),
        (
            "against another frame",
            pict(&format!(
                "{}{}",
                floating(100, 100, 50, 50),
                picture(
                    "position:absolute;margin-left:300pt;margin-top:200pt;width:60pt;height:40pt"
                )
            )),
            vec![[100, 642, 50, 50]],
            Some("another frame"),
        ),
        (
            "in line, then floating",
            pict(&format!(
                "{}{}",
                picture("width:30pt;height:20pt"),
                floating(300, 200, 60, 40)
            )),
            vec![[72, 700, 30, 20]],
            Some("in line"),
        ),
        (
            "a rectangle in em",
            pict(&format!(
                r##"<v:rect style="position:absolute;width:4em;height:2em;{PAGE}"/>"##
            )),
            vec![],
            Some("VML rectangle"),
        ),
        (
            "an oval with no size",
            pict(&format!(r##"<v:oval style="position:absolute;{PAGE}"/>"##)),
            vec![],
            Some("VML oval"),
        ),
        (
            "a rectangle in percent of the page",
            pict(r##"<v:rect style="position:absolute;width:20%;height:30pt"/>"##),
            vec![],
            Some("VML rectangle"),
        ),
    ];
    for (name, body, expected, note) in rows {
        let doc = doc_with_picture_body(&body);
        let mut rects = drawn(&doc);
        rects.sort();
        let mut expected = expected;
        expected.sort();
        assert_eq!(rects, expected, "{name}");
        let (_, notes) = render_notes(&doc);
        let notes: Vec<_> = notes
            .iter()
            .filter(|note| note.contains("left out of the render"))
            .collect();
        match note {
            Some(text) => {
                assert_eq!(notes.len(), 1, "{name}: {notes:?}");
                assert!(notes[0].contains(text), "{name}: {notes:?}");
            }
            None => assert!(notes.is_empty(), "{name}: {notes:?}"),
        }
    }
}
