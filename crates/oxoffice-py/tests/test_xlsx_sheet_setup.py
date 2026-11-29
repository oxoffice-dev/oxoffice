"""The grid lines, the tab colour and the page setup (paper, orientation, scale, fit to pages) of a sheet are set
from Python and read back, before and after a save and reopen, each refusal raising the builtin class."""

import pytest

import oxoffice.xlsx as oxlsx


def setup_of(sheet):
    page = sheet.page_setup
    return (page.paper_size, page.orientation, page.scale, page.fit_to_page, page.fit_to_width, page.fit_to_height)


def test_the_view_and_the_page_setup_are_set_and_read_back_before_and_after_a_save():
    wb = oxlsx.Workbook(sheets=["Main", "Other"])
    main, other = wb.sheets
    assert (main.show_gridlines, main.tab_color, setup_of(main)) == (True, None, (1, "default", 100, False, 1, 1))

    main.show_gridlines = False
    main.tab_color = "#1F77B4"
    main.set_page_setup(paper_size=9, orientation="landscape", fit_to_width=1, fit_to_height=0)
    other.set_page_setup(scale=80)
    other.set_page_setup(orientation="portrait")  # what is not given stays

    for sheets in (wb.sheets, oxlsx.Workbook.from_bytes(wb.to_bytes()).sheets):
        main, other = sheets
        assert (main.show_gridlines, main.tab_color) == (False, "1F77B4")
        assert setup_of(main) == (9, "landscape", 100, True, 1, 0)
        assert (other.show_gridlines, other.tab_color) == (True, None)
        assert setup_of(other) == (1, "portrait", 80, False, 1, 1)

    main.show_gridlines = True
    main.tab_color = None
    main.set_page_setup(scale=100)
    assert (main.show_gridlines, main.tab_color, setup_of(main)) == (True, None, (9, "landscape", 100, False, 1, 0))


@pytest.mark.parametrize(
    ("call", "error", "message"),
    [
        (lambda s: s.set_page_setup(paper_size=0), ValueError, "paper id from 1 to 118"),
        (lambda s: s.set_page_setup(scale=401), ValueError, "percent from 10 to 400"),
        (lambda s: s.set_page_setup(scale=80, fit_to_width=1), ValueError, "not both"),
        (lambda s: s.set_page_setup(fit_to_height=-1), ValueError, "fit_to_height is a whole number"),
        (lambda s: s.set_page_setup(orientation="sideways"), ValueError, "orientation is"),
        (lambda s: s.set_page_setup(scale=80.5), TypeError, "integer"),
        (lambda s: setattr(s, "tab_color", "red"), ValueError, "six hex digits"),
        (lambda s: setattr(s, "show_gridlines", "no"), TypeError, "bool"),
    ],
)
def test_each_argument_error_raises_the_builtin_class_and_changes_nothing(call, error, message):
    wb = oxlsx.Workbook()
    before = wb.to_bytes()
    with pytest.raises(error, match=message):
        call(wb.sheets[0])
    assert wb.to_bytes() == before
