"""``docx.diff``: the text of two documents, and with ``form=True`` the form where the text did not change."""

from oxoffice import docx


def _documents():
    old = docx.Document()
    old.add_paragraph("Hello brave world")
    new = docx.Document()
    paragraph = new.add_paragraph("")
    paragraph.add_run("Hello ")
    paragraph.add_run("brave").bold = True
    paragraph.add_run(" world")
    return old, new


def test_diff_compares_the_form_only_when_asked():
    old, new = _documents()
    plain = docx.diff(old, new)
    assert not plain and plain.form == () and plain.summary.form is None
    assert "form" not in plain.to_json()

    result = docx.diff(old, new, form=True)
    assert result and result.summary.form == 1
    (change,) = result.form
    assert (change.part, change.start, change.end) == ("run", 6, 11)
    assert change.changes == {"bold": (False, True)}
    assert "Hello brave world"[change.start : change.end] == "brave"


def test_diff_takes_paths_and_lists_text_changes(tmp_path):
    old, new = _documents()
    new.add_paragraph("added")
    old.save(tmp_path / "old.docx")
    new.save(tmp_path / "new.docx")
    result = docx.diff(tmp_path / "old.docx", tmp_path / "new.docx")
    (change,) = result.changes
    assert change.old is None and change.new.text == "added" and change.new.location == "2"
    assert result.summary.added == 1
