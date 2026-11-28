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
