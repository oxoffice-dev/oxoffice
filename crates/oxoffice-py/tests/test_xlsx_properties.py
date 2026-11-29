"""The oxoffice.xlsx binding layer of document properties: the names of `oxoffice.pptx.Presentation`, the
Python types of a value and the error classes. The rules are tested in Rust."""

import datetime
import io
import zipfile

import pytest

import oxoffice.xlsx as oxlsx

UTC = datetime.timezone.utc


def test_properties_are_set_saved_and_read_back_with_their_python_types():
    wb = oxlsx.Workbook()
    wb.core_properties.title = "Q3 budget"
    wb.core_properties.modified = datetime.datetime(2026, 12, 1, 10, 30, tzinfo=UTC)
    wb.core_properties.revision = 3
    wb.app_properties.company = "Acme"
    custom = wb.custom_properties
    for name, value in [
        ("Project", "Falcon"),
        ("Budget", 12.5),
        ("Revision", 3),
        ("Approved", True),  # a bool is not an int
        ("Due", oxlsx.CustomFileTime("2026-12-01T00:00:00Z")),
        ("Printed", datetime.datetime(2026, 12, 2, 8, 0)),  # a naive datetime is UTC
        ("Gone", "x"),
    ]:
        custom.set(name, value)
    custom.delete("Gone")
    custom.delete("Nothing")

    again = oxlsx.Workbook.from_bytes(wb.to_bytes())
    core = again.core_properties
    assert (core.title, core.author, core.revision) == ("Q3 budget", "", 3)
    assert core.modified == datetime.datetime(2026, 12, 1, 10, 30, tzinfo=UTC)
    assert again.app_properties.company == "Acme"
    found = {p.name: (p.kind, getattr(p.value, "value", p.value)) for p in again.custom_properties}
    assert found == {
        "Project": ("lpwstr", "Falcon"),
        "Budget": ("r8", 12.5),
        "Revision": ("i4", 3),
        "Approved": ("bool", True),
        "Due": ("filetime", "2026-12-01T00:00:00Z"),
        "Printed": ("filetime", "2026-12-02T08:00:00Z"),
    }
    assert len(again.custom_properties) == 6 and again.custom_properties.get("Nothing") is None


def test_a_string_set_on_an_ansi_text_property_keeps_its_kind():
    wb = oxlsx.Workbook()
    wb.custom_properties.set("Old", "a")
    with zipfile.ZipFile(io.BytesIO(wb.to_bytes())) as source:
        parts = {name: source.read(name) for name in source.namelist()}
    parts["docProps/custom.xml"] = parts["docProps/custom.xml"].replace(b"lpwstr", b"lpstr")
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as target:
        for name, data in parts.items():
            target.writestr(name, data)
    wb = oxlsx.Workbook.from_bytes(out.getvalue())
    assert wb.custom_properties.get("Old").kind == "lpstr"
    wb.custom_properties.set("Old", "b")
    assert (wb.custom_properties.get("Old").kind, wb.custom_properties.get("Old").value) == ("lpstr", "b")


def test_what_cannot_be_written_raises_the_error_of_its_kind():
    wb = oxlsx.Workbook()
    with pytest.raises(ValueError, match="at most 255 characters"):
        wb.core_properties.title = "x" * 256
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
