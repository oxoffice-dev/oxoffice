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
    with pytest.raises(oxdocx.DocxError, match='^the match "3" .* is the result of a field; a field.s result is the field.s own'):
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


# "ZX1" as the result of a PAGE field, and in plain text.
FIELD_AND_PLAIN = '<w:p><w:r><w:t xml:space="preserve">Page </w:t></w:r>' + complex_field("PAGE", "ZX1") + "</w:p>"
FIELD_AND_PLAIN += "<w:p><w:r><w:t>ZX1 plain</w:t></w:r></w:p>"
LEFT = ((0, "ZX1", "Page ZX1", "is the result of a field"),)


def test_a_match_in_a_field_result_is_refused_by_default_naming_the_way_out():
    doc = document(FIELD_AND_PLAIN)
    text = doc.text()
    for call in (
        lambda: doc.replace_all_regex([(r"ZX\d", "Done")]),
        lambda: doc.replace_all_regex_expected([(r"ZX\d", "Done")]),
    ):
        with pytest.raises(oxdocx.DocxError, match="is the result of a field.*pass allow_unreached=True to leave it"):
            call()
    with pytest.raises(oxdocx.UnreachedTextError, match="pass allow_unreached=True"):
        doc.replace_all([("ZX1", "Done")])
    assert doc.text() == text


def test_allow_unreached_leaves_a_match_in_a_field_result_names_it_and_replaces_the_others():
    calls = (
        ("replace_all_regex", lambda doc: doc.replace_all_regex([(r"ZX\d", "Done")], allow_unreached=True), 1),
        (
            "replace_all_regex_expected",
            lambda doc: doc.replace_all_regex_expected([(r"ZX\d", "Done", 1)], allow_unreached=True),
            (1,),
        ),
        ("replace_all", lambda doc: doc.replace_all([("ZX1", "Done")], allow_unreached=True), (1,)),
    )
    for name, call, count in calls:
        doc = document(FIELD_AND_PLAIN)
        with pytest.warns(oxdocx.UnreachedTextWarning) as caught:
            assert call(doc) == count, name
        assert len(caught) == 1, name
        warning = caught[0].message
        assert warning.left == LEFT, name
        assert 'pair 1: the match "ZX1" in the paragraph "Page ZX1" is the result of a field' in str(warning), name
        assert "Page ZX1" in doc.text() and "Done plain" in doc.text(), name


@pytest.mark.parametrize(
    "call",
    [
        lambda doc: doc.replace_all_regex([(r"ZX\d", "Done")], allow_unreached=True),
        lambda doc: doc.replace_all_regex_expected([(r"ZX\d", "Done", 1)], allow_unreached=True),
        lambda doc: doc.replace_all([("ZX1", "Done")], allow_unreached=True),
    ],
    ids=["replace_all_regex", "replace_all_regex_expected", "replace_all"],
)
def test_a_warnings_filter_that_raises_leaves_the_document_unchanged(call):
    import warnings

    doc = document(FIELD_AND_PLAIN)
    before = doc.to_bytes()
    with warnings.catch_warnings():
        warnings.simplefilter("error", oxdocx.UnreachedTextWarning)
        with pytest.raises(oxdocx.UnreachedTextWarning):
            call(doc)
    assert doc.to_bytes() == before
    assert "ZX1 plain" in doc.text()


@pytest.mark.parametrize(
    "call",
    [
        lambda doc: doc.replace_all_regex([("plain", "flat"), (r"ZX\d", "Done")], allow_unreached=True),
        lambda doc: doc.replace_all([("plain", "flat"), ("ZX1", "Done")], allow_unreached=True),
    ],
    ids=["replace_all_regex", "replace_all"],
)
def test_a_match_left_by_the_second_pair_is_named_with_its_pair(call):
    doc = document(FIELD_AND_PLAIN)
    with pytest.warns(oxdocx.UnreachedTextWarning) as caught:
        call(doc)
    warning = caught[0].message
    assert warning.left == ((1, "ZX1", "Page ZX1", "is the result of a field"),)
    assert ': pair 2: the match "ZX1" in the paragraph "Page ZX1"' in str(warning), str(warning)
    assert "Done flat" in doc.text()


def word_toc_entry(heading, page):
    """One entry of a table of contents as Word writes it: the heading and a tab in a hyperlink, with the PAGEREF
    of the page number inside it."""
    hidden = "<w:rPr><w:noProof/><w:webHidden/></w:rPr>"
    return (
        f'<w:hyperlink w:anchor="_Toc{heading}" w:history="1"><w:r><w:t>{heading}</w:t></w:r>'
        f"<w:r>{hidden}<w:tab/></w:r>"
        f'<w:r>{hidden}<w:fldChar w:fldCharType="begin"/></w:r>'
        f'<w:r>{hidden}<w:instrText xml:space="preserve"> PAGEREF _Toc{heading} \\h </w:instrText></w:r>'
        f'<w:r>{hidden}<w:fldChar w:fldCharType="separate"/></w:r>'
        f"<w:r>{hidden}<w:t>{page}</w:t></w:r>"
        f'<w:r>{hidden}<w:fldChar w:fldCharType="end"/></w:r></w:hyperlink>'
    )


# A table of contents as Word writes it, in its block control: the TOC field opens in the first entry's paragraph
# and ends in a paragraph of its own. Then its two headings and "Version 1".
WORD_TOC = (
    '<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="Table of Contents"/></w:docPartObj></w:sdtPr>'
    '<w:sdtContent><w:p><w:pPr><w:pStyle w:val="TOC1"/></w:pPr><w:r><w:fldChar w:fldCharType="begin"/></w:r>'
    '<w:r><w:instrText xml:space="preserve"> TOC \\o "1-3" \\h \\z \\u </w:instrText></w:r>'
    '<w:r><w:fldChar w:fldCharType="separate"/></w:r>' + word_toc_entry("Intro", "3") + "</w:p>"
    '<w:p><w:pPr><w:pStyle w:val="TOC1"/></w:pPr>' + word_toc_entry("Methods", "5") + "</w:p>"
    '<w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p></w:sdtContent></w:sdt>'
    '<w:p><w:bookmarkStart w:id="1" w:name="_TocIntro"/><w:r><w:t>Intro</w:t></w:r><w:bookmarkEnd w:id="1"/></w:p>'
    '<w:p><w:bookmarkStart w:id="2" w:name="_TocMethods"/><w:r><w:t>Methods</w:t></w:r><w:bookmarkEnd w:id="2"/></w:p>'
    "<w:p><w:r><w:t>Version 1</w:t></w:r></w:p>"
)


def test_the_page_numbers_of_a_table_of_contents_as_word_writes_it_are_field_results():
    doc = document(WORD_TOC)
    before = doc.to_bytes()
    with pytest.raises(oxdocx.DocxError, match='the match "3" in the paragraph "Intro\t3" is the result'):
        doc.replace_all_regex([(r"\d+", "N")])
    with pytest.raises(oxdocx.UnreachedTextError):
        doc.replace_all([("3", "three")])
    assert doc.to_bytes() == before
    with pytest.warns(oxdocx.UnreachedTextWarning) as caught:
        assert doc.replace_all_regex([(r"\d+", "N")], allow_unreached=True) == 1
    assert caught[0].message.left == (
        (0, "3", "Intro\t3", "is the result of a field"),
        (0, "5", "Methods\t5", "is the result of a field"),
    )
    texts = [p.text for p in doc.paragraphs]
    assert "Intro\t3" in texts and "Methods\t5" in texts and "Version N" in texts
    # The entries are copies of the headings: replaced with them.
    doc = document(WORD_TOC)
    assert doc.replace_all([("Intro", "Introduction", 2)]) == (2,)
    assert [p.text for p in doc.paragraphs if p.text.startswith("Introduction")] == ["Introduction\t3", "Introduction"]


# A REF whose result runs over three paragraphs, the middle one holding no field mark.
REF_OVER_PARAGRAPHS = (
    '<w:p><w:r><w:t xml:space="preserve">See </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r>'
    '<w:r><w:instrText xml:space="preserve"> REF quote \\h </w:instrText></w:r>'
    '<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>ACME said</w:t></w:r></w:p>'
    "<w:p><w:r><w:t>ACME again</w:t></w:r></w:p>"
    '<w:p><w:r><w:t>ACME last</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>'
)


def test_the_result_of_a_field_that_spans_paragraphs_is_a_field_result():
    doc = document(REF_OVER_PARAGRAPHS)
    before = doc.to_bytes()
    with pytest.raises(oxdocx.DocxError, match='^the match "ACME" in the paragraph "See ACME said" is the result'):
        doc.try_replace_text("ACME", "Globex")
    with pytest.raises(oxdocx.DocxError, match="is the result of a field"):
        doc.replace_all_regex([("AC.E", "Globex")])
    middle = next(p for p in doc.paragraphs if p.text == "ACME again")
    with pytest.raises(oxdocx.DocxError, match='^the match "ACME" in the paragraph "ACME again" is the result'):
        middle.replace_text("ACME", "Globex")
    assert doc.to_bytes() == before
