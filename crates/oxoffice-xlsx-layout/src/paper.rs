//! The paper of a sheet, in points. Ids are those of `pageSetup paperSize`
//! (ECMA-376 18.18.58); an id this table lacks is Letter, with a diagnostic.

const INCH: f64 = 72.0;
const MM: f64 = 72.0 / 25.4;

/// The width and height of a portrait page for a paper id.
pub fn paper_points(id: u32) -> Option<(f64, f64)> {
    let inches = |w: f64, h: f64| Some((w * INCH, h * INCH));
    let millimetres = |w: f64, h: f64| Some((w * MM, h * MM));
    match id {
        1 | 2 | 18 => inches(8.5, 11.0),
        3 => inches(11.0, 17.0),
        4 => inches(17.0, 11.0),
        5 => inches(8.5, 14.0),
        6 => inches(5.5, 8.5),
        7 => inches(7.25, 10.5),
        // Excel's A3 pages are 1191 x 842 whole points (`Q01`), unlike its A4.
        8 => Some((842.0, 1191.0)),
        9 | 10 => millimetres(210.0, 297.0),
        11 => millimetres(148.0, 210.0),
        12 => millimetres(257.0, 364.0),
        13 => millimetres(182.0, 257.0),
        14 => inches(8.5, 13.0),
        15 => millimetres(215.0, 275.0),
        16 => inches(10.0, 14.0),
        17 => inches(11.0, 17.0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letter_and_a4_are_the_sizes_excel_exports() {
        assert_eq!(paper_points(1), Some((612.0, 792.0)));
        let (width, height) = paper_points(9).unwrap();
        assert!((width - 595.2756).abs() < 1e-3 && (height - 841.8898).abs() < 1e-3);
        assert_eq!(paper_points(8), Some((842.0, 1191.0)));
        assert_eq!(paper_points(0), None);
    }
}
