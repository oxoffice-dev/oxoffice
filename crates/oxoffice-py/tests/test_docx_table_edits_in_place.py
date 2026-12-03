"""docx: the edits of a body table and of its cells change their table in place.

The edited table keeps its handle. A change of its rows, columns or merges, and a replacement of its XML, retires the
handles of its rows, cells and what they hold. An edit of one cell keeps that cell's handle and every handle outside it,
the other cells of the table included, and retires what the cell held. Every other body handle stays, but for run
handles after a change of rows, columns or merges and after Cell.text. An edit that is
refused, or whose publication fails, leaves the bytes and every handle as they were. Reads stay equal to those of the
saved document opened again."""

import re

import pytest

import oxoffice.docx as oxdocx
from builders import noise_png

STALE = "stale"
PNG = noise_png(8, 1)


def debug_build():
    import oxoffice.docx._native as native

    return native._debug_build


def outcome(read):
    try:
        return read()
    except oxdocx.StaleElementError:
        return STALE


@pytest.fixture(scope="module")
def body():
    """A 4 x 4 table between paragraphs, its cells named by their coordinates. Cell (2, 2) holds a nested table and a
    paragraph with a link, cell (0, 3) a second paragraph; a second table follows."""
    doc = oxdocx.Document()
    doc.add_paragraph("before")
    for name in ("r", "s"):
        table = doc.add_table(4, 4)
        for row in range(4):
            for cell in range(4):
                table.cell(row, cell).text = f"{name}{row}c{cell}"
    doc.add_paragraph("after")
    table = doc.tables[0]
    table.cell(0, 3).add_paragraph("second")
    nested = table.cell(2, 2).add_table(2, 2)
    nested.cell(1, 1).text = "nested"
    table.cell(2, 2).paragraphs[0].add_hyperlink("link", "https://example.com/in-table")
    return doc.to_bytes()


def opened(body):
    return oxdocx.Document.from_bytes(body)


def texts(doc):
    def table(table):
        return [[(cell.text, [table_of(nested) for nested in cell.tables]) for cell in row.cells] for row in table.rows]

    def table_of(nested):
        return [[cell.text for cell in row.cells] for row in nested.rows]

    return [paragraph.text for paragraph in doc.paragraphs], [table(each) for each in doc.tables]


def check_reopens(doc):
    assert texts(doc) == texts(oxdocx.Document.from_bytes(doc.to_bytes()))


def outside(doc):
    """Handles every edit of the first table keeps, with what each reads."""
    other = doc.tables[1]
    return {
        "before": (doc.paragraphs[0], "before"),
        "after": (doc.paragraphs[-1], "after"),
        "after run": (doc.paragraphs[-1].runs[0], "after"),
        "other table cell": (other.cell(1, 1), "s1c1"),
        "other table paragraph": (other.cell(3, 3).paragraphs[0], "s3c3"),
    }


def other_cells(table):
    """Handles of the first table outside cell (1, 1), with what each reads: before and after it, and in the cell that
    holds a nested table and a link."""
    holder = table.cell(2, 2)
    return {
        "cell before": (table.cell(0, 0), "r0c0"),
        "paragraph before": (table.cell(0, 3).paragraphs[1], "second"),
        "cell after": (table.cell(3, 3), "r3c3"),
        "run after": (table.cell(1, 2).paragraphs[0].runs[0], "r1c2"),
        "run before the link": (holder.paragraphs[0].runs[0], "r2c2"),
        "linked run": (holder.paragraphs[0].runs[1], "link"),
        "nested cell": (holder.tables[0].cell(1, 1), "nested"),
        "nested run": (holder.tables[0].cell(1, 1).paragraphs[0].runs[0], "nested"),
    }


def check_kept(handles):
    for label, (handle, text) in handles.items():
        assert handle.text == text, label


GRID_EDITS = {
    "Table.add_row": lambda table: table.add_row(),
    "Table.clone_row": lambda table: table.clone_row(2),
    "Table.remove_row": lambda table: table.remove_row(3),
    "Table.insert_column": lambda table: table.insert_column(1),
    "Table.delete_column": lambda table: table.delete_column(0),
    "Table.set_cell_grid_span": lambda table: table.set_cell_grid_span(3, 1, 2),
    "Table.replace_xml": lambda table: table.replace_xml(table.xml.replace("r1c1", "changed")),
    "Cell.merge": lambda table: table.cell(0, 0).merge(table.cell(1, 1)),
    "Cell.split": lambda table: table.cell(2, 0).split(),
}
CELL_EDITS = {
    "Cell.text": lambda cell: setattr(cell, "text", "one\ntwo"),
    "Cell.replace_text": lambda cell: cell.replace_text("r1", "changed", expect=1),
    "Cell.add_paragraph": lambda cell: cell.add_paragraph("added"),
    "Cell.add_table": lambda cell: cell.add_table(2, 2),
    "Cell.add_picture": lambda cell: cell.add_picture(PNG, "dot.png"),
    "Cell.replace_xml": lambda cell: cell.replace_xml(cell.xml.replace("r1c1", "changed")),
}
TRACKED = {
    "Table.add_row",
    "Table.clone_row",
    "Table.remove_row",
    "Cell.text",
    "Cell.replace_text",
    "Cell.add_paragraph",
    "Cell.add_table",
}


# These retire the document revision that run handles also read: no run handle outlives them.
RETIRES_RUNS = {*GRID_EDITS, "Cell.text"} - {"Table.replace_xml"}


def kept_by(call, handles):
    return {label: each for label, each in handles.items() if call not in RETIRES_RUNS or " run" not in f" {label}"}


def prepared(body, call):
    """The document `call` edits: with a merge to split, or an empty cell to widen over."""
    doc = opened(body)
    table = doc.tables[0]
    if call == "Cell.split":
        table.cell(2, 0).merge(table.cell(3, 1))
        doc = oxdocx.Document.from_bytes(doc.to_bytes())
    if call == "Table.set_cell_grid_span":
        table.cell(3, 2).text = ""
        doc = oxdocx.Document.from_bytes(doc.to_bytes())
    return doc, GRID_EDITS.get(call) or (lambda table: CELL_EDITS[call](table.cell(1, 1)))


def run(doc, edit, tracked):
    if not tracked:
        return edit(doc.tables[0])
    with doc.track_changes("Reviewer", timestamp="2026-01-02T03:04:05Z"):
        return edit(doc.tables[0])


CASES = [(call, False) for call in [*GRID_EDITS, *CELL_EDITS]] + [
    (call, True) for call in [*GRID_EDITS, *CELL_EDITS] if call in TRACKED
]


@pytest.mark.parametrize(("call", "tracked"), [case for case in CASES if case[0] in GRID_EDITS])
def test_a_table_edit_keeps_the_table_and_everything_outside_it(body, call, tracked):
    doc, edit = prepared(body, call)
    table = doc.tables[0]
    kept = kept_by(call, outside(doc))
    inside = [table.cell(0, 1), table.cell(0, 1).paragraphs[0], table.cell(0, 1).paragraphs[0].runs[0]]
    before = texts(doc)
    run(doc, edit, tracked)
    assert texts(doc) != before or tracked
    check_kept(kept)
    assert table.xml == doc.tables[0].xml
    assert [outcome(lambda handle=handle: handle.text) for handle in inside] == [STALE] * 3
    check_reopens(doc)


@pytest.mark.parametrize(("call", "tracked"), [case for case in CASES if case[0] in CELL_EDITS])
def test_a_cell_edit_keeps_the_cell_and_everything_outside_it(body, call, tracked):
    doc = opened(body)
    table = doc.tables[0]
    cell = table.cell(1, 1)
    kept = kept_by(call, {**outside(doc), **other_cells(table)})
    held = [cell.paragraphs[0], cell.paragraphs[0].runs[0]]
    before = table.xml
    run(doc, lambda table: CELL_EDITS[call](table.cell(1, 1)), tracked)
    assert table.xml != before
    check_kept(kept)
    assert [(link.text, link.url) for link in doc.hyperlinks] == [("link", "https://example.com/in-table")]
    assert table.xml == doc.tables[0].xml
    assert cell.text == doc.tables[0].cell(1, 1).text
    assert [outcome(lambda handle=handle: handle.text) for handle in held] == [STALE] * 2
    check_reopens(doc)


@pytest.mark.parametrize("call", CELL_EDITS)
def test_handles_kept_by_a_cell_edit_still_edit_their_own_element(body, call):
    doc = opened(body)
    table = doc.tables[0]
    cell, nested, after = table.cell(1, 1), table.cell(2, 2).tables[0].cell(1, 1), table.cell(3, 3)
    CELL_EDITS[call](cell)
    nested.text = "nested changed"
    after.paragraphs[0].runs[0].text = "after changed"
    cell.add_paragraph("again")
    reread = oxdocx.Document.from_bytes(doc.to_bytes()).tables[0]
    assert reread.cell(2, 2).tables[0].cell(1, 1).text == "nested changed"
    assert reread.cell(3, 3).text == "after changed"
    assert reread.cell(1, 1).paragraphs[-1].text == "again"
    check_reopens(doc)


PARAGRAPHS = {
    "cell paragraph": lambda doc: doc.tables[0].cell(1, 2).paragraphs[0],
    "second paragraph": lambda doc: doc.tables[0].cell(0, 3).paragraphs[1],
    "nested paragraph": lambda doc: doc.tables[0].cell(2, 2).tables[0].cell(1, 1).paragraphs[0],
    "other table paragraph": lambda doc: doc.tables[1].cell(3, 3).paragraphs[0],
    "header paragraph": lambda doc: doc.section(0).header.paragraphs[-1],
}


def owner_reads(paragraph):
    """What a paragraph handle reads through its owner's story: its format, then its XML."""
    paragraph_format = paragraph.paragraph_format
    return paragraph_format.alignment, paragraph_format.space_after, paragraph.xml


@pytest.mark.parametrize("call", CELL_EDITS)
def test_kept_paragraphs_read_their_format_and_xml_after_edits_of_their_story_and_others(body, call):
    """A handle into a cell, a nested table or a header finds its owner's story again after edits that change that
    story (a format set on the paragraph) or another one (an edit of cell (1, 1), which also shifts the cells after it
    when it adds a table): it reads what a new handle reads, and what the saved document reads. A handle the cell edit
    retires (the related ones, for some calls) is fetched again."""
    doc = opened(body)
    doc.section(0).header.add_paragraph("header")
    doc = oxdocx.Document.from_bytes(doc.to_bytes())
    kept = {label: pick(doc) for label, pick in PARAGRAPHS.items()}
    for paragraph in kept.values():
        owner_reads(paragraph)
    kept["cell paragraph"].alignment = oxdocx.WD_ALIGN_PARAGRAPH.CENTER
    kept["header paragraph"].paragraph_format.alignment = oxdocx.WD_ALIGN_PARAGRAPH.RIGHT
    kept["nested paragraph"].paragraph_format.space_after = oxdocx.Pt(3)
    kept["second paragraph"].paragraph_format.space_after = oxdocx.Pt(5)
    CELL_EDITS[call](doc.tables[0].cell(1, 1))
    kept = {label: PARAGRAPHS[label](doc) if outcome(lambda: paragraph.text) == STALE else paragraph
            for label, paragraph in kept.items()}
    kept["cell paragraph"].paragraph_format.space_after = oxdocx.Pt(4)
    assert [owner_reads(kept[label])[:2] for label in PARAGRAPHS] == [
        (oxdocx.WD_ALIGN_PARAGRAPH.CENTER, oxdocx.Pt(4)), (None, oxdocx.Pt(5)), (None, oxdocx.Pt(3)), (None, None),
        (oxdocx.WD_ALIGN_PARAGRAPH.RIGHT, None)]
    reopened = oxdocx.Document.from_bytes(doc.to_bytes())
    for label, paragraph in kept.items():
        assert owner_reads(paragraph) == owner_reads(PARAGRAPHS[label](doc)), label
        assert owner_reads(paragraph)[:2] == owner_reads(PARAGRAPHS[label](reopened))[:2], label
    # A change of rows retires the handles of the table's cells and what they hold, and no other.
    doc.tables[0].remove_row(3)
    for label, paragraph in kept.items():
        expected = STALE if label in ("cell paragraph", "second paragraph", "nested paragraph") else owner_reads(
            PARAGRAPHS[label](doc))
        assert outcome(lambda: owner_reads(paragraph)) == expected, label


def test_the_handles_an_edit_returns_name_what_it_added(body):
    doc = opened(body)
    table = doc.tables[0]
    row = table.add_row()
    row.cells[0].text = "in the row"
    copy = table.clone_row(1, at=0)
    assert [cell.text for cell in copy.cells] == ["r1c0", "r1c1", "r1c2", "r1c3"]
    cell = table.cell(0, 1)
    paragraph = cell.add_paragraph("added")
    paragraph.runs[0].bold = True
    cell.add_table(1, 1).cell(0, 0).text = "first"
    cell.add_table(1, 2).cell(0, 1).text = "second"
    merged = table.cell(4, 0).merge(table.cell(4, 1))
    merged.add_paragraph("merged")
    picture = table.cell(5, 3).add_picture(PNG, "dot.png")
    doc.set_picture_size(picture, 914400, 914400)
    reread = oxdocx.Document.from_bytes(doc.to_bytes())
    table = reread.tables[0]
    assert table.cell(5, 0).text == "in the row"
    assert table.cell(0, 1).paragraphs[1].runs[0].bold is True
    assert [nested.cell(0, -1).text for nested in table.cell(0, 1).tables] == ["first", "second"]
    assert table.cell(4, 0).text.endswith("merged")
    assert [(picture.width, picture.height) for picture in reread.pictures()] == [(914400, 914400)]


def test_a_grid_span_that_keeps_its_cells_keeps_every_handle(body):
    doc = opened(body)
    table = doc.tables[0]
    kept = {**outside(doc), **other_cells(table), "cell": (table.cell(1, 1), "r1c1")}
    table.set_cell_grid_span(1, 1, 1)
    check_kept(kept)
    check_reopens(doc)


def test_an_edit_that_changes_nothing_keeps_every_handle(body):
    doc = opened(body)
    table = doc.tables[0]
    cell = table.cell(1, 1)
    kept = {**outside(doc), **other_cells(table), "cell": (cell.paragraphs[0].runs[0], "r1c1")}
    saved = doc.to_bytes()
    table.replace_xml(table.xml)
    cell.replace_xml(cell.xml)
    assert cell.replace_text("absent", "x") == 0
    cell.split()
    assert cell.merge(cell).text == "r1c1"
    check_kept(kept)
    assert doc.to_bytes() == saved


REFUSALS = {
    "Table.clone_row": lambda table: table.clone_row(99),
    "Table.remove_row": lambda table: table.remove_row(99),
    "Table.insert_column": lambda table: table.insert_column(99),
    "Table.delete_column": lambda table: table.delete_column(99),
    "Table.set_cell_grid_span": lambda table: table.set_cell_grid_span(1, 0, 2),
    "Table.replace_xml": lambda table: table.replace_xml("<w:p/>"),
    "Cell.merge": lambda table: table.cell(0, 0).merge(table.cell(2, 2).tables[0].cell(0, 0)),
    "Cell.text": lambda table: setattr(table.cell(1, 1), "text", "\x01"),
    "Cell.replace_text": lambda table: table.cell(1, 1).replace_text("r1", "x", expect=2),
    "Cell.replace_text characters": lambda table: table.cell(1, 1).replace_text("r1", "\x01"),
    "Cell.add_table": lambda table: table.cell(1, 1).add_table(0, 1),
    "Cell.add_picture": lambda table: table.cell(1, 1).add_picture(b"no picture", "dot.png"),
    "Cell.replace_xml": lambda table: table.cell(1, 1).replace_xml(
        re.sub(r"(<w:tc\b[^>]*>)(<w:tcPr>.*?</w:tcPr>)?", r'\1<w:tcPr><w:gridSpan w:val="9"/></w:tcPr>', table.cell(1, 1).xml)
    ),
}


@pytest.mark.parametrize("call", REFUSALS)
def test_a_refused_edit_leaves_the_bytes_and_every_handle(body, call):
    doc = opened(body)
    table = doc.tables[0]
    kept = {**outside(doc), **other_cells(table), "cell": (table.cell(1, 1).paragraphs[0].runs[0], "r1c1")}
    saved = doc.to_bytes()
    with pytest.raises((oxdocx.DocxError, ValueError, IndexError)):
        REFUSALS[call](table)
    check_kept(kept)
    assert doc.to_bytes() == saved


@pytest.mark.skipif(not debug_build(), reason="the failure injection is in debug builds")
@pytest.mark.parametrize("mode", ["error", "panic"])
@pytest.mark.parametrize(("call", "tracked"), CASES)
def test_a_failed_publication_leaves_the_bytes_the_ids_and_every_handle(body, monkeypatch, call, tracked, mode):
    """It also shows that each call publishes its own table: the staged route has no such failure."""
    doc, edit = prepared(body, call)
    control, control_edit = prepared(body, call)
    table = doc.tables[0]
    kept = {**outside(doc), "cell": (table.cell(0, 1).paragraphs[0].runs[0], "r0c1")}
    saved = doc.to_bytes()
    # Cell.text of a plain cell is published by that cell alone, ahead of the table.
    if call == "Cell.text" and not tracked:
        control_edit = edit = lambda table: setattr(table.cell(2, 2), "text", "x")
    monkeypatch.setenv("OXOFFICE_DEBUG_FAIL_BLOCK_SPLICE", mode)
    with pytest.raises(BaseException) as failure:
        run(doc, edit, tracked)
    assert "block splice" in str(failure.value)
    monkeypatch.delenv("OXOFFICE_DEBUG_FAIL_BLOCK_SPLICE")
    check_kept(kept)
    assert doc.to_bytes() == saved
    # The undone edit took no id: the next one writes what a first one does.
    run(doc, edit, tracked)
    run(control, control_edit, tracked)
    assert doc.to_bytes() == control.to_bytes()


def marked(body, marker):
    """The document with a footnote, a comment or a bookmark in cell (1, 1) of its first table."""
    doc = opened(body)
    paragraph = doc.tables[0].cell(1, 1).paragraphs[0]
    if marker == "footnote":
        doc.add_footnote(paragraph, "note")
    elif marker == "comment":
        doc.add_comment_on_text("r1c1", author="Reviewer", text="note")
    else:
        cell = doc.tables[0].cell(1, 1)
        start, end = '<w:bookmarkStart w:id="77" w:name="mark"/>', '<w:bookmarkEnd w:id="77"/>'
        cell.replace_xml(re.sub(r"(<w:r>.*</w:r>)", rf"{start}\1{end}", cell.xml))
    return oxdocx.Document.from_bytes(doc.to_bytes())


@pytest.mark.parametrize("marker", ["footnote", "comment", "bookmark"])
@pytest.mark.parametrize("remove", [lambda table: table.remove_row(1), lambda table: table.delete_column(1)])
def test_removing_a_row_or_a_column_removes_what_its_markers_own(body, marker, remove):
    doc = marked(body, marker)
    remove(doc.tables[0])
    reread = oxdocx.Document.from_bytes(doc.to_bytes())
    assert "r1c1" not in str(texts(reread))
    assert not reread.comments
    assert not [story for story in reread.stories if story.kind == "footnote"]
    assert "mark" not in [bookmark.name for bookmark in reread.bookmarks]


@pytest.mark.parametrize("marker", ["footnote", "comment", "bookmark"])
def test_an_edit_elsewhere_in_the_table_keeps_its_markers(body, marker):
    doc = marked(body, marker)
    table = doc.tables[0]
    table.remove_row(0)
    table.add_row()
    table.cell(0, 0).add_paragraph("added")
    table.cell(0, 0).merge(table.cell(1, 0))
    reread = oxdocx.Document.from_bytes(doc.to_bytes())
    found = {
        "footnote": len([story for story in reread.stories if story.kind == "footnote"]),
        "comment": len(reread.comments),
        "bookmark": len([bookmark for bookmark in reread.bookmarks if bookmark.name == "mark"]),
    }
    assert found[marker] == 1
