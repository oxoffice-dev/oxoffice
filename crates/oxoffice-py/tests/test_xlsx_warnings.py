"""What an edit or a save does that a caller may not have meant is a warning, never silence."""

import threading
import warnings

import pytest

from oxoffice.xlsx import Formula, Workbook, XlsxWarning


def caught(action):
    """The messages of the ``XlsxWarning``s ``action`` raises."""
    with warnings.catch_warnings(record=True) as seen:
        warnings.simplefilter("always")
        action()
    assert all(issubclass(item.category, XlsxWarning) for item in seen)
    return [str(item.message) for item in seen]


def test_the_warning_is_a_user_warning_that_can_be_filtered_or_raised():
    assert issubclass(XlsxWarning, UserWarning)
    ws = Workbook().sheets[0]
    with warnings.catch_warnings():
        warnings.simplefilter("ignore", XlsxWarning)
        ws.set_value("A1", "=SUM(B1:B3)")
    with warnings.catch_warnings():
        warnings.simplefilter("error", XlsxWarning)
        with pytest.raises(XlsxWarning, match=r"Formula\('=SUM\(B1:B3\)'\)"):
            ws.set_value("A1", "=SUM(B1:B3)")


def test_a_skipped_formula_is_named_at_the_save_and_keeps_its_cached_value(tmp_path):
    wb = Workbook()
    ws = wb.sheets[0]
    ws.set_formula("A1", "MYFUNCTION(1)")
    ws.set_formula("A2", "A1+1")
    assert caught(lambda: ws.set_value("B1", 1)) == []  # an edit alone says nothing
    for save in (lambda: wb.save(tmp_path / "out.xlsx"), wb.to_bytes):
        [message] = caught(save)
        assert "2 formulas keep their old values" in message
        assert "MYFUNCTION is not computed yet" in message
        assert "Sheet1!A1" in message and "Sheet1!A2" in message
        assert "recalculate().skipped" in message
    assert len(wb.recalculate().skipped) == 2
    assert caught(Workbook().to_bytes) == []


def test_a_text_that_reads_as_a_formula_is_stored_as_text_with_a_warning():
    ws = Workbook().sheets[0]
    cases = [
        ("a formula text", lambda: ws.set_value("A1", "=SUM(B1:B3)"), 1),
        ("in a bulk write", lambda: ws.write("A2", [["x", "=B1*2"]]), 1),
        ("a text that is no formula", lambda: ws.set_value("A3", "=== title ==="), 0),
        ("a Formula", lambda: ws.set_value("A4", Formula("SUM(B1:B3)")), 0),
    ]
    for name, action, count in cases:
        assert len(caught(action)) == count, name
    assert ws.cell("A1").value == "=SUM(B1:B3)" and ws.cell("A1").formula is None
    assert ws.cell("A4").formula == "SUM(B1:B3)"


def test_a_spill_without_a_range_is_named_with_its_cell_and_the_fix():
    wb = Workbook()
    ws = wb.sheets[0]
    wb.calculation = "manual"
    [message] = caught(lambda: ws.set_formula("D1", "SEQUENCE(B1)", spill=True))
    assert "Sheet1!D1" in message and 'spill="D1:D4"' in message
    assert caught(lambda: ws.set_formula("D6", "SEQUENCE(B1)", spill="D6:D9")) == []


def test_threads_that_google_sheets_saved_as_notes_are_named_at_the_save_until_repaired():
    wb = Workbook()
    wb.sheets[0].add_note("B2", "x", "======\nID#doco.A\nJane (QA) Doe    (2026-12-02 15:15:40)\nWhy?")
    [message] = caught(wb.to_bytes)
    assert "1 comment thread is" in message and "repair_threads()" in message
    assert wb.repair_threads() == 1
    assert caught(wb.to_bytes) == []


def test_a_reader_thread_is_not_refused_while_a_save_runs():
    """A save takes the workbook shared: it releases the GIL, and another thread may read meanwhile."""
    workbook = Workbook()
    sheet = workbook.sheets[0]
    for row in range(1, 2000):
        sheet.set_value(f"A{row}", row)
    errors = []
    stop = threading.Event()

    def reader():
        while not stop.is_set():
            try:
                sheet.cell("A1").value
            except BaseException as error:  # a PanicException is a BaseException
                errors.append(repr(error))

    thread = threading.Thread(target=reader)
    thread.start()
    try:
        for _ in range(20):
            workbook.to_bytes()
            workbook.to_encrypted_bytes("secret")
    finally:
        stop.set()
        thread.join()
    assert errors == []
