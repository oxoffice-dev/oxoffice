"""docx and pptx: the pages around a text, the pages that changed and a contact sheet, through Python.
The cases are in the Rust tests; this checks the binding and its errors."""
import oxoffice.docx as oxdocx
import oxoffice.pptx as oxpptx
import pytest

SENTENCE = "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor. "


def make(middle="needle"):
    doc = oxdocx.Document()
    for index in range(70):
        doc.add_paragraph(f"Paragraph {index}. {SENTENCE * 5}" + (middle if index == 35 else ""))
    return doc


def png_size(png):
    return int.from_bytes(png[16:20], "big"), int.from_bytes(png[20:24], "big")


def test_pages_holding_feeds_render_pages_and_changed_pages_names_the_edit():
    before, after = make(), make("noodle")
    pages = before.pages_holding("needle")
    assert pages and pages == before.pages_holding(body_index=35) and before.pages_holding("NEEDLE") == []
    assert before.pages_holding("NEEDLE", ignore_case=True) == pages
    assert after.changed_pages(before) == pages and before.changed_pages(make()) == []
    assert len(before.render_pages(pages=pages, dpi=20, bundled_fonts_only=True)) == len(pages)
    with pytest.raises(ValueError):
        before.pages_holding()
    with pytest.raises(oxdocx.DocxError, match="past the body"):
        before.pages_holding(body_index=999)


def test_contact_sheet_is_one_png_within_max_size():
    width, height = png_size(make().contact_sheet(dpi=30, max_size=700))
    assert 0 < width <= 700 and 0 < height <= 700
    with pytest.raises(oxdocx.DocxError, match="out of range"):
        make().contact_sheet([999])
    with pytest.raises(oxdocx.DocxError, match="select fewer pages"):
        make().contact_sheet(max_size=20)


def deck(text):
    prs = oxpptx.Presentation()
    for number in (1, 2):
        slide = prs.slides.add_slide(prs.slide_layouts[6])
        slide.shapes.add_textbox(0, 0, 3000000, 500000).text_frame.text = f"{text} {number}"
    return prs


def test_pptx_changed_slides_and_contact_sheet():
    before = deck("slide")
    after = deck("slide")
    assert after.changed_slides(before) == []
    after.slides[1].shapes[0].text_frame.text = "edited"
    assert after.changed_slides(before) == [1]
    assert png_size(after.contact_sheet(max_size=500))[0] <= 500


def test_docx_comments_in_the_margin_render_and_refuse_bad_values():
    doc = oxdocx.Document()
    doc.add_paragraph("Commented words in a paragraph.")
    doc.add_comment_on_text("words", author="Ada", text="Check this", undated=True)
    plain = doc.to_pdf(bundled_fonts_only=True)
    margin = doc.to_pdf(comments="margin", bundled_fonts_only=True)
    assert margin.startswith(b"%PDF") and margin != plain
    assert doc.to_pdf(comments="none", bundled_fonts_only=True) == plain
    for call, kwargs in (
        (doc.to_pdf, {"comments": "bogus"}),
        (doc.to_pdf, {"comments": "margin", "fillable_forms": True}),
        (doc.render_all_pages, {"comments": "bogus"}),
    ):
        with pytest.raises(ValueError, match="comments"):
            call(**kwargs)
