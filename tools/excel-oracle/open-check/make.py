#!/usr/bin/env python3
"""k12: write the open-check workbooks with oxoffice (the #724 features) into probes/ and checks.tsv.

Run (from this folder):
    python make.py [corpus-dir]   (default: tests/corpus/files/excel of this repo)
with a venv that has the oxoffice wheel (maturin develop). Every file is reopened with oxoffice itself.

checks.tsv: file <TAB> sheet <TAB> cell <TAB> expected. The expected value is either written by hand here (E = a
known number or text) or, when None is given, what the oxoffice evaluator stored after recalculate(everything=True):
there Excel disagreeing is a finding about the evaluator. Booleans are TRUE/FALSE, errors their #CODE.
Things the API cannot write are listed in NOT_WRITABLE (printed at the end and written to not-writable.txt).
"""
import datetime as dt
import os
import sys

import oxoffice.xlsx as X
from oxoffice.xlsx import Blanks, Compare, Formula, NonBlanks, Values, Workbook

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "probes")
CORPUS = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "..", "..", "..", "tests", "corpus", "files", "excel")
os.makedirs(OUT, exist_ok=True)

CHECKS = []  # (file, sheet, cell, expected or None)
NOT_WRITABLE = []
D = dt.date


def chk(name, sheet, cell, expected=None):
    CHECKS.append((name, sheet, cell, expected))


def header(ws, row, names, col="A"):
    ws.write(f"{col}{row}", [list(names)])
    last = chr(ord(col) + len(names) - 1)
    ws.set_style(f"{col}{row}:{last}{row}", bold=True, fill="DDEBF7", border="thin")


def finish(wb, name):
    r = wb.recalculate(everything=True)
    if r.skipped:
        print("EVALUATOR SKIPPED", name, r.skipped)
    path = os.path.join(OUT, name + ".xlsx")
    wb.save(path, overwrite_source=True) if os.path.exists(path) else wb.save(path)
    return path


def corpus(name):
    return Workbook.open(os.path.join(CORPUS, name + ".xlsx"))


def sales_rows(ws, top=1):
    header(ws, top, ["Region", "Product", "Quarter", "Units", "Price", "Revenue"])
    data = [
        ("North", "Widget", "Q1", 120, 9.5), ("North", "Gadget", "Q1", 45, 24.0),
        ("South", "Widget", "Q1", 80, 9.5), ("South", "Gizmo", "Q2", 15, 130.0),
        ("East", "Gadget", "Q2", 60, 24.0), ("East", "Widget", "Q3", 200, 9.0),
        ("West", "Gizmo", "Q3", 22, 125.0), ("West", "Gadget", "Q4", 71, 23.5),
    ]
    for i, (r, p, q, u, pr) in enumerate(data):
        row = top + 1 + i
        ws.write(f"A{row}", [[r, p, q, u, pr, Formula(f"D{row}*E{row}")]])
    n = top + len(data)
    ws.set_number_format(f"E{top+1}:F{n}", "#,##0.00")
    return n


# 01 ---------------------------------------------------------------------------------------------------------------
def f01():
    name = "01-table"
    wb = Workbook()
    ws = wb.sheets[0]
    ws.rename("Sales")
    n = sales_rows(ws)
    ws.add_table("SalesTbl", f"A1:F{n}", style="TableStyleMedium16", totals_row=True, column_stripes=False)
    ws.rename_table_column("SalesTbl", "Units", "Qty")
    ws.set_column_width("A:F", 13)
    ws.write("H1", [["Total revenue", Formula("SUM(SalesTbl[Revenue])")]])
    ws.write("H2", [["Total qty", Formula("SUM(SalesTbl[Qty])")]])
    ws.set_table_style("SalesTbl", "TableStyleMedium16")
    finish(wb, name)
    chk(name, "Sales", "I1", 120*9.5+45*24+80*9.5+15*130+60*24+200*9+22*125+71*23.5)
    chk(name, "Sales", "I2", 613)
    chk(name, "Sales", "D1", "Qty")
    chk(name, "Sales", "F2", 1140)
    chk(name, "Sales", "F10", 12588.5)  # oxoffice stores #REF! here (evaluator finding: SUBTOTAL over a formula column of a totals row)
    NOT_WRITABLE.append("table: total-row custom function per column (only the default Total/SUBTOTAL is written)")


# 02 ---------------------------------------------------------------------------------------------------------------
def f02():
    name = "02-condfmt"
    wb = Workbook()
    ws = wb.sheets[0]
    ws.rename("Scores")
    header(ws, 1, ["Student", "Score", "Comment", "Trend", "Load"])
    rows = [("Ana", 91, "excellent work", 4, 12), ("Ben", 58, "needs review", -2, 40), ("Chloe", 73, "good", 1, 25),
            ("Dev", 45, "failed the review", -5, 80), ("Eli", 88, "good", 3, 55), ("Fay", 67, "late", 0, 70),
            ("Gus", 79, "review pending", 2, 33), ("Hana", 100, "excellent", 6, 90)]
    for i, r in enumerate(rows):
        ws.write(f"A{i+2}", [list(r)])
    ws.add_conditional_format("B2:B9", "cellIs", operator="lessThan", value=60, fill="FFC7CE", font_color="9C0006")
    ws.add_conditional_format("B2:B9", "cellIs", operator="between", value=85, value2=100, fill="C6EFCE", font_color="006100", bold=True)
    ws.add_conditional_format("C2:C9", "containsText", text="review", fill="FFEB9C", italic=True)
    ws.add_conditional_format("D2:D9", "colorScale", colors=["F8696B", "FFEB84", "63BE7B"])
    ws.add_conditional_format("E2:E9", "dataBar", color="638EC6")
    ws.add_conditional_format("A2:A9", "expression", formula="$B2>=90", bold=True, fill="DDEBF7")
    ws.add_conditional_format("B2:B9", "top10", rank=1, fill="FFD966")
    ws.set_column_width("A:E", 16)
    ws.write("G1", [["Mean", Formula("AVERAGE(B2:B9)")]])
    finish(wb, name)
    NOT_WRITABLE.append("conditional format: iconSet rule is not in add_conditional_format (cellIs, expression, text, top10, aboveAverage, duplicate/unique, colorScale, dataBar only)")
    chk(name, "Scores", "H1", (91+58+73+45+88+67+79+100)/8)
    chk(name, "Scores", "B9", 100)


# 03 ---------------------------------------------------------------------------------------------------------------
def f03():
    name = "03-validation"
    wb = Workbook()
    ws = wb.sheets[0]
    ws.rename("Orders")
    lists = wb.add_sheet("Lists")
    lists.write("A1", [["Status"], ["Open"], ["Shipped"], ["Closed"]])
    header(ws, 1, ["Order", "Status", "Quantity", "Due", "Priority", "Code"])
    for i in range(2, 8):
        ws.write(f"A{i}", [[f"SO-{1000+i}", "Open", i * 3, D(2027, 3, i), "A", f"X{i}"]])
    ws.set_validation("B2:B20", "list", value="=Lists!$A$2:$A$4", input_title="Status", input_message="Pick a status",
                      error_title="Not a status", error_message="Choose from the list")
    ws.set_validation("C2:C20", "whole", between=(1, 100), error_style="warning", error_message="1 to 100")
    ws.set_validation("D2:D20", "date", operator="greaterThanOrEqual", value=D(2027, 1, 1), allow_blank=False)
    ws.set_validation("E2:E20", "list", value="A,B,C", dropdown=True)
    ws.set_validation("F2:F20", "textLength", operator="lessThanOrEqual", value=6, error_style="information")
    ws.set_validation("G2:G20", "decimal", operator="greaterThan", value=0)
    ws.set_column_width("A:F", 14)
    ws.write("H1", [["Sum qty", Formula("SUM(C2:C7)")]])
    finish(wb, name)
    chk(name, "Orders", "I1", 3 * (2+3+4+5+6+7))
    chk(name, "Lists", "A3", "Shipped")


# 04 ---------------------------------------------------------------------------------------------------------------
def f04():
    name = "04-names"
    wb = Workbook()
    ws = wb.sheets[0]
    ws.rename("Calc")
    other = wb.add_sheet("Other")
    ws.write("A1", [["Rate", 0.2], ["Base", 1000], ["Net", Formula("Base*(1+Rate)")]])
    ws.write("A5", [[10], [20], [30]])
    other.write("A1", [[5], [6], [7]])
    other.write("C1", [["Local rate", 0.5]])
    wb.define_name("Rate", "Calc!$B$1")
    wb.define_name("Base", "Calc!$B$2", comment="the base amount")
    wb.define_name("Vals", "Calc!$A$5:$A$7")
    wb.define_name("Vals", "Other!$A$1:$A$3", scope="Other")
    wb.define_name("Rate", "Other!$D$1", scope="Other")
    wb.define_name("HiddenName", "Calc!$B$2", hidden=True)
    wb.define_name("TwoPi", "2*3.14159")
    ws.write("A9", [["Sum vals", Formula("SUM(Vals)")], ["TwoPi", Formula("TwoPi")], ["Hidden", Formula("HiddenName+1")]])
    other.write("A9", [["Sum local", Formula("SUM(Vals)")], ["Local rate x2", Formula("Rate*2")]])
    finish(wb, name)
    chk(name, "Calc", "B3", 1200)
    chk(name, "Calc", "B9", 60)
    chk(name, "Calc", "B10", 6.28318)
    chk(name, "Calc", "B11", 1001)
    chk(name, "Other", "B9", 18)
    chk(name, "Other", "B10", 1)


# 05 ---------------------------------------------------------------------------------------------------------------
def f05():
    name = "05-merge"
    wb = Workbook()
    ws = wb.sheets[0]
    ws.rename("Report")
    ws.write("A1", [["Quarterly report"]])
    ws.merge("A1:F1")
    ws.set_style("A1", bold=True, font_size=16, horizontal="center", fill="DDEBF7")
    header(ws, 3, ["Region", "Q1", "", "Q2", "", "Total"])
    ws.merge("B3:C3")
    ws.merge("D3:E3")
    ws.write("A4", [["", "Units", "Revenue", "Units", "Revenue", ""]])
    ws.write("A5", [["North", 10, 100, 12, 130, Formula("B5+D5")], ["South", 7, 70, 9, 99, Formula("B6+D6")]])
    ws.write("A8", [["Notes", "long note across the row"], ["", ""]])
    ws.merge("B8:F9", across=False)
    ws.set_style("B8", wrap_text=True, vertical="top")
    ws.merge("A10:A11")
    ws.write("A10", [["tall"]])
    ws.merge("B11:F11", across=True)
    ws.set_column_width("A:F", 12)
    finish(wb, name)
    chk(name, "Report", "F5", 22)
    chk(name, "Report", "F6", 16)
    chk(name, "Report", "A1", "Quarterly report")


# 06 ---------------------------------------------------------------------------------------------------------------
def f06():
    name = "06-hidden-grouped"
    wb = Workbook()
    ws = wb.sheets[0]
    ws.rename("Plan")
    header(ws, 1, ["Item", "Jan", "Feb", "Mar", "Total"])
    for r in range(2, 14):
        ws.write(f"A{r}", [[f"Line {r-1}", r, r * 2, r * 3, Formula(f"SUM(B{r}:D{r})")]])
    ws.write("A14", [["Grand", Formula("SUM(B2:B13)"), Formula("SUM(C2:C13)"), Formula("SUM(D2:D13)"), Formula("SUM(E2:E13)")]])
    ws.hide_rows("4:5")
    ws.hide_columns("C")
    ws.group_rows("7:10")
    ws.collapse_rows("7:10")
    ws.group_rows("11:12")
    ws.group_columns("B:D")
    ws.set_outline_summary(below=True, right=True)
    ws2 = wb.add_sheet("Grouped")
    header(ws2, 1, ["A", "B", "C"])
    for r in range(2, 9):
        ws2.write(f"A{r}", [[r, r + 1, Formula(f"A{r}+B{r}")]])
    ws2.group_rows("3:6")
    ws2.group_rows("4:5")
    ws2.collapse_rows("4:5")
    ws2.set_outline_summary(below=False, right=False)
    finish(wb, name)
    chk(name, "Plan", "B14", sum(range(2, 14)))
    chk(name, "Plan", "E14", sum(6 * r for r in range(2, 14)))
    chk(name, "Grouped", "C8", 17)


# 07 ---------------------------------------------------------------------------------------------------------------
def f07():
    name = "07-panes"
    wb = Workbook()
    ws = wb.sheets[0]
    ws.rename("Frozen")
    header(ws, 1, ["ID", "Name", "A", "B", "C", "D"])
    for r in range(2, 60):
        ws.write(f"A{r}", [[r - 1, f"name {r}", r, r * 2, r * 3, Formula(f"C{r}+D{r}")]])
    ws.freeze_panes("C2")
    sp = wb.add_sheet("Split")
    header(sp, 1, ["ID", "Name", "A", "B"])
    for r in range(2, 60):
        sp.write(f"A{r}", [[r - 1, f"name {r}", r, r * 2]])
    sp.split_panes(120, 60)
    top = wb.add_sheet("RowsOnly")
    for r in range(1, 40):
        top.write(f"A{r}", [[r, r * r]])
    top.freeze_panes((3, 0))
    finish(wb, name)
    chk(name, "Frozen", "F59", 177)
    chk(name, "Split", "D59", 118)
    chk(name, "RowsOnly", "B39", 39 * 39)


# 08 ---------------------------------------------------------------------------------------------------------------
def f08():
    name = "08-autofilter"
    wb = Workbook()
    ws = wb.sheets[0]
    ws.rename("Data")
    n = sales_rows(ws)
    ws.write("H1", [["Note"]])
    ws.write("H2", [["x"], [None], ["y"], [None], [None], ["z"], [None], ["w"]])
    ws.set_autofilter("A1:H9")
    ws.set_filter("A", Values(["North", "East", "West"]))
    ws.set_filter("F", Compare(">", 1000).and_("<", 5000))
    ws.set_filter("H", NonBlanks())
    ws.write("J1", [["Visible total", Formula("SUBTOTAL(109,F2:F9)")]])
    ws2 = wb.add_sheet("Blank")
    n = sales_rows(ws2)
    ws2.write("H1", [["Note"]])
    ws2.write("H2", [["x"], [None], ["y"], [None], [None], ["z"], [None], ["w"]])
    ws2.set_autofilter("A1:H9")
    ws2.set_filter("H", Blanks())
    ws3 = wb.add_sheet("TableFilter")
    n = sales_rows(ws3)
    ws3.add_table("FT", "A1:F9", style="TableStyleLight9")
    ws3.set_filter("B", Values(["Widget", "Gizmo"]), table="FT")
    ws3.set_filter("D", Compare(">=", 20).or_("=", 15), table="FT")
    finish(wb, name)
    chk(name, "Data", "K1")
    chk(name, "Data", "F2", 1140)


# 09 ---------------------------------------------------------------------------------------------------------------
def f09():
    name = "09-sorted"
    wb = Workbook()
    ws = wb.sheets[0]
    ws.rename("Range")
    n = sales_rows(ws)
    ws.sort("A1:F9", by=[("B", "asc"), ("F", "desc")], header=True)
    ws.add_note("A2", "Tester", "first row after sorting")
    t = wb.add_sheet("Table")
    sales_rows(t)
    t.add_table("SortTbl", "A1:F9", style="TableStyleMedium4")
    t.sort(table="SortTbl", by=("header", "Revenue", "desc"), header=True)
    t.write("H1", [["Top revenue", Formula("INDEX(SortTbl[Revenue],1)")], ["Top region", Formula("INDEX(SortTbl[Region],1)")]])
    f = wb.add_sheet("Filtered")
    sales_rows(f)
    f.set_autofilter("A1:F9")
    f.sort(filter=True, by=("D", "desc"), header=True)
    finish(wb, name)
    chk(name, "Range", "B2", "Gadget")
    chk(name, "Range", "F2", 1668.5)
    chk(name, "Table", "I1", 2750)
    chk(name, "Table", "I2", "West")
    chk(name, "Filtered", "D2", 200)


# 10 ---------------------------------------------------------------------------------------------------------------
def f10():
    name = "10-insert-delete"
    wb = Workbook()
    ws = wb.sheets[0]
    ws.rename("Ops")
    n = sales_rows(ws)
    ws.add_table("OpsTbl", "A1:F9", style="TableStyleMedium2")
    ws.add_conditional_format("D2:D9", "cellIs", operator="greaterThan", value=100, fill="C6EFCE")
    ws.set_validation("C2:C9", "list", value="Q1,Q2,Q3,Q4")
    ws.write("H1", [["Sum", Formula("SUM(F2:F9)")], ["Qty", Formula("SUM(OpsTbl[Units])")], ["Third", Formula("F4")],
                    ["Range", Formula("SUM(D3:D6)")]])
    ws.merge("H8:I8")
    wb.define_name("Revenue", "Ops!$F$2:$F$9")
    ws.write("H9", [["named", Formula("SUM(Revenue)")]])
    ws.insert_rows("4:5")
    ws.write("A4", [["Mid", "Gadget", "Q1", 10, 10.0, Formula("D4*E4")], ["Mid2", "Gizmo", "Q2", 1, 100.0, Formula("D5*E5")]])
    ws.insert_columns("C")
    ws.delete_rows("9:9")
    ws.delete_columns("H")
    finish(wb, name)
    for c in ("I1", "I2", "I3", "I6"):
        chk(name, "Ops", c)
    chk(name, "Ops", "I10")


# 11 ---------------------------------------------------------------------------------------------------------------
def f11():
    name = "11-sheets"
    wb = Workbook()
    a = wb.sheets[0]
    a.rename("Alpha")
    b = wb.add_sheet("Beta")
    c = wb.add_sheet("Gamma")
    d = wb.add_sheet("Delta")
    a.write("A1", [[1], [2], [3]])
    b.write("A1", [[Formula("SUM(Alpha!A1:A3)")], [Formula("Alpha!A2*10")]])
    c.write("A1", [[Formula("Beta!A1+Alpha!A3")], [Formula("SUM(Alpha!A1:A3,Beta!A1:A2)")]])
    d.write("A1", [[Formula("Gamma!A1")], [99]])
    wb.define_name("Cross", "Beta!$A$1")
    c.write("B1", [[Formula("Cross*2")]])
    wb.rename_sheet("Beta", "Beta Sheet")
    wb.move_sheet("Gamma", 0)
    wb.rename_sheet("Alpha", "Alpha 2")
    wb.remove_sheet("Delta")
    e = wb.add_sheet("Ref gone")
    e.write("A1", [[Formula("'Beta Sheet'!A1")]])
    wb.set_sheet_state("Ref gone", "hidden")
    finish(wb, name)
    chk(name, "Gamma", "A1", 9)
    chk(name, "Gamma", "A2", 6 + 6 + 20)
    chk(name, "Gamma", "B1", 12)
    chk(name, "Beta Sheet", "A2", 20)
    chk(name, "Ref gone", "A1", 6)


# 12 ---------------------------------------------------------------------------------------------------------------
def f12():
    name = "12-comments"
    wb = Workbook()
    ws = wb.sheets[0]
    ws.rename("Review")
    header(ws, 1, ["Item", "Owner", "Status"])
    for r in range(2, 10):
        ws.write(f"A{r}", [[f"Task {r-1}", ["Ana", "Ben"][r % 2], "open"]])
    ws.add_note("A2", "Ana", "first draft")
    ws.add_note("A3", "Ana", "to remove")
    ws.add_note("A4", "Ben", "to edit")
    ws.edit_comment("A4", "edited text, now longer than before")
    ws.remove_comment("A3")
    ws.add_thread("B2", "Ana Cohen", "Is this owner right?", at=dt.datetime(2026, 11, 20, 9, 30))
    ws.reply("B2", "Ben Lee", "Yes, confirmed.", at=dt.datetime(2026, 11, 20, 10, 5))
    ws.reply("B2", "Ana Cohen", "Thanks.", at=dt.datetime(2026, 11, 20, 11, 0))
    ws.add_thread("C5", "Ben Lee", "Status wrong?", at=dt.datetime(2026, 11, 21, 8, 0))
    ws.resolve("C5")
    ws.add_thread("C6", "Ana Cohen", "reply to remove", at=dt.datetime(2026, 11, 21, 9, 0))
    ws.reply("C6", "Ben Lee", "stray reply", at=dt.datetime(2026, 11, 21, 9, 5))
    ws.remove_reply("C6", 0)
    ws.add_thread("C7", "Ana Cohen", "edited thread", at=dt.datetime(2026, 11, 21, 9, 10))
    ws.edit_comment("C7", "edited thread text")
    ws.set_column_width("A:C", 14)
    ws.write("E1", [["n", Formula("COUNTA(A2:A9)")]])
    finish(wb, name)
    chk(name, "Review", "F1", 8)
    chk(name, "Review", "A4", "Task 3")


# 13 ---------------------------------------------------------------------------------------------------------------
def f13():
    name = "13-autofit"
    wb = Workbook()
    ws = wb.sheets[0]
    ws.rename("Fit")
    header(ws, 1, ["Short", "A much longer heading text", "Number", "Date", "Wrapped"])
    ws.write("A2", [["a", "medium length text here", 1234567.891, D(2027, 5, 17), "This cell wraps over several lines when the column is narrow"]])
    ws.write("A3", [["bbbbbbbbbbbbbbbbbbbb", "x", 0.5, D(2027, 12, 31), "short"]])
    ws.write("A4", [["Big", "font", 12, D(2027, 1, 1), "tall"]])
    ws.set_number_format("C2:C4", "#,##0.00")
    ws.set_number_format("D2:D4", "dd mmm yyyy")
    ws.set_style("E2:E4", wrap_text=True)
    ws.set_style("A4:E4", font_size=20, bold=True)
    ws.set_column_width("E", 18)
    ws.autofit_columns("A:D")
    ws.autofit_rows("2:4")
    ws.set_row_height("6", 40)
    ws.write("A6", [["fixed 40"]])
    ws.write("A8", [["last", Formula("LEN(B2)")]])
    finish(wb, name)
    chk(name, "Fit", "B8", len("medium length text here"))


# 14 ---------------------------------------------------------------------------------------------------------------
def f14():
    name = "14-calc"
    wb = Workbook()
    ws = wb.sheets[0]
    ws.rename("Calc")
    ws.write("A1", [["Name", "Dept", "Pay"], ["Ana", "R&D", 5200], ["Ben", "Ops", 4100], ["Cleo", "R&D", 6100],
                    ["Dan", "Ops", 3900], ["Eve", "Fin", 4800], ["Fay", "R&D", 5200]])
    ws.write("E1", [["SUMIF R&D", Formula('SUMIF(B2:B7,"R&D",C2:C7)')],
                    ["COUNTIFS", Formula('COUNTIFS(B2:B7,"Ops",C2:C7,">4000")')],
                    ["VLOOKUP", Formula('VLOOKUP("Cleo",A2:C7,3,FALSE)')],
                    ["INDEX/MATCH", Formula('INDEX(C2:C7,MATCH("Eve",A2:A7,0))')],
                    ["TEXT", Formula('TEXT(1234.5,"#,##0.00")')],
                    ["IFERROR", Formula('IFERROR(1/0,"div")')],
                    ["ROUND", Formula("ROUND(2.675,2)")],
                    ["DATE", Formula("DATE(2027,2,29)")],
                    ["EDATE", Formula("EDATE(DATE(2027,1,31),1)")],
                    ["NETWORKDAYS", Formula("NETWORKDAYS(DATE(2027,3,1),DATE(2027,3,31))")],
                    ["SUMPRODUCT", Formula("SUMPRODUCT((B2:B7=\"R&D\")*C2:C7)")],
                    ["MEDIAN", Formula("MEDIAN(C2:C7)")],
                    ["CONCAT", Formula('A2&"-"&B2')],
                    ["XLOOKUP", Formula('XLOOKUP("Dan",A2:A7,C2:C7,"none")')],
                    ["TEXTJOIN", Formula('TEXTJOIN(", ",TRUE,A2:A4)')],
                    ["LET", Formula("LET(x,C2,y,C3,x+y)")],
                    ["IFS", Formula('IFS(C2>6000,"high",C2>5000,"mid",TRUE,"low")')],
                    ["MAXIFS", Formula('MAXIFS(C2:C7,B2:B7,"Ops")')]])
    ws.write("H1", [["SORT", Formula("SORT(C2:C7,1,-1)", spill=True)]])
    ws.write("J1", [["UNIQUE", Formula("UNIQUE(B2:B7)", spill=True)]])
    ws.write("L1", [["FILTER", Formula('FILTER(A2:A7,C2:C7>5000)', spill=True)]])
    ws.write("N1", [["SEQUENCE", Formula("SEQUENCE(3,2)", spill=True)]])
    ws.write("A12", [["spill count", Formula("SUM(I1:I6)")]])
    finish(wb, name)
    for i, v in enumerate([16500, 1, 6100, 4800, "1,234.50", "div", 2.68, None, None, 23, 16500, 5000, "Ana-R&D", 3900,
                           "Ana, Ben, Cleo", 9300, "mid", 4100]):
        cell = f"F{i+1}"
        chk(name, "Calc", cell, v)
    chk(name, "Calc", "I1", 6100)
    chk(name, "Calc", "I6", 3900)
    chk(name, "Calc", "K1")
    chk(name, "Calc", "K3", "Fin")
    chk(name, "Calc", "M1", "Ana")
    chk(name, "Calc", "O3", 5)
    chk(name, "Calc", "B12", 5200 + 4800 + 6100 + 5200 + 4100 + 3900)


# 15 ---------------------------------------------------------------------------------------------------------------
def f15():
    name = "15-budget-edit"
    wb = corpus("budget")
    b = wb.sheet("Budget")
    b.insert_rows("8:8")
    b.write("A8", [["Consulting", 1000, 2000, 3000, 4000, Formula("SUM(B8:E8)")]])
    b.add_conditional_format("F4:F12", "dataBar", color="5B9BD5")
    b.add_conditional_format("B4:E12", "colorScale", colors=["FFFFFF", "63BE7B"])
    wb.rename_sheet("Ledger", "Ledger Q4")
    led = wb.sheet("Ledger Q4")
    wb.define_name("Consult", "Budget!$F$8")
    b.write("H14", [["Consulting x2", Formula("Consult*2")]])
    b.write("A22", [["Ledger total", Formula("'Ledger Q4'!F17")]])
    finish(wb, name)
    chk(name, "Budget", "F8", 10000)
    chk(name, "Budget", "F13")
    chk(name, "Budget", "B14")
    chk(name, "Budget", "I14", 20000)
    chk(name, "Budget", "B22")
    chk(name, "Ledger Q4", "F5")


# 16 ---------------------------------------------------------------------------------------------------------------
def f16():
    name = "16-review-notes"
    wb = corpus("review")
    ws = wb.sheet("Orders")
    ws.edit_comment("E5", "Price confirmed with the supplier on 2026-11-20")
    ws.remove_comment("G9")
    ws.add_note("B2", "Auditor", "New note on supplier")
    ws.insert_rows("3:3")
    ws.write("A3", [["Inserted item", "Acme", D(2026, 11, 1), 3, 10.0, Formula("D3*E3")]])
    ws.add_thread("F3", "Auditor", "Check this amount", at=dt.datetime(2026, 11, 25, 9, 0))
    finish(wb, name)
    chk(name, "Orders", "F3", 30)
    chk(name, "Orders", "F2", 305.32)


# 17 ---------------------------------------------------------------------------------------------------------------
def f17():
    name = "17-threads-edit"
    wb = corpus("threads")
    ws = wb.sheet("Orders")
    ws.reply("C3", "Corpus Reviewer", "One more reply", at=dt.datetime(2026, 11, 26, 9, 0))
    ws.resolve("F10", False)
    ws.resolve("B6", True)
    ws.remove_comment("A14")
    ws.edit_comment("C3", "Edited first comment of the thread")
    ws.add_note("D2", "Tester", "plain note")
    ws.autofit_columns("A:G")
    finish(wb, name)
    chk(name, "Orders", "F2", 305.32)
    chk(name, "Orders", "B6", None)


def main():
    for f in (f01, f02, f03, f04, f05, f06, f07, f08, f09, f10, f11, f12, f13, f14, f15, f16, f17):
        f()
    # reopen every file with oxoffice itself and fill the evaluator expectations
    cache = {}
    rows = []
    for name, sheet, cell, exp in CHECKS:
        if name not in cache:
            cache[name] = Workbook.open(os.path.join(OUT, name + ".xlsx"))
        c = cache[name].sheet(sheet).cell(cell)
        v = c.value
        if exp is None:
            exp = v
        if isinstance(exp, bool):
            exp = "TRUE" if exp else "FALSE"
        elif exp is None:
            exp = ""
        elif hasattr(exp, "code") or isinstance(exp, X.CellError):
            exp = str(exp)
        rows.append((name, sheet, cell, exp))
        got = v
        if isinstance(exp, (int, float)) and isinstance(got, (int, float)) and abs(exp - got) > 1e-6 * max(1, abs(exp)):
            print("SELF-CHECK MISMATCH", name, sheet, cell, "hand", exp, "oxoffice", got)
        elif isinstance(exp, str) and exp != "" and isinstance(got, str) and exp != got:
            print("SELF-CHECK MISMATCH", name, sheet, cell, "hand", exp, "oxoffice", got)
    with open(os.path.join(HERE, "checks.tsv"), "w") as fh:
        for r in rows:
            fh.write("\t".join(str(x) for x in r) + "\n")
    with open(os.path.join(HERE, "not-writable.txt"), "w") as fh:
        fh.write("\n".join(NOT_WRITABLE) + "\n")
    print(len(CHECKS), "checks;", len(os.listdir(OUT)), "files")
    print("\n".join(NOT_WRITABLE))


if __name__ == "__main__":
    main()
