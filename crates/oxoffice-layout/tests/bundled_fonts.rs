//! The bundled fonts, embedded or given to a build that does not embed them.

use oxoffice_layout::bundled_fonts::{
    BUNDLED_FONT_FILES, bundled_font_data, bundled_fonts_available, register_bundled_fonts,
};

fn read(file: &str) -> Vec<u8> {
    std::fs::read(format!("{}/fonts/{file}", env!("CARGO_MANIFEST_DIR"))).expect("a font file")
}

/// The files of the list, as a build without the feature is given them.
fn the_files() -> Vec<(String, Vec<u8>)> {
    BUNDLED_FONT_FILES
        .iter()
        .map(|(family, file)| ((*family).to_owned(), read(file)))
        .collect()
}

#[test]
fn every_font_file_is_listed_once() {
    let mut listed: Vec<&str> = BUNDLED_FONT_FILES.iter().map(|(_, file)| *file).collect();
    listed.sort_unstable();
    let mut on_disk: Vec<String> =
        std::fs::read_dir(format!("{}/fonts", env!("CARGO_MANIFEST_DIR")))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.ends_with(".ttf"))
            .collect();
    on_disk.sort_unstable();
    assert_eq!(listed, on_disk);
}

#[cfg(feature = "bundled-fonts")]
#[test]
fn the_embedded_fonts_are_the_listed_files_in_the_listed_order() {
    assert!(bundled_fonts_available());
    let embedded = bundled_font_data();
    assert_eq!(embedded.len(), BUNDLED_FONT_FILES.len());
    for ((family, data), (listed, file)) in embedded.iter().zip(BUNDLED_FONT_FILES) {
        assert_eq!(family, listed);
        assert!(*data == read(file).as_slice(), "{file}");
    }
    // Embedded, there is nothing to give.
    assert!(register_bundled_fonts(the_files()).is_err());
}

#[cfg(not(feature = "bundled-fonts"))]
#[test]
fn a_build_given_the_files_has_the_fonts_the_embedded_build_has() {
    use oxoffice_layout::FontManager;

    // Nothing is drawn before the fonts come, and the render says why.
    assert!(!bundled_fonts_available());
    assert!(bundled_font_data().is_empty());
    let refused = FontManager::new_deterministic()
        .err()
        .expect("no fonts yet");
    assert!(
        refused.to_string().contains("register_bundled_fonts"),
        "{refused}"
    );

    // A set that is empty, or holds a file that is not a font, is refused and changes nothing.
    assert!(register_bundled_fonts(Vec::new()).is_err());
    let mut broken = the_files();
    broken[3].1 = vec![0, 1, 2, 3];
    assert!(
        register_bundled_fonts(broken)
            .unwrap_err()
            .contains("Carlito")
    );
    assert!(!bundled_fonts_available());

    register_bundled_fonts(the_files()).unwrap();
    assert!(bundled_fonts_available());
    let given = bundled_font_data();
    assert_eq!(given.len(), BUNDLED_FONT_FILES.len());
    for ((family, data), (listed, file)) in given.iter().zip(BUNDLED_FONT_FILES) {
        assert_eq!(family, listed);
        assert!(*data == read(file).as_slice(), "{file}");
    }

    // Only the first set counts.
    register_bundled_fonts(vec![("Other".to_owned(), read("Carlito-Regular.ttf"))]).unwrap();
    assert_eq!(bundled_font_data().len(), BUNDLED_FONT_FILES.len());

    // The font database is built from them: a family resolves as it does with the fonts embedded.
    let mut fonts = FontManager::new_deterministic().expect("fonts are loaded");
    let id = fonts
        .resolve_font_for_text(Some("Calibri"), false, false, "Hello")
        .expect("a font");
    assert_eq!(fonts.font_data(id).expect("loaded").family, "Carlito");
}

#[test]
fn a_font_table_record_gives_the_class_of_a_font() {
    use oxoffice_layout::FontClass;
    use oxoffice_layout::FontClass::{Mono, Sans, Serif};
    // (family, pitch, panose, charset) -> class
    let cases = [
        (Some("roman"), None, None, None, Some(Serif)),
        (Some("swiss"), None, None, None, Some(Sans)),
        // Fixed pitch decides first, whatever the family says.
        (Some("roman"), Some("fixed"), None, None, Some(Mono)),
        (Some("modern"), Some("fixed"), None, None, Some(Mono)),
        // `modern` of a proportional font says nothing.
        (Some("modern"), Some("variable"), None, None, None),
        (Some("auto"), None, None, None, None),
        // PANOSE: Latin text, serif style 2 to 10 serif, 11 to 15 sans, proportion 9 mono.
        (None, None, Some("02020603050405020304"), None, Some(Serif)),
        (None, None, Some("020b0604020202020204"), None, Some(Sans)),
        (None, None, Some("02070309020205020404"), None, Some(Mono)),
        // A script (family type 3) says nothing.
        (
            Some("script"),
            None,
            Some("03010101010101010101"),
            None,
            None,
        ),
        (None, None, Some("not hex"), None, None),
        // Symbol and East Asian charsets get no class.
        (Some("roman"), None, None, Some("02"), None),
        (Some("modern"), Some("fixed"), None, Some("80"), None),
        (Some("roman"), None, None, Some("00"), Some(Serif)),
        // A PANOSE of the wrong length is none.
        (None, None, Some("0202060305"), None, None),
    ];
    for (family, pitch, panose, charset, class) in cases {
        assert_eq!(
            FontClass::from_font_table(family, pitch, panose, charset),
            class,
            "{family:?} {pitch:?} {panose:?} {charset:?}"
        );
    }
}

// Arial Narrow is Arial at 82 % of its width. Nothing narrow is bundled, so
// the stand-in is Liberation Sans scaled across, and it measures like it.
#[test]
fn arial_narrow_measures_as_arial_scaled_to_82_percent() {
    let mut fonts = oxoffice_layout::font::FontManager::new_deterministic().unwrap();
    let text = "Narrow text, measured in a line";
    for (bold, italic) in [(false, false), (true, false), (false, true), (true, true)] {
        let arial = fonts.resolve_font(Some("Arial"), bold, italic).unwrap();
        let narrow = fonts
            .resolve_font(Some("Arial Narrow"), bold, italic)
            .unwrap();
        let wide = fonts.shape_text(arial, text, 11.0).unwrap().width;
        let thin = fonts.shape_text(narrow, text, 11.0).unwrap().width;
        assert!(
            (thin - 0.82 * wide).abs() < 0.2,
            "bold {bold} italic {italic}: {thin} against {wide}"
        );
        assert_eq!(
            fonts.font_data(narrow).unwrap().family,
            "Liberation Sans Narrow"
        );
    }
}
