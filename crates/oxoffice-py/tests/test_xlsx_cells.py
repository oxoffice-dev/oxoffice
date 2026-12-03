"""The oxoffice.xlsx read bindings: cells are read-only snapshots by A1 reference or 0-based position, values convert
to Python types in one native call, and styles, comments and page setups come back as frozen objects; refusals raise
the package's errors or the built-in ones."""

import datetime
import json
import re
import subprocess
import sys
import zipfile
from pathlib import Path

import pytest

import oxoffice.xlsx as oxlsx

CORPUS = Path(__file__).resolve().parents[3] / "tests" / "corpus" / "files"


def test_a_cell_is_a_read_only_snapshot_by_reference_or_position():
    ws = oxlsx.Workbook(CORPUS / "excel" / "review.xlsx").sheet("Orders")
    cell = ws.cell("F3")
    assert cell == ws.cell((2, 5))
    assert (cell.ref, cell.row, cell.column) == ("F3", 2, 5)
    assert (cell.formula, cell.stored_formula, cell.formula_kind, cell.stale) == ("D3*E3", "D3*E3", "shared", False)
    assert isinstance(cell.value, float) and cell.text == "12,816.21" and cell.number_format == "#,##0.00"
    assert cell.datetime is None and ws.cell("C2").datetime == datetime.datetime(2026, 9, 1)
    assert ws.cell("D2").value == 2.0 and isinstance(ws.cell("D2").value, float)
    assert ws.cell("Z99").value is None
    with pytest.raises(AttributeError):
        cell.value = 5
    with pytest.raises(ValueError, match="is not a cell"):
        ws.cell("A1:B2")
    with pytest.raises(IndexError):
        ws.cell((-1, 0))
    with pytest.raises(IndexError):
        ws.cell((0, 16384))
    with pytest.raises(TypeError):
        ws.cell(3)
    assert [c.ref for c in ws.cells("38:40")] == ["A38", "D38", "F38", "A40"]
    assert ws.used_range == "A1:G40"


def test_a_position_read_keeps_the_error_of_the_cell(tmp_path):
    broken = tmp_path / "broken.xlsx"
    with zipfile.ZipFile(CORPUS / "excel" / "review.xlsx") as source, zipfile.ZipFile(broken, "w") as target:
        for item in source.infolist():
            data = source.read(item)
            if item.filename == "xl/worksheets/sheet1.xml":
                data = data.replace(b'<c r="A3" t="s"><v>10</v></c>', b'<c r="A3" t="b"><v>yes</v></c>')
            target.writestr(item, data)
    ws = oxlsx.Workbook(broken).sheets[0]
    for cell in ("A3", (2, 0)):
        with pytest.raises(oxlsx.XmlError, match="not a boolean"):
            ws.cell(cell)


def test_values_convert_every_kind_in_one_call():
    ws = oxlsx.Workbook(CORPUS / "excel" / "multi.xlsx").sheet("Values")
    values = [row[0] for row in ws.values("B2:B12")]
    assert values[0] == "#DIV/0!" and isinstance(values[0], oxlsx.CellError)
    assert repr(values[1]) == "CellError('#N/A')"
    assert values[7:10] == [True, False, True]
    assert values[10] == "Plain, bold and italic, then red and large" and not isinstance(values[10], oxlsx.CellError)
    assert ws.values("C1:C2") == [[None], [None]]
    assert ws.values("A2:B2", text=True) == [["Error #DIV/0!", "#DIV/0!"]]
    with pytest.raises(ValueError, match="read a smaller range"):
        ws.values("A1:XFD1048576")


def test_styles_comments_and_page_setup_are_frozen_snapshots(tmp_path):
    budget = oxlsx.Workbook(CORPUS / "excel" / "budget.xlsx")
    ws = budget.sheet("Budget")
    style = ws.cell("A1").style
    assert (style.font.name, style.font.size, style.font.bold) == ("Cambria", 16.0, True)
    assert (style.fill.kind, style.fill.pattern, style.fill.foreground.rgb) == ("pattern", "solid", "0F766E")
    assert (style.alignment.horizontal, style.border.left.style, style.style_name) == ("center", "none", "Normal")
    theme = budget.sheet("Formats").cell("C2").style.font.color
    assert (theme.rgb, theme.source, theme.index, theme.tint) == ("000000", "theme", 1, 0.0)
    assert ws.merged_ranges == ["A1:J1", "A17:J19"]
    setup = ws.page_setup
    assert (setup.orientation, setup.paper_size, setup.print_area) == ("landscape", 9, "Budget!$A$1:$J$36")
    assert setup.margins.left == 0.5 and setup.header_footer.odd_footer == "&LPrepared by Finance&CPage &P of &N"

    comments = oxlsx.Workbook(CORPUS / "excel" / "threads.xlsx").sheet("Orders").comments
    thread = comments[0]
    assert (thread.ref, thread.kind, thread.author, thread.resolved) == ("C3", "thread", "Corpus Author", False)
    assert [reply.text for reply in thread.replies][1] == "Done, see the updated list."
    assert (comments[1].kind, comments[1].author, comments[1].date) == ("note", "Reviewer", None)

    dates = oxlsx.Workbook(CORPUS / "excel" / "dates1904.xlsx")
    assert dates.sheets[0].to_csv(raw=True, delimiter=";").startswith("Description;Value;Plus 30 days\r\n")
    assert dates.to_markdown().startswith("## Dates\n\n|   | A | B | C |\n")
    assert oxlsx.Workbook(CORPUS / "authored" / "review.xlsx").recalculation_needed is True

    chart = tmp_path / "chart.xlsx"
    with zipfile.ZipFile(CORPUS / "excel" / "review.xlsx") as source, zipfile.ZipFile(chart, "w") as target:
        for item in source.infolist():
            data = source.read(item)
            if item.filename == "xl/_rels/workbook.xml.rels":
                data = data.replace(b"relationships/worksheet", b"relationships/chartsheet")
            target.writestr(item, data)
    charts = oxlsx.Workbook(chart)
    sheet = charts.sheets[0]
    assert (sheet.used_range, sheet.merged_ranges, sheet.comments) == (None, [], [])
    assert charts.to_markdown() == "## Orders (chartsheet)\n"
    for read in (lambda: sheet.cell("A1"), lambda: sheet.values("A1:B2"), sheet.to_csv):
        with pytest.raises(oxlsx.XlsxError, match="is a chartsheet: it holds no cells"):
            read()
    assert sheet.page_setup.paper_size == 1


def test_the_default_column_width_reads_as_stored_and_as_absent(tmp_path):
    plain = tmp_path / "plain.xlsx"
    wb = oxlsx.Workbook(sheets=["S"])
    wb.sheet("S").set_value("A1", "x")
    wb.save(plain)
    stored = tmp_path / "stored.xlsx"
    with zipfile.ZipFile(plain) as source, zipfile.ZipFile(stored, "w") as target:
        for info in source.infolist():
            data = source.read(info.filename)
            if info.filename == "xl/worksheets/sheet1.xml":
                data = data.replace(
                    b'<sheetFormatPr defaultRowHeight="15"/>',
                    b'<sheetFormatPr defaultColWidth="8.83203125" defaultRowHeight="15"/>',
                    1,
                )
            target.writestr(info, data)
    assert oxlsx.Workbook(stored).sheet("S").sheet_format.stored_default_column_width == 8.83203125
    assert oxlsx.Workbook(plain).sheet("S").sheet_format.stored_default_column_width is None


def test_a_font_without_a_size_reads_the_first_fonts_and_says_so(tmp_path):
    plain = tmp_path / "plain.xlsx"
    wb = oxlsx.Workbook(sheets=["S"])
    ws = wb.sheet("S")
    ws.set_value("A1", "x")
    ws.set_value("B1", "y")
    ws.set_style("B1", bold=True)  # appends a font of its own
    wb.save(plain)
    bare = tmp_path / "bare.xlsx"
    with zipfile.ZipFile(plain) as source, zipfile.ZipFile(bare, "w") as target:
        for info in source.infolist():
            data = source.read(info.filename)
            if info.filename == "xl/styles.xml":
                head, last = data.rsplit(b"<font>", 1)  # the last font loses its size
                data = head + b"<font>" + re.sub(rb'<sz val="[^"]*"/>', b"", last, count=1)
            target.writestr(info, data)
    for path, own in ((plain, True), (bare, False)):
        b1 = oxlsx.Workbook(path).sheet("S").cell("B1").style
        assert (b1.font.size, b1.font_size_inherited, b1.to_dict()["font_size_inherited"]) == (11.0, not own, not own)
    assert oxlsx.Workbook(bare).sheet("S").cell("A1").style.font_size_inherited is False


def test_column_widths_row_heights_and_hidden_rows_read_as_the_facade_reads_them(tmp_path):
    wb = oxlsx.Workbook(CORPUS / "excel" / "budget.xlsx")
    ws = wb.sheets[0]
    assert ws.sheet_format.default_row_height == 15.0
    assert (ws.column_dimensions[0].first, ws.column_dimensions[0].width) == (0, 24.0)
    assert ws.column_dimension("B").width == 14.0 and ws.column_dimension("Z").width is None
    assert (ws.row_dimension("1").height, ws.row_dimension("1").custom_height) == (30.0, True)
    assert [(h.row, h.by) for h in ws.hidden_rows] == [(5, "filter"), (6, "filter"), (7, "filter"), (9, "filter")]
    with pytest.raises(oxlsx.XlsxError, match="do not share"):
        ws.row_dimension("1:2")

    # What the setters write reads back.
    book = oxlsx.Workbook()
    sheet = book.sheets[0]
    sheet.set_column_width("A", 20)
    sheet.set_row_height("2:3", 12.75)
    assert sheet.column_dimension("A").width == 20.0
    assert [(r.row, r.height) for r in sheet.row_dimensions] == [(1, 12.75), (2, 12.75)]
    assert (sheet.row_dimension("2:3").row, sheet.row_dimension("2:3").last) == (1, 2)


def test_styled_cells_with_no_value_are_listed_only_with_include_styled():
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    ws.write("A1", [["Name", "Qty"]])
    ws.set_style("A1:B1", bold=True)
    ws.set_style("A2:B4", border="thin", fill="F2F2F2")
    ws.set_style("Z50", fill="FFFF00")
    assert [c.ref for c in ws.cells("A1:Z50")] == ["A1", "B1"]
    styled = ws.cells("A1:Z50", include_styled=True)
    assert [c.ref for c in styled] == ["A1", "B1", "A2", "B2", "A3", "B3", "A4", "B4", "Z50"]
    assert styled[2].value is None and styled[2].style.border.left.style == "thin"
    # Whole columns are clipped to the used range that holds the styled cells.
    assert [c.ref for c in ws.cells("B:B", include_styled=True)][:2] == ["B1", "B2"]
    assert (ws.used_range, ws.used_range_including_styled) == ("A1:B1", "A1:Z50")
    # A styled column is not a cell: it shows in the column dimensions.
    ws.set_style("AB:AB", fill="FFFF00")
    assert [c.ref for c in ws.cells("AB:AB", include_styled=True)] == []
    assert [(d.first, d.style != 0) for d in ws.column_dimensions] == [(27, True)]


def _with_read_only_parts(path):
    """A saved workbook whose cell A3 has a theme colour with a tint, a pattern fill and a double underline,
    which set_style cannot write."""
    with zipfile.ZipFile(path) as package:
        parts = {name: package.read(name) for name in package.namelist()}
    styles = parts["xl/styles.xml"].decode()

    def append(styles, tag, element):
        """The styles with `element` at the end of the list `tag`, and its index."""
        count = int(re.search(rf'<{tag} count="(\d+)"', styles).group(1))
        styles = styles.replace(f'<{tag} count="{count}"', f'<{tag} count="{count + 1}"', 1)
        return styles.replace(f"</{tag}>", element + f"</{tag}>", 1), count

    styles, font = append(
        styles, "fonts", '<font><u val="double"/><sz val="11"/><color theme="4" tint="0.4"/><name val="Calibri"/></font>'
    )
    styles, fill = append(
        styles, "fills", '<fill><patternFill patternType="darkGray"><fgColor theme="5" tint="-0.25"/></patternFill></fill>'
    )
    styles, xf = append(styles, "cellXfs", f'<xf numFmtId="0" fontId="{font}" fillId="{fill}" borderId="0" xfId="0"/>')
    parts["xl/styles.xml"] = styles.encode()
    sheet = parts["xl/worksheets/sheet1.xml"].decode().replace('<c r="A3">', f'<c r="A3" s="{xf}">')
    parts["xl/worksheets/sheet1.xml"] = sheet.encode()
    with zipfile.ZipFile(path, "w") as package:
        for name, data in parts.items():
            package.writestr(name, data)


def test_style_to_dict_is_the_style_record_of_the_cli_and_the_compact_one_writes_back(tmp_path):
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    ws.set_value("A1", 1.5)
    ws.set_value("A3", 3)
    ws.set_style(
        "A1:B1", bold=True, fill="FFE699", border="thin", border_color="808080", border_bottom="double",
        horizontal="center", number_format="0.00", font_color="C00000", font_vertical_align="superscript",
        locked=False,
    )
    path = tmp_path / "styled.xlsx"
    wb.save(path)
    _with_read_only_parts(path)
    ws = oxlsx.Workbook(path).sheets[0]

    def cells(*flags):
        run = subprocess.run(
            [sys.executable, "-m", "oxoffice", "xlsx", "cells", str(path), "A1:B3", "--json", *flags],
            capture_output=True, text=True, check=True,
        )
        return {cell["ref"]: cell["style"] for cell in json.loads(run.stdout)["cells"]}

    style = ws.cell("A1").style
    assert style.to_dict() == cells()["A1"]
    assert style.to_dict(compact=True) == cells("--compact")["A1"] == style.to_dict(True)
    # Every cell, the one with a theme tint, a pattern fill and a double underline too.
    full, compact = cells(), cells("--compact")
    for ref in compact:
        assert ws.cell(ref).style.to_dict() == full[ref] and ws.cell(ref).style.to_dict(True) == compact[ref], ref
    assert compact["A3"]["fill_pattern"] == "darkGray" and compact["A3"]["underline_style"] == "double"
    assert full["A3"]["font"]["color"]["tint"] == 0.4 and full["A3"]["font"]["color"]["source"] == "theme"
    # Code written from the CLI record reads the dict, and a Style is not one.
    assert style.to_dict()["font"]["bold"] is True and style.font.bold is True
    with pytest.raises(TypeError):
        style["font"]
    # The compact record is the keywords of set_style: it writes back onto a default cell.
    compact = style.to_dict(compact=True)
    assert compact["border_bottom"] == "double" and compact["locked"] is False
    ws.set_style("D4", **compact)
    assert ws.cell("D4").style.to_dict(compact=True) == compact
    assert ws.cell("D4").style.to_dict() == style.to_dict()
