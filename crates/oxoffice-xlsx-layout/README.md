# oxoffice-xlsx-layout

`oxoffice-xlsx-layout` lays a workbook out on pages: the grid of columns and
rows in points, the fills, borders and one line of text of every cell, and the
cut of each printed range into pages. Its output is the format-neutral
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

A later piece adds a module and **one registration line in `registry.rs`**; it
edits no other file of the layout. Its input fields go in `SheetInput` /
`CellInput` (both `Default`, build them with `..Default::default()`).

| Extension point | Trait or type | For |
| --- | --- | --- |
| Break rule | `BreakRule::cut(view, range, page) -> Vec<PagePlan>`; a `PagePlan` is blocks (`PlanPart { cells, origin }`) and a `scale` | piece 4: breaks, fit, scale, print titles (a page of two blocks), centring |
| Source of items | `ItemSource` (`begin_workbook`, `begin_sheet`, `items(view, services, cells, out)`), an `&mut self` kept for the whole render | pieces 3, 5, 6: text, drawings, data bars and icon sets. Range-wide state (colour scale extremes, anchors) is computed in `begin_sheet`; `items` runs once for each block of each page |
| Style overlay | `StyleOverlay::apply(row, column, base) -> Option<ResolvedStyle>`; every source reads styles through `SheetView::style_at` | piece 6: the `dxf` of a rule or a table style gives a cell a fill, border, font or number format |
| Row fitter | `RowFitter::fit(sheet, metrics, cells) -> Option<f64>` | piece 3 (wrap, rotation, rich text), piece 6 (a `dxf` number format) |
| Page decorator | `PageDecorator::decorate(info, services, out)`; `PageInfo` has the page, plan, region and the view | piece 4: header, footer, headings (over everything). Gridlines go under the cells: a source registered first |
| Item and placement | `SheetItem { bounds, cells, element }` in sheet points; `clip_to_page(item, region)` for each block of the page that holds the item's cells, at the page's scale | all |

The order of `Pipeline::sources` is the order of ink: gridlines, fills,
conditional fills, borders, text, drawings. A source that must sit between two
others is registered between them.

The metrics (`metrics/measured.tsv`) are the Mac's readings of its exports; the
answers they come from (`answers-Q02.md`, `answers-Q03.md`) sit beside the table
and a test holds one to the other.
