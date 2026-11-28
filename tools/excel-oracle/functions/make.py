#!/usr/bin/env python3
"""Generate the k1 probe workbooks into ./probes/.

Run: uv run --no-project --with XlsxWriter==3.3.3 python make.py

Layout of every probe (sheet 1): row 1 header, then one block per case:
  A id | B formula as text | C formula cell | inputs from column D (dynamic probe: column N).
A block is as many rows as its input grid (at least 1; dynamic: 9) so spills have room.
Workbooks keep XlsxWriter's default fullCalcOnLoad, so Excel computes on open.
Token syntax inside a case: <A1> / <A1:B3> = grid cell(s) of the case (A1 = top-left input),
{@} = the case's formula cell.
"""
import os
import re
import shutil
import sys
import zipfile

import xlsxwriter
from xlsxwriter.utility import xl_col_to_name, xl_rowcol_to_cell

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "probes")
TYPED = os.path.join(HERE, "typed")


class F(str):
    """A formula in an input grid cell."""


ERR = F("=#N/A")
EMPTYF = F('=""')
T, FA = True, False


class Case:
    def __init__(self, id, f, grid=None, h=None, extra=None, merge=None, hide=None):
        self.id, self.f, self.grid = id, f, grid or []
        self.h, self.extra, self.merge, self.hide = h, extra or {}, merge, hide or []


class Probe:
    def __init__(self, name, dynamic=False, names=None, sheet2=False, date1904=False):
        self.name, self.dynamic = name, dynamic
        self.names, self.sheet2, self.date1904 = names or {}, sheet2, date1904
        self.inputcol = 13 if dynamic else 3
        self.cases = []
        self.seen = set()

    def chunks(self, n=15):
        out = []
        k = -(-len(self.cases) // n)
        n = -(-len(self.cases) // k)
        for i in range(0, len(self.cases), n):
            q = Probe(f"{self.name}-{i // n + 1:02d}", self.dynamic, self.names, self.sheet2, self.date1904)
            q.cases = self.cases[i:i + n]
            out.append(q)
        return out

    def add(self, id, f, grid=None, **kw):
        assert id not in self.seen, id
        self.seen.add(id)
        self.cases.append(Case(id, f, grid, **kw))

    def matrix(self, prefix, tmpl, extra_args=()):
        """Argument matrix of a one-argument function: number, numeric text, text, TRUE, blank, error, range."""
        grid = [[None, ERR, "3", "x", 3, T]]
        args = [("num", "3"), ("numtext", '"3"'), ("text", '"x"'), ("true", "TRUE"), ("blank", "<A1>"),
                ("err", "<B1>"), ("cellnumtext", "<C1>"), ("celltext", "<D1>"), ("range", "<A1:F1>")]
        for lab, a in list(args) + list(extra_args):
            self.add(f"{prefix}-{lab}", tmpl.format(a), grid)


def tr(s, probe, row, firstcol, own):
    """Translate <A1:B2> grid tokens and {@}."""
    def cell(ref):
        m = re.fullmatch(r"([A-Z]+)(\d+)", ref)
        col = 0
        for ch in m.group(1):
            col = col * 26 + ord(ch) - 64
        return xl_rowcol_to_cell(row + int(m.group(2)) - 1, firstcol + col - 1)

    def sub(m):
        a = cell(m.group(1))
        return a if not m.group(2) else a + ":" + cell(m.group(2))
    s = re.sub(r"<([A-Z]+\d+)(?::([A-Z]+\d+))?>", sub, s)
    return s.replace("{@}", own)


def build(p: Probe):
    path = os.path.join(OUT, p.name + ".xlsx")
    wb = xlsxwriter.Workbook(path, {"use_future_functions": True, "date_1904": p.date1904})
    ws = wb.add_worksheet(p.name)
    if p.sheet2:
        s2 = wb.add_worksheet("Sheet2")
        s2.write("A1", 111)
        s2.write("B2", "two")
        wb.add_worksheet("My sheet").write("A1", 222)
    for n, ref in p.names.items():
        wb.define_name(n, ref)
    for c, w in ((0, 14), (1, 60), (2, 40)):
        ws.set_column(c, c, w)
    ws.set_column(3, 30, 16)
    for c, t in enumerate(["id", "formula", "formula cell", "inputs ->"]):
        ws.write_string(0, c, t)
    row = 1
    for case in p.cases:
        h = max(len(case.grid), case.h or (9 if p.dynamic else 1))
        own = xl_rowcol_to_cell(row, 2)
        ws.write_string(row, 0, case.id)
        ws.write_string(row, 1, case.f)
        for dr, grow in enumerate(case.grid):
            for dc, v in enumerate(grow):
                r, c = row + dr, p.inputcol + dc
                if v is None:
                    continue
                if isinstance(v, F):
                    ws.write_formula(r, c, tr(v, p, row, p.inputcol, own))
                elif isinstance(v, bool):
                    ws.write_boolean(r, c, v)
                elif isinstance(v, str):
                    ws.write_string(r, c, v)
                else:
                    ws.write_number(r, c, v)
        f = "=" + tr(case.f, p, row, p.inputcol, own)
        if p.dynamic:
            ws.write_dynamic_array_formula(row, 2, row, 2, f)
        else:
            ws.write_formula(row, 2, f)
        for (col, off), v in case.extra.items():
            ci = ord(col) - 65
            (ws.write_string if isinstance(v, str) else ws.write_number)(row + off, ci, v)
        if case.merge:
            col, a, b = case.merge
            ws.merge_range(row + a, ord(col) - 65, row + b, ord(col) - 65, "")
        for off in case.hide:
            ws.set_row(row + off, None, None, {"hidden": True})
        row += h
    wb.close()
    return len(p.cases)


# ----------------------------------------------------------------------------------------------
def mathlogic():
    p = Probe("math-logic")
    a = p.add
    # Q12 open rows
    for i, f in enumerate(["MOD(1E+30,7)", "MOD(-0.3,0.1)", "INT(-0.5)", "ROUNDUP(2.0000000000000004,0)",
                           "CEILING(0,-2)", "FLOOR(0,-2)", "PRODUCT(1,)", "MAX(1,,-5)", "MIN(1,,-5)", "COUNT(1,)",
                           "COUNTA(1,)", "AND(TRUE,)", "OR(FALSE,)", "IF(TRUE,)"]):
        a(f"Q12-{i + 1:02d}", f)
    a("Q12-17", 'SWITCH(<A1>,0,"zero","other")', [[None]])
    a("Q12-18", "IFERROR(<A1:A2>,0)", [[1], [ERR]])
    a("Q12-19", "IFERROR(<A1:A2>,0)+0", [[1], [ERR]])
    # Q12 broader list
    for i, f in enumerate(["ROUND(2.5,0)", "ROUND(-2.5,0)", "ROUND(2.675,2)", "ROUND(1234.5678,-2)", "ROUND(0.5,0)",
                           "ROUNDUP(-1.5,0)", "ROUNDUP(1234.5678,-2)", "ROUNDDOWN(-1.5,0)", "ROUNDDOWN(1234.5678,-2)",
                           "INT(-1.5)", "TRUNC(-1.5)", "TRUNC(1.999,2)", "TRUNC(-0.5)", "MOD(-3,2)", "MOD(3,-2)",
                           "MOD(3,0)", "MOD(5.5,2)", "MOD(-5.5,2)", "CEILING(-2.5,2)", "CEILING(2.5,-2)",
                           "CEILING(-2.5,-2)", "CEILING(2.5,0)", "FLOOR(-2.5,2)", "FLOOR(2.5,-2)", "FLOOR(-2.5,-2)",
                           "FLOOR(2.5,0)", "POWER(0,0)", "POWER(-8,1/3)", "POWER(2,-1)", "SQRT(-1)", 'SQRT("4")',
                           'ABS("-3")', "SIGN(-0)", "RAND()<1", "RAND()>=0", "EXP(710)", "LN(0)", "LOG(8,2)", "LOG10(0.001)",
                           "PI()", "ROUND(1E+15+0.5,0)", "INT(1E+300)", "MOD(1E+15,3)", "SUM(0.1,0.2)-0.3",
                           "1E+308*10", "-1E+308*10", "5%", "2^-1", "-2^2", "2^3^2", "ISEVEN(-1.5)", "ISODD(2.9)"]):
        a(f"M{i + 1:02d}", f)
    a("M60", "PRODUCT(<A1:C1>)", [[2, "x", None]])
    a("M61", "PRODUCT(<A1:C1>)", [[2, "3", T]])
    a("M62", 'PRODUCT(2,"3",TRUE)')
    a("M63", "PRODUCT(<A1:C1>,)", [[2, 3, None]])
    a("M64", "RAND()=RAND()")
    # Q14 logic
    for i, f in enumerate(['IF("TRUE",1,2)', 'IF("x",1,2)', "IF(0,1,2)", "IF(,1,2)", "IF(TRUE,)", "IF(FALSE,1)",
                           "IF(FALSE,1,)", 'IF("1",1,2)', 'NOT("TRUE")', 'NOT("x")', "NOT(0)", "NOT(2)",
                           'AND("TRUE",TRUE)', 'AND("x")', 'OR("x")', 'AND(1,"1")', "IFS(FALSE,1)", 'IFS(0,1,"x",2)',
                           'SWITCH(5,1,"a")', 'SWITCH(5,1,"a","dflt")', 'SWITCH("1",1,"num","1","txt")',
                           'SWITCH(1,"1","txt",1,"num")', 'SWITCH(TRUE,1,"one")', 'SWITCH(1,1,"a",1,"b")',
                           'SWITCH(1,2,"a",3)', "IFERROR(1/0,)", "IFERROR(1,1/0)", "IFNA(NA(),7)",
                           "IFNA(1/0,7)", "IFNA(1,)", "XOR(TRUE,TRUE,TRUE)", 'XOR("x")', "TRUE()+TRUE()"]):
        a(f"Q14-{i + 1:02d}", f)
    a("Q14-40", "AND(<A1:C1>)", [["x", "y", None]])
    a("Q14-41", "OR(<A1:C1>)", [["x", "y", None]])
    a("Q14-42", "AND(<A1:C1>)", [[1, "x", None]])
    a("Q14-43", "OR(<A1:C1>)", [[0, "x", None]])
    a("Q14-44", "AND(<A1:C1>)", [[None, None, None]])
    a("Q14-45", "IFNA(<A1:A2>,0)", [[1], [ERR]])
    a("Q14-46", "IF(<A1>,1,2)", [[None]])
    a("Q14-47", "IF(<A1>,1,2)", [[ERR]])
    a("Q14-48", "AND(<A1>,<B1>)", [[1, ERR]])
    # argument matrices
    p.matrix("ABS", "ABS({})")
    p.matrix("INT", "INT({})")
    p.matrix("SQRT", "SQRT({})")
    p.matrix("ROUND", "ROUND({},0)")
    p.matrix("NOT", "NOT({})")
    p.matrix("IF", "IF({},1,2)")
    p.matrix("SIGN", "SIGN({})")
    return p


def aggregates():
    p = Probe("aggregates")
    a = p.add
    for i, f in enumerate(["SUM(0.1,0.2,-0.3)", "COUNT(1,)", "COUNTA(1,)", "MAX(1,,-5)", "SUBTOTAL(9,{1,2})",
                           'SUM(1,"3",TRUE)', 'SUM("x")', 'SUM("3")', 'AVERAGE("x")', "AVERAGE(1,)", 'MAX("x")',
                           'MAX(TRUE,"3")', "MAX(1,#N/A)", "SUM(#N/A,#DIV/0!)", "SUM(#DIV/0!,#N/A)"]):
        a(f"Q13-{i + 1:02d}", f)
    # COUNTIF with ""-formula cells and blank cells
    a("Q13-20", 'COUNTIF(<A1:A2>,"<>")', [[EMPTYF], [None]])
    a("Q13-21", 'COUNTIF(<A1:A3>,"*")', [[EMPTYF], [None], ["x"]])
    a("Q13-22", 'COUNTIF(<A1:A3>,"")', [[EMPTYF], [None], ["x"]])
    a("Q13-23", 'COUNTIF(<A1:A3>,"=")', [[EMPTYF], [None], ["x"]])
    a("Q13-24", "COUNTIF(<A1:A3>,<B1>)", [[EMPTYF, None], [None], [0]])
    a("Q13-25", "COUNTIF(<A1:A3>,<B1>)", [[EMPTYF, EMPTYF], [None], ["x"]])
    a("Q13-26", 'COUNTIF(<A1:A3>,">")', [["apple"], ["Banana"], [5]])
    a("Q13-27", 'COUNTIF(<A1>,"a~b")', [["a~b"]])
    a("Q13-28", 'COUNTIF(<A1>,"a~b")', [["apple"]])
    a("Q13-29", 'COUNTIF(<A1>,"=5")', [["5"]])
    a("Q13-30", 'COUNTIF(<A1:A2>,"=5")', [["5"], [5]])
    a("Q13-31", 'COUNTIF(<A1:A2>,5)', [["5"], [5]])
    a("Q13-32", 'COUNTIF(<A1:A2>,"5")', [["5"], [5]])
    # criteria battery on A1:L1 = 1,2,3,"3","a","A","abc","a*",TRUE,empty,"",#N/A
    data = [[1, 2, 3, "3", "a", "A", "abc", "a*", T, None, EMPTYF, ERR]]
    crits = {"3": "3", "s3": '"3"', "gt2": '">2"', "le2": '"<=2"', "ne3": '"<>3"', "eq": '"="', "ne": '"<>"',
             "empty": '""', "a": '"a"', "astar": '"a*"', "qbc": '"?bc"', "tstar": '"~*"', "atstar": '"a~*"',
             "gta": '">a"', "TRUE": "TRUE", "sTRUE": '"TRUE"', "ge1": '">=1"', "eq1": '"=1"', "1E0": "1E0",
             "s3.0": '"3.0"', "blankref": "<N1>", "err": "#N/A", "sstar": '"*"', "ltb": '"<b"', "qq": '"??"',
             "lt1": '"<1"', "gtfalse": '">FALSE"', "neA": '"<>A"'}
    for k, c in crits.items():
        a(f"Q13-C-{k}", f"COUNTIF(<A1:L1>,{c})", data)
    a("Q13-S1", 'SUMIF(<A1:C1>,">1",<A2:B2>)', [[1, 2, 3], [10, 20, 30]])
    a("Q13-S2", 'SUMIF(<A1:C1>,">1",<A2:B2>)', [[1, 2, 3], [10, 20]])
    a("Q13-S3", 'SUMIFS(<A2:C2>,<A1:C1>,">1")', [[1, 2, 3], [10, 20, 30]])
    a("Q13-S4", 'SUMIFS(<A2:C2>,<A1:B1>,">1")', [[1, 2, 3], [10, 20, 30]])
    a("Q13-S5", 'COUNTIFS(<A1:C1>,">1",<A2:B2>,">1")', [[1, 2, 3], [10, 20, 30]])
    a("Q13-S6", 'AVERAGEIF(<A1:C1>,">9")', [[1, 2, 3]])
    a("Q13-S7", 'AVERAGEIFS(<A1:C1>,<A1:C1>,">9")', [[1, 2, 3]])
    a("Q13-S8", 'SUMIF(<A1:C1>,"x",<A2:C2>)', [["X", "x", "y"], [1, 2, 4]])
    a("Q13-S9", 'SUMIF(<A1:C1>,"?",<A2:C2>)', [["X", "xy", "y"], [1, 2, 4]])
    a("Q13-P1", "SUMPRODUCT(<A1:C1>,<A2:C2>)", [[1, "x", 3], [4, 5, T]])
    a("Q13-P2", "SUMPRODUCT(<A1:C1>,<A2:B2>)", [[1, 2, 3], [4, 5, 6]])
    a("Q13-P3", "SUMPRODUCT(<A1:C1>)", [[1, "x", 3]])
    a("Q13-P4", "SUMPRODUCT(<A1:C1>)", [[1, ERR, 3]])
    a("Q13-P5", "SUMPRODUCT((<A1:E1>>2)*1)", [[1, 2, 3, 4, 5]])
    a("Q13-P6", "SUMPRODUCT(--(<A1:E1>>2),<A2:E2>)", [[1, 2, 3, 4, 5], [10, 20, 30, 40, 50]])
    a("Q13-P7", "SUMPRODUCT(<A1:C1>*<A2:C2>)", [[1, "x", 3], [4, 5, 6]])
    # SUM family over a mixed range
    mixed = [[1, "3", "x", T, None, EMPTYF, 2]]
    for fn in ("SUM", "AVERAGE", "MIN", "MAX", "MEDIAN", "COUNT", "COUNTA", "COUNTBLANK", "PRODUCT", "COUNTIF"):
        arg = '<A1:G1>,"<>x"' if fn == "COUNTIF" else "<A1:G1>"
        a(f"Q13-R-{fn}", f"{fn}({arg})", mixed)
    errs = [[1, 2, ERR]]
    for fn in ("SUM", "AVERAGE", "MIN", "MAX", "MEDIAN", "COUNT", "COUNTA", "COUNTBLANK"):
        a(f"Q13-E-{fn}", f"{fn}(<A1:C1>)", errs)
    a("Q13-T1", "AVERAGE(<A1:C1>)", [["x", T, None]])
    a("Q13-T2", "MEDIAN(<A1:D1>)", [[1, 2, 3, 10]])
    a("Q13-T3", "SUM(<A1:C1>,<A1:C1>)", [[1, 2, 3]])
    # SUBTOTAL with a hidden row (vertical input, second row hidden)
    vert = [[1], [2], [4], [8]]
    for n in (1, 2, 3, 4, 5, 6, 9, 101, 102, 103, 109):
        a(f"Q13-ST-{n}", f"SUBTOTAL({n},<A1:A4>)", vert, hide=[1])
    a("Q13-ST-nested", "SUBTOTAL(9,<A1:A4>)", [[1], [2], [F("=SUBTOTAL(9,<A1:A2>)")], [8]])
    a("Q13-ST-nest2", "SUM(<A1:A4>)", [[1], [2], [F("=SUBTOTAL(9,<A1:A2>)")], [8]])
    p.matrix("SUM", "SUM({})")
    p.matrix("AVERAGE", "AVERAGE({})")
    p.matrix("COUNT", "COUNT({})")
    p.matrix("COUNTA", "COUNTA({})")
    p.matrix("MAX", "MAX({})")
    return p


def text():
    p = Probe("text")
    a = p.add
    nb = " "
    q15 = [
        'UPPER("ß")', 'LOWER("İ")', 'UPPER("é")', 'LOWER("É")', 'UPPER("ǆ")', f'TRIM("a{nb}b")', f'LEN(TRIM("{nb}a{nb}"))',
        'TRIM("a  b")', 'TRIM("a\tb")', 'TRIM(" a "&CHAR(10)&" b")', 'FIND("","")', 'FIND("","abc")', 'FIND("","abc",4)',
        'FIND("","abc",5)', 'FIND("c","abc",4)', 'FIND("a","abc",0)', 'FIND("A","abc")', 'FIND("?","a?c")', 'FIND("b*","ab*")',
        'SEARCH("~a","~a")', 'SEARCH("~?","a?c")', 'SEARCH("?c","abc")', 'SEARCH("b*","abc")', 'SEARCH("A","abc")',
        'SEARCH("","abc")', 'SEARCH("","")', 'SEARCH("~","a~")', 'SEARCH("a~","a~")',
        'TEXT(1,"[")', 'TEXT(-1,"yyyy")', 'TEXT("3","0.00")', 'TEXT("x","0.00")', 'TEXT("abc","@")', 'TEXT(TRUE,"0")',
        'TEXT(0.5,"h:mm AM/PM")', 'VALUE("1e3")', 'VALUE("1E+3")', 'VALUE("12:00")', 'VALUE("1,5")', 'VALUE("1,000")',
        'VALUE("$5")', 'VALUE("12%")', 'VALUE(" 3 ")', 'VALUE("")', 'VALUE("1/2")', 'VALUE("2020-01-01")', 'VALUE(TRUE)',
        'LEFT("😀a",1)', 'LEFT("😀a",2)', 'RIGHT("a😀",1)', 'MID("😀a",2,1)', 'LEN("😀")', 'LEN("é")', 'LEN("é")',
        'CODE("é")', 'UNICODE("😀")', 'UNICHAR(128512)', 'LEN(UNICHAR(55357))',
        'LEN(CONCAT(REPT("a",20000),REPT("a",20000)))', 'LEN(TEXTJOIN(",",TRUE,REPT("a",20000),REPT("a",20000)))',
        'LEN(REPT("a",32767))', 'LEN(REPT("a",32768))', 'LEN(REPT("a",20000)&REPT("a",20000))',
        'CONCAT("a",1,TRUE)', 'CONCATENATE("a",1,TRUE)', 'CONCAT(,)',
        'LEFT("abc",0)', 'LEFT("abc",-1)', 'LEFT("abc",10)', 'LEFT("abc",1.9)', 'LEFT(12345,2)', 'LEFT("abc")', 'LEFT("abc",)',
        'RIGHT("abc",0)', 'RIGHT("abc",1.9)', 'RIGHT(12345,2)', 'RIGHT("abc",-1)', 'MID("abc",0,1)', 'MID("abc",2,0)',
        'MID("abc",2,-1)', 'MID("abc",4,1)', 'MID("abc",2,100)', 'MID("abc",1.9,1.9)', 'MID(12345,2,2)',
        'SUBSTITUTE("aaa","a","b",2)', 'SUBSTITUTE("aaa","","b")', 'SUBSTITUTE("aaa","A","b")', 'SUBSTITUTE("aaaa","aa","b")',
        'SUBSTITUTE("aaa","a","b",0)', 'SUBSTITUTE("aaa","a","b",4)', 'SUBSTITUTE("abc","b","")', 'SUBSTITUTE(12345,3,"x")',
        'REPLACE("abcdef",2,3,"X")', 'REPLACE("abc",5,1,"X")', 'REPLACE("abc",0,1,"X")', 'REPT("ab",0)', 'REPT("ab",-1)',
        'EXACT("a","A")', 'EXACT(1,"1")', 'LEN(1/3)', 'LEN(1E+21)', 'LEN(TRUE)', 'LEN(-0)', 'UPPER(TRUE)', 'LOWER(1E+21)',
        'T(1)', 'T("x")', 'T(TRUE)', 'N("3")', 'N(TRUE)', 'N("x")', 'CLEAN("a"&CHAR(7)&"b")', 'PROPER("hello wORLD 1st")',
        'PROPER("o\'neil")', 'CHAR(65)', 'CHAR(0)', 'CHAR(256)', 'CHAR(1.9)', 'NUMBERVALUE("1.234,5",",",".")',
        'NUMBERVALUE("3%")', 'NUMBERVALUE("")', 'TEXTBEFORE("a-b-c","-")', 'TEXTAFTER("a-b-c","-",2)',
        'TEXTSPLIT("a,b",",")', 'FIXED(1234.567,1)', 'FIXED(1234.567,-1,TRUE)', 'DOLLAR(1234.5)',
        'LEFT("abc",)', 'LEN(<A1>)', 'LEN(<A1:A2>)', 'FIND("b",<A1>)',
    ]
    seen = set()
    for i, f in enumerate(q15):
        if f in seen:
            continue
        seen.add(f)
        if f.startswith("LEN(<") or f.startswith("FIND(\"b\",<"):
            a(f"T{i + 1:03d}", f, [["abc"], ["de"]])
        else:
            a(f"T{i + 1:03d}", f)
    # text ordering and comparison
    for i, f in enumerate(['"é"<"f"', '"a"<"B"', '"a"<"A"', '"A"<"a"', '"a"="A"', '"_"<"a"', '"-"<"a"', '"Z"<"a"',
                           '"1"<"a"', '"ab"<"a b"', '"a-b"<"ab"', '"a b"<"ab"', '"é"<"e"', '"e"<"é"', '"ä"<"b"',
                           '"ß"<"ss"', '"ß"="ss"', '"é"="E"', '"a*"="abc"', '"10"<"9"', '10<"9"', '1<"a"', '"a"<1',
                           'TRUE>"a"', 'TRUE>5', "TRUE=1", '"a"<"b"', '"B"<"a"', '"~"<"a"', '"{"<"a"', '"["<"a"',
                           '"0"<"A"', '"."<"-"', '"\'"<"-"', '"a"<"a "', '""<"a"', '"İ"="i"', '"ı"="i"']):
        a(f"O{i + 1:02d}", f)
    # TEXT / number formats
    pairs = [(1234.5678, "0.00"), (1234.5678, "#,##0"), (0.256, "0%"), (0.5, "0.0%"), (1234.5, "#,##0.00"),
             (-1234.5, "#,##0.00;(#,##0.00)"), (0, "0.00;-0.00;zero"), (45000, "yyyy-mm-dd"), (45000.5, "yyyy-mm-dd hh:mm"),
             (45000, "dddd"), (45000, "ddd d mmm yy"), (45000, "mmmm"), (0.75, "h:mm AM/PM"), (1.5, "[h]:mm"),
             (0.0123, "mm:ss.00"), (1234.5, "@"), (1234.5, "0.0E+00"), (0.000123, "0.00E+00"), (1234.5678, "General"),
             (0.3333333, "# ?/?"), (1.25, "# ??/??"), (5, "00000"), (1234567, "#,###,"), (1234567, "0.0,,\"M\""),
             (12, "000-00"), (-5, "0;(0)"), (5, "+0;-0"), (0.5, "General"), (1E+20, "General"), (123456789012, "General"),
             (1234.5, "$#,##0.00"), (1234.5, "[Red]0.0"), (1234.5, "[>1000]\"big\";\"small\""), (-1, "yyyy"), (0, "yyyy-mm-dd"),
             (60, "yyyy-mm-dd"), (61, "yyyy-mm-dd"), (2958465, "yyyy-mm-dd"), (1, "0.0.0"), (1234, "#.##"), (0.1, "#.##"),
             (1, "\\x0"), (100, "0 \"units\""), (1234.5, "_(* #,##0_)"), (12.3456, "0.000"), (0.5, "# ?/?"), (45000.99999999, "hh:mm:ss")]
    for i, (v, fm) in enumerate(pairs):
        fm_q = fm.replace('"', '""')
        a(f"X{i + 1:02d}", f'TEXT({v!r},"{fm_q}")'.replace("e+", "E+"))
    a("X80", 'TEXT("text","@@")')
    a("X81", 'TEXT("text","0.00;;;@")')
    a("X82", 'TEXT(<A1>,"0.00")', [[None]])
    a("X83", 'TEXT(<A1>,"0.00")', [[ERR]])
    a("X84", 'TEXT(<A1>,"0.00")', [["12"]])
    # TEXTJOIN / CONCAT with ranges
    a("J1", 'TEXTJOIN(",",TRUE,<A1:E1>)', [["a", None, EMPTYF, "b", 3]])
    a("J2", 'TEXTJOIN(",",FALSE,<A1:E1>)', [["a", None, EMPTYF, "b", 3]])
    a("J3", 'CONCAT(<A1:E1>)', [["a", None, EMPTYF, "b", 3]])
    a("J4", 'CONCATENATE(<A1:E1>)', [["a", None, EMPTYF, "b", 3]])
    a("J5", 'TEXTJOIN({",",";"},TRUE,"a","b","c")')
    a("J6", 'TEXTJOIN(,TRUE,"a","b")')
    a("J7", 'TEXTJOIN(",",TRUE,<A1:C1>)', [["a", ERR, "b"]])
    a("J8", 'TEXTJOIN(",",1,{1,2;3,4})')
    a("J9", 'CONCAT({1,2;3,4})')
    for fn in ("LEN", "UPPER", "TRIM", "VALUE", "LEFT", "ISNUMBER", "ISTEXT", "T", "N"):
        p.matrix(fn, fn + "({})")
    for fn in ("A", "B"):
        pass
    return p


def lookups():
    p = Probe("lookups", sheet2=True, names={"Q16Name": "=Sheet2!$A$1"})
    a = p.add
    D = [[10, "a"], [20, "b"], [30, "c"], [25, "d"], [5, "e"], ["x", "f"]]
    # open Q16 rows
    a("Q16-01", "VLOOKUP(<D1>,<A1:B4>,2,FALSE)", [[10, "a", None, None], [20, "b"], [30, "c"], [0, "z"]])
    a("Q16-02", "VLOOKUP(<D1>,<A1:B4>,2,FALSE)", [[10, "a", None, 0], [20, "b"], [30, "c"], [0, "z"]])
    a("Q16-03", "VLOOKUP(#N/A,<A1:B1>,2,FALSE)", [[ERR, 5]])
    a("Q16-04", "VLOOKUP(<D1>,<A1:B1>,2,FALSE)", [[ERR, 5, None, ERR]])
    a("Q16-05", "MATCH(#N/A,<A1:A3>,0)", [[1], [ERR], [3]])
    a("Q16-06", "MATCH(<D1>,<A1:A3>,0)", [[1, None, None, ERR], [ERR], [3]])
    a("Q16-07", "XLOOKUP(#N/A,<A1:A3>,<B1:B3>)", [[1, "a"], [ERR, "b"], [3, "c"]])
    a("Q16-08", "XLOOKUP(<D1>,<A1:A3>,<B1:B3>)", [[1, "a", None, ERR], [ERR, "b"], [3, "c"]])
    a("Q16-09", "VLOOKUP(4,<A1:B5>,2)", [[5, "a"], [1, "b"], [9, "c"], [3, "d"], [7, "e"]])
    a("Q16-10", "VLOOKUP(4,<A1:B5>,2,TRUE)", [[5, "a"], [1, "b"], [9, "c"], [3, "d"], [7, "e"]])
    a("Q16-11", 'VLOOKUP(4,<A1:B5>,2)', [[1, "a"], ["x", "b"], [3, "c"], [T, "d"], [9, "e"]])
    a("Q16-12", "MATCH(25,<A1:A3>,-1)", [[10], [20], [30]])
    a("Q16-13", "MATCH(25,<A1:A3>,-1)", [[30], [20], [10]])
    a("Q16-14", "SUM(ROW(A1:A3))")
    a("Q16-15", "ROW(A1:A3)")
    a("Q16-16", "ROW()")
    a("Q16-17", "ROW(A5)")
    a("Q16-18", "COLUMN()")
    a("Q16-19", "COLUMN(C5:E5)")
    a("Q16-20", "SUM(XLOOKUP(2,<A1:A3>,<B1:B3>):XLOOKUP(3,<A1:A3>,<B1:B3>))", [[1, 10], [2, 20], [3, 30]])
    a("Q16-21", "XLOOKUP(2,<A1:A3>,<B1:C3>)", [[1, 10, 100], [2, 20, 200], [3, 30, 300]])
    a("Q16-22", "SUM(XLOOKUP(2,<A1:A3>,<B1:C3>))", [[1, 10, 100], [2, 20, 200], [3, 30, 300]])
    a("Q16-23", "XLOOKUP({2,3},<A1:A3>,<B1:B3>)", [[1, 10], [2, 20], [3, 30]])
    a("Q16-24", "XLOOKUP(3,<A1:C1>,<A2:C3>)", [[1, 2, 3], [10, 20, 30], [100, 200, 300]])
    # binary search modes with blanks
    asc = [[1], [None], [3], [5], [None], [9]]
    for sm in (2, -2):
        for mm in (0, -1, 1):
            a(f"Q16-B{sm}{mm}", f"XLOOKUP(4,<A1:A6>,<A1:A6>,\"nf\",{mm},{sm})", asc)
    a("Q16-M1", "MATCH(4,<A1:A6>,1)", asc)
    a("Q16-M2", "MATCH(10,<A1:A6>,1)", asc)
    a("Q16-M3", "MATCH(0,<A1:A6>,1)", asc)
    # md Q16 battery on data A1:B6
    for i, f in enumerate(["VLOOKUP(25,<A1:B6>,2,TRUE)", "VLOOKUP(25,<A1:B6>,2,FALSE)", "VLOOKUP(24,<A1:B6>,2,TRUE)",
                           'VLOOKUP("x",<A1:B6>,2,TRUE)', 'VLOOKUP("*",<A1:B6>,2,FALSE)', "VLOOKUP(10,<A1:B6>,3,FALSE)",
                           "VLOOKUP(10,<A1:B6>,0)", "VLOOKUP(10,<A1:B6>,1.9)", "VLOOKUP(10,<A1:B6>,,FALSE)",
                           "MATCH(25,<A1:A6>,0)", "MATCH(25,<A1:A6>,1)", "MATCH(25,<A1:A6>,-1)", "MATCH(25,<A1:A6>)",
                           'MATCH("a*",<B1:B6>,0)', 'MATCH("x",<A1:A6>,0)', 'MATCH("X",<A1:A6>,1)',
                           "INDEX(<A1:B6>,0,2)", "SUM(INDEX(<A1:B6>,0,1))", "INDEX(<A1:B6>,2,0)", "INDEX(<A1:A6>,7)",
                           "INDEX(<A1:A6>,0)", "INDEX(<A1:B6>,2)", "INDEX(<A1:B2>,,)", "INDEX(<A1:B2>,1,)", "INDEX(<A1:A6>,2.9)",
                           "INDEX(<A1:A6>,-1)", 'INDEX(<A1:A6>,"2")',
                           "XLOOKUP(25,<A1:A6>,<B1:B6>)", "XLOOKUP(24,<A1:A6>,<B1:B6>,\"nf\")", "XLOOKUP(24,<A1:A6>,<B1:B6>,,-1)",
                           "XLOOKUP(24,<A1:A6>,<B1:B6>,,1)", "XLOOKUP(\"*\",<A1:A6>,<B1:B6>,,2)", 'XLOOKUP("?",<B1:B6>,<A1:A6>,,2)',
                           "XLOOKUP(25,<A1:A6>,<B1:B6>,,0,-1)", "XLOOKUP(10,<A1:A6>,<B1:B6>,,0,1)", "XLOOKUP(25,<A1:A6>,<B1:B5>)",
                           'CHOOSE(0,"a","b")', 'CHOOSE(1,"a","b")', 'CHOOSE(2.9,"a","b")', 'CHOOSE("2","a","b")',
                           'CHOOSE(3,"a","b")', 'CHOOSE(-1,"a","b")', "CHOOSE(<A1>,1,2)", 'CHOOSE(TRUE,"a","b")',
                           "SUM(CHOOSE({1,2},10,20))", "ROWS(<A1:B6>)", "COLUMNS(<A1:B6>)", "ROWS(5)", "SUM(<A1:B6> <B1:B6>)",
                           "SUM(<A1:A3>:<B6>)", "SUM(<A1:A3>,<B1:B6>)", "ADDRESS(2,3)", "ADDRESS(2,3,4)", "ADDRESS(2,3,1,FALSE)",
                           'ADDRESS(2,3,1,TRUE,"Sheet 2")', "ISREF(<A1>)", "ISREF(INDEX(<A1:B6>,1,1))", "ISREF(OFFSET(<A1>,1,1))",
                           "LOOKUP(25,<A1:A6>,<B1:B6>)", "LOOKUP(2,<A1:A3>)", "TRANSPOSE(<A1:A3>)", "SUM(TRANSPOSE(<A1:A3>))"]):
        a(f"Q16-L{i + 1:02d}", f, D if "<" in f else None)
    a("Q16-H1", "HLOOKUP(25,<A1:F2>,2,TRUE)", [[10, 20, 30, 25, 5, "x"], ["a", "b", "c", "d", "e", "f"]])
    a("Q16-H2", "HLOOKUP(25,<A1:F2>,2,FALSE)", [[10, 20, 30, 25, 5, "x"], ["a", "b", "c", "d", "e", "f"]])
    a("Q16-H3", "HLOOKUP(10,<A1:F2>,3,FALSE)", [[10, 20, 30, 25, 5, "x"], ["a", "b", "c", "d", "e", "f"]])
    a("Q16-H4", "HLOOKUP(10,<A1:F2>,0)", [[10, 20, 30, 25, 5, "x"], ["a", "b", "c", "d", "e", "f"]])
    # OFFSET / INDIRECT
    g5 = [[1, 2], [3, 4], [5, 6]]
    for i, f in enumerate(["SUM(OFFSET(<A1>,1,1,2,1))", "OFFSET(<A1>,1,1)", "SUM(OFFSET(<A1>,1,1,0,1))", "SUM(OFFSET(<A1>,1,1,-1,1))",
                           "SUM(OFFSET(<A1>,1,1,-2,-2))", "OFFSET(<A1>,-5,0)", "OFFSET(<A1>,0,-20)", "OFFSET(<A1>,0,0,1,1)",
                           "SUM(OFFSET(<A1:B2>,1,0))", "SUM(OFFSET(<A1>,1,1,1.9,1))", "OFFSET(<A1>,1.9,0)", "ROWS(OFFSET(<A1>,0,0,3,1))",
                           "SUM(OFFSET(Sheet2!A1,0,0))", "SUM(OFFSET(Sheet2!A1:B2,0,0))", "OFFSET(<A1>,1048576,0)",
                           "OFFSET(<A1>,0,0,1048576,1)", 'OFFSET(<A1>,"1",0)']):
        a(f"Q16-O{i + 1:02d}", f, g5)
    for i, f in enumerate(['INDIRECT("A1")', 'INDIRECT("Sheet2!A1")', "INDIRECT(\"'My sheet'!A1\")", 'INDIRECT("R1C1",FALSE)',
                           'INDIRECT("A1:A3")', 'SUM(INDIRECT("A1:A3"))', 'INDIRECT("")', 'INDIRECT("Q16Name")', 'INDIRECT(<A1>)',
                           'INDIRECT("Sheet2!B2")', 'INDIRECT("Nope!A1")', 'INDIRECT("A0")', 'INDIRECT("$A$1")', 'INDIRECT("R[1]C[1]",FALSE)',
                           'INDIRECT("Sheet2!"&"A1")', "ISREF(INDIRECT(\"A1\"))", 'INDIRECT("A1",TRUE)', 'INDIRECT("a1")',
                           'INDIRECT("1:1")', 'ROWS(INDIRECT("1:3"))', 'INDIRECT(" A1")', 'INDIRECT("Sheet2!A1:B2")']):
        a(f"Q16-I{i + 1:02d}", f, [["A1"]] if "<A1>" in f else None)
    a("Q16-X01", "SUM(OFFSET(<B2>,0,0,-2,-2))", [[1, 2], [3, 4]])
    a("Q16-X02", "SUM(OFFSET(<B2>,0,0,-2,1))", [[1, 2], [3, 4]])
    a("Q16-X03", "SUM(OFFSET(<B2>,0,0,1,-2))", [[1, 2], [3, 4]])
    a("Q16-X04", 'INDIRECT("A")')
    a("Q16-X05", 'INDIRECT("NoSuchName")')
    blk = [["k", None, 5], ["j", "v", 6]]
    a("Q16-X06", 'ISBLANK(VLOOKUP("k",<A1:B2>,2,FALSE))', blk)
    a("Q16-X07", 'VLOOKUP("k",<A1:B2>,2,FALSE)&""', blk)
    a("Q16-X08", 'VLOOKUP("k",<A1:B2>,2,FALSE)', blk)
    a("Q16-X09", 'VLOOKUP("k",<A1:B2>,2,FALSE)+1', blk)
    a("Q16-X10", 'ISBLANK(INDEX(<A1:B2>,1,2))', blk)
    a("Q16-X11", 'ISBLANK(XLOOKUP("k",<A1:A2>,<B1:B2>))', blk)
    a("Q16-X12", 'XLOOKUP("k",<A1:A2>,<B1:B2>)&""', blk)
    return p


def dates():
    p = Probe("dates")
    a = p.add
    q17 = ["EDATE(1,1)", "EDATE(31,1)", "EDATE(60,12)", "EOMONTH(1,0)", "EOMONTH(32,0)", "WEEKDAY(1)", "WEEKDAY(7)", "EDATE(0,1)",
           "DAY(45000.99999999999)", "DAY(45000.999999999)", "HOUR(45000.99999999999)", "MINUTE(45000.99999999999)",
           "SECOND(45000.99999999999)", "SECOND(0.999999)", "SECOND(0.5+1/86400/2)", "MONTH(45000.99999999999)", "TEXT(45000.99999999999,\"yyyy-mm-dd hh:mm:ss\")",
           "DATE(2026,13,1)", "DATE(2026,0,0)", "DATE(2026,2,30)", "DATE(2026,-1,1)", "DATE(2026,1,-1)", "DATE(1899,12,31)", "DATE(1900,1,0)", "DATE(1900,1,-1)",
           "DATE(1900,2,29)", "DATE(1900,2,28)", "DATE(1900,3,1)", "DATE(1900,0,1)", "DATE(10000,1,1)", "DATE(9999,12,31)", "DATE(9999,12,32)", "DATE(-1,1,1)",
           'DATE("2026",1,1)', 'DATE("x",1,1)', "DATE(2026.9,1.9,1.9)", "DATE(0,1,1)", "DATE(99,1,1)", "DATE(100,1,1)", "DATE(1899,1,1)", "DATE(1900,1,1)",
           "DAY(0)", "MONTH(0)", "YEAR(0)", "DAY(60)", "MONTH(60)", "YEAR(60)", "DAY(61)", "DAY(-1)", "YEAR(2958465)", "YEAR(2958466)", "DAY(1)",
           'DAY("2026-01-31")', 'DAY("1/31/2026")', 'MONTH("31 Jan 2026")', 'YEAR("2026")', 'DAY("x")', "DAY(TRUE)", 'DAY("")',
           "EDATE(DATE(2026,1,31),1)", "EDATE(DATE(2026,1,31),-1)", "EDATE(DATE(2026,3,31),-1)", "EDATE(DATE(2024,2,29),12)", "EDATE(45000.75,1)",
           "EDATE(DATE(2026,1,31),1.9)", "EDATE(-1,1)", 'EDATE("2026-01-31",1)', "EDATE(2958465,1)", "EDATE(DATE(2026,1,31),0)",
           "EOMONTH(DATE(2026,1,15),0)", "EOMONTH(DATE(2026,1,15),-1)", "EOMONTH(DATE(2026,1,15),13)", "EOMONTH(45000.75,0)", "EOMONTH(0,0)", "EOMONTH(-1,0)",
           "EOMONTH(DATE(2024,2,1),0)", "EOMONTH(59,0)", "EOMONTH(60,0)", "EOMONTH(60,-1)",
           "WEEKDAY(0)", "WEEKDAY(1)", "WEEKDAY(60)", "WEEKDAY(61)", "WEEKDAY(-1)", "WEEKDAY(45000.99)",
           "WEEKDAY(DATE(2026,11,28),1)", "WEEKDAY(DATE(2026,11,28),2)", "WEEKDAY(DATE(2026,11,28),3)", "WEEKDAY(DATE(2026,11,28),11)",
           "WEEKDAY(DATE(2026,11,28),12)", "WEEKDAY(DATE(2026,11,28),13)", "WEEKDAY(DATE(2026,11,28),14)", "WEEKDAY(DATE(2026,11,28),15)",
           "WEEKDAY(DATE(2026,11,28),16)", "WEEKDAY(DATE(2026,11,28),17)", "WEEKDAY(DATE(2026,11,28),0)", "WEEKDAY(DATE(2026,11,28),4)", "WEEKDAY(DATE(2026,11,28),10)",
           "WEEKDAY(0,2)", "WEEKDAY(1,2)", "WEEKDAY(60,2)", "WEEKDAY(0,3)", "WEEKDAY(60,11)", "WEEKDAY(0,17)", "WEEKDAY(1,17)",
           "ISNUMBER(TODAY())", "ISNUMBER(NOW())", "TODAY()=INT(NOW())", "NOW()-TODAY()<1", "TODAY()>45000", "INT(NOW())=NOW()",
           "WEEKNUM(DATE(2026,1,1))", "WEEKNUM(DATE(2026,1,1),2)", "ISOWEEKNUM(DATE(2026,1,1))", "DAYS(DATE(2026,3,1),DATE(2026,2,1))",
           "DATEDIF(DATE(2020,1,31),DATE(2020,3,1),\"m\")", "DATEVALUE(\"2026-01-31\")", 'DATEVALUE("1/31/2026")', 'DATEVALUE("x")',
           'TIMEVALUE("12:00")', "TIME(25,0,0)", "TIME(0,0,-1)", "TIME(12,30,45.9)", "TIME(24,0,0)", "TIME(0,1440,0)", "TIME(-1,0,0)",
           "NETWORKDAYS(DATE(2026,1,1),DATE(2026,1,31))", "WORKDAY(DATE(2026,1,1),5)", "YEARFRAC(DATE(2026,1,1),DATE(2026,7,1))",
           "DAY(EOMONTH(DATE(2026,2,1),0))", "HOUR(0.5)", "MINUTE(0.0007)", "SECOND(0.00001)", "HOUR(-0.5)", "HOUR(1.75)"]
    for i, f in enumerate(q17):
        a(f"D{i + 1:03d}", f)
    return p


def dates1904():
    p = Probe("dates1904", date1904=True)
    for i, f in enumerate(["DATE(1904,1,1)", "DATE(1904,1,2)", "DATE(1903,12,31)", "DATE(1900,1,1)", "DATE(1899,12,31)", "WEEKDAY(0)",
                           "WEEKDAY(1)", "DAY(0)", "MONTH(0)", "YEAR(0)", "DAY(1)", "DAY(-1)", "YEAR(2957003)", "YEAR(2957004)", "EDATE(0,1)", "EOMONTH(0,0)",
                           "EOMONTH(60,0)", "WEEKDAY(DATE(1904,1,1))", "TEXT(0,\"yyyy-mm-dd\")", "TEXT(1462,\"yyyy-mm-dd\")", "DATEVALUE(\"1904-01-01\")",
                           "DATEVALUE(\"1900-01-01\")", "NOW()>0", "TODAY()>40000"]):
        p.add(f"E{i + 1:02d}", f)
    return p


def dynamic():
    p = Probe("dynamic", names={"Q19Nm": "=100"})
    a = p.add
    mix = [[T], ["b"], [2], [ERR], ["a"], [FA], [None]]
    a("Q19-01", "SORT(<A1:A7>)", mix)
    a("Q19-02", "SORT(<A1:A7>,1,-1)", mix)
    a("Q19-03", "SORT(<A1:A3>)", [[2], [None], [1]])
    a("Q19-04", "SORT(<A1:A3>,1,-1)", [[2], [None], [1]])
    a("Q19-05", "SORT(<A1:A3>)", [["b"], ["B"], ["a"]])
    a("Q19-06", "SORT(<A1:A6>)", [["é"], ["f"], ["e"], ["Z"], ["_"], ["1"]])
    a("Q19-07", "SORT(<A1:A6>)", [["a b"], ["ab"], ["a-b"], ["a_b"], ["a.b"], ["a'b"]])
    tbl = [[3, "x"], [1, "y"], [2, "x"], [1, "y"], [EMPTYF, "z"], [ERR, "x"], [5, EMPTYF], [3, "x"]]
    a("Q19-08", "SORT(<A1:B8>,1,1)", tbl)
    a("Q19-09", "SORT(<A1:B8>,2,-1)", tbl)
    a("Q19-10", "SORT(<A1:B8>,{2,1},{1,-1})", tbl)
    a("Q19-11", "SORT(<A1:B8>,3)", tbl)
    a("Q19-12", "SORT(<A1:B8>,1,2)", tbl)
    a("Q19-13", "SORT(<A1:D1>,1,1,TRUE)", [[3, 1, 2, 1]])
    a("Q19-14", "SORT(<A1:D2>,2,-1,TRUE)", [[3, 1, 2, 1], [1, 2, 3, 4]])
    a("Q19-15", "SORT(<A1:A3>,,-1)", [[1], [3], [2]])
    a("Q19-16", "SORTBY(<A1:B8>,<A1:A8>,1,<B1:B8>,-1)", tbl)
    a("Q19-17", "SORTBY(<A1:A3>,<B1:B2>)", [[1, 3], [2, 1], [3]])
    a("Q19-18", "SORTBY(<A1:A3>,<B1:B3>,1)", [[1, 3], [2, 1], [3, 2]])
    a("Q19-19", "SORTBY(<A1:A3>,<B1:B3>,-1)", [["a", 3], ["b", 1], ["c", 2]])
    a("Q19-20", "SORT({3;1;2})")
    a("Q19-21", "SORT(5)")
    a("Q19-22", "SORT(<A1:A3>)", [[ERR], [2], [1]])
    # FILTER
    a("Q19-30", "FILTER(<A1:B8>,<A1:A8>>1)", tbl)
    a("Q19-31", "FILTER(<A1:B8>,<A1:A8>>100)", tbl)
    a("Q19-32", 'FILTER(<A1:B8>,<A1:A8>>100,"none")', tbl)
    a("Q19-33", "FILTER(<A1:A3>,{TRUE;#N/A;FALSE})", [[1], [2], [3]])
    a("Q19-34", "FILTER(<A1:A3>,{TRUE;\"x\";FALSE})", [[1], [2], [3]])
    a("Q19-35", "FILTER(<A1:A3>,{1;0;2})", [[1], [2], [3]])
    a("Q19-36", "FILTER(<A1:A3>,TRUE)", [[1], [2], [3]])
    a("Q19-37", "FILTER(<A1:A3>,1)", [[1], [2], [3]])
    a("Q19-38", "FILTER(<A1:A3>,0)", [[1], [2], [3]])
    a("Q19-39", "FILTER(<A1:A3>,{TRUE;FALSE})", [[1], [2], [3]])
    a("Q19-40", "FILTER(<A1:C1>,{TRUE,FALSE,TRUE})", [[1, 2, 3]])
    a("Q19-41", "FILTER(<A1:C2>,{TRUE,FALSE,TRUE})", [[1, 2, 3], [4, 5, 6]])
    a("Q19-42", "FILTER(<A1:A3>,<B1:B3>)", [[1, T], [2, FA], [3, "x"]])
    a("Q19-43", "FILTER(<A1:A3>,<B1:B3>)", [[1, T], [2, FA], [3, ERR]])
    a("Q19-44", "FILTER(<A1:A3>,<B1:B3>)", [[1, T], [2, FA], [3, None]])
    a("Q19-45", "FILTER(<A1:A3>,<B1:B3>=\"x\")", [[1, "x"], [2, "X"], [3, "y"]])
    a("Q19-46", "FILTER(<A1:A3>,<B1:B3>=\"x\",#N/A)", [[1, "x"], [2, "X"], [3, "y"]])
    a("Q19-47", "FILTER(<A1:A4>,NA())", [[1], [2], [3], [4]])
    a("Q19-4B", "FILTER(<A1:A4>,{TRUE;#N/A;FALSE;TRUE})", [[1], [2], [3], [4]])
    a("Q19-49", "SORTBY(<A1:A4>,<B1:B4>,,<C1:C4>,-1)", [[1, 2, 5], [2, 1, 6], [3, 2, 7], [4, 1, 8]])
    a("Q19-4A", "SORTBY(<A1:A4>,<B1:B4>,,<C1:C4>)", [[1, 2, 5], [2, 1, 6], [3, 2, 7], [4, 1, 8]])
    # UNIQUE
    a("Q19-50", "UNIQUE(<A1:A8>)", [[3], [1], [2], [1], [None], [0], [3], [None]])
    a("Q19-51", "UNIQUE(<A1:A3>)", [[None], [0], [EMPTYF]])
    a("Q19-52", "UNIQUE(<A1:A4>)", [["a"], ["A"], ["a"], ["b"]])
    a("Q19-53", "UNIQUE(<A1:B8>)", tbl)
    a("Q19-54", "UNIQUE(<A1:A8>,,TRUE)", [[3], [1], [2], [1], [None], [0], [3], [None]])
    a("Q19-55", "UNIQUE(<A1:D1>,TRUE)", [[3, 1, 3, 2]])
    a("Q19-56", "UNIQUE(<A1:D1>,TRUE,TRUE)", [[3, 1, 3, 2]])
    a("Q19-57", "UNIQUE(<A1:A4>)", [[ERR], [1], [ERR], [1]])
    a("Q19-58", "UNIQUE(<A1:A4>)", [["1"], [1], ["1"], [T]])
    a("Q19-59", "UNIQUE(<A1:A3>,,TRUE)", [[1], [1], [1]])
    a("Q19-60", "UNIQUE(5)")
    # SEQUENCE
    for i, f in enumerate(["SEQUENCE(3)", "SEQUENCE(2,3)", "SEQUENCE(2,3,10,5)", "SEQUENCE(0)", "SEQUENCE(-1)", "SEQUENCE(1.5)",
                           "SEQUENCE(1,1,\"a\")", "SEQUENCE(1048577)", "SEQUENCE(2,0)", "SEQUENCE(1,3,1,0)", "SEQUENCE(1,3,5,-1)",
                           "SEQUENCE(2.9,2.9)", "SEQUENCE({2,3})", "SEQUENCE(3,,,2)", "SEQUENCE(1,1,TRUE)", "SEQUENCE(\"2\")",
                           "SEQUENCE(,2)", "SEQUENCE(2,1,0.5,0.25)", "SEQUENCE(1,1,1E+300,1E+300)", "SEQUENCE(1,2,1E+308,1E+308)"]):
        a(f"Q19-7{i:02d}", f)
    a("Q19-80", "SEQUENCE(<A1>)", [[3]], extra={})
    a("Q19-81", "SEQUENCE(<A1:A2>)", [[2], [3]])
    a("Q19-82", "SEQUENCE(2)+SEQUENCE(1,3)")
    a("Q19-83", "SEQUENCE(3)*{1,2}+0")
    a("Q19-84", "SEQUENCE(3)+SEQUENCE(2)")
    # TRANSPOSE / LET
    a("Q19-90", "TRANSPOSE(<A1:C2>)", [[1, 2, 3], [4, 5, 6]])
    a("Q19-91", "TRANSPOSE(5)")
    a("Q19-92", "TRANSPOSE(<A1:C1>)", [[1, ERR, "x"]])
    a("Q19-93", "TRANSPOSE({1,2;3,4})")
    a("Q19-94", "TRANSPOSE(<A1:A3>)", [[1], [None], [3]])
    a("Q19-95", "LET(_xlpm.x,5,_xlpm.x*2)")
    a("Q19-96", "LET(_xlpm.x,5,_xlpm.y,_xlpm.x*2,_xlpm.y+1)")
    a("Q19-97", "LET(_xlpm.x,5,LET(_xlpm.x,7,_xlpm.x)+_xlpm.x)")
    a("Q19-98", "LET(_xlpm.Q19Nm,5,_xlpm.Q19Nm*2)")
    a("Q19-99", "Q19Nm*2")
    a("Q19-9A", "LET(_xlpm.x,5,7)")
    a("Q19-9B", "LET(_xlpm.r,<A1:A3>,_xlpm.r)", [[1], [2], [3]])
    a("Q19-9C", "LET(_xlpm.r,<A1:A3>,SUM(_xlpm.r))", [[1], [2], [3]])
    a("Q19-9D", "LET(_xlpm.a,SEQUENCE(3),_xlpm.a*_xlpm.a)")
    a("Q19-9E", "LET(_xlpm.x,1/0,IFERROR(_xlpm.x,0))")
    a("Q19-9F", "LET(_xlpm.x,<A1:A3>,ROWS(_xlpm.x))", [[1], [2], [3]])
    a("Q19-9G", "LET(_xlpm.x,<A1:A3>,ISREF(_xlpm.x))", [[1], [2], [3]])
    # Q9 spill cases
    a("Q9-a", "SEQUENCE(3)", extra={("C", 2): 5})
    a("Q9-a2", "SEQUENCE(3)", extra={("D", 0): 5})
    a("Q9-b", "<A1:A5>*2", [[1], [2], [3], [4], ["x"]])
    a("Q9-b2", "<A1:A5>*2", [[1], [2], [3], [4], [5]])
    a("Q9-c", "SEQUENCE(2,2)", merge=("D", 0, 1))
    a("Q9-c2", "SEQUENCE(2,2)", merge=("C", 1, 2))
    a("Q9-g", "SEQUENCE(2,2)", extra={("D", 1): "x"})
    a("Q9-h", "<A1:A3>", [[1], [2], [3]])
    a("Q9-j", "SEQUENCE(3)", h=3)
    return p


def typed_cases(p):
    """Write typed/<name>.tsv: id, row, formula (displayed form, typed by AppleScript), setup cells."""
    os.makedirs(TYPED, exist_ok=True)
    row, lines = 2, []
    for case in p.cases:
        h = max(len(case.grid), 9)
        setup = []
        for dr, grow in enumerate(case.grid):
            for dc, v in enumerate(grow):
                if v is None:
                    continue
                addr = xl_rowcol_to_cell(row - 1 + dr, p.inputcol + dc)
                setup.append(f"{addr}=" + (f"s:{v}" if isinstance(v, str) else f"n:{v}"))
        f = tr(case.f, p, row - 1, p.inputcol, "C%d" % row)
        lines.append("\t".join([case.id, str(row), "=" + f, ";;".join(setup)]))
        row += h
    with open(os.path.join(TYPED, p.name + ".tsv"), "w", encoding="utf-8") as fh:
        fh.write("\n".join(lines) + "\n")
    return len(p.cases)


def blank():
    wb = xlsxwriter.Workbook(os.path.join(OUT, "blank.xlsx"))
    ws = wb.add_worksheet("typed")
    ws.set_column(0, 2, 30)
    for c, t in enumerate(["id", "formula", "formula cell", "inputs ->"]):
        ws.write_string(0, c, t)
    wb.close()


def arity():
    """Formulas Excel's own parser refuses to accept (wrong argument counts): kept apart, a repair prompt
    here must not damage the other probes. Read what Excel shows after loading (formula, or a cleared cell)."""
    p = Probe("typed", dynamic=True)
    for i, f in enumerate(["IFS(TRUE,1,2)", "IFS(FALSE,1,TRUE)", "SWITCH(1,1)", "CONCAT()", "CONCATENATE()", "ABS()", "ABS(1,2)",
                           "SUM()", "IF(1,2,3,4)", "IF()", "ROUND(1)", "LET(x,5)", "LET(x,5,y)", "LET(1,5,1)",
                           "LET(x,5,x,6,x)", "LET(x,5,x*2)", "LET(x,5,7)", "XLOOKUP(1,A1:A2)", "NOW(1)", "PI(1)", "SUM(,)", "SUM(1,,)"]):
        p.add(f"AR{i + 1:02d}", f)
    g = [[1], [2], [3], [4]]
    p.add("AR30", "FILTER(<A1:A4>,{TRUE;NA();FALSE;TRUE})", g)
    p.add("AR31", "SORT(<A1:A4>,1,2)", g)
    p.add("AR32", "SEQUENCE(3)*{1,2}")
    p.add("AR33", "SORT(<A1:A4>,5)", g)
    p.add("AR34", "{1,2;3}")
    p.add("AR35", "SUM({1,2;3,4})")
    p.add("AR36", "SUMPRODUCT({1,2},{1;2})")
    return p


def core():
    p = Probe("core", names={"Q11Left": "=core!XFD1", "Q11Right": "=core!B1", "Q11Self": "=core!A1"})
    a = p.add
    # Q8 cycles: formula cell and grid cells reference each other (iteration OFF, then ON in core-iter)
    a("Q8a-1", "<A1>+1", [[F("={@}+1")]])
    a("Q8a-2", "<A1>+5", [[F("=<B1>+1"), F("=<A1>+1")]])
    a("Q8a-3", "IF(ISNUMBER(<A1>),<A1>,-1)", [[F("={@}+1")]])
    a("Q8b", "{@}+1")
    a("Q8c", "IF(FALSE,{@},7)")
    a("Q8d", "IF(TRUE,7,{@})")
    a("Q8e", "ISERROR({@})")
    a("Q8f", "SUM(<A1:A2>)", [[1], [F("={@}")]])
    a("Q8g", "<A1>", [[F("=<A2>")], [F("=<A1>")]])
    a("Q8h", "NA()+0")
    # Q11 relative names (copy semantics: the name moves with the cell it is used in)
    a("Q11-1", "Q11Left")
    a("Q11-2", "Q11Right", [[10]])
    a("Q11-3", "Q11Right+1", [[10]])
    a("Q11-4", "Q11Self")
    a("Q11-5", "ISREF(Q11Right)", [[10]])
    a("Q11-6", "Q11Right*Q11Right", [[10]])
    return p


def nocalcchain():
    """Q10: workbook without calcChain and without fullCalcOnLoad, cached values in place."""
    path = os.path.join(OUT, "nocalcchain.xlsx")
    tmp = path + ".tmp"
    wb = xlsxwriter.Workbook(tmp)
    ws = wb.add_worksheet("Budget")
    ws.set_column(0, 3, 20)
    for c, t in enumerate(["id", "formula", "formula cell", "inputs ->"]):
        ws.write_string(0, c, t)
    rows = [("Q10-1", "D2*2", "=D2*2", 10, 5), ("Q10-2", "C2+1", "=C2+1", 11, None), ("Q10-3", "SUM(C2:C3)", "=SUM(C2:C3)", 21, None),
            ("Q10-4", "D5+D6", "=D5+D6", 3, None)]
    ws.write_number(1, 3, 5)
    ws.write_number(4, 3, 1)
    ws.write_number(5, 3, 2)
    for i, (id, ft, f, val, _) in enumerate(rows):
        ws.write_string(1 + i, 0, id)
        ws.write_string(1 + i, 1, ft)
        ws.write_formula(1 + i, 2, f, None, val)
    wb.close()
    with zipfile.ZipFile(tmp) as zin, zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as zout:
        for item in zin.infolist():
            data = zin.read(item.filename)
            if item.filename == "xl/workbook.xml":
                s = data.decode()
                s = re.sub(r"<calcPr[^>]*/>", '<calcPr calcId="191029"/>', s)
                assert "fullCalcOnLoad" not in s
                data = s.encode()
            if item.filename == "xl/calcChain.xml":
                continue
            zout.writestr(item, data)
    os.remove(tmp)
    with zipfile.ZipFile(path) as z:
        names = z.namelist()
        assert "xl/calcChain.xml" not in names
        assert "fullCalcOnLoad" not in z.read("xl/workbook.xml").decode()
    return len(rows)


def main():
    shutil.rmtree(OUT, ignore_errors=True)
    os.makedirs(OUT)
    total = {}
    for fn in (text, lookups, dates, dates1904, core):
        p = fn()
        total[p.name] = build(p)
    for fn in (mathlogic, aggregates, dynamic):
        for q in fn().chunks(15):
            total[q.name] = build(q)
    blank()
    shutil.rmtree(TYPED, ignore_errors=True)
    t = arity()
    total["typed"] = typed_cases(t)
    total["nocalcchain"] = nocalcchain()
    for k, v in total.items():
        print(f"{k}: {v} cases")
    print("total:", sum(total.values()))


if __name__ == "__main__":
    sys.exit(main())
