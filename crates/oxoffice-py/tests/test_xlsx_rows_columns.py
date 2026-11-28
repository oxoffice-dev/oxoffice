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
