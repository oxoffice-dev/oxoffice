---
date: 2026-11-29
status: accepted
scope: xlsx
---

# Workbooks: list the cells that carry a style and no value

## Context

A script that restyles "every cell of the table" cannot reach the empty bordered ones of a body waiting for data:
`cells()` and the CLI `xlsx cells` list the cells with a value or a formula, and `used_range` is the range of those
([#801](https://github.com/oxoffice-dev/oxoffice/issues/801)). Excel's `UsedRange` and openpyxl's `dimensions`
include a cell that only has a format. The only way left is `cell(...)` on every coordinate of a rectangle chosen by
hand, whose bounds are unknown.

## Decision

A cell with a style of its own is a cell the sheet writes (`<c>`) with a style record other than 0 (`s`), whatever it
holds. A cell the sheet does not write is never listed, even under a styled row or column.

| Surface | Lists the styled cells | Range that holds them |
| --- | --- | --- |
| Rust (`oxoffice-xlsx`) | `Worksheet::cells_including_styled(range)`; `cells(range)` is unchanged | `Worksheet::used_range_including_styled()`, `range_including_styled(range)` |
| CLI | `xlsx cells FILE RANGE --styled` (text and `--json`) | `xlsx inspect --json`: `used_range_including_styled` next to `used_range` |
| Python | `ws.cells(range, include_styled=False)` | `ws.used_range_including_styled` |

Rules:

- The option is off by default, so no caller changes. The cells listed are those of `cells()` plus the styled ones,
  row by row; a styled cell with a value is listed once.
- `used_range` keeps its meaning, the smallest range of the cells with a value or a formula. The second reading is
  next to it, not in its place: `used_range_including_styled` is the smallest range of the cells with a value, a
  formula or a style of its own. Nothing is read from `dimension`.
- Who reads `used_range` today, and what stays as it is: `text`, `to_csv`, `to_markdown`, `diff` and the formula list
  of `calc` (values, so a bordered empty body does not widen a CSV or a diff); whole rows and columns
  (`A:C`, `2:5`) of `values`, `cells` and `range`, clipped to it. With `include_styled` a whole column or row is
  clipped to the second reading instead, or `cells("A:B", include_styled=True)` would miss the empty body below the
  last value. The render has its own extent (it already counts a fill or a border it draws); autofit, filter and sort
  take their ranges from their arguments or tables.
- The second reading is read at each call, not stored: no cache to keep in step with the edits.
- A style on a whole row (`<row s customFormat>`) or column (`<col style>`) is the style of rows and columns, not of
  cells. It is not exploded into cells and not in either range. It shows where it did already: `row_dimensions`
  and `column_dimensions` (`style` is the record, `grid --json` for the CLI). A script styling "every written cell"
  lists the cells with `include_styled` and the styled rows and columns with the dimensions.

Not decided here: whether Excel's `UsedRange` takes in a whole formatted row or column (the rule above follows what
the file stores); no Excel check was made.

## Plan

One pull request, the facade, the CLI and Python together. Checks: a table of ranges against the cells listed with
and without the option, whole references included; the used range before and after a clear of formats; a styled row
and a styled column that write no cell; one CLI and one Python smoke test.

## Links

- Issue [#801](https://github.com/oxoffice-dev/oxoffice/issues/801).
- [Workbooks: open and save without loss, read and edit cells, a new workbook](2026-11-27-xlsx-open-read-edit.md).
