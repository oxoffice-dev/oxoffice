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


def test_an_emoji_only_a_colour_bitmap_face_has_is_a_named_missing_glyph_not_a_refused_pdf():
    # A face with pictures and no outlines (Noto Color Emoji) cannot be embedded: the PDF is written all the same.
    fixtures = Path(__file__).resolve().parents[2] / "oxoffice-layout" / "tests" / "fixtures"
    colour = [("Oxoffice Colour Emoji Test", (fixtures / "OxofficeColourEmojiTest.ttf").read_bytes())]
    wb = oxlsx.Workbook(sheets=["Main"])
    wb.sheets[0].set_value("A1", "\U0001F4DD memo")
    pdf, messages = wb.to_pdf_with_diagnostics(fonts=colour, bundled_fonts_only=True)
    assert pdf.startswith(b"%PDF-")
    (message,) = [message for message in messages if "\U0001F4DD" in message]
    assert message.startswith("Symbol and other text has no glyph in the fonts used and is drawn as empty boxes")


def _with_header(date_code="&amp;D &amp;T"):
    """`review` with a header that prints the date, written into its first sheet."""
    import io
    import zipfile

    source = zipfile.ZipFile(CORPUS / "excel" / "review.xlsx")
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as package:
        for name in source.namelist():
            data = source.read(name)
            if name == "xl/worksheets/sheet1.xml":
                text = data.decode().replace(
                    "<legacyDrawing", f"<headerFooter><oddHeader>&amp;R{date_code}</oddHeader></headerFooter><legacyDrawing"
                )
                data = text.encode()
            package.writestr(name, data)
    return oxlsx.Workbook.from_bytes(out.getvalue())


def test_the_date_of_a_header_is_the_one_given_and_a_bad_date_raises():
    wb = _with_header()
    assert wb.to_pdf(date="2027-03-04T08:09", bundled_fonts_only=True) != wb.to_pdf(
        date="2027-03-05T08:09", bundled_fonts_only=True
    )
    assert wb.to_pdf(date="2027-03-04", bundled_fonts_only=True) == wb.to_pdf(
        date="2027-03-04", bundled_fonts_only=True
    )
    with pytest.raises(ValueError, match="is not ISO 8601"):
        wb.to_pdf(date="4 March 2027")


def test_a_workbook_that_asks_for_a_calculation_is_rendered_calculated_with_its_formula_rules():
    wb = oxlsx.Workbook(sheets=["Main"])
    ws = wb.sheets[0]
    ws.write("A1", [[21], [3]])
    ws.set_formula("B1", "A1*2")
    ws.set_formula("B2", "A2*2")
    plain = oxlsx.Workbook.from_bytes(wb.to_bytes(drop_cached_values=True))
    ws.add_conditional_format("B1:B2", "expression", formula="B1>40", fill="00B050")
    # openpyxl leaves no cached value and asks for the calculation on open.
    asking = oxlsx.Workbook.from_bytes(wb.to_bytes(drop_cached_values=True))
    assert asking.recalculation_needed and asking.sheets[0].cell("B1").value is None
    pages, messages = asking.render_pages_with_diagnostics([0], 36)
    assert not [m for m in messages if "producer cached" in m or "not applied" in m]
    # The green cell is drawn, and the workbook itself is not calculated.
    assert pages[0] != plain.render_page_to_png(0, 36)
    assert asking.recalculation_needed and asking.sheets[0].cell("B1").value is None
    assert asking.to_pdf().startswith(b"%PDF-")


def test_locale_writes_the_numbers_of_every_render_method_and_an_unknown_tag_is_a_value_error():
    wb = oxlsx.Workbook(sheets=["Main"])
    ws = wb.sheets[0]
    ws.set_column_width("A", 20)
    ws.set_value("A1", 135425.43)
    ws.set_number_format("A1", '#,##0.00 "€"')
    english = wb.to_pdf(bundled_fonts_only=True)
    assert english == wb.to_pdf(bundled_fonts_only=True, locale="en-US")
    french = wb.to_pdf(bundled_fonts_only=True, locale="fr_FR")
    assert french != english
    assert wb.to_pdf_with_diagnostics(bundled_fonts_only=True, locale="fr-FR")[0] == french
    assert wb.page_count(locale="fr-FR") == 1
    png = wb.render_page_to_png(0, 36, bundled_fonts_only=True)
    assert wb.render_page_to_png(0, 36, bundled_fonts_only=True, locale="fr-FR") != png
    assert wb.render_pages([0], 36, bundled_fonts_only=True, locale="fr-FR")[0] != png
    assert wb.render_pages_with_diagnostics([0], 36, bundled_fonts_only=True, locale="fr-FR")[0][0] != png
    assert wb.render_all_pages(36, bundled_fonts_only=True, locale="fr-FR")[0] != png
    # The cell's own text is not a render: it stays en-US.
    assert ws.cell("A1").text == "135,425.43 €"
    for call in (wb.to_pdf, wb.page_count):
        with pytest.raises(ValueError, match="unknown locale `fr`: the supported ones are en-US, en-GB, fr-FR"):
            call(locale="fr")
