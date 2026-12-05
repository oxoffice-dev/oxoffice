"""A render that leaves a picture out names the slide or page and the picture in its diagnostics, and an SVG picture
is drawn from the PNG fallback written beside it."""

import io
import struct
import zipfile

import pytest

import oxoffice.docx as oxdocx
import oxoffice.pptx as oxpptx

SVG = b'<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="red"/></svg>'
GIF = b"GIF89a\x01\x00\x01\x00\x00\x00\x00;"
INCH = 914400


def deck_with(*pictures):
    """A deck with one blank slide per picture: (bytes, width, height) at the top left corner."""
    deck = oxpptx.Presentation()
    blank = next(layout for layout in deck.slide_layouts if layout.name == "Blank")
    for data, width, height in pictures:
        deck.slides.add_slide(blank).shapes.add_picture(data, 0, 0, width, height)
    return deck


def left_out(notes):
    return [note for note in notes if "left out of the render" in note]


def test_a_deck_names_the_slide_and_picture_it_leaves_out():
    deck = deck_with((SVG, None, None), (GIF, INCH, INCH))
    _, notes = deck.to_pdf_with_diagnostics(bundled_fonts_only=True)
    found = left_out(notes)
    assert len(found) == 1, notes
    assert found[0].startswith("slide 2: picture "), found[0]


@pytest.mark.parametrize("package", ["pptx", "docx"])
def test_an_svg_picture_is_saved_with_its_png_fallback_and_draws_without_a_note(package):
    if package == "pptx":
        doc = deck_with((SVG, 2 * INCH, INCH))
    else:
        doc = oxdocx.Document()
        doc.add_paragraph("Before the picture.")
        doc.add_picture(SVG, "logo.svg", 2 * INCH, INCH)
    with zipfile.ZipFile(io.BytesIO(doc.to_bytes())) as archive:
        media = sorted(name for name in archive.namelist() if "/media/" in name)
        assert [name.rsplit(".", 1)[1] for name in media] == ["png", "svg"], media
        assert b"svgBlip" in archive.read("ppt/slides/slide1.xml" if package == "pptx" else "word/document.xml")
        # The fallback is 192 dpi of the displayed 2 x 1 in, not the 40 x 20 the SVG declares.
        png = archive.read(next(name for name in media if name.endswith(".png")))
        assert struct.unpack(">II", png[16:24]) == (384, 192)
    _, notes = doc.to_pdf_with_diagnostics(bundled_fonts_only=True)
    assert not left_out(notes), notes
