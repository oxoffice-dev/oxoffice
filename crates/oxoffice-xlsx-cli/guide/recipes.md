# xlsx recipes

Tasks that take more than one call, run in CI against the fixture `ledger.xlsx`, which stands for the user's workbook (sheet `Ledger`: lines in rows 4-11, a Total row 12, a list validation on H4:H11, a conditional format on E4:E11, a running balance in column I). Blocks run in order in one folder; the last one replaces `ledger.xlsx`.

## Append a row like the last one

`copy_rows` inserts a copy of rows below them with their formats, heights and
formulas (relative references shift: `I12 = I11+E12`) and extends the validations and conditional formats that cover
them. A sum that ended on row 11 is not widened: write it again. Never copy a row above itself (`to` equal to its
row): the references to the rows above shift and a running balance breaks. CLI: `oxoffice xlsx copy-rows F 11 --to 12 -o OUT`.

```python
import datetime
from oxoffice.xlsx import Workbook
wb = Workbook("ledger.xlsx")
ws = wb.sheet("Ledger")
ws.copy_rows("11", to="12")                            # a copy of the last line; the Total row moves to 13
ws.write("A12", [["Bridge lighting", "Build", 2, 1200]])           # E12 and I12 keep their formulas
ws.write("F12", [[datetime.date(2026, 7, 3), "044", "Planned"]])
ws.set_formula("C13", "SUM(C4:C12)")                   # the totals that ended on row 11
ws.set_formula("E13", "SUM(E4:E12)")
wb.save("ledger-row.xlsx")
```

## Copy a block of rows, and total it

Not copied: notes, links, pictures, shapes, charts (a table copies as plain
cells). `insert=False` writes over the rows from `to`, `contents=False` copies formats only.

```python
from oxoffice.xlsx import Formula, Workbook
wb = Workbook("ledger.xlsx")
ws = wb.sheet("Ledger")
ws.copy_rows("3:12", to="15")                          # header, lines and Total: values, formulas, styles, heights, rules
ws.write("A26", [["Build", None, None, None, Formula('SUMIFS(E16:E23,B16:B23,"Build")')]])
wb.save("ledger-block.xlsx")
```

## Read styles compactly

One cell per line, no null keys, `style` flat under the `set_style` keywords. Widths and
heights: `oxoffice xlsx grid ledger.xlsx --sheet Ledger`.

```bash
oxoffice xlsx cells ledger.xlsx A3:H4 --sheet Ledger --json --compact | tee compact.json
```

```python
from oxoffice.xlsx import Workbook
ws = Workbook("ledger.xlsx").sheet("Ledger")
for c in ws.cells("A3:H4"):
    print(c.ref, c.number_format, c.style.to_dict(compact=True))       # {"bold": True, "fill": "D9E1F2", "border": "thin", ...}
```

## Update the user's own workbook in place

Only when they ask for that file itself: save to a temporary path (the
input's extension), check, replace (`wb.save(path, overwrite_source=True)` skips the checks but still refuses a file changed since
it was opened).

```python
from oxoffice.xlsx import Workbook
wb = Workbook("ledger.xlsx")
wb.sheet("Ledger").set_value("C4", 3)                  # the edits
wb.save("ledger.new.xlsx")
```

```bash
oxoffice xlsx diff ledger.xlsx ledger.new.xlsx               # exactly what was meant? --form: and nothing else of the form
oxoffice xlsx render ledger.new.xlsx --sheet Ledger --pages 1 -o look --locale en-GB     # look at the PNG; --locale: the workbook's language
mv ledger.new.xlsx ledger.xlsx                         # when both are right
```
