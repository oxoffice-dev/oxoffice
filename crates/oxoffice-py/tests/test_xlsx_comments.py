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


def test_a_note_box_takes_a_width_and_a_height():
    import io
    import re
    import zipfile

    wb = oxlsx.Workbook(sheets=["Data"])
    ws = wb.sheet("Data")
    ws.add_note("A1", "author", "A long definition. " * 20, width=300, height=150)
    ws.add_thread("C3", "author", "Why?", datetime.datetime(2026, 11, 24, 9, 0), width=96, height=45)
    ws.add_note("E5", "author", "Short")
    ws.set_note_size("E5", 120.5, 60)

    def boxes():
        archive = zipfile.ZipFile(io.BytesIO(wb.to_bytes()))
        vml = next(n for n in archive.namelist() if n.endswith(".vml"))
        return re.findall(r"width:[^;]+;height:[^;]+", archive.read(vml).decode())

    assert boxes() == ["width:300pt;height:150pt", "width:96pt;height:45pt", "width:120.5pt;height:60pt"]
    before = (boxes(), [c.text for c in ws.comments])
    # A refused size writes nothing: no note on a new cell, no text replaced.
    with pytest.raises(ValueError, match="a width and a height"):
        ws.add_note("A1", "author", "text", width=300)
    with pytest.raises(ValueError, match="from above 0 to 4000 points"):
        ws.add_note("G7", "author", "text", width=5000, height=50)
    with pytest.raises(ValueError, match="from above 0 to 4000 points"):
        ws.add_note("A1", "author", "replaced", width=0, height=50)
    with pytest.raises(oxlsx.XlsxError, match="holds no note"):
        ws.set_note_size("G7", 100, 50)
    assert (boxes(), [c.text for c in ws.comments]) == before


@pytest.mark.filterwarnings("ignore::oxoffice.xlsx.XlsxWarning")  # the notes are Google's form on purpose
def test_a_thread_google_sheets_saved_as_a_note_is_read_and_answered():
    # The text Google writes; the second one is a thread typed in Excel, whose authors it lost.
    notice = "[Threaded comment]\n\nA notice: https://go.microsoft.com/fwlink/?linkid=870924\n\n"
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    ws.add_note("B2", "x", "======\nID#doco.A\nJane (QA) Doe    (2026-12-02 15:15:40)\nWhy?")
    ws.add_note(
        "C3",
        "x",
        "======\ntc={94CFD93F-3127-4648-97F1-7FC2760A76D5}    (2026-12-02 15:15:40)\n"
        f"{notice}Comment:\n    First\nReply:\n    Second",
    )
    ws.add_note("D4", "Ann", "======\nTitle\n------\nText")

    def found():
        return [
            (c.ref, c.kind, c.author, c.text, [(r.author, r.text) for r in c.replies])
            for c in oxlsx.Workbook.from_bytes(wb.to_bytes()).sheets[0].comments
        ]

    note = ("D4", "note", "Ann", "======\nTitle\n------\nText", [])
    assert found() == [
        ("B2", "thread", "Jane (QA) Doe", "Why?", []),
        ("C3", "thread", None, "First", [(None, "Second")]),
        note,
    ]
    repaired = oxlsx.Workbook.from_bytes(wb.to_bytes())
    assert (repaired.repair_threads(), repaired.repair_threads()) == (2, 0)
    assert [c.text for c in repaired.sheets[0].comments] == ["Why?", "First", note[3]]
    at = datetime.datetime(2026, 12, 3, 8, 0)
    for cell in ("B2", "C3"):
        ws.reply(cell, "John Roe", "Answer", at)
    assert found() == [
        ("B2", "thread", "Jane (QA) Doe", "Why?", [("John Roe", "Answer")]),
        ("C3", "thread", None, "First", [(None, "Second"), ("John Roe", "Answer")]),
        note,
    ]
    with pytest.raises(oxlsx.XlsxError, match="holds a note"):
        ws.reply("D4", "John Roe", "no")


def test_the_date_of_a_comment_is_utc_whatever_the_time_zone_given():
    paris = datetime.timezone(datetime.timedelta(hours=1))
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    ws.add_thread("B2", "Jane Doe", "Why?", datetime.datetime(2026, 12, 2, 0, 30, tzinfo=paris))
    ws.reply("B2", "John Roe", "Because", datetime.datetime(2026, 12, 2, 10, 0))
    (thread,) = ws.comments
    dates = [str(thread.date), str(thread.replies[0].date)]
    assert [date[:16].replace("T", " ") for date in dates] == ["2026-12-01 23:30", "2026-12-02 10:00"]
