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
        // The ISO envelopes and B sizes of the id table.
        27 => millimetres(110.0, 220.0),
        28 => millimetres(162.0, 229.0),
        30 => millimetres(229.0, 324.0),
        31 => millimetres(114.0, 162.0),
        33 | 42 => millimetres(250.0, 353.0),
        34 => millimetres(176.0, 250.0),
        35 => millimetres(125.0, 176.0),
        43 => millimetres(100.0, 148.0),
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

/// A paper dimension written as `210mm`, `8.5in`, `21cm` or `600pt`, in points.
pub fn dimension_points(text: &str) -> Option<f64> {
    let text = text.trim();
    let split = text.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))?;
    let (number, unit) = text.split_at(split);
    let value: f64 = number.parse().ok()?;
    let points = match unit.trim() {
        "mm" => value * MM,
        "cm" => value * MM * 10.0,
        "in" => value * INCH,
        "pt" => value,
        "pc" => value * 12.0,
        "pi" => value * 12.0,
        _ => return None,
    };
    (points > 0.0).then_some(points)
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
        assert!((dimension_points("200mm").unwrap() - 566.929).abs() < 1e-3);
        assert_eq!(dimension_points("8.5in"), Some(612.0));
        assert_eq!(dimension_points("12"), None);
    }
}
