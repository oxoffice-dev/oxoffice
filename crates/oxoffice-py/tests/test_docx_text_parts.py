"""docx: the text of a range, a section or a search by body index, and the outline, through Python.
The cases are in the Rust tests; this checks the binding and its errors."""
import oxoffice.docx as oxdocx
import pytest


@pytest.fixture(scope="module")
def doc():
    doc = oxdocx.Document()
    for number in (1, 2):
        doc.add_heading(f"Part {number}", 1)
        doc.add_paragraph(f"body {number} needle")
        doc.add_heading(f"Detail {number}", 2)
    return doc


def test_select_text_reads_a_section_a_range_and_a_search(doc):
    section = doc.select_text(section="part 2")
    assert [line.text for line in section.lines] == ["Part 2", "body 2 needle", "Detail 2"]
    assert section.section.body_index == 3 and section.region == (3, 5)
    assert doc.section_range("Detail 1") == (2, 2)
    found = doc.select_text(grep="needle", context=1, body_range=(0, 3))
    assert found.matches == (1,) and found.groups == ((0, 2),)
    assert [(line.body_index, line.kind, line.style) for line in found.lines][0] == (0, "paragraph", "Heading1")


def test_outline_lists_headings_with_pages_or_without_a_layout(doc):
    entries = doc.outline()
    assert [(e.body_index, e.level, e.style, e.text, e.page) for e in entries][:2] == [
        (0, 1, "Heading1", "Part 1", 1), (2, 2, "Heading2", "Detail 1", 1)]
    assert all(e.page is None for e in doc.outline(pages=False))
    assert [e.text for e in doc.outline(section="Part 2", pages=False)] == ["Part 2", "Detail 2"]


def test_a_section_that_matches_nothing_raises_with_the_candidates(doc):
    with pytest.raises(Exception, match=r"(?s)no heading is \"Nope\".*\[0 L1\] Part 1"):
        doc.section_range("Nope")
