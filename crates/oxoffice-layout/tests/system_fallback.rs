#![cfg(feature = "bundled-fonts")]
//! The system-font fallback: bundled fonts first, a system font only for the
//! characters they cannot draw.
//!
//! The host's fonts differ between machines, so these tests give the fallback
//! tier a fixed set of fonts (`tests/fixtures`, see its README) in place of
//! the host scan. The host scan itself is exercised by the docx and pptx
//! render tests, which hold on any machine.

use std::sync::Arc;

use oxoffice_layout::{
    Color, FontFile, FontId, FontManager, GlyphRun, PageFrame, Point, PositionedElement,
    SystemFonts, TextDirection, TextSegment, glyph_coverage_diagnostics,
};

const FALLBACK_TEST: &[u8] = include_bytes!("fixtures/OxofficeFallbackTest.otf");
const NAMED_TEST: &[u8] = include_bytes!("fixtures/OxofficeNamedTest.otf");
/// Outlines and an `sbix` strike: an outline for 猫, an empty glyph for 犬.
const STRIKE_TEST: &[u8] = include_bytes!("fixtures/OxofficeStrikeTest.otf");
/// A colour bitmap face (no outlines) mapping U+1F4DD and U+732B.
const COLOUR_EMOJI_TEST: &[u8] = include_bytes!("fixtures/OxofficeColourEmojiTest.ttf");

fn fallback_fonts(order: &[(&str, &[u8])]) -> Vec<FontFile> {
    order
        .iter()
        .map(|(family, data)| FontFile {
            family: (*family).to_owned(),
            data: data.to_vec(),
        })
        .collect()
}

/// A manager whose system tier is the fallback test font, then the named one.
fn manager() -> FontManager {
    FontManager::new_with_fallback_fonts(&fallback_fonts(&[
        ("Oxoffice Fallback Test", FALLBACK_TEST),
        ("Oxoffice Named Test", NAMED_TEST),
    ]))
    .expect("fallback fonts load")
}

fn family(fonts: &FontManager, id: FontId) -> String {
    fonts.font_data(id).expect("font is loaded").family
}

#[test]
fn text_the_bundled_fonts_cover_never_opens_the_system_tier() {
    let mut fonts = manager();
    assert_eq!(fonts.system_fonts(), SystemFonts::Fallback);

    let latin = fonts
        .resolve_font_for_text(Some("Calibri"), false, false, "Hello")
        .unwrap();
    assert_eq!(family(&fonts, latin), "Carlito");
    // The bundled Noto Sans SC subset draws these two ideographs.
    let han = fonts
        .resolve_font_for_text(Some("Calibri"), false, false, "你好")
        .unwrap();
    assert_eq!(family(&fonts, han), "Noto Sans SC");

    assert!(!fonts.system_fallback_opened());
    assert!(!fonts.is_system_fallback_font(latin));
    assert!(!fonts.is_system_fallback_font(han));
}

#[test]
fn characters_no_bundled_font_has_are_drawn_with_a_system_font() {
    let mut fonts = manager();

    let cat = fonts
        .resolve_font_for_text(Some("Calibri"), false, false, "猫")
        .unwrap();

    assert!(fonts.system_fallback_opened());
    assert!(fonts.is_system_fallback_font(cat));
    // The PDF and the diagnostics see the font's own family name.
    assert_eq!(family(&fonts, cat), "Oxoffice Fallback Test");
    let shaped = fonts.shape_text(cat, "猫", 12.0).unwrap();
    assert!(shaped.glyph_ids.iter().all(|glyph| *glyph != 0));
}

#[test]
fn a_system_font_is_never_chosen_by_its_family_name() {
    let mut fonts = manager();
    // Open the system tier first, so its faces are known to the manager.
    fonts
        .resolve_font_for_text(Some("Calibri"), false, false, "猫")
        .unwrap();
    assert!(fonts.system_fallback_opened());

    // The named test font covers this Latin text and carries the requested
    // name, but family resolution only sees the bundled fonts.
    let latin = fonts
        .resolve_font_for_text(Some("Oxoffice Named Test"), false, false, "abc")
        .unwrap();
    assert!(!fonts.is_system_fallback_font(latin));
    assert_ne!(family(&fonts, latin), "Oxoffice Named Test");
    let by_name = fonts
        .resolve_font(Some("Oxoffice Named Test"), false, false)
        .unwrap();
    assert!(!fonts.is_system_fallback_font(by_name));
}

#[test]
fn a_system_font_that_rescued_a_run_does_not_take_text_the_bundled_fonts_cover() {
    // The named test font comes first and covers both runs.
    let mut fonts = FontManager::new_with_fallback_fonts(&fallback_fonts(&[
        ("Oxoffice Named Test", NAMED_TEST),
        ("Oxoffice Fallback Test", FALLBACK_TEST),
    ]))
    .unwrap();

    let cat = fonts
        .resolve_font_for_text(Some("Calibri"), false, false, "猫")
        .unwrap();
    assert_eq!(family(&fonts, cat), "Oxoffice Named Test");

    let han = fonts
        .resolve_font_for_text(Some("Calibri"), false, false, "你好")
        .unwrap();
    assert_eq!(family(&fonts, han), "Noto Sans SC");
    assert!(!fonts.is_system_fallback_font(han));
}

#[test]
fn a_run_the_bundled_fonts_cover_between_them_never_takes_a_system_font() {
    // No bundled face has both scripts (你好 is in Noto Sans SC, こ in Noto
    // Sans JP), while the named test font has all three characters.
    let mut fonts = FontManager::new_with_fallback_fonts(&fallback_fonts(&[(
        "Oxoffice Named Test",
        NAMED_TEST,
    )]))
    .unwrap();

    let mixed = fonts
        .resolve_font_for_text(Some("Calibri"), false, false, "你好こ")
        .unwrap();

    assert!(!fonts.is_system_fallback_font(mixed));
    assert!(!fonts.system_fallback_opened());
}

#[test]
fn a_run_the_multilingual_layout_splits_keeps_the_bundled_face_that_draws_part_of_it() {
    // The named test font has every character of both runs, but a system
    // face never takes characters a bundled face draws: the run keeps a
    // bundled face and only the missing graphemes take a system font.
    let mut fonts = FontManager::new_with_fallback_fonts(&fallback_fonts(&[(
        "Oxoffice Named Test",
        NAMED_TEST,
    )]))
    .unwrap();

    let latin = fonts
        .resolve_font_for_split_text(Some("Calibri"), false, false, "abc猫")
        .unwrap();
    assert_eq!(family(&fonts, latin), "Carlito");
    let han = fonts
        .resolve_font_for_split_text(Some("Calibri"), false, false, "你好猫")
        .unwrap();
    assert_eq!(family(&fonts, han), "Noto Sans SC");
}

#[test]
fn the_multilingual_layout_gives_only_the_missing_grapheme_a_system_font() {
    let mut fonts = FontManager::new_with_fallback_fonts(&fallback_fonts(&[(
        "Oxoffice Named Test",
        NAMED_TEST,
    )]))
    .unwrap();
    let text = "你好猫";
    let run = fonts
        .resolve_font_for_split_text(Some("Calibri"), false, false, text)
        .unwrap();

    let spans = fonts
        .shape_multilingual_paragraph(
            vec![(segment(&fonts, run, text), None)],
            TextDirection::LeftToRight,
            false,
        )
        .unwrap();

    let drawn: Vec<(String, String, bool)> = spans
        .iter()
        .map(|span| {
            (
                span.text().to_owned(),
                family(&fonts, span.font_id()),
                fonts.is_system_fallback_font(span.font_id()),
            )
        })
        .collect();
    assert_eq!(
        drawn,
        vec![
            ("你".to_owned(), "Noto Sans SC".to_owned(), false),
            ("好".to_owned(), "Noto Sans SC".to_owned(), false),
            ("猫".to_owned(), "Oxoffice Named Test".to_owned(), true),
        ]
    );
}

#[test]
fn a_run_no_layout_splits_takes_the_system_font_that_draws_all_of_it() {
    // Chart labels, list markers and watermarks are shaped with one face: a
    // bundled face would leave 猫 a box.
    let mut fonts = FontManager::new_with_fallback_fonts(&fallback_fonts(&[(
        "Oxoffice Named Test",
        NAMED_TEST,
    )]))
    .unwrap();

    let label = fonts
        .resolve_font_for_text(Some("Calibri"), false, false, "abc猫")
        .unwrap();

    assert!(fonts.is_system_fallback_font(label));
    assert_eq!(family(&fonts, label), "Oxoffice Named Test");
}

#[test]
fn a_joiner_a_bundled_face_maps_does_not_keep_a_run_off_the_system_tier() {
    let mut fonts = manager();
    // U+200D is mapped by Carlito and other bundled faces; 猫 is not.
    let run = fonts
        .resolve_font_for_split_text(Some("Calibri"), false, false, "猫\u{200d}犬")
        .unwrap();
    assert!(fonts.is_system_fallback_font(run));
    // The Noto Sans SC subset lacks the joiner too, which other bundled faces map.
    let run = fonts
        .resolve_font_for_split_text(Some("Noto Sans SC"), false, false, "猫\u{200d}犬")
        .unwrap();
    assert!(fonts.is_system_fallback_font(run));
}

fn segment(fonts: &FontManager, font_id: FontId, text: &str) -> TextSegment {
    let shaped = fonts.shape_text(font_id, text, 12.0).unwrap();
    TextSegment {
        text: text.to_owned(),
        direction: TextDirection::LeftToRight,
        source: None,
        font_id,
        measure_font: None,
        font_size: 12.0,
        width: shaped.width,
        glyph_ids: shaped.glyph_ids,
        advances: shaped.advances,
        ascent: 10.0,
        descent: 2.0,
        line_gap: 0.0,
        color: Color::BLACK,
        bold: false,
        italic: false,
        underline: None,
        strike: false,
        dstrike: false,
        highlight: None,
        baseline_offset: 0.0,
        hyperlink_url: None,
        field_kind: None,
        field_source: None,
        note: None,
        note_reference_source: None,
        form_mark: None,
    }
}

#[test]
fn a_run_no_bundled_font_draws_any_of_takes_one_system_font() {
    let mut fonts = manager();

    let run = fonts
        .resolve_font_for_text(Some("Calibri"), false, false, "猫犬 山川")
        .unwrap();

    assert!(fonts.is_system_fallback_font(run));
    assert_eq!(family(&fonts, run), "Oxoffice Fallback Test");
}

#[test]
fn a_skipped_system_search_does_not_mark_characters_as_missing_everywhere() {
    let mut fonts = manager();
    fonts
        .resolve_font_for_split_text(Some("Calibri"), false, false, "abc猫")
        .unwrap();
    // 猫 was not searched for in the system tier above; alone it is found.
    let cat = fonts
        .resolve_font_for_text(Some("Calibri"), false, false, "猫")
        .unwrap();
    assert!(fonts.is_system_fallback_font(cat));
}

#[test]
fn a_character_no_system_font_has_is_searched_for_once() {
    let mut fonts = manager();
    // 猫 and 犬 are in the test fonts; 한 is in no font at all.
    let first = fonts
        .resolve_font_for_text(Some("Calibri"), false, false, "猫한")
        .unwrap();
    assert!(fonts.is_system_fallback_font(first));
    assert_eq!(fonts.system_fallback_scans(), 1);

    // The next run holding it takes the font that drew the first, without
    // reading every system font again.
    let second = fonts
        .resolve_font_for_text(Some("Calibri"), false, false, "犬한")
        .unwrap();
    assert_eq!(second, first);
    assert_eq!(fonts.system_fallback_scans(), 1);
}

#[test]
fn a_system_family_is_read_once_for_its_coverage() {
    let mut fonts = manager();
    fonts
        .resolve_font_for_text(Some("Calibri"), false, false, "猫한")
        .unwrap();
    let reads = fonts.system_fallback_family_reads();
    assert_eq!(reads, 2, "both test families were read once");

    // A new character no font has scans the tier again, from memory.
    fonts
        .resolve_font_for_text(Some("Calibri"), false, false, "犬희")
        .unwrap();
    assert_eq!(fonts.system_fallback_scans(), 2);
    assert_eq!(fonts.system_fallback_family_reads(), reads);
}

#[test]
fn a_manager_with_the_host_fonts_first_says_so_on_any_host() {
    #[cfg(feature = "system-fonts")]
    assert_eq!(FontManager::new().system_fonts(), SystemFonts::First);
    #[cfg(not(feature = "system-fonts"))]
    assert_eq!(FontManager::new().system_fonts(), SystemFonts::Unavailable);
}

#[test]
fn the_system_tier_survives_a_change_of_caller_fonts() {
    let mut fonts = manager();
    fonts
        .resolve_font_for_text(Some("Calibri"), false, false, "猫")
        .unwrap();
    // Replacing the caller fonts rebuilds the font database.
    fonts.load_additional_fonts(&fallback_fonts(&[("Caller Cat", FALLBACK_TEST)]));
    fonts.load_additional_fonts(&[]);

    let cat = fonts
        .resolve_font_for_text(Some("Calibri"), false, false, "猫")
        .unwrap();
    assert!(fonts.is_system_fallback_font(cat));
    assert_eq!(family(&fonts, cat), "Oxoffice Fallback Test");
}

#[test]
fn bundled_only_fonts_draw_missing_characters_as_boxes() {
    let mut fonts = FontManager::new_deterministic().unwrap();
    assert_eq!(fonts.system_fonts(), SystemFonts::Off);

    let cat = fonts
        .resolve_font_for_text(Some("Calibri"), false, false, "猫")
        .unwrap();

    assert!(!fonts.system_fallback_opened());
    assert!(!fonts.is_system_fallback_font(cat));
    let shaped = fonts.shape_text(cat, "猫", 12.0).unwrap();
    assert_eq!(shaped.glyph_ids, vec![0]);
}

fn page_with(fonts: &mut FontManager, text: &str) -> Arc<PageFrame> {
    let id = fonts
        .resolve_font_for_text(Some("Calibri"), false, false, text)
        .unwrap();
    let shaped = fonts.shape_text(id, text, 12.0).unwrap();
    let run = GlyphRun {
        origin: Point { x: 72.0, y: 72.0 },
        font_id: id,
        font_size: 12.0,
        advances: shaped.advances,
        glyph_ids: shaped.glyph_ids,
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
    };
    Arc::new(PageFrame::new(
        1,
        612.0,
        792.0,
        vec![PositionedElement::Text(run)],
    ))
}

#[test]
fn the_diagnostic_names_the_system_font_that_drew_the_text() {
    let mut fonts = manager();
    let page = page_with(&mut fonts, "猫犬");

    let diagnostics = glyph_coverage_diagnostics(&[page], &fonts, "WAY OUT");

    let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(messages.len(), 1, "{messages:?}");
    let message = messages[0];
    assert!(
        message.contains("Chinese, Japanese or Korean ideograph (Han)")
            && message.contains("system font 'Oxoffice Fallback Test'")
            && message.contains("2 distinct characters"),
        "{message}"
    );
    assert!(!message.contains("empty boxes") && !message.contains("WAY OUT"));
}

#[test]
fn the_diagnostic_says_when_no_system_font_has_the_characters() {
    let mut fonts = manager();
    // Hangul: neither the bundled fonts nor the test fonts have it.
    let page = page_with(&mut fonts, "한국어");

    let diagnostics = glyph_coverage_diagnostics(&[page], &fonts, "WAY OUT");

    let message = &diagnostics.first().expect("one diagnostic").message;
    assert!(
        message.contains("Korean (Hangul)")
            && message.contains("drawn as empty boxes")
            && message.contains("no system font on this machine has them")
            && message.contains("WAY OUT"),
        "{message}"
    );
}

#[test]
fn the_bundled_only_diagnostic_names_the_switch_to_system_fonts() {
    let mut fonts = FontManager::new_deterministic().unwrap();
    let page = page_with(&mut fonts, "猫");

    let diagnostics = glyph_coverage_diagnostics(&[page], &fonts, "WAY OUT");

    let message = &diagnostics.first().expect("one diagnostic").message;
    assert!(
        message.contains("drawn as empty boxes")
            && message.contains("bundled fonts only")
            && message.contains("--bundled-fonts-only")
            && message.contains("WAY OUT"),
        "{message}"
    );
}

// A colour bitmap face (Noto Color Emoji) maps characters it has no outline
// for: a renderer cannot fill it and a PDF cannot embed it, so it never
// takes text, in the system tier or as a caller font, and a face with
// outlines that has the character takes it instead.
#[test]
fn a_colour_bitmap_face_never_takes_a_character_an_outline_face_has() {
    let tiers: [(&str, Vec<FontFile>, Vec<FontFile>); 2] = [
        (
            "system tier",
            fallback_fonts(&[
                ("Oxoffice Colour Emoji Test", COLOUR_EMOJI_TEST),
                ("Oxoffice Fallback Test", FALLBACK_TEST),
            ]),
            Vec::new(),
        ),
        (
            "caller font",
            fallback_fonts(&[("Oxoffice Fallback Test", FALLBACK_TEST)]),
            fallback_fonts(&[("Oxoffice Colour Emoji Test", COLOUR_EMOJI_TEST)]),
        ),
    ];
    for (name, system, caller) in tiers {
        let mut fonts = FontManager::new_with_fallback_fonts(&system).unwrap();
        fonts.load_additional_fonts(&caller);

        let cat = fonts
            .resolve_font_for_text(Some("Calibri"), false, false, "猫")
            .unwrap();
        assert_eq!(family(&fonts, cat), "Oxoffice Fallback Test", "{name}");

        // Asked for by name, the face stands aside for a face that draws the text.
        let named = fonts
            .resolve_font_for_text(Some("Oxoffice Colour Emoji Test"), false, false, "猫")
            .unwrap();
        assert_eq!(family(&fonts, named), "Oxoffice Fallback Test", "{name}");
    }
}

// A character only a colour bitmap face maps is drawn as a missing glyph, and
// a diagnostic names it.
#[test]
fn a_character_only_a_colour_bitmap_face_maps_is_a_missing_glyph_with_a_diagnostic() {
    let mut fonts = FontManager::new_with_fallback_fonts(&fallback_fonts(&[(
        "Oxoffice Colour Emoji Test",
        COLOUR_EMOJI_TEST,
    )]))
    .unwrap();

    let memo = fonts
        .resolve_font_for_text(Some("Calibri"), false, false, "\u{1F4DD}")
        .unwrap();
    assert!(!fonts.is_system_fallback_font(memo));
    assert_eq!(family(&fonts, memo), "Carlito");
    assert_eq!(
        fonts.shape_text(memo, "\u{1F4DD}", 12.0).unwrap().glyph_ids,
        [0]
    );

    let page = page_with(&mut fonts, "\u{1F4DD}");
    let diagnostics = glyph_coverage_diagnostics(&[page], &fonts, "WAY OUT");
    let messages: Vec<&str> = diagnostics.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(
        messages[0].contains("drawn as empty boxes")
            && messages[0].contains("1 distinct character, such as \"\u{1F4DD}\"")
            && messages[0].contains("WAY OUT"),
        "{messages:?}"
    );
}

// A face with outlines and a bitmap strike draws a character only when its
// glyph has an outline: scanned before a plain outline face, it takes 猫 (an
// outline) and leaves 犬 (a picture in the strike only) to the plain face.
// Each row starts a manager, so that the system tier is scanned afresh.
#[test]
fn a_face_with_outlines_and_a_strike_takes_only_the_characters_it_draws_as_outlines() {
    for (text, expected) in [
        ("猫", "Oxoffice Strike Test"),
        ("犬", "Oxoffice Fallback Test"),
    ] {
        let mut fonts = FontManager::new_with_fallback_fonts(&fallback_fonts(&[
            ("Oxoffice Strike Test", STRIKE_TEST),
            ("Oxoffice Fallback Test", FALLBACK_TEST),
        ]))
        .unwrap();

        let id = fonts
            .resolve_font_for_text(Some("Calibri"), false, false, text)
            .unwrap();

        assert_eq!(family(&fonts, id), expected, "{text}");
        assert!(fonts.is_system_fallback_font(id), "{text}");
    }
}
