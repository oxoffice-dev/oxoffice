"""The oxoffice.xlsx edit binding layer: each Python type a cell takes, a formula told from a text by
``Formula``, the keywords of clear, set_style, import_csv and the saves, and each refusal's error class.
The semantics are tested in Rust."""

import datetime
import io
import zipfile
from pathlib import Path

import pytest

import oxoffice.xlsx as oxlsx

CORPUS = Path(__file__).resolve().parents[3] / "tests" / "corpus" / "files"


@pytest.mark.filterwarnings("ignore::oxoffice.xlsx.XlsxWarning")  # "=A1" is written as text on purpose
def test_each_python_type_is_written_and_reads_back():
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    for cell, value, read, text in [
        ("A1", 3, 3.0, "3"),
        ("A2", 2.5, 2.5, "2.5"),
        ("A3", True, True, "TRUE"),
        ("A4", "007", "007", "007"),
        ("A5", "=A1", "=A1", "=A1"),
        ("A6", oxlsx.CellError("#N/A"), "#N/A", "#N/A"),
        ("A7", datetime.date(2026, 1, 5), 46027.0, "2026-01-05"),
        ("A8", datetime.datetime(2026, 1, 5, 18, 0), 46027.75, "2026-01-05 18:00:00"),
        ("A9", datetime.time(6, 0), 0.25, "06:00:00"),
        ("A10", datetime.timedelta(hours=26), 26 / 24, "26:00:00"),
    ]:
        ws.set_value(cell, value)
        got = ws.cell(cell)
        assert got.value == pytest.approx(read) if isinstance(read, float) else got.value == read, cell
        assert got.text == text, cell
    assert isinstance(ws.cell("A6").value, oxlsx.CellError)
    assert ws.cell("A5").formula is None
    assert ws.cell("A8").datetime == datetime.datetime(2026, 1, 5, 18, 0)
    assert ws.cell("A10").duration == datetime.timedelta(hours=26)
    assert ws.cell("A7").duration is None
    ws.set_value((0, 0), None)
    assert ws.cell("A1").value is None
    with pytest.raises(TypeError, match="a cell takes a number"):
        ws.set_value("B1", [1])
    with pytest.raises(ValueError, match="finite number"):
        ws.set_value("B1", float("nan"))


@pytest.mark.filterwarnings("ignore::oxoffice.xlsx.XlsxWarning")  # "=A1" is written as text on purpose
def test_a_formula_is_told_from_a_text_by_formula():
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    ws.write("A1", [[1, 2, oxlsx.Formula("SUM(A1:B1)")], ["=A1", None, oxlsx.Formula("SORT(A1:B1)", spill=True)]])
    assert ws.cell("C1").formula == "SUM(A1:B1)"
    assert ws.cell("A2").value == "=A1" and ws.cell("A2").formula is None
    assert ws.cell("C2").formula_kind == "array"
    assert ws.cell("C2").array_range == "C2:D2"
    ws.set_formula((3, 0), "_xlfn.XLOOKUP(1,A1:A2,B1:B2)", stored=True)
    assert ws.cell("A4").formula == "XLOOKUP(1,A1:A2,B1:B2)"
    ws.set_value("A5", oxlsx.Formula("=A1*2"))
    assert ws.cell("A5").formula == "A1*2"
    assert repr(oxlsx.Formula("A1", spill=True)) == "Formula('A1', spill=True)"
    ws.set_formula("E1", "SORT(A1:B1)", spill="E1:F1")
    assert ws.cell("E1").array_range == "E1:F1"
    assert oxlsx.Formula("SORT(A1:A3)", spill="J2:J4").spill == "J2:J4"
    with pytest.raises(ValueError, match="a range such as"):
        oxlsx.Formula("A1", spill="down")
    with pytest.raises(ValueError, match="starts at E2, not at E3"):
        ws.set_formula("E3", "SORT(A1:B1)", spill="E2:E4")
    with pytest.raises(ValueError, match="write `,` between arguments"):
        ws.set_formula("A6", "IF(A1>0;1;0)")
    with pytest.raises(TypeError):
        ws.write("A1", "abc")
    assert not wb.recalculation_needed  # every formula written was calculated


def test_clear_style_and_number_format_take_their_keywords():
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    ws.write("A1", [[1, 2]])
    ws.set_style("A1:B1", bold=True, fill="FFFF00", font_size=12, border="thin", horizontal="center")
    ws.set_number_format("A1", "0.00")
    style = ws.cell("A1").style
    assert style.font.bold and style.font.size == 12 and style.fill.foreground.rgb == "FFFF00"
    assert ws.cell("A1").text == "1.00"
    with pytest.raises(TypeError, match="font_size is a number of points"):
        ws.set_style("A1", font_size=True)
    with pytest.raises(ValueError, match="six hex digits"):
        ws.set_style("A1", fill="yellow")
    ws.clear("A1", formats=True)
    assert ws.cell("A1").value is None and not ws.cell("A1").style.font.bold
    ws.clear("B1", contents=False, formats=True)
    assert ws.cell("B1").value == 2.0 and not ws.cell("B1").style.font.bold


def test_set_style_takes_the_keywords_of_one_border_side_and_the_alignment_parts():
    ws = oxlsx.Workbook().sheets[0]
    ws.set_value("A1", "label")
    ws.set_style("A1", border_top="medium", border_bottom="thin", indent=1, text_rotation=45, shrink_to_fit=True)
    style = ws.cell("A1").style
    assert [side.style for side in (style.border.top, style.border.bottom, style.border.left)] == ["medium", "thin", "none"]
    assert (style.alignment.horizontal, style.alignment.indent, style.alignment.text_rotation) == ("left", 1, 45)
    with pytest.raises(ValueError, match="indent is a whole number from 0, not -1"):
        ws.set_style("A1", indent=-1)
    with pytest.raises(ValueError, match="indent is from 0 to 250, not 251"):
        ws.set_style("A1", indent=251)
    with pytest.raises(ValueError, match="border_top_color goes with border_top"):
        ws.set_style("A1", border_top_color="FF0000")


def test_set_style_puts_parts_back_and_copy_style_gives_a_cell_style_to_a_range():
    wb = oxlsx.Workbook(sheets=["Data", "Template sheet"])
    data, template = wb.sheets
    template.set_value("A1", 1.5)
    template.set_style(
        "A1", bold=True, fill="FFFF00", font_color="C00000", font_vertical_align="superscript",
        locked=False, hidden=True, number_format="0.00",
    )
    style = template.cell("A1").style
    assert (style.font.vertical_align, style.protection.locked, style.protection.hidden) == ("superscript", False, True)
    template.set_style("A1", fill="none", font_color="auto", font_vertical_align="baseline", locked=True)
    style = template.cell("A1").style
    assert (style.fill.pattern, style.font.color.source, style.font.vertical_align) == ("none", "auto", None)
    assert (style.font.bold, style.protection.locked, style.protection.hidden) == (True, True, True)
    template.set_style("A1", reset=["font", "protection"], italic=True)
    style = template.cell("A1").style
    assert (style.font.bold, style.font.italic, style.protection.hidden, style.number_format) == (False, True, False, "0.00")

    data.set_value("B2", 7)
    data.set_style("B2", underline=True)
    data.copy_style("'Template sheet'!A1", "B2:B3")
    assert data.cell("B2").style == template.cell("A1").style == data.cell("B3").style
    assert data.cell("B2").value == 7
    data.copy_style((0, 0), "C:C")
    assert data.cell("C5").style == data.cell("A1").style

    with pytest.raises(ValueError, match='reset names "colour" but a part is one of font, fill'):
        data.set_style("A1", reset=["colour"])
    with pytest.raises(ValueError, match="reset is a list of the parts to put back"):
        data.set_style("A1", reset="fill")
    with pytest.raises(ValueError, match="is not a font vertical alignment"):
        data.set_style("A1", font_vertical_align="up")
    with pytest.raises(oxlsx.XlsxError, match="names another workbook"):
        data.copy_style("[Other.xlsx]Data!A1", "B1")
    with pytest.raises(ValueError, match="no sheet is named"):
        data.copy_style("Nope!A1", "B1")


def test_copy_style_takes_a_range_that_the_target_tiles():
    wb = oxlsx.Workbook(sheets=["Data", "Template"])
    data, template = wb.sheets
    template.set_style("A1", fill="FFFF00")
    template.set_style("B1", bold=True)
    data.copy_style("Template!A1:B1", "A5:F6")
    assert [data.cell(f"{c}{r}").style == template.cell("A1" if c in "ACE" else "B1").style
            for r in (5, 6) for c in "ABCDEF"] == [True] * 12
    # The keyword stays from_cell, a range there or a (row, column) cell.
    data.copy_style(from_cell="A5:B5", to_range="A8:D8")
    assert data.cell("C8").style == template.cell("A1").style
    with pytest.raises(ValueError, match=r"A5:B5 \(1 row by 2 columns\) a target of the same shape or a whole multiple of it, not A9:C9"):
        data.copy_style("A5:B5", "A9:C9")
    with pytest.raises(ValueError, match="not of whole rows or columns"):
        data.copy_style("5:5", "A9:B9")


def test_import_csv_takes_a_str_bytes_or_a_path(tmp_path):
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    ws.import_csv("north,12\r\nsouth,007\r\n", at="B2")
    assert ws.values("B2:C3") == [["north", 12.0], ["south", "007"]]
    ws.import_csv("﻿x,1".encode(), infer=False)
    assert ws.values("A1:B1") == [["x", "1"]]
    path = tmp_path / "data.csv"
    path.write_bytes(b"TRUE,2026-01-05\n")
    ws.import_csv(path, at=(9, 0))
    assert ws.cell("A10").value is True and ws.cell("B10").text == "2026-01-05"
    with pytest.raises(ValueError, match="not UTF-8"):
        ws.import_csv(b"caf\xe9")
    with pytest.raises(TypeError):
        ws.import_csv(3)


def test_a_refused_edit_raises_xlsx_error_and_drop_cached_values_reaches_every_save(tmp_path):
    wb = oxlsx.Workbook(CORPUS / "excel" / "budget.xlsx")
    ledger = wb.sheet("Ledger")
    before = wb.to_bytes()
    with pytest.raises(oxlsx.XlsxError, match="header of column"):
        ledger.set_value("F4", 1)
    with pytest.raises(oxlsx.XlsxError, match="merged range"):
        wb.sheet("Budget").set_value("B1", 1)
    assert wb.to_bytes() == before
    new = oxlsx.Workbook()
    for n in range(200):
        new.sheets[0].set_number_format("A1", f'0.0" u{n}"')
    with pytest.raises(oxlsx.XlsxError, match="holds 200 custom number formats"):
        new.sheets[0].set_number_format("A1", "0.000")

    def sheet_xml(data):
        with zipfile.ZipFile(io.BytesIO(data)) as package:
            return package.read("xl/worksheets/sheet1.xml").decode()

    dropped = sheet_xml(wb.to_bytes(drop_cached_values=True))
    assert "SUM(B4:E4)</f></c>" in dropped
    assert "<v>37922.35" not in dropped
    for save in (
        lambda path: wb.save(path, drop_cached_values=True),
        lambda path: wb.save_encrypted(path, "pw", drop_cached_values=True),
    ):
        path = tmp_path / "saved.xlsx"
        save(path)
        assert path.exists()
        path.unlink()
    again = oxlsx.Workbook.from_encrypted_bytes(wb.to_encrypted_bytes("pw", drop_cached_values=True), "pw")
    assert again.sheet("Budget").cell("F4").value is None


def test_an_edit_calculates_what_reads_it_and_recalculate_tells_what_it_could_not():
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    ws.write("A1", [[2, oxlsx.Formula("A1*3"), oxlsx.Formula("MYFUNCTION(A1)")]])
    assert ws.cell("B1").value == 6.0
    ws.set_value("A1", 5)
    assert ws.cell("B1").value == 15.0
    assert wb.calculation == "automatic"
    wb.calculation = "manual"
    ws.set_value("A1", 7)
    assert ws.cell("B1").value == 15.0 and ws.cell("B1").stale
    result = wb.recalculate()
    assert (result.computed, result.changed) == (1, 1)
    assert result.skipped == [("Sheet1!C1", "MYFUNCTION is not computed yet")]
    assert ws.cell("B1").value == 21.0
    with pytest.raises(ValueError, match="automatic"):
        wb.calculation = "sometimes"


def test_import_csv_refuses_a_one_line_str_that_names_a_file(tmp_path):
    path = tmp_path / "data.csv"
    path.write_text("a,1\n")
    ws = oxlsx.Workbook().sheets[0]
    for name in [str(path), str(tmp_path), str(tmp_path / "sales.csv"), "notes.TXT", "data/q1.tsv"]:
        with pytest.raises(ValueError, match="pathlib.Path"):
            ws.import_csv(name)
    assert ws.cell("A1").value is None
    ws.import_csv("data.csv,1")
    assert ws.cell("A1").value == "data.csv"
    ws.import_csv("north")  # one field, no extension: CSV text
    assert ws.cell("A1").value == "north"
    ws.import_csv(path)
    assert ws.cell("A1").value == "a"


def test_a_formula_naming_a_missing_or_unquoted_sheet_is_refused_where_it_is_set():
    wb = oxlsx.Workbook()
    wb.add_sheet("Q1 data")
    ws = wb.sheets[0]
    with pytest.raises(ValueError, match="Nope"):
        ws.set_formula("A1", "SUM(Nope!B2)")
    with pytest.raises(ValueError, match="'Q1 data'"):
        ws.set_formula("A1", "Q1 data!A1")
    ws.set_formula("A1", "'Q1 data'!A1+#REF!")
    wb.add_sheet("Later")
    ws.set_formula("A2", "Later!A1")


def test_a_new_workbook_is_current_after_a_calculated_edit_and_keeps_manual_mode(tmp_path):
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    ws.set_value("A1", 3)
    ws.set_formula("B1", "A1*2")
    ws.set_value("A1", 4)
    assert ws.cell("B1").value == 8.0
    assert not wb.recalculation_needed and not ws.cell("B1").stale
    wb.calculation = "manual"
    path = tmp_path / "manual.xlsx"
    wb.save(path)
    assert oxlsx.Workbook(path).calculation == "manual"


def test_the_session_calculation_mode_is_not_saved(tmp_path):
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    ws.set_value("A1", 3)
    ws.set_formula("B1", "A1*2")
    wb.set_session_calculation("manual")
    assert wb.calculation == "manual"
    ws.set_value("A1", 4)
    assert ws.cell("B1").value == 6.0 and ws.cell("B1").stale
    path = tmp_path / "session.xlsx"
    wb.save(path)
    assert oxlsx.Workbook(path).calculation == "automatic"
    wb.set_session_calculation("automatic")
    assert ws.cell("B1").value == 8.0 and not wb.recalculation_needed
    with pytest.raises(ValueError, match="automatic"):
        wb.set_session_calculation("later")
