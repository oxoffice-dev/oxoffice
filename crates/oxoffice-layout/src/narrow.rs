//! A narrow face made from a TrueType font: every glyph and advance scaled
//! across, the height left alone.
//!
//! Arial Narrow measures 82 % of Arial, glyph by glyph, and no bundled clone
//! of it exists. Liberation Sans, which is Arial's clone, scaled the same way
//! gives the same widths and the same look, with no font added to the binary.
//! The result is a plain font file (`glyf` outlines), so shaping, measuring,
//! the PDF embedding and the page images all take it like any other face.
//!
//! Kerning (`kern`, `GPOS`) and the per-size tables (`hdmx`, `VDMX`, `LTSH`)
//! are dropped, because their values are those of the unscaled face, and
//! the glyph programs are overwritten with no-ops, because they hint the
//! unscaled outlines. Table sizes do not change, so the glyph index (`loca`)
//! is untouched.

use std::collections::BTreeMap;

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn i16_at(data: &[u8], at: usize) -> Option<i16> {
    Some(i16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn put_i16(data: &mut [u8], at: usize, value: i32) -> Option<()> {
    let value = i16::try_from(value).ok()?;
    data.get_mut(at..at + 2)?
        .copy_from_slice(&value.to_be_bytes());
    Some(())
}

fn put_u16(data: &mut [u8], at: usize, value: i32) -> Option<()> {
    let value = u16::try_from(value).ok()?;
    data.get_mut(at..at + 2)?
        .copy_from_slice(&value.to_be_bytes());
    Some(())
}

fn scaled(value: i32, factor: f64) -> i32 {
    (f64::from(value) * factor).round() as i32
}

/// Scale the x coordinates of one simple glyph in place and blank its
/// instructions. `glyph` is the glyph's data, header included.
fn scale_simple_glyph(glyph: &mut [u8], contours: usize, factor: f64) -> Option<()> {
    let end_points = 10 + 2 * contours;
    let points = usize::from(u16_at(glyph, end_points - 2)?) + 1;
    let instruction_length = usize::from(u16_at(glyph, end_points)?);
    let instructions = end_points + 2;
    glyph
        .get_mut(instructions..instructions + instruction_length)?
        .fill(0);
    // The flags, with their repeats.
    let mut at = instructions + instruction_length;
    let mut flags = Vec::with_capacity(points);
    while flags.len() < points {
        let flag = *glyph.get(at)?;
        at += 1;
        flags.push(flag);
        if flag & 0x08 != 0 {
            let repeat = usize::from(*glyph.get(at)?);
            at += 1;
            flags.extend(std::iter::repeat_n(flag, repeat));
        }
    }
    flags.truncate(points);
    // The x deltas, as the flags size them. Positions are scaled whole and
    // re-differenced, so the rounding never builds up along a contour.
    let (mut old, mut new) = (0i32, 0i32);
    for flag in flags {
        let (size, delta) = if flag & 0x02 != 0 {
            let magnitude = i32::from(*glyph.get(at)?);
            (
                1,
                if flag & 0x10 != 0 {
                    magnitude
                } else {
                    -magnitude
                },
            )
        } else if flag & 0x10 != 0 {
            (0, 0)
        } else {
            (2, i32::from(i16_at(glyph, at)?))
        };
        old += delta;
        let target = scaled(old, factor);
        let delta = target - new;
        new = target;
        match size {
            1 => *glyph.get_mut(at)? = u8::try_from(delta.abs()).ok()?,
            2 => put_i16(glyph, at, delta)?,
            _ => {}
        }
        at += size;
    }
    Some(())
}

/// Scale the offsets of a composite glyph's parts in place and blank its
/// instructions.
fn scale_composite_glyph(glyph: &mut [u8], factor: f64) -> Option<()> {
    let mut at = 10;
    loop {
        let flags = u16_at(glyph, at)?;
        at += 4;
        let words = flags & 0x0001 != 0;
        if flags & 0x0002 != 0 {
            if words {
                let dx = i32::from(i16_at(glyph, at)?);
                put_i16(glyph, at, scaled(dx, factor))?;
            } else {
                let dx = i32::from(*glyph.get(at)? as i8);
                *glyph.get_mut(at)? = i8::try_from(scaled(dx, factor)).ok()? as u8;
            }
        }
        at += if words { 4 } else { 2 };
        at += if flags & 0x0008 != 0 {
            2
        } else if flags & 0x0040 != 0 {
            4
        } else if flags & 0x0080 != 0 {
            8
        } else {
            0
        };
        if flags & 0x0020 == 0 {
            if flags & 0x0100 != 0 {
                let length = usize::from(u16_at(glyph, at)?);
                glyph.get_mut(at + 2..at + 2 + length)?.fill(0);
            }
            return Some(());
        }
    }
}

/// The font `data` with every glyph `factor` times as wide, or `None` when it
/// is not a TrueType font of `glyf` outlines this can read.
pub(crate) fn narrowed_font(data: &[u8], factor: f64) -> Option<Vec<u8>> {
    if data.get(..4)? != [0, 1, 0, 0] {
        return None;
    }
    let count = usize::from(u16_at(data, 4)?);
    let mut tables: BTreeMap<[u8; 4], Vec<u8>> = BTreeMap::new();
    for record in 0..count {
        let at = 12 + 16 * record;
        let tag: [u8; 4] = data.get(at..at + 4)?.try_into().ok()?;
        let offset = u32_at(data, at + 8)? as usize;
        let length = u32_at(data, at + 12)? as usize;
        tables.insert(tag, data.get(offset..offset.checked_add(length)?)?.to_vec());
    }
    for dropped in [b"kern", b"GPOS", b"hdmx", b"VDMX", b"LTSH", b"DSIG"] {
        tables.remove(dropped);
    }

    let wide_index = i16_at(tables.get(b"head")?, 50)? != 0;
    let glyph_count = usize::from(u16_at(tables.get(b"maxp")?, 4)?);
    let loca = tables.get(b"loca")?.clone();
    let offset_of = |index: usize| -> Option<usize> {
        if wide_index {
            Some(u32_at(&loca, 4 * index)? as usize)
        } else {
            Some(2 * usize::from(u16_at(&loca, 2 * index)?))
        }
    };
    let glyf = tables.get_mut(b"glyf")?;
    for index in 0..glyph_count {
        let (start, end) = (offset_of(index)?, offset_of(index + 1)?);
        if end <= start {
            continue;
        }
        let glyph = glyf.get_mut(start..end)?;
        let contours = i16_at(glyph, 0)?;
        let (low, high) = (i32::from(i16_at(glyph, 2)?), i32::from(i16_at(glyph, 6)?));
        put_i16(glyph, 2, scaled(low, factor))?;
        put_i16(glyph, 6, scaled(high, factor))?;
        if contours >= 0 {
            scale_simple_glyph(glyph, usize::try_from(contours).ok()?, factor)?;
        } else {
            scale_composite_glyph(glyph, factor)?;
        }
    }

    let head = tables.get_mut(b"head")?;
    for at in [36, 40] {
        let value = i32::from(i16_at(head, at)?);
        put_i16(head, at, scaled(value, factor))?;
    }
    head.get_mut(8..12)?.fill(0);

    let hhea = tables.get_mut(b"hhea")?;
    let metrics = usize::from(u16_at(hhea, 34)?);
    let advance_max = i32::from(u16_at(hhea, 10)?);
    put_u16(hhea, 10, scaled(advance_max, factor))?;
    for at in [12, 14, 16] {
        let value = i32::from(i16_at(hhea, at)?);
        put_i16(hhea, at, scaled(value, factor))?;
    }

    let hmtx = tables.get_mut(b"hmtx")?;
    for index in 0..glyph_count {
        let at = if index < metrics {
            let advance = i32::from(u16_at(hmtx, 4 * index)?);
            put_u16(hmtx, 4 * index, scaled(advance, factor))?;
            4 * index + 2
        } else {
            4 * metrics + 2 * (index - metrics)
        };
        let side = i32::from(i16_at(hmtx, at)?);
        put_i16(hmtx, at, scaled(side, factor))?;
    }

    if let Some(os2) = tables.get_mut(b"OS/2") {
        let average = i32::from(i16_at(os2, 2)?);
        put_i16(os2, 2, scaled(average, factor))?;
    }

    Some(assemble(tables))
}

fn checksum(data: &[u8]) -> u32 {
    data.chunks(4).fold(0u32, |sum, chunk| {
        let mut word = [0u8; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        sum.wrapping_add(u32::from_be_bytes(word))
    })
}

/// The tables in one font file, with their directory and checksums.
fn assemble(mut tables: BTreeMap<[u8; 4], Vec<u8>>) -> Vec<u8> {
    let count = tables.len();
    let entry_selector = usize::BITS - 1 - count.leading_zeros();
    let search_range = 16 * (1usize << entry_selector);
    let mut file = Vec::new();
    file.extend_from_slice(&[0, 1, 0, 0]);
    file.extend_from_slice(&(count as u16).to_be_bytes());
    file.extend_from_slice(&(search_range as u16).to_be_bytes());
    file.extend_from_slice(&(entry_selector as u16).to_be_bytes());
    file.extend_from_slice(&((16 * count - search_range) as u16).to_be_bytes());
    let mut offset = 12 + 16 * count;
    let mut head_at = None;
    let mut body = Vec::new();
    for (tag, table) in &mut tables {
        if tag == b"head" {
            head_at = Some(offset);
        }
        file.extend_from_slice(tag);
        file.extend_from_slice(&checksum(table).to_be_bytes());
        file.extend_from_slice(&(offset as u32).to_be_bytes());
        file.extend_from_slice(&(table.len() as u32).to_be_bytes());
        body.extend_from_slice(table);
        let padding = (4 - table.len() % 4) % 4;
        body.extend(std::iter::repeat_n(0u8, padding));
        offset += table.len() + padding;
    }
    file.extend_from_slice(&body);
    if let Some(at) = head_at {
        let adjustment = 0xB1B0_AFBAu32.wrapping_sub(checksum(&file));
        file[at + 8..at + 12].copy_from_slice(&adjustment.to_be_bytes());
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    const REGULAR: &[u8] = include_bytes!("../fonts/LiberationSans-Regular.ttf");
    const BOLD: &[u8] = include_bytes!("../fonts/LiberationSans-Bold.ttf");

    #[test]
    fn every_glyph_and_advance_of_the_face_is_scaled_across() {
        for data in [REGULAR, BOLD] {
            let narrow = narrowed_font(data, 0.82).expect("a TrueType font narrows");
            let wide = ttf_parser::Face::parse(data, 0).unwrap();
            let thin = ttf_parser::Face::parse(&narrow, 0).unwrap();
            assert_eq!(wide.number_of_glyphs(), thin.number_of_glyphs());
            let mut drawn = 0;
            for index in 0..wide.number_of_glyphs() {
                let glyph = ttf_parser::GlyphId(index);
                let advance = f64::from(wide.glyph_hor_advance(glyph).unwrap());
                let narrowed = f64::from(thin.glyph_hor_advance(glyph).unwrap());
                assert!(
                    (narrowed - advance * 0.82).abs() <= 0.5,
                    "glyph {index}: {advance} became {narrowed}"
                );
                // Heights are left alone, widths scaled, within a unit of
                // rounding.
                if let (Some(a), Some(b)) = (
                    wide.glyph_bounding_box(glyph),
                    thin.glyph_bounding_box(glyph),
                ) {
                    drawn += 1;
                    assert_eq!((a.y_min, a.y_max), (b.y_min, b.y_max), "glyph {index}");
                    let scaled = |value: i16| f64::from(value) * 0.82;
                    assert!((f64::from(b.x_min) - scaled(a.x_min)).abs() <= 1.5);
                    assert!((f64::from(b.x_max) - scaled(a.x_max)).abs() <= 1.5);
                }
            }
            assert!(drawn > 500, "{drawn} glyphs with an outline");
        }
    }

    #[test]
    fn a_font_that_is_not_truetype_is_not_narrowed() {
        assert!(narrowed_font(b"OTTO\0\0\0\0\0\0\0\0", 0.82).is_none());
        assert!(narrowed_font(&REGULAR[..200], 0.82).is_none());
    }
}
