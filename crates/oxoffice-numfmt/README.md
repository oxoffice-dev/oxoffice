# oxoffice-numfmt

`oxoffice-numfmt` turns a spreadsheet number format code and a cell value into
the text Excel displays.

## Capabilities

- Codes as stored in files (ECMA-376 Part 1, 18.8.31): up to four sections,
  conditions (`[>=100]`), colours (`[Red]`, `[Color10]`), currency and locale
  tags (`[$€-40C]`), quoted literals, `\x`, `_x`, `*x`, `@` and `General`.
- Numbers: `0 # ?`, thousands separators, scaling commas, `%`, exponents
  (engineering included) and fractions, rounded as Excel rounds them.
- Dates and times in the 1900 and 1904 systems, elapsed `[h]`, `[m]`, `[s]`,
  fractions of a second and `AM/PM`.
- Month names, day names and day period in the language of a locale tag
  (`[$-40C]mmmm` is `janvier`): English, French, German, Spanish, Italian,
  Portuguese, Dutch, Japanese, Chinese, Korean, Russian, Polish, Swedish,
  Turkish, Catalan and Arabic, by region as Excel writes them; the tables are
  `oxoffice_numfmt::names`, which Word's date controls share.
- Nine locales (en-US, en-GB, fr-FR, de-DE, es-ES, it-IT, nl-NL, pt-PT, pt-BR): separators,
  short dates and names of an untagged date code.
- Built-in format ids and `is_date_format`; serial days to a date and time
  and back (`DateSystem::to_datetime`, `to_serial`), Excel's 1900-02-29
  included.
- The colour of the section, the fill character and the `_x` spaces, for a
  render.

## Use it when

Use this crate to show a workbook value as Excel shows it: a text or CSV
export, a render, a chart axis or label. It depends on no format family.

## Example

```rust
use oxoffice_numfmt::{FormatOptions, NumberFormat};

let format = NumberFormat::parse("[$-409]mmmm d, yyyy")?;
let shown = format.format_number(45306.0, &FormatOptions::default());
assert_eq!(shown.text, "January 15, 2024");
# Ok::<(), oxoffice_numfmt::Error>(())
```

The text is en-US (decimal point, comma separator, English names) unless a
date code names a language with a locale tag, or the options carry a `Locale`
(`FormatOptions::default().with_locale(Locale::FrFr)`: `135 425,43`, the
locale's short date for built-in ids 14 and 22, its month and day names; the
code keeps its en-US syntax). See `specs/2026-11-27-number-format-codes.md` and
`specs/2026-12-01-xlsx-render-locale.md`.
