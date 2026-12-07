# xlsx examples

Tested code, one section per subject: CI runs every block against the wheel and the command of the same build, in order in one folder, so a later block may read a file an earlier one wrote. `budget.xlsx` is the input (a workbook as Excel saves it, with fresh cached values for its formulas, dates, a text code with a leading zero, two notes and a sheet whose name holds a space); outputs go to new files.

## Read the workbook

```bash
oxoffice xlsx inspect budget.xlsx | tee inspect-budget.txt          # no "Recalculation" line: the cached values are fresh
oxoffice xlsx text --markdown --sheet Budget budget.xlsx                # every value at its address
oxoffice xlsx cells budget.xlsx E4:E5 --json > cells.json               # value, formula, number format, style, stale
oxoffice xlsx cells budget.xlsx "'Q1 notes'!B2"                         # a sheet name with a space, quoted
oxoffice xlsx comments budget.xlsx
oxoffice xlsx csv budget.xlsx --sheet Budget -o budget.csv              # the displayed texts
oxoffice xlsx text --json budget.xlsx > budget.json
```

```python
import datetime, json
from oxoffice.xlsx import Workbook
wb = Workbook("budget.xlsx")
print([(s.name, s.used_range) for s in wb.sheets])
assert not wb.recalculation_needed and "Recalculation" not in open("inspect-budget.txt", encoding="utf-8").read()
ws = wb.sheet("Budget")
rows = ws.values("A4:H11")                       # one native call; numbers are floats, dates serial days
assert rows[0][:3] == ["Survey of the river bank", "Field", 2.0] and rows[0][6] == "007"
total = ws.cell("E12")
print(total.formula, total.value, total.text)    # SUM(E4:E11) 61647.0 61,647.00
assert total.formula == "SUM(E4:E11)" and total.value == 61647.0 and not total.stale   # cached, and fresh
due = ws.cell("F4")
assert due.value == 46059.0 and due.datetime == datetime.datetime(2026, 2, 6) and due.text == "2026-02-06"
assert [(c.ref, c.author) for c in ws.comments] == [("D6", "Ada"), ("E12", "Grace")]
assert ws.merged_ranges == ["A1:H1"]
cells = json.load(open("cells.json", encoding="utf-8"))["cells"]
assert [c["formula"] for c in cells] == ["C4*D4", "C5*D5"]
assert open("budget.csv", encoding="utf-8").read().splitlines()[2].startswith("Item,Team,Qty")
```

## Change cells from the CLI, one at a time or many in one call

```bash
oxoffice xlsx set budget.xlsx C4 3 --sheet Budget -o qty.xlsx          # the number 3
oxoffice xlsx set budget.xlsx G4 008 --text --sheet Budget -o code.xlsx   # 008 stays text
cat > edits.json <<'JSON'
[
  {"sheet": "Budget", "cell": "C4", "value": 3},
  {"cell": "H4", "value": "Invoiced"},
  {"cell": "I3", "value": "Late?"},
  {"cell": "I4", "formula": "IF(F4<DATE(2026,3,1),\"yes\",\"no\")"},
  {"cell": "F12", "date": "2026-07-01"},
  {"range": "A3:I3", "style": {"bold": true, "fill": "FFFF00", "border": "thin"}},
  {"range": "D4:E12", "number_format": "#,##0.00"},
  {"range": "H5:H6", "clear": "contents"},
  {"columns": "I", "width": 10},
  {"freeze": "A4"},
  {"add_sheet": "Summary"},
  {"cell": "A1", "value": "Total"},
  {"cell": "B1", "formula": "SUM(Budget!E4:E11)"},
  {"cell": "B2", "formula": "'Q1 notes'!B2*2"}
]
JSON
oxoffice xlsx edit budget.xlsx --map edits.json -o edited.xlsx
oxoffice xlsx inspect edited.xlsx > inspect-edited.txt                  # no "Recalculation" line: every value is current
oxoffice xlsx text edited.xlsx --sheet Budget                           # the figures are calculated: Qty 3 beside Total 12,600.00
```

```python
from oxoffice.xlsx import Workbook
import json
qty = Workbook("qty.xlsx").sheet("Budget")
assert qty.cell("C4").value == 3.0 and qty.cell("G4").value == "007"
code = Workbook("code.xlsx").sheet("Budget").cell("G4")
assert code.value == "008" and isinstance(code.value, str)
wb = Workbook("edited.xlsx")
ws = wb.sheet("Budget")
assert ws.cell("C4").value == 3.0 and ws.cell("H4").value == "Invoiced" and ws.cell("H5").value is None
assert ws.cell("I4").formula == 'IF(F4<DATE(2026,3,1),"yes","no")'
assert ws.cell("I4").value == "yes" and ws.cell("E4").value == 12600.0   # calculated by the edit: 3 x 4,200
assert not ws.cell("E4").stale and not wb.recalculation_needed      # nothing skipped: every value is current
assert ws.cell("A3").style.font.bold and ws.cell("A3").style.fill.foreground.rgb == "FFFF00"
assert wb.sheet("Summary").cell("B1").formula == "SUM(Budget!E4:E11)"
assert wb.sheet("Summary").cell("B2").formula == "'Q1 notes'!B2*2"      # a sheet name with a space is quoted
assert "Recalculation" not in open("inspect-edited.txt", encoding="utf-8").read()
assert [s.name for s in wb.sheets] == ["Budget", "Q1 notes", "Summary"]
print("E4 as the sheet holds it:", ws.cell("E4").text, "- the same as", 3 * 4200)
```

## Write from Python: values, dates, formulas, blocks, styles

```python
import datetime
from oxoffice.xlsx import Formula, Workbook

wb = Workbook("budget.xlsx")
ws = wb.sheet("Budget")
assert not wb.recalculation_needed and not ws.cell("E4").stale   # fresh, as Excel saved it
ws.set_value("C4", 3)                              # a number; "3" would be text
assert ws.cell("E4").value == 12600.0                   # the edit calculated the Total
ws.set_value("G5", "013")                          # a str stays text
ws.set_value("F5", datetime.date(2026, 2, 27))     # shown yyyy-mm-dd in a General cell
ws.set_value("H4", None)                           # clears the content
ws.set_formula("I4", "IF(F4<DATE(2026,3,1),\"yes\",\"no\")")
ws.set_formula("J4", "XLOOKUP(A4,A4:A11,E4:E11)")  # stored with _xlfn., as Excel stores it
ws.set_formula("J5", "'Q1 notes'!B2+E5")           # a sheet name with a space is quoted; names are not checked
ws.write("A14", [["Contingency 10%", None, None, None, Formula("E12*0.1")],
                 ["Grand total", None, None, None, Formula("E12+E14")]])
ws.set_style("A14:E15", bold=True, border="thin", fill="E2EFDA")
ws.set_style("A3:H3", horizontal="center", wrap_text=True, font_color="1F3864")
ws.set_number_format("E14:E15", "#,##0.00")
ws.set_column_width("A:B", 28)
ws.set_row_height("3", 30)
ws.clear("A15:E15", formats=True)                  # contents and formats
wb.save("written.xlsx")                            # drop_cached_values=True for LibreOffice

check = Workbook("written.xlsx").sheet("Budget")
assert check.cell("G5").value == "013" and check.cell("F5").datetime == datetime.datetime(2026, 2, 27)
assert check.cell("E14").formula == "E12*0.1" and check.cell("E14").style.font.bold
assert check.cell("J5").formula == "'Q1 notes'!B2+E5"
assert check.cell("J4").stored_formula == "_xlfn.XLOOKUP(A4,A4:A11,E4:E11)"
assert check.cell("E15").formula is None and not check.cell("E15").style.font.bold
try:
    wb.save("budget.xlsx")                         # the file it was opened from
except Exception as error:
    print(type(error).__name__, error)
else:
    raise SystemExit("the input was overwritten")
try:
    ws.set_formula("K4", "IF(B2>0;1;0)")           # a ";" separator: Excel would repair the file
except ValueError as error:
    print("refused:", error)
```

## A CSV into a sheet, a sheet out as CSV

```bash
printf 'item,qty,due\nnorth,12,2026-02-01\nsouth,007,2026-02-08\n' > extra.csv
oxoffice xlsx import-csv budget.xlsx extra.csv --sheet "Q1 notes" --at A6 -o merged.xlsx
oxoffice xlsx csv merged.xlsx --sheet "Q1 notes" --raw -o notes-raw.csv        # stored values, dates as serials
oxoffice xlsx csv merged.xlsx --sheet Budget --delimiter tab -o budget.tsv
```

```python
from oxoffice.xlsx import Workbook
notes = Workbook("merged.xlsx").sheet("Q1 notes")
assert notes.values("A6:C8") == [["item", "qty", "due"], ["north", 12.0, 46054.0], ["south", "007", 46061.0]]
assert notes.cell("C7").text == "2026-02-01"      # the CSV date is a date, shown yyyy-mm-dd
from pathlib import Path
from_file = Workbook("budget.xlsx")
from_file.sheet("Q1 notes").import_csv(Path("extra.csv"), at="D6")     # a file is a Path
assert from_file.sheet("Q1 notes").values("D6:E7") == [["item", "qty"], ["north", 12.0]]
try:
    from_file.sheet("Q1 notes").import_csv("extra.csv", at="D1")           # a str is CSV text: a file name raises
except ValueError as error:
    print("refused:", error)
else:
    raise SystemExit("a str naming a file was read as CSV text")
text_only = Workbook("budget.xlsx")
text_only.sheet("Q1 notes").import_csv("a,b\n1,2\n", at="D1", infer=False)   # every field a str
assert text_only.sheet("Q1 notes").values("D1:E2") == [["a", "b"], ["1", "2"]]
assert "south,007" in open("notes-raw.csv", encoding="utf-8").read()
```

## A new workbook

```bash
oxoffice xlsx new --sheet Data --sheet Summary -o book.xlsx
cat > grid.json <<'JSON'
[
  {"sheet": "Data", "cell": "A1", "value": "Region"}, {"cell": "B1", "value": "Sales"},
  {"cell": "A2", "value": "North"}, {"cell": "B2", "value": 1200.5},
  {"cell": "A3", "value": "South"}, {"cell": "B3", "value": 980},
  {"range": "A1:B1", "style": {"bold": true}}, {"range": "B2:B3", "number_format": "#,##0.00"},
  {"columns": "A:B", "width": 16}, {"rows": "1", "height": 24}, {"freeze": "A2"},
  {"sheet": "Summary", "cell": "A1", "value": "Total"}, {"cell": "B1", "formula": "SUM(Data!B2:B3)"}
]
JSON
oxoffice xlsx edit book.xlsx --map grid.json -o formatted.xlsx
```

```python
from oxoffice.xlsx import Workbook
wb = Workbook(sheets=["Data", "Notes"])            # or Workbook() for one empty "Sheet1"
data = wb.sheet("Data")
data.write("A1", [["Region", "Sales"], ["North", 1200.5], ["South", 980]])
data.set_style("A1:B1", bold=True)
data.set_column_width("A:B", 16)
data.freeze_panes("A2")                            # the header row stays in view
extra = wb.add_sheet("Summary")
extra.set_formula("B1", "SUM(Data!B2:B3)")
wb.save("built.xlsx")
formatted = Workbook("formatted.xlsx")
assert [s.name for s in formatted.sheets] == ["Data", "Summary"]
assert formatted.sheet("Data").values("A1:B3")[1] == ["North", 1200.5]
assert formatted.sheet("Summary").cell("B1").formula == "SUM(Data!B2:B3)"
assert Workbook("built.xlsx").sheet("Data").cell("A1").style.font.bold
```

## Spilling formulas

```bash
oxoffice xlsx set built.xlsx D1 "SORT(A2:A3)" --formula --spill-range D1:D2 --sheet Data -o spilled.xlsx
```

```python
from oxoffice.xlsx import Workbook
spilled = Workbook("spilled.xlsx").sheet("Data").cell("D1")
assert spilled.formula == "SORT(A2:A3)" and spilled.formula_kind == "array" and spilled.array_range == "D1:D2"
```

A calculated formula needs no range: the evaluator sizes it from its result, so Google Sheets spills it too.
`TEXTSPLIT`, `EXPAND`, `MAP`, `BYROW`, `REDUCE`, `SCAN`, `MAKEARRAY`, `GROUPBY` and `PIVOTBY` are calculated.

```bash
oxoffice xlsx set built.xlsx F1 'TEXTSPLIT("a,b,c",",")' --formula --spill --sheet Data -o split.xlsx
```

```python
from oxoffice.xlsx import Workbook
wb = Workbook("split.xlsx")
split = wb.sheet("Data").cell("F1")
assert split.array_range == "F1:H1" and wb.sheet("Data").values("F1:H1") == [["a", "b", "c"]]
ws = wb.sheet("Data")
ws.set_formula("F3", "MAKEARRAY(2,2,LAMBDA(r,c,r*c))", spill=True)
assert ws.cell("F3").array_range == "F3:G4" and ws.values("F3:G4") == [[1.0, 2.0], [2.0, 4.0]]
wb.save("split-py.xlsx")
```

## A password-protected workbook

The password comes from the user, in the environment of the command: never an argument (it would stay in the shell
history), never written into a file that is kept. `--encrypt` protects the file the command writes, with
`OXOFFICE_NEW_PASSWORD` when it is set, else `OXOFFICE_PASSWORD`. A file opened with a password is written with the same one;
`--decrypt` writes it plain.

```bash
OXOFFICE_PASSWORD="correct horse" oxoffice xlsx set built.xlsx D5 7 --sheet Data --encrypt -o locked.xlsx
OXOFFICE_PASSWORD="correct horse" oxoffice xlsx csv locked.xlsx --sheet Data
OXOFFICE_PASSWORD="correct horse" OXOFFICE_NEW_PASSWORD="battery staple" oxoffice xlsx set locked.xlsx D6 8 --sheet Data --encrypt -o relocked.xlsx
```

```python
from oxoffice.xlsx import Workbook
wb = Workbook.open_encrypted("locked.xlsx", "correct horse")
wb.sheet("Data").set_value("D7", 9)
wb.save_encrypted("locked-py.xlsx", "correct horse")             # `save` writes the same password too; `remove_password()` first for a plain file
data = wb.to_encrypted_bytes("correct horse")                    # or the bytes; `Workbook.from_encrypted_bytes(data, pw)` reads them
```

## Values for another reader (LibreOffice, pandas)

```bash
oxoffice xlsx set budget.xlsx C4 3 --sheet Budget -o kept.xlsx                         # the Totals are calculated and stored
oxoffice xlsx set budget.xlsx C4 3 --sheet Budget -o dropped.xlsx --drop-cached-values    # every cached value is emptied
oxoffice xlsx inspect dropped.xlsx
```

```python
from oxoffice.xlsx import Workbook
kept, dropped = Workbook("kept.xlsx").sheet("Budget"), Workbook("dropped.xlsx").sheet("Budget")
assert kept.cell("E4").value == 12600.0 and kept.cell("E12").value == 65847.0   # pandas reads these as they are
assert dropped.cell("E4").value is None and dropped.cell("E12").value is None   # LibreOffice computes them on open
assert dropped.cell("E4").formula == "C4*D4" and dropped.cell("C4").value == 3.0
wb = Workbook("budget.xlsx")
assert Workbook.from_bytes(wb.to_bytes()).sheet("Budget").cell("E4").value == 8400.0
assert Workbook.from_bytes(wb.to_bytes(drop_cached_values=True)).sheet("Budget").cell("E4").value is None
```

## Calculated values, and what is skipped

```bash
oxoffice xlsx calc qty.xlsx                                            # "11 formulas checked, 0 differ, 0 skipped"
oxoffice xlsx set budget.xlsx J4 "STDEV(C4:C11)" --formula --sheet Budget -o skipped.xlsx 2> skipped.txt   # not a supported function
oxoffice xlsx calc skipped.xlsx --json > calc.json                     # skipped: Budget!J4, "STDEV is not computed yet"
oxoffice xlsx calc edited.xlsx --now 2026-03-01T09:00:00 -o computed.xlsx   # writes the computed values (a file from another program: do this first)
```

```python
import json
from oxoffice.xlsx import Workbook
assert "STDEV" in open("skipped.txt", encoding="utf-8").read()                 # the CLI says so on stderr
assert [(c["sheet"], c["cell"]) for c in json.load(open("calc.json", encoding="utf-8"))["skipped"]] == [("Budget", "J4")]
wb = Workbook("budget.xlsx")
ws = wb.sheet("Budget")
ws.set_formula("J4", "STDEV(C4:C11)")               # outside the supported functions: skipped, no value
ws.set_formula("J5", "J4*2")                        # reads a skipped formula: skipped too
ws.set_formula("J6", "SUMIF(B4:B11,\"Field\",E4:E11)+SUM(C4:C5)")   # supported: calculated at once
assert ws.cell("J6").value == 8400.0 + 3726.0 + 14.0
ws.set_formula("J7", "IF(ISFORMULA(E4),FORMULATEXT(E4),\"typed\")")   # the information functions are calculated too
assert ws.cell("J7").value == "=C4*D4"
result = wb.recalculate()                           # computed, changed, skipped, cycles
assert [ref for ref, reason in result.skipped] == ["Budget!J4", "Budget!J5"] and not result.cycles
assert ws.cell("J4").value is None                  # never quote a skipped cell
wb.set_session_calculation("manual")                # edits keep their cached values until recalculate()
ws.set_value("C5", 1)
assert ws.cell("E5").value == 3726.0                # the old value
wb.recalculate()
assert ws.cell("E5").value == 310.5
wb.set_session_calculation("automatic")             # the file keeps its mode; wb.calculation = "manual" saves it
assert Workbook("computed.xlsx").sheet("Budget").cell("E4").value == 12600.0
```

## Sheets, rows and columns

```bash
oxoffice xlsx sheet budget.xlsx rename "Q1 notes" Notes -o renamed.xlsx           # every formula, name and chart that reads it follows
oxoffice xlsx sheet renamed.xlsx add Summary --at 1 -o added.xlsx
oxoffice xlsx sheet added.xlsx hide Summary -o hidden.xlsx                        # also move Notes --to 3, show, remove
oxoffice xlsx insert-rows budget.xlsx 6:7 --sheet Budget -o inserted.xlsx         # also delete-rows, insert-columns, delete-columns
oxoffice xlsx diff budget.xlsx inserted.xlsx > diff-rows.txt                      # "6:7 rows_inserted": the rows below are not all changes
oxoffice xlsx sheet edited.xlsx remove "Q1 notes" -o gone.xlsx                    # what read it shows #REF!, values included
```

```python
from oxoffice.xlsx import Workbook
renamed = Workbook("renamed.xlsx")
assert [s.name for s in renamed.sheets] == ["Budget", "Notes"]
assert renamed.sheet("Notes").cell("B2").formula == "VLOOKUP(B1,Budget!A4:E11,5,FALSE)"
hidden = Workbook("hidden.xlsx")
assert [(s.name, s.state) for s in hidden.sheets] == [("Summary", "hidden"), ("Budget", "visible"), ("Notes", "visible")]
inserted = Workbook("inserted.xlsx")
assert inserted.sheet("Budget").cell("E14").formula == "SUM(E4:E13)"            # the total follows
assert inserted.sheet("Q1 notes").cell("B2").formula == "VLOOKUP(B1,Budget!A4:E13,5,FALSE)"   # so does another sheet
assert "rows_inserted" in open("diff-rows.txt", encoding="utf-8").read()
assert Workbook("gone.xlsx").sheet("Summary").cell("B2").formula == "#REF!*2"
assert Workbook("gone.xlsx").sheet("Summary").cell("B2").value == "#REF!"
wb = Workbook("budget.xlsx")
wb.add_sheet("Summary", at=0)                       # at a position; rename_sheet, remove_sheet, move_sheet(name, to)
wb.sheet("Q1 notes").hide()                         # show(), or hide(very=True)
ws = wb.sheet("Budget")
ws.delete_columns("B")                              # the Team column: Qty is now B, Total D
assert ws.cell("D12").formula == "SUM(D4:D11)" and ws.cell("D4").formula == "B4*C4" and ws.cell("D4").value == 8400.0
ws.insert_columns("B")
assert ws.cell("E12").formula == "SUM(E4:E11)"
ws.insert_rows("5:6")                               # two rows before row 5, with the formats of row 4
assert ws.cell("E14").formula == "SUM(E4:E13)" and ws.cell("A7").value == "Soil samples"
wb.save("restructured.xlsx")
```

## Names, tables, validation, conditional formats

```bash
cat > objects.json <<'JSON'
[
  {"sheet": "Budget", "define_name": "TaxRate", "refers_to": "0.2"},
  {"define_name": "Lines", "refers_to": "Budget!$A$4:$H$11"},
  {"add_table": "Costs", "range": "A3:H11", "style": "TableStyleMedium2"},
  {"validation": "H4:H11", "type": "list", "value": "Done,Open,Planned"},
  {"validation": "C4:C11", "type": "whole", "between": [0, 500], "error_message": "A whole number up to 500"},
  {"conditional_format": "E4:E11", "rule": "cellIs", "operator": "greaterThan", "value": "10000", "style": {"bold": true, "fill": "FFC7CE"}},
  {"conditional_format": "D4:D11", "rule": "dataBar", "color": "638EC6", "thresholds": [0, "max"], "threshold_type": "num"}
]
JSON
oxoffice xlsx edit budget.xlsx --map objects.json -o objects.xlsx
oxoffice xlsx names objects.xlsx
oxoffice xlsx tables objects.xlsx --json > tables.json
```

```python
import json
from oxoffice.xlsx import Workbook
wb = Workbook("objects.xlsx")
assert sorted((n.name, n.refers_to) for n in wb.names) == [("Lines", "Budget!$A$4:$H$11"), ("TaxRate", "0.2")]
ws = wb.sheet("Budget")
assert [(v.range, v.type) for v in ws.validations] == [("H4:H11", "list"), ("C4:C11", "whole")]
assert [(c.range, c.rule) for c in ws.conditional_formats] == [("E4:E11", "cellIs"), ("D4:D11", "dataBar")]
assert ws.conditional_formats[1].thresholds == ["0", "max"]   # the bar starts at 0, not at the lowest value
assert json.load(open("tables.json", encoding="utf-8"))["tables"][0]["name"] == "Costs"

sales = Workbook(sheets=["Sales"])
data = sales.sheet("Sales")
data.write("A1", [["Region", "Qty", "Amount"], ["North", 12, 1200.5], ["South", 7, 980], ["East", 30, 4410.25]])
data.add_table("Orders", "A1:C4", style="TableStyleMedium9", totals_row=True)   # the first row names the columns
assert data.cell("A5").value == "Total" and data.cell("C5").formula == "SUBTOTAL(109,Orders[Amount])"
assert data.cell("C5").value == 6590.75              # the totals row is calculated
data.set_formula("E1", "SUM(Orders[Amount])")        # structured references read the table
assert data.cell("E1").value == 6590.75
data.set_table_style("Orders", "TableStyleLight9")
data.set_validation("B2:B4", "whole", between=(0, 500), error_message="Up to 500")
data.set_validation("A2:A4", "list", value="North,South,East,West")
data.add_conditional_format("C2:C4", "cellIs", operator="lessThan", value=1000, fill="FFC7CE", bold=True)
data.add_conditional_format("B2:B4", "colorScale", colors=["F8696B", "63BE7B"])
# White at 0 between the lowest and highest values, not at the median
data.add_conditional_format("C2:C4", "colorScale", colors=["63BE7B", "FFFFFF", "F8696B"],
                            thresholds=["min", 0, "max"], threshold_type="num")
sales.define_name("Amounts", "Sales!$C$2:$C$4")
sales.save("sales.xlsx")
check = Workbook("sales.xlsx").sheet("Sales")
assert [t.name for t in check.tables] == ["Orders"] and check.tables[0].style == "TableStyleLight9"
assert len(check.validations) == 2 and len(check.conditional_formats) == 3
scale = next(c for c in check.conditional_formats if (c.range, c.rule) == ("C2:C4", "colorScale"))
assert (scale.threshold_type, scale.thresholds) == ("num", ["min", "0", "max"])
```

## Notes and threads

```bash
oxoffice xlsx comment budget.xlsx edit D6 "Quote valid until April." --sheet Budget -o note-edited.xlsx   # a note's text
oxoffice xlsx comment budget.xlsx add B4 "Check the unit" --author Ann --sheet Budget -o note-added.xlsx
oxoffice xlsx comment budget.xlsx add B5 "A longer definition, in a wider box" --width 300 --height 150 --sheet Budget -o note-sized.xlsx
oxoffice xlsx comment budget.xlsx thread E4 "Is 3 right?" --author Ann --at "2026-11-23 09:10" --sheet Budget -o thread.xlsx
oxoffice xlsx comment thread.xlsx reply E4 "Yes, three." --author Bob --at "2026-11-23 10:00" --sheet Budget -o reply.xlsx
oxoffice xlsx comment reply.xlsx resolve E4 --sheet Budget -o resolved.xlsx                      # also reopen, remove
oxoffice xlsx comments resolved.xlsx --sheet Budget
```

```python
from oxoffice.xlsx import Workbook
import datetime
by_ref = lambda path: {c.ref: c for c in Workbook(path).sheet("Budget").comments}
assert by_ref("note-edited.xlsx")["D6"].text == "Quote valid until April." and by_ref("note-edited.xlsx")["D6"].author == "Ada"
assert by_ref("note-added.xlsx")["B4"].kind == "note"
assert by_ref("note-sized.xlsx")["B5"].text == "A longer definition, in a wider box"
done = by_ref("resolved.xlsx")["E4"]
assert done.kind == "thread" and done.resolved and [r.text for r in done.replies] == ["Yes, three."]
wb = Workbook("budget.xlsx")
ws = wb.sheet("Budget")
ws.edit_comment("E12", "Checked against the signed budget.")      # the note's text; its author stays
ws.add_thread("F4", "Ann", "Is the date firm?", at=datetime.datetime(2026, 11, 23, 9, 10))
ws.reply("F4", "Bob", "Until March.", at=datetime.datetime(2026, 11, 23, 10, 0))
ws.add_note("G4", "Ann", "A long definition. " * 10, width=300, height=150)   # points; the default box is 108 x 59.25
ws.set_note_size("E12", 200, 80)                                  # resize a note already there
wb.save("comments.xlsx")
written = {c.ref: c for c in Workbook("comments.xlsx").sheet("Budget").comments}
assert written["E12"].text == "Checked against the signed budget." and written["F4"].replies[0].author == "Bob"
```

Google Sheets saves a thread of an `.xlsx` as a note in a text form of its own (written by hand here). oxoffice reads
it as the thread it was; `repair_threads` gives it back to Excel.

```python
from oxoffice.xlsx import Workbook
wb = Workbook("budget.xlsx")
wb.sheet("Budget").add_note("E4", "Google", "======\nAnn    (2026-11-23 09:10:00)\nIs 3 right?\n------\nBob    (2026-11-23 10:00:00)\nYes, three.")
wb.save("google-saved.xlsx")
wb = Workbook("google-saved.xlsx")
thread = {c.ref: c for c in wb.sheet("Budget").comments}["E4"]
assert (thread.kind, thread.author, [r.text for r in thread.replies]) == ("thread", "Ann", ["Yes, three."])
assert wb.repair_threads() == 1 and wb.repair_threads() == 0      # the notes D6 and E12 stay notes
wb.save("repaired.xlsx")
```

```bash
oxoffice xlsx repair-threads google-saved.xlsx -o repaired-cli.xlsx
oxoffice xlsx comments repaired-cli.xlsx --sheet Budget
```

## Hyperlinks, rich text, grid lines, tab colour, page setup

```bash
cat > look.json <<'JSON'
[
  {"sheet": "Budget", "hyperlink": "A4", "target": "https://example.org/survey", "tooltip": "The survey brief"},
  {"cell": "J4", "value": "Notes"},
  {"hyperlink": "J4", "location": "'Q1 notes'!A1"},
  {"cell": "J5", "rich_text": ["Due ", {"text": "soon", "bold": true, "font_color": "C00000"}]},
  {"show_gridlines": false},
  {"tab_color": "1F77B4"},
  {"page_setup": {"paper_size": 9, "orientation": "landscape", "fit_to_width": 1, "fit_to_height": 0}}
]
JSON
oxoffice xlsx edit budget.xlsx --map look.json -o look.xlsx
oxoffice xlsx cells look.xlsx A4:J5 --sheet Budget --json > look-cells.json          # `hyperlink` on a linked cell, `runs` on a rich one
oxoffice xlsx inspect --json look.xlsx > look-inspect.json                           # `show_gridlines`, `tab_color`, `page_setup`
```

```python
import json
from oxoffice.xlsx import Workbook
ws = Workbook("look.xlsx").sheet("Budget")
assert ws.cell("A4").hyperlink.target == "https://example.org/survey" and ws.cell("A4").value == "Survey of the river bank"
assert ws.cell("J4").hyperlink.location == "'Q1 notes'!A1" and [h.range for h in ws.hyperlinks] == ["A4", "J4"]
assert [(r.text, r.font.bold) for r in ws.cell("J5").runs] == [("Due ", False), ("soon", True)] and ws.cell("J5").value == "Due soon"
assert ws.show_gridlines is False and ws.tab_color == "1F77B4"
assert (ws.page_setup.paper_size, ws.page_setup.orientation, ws.page_setup.fit_to_width, ws.page_setup.fit_to_height) == (9, "landscape", 1, 0)
sheet = json.load(open("look-inspect.json", encoding="utf-8"))["sheets"][0]
assert sheet["show_gridlines"] is False and sheet["tab_color"] == "1F77B4" and sheet["page_setup"]["orientation"] == "landscape"
cells = {c["ref"]: c for c in json.load(open("look-cells.json", encoding="utf-8"))["cells"]}
assert cells["A4"]["hyperlink"]["target"] == "https://example.org/survey" and cells["J5"]["runs"][1]["font"]["bold"]

wb = Workbook("budget.xlsx")
ws = wb.sheet("Budget")
ws.set_hyperlink("A5", "mailto:ann@example.org", tooltip="Write to Ann")   # the cell's text and look stay as they are
ws.set_hyperlink("A6", location="'Q1 notes'!B2")                           # a place of the workbook
ws.remove_hyperlink("A6")
ws.set_rich_text("J6", ["Total ", ("checked", {"italic": True}), " twice"]) # a str, or (text, parts)
ws.set_rich_text("J7", ws.cell("J6").runs)                                   # what `Cell.runs` gives copies rich text
ws.show_gridlines = False
ws.tab_color = "1F77B4"                                                      # None removes it
ws.set_page_setup(paper_size=1, orientation="portrait", scale=80)            # scale or fit_to_width / fit_to_height, not both
wb.save("look-py.xlsx")
done = Workbook("look-py.xlsx").sheet("Budget")
assert [h.range for h in done.hyperlinks] == ["A5"] and done.cell("A5").hyperlink.tooltip == "Write to Ann"
assert done.cell("J7").value == "Total checked twice" and done.cell("J7").runs[1].font.italic
assert done.page_setup.scale == 80 and not done.page_setup.fit_to_page and done.page_setup.paper_size == 1
try:
    ws.set_page_setup(scale=80, fit_to_width=1)
except ValueError as error:
    print("refused:", error)
```

## Borders, copied styles, print setup, document properties

```bash
cat > print.json <<'JSON'
[
  {"sheet": "Budget", "range": "A12:E12", "style": {"bold": true, "border_top": "thin", "border_bottom": "double", "border_bottom_color": "1F3864"}},
  {"range": "A4:A11", "style": {"indent": 1}},
  {"range": "A3:H3", "style": {"text_rotation": 45}},
  {"copy_style": "A3", "to": "J3:L3"},
  {"page_setup": {"odd_header": "&CFootbridge budget", "odd_footer": "&RPage &P of &N"}},
  {"print_area": "A1:H14"},
  {"print_titles": {"rows": "1:3"}},
  {"active_sheet": "Q1 notes"},
  {"core_properties": {"title": "Footbridge budget", "author": "Ada"}},
  {"app_properties": {"company": "Acme"}},
  {"custom_property": "Project", "value": "Falcon"}
]
JSON
oxoffice xlsx edit budget.xlsx --map print.json -o print.xlsx
oxoffice xlsx inspect --json print.xlsx > print-inspect.json                  # active_sheet, metadata, custom_properties, used_range_including_styled
oxoffice xlsx cells print.xlsx J3:L3 --sheet Budget --styled > print-styled.txt   # the empty cells that carry the copied style
```

```python
import json
from oxoffice.xlsx import Workbook, XlsxError
wb = Workbook("print.xlsx")
ws = wb.sheet("Budget")
total = ws.cell("A12").style.border
assert total.top.style == "thin" and total.bottom.style == "double" and total.bottom.color.rgb == "1F3864"
assert total.left.style == "none"                                          # the sides no key named are as they were
assert ws.cell("A4").style.alignment.indent == 1 and ws.cell("J3").style.alignment.text_rotation == 45   # copy_style
assert ws.page_setup.header_footer.odd_footer == "&RPage &P of &N" and ws.page_setup.print_area == "Budget!$A$1:$H$14"
assert ws.page_setup.print_titles == "Budget!$1:$3" and wb.active_sheet.name == "Q1 notes"
assert wb.core_properties.title == "Footbridge budget" and wb.app_properties.company == "Acme"
assert wb.custom_properties.get("Project").value == "Falcon"
assert ws.used_range == "A1:H12" and ws.used_range_including_styled == "A1:L12"      # J3:L3 hold a style and no value
assert {c.ref for c in ws.cells("A1:L20", include_styled=True)} - {c.ref for c in ws.cells("A1:L20")} >= {"J3", "K3", "L3"}
info = json.load(open("print-inspect.json", encoding="utf-8"))
assert info["active_sheet"] == "Q1 notes" and info["metadata"]["title"] == "Footbridge budget"
assert info["sheets"][0]["used_range_including_styled"] == "A1:L12" and open("print-styled.txt", encoding="utf-8").read().startswith("J3\t")

wb = Workbook("budget.xlsx")
ws = wb.sheet("Budget")
ws.set_style("A12:E12", border_top="thin", border_bottom="double", border_bottom_color="1F3864")   # one side at a time
ws.set_style("B4:B11", indent=2, font_color="auto", fill="none")          # parts back to their default
ws.set_style("A3:H3", reset=["fill", "border"], text_rotation=45)          # whole parts back, then the keys
ws.copy_style("A3", "J3:L3")                                               # the whole style of a cell, also from another sheet
ws.set_page_setup(odd_footer="&CPage &P", different_first=True, first_footer="&CFootbridge")
ws.set_print_area(["A1:H14", "J1:L14"])
ws.set_print_titles(rows="1:3", columns="A:A")
wb.active_sheet = "Q1 notes"                                               # a sheet, its name or its 0-based position
wb.core_properties.title = "Footbridge budget"
wb.app_properties.company = "Acme"
wb.custom_properties.set("Project", "Falcon")                              # a str, int, float, bool or datetime
wb.save("print-py.xlsx")
done = Workbook("print-py.xlsx")
assert done.sheet("Budget").page_setup.print_area == "Budget!$A$1:$H$14,Budget!$J$1:$L$14"
assert done.sheet("Budget").page_setup.print_titles == "Budget!$A:$A,Budget!$1:$3"
assert done.sheet("Budget").cell("K3").style.alignment.text_rotation == 45 and done.active_sheet.name == "Q1 notes"
assert done.sheet("Budget").page_setup.header_footer.different_first and done.core_properties.title == "Footbridge budget"
try:
    wb.define_name("_xlnm.Print_Area", "Budget!$A$1:$B$2", scope="Budget")   # the built-in names have their own setters
except XlsxError as error:
    print("refused:", error)
```

## Copy rows, tile a style, read styles compactly

`ledger.xlsx` is the budget on one sheet, `Ledger`, with a list validation on H4:H11, a conditional format on E4:E11 and
rows 4 to 11 at 18 points, and a running balance in column I.

```bash
oxoffice xlsx copy-rows ledger.xlsx 11 --to 12 --sheet Ledger -o copy-cli.xlsx              # a copy of row 11, inserted below it
oxoffice xlsx copy-rows ledger.xlsx 3:12 --to 15 --formats-only --sheet Ledger -o formats-cli.xlsx
cat > copy.json <<'JSON'
[{"sheet": "Ledger", "copy_rows": "4:5", "to": "6"},
 {"conditional_format": "A4:A5", "rule": "expression", "formula": "$B4=\"Build\"", "stop_if_true": true, "style": {"fill": "E2EFDA"}}]
JSON
oxoffice xlsx edit ledger.xlsx --map copy.json -o copy-map.xlsx
oxoffice xlsx cells ledger.xlsx A3:D4 --sheet Ledger --json --compact > compact.json        # one cell per line, the style flat
oxoffice xlsx render ledger.xlsx --sheet Ledger --pages 1 --dpi 60 --locale fr-FR -o pages-fr   # 61 647,00 and 06/02/2026
oxoffice xlsx convert ledger.xlsx -t pdf --sheet Ledger --locale de-DE -o ledger-de.pdf
```

```python
import json
from oxoffice.xlsx import Workbook
wb = Workbook("ledger.xlsx")
ws = wb.sheet("Ledger")
ws.copy_rows("5:6", to="12")                          # inserted before row 12: formulas shift, styles, heights, rules follow
assert ws.cell("E12").formula == "C12*D12" and ws.cell("E13").formula == "C13*D13" and ws.cell("A12").value == "Soil samples"
assert ws.cell("E14").formula == "SUM(E4:E11)"        # the Total row moved to 14: a sum that ended on row 11 is not widened
assert [v.range for v in ws.validations] == ["H4:H13"] and [c.range for c in ws.conditional_formats] == ["E4:E13"]   # one rule over rows 4-13
assert [r.height for r in ws.row_dimensions if r.row in (11, 12)] == [18.0, 18.0]            # the copies kept their 18 points (0-based rows)
ws.copy_rows("4", to="20", insert=False)              # written over row 20: whole rows replaced
assert ws.cell("A20").value == "Survey of the river bank" and ws.cell("E20").formula == "C20*D20"
ws.copy_rows("3:4", to="25", contents=False)          # formats only: no value or formula in the new rows
assert ws.cell("A25").value is None and ws.cell("A25").style.font.bold and ws.cell("D26").number_format == "#,##0.00"
ws.copy_style("A3:C3", "E30:J31")                     # a range tiles: the same shape or a whole multiple
assert ws.cell("H30").style.font.bold and ws.cell("H31").style.fill.foreground.rgb == "D9E1F2"
ws.add_conditional_format("A4:A11", "expression", formula='$B4="Build"', fill="E2EFDA", border_bottom="thin", stop_if_true=True)
wb.save("copied.xlsx")
check = Workbook("copied.xlsx").sheet("Ledger")
rule = [c for c in check.conditional_formats if c.rule == "expression"][-1]
assert rule.stop_if_true and rule.style["border_bottom"] == "thin"                           # the border reads back too
copy = Workbook("copy-cli.xlsx").sheet("Ledger")
assert copy.cell("A11").value == copy.cell("A12").value == "Site cleanup" and copy.cell("I12").formula == "I11+E12"
assert copy.cell("E13").formula == "SUM(E4:E11)"        # the copy is below the last line: the sum is not widened
formats = Workbook("formats-cli.xlsx").sheet("Ledger")
assert formats.cell("A15").value is None and formats.cell("A15").style.font.bold and formats.cell("E15").formula is None   # formats only: rows 15-24 are empty
assert Workbook("copy-map.xlsx").sheet("Ledger").cell("A6").value == "Survey of the river bank"
compact = [json.loads(line.strip().rstrip(",")) for line in open("compact.json", encoding="utf-8") if line.strip().startswith('{"ref"')]
assert compact[0]["style"] == {"bold": True, "border": "thin", "fill": "D9E1F2", "font_name": "Calibri", "font_size": 11.0}
header = ws.cell("A3").style.to_dict(compact=True)    # the same dict in Python; to_dict() is the nested record of --json
assert header == compact[0]["style"] and header["bold"] and set(ws.cell("A3").style.to_dict()) >= {"font", "fill", "border"}
ws.set_style("A30:C30", **header)                     # the compact record goes back through set_style
assert Workbook("ledger.xlsx").to_pdf(locale="fr-FR") != Workbook("ledger.xlsx").to_pdf(locale="en-US")
assert open("pages-fr/ledger_page1.png", "rb").read(4) == b"\x89PNG" and open("ledger-de.pdf", "rb").read(4) == b"%PDF"
```

## Merge, group, freeze, filter, sort, autofit, widths

```bash
oxoffice xlsx merge budget.xlsx A13:D13 --sheet Budget -o merged-cells.xlsx
oxoffice xlsx rows budget.xlsx 4:5 group --sheet Budget -o grouped.xlsx                  # also hide, show, collapse, level N, height H
oxoffice xlsx panes budget.xlsx freeze B4 --sheet Budget -o frozen.xlsx                  # also split X Y, remove
oxoffice xlsx columns budget.xlsx A:B autofit --sheet Budget -o fitted.xlsx              # the width the cells need
oxoffice xlsx filter budget.xlsx set A3:H11 --sheet Budget -o filter-set.xlsx             # the first row is the header; no row is hidden yet
oxoffice xlsx filter filter-set.xlsx where C --gt 4 --and --lt 50 --sheet Budget -o filtered.xlsx   # Qty over 4 and under 50: the other rows hide
oxoffice xlsx filter filter-set.xlsx where F --gt 50000 --sheet Budget -o filtered-formula.xlsx   # F holds formulas: fine right after `filter set`
oxoffice xlsx sort budget.xlsx A3:H11 --header --by E:desc --sheet Budget -o sorted.xlsx
oxoffice xlsx grid fitted.xlsx --sheet Budget --json > grid-fitted.json                         # widths in characters, heights in points, hidden rows
```

```python
import json
from oxoffice.xlsx import Compare, Workbook
grid = json.load(open("grid-fitted.json", encoding="utf-8"))
assert grid["sheets"][0]["name"] == "Budget"
sorted_sheet = Workbook("sorted.xlsx").sheet("Budget")
assert sorted_sheet.values("A4:A5") == [["Pier design"], ["Deck design"]]            # 18,500 then 14,250
assert sorted_sheet.cell("E4").formula == "C4*D4"                                    # formulas move as copies
assert Workbook("grouped.xlsx").sheet("Budget").row_dimension("4:5").outline_level == 1
assert Workbook("frozen.xlsx").sheet("Budget").panes.columns == 1

wb = Workbook("budget.xlsx")
ws = wb.sheet("Budget")
ws.merge("A13:D13")                                 # the top-left cell keeps its content
ws.group_rows("4:5"); ws.freeze_panes("B4")
ws.set_autofilter("A3:H11")                         # the first row is the header
outcome = ws.set_filter("E", Compare(">", 5000).and_("<", 20000))   # hides the rows that do not pass, now
assert outcome.hidden == 4 and len(ws.hidden_rows) == 4          # a SUBTOTAL leaves them out
ws.clear_filter()
ws.sort("A3:H11", by=["B", ("E", "desc")], header=True)   # by Team, then Total, largest first
assert ws.values("A4:B5") == [["Permit fees", "Admin"], ["Crane hire", "Build"]]
widths = ws.autofit_columns("A:B", min=8, max=40)   # {"A": ..., "B": ...} in characters
assert set(widths) == {"A", "B"} and ws.column_dimension("A").custom_width
heights = ws.autofit_rows("4:11")
ws.set_column_width("A:B", 30)                      # or set one by hand
wb.save("layout.xlsx")
```

## Compare two workbooks

```bash
oxoffice xlsx diff budget.xlsx qty.xlsx                    # sheets, cells, formulas, comments, merges, inserted rows
oxoffice xlsx diff budget.xlsx qty.xlsx --json > diff.json
oxoffice xlsx diff budget.xlsx budget.xlsx --exit-code     # exit 0: nothing changed (1 when they differ)
oxoffice xlsx diff budget.xlsx qty.xlsx --form             # also the form: styles, widths, heights, validations, conditional formats, note boxes
```

```python
from oxoffice.xlsx import diff
changes = diff("budget.xlsx", "qty.xlsx")
assert {(c.ref, c.kind) for c in changes.cells if c.kind == "value"} >= {("C4", "value"), ("E4", "value")}
assert changes and changes.summary.cells > 0 and not diff("budget.xlsx", "budget.xlsx")
assert "C4" in changes.to_json()
```

## The keys of the JSON outputs

What an agent parses: the address of a cell is `ref`, a style is nested, a diff lists cells, rows and sheets.

```bash
oxoffice xlsx cells budget.xlsx A3:E4 --sheet Budget --json > keys-cells.json
oxoffice xlsx inspect budget.xlsx --json > keys-inspect.json
oxoffice xlsx insert-rows budget.xlsx 12 --sheet Budget -o keys-rows.xlsx
oxoffice xlsx diff budget.xlsx keys-rows.xlsx --json > keys-diff.json
oxoffice xlsx grid ledger.xlsx --sheet Ledger --json > keys-grid.json
oxoffice xlsx render ledger.xlsx --sheet Ledger --pages 1 --dpi 40 -o keys-pages --json > keys-render.json
```

```python
import json
load = lambda name: json.load(open(name, encoding="utf-8"))
cells = load("keys-cells.json")
assert set(cells) == {"cells", "merged", "name", "range", "schema", "sheet"}
header, total = cells["cells"][0], cells["cells"][-1]
assert header["ref"] == "A3" and header["value"] == "Item" and total["ref"] == "E4" and total["formula"] == "C4*D4"
assert set(header["style"]) == {"alignment", "border", "fill", "font", "number_format", "protection", "style_name", "font_size_inherited"}
assert header["style"]["font"]["bold"] is True and header["style"]["fill"]["foreground"]["rgb"] == "D9E1F2"
assert header["style"]["border"]["bottom"]["style"] == "thin" and header["style"]["alignment"]["horizontal"] == "general"
sheet = load("keys-inspect.json")["sheets"][0]
assert (sheet["name"], sheet["used_range"], set(sheet["objects"])) == (
    "Budget", "A1:H12", {"conditional_formats", "hyperlinks", "tables", "validations"})
diff = load("keys-diff.json")
assert set(diff) == {"cells", "comments", "merges", "rows", "schema", "sheets", "summary"}
assert diff["rows"] == [{"count": 1, "first": 12, "kind": "rows_inserted", "sheet": "Budget"}]
assert diff["cells"] == [] and diff["summary"]["rows"] == 1 and diff["summary"]["truncated"] is False   # the rows below are not changes
grid = load("keys-grid.json")["sheets"][0]
assert (grid["name"], grid["rows"][0]["row"], grid["rows"][0]["height"]) == ("Ledger", 4, 18.0)   # rows count from 1 here
assert load("keys-render.json")["outputs"][0]["path"].endswith("ledger_page1.png")
from oxoffice.xlsx import Workbook
ledger = Workbook("ledger.xlsx").sheet("Ledger")
assert ledger.row_dimensions[0].row == 3 and ledger.cell("A3").style.fill.foreground.rgb == "D9E1F2"   # from 0 in Python
assert ledger.cell("A4").style.fill.foreground is None                                                # no fill: None
try:
    ledger.cell("A3").style["font"]
except TypeError as error:
    print("a Style is an object:", error)
```

## Render to PDF and PNG

```bash
oxoffice xlsx convert budget.xlsx -t pdf -o budget.pdf 2> render-notes.txt             # every visible sheet, on its own paper
oxoffice xlsx convert budget.xlsx -t png --pages 1 --dpi 100 -o page.png
oxoffice xlsx render budget.xlsx --pages 1 -o pages --dpi 80                           # pages/budget_page1.png
oxoffice xlsx convert dropped.xlsx -t png --pages 1 --dpi 100 -o dropped-page.png      # no cached values: calculated first, as drawn from kept.xlsx
```

```python
from oxoffice.xlsx import Workbook
wb = Workbook("budget.xlsx")
pdf = wb.to_pdf()                                    # bytes; sheets=["Budget"] for one sheet
assert pdf.startswith(b"%PDF") and wb.page_count() >= 1
png = wb.render_page_to_png(0, dpi=100)              # page 0, None past the last page
assert png[:4] == b"\x89PNG" and wb.render_page_to_png(99) is None
open("budget-page.png", "wb").write(png)             # look at it before saying the layout is right
assert open("budget.pdf", "rb").read(4) == b"%PDF" and open("page.png", "rb").read(4) == b"\x89PNG"
dropped, kept = Workbook("dropped.xlsx"), Workbook("kept.xlsx")      # formulas without values, and with them
assert dropped.render_page_to_png(0, dpi=100) == kept.render_page_to_png(0, dpi=100) == open("dropped-page.png", "rb").read()
assert dropped.sheet("Budget").cell("E4").value is None            # a copy was calculated: the workbook is as it was
```
