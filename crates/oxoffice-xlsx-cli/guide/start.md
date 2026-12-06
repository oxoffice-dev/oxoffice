# Excel workbooks with oxoffice

oxoffice reads and writes the workbook package natively and keeps every part it does not touch byte for byte
(charts, pivot tables, macros, slicers): the `oxoffice xlsx` commands for whole workbooks, the `oxoffice.xlsx`
Python module for anything finer. It **calculates formulas** (rule 2), moves every reference with a sheet, row or
column edit, and renders to PDF and PNG. Not supported: `.xls`, `.xlsb`, `.ods` (convert them first, say so);
making charts, pivot tables, images, sparklines or slicers (those the file holds survive an edit).

## Traps at first use

Each one fails at the first call. Look a call up with `oxoffice xlsx api WORD` (`api comment`, `api used_range`:
signature, one line, an example).

- `ws.comments`, `ws.used_range`, `ws.validations`, `wb.sheets` are properties: `ws.used_range()` raises
  `TypeError`. `wb.sheet("Budget")` is a call, by name (`wb.sheet(0)` raises); `wb["Budget"]` and iterating a
  `Workbook` raise.
- A row, column or range is A1 text: `ws.insert_rows("12")`, `delete_rows("5:6")` (an `int` raises `TypeError`);
  `ws.cell("A1")` or a 0-based `(row, col)` tuple, not `ws.cell(1, 1)`; `ws.write("A14", [[...]])` takes rows of
  rows.
- No `max_row`, `rows`, `dimensions` or `title`: `ws.used_range`, `ws.values(ws.used_range)`, `ws.name`.
- `comment.date` is a string (None for a note); `ws.add_thread(..., at=)` takes a `datetime` or that string.
- `ws.cells(range)` returns only the cells that hold a value; `include_styled=True` adds the styled ones.

## Core calls

```bash
oxoffice xlsx inspect budget.xlsx                         # sheets, used ranges (--json: sheets[].name, .used_range)
oxoffice xlsx cells budget.xlsx A1:C10 --sheet Budget --json   # {"cells": [{ref, value, text, formula, style, ...}]}; --compact: one line a cell
oxoffice xlsx text --markdown --sheet Budget budget.xlsx  # every value at its address
oxoffice xlsx set budget.xlsx C4 3 --sheet Budget -o set.xlsx   # many: edit --map edits.json -o OUT
oxoffice xlsx diff budget.xlsx set.xlsx                   # after every edit: values, formulas, comments, merges, rows; --form adds the look
oxoffice xlsx render set.xlsx --sheet Budget --pages 1 -o look   # one sheet to PNG: look at it; --locale fr-FR if not en-US
```

```python
from oxoffice.xlsx import Formula, Workbook
wb = Workbook("budget.xlsx"); ws = wb.sheet("Budget")     # a sheet by name; wb.sheets lists them
wb.repair_threads()                                       # first, for a book also opened in Google Sheets (rule 8)
ws.add_thread("C3", "Ann", "Which source?"); ws.reply("C3", "Bob", "The ledger.")   # a thread, then a reply on the same cell
for c in ws.comments:                                     # a property: notes and threads, c.ref (not c.cell), c.kind
    print(c.ref, c.kind, c.author, c.text, [(r.author, r.text) for r in c.replies])
for v in ws.validations: print(v.range, v.type, v.value)  # also conditional_formats, tables, hyperlinks
c = ws.cell("A3")                                         # c.ref, .value, .text, .formula, .number_format, .style
c.style.font.bold, c.style.fill.foreground                # an object, never c.style["font"]; .to_dict(compact=True) is flat
rows = ws.values(ws.used_range)                           # the whole sheet in one call: search this list, never cell by cell
ws.set_value("C4", 3); ws.write("A14", [["Total", None, None, None, Formula("SUM(E4:E11)")]])
ws.set_style("A3:H3", bold=True, fill="D9E1F2")
ws.insert_rows("12"); ws.delete_rows("5:6")               # every reference follows
ws.copy_rows("4", to="6")                                 # a copy of rows: formulas, styles, heights, rules
wb.save("core.xlsx")                                      # never the input (rule 1)
```

## Rules that prevent damage

1. **Never write over the input.** `wb.save(out)` refuses the file it was opened from (`overwrite_source=True`
   replaces it, only when the user asks; it still raises `PackageError` when the file changed since it was opened,
   a sync or Google Sheets having saved it meanwhile: open it again and redo the edits); every writing command
   refuses an existing output or the input (`--force` replaces an output, never the input). Give the output the
   input's extension (`.xlsm` keeps its macros, `.xltx` stays a template): it picks the class.
2. **Formulas are calculated, for the functions oxoffice knows** (`STDEV`, `RANK`, `XMATCH` are not). Each edit
   recalculates what it changed and what reads it, so `value`, `text`, `csv` and `cells` show the new figures. A
   **skipped** formula (unsupported function, external reference, cycle) and every formula reading it keep an old
   value: Python warns (`XlsxWarning`; `wb.recalculate().skipped` lists them), the command names them on stderr.
   Never quote a skipped cell. `oxoffice xlsx calc F` lists cached values that differ or are skipped (`-o OUT`
   writes the computed ones): run it on a workbook another program saved before quoting figures.
3. **A formula is written as Excel displays it after `=`**: English names, commas (`IF(B2>0,1,0)`; a `;` or a wrong
   argument count raises `ValueError`). An unknown function is accepted (skipped) and `SUM(Nope!B2:B3)` gives
   `#REF!`: check names yourself. Quote a sheet name with a space, a digit start or a symbol: `'Q1 notes'!B2`. A
   `str` is text, even `"=A1"` (a warning says so): a formula is `ws.set_formula(cell, text)`, `Formula(text)`,
   `--formula`, `{"formula": ...}`. A spilling one takes `spill=True` / `--spill`; give its range
   (`spill="J2:J5"`) when it is not calculated, the write warns without one.
4. **Types are kept.** `set` and `import-csv` read a CSV field: `007` stays text, `12` is a number, `2026-01-05` a
   date, `TRUE` a boolean (`--text` keeps text). In Python a `str` stays text, an `int` or `float` is a number, a
   `date` or `datetime` a date. `value` is a `float` for numbers *and* dates (serial days: `cell.datetime`), a
   `CellError` for an error, `None` when empty; `cell.text` is what Excel displays.
5. **Addresses**: A1 references (`B3`, `A1:C10`, `A:C`, `2:5`, `'Q1 notes'!B3`) count from 1; in Python a
   `(row, column)` tuple, `wb.sheets[k]`, `ws.index` and `row_dimensions[i].row` count from 0; a command names a
   sheet with `--sheet NAME` or its number from 1.
6. **Edits are all or nothing.** `edit --map` applies its entries in order and names the failing one (from 0); a
   refused call in Python changes nothing. Prefer one `edit --map` or script to many `set` calls.
7. **Edit in place; never rebuild a workbook.** Loading and saving with openpyxl or pandas (`to_excel`) drops what
   they do not model (sparklines, icon sets, slicers, shapes, every cached value); oxoffice keeps it. Hidden sheets
   are real sheets (`wb.sheets`, `state`).
8. **Comments of a workbook people also open in Google Sheets**: a discussion is a thread (`ws.add_thread`,
   `comment F thread`), not a note. Excel and Google Sheets each spoil the other's threads when they save: when a
   save warns that a thread needs it, `wb.repair_threads()` or `oxoffice xlsx repair-threads F -o OUT`
   (`oxoffice xlsx guide interop`).
9. **Read a range, not the whole book, when it is large**: `inspect` first, then `cells F RANGE --sheet S`,
   `ws.values(range)`; `grid` and `render` take `--sheet` too.

## Recipes

- **Append a row like the last one**: `ws.copy_rows("11", to="12")` (`oxoffice xlsx copy-rows F 11 --to 12 -o OUT`)
  copies formats, heights and formulas and extends the validations and conditional formats; a sum that ended on
  row 11 is not widened: write it again. Never copy a row above itself.
- **Read styles compactly**: `oxoffice xlsx cells F A3:H4 --sheet S --json --compact`; widths and heights:
  `oxoffice xlsx grid F --sheet S`.
- **Update the user's own workbook in place**, only when they ask for that file: save to `NAME.new.xlsx` (the
  input's extension), `oxoffice xlsx diff`, `oxoffice xlsx render --pages 1`, look, then `mv`.

## When a step is blocked

`oxoffice limitations xlsx` (`oxoffice.limitations("xlsx")`) lists what this build cannot do yet, each with its
workaround and issue. Search with other words first (`oxoffice xlsx api`, `oxoffice xlsx guide`,
`oxoffice xlsx CMD --help`), then say so in one line. Use the workaround, or do **that step only** with another tool
(openpyxl) on a copy of the file oxoffice saved, and read the result again with oxoffice. openpyxl drops what it
does not model (rule 7) and **every cached value** (`oxoffice xlsx calc F -o OUT` writes them back): tell the user
first when the workbook holds any of these.
