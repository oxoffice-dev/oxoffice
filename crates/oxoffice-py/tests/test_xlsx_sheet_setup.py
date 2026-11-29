"""The grid lines, the tab colour and the page setup of a sheet are set from Python and read back, before and after a
save and reopen; an argument Python alone checks raises the builtin class."""

import pytest

import oxoffice.xlsx as oxlsx


def read(sheet):
    page = sheet.page_setup
    return (sheet.show_gridlines, sheet.tab_color, page.paper_size, page.orientation, page.scale, page.fit_to_page, page.fit_to_height)


def test_the_view_and_the_page_setup_are_set_and_read_back_before_and_after_a_save():
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    assert read(ws) == (True, None, 1, "default", 100, False, 1)
    ws.show_gridlines = False
    ws.tab_color = "#1F77B4"
    ws.set_page_setup(paper_size=9, orientation="landscape", fit_to_width=1, fit_to_height=0)
    expected = (False, "1F77B4", 9, "landscape", 100, True, 0)
    assert read(ws) == expected
    assert read(oxlsx.Workbook.from_bytes(wb.to_bytes()).sheets[0]) == expected

    ws.show_gridlines, ws.tab_color = True, None
    ws.set_page_setup(scale=80)  # what is not given stays
    assert read(ws) == (True, None, 9, "landscape", 80, False, 0)


@pytest.mark.parametrize(
    ("call", "error"),
    [
        (lambda ws: ws.set_page_setup(fit_to_height=-1), ValueError),
        (lambda ws: ws.set_page_setup(scale=80.5), TypeError),
        (lambda ws: setattr(ws, "show_gridlines", "no"), TypeError),
    ],
)
def test_an_argument_only_python_checks_raises_the_builtin_class(call, error):
    with pytest.raises(error):
        call(oxlsx.Workbook().sheets[0])


def printing(wb):
    ws = wb.sheets[0]
    hf = ws.page_setup.header_footer
    return (
        (hf.odd_header, hf.odd_footer, hf.first_header, hf.different_first, hf.scale_with_doc),
        (ws.page_setup.print_area, ws.page_setup.print_titles),
        (wb.active_sheet.name, [n.name for n in wb.names]),
    )


def test_headers_the_print_area_and_titles_and_the_active_sheet_are_set_and_read_back():
    wb = oxlsx.Workbook()
    ws = wb.sheets[0]
    wb.add_sheet("Summary")
    ws.set_page_setup(odd_header="&CReport", odd_footer="&RPage &P of &N", first_header="&CFirst", different_first=True)
    ws.set_print_area(["A1:B10", "D1:E10"])
    ws.set_print_titles(rows="1:1", columns="A:A")
    wb.active_sheet = "Summary"
    expected = (
        ("&CReport", "&RPage &P of &N", "&CFirst", True, True),
        (f"{ws.name}!$A$1:$B$10,{ws.name}!$D$1:$E$10", f"{ws.name}!$A:$A,{ws.name}!$1:$1"),
        ("Summary", ["_xlnm.Print_Area", "_xlnm.Print_Titles"]),
    )
    assert printing(wb) == expected
    assert printing(oxlsx.Workbook.from_bytes(wb.to_bytes())) == expected

    # What is read back is taken back; an empty text, None and nothing clear.
    ws.set_print_area(ws.page_setup.print_area)
    ws.set_page_setup(odd_header="", scale_with_doc=False)
    ws.set_print_area(None)
    ws.set_print_titles()
    wb.active_sheet = 0
    assert printing(wb) == ((None, "&RPage &P of &N", "&CFirst", True, False), (None, None), (ws.name, []))


@pytest.mark.parametrize(
    ("call", "error"),
    [
        (lambda wb: wb.sheets[0].set_page_setup(odd_header="x" * 256), ValueError),
        (lambda wb: wb.sheets[0].set_page_setup(different_first="yes"), TypeError),
        (lambda wb: wb.sheets[0].set_print_area("Totals"), ValueError),
        (lambda wb: wb.sheets[0].set_print_area(5), TypeError),
        (lambda wb: wb.sheets[0].set_print_titles(rows="A:B"), ValueError),
        (lambda wb: setattr(wb, "active_sheet", "Nope"), KeyError),
        (lambda wb: setattr(wb, "active_sheet", 9), IndexError),
        (lambda wb: setattr(wb, "active_sheet", True), TypeError),
        (lambda wb: setattr(wb, "active_sheet", 1.5), TypeError),
        (lambda wb: wb.define_name("_xlnm.Print_Area", "Sheet1!$A$1", scope="Sheet1"), oxlsx.XlsxError),
    ],
)
def test_what_python_or_the_library_refuses_raises_the_matching_class(call, error):
    wb = oxlsx.Workbook()
    wb.add_sheet("Other")
    with pytest.raises(error):
        call(wb)


def test_a_hidden_sheet_cannot_be_the_active_sheet():
    wb = oxlsx.Workbook()
    other = wb.add_sheet("Other")
    other.hide()
    with pytest.raises(oxlsx.XlsxError, match="hidden"):
        wb.active_sheet = other
    assert wb.active_sheet.name == wb.sheets[0].name
