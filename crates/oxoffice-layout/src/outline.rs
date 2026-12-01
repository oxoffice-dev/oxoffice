//! Which glyphs of a face a renderer can draw as outlines.
//!
//! A colour bitmap face (Noto Color Emoji: `CBDT`/`CBLC`; Apple Color Emoji:
//! `sbix` beside `glyf`) maps characters to pictures. A renderer cannot fill a
//! picture and a PDF cannot embed it, so such a face must not count as having
//! the characters its cmap maps, unless the glyph of one has an outline of its
//! own (a text face that carries an emoji strike keeps drawing its text).

use crate::glyph_coverage::draws_a_glyph;

fn has_table(face: &ttf_parser::Face<'_>, tag: &[u8; 4]) -> bool {
    face.raw_face()
        .table(ttf_parser::Tag::from_bytes(tag))
        .is_some()
}

/// Whether the face has outline glyphs at all (`glyf`, `CFF ` or `CFF2`),
/// the programs a PDF subsets and embeds.
pub(crate) fn has_outline_tables(face: &ttf_parser::Face<'_>) -> bool {
    has_table(face, b"glyf") || has_table(face, b"CFF ") || has_table(face, b"CFF2")
}

/// Whether the face also carries colour bitmap strikes (`CBDT`, `sbix`).
fn has_bitmap_strikes(face: &ttf_parser::Face<'_>) -> bool {
    has_table(face, b"CBDT") || has_table(face, b"sbix")
}

/// Whether every glyph the face's cmap maps is drawn as an outline: it has
/// outline tables and no bitmap strikes, so no glyph needs a look of its own.
pub(crate) fn maps_only_outlines(face: &ttf_parser::Face<'_>) -> bool {
    has_outline_tables(face) && !has_bitmap_strikes(face)
}

/// Whether the face draws `ch` as an outline.
///
/// A face with outlines and no bitmap strike draws every character it maps.
/// A face with both draws a character that is drawn with a glyph of its own
/// when that glyph has an outline (`glyph_bounding_box` is none for an empty
/// glyph), and any character it maps otherwise (a joiner, a variation
/// selector, a combining mark). A face without outlines draws none.
pub(crate) fn face_draws_char(face: &ttf_parser::Face<'_>, ch: char) -> bool {
    let Some(glyph) = face.glyph_index(ch) else {
        return false;
    };
    if !has_outline_tables(face) {
        return false;
    }
    !has_bitmap_strikes(face) || !draws_a_glyph(ch) || face.glyph_bounding_box(glyph).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "bundled-fonts")]
    use crate::{FontFile, FontManager};

    const CARLITO: &[u8] = include_bytes!("../fonts/Carlito-Regular.ttf");
    const CFF: &[u8] = include_bytes!("../tests/fixtures/OxofficeFallbackTest.otf");
    const COLOUR_EMOJI: &[u8] = include_bytes!("../tests/fixtures/OxofficeColourEmojiTest.ttf");

    /// `font` with an empty table `tag` added to its table directory, which
    /// stays sorted by tag, as a face with a bitmap strike beside its outlines.
    fn with_table(font: &[u8], tag: &[u8; 4]) -> Vec<u8> {
        let count = usize::from(u16::from_be_bytes([font[4], font[5]]));
        let records = 12..12 + 16 * count;
        let at = records
            .clone()
            .step_by(16)
            .find(|start| font[*start..*start + 4] > tag[..])
            .unwrap_or(records.end);
        let end = font.len() + font.len() % 4;
        let mut out = font[..at].to_vec();
        out.extend_from_slice(tag);
        out.extend_from_slice(&[0, 0, 0, 0]);
        out.extend_from_slice(&(end as u32 + 16).to_be_bytes());
        out.extend_from_slice(&4u32.to_be_bytes());
        out.extend_from_slice(&font[at..]);
        out.resize(end + 16 + 4, 0);
        out[4..6].copy_from_slice(&(count as u16 + 1).to_be_bytes());
        for start in (12..12 + 16 * (count + 1)).step_by(16) {
            if &out[start..start + 4] != tag {
                let offset = u32::from_be_bytes(out[start + 8..start + 12].try_into().unwrap());
                out[start + 8..start + 12].copy_from_slice(&(offset + 16).to_be_bytes());
            }
        }
        out
    }

    /// `font` with the table `from` of its directory renamed `to`, a tag that
    /// sorts in the same place.
    fn retag(font: &[u8], from: &[u8; 4], to: &[u8; 4]) -> Vec<u8> {
        let count = usize::from(u16::from_be_bytes([font[4], font[5]]));
        let mut out = font.to_vec();
        let start = (12..12 + 16 * count)
            .step_by(16)
            .find(|start| font[*start..*start + 4] == from[..])
            .expect("the table is there");
        out[start..start + 4].copy_from_slice(to);
        out
    }

    // Carlito's U+1DC4 has an empty glyph and is drawn with a glyph of its own;
    // U+034F (a joiner) is empty too and is not.
    #[test]
    fn a_face_draws_the_characters_whose_glyphs_it_draws_as_outlines() {
        let strike = with_table(CARLITO, b"sbix");
        let cbdt = with_table(CARLITO, b"CBDT");
        // Bitmaps in a format no colour font uses: not a strike, no outlines.
        let ebdt = retag(COLOUR_EMOJI, b"CBDT", b"EBDT");
        // (face, character, drawn as an outline, maps only outlines, has outline tables)
        let cases = [
            ("outline face", CARLITO, 'A', true, true, true),
            ("outline face", CARLITO, '\u{1DC4}', true, true, true),
            ("CFF face", CFF, '猫', true, true, true),
            (
                "bitmap face",
                COLOUR_EMOJI,
                '\u{1F4DD}',
                false,
                false,
                false,
            ),
            ("neither", &ebdt, '\u{1F4DD}', false, false, false),
            ("outlines and sbix", &strike, 'A', true, false, true),
            ("outlines and sbix", &strike, '\u{1DC4}', false, false, true),
            ("outlines and sbix", &strike, '\u{034F}', true, false, true),
            ("outlines and CBDT", &cbdt, 'A', true, false, true),
            ("outlines and CBDT", &cbdt, '\u{1DC4}', false, false, true),
            ("outlines and CBDT", &cbdt, '\u{034F}', true, false, true),
        ];
        for (name, data, ch, draws, only_outlines, tables) in cases {
            let face = ttf_parser::Face::parse(data, 0).expect(name);
            assert_eq!(face_draws_char(&face, ch), draws, "{name} {ch:?}");
            assert_eq!(maps_only_outlines(&face), only_outlines, "{name}");
            assert_eq!(has_outline_tables(&face), tables, "{name}");
        }
    }

    // A text face that carries an emoji strike keeps its text: nothing else is
    // asked to draw it.
    #[cfg(feature = "bundled-fonts")]
    #[test]
    fn a_text_face_with_an_emoji_strike_keeps_drawing_its_text() {
        let mut fonts = FontManager::new_deterministic().unwrap();
        fonts.load_additional_fonts(&[FontFile {
            family: "Strike Test".to_owned(),
            data: with_table(CARLITO, b"sbix"),
        }]);
        let primary = fonts
            .resolve_font(Some("Strike Test"), false, false)
            .unwrap();
        let text = fonts
            .resolve_font_for_text(Some("Strike Test"), false, false, "Hello")
            .unwrap();
        assert_eq!(text, primary);
    }
}
