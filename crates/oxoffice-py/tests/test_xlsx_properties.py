"""The oxoffice.xlsx binding layer of document properties: the names of `oxoffice.pptx.Presentation`, the
Python types of a value and the error classes. The rules are tested in Rust."""

import datetime

import pytest

import oxoffice.xlsx as oxlsx


def test_core_app_and_custom_properties_are_set_saved_and_read_back():
    wb = oxlsx.Workbook()
    core = wb.core_properties
    assert (core.title, core.author, core.created) == ("", "", None)
    core.title = "Q3 budget"
    core.author = "Ada"
    core.comments = "Reviewed"
    core.keywords = "budget; 2027"
    core.modified = datetime.datetime(2026, 12, 1, 10, 30, tzinfo=datetime.timezone.utc)
    core.revision = 3
    wb.app_properties.company = "Acme"
    wb.app_properties.manager = "Grace"

    custom = wb.custom_properties
    custom.set("Project", "Falcon")
    custom.set("Budget", 12.5)
    custom.set("Revision", 3)
    custom.set("Approved", True)
    custom.set("Due", oxlsx.CustomFileTime("2026-12-01T00:00:00Z"))
    custom.set("Printed", datetime.datetime(2026, 12, 2, 8, 0))
    custom.set("Project", "Osprey")
    custom.delete("Budget")
    custom.delete("Nothing")

    again = oxlsx.Workbook.from_bytes(wb.to_bytes())
    core = again.core_properties
    assert (core.title, core.author, core.comments, core.keywords, core.revision) == (
        "Q3 budget",
        "Ada",
        "Reviewed",
        "budget; 2027",
        3,
    )
    assert core.modified == datetime.datetime(2026, 12, 1, 10, 30, tzinfo=datetime.timezone.utc)
    assert (again.app_properties.company, again.app_properties.manager) == ("Acme", "Grace")
    found = {p.name: (p.kind, p.value if p.kind != "filetime" else p.value.value) for p in again.custom_properties}
    assert found == {
        "Project": ("lpwstr", "Osprey"),
        "Revision": ("i4", 3),
        "Approved": ("bool", True),
        "Due": ("filetime", "2026-12-01T00:00:00Z"),
        "Printed": ("filetime", "2026-12-02T08:00:00Z"),
    }
    assert [p.pid for p in again.custom_properties] == [2, 4, 5, 6, 7]
    assert len(again.custom_properties) == 5
    assert again.custom_properties.get("Nothing") is None

    core.title = None
    assert oxlsx.Workbook.from_bytes(again.to_bytes()).core_properties.title == ""


def test_what_cannot_be_written_raises_the_error_of_its_kind():
    wb = oxlsx.Workbook()
    with pytest.raises(ValueError, match="at most 255 characters"):
        wb.core_properties.title = "x" * 256
    with pytest.raises(ValueError, match="positive integer"):
        wb.core_properties.revision = 0
    with pytest.raises(TypeError, match="datetime"):
        wb.core_properties.created = "yesterday"
    with pytest.raises(ValueError, match="CustomFileTime requires"):
        oxlsx.CustomFileTime("yesterday")
    with pytest.raises(TypeError, match="custom value"):
        wb.custom_properties.set("x", [1])
    with pytest.raises(OverflowError):
        wb.custom_properties.set("x", 2**40)
    with pytest.raises(oxlsx.XmlError):
        wb.core_properties.title = "bell \u0007"
    with pytest.raises(AttributeError):
        wb.app_properties.application = "Other"
