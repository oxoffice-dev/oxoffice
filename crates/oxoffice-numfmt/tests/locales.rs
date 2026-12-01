//! A locale changes the characters a value is written with, the short dates
//! of the built-in formats and `[$-F800]` / `[$-F400]`, and the names of an
//! untagged date code, and nothing else: the code is read in its en-US form
//! whatever the locale. The expected texts are the conventions of the
//! locales (CLDR separators, Windows default date patterns); no Excel in
//! those locales checked them, see `specs/2026-12-01-xlsx-render-locale.md`.

use oxoffice_numfmt::{FormatOptions, Locale, NumberFormat, builtin_code};

const MONDAY: f64 = 45_306.0; // 2024-01-15
const MONDAY_AFTERNOON: f64 = 45_306.604_687_5; // 14:30:45

#[test]
fn a_locale_writes_the_separators_names_and_short_dates_of_its_language() {
    // (locale, code, value, text)
    let cases: &[(&str, &str, f64, &str)] = &[
        // The report: a group, a decimal and a literal currency sign.
        ("en-US", "#,##0.00 \"€\"", 135_425.43, "135,425.43 €"),
        ("en-GB", "#,##0.00 \"€\"", 135_425.43, "135,425.43 €"),
        ("fr-FR", "#,##0.00 \"€\"", 135_425.43, "135\u{202F}425,43 €"),
        ("de-DE", "#,##0.00", -1_234_567.891, "-1.234.567,89"),
        ("es-ES", "#,##0", 1234.0, "1.234"),
        ("it-IT", "#,##0.0", 1_234_567.25, "1.234.567,3"),
        ("nl-NL", "#,##0.00", 1234.5, "1.234,50"),
        ("pt-PT", "#,##0.0", 1234.5, "1\u{A0}234,5"),
        ("pt-BR", "#,##0.0", 1234.5, "1.234,5"),
        // A scaling comma and a currency tag do not change.
        ("fr-FR", "0.0,", 1_234_567.0, "1234,6"),
        ("de-DE", "[$€-40C]#,##0.00", 1234.5, "€1.234,50"),
        // General, percentages, scientific and fractions.
        ("fr-FR", "General", 0.5, "0,5"),
        ("de-DE", "General", -1_234_567.891, "-1234567,891"),
        ("fr-FR", "General", 1.5e-12, "1,5E-12"),
        ("fr-FR", "0.0%", 0.1234, "12,3%"),
        ("fr-FR", "0.00E+00", 123_456.0, "1,23E+05"),
        ("de-DE", "##0.0E+0", 12_345.0, "12,3E+3"),
        ("fr-FR", "# ?/?", 1.5, "1 1/2"),
        ("de-DE", "#,##0 ?/?", 1234.5, "1.234 1/2"),
        // A text section is the text, a negative section its sign.
        ("fr-FR", "0.0;[Red](0.0);\"zero\"", -2.5, "(2,5)"),
        // Dates: names of the locale, the decimal of the seconds.
        ("fr-FR", "mmmm yyyy", MONDAY, "janvier 2024"),
        ("fr-FR", "dddd d mmmm yyyy", MONDAY, "lundi 15 janvier 2024"),
        ("de-DE", "dddd, mmm", MONDAY, "Montag, Jan"),
        ("es-ES", "dddd", MONDAY, "lunes"),
        ("it-IT", "dddd", MONDAY, "lunedì"),
        ("nl-NL", "dddd", MONDAY, "maandag"),
        ("pt-PT", "dddd", MONDAY, "segunda-feira"),
        ("pt-BR", "dddd", MONDAY, "segunda-feira"),
        ("en-US", "dddd", MONDAY, "Monday"),
        ("fr-FR", "hh:mm:ss.00", MONDAY_AFTERNOON, "14:30:45,00"),
        // A language tag on the code wins for the names.
        ("fr-FR", "[$-409]mmmm", MONDAY, "January"),
        ("en-US", "[$-40C]mmmm", MONDAY, "janvier"),
        // The system codes and the built-in short dates follow the locale.
        ("fr-FR", "[$-F800]", MONDAY, "lundi 15 janvier 2024"),
        ("de-DE", "[$-F800]", MONDAY, "Montag, 15. Januar 2024"),
        ("es-ES", "[$-F800]", MONDAY, "lunes, 15 de enero de 2024"),
        ("en-GB", "[$-F800]", MONDAY, "15 January 2024"),
        ("fr-FR", "[$-F400]", MONDAY_AFTERNOON, "14:30:45"),
        ("es-ES", "[$-F400]", MONDAY_AFTERNOON, "14:30:45"),
        ("en-US", "[$-F400]", MONDAY_AFTERNOON, "2:30:45 PM"),
        ("fr-FR", "builtin:14", MONDAY, "15/01/2024"),
        ("de-DE", "builtin:14", MONDAY, "15.01.2024"),
        ("nl-NL", "builtin:14", MONDAY, "15-1-2024"),
        ("en-US", "builtin:14", MONDAY, "1/15/24"),
        ("fr-FR", "builtin:22", MONDAY_AFTERNOON, "15/01/2024 14:30"),
        ("es-ES", "builtin:22", MONDAY_AFTERNOON, "15/01/2024 14:30"),
        // Ids that are not the short date keep the en-US code.
        ("fr-FR", "builtin:4", 1234.5, "1\u{202F}234,50"),
        ("fr-FR", "builtin:15", MONDAY, "15-janv.-24"),
    ];
    let mut failures = Vec::new();
    for (tag, code, value, expected) in cases {
        let locale = Locale::parse(tag).expect("a supported tag");
        let code = match code.strip_prefix("builtin:") {
            Some(id) => builtin_code(id.parse().expect("an id"), locale).expect("a built-in id"),
            None => code,
        };
        let format = NumberFormat::parse(code).expect("a code");
        let shown = format.format_number(*value, &FormatOptions::default().with_locale(locale));
        if shown.text != *expected {
            failures.push(format!(
                "{tag} {code:?} {value}: {:?}, not {expected:?}",
                shown.text
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_narrow_cell_gives_up_decimals_with_the_locales_separator() {
    let options = FormatOptions::default().with_locale(Locale::FrFr);
    let shown = NumberFormat::general().format_number_fitting(
        std::f64::consts::PI,
        &options,
        |candidate| candidate.text.chars().count() <= 3,
    );
    assert_eq!(shown.text, "3,1");
}

#[test]
fn a_tag_names_a_locale_in_any_case_and_an_unknown_one_names_the_known() {
    for (tag, locale) in [
        ("fr-FR", Locale::FrFr),
        ("fr_fr", Locale::FrFr),
        ("PT-br", Locale::PtBr),
        (" en-gb ", Locale::EnGb),
    ] {
        assert_eq!(Locale::parse(tag), Ok(locale), "{tag}");
    }
    for locale in Locale::ALL {
        assert_eq!(Locale::parse(locale.tag()), Ok(locale));
    }
    let error = Locale::parse("fr").unwrap_err().to_string();
    assert_eq!(
        error,
        "unknown locale `fr`: the supported ones are en-US, en-GB, fr-FR, de-DE, es-ES, it-IT, nl-NL, pt-PT, pt-BR"
    );
}
