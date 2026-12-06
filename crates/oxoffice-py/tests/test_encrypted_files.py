"""A document and a presentation open and save with a password, as a workbook does: the same four methods, a save
that refuses the source unless asked, and a wrong password refused with the package error class."""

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
