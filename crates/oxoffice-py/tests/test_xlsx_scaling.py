"""xlsx: a read costs the cells it reads, an edit the rows it writes. The measure is the bytes the extension allocates
(scaling_bytes.py): exact, the same from one run to the next. A bulk read (cells, values, CSV, Markdown) or a render to
PDF of a sheet of 4N rows, each with an array formula and its own cell style, allocates about 4 times what it does at N
rows, not 16; so does the first read of a workbook of 4N cell styles, and a read of one row of 4W cells; and N
single-cell reads, writes (spilling formulas among them) or style edits allocate about the same whatever the size of the
sheet.

The workbooks are written here: a tall sheet (N rows: a number, an array formula over its own cell, a number in one of
N cell styles, each following its own named style) and a wide one (one row of W numbers)."""
import datetime
import io
import zipfile

import pytest

import oxoffice.xlsx as oxlsx

from scaling_bytes import assert_time, check_growth, measure, slope

N = 2000
W = 4000
# A read that follows the cells measures about 4 times at 4N, one that grows faster 16 times: it fails over LINEAR
# times. A read whose cells do not grow allocates about the same: each row (or cell, in the wide row) the large
# workbook has more costs it at most SLOPE bytes.
# Measured (2026-12-11, Linux): the 7 reads that follow their cells allocate 3.98 to 4.08 times as many bytes at 4 times the
# size, the 6 that do not allocate the same to the byte.
LINEAR, SLOPE = 8, 16
# The clock criterion of the timed mode (OXOFFICE_SCALING=timed, a sequential run on a quiet runner): the least time at
# 4 times the size under LINEAR (or RATIO) times the small one plus FLOOR_MS. Calls that fail on time and pass on bytes,
# with their measured ratio:
RATIO, FLOOR_MS = 2.5, 5
SLOW = {}
MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
RELS = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"


def workbook(rows):
    """A workbook of one sheet holding `rows` (each a list of `<c>` elements without their `r`), and as many cell
    styles as rows, each following its own named style."""
    styles = max(len(rows), 1)
    sheet = "".join(
        f'<row r="{r + 1}">' + "".join(cells) + "</row>" for r, cells in enumerate(rows)
    )
    xfs = "".join(f'<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="{i}"/>' for i in range(styles))
    parts = {
        "[Content_Types].xml": (
            '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>'
            '<Override PartName="/xl/workbook.xml" '
            'ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>'
            '<Override PartName="/xl/worksheets/sheet1.xml" '
            'ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'
            '<Override PartName="/xl/styles.xml" '
            'ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>'
        ),
        "_rels/.rels": (
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            f'<Relationship Id="rId1" Type="{RELS}/officeDocument" Target="xl/workbook.xml"/></Relationships>'
        ),
        "xl/workbook.xml": (
            f'<workbook xmlns="{MAIN}" xmlns:r="{RELS}"><sheets>'
            '<sheet name="Data" sheetId="1" r:id="rId1"/></sheets></workbook>'
        ),
        "xl/_rels/workbook.xml.rels": (
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            f'<Relationship Id="rId1" Type="{RELS}/worksheet" Target="worksheets/sheet1.xml"/>'
            f'<Relationship Id="rId2" Type="{RELS}/styles" Target="styles.xml"/></Relationships>'
        ),
        "xl/worksheets/sheet1.xml": f'<worksheet xmlns="{MAIN}"><sheetData>{sheet}</sheetData></worksheet>',
        "xl/styles.xml": (
            f'<styleSheet xmlns="{MAIN}"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts>'
            '<fills count="1"><fill><patternFill patternType="none"/></fill></fills>'
            '<borders count="1"><border/></borders>'
            f'<cellStyleXfs count="{styles}">'
            + '<xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>' * styles
            + f'</cellStyleXfs><cellXfs count="{styles}">{xfs}</cellXfs><cellStyles count="{styles}">'
            + "".join(f'<cellStyle name="Style {i}" xfId="{i}"/>' for i in range(styles))
            + "</cellStyles></styleSheet>"
        ),
    }
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as package:
        for name, text in parts.items():
            package.writestr(name, text)
    return out.getvalue()


def tall(rows):
    return workbook([
        [f'<c r="A{r}"><v>{r}</v></c>', f'<c r="B{r}"><f t="array" ref="B{r}">A{r}*2</f><v>{2 * r}</v></c>',
         f'<c r="C{r}" s="{r - 1}"><v>{r}</v></c>']
        for r in range(1, rows + 1)
    ])


def wide(columns):
    return workbook([[f"<c><v>{column}</v></c>" for column in range(columns)]])


class Book:
    """A workbook read once before it is timed, so that what a timed read costs is the read itself."""

    def __init__(self, data):
        self.data = data
        self.wb = oxlsx.Workbook.from_bytes(data)
        self.ws = self.wb.sheets[0]
        self.used = self.ws.used_range


def sort_the_other_way(book):
    """Sorts the numbers of column A, the other way round each call: every row of the block moves."""
    book.descending = not getattr(book, "descending", False)
    last = book.used.split(":")[1].lstrip("ABCDEFGHIJKLMNOPQRSTUVWXYZ")
    return book.ws.sort(f"A1:A{last}", by=("A", "desc" if book.descending else "asc"))


# Each read of a sized workbook, and whether its cells grow with it.
TIMED = {
    "Worksheet.cells": (lambda book: book.ws.cells(book.used), True),
    "Worksheet.values": (lambda book: book.ws.values(book.used), True),
    "Worksheet.to_csv": (lambda book: book.ws.to_csv(), True),
    "Workbook.to_markdown": (lambda book: book.wb.to_markdown(), True),
    # The render costs its printed cells and its pages: 4 times the rows are 4 times the pages.
    "Workbook.to_pdf": (lambda book: book.wb.to_pdf(bundled_fonts_only=True), True),
    "Workbook.from_bytes + first cell": (lambda book: oxlsx.Workbook.from_bytes(book.data).sheets[0].cell("A1"), True),
    "Worksheet.cell x N": (lambda book: [book.ws.cell((row, 1)) for row in range(N)], False),
    "Worksheet.cells, one wide row": (lambda book: book.ws.cells(book.used), True),
    "Worksheet.set_value x N": (lambda book: [book.ws.set_value((row, 3), row) for row in range(N)], False),
    # A date widens a column of default width by the autofit's measure of that one cell: no column rescan.
    "Worksheet.set_value date x N": (
        lambda book: [book.ws.set_value((row, 6), datetime.datetime(2026, 1, 5, 10, 30)) for row in range(N)],
        False,
    ),
    # Each write replaces a dynamic array formula: the array lookup follows, it is not rebuilt.
    "Worksheet.set_formula spill x N": (
        lambda book: [book.ws.set_formula((row, 5), "1", spill=True) for row in range(N)],
        False,
    ),
    # The rows of a block are moved, each with a formula of its own that is calculated again.
    "Worksheet.sort": (sort_the_other_way, True),
    "Worksheet.set_style x N": (
        lambda book: [book.ws.set_style(f"E{row + 1}", bold=row % 2 == 0) for row in range(N)],
        False,
    ),
}
WIDE = {"Worksheet.cells, one wide row"}


@pytest.fixture(scope="module")
def workbooks():
    return {False: (tall(N), tall(4 * N)), True: (wide(W), wide(4 * W))}


@pytest.fixture
def books(workbooks):
    """Each test opens the workbooks again: a read counted after the writes of another test would differ with the
    order of the tests."""
    return {wide_row: tuple(Book(data) for data in pair) for wide_row, pair in workbooks.items()}


@pytest.mark.parametrize("name", list(TIMED))
def test_read_cost_follows_the_cells_read(books, name):
    read, grows = TIMED[name]
    wide_row = name in WIDE
    small, large = measure([lambda k, book=book: (lambda: read(book)) for book in books[wide_row]])
    if grows:
        assert large.bytes < LINEAR * small.bytes, f"{name}: {large.bytes} bytes at 4 times the size, {small.bytes}"
    else:
        added = 3 * (W if wide_row else N)
        check_growth(name, slope(small, large, 0, added), SLOPE, what="row")
    assert_time(name, small, large, LINEAR if grows else RATIO, FLOOR_MS, SLOW)
