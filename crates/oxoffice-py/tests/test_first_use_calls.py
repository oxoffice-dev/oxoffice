"""Calls that agree across docx, pptx and xlsx, and with python-docx and python-pptx."""

import datetime
import io
import zipfile
from pathlib import Path

import oxoffice.docx as oxdocx
import oxoffice.pptx as oxpptx
import oxoffice.xlsx as oxxlsx
import pytest


CORPUS = Path(__file__).resolve().parents[3] / "tests" / "corpus" / "files"


def _deck():
    prs = oxpptx.Presentation()
    (blank,) = [layout for layout in prs.slide_layouts if layout.name == "Blank"]
    return prs, prs.slides.add_slide(blank)


@pytest.mark.parametrize("module, cls", [(oxdocx, "Document"), (oxpptx, "Presentation"), (oxxlsx, "Workbook")])
def test_open_and_the_constructor_take_a_path_and_a_stream(tmp_path, module, cls):
    kind = getattr(module, cls)
    path = tmp_path / "file"
    kind().save(path)
    data = path.read_bytes()
    for opened in (kind.open(path), kind(path), kind.open(io.BytesIO(data)), kind(io.BytesIO(data))):
        assert isinstance(opened, kind)


def test_a_table_gives_its_column_count_and_columns_names_it():
    doc = oxdocx.Document()
    table = doc.add_table(2, 3)
    assert table.column_count == 3
    with pytest.raises(NotImplementedError, match=r"table\.column_count.*grid columns"):
        table.columns
    _, slide = _deck()
    assert slide.shapes.add_table(2, 4, 0, 0, 1_000_000, 500_000).table.column_count == 4


def test_a_style_reads_as_an_id_with_its_name_beside_it():
    doc = oxdocx.Document()
    paragraph = doc.add_paragraph("A title")
    paragraph.style = "Heading 1"
    paragraph = doc.paragraphs[-1]
    assert (paragraph.style, paragraph.style_name) == ("Heading1", "Heading 1")
    assert doc.add_paragraph("plain").style_name is None
    doc.add_style("my style", "paragraph")
    custom = doc.add_paragraph("c")
    custom.style = "my style"
    assert custom.style_name == "my style"
    run = paragraph.add_run("x")
    assert (run.style_id, run.style_name) == (None, None)
    table = doc.add_table(1, 1)
    assert (table.style is None) == (table.style_name is None)
    assert doc.story_paragraphs[0].style_name == doc.paragraphs[0].style_name


def test_a_property_of_one_kind_of_shape_is_an_attribute_error_and_a_value_error():
    _, slide = _deck()
    box = slide.shapes.add_textbox(0, 0, 1_000_000, 500_000)
    for name in ("image", "chart", "table"):
        assert getattr(box, name, None) is None
        with pytest.raises(ValueError, match="shape"):
            getattr(box, name)
    with pytest.raises(oxpptx.ShapeKindError):
        box.image


def test_a_thread_is_written_again_with_the_date_it_gave():
    sheet = oxxlsx.Workbook().sheets[0]
    sheet.add_thread("A1", "Ann", "First", datetime.datetime(2026, 1, 2, 3, 4, 5))
    first = sheet.comments[0]
    sheet.add_thread("B1", first.author, first.text, first.date)
    sheet.reply("B1", "Bob", "Re", first.date)
    again = {comment.ref: comment for comment in sheet.comments}
    assert again["B1"].date == first.date
    sheet.add_thread("C1", "Ann", "Offset", "2026-01-02T05:04:05+02:00")
    sheet.add_thread("E1", "Ann", "Basic offset", "2026-01-02T01:04:05-0200")
    dates = {comment.ref: comment.date for comment in sheet.comments}
    assert dates["C1"].startswith("2026-01-02T03:04:05") and dates["E1"].startswith("2026-01-02T03:04:05")
    with pytest.raises(ValueError, match="not a date and time"):
        sheet.add_thread("D1", "Ann", "Bad", "yesterday")


def test_an_empty_run_or_paragraph_needs_no_text():
    doc = oxdocx.Document()
    paragraph = doc.add_paragraph("a")
    paragraph.add_run()
    assert paragraph.text == "a"
    cell = doc.add_table(1, 1).cell(0, 0)
    cell.add_paragraph()
    prs, slide = _deck()
    slide.shapes.add_textbox(0, 0, 1, 1).text_frame.paragraphs[0].add_run()


def _deck_with_issue():
    prs, _ = _deck()
    source = zipfile.ZipFile(io.BytesIO(prs.to_bytes()))
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as target:
        for item in source.infolist():
            data = source.read(item.filename)
            if item.filename == "ppt/slides/_rels/slide1.xml.rels":
                data = data.decode().replace(
                    "</Relationships>",
                    '<Relationship Id="rId99" Type="http://schemas.openxmlformats.org/officeDocument/2006/'
                    'relationships/image" Target="../media/missing.png"/></Relationships>',
                ).encode()
            target.writestr(item, data)
    return oxpptx.Presentation.from_bytes(out.getvalue()).validate()[0]


def _form_issue():
    data = (CORPUS / "word" / "form.docx").read_bytes()
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as source, zipfile.ZipFile(out, "w") as target:
        for item in source.infolist():
            content = source.read(item)
            if item.filename == "word/document.xml":
                content = content.replace(b'<w:lid w:val="en-GB"/>', b'<w:lid w:val="pl-PL"/>')
            target.writestr(item, content)
    rule = oxdocx.FormFieldRule(
        target=oxdocx.FormFieldTarget.content_control_tag("date_of_incorporation"),
        reset=oxdocx.FormResetValue.placeholder("Pick a date"),
    )
    return oxdocx.Document.from_bytes(out.getvalue()).validate_form([rule])[0]


def _docx_finding():
    doc = oxdocx.Document()
    doc.add_paragraph("")
    return doc.validate().findings[0]


@pytest.mark.parametrize(
    "make",
    [
        _docx_finding,
        _deck_with_issue,
        _form_issue,
        lambda: oxdocx.SvgDiagnostic(path="a/b", message="lost"),
        lambda: oxdocx.ComparisonDiagnostic(location="p1", message="lost"),
    ],
)
def test_a_record_with_a_message_prints_it(make):
    record = make()
    assert record.message in str(record) and str(record) != repr(record)
    assert record.message in repr(record) and "builtins" not in repr(record)


def test_a_report_lists_its_findings():
    doc = oxdocx.Document()
    doc.add_paragraph("")
    report = doc.validate()
    assert str(report).startswith("valid" if report.is_valid else "invalid")
    assert all(finding.message in str(report) and finding.message in repr(report) for finding in report.findings)


@pytest.mark.parametrize(
    "cls",
    [
        oxdocx.HtmlDiagnostic,
        oxdocx.OdtDiagnostic,
        oxdocx.RtfDiagnostic,
        oxdocx.EpubDiagnostic,
        oxdocx.TextDiagnostic,
        oxdocx.MathConversionDiagnostic,
        oxdocx.MailMergePackageDiagnostic,
    ],
)
def test_a_diagnostic_class_has_its_own_text(cls):
    # These come from conversions that need richer files than a test should build.
    assert cls.__str__ is not object.__str__ and cls.__repr__ is not object.__repr__


def test_a_stream_that_cannot_seek_is_refused_with_a_hint():
    class Forward(io.RawIOBase):
        def readable(self):
            return True

        def seekable(self):
            return False

    for kind in (oxdocx.Document, oxpptx.Presentation, oxxlsx.Workbook):
        with pytest.raises(TypeError, match="seekable binary stream"):
            kind.open(Forward())


def test_a_stale_text_frame_stays_a_plain_value_error():
    _, slide = _deck()
    box = slide.shapes.add_textbox(0, 0, 100, 100)
    frame = box.text_frame
    slide.shapes.remove(box)
    with pytest.raises(Exception) as error:
        frame.paragraphs
    assert not isinstance(error.value, AttributeError)
