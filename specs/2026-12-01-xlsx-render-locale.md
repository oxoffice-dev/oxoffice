---
date: 2026-12-01
status: accepted
scope: xlsx
---

# Workbook render: a display locale for separators, short dates and names

## Context

A field report on 0.13.0 ([#847](https://github.com/oxoffice-dev/oxoffice/issues/847)):
a cell formatted `#,##0.00 "€"` renders as `135,425.43 €`, where Excel in
French shows `135 425,43 €`. The render writes what an en-US Excel shows, the
only locale `oxoffice-numfmt` has (`Locale::EnUs`, `FormatOptions.locale`, and
`builtin_code(id, locale)` since the number format spec, [2026-11-27](2026-11-27-number-format-codes.md)).

A workbook stores its format codes in the en-US form (ECMA-376 18.8.31:
`,` groups, `.` is the decimal point); what a cell shows depends on the
machine's regional settings. The same file renders differently on a French
machine, and a user who prints it for French readers wants that.

There is no Excel in French on the machine that wrote this: what follows is
the conventions of the locales, with the source of each value, and what
could not be checked against Excel is listed at the end.

## Decision

**A `Locale` for nine locales.** `oxoffice_numfmt::Locale` (non exhaustive,
default `EnUs`) gains `EnGb`, `FrFr`, `DeDe`, `EsEs`, `ItIt`, `NlNl`, `PtPt`
and `PtBr`: the locales whose month and day names the crate holds
(`names::ENGLISH_UK`, `FRENCH`, `GERMAN`, `SPANISH`, `ITALIAN`, `DUTCH`,
`PORTUGUESE_PORTUGAL`, `PORTUGUESE`). `Locale::parse` reads a BCP 47 tag in
any case with `-` or `_` (`fr-FR`, `fr_fr`); `Locale::tag` writes it;
`Locale::ALL` lists them. A tag with no data (`fr`, `ja-JP`, `klingon`) is
refused, naming the supported tags: `unknown locale `fr`: the supported ones
are en-US, en-GB, fr-FR, de-DE, es-ES, it-IT, nl-NL, pt-PT, pt-BR`. A bare
language tag is refused rather than guessed: `fr` could be France, Canada
or Belgium, whose separators differ.

**What changes in a locale.** The format code keeps its en-US syntax; only
the characters written change:

| Written | Locales |
| --- | --- |
| decimal separator | `.` en-US, en-GB; `,` the other seven |
| group separator | `,` en-US, en-GB; U+202F narrow no-break space fr-FR; U+00A0 no-break space pt-PT; `.` de-DE, es-ES, it-IT, nl-NL, pt-BR |

- The characters apply to number sections (`#,##0.00`), General, percentages
  (`0.0%` is `12,3%`), scientific notation (`0.00E+00` is `1,23E+05`), the
  whole part of a fraction (`#,##0 ?/?`) and the decimals of fractions of
  seconds (`hh:mm:ss.0` is `14:30:45,0`).
- Digits are grouped by three whatever their number: Excel writes the system's
  group separator and does not apply CLDR's minimum grouping digits (Spanish
  and European Portuguese do not group `1234` in CLDR; Excel's `#,##0` does).
- Unchanged: literal text (`"€"`, `" kg"`), a currency tag (`[$€-40C]`), a
  comma that stands for itself, a scaling comma, the `%` and the `E+` signs,
  the `/` of a fraction, colours, fills and spaces. A fixed `$` of a built-in
  currency code stays `$` (ids 5 to 8 and 41 to 44 are the en-US codes in
  every locale here; Excel shows them in the locale's currency, which the
  workbook render has never done).
- **Dates.** An untagged date code takes the locale's month and day names and
  day period (`mmmm` is `janvier` in fr-FR). A language tag on the code
  (`[$-409]mmmm`, `[$-40C]mmmm`) still wins, whatever the locale. The built-in
  ids that follow the system (14, the short date, and every id this crate maps
  to the same code as 14; 22, the short date and time) and the system codes
  `[$-F800]` (the system long date) and `[$-F400]` (the system time) take the
  locale's pattern:

| Locale | Short date (14) | Short date and time (22) | Long date (`[$-F800]`) | Time (`[$-F400]`) |
| --- | --- | --- | --- | --- |
| en-US | `m/d/yy` | `m/d/yy h:mm` | `dddd, mmmm d, yyyy` | `h:mm:ss AM/PM` |
| en-GB | `dd/mm/yyyy` | `dd/mm/yyyy hh:mm` | `dd mmmm yyyy` | `hh:mm:ss` |
| fr-FR | `dd/mm/yyyy` | `dd/mm/yyyy hh:mm` | `dddd d mmmm yyyy` | `hh:mm:ss` |
| de-DE | `dd.mm.yyyy` | `dd.mm.yyyy hh:mm` | `dddd, d. mmmm yyyy` | `hh:mm:ss` |
| es-ES | `dd/mm/yyyy` | `dd/mm/yyyy h:mm` | `dddd, d" de "mmmm" de "yyyy` | `h:mm:ss` |
| it-IT | `dd/mm/yyyy` | `dd/mm/yyyy hh:mm` | `dddd d mmmm yyyy` | `hh:mm:ss` |
| nl-NL | `d-m-yyyy` | `d-m-yyyy hh:mm` | `dddd d mmmm yyyy` | `hh:mm:ss` |
| pt-PT | `dd/mm/yyyy` | `dd/mm/yyyy hh:mm` | `dddd, d" de "mmmm" de "yyyy` | `hh:mm:ss` |
| pt-BR | `dd/mm/yyyy` | `dd/mm/yyyy hh:mm` | `dddd, d" de "mmmm" de "yyyy` | `hh:mm:ss` |

  `[$-F800]` is the system *long* date: the brief of this change listed the
  short patterns for it, and the long patterns above are what the code stands
  for (en-US's `dddd, mmmm d, yyyy` was already the long date). A workbook that
  wants the short date in a locale names the built-in id 14, as Excel writes
  it.
- Only a style that names the built-in id with no `numFmt` record follows the
  locale: `ResolvedStyle.built_in_format` carries the id from the style
  resolution to the render. A file's own `numFmt` for id 14 (as the test
  `a_file_number_format_overrides_the_built_in_id` has) and a custom
  `m/d/yy` are the file's code, shown as written, in every locale.
- A conditional format (`dxf`) that writes a code shows it as written in every
  locale; one that names built-in id 14 with no `formatCode` (Excel always
  writes one) reads as the en-US code and does not follow the locale.
- TRUE, FALSE and the error codes keep their English names in every locale:
  out of scope (Excel in French shows `VRAI` and `FAUX`).

**Where the locale reaches.** Every number the workbook render draws:

- the cells: `oxoffice-xlsx-layout` reads `WorkbookInput.locale` into its
  `Display` (its `FormatOptions`), and it also decides
  a built-in id's code (above);
- the headers and footers: `&D` prints the locale's short date (`04/03/2027`
  in fr-FR; en-US stays `m/d/yy`, byte for byte) and `&T` its short time
  (`hh:mm`, `h:mm` in en-US and es-ES), as Excel prints the system's;
- the charts a workbook render draws, through the new
  `oxoffice_chart::render_chart_noted_in(.., locale)` (the older
  `render_chart_noted` is the same with `Locale::default()`, the Word and
  PowerPoint renders keep it): the axis labels, data labels and percentages
  of a pie. A chart whose references carry no cache is drawn from the cells
  they name; the format code it takes from a cell that names built-in id 14 is
  the locale's.

The render path builds `FormatOptions` in three places (`text.rs` of the
layout for cells, `headers.rs` for the header dates, `render.rs` of the chart),
and all three take the locale; the texts an uncached chart reads from number
cells (series titles, categories read as strings) are formatted with it too. Not changed,
and said so:

- `text`, `csv`, `cells`, `cell.text` and `to_markdown` stay en-US: what
  Excel's en-US CSV export writes, and what a reader that parses the text
  needs. A caller who wants a localised string formats the value.
- The calculation (`TEXT`, `FIXED`, `DOLLAR`, ...) stays en-US, as the file
  stores it.
- Column autofit (`autofit_columns`) measures the en-US text.
- Conditional-format text rules (`contains`, `begins with`) compare with the
  cell's en-US text.
- The WebAssembly module takes no render option at all (no sheets, no date) and
  gets none here.

**API.**

- Rust: `RenderOptions::with_locale(Locale)` and the public field
  `locale`; `oxoffice_xlsx::{Locale, UnknownLocale}` re-exported;
  `FormatOptions::with_locale`; `Locale::{ALL, tag, parse, supported,
  decimal_separator, group_separator}`; `oxoffice_numfmt::follows_locale(id)`;
  `builtin_code(id, locale)` returns the locale's short date for the ids that
  show it.
- CLI: `--locale TAG` on `oxoffice xlsx convert` and `oxoffice xlsx render`;
  an unknown tag exits 1 with the sentence above.
- Python: `locale="fr-FR"` on `to_pdf`, `to_pdf_with_diagnostics`,
  `page_count`, `render_pages`, `render_pages_with_diagnostics`,
  `render_page_to_png` and `render_all_pages`; an unknown tag is a
  `ValueError`. The default is unchanged (en-US): the same file gives the same
  PDF as before.

## Sources, and what was not checked against Excel

| Value | Source | Checked |
| --- | --- | --- |
| decimal and group separators | CLDR 46 `common/main/{en,en_GB,fr,de,es,it,nl,pt,pt_PT}.xml`, `numbers/symbols[@numberSystem=latn]` (`fr`: U+202F, `pt-PT`: U+00A0, the others `.` `,`) | read from CLDR, fetched while writing this |
| month and day names, day period | the crate's `names` tables, pinned from Excel for Mac 16.115 (`tests/cases.tsv`) | yes, by Excel, for the tag |
| short date patterns | the Windows defaults of each locale (`ShortDatePattern`), as the brief gave them | **no**: CLDR's short dates differ (`dd/MM/yy`, `d/M/yy` in es, `dd-MM-y` in nl), Windows' are not read from a file here |
| long date patterns | the Windows defaults (`LongDatePattern`); fr, it, nl, de, es, pt equal CLDR's `full` pattern (checked); en-GB's Windows `dd MMMM yyyy` differs from CLDR's `EEEE, d MMMM y` | **no**, except the CLDR equalities |
| time patterns | Windows `LongTimePattern`: 24-hour `HH:mm:ss`, es-ES `H:mm:ss`; CLDR `time/medium` agrees (`HH:mm:ss`, `H:mm:ss` in es, checked) | CLDR only |
| id 22, `&D`, `&T` | the short date, a space, the short time (`HH:mm`, es-ES `H:mm`); a header's `&D` and `&T` are the short date and time, as the en-US ones were | **no** |
| ids 27 to 31, 36, 50 to 58, 71, 72 follow id 14 | they map to `m/d/yy` in the en-US table; Excel's own table for them (East Asian locales) is not asked | **no** |
| percent `12,3%` with no space, `E+05` in scientific notation, a literal comma that stays a comma, whole part of a fraction grouped | what Excel on Windows writes in French for `0.0%` and `0.00E+00` as remembered | **no** |
| the narrow no-break space of fr-FR in Excel | macOS and recent Windows write U+202F; older Windows wrote U+00A0 | **no**: a machine with an older setting shows U+00A0 |

Excel for Mac (the one the corpus uses) reads separators from macOS, not from
Windows: the table is the common ground of both, and a difference is a
one-place change in `locale.rs`.

## Plan

One pull request:

1. `oxoffice-numfmt`: `locale.rs` (the locales, their separators and
   patterns), `number.rs` threading the locale through the number sections,
   General (and the narrow-cell candidates), `date.rs` for the decimal of
   seconds and the locale's names, `builtin_code`. One table-driven test
   (`tests/locales.rs`: locale, code, value, text) and the tag tests.
2. `oxoffice-chart`: `render_chart_noted_in`.
3. `oxoffice-xlsx-oxml` (`built_in_format` on `ResolvedStyle`), the header dates,
   `oxoffice-xlsx` (style resolution, `RenderOptions::locale`, the uncached
   chart cells), `oxoffice-xlsx-layout` (`WorkbookInput.locale`). One render
   test on `budget` (cells, short dates, names, a chart axis, en-US unchanged).
4. CLI `--locale`, Python `locale=` and its stub; one CLI test, one Python
   test of the binding (argument form, error mapping, the issue's repro).
5. The README row and the docs.

## Links

[#847](https://github.com/oxoffice-dev/oxoffice/issues/847),
[number format codes](2026-11-27-number-format-codes.md),
[the render spec](2026-11-28-xlsx-render.md).
