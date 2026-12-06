---
date: 2026-12-06
status: accepted
scope: xlsx, docx, pptx, python, cli
---

# Design away seven traps the skills and docstrings label

## Context

Rule 11 (design the trap away before labelling it, `docs/DEVELOPMENT.md`
"Design before labels") came after an audit: seven traps are labelled in the
agent skills, the docstrings and the limitation files today, and the code can remove each
without breaking the public API. One pull request makes all five, Rust
facade first, then the CLI, then Python.

## Decision

1. **A skipped formula is named at the save.** The CLI already tells on stderr
   the formulas an edit's calculation left with their old cached value
   (unknown function, cycle, external reference). `Skipped::summary` (facade)
   builds the one sentence both surfaces use: the count, the first reasons
   and the first five cells. Python warns with it at the same points as the
   CLI, the saves (`save`, `to_bytes`, `save_encrypted`, `to_encrypted_bytes`),
   adding how to get all of them (`wb.recalculate().skipped`). The cached
   value is never cleared or changed. The warning class is
   `oxoffice.xlsx.XlsxWarning`, a `UserWarning`, so a caller filters it; the
   autofit "font not measured" warning uses it too.
2. **A date widens its column.** `set_value`, `write` and a CSV import that
   write a date or a datetime widen the column of the cell as Excel does when
   a date is typed. The width comes from the displayed text alone, never
   from a font: a static table of advances in column units (a 7 px digit at 11 pt),
   taken from Carlito, the metric twin of Calibri, rounded up (a digit 1.07, `/` 0.85,
   `-` 0.7, a space 0.5, punctuation 0.6, a lowercase letter 1.05, a capital
   1.35, `M` `W` `m` `w` and any other character 1.9; a bold font 1.1 times, the
   font size scaled to the default's), plus Excel's 5 px padding and a flat half
   unit, so it does not undershoot Calibri. The font family is not read: a
   default font wider than Calibri can still show `#####` (the limit). So the width is the same
   on every machine and in every build, and the write cannot fail for want of
   fonts (wasm before `registerFonts`, a build without `bundled-fonts`). The
   cost is constant for each cell (`Worksheet::render_cell_at` reads one row),
   and a bulk write patches each column once, with the widest of its dates. A
   column with an explicit width (`customWidth` without `bestFit`) is never
   touched; one that already fits is left; one widened here or by
   `autofit_columns` (`bestFit`) widens again when a later date needs more.
   Without the `render` feature (no formatted text) nothing is widened.
3. **A `str` that reads as a formula is noted.** Text stays the default. When
   a `str` starts with `=` and parses as a formula, `set_value` and `write`
   leave an `EditNote::TextReadsAsFormula`. Python warns (pointing to
   `Formula(...)`), the CLI prints a note on stderr for `set` and the edit
   map's `"value"`; `set --text` is the CLI's escape and keeps text without
   the note. Python has no escape but the warning filter. A CSV import is not
   noted: a CSV holds text.
4. **Font embedding reads the font's licence.** `check_embedding_permitted`
   (`oxoffice-layout`, the helper both formats share) reads the `fsType` of
   the `OS/2` table: Restricted License (bit 1 with neither bit 2 nor bit 3:
   the least restrictive of bits 1 to 3 wins) or bitmap embedding only (bit
   9) is refused with a plain error. `FontEmbeddingLicense` gains
   `overrides_font_restriction` (Rust `overriding_font_restriction()`, Python
   `overrides_font_restriction=True`, CLI `--license-overrides-font-restriction`)
   for a caller who holds a separate licence; `authorized` and the identity
   stay required, and the override is not written to the file. A face without
   an `OS/2` table is already refused by `SfntTables::parse`, which requires
   one, so the question does not arise. Bit 8 (no subsetting) is not a
   refusal: the libraries store the whole face.
5. **A spill without a range is reported.** A formula written with
   `Spill::Anchor` whose text gives no size and which the edit did not
   calculate (manual calculation, or skipped) stays on its cell alone: the
   write leaves an `EditNote::SpillWithoutRange`. Python warns naming the cell
   and `spill="J2:J5"`, the CLI notes it on stderr; neither `set` nor `edit`
   has a `--strict`. The limitation file `xlsx-spill-range-google` stays (rule
   8): the case still happens (a function the evaluator lacks, `--no-calc`)
   and only the caller can give the range; its workaround now says the write
   reports it.

6. **Threads spoilt between Excel and Google Sheets are reported at the
   save.** The cause is the other program, so nothing is fixed in the file.
   `Workbook::threads_needing_repair` runs the detection of `repair_threads`
   (the same `Operation`) on the comment parts it reads and drops the result:
   nothing is written. Only a sheet with a comments or threaded-comments
   relationship is looked at, so the cost is that of those parts. Python warns
   with the shared `XlsxWarning` at the four saves, naming the count and
   `Workbook.repair_threads()`; the CLI prints a note on stderr at each save
   naming `oxoffice xlsx repair-threads`. Opening is not checked (a read stays
   free). The limitation file `xlsx-threads-google-sheets` stays (the cause
   remains); its workaround says a save reports it.
7. **pptx app.xml drops its title lists after a design edit too.** A save
   after an edit of a layout, a master or a theme (through its model or a
   source patch such as `set_theme_name`, found by comparing those parts with
   the baseline) drops `HeadingPairs`, `TitlesOfParts`, `Words` and
   `Paragraphs` as a slide edit does: they name fonts and themes, and
   PowerPoint regenerates them. An app.xml with a count the source-preserving
   patch cannot edit (a count in a foreign namespace) now loses the stale
   lists and keeps its counts; recounting it would need a rewrite of a
   spelling oxoffice does not own. One whose root is outside the namespace is
   no app.xml anything reads and is left. The limitation file
   `pptx-stale-document-metadata` is narrowed to that rest (the counts of an
   unpatchable app.xml).

Items 3 and 5 share one mechanism: `Workbook::take_notes` returns the
`EditNote`s of the edits since the last call (at most 100 kept). The CLI
drains it at each save, Python after each edit call.

## Consequences

- No signature breaks: `FontEmbeddingLicense` gains a field (a struct literal
  of it needs `overrides_font_restriction`; `new` is unchanged).
- A write of a date can change the width of a column that had none.
- The skill notes that label these traps can go once released.
