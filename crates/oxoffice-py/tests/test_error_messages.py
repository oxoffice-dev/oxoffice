"""Errors that name what to act on: the file as given, the text a counted replacement missed by one character."""

import pytest

import oxoffice.docx as oxdocx
import oxoffice.pptx as oxpptx
import oxoffice.xlsx as oxxlsx

MISSING = [
    (oxdocx.Document.open, oxdocx.PackageError, "missing/never.docx"),
    (oxpptx.Presentation, oxpptx.PackageError, "missing/never.pptx"),
    (oxxlsx.Workbook.open, oxxlsx.PackageError, "missing/never.xlsx"),
]


@pytest.mark.parametrize(("open_file", "error_class", "path"), MISSING)
def test_opening_a_missing_file_names_the_path_as_given(open_file, error_class, path):
    with pytest.raises(error_class, match=f"{path}: (No such file|The system cannot find)"):
        open_file(path)


def test_a_picture_file_that_is_missing_raises_a_file_not_found_error_naming_it():
    doc = oxdocx.Document()
    with pytest.raises(FileNotFoundError) as caught:
        doc.add_picture("missing/never.png")
    assert caught.value.filename == "missing/never.png"


def test_a_counted_replacement_names_the_look_alike_character_it_missed():
    doc = oxdocx.Document()
    doc.add_paragraph("The ratio was 0.84 in the second group.")
    with pytest.raises(oxdocx.ReplacementCountError, match=r"U\+00A0 \(no-break space\) at offset 18"):
        doc.replace_all([("0.84 in the second", "0.85 in the second", 1)])


def test_a_paragraph_replacement_names_its_look_alike_and_its_place():
    # The paragraph's own `replace_text`, which the in-place route takes.
    doc = oxdocx.Document()
    doc.add_paragraph("first")
    paragraph = doc.add_paragraph("ratio 0.84 in")
    with pytest.raises(oxdocx.ReplacementCountError, match=r"body paragraph 1 holds it with U\+00A0 \(no-break space\) at offset 10"):
        paragraph.replace_text("0.84 in", "x", expect=1)
