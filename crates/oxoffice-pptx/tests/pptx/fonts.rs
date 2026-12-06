//! Embedded fonts: the licence and face checks a deck applies before it
//! embeds a font, the same as a Word document's.

use oxoffice_pptx::{EmbeddedFont, EmbeddedFontKind, FontEmbeddingLicense};

use crate::support::new_deck;

/// A 4 KB subset of Noto Sans Symbols 2, bundled with the layout crate under
/// the SIL Open Font License 1.1.
const NOTO_SYMBOLS_2: &[u8] =
    include_bytes!("../../../oxoffice-layout/fonts/NotoSansSymbols2-bullets-subset.ttf");

#[test]
fn a_license_identity_with_a_control_character_is_refused() {
    let mut prs = new_deck();
    let before = prs.to_bytes().expect("saves");
    for identity in ["OFL\u{1}1.1", "OFL\t1.1", "OFL 1.1\u{1f}"] {
        let font = EmbeddedFont::new(
            EmbeddedFontKind::Regular,
            NOTO_SYMBOLS_2.to_vec(),
            FontEmbeddingLicense::new(true, identity),
        );
        assert!(
            prs.embed_font("Noto Sans Symbols 2", font).is_err(),
            "{identity:?} is refused"
        );
    }
    assert_eq!(prs.to_bytes().expect("saves"), before);

    let font = EmbeddedFont::new(
        EmbeddedFontKind::Regular,
        NOTO_SYMBOLS_2.to_vec(),
        FontEmbeddingLicense::new(true, "SIL Open Font License 1.1"),
    );
    prs.embed_font("Noto Sans Symbols 2", font)
        .expect("a printable identity is accepted");
}

/// A deck whose one slide draws a run in Noto Sans Symbols 2, which it embeds.
fn deck_embedding_its_font() -> oxoffice_pptx::Presentation {
    let mut prs = new_deck();
    prs.add_slide(6).expect("a blank slide is added");
    prs.slide_mut(0)
        .unwrap()
        .add_textbox(
            oxoffice_pptx::Emu(914_400),
            oxoffice_pptx::Emu(914_400),
            oxoffice_pptx::Emu(4 * 914_400),
            oxoffice_pptx::Emu(914_400),
        )
        .unwrap()
        .set_text("marker")
        .unwrap();
    let font = EmbeddedFont::new(
        EmbeddedFontKind::Regular,
        NOTO_SYMBOLS_2.to_vec(),
        FontEmbeddingLicense::new(true, "SIL Open Font License 1.1"),
    );
    prs.embed_font("Noto Sans Symbols 2", font).unwrap();
    let mut package =
        oxoffice_opc::OpcPackage::from_reader(std::io::Cursor::new(prs.to_bytes().unwrap()))
            .unwrap();
    let part = "/ppt/slides/slide1.xml";
    let xml = String::from_utf8(package.get_part(part).unwrap().to_vec()).unwrap();
    let run = "<a:r><a:rPr lang=\"en-US\"><a:latin typeface=\"Noto Sans Symbols 2\"/></a:rPr>\
               <a:t>\u{2713}</a:t></a:r>";
    let xml = xml.replacen("marker</a:t></a:r>", &format!("marker</a:t></a:r>{run}"), 1);
    assert!(xml.contains("Noto Sans Symbols 2"));
    package.set_part(part, xml.into_bytes());
    let mut out = std::io::Cursor::new(Vec::new());
    package.write_to(&mut out).unwrap();
    oxoffice_pptx::Presentation::from_bytes(&out.into_inner()).unwrap()
}

/// A destination that does not embed fonts keeps its choice: slides imported
/// with their formatting come without the source's faces, which a diagnostic
/// names. One that leaves the choice open takes them and embeds.
#[test]
fn slides_imported_with_their_formatting_follow_the_destinations_font_embedding() {
    let source = deck_embedding_its_font();
    let options = oxoffice_pptx::ImportSlideOptions {
        keep_source_formatting: true,
        ..Default::default()
    };
    for (flag, embeds) in [(Some(false), false), (None, true), (Some(true), true)] {
        let mut destination = new_deck();
        destination.add_slide(0).unwrap();
        destination.set_embed_true_type_fonts(flag).unwrap();
        let (_, diagnostics) = destination
            .import_slides(&source, &[0], &options, &[])
            .unwrap_or_else(|error| panic!("{flag:?}: {error}"));
        let fonts = destination.embedded_fonts().unwrap();
        assert_eq!(!fonts.is_empty(), embeds, "{flag:?}");
        assert_eq!(
            destination.embed_true_type_fonts().unwrap(),
            if embeds { Some(true) } else { Some(false) },
            "{flag:?}"
        );
        let named = diagnostics
            .iter()
            .any(|message| message.contains("Noto Sans Symbols 2"));
        assert_eq!(named, !embeds, "{flag:?}: {diagnostics:?}");
        let reopened = oxoffice_pptx::Presentation::from_bytes(&destination.to_bytes().unwrap())
            .expect("the import saves and reopens");
        assert!(reopened.validate().is_empty(), "{flag:?}");
    }

    // Left open, with faces it holds unused, a destination does not embed
    // either: it keeps those faces and takes no other.
    let mut destination = new_deck();
    destination.add_slide(0).unwrap();
    let unused = EmbeddedFont::new(
        EmbeddedFontKind::Regular,
        NOTO_SYMBOLS_2.to_vec(),
        FontEmbeddingLicense::new(true, "SIL Open Font License 1.1"),
    );
    destination.embed_font("Unused Face", unused).unwrap();
    destination.set_embed_true_type_fonts(None).unwrap();
    let (_, diagnostics) = destination
        .import_slides(&source, &[0], &options, &[])
        .unwrap();
    let faces: Vec<String> = destination
        .embedded_fonts()
        .unwrap()
        .iter()
        .map(|font| font.typeface.clone())
        .collect();
    assert_eq!(faces, ["Unused Face"]);
    assert!(
        diagnostics
            .iter()
            .any(|message| message.contains("Noto Sans Symbols 2")),
        "{diagnostics:?}"
    );
}

/// The face with the `fsType` of its `OS/2` table set to `fs_type`.
fn font_with_fs_type(fs_type: u16) -> Vec<u8> {
    let mut data = NOTO_SYMBOLS_2.to_vec();
    let be16 = |at: usize, data: &[u8]| usize::from(u16::from_be_bytes([data[at], data[at + 1]]));
    let os2 = (0..be16(4, &data))
        .map(|index| 12 + index * 16)
        .find(|record| &data[*record..*record + 4] == b"OS/2")
        .expect("an OS/2 table");
    let offset = u32::from_be_bytes(data[os2 + 8..os2 + 12].try_into().unwrap()) as usize;
    data[offset + 8..offset + 10].copy_from_slice(&fs_type.to_be_bytes());
    data
}

#[test]
fn a_font_whose_licence_forbids_embedding_is_refused_unless_a_separate_licence_is_stated() {
    let license = || FontEmbeddingLicense::new(true, "SIL Open Font License 1.1");
    for (fs_type, refused) in [
        (0x0000, false),
        (0x0002, true),
        (0x0200, true),
        (0x0006, false),
    ] {
        let mut prs = new_deck();
        let before = prs.to_bytes().expect("saves");
        let font = |license| {
            EmbeddedFont::new(
                EmbeddedFontKind::Regular,
                font_with_fs_type(fs_type),
                license,
            )
        };
        let outcome = prs.embed_font("Noto Sans Symbols 2", font(license()));
        assert_eq!(outcome.is_err(), refused, "fsType {fs_type:#06x}");
        if refused {
            assert!(outcome.unwrap_err().to_string().contains("fsType"));
            assert_eq!(
                prs.to_bytes().expect("saves"),
                before,
                "a refusal changes nothing"
            );
            prs.embed_font(
                "Noto Sans Symbols 2",
                font(license().overriding_font_restriction()),
            )
            .expect("a separate licence is accepted");
        }
    }
}
