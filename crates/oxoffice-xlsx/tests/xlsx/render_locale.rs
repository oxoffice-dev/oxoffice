//! A render in a locale writes every number it draws with that locale's
//! separators and names: the cells (the built-in short dates 14 and 22
//! follow the locale, so do `&D` and `&T` of a header) and the labels of a chart.
//! `budget` holds both.

use oxoffice_render_test::pdf::Pdf;
use oxoffice_xlsx::{Locale, RenderOptions, Workbook};

use crate::support::{corpus_bytes, package_parts, zip_of};

/// `budget` with the axis of its chart written `#,##0.00`, which it shows as
/// `General` linked to the cells. With `uncached`, the chart holds no caches
/// and its categories are the numbers of `B4:E4` (currency cells): the labels
/// are read from the cells.
fn budget(uncached: bool) -> Workbook {
    let mut parts = package_parts(&corpus_bytes("authored/budget.xlsx"));
    let mut chart = String::from_utf8(parts["xl/charts/chart1.xml"].clone())
        .unwrap()
        .replace(
            r#"<c:valAx><c:axId val="50010002"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:axPos val="l"/><c:majorGridlines/><c:numFmt formatCode="General" sourceLinked="1"/>"#,
            r##"<c:valAx><c:axId val="50010002"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:axPos val="l"/><c:majorGridlines/><c:numFmt formatCode="#,##0.00" sourceLinked="0"/>"##,
        );
    if uncached {
        for cache in ["strCache", "numCache"] {
            let start = chart.find(&format!("<c:{cache}>")).unwrap();
            let end = chart.find(&format!("</c:{cache}>")).unwrap() + cache.len() + 5;
            chart.replace_range(start..end, "");
        }
        chart = chart.replace("Budget!$B$3:$E$3", "Budget!$B$4:$E$4");
    }
    parts.insert("xl/charts/chart1.xml".to_owned(), chart.into_bytes());
    let entries: Vec<(&str, &[u8])> = parts
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    Workbook::from_bytes(&zip_of(&entries)).unwrap()
}

/// The text a render draws, the pieces joined by `|`.
fn drawn(workbook: &Workbook, options: &RenderOptions) -> String {
    let pdf = Pdf::read(&workbook.to_pdf(options).unwrap());
    (0..pdf.page_count())
        .flat_map(|page| pdf.drawn(page))
        .map(|piece| piece.text)
        .collect::<Vec<_>>()
        .join("|")
}

#[test]
fn a_render_in_a_locale_writes_its_cells_and_its_charts_with_the_locales_separators() {
    let workbook = budget(false);
    let narrow = '\u{202F}';
    let options = RenderOptions::default().with_bundled_fonts_only(true);
    // en-US is the default.
    let english = drawn(&workbook, &options);
    assert_eq!(
        english,
        drawn(&workbook, &options.clone().with_locale(Locale::EnUs))
    );
    let french = drawn(&workbook, &options.clone().with_locale(Locale::FrFr));
    for (en, fr) in [
        // A cell number, a short date (built-in 14, 22), a name, a percentage.
        ("$10,185.85".to_owned(), format!("$10{narrow}185,85")),
        ("|11/21/26|".to_owned(), "|21/11/2026|".to_owned()),
        ("|11/21/26 14:35".to_owned(), "|21/11/2026 14:35".to_owned()),
        (
            "Saturday 21 November 2026".to_owned(),
            "samedi 21 novembre 2026".to_owned(),
        ),
        ("|4.8%|".to_owned(), "|4,8%|".to_owned()),
        // The axis of the chart.
        ("|50,000.00|".to_owned(), format!("|50{narrow}000,00|")),
    ] {
        assert!(english.contains(&en), "en-US draws {en}");
        assert!(!french.contains(&en), "fr-FR does not draw {en}");
        assert!(french.contains(&fr), "fr-FR draws {fr}");
    }
    // `&D` and `&T` of a header: the locale's short date and time.
    let dated = crate::support::edited(
        "excel/review.xlsx",
        "xl/worksheets/sheet1.xml",
        &[(
            "<legacyDrawing",
            "<headerFooter><oddHeader>&amp;R&amp;D &amp;T</oddHeader></headerFooter><legacyDrawing",
        )],
    );
    let options = options.with_date("2027-03-04T08:09");
    assert!(drawn(&dated, &options).contains("3/4/27 8:09"));
    let french = options.with_locale(Locale::FrFr);
    assert!(drawn(&dated, &french).contains("04/03/2027 08:09"));
    // The labels an uncached chart reads from number cells: the cell's text in
    // the locale, drawn once by the table and once by the chart.
    let uncached = budget(true);
    let options = RenderOptions::default().with_bundled_fonts_only(true);
    let count = |text: &str, label: &str| text.split('|').filter(|piece| *piece == label).count();
    let (en, fr) = (
        drawn(&uncached, &options),
        drawn(&uncached, &options.with_locale(Locale::FrFr)),
    );
    assert_eq!(count(&en, "$10,185.85"), 2);
    assert_eq!(count(&fr, &format!("$10{narrow}185,85")), 2);
}
