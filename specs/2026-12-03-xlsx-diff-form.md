---
date: 2026-12-03
status: accepted
scope: xlsx, cli, python
---

# diff --form: the form of two versions of a workbook

## Context

Agents keep a quality-management system in workbooks and edit them with
oxoffice. After each edit they check that nothing else changed: column
widths, row heights, cell styles (fonts, fills, borders, number formats,
alignment), validations, conditional formats and the boxes of notes.
`xlsx diff` compares values, formulas, comments, merges and rows, not the
form, so they keep a tool of their own that reads everything again through
`cells(include_styled=True)`, `row_dimensions`, `column_dimensions`,
`validations` and `conditional_formats`. They asked for `diff --form`.

## Decision

- Opt-in: `DiffOptions::form` (Rust), `xlsx diff --form` (CLI),
  `diff(..., form=True)` (Python). Without it the diff, its text, its JSON
  and its Python objects are as before (Python's `Diff.form` is `()` and
  `DiffSummary.form` `None`).
- Per pair of worksheets, the form is:
  - **cell styles**, compared resolved through the compact style record
    (`style_json::style(.., true)`, the keys of `cells --json --compact` and
    `Style.to_dict(compact=True)`), never by `cellXfs` index: two files that
    number their styles differently and look the same differ in nothing.
    The cells compared are those either side writes with a value, a formula
    or a style of its own; a side that does not write the cell gives it the
    style of its row (`customFormat`), else of its column. A key one record
    leaves out is at its default (`bold` false, `fill` null, `number_format`
    `General`). Cells with the same change are grouped into rectangles (the
    runs of a row, extended down while the rows below have the same run):
    a restyled block is one line.
  - **columns**, at their address: `width` (each side at its sheet's default
    when it writes none; not compared when neither writes one), `hidden`,
    `outline_level`, `collapsed`, and the column's own style as a `style`
    change of whole columns (`C:E`). Consecutive columns with the same change
    are one run.
  - **rows**, aligned: `height`, `hidden`, `outline_level`, `collapsed`, and
    the row's own style as a `style` change of whole rows (`5:7`), in runs.
  - **format**: the sheet's `default_column_width` and `default_row_height`.
  - **validations and conditional formats**: the old ranges and formulas
    are read with the rows inserted and deleted between the versions, then
    the rules are matched: the same range and rule (no change), then the same
    range (and, for a conditional format, the same rule type, a range
    holding several), then the same rule on another range (a `ref` change);
    the others are added or removed. Formulas compare as `diff` compares a
    cell's (tokens, references in any case). A format's `priority` is not
    compared: Excel renumbers every rule when one is added.
  - **notes**: the box of a note both versions have, from its VML shape:
    `width` and `height` in points (the style, as `set_note_size` writes
    them) and the `anchor`, compared from the note's cell so that it moves
    with the rows. Each is compared only when both sides write it (Google
    writes no size): the other one tells the box. The text, author and
    replies stay in `comments`.
- Rows reuse the alignment of the values (`diff_align.rs`): the form of a
  row that moved is compared with the row it was, an inserted or deleted
  row is the `rows_inserted` / `rows_removed` change and none of its form
  is listed. Columns are compared at their address (the diff aligns no
  columns).
- Below the last value row the values cannot tell an edit in place from a
  structural one: the alignment pairs the last rows in place (a row cleared
  or typed), while deleting or inserting the last value rows moves the rows
  below by the change of the value extent. The form of the old sheet below
  the values votes for one of the two shifts: a row with a form (size,
  state, outline, own style, cell styles) when the new row that far away has
  the same, a note when the new sheet has one at that cell, a validation or
  a conditional format when the new sheet has the same rule on its range
  read with that shift. The shift with more votes wins, the alignment's on
  a tie. When nothing else below votes, a single formatted row below that
  also changed is such a tie: its change shows, read in place (two row
  lines, its old place and its new one). When the extent's change wins,
  the last value rows are the deleted (or inserted) ones, and that
  operation is added to the row operations the old ranges and formulas of
  the rules are read with. The value diff is unchanged.
- Cost: the reader shares one resolved style per `cellXfs` index, so a pair
  of styles is compared once whatever the number of cells (a cache keyed by
  the pair), and grouping sorts the cells changed once. Measured on two
  versions of a sheet of 1,000 rows by 20 styled columns (20,000 cells, 57
  distinct looks), the new one with a row inserted, a block of 500 cells
  restyled and a column widened, release build: `xlsx diff` 0.17 s,
  `xlsx diff --form` 0.27 s (47 MB and 59 MB peak), the two changes of form
  listed on two lines.
- Output: one `FormChange` per change: `sheet`, `part` (`format`, `column`,
  `row`, `style`, `validation`, `conditional_format`, `note`), `kind`
  (`changed`, `added`, `removed`), `range` (`None` for `format`) and
  `changes`, each key that differs with its old and new values (JSON
  values; `null` on the missing side of a rule added or removed, which lists
  the keys it sets). The order: format, columns, rows, styles (columns,
  rows, cells), validations, conditional formats, notes.
  - Text: `{ref}  {part} {kind}  {key old -> new, ...}` under the sheet's
    `##` header (`sheet` for `format`), values as JSON; the summary line
    reads `..., N row and M form changes` under `--form` only.
  - JSON (schema 1, extended): `summary.form` and a `form` list of
    `{"sheet", "part", "kind", "ref", "changes": {key: [old, new]}}`, only
    under `--form`.
  - Python: `FormChange(sheet, part, kind, ref, changes)`, `changes` a dict
    of `(old, new)`; `Diff.form`; `DiffSummary.form`.
  - `--exit-code` counts the form only under `--form` (it counts what the
    summary counts).
- `Validation::to_json_value` and `ConditionalFormat::to_json_value` move
  from the CLI (`objects --json`) into the library, one vocabulary for both
  (`to_json_value` as in the docx crate: `Diff::to_json` returns text).

Out of scope: number formats compared as written (`"$"#,##0` and
`\$#,##0` differ), colours as resolved RGB (an automatic border colour and
an explicit black differ), the shown/hidden state of a note, the order of
conditional formats, column alignment (a column inserted shows its
neighbours as changed), the contents of a conditional format the library
reads as `Other` (dates occurring, blanks, errors, duplicates: compared by
range and type only, their own attributes and formulas are not modelled),
the parts of a format's `dxf` the format model does not read (a fill's
pattern type, a gradient), a tail edit that both moves rows and edits some
in place (values ending at row 8, a row inserted at 10: neither shift fits,
the alignment's is kept), sheet views (freeze panes, zoom, gridlines), page
setup, tab colour, protection of the sheet, tables, hyperlinks, pictures and
charts, and the workbook's default (Normal) style as a change of its own (a
changed Normal font shows on the cells and columns written).

## Compatibility

`DiffOptions`, `Summary` and `Diff` are not `#[non_exhaustive]`: a caller
that builds one with a struct literal adds `form`. In the workspace only the
CLI and the Python binding build `DiffOptions`, and nothing builds the other
two outside the crate.

## Plan

One pull request: `diff_form.rs` beside `diff.rs`, the CLI flag and its
lines, Python's `form=True`, one table-driven Rust test over the kinds
(restyled block, same look under other style indices, width, height, hidden
column, validation added, changed, changed in its message only and removed,
conditional format changed and extended, a rule formula spelled another
way, an unwritten cell under a styled row and column, a default height and
a row that writes none, note box resized, note box without size or anchor,
inserted row, the last value row deleted, a row inserted with the last
deleted, a value row inserted at the end, rules alone below the last value
row deleted, a note below with a row that changed, the last value cleared
with nothing below), one CLI
test (the text, the JSON, `--exit-code` with and without `--form`) and one
Python test. Mutation checks: comparing by `cellXfs` index, dropping the
alignment, dropping the rectangles, dropping the moved-rule pass, dropping
the messages, the column's style before the row's, no formula key, sizes
compared when neither side writes one, note sizes and anchors compared when
one side has none, the tail always in place, a tie to the extent, rules or
notes left out of the vote and the form left out of `Summary::total` each
fail their case.

## Links

- Pull request #905.
- `diff --align` (#724), the compact style record (#848).
