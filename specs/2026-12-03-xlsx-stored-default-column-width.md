---
date: 2026-12-03
status: accepted
scope: xlsx, cli, python
---

# The default column width as the sheet stores it

## Context

`SheetFormat::default_column_width` gives the sheet's default width in
characters, converted as `ColumnDimension::width` is: a Mac
`defaultColWidth="8.83203125"` reads `8.14`, and a sheet that writes none
reads Excel's `8.43`, the same as one that writes it (#899). A tool that checks
or copies the form of a sheet needs the stored value, and whether it is
there, as `ColumnDimension::stored_width` gives it for a `col`. Today it
reads the sheet's XML for it.

## Decision

- Add `SheetFormat::stored_default_column_width: Option<f64>`: the
  `defaultColWidth` exactly as written, `None` when `sheetFormatPr` writes
  none, when there is no `sheetFormatPr`, or when the sheet holds no cells
  (as the other fields take the defaults of a new sheet).
- `default_column_width` is unchanged.
- The CLI `grid --json` sheet `format` gains `stored_default_column_width`
  (`null` when absent); Python gets `SheetFormat.stored_default_column_width`
  (`float | None`). The text output of `grid` is unchanged.
- Read only: `set_default_column_width` keeps writing in characters.

## Compatibility

`SheetFormat` is not `#[non_exhaustive]`: a caller that builds one with a
struct literal must add the field. Nothing in the workspace outside the
crate does.

## Plan

One pull request, #901: the field in Rust, `grid --json` and Python, one
Rust test (stored, `sheetFormatPr` without it, no `sheetFormatPr`) and one
Python assertion pair.

## Links

- Issue #899, pull request #901.
- `ColumnDimension::stored_width`, the same reading for a `col`.
