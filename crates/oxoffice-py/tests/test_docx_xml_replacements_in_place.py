"""docx: `Paragraph.replace_xml`, `Run.text` and `Run.replace_xml` in a direct body paragraph, and
`SectionHandle.replace_xml`, edit their element in place.

A run edit keeps the handles of the paragraph and of every run in it, as the staged route did.

The paragraph keeps its handle and its runs retire, as `Paragraph.text` publishes it; every other paragraph, run, table,
cell, section and header handle keeps reading and editing its own element. A section replacement keeps every handle of
that section and the paragraph that holds its properties, as the staged route did; its header and footer handles retire
only when the replacement changes what the section shows. A replacement that changes nothing keeps every handle; one
that is refused leaves the bytes and every handle as they were. Reads stay equal to those of the saved document opened
again."""

import re

import pytest

import oxoffice.docx as oxdocx
from builders import edit_cost_docx

STALE = "stale"
EDITED = 3  # a body paragraph of six runs, Word's identifiers on each
BODY = 12  # body paragraphs of the shared document: a table follows the tenth
HOLDER = BODY  # the empty paragraph that holds the first section's properties


def outcome(read):
    try:
        return read()
    except oxdocx.StaleElementError:
        return STALE


def debug_build():
    import oxoffice.docx._native as native

    return native._debug_build


@pytest.fixture(scope="module")
def body(tmp_path_factory):
    path = edit_cost_docx(tmp_path_factory.mktemp("xml-in-place") / "body.docx", BODY, probes=1)
    return path.read_bytes()


def texts(doc):
    """Every read the replacements must leave in document order, from fresh handles."""
    return {
        "paragraphs": [paragraph.text for paragraph in doc.paragraphs],
        "runs": [[run.text for run in paragraph.runs] for paragraph in doc.paragraphs],
        "cells": [[[cell.text for cell in row.cells] for row in table.rows] for table in doc.tables],
        "sections": [(section.margin_top, section.margin_left) for section in doc.sections],
        "headers": [paragraph.text for paragraph in doc.section(0).header.paragraphs],
    }


def reopened(doc):
    return oxdocx.Document.from_bytes(doc.to_bytes())


def handles(doc):
    """Handles the replacements of paragraph EDITED must keep, with the fresh read each must match."""
    fresh = {
        "before": lambda: doc.paragraphs[EDITED - 1],
        "after": lambda: doc.paragraphs[EDITED + 1],
        "after the table": lambda: doc.paragraphs[10],
        "cell": lambda: doc.tables[0].cell(1, 1).paragraphs[0],
        "header": lambda: doc.section(0).header.paragraphs[0],
    }
    taken = {label: get() for label, get in fresh.items()}
    runs = {label: paragraph.runs[0] for label, paragraph in taken.items()}
    return fresh, taken, runs


def check_kept(fresh, taken, runs):
    for label, paragraph in taken.items():
        assert paragraph.text == fresh[label]().text, label
        assert runs[label].text == fresh[label]().runs[0].text, label


# ------------------------------------------------------------------ Paragraph.replace_xml


def test_a_paragraph_xml_replacement_in_place_keeps_every_handle_outside_its_paragraph(body):
    doc = oxdocx.Document.from_bytes(body)
    paragraph = doc.paragraphs[EDITED]
    own_run = paragraph.runs[0]
    fresh, taken, runs = handles(doc)
    table, sections = doc.tables[0], [doc.section(0), doc.section(1)]

    paragraph.replace_xml(paragraph.xml.replace("of paragraph 3", "of the third paragraph"))

    assert paragraph.text == doc.paragraphs[EDITED].text
    assert paragraph.text.startswith("run 0 of the third paragraph")
    assert outcome(lambda: own_run.text) == STALE
    check_kept(fresh, taken, runs)
    assert table.cell(0, 0).text == doc.tables[0].cell(0, 0).text
    assert [section.margin_top for section in sections] == [doc.section(0).margin_top, doc.section(1).margin_top]
    # Kept handles still edit their own element, and the edited paragraph takes further edits.
    runs["after"].text = "after, edited"
    assert doc.paragraphs[EDITED + 1].runs[0].text == "after, edited"
    runs["cell"].text = "cell, edited"
    assert doc.tables[0].cell(1, 1).paragraphs[0].text.startswith("cell, edited")
    paragraph.add_run(" again")
    assert doc.paragraphs[EDITED].text.endswith(" again")
    paragraph.replace_xml(paragraph.xml.replace(" again", " once more"))
    assert doc.paragraphs[EDITED].text.endswith(" once more")
    assert texts(reopened(doc)) == texts(doc)


def test_a_paragraph_xml_replacement_that_changes_nothing_keeps_every_handle(body):
    doc = oxdocx.Document.from_bytes(body)
    paragraph = doc.paragraphs[EDITED]
    own_runs = list(paragraph.runs)
    fresh, taken, runs = handles(doc)
    before = doc.to_bytes()
    paragraph.replace_xml(paragraph.xml)
    assert doc.to_bytes() == before
    assert [run.text for run in own_runs] == [run.text for run in doc.paragraphs[EDITED].runs]
    check_kept(fresh, taken, runs)


PARAGRAPH_REFUSALS = {
    "malformed XML": lambda xml: xml[:-5],
    "another element": lambda xml: '<w:r xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"/>',
    "an unknown relationship": lambda xml: xml.replace(
        "</w:p>",
        '<w:hyperlink xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId999">'
        "<w:r><w:t>link</w:t></w:r></w:hyperlink></w:p>",
    ),
}


@pytest.mark.parametrize("refusal", list(PARAGRAPH_REFUSALS))
def test_a_refused_paragraph_xml_replacement_leaves_the_bytes_and_every_handle_unchanged(body, refusal):
    doc = oxdocx.Document.from_bytes(body)
    paragraph = doc.paragraphs[EDITED]
    own_runs = list(paragraph.runs)
    fresh, taken, runs = handles(doc)
    before = doc.to_bytes()
    with pytest.raises((oxdocx.DocxError, ValueError)):
        paragraph.replace_xml(PARAGRAPH_REFUSALS[refusal](paragraph.xml))
    assert doc.to_bytes() == before
    assert paragraph.text == doc.paragraphs[EDITED].text
    assert [run.text for run in own_runs] == [run.text for run in doc.paragraphs[EDITED].runs]
    check_kept(fresh, taken, runs)
    own_runs[0].text = "still mine"
    assert doc.paragraphs[EDITED].runs[0].text == "still mine"


@pytest.mark.skipif(not debug_build(), reason="a debug build fails the publication on request")
@pytest.mark.parametrize("failure", ["error", "panic"])
def test_a_paragraph_xml_replacement_whose_publication_fails_puts_the_paragraph_back(body, failure, monkeypatch):
    # The failure on request is that of the block publication: it also proves the replacement took the in-place route.
    doc = oxdocx.Document.from_bytes(body)
    paragraph = doc.paragraphs[EDITED]
    own_runs = list(paragraph.runs)
    fresh, taken, runs = handles(doc)
    before = doc.to_bytes()
    monkeypatch.setenv("OXOFFICE_DEBUG_FAIL_PARAGRAPH_SPLICE", failure)
    with pytest.raises(BaseException) as raised:
        paragraph.replace_xml(paragraph.xml.replace("of paragraph 3", "of the third paragraph"))
    assert "on request" in str(raised.value)
    monkeypatch.delenv("OXOFFICE_DEBUG_FAIL_PARAGRAPH_SPLICE")
    assert doc.to_bytes() == before
    assert [run.text for run in own_runs] == [run.text for run in doc.paragraphs[EDITED].runs]
    check_kept(fresh, taken, runs)


def test_a_paragraph_xml_replacement_that_adds_a_bookmark_keeps_its_staged_route(body):
    # A bookmark id the paragraph did not hold needs the whole-part identity check: the staged route publishes it,
    # keeping the edited paragraph's handle as before.
    doc = oxdocx.Document.from_bytes(body)
    paragraph = doc.paragraphs[EDITED]
    after = doc.paragraphs[EDITED + 1]
    paragraph.replace_xml(paragraph.xml.replace(
        "</w:p>", '<w:bookmarkStart w:id="777" w:name="added"/><w:bookmarkEnd w:id="777"/></w:p>'))
    assert paragraph.text == doc.paragraphs[EDITED].text
    assert after.text == doc.paragraphs[EDITED + 1].text
    assert 'w:name="added"' in reopened(doc).paragraphs[EDITED].xml
    assert texts(reopened(doc)) == texts(doc)


# ------------------------------------------------------------------ SectionHandle.replace_xml


def top_margin(xml, twips):
    return re.sub(r'w:top="\d+"', f'w:top="{twips}"', xml, count=1)


@pytest.mark.parametrize("index", [0, 1])
def test_a_section_xml_replacement_keeps_every_handle_outside_its_section(body, index):
    doc = oxdocx.Document.from_bytes(body)
    section = doc.section(index)
    other = doc.section(1 - index)
    same = doc.section(index)
    holder = doc.paragraphs[HOLDER]
    fresh, taken, runs = handles(doc)
    header = doc.section(0).header.paragraphs[0]

    section.replace_xml(top_margin(section.xml, 1600))

    # The handle the call was made on reads and edits the section it named.
    assert section.margin_top == doc.section(index).margin_top == 1016000
    section.margin_left = oxdocx.Inches(1.5)
    assert doc.section(index).margin_left == oxdocx.Inches(1.5)
    # The other section, every paragraph and run, the cells and the header keep their handles.
    assert other.margin_top == doc.section(1 - index).margin_top
    check_kept(fresh, taken, runs)
    assert header.text == "header"
    # Its other handles, and the paragraph that holds its properties, keep working: the same element, read again.
    assert same.margin_top == doc.section(index).margin_top
    assert holder.text == ""
    holder.add_run("tail")
    assert doc.paragraphs[HOLDER].text == "tail"
    assert texts(reopened(doc)) == texts(doc)


def test_a_section_xml_replacement_that_drops_its_header_reference_retires_its_header_handles(body):
    doc = oxdocx.Document.from_bytes(body)
    section, later = doc.section(0), doc.section(1)
    header = section.header.paragraphs[0]
    fresh, taken, runs = handles(doc)
    del taken["header"], runs["header"]
    xml = section.xml
    assert "headerReference" in xml
    section.replace_xml(re.sub(r"<w:headerReference[^>]*/>", "", xml))
    assert outcome(lambda: header.text) == STALE
    assert "headerReference" not in section.xml
    assert later.margin_top == doc.section(1).margin_top
    check_kept(fresh, taken, runs)
    copy = reopened(doc)
    assert [paragraph.text for paragraph in copy.paragraphs] == [paragraph.text for paragraph in doc.paragraphs]
    assert [s.margin_top for s in copy.sections] == [s.margin_top for s in doc.sections]


def test_a_section_xml_replacement_that_changes_nothing_keeps_every_handle(body):
    doc = oxdocx.Document.from_bytes(body)
    section, same, holder = doc.section(0), doc.section(0), doc.paragraphs[HOLDER]
    fresh, taken, runs = handles(doc)
    before = doc.to_bytes()
    section.replace_xml(section.xml)
    assert doc.to_bytes() == before
    assert section.margin_top == same.margin_top == doc.section(0).margin_top
    assert holder.text == ""
    check_kept(fresh, taken, runs)


SECTION_REFUSALS = {
    "malformed XML": lambda xml: xml[:-5],
    "another element": lambda xml: '<w:p xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"/>',
    "an unknown header relationship": lambda xml: re.sub(r'r:id="[^"]+"', 'r:id="rId999"', xml, count=1),
}


@pytest.mark.parametrize("refusal", list(SECTION_REFUSALS))
def test_a_refused_section_xml_replacement_leaves_the_bytes_and_every_handle_unchanged(body, refusal):
    doc = oxdocx.Document.from_bytes(body)
    section, same, holder = doc.section(0), doc.section(0), doc.paragraphs[HOLDER]
    fresh, taken, runs = handles(doc)
    before = doc.to_bytes()
    with pytest.raises((oxdocx.DocxError, ValueError)):
        section.replace_xml(SECTION_REFUSALS[refusal](section.xml))
    assert doc.to_bytes() == before
    assert section.margin_top == same.margin_top == doc.section(0).margin_top
    assert holder.text == ""
    check_kept(fresh, taken, runs)
    same.margin_left = oxdocx.Inches(1.25)
    assert doc.section(0).margin_left == oxdocx.Inches(1.25)


def test_a_section_xml_replacement_on_a_new_document_keeps_the_other_handles():
    doc = oxdocx.Document()
    doc.add_paragraph("first")
    doc.insert_section(len(doc.sections))
    doc.add_paragraph("last")
    first = doc.paragraphs[0]
    run = first.runs[0]
    section = doc.section(1)
    section.replace_xml(top_margin(section.xml, 2000))
    assert doc.section(1).margin_top == section.margin_top
    assert run.text == "first" and first.text == "first"
    assert texts(reopened(doc))["sections"] == texts(doc)["sections"]


# ------------------------------------------------------------------ Run.text and Run.replace_xml

RUN = 2  # the run edited in paragraph EDITED

RUN_EDITS = {
    "Run.text": lambda run: setattr(run, "text", "a new run text "),
    "Run.replace_xml": lambda run: run.replace_xml(run.xml.replace("run 2 of", "RUN 2 of")),
}


def run_handles(doc):
    paragraph = doc.paragraphs[EDITED]
    return paragraph, list(paragraph.runs)


def check_runs_kept(doc, paragraph, own_runs):
    assert paragraph.text == doc.paragraphs[EDITED].text
    assert [run.text for run in own_runs] == [run.text for run in doc.paragraphs[EDITED].runs]


@pytest.mark.parametrize("call", list(RUN_EDITS))
def test_a_run_edit_in_place_keeps_the_paragraph_and_every_run_handle(body, call):
    doc = oxdocx.Document.from_bytes(body)
    paragraph, own_runs = run_handles(doc)
    fresh, taken, runs = handles(doc)

    RUN_EDITS[call](own_runs[RUN])

    expected = "a new run text " if call == "Run.text" else "RUN 2 of paragraph 3 "
    assert own_runs[RUN].text == expected
    check_runs_kept(doc, paragraph, own_runs)
    check_kept(fresh, taken, runs)
    # The edited run, its siblings and the paragraph take further edits.
    own_runs[RUN].text = "again "
    own_runs[RUN + 1].text = "sibling "
    assert [run.text for run in doc.paragraphs[EDITED].runs][RUN : RUN + 2] == ["again ", "sibling "]
    own_runs[0].replace_xml(own_runs[0].xml.replace("run 0 of", "RUN 0 of"))
    assert doc.paragraphs[EDITED].runs[0].text.startswith("RUN 0 of")
    paragraph.add_run("tail")
    assert doc.paragraphs[EDITED].text.endswith("tail")
    runs["after"].text = "after, edited"
    assert doc.paragraphs[EDITED + 1].runs[0].text == "after, edited"
    assert texts(reopened(doc)) == texts(doc)


@pytest.mark.parametrize("call", ["Run.text", "Run.replace_xml"])
def test_a_run_edit_that_changes_nothing_keeps_every_handle(body, call):
    doc = oxdocx.Document.from_bytes(body)
    # A run Word saved carries identifiers that setting its text drops: the first setting is an edit.
    if call == "Run.text":
        doc.paragraphs[EDITED].runs[RUN].text = "the same text "
    paragraph, own_runs = run_handles(doc)
    fresh, taken, runs = handles(doc)
    before = doc.to_bytes()
    if call == "Run.text":
        own_runs[RUN].text = own_runs[RUN].text
    else:
        own_runs[RUN].replace_xml(own_runs[RUN].xml)
    assert doc.to_bytes() == before
    check_runs_kept(doc, paragraph, own_runs)
    check_kept(fresh, taken, runs)


RUN_REFUSALS = {
    "Run.text with a character XML cannot carry": lambda run: setattr(run, "text", "a\x01b"),
    "Run.replace_xml with malformed XML": lambda run: run.replace_xml(run.xml[:-5]),
    "Run.replace_xml with another element": lambda run: run.replace_xml(
        '<w:p xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"/>'
    ),
    "Run.replace_xml with two runs": lambda run: run.replace_xml(run.xml + run.xml),
}


@pytest.mark.parametrize("refusal", list(RUN_REFUSALS))
def test_a_refused_run_edit_leaves_the_bytes_and_every_handle_unchanged(body, refusal):
    doc = oxdocx.Document.from_bytes(body)
    paragraph, own_runs = run_handles(doc)
    fresh, taken, runs = handles(doc)
    before = doc.to_bytes()
    with pytest.raises((oxdocx.DocxError, ValueError)):
        RUN_REFUSALS[refusal](own_runs[RUN])
    assert doc.to_bytes() == before
    check_runs_kept(doc, paragraph, own_runs)
    check_kept(fresh, taken, runs)
    own_runs[RUN].text = "still mine "
    assert doc.paragraphs[EDITED].runs[RUN].text == "still mine "


@pytest.mark.skipif(not debug_build(), reason="a debug build fails the publication on request")
@pytest.mark.parametrize("failure", ["error", "panic"])
@pytest.mark.parametrize("call", list(RUN_EDITS))
def test_a_run_edit_whose_publication_fails_puts_the_paragraph_back(body, call, failure, monkeypatch):
    # The failure on request is that of the block publication: it also proves the edit took the in-place route.
    doc = oxdocx.Document.from_bytes(body)
    paragraph, own_runs = run_handles(doc)
    fresh, taken, runs = handles(doc)
    before = doc.to_bytes()
    monkeypatch.setenv("OXOFFICE_DEBUG_FAIL_PARAGRAPH_SPLICE", failure)
    with pytest.raises(BaseException) as raised:
        RUN_EDITS[call](own_runs[RUN])
    assert "on request" in str(raised.value)
    monkeypatch.delenv("OXOFFICE_DEBUG_FAIL_PARAGRAPH_SPLICE")
    assert doc.to_bytes() == before
    check_runs_kept(doc, paragraph, own_runs)
    check_kept(fresh, taken, runs)


@pytest.mark.parametrize("call", list(RUN_EDITS))
@pytest.mark.parametrize("where", ["table cell", "content control"])
def test_a_run_edit_outside_a_direct_body_paragraph_keeps_its_route(body, call, where):
    doc = oxdocx.Document.from_bytes(body)
    if where == "table cell":
        target = lambda: doc.tables[0].cell(1, 1).paragraphs[0]  # noqa: E731
    else:
        index = next(index for index, p in enumerate(doc.paragraphs) if p.text == "control 0")
        target = lambda: doc.paragraphs[index]  # noqa: E731
    run = target().runs[0]
    after = doc.paragraphs[EDITED + 1].runs[0]
    edit = {
        "Run.text": lambda run: setattr(run, "text", "edited elsewhere"),
        "Run.replace_xml": lambda run: run.replace_xml(run.xml.replace("</w:t>", " edited</w:t>", 1)),
    }[call]
    edit(run)
    assert "edited" in target().runs[0].text
    assert after.text == doc.paragraphs[EDITED + 1].runs[0].text
    assert texts(reopened(doc)) == texts(doc)


# ------------------------------------------- Paragraph.replace_text and Document.replace_text_at


def _body_item_for(doc, index):
    bi = doc.find_content_index(doc.paragraphs[index])
    return next(
        item for item in doc.story_items
        if item.story.kind == "body" and item.kind == "paragraph" and item.direct_body_index == bi
    )


@pytest.mark.parametrize("call", ["Paragraph.replace_text", "Document.replace_text_at"])
def test_a_text_replacement_in_place_keeps_the_paragraph_and_retires_its_runs(body, call):
    doc = oxdocx.Document.from_bytes(body)
    paragraph = doc.paragraphs[EDITED]
    own_runs = list(paragraph.runs)
    fresh, taken, runs = handles(doc)

    if call == "Paragraph.replace_text":
        count = paragraph.replace_text("run 2 of", "REPLACED 2 of")
    else:
        item = _body_item_for(doc, EDITED)
        count = doc.replace_text_at(item, "run 2 of", "REPLACED 2 of")

    assert count == 1
    assert "REPLACED 2 of" in paragraph.text
    assert paragraph.text == doc.paragraphs[EDITED].text
    assert all(outcome(lambda r=r: r.text) == STALE for r in own_runs)
    check_kept(fresh, taken, runs)
    assert texts(reopened(doc)) == texts(doc)


@pytest.mark.parametrize("call", ["Paragraph.replace_text", "Document.replace_text_at"])
def test_a_text_replacement_noop_and_expect_mismatch_leave_document_unchanged(body, call):
    doc = oxdocx.Document.from_bytes(body)
    paragraph = doc.paragraphs[EDITED]
    own_runs = list(paragraph.runs)
    fresh, taken, runs = handles(doc)
    before = doc.to_bytes()

    if call == "Paragraph.replace_text":
        assert paragraph.replace_text("does not exist", "x") == 0
        with pytest.raises((oxdocx.DocxError, ValueError)):
            paragraph.replace_text("run 2 of", "x", expect=3)
    else:
        item = _body_item_for(doc, EDITED)
        assert doc.replace_text_at(item, "does not exist", "x") == 0
        with pytest.raises((oxdocx.DocxError, ValueError)):
            doc.replace_text_at(item, "run 2 of", "x", expect=3)

    assert doc.to_bytes() == before
    check_runs_kept(doc, paragraph, own_runs)
    check_kept(fresh, taken, runs)


@pytest.mark.skipif(not debug_build(), reason="a debug build fails the publication on request")
@pytest.mark.parametrize("failure", ["error", "panic"])
@pytest.mark.parametrize("call", ["Paragraph.replace_text", "Document.replace_text_at"])
def test_a_text_replacement_whose_publication_fails_puts_the_paragraph_back(
    body, call, failure, monkeypatch
):
    doc = oxdocx.Document.from_bytes(body)
    paragraph = doc.paragraphs[EDITED]
    own_runs = list(paragraph.runs)
    fresh, taken, runs = handles(doc)
    before = doc.to_bytes()
    item = _body_item_for(doc, EDITED) if call == "Document.replace_text_at" else None

    monkeypatch.setenv("OXOFFICE_DEBUG_FAIL_PARAGRAPH_SPLICE", failure)
    with pytest.raises(BaseException) as raised:
        if call == "Paragraph.replace_text":
            paragraph.replace_text("run 2 of", "ROLLBACK")
        else:
            doc.replace_text_at(item, "run 2 of", "ROLLBACK")
    assert "on request" in str(raised.value)
    monkeypatch.delenv("OXOFFICE_DEBUG_FAIL_PARAGRAPH_SPLICE")
    assert doc.to_bytes() == before
    check_runs_kept(doc, paragraph, own_runs)
    check_kept(fresh, taken, runs)


# ------------------------------------------- Tracked replacements & Run.add_tab / Run.add_break


@pytest.mark.parametrize(
    "call",
    [
        "Paragraph.replace_xml",
        "Paragraph.replace_text",
        "Document.replace_text_at",
        "Run.text",
        "Run.add_tab",
        "Run.add_break",
    ],
)
def test_tracked_in_place_edits_record_revisions_and_keep_handles(body, call):
    doc = oxdocx.Document.from_bytes(body)
    paragraph = doc.paragraphs[EDITED]
    own_runs = list(paragraph.runs)
    fresh, taken, runs = handles(doc)

    with doc.track_changes("Reviewer", timestamp="2026-12-01T12:00:00Z") as session:
        if call == "Paragraph.replace_xml":
            paragraph.replace_xml(paragraph.xml.replace("run 2 of", "TRACKED 2 of"))
        elif call == "Paragraph.replace_text":
            assert paragraph.replace_text("run 2 of", "TRACKED 2 of") == 1
        elif call == "Document.replace_text_at":
            item = _body_item_for(doc, EDITED)
            assert doc.replace_text_at(item, "run 2 of", "TRACKED 2 of") == 1
        elif call == "Run.text":
            own_runs[RUN].text = "TRACKED run "
        elif call == "Run.add_tab":
            own_runs[RUN].add_tab()
        elif call == "Run.add_break":
            own_runs[RUN].add_break()

    assert len(session.revision_ids) > 0
    assert paragraph.text == doc.paragraphs[EDITED].text
    check_kept(fresh, taken, runs)
    assert texts(reopened(doc)) == texts(doc)


@pytest.mark.parametrize("call", ["Run.add_tab", "Run.add_break"])
def test_run_add_tab_and_add_break_in_place_keep_every_run_handle(body, call):
    doc = oxdocx.Document.from_bytes(body)
    paragraph, own_runs = run_handles(doc)
    fresh, taken, runs = handles(doc)
    before_text = own_runs[RUN].text

    if call == "Run.add_tab":
        own_runs[RUN].add_tab()
        assert own_runs[RUN].text == before_text + "\t"
    else:
        own_runs[RUN].add_break()
        assert own_runs[RUN].text == before_text + "\n"

    check_runs_kept(doc, paragraph, own_runs)
    check_kept(fresh, taken, runs)
    assert texts(reopened(doc)) == texts(doc)


@pytest.mark.skipif(not debug_build(), reason="a debug build fails the publication on request")
@pytest.mark.parametrize("failure", ["error", "panic"])
@pytest.mark.parametrize("call", ["Run.add_tab", "Run.add_break"])
def test_run_add_tab_and_add_break_rollback_on_publication_failure(
    body, call, failure, monkeypatch
):
    doc = oxdocx.Document.from_bytes(body)
    paragraph, own_runs = run_handles(doc)
    fresh, taken, runs = handles(doc)
    before = doc.to_bytes()
    monkeypatch.setenv("OXOFFICE_DEBUG_FAIL_PARAGRAPH_SPLICE", failure)
    with pytest.raises(BaseException) as raised:
        if call == "Run.add_tab":
            own_runs[RUN].add_tab()
        else:
            own_runs[RUN].add_break()
    assert "on request" in str(raised.value)
    monkeypatch.delenv("OXOFFICE_DEBUG_FAIL_PARAGRAPH_SPLICE")
    assert doc.to_bytes() == before
    check_runs_kept(doc, paragraph, own_runs)
    check_kept(fresh, taken, runs)


# ------------------------------------------- Document.insert_section & Document.remove_section


@pytest.mark.parametrize("where", ["end", "middle", "start"])
def test_insert_and_remove_section_in_place_keep_body_handles_and_retire_sections(body, where):
    doc = oxdocx.Document.from_bytes(body)
    fresh, taken, runs = handles(doc)
    expected_texts = {label: paragraph.text for label, paragraph in taken.items()}
    old_section = doc.section(0)
    old_count = len(doc.sections)

    insert_index = {"end": old_count, "middle": 1, "start": 0}[where]
    doc.insert_section(insert_index)
    assert len(doc.sections) == old_count + 1
    assert outcome(lambda: old_section.margin_top) == STALE
    # Structural splice keeps every body and cell paragraph handle outside the spliced block;
    # section and header handles retire with the section owners, and run handles retire with epoch.
    for label, paragraph in taken.items():
        if label == "header":
            assert outcome(lambda p=paragraph: p.text) == STALE
        else:
            assert paragraph.text == expected_texts[label], label
    assert texts(reopened(doc)) == texts(doc)

    # Now remove the inserted section (which has no header/footer refs -> in place).
    new_section = doc.section(insert_index)
    doc.remove_section(insert_index)
    assert len(doc.sections) == old_count
    assert outcome(lambda: new_section.margin_top) == STALE
    for label, paragraph in taken.items():
        if label == "header":
            assert outcome(lambda p=paragraph: p.text) == STALE
        else:
            assert paragraph.text == fresh[label]().text, label
    assert texts(reopened(doc)) == texts(doc)


@pytest.mark.skipif(not debug_build(), reason="a debug build fails the publication on request")
@pytest.mark.parametrize("failure", ["error", "panic"])
@pytest.mark.parametrize("op", ["insert", "remove"])
def test_section_change_rollback_on_block_splice_failure(body, op, failure, monkeypatch):
    doc = oxdocx.Document.from_bytes(body)
    if op == "remove":
        doc.insert_section(len(doc.sections))
    fresh, taken, runs = handles(doc)
    before = doc.to_bytes()
    before_sections = len(doc.sections)
    monkeypatch.setenv("OXOFFICE_DEBUG_FAIL_BLOCK_SPLICE", failure)
    with pytest.raises(BaseException) as raised:
        if op == "insert":
            doc.insert_section(len(doc.sections))
        else:
            doc.remove_section(len(doc.sections) - 1)
    assert "on request" in str(raised.value)
    monkeypatch.delenv("OXOFFICE_DEBUG_FAIL_BLOCK_SPLICE")
    assert len(doc.sections) == before_sections
    assert doc.to_bytes() == before
    check_kept(fresh, taken, runs)


# ------------------------------------------- Document.move_content


@pytest.mark.parametrize("direction", ["earlier", "later", "to_end"])
def test_move_content_in_place_keeps_unmoved_handles_and_matches_reopen(body, direction):
    doc = oxdocx.Document.from_bytes(body)
    moved_idx = EDITED if direction != "earlier" else 10
    target = doc.paragraphs[moved_idx]
    target_text = target.text
    survivor_idx = 0 if moved_idx != 0 else 1
    survivor = doc.paragraphs[survivor_idx]
    survivor_text = survivor.text
    survivor_run = survivor.runs[0]

    if direction == "earlier":
        doc.move_content(target, 1)
        assert doc.paragraphs[1].text == target_text
    elif direction == "later":
        doc.move_content(target, 12)
        assert target_text in [p.text for p in doc.paragraphs]
    else:
        body_story = next(s for s in doc.stories if s.kind == "body")
        doc.move_content(target, body_story)
        assert doc.paragraphs[-1].text == target_text

    assert outcome(lambda: target.text) == STALE
    assert survivor.text == survivor_text
    assert outcome(lambda: survivor_run.text) == STALE
    assert texts(reopened(doc)) == texts(doc)


def test_move_content_noop_and_refusal_leave_document_unchanged(body):
    doc = oxdocx.Document.from_bytes(body)
    paragraph = doc.paragraphs[EDITED]
    fresh, taken, runs = handles(doc)
    before = doc.to_bytes()

    # No-op: moving a paragraph to itself.
    doc.move_content(paragraph, paragraph)
    assert doc.to_bytes() == before
    assert paragraph.text == doc.paragraphs[EDITED].text
    check_kept(fresh, taken, runs)

    # Refusal: moving a section-owning paragraph is refused.
    holder = doc.paragraphs[HOLDER]
    with pytest.raises((oxdocx.DocxError, ValueError)):
        doc.move_content(holder, 0)
    assert doc.to_bytes() == before
    check_kept(fresh, taken, runs)


@pytest.mark.skipif(not debug_build(), reason="a debug build fails the publication on request")
@pytest.mark.parametrize("failure", ["error", "panic"])
def test_move_content_rollback_on_block_splice_failure(body, failure, monkeypatch):
    doc = oxdocx.Document.from_bytes(body)
    paragraph = doc.paragraphs[10]
    fresh, taken, runs = handles(doc)
    before = doc.to_bytes()
    monkeypatch.setenv("OXOFFICE_DEBUG_FAIL_BLOCK_SPLICE", failure)
    with pytest.raises(BaseException) as raised:
        doc.move_content(paragraph, 1)
    assert "on request" in str(raised.value)
    monkeypatch.delenv("OXOFFICE_DEBUG_FAIL_BLOCK_SPLICE")
    assert doc.to_bytes() == before
    assert paragraph.text == doc.paragraphs[10].text
    check_kept(fresh, taken, runs)


def test_move_content_with_control_end_moves_into_control():
    doc = oxdocx.Document()
    doc.add_paragraph("alpha")
    doc.add_paragraph("inside")
    doc.add_paragraph("tail")
    body_story = next(s for s in doc.stories if s.kind == "body")
    ctrl_loc = oxdocx.ContentLocation(body_story, "paragraph", [1])
    doc.insert_content_control(ctrl_loc, "block", "rich_text", tag="box")
    body_story = next(s for s in doc.stories if s.kind == "body")
    control_item = next(
        it for it in doc.story_items if it.story.kind == "body" and it.kind == "content_control"
    )
    end_of_control = oxdocx.ContentLocation.control_end(
        body_story, control_item.index_path[0]
    )
    doc.move_content(0, end_of_control)
    # Paragraph "alpha" moved inside the content control, NOT to the end of the body.
    assert doc.paragraphs[-1].text == "tail"
    assert texts(reopened(doc)) == texts(doc)


def test_move_content_with_wrong_kind_content_location_raises():
    doc = oxdocx.Document()
    doc.add_paragraph("first")
    doc.add_paragraph("second")
    body_story = next(s for s in doc.stories if s.kind == "body")
    wrong_kind = oxdocx.ContentLocation(body_story, "table", [0])
    before = doc.to_bytes()
    with pytest.raises((oxdocx.DocxError, ValueError)):
        doc.move_content(wrong_kind, 2)
    assert doc.to_bytes() == before


@pytest.mark.parametrize("where", ["cell", "header", "hyperlink"])
@pytest.mark.parametrize("method", ["add_tab", "add_break"])
def test_tracked_run_add_tab_and_add_break_on_fallback_routes_keep_runs_readable(where, method):
    doc = oxdocx.Document()
    if where == "cell":
        table = doc.add_table(1, 1)
        paragraph = table.cell(0, 0).paragraphs[0]
        paragraph.text = "cell text"
    elif where == "header":
        paragraph = doc.section(0).header.add_paragraph("header text")
    else:
        paragraph = doc.add_paragraph("before ")
        paragraph.add_hyperlink("https://example.com", "link")
    run = paragraph.runs[0]
    with doc.track_changes("Reviewer", timestamp="2026-12-01T12:00:00Z") as session:
        if method == "add_tab":
            run.add_tab()
        else:
            run.add_break()
    assert len(session.revision_ids) > 0
    # Reading paragraph.runs immediately after must succeed (no stale/missing physical owner).
    refreshed = (
        doc.tables[0].cell(0, 0).paragraphs[0]
        if where == "cell"
        else doc.section(0).header.paragraphs[-1]
        if where == "header"
        else doc.paragraphs[0]
    )
    assert len(refreshed.runs) >= 1
    assert texts(reopened(doc)) == texts(doc)


def test_move_content_with_table_and_remove_section_on_three_sections():
    doc = oxdocx.Document()
    doc.add_paragraph("p0")
    t = doc.add_table(1, 1)
    t.cell(0, 0).text = "cell0"
    doc.add_paragraph("p1")
    doc.move_content(t, 0)
    assert doc.tables[0].cell(0, 0).text == "cell0"
    assert texts(reopened(doc)) == texts(doc)

    # 3-section document where middle section break sits on a non-empty paragraph.
    doc.insert_section(len(doc.sections))
    doc.add_paragraph("s1")
    doc.insert_section(len(doc.sections))
    doc.add_paragraph("s2")
    assert len(doc.sections) == 3
    doc.remove_section(1)
    assert len(doc.sections) == 2
    assert texts(reopened(doc)) == texts(doc)


def test_nested_namespace_owners_do_not_poison_savable_cache_on_run_replace_xml_and_remove_section():
    import io
    import zipfile

    # Build a valid docx with two retained nested namespace owners on <w:p>.
    base = oxdocx.Document()
    base.add_paragraph("placeholder")
    buf = io.BytesIO(base.to_bytes())
    out = io.BytesIO()
    with zipfile.ZipFile(buf, "r") as zin, zipfile.ZipFile(out, "w") as zout:
        for item in zin.infolist():
            data = zin.read(item.filename)
            if item.filename == "word/document.xml":
                text = data.decode("utf-8")
                body_start = text.index("<w:body>") + len("<w:body>")
                sect_start = text.index("<w:sectPr")
                custom = (
                    '<w:p xmlns:ext="urn:test"><w:r><w:t>p0</w:t></w:r><ext:tag/></w:p>'
                    '<w:p xmlns:ext="urn:other"><w:r><w:t>p1</w:t></w:r><ext:tag/></w:p>'
                )
                data = (text[:body_start] + custom + text[sect_start:]).encode("utf-8")
            zout.writestr(item, data)

    # Fresh doc: replace_text on a nested-namespace-owner paragraph declines cleanly
    # to the staged route (preserving namespace bindings, no debug-oracle mismatch).
    doc_text = oxdocx.Document.from_bytes(out.getvalue())
    assert doc_text.paragraphs[1].replace_text("p1", "p2") == 1
    assert oxdocx.Document.from_bytes(doc_text.to_bytes()).paragraphs[1].text == "p2"

    doc = oxdocx.Document.from_bytes(out.getvalue())
    r0 = doc.paragraphs[0].runs[0]
    # Declines in-place and runs staged byte-patching, preserving both nested namespace owners.
    r0.replace_xml(r0.xml.replace("p0", "p1"))
    assert doc.paragraphs[0].text == "p1"
    saved = doc.to_bytes()
    assert oxdocx.Document.from_bytes(saved).paragraphs[0].text == "p1"

    # Also verify remove_section on a paragraph carrying a retained nested namespace owner
    # declines in-place and refuses atomically via the staged route without poisoning cache.
    buf2 = io.BytesIO(base.to_bytes())
    out2 = io.BytesIO()
    with zipfile.ZipFile(buf2, "r") as zin, zipfile.ZipFile(out2, "w") as zout:
        for item in zin.infolist():
            data = zin.read(item.filename)
            if item.filename == "word/document.xml":
                text = data.decode("utf-8")
                body_start = text.index("<w:body>") + len("<w:body>")
                sect_start = text.index("<w:sectPr")
                custom = (
                    '<w:p xmlns:ext="urn:test"><w:pPr><w:sectPr>'
                    '<w:pgSz w:w="12240" w:h="15840"/>'
                    '</w:sectPr></w:pPr><ext:tag/></w:p>'
                    '<w:p xmlns:ext="urn:other"><ext:tag/></w:p>'
                )
                data = (text[:body_start] + custom + text[sect_start:]).encode("utf-8")
            zout.writestr(item, data)
    doc2 = oxdocx.Document.from_bytes(out2.getvalue())
    assert len(doc2.sections) == 2
    before2 = doc2.to_bytes()
    with pytest.raises(oxdocx.DocxError, match="nested namespace owner"):
        doc2.remove_section(0)
    assert doc2.to_bytes() == before2
    assert len(doc2.sections) == 2




