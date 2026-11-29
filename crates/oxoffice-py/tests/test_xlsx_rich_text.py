"""Rich text from Python: runs are read from a cell and written by set_rich_text."""

import pytest

from oxoffice.xlsx import RichRun, Workbook, XlsxError


def test_runs_are_written_read_back_and_a_set_value_turns_the_cell_plain():
    wb = Workbook(sheets=["Main"])
    ws = wb.sheets[0]
    ws.set_rich_text(
        "A1",
        [
            "plain ",
            ("bold red", {"bold": True, "font_color": "C00000", "font_size": 12, "underline": "double"}),
            RichRun("sup", vertical_align="superscript"),
        ],
    )
    ws.set_value("A2", "plain")
    reread = Workbook.from_bytes(wb.to_bytes()).sheets[0]
    cell = reread.cell("A1")
    assert cell.value == "plain bold redsup"
    assert [run.text for run in cell.runs] == ["plain ", "bold red", "sup"]
    assert cell.runs[0].font.bold is False
    red = cell.runs[1].font
    assert (red.bold, red.size, red.underline, red.color.rgb) == (True, 12.0, "double", "C00000")
    assert cell.runs[2].font.vertical_align == "superscript"
    assert reread.cell("A2").runs == []

    # What was read writes back as it was, and set_value makes the cell plain.
    ws.set_rich_text("B1", cell.runs)
    assert Workbook.from_bytes(wb.to_bytes()).sheets[0].cell("B1").runs == cell.runs
    ws.set_value("A1", "plain now")
    assert ws.cell("A1").runs == []

    for bad in ([("x", {"font_size": 0})], [("x", {"shiny": True})], [3]):
        with pytest.raises((XlsxError, ValueError, TypeError)):
            ws.set_rich_text("C1", bad)
