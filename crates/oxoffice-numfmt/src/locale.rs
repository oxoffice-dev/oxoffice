//! The locale a value is displayed in: which characters write a number and
//! which patterns the system date and time codes stand for.

use crate::names::{self, Language, Names};
use crate::parse::SystemFormat;

/// The language and conventions of the displayed text.
///
/// A format code is always read in its en-US form (`,` groups, `.` is the
/// decimal point); the locale changes the characters written for them, the
/// short date of the built-in formats 14 and 22 and of `[$-F800]` and
/// `[$-F400]`, and the month and day names of a date code that names no
/// language. A date code tagged with a language (`[$-40C]mmmm`) shows that
/// language's names whatever the locale: see [`names`].
///
/// A locale is the system setting of the machine that shows the workbook; the
/// text of `en-US` is what the crate shows by default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Locale {
    /// A decimal point, a comma between thousands, English month and day
    /// names, `m/d/yy` for the short date, `dddd, mmmm d, yyyy` for the long
    /// date and `h:mm:ss AM/PM` for the time.
    #[default]
    EnUs,
    /// As en-US with the British names, `dd/mm/yyyy` and a 24-hour clock.
    EnGb,
    /// A decimal comma and a narrow no-break space (U+202F) between
    /// thousands, French names, `dd/mm/yyyy`.
    FrFr,
    /// A decimal comma and a point between thousands, German names,
    /// `dd.mm.yyyy`.
    DeDe,
    /// A decimal comma and a point between thousands, Spanish names,
    /// `dd/mm/yyyy`.
    EsEs,
    /// A decimal comma and a point between thousands, Italian names,
    /// `dd/mm/yyyy`.
    ItIt,
    /// A decimal comma and a point between thousands, Dutch names,
    /// `d-m-yyyy`.
    NlNl,
    /// A decimal comma and a no-break space (U+00A0) between thousands,
    /// European Portuguese names, `dd/mm/yyyy`.
    PtPt,
    /// A decimal comma and a point between thousands, Brazilian Portuguese
    /// names, `dd/mm/yyyy`.
    PtBr,
}

/// A locale tag this crate does not know ([`Locale::parse`]).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "unknown locale `{tag}`: the supported ones are {}",
    Locale::supported()
)]
pub struct UnknownLocale {
    pub tag: String,
}

impl Locale {
    /// Every locale, en-US first.
    pub const ALL: [Locale; 9] = [
        Locale::EnUs,
        Locale::EnGb,
        Locale::FrFr,
        Locale::DeDe,
        Locale::EsEs,
        Locale::ItIt,
        Locale::NlNl,
        Locale::PtPt,
        Locale::PtBr,
    ];

    /// The BCP 47 tag, `fr-FR`.
    pub fn tag(self) -> &'static str {
        match self {
            Locale::EnUs => "en-US",
            Locale::EnGb => "en-GB",
            Locale::FrFr => "fr-FR",
            Locale::DeDe => "de-DE",
            Locale::EsEs => "es-ES",
            Locale::ItIt => "it-IT",
            Locale::NlNl => "nl-NL",
            Locale::PtPt => "pt-PT",
            Locale::PtBr => "pt-BR",
        }
    }

    /// The locale of a BCP 47 tag, in any case, with `-` or `_` between its
    /// parts (`fr-FR`, `fr_fr`). A tag of a locale this crate has no data for
    /// is refused, naming the supported ones.
    pub fn parse(tag: &str) -> Result<Locale, UnknownLocale> {
        let normal = tag.trim().replace('_', "-");
        Locale::ALL
            .into_iter()
            .find(|locale| locale.tag().eq_ignore_ascii_case(&normal))
            .ok_or_else(|| UnknownLocale {
                tag: tag.to_owned(),
            })
    }

    /// The supported tags, as a list for a message.
    pub fn supported() -> String {
        Locale::ALL.map(Locale::tag).join(", ")
    }

    /// The character written for the decimal point of a code.
    pub fn decimal_separator(self) -> char {
        match self {
            Locale::EnUs | Locale::EnGb => '.',
            Locale::FrFr
            | Locale::DeDe
            | Locale::EsEs
            | Locale::ItIt
            | Locale::NlNl
            | Locale::PtPt
            | Locale::PtBr => ',',
        }
    }

    /// The character written between the thousands of a code's grouping.
    /// Digits are grouped by three whatever their number: Excel writes the
    /// system separator and does not apply the minimum grouping digits of
    /// CLDR (Spanish does not group `1234`).
    pub fn group_separator(self) -> char {
        match self {
            Locale::EnUs | Locale::EnGb => ',',
            Locale::FrFr => '\u{202F}',
            Locale::PtPt => '\u{A0}',
            Locale::DeDe | Locale::EsEs | Locale::ItIt | Locale::NlNl | Locale::PtBr => '.',
        }
    }

    /// The names a code takes when no language tag names one.
    pub(crate) fn names(self) -> &'static Names {
        match Language::of_tag(self.tag()) {
            Some(Language::Known(names)) => names,
            _ => &names::ENGLISH,
        }
    }

    /// The code `[$-F800]` (the system long date) and `[$-F400]` (the system
    /// time) stand for.
    pub(crate) fn system_code(self, system: SystemFormat) -> &'static str {
        match (system, self) {
            (SystemFormat::LongDate, Locale::EnUs) => "dddd, mmmm d, yyyy",
            (SystemFormat::LongDate, Locale::EnGb) => "dd mmmm yyyy",
            (SystemFormat::LongDate, Locale::FrFr | Locale::ItIt | Locale::NlNl) => {
                "dddd d mmmm yyyy"
            }
            (SystemFormat::LongDate, Locale::DeDe) => "dddd, d. mmmm yyyy",
            (SystemFormat::LongDate, Locale::EsEs | Locale::PtPt | Locale::PtBr) => {
                "dddd, d\" de \"mmmm\" de \"yyyy"
            }
            (SystemFormat::Time, Locale::EnUs) => "h:mm:ss AM/PM",
            (SystemFormat::Time, Locale::EsEs) => "h:mm:ss",
            (
                SystemFormat::Time,
                Locale::EnGb
                | Locale::FrFr
                | Locale::DeDe
                | Locale::ItIt
                | Locale::NlNl
                | Locale::PtPt
                | Locale::PtBr,
            ) => "hh:mm:ss",
        }
    }

    /// The short date, which built-in format 14 stands for.
    pub fn short_date(self) -> &'static str {
        match self {
            Locale::EnUs => "m/d/yy",
            Locale::DeDe => "dd.mm.yyyy",
            Locale::NlNl => "d-m-yyyy",
            Locale::EnGb
            | Locale::FrFr
            | Locale::EsEs
            | Locale::ItIt
            | Locale::PtPt
            | Locale::PtBr => "dd/mm/yyyy",
        }
    }

    /// The short time (`h:mm`, `hh:mm`), which a header's `&T` prints.
    pub fn short_time(self) -> &'static str {
        match self {
            Locale::EnUs | Locale::EsEs => "h:mm",
            Locale::EnGb
            | Locale::FrFr
            | Locale::DeDe
            | Locale::ItIt
            | Locale::NlNl
            | Locale::PtPt
            | Locale::PtBr => "hh:mm",
        }
    }

    /// The short date and the short time, which built-in format 22 stands
    /// for.
    pub(crate) fn short_date_time(self) -> &'static str {
        match self {
            Locale::EnUs => "m/d/yy h:mm",
            Locale::DeDe => "dd.mm.yyyy hh:mm",
            Locale::NlNl => "d-m-yyyy hh:mm",
            Locale::EsEs => "dd/mm/yyyy h:mm",
            Locale::EnGb | Locale::FrFr | Locale::ItIt | Locale::PtPt | Locale::PtBr => {
                "dd/mm/yyyy hh:mm"
            }
        }
    }
}
