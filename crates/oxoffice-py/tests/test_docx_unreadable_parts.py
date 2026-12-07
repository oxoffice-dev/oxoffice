"""A part that cannot be read is named: a cut-short main part by its error, a story part with another root by the
scope `partial` of the text report."""

import zipfile

import docx
import pytest

import oxoffice.docx as oxdocx


def rewritten(source, target, part, change):
    with zipfile.ZipFile(source) as zin, zipfile.ZipFile(target, "w") as zout:
        for item in zin.infolist():
            data = zin.read(item.filename)
            zout.writestr(item, change(data) if item.filename == part else data)
    return target


@pytest.fixture
def base(tmp_path):
    d = docx.Document()
    d.add_paragraph("Body text")
    d.sections[0].header.paragraphs[0].text = "Head text"
    d.save(tmp_path / "base.docx")
    return tmp_path / "base.docx"


def test_a_main_part_cut_short_is_named_without_an_internal_element(base, tmp_path):
    cut = rewritten(base, tmp_path / "cut.docx", "word/document.xml", lambda data: data[: len(data) // 2])
    with pytest.raises(Exception) as error:
        oxdocx.Document(str(cut))
    assert "part /word/document.xml ends before its root element closes" in str(error.value)
    assert "rdocx" not in str(error.value)


def test_a_header_part_with_a_footer_root_is_reported_as_left_out(base, tmp_path):
    def footer_root(data):
        return data.replace(b"<w:hdr", b"<w:ftr").replace(b"</w:hdr>", b"</w:ftr>")

    odd = rewritten(base, tmp_path / "odd.docx", "word/header1.xml", footer_root)
    report = oxdocx.Document(str(odd)).text_report()
    assert report.scope == "partial"
    assert "whose root element is `w:ftr`, not `w:hdr`" in report.diagnostics[0].message
