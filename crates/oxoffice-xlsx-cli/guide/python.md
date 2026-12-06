# xlsx Python: what no single docstring says

Concepts that span many names of `oxoffice.xlsx`. A name itself: `oxoffice xlsx api WORD`.

## Names, exports and indexes

The names are oxoffice's own, not openpyxl's:
openpyxl's `load_workbook`, `append`, `iter_rows`, `merge_cells`, `ws["A1"]`, `cell(row, column)` and
`cell.number_format = ...` (a cell is read only) do not exist here; an unknown name raises a plain `AttributeError`: `oxoffice xlsx api WORD`
finds the oxoffice way. The module exports `Workbook`, `Worksheet`, `Cell`, `Formula`, `Comment`, `Reply`, `Recalculation`, `Table`, `DefinedName`, `Validation`,
`ConditionalFormat`, `Hyperlink`, `RichRun`, `CoreProperties`, `AppProperties`, `CustomProperties`, `CustomProperty`, `CustomFileTime`, the filter criteria `Values`, `Compare`, `Blanks`, `NonBlanks`, `diff` (with `Diff` and its changes), `Style`
(with `Font`, `Fill`, `Border`, `BorderSide`, `Alignment`, `Protection`, `Color`, `GradientStop`), `PageSetup`
(with `PageMargins`, `HeaderFooter`, `PageBreak`) and the errors. Every index is 0-based (`wb.sheets[0]`,
`ws.index`, `(row, column)`); A1 references are the spreadsheet's own, from 1.

## Objects you read

All read only; a list property (`ws.validations`) is read once per access: read it again after an edit. Rows and
columns come out 0-based, ranges as A1 text.

## Errors

`oxoffice.xlsx.XlsxError` is the base; `PackageError` (not a workbook this package opens, or a save that cannot be
made), `XmlError` (also a `ValueError`: a value holding a character XML 1.0 cannot carry). `CellError` is a `str`
holding an error code (`#N/A`, `#DIV/0!`): `cell.value == "#N/A"` works, `isinstance(cell.value, CellError)` tells
an error from a text. Beside them: `ValueError` (a reference, a width, a formula or a value that is wrong),
`KeyError` (no such sheet), `TypeError`, `IndexError`.
