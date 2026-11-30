---
date: 2026-11-30
status: accepted
scope: docx
---

# Date controls: names in more languages, and an explicit fallback

## Context

A date content control shows its date in its `w:dateFormat`, with month and
day names in the language of `w:lid` ([#450](https://github.com/oxoffice-dev/oxoffice/pull/450),
[#149](https://github.com/oxoffice-dev/oxoffice/issues/149), the formatter is
`oxoffice_docx_oxml::date_format`). Names are known for a short list only:

- full month and day names (`MMMM`, `dddd`): English, French, German, Spanish,
  Italian, Portuguese, Dutch;
- short names (`MMM`, `ddd`): English only;
- day period (`AM/PM`): United States English only.

A control in another language is refused with "unsupported date format", and
`validate_form` reports "unsupported date metadata". That is on purpose: Word
takes the names from the system's locale data, which differs between Windows
and Office versions, and writing English names into a Polish control would
show "January" where Word shows the Polish month. The limitation is
`docx-date-control-names` (issue [#819](https://github.com/oxoffice-dev/oxoffice/issues/819)).

The maintainer asked, on 2026-11-30, for two things: names for 15 to 20 more
languages, each checked against Word before it ships, and an explicit
fallback for a control outside the set. The first needs Word for Mac, which a
session on Linux does not have. The second does not.

## Decision

### The fallback (first pull request)

One option, `date_names_fallback`: a shipped language (`en`, `fr`, `de`, `es`,
`it`, `pt`, `nl`, or a tag of one, such as `de-AT`) whose names a date control
in a language outside the shipped set takes.

- **Without it, nothing changes.** The refusal stays word for word. Nothing
  is guessed silently: a language is never mapped to another one unless a
  caller named the mapping, in that call.
- **Rust**: no call that sets a date value takes options today, so each one
  gets a `_with_options` variant taking `&ContentControlValueOptions`, a
  `#[non_exhaustive]` struct with `date_names_fallback: Option<String>` and
  builders (`new`, `with_date_names_fallback`). The existing signatures do not
  change and call the variant with the default options. The variants:
  `set_content_control_value_by_tag`, `set_content_control_value_by_alias`,
  `fill_content_control_tags`, `bind_content_controls`, `fill_form`,
  `reset_form`, `validate_form`, `protect_form` (and the hidden
  `fill_form_in_blocks` and `reset_form_in_blocks` the Python binding calls).
- **CLI**: `--date-names-fallback LANG` on `docx fill`, with `--tag` and with
  `--values`.
- **Python**: the keyword argument `date_names_fallback=None` on the same
  eight methods (`set_content_control_value_by_tag` and `_by_alias`,
  `fill_content_control_tags`, `bind_content_controls`, `fill_form`,
  `reset_form`, `validate_form`, `protect_form`), with the `.pyi` stub and a
  docstring. No new method name.
- **What it applies to.** Only a control whose language is outside the
  shipped set. A control in a shipped language is never changed by it: a
  French control keeps French names, and a French control with `MMM` (short
  names are English only) stays refused, since the fallback is not about
  languages the table knows but cannot show that form for. The control's
  `w:lid` is never rewritten; only the shown text takes the fallback's names.
- **Only the forms the fallback language has.** Short names (`MMM`, `ddd`)
  need an English fallback, the day period (`AM/PM`) needs `en-US`; a bare
  `en` reads as `en-US`, as a control with no language does. A fallback `fr`
  with `MMM` is still refused, and the message says the fallback language has
  no short names ("in language "fr" (the date names fallback for "pl-PL")
  cannot be shown, full names can"). The same for the day period.
- **A fallback naming an unshipped language is refused** with a plain
  message ("date names fallback language "pl" is not a shipped language,
  choose one of en, fr, de, es, it, pt, nl"), also when no date control is
  touched, before anything is written.
- **Numeric formats** need no fallback and never use it.
- **`validate_form` with the fallback** reads such a control as `fill_form`
  writes it: it is no longer "unsupported date metadata", and its shown
  text must be the one the fallback's names give, else "current form value is
  invalid". A date shown by Word in its own language (Polish names) is
  therefore reported, not accepted: what the fallback would write is not what
  the file shows. Without it, `validate_form` is unchanged.
- **`protect_form` with the fallback** validates as above, so a form whose
  dates were written with the fallback protects, and one with Word's own
  names does not. Without it, it refuses as today.
- **`reset_form`** takes it too: a reset value is a value.
- **Calendars** other than Gregorian stay refused; nothing here changes that.
  On `gregorianUs` names are English whatever the language, and only the day
  period reads the language, so the fallback reaches the day period there.

The limitation `docx-date-control-names` stays (the languages remain): its
workaround names the fallback in Rust, the CLI and Python.

### More languages (second pull request)

Names for the languages below, each added only after its forms were checked
in Word. The forms Word offers per language (full names, short names, day
period) are not known today: the probe says what is true, this list says what
to ask. It is a candidate set: the final cut depends on what Word offers and
on whether Word shows a form the same way between versions.

- **Other EU languages**: `pl-PL`, `cs-CZ`, `sk-SK`, `hu-HU`, `ro-RO`,
  `bg-BG`, `el-GR`, `sv-SE`, `da-DK`, `fi-FI`, `et-EE`, `lv-LV`, `lt-LT`,
  `sl-SI`, `hr-HR`, `ga-IE`, `mt-MT`.
- **Others**: `nb-NO`, `ru-RU`, `uk-UA`, `tr-TR`.
- **East Asia**: `ja-JP`, `zh-CN`, `zh-TW`, `ko-KR`.
- **Short names and the day period for the shipped languages**: `en-US`,
  `en-GB`, `fr-FR`, `de-DE`, `es-ES`, `it-IT`, `pt-PT`, `pt-BR`, `nl-NL`
  (today short names are English only, `AM/PM` en-US only).

To settle per language: full and short month and day names; the genitive or
partitive month form (Slavic, Baltic, Greek, Finnic and Hungarian languages
differ between the name alone and the name inside a date); the day period,
if any and in which case; for Japanese, Chinese and Korean, the month and
day names (`1月`, weekday characters) and whether `MMM` and `MMMM` differ at
all. Arabic and Hebrew stay out (they bring the Hijri and Hebrew calendars,
which stay refused). A form Word shows differently between runs or Office
versions stays refused, with the reason in the message.

**Word check method.** A Word for Mac session probes these `w:lid` values and
puts its data (JSON and the probe script) on the branch
`data/docx-date-names-word-mac`. The pull request takes its languages from
that data, and each one is checked again in Word by opening oxoffice's own
output, before it ships. The probe works so:

1. A probe document made with oxoffice (a Linux or Mac session): one date
   control per language and per format of interest (`MMMM`, `MMM`, `dddd`,
   `ddd`, `h AM/PM`, a long and a numeric date), each with its `w:lid` and a
   `w:fullDate` of a date whose month and weekday are known (a Wednesday in
   September, as `check_word_date_format` uses).
2. The probe goes in Word's container folder (`~/Library/Containers/com.microsoft.Word/Data/`),
   where the sandboxed Word can open it.
3. An AppleScript opens it in Word, reads the text each control shows
   (setting the date through Word's own object model where the cached text is
   not Word's), writes the answers to a file, closes every document without
   saving and quits Word. The script's property names are read from Word's
   AppleScript dictionary in that session, not assumed here.
4. The answers become the table of the language, one test case per form, and
   a form Word does not show the same on two runs, or between two Office
   versions, stays refused with the reason in the message.

The tables are `oxoffice_numfmt::names` entries when the number-format
formatter shares them, and the short names and the day period get their own
columns: today `WordNames` carries one flag for "short names known"; it
becomes a per-language set of forms.

## Plan

1. **This pull request** (`Refs #819`): the spec, the fallback in Rust, the
   CLI and Python, the limitation's workaround, the README note. Tests: one
   table-driven Rust test (an unshipped language with a name format refused
   without the fallback; written with `en` and `fr` names with it, text and
   XML asserted; an unshipped fallback refused; a control in a shipped
   language unchanged; short names with `fr` still refused), a form test
   (`validate_form` and `protect_form` with the fallback), one CLI test of the
   flag, one Python test of the keyword.
2. **A later pull request**: the languages the Word data shows, from the
   candidate set above, one table-driven test per form; each written
   control is opened in Word (a Word for Mac session) and shows what oxoffice
   wrote. It closes #819 when the list is done; the limitation file is then
   cut down to what remains (the other calendars, and the languages left out).

## Links

- Issue [#819](https://github.com/oxoffice-dev/oxoffice/issues/819).
- [#450](https://github.com/oxoffice-dev/oxoffice/pull/450),
  [#149](https://github.com/oxoffice-dev/oxoffice/issues/149).
- [Date controls with a time, and the US Gregorian calendar](2026-11-23-date-controls-with-times.md).
