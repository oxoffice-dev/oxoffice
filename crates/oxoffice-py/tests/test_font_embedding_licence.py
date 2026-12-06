"""A face whose own licence forbids embedding is refused in Word and PowerPoint unless a separate licence is stated."""

import struct

import pytest
from PIL import ImageFont

import oxoffice.docx as oxdocx
import oxoffice.pptx as oxpptx

FONT = ImageFont.load_default(12).font_bytes


def with_fs_type(fs_type):
    """The font with the ``fsType`` of its ``OS/2`` table set."""
    data = bytearray(FONT)
    (count,) = struct.unpack_from(">H", data, 4)
    for index in range(count):
        tag, _, offset, _ = struct.unpack_from(">4sIII", data, 12 + 16 * index)
        if tag == b"OS/2":
            struct.pack_into(">H", data, offset + 8, fs_type)
            return bytes(data)
    raise AssertionError("no OS/2 table")


def licence(module, **options):
    return module.FontEmbeddingLicense(authorized=True, identity="CC0-1.0: Aileron", **options)


def embed_docx(font, **options):
    oxdocx.Document().embed_font("Aileron", font, license=licence(oxdocx, **options))


def embed_pptx(font, **options):
    oxpptx.Presentation().embed_font("Aileron", font, license=licence(oxpptx, **options))


@pytest.mark.parametrize("embed, error", [(embed_docx, oxdocx.DocxError), (embed_pptx, oxpptx.PptxError)])
def test_a_restricted_or_bitmap_only_face_is_refused_and_a_separate_licence_overrides(embed, error):
    for fs_type in (0x0002, 0x0200):
        with pytest.raises(error, match="forbids embedding"):
            embed(with_fs_type(fs_type))
        embed(with_fs_type(fs_type), overrides_font_restriction=True)
    embed(with_fs_type(0))
    embed(with_fs_type(0x0008))  # editable
