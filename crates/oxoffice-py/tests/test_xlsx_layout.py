"""The oxoffice.xlsx layout binding: merge, hide, group, defaults and panes reach the facade and read back.
The rules are tested in Rust."""

import pytest

import oxoffice.xlsx as oxlsx


def test_the_layout_calls_write_and_read_back():
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    ws.set_value("A1", "keep")
    ws.set_value("B1", "lost")
    assert ws.merge("A1:C1") == ["B1"]
    assert ws.merged_ranges == ["A1:C1"]
    assert ws.unmerge("B1") == ["A1:C1"]

    ws.group_rows("3:5")
    ws.collapse_rows("3:5")
    assert [row.row for row in ws.hidden_rows] == [2, 3, 4]
    ws.expand_rows("3:5")
    ws.hide_columns("C")
    assert ws.column_dimension("C").hidden
    ws.set_outline_level("B", 2)
    assert ws.column_dimension("B").outline_level == 2
    ws.set_outline_summary(below=False)
    assert ws.sheet_format.summary_below is False

    ws.default_row_height = 20
    assert ws.default_row_height == 20
    ws.split_panes(60, 30)
    assert ws.panes.kind == "split" and (ws.panes.x, ws.panes.y) == (60.0, 30.0)
    ws.freeze_panes("B2")
    assert ws.panes.kind == "frozen"
    ws.remove_panes()
    assert ws.panes is None


def test_a_refused_layout_call_raises_the_public_errors():
    ws = oxlsx.Workbook().sheets[0]
    with pytest.raises(oxlsx.XlsxError, match="at least two cells"):
        ws.merge("A1")
    with pytest.raises(ValueError, match="not a row or rows"):
        ws.hide_rows("0")
    with pytest.raises(oxlsx.XlsxError, match="hold no group"):
        ws.collapse_rows("3:5")


def test_autofit_columns_returns_the_widths_it_wrote():
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    ws.set_value("A1", "0" * 20)
    # A digit of Calibri 11 is 7 pixels on Windows (the default), 6 on the Mac.
    assert ws.autofit_columns("A:B", min=5) == {"A": 20.29}
    assert ws.autofit_columns("A", excel="mac") == {"A": 20.0}
    assert ws.column_dimension("A").width > 20.0
    with pytest.raises(ValueError, match="above max"):
        ws.autofit_columns("A", min=9, max=3)


def test_autofit_rows_returns_the_heights_it_wrote():
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    ws.set_value("A1", "a\nb\nc")
    ws.set_style("A1", wrap_text=True)
    assert ws.autofit_rows("1:3") == {1: 45.0}
    assert ws.autofit_rows("1:3", excel="mac") == {1: 47.25}
