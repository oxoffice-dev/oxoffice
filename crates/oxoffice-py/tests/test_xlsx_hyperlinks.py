"""The oxoffice.xlsx binding layer of hyperlinks: the keywords, the snapshots and the error class. The rules are
tested in Rust."""

import pytest

import oxoffice.xlsx as oxlsx


def test_a_link_set_on_a_new_row_is_written_read_back_and_removed():
    wb = oxlsx.Workbook(sheets=["Main", "Other"])
    ws = wb.sheets[0]
    ws.write("A1", [["person", "mail"], ["old", "old@example.org"]])
    ws.set_hyperlink("B2", "mailto:old@example.org")
    ws.insert_rows("2:2")
    ws.write("A2", [["new", "new@example.org"]])
    ws.set_hyperlink("B2", "mailto:new@example.org", tooltip="Write", display="new@example.org")
    ws.set_hyperlink("A3", location="Other!A1")

    again = oxlsx.Workbook.from_bytes(wb.to_bytes()).sheets[0]
    assert again.cell("B3").hyperlink.target == "mailto:old@example.org"
    new = again.cell("B2").hyperlink
    assert (new.range, new.target, new.location, new.tooltip, new.display) == (
        "B2",
        "mailto:new@example.org",
        None,
        "Write",
        "new@example.org",
    )
    assert again.cell("A3").hyperlink.location == "Other!A1"
    assert again.cell("A1").hyperlink is None
    assert [link.range for link in again.hyperlinks] == ["B3", "B2", "A3"]

    ws.remove_hyperlink("B2:B3")
    assert [link.range for link in ws.hyperlinks] == ["A3"]
    with pytest.raises(oxlsx.XlsxError, match="not a sheet of the workbook"):
        ws.set_hyperlink("C1", location="Nowhere!A1")
    with pytest.raises(ValueError, match="leads somewhere"):
        ws.set_hyperlink("C1")
