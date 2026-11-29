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
