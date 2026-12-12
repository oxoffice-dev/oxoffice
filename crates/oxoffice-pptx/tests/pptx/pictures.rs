//! Pictures on slides: adding PNG, JPEG, GIF and SVG images with a position
//! and a size, reading back their image and alt text, replacing, cropping and
//! removing them, the media parts they share, picture placeholders, the
//! picture each corpus producer saved, and a video with its poster.

use std::collections::BTreeMap;
use std::io::Cursor;

use oxoffice_opc::OpcPackage;
use oxoffice_pptx::{
    EmbeddedMediaInput, Emu, Error, Fill, FillOwnerLocation, MediaKind, MediaLocation,
    MediaPlaybackSettings, MediaPoster, MediaSourceInput, Percent1000, Presentation, ShapeKind,
    ShapeOwner, ShapeType,
};

use crate::support::{corpus_deck, new_deck, reopen};

/// One inch, in EMU.
const INCH: i64 = 914_400;

const IMAGE_RELATIONSHIP: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";

/// A PNG of one colour, `width` by `height` pixels, with no declared DPI.
fn png(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    let mut pixmap = tiny_skia::Pixmap::new(width, height).expect("non-empty PNG");
    pixmap.fill(tiny_skia::Color::from_rgba8(rgb[0], rgb[1], rgb[2], 255));
    pixmap.encode_png().expect("PNG encodes")
}

/// A grey JPEG, `width` by `height` pixels, declaring `dpi` when given.
fn jpeg(width: u16, height: u16, dpi: Option<u16>) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = jpeg_encoder::Encoder::new(&mut bytes, 90);
    if let Some(dpi) = dpi {
        encoder.set_density(jpeg_encoder::Density::Inch { x: dpi, y: dpi });
    }
    let pixels = vec![128; usize::from(width) * usize::from(height) * 3];
    encoder
        .encode(&pixels, width, height, jpeg_encoder::ColorType::Rgb)
        .expect("JPEG encodes");
    bytes
}

/// A white GIF, `width` by `height` pixels.
fn gif(width: u16, height: u16) -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder =
            gif::Encoder::new(&mut bytes, width, height, &[0, 0, 0, 255, 255, 255]).unwrap();
        let pixels = vec![1; usize::from(width) * usize::from(height)];
        let frame = gif::Frame::from_indexed_pixels(width, height, pixels, None);
        encoder.write_frame(&frame).expect("GIF encodes");
    }
    bytes
}

/// A new deck with `count` slides on the Blank layout.
fn blank_deck(count: usize) -> Presentation {
    let mut prs = new_deck();
    let blank = layout_named(&prs, "Blank");
    for _ in 0..count {
        prs.add_slide(blank).unwrap();
    }
    prs
}

fn layout_named(prs: &Presentation, name: &str) -> usize {
    (0..prs.layout_count())
        .find(|&index| prs.layout_name(index) == Some(name))
        .unwrap_or_else(|| panic!("no layout named {name}"))
}

/// Adds a picture at one inch from the top left corner and returns its id.
fn add_picture(
    prs: &mut Presentation,
    slide: usize,
    image: &[u8],
    size: (Option<i64>, Option<i64>),
) -> u32 {
    prs.add_picture(
        slide,
        image,
        "image.png",
        Emu(INCH),
        Emu(INCH),
        size.0.map(Emu),
        size.1.map(Emu),
    )
    .unwrap()
    .non_visual_id()
    .expect("a new picture has an id")
}

/// Adds a textbox to a slide and returns its id.
fn add_textbox(prs: &mut Presentation, slide: usize) -> u32 {
    prs.slide_mut(slide)
        .unwrap()
        .add_textbox(Emu(0), Emu(0), Emu(INCH), Emu(INCH))
        .unwrap();
    prs.slide(slide)
        .unwrap()
        .shapes()
        .next_back()
        .and_then(|shape| shape.non_visual_id())
        .unwrap()
}

/// The z-order index of the shape with this id among the slide's own shapes.
fn shape_index(prs: &Presentation, slide: usize, id: u32) -> usize {
    prs.slide(slide)
        .unwrap()
        .shapes()
        .position(|shape| shape.non_visual_id() == Some(id))
        .unwrap_or_else(|| panic!("no shape {id} on slide {slide}"))
}

/// The id of the only picture among the slide's own shapes.
fn only_picture(prs: &Presentation, slide: usize) -> u32 {
    let ids: Vec<u32> = prs
        .slide(slide)
        .unwrap()
        .shapes()
        .filter(|shape| shape.kind() == ShapeKind::Picture)
        .filter_map(|shape| shape.non_visual_id())
        .collect();
    assert_eq!(ids.len(), 1, "pictures on slide {slide}: {ids:?}");
    ids[0]
}

/// The media parts of the saved package, by part name.
fn media_parts(prs: &Presentation) -> BTreeMap<String, Vec<u8>> {
    let bytes = prs.to_bytes().expect("deck saves");
    OpcPackage::from_reader(Cursor::new(bytes))
        .expect("saved package opens")
        .parts
        .into_iter()
        .filter(|(name, _)| name.starts_with("/ppt/media/"))
        .map(|(name, bytes)| (name, bytes.to_vec()))
        .collect()
}

/// The bytes of every media part of the saved package, sorted.
fn stored_media(prs: &Presentation) -> Vec<Vec<u8>> {
    let mut stored: Vec<Vec<u8>> = media_parts(prs).into_values().collect();
    stored.sort();
    stored
}

fn sorted(mut images: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    images.sort();
    images
}

/// A picture's crop as left, top, right and bottom thousandths of a percent.
fn crop(prs: &Presentation, slide: usize, id: u32) -> Option<[i32; 4]> {
    let shape = prs
        .slide(slide)
        .unwrap()
        .shape(shape_index(prs, slide, id))?;
    shape
        .crop()
        .map(|(left, top, right, bottom)| [left.0, top.0, right.0, bottom.0])
}

fn set_crop(
    prs: &mut Presentation,
    slide: usize,
    index: usize,
    edges: [i32; 4],
) -> Result<(), Error> {
    let [left, top, right, bottom] = edges.map(Percent1000);
    prs.slide_mut(slide)
        .unwrap()
        .shape_mut(index)
        .unwrap()
        .set_crop(left, top, right, bottom)
}

// Adding

#[test]
fn a_picture_given_one_side_keeps_the_image_aspect_ratio() {
    let image = png(300, 200, [10, 120, 10]);
    let mut prs = blank_deck(1);
    let by_width = add_picture(&mut prs, 0, &image, (Some(3 * INCH), None));
    let by_height = add_picture(&mut prs, 0, &image, (None, Some(INCH)));
    let prs = reopen(&prs);
    let size = |id| {
        prs.slide(0)
            .unwrap()
            .shape(shape_index(&prs, 0, id))
            .unwrap()
            .size()
    };
    assert_eq!(size(by_width), Some((Emu(3 * INCH), Emu(2 * INCH))));
    assert_eq!(size(by_height), Some((Emu(INCH * 3 / 2), Emu(INCH))));
}

#[test]
fn png_jpeg_and_gif_pictures_keep_their_bytes_and_content_type() {
    let images = [
        (png(4, 3, [1, 2, 3]), "image/png"),
        (jpeg(8, 6, None), "image/jpeg"),
        (gif(5, 5), "image/gif"),
    ];
    let mut prs = blank_deck(1);
    let ids: Vec<u32> = images
        .iter()
        .map(|(bytes, _)| add_picture(&mut prs, 0, bytes, (None, None)))
        .collect();

    let prs = reopen(&prs);
    for ((bytes, content_type), id) in images.iter().zip(ids) {
        let read = prs.picture_image(0, id).unwrap();
        assert_eq!(read.bytes, bytes.as_slice(), "{content_type}");
        assert_eq!(read.content_type, *content_type);
    }
    assert_eq!(media_parts(&prs).len(), 3);
}

#[test]
fn every_editors_deck_takes_an_image_with_both_sides_given_and_refuses_other_bytes() {
    let size = Some(Emu(INCH));
    #[cfg(feature = "svg")]
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"/>"#;
    for name in [
        "powerpoint/deck.pptx",
        "google/deck.pptx",
        "libreoffice/deck.pptx",
        "authored/deck.pptx",
    ] {
        let mut prs = corpus_deck(name);
        let before = prs.to_bytes().unwrap();
        let refused = match prs.add_picture(
            1,
            b"%PDF-1.7 not an image",
            "a.png",
            Emu(0),
            Emu(0),
            size,
            size,
        ) {
            Ok(_) => panic!("{name}: bytes that are not an image were added"),
            Err(error) => error,
        };
        assert!(
            matches!(refused, Error::UnsupportedPicture { .. }),
            "{name}: {refused}"
        );
        assert_eq!(prs.to_bytes().unwrap(), before, "{name}");

        prs.add_picture(
            1,
            &png(10, 4, [0, 120, 250]),
            "chart.png",
            Emu(0),
            Emu(0),
            size,
            size,
        )
        .unwrap();
        #[cfg(feature = "svg")]
        prs.add_picture(1, svg, "logo.svg", Emu(0), Emu(0), size, size)
            .unwrap();
        let prs = reopen(&prs);
        assert!(prs.validate().is_empty(), "{name}: {:?}", prs.validate());
    }
}

#[test]
fn tiff_and_wmf_go_through_with_both_sides_and_a_compressed_metafile_does_not() {
    let size = Some(Emu(INCH));
    let mut prs = blank_deck(1);
    let tiff = b"II*\0\x08\0\0\0\0\0\0\0";
    let mut wmf = b"\xd7\xcd\xc6\x9a".to_vec();
    wmf.extend_from_slice(&[0; 18]);
    for (bytes, name) in [(&tiff[..], "scan.tif"), (&wmf[..], "logo.wmf")] {
        prs.add_picture(0, bytes, name, Emu(0), Emu(0), size, size)
            .unwrap_or_else(|error| panic!("{name}: {error}"));
    }
    // A .wmz is a gzip stream, not a metafile the sniffer knows.
    let refused =
        match prs.add_picture(0, b"\x1f\x8b\x08\0", "logo.wmz", Emu(0), Emu(0), size, size) {
            Ok(_) => panic!("a compressed metafile was added"),
            Err(error) => error,
        };
    assert!(
        matches!(refused, Error::UnsupportedPicture { .. }),
        "{refused}"
    );
}

#[test]
fn an_odp_picture_a_deck_cannot_hold_is_dropped_with_a_diagnostic() {
    use std::io::{Read, Write};
    let mut source = blank_deck(1);
    source
        .add_picture(
            0,
            &png(10, 4, [0, 120, 250]),
            "chart.png",
            Emu(0),
            Emu(0),
            None,
            None,
        )
        .unwrap();
    let odp = source.to_odp_bytes().unwrap().bytes;
    // Swap the picture for a LibreOffice metafile, which no sniffer knows.
    let mut archive = zip::ZipArchive::new(Cursor::new(odp)).unwrap();
    let mut rewritten = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut swapped = 0;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if name.starts_with("Pictures/") {
            bytes = b"VCLMTF\x01\x00 a StarView metafile".to_vec();
            swapped += 1;
        }
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        rewritten.start_file(name, options).unwrap();
        rewritten.write_all(&bytes).unwrap();
    }
    assert_eq!(swapped, 1, "the ODP holds the picture");
    let odp = rewritten.finish().unwrap().into_inner();

    let read = Presentation::from_odp_bytes(&odp).unwrap();

    assert_eq!(read.presentation.len(), 1);
    assert_eq!(read.presentation.slide(0).unwrap().shapes().count(), 0);
    let dropped: Vec<_> = read
        .diagnostics
        .iter()
        .map(|diagnostic| (diagnostic.path.as_str(), diagnostic.message.as_str()))
        .collect();
    assert_eq!(
        dropped,
        [(
            "slides/0/objects/0",
            "ODP image in a format a presentation cannot hold was dropped"
        )]
    );
}

#[test]
#[cfg(feature = "render")]
fn a_picture_on_a_layout_reads_back_and_takes_a_new_image_there() {
    let logo = png(10, 4, [250, 120, 0]);
    let mut prs = blank_deck(1);
    let layout = ShapeOwner::Layout(layout_named(&prs, "Blank"));
    prs.shapes_mut_at(layout, &[])
        .unwrap()
        .add_picture(&logo, "logo.png", Emu(0), Emu(0), Some(Emu(INCH)), None)
        .unwrap();
    let last = (0..)
        .take_while(|&index| prs.part_shape_at(layout, &[index]).is_ok())
        .last()
        .unwrap();
    let id = prs
        .part_shape_at(layout, &[last])
        .unwrap()
        .non_visual_id()
        .unwrap();

    let mut prs = reopen(&prs);
    assert_eq!(
        prs.picture_image_at(layout, id).unwrap().bytes,
        logo.as_slice()
    );
    let new_logo = png(10, 4, [0, 120, 250]);
    prs.replace_picture_image_at(layout, id, &new_logo).unwrap();
    let prs = reopen(&prs);
    assert_eq!(
        prs.picture_image_at(layout, id).unwrap().bytes,
        new_logo.as_slice()
    );
    assert_eq!(stored_media(&prs), vec![new_logo], "the old logo is gone");
}

// SVG

const SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><rect width="2" height="2" fill="red"/></svg>"#;

/// A Blank slide holding a picture as PowerPoint saves an SVG: the PNG
/// `fallback` in `a:blip` and [`SVG`] in its `asvg:svgBlip` extension,
/// described as "Logo". The picture has id 40.
fn svg_picture_deck(fallback: &[u8]) -> Presentation {
    let mut package =
        OpcPackage::from_reader(Cursor::new(blank_deck(1).to_bytes().unwrap())).unwrap();
    package.set_part("/ppt/media/image1.png", fallback.to_vec());
    package.set_part("/ppt/media/image2.svg", SVG.to_vec());
    package.content_types.add_default("png", "image/png");
    package.content_types.add_default("svg", "image/svg+xml");
    let slide = "/ppt/slides/slide1.xml";
    let picture = r#"<p:pic><p:nvPicPr><p:cNvPr id="40" name="Graphic 39" descr="Logo"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId20"><a:extLst><a:ext uri="{96DAC541-7B7A-43D3-8B79-37D633B846F1}"><asvg:svgBlip xmlns:asvg="http://schemas.microsoft.com/office/drawing/2016/SVG/main" r:embed="rId21"/></a:ext></a:extLst></a:blip><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="914400"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#;
    let xml = String::from_utf8(package.get_part(slide).unwrap().to_vec())
        .unwrap()
        .replacen("</p:spTree>", &format!("{picture}</p:spTree>"), 1);
    package.set_part(slide, xml.into_bytes());
    let relationships = package.get_or_create_part_rels(slide);
    relationships.add_with_id("rId20", IMAGE_RELATIONSHIP, "../media/image1.png");
    relationships.add_with_id("rId21", IMAGE_RELATIONSHIP, "../media/image2.svg");
    let mut bytes = Cursor::new(Vec::new());
    package.write_to(&mut bytes).unwrap();
    Presentation::from_bytes(&bytes.into_inner()).expect("SVG picture deck opens")
}

/// The messages of a PDF render of `prs` that say content was left out.
#[cfg(feature = "render")]
fn left_out(prs: &Presentation) -> (Vec<u8>, Vec<String>) {
    let options = oxoffice_pptx::PptxRenderOptions::default().with_bundled_fonts_only(true);
    let (pdf, notes) = prs.to_pdf_with_diagnostics(&[], options).unwrap();
    let notes = notes
        .into_iter()
        .filter(|note| note.is_left_out())
        .map(|note| note.message)
        .collect();
    (pdf, notes)
}

/// The package of `prs`, opened for the tests that rewrite a part by hand.
#[cfg(feature = "render")]
fn package_of(prs: &Presentation) -> OpcPackage {
    OpcPackage::from_reader(Cursor::new(prs.to_bytes().unwrap())).unwrap()
}

#[cfg(feature = "render")]
fn deck_of(package: &OpcPackage) -> Presentation {
    let mut bytes = Cursor::new(Vec::new());
    package.write_to(&mut bytes).unwrap();
    Presentation::from_bytes(&bytes.into_inner()).unwrap()
}

#[test]
#[cfg(feature = "svg")]
fn an_svg_picture_takes_its_size_from_the_svg_when_none_is_given() {
    // (width, height, shown at)
    let cases = [
        (None, None, (19_050, 19_050)),
        (Some(INCH), None, (INCH, INCH)),
        (None, Some(2 * INCH), (2 * INCH, 2 * INCH)),
    ];
    for (width, height, (shown_width, shown_height)) in cases {
        let mut prs = blank_deck(1);
        let picture = prs
            .add_picture(
                0,
                SVG,
                "logo.svg",
                Emu(0),
                Emu(0),
                width.map(Emu),
                height.map(Emu),
            )
            .unwrap();
        assert_eq!(picture.size(), Some((Emu(shown_width), Emu(shown_height))));
    }
}

#[test]
#[cfg(feature = "render")]
fn a_picture_with_only_an_svg_blip_is_drawn_from_the_svg() {
    // PowerPoint for Mac inserts an SVG with no `r:embed` on `a:blip`.
    let mut package = package_of(&svg_picture_deck(&png(2, 2, [255, 0, 0])));
    let slide = "/ppt/slides/slide1.xml";
    let xml = String::from_utf8(package.get_part(slide).unwrap().to_vec())
        .unwrap()
        .replacen("<a:blip r:embed=\"rId20\">", "<a:blip>", 1);
    package.set_part(slide, xml.into_bytes());
    let (pdf, notes) = left_out(&deck_of(&package));
    assert!(notes.is_empty(), "{notes:?}");
    // Drawn at the size it is shown (one inch at 192 dpi), not the 2 px declared.
    let pictures = oxoffice_render_test::pdf::Pdf::read(&pdf).pictures(0);
    assert_eq!(pictures.len(), 1);
    assert_eq!(pictures[0].pixels, (192, 192), "{:?}", pictures[0].pixels);
}

#[test]
#[cfg(feature = "render")]
fn a_picture_the_render_leaves_out_is_named_with_its_slide_and_why() {
    let mut prs = blank_deck(2);
    prs.add_picture(
        1,
        &gif(2, 2),
        "dot.gif",
        Emu(0),
        Emu(0),
        Some(Emu(INCH)),
        Some(Emu(INCH)),
    )
    .unwrap();
    let (_, notes) = left_out(&prs);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].starts_with("slide 2: picture "), "{}", notes[0]);
    assert!(notes[0].contains("left out of the render"), "{}", notes[0]);
    assert!(notes[0].contains("gif"), "{}", notes[0]);
}

#[test]
#[cfg(feature = "render")]
fn a_png_over_the_decode_limit_is_drawn_at_the_size_it_is_shown_in_both_outputs() {
    // 4100 x 4100 RGBA is 64.1 MiB decoded, just over the limit; the picture
    // is one inch square: red on its left half, blue on its right.
    let side = 4100u32;
    let mut pixmap = tiny_skia::Pixmap::new(side, side).unwrap();
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(255, 0, 0, 255);
    pixmap.fill_rect(
        tiny_skia::Rect::from_xywh(0.0, 0.0, side as f32 / 2.0, side as f32).unwrap(),
        &paint,
        tiny_skia::Transform::identity(),
        None,
    );
    paint.set_color_rgba8(0, 0, 255, 255);
    pixmap.fill_rect(
        tiny_skia::Rect::from_xywh(side as f32 / 2.0, 0.0, side as f32 / 2.0, side as f32).unwrap(),
        &paint,
        tiny_skia::Transform::identity(),
        None,
    );
    let mut prs = blank_deck(1);
    prs.add_picture(
        0,
        &pixmap.encode_png().unwrap(),
        "big.png",
        Emu(0),
        Emu(0),
        Some(Emu(INCH)),
        Some(Emu(INCH)),
    )
    .unwrap();
    let options = oxoffice_pptx::PptxRenderOptions::default().with_bundled_fonts_only(true);
    let (pdf, notes) = prs.to_pdf_with_diagnostics(&[], options).unwrap();
    assert!(notes.iter().all(|note| !note.is_left_out()), "{notes:?}");
    let pictures = oxoffice_render_test::pdf::Pdf::read(&pdf).pictures(0);
    assert_eq!(pictures.len(), 1);
    // 300 dpi of one inch, not one pixel and not the 4100 stored.
    assert_eq!(pictures[0].pixels, (300, 300));
    assert_eq!(&pictures[0].data[..3], &[255, 0, 0]);
    assert_eq!(&pictures[0].data[299 * 3..300 * 3], &[0, 0, 255]);
    // A slide image at 72 dpi: the picture is the first inch.
    let (png, _) = prs
        .render_slide_to_png_with_diagnostics(0, 72.0, &[], options)
        .unwrap();
    let pixels = oxoffice_render_test::fingerprint::Pixels::decode(&png.unwrap());
    let at = |x: u32, y: u32| {
        let index = ((y * pixels.width + x) * 4) as usize;
        [
            pixels.rgba[index],
            pixels.rgba[index + 1],
            pixels.rgba[index + 2],
        ]
    };
    assert_eq!(at(10, 36), [255, 0, 0]);
    assert_eq!(at(62, 36), [0, 0, 255]);
}

#[test]
fn an_svg_picture_saved_by_powerpoint_reads_as_its_png_and_keeps_its_svg() {
    let fallback = png(2, 2, [255, 0, 0]);
    let prs = reopen(&svg_picture_deck(&fallback));
    let read = prs.picture_image(0, 40).unwrap();
    assert_eq!(read.bytes, fallback.as_slice());
    assert_eq!(read.content_type, "image/png");
    let picture = prs.slide(0).unwrap().shape(0).unwrap();
    assert_eq!(picture.alt_text().as_deref(), Some("Logo"));
    let xml = String::from_utf8(picture.xml().unwrap()).unwrap();
    assert!(xml.contains("svgBlip"), "{xml}");
    assert_eq!(stored_media(&prs), sorted(vec![fallback, SVG.to_vec()]));
}

#[test]
#[cfg(feature = "render")]
fn replacing_the_image_of_an_svg_picture_replaces_the_svg_too() {
    let blue = png(2, 2, [0, 0, 255]);
    let new_svg: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><rect width="2" height="2" fill="blue"/></svg>"#;
    // (new image, whether the picture keeps an svgBlip, media parts left)
    let cases: [(&[u8], bool, usize); 2] = [(&blue, false, 1), (new_svg, true, 2)];
    for (image, keeps_svg, media) in cases {
        let mut prs = svg_picture_deck(&png(2, 2, [255, 0, 0]));
        prs.replace_picture_image(0, 40, image).unwrap();
        let prs = reopen(&prs);
        assert!(prs.validate().is_empty(), "{:?}", prs.validate());
        let picture = prs.slide(0).unwrap().shape(0).unwrap();
        let xml = String::from_utf8(picture.xml().unwrap()).unwrap();
        assert_eq!(xml.contains("svgBlip"), keeps_svg, "{xml}");
        let stored = stored_media(&prs);
        assert_eq!(stored.len(), media, "the old images are gone");
        assert!(
            stored.iter().all(|bytes| bytes.as_slice() != SVG),
            "the old SVG is gone"
        );
        assert!(
            stored
                .iter()
                .any(|bytes| bytes.as_slice() == image || keeps_svg)
        );
        let (_, notes) = left_out(&prs);
        assert!(notes.is_empty(), "{notes:?}");
    }
}

#[test]
fn an_svg_picture_takes_both_its_images_when_removed() {
    let mut prs = svg_picture_deck(&png(2, 2, [255, 0, 0]));
    prs.remove_shape(0, 0).unwrap();
    let prs = reopen(&prs);
    assert!(prs.validate().is_empty(), "{:?}", prs.validate());
    assert!(media_parts(&prs).is_empty());
}

// Alt text, title, decorative

#[test]
fn alt_text_can_be_cleared_and_refuses_characters_xml_cannot_carry() {
    let mut prs = blank_deck(1);
    add_picture(&mut prs, 0, &png(2, 2, [0, 0, 0]), (None, None));
    {
        let mut slide = prs.slide_mut(0).unwrap();
        let mut picture = slide.shape_mut(0).unwrap();
        picture.set_alt_text(Some("A chart")).unwrap();
        let error = picture.set_alt_text(Some("A\u{1}chart")).unwrap_err();
        assert!(error.to_string().contains("U+0001"), "{error}");
    }
    let mut prs = reopen(&prs);
    assert_eq!(
        prs.slide(0)
            .unwrap()
            .shape(0)
            .unwrap()
            .alt_text()
            .as_deref(),
        Some("A chart")
    );

    prs.slide_mut(0)
        .unwrap()
        .shape_mut(0)
        .unwrap()
        .set_alt_text(None)
        .unwrap();
    let prs = reopen(&prs);
    assert_eq!(prs.slide(0).unwrap().shape(0).unwrap().alt_text(), None);
}

#[test]
fn a_picture_title_and_decorative_flag_survive_a_save() {
    let mut prs = blank_deck(1);
    add_picture(&mut prs, 0, &png(2, 2, [0, 0, 0]), (None, None));
    assert!(!prs.slide(0).unwrap().shape(0).unwrap().decorative());
    {
        let mut slide = prs.slide_mut(0).unwrap();
        let mut picture = slide.shape_mut(0).unwrap();
        picture.set_title(Some("Quarterly revenue")).unwrap();
        picture.set_decorative(true).unwrap();
    }
    let prs = reopen(&prs);
    let picture = prs.slide(0).unwrap().shape(0).unwrap();
    assert_eq!(picture.title().as_deref(), Some("Quarterly revenue"));
    assert!(picture.decorative());
}

// Replacing

#[test]
fn replacing_the_image_keeps_the_picture_geometry_name_and_alt_text() {
    let mut prs = blank_deck(1);
    let id = add_picture(
        &mut prs,
        0,
        &png(30, 20, [200, 0, 0]),
        (Some(3 * INCH), None),
    );
    let index = shape_index(&prs, 0, id);
    prs.slide_mut(0)
        .unwrap()
        .shape_mut(index)
        .unwrap()
        .set_alt_text(Some("Sales"))
        .unwrap();
    // A wider image still fills the picture's box: the box does not change.
    let replacement = jpeg(60, 20, None);
    prs.replace_picture_image(0, id, &replacement).unwrap();

    let prs = reopen(&prs);
    let read = prs.picture_image(0, id).unwrap();
    assert_eq!(read.bytes, replacement.as_slice());
    assert_eq!(read.content_type, "image/jpeg");
    let picture = prs.slide(0).unwrap().shape(index).unwrap();
    assert_eq!(picture.position(), Some((Emu(INCH), Emu(INCH))));
    assert_eq!(picture.size(), Some((Emu(3 * INCH), Emu(2 * INCH))));
    assert_eq!(picture.alt_text().as_deref(), Some("Sales"));
    assert_eq!(picture.non_visual_name(), Some(format!("Picture {id}")));
}

#[test]
fn replacing_is_refused_for_bytes_that_are_not_an_image_or_a_shape_that_is_not_a_picture() {
    let mut prs = blank_deck(1);
    let picture = add_picture(&mut prs, 0, &png(4, 4, [1, 1, 1]), (None, None));
    let textbox = add_textbox(&mut prs, 0);
    let before = prs.to_bytes().unwrap();

    let error = prs
        .replace_picture_image(0, picture, b"not an image")
        .unwrap_err();
    assert!(
        error.to_string().contains("not a supported image"),
        "{error}"
    );
    let error = prs
        .replace_picture_image(0, textbox, &png(2, 2, [0, 0, 0]))
        .unwrap_err();
    assert!(error.to_string().contains("is not a picture"), "{error}");
    let error = prs.picture_image(0, textbox).unwrap_err();
    assert!(error.to_string().contains("is not a picture"), "{error}");
    assert!(prs.picture_image(0, 999).is_err(), "no shape has id 999");
    assert_eq!(prs.to_bytes().unwrap(), before);
}

#[test]
fn a_duplicated_slide_shares_the_image_until_one_copy_is_replaced() {
    let image = png(8, 8, [50, 50, 50]);
    let mut prs = blank_deck(1);
    let id = add_picture(&mut prs, 0, &image, (None, None));
    prs.duplicate_slide(0).unwrap();
    let copy = only_picture(&prs, 1);
    assert_eq!(media_parts(&prs).len(), 1, "the copy shares the image part");

    let replacement = png(8, 8, [250, 250, 0]);
    prs.replace_picture_image(1, copy, &replacement).unwrap();
    let prs = reopen(&prs);
    assert_eq!(prs.picture_image(0, id).unwrap().bytes, image.as_slice());
    assert_eq!(
        prs.picture_image(1, copy).unwrap().bytes,
        replacement.as_slice()
    );
}

// Cropping

#[test]
fn a_crop_reads_back_after_a_save_and_a_zero_crop_shows_the_whole_image() {
    let mut prs = blank_deck(1);
    let id = add_picture(&mut prs, 0, &png(4, 4, [0, 0, 0]), (None, None));
    assert_eq!(
        crop(&prs, 0, id),
        Some([0; 4]),
        "a new picture is not cropped"
    );
    // A quarter off the left, an eighth off the bottom, and the right edge
    // pushed out by a tenth.
    set_crop(&mut prs, 0, 0, [25_000, 0, -10_000, 12_500]).unwrap();
    let mut prs = reopen(&prs);
    assert_eq!(crop(&prs, 0, id), Some([25_000, 0, -10_000, 12_500]));

    set_crop(&mut prs, 0, 0, [0; 4]).unwrap();
    let prs = reopen(&prs);
    assert_eq!(crop(&prs, 0, id), Some([0; 4]));
}

// A crop is drawn: the whole image is stretched so that the part the source
// rectangle keeps fills the picture's box, which clips the rest. A negative
// side extends the picture instead, so the image is drawn smaller and the box
// stays blank where it stops. The PDF reports the whole image's rectangle.
#[test]
#[cfg(feature = "render")]
fn a_crop_draws_the_whole_image_larger_and_a_negative_crop_smaller_than_the_box() {
    // (crop, left, width, height of the whole image in pt) of a 72 pt box at 72.
    let rows = [
        ([0, 0, 0, 0], 72, 72, 72),
        ([25_000, 0, 0, 0], 48, 96, 72),
        ([0, 50_000, 0, 0], 72, 72, 144),
        ([-25_000, 0, 0, 0], 86, 58, 72),
        ([0, 0, -50_000, -50_000], 72, 48, 48),
    ];
    for (edges, left, width, height) in rows {
        let mut prs = blank_deck(1);
        let size = (Some(INCH), Some(INCH));
        add_picture(&mut prs, 0, &png(4, 4, [0, 0, 0]), size);
        set_crop(&mut prs, 0, 0, edges).unwrap();
        let options = oxoffice_pptx::PptxRenderOptions::default().with_bundled_fonts_only(true);
        let (pdf, _) = prs.to_pdf_with_diagnostics(&[], options).unwrap();
        let pictures = oxoffice_render_test::pdf::Pdf::read(&pdf).pictures(0);
        let rect = pictures[0].rect.map(|value| value.round() as i64);
        assert_eq!(
            (rect[0], rect[2], rect[3]),
            (left, width, height),
            "{edges:?}"
        );
    }
}

#[test]
fn only_a_picture_can_be_cropped() {
    let mut prs = blank_deck(1);
    let textbox = add_textbox(&mut prs, 0);
    assert_eq!(crop(&prs, 0, textbox), None);
    let before = prs.to_bytes().unwrap();
    let error = set_crop(&mut prs, 0, 0, [10_000, 0, 0, 0]).unwrap_err();
    assert!(
        matches!(error, Error::UnsupportedShapeMutation { .. }),
        "{error}"
    );
    assert_eq!(prs.to_bytes().unwrap(), before);
}

// Removing, and the media parts pictures share

#[test]
fn an_image_the_background_and_the_layout_also_show_stays_when_the_picture_changes_or_goes() {
    let image = png(4, 4, [1, 2, 3]);
    let mut prs = blank_deck(1);
    let layout = ShapeOwner::Layout(layout_named(&prs, "Blank"));
    prs.shapes_mut_at(layout, &[])
        .unwrap()
        .add_picture(&image, "logo.png", Emu(0), Emu(0), Some(Emu(INCH)), None)
        .unwrap();
    let id = add_picture(&mut prs, 0, &image, (None, None));
    prs.set_picture_fill(
        &FillOwnerLocation::SlideBackground { slide_index: 0 },
        &image,
        "bg.png",
    )
    .unwrap();
    assert_eq!(media_parts(&prs).len(), 1, "one image, three users");

    let other = gif(2, 2);
    prs.replace_picture_image(0, id, &other).unwrap();
    let mut prs = reopen(&prs);
    assert_eq!(stored_media(&prs), sorted(vec![image.clone(), other]));

    prs.remove_shape(0, shape_index(&prs, 0, id)).unwrap();
    let prs = reopen(&prs);
    assert!(prs.validate().is_empty(), "{:?}", prs.validate());
    assert_eq!(stored_media(&prs), vec![image]);
    assert!(matches!(
        prs.slide(0).unwrap().background_fill(),
        Some(Fill::Blip(_))
    ));
}

#[test]
fn a_picture_inside_a_group_reads_back_and_goes_with_its_group() {
    let images = [png(6, 6, [0, 0, 200]), png(6, 6, [0, 200, 0])];
    let mut prs = blank_deck(1);
    prs.shapes_mut(0, &[]).unwrap().add_group_shape().unwrap();
    for image in &images {
        prs.shapes_mut(0, &[0])
            .unwrap()
            .add_picture(image, "a.png", Emu(0), Emu(0), Some(Emu(INCH)), None)
            .unwrap();
    }

    let mut prs = reopen(&prs);
    let group = prs.slide(0).unwrap().shape(0).unwrap();
    assert_eq!(group.kind(), ShapeKind::Group);
    let ids: Vec<u32> = group
        .children()
        .filter_map(|child| child.non_visual_id())
        .collect();
    assert_eq!(ids.len(), 2);
    for (image, id) in images.iter().zip(&ids) {
        assert_eq!(prs.picture_image(0, *id).unwrap().bytes, image.as_slice());
    }

    prs.remove_shape(0, 0).unwrap();
    let prs = reopen(&prs);
    assert!(prs.validate().is_empty(), "{:?}", prs.validate());
    assert!(media_parts(&prs).is_empty());
}

// Picture placeholders

/// The deck after a new slide on `layout`, the new slide's index, and the
/// z-order index of its picture placeholder.
fn with_picture_placeholder_slide(
    mut prs: Presentation,
    layout: &str,
) -> (Presentation, usize, usize) {
    let layout = layout_named(&prs, layout);
    prs.add_slide(layout).unwrap();
    let slide = prs.len() - 1;
    let index = prs
        .slide(slide)
        .unwrap()
        .shapes()
        .position(|shape| shape.placeholder_type() == Some("pic"))
        .expect("the layout gives the slide a picture placeholder");
    (prs, slide, index)
}

#[test]
fn filling_a_picture_placeholder_puts_the_picture_in_its_place() {
    let (mut prs, _, index) = with_picture_placeholder_slide(new_deck(), "Picture with Caption");
    let slide = prs.slide(0).unwrap();
    let placeholder = slide.shape(index).unwrap();
    let id = placeholder.non_visual_id().unwrap();
    let name = placeholder.non_visual_name();
    let count = slide.shapes().len();
    let placeholder_box = prs.effective_geometry(0, &[index]).unwrap();
    assert!(placeholder_box.is_some(), "the placeholder has a box");
    let image = png(120, 60, [0, 90, 200]);
    prs.fill_picture_placeholder(0, &[index], &image, "photo.png")
        .unwrap();

    let prs = reopen(&prs);
    assert!(prs.validate().is_empty(), "{:?}", prs.validate());
    let slide = prs.slide(0).unwrap();
    assert_eq!(slide.shapes().len(), count);
    let picture = slide.shape(index).unwrap();
    assert_eq!(picture.kind(), ShapeKind::Picture);
    assert_eq!(picture.placeholder_type(), Some("pic"));
    assert_eq!(picture.non_visual_id(), Some(id));
    assert_eq!(picture.non_visual_name(), name);
    assert_eq!(
        prs.effective_geometry(0, &[index]).unwrap(),
        placeholder_box,
        "the picture takes the placeholder's box"
    );
    assert_eq!(prs.picture_image(0, id).unwrap().bytes, image.as_slice());
}

#[test]
fn a_picture_in_its_placeholder_survives_an_odp_round_trip() {
    // PowerPoint saves a filled picture placeholder with an empty
    // `p:spPr`: the picture keeps the place its layout gives it.
    let (mut prs, _, index) = with_picture_placeholder_slide(new_deck(), "Picture with Caption");
    let image = png(120, 60, [0, 90, 200]);
    prs.fill_picture_placeholder(0, &[index], &image, "photo.png")
        .unwrap();
    let mut package = OpcPackage::from_reader(Cursor::new(prs.to_bytes().unwrap())).unwrap();
    let part = "/ppt/slides/slide1.xml";
    let xml = String::from_utf8(package.get_part(part).unwrap().to_vec()).unwrap();
    let picture = xml.find("<p:pic>").unwrap();
    let start = picture + xml[picture..].find("<a:xfrm").unwrap();
    let end = start + xml[start..].find("</a:xfrm>").unwrap() + "</a:xfrm>".len();
    let mut xml = xml;
    xml.replace_range(start..end, "");
    package.set_part(part, xml.into_bytes());
    let mut out = Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    let prs = Presentation::from_bytes(&out.into_inner()).unwrap();

    let written = prs.to_odp_bytes().unwrap();
    assert!(
        !written
            .diagnostics
            .iter()
            .any(|diagnostic| format!("{diagnostic:?}").contains("without bounds")),
        "{:?}",
        written.diagnostics
    );
    let read = Presentation::from_odp_bytes(&written.bytes)
        .unwrap()
        .presentation;
    let pictures = read
        .slide(0)
        .unwrap()
        .shapes()
        .filter(|shape| shape.kind() == ShapeKind::Picture)
        .count();
    assert_eq!(pictures, 1);
}

#[test]
fn only_an_empty_picture_placeholder_takes_a_picture() {
    let (mut prs, _, index) = with_picture_placeholder_slide(new_deck(), "Picture with Caption");
    let title = prs
        .slide(0)
        .unwrap()
        .shapes()
        .position(|shape| shape.placeholder_type() == Some("title"))
        .unwrap();
    let image = png(4, 4, [1, 2, 3]);
    let before = prs.to_bytes().unwrap();
    assert!(
        prs.fill_picture_placeholder(0, &[title], &image, "a.png")
            .is_err()
    );
    let error = prs
        .fill_picture_placeholder(0, &[index], b"not an image", "a.png")
        .unwrap_err();
    assert!(matches!(error, Error::UnsupportedPicture { .. }), "{error}");
    assert_eq!(prs.to_bytes().unwrap(), before);

    prs.fill_picture_placeholder(0, &[index], &image, "a.png")
        .unwrap();
    let filled = prs.to_bytes().unwrap();
    assert!(
        prs.fill_picture_placeholder(0, &[index], &image, "a.png")
            .is_err()
    );
    assert_eq!(prs.to_bytes().unwrap(), filled);
}

// Corpus decks

// Media

#[test]
fn a_video_keeps_its_bytes_and_poster_and_takes_them_away_when_removed() {
    let video = b"\0\0\0\x18ftypisom\0\0\0\0isomiso2 a short clip";
    let poster = png(16, 9, [0, 0, 0]);
    let mut prs = blank_deck(1);
    let id = prs
        .add_media(
            0,
            MediaKind::Video,
            MediaSourceInput::Embedded(EmbeddedMediaInput {
                bytes: video,
                filename: "clip.mp4",
                content_type: "video/mp4",
            }),
            MediaPoster {
                bytes: &poster,
                filename: "poster.png",
            },
            Emu(0),
            Emu(0),
            Emu(4 * INCH),
            Emu(9 * INCH / 4),
            MediaPlaybackSettings::default(),
        )
        .unwrap()
        .non_visual_id()
        .unwrap();

    let prs = reopen(&prs);
    let media = prs.media(0).unwrap();
    assert_eq!(media.len(), 1);
    assert_eq!((media[0].shape_id, media[0].kind), (id, MediaKind::Video));
    assert!(
        matches!(&media[0].source, MediaLocation::Embedded { content_type, .. } if content_type == "video/mp4"),
        "{:?}",
        media[0].source
    );
    assert_eq!(
        prs.extract_media(0, id).unwrap().as_deref(),
        Some(&video[..])
    );
    assert_eq!(prs.picture_image(0, id).unwrap().bytes, poster.as_slice());
    let shape = prs
        .slide(0)
        .unwrap()
        .shape(shape_index(&prs, 0, id))
        .unwrap();
    assert_eq!(shape.shape_type(), Some(ShapeType::Media));

    // Through the media call or as any other shape.
    let mut by_media = prs.clone();
    by_media.remove_media(0, id).unwrap();
    let mut by_shape = prs;
    by_shape
        .remove_shape(0, shape_index(&by_shape, 0, id))
        .unwrap();
    for prs in [reopen(&by_media), reopen(&by_shape)] {
        assert!(prs.media(0).unwrap().is_empty());
        assert!(
            media_parts(&prs).is_empty(),
            "{:?}",
            media_parts(&prs).keys()
        );
    }
}

mod system {
    use super::*;

    #[test]
    #[cfg(feature = "render")]
    fn an_added_svg_is_written_as_powerpoint_writes_it_and_renders_without_a_note() {
        let mut prs = blank_deck(1);
        prs.add_picture(
            0,
            SVG,
            "logo.svg",
            Emu(0),
            Emu(0),
            Some(Emu(INCH)),
            Some(Emu(INCH)),
        )
        .unwrap();
        let prs = reopen(&prs);
        let package = package_of(&prs);
        let slide = String::from_utf8(package.get_part("/ppt/slides/slide1.xml").unwrap().to_vec())
            .unwrap();
        assert!(
            slide.contains("{96DAC541-7B7A-43D3-8B79-37D633B846F1}"),
            "{slide}"
        );
        assert!(slide.contains("svgBlip"), "{slide}");
        let media = media_parts(&prs);
        assert_eq!(media.len(), 2, "{:?}", media.keys());
        // The fallback is a PNG of 192 dpi at one inch, numbered before the SVG.
        let png = media
            .iter()
            .find(|(name, _)| name.ends_with(".png"))
            .unwrap()
            .1;
        assert_eq!(&png[16..24], &[0, 0, 0, 192, 0, 0, 0, 192]);
        let (pdf, notes) = left_out(&prs);
        assert!(notes.is_empty(), "{notes:?}");
        assert!(String::from_utf8_lossy(&pdf).contains("/Subtype /Image"));
    }
}
