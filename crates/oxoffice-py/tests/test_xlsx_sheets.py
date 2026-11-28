"""The oxoffice.xlsx sheet operations through Python: the calls on the workbook and on its sheets, a sheet's handle
valid through rename, move and the other edits and raising once the sheet is removed, and each refusal's error class.
The rewriting of references is tested in Rust."""

import pytest

import oxoffice.xlsx as oxlsx


def workbook():
    wb = oxlsx.Workbook()
    wb.sheets[0].rename("Data")
    wb.add_sheet("Other")
    wb.sheet("Data").set_formula("A1", "Other!B2*2")
    return wb


def names(wb):
    return [(s.name, s.state) for s in wb.sheets]


def test_a_sheet_is_added_renamed_moved_hidden_shown_and_removed_through_the_workbook_or_its_handle():
    wb = workbook()
    other = wb.sheet("Other")
    wb.add_sheet("First", at=0)
    wb.rename_sheet("Other", "Q1 data")
    # The handle named the sheet by its relationship, so it follows the rename and the move.
    assert (other.name, other.index) == ("Q1 data", 2)
    assert wb.sheet("Data").cell("A1").formula == "'Q1 data'!B2*2"
    other.move(0)
    assert [s.name for s in wb.sheets] == ["Q1 data", "First", "Data"]
    wb.set_sheet_state("First", "hidden")
    assert names(wb)[1] == ("First", "hidden")
    wb.sheet("First").show()
    other.hide(very=True)
    assert other.state == "veryHidden"
    other.show()
    other.remove()
    assert [s.name for s in wb.sheets] == ["First", "Data"]
    assert wb.sheet("Data").cell("A1").formula == "#REF!B2*2"
    # Once removed, the handle says so, whatever it is asked.
    for call in (lambda: other.name, lambda: other.rename("x"), lambda: other.remove(), lambda: other.set_value("A1", 1)):
        with pytest.raises(oxlsx.XlsxError, match="this sheet was removed"):
            call()


def test_each_refusal_raises_its_class_and_changes_nothing():
    wb = workbook()
    wb.sheet("Other").hide()
    before = wb.to_bytes()
    for error, call in [
        (KeyError, lambda: wb.rename_sheet("Missing", "x")),
        (KeyError, lambda: wb.remove_sheet("Missing")),
        (KeyError, lambda: wb.move_sheet("Missing", 0)),
        (ValueError, lambda: wb.rename_sheet("Data", "a/b")),
        (ValueError, lambda: wb.move_sheet("Data", 5)),
        (ValueError, lambda: wb.add_sheet("X", at=9)),
        (ValueError, lambda: wb.set_sheet_state("Data", "gone")),
        (oxlsx.XlsxError, lambda: wb.rename_sheet("Data", "other")),
        (oxlsx.XlsxError, lambda: wb.sheet("Data").hide()),
        (oxlsx.XlsxError, lambda: wb.remove_sheet("Data")),
    ]:
        with pytest.raises(error):
            call()
        assert wb.to_bytes() == before
    with pytest.raises(oxlsx.XlsxError, match="cannot remove the last sheet"):
        oxlsx.Workbook().sheets[0].remove()
