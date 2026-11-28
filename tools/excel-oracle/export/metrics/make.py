#!/usr/bin/env python3
"""Generate the k11 probe workbooks (probes/): the Normal font's effect on row heights and digit widths.

Run: uv run --no-project --with XlsxWriter==3.3.3 python make.py

Three workbooks, one for each Normal font (Arial 10, Aptos Narrow 11, Calibri 11). Each has two sheets:
  rows: A1:A21 hold "Ag" in the Normal font's family at 8, 9, ... 28 pt, no `ht` written, a thin border on every
        cell, so the PDF's rules give the height Excel measures for each size in this Normal font.
  cols: columns B to J are 1, 2, 5, 8.43, 10, 15, 20, 30, 40 characters wide (`width` as set by XlsxWriter, which
        assumes the Calibri 11 digit of 7 pixels: what matters is the width Excel draws, read from the PDF's rules
        and compared with the 6-point digit of the Mac). Row 1 holds that many digits "0", row 2 one digit more,
        row 3 that many "W", row 4 that many "i", every cell bordered.
Gridlines print, so the cell edges are in the PDF even for empty cells.
"""
import os

import xlsxwriter

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "probes")
WIDTHS = [1, 2, 5, 8.43, 10, 15, 20, 30, 40]
NORMALS = [("arial10", "Arial", 10), ("aptosnarrow11", "Aptos Narrow", 11), ("calibri11", "Calibri", 11)]


def build(slug, family, size):
    book = xlsxwriter.Workbook(os.path.join(OUT, slug + ".xlsx"))
    normal = book.formats[0]
    normal.set_font_name(family)
    normal.set_font_size(size)

    def fmt(points):
        return book.add_format({"font_name": family, "font_size": points, "border": 1})

    rows = book.add_worksheet("rows")
    rows.hide_gridlines(0)
    rows.set_column(0, 0, 12)
    for index, points in enumerate(range(8, 29)):
        rows.write(index, 0, "Ag", fmt(points))
    cols = book.add_worksheet("cols")
    cols.hide_gridlines(0)
    cell = fmt(size)
    for index, width in enumerate(WIDTHS):
        column = index + 1
        cols.set_column(column, column, width)
        count = max(1, int(width))
        cols.write_string(0, column, "0" * count, cell)
        cols.write_string(1, column, "0" * (count + 1), cell)
        cols.write_string(2, column, "W" * count, cell)
        cols.write_string(3, column, "i" * count, cell)
    book.close()


def main():
    os.makedirs(OUT, exist_ok=True)
    for slug, family, size in NORMALS:
        build(slug, family, size)


if __name__ == "__main__":
    main()
