---
date: 2026-11-29
status: accepted
scope: xlsx
---

# Workbooks: the render lays pages out as Excel for Windows, the Mac as an option

## Context

The render models Excel for Mac only (`2026-11-28-xlsx-render.md`, D1): a pixel is a point, the digit of Calibri 11
is 6 of them, a stored row height is drawn at 0.7 of its 96 dpi pixels. It is the one model the oracle (the PDFs
Excel for Mac exported) can check, so it was the only one. Most files are made on Windows, where the page is another
size: the 22.66-wide column that the Mac prints at 136 pt is 122 pt there. Issue #774 shows it on `09_render_column_widths`:
the stored widths 9.140625, 20.71, 37.14 and 12 are 64, 145, 260 and 84 pixels in Excel for Windows (and in
ECMA-376 18.3.1.13 at a 7-pixel digit) and the render drew them 55, 125, 222 and 72 points wide. A sheet cut into pages
by the Mac's widths gives a page count that is not the one a user of Windows sees, and LibreOffice's is closer to the
Windows one (about 5 % wider than the formula).

## Decision

**Excel for Windows is the default, Excel for Mac stays an option.** One value, the page model (`PageModel`,
`Windows` or `Mac`), decides every constant that tells the two apart. It lives in `oxoffice-xlsx-layout/src/model.rs`;
the geometry, the metrics and the fit ask it, and nothing else in the render says Mac or Windows.

| | Windows (default) | Mac |
| --- | --- | --- |
| A pixel | 0.75 point | 1 point |
| The digit (MDW) | the widest digit of the face at the size, at 96 dpi, in whole pixels (Calibri 11 and Arial 10: 7); no table | the measured table (`metrics/measured.tsv`, Calibri 11: 6), else the face rounded to whole points, with a diagnostic |
| A glyph advance of a text | the face's at the size, rounded to a whole pixel | rounded to a whole point |
| A column | `trunc(((256 w + trunc(128 / MDW)) / 256) MDW)` pixels, at 0.75 point each: 9.140625, 20.71, 37.14 and 12 are 64, 145, 260 and 84 pixels | the same formula at MDW 6, a point a pixel |
| A column the sheet does not size | `defaultColWidth`, else `baseColWidth` (8) digits and 5 pixels, rounded up to a multiple of 8 pixels: 64 pixels, the 8.43 of a new sheet | `trunc(base MDW + 5)` points |
| A row with `customHeight` | the points as written | `floor(round(h 4/3) 0.7)` |
| A row fitted to its text | `(round(line 4/3) + 2)` pixels at 0.75 point, `line` the ascent, descent and gap of the face: Calibri 11 is 20 pixels, 15 points; Calibri 14 is 25, 18.75 | the measured table, else `floor((round(line 4/3) + 2) 0.7)`; Calibri 11 is 14 |
| Wrapped lines | the sum of the lines (15, 30, 45) | the sum and one point for each line after the first (14, 29, 44) |
| The tallest row | 409.5 | `floor(round(409.5 4/3) 0.7)`, 382 |
| Autofit | the same measures, written as pixels of the 7-pixel digit and heights as drawn | the same measures, written as the Windows file form (`ht` the pixels that draw as many points) |

**What is the same in both**, because nothing says that Windows moves it: the insets of a text (3 points before, 2
after, so a fitted column is 5 points of padding), the thickness of a line and the pixel of a gridline (1 point), the
size of the printed headings (`6 d + 11`, proposed on the Mac, Q30) and the margins in whole points. They are written in
the layout's code as points; a Windows oracle that shows a difference moves them into the model.

**The option.** One render option, `excel`: `"windows"` (default) or `"mac"`.

| Rust (`oxoffice-xlsx`) | CLI | Python |
| --- | --- | --- |
| `RenderOptions::with_excel(PageModel)` | `--excel windows\|mac` on `xlsx convert -t pdf` and `xlsx render` | `excel=` on `to_pdf`, `to_pdf_with_diagnostics`, `page_count`, `render_page_to_png`, `render_pages`, `render_pages_with_diagnostics`, `render_all_pages` |
| `AutofitOptions { excel, .. }`, `autofit_rows(rows, excel)` | `--excel` of `xlsx columns FILE COLS autofit` and `xlsx rows FILE ROWS autofit`; `"excel"` in an `edit` entry that autofits | `autofit_columns(.., excel=)`, `autofit_rows(.., excel=)` |

An unknown name is refused with the two that exist. The layout crate takes it as `WorkbookInput::model`.

**Tests.** The corpus checks that read the render against the Excel-for-Mac PDFs, the render baselines and the known
entries run with `PageModel::Mac`, so they keep their meaning and do not move. The layout crate's unit tables are the
Mac's too (`tests::mac_workbook`, `Metrics::with_model`). The Windows model is covered by tables of its own: the four
widths of #774, the default column and the rows of Calibri 11 and 14 (`model.rs`, `metrics.rs`), and one render of a
wide sheet cut into the pages of each model, the count beside LibreOffice's (`tests/xlsx/render.rs`).

## Plan

One pull request: the model module and its plumbing (metrics, geometry, glyph advances, fit), the option on the
facade, the CLI and Python, the docs, the tests above.

## Learnings

- The default column of a sheet with no width is 64 pixels on Windows (`grid.rs` already rounded `baseColWidth` up to
  8 pixels for what it writes), 53 points on the Mac: the rule of `default_column_width` is the Windows one.
- The Mac's rows are the one place the model changes how a text is counted: a wrapped line adds a point after the
  first on the Mac (14, 29, 44, 59), nothing on Windows (15, 30, 45, 60).
- `edit` entries `{"rows": "1:3", "autofit": true}` reached an `unreachable!`: the operation was built and never
  applied. Fixed in the same pull request, with the option.
- Autofit measures the text with the bundled face, like the render, so a width it writes is a few pixels wider than
  Excel's own for the same text (20 zeros: 147 pixels, Excel 145): the text fits, never the other way round.

## Open

Not measured, for the Windows oracle:

- the print scale of a pixel: 0.75 point is the decision, but LibreOffice 26.2.7.3 draws the four widths of #774 (stored
  9.140625, 20.71, 37.14 and 12, thin borders, read on a 288 dpi raster) at 57.5, 130.5, 234 and 75.5 points, 0.90 point a
  pixel of the formula, where the Windows model gives 0.75 and the Mac model 0.857 (55, 124, 223 and 72 points); 42
  columns of 6 characters are 4 pages in LibreOffice and on the Mac, 3 here. The default column of Excel for Windows is
  said to print 0.71 inch, 51 points, which is 0.8 point a pixel;
- the text insets, the line widths and the pixel of a gridline (kept in points), and the printed headings;
- the digit of a font other than Calibri 11 and Arial 10 (the face's advance at 96 dpi in whole pixels, which Excel hints).

Excel for Windows is not on the box that wrote this: the Windows rules are the formula of the format and the rows Excel
writes.

## Links

- Issue #774; `2026-11-28-xlsx-render.md` (D1, F1, the rows of piece 2).
- `crates/oxoffice-xlsx-layout/src/model.rs`.
