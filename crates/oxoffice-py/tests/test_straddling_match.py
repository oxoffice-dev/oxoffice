"""A match across the edge of a content control, a tracked insertion or a field, or in the result of a complex field,
cannot be edited: the replacement refuses it with an error naming the match and why and changes nothing."""

import io
import zipfile

import pytest

import oxoffice.docx as oxdocx

CUT = "<w:p><w:r><w:t>AC</w:t></w:r><w:sdt><w:sdtContent><w:r><w:t>ME control</w:t></w:r></w:sdtContent></w:sdt></w:p>"
BODY = "<w:p><w:r><w:t>ACME plain</w:t></w:r></w:p>" + CUT


def complex_field(instruction, result):
    """A complex field as Word writes it: begin, instruction, separate, result runs, end."""
    return (
        '<w:r><w:fldChar w:fldCharType="begin"/></w:r>'
        f'<w:r><w:instrText xml:space="preserve"> {instruction} </w:instrText></w:r>'
        '<w:r><w:fldChar w:fldCharType="separate"/></w:r>'
        f'<w:r><w:t xml:space="preserve">{result}</w:t></w:r>'
        '<w:r><w:fldChar w:fldCharType="end"/></w:r>'
    )


# ACME once in a plain paragraph, then cut by the start of a PAGE field whose result reads "ME x".
FIELD_CUT = (
    "<w:p><w:r><w:t>ACME plain</w:t></w:r></w:p><w:p><w:r><w:t>AC</w:t></w:r>"
    + complex_field("PAGE", "ME x")
    + "</w:p>"
)
CELL = (
    '<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid>'
    '<w:tr><w:tc><w:tcPr><w:tcW w:w="4000" w:type="dxa"/></w:tcPr>' + CUT + "</w:tc></w:tr></w:tbl>"
)


def document(body=BODY):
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
                part = (xml[:at] + body + xml[at:]).encode("utf-8")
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


def test_a_scoped_replacement_refuses_a_match_across_the_edge_of_a_content_control():
    doc = document(BODY + CELL)
    before = doc.to_bytes()
    paragraph = next(p for p in doc.paragraphs if p.text == "ACME control")
    with pytest.raises(oxdocx.DocxError, match='^the match "ACME" .*content control'):
        paragraph.replace_text("ACME", "Globex")
    with pytest.raises(oxdocx.DocxError, match='^the match "ACME" .*content control'):
        doc.tables[0].cell(0, 0).replace_text("ACME", "Globex", expect=1)
    item = next(item for item in doc.story_items if item.text == "ACME control")
    with pytest.raises(oxdocx.DocxError, match='^the match "ACME" .*content control'):
        doc.replace_text_at(item, "ACME", "Globex")
    assert doc.to_bytes() == before
    assert next(p for p in doc.paragraphs if p.text == "ACME plain").replace_text("ACME", "Globex") == 1


def test_a_match_across_the_edge_of_a_complex_field_is_refused_on_every_route():
    doc = document(FIELD_CUT)
    assert [p.text for p in doc.paragraphs][-2:] == ["ACME plain", "ACME x"]
    before = doc.to_bytes()
    with pytest.raises(oxdocx.DocxError, match='^the match "ACME" .*edge of a field'):
        doc.try_replace_text("ACME", "Globex")
    with pytest.raises(oxdocx.DocxError, match="ACME.*edge of a field"):
        doc.replace_all_regex([("AC.E", "Globex")])
    with pytest.raises(oxdocx.DocxError, match='^the match "ACME" .*edge of a field'):
        next(p for p in doc.paragraphs if p.text == "ACME x").replace_text("ACME", "Globex")
    assert doc.to_bytes() == before


def test_a_match_in_the_result_of_a_complex_field_is_refused_as_a_field_result():
    footer_like = (
        '<w:p><w:r><w:t xml:space="preserve">Page </w:t></w:r>'
        + complex_field("PAGE", "1")
        + '<w:r><w:t xml:space="preserve"> of </w:t></w:r>'
        + complex_field("NUMPAGES", "3")
        + "</w:p>"
    )
    doc = document(footer_like)
    assert doc.paragraphs[-1].text == "Page 1 of 3"
    before = doc.to_bytes()
    with pytest.raises(oxdocx.DocxError, match="edge of a field"):
        doc.try_replace_text("Page 1 of 3", "Page 2 of 3")
    with pytest.raises(oxdocx.DocxError, match='^the match "3" .* is the result of a field; Word computes'):
        doc.try_replace_text("3", "4")
    assert doc.to_bytes() == before


def test_a_tracked_scoped_replacement_refuses_a_match_across_an_edge_in_a_paragraph_and_a_cell():
    doc = document(BODY + CELL)
    before = doc.to_bytes()
    with doc.track_changes("Reviewer", timestamp="2026-12-01T09:00:00Z"):
        paragraph = next(p for p in doc.paragraphs if p.text == "ACME control")
        with pytest.raises(oxdocx.DocxError, match='^the match "ACME" .*content control'):
            paragraph.replace_text("ACME", "Globex")
        with pytest.raises(oxdocx.DocxError, match='^the match "ACME" .*content control'):
            doc.tables[0].cell(0, 0).replace_text("ACME", "Globex")
    assert doc.to_bytes() == before
