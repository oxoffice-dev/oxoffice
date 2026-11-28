"""The oxoffice.xlsx sort binding: a range, a table and the sheet's filter sort by keys in each spelling, the outcome and
the filter's sort state read back, and each refusal raises the public error. The order and what moves are tested in
Rust."""

import pytest

import oxoffice.xlsx as oxlsx


def _sheet():
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    ws.write("A1", [["Name", "Qty"], ["pear", 25], ["apple", 40], ["fig", 7], ["apricot", 40]])
    ws.set_formula("C2", "B2*2")
    ws.set_formula("C3", "B3*2")
    ws.set_formula("C4", "B4*2")
    ws.set_formula("C5", "B5*2")
    return wb, ws


def _names(ws):
    return [row[0] for row in ws.values("A2:A5")]


def test_a_range_sorts_by_keys_in_each_spelling_and_the_formulas_follow_their_rows():
    wb, ws = _sheet()
    outcome = ws.sort("A1:C5", by=[("B", "desc"), ("header", "Name")], header=True)
    assert (outcome.moved, outcome.rows) == (4, 4)
    # Qty from the largest, ties by name: apple and apricot (40), pear (25), fig (7).
    assert _names(ws) == ["apple", "apricot", "pear", "fig"]
    assert [ws.cell(f"C{row}").formula for row in range(2, 6)] == ["B2*2", "B3*2", "B4*2", "B5*2"]
    assert [ws.cell(f"C{row}").value for row in range(2, 6)] == [80, 80, 50, 14]
    ws.sort("A1:C5", by="A", header=True)
    assert _names(ws) == ["apple", "apricot", "fig", "pear"]
    ws.sort("A1:C5", by=("header", "qty", "desc"), header=True)
    assert [row[0] for row in ws.values("B2:B5")] == [40, 40, 25, 7]


def test_a_filter_remembers_the_sort_and_a_table_sorts_as_a_whole():
    wb, ws = _sheet()
    ws.set_autofilter("A1:B5")
    assert ws.autofilter().sort is None
    ws.sort(filter=True, by=("B", "desc"), header=True)
    state = ws.autofilter().sort
    assert (state.range, state.case_sensitive) == ("A2:B5", False)
    assert [(c.letter, c.descending) for c in state.conditions] == [("B", True)]
    assert [row[0] for row in ws.values("B2:B5")] == [40, 40, 25, 7]
    wb2, other = _sheet()
    other.add_table("T", "A1:B5")
    assert other.sort(table="T", by="A", header=True).rows == 4
    assert _names(other) == ["apple", "apricot", "fig", "pear"]


def test_a_refused_sort_raises_the_public_errors_and_changes_nothing():
    wb, ws = _sheet()
    before = wb.to_bytes()
    with pytest.raises(oxlsx.XlsxError, match="column D is outside the block"):
        ws.sort("A1:B5", by="D", header=True)
    with pytest.raises(oxlsx.XlsxError, match="is a key twice"):
        ws.sort("A1:B5", by=["A", ("A", "desc")], header=True)
    with pytest.raises(oxlsx.XlsxError, match="has no filter"):
        ws.sort(filter=True, by="A", header=True)
    with pytest.raises(ValueError):
        ws.sort(by="A")
    with pytest.raises(ValueError):
        ws.sort("A1:B5", table="T", by="A")
    with pytest.raises(TypeError):
        ws.sort("A1:B5", by=[("A", "desc", "x", "y")])
    with pytest.raises(oxlsx.XlsxError, match="at least one key"):
        ws.sort("A1:B5", by=[])
    with pytest.raises(ValueError):
        ws.sort("A1:B5", by=[("A", "sideways")])
    assert wb.to_bytes() == before
