//! Bundled fallback fonts for standalone operation.
//!
//! The following fonts are embedded in the binary (the `bundled-fonts` feature,
//! on by default; a build without it, such as the WebAssembly modules of the
//! JavaScript package, is given the same files at run time, see
//! [`register_bundled_fonts`]):
//!
//! - **Carlito** — metric-compatible with Calibri (Word's default font),
//!   licensed under the SIL Open Font License 1.1
//! - **Caladea** — metric-compatible with Cambria, licensed under the Apache
//!   License 2.0
//! - **Gelasio** upright and italic variable faces, approximate substitutes for
//!   Georgia, licensed under the SIL Open Font License 1.1
//! - **Selawik** Regular and Bold, bounded Segoe UI substitutes without genuine
//!   italic faces, licensed under the SIL Open Font License 1.1
//! - **Noto Sans Symbols 2** approved monochrome bullet and checkbox subset,
//!   licensed under the SIL Open Font License 1.1
//! - **Noto Sans Math** subset of the mathematical symbol blocks, the fallback
//!   for operators, arrows and letterlike symbols the text faces lack,
//!   licensed under the SIL Open Font License 1.1
//! - **Liberation Sans** — metric-compatible with Arial, licensed under the
//!   SIL Open Font License 1.1
//! - **Liberation Serif** — metric-compatible with Times New Roman, licensed
//!   under the SIL Open Font License 1.1
//! - **Liberation Mono** — metric-compatible with Courier New, licensed under
//!   the SIL Open Font License 1.1
//! - **Noto Sans Arabic**, **Noto Sans Devanagari**, **Noto Sans Thai**,
//!   **Noto Sans SC**, **Noto Sans Hebrew**, **Noto Sans KR**, and **Noto Sans
//!   JP** — deterministic complex-script fallbacks licensed under the SIL Open
//!   Font License 1.1
//!
//! The Noto Sans SC, Hebrew, KR, JP and Math faces are deterministic subsets,
//! not the full families. Each ships only its approved repertoire, which its
//! `fonts/SUBSET-*.md` record names and reproduces.

/// Liberation Sans Regular, the face PDF form fields type with. It is always
/// embedded: a fillable PDF needs it whichever way the other fonts arrive.
pub const LIBERATION_SANS_REGULAR: &[u8] = include_bytes!("../fonts/LiberationSans-Regular.ttf");

/// The one list of the bundled fonts: `(family, file name in fonts/)`, in the
/// order the font database is built (the order is part of how a face is
/// chosen, so a new face goes last). The embedded data and the files a build
/// without the feature is given are both this list.
macro_rules! bundled_font_files {
    ($(($family:literal, $file:literal),)*) => {
        /// The bundled fonts as `(family, file name in the crate's fonts/
        /// folder)`, in the order of [`bundled_font_data`].
        pub const BUNDLED_FONT_FILES: &[(&str, &str)] = &[$(($family, $file)),*];

        #[cfg(feature = "bundled-fonts")]
        fn embedded_font_data() -> Vec<(&'static str, &'static [u8])> {
            vec![$(($family, include_bytes!(concat!("../fonts/", $file)).as_slice())),*]
        }
    };
}

bundled_font_files! {
    // Carlito: metric-compatible replacement for Calibri
    ("Carlito", "Carlito-Regular.ttf"),
    ("Carlito", "Carlito-Bold.ttf"),
    ("Carlito", "Carlito-Italic.ttf"),
    ("Carlito", "Carlito-BoldItalic.ttf"),
    // Caladea: metric-compatible replacement for Cambria
    ("Caladea", "Caladea-Regular.ttf"),
    ("Caladea", "Caladea-Bold.ttf"),
    ("Caladea", "Caladea-Italic.ttf"),
    ("Caladea", "Caladea-BoldItalic.ttf"),
    // Original variable faces preserve the full approved wght range.
    ("Gelasio", "Gelasio-Regular.ttf"),
    ("Gelasio", "Gelasio-Italic.ttf"),
    // Selawik has no genuine italic. Style synthesis remains provider-owned.
    ("Selawik", "Selawik-Regular.ttf"),
    ("Selawik", "Selawik-Bold.ttf"),
    ("Noto Sans Symbols 2", "NotoSansSymbols2-bullets-subset.ttf"),
    // Liberation Sans: metric-compatible replacement for Arial
    ("Liberation Sans", "LiberationSans-Regular.ttf"),
    ("Liberation Sans", "LiberationSans-Bold.ttf"),
    ("Liberation Sans", "LiberationSans-Italic.ttf"),
    ("Liberation Sans", "LiberationSans-BoldItalic.ttf"),
    // Liberation Serif: metric-compatible replacement for Times New Roman
    ("Liberation Serif", "LiberationSerif-Regular.ttf"),
    ("Liberation Serif", "LiberationSerif-Bold.ttf"),
    ("Liberation Serif", "LiberationSerif-Italic.ttf"),
    ("Liberation Serif", "LiberationSerif-BoldItalic.ttf"),
    // Liberation Mono: metric-compatible replacement for Courier New
    ("Liberation Mono", "LiberationMono-Regular.ttf"),
    ("Liberation Mono", "LiberationMono-Bold.ttf"),
    ("Liberation Mono", "LiberationMono-Italic.ttf"),
    ("Liberation Mono", "LiberationMono-BoldItalic.ttf"),
    ("Noto Sans Arabic", "NotoSansArabic.ttf"),
    ("Noto Sans Devanagari", "NotoSansDevanagari.ttf"),
    ("Noto Sans Thai", "NotoSansThai.ttf"),
    ("Noto Sans SC", "NotoSansSC-FX058-subset.ttf"),
    ("Noto Sans Hebrew", "NotoSansHebrew-F266a-subset.ttf"),
    ("Noto Sans KR", "NotoSansKR-F266a-subset.ttf"),
    ("Noto Sans JP", "NotoSansJP-F266a-subset.ttf"),
    // Last, so that adding it moved no other face.
    ("Noto Sans Math", "NotoSansMath-operators-subset.ttf"),
}

/// Fonts a build without the `bundled-fonts` feature was given, in the order
/// of [`BUNDLED_FONT_FILES`].
#[cfg(not(feature = "bundled-fonts"))]
static REGISTERED: std::sync::OnceLock<Vec<(String, Vec<u8>)>> = std::sync::OnceLock::new();

/// Whether this build has the bundled fonts: always with the `bundled-fonts`
/// feature, and without it once [`register_bundled_fonts`] has been given
/// them. A render without them draws nothing.
pub fn bundled_fonts_available() -> bool {
    #[cfg(feature = "bundled-fonts")]
    {
        true
    }
    #[cfg(not(feature = "bundled-fonts"))]
    {
        REGISTERED.get().is_some()
    }
}

/// Gives a build without the `bundled-fonts` feature its fonts: the files of
/// [`BUNDLED_FONT_FILES`], as `(family, bytes)` in that order. They feed the
/// same font database the embedded fonts feed, so a render with them is the
/// render with the fonts embedded. Only the first call counts (a second one
/// is ignored), and every face is parsed first: an invalid one, or an empty
/// set, is refused. With the feature on, the fonts are embedded and the call
/// is refused.
pub fn register_bundled_fonts(fonts: Vec<(String, Vec<u8>)>) -> Result<(), String> {
    #[cfg(feature = "bundled-fonts")]
    {
        let _ = fonts;
        Err("this build embeds its fonts".to_owned())
    }
    #[cfg(not(feature = "bundled-fonts"))]
    {
        if fonts.is_empty() {
            return Err("no fonts were given".to_owned());
        }
        for (family, data) in &fonts {
            if ttf_parser::Face::parse(data, 0).is_err() {
                return Err(format!("the font of {family} is not a font file"));
            }
        }
        let _ = REGISTERED.set(fonts);
        Ok(())
    }
}

/// Returns bundled font data: `(family_name, font_bytes)` pairs.
///
/// Returns Carlito, Caladea, Liberation Sans, Liberation Serif, and Liberation
/// Mono, each with Regular, Bold, Italic, and BoldItalic variants. Gelasio keeps
/// its original upright and italic variable faces. Selawik supplies Regular and
/// Bold. Noto Sans Symbols 2 and Noto Sans Math supply only their approved
/// subset repertoires. Without the `bundled-fonts` feature, the fonts given to
/// [`register_bundled_fonts`] (none before that).
pub fn bundled_font_data() -> Vec<(&'static str, &'static [u8])> {
    #[cfg(feature = "bundled-fonts")]
    {
        embedded_font_data()
    }
    #[cfg(not(feature = "bundled-fonts"))]
    {
        REGISTERED
            .get()
            .map(|fonts| {
                fonts
                    .iter()
                    .map(|(family, data)| (family.as_str(), data.as_slice()))
                    .collect()
            })
            .unwrap_or_default()
    }
}
