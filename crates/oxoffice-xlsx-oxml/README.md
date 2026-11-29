# oxoffice-xlsx-oxml

`oxoffice-xlsx-oxml` reads and writes the SpreadsheetML parts of a workbook
without loss: what it models is read through typed accessors, everything else
is kept as written.

## Capabilities

- The workbook part: date system, sheets, defined names, calculation
  properties; its sheet and name lists can lose, gain and reorder records
  (`replace_sheets`, `replace_defined_names`), `bookViews` is typed.
- Shared strings: the plain text of each item, its runs and phonetics kept
  as written; new items appended, so existing indexes stay valid.
- Styles: number formats, fonts, fills, borders, cell formats and cell styles,
  appended to and never reordered.
- Worksheets: one pass records each row's place, shared formula groups and
  array ranges; a row becomes typed when read or edited, and an edited sheet
  is written as its source bytes with the edited rows and children spliced in.
- Column widths (the `cols` spans, cut and merged as Excel writes them) and
  frozen panes and grid lines (`sheetViews`), the tab colour and the fit to
  pages (`sheetPr`), written at their place in the sheet.
- The sheet lists of `docProps/app.xml`, dropped when the sheet list changes.
- Page setup elements, typed and written as read (the facade sets `pageSetup`
  attributes and `headerFooter` itself).
- `metadata.xml`: the block that marks a dynamic array formula, found or
  appended, the part made when the workbook has none.
- Comments, read only: notes, threaded comments and the persons who wrote
  them.
- Table parts: name, range, columns with their formulas, totals row and
  style; rename, resize, insert or drop a column.
- Byte-level rewriting of the texts and attributes of a part found by their
  element names (`texts`), and of the references of a chart (`chart_refs`),
  the rest of the part untouched.
- Rows and columns inserted or deleted, at the byte level: a row renumbered
  with its cells (`renumber_row`), `cols` spans cut and merged, the anchors of
  a drawing (`drawing`: stretch, move or stay by `editAs`) and the shapes of a
  legacy drawing read leniently, with their cell and box (`vml`).
- Transitional and Strict Open XML.

## Use it when

Use this crate for part-level SpreadsheetML work. Use the `oxoffice-xlsx`
facade for whole workbooks.
