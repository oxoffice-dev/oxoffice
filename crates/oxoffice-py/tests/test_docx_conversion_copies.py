"""Pictures of a Markdown or HTML conversion fit the text column, and a copy keeps the comments and the default font."""

import base64
import struct
import zlib

import oxoffice.docx as ox

COLUMN = 5_943_600  # 6.5 in in EMU: the text column of a new document


def png(width, height):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    rows = b"".join(b"\x00" + b"\x00" * ((width + 7) // 8) for _ in range(height))
    header = struct.pack(">IIBBBBB", width, height, 1, 0, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")


def uri(data):
    return "data:image/png;base64," + base64.b64encode(data).decode()


def sizes(doc):
    return [(picture.width, picture.height) for picture in ox.Document.from_bytes(doc.to_bytes()).pictures()]


def test_html_pictures_wider_than_the_column_are_scaled_down_never_up():
    wide, small = uri(png(2000, 1000)), uri(png(10, 10))
    html = (
        f'<p><img src="{wide}"></p><p><img src="{wide}" width="100"></p>'
        f'<p><img src="{wide}" width="1200"></p><p><img src="{small}"></p>'
    )
    doc, _ = ox.Document.from_html(html)
    assert sizes(doc) == [(COLUMN, COLUMN // 2), (100 * 9525, 50 * 9525), (COLUMN, COLUMN // 2), (95250, 95250)]


def test_markdown_pictures_wider_than_the_column_are_scaled_down():
    doc, _ = ox.Document.from_markdown(f"![big]({uri(png(2000, 1000))})")
    assert sizes(doc) == [(COLUMN, COLUMN // 2)]


def test_clone_content_copies_the_comments_of_the_block_with_their_replies():
    doc = ox.Document()
    doc.add_paragraph("Hello brave world")
    doc.add_paragraph("other")
    root = doc.add_comment_on_text("brave", author="Ada", text="root")
    doc.reply_to(root, author="Ben", text="a reply")
    doc = ox.Document.from_bytes(doc.to_bytes())
    doc.clone_content(0, 1)
    saved = ox.Document.from_bytes(doc.to_bytes())
    comments = saved.comments
    assert sorted(c.text for c in comments) == ["a reply", "a reply", "root", "root"]
    assert len({c.id for c in comments}) == 4
    copied_root = next(c for c in comments if c.text == "root" and c.id != root)
    assert any(c.text == "a reply" and c.parent_id == copied_root.id for c in comments)


def test_an_imported_fragment_keeps_the_source_default_font():
    source = ox.Document()
    source.add_paragraph("plain text")
    source.default_font_name = "Source Serif"
    source = ox.Document.from_bytes(source.to_bytes())
    doc = ox.Document()
    doc.add_paragraph("dest")
    doc.default_font_name = "Dest Sans"
    doc = ox.Document.from_bytes(doc.to_bytes())
    imported = import_body(source, doc)
    assert [run.font.name for run in imported.runs] == ["Source Serif"]


def import_body(source, doc):
    """Import the whole body of ``source`` at the end of ``doc``; the saved paragraph "plain text"."""
    first = ox.ContentLocation(next(s for s in source.stories if s.kind == "body"), "paragraph", (0,))
    end = ox.ContentLocation.end(next(s for s in source.stories if s.kind == "body"))
    fragment = ox.DocumentFragment.from_range(source, first, end)
    doc.import_fragment(ox.ContentLocation.end(next(s for s in doc.stories if s.kind == "body")), fragment)
    saved = ox.Document.from_bytes(doc.to_bytes())
    return next(p for p in saved.paragraphs if p.text == "plain text")


def test_an_imported_fragment_keeps_the_font_the_source_normal_style_gives():
    source = ox.Document()
    source.add_paragraph("plain text")
    source.set_style("Normal", font_name="Georgia")
    source = ox.Document.from_bytes(source.to_bytes())
    doc = ox.Document()
    doc.add_paragraph("dest")
    doc = ox.Document.from_bytes(doc.to_bytes())
    imported = import_body(source, doc)
    assert [run.font.name for run in imported.runs] == ["Georgia"]


def test_html_picture_sizes_in_percent_and_other_units_and_in_a_table_cell():
    wide = uri(png(2000, 1000))
    html = (
        f'<p><img src="{wide}" width="50%"></p><p><img src="{wide}" style="width: 2.54cm"></p>'
        f'<table><tr><td><img src="{wide}"></td><td>x</td></tr></table>'
    )
    doc, diagnostics = ox.Document.from_html(html)
    assert not diagnostics
    cell = (4680 - 216) * 635
    assert sizes(doc) == [(COLUMN // 2, COLUMN // 4), (914_400, 457_200), (cell, cell // 2)]


def test_a_partly_copied_comment_range_keeps_the_document_valid():
    doc = ox.Document()
    for text in ("one", "two", "three"):
        doc.add_paragraph(text)
    doc.add_comment(ox.RunRange(start=ox.RunPosition(body_index=0, run_index=0),
                                end=ox.RunPosition(body_index=1, run_index=1)), author="Ada", text="root")
    doc = ox.Document.from_bytes(doc.to_bytes())
    doc.clone_content(0, 3)
    saved = ox.Document.from_bytes(doc.to_bytes())
    assert len(saved.comments) == 2
    assert saved.validate().is_valid
