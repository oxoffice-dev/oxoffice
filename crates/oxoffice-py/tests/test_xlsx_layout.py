"""The oxoffice.xlsx layout binding: merge, hide, group, defaults and panes reach the facade and read back.
The rules are tested in Rust."""

import io
import zipfile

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
    assert ws.autofit_columns("A:B", min=5) == {"A": 20.0}
    assert ws.column_dimension("A").width > 20.0
    with pytest.raises(ValueError, match="above max"):
        ws.autofit_columns("A", min=9, max=3)


def test_autofit_rows_returns_the_heights_it_wrote():
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    ws.set_value("A1", "a\nb\nc")
    ws.set_style("A1", wrap_text=True)
    assert ws.autofit_rows("1:3") == {1: 47.25}


def test_set_column_width_counts_the_digit_of_the_normal_font():
    # A new workbook whose Normal font is Arial 12 (a 9-pixel digit at 96 dpi, Calibri 11's is 7).
    source = zipfile.ZipFile(io.BytesIO(oxlsx.Workbook().to_bytes()))
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as target:
        for item in source.infolist():
            data = source.read(item.filename)
            if item.filename == "xl/styles.xml":
                calibri = b'<sz val="11"/><color theme="1"/><name val="Calibri"/>'
                data = data.replace(calibri, b'<sz val="12"/><color theme="1"/><name val="Arial"/>')
            target.writestr(item, data)
    arial = oxlsx.Workbook.from_bytes(out.getvalue()).sheets[0]
    arial.set_column_width("A", 10)
    column = arial.column_dimension("A")
    assert (column.stored_width, column.width) == (10.5546875, 10.0)
    calibri = oxlsx.Workbook().sheets[0]
    calibri.set_column_width("A", 10)
    assert calibri.column_dimension("A").stored_width == 10.7109375
