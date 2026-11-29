---
date: 2026-11-28
status: draft
scope: xlsx
---

# Workbooks: render to PDF and PNG

## Context

[#725](https://github.com/oxoffice-dev/oxoffice/issues/725) renders a workbook to PDF and PNG as Word and PowerPoint
already are, with the same promise: a file renders the same on every machine. The first set
([#365](https://github.com/oxoffice-dev/oxoffice/issues/365), [its spec](2026-11-27-xlsx-open-read-edit.md)) built the
blocks: displayed text and colours (`oxoffice-numfmt`), the resolved style, the typed `PageSetup`, a workbook that
opens and saves without loss. Its section 10 left `SheetGeometry` to the render. The issue lists seven pieces, one
pull request each; this spec is piece 1 and decides pieces 2 to 7.

What was read for it:

- **The docx and pptx render path.** Facade -> layout crate -> `oxoffice-layout` output (`LayoutResult`: `PageFrame`s
  of `PositionedElement`s, fonts, outlines, diagnostics) -> `oxoffice-pdf` (PDF, or PNG through tiny-skia). The
  fonts are the bundled ones (Carlito for Calibri, Caladea, Liberation, Noto subsets), so the bytes are the same on
  Linux, macOS and Windows. The CLI has `convert --to pdf|png|jpeg|tiff` and `render` (images), Python `to_pdf`,
  `render_page_to_png`, `render_all_pages`, `*_with_diagnostics`.
- **The render tests.** Layer A of [the render fidelity spec](2026-11-21-render-fidelity.md) is in: the `render`
  modules of the docx and pptx test binaries read every corpus file, check invariants on the PDF and the page images,
  and compare hashes with `tests/render/baseline/<producer>/<file>.json`; `tests/render/known.toml` lists what
  fails today; `OXOFFICE_RENDER=subset|full|off` and `OXOFFICE_RENDER_UPDATE="<reason>"`; the shared code is
  `oxoffice-render-test`. Layer B (references from Word and PowerPoint, a scorer) never landed.
- **The xlsx blocks.** `oxoffice-xlsx` has `grid.rs` (column widths stored as Excel stores them, the default width,
  `MAX_DIGIT_WIDTH = 7.0` hard-coded), `page_setup.rs` (`PageSetup`: margins, paper, orientation, scale, fit, order,
  centring, headings, gridlines, the six header/footer strings with their flags, breaks, print area and titles as
  text), `style.rs` (`ResolvedStyle`), `oxoffice-numfmt` (`Formatted`: text, colour, `*x` fill, `_x` spaces,
  overflow). There is no typed read of drawings (`xdr:` anchors), conditional formats, `dxfs`, table styles or
  hyperlinks yet, and no `SheetGeometry`. `oxoffice-chart::render_chart` draws a chart from its cached values into a
  `Rect`.
- **The Excel references.** The Mac exported the 22 workbooks of `tests/corpus/files` with Excel's own "save as PDF"
  (Excel for Mac 16.115, macOS 27.2.1, en-US, whole workbook, each file's own page setup; branch
  `oracle/xlsx-render-pdf`, `oracle-staging/xlsx-pdf/<producer>/<name>.pdf`, 1.6 MB for the 22). Pages: authored
  budget 4, dates1904 1, multi 7, review 2, stream 2; excel the same plus strict 2 and threads 2; google budget 3,
  dates1904 1, multi 5, review 2, threads 2; libreoffice budget 4, dates1904 1, multi 7, review 2, stream 2.

**What the 22 references already say** (measured for this spec by reading them; each is a fact the rules below
use, and each piece checks it again against the PDF):

| # | Fact | Read from |
| --- | --- | --- |
| F1 | **On the Mac a pixel is a point, not 0.75 point.** Column widths follow ECMA-376's formula with a 6-pixel digit for Calibri 11: `excel/review` (cols A, B 22.6640625; C 12.6640625; D 10.6640625; E-G 14.6640625) has its columns at x = 50, 186, 322, 398, 462, 550, 5 columns on page 1 (500 pt) and F, G on page 2. A Windows Excel (7-pixel digit, 96 dpi) gives 163 pixels = 122 pt for the 22.66 columns, the Mac 136 pt: a sheet paginates differently on the two. See "To confirm", D1 | `excel/review.pdf`, text starts and rule ends |
| F2 | A workbook saved by Windows (`authored/budget`, A = 24.7109375, B-F = 14.7109375) and the Mac's own copy of it (24.6640625, 14.6640625) export **the same page**, every rule at the same x and y: the Mac turns a width into whole pixels, so a width is a pixel count in its first digits | `authored/budget.pdf` = `excel/budget.pdf` |
| F3 | Text starts 3 pt inside its cell (x = 53 in a column that starts at 50) | `excel/review.pdf` |
| F4 | A row without `ht` is 14 pt tall for Calibri 11, though the sheet says `defaultRowHeight="15"` without `customHeight`: Excel measures the font, it does not read the default | `excel/review.pdf`: text tops 70.96, 84.96... |
| F5 | A thin border is a filled rectangle 1 pt thick whose top (bottom border) or left (right border) edge is the row or column boundary: the pixel a column or row owns holds its gridline. The header's bottom border spans 501 pt over five 100-pt columns, 500 pt + 1 | `excel/review.pdf` |
| F6 | The left margin of 0.7 inch starts at x = 50 (50.4 rounded to whole points); 0.75 inch is 54 | `excel/review.pdf` |
| F7 | A file without `paperSize` is Letter (612 x 792). The export's PDF pages of a workbook with several paper sizes are all the first sheet's (`libreoffice/budget` declares Letter on two sheets and they came out A4): the Mac's own note calls it inferred and untested, so it is Q27, not a rule | the README of the branch |
| F8 | A number too wide for its cell is `#` repeated to fill it (9 of them in 45.5 pt, `google/multi` Q1 Forecast) | `google/multi.pdf` |
| F9 | Excel recalculates on open: `libreoffice/multi` Values!B5, B7 cache `#NAME?`, `#VALUE!` and print `#REF!`, `#NUM!`; `google/multi` Values!B8 caches `#ERROR!` and prints `#NULL!`, "Units, largest first" prints `#NAME?` (`_xlws.SORT` stored without `_xlfn.`); `stream` is volatile (`TODAY()`, `RAND()`). Our render draws cached values, so these cells are listed and left out of the comparison (see "References") | the README of the branch |
| F10 | A row's height stops at the maximum, 409.5 pt (ECMA; the Mac's note says about 409): the long text cell of `multi` prints up to paragraph 7 of 10 | the README of the branch |
| F11 | Hidden sheets, hidden columns and filtered rows do not print | the README of the branch |
| F12 | `sheetFormatPr customHeight="1"` does not stop Excel fitting the rows that have no `ht`. `google/multi` (Google's copy of `multi`: `customHeight="1"` `defaultRowHeight="15.0"` on every sheet, no `ht` on the 14 pt title of Summary or on the wrapped `Values!B13`) exports as `excel/multi` and `authored/multi` do: the title row is as tall as theirs (the header row starts at y = 85.5 in all three) and the wrapped cell takes the room of its text (5 pages, not 4); on `google/budget` page 2 every word sits where the fitted rows put it, 3 points off when the rows keep the default | `google/multi.pdf`, `google/budget.pdf` |

## Decision

### Shape

**One new crate, `oxoffice-xlsx-layout`**, in the SpreadsheetML family, built the way the other two families are:

```
oxoffice-xlsx-layout   depends on oxoffice-xlsx-oxml (the plain data types), oxoffice-layout, oxoffice-pdf,
                       oxoffice-numfmt, oxoffice-chart, oxoffice-drawing, oxoffice-media
oxoffice-xlsx          gains a `render` feature (on by default, off for a build that must not carry the render, as
                       `oxoffice-pptx`) that depends on oxoffice-xlsx-layout
oxoffice-xlsx-cli, oxoffice-xlsx-py   call the facade
```

- **The facade holds the Rust surface, as `oxoffice-docx` and `oxoffice-pptx` do** (`Presentation::to_pdf_with_diagnostics`
  and the rest; `Workbook::to_pdf`, `render_page_to_png`... here). They avoid the cycle by passing plain data down:
  `oxoffice-pptx` builds a `RenderInput` and `oxoffice-pptx-render` reads only `oxoffice-pptx-oxml` and that input,
  never the facade. xlsx does the same: **the facade builds a `SheetInput` for each sheet it prints** (the cells of
  the printed ranges, row by row, with their value, number format code, resolved style and rich text runs; the `col`
  and `row` records; merges; the page setup; hyperlinks; drawing and conditional format records; the print range
  names) and `oxoffice-xlsx-layout` reads that and `oxoffice-xlsx-oxml`. Only the cells of the printed ranges are
  copied (cap in Refusals), so a million-row workbook with a small print area costs the area. This is the plain-data
  route the pptx facade uses, not a read trait: a trait would add a second way to read a sheet for no gain.
- **What moves**: the data types the input carries, `ResolvedStyle` and its parts (`Color`, `Font`, `Fill`, `Border`,
  `Alignment`...) and `PageSetup` and its parts, go from `oxoffice-xlsx` to `oxoffice-xlsx-oxml` (the structs, not
  the code that fills them, which stays in the facade; the facade re-exports them at their old paths, so no public
  path changes). A pure move, its own commit at the start of piece 2. It makes set 1's sentence (section 10: the
  facade needs no layout dependency) false in the other direction: the facade gets a `render` feature, like pptx.
- **`SheetGeometry` lives in `oxoffice-xlsx-layout`**, not in the facade (this revises set 1's section 10, which put
  it in the facade because the layout crate was to read the facade): the facade passes records, the layout crate
  measures the digit width and builds the geometry. Nothing in #724 needs it (its row insertion moves anchors by cell
  index). It is built in two phases because a row's height can depend on its text: the columns first (width in
  points, x), then the rows once the wrapped and rotated cells are measured (`Explicit(ht)` or `Auto`), then y. Widths
  and heights are runs of equal size, so a million rows cost their runs; `x(column)`, `y(row)`, `column_at(x)`,
  `row_at(y)` and `anchor_rect` are logarithmic.
- **The typed reads the render adds go to `oxoffice-xlsx-oxml`**: the drawing part (piece 5), conditional formats and
  `dxfs` and table styles (piece 6), hyperlinks (piece 3 only). Set 2's conditional format writer builds on piece 6's
  read model and its row insertion on piece 5's anchors; each side tells the other (the pull request bodies link
  both issues). Rich text runs reach the layout through the input; `Cell::runs()` is not a public API (a corpus file
  shows rich text, none shows a user who needs the read).

**Flow.** `Workbook` -> a `SheetInput` for each selected sheet -> geometry (columns), cell text and row heights, geometry (rows) ->
a **sheet layer**: display items in sheet coordinates (points from the top-left of A1), each with its bounds and the
cell range it belongs to: fills, rules, borders, text, conditional format marks, drawings -> the **paginator** cuts the
print range into pages and places the items of each page (clipped to the page's region, a cell never split) ->
`LayoutResult` (one `PageFrame` per page, fonts, one outline entry per printed sheet, the core title in the
metadata, link annotations for hyperlinks, diagnostics) -> `oxoffice-pdf`. **Piece 2 owns the paginator, the geometry and the item type, and leaves the extension points the later pieces fill**: `SheetItem { bounds, cells, element }` and the one function `clip_to_page(item, region)` are pinned by a test in piece 2; the paginator takes a list of item sources (pieces 3, 5 and 6 each register theirs) and a list of page decorators (piece 4's header, footer, headings and gridlines), so a later piece adds a module and a registration line and does not edit another's code. Piece 4 replaces the simple break rule inside the paginator, behind the same interface. Nothing else is new: charts go through `oxoffice-chart`, fonts through `FontManager`.

**What is drawn.** Worksheets and chartsheets that are visible (F11), in workbook order, as the export of the whole
workbook does. A dialog sheet and a macro sheet are skipped with a diagnostic naming the kind. Values are the cached
values the file holds; a cell that is stale (`Cell::stale`) is drawn as cached and a diagnostic counts them. No
evaluator is needed. Formulas of conditional formats wait for #724 (piece 6, "Waits").

**Refusals** (a plain message with the way out and no limitation id; CLI exit code 1; Python `ValueError`, or the
facade's own error type where it has one; one test row each in piece 2):

| Case | Result |
| --- | --- |
| No printable sheet: every sheet hidden, only dialog or macro sheets, or `--sheet` names only hidden or skipped sheets | Error "no sheet to print: ..." naming each sheet and why; never a PDF with no page |
| `--sheet` names a sheet that does not exist | Error naming the name and the sheets there are |
| A sheet with nothing to print (empty, Q26) among printable ones | As Q26 says Excel does, or skipped with a diagnostic; the export as a whole always has a page |
| Too much to print: more than 10,000,000 cells in the printed ranges, or more than 10,000 pages | Error naming `--sheet` and a print area. The page cap is checked **before layout**, from the printed range: its width and height in points from the `col` and `row` records (no cell read) over the printable page at the scale, a lower bound of the page count; the paginator also stops at the cap while it cuts. The cell cap is checked while the facade builds the input |
| A formula cell with no cached value (openpyxl and other writers leave none) | Calculated on a copy before the render ([values spec](2026-11-29-xlsx-render-values.md)); drawn empty and counted only when the evaluator skips it |
| `--pages` out of range, empty or malformed (`0`, `3-1`, a page past the last) | Error naming the page count, after layout and before any file is written |
| An encrypted workbook | The existing open error, which names `open_encrypted` (Python and Rust) and the password option of the CLI's other commands |
| A chart or picture that cannot be drawn | A placeholder or nothing, and a diagnostic naming it; the render goes on |
| An output file that exists without `--force`, or is the input | The refusals of docx and pptx `convert` |

**Determinism.** Fonts as docx: embedded, caller and bundled, never the system unless asked; Aptos (Excel 365's
default) takes Carlito with the existing diagnostic, and its digit width comes from the measured table, not from the
substitute. `&D` and `&T` in a header or footer print the date of `RenderOptions::date`, by default the workbook's
last-modified date (`docProps/core.xml`), or nothing and a diagnostic when it has none: the render never reads the
clock. `&F` and `&Z` print the file name and folder when the workbook was opened from a path (the CLI sets them),
else nothing and a diagnostic.

### Surfaces: with the grid, not at the end

CLAUDE.md rule 3 says a piece is done when it reaches the facade, the CLI and Python. **Recommendation: the render
surface lands with piece 2, and pieces 3 to 6 improve what it draws.** Reasons: each later piece is then done by the
rule and can be looked at (`oxoffice xlsx convert file.xlsx -t pdf`); the baselines and the oracle checks need an end-to-end
path from the first pull request; and a surface added at the end would leave pieces 2 to 6 untestable by a user.
To make that honest, piece 2 is not "boxes with no text": it also draws the simplest cell text (one line, the
alignment general/left/centre/right, clipped to the cell, no overflow, no wrap) and the simplest paginator (the print
area or used range, each sheet's own paper, orientation and margins, scale 100 %, automatic breaks only, down then
over, no header, footer, titles or gridlines). Piece 3 replaces the text, piece 4 the break rule.

The issue words piece 7 as `oxoffice xlsx render --pdf / --png`. The three families are equals, so xlsx takes the
shape docx and pptx already have:

| | Rust (`oxoffice-xlsx`, feature `render`) | CLI | Python (`Workbook`) |
| --- | --- | --- | --- |
| PDF | `Workbook::to_pdf_with_diagnostics(fonts, &options) -> (bytes, diagnostics)`, `to_pdf` | `oxoffice xlsx convert FILE -t pdf [-o OUT] [--force]` | `to_pdf(*, sheets, fonts, font_dir, font_dirs, bundled_fonts_only, system_fonts, date)`, `to_pdf_with_diagnostics` |
| Images | `Workbook::render_page_to_png`, `render_all_pages`, `render_pages` | `convert -t png\|jpeg\|tiff` (all pages, one file each) and `render FILE -o DIR [--pages 1,3-5] [--dpi 150] [--format png\|jpeg\|tiff]` | `render_page_to_png(page, dpi)`, `render_all_pages(dpi)`, `render_pages(pages, dpi)`, `*_with_diagnostics`, `page_count` |
| Selection | `RenderOptions::sheets` (names or numbers) | `--sheet S` (repeatable, a name or a number from 1, as `text`) | `sheets=[...]` |
| Fonts | `RenderOptions` as docx (`with_bundled_fonts_only`, `with_system_fonts`) | `--font-dir`, `--bundled-fonts-only`, `--system-fonts` | `fonts`, `font_dir`, `font_dirs`, `bundled_fonts_only`, `system_fonts` |
| Clock and name (piece 4) | `RenderOptions::date`, `file_name` | `--date ISO` (the file name is the input's) | `date=` |
| Output (`--json`: piece 7) | diagnostics as a list | `--json` writes the files written, schema 1, as docx | `*_with_diagnostics` |

Piece 2 ships everything in the table except the clock row (piece 4) and `--json` (piece 7). Piece 7 is what is left: `--json`, the docs, the README row, the
scaling checks, the skill text, and the conditional formats that wait for the evaluator.

### References, baselines and the oracle checks

**Where the Excel PDFs live.** `tests/render/references/excel/<producer>/<name>.pdf`, copied from the Mac's branch
by a `test(corpus)` pull request, with `tests/render/references.toml`: for each PDF the SHA-256 of its source
workbook (a reference whose source changed shows as stale), the Excel version and build, the export route, the
date, and the lists described below. Budget 3 MB for `references/` (1.6 MB today), checked by the budget test of
`oxoffice-render-test`, which already counts `tests/render/`. Excel Windows exports, if they come, take
`references/excel-windows/`.

**Baselines (layer A for xlsx).** The `render` module lives in `crates/oxoffice-xlsx/tests/xlsx/render.rs`, as docx's and pptx's do, table-driven from `tests/corpus/manifest.toml`, run by the same
`cargo test --profile ci` step and shaped by the same `OXOFFICE_RENDER` and `OXOFFICE_RENDER_UPDATE` variables as docx
and pptx. One baseline file per corpus workbook at `tests/render/baseline/<producer>/<name>.xlsx.json` (pages, pixel
hash and PDF hashes per page), so two pull requests that change different files never touch the same file. Update:
`OXOFFICE_RENDER_UPDATE="<reason>" cargo test --profile ci -p oxoffice-xlsx --test xlsx render`.
Because each piece changes how the same files render, **merges are serialised** and a pull request that follows
another regenerates its baselines after rebasing (they are hashes: no text merge). The corpus is 22 files plus the 8
workbooks below: about 4 s of layout for the subset, far under the 2-minute limit. The corpus has no `long-*` xlsx.

**Invariants** (the docx and pptx ones that apply, read from the PDF and the pixels): the PDF opens and has as many
pages as images; page sizes are the paper of the sheet; every displayed text of a cell the render draws is
drawn on a page of its sheet (through the ToUnicode maps, `####` and clipped overflow excepted, listed); no glyph
crosses the page edge; no empty-box glyph; every picture and chart anchored in the print range is drawn once;
no diagnostic that says content was dropped. Not used: overlap (overflow text and rotated text legitimately
overlap) and the table-rule check. The xlsx known entries live in `tests/render/known-xlsx.toml`, one commented block
per piece (grid, text, pages, drawings, formats), so two pieces never edit the same lines; `known.toml` stays docx's and
pptx's. An entry is strict and names a file with its extension.

**Oracle checks (new, in the same tests, no nightly needed).** For each corpus workbook with a reference, the
PDF of our render is compared with Excel's by `oxoffice-render-test` (`compare_to_reference`), page by page:

1. the page count equal and, for a workbook with one paper size, every page size (a workbook that declares several is compared on orientation only until Q27 says what Excel does: `libreoffice/budget`);
2. the words of each page equal as a multiset (the text of a cell Excel prints differently is excluded, below);
3. **the grid**: the sorted distinct x of the vertical rules and fills and y of the horizontal ones of a page match
   within 0.5 pt (a border is a filled rectangle in the reference, F5: the check reads fills and strokes, not
   glyphs; it is what makes widths, heights, merges, breaks and scale checkable without comparing glyph shapes);
4. each matched word starts within 1 pt in x and 1 pt in y of Excel's (the median must be under 0.5 pt);
5. the pictures and charts: bounding boxes within 1 pt.

A file or page that fails a check today is a known entry with its issue number (strict, as for docx and pptx): a
check that starts to pass fails the test until the entry goes. **No check moves to the known list without an issue**,
and each piece's body states the (file, page) set that must pass its checks, a floor the review reads: piece 2 must pass
the page check (1) and the grid check (3) on `dates1904`, `review`, `stream`, `strict` and `threads` in every producer's
copy (Calibri 11, 100 %, no fit; none of them used to build the metrics tables) and on the sheets of `budget` and
`multi` it can, listing the others with issues; `render-grid*` are not counted in that floor. The thresholds are the starting values; the first
piece that runs them (2) says in its body what the corpus measured, and they may move with the acceptance of that
pull request. Glyph shapes are not compared (Calibri against Carlito, Cambria against Caladea are metric-compatible;
Excel's fallbacks MS Gothic, MS Mincho and Malgun Gothic against Noto are not, so CJK words are compared by
page, not by position).

**What the comparison leaves out, written in `references.toml` by hand** (F9): `recalculated = [{ sheet, cells,
printed, cached }]` for the cells Excel prints from its own calculation (`libreoffice/multi` Values!B5 and B7,
`google/multi` Values!B8 and the SORT cell, and the like found by the first run), compared as present but not by
text; `volatile = true` for `stream`, whose `TODAY()` and `RAND()` cells are excluded the same way. A file that
prints a different page count because of such a cell is a finding, not an exclusion. Header and footer text from
`&D` and `&T` is excluded from the comparison (Excel prints the export time), and our `&D` is fixed by
`RenderOptions::date`.

**Extra hand-made workbooks: yes.** The 22 corpus files cover widths, row heights, merges, hidden columns and rows, a
fit-to-page sheet with a centred layout, a header and footer with `&P`/`&N`, a picture, a chart, a data bar, a
colour scale, a table, rich text, CJK, RTL, `####`, hyperlinks. They do not cover: another default font (only Calibri 11),
the 13 border styles and conflicting shared edges, fill patterns and gradients, overflow in each alignment next
to each kind of neighbour, shrink to fit, rotation, wrap with automatic row height, manual breaks, print titles,
several print areas, `overThenDown`, scale, other fit shapes, other paper sizes, the header and footer codes, drawing
anchors of the three kinds, a chartsheet, the other conditional formats, icon sets and table styles. Eight
workbooks, written by XlsxWriter in `tests/corpus/generate/xlsx_render.py` (one source of truth, deterministic as the
others), added to `authored/` and the manifest, exported once by the Mac:

| File | Piece | One sheet per rule |
| --- | --- | --- |
| `render-grid.xlsx` | 2 | widths from 0.7 to 255; heights (`ht`, `customHeight`, none, hidden, 409.5); the 13 border styles on 4 sides and diagonals; shared edges that disagree; merged cells with borders; solid, pattern and gradient fills; styled rows and columns; hidden rows and columns |
| `render-grid-arial.xlsx`, `render-grid-aptos.xlsx` | 2 | the same default widths and heights with Arial 10 and Aptos Narrow 11 as the Normal font (it is global to a workbook) |
| `render-text.xlsx` | 3 | alignment x vertical x indent x wrap; overflow against each neighbour; numbers, dates, General in narrow columns and `####`; shrink; rotation; rich text; hyperlinks; RTL |
| `render-pages.xlsx` | 4 | one sheet per rule: automatic breaks, row and column breaks, titles (rows, columns, both, in the middle), areas (one, several), fit shapes, scales, order, centring, paper sizes, first page number |
| `render-headers.xlsx` | 4 | every `&` code, fonts, sizes and colours, odd/even and first page, `scaleWithDoc`, `alignWithMargins` |
| `render-anchors.xlsx` | 5 | pictures and charts with two-cell, one-cell and absolute anchors, over hidden rows, cropped, rotated, split by a page; `fPrintsWithSheet="0"`; a chartsheet |
| `render-formats.xlsx` | 6 | each rule type, each `dxf` part, priorities, colour scales, data bars, every icon set, and one table per built-in table style |

These workbooks are written by `xlsx_render.py` before piece 2 starts so that the Mac exports them in one session
(a `test(corpus)` pull request "1b"); a piece that needs one more makes it in its own pull request and waits for
its export.

### Rules, piece by piece

Source column: **ECMA** is ISO/IEC 29500 Part 1 (ECMA-376) read in this spec, **F#** a corpus fact above, **Q#** a
question for the oracle (below): the rule is a placeholder until the answer, and the answer is written into the pull
request and this spec's Learnings. Nothing marked Q# is implemented by guessing. Units: 1 pixel = 1 pt on the model
of F1.

#### Piece 2: the grid

| Rule | Source |
| --- | --- |
| **The Normal font** is the font of the cell style `Normal` (`cellStyles` builtin id 0, its `xfId` record's font), else font 0; absent: Calibri 11 | ECMA 18.8.7, 18.8.8 |
| **The digit width** `MDW` is a whole number of pixels: the table holds only the (font, size) pairs a workbook of the corpus or a Q2 probe measured (Calibri 11, Arial 10, Aptos Narrow 11 and the Q2 probes), every other pair takes the advance of the widest digit of the bundled face at the size, rounded, with a diagnostic naming the font and size; Calibri 11 is 6 | F1, Q2 |
| **A column's pixels** from its stored `width` w: `trunc(((256*w + trunc(128/MDW))/256)*MDW)`; points = pixels (F1) | ECMA 18.3.1.13, F1 |
| **Which width**: the `col` span that holds the column, else `defaultColWidth`, else `baseColWidth` (8 when absent) characters with the padding; `grid.rs`'s `default_column_width` (which assumes 7) is replaced by the MDW rule; a width of 0 or `hidden="1"` is no column | ECMA 18.3.1.13, 18.3.1.81; Q1 for the unstated default |
| **A row's height**: `ht` when the row has one; else the **measured line height of the largest font among its cells (and the row's own style)**, not `defaultRowHeight` (F4): table by font and size for the pairs measured (the same rule as the digit width), else the font's ascent + descent rounded as the measured pairs fit, with a diagnostic; `customHeight` on a row decides whether `ht` is kept or the row is fitted again (a stored `ht` without it is not used, Q3) and whether a later edit autofits it. On `sheetFormatPr`, `customHeight="1"` (Google Sheets writes it on every sheet) says only that `defaultRowHeight` is the sheet's own: it is the height of a row that holds nothing, and a row with text and no `ht` is fitted as on any sheet (F12). An `ht` with `customHeight` smaller than the text is kept and the text clipped; 409.5 is the maximum (F10). `zeroHeight="1"` hides the rows the file does not list; `hidden="1"` is no row | F4, F10, F12, ECMA 18.3.1.73, 18.3.1.81; Q3 (stored `ht` without `customHeight` that is smaller than needed; line height by font) |
| **Merges**: the fill is the first cell's over the whole range; the other cells draw no content; borders: proposed, oracle Q6 (the edge cells' own borders per side, or the first cell's); overlapping merges keep the first (Excel repairs the file) with a diagnostic | ECMA 18.3.1.55; Q6 |
| **Fills**: `solid` uses `fgColor`; `none` draws nothing; the 17 patterns and the two gradients (`linear` with degree, `path`) as the PDF of `render-grid` shows; the dxf quirk (a `solid` fill in a `dxf` uses `bgColor`) is piece 6's | ECMA 18.8.32 (patternFill), 18.8.24; Q8 |
| **Borders**: left, right, top, bottom and the two diagonals, 13 styles with the width, dash pattern and double gap the PDF shows; a side is a rectangle owned by the cell whose boundary it is (F5: it lies in the pixel after the boundary, so a right border and the next column's left border are one pixel apart in the file's model); colour resolved, `auto` is black | F5, Q4 |
| **A shared edge** that two cells style differently (A1's right and B1's left, A1's bottom and A2's top): the rule the Mac applies (heavier wins, then the right or lower cell, or by colour) | Q5 |
| **Row and column styles** (`row/@s` with `customFormat`, `col/@style`) paint the whole row or column inside the print range, and a cell the sheet does not write takes its row's style then its column's, as `Worksheet::cell` already reads | set-1 spec, ECMA 18.3.1.73 |
| **Gridlines** are piece 4's. **Text** is the minimal text of the Surfaces section: one line of the displayed text (`Cell::text` at a wide width), font family, size, bold, italic, colour, underline and strike from the resolved style, 3 pt from the left edge (F3), bottom aligned, clipped to the cell | F3, ECMA 18.8.1 |
| **Order of ink**: fills, rules/borders, text, then pieces 5 and 6's items | Q4 for fill over border |

Piece 2 also adds `SheetGeometry` and the digit-width and line-height tables (generated by a script from the exports
of `render-grid*.xlsx` and the Q2 and Q3 probes, committed with their source PDFs and the script; a table, not a
formula that pretends to be Excel's), one file, `crates/oxoffice-xlsx-layout/src/metrics.rs`. The test that
regenerates the table from its PDFs only proves the script reproducible; **what proves the table is the oracle check
on the 22 corpus files, none of which built it**.

#### Piece 3: cell text

| Rule | Source |
| --- | --- |
| **Horizontal alignment**: `general` is left for text, right for numbers and dates, centred for booleans and errors; `left`, `center`, `right`, `fill` (repeat), `justify`, `distributed`, `centerContinuous`; `indent` is 3 spaces of the Normal font per unit; the text's offsets from the cell edge are 3 pt (F3), indent added | ECMA 18.8.1; Q12 (right and centre offsets, indent width) |
| **Vertical alignment**: bottom (default), centre, top, justify, distributed; the baseline offsets from the row edge by font and row height | ECMA 18.8.1; Q12 |
| **Wrap**: lines break where the Unicode line-break rules allow (`oxoffice-layout`'s `break_into_lines`) inside the cell's width less the padding; an explicit line feed breaks a line whether or not wrap is on; a word wider than the cell is cut at the cell edge | ECMA 18.8.1; Q14 (line feeds without wrap, a long word, the padding at the right edge) |
| **Row autofit**: a row without `ht` takes the height of its tallest cell: wrapped lines times the line height, rotated text, large fonts; capped at 409.5; whatever `customHeight` says of the sheet's default height (F12) | F4, F10, F12; Q3, Q14, Q16 |
| **Overflow** of text into empty neighbours: only for text (not numbers) that is not wrapped, shrunk, rotated, filled, justified or in a merged cell; to the right for general and left alignment, to the left for right alignment, both ways for centred text, across the cells of a `centerContinuous` run; the neighbour must be empty (no value, no formula; a styled empty cell is empty); the overflow stops at the first non-empty neighbour, at the edge of the print range and at the sheet's edge, and is clipped there, not cut by character; what happens at a hidden column, a formula that returns `""`, a cell holding a space, a merged neighbour, a neighbour's fill or border, and a page break | ECMA 18.8.1 (`centerContinuous`); Q13 |
| **Numbers**: the displayed text is formatted for the column's width: General is shortened to fit (fewer decimals, then scientific); any other format that does not fit is `#` repeated to fill the cell (F8); dates and times the same; text never; booleans and errors by Q11. This needs a width-aware entry in `oxoffice-numfmt` (`format_fitting(value, fits)` where `fits` is a closure the layout crate gives, so numfmt stays free of layout code; set 1 left "General narrower than 11 characters" for the render) | F8, Q10, Q11 |
| **Shrink to fit**: the font size is reduced until the text fits the width, by the Mac's steps down to its minimum; ignored when wrap is on (to be confirmed) | Q15 |
| **Rotation**: 1 to 90 degrees counter-clockwise, 91 to 180 clockwise (value minus 90), 255 vertical stacked; the placement by alignment; the row autofit | ECMA 18.8.1; Q16 |
| **Rich text**: each run's font name, size, bold, italic, underline, strike, colour and vertical alignment (super and subscript size and rise); properties a run omits come from the cell's font; read through the input, no public `Cell::runs()` | ECMA 18.4; Q17 |
| **Underline** `single`, `double`, `singleAccounting`, `doubleAccounting`; strike; their position and thickness | Q17 |
| **Number format colour and hints**: `[Red]` and the like through the workbook's indexed palette; `_x` is a space as wide as `x`; `*x` repeats `x` to fill the free width | `oxoffice-numfmt` (`Formatted`); Q18 |
| **Right to left**: a cell's `readingOrder` 2 and Arabic and Hebrew text shaped by `oxoffice-layout`; `general` alignment of RTL text; a sheet with `rightToLeft="1"` mirrors its columns | Q19 |
| **Hyperlinks**: `hyperlinks/hyperlink` with a relationship target is a link annotation over the cell (the merged range for a merged cell); a `location` is an internal link to a destination on the page that holds the cell, or the sheet's first page | Q20 |
| **Print settings that change text** (`errors`, `blackAndWhite`, `draft`, `showZeros`): deferred, no corpus file sets one; ignored with a diagnostic, one follow-up issue when piece 3 lands | Q21 |

#### Piece 4: pages

| Rule | Source |
| --- | --- |
| **Sheets** in workbook order; hidden sheets skipped (F11); an empty sheet as Q26 says | F11, Q26 |
| **Paper**: the `paperSize` id table of ECMA-376 (118 sizes, as width and height in points; 1 Letter, 9 A4...), landscape swaps, `orientation="default"` is portrait; absent is Letter (F7); `paperWidth` and `paperHeight` with `paperSize` 0 or unknown; an id the table lacks is Letter with a diagnostic. **Each sheet has its own paper size, the one its file says**; what Excel's export does with several (F7) is Q27, and the oracle does not compare page sizes of such a workbook until it is answered | ECMA 18.3.1.63, F7, Q27 |
| **Margins**: `pageMargins` in inches to points, whole points as F6 shows; absent: 0.7, 0.7, 0.75, 0.75, 0.3, 0.3 | F6, Q28 |
| **The printed range**: `_xlnm.Print_Area` of the sheet (one range, or several separated by commas, each starting its own page), else the used range including cells styled with a fill or a border and the drawings' extent; whole-column and whole-row references; rows and columns hidden inside count 0 | ECMA 18.2.5 (definedName); Q26 |
| **Scale**: `scale` 10 to 400 % scales every size (and so the break positions) | ECMA 18.3.1.63; Q22 (the break rule at a scale) |
| **Fit**: `fitToPage` with `fitToWidth` x `fitToHeight` (0 means as many as needed): the largest whole percent, at most 100, such that the range fits that many pages; manual breaks ignored; `scale` ignored; the exact search and its rounding as the Mac gives them (`budget` Summary: `fitToHeight="0"`, landscape, 1 page wide, computed from F1) | ECMA 18.3.1.63; Q23 |
| **Automatic breaks**: whole columns left to right, whole rows top to bottom while they fit the printable width and height; a column or row wider or taller than the page; the effect of `scaleWithDoc` | F1 (`review`: 5 of 7 columns on page 1), Q22 |
| **Manual breaks**: `rowBreaks` and `colBreaks`, `brk@id` is the zero-based index of the first row or column of the new page, `man="1"` forced, `min`/`max` the extent it applies to; non-manual breaks are Excel's own and ignored | ECMA 18.3.1.14, 18.3.1.74; Q24 |
| **Order**: `downThenOver` (default) or `overThenDown` | ECMA 18.3.1.63; Q22 |
| **Print titles**: rows `$1:$2`, columns `$A:$B` or both (`Print_Titles`), repeated at the top and left of every page after the one where they naturally appear; they take page room; titles outside the print area | Q25 |
| **Centring**: `horizontalCentered`, `verticalCentered` centre the printed block between the margins (titles and headings included or not) | ECMA 18.3.1.70; Q28 |
| **Gridlines and headings**: `printOptions gridLines` draws the cell grid of the printed range; `headings` draws column letters and row numbers; their widths, colours and fonts | ECMA 18.3.1.70; Q30 |
| **Header and footer**: the strings of `oddHeader`/`oddFooter`, `evenHeader`..., `firstHeader`... with `differentOddEven`, `differentFirst`, `scaleWithDoc`, `alignWithMargins`; `&L &C &R` sections, `&P` page, `&N` pages, `&D` date, `&T` time, `&F` file, `&Z` path, `&A` sheet name, `&B &I &U &E &S &X &Y` toggles, `&"Font,Style"`, `&nn` size, `&K` colour, `&&`, line feeds; `&G` (a header picture) is deferred: no corpus file has one, a diagnostic and a follow-up issue; the distance from the page edge is `header` and `footer`; sections that collide; a header taller than the margin | ECMA 18.3.1.36 for the codes; positions and the rest: Q29 |
| **Page numbers**: `firstPageNumber` with `useFirstPageNumber`; `&P` and `&N` over one sheet or the whole export; odd/even by page number; "first page" is the sheet's | Q27 |
| **Right to left sheets**: page order and column placement | Q19 |
| **Notes at the end** (`cellComments="atEnd"`, #786), *proposed*, no Excel export with notes at the end was read so no oracle question: pages after the sheet's own, one block per note in reading order (row by row) of the cells the sheet prints (a note on a cell outside the printed range or the print area is left out, with no diagnostic; a sheet that prints no cell, only notes on empty cells, prints all its notes instead of "nothing to print"): `Cell: A1`, `Comment: <author>:` (`Comment:` alone without an author; a first line that is only the author's name, as Excel writes it into its notes, is not said twice) and the text, then `Reply: <author>:` and the text for each reply of a thread, a blank line between blocks. Normal font, wrapped to the printable width, from the top left of the margins, on the sheet's paper with its header and footer; the pages number on in the export and count in `&N`. A thread is listed once, from its text, not from the note Excel keeps for older versions | ECMA 18.3.1.63; #786 |
| **Notes as displayed** (`cellComments="asDisplayed"`): nothing is drawn, a diagnostic says how many shown notes (a visible shape of the legacy drawing, by `x:Visible` or the style's `visibility`, any case, `False` meaning hidden) are left out, none when no note is shown. Drawing them where they sit (box, fill, the note's own runs, the line to its cell) is a drawing path of its own, left until a file needs it | ECMA 18.3.1.63; #786 |

#### Piece 5: drawings

| Rule | Source |
| --- | --- |
| **The drawing part** (`sheet/drawing r:id`): `wsDr` holds `twoCellAnchor` (from, to, `editAs`), `oneCellAnchor` (from, ext) and `absoluteAnchor` (pos, ext), each with `pic`, `graphicFrame`, `sp`, `grpSp`, `cxnSp` or `contentPart` and `clientData` (the shapes are read and kept, drawn later: see below); typed in `oxoffice-xlsx-oxml` with the unmodelled XML kept verbatim | ECMA 20.5.2 |
| **Position**: a cell plus EMU offsets through `SheetGeometry`; two-cell objects span `from` to `to`, so a hidden row or column under them shortens them; `editAs` is an editing hint; one-cell objects keep `ext`; absolute ones are measured from A1's top-left | ECMA 20.5.2; Q33 (hidden rows under each kind) |
| **Not printed**: `clientData fPrintsWithSheet="0"`; an object outside the printed range; one partly inside is clipped to it | ECMA 20.5.2.3; Q33 |
| **Pictures**: `a:blip`, `a:srcRect` crop, `a:xfrm` rotation and flips, through `oxoffice-media` and the PDF writer (JPEG, PNG, GIF, BMP, TIFF, EMF as docx; WMF dropped with a diagnostic, as today) | oxoffice-pdf; Q33 |
| **Charts**: `graphicFrame` to its chart part, `render_chart` into the anchor's rectangle with the workbook theme, from the cached values; a reference with no cache (they are optional in ChartML, openpyxl writes none) takes the values of the cells it names, the ones the render draws, as Excel, LibreOffice and Google Sheets draw it (2026-11-29; a reference the cells cannot answer, such as a sheet of another workbook or a computed formula, is the placeholder and a diagnostic naming it). A **chartsheet** prints its chart over the printable page (the chart sheet's page setup). The **title**: the text of `c:title` (each run in the size, weight, colour and font it sets, else 18 pt bold, centred or at its edge-mode `c:manualLayout`, the plot area giving it room unless `c:overlay` or a manual place; a title linked to a cell with no cache shows the cell, and a link the cells cannot answer gives a diagnostic; one that is turned, or moved by an offset layout, is drawn at the top and a diagnostic says so; the plot gives way to it down to 24 pt, below that a chart too small for the first line of it draws none, with a diagnostic, and the lines after the first may run past the chart)., else the one Excel makes up (2026-11-29, read from the Excel PDFs of `budget` and `render-anchors`): no `c:title` over one series with a name and no `c:autoTitleDeleted` shows that name (a series with no name shows none: `render-anchors`); several series show none; an empty `c:title` shows the name of the one series or "Chart Title"; `c:autoTitleDeleted="1"` stops both. Proposed (no Excel at hand): the `x` and `y` of a manual title layout are fractions from the edge of the chart space with no gap added, the text 7.2 pt and 3.6 pt inside its box, and the plot area keeps the size it has without a title | oxoffice-chart; Q34 |
| **Shapes** (`sp`, `cxnSp`, `grpSp`: text boxes, arrows, rectangles): deferred. The issue lists pictures and charts for this piece and no corpus file has a shape; they are not drawn, with a diagnostic naming each, and one follow-up issue is filed when piece 5 lands (rule 10: one issue, the class) | issue #725 |
| **Split by a page break**: an object that crosses a break is drawn clipped on each page | Q33 |
| **Not drawn**: shapes (above), SmartArt, OLE objects, slicers, ink, 3D models, form controls: a diagnostic naming the object and one limitation file for the class (CLAUDE.md rule 8: it can happen in a real file and cannot be fixed now); sparklines are not planned (the issue); comments print as the page setup says (piece 4) | issue #725 |
| **Order**: above the cells, in the order of the part | ECMA 20.5.2 |

#### Piece 6: formats that need no formula, and table styles

| Rule | Source |
| --- | --- |
| **The read**: `conditionalFormatting` (`sqref`) with its `cfRule` (type, priority, `dxfId`, operator, text, rank, bottom, percent, `aboveAverage`, `equalAverage`, `stdDev`, `stopIfTrue`), `colorScale`, `dataBar`, `iconSet`, their `cfvo`, the `x14` extension (data bar gradient, border, negative colour, axis, direction; custom icons) linked by `x14:id`; the `dxfs` of `styles.xml`; `tableStyleInfo`, `tableStyles` | ECMA 18.3.1.18 to 18.3.1.50, 18.8.15, 18.8.40 |
| **Evaluation**: priorities ascending; several rules that set the same property: the lowest priority number wins; `stopIfTrue`; colour scales, data bars and icon sets are not stopped | ECMA 18.3.1.10 (cfRule `priority`); Q36 |
| **Rules that need no evaluator**: `cellIs` with constant operands (number, string, date) and its operators; `containsText`, `notContainsText`, `beginsWith`, `endsWith` (the `text` attribute, not the stored formula); `containsBlanks`, `notContainsBlanks`, `containsErrors`, `notContainsErrors`; `duplicateValues`, `uniqueValues`; `top10` (top or bottom, percent, ties); `aboveAverage` (equal average, standard deviations); `colorScale`, `dataBar`, `iconSet` with `min`, `max`, `num`, `percent` and `percentile` values | ECMA 18.18.12 (ST_CfType); Q40 |
| **`dxf` application**: fill (`bgColor` for a solid pattern), font (bold, italic, underline, strike, colour), border sides, and `numFmt` (which changes the displayed text, so it feeds piece 3's overflow and `####`) | ECMA 18.8.14; Q36 |
| **Colour scale**: two or three colours, linear in RGB between the values the `cfvo`s give, clamped; non-numbers ignored | Q37 |
| **Data bar**: minimum and maximum bar length (10 % and 90 % by default), solid or gradient fill, negative bars and the axis, border, direction, `showValue="0"` | Q38 |
| **Icon sets**: the 20 sets as vector paths in the cell (left edge, the text moved right), thresholds by percent, percentile or number with `gte`, `reverse`, `showValue`, custom icons; the icon art is the largest part of the piece and may be its own pull request (6b) | Q39 |
| **Table styles** (not in the issue's list; real files carry them: `budget` has one, and "Format as Table" is Excel's default): `tableStyleInfo` name with the row and column stripe and first and last column flags, the header and total rows; the 60 built-in styles (Light 1-21, Medium 1-28, Dark 1-11) are not in a file, so their look comes from a table generated from the Mac's export of `render-formats` (one table per style) by `tests/corpus/generate/table_styles.py`, committed with its source; a custom style from `styles.xml` is its `dxf`s; a cell's own fill and border win; pivot style formatting is not drawn (pivot tables render their cells, with a diagnostic and a limitation file, as the issue says) | ECMA 18.8.40 to 18.8.42 for the element names; Q41 |
| **Formula rules (#724, #773)**: `expression`, `cellIs` with a formula operand, `timePeriod`, `cfvo` of type `formula`: calculated by the facade and handed to the layout ([values spec](2026-11-29-xlsx-render-values.md)); a formula that cannot be calculated leaves the rule out with a diagnostic; a rule only the x14 extension holds is read like a main rule, and only a data bar it holds alone and an icon set with custom icons keep the diagnostic | CLAUDE.md rule 8 |

#### Piece 7: the rest of the surface

`--json`; the Python parity test (one smoke each for the CLI and
Python, none that repeats a Rust table); README rows and a "render" section in the `oxoffice-xlsx` crate README;
`docs/ARCHITECTURE.md` (the crate, the dependency edge, the render flow line) and the "Render tests" section of
`docs/DEVELOPMENT.md`; a scaling check (`test_xlsx_scaling.py` times a render at N and 4N rows: linear in the
printed cells and pages); the skill text and release highlights; the limitation files. Piece 7b, after #724's
evaluator: the formula-based conditional formats.

## Plan

**Order**: 1a this spec; 1b the eight workbooks, the generator and the references (the Mac's branch copied under
`tests/render/references/` with `references.toml`, the budget test); 2 grid with the surface; then 3, 4, 5 and 6
**in parallel**; then 7.

| Step | Pull request | Checks |
| --- | --- | --- |
| 1a | `docs(spec): xlsx render to pdf and png (#725)` | review |
| 1b | `test(corpus): xlsx render workbooks and Excel PDF references` | the corpus tests (size, manifest, features), the budget; the Mac exports the eight files |
| 2 | `feat(xlsx): render workbooks to pdf and png, the grid` | the pure move of the data types (own commit), tables per rule (width from MDW, default width, row height, merges, border precedence, fills, page cut), one row per refusal, the pinned item and clip interface, the baselines and the oracle checks for the 22 files and `render-grid*` with the floor above, a CLI smoke (`convert -t pdf`, `render`) and a Python smoke; the metrics script and its test |
| 3 | `feat(xlsx): render cell text` | tables per rule (alignment offsets, overflow against each neighbour, wrap, `####` and General by width in `oxoffice-numfmt`, shrink, rotation, rich text), baselines, oracle checks over `render-text` and the 22 files |
| 4 | `feat(xlsx): render pages` | tables (break positions, fit search, titles, areas, order, centring, header and footer parser), baselines, oracle checks over `render-pages`, `render-headers`, `budget` |
| 5 | `feat(xlsx): render pictures and charts` | anchors table (three kinds, hidden rows, print-outside), baselines, oracle checks over `render-anchors` and `budget` |
| 6 | `feat(xlsx): render conditional formats and table styles` (6b icon sets if over about 1,500 lines of source) | rule tables, baselines, oracle checks over `render-formats` and `budget` |
| 7 | `feat(xlsx): render options, docs and checks` | the CLI and Python smokes, scaling, docs |

**Parallelism.** Piece 2 owns the paginator, the geometry and the item type, with explicit extension points (Shape), so
three, four, five and six each add modules and a registration line: text (`text.rs`, `overflow.rs`, `numfmt`), pages
(`pages.rs`, `headers.rs`, `paper.rs`), drawings (`drawings.rs`, the oxml read), formats (`cond.rs`, `icons.rs`,
`table_style.rs`, the oxml read). Hyperlinks belong to three alone. Three and four are independent because the
workbooks are built to make them so: `render-pages` and `render-headers` use explicit row heights and no wrapped text,
so piece 4's break tests do not move when piece 3's autofit lands. Five needs only two's geometry and clip; six needs
two's fills, and three's text for a `dxf` that changes the displayed text (its read model, colour scales and data bars
can start beside three). Parallel development is cheap; **merging is not**: every piece rewrites baselines of the same
files, so they merge one at a time in the order 3, 4, 5, 6 and the next regenerates its baselines after the rebase.
Known entries and `references.toml` have a block per piece. Two in flight at a time is the practical limit with the
oracle waiting on the Mac.

**What blocks starting piece 2**: Q1 to Q6 (the default width, the digit-width table, the row-height table, the border
widths and shared edge, merged borders); fill patterns (Q8) and hidden neighbours (Q7) are needed before piece 2 merges,
not before it starts. All are answered by the Mac's export of `render-grid*.xlsx`. F1 to F6 already answer the
unit model, the padding and the default row. Questions for the later pieces are asked at the same time and do not
block.

## Questions for the oracle

The recipes (workbook content, the exact action, what to read back) are in `handoff/xlsx2/oracle-725.md`; they are
not product knowledge and leave with the answers, which are written into the pull request of the piece that uses them
and into this spec's Learnings. Most are "export this workbook with the corpus route and send the PDF": the PDF is
read by a script, no one reads a dialog.

| Q | Question | Piece | Blocks |
| --- | --- | --- | --- |
| Q1 | The default column width when `defaultColWidth` is absent (baseColWidth 8, 10, absent) and the unit of `baseColWidth` | 2 | yes |
| Q2 | The digit width per Normal font and size (table) | 2 | yes |
| Q3 | Row heights: default by font and size; a stored `ht` without `customHeight` smaller or larger than the text; wrapped text without `ht`; `zeroHeight` | 2 | yes |
| Q4 | Border styles: width, dash, double gap, diagonals, colour, ink order against fills | 2 | yes |
| Q5 | A shared edge two cells style differently | 2 | yes |
| Q6 | Borders and fill of a merged range | 2 | yes |
| Q7 | Hidden columns and rows next to borders and merges | 2 | no |
| Q8 | Fill patterns and gradients, `gray125` | 2 | no |
| Q10 | General narrower than 11 characters | 3 | no |
| Q11 | `####`: how many `#`, for numbers, dates, booleans, errors | 3 | no |
| Q12 | Offsets: right, centre, indent, vertical by font and row height | 3 | no |
| Q13 | Overflow against each kind of neighbour | 3 | no |
| Q14 | Wrap: line feeds without wrap, a long word, padding, autofit | 3 | no |
| Q15 | Shrink to fit: steps, minimum, with wrap | 3 | no |
| Q16 | Rotation: angles, placement, autofit | 3 | no |
| Q17 | Rich text, super and subscript, underline kinds | 3 | no |
| Q18 | `_x` and `*x` widths | 3 | no |
| Q19 | Right to left sheets and cells | 3, 4 | no |
| Q20 | Hyperlink annotations in the PDF | 3 | no |
| Q21 | `errors`, `blackAndWhite`, `draft`, `showZeros` | 3 | no |
| Q22 | Automatic breaks: wide column, tall row, scale, order | 4 | no |
| Q23 | Fit to pages: the scale search | 4 | no |
| Q24 | Manual breaks, `min`/`max`, non-manual breaks | 4 | no |
| Q25 | Print titles | 4 | no |
| Q26 | Print area, several areas, empty sheets, what the used range counts | 4 | no |
| Q27 | Paper size of each sheet in a whole export (the Mac's PDFs have the first sheet's: is it so, and on Windows?), page numbers across sheets, odd/even and first page | 4 | no |
| Q28 | Margins (absent element), centring | 4 | no |
| Q29 | Header and footer: every code and position | 4 | no |
| Q30 | Printed gridlines and headings | 4 | no |
| Q31 | Paper size table, custom paper | 4 | no |
| Q33 | Anchors: hidden rows, clipping, splits, crops, shapes | 5 | no |
| Q34 | Chart sizes and the chartsheet | 5 | no |
| Q36 | Rule priority, `stopIfTrue`, `dxf` parts | 6 | no |
| Q37 | Colour scales | 6 | no |
| Q38 | Data bars | 6 | no |
| Q39 | Icon sets | 6 | no |
| Q40 | Rule semantics: types of operands, ties, case | 6 | no |
| Q41 | The 60 table styles | 6 | no |
| Q42 | What Excel prints for a formula cell with no cached value, and for one whose cached value is empty | 2 | no |

## To confirm

| | Decision here | Alternative |
| --- | --- | --- |
| D1 | **The geometry is the Mac's** (accepted) (F1: 1 pixel = 1 point, the digit width of the Normal font at 72 dpi). It is the one model the oracle can check. A file paginates differently in Excel for Windows (7-pixel digit, 96 dpi, 0.75 pt a pixel): the same 22.66-wide column is 136 pt here and 122 pt there. No second model ships unverified (the rule is not to guess Excel) | A `PixelModel` option with a Windows value, unchecked; or Windows as the default and the Mac as the oracle's exception, which makes the oracle checks need a conversion |
| D2 | The surface lands with piece 2 (Surfaces) | At the end, as the issue says; pieces 2 to 6 then have no CLI or Python |
| D3 | `convert -t` and `render` as docx and pptx, not `render --pdf` | The issue's words |
| D4 | Table styles are in piece 6 | Out of the series, each table drawn as its cells with a diagnostic and a limitation (rule 8 argues against: `budget` has one) |
| D5 | The render never reads the clock: `&D` and `&T` print the modified date | The current time (not reproducible), or a flag only |
| D6 | The facade builds a plain `SheetInput` and holds `to_pdf` behind a `render` feature, as pptx does; the data types move to `oxoffice-xlsx-oxml` (Shape) | The layout crate reads the facade, with free functions for the render (rejected: breaks rule 3 and the architecture's flow) |
| D7 | Deferred, one follow-up issue each when its piece lands: shapes and text boxes (piece 5), `errors`/`blackAndWhite`/`draft`/`showZeros` (3), header pictures `&G` (4); no corpus file shows them | Built in the pieces |
| D8 | Rich text and hyperlinks are in (the corpus has both: `multi`, `stream`, `review`); no public `Cell::runs()` | A public read API in Rust, CLI and Python |

## Learnings

**Pieces 4 and 5 (pages, headers and footers, pictures and charts), read from the Excel PDFs of `render-pages`,
`render-headers`, `render-anchors` and `budget`.** *Proposed* marks a rule the PDFs do not settle: it is implemented as
written and waits for the answer of the question named.

- **One paper for the whole export (Q27).** Every page of an export has the paper of the first sheet printed, turned as
  its own sheet is; a sheet is laid out on its own paper and that paper is laid on the page from the bottom-left
  corner, what falls outside is cut (`render-pages`: A4, Legal, A3 and Tabloid sheets on Letter pages start at row 12,
  25 and 28; `budget`: Letter sheets on A4 pages). A text cut by the edge is not drawn at all, a rule is cut. A text
  that its own cell or its page part clips is judged by what shows: a line wider than a column wider than the page
  is drawn, clipped at the printable edge (issue #773), and only a line whose visible part crosses the export page is
  left out.
- **Page numbers (Q27).** `&P` is the page of the export and `&N` the pages of the export; `firstPageNumber` does not
  move them. "Different first page" is the first page of the export, odd and even follow the page number of the export.
  `&P+1` and `&P-1` are arithmetic.
- **Scale (Q22).** Every size scales and breaks fall by the scaled sizes (a whole column or row that fits); the extent
  is rounded to whole points before it is compared with the room (52 rows of 13.16 points fit 684). A column wider
  than the page, or a row taller, is one page that shows its first page-width (the text beyond is not drawn).
- **Fit (Q23).** The largest whole percent, 100 at most. One page wide or tall is the plain ratio (`budget`: 886 points
  in 769.89 is 86 %); several pages are counted with each column rounded up to a whole point and one more for its
  gridline (*proposed*: it gives the 65 % of 2 wide and the 94 % of 3 wide that the export has, not the 67 % and 96 % of an
  exact count). Manual row breaks hold when the fitted height is automatic (`fitToHeight="0"`), column breaks when the
  width is.
- **Manual breaks (Q24).** `brk@id` starts the next page at that zero-based row or column; breaks that Excel made
  (`man="0"`) are ignored. `min` and `max` are not read (*proposed*).
- **Print titles (Q25).** They repeat on every page that starts after them and take their room: rows 1:2 on a 120-row
  sheet give 48, 46 and 26 rows below the titles; titles in the middle (61:62) appear only on the pages after them.
- **Areas (Q26).** Several areas each start a page; a name written twice for one sheet keeps its last. A sheet without a
  print area prints the used range joined to the extent of its drawings.
- **Centring and margins (Q28).** A shrunk page starts at a whole unit of the sheet (62 units of 0.86 at 54 points), a
  centred block at the whole unit nearest the middle of the room less its last gridline and one more point
  (*proposed*: `Centred` starts at (153, 255) on Letter, `budget` at 45 units).
- **Gridlines and headings (Q30).** Gridlines are black rectangles one point thick at every boundary, drawn under the
  cells; headings are a column of `6 d + 11` points (`d` the digits of the last row, *proposed*) and a row of a row's
  height, with the letters and numbers centred and a one-point frame round headings and cells. They take room.
- **Header and footer (Q29).** Left, centre and right at the margins (centre rounded, right ending one point before the
  margin); the header's first baseline is 10 points under its margin for Calibri 11, a footer's last 4 above its
  margin, lines 14 points apart. With scale-with-document the sizes scale and the margins the header hangs from do
  not; what hangs from them is placed on whole points before the scale and then scaled (`render-headers`, Calibri 6.6
  at 60 %): the glyphs advance by whole points of the size before the scale, a section starts on a whole point (left
  one point in for a plain line and on the point for a line with a style code or a line feed, right ending one point
  before the margin), and the line height, the baseline rise, the one point nudge of a section of several lines and
  the lift of a superscript are those of the size before the scale, times the scale, so no size the scale makes is
  looked up. A header taller
  than the margin sits on the body's top edge (*proposed*). `&D` is `M/D/YY` and `&T` `H:MM` of the modified date. What
  stays open: the underline of a run after a space and the struck run sit differently in Excel (known entries), `&G`
  is not drawn (a diagnostic), and a header or footer margin of 0 (`google/budget`: Excel draws the header and the
  footer 13 points inside the page, the render on the edge).
- **Anchors (Q33).** An object is placed by the cells of its anchor, whatever its kind (`editAs` is an editing hint):
  a hidden row under a two-cell object shortens it; the bottom edge is about one point higher in Excel when the end
  offset is over 7 points (not modelled, within the 1 point of the check). An object that a break cuts is drawn on every
  page it reaches, cut at the page's cells; it is not repeated in print titles.
- **Chartsheets (Q34).** Excel's export of a whole workbook leaves a chartsheet out (`render-anchors` has 11 pages and no
  chart page): so does the render, with a diagnostic; a chartsheet named with `--sheet` is printed as its chart over the
  printable page.

## Not in this series

Sparklines, form controls, pivot table styles, the notes drawn where they show (`cellComments="asDisplayed"`), the SVG, HTML and PDF/A routes, Excel for Windows geometry (D1), the system-fonts-first
mode beyond what docx gives, and a whole-sheet image with no page breaks.

## Links

- [#725](https://github.com/oxoffice-dev/oxoffice/issues/725); [#365](https://github.com/oxoffice-dev/oxoffice/issues/365);
  [#724](https://github.com/oxoffice-dev/oxoffice/issues/724) (the evaluator, conditional formats written, row insertion).
- [Workbooks: open, read, edit](2026-11-27-xlsx-open-read-edit.md) (section 10);
  [Number format codes](2026-11-27-number-format-codes.md);
  [Render fidelity](2026-11-21-render-fidelity.md);
  [A slimmer test suite](2026-11-28-a-slimmer-test-suite.md);
  [Faster pull request CI](2026-11-28-faster-pull-request-ci.md).
- The Excel exports: branch `oracle/xlsx-render-pdf` at 6145645, Excel for Mac 16.115.
