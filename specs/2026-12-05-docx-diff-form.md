---
date: 2026-12-05
status: accepted
scope: docx, cli, python
---

# docx diff --form: the form of two versions of a document

## Context

`docx diff` compares the text of every story and nothing else, so a bold, a
highlight or a superscript lost by an edit, a paragraph that changed style or
left its list, is found by scanning XML. `xlsx diff --form` (PR #905, spec
2026-12-03-xlsx-diff-form.md) did the same job for workbooks. Issue #908,
item 5.

## Decision

- Opt-in, as the workbook's: `DiffOptions::form` (Rust),
  `docx diff --form` (CLI), `diff(..., form=True)` (Python). Without it the
  text, the JSON and the exit code are as before.
- The text diff moves from the CLI into the library (`oxoffice_docx::diff`,
  `Diff`, `TextChange`, `FormChange`, `DiffSummary`), unchanged in what it
  compares and how it pairs; the CLI prints it and Python gets
  `oxoffice.docx.diff` (there was none) on the same result.
- Paragraphs are aligned by the text diff (a shortest edit script over the
  texts of a story, so a paragraph inserted before an edited one shifts
  nothing). The form is compared for the pairs it matched, where the text did
  not change; among equal paragraphs ("Yes", empty ones) the pairing is the
  script's, so a form change can show between two paragraphs that are not the
  same one; a paragraph whose text changed,
  added or removed lists no form. Every story the text diff covers is
  covered: body, table cells, headers, footers, notes, comments, text boxes.
- Resolved, never by id: run properties are the effective ones (document
  defaults, table style with its conditional regions as layout resolves them
  for the cell, paragraph style, character style, paragraph mark, direct), the
  paragraph's are table style, style, numbering level and direct merged. The
  display of a field has the look of its own result runs. Style names compare
  in lower case (Word `heading 1`, Google `Heading 1`); a theme colour is
  resolved to its RGB in the document's theme, a tint or shade on the HSL lightness as Word applies it (a channel can be
  one step off Word's own cached value, three of seven checked values are),
  `auto` is `null`. Colours (`color`, `shading`) compare as the same when every
  channel is within one step, in both directions, so a computed theme colour
  does not differ from the literal value a producer cached for it. Two files that
  number their styles or lists differently and look the same differ in
  nothing.
- Run keys: `bold`, `italic`, `underline`, `strike`, `double_strike`,
  `highlight`, `color`, `size` (points), `font`, `vertical_align`
  (`superscript`, `subscript` or `null`), `all_caps`, `small_caps`, `hidden`,
  `outline`, `shadow`, `emboss`, `imprint`, `shading`, `spacing` (points),
  `language`. A flag a side does not set is false, an absent value `null`; a
  colour is the hex (upper case) or the theme colour with its tint and shade;
  `auto` is `null`; a font is the first of the ASCII, high-ANSI and theme names.
- Paragraph keys: `style` (the style's name, the default style when none),
  `list_format`, `list_text`, `list_level` (`null` when not numbered),
  `alignment` (`start` reads left, `end` right), `indent_left`,
  `indent_right`, `indent_first_line` (negative for a hanging indent),
  `space_before`, `space_after` (points).
- Runs are the accepted-view runs; adjacent runs of the same look are merged,
  then the two sides are compared segment by segment over the characters of
  the paragraph and adjacent segments with the same change are one range.
  Ranges count characters of the paragraph text from zero, end excluded
  (`text[start:end]` in Python). When the two sides' runs do not read the
  same characters the runs are not compared.
- Output: one `FormChange` per change: `story`, old and new location, `part`
  (`run` or `paragraph`), `start`, `end` (`None` for a paragraph) and
  `changes`, each key that differs with its old and new JSON values, in the
  order above; the paragraph's own change first.
  - Text: a `form:` block after the text changes, one line per change,
    `[12] chars 4-10  bold false -> true` or `[12] paragraph  style "Normal"
    -> "heading 1"` (`[12 -> 13]` when the paragraph moved); the summary line
    reads `..., N form change(s)` under `--form` only.
  - JSON (schema 1, extended): `form_changes` and `form`, a flat record unlike
    xlsx's nested `summary.form`, and no `kind` (a form change here is always a
    change of a paragraph both versions have; it has `part` and `start`/`end`
    where the workbook has `part` and `range`), a list of
    `{"story", "location_a", "location_b", "part", "start", "end",
    "changes": {key: [old, new]}}`, only under `--form`.
  - Python: `FormChange(story, old_location, new_location, part, start, end,
    changes)`, `Diff.form`, `DiffSummary.form` (`None` when not compared).
  - `--exit-code` counts the form only under `--form`.
- Cost: nothing is read for the form without the option; with it, only the
  paragraphs whose text did not change are resolved, runs once each. Measured
  on a document of 54 pages (360 paragraphs, 60 of them with a bold run),
  release build: `docx diff` 0.03 s, `docx diff --form` 0.04 s, 36 MB and
  37 MB peak.

A story that cannot be read for the form is named in `not_compared`, never
skipped; the CLI names the file (`(not compared: ... of old.docx ...)`).

Cross-producer noise is real and stays: the `language` a producer writes
(`en-US` against `en`), the bullet glyph of a list (`list_text`), a font a
producer resolves to another face, a style a producer renames. They are what
the files say; read them as such.

Out of scope: the label as displayed (the counter is layout's), a list
restart, tabs, borders and shading of a paragraph, keep and page-break
properties, line spacing, bidirectional runs, emphasis marks, text effects,
fonts resolved from the theme to a face, tracked formatting changes as such
(the accepted view is compared), tables' own formatting (widths, borders,
cell shading, the table style itself) and drawings; the duplicated table walk
(`collect_table_paragraphs` here, the `text --json` one in the CLI) is left for a follow-up; a style whose name changed with the same look
shows as a `style` change.

## Plan

One pull request: `diff.rs` (the moved text diff) and `diff_form.rs` in the
docx crate, the CLI flag and lines, `docx.diff` in Python with its stub and
docstrings, a table-driven Rust test (a bold word, adjacent runs merged, the
same look in more runs, colour, size, superscript and highlight, a bold and an
italic lost, style, list and alignment, text changed, opt-in) one CLI test
(text, JSON, `--exit-code`) and one Python test.

## Links

- Issue #908 (item 5); `xlsx diff --form` (#905).
