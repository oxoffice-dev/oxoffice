---
date: 2026-12-01
status: accepted
scope: xlsx
---

# Workbooks: copy rows like a block, and write stop_if_true on conditional formats

## Context

A field report on 0.13.0 ([#846](https://github.com/oxoffice-dev/oxoffice/issues/846)): adding a second table below
an existing block of rows (a header row, section rows, detail rows, total rows, with styles, row heights, 2 data
validations and 6 conditional formats) took about 30 lines. `copy_style` column by column, the heights by hand, every
validation and conditional format rebuilt, every relative formula rewritten. One rule could not be rebuilt exactly:
`add_conditional_format` cannot write `stop_if_true` (the flag is read as `ConditionalFormat.stop_if_true`), so a
greyed-out row also took the colour of the next rule.

Excel's answer to the first is "Copy, then Insert Copied Cells" on whole rows. `insert_rows` already moves every
reference ([piece 5 of #724](2026-11-28-xlsx-compute-restructure.md)) and `sort` already writes formulas as copies
([piece 10b](2026-11-28-xlsx-compute-restructure.md)); the new call is those two put together, and the sheet-wide
objects (validations, conditional formats, merges) that cover the block follow the copy.

## Decision

### 1. `stop_if_true` when a conditional format is added

- Rust: `WorksheetMut::add_conditional_format_with(range, rule, style, ConditionalFormatOptions)`, where
  `ConditionalFormatOptions { stop_if_true: bool }` (default `false`). `add_conditional_format` stays as it is and calls
  it with the default, so no caller changes. A struct (not a bare `bool`) because the next option of a rule goes
  there; the crate's other option structs (`TableOptions`, `NameOptions`) are shaped the same way.
- Python `ws.add_conditional_format(..., stop_if_true=False)`; edit map `{"conditional_format": "D2:D9", "rule":
  "cellIs", ..., "stop_if_true": true}`. The CLI has no command for a conditional format other than the edit map.
- Written as `stopIfTrue="1"` on the `cfRule`, only when true, after `priority` where Excel writes it. Read back by
  `conditional_formats()`, which already reads it.
- Refused with a plain message when true for a colour scale, a data bar or an icon set (Excel greys the option out for
  them); a refusal changes nothing.

A rule rebuilt from what is read must be the same rule, so `ConditionalFormat.style` reads what `add_conditional_format`
writes: `read_dxf` read the font effects and colour, the fill and the number format but **not the border**, which the
write side takes (`border_left|right|top|bottom`, each with `border_<side>_color`). It now reads the four sides of the
`dxf`'s border (a side with no `style` reads `none`, an automatic or non-RGB colour reads as none), so
`add_conditional_format(range, rule, cf.style)` writes the same `dxf`. The Python `style` dict and the CLI
`conditional_format` record carry the same keys. The diagonal is not written, so it is not read.

### 2. `copy_rows`

API, the same in the three entry points:

| | |
| --- | --- |
| Rust | `WorksheetMut::copy_rows(rows: &str, to: &str, options: CopyRowsOptions) -> Result<()>`; `CopyRowsOptions { insert: bool, contents: bool }`, both `true` by default |
| Python | `ws.copy_rows("5:9", to="20", insert=True, contents=True)`; `to` is A1 text, never a 0-based int |
| CLI | `oxoffice xlsx copy-rows FILE 5:9 --to 20 [--sheet S] [--overwrite] [--formats-only] -o OUT` |
| Edit map | `{"copy_rows": "5:9", "to": "20", "insert": true, "contents": true}`, with `sheet` as the other entries |

`rows` is a span (`5:9`) or one row (`5`); `to` is the first row of the copy, one row (`20`).

**Where the copy goes.**

- `insert` (the default): `n` rows (as many as are copied) are inserted before row `to` **exactly as `insert_rows`
  does** (every reference follows, the same refusals), then the source rows, where they are after the insertion (moved
  down by `n` when they were at or below `to`), are copied into the new rows. `to` strictly inside the source
  (`first < to <= last`) is refused: the rows would be inserted into what they copy. `to` right after the source
  (`last + 1`) or at its first row (the copy goes above) are fine.
- Without `insert` (CLI `--overwrite`): the copy overwrites rows `to` to `to + n - 1`, refused when they overlap the
  source rows.
- Rows beyond the sheet (`to + n - 1` past row 1,048,576) are refused.

**What a target row becomes.** A copy of its source row as Excel's Copy and Insert Copied Cells of whole rows gives:

- the row's height (`ht`, `customHeight`), its style (`s`, `customFormat`), its outline level and every other
  attribute of the row element (`x14ac:dyDescent`, `thickTop`...), and the unmodelled children of the row kept as
  written; **hidden state is not copied** (`hidden`, `collapsed` go: the copies show; rows an autofilter hides are
  copied too, and shown);
- every cell with its style, number format and all; with `contents` also its value (text, number, boolean, error,
  inline text, rich text) and formula; without it **only the styles**, the cells hold no value and no formula;
- **formulas are written as copies**, as `sort` writes them: a relative reference shifts by the distance between the
  source and the copy, an absolute one stays, a reference to another sheet shifts the same way; a **shared formula
  becomes ordinary formulas** in the copy (the group of the source stays as it is); an array formula wholly inside the
  source rows is copied with its range, one that crosses the edge is refused; the cached value of a copied formula is
  the source's until the calculation below replaces it;
- a **source row the sheet does not hold** makes an empty target row (no `row` element). In overwrite mode with
  `contents` the target rows are replaced whole: the cells the source row does not write are emptied, and a shared
  formula group that had a cell there is written as ordinary formulas first.

**Formats only (`contents: false`).** With `insert` the new rows hold the formats and no value (as above). **Written
over rows (`insert: false`) it is Excel's Paste Formats: nothing is replaced.** The target cells keep their values and
formulas (a shared group stays as it is) and take the style of the source cell in their column; the row takes the
height, style, outline level and the other formatting attributes of the source row (a source row the sheet does not
hold, or has no such attribute, leaves it none), and **whether the row shows, and what the model does not know in it,
stay**. A source cell the target has none for makes an empty cell with its style; a target cell the source has none
for takes the style an absent cell gives there (the source row's style, else its column's) and an empty one goes.
Nothing is overwritten, so the refusals for an array formula, a data table or a table header in the target rows do not
apply; a merge, a pivot table and the rules below do.

**Merged ranges.** A merge wholly inside the source rows is copied, moved. A merge that crosses the edge of the source
rows is refused, naming it. In overwrite mode a merge wholly inside the target rows is dropped with the cells it
merged; a merge that crosses the edge of the target rows is refused (so is one `insert` stretched over the new rows).
Merges are copied with `contents: false` too: they are part of how a cell looks.

**Data validations and conditional formats**, those of the sheet's own lists and those of its extension list (`x14`,
`xm:sqref`): the target rows take what covers the source rows, and nothing else.

- The cells of a rule's `sqref` that lie in the source rows are translated by the distance and **added to the same
  rule's `sqref`**; the cells it had in the target rows are first cut out (a rule that stretched over rows `insert`
  made, or over rows an overwrite replaces, does not cover them unless it covered the source). Areas that touch merge
  into one rectangle when they form one (`B5:B9` and `B10:B14` give `B5:B14`), else they are listed, **sorted by row,
  then column, when the copy would come last** (a copy above a rule is its first area). **No new rule and no priority
  change**; a rule left with no cell goes, and a rule neither side touches is not read again.
- The formulas of a rule are relative to the top-left cell of its areas, as `insert_rows` reads them: when the copy
  puts the new top-left cell elsewhere (a copy above), the formulas shift by that distance so that every cell keeps
  its own test. When one of the areas starts at that corner (every rule a block copy makes from a rule of one area or
  of areas in the same columns), the sort puts it first, so that the render and `add_conditional_format`, which read
  the corner from the first area, agree with `insert_rows`. Areas none of which starts at the corner (`D1` and `B5`)
  are read differently by the two, before and after this change ([#853](https://github.com/oxoffice-dev/oxoffice/issues/853)). The formulas include the `xm:f` of an extension's `x14:formula1` and
  `formula2`. A formula that cannot be read refuses the call.
- They are copied with `contents: false` too (the brief says formats; a validation rides along as in Excel's Copy).

**Not copied** (the docstrings say so): notes and threads, hyperlinks, pictures, shapes, charts and sparklines; in
overwrite mode the notes and links of the cells overwritten stay where they are. A **table is not duplicated**: its
cells copy as plain cells (structured references in a formula stay as they are), a copy inserted inside a table grows
it as `insert_rows` does, a copy inserted above or below leaves it alone.

**Refused** (a plain message, nothing changed): source rows that hold a data table or an array formula that crosses
their edge, source rows (or, overwriting, target rows) that meet a pivot table, target rows that would overwrite the
header of a table, an array formula or a data table the target rows cut (these three not when only formats are
written over them), source rows the insertion would push off the sheet, a merge as above, every refusal `insert_rows`
has, a formula or a rule formula that cannot be read, a sheet that is not a worksheet.

**All or nothing.** The insertion and the copy are one plan: the sheet is read after the insertion as the plan leaves
it, every refusal comes out of that pass, and one commit writes everything. **With `contents`, the copied formulas and
what reads them are calculated as any edit's are** (the calculation graph is read again, as after `insert_rows`).

### Not decided by Excel's answers

The semantics above are Excel's documented behaviour and the brief's; none was checked against an Excel answer (the
oracle kits of `tools/excel-oracle` need Excel for Mac). Open until then: whether Excel keeps a rule's rows above an
inserted copy out of the rule as the cut above does, and how it anchors a relative formula of a rule of several areas
(the crate's two readers differ: `insert_rows` takes the top-left of the areas together, the render the first area's;
the areas a copy writes put the same cell first, so that both read the same).

## Plan

One pull request.

1. `ConditionalFormatOptions` and `add_conditional_format_with`; the CLI edit map key and Python keyword; the border
   of a rule's format read back (a row of the conditional format table proves read equals written).
2. `grid_ops::copy_rows`: `change_grid` is split into the plan of the change and its end (calculation, commit), so
   that the copy plans on the plan of the insertion; the copy reads the sheet as the plan leaves it, builds the target
   rows from the source rows (cells, formulas through `move_references`, shared groups dissolved where needed), and
   rewrites the merges, the validations, the conditional formats and the dimension through the sheet's edits.
3. CLI command `copy-rows` and edit map entry, Python `copy_rows` and its stub, the README and docs where
   `insert_rows` is described.

Checks: one table of outcomes for `copy_rows` in the facade tests (insert above, below and between; overwrite;
relative, absolute and shared formulas; heights, styles and outline; merges; validation and conditional format
`sqref`; the refusals), one for `stop_if_true`; the CLI map and command in the crate tests the others use; the Python
tests for the argument forms, the error mapping and the issue's block (header, details with a validation and two
rules, a total).

## Links

[#846](https://github.com/oxoffice-dev/oxoffice/issues/846); earlier: [rows and columns inserted and deleted, sort
(#724)](2026-11-28-xlsx-compute-restructure.md), [put style parts back to their default, and copy a cell's
style](2026-11-29-xlsx-style-reset-and-copy.md).
