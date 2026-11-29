# oxoffice-xlsx-layout

`oxoffice-xlsx-layout` lays a workbook out on pages: the grid of columns and
rows in points, the fills, borders and text of every cell (alignment, wrap,
spill, rotation, shrink, `#`, rich text, links), the conditional formats and
table styles, the cut of each printed range into pages (scale and fit, manual
breaks, print titles, order, centring), the gridlines, headings, headers and
footers, and the pictures and charts the sheets anchor. Its output is the format-neutral
`oxoffice-layout` result that `oxoffice-pdf` writes as PDF or PNG.

## Use it when

Use `oxoffice-xlsx` (feature `render`) to render a workbook. This crate reads
plain data only (`WorkbookInput`, built by the facade) and `oxoffice-xlsx-oxml`.
It never opens a package.

## Relationship

It sits between `oxoffice-xlsx-oxml` and the `oxoffice-xlsx` facade, as
`oxoffice-pptx-layout` and `oxoffice-pptx-render` do for decks.

## How it is built, and where a piece plugs in

`layout(input, fonts)` runs the `Pipeline` of `registry.rs`:

```
for each sheet:  geometry (columns, rows <- row fitters)
                 style overlays begin_sheet
                 sources begin_sheet
                 break rule: printed range -> PagePlan (blocks, origin, scale)
                 for each page: for each source, for each block: items(cells)
                                  -> clip_to_page -> paper
                                decorators draw over the result
```

The cut of every sheet is made before the first page is drawn (`&N` counts
the pages of the export), and every page of the export has the size of the
first sheet's paper, turned as its own sheet is: a sheet is laid out on its
own paper from the bottom-left corner and what falls outside the page is cut,
as Excel's export does (`budget`, `render-pages`).

A later piece adds a module and **one registration line in `registry.rs`**; it
edits no other file of the layout. Its input fields go in `SheetInput` /
`CellInput` (both `Default`, build them with `..Default::default()`).

| Extension point | Trait or type | For |
| --- | --- | --- |
| Break rule | `BreakRule::cut(view, range, page) -> Vec<PagePlan>`; a `PagePlan` is blocks (`PlanPart { cells, origin }`) and a `scale` | piece 4 (`pages.rs`): breaks, fit, scale, print titles (a page of up to four blocks), centring, headings room |
| Source of items | `ItemSource` (`begin_workbook`, `begin_sheet`, `extent`, `items(view, services, cells, out)`), an `&mut self` kept for the whole render | pieces 3, 5, 6: text, drawings, data bars and icon sets. Range-wide state (colour scale extremes, anchors) is computed in `begin_sheet`; `extent` says which cells beyond the sheet's own a source draws on (a text that spills right), which a sheet without a print area prints; `items` runs once for each block of each page |
| Style overlay | `StyleOverlay` (`begin_workbook`, `begin_sheet`, `apply(row, column, base) -> Option<ResolvedStyle>`); every source reads styles through `SheetView::style_at` | piece 6: the `dxf` of a rule or a table style gives a cell a fill, border, font or number format (`TableStyles` then `CondFormats`); a value a bar or icon set hides gets the format `;;;` |
| Row fitter | `RowFitter::fit(context, metrics, cells) -> Option<f64>`; the `FitContext` has the sheet, the columns, the merges, the Normal style and the digit width | piece 3: `TextFitter` (wrapped lines, rotation, rich runs) |
| Page decorator | `PageDecorator::decorate(info, services, out)`; `PageInfo` has the page, plan, region and the view | piece 4: header and footer (`headers.rs`), headings (`printgrid.rs`), over everything. Gridlines go under the cells: a source registered first |
| Item and placement | `SheetItem { bounds, cells, element }` in sheet points; `clip_to_page(item, region)` for each block of the page that holds the item's cells, at the page's scale | all |

The order of `Pipeline::sources` is the order of ink: gridlines, fills,
conditional fills, borders, text, drawings. A source that must sit between two
others is registered between them.

`PageModel` (`model.rs`, `WorkbookInput::model`, `Metrics::with_model`) is whose Excel the pages are: Windows by
default, the Mac on request. It holds every constant that tells them apart (the pixel, the digit, a column's width, a
row's height, the glyph advance); see `specs/2026-11-29-xlsx-render-windows-page-model.md`.

The metrics (`metrics/measured.tsv`) are the Mac's readings of its exports (Windows has no table: its digit and rows
come from the face at 96 dpi); the answers they come from (`answers-Q02.md`, `answers-Q03.md`) sit beside the table
and a test holds one to the other.

The text rules (alignment offsets, the whole-point advances, the rows wrapped
text makes) and the conditional format rules come from Excel's own export of
`render-text.xlsx` and `render-formats.xlsx`; `tests/render/known-xlsx.toml`
lists what still differs.

`fit_columns(workbook, sheet, request, fonts)` (`autofit.rs`) measures the width each column needs: the displayed
text of its cells in their own font, the padding, the indent and the room of a filter button. The facade's
`autofit_columns` writes the result as the form Excel stores for the model asked (`excel`, Windows by default). Proposed until L28 is answered (kit k11 holds the
Normal-font measures); not counted: empty cells, hidden rows, merges that span columns.
