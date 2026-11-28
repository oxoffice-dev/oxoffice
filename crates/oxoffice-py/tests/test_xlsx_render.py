"""oxoffice.xlsx renders a workbook to PDF and PNG: the sheets and the pages are the facade's, and each refusal
raises the package's error class (a ValueError for an argument)."""

from pathlib import Path

import pytest

import oxoffice.xlsx as oxlsx

CORPUS = Path(__file__).resolve().parents[3] / "tests" / "corpus" / "files"


def test_a_workbook_renders_to_pdf_and_to_the_images_of_its_pages():
    wb = oxlsx.Workbook(CORPUS / "excel" / "review.xlsx")
    pdf, messages = wb.to_pdf_with_diagnostics()
    assert pdf.startswith(b"%PDF-") and pdf.count(b"/Type /Page\n") == 2
    assert wb.to_pdf(bundled_fonts_only=True).startswith(b"%PDF-")
    assert isinstance(messages, tuple)
    assert wb.page_count() == 2
    first = wb.render_page_to_png(0, 36)
    assert first.startswith(b"\x89PNG")
    assert wb.render_page_to_png(2) is None
    assert len(wb.render_all_pages(36)) == len(wb.render_pages([0, 1], 36)) == 2


def test_sheets_are_named_by_their_name_or_number_and_refusals_say_why():
    wb = oxlsx.Workbook(CORPUS / "authored" / "multi.xlsx")
    assert wb.page_count(sheets=["Sales", 5]) < wb.page_count()
    with pytest.raises(oxlsx.XlsxError, match=r"no sheet to print: Rates \(hidden\)"):
        wb.to_pdf(sheets=["Rates"])
    with pytest.raises(ValueError, match="there is no sheet named Nope"):
        wb.to_pdf(sheets=["Nope"])
    with pytest.raises(ValueError, match="page 99 does not exist: the render has 7 pages"):
        wb.render_pages([98], 36)
    with pytest.raises(TypeError):
        wb.to_pdf(sheets=[True])


def test_the_images_are_drawn_from_the_fonts_the_caller_passed_like_the_pdf():
    fonts_dir = Path(__file__).resolve().parents[2] / "oxoffice-layout" / "fonts"
    mono = [("Calibri", (fonts_dir / "LiberationMono-Regular.ttf").read_bytes())]
    wb = oxlsx.Workbook(CORPUS / "excel" / "review.xlsx")
    plain = wb.render_page_to_png(0, 36)
    with_font = wb.render_page_to_png(0, 36, fonts=mono)
    assert plain != with_font
    assert wb.render_all_pages(36, fonts=mono)[0] == with_font
    assert wb.render_pages([0], 36, fonts=mono)[0] == with_font
    assert wb.to_pdf(fonts=mono) != wb.to_pdf()
