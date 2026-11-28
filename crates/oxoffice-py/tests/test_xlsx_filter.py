"""The oxoffice.xlsx filter binding: the autofilter, its criteria and the rows it hides reach the facade and read
back. The rules are tested in Rust."""

import pytest

import oxoffice.xlsx as oxlsx


def _sheet():
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    ws.write("A1", [["Name", "Qty"], ["apple", 10], ["pear", 25], ["apricot", 40]])
    return wb, ws


def test_a_filter_hides_the_rows_that_do_not_pass_and_reads_back():
    wb, ws = _sheet()
    ws.set_autofilter("A1:B4")
    assert ws.autofilter().columns == []
    outcome = ws.set_filter("A", oxlsx.Compare("begins", "a"))
    assert (outcome.shown, outcome.hidden) == (2, 1)
    outcome = ws.set_filter(("header", "qty"), oxlsx.Compare(">", 30).or_("<", 5))
    assert (outcome.shown, outcome.hidden) == (1, 2)
    assert [row.row for row in ws.hidden_rows] == [1, 2]

    read = ws.autofilter()
    assert read.range == "A1:B4"
    first, second = read.columns
    assert (first.letter, first.header, first.criterion) == ("A", "Name", oxlsx.Compare("begins", "a"))
    assert second.criterion == oxlsx.Compare(">", 30.0, "or", "<", 5.0)

    ws.set_filter("B", oxlsx.Values([10, 25], blanks=True))
    assert ws.autofilter().columns[1].criterion == oxlsx.Values(["10", "25"], True)
    assert ws.clear_filter().hidden == 0
    assert ws.remove_autofilter().shown == 3
    assert ws.autofilter() is None


def test_a_table_has_its_own_filter_and_a_refused_call_raises_the_public_errors():
    wb, ws = _sheet()
    ws.add_table("T", "A1:B4")
    ws.set_filter("B", oxlsx.Blanks(), table="T")
    assert ws.autofilter("T").columns[0].criterion == oxlsx.Blanks()
    assert ws.autofilter() is None
    with pytest.raises(oxlsx.XlsxError, match="meets table T"):
        ws.set_autofilter("A1:B4")
    with pytest.raises(oxlsx.XlsxError, match="has no filter"):
        ws.reapply_filter()
    with pytest.raises(ValueError, match="not a comparison"):
        ws.set_filter("B", oxlsx.Compare("~", 1), table="T")
    with pytest.raises(TypeError, match="a column is a letter"):
        ws.set_filter(3, oxlsx.Blanks(), table="T")
