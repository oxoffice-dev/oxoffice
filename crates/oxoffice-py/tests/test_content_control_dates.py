"""A date content control shows its date in the control's format, Word's long date included, by the tag setter
and by fill_form, on the Word file of the corpus. In a language oxoffice has no month names for it is refused, unless
the call names a shipped language whose names it takes."""

import io
import zipfile
from pathlib import Path

import oxoffice.docx as oxdocx
import pytest

CORPUS = Path(__file__).resolve().parents[3] / "tests" / "corpus" / "files"
TAG = "date_of_incorporation"


def form():
    return oxdocx.Document.from_bytes((CORPUS / "word" / "form.docx").read_bytes())


def shown(doc):
    saved = oxdocx.Document.from_bytes(doc.to_bytes())
    return next(control.text for control in saved.content_controls() if control.tag == TAG)


def test_a_long_date_control_takes_a_date_by_tag_and_by_form():
    by_tag = form()
    assert by_tag.set_content_control_value_by_tag(TAG, "2015-01-02") == 1
    assert shown(by_tag) == "2 January 2015"

    by_form = form()
    target = oxdocx.FormFieldTarget.content_control_tag(TAG)
    rule = oxdocx.FormFieldRule(target=target, reset=oxdocx.FormResetValue.placeholder("Pick a date"))
    value = oxdocx.FormFieldAssignment(target=target, value=oxdocx.FormFieldValue.text("2015-01-02"))
    assert by_form.fill_form([rule], [value]) == (1,)
    assert shown(by_form) == "2 January 2015"
    assert by_form.validate_form([rule]) == ()


def polish_form():
    """The corpus form with every date control in Polish."""
    out = io.BytesIO()
    with zipfile.ZipFile(CORPUS / "word" / "form.docx") as source, zipfile.ZipFile(out, "w") as target:
        for item in source.infolist():
            data = source.read(item)
            if item.filename == "word/document.xml":
                assert b'<w:lid w:val="en-GB"/>' in data
                data = data.replace(b'<w:lid w:val="en-GB"/>', b'<w:lid w:val="pl-PL"/>')
            target.writestr(item, data)
    return oxdocx.Document.from_bytes(out.getvalue())


def test_a_date_in_an_unshipped_language_takes_the_names_of_the_named_fallback():
    doc = polish_form()
    target = oxdocx.FormFieldTarget.content_control_tag(TAG)
    rule = oxdocx.FormFieldRule(target=target, reset=oxdocx.FormResetValue.placeholder("Pick a date"))
    # Refused as ever, and a fallback that is not a shipped language is refused too.
    with pytest.raises(ValueError, match="unsupported date format"):
        doc.set_content_control_value_by_tag(TAG, "2015-01-02")
    with pytest.raises(ValueError, match="not a shipped language"):
        doc.set_content_control_value_by_tag(TAG, "2015-01-02", date_names_fallback="pl")
    assert doc.validate_form([rule])[0].message == "unsupported date metadata"
    # The named one gives its names, by the setter and by the form.
    assert doc.set_content_control_value_by_tag(TAG, "2015-01-02", date_names_fallback="fr") == 1
    assert shown(doc) == "2 janvier 2015"
    value = oxdocx.FormFieldAssignment(target=target, value=oxdocx.FormFieldValue.text("2015-01-09"))
    assert doc.fill_form([rule], [value], date_names_fallback="en") == (1,)
    assert shown(doc) == "9 January 2015"
    assert doc.validate_form([rule], date_names_fallback="en") == ()


def test_a_fallback_that_is_not_shipped_is_refused_before_a_missing_tag_is_looked_for():
    with pytest.raises(ValueError, match="not a shipped language"):
        form().set_content_control_value_by_tag("no_such_tag", "2015-01-02", date_names_fallback="pl")
