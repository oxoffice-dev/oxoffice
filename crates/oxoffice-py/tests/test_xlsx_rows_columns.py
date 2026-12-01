"""Inserting and deleting rows and columns through Python: the four calls of a sheet, the references that follow,
and each refusal's error class. The rules for every holder are tested in Rust."""

import pytest

import oxoffice.xlsx as oxlsx


def workbook():
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    ws.rename("Data")
    wb.add_sheet("Other")
    ws.set_formula("A1", "SUM(B3:B5)+Other!C3")
    wb.sheet("Other").set_formula("A1", "Data!B4*2")
    return wb


def test_rows_and_columns_are_inserted_and_deleted_and_every_reference_follows():
    wb = workbook()
    data = wb.sheet("Data")
    data.insert_rows("4:5")
    assert data.cell("A1").formula == "SUM(B3:B7)+Other!C3"
    assert wb.sheet("Other").cell("A1").formula == "Data!B6*2"
    data.insert_columns("B")
    assert data.cell("A1").formula == "SUM(C3:C7)+Other!C3"
    data.delete_rows("3")
    assert data.cell("A1").formula == "SUM(C3:C6)+Other!C3"
    assert wb.sheet("Other").cell("A1").formula == "Data!C5*2"
    data.delete_columns("C:D")
    assert wb.sheet("Other").cell("A1").formula == "Data!#REF!*2"
    assert data.cell("A1").formula == "SUM(#REF!)+Other!C3"


def test_a_span_that_is_not_rows_or_columns_raises_value_error_and_changes_nothing():
    wb = workbook()
    data = wb.sheet("Data")
    with pytest.raises(ValueError):
        data.insert_rows("C")
    with pytest.raises(ValueError):
        data.delete_columns("3")
    # Nothing changed.
    assert data.cell("A1").formula == "SUM(B3:B5)+Other!C3"


def test_diff_aligns_the_rows_inserted_between_two_versions_unless_told_not_to():
    old = oxlsx.Workbook()
    for row, value in enumerate([1, 2, 3, 4], start=1):
        old.sheets[0].set_value(f"A{row}", value)
    new = oxlsx.Workbook.from_bytes(old.to_bytes())
    new.sheets[0].insert_rows("3")
    aligned = oxlsx.diff(old, new)
    assert [(r.kind, r.first, r.count) for r in aligned.rows] == [("rows_inserted", 3, 1)]
    assert not aligned.cells and aligned.summary.rows == 1
    plain = oxlsx.diff(old, new, align="none")
    assert not plain.rows and plain.cells
    with pytest.raises(ValueError):
        oxlsx.diff(old, new, align="sideways")


def block():
    """The block of the issue: a header, two detail rows with a validation and two rules (the first stops the
    next one), and a total row."""
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    ws.rename("Data")
    ws.write("A1", [["Item", "Qty", "Price", "Total"], ["Apples", 3, 1.5], ["Pears", 5, 2.0]])
    ws.set_formula("D2", "B2*C2")
    ws.set_formula("D3", "B3*C3")
    ws.set_value("A4", "Total")
    ws.set_formula("D4", "SUM(D2:D3)")
    ws.set_style("A1:D1", bold=True, fill="DDEBF7")
    ws.set_style("A4:D4", bold=True, border_top="thin")
    ws.set_row_height("1", 24)
    ws.set_row_height("4", 20)
    ws.set_validation("B2:B3", "whole", between=(0, 500), error_message="0 to 500")
    ws.add_conditional_format(
        "D2:D3", "cellIs", operator="lessThanOrEqual", value=0, fill="D9D9D9", stop_if_true=True
    )
    ws.add_conditional_format("D2:D3", "cellIs", operator="greaterThan", value=100, fill="C6EFCE")
    return ws


def test_a_block_is_copied_with_its_heights_formulas_validation_and_rules_in_one_call():
    ws = block()
    ws.copy_rows("1:4", to="6")
    assert [ws.row_dimension(str(r)).height for r in (6, 7, 8, 9)] == [24.0, None, None, 20.0]
    assert [ws.cell(f"D{r}").formula for r in (7, 8, 9)] == ["B7*C7", "B8*C8", "SUM(D7:D8)"]
    assert ws.cell("A6").style.font.bold and ws.cell("A9").style.border.top.style == "thin"
    assert [v.range for v in ws.validations] == ["B2:B3 B7:B8"]
    assert [(f.range, f.priority, f.stop_if_true) for f in ws.conditional_formats] == [
        ("D2:D3 D7:D8", 1, True),
        ("D2:D3 D7:D8", 2, False),
    ]


def test_copy_rows_takes_insert_and_contents_and_a_to_that_is_text():
    ws = block()
    # Written over rows 6 and 7 (nothing inserted), formats only: the value stays, the format and height come.
    ws.set_value("A6", "old")
    ws.copy_rows("1:2", "6", insert=False, contents=False)
    assert ws.cell("A6").value == "old" and ws.cell("A6").style.font.bold
    assert ws.row_dimension("6").height == 24.0
    # A `to` that is not A1 text, and a span that is not rows.
    with pytest.raises(TypeError):
        ws.copy_rows("1:2", to=6)
    for bad in ["C", "6:7"]:
        with pytest.raises(ValueError):
            ws.copy_rows("1:2", to=bad)
    with pytest.raises(ValueError):
        ws.copy_rows("C", to="6")


def test_a_copy_that_cannot_be_made_whole_raises_xlsx_error_and_changes_nothing():
    ws = block()
    before = ws.cell("D4").formula
    with pytest.raises(oxlsx.XlsxError, match="inside the rows 1:4"):
        ws.copy_rows("1:4", to="3")
    with pytest.raises(oxlsx.XlsxError, match="overlap"):
        ws.copy_rows("1:4", to="4", insert=False)
    assert ws.cell("D4").formula == before and [v.range for v in ws.validations] == ["B2:B3"]
