"""A match across the edge of a content control, a tracked insertion or a field cannot be edited across: the
replacement refuses it with an error naming the match and the boundary and changes nothing."""

import io
import zipfile

import pytest

import oxoffice.docx as oxdocx

BODY = (
    "<w:p><w:r><w:t>ACME plain</w:t></w:r></w:p>"
    "<w:p><w:r><w:t>AC</w:t></w:r><w:sdt><w:sdtContent><w:r><w:t>ME control</w:t></w:r></w:sdtContent></w:sdt></w:p>"
)


def document():
    base = oxdocx.Document()
    base.add_paragraph("x")
    data = base.to_bytes()
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as source, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as target:
        for item in source.infolist():
            part = source.read(item.filename)
            if item.filename == "word/document.xml":
                xml = part.decode("utf-8")
                at = xml.rfind("<w:sectPr")
                part = (xml[:at] + BODY + xml[at:]).encode("utf-8")
            target.writestr(item, part)
    return oxdocx.Document.from_bytes(out.getvalue())


def test_try_replace_text_refuses_a_match_across_the_edge_of_a_content_control():
    doc = document()
    before = doc.to_bytes()
    with pytest.raises(oxdocx.DocxError, match="content control"):
        doc.try_replace_text("ACME", "Globex")
    assert doc.to_bytes() == before


def test_replace_all_regex_refuses_a_match_across_the_edge_of_a_content_control():
    doc = document()
    before = doc.to_bytes()
    with pytest.raises(oxdocx.DocxError, match="ACME.*content control"):
        doc.replace_all_regex([("AC.E", "Globex")])
    assert doc.to_bytes() == before


def test_replace_all_regex_expected_names_the_pair_of_the_straddling_match():
    doc = document()
    with pytest.raises(oxdocx.DocxError, match="pair 2: .*content control"):
        doc.replace_all_regex_expected([("none", "x", 0), ("AC.E", "Globex")])

