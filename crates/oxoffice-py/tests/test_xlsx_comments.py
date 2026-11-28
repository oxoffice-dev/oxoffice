"""Notes and threads written through Python: one round trip. The rules are tested in Rust."""

import datetime

import pytest

import oxoffice.xlsx as oxlsx


def test_a_note_and_a_thread_are_written_edited_and_removed():
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    at = datetime.datetime(2026, 11, 24, 9, 10)
    ws.add_note("B2", "Ann", "Check")
    ws.add_thread("C3", "Ann", "Why?", at)
    ws.reply("C3", "Bob", "Because", at + datetime.timedelta(minutes=5))
    ws.edit_comment("B2", "Checked")
    ws.resolve("C3")
    found = {c.ref: c for c in oxlsx.Workbook.from_bytes(wb.to_bytes()).sheets[0].comments}
    assert (found["B2"].kind, found["B2"].text) == ("note", "Checked")
    assert found["C3"].resolved and found["C3"].replies[0].author == "Bob"
    ws.remove_reply("C3", 0)
    ws.remove_comment("B2")
    assert [(c.ref, len(c.replies)) for c in ws.comments] == [("C3", 0)]
    with pytest.raises(oxlsx.XlsxError):
        ws.add_note("C3", "Ann", "no")
