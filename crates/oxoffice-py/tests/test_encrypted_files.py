"""A document and a presentation open and save with a password, as a workbook does: the same four methods, a save
that refuses the source unless asked, and a wrong password refused with the package error class."""

import io
from pathlib import Path

import pytest

import oxoffice.docx as docx
import oxoffice.pptx as pptx
import oxoffice.xlsx as xlsx

CORPUS = Path(__file__).resolve().parents[3] / "tests" / "corpus" / "files"


@pytest.mark.parametrize(
    ("module", "cls", "name", "extension"),
    [
        (docx, "Document", "word/report.docx", "docx"),
        (pptx, "Presentation", "powerpoint/deck.pptx", "pptx"),
    ],
)
def test_a_file_opens_and_saves_with_a_password(tmp_path, module, cls, name, extension):
    kind = getattr(module, cls)
    original = kind(CORPUS / name)
    locked = tmp_path / f"locked.{extension}"
    original.save_encrypted(locked, "secret")
    with pytest.raises(module.PackageError):
        kind(locked)
    with pytest.raises(module.PackageError, match="^invalid password$"):
        kind.open_encrypted(locked, "wrong")
    opened = kind.open_encrypted(locked, "secret")
    assert opened.to_bytes() == original.to_bytes()
    with pytest.raises(module.PackageError, match="refusing to save over|overwrite"):
        opened.save_encrypted(locked, "secret")
    opened.save_encrypted(locked, "other", overwrite_source=True)
    again = kind.from_encrypted_bytes(original.to_encrypted_bytes("fresh"), "fresh")
    assert again.to_bytes() == original.to_bytes()


@pytest.mark.parametrize(
    ("module", "cls", "name", "extension"),
    [
        (docx, "Document", "word/report.docx", "docx"),
        (pptx, "Presentation", "powerpoint/deck.pptx", "pptx"),
        (xlsx, "Workbook", "excel/budget.xlsx", "xlsx"),
    ],
)
def test_save_keeps_the_password_the_file_was_opened_with_until_it_is_removed(tmp_path, module, cls, name, extension):
    kind = getattr(module, cls)
    locked = tmp_path / f"locked.{extension}"
    kind(CORPUS / name).save_encrypted(locked, "secret")
    opened = kind.open_encrypted(locked, "secret")
    kept = tmp_path / f"kept.{extension}"
    opened.save(kept)
    with pytest.raises(module.PackageError):
        kind(kept)
    kind.open_encrypted(kept, "secret")
    opened.remove_password()
    plain = tmp_path / f"plain.{extension}"
    opened.save(plain)
    kind(plain)


KINDS = [
    (docx, "Document", "word/report.docx", "docx"),
    (pptx, "Presentation", "powerpoint/deck.pptx", "pptx"),
    (xlsx, "Workbook", "excel/budget.xlsx", "xlsx"),
]


@pytest.mark.parametrize(("module", "cls", "name", "extension"), KINDS)
def test_a_file_opened_from_encrypted_bytes_is_saved_with_the_same_password(tmp_path, module, cls, name, extension):
    kind = getattr(module, cls)
    data = kind(CORPUS / name).to_encrypted_bytes("secret")
    opened = kind.from_encrypted_bytes(data, "secret")
    assert opened.is_password_protected
    kept = tmp_path / f"kept.{extension}"
    opened.save(kept)
    with pytest.raises(module.PackageError):
        kind(kept)
    kind.open_encrypted(kept, "secret")
    opened.remove_password()
    assert not opened.is_password_protected
    plain = tmp_path / f"plain.{extension}"
    opened.save(plain)
    kind(plain)


@pytest.mark.parametrize(("module", "cls", "name", "extension"), KINDS)
def test_the_password_of_save_encrypted_is_the_one_later_saves_keep(tmp_path, module, cls, name, extension):
    kind = getattr(module, cls)
    locked = tmp_path / f"locked.{extension}"
    kind(CORPUS / name).save_encrypted(locked, "secret")
    opened = kind.open_encrypted(locked, "secret")
    opened.save_encrypted(tmp_path / f"fresh.{extension}", "fresh")
    later = tmp_path / f"later.{extension}"
    opened.save(later)
    kind.open_encrypted(later, "fresh")
    with pytest.raises(module.PackageError, match="^invalid password$"):
        kind.open_encrypted(later, "secret")


def test_a_plain_file_is_not_password_protected():
    assert not docx.Document(CORPUS / "word/report.docx").is_password_protected
    assert not pptx.Presentation(CORPUS / "powerpoint/deck.pptx").is_password_protected
    assert not xlsx.Workbook(CORPUS / "excel/budget.xlsx").is_password_protected


def test_a_protected_document_is_not_saved_plain_to_a_stream(tmp_path):
    locked = tmp_path / "locked.docx"
    docx.Document(CORPUS / "word/report.docx").save_encrypted(locked, "secret")
    opened = docx.Document.open_encrypted(locked, "secret")
    stream = io.BytesIO()
    with pytest.raises(ValueError, match="remove_password"):
        opened.save(stream)
    assert stream.getvalue() == b""
    opened.remove_password()
    opened.save(stream)
    assert stream.getvalue().startswith(b"PK")


@pytest.mark.parametrize(("module", "cls", "name", "extension"), KINDS)
def test_a_new_file_and_one_from_plain_bytes_keep_the_password_of_save_encrypted(
    tmp_path, module, cls, name, extension
):
    kind = getattr(module, cls)
    data = kind(CORPUS / name).to_bytes()
    for label, document in (("new", kind()), ("bytes", kind.from_bytes(data))):
        assert not document.is_password_protected, label
        document.save_encrypted(tmp_path / f"{label}-first.{extension}", "pw")
        assert document.is_password_protected, label
        later = tmp_path / f"{label}-later.{extension}"
        document.save(later)
        kind.open_encrypted(later, "pw")
