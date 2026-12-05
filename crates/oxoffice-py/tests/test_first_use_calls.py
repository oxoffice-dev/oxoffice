"""Calls that agree across docx, pptx and xlsx, and with python-docx and python-pptx."""

import datetime
import io

import oxoffice.docx as oxdocx
import oxoffice.pptx as oxpptx
import oxoffice.xlsx as oxxlsx
import pytest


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
    with pytest.raises(NotImplementedError, match=r"column_count.*len\(table\.rows\[0\]\.cells\)"):
        table.columns
    _, slide = _deck()
    assert slide.shapes.add_table(2, 4, 0, 0, 1_000_000, 500_000).table.column_count == 4


def test_a_style_reads_as_an_id_with_its_name_beside_it():
    doc = oxdocx.Document()
    paragraph = doc.add_paragraph("A title")
    paragraph.style = "Heading 1"
    paragraph = doc.paragraphs[-1]
    assert (paragraph.style, paragraph.style_name) == ("Heading1", "heading 1")
    assert doc.add_paragraph("plain").style_name is None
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
    assert {comment.ref: comment for comment in sheet.comments}["C1"].date.startswith("2026-01-02T03:04:05")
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


def test_validation_records_print_what_they_hold():
    doc = oxdocx.Document()
    doc.add_paragraph("")
    report = doc.validate()
    finding = report.findings[0]
    assert finding.message in str(finding) and finding.severity in str(finding)
    assert finding.message in str(report) and "builtins" not in repr(report) + repr(finding)
    assert str(report).startswith("valid" if report.is_valid else "invalid")
    prs, _ = _deck()
    for issue in prs.validate():
        assert issue.message in str(issue) and "builtins" not in repr(issue)
