"""docx: in-place routes for `Run.add_picture (tracked)`, `Document.add_picture`,
`Document.add_chart`, `Paragraph.add_hyperlink` (+ tracked), `Paragraph.add_internal_hyperlink`,
`Document.add_heading_hyperlink`, `Document.add_hyperlink_to_story`, and `Document.remove_hyperlink`.

Covers handle retention (including keeping paragraph handles when hyperlinks are present and
shifting later body hyperlink handles), save/reopen parity, edge cases, and rollback on error and
panic via `OXOFFICE_DEBUG_FAIL_PARAGRAPH_SPLICE` / `OXOFFICE_DEBUG_FAIL_BLOCK_SPLICE`."""

import zipfile
import io

import pytest

import oxoffice.docx as oxdocx
from oxoffice.docx import CategoryChartData, Inches, XL_CHART_TYPE
from builders import noise_png

PNG = noise_png(8, 1)
PNG2 = noise_png(8, 2)


def debug_build():
    import oxoffice.docx._native as native

    return native._debug_build


def chart_data():
    data = CategoryChartData()
    data.categories = ["Q1", "Q2"]
    data.add_series("Sales", (10, 20))
    return data


def reopened(doc):
    return oxdocx.Document.from_bytes(doc.to_bytes())


def rels_xml(doc):
    with zipfile.ZipFile(io.BytesIO(doc.to_bytes())) as zf:
        return zf.read("word/_rels/document.xml.rels").decode("utf-8")


def document_xml(doc):
    with zipfile.ZipFile(io.BytesIO(doc.to_bytes())) as zf:
        return zf.read("word/document.xml").decode("utf-8")


# ---------------------------------------------------------------------------
# Run.add_picture (tracked)
# ---------------------------------------------------------------------------


def test_run_add_picture_tracked_in_place_keeps_paragraph_and_reopens():
    doc = oxdocx.Document()
    p0 = doc.add_paragraph("before")
    p1 = doc.add_paragraph("alpha ")
    p1.add_run("beta")
    p2 = doc.add_paragraph("after")
    doc = reopened(doc)
    p0, p1, p2 = doc.paragraphs[0], doc.paragraphs[1], doc.paragraphs[2]
    r0 = p1.runs[0]

    with doc.track_changes(author="Alice", timestamp="2026-10-01T12:00:00Z"):
        pic = r0.add_picture(PNG, filename="one.png", width=Inches(1), height=Inches(1))

    assert pic.width == Inches(1)
    assert p0.text == "before"
    assert p1.text == "alpha beta"
    assert p2.text == "after"
    with pytest.raises(oxdocx.StaleElementError):
        _ = r0.text
    assert len(doc.pictures()) == 1
    assert len(reopened(doc).pictures()) == 1
    assert "<w:ins " in p1.xml


# ---------------------------------------------------------------------------
# Document.add_picture
# ---------------------------------------------------------------------------


def test_document_add_picture_in_place_end_after_item_and_after_picture():
    doc = oxdocx.Document()
    doc.add_paragraph("p0")
    doc.add_paragraph("p1")
    doc = reopened(doc)
    p0, p1 = doc.paragraphs[0], doc.paragraphs[1]

    # At end (after=None)
    pic_end = doc.add_picture(PNG, filename="end.png", width=Inches(1), height=Inches(1))
    assert p0.text == "p0"
    assert p1.text == "p1"
    assert len(doc.paragraphs) == 3
    assert len(doc.pictures()) == 1
    assert pic_end.location.index_path == (2,)

    # After StoryItem (p0)
    item0 = next(item for item in doc.story_items if item.story.kind == "body")
    pic_mid = doc.add_picture(PNG2, filename="mid.png", width=Inches(2), height=Inches(1), after=item0)
    assert p0.text == "p0"
    assert p1.text == "p1"
    assert len(doc.paragraphs) == 4
    assert pic_mid.location.index_path == (1,)

    # After Picture (pic_mid): pic_mid's paragraph is item (1,) and its drawing
    # is item (2,), so the inserted picture paragraph sits at item (3,).
    pic_after = doc.add_picture(PNG, filename="after.png", width=Inches(1), height=Inches(2), after=pic_mid)
    assert pic_after.location.index_path == (3,)
    assert len(doc.paragraphs) == 5
    assert len(reopened(doc).pictures()) == 3


# ---------------------------------------------------------------------------
# Document.add_chart
# ---------------------------------------------------------------------------


def test_document_add_chart_in_place_fresh_and_reopened_with_after():
    # Fresh document (also exercises theme handling in place)
    doc = oxdocx.Document()
    p0 = doc.add_paragraph("intro")
    p1 = doc.add_paragraph("outro")
    c_end = doc.add_chart(XL_CHART_TYPE.COLUMN_CLUSTERED, chart_data(), Inches(4), Inches(3))
    assert p0.text == "intro"
    assert p1.text == "outro"
    assert len(doc.paragraphs) == 3
    assert c_end.xml.count("<c:chart ") == 1

    # Reopened document + after=p0
    doc = reopened(doc)
    p0, p1 = doc.paragraphs[0], doc.paragraphs[1]
    c_mid = doc.add_chart(XL_CHART_TYPE.COLUMN_CLUSTERED, chart_data(), Inches(3), Inches(2), after=p0)
    assert p0.text == "intro"
    assert p1.text == "outro"
    assert len(doc.paragraphs) == 4
    assert c_mid.xml.count("<c:chart ") == 1
    assert len(reopened(doc).paragraphs) == 4


# ---------------------------------------------------------------------------
# Paragraph.add_hyperlink (+ tracked) & keep_paragraph with hyperlinks
# ---------------------------------------------------------------------------


def test_paragraph_add_hyperlink_in_place_keeps_paragraph_and_shifts_later_links():
    doc = oxdocx.Document()
    doc.add_paragraph("first ")
    p_late = doc.add_paragraph("later ")
    p_late.add_hyperlink("old", "https://example.com/old")
    doc = reopened(doc)

    p0, p1 = doc.paragraphs[0], doc.paragraphs[1]
    link_later = doc.hyperlinks[0]
    assert link_later.url == "https://example.com/old"

    # First hyperlink on p0
    r1 = p0.add_hyperlink("one", "https://example.com/one", tooltip="tip1")
    assert r1.text == "one"
    assert p0.text == "first one"
    assert p1.text == "later old"
    # Later paragraph's hyperlink handle survives and updates cleanly
    assert link_later.url == "https://example.com/old"

    # Second hyperlink on p0 (p0 ALREADY holds a hyperlink -> exercises keep_paragraph on link->link)
    r2 = p0.add_hyperlink(" two", "https://example.com/two")
    assert r2.text == " two"
    assert p0.text == "first one two"
    with pytest.raises(oxdocx.StaleElementError):
        _ = r1.text

    # Plain add_run on a paragraph that holds hyperlinks
    r3 = p0.add_run(" tail")
    assert r3.text == " tail"
    assert p0.text == "first one two tail"

    # Later hyperlink handle can still be edited via set_hyperlink_url!
    doc.set_hyperlink_url(link_later, "https://example.com/updated")
    re = reopened(doc)
    assert [h.url for h in re.hyperlinks] == [
        "https://example.com/one",
        "https://example.com/two",
        "https://example.com/updated",
    ]


def test_paragraph_add_hyperlink_tracked_in_place():
    doc = oxdocx.Document()
    doc.add_paragraph("p0 ")
    doc.add_paragraph("p1")
    doc = reopened(doc)
    p0, p1 = doc.paragraphs[0], doc.paragraphs[1]

    with doc.track_changes(author="Alice", timestamp="2026-10-01T12:00:00Z"):
        r = p0.add_hyperlink("link", "https://example.com/tracked", tooltip="tip")
    assert r.text == "link"
    assert p1.text == "p1"
    assert "<w:ins " in p0.xml
    assert "HYPERLINK" in p0.xml
    re = reopened(doc)
    assert re.paragraphs[0].text == "p0 link"


# ---------------------------------------------------------------------------
# Paragraph.add_internal_hyperlink
# ---------------------------------------------------------------------------


def test_paragraph_add_internal_hyperlink_in_place_and_errors():
    doc = oxdocx.Document()
    doc.add_paragraph("source ")
    doc.add_paragraph("target")
    doc.add_bookmark(
        "bm_target",
        oxdocx.RunRange(
            start=oxdocx.RunPosition(body_index=1, run_index=0),
            end=oxdocx.RunPosition(body_index=1, run_index=1),
        ),
    )
    doc = reopened(doc)
    p0, p1 = doc.paragraphs[0], doc.paragraphs[1]

    r = p0.add_internal_hyperlink("jump", "bm_target", tooltip="go")
    assert r.text == "jump"
    assert p0.text == "source jump"
    assert p1.text == "target"
    assert reopened(doc).hyperlinks[0].anchor == "bm_target"

    # Missing bookmark raises without mutating the document
    before = doc.to_bytes()
    with pytest.raises(oxdocx.DocxError, match="missing or ambiguous"):
        p0.add_internal_hyperlink("bad", "no_such_bm")
    assert doc.to_bytes() == before


# ---------------------------------------------------------------------------
# Document.add_heading_hyperlink
# ---------------------------------------------------------------------------


def test_document_add_heading_hyperlink_in_place_new_reused_and_same_paragraph():
    doc = oxdocx.Document()
    doc.add_paragraph("see ")
    doc.add_heading("Section One", level=1)
    doc.add_paragraph("plain")
    doc = reopened(doc)
    p0, h1, p2 = doc.paragraphs[0], doc.paragraphs[1], doc.paragraphs[2]

    # New bookmark created on distinct heading paragraph
    r1 = doc.add_heading_hyperlink(p0, h1, "Section 1", tooltip="jump")
    assert r1.text == "Section 1"
    assert p0.text == "see Section 1"
    assert h1.text == "Section One"
    assert p2.text == "plain"
    assert any(bm.name == "Heading_1" for bm in doc.bookmarks)

    # Second call reuses existing Heading_1 bookmark (1-block edit)
    r2 = doc.add_heading_hyperlink(p2, h1, "again")
    assert r2.text == "again"
    assert p2.text == "plainagain"
    assert sum(1 for bm in doc.bookmarks if bm.name == "Heading_1") == 1

    # Same paragraph (source == heading)
    h2 = doc.add_heading("Self Heading", level=2)
    doc = reopened(doc)
    h2 = doc.paragraphs[-1]
    r3 = doc.add_heading_hyperlink(h2, h2, " (top)")
    assert r3.text == " (top)"
    assert h2.text == "Self Heading (top)"

    # Non-heading target raises without mutating
    before = doc.to_bytes()
    with pytest.raises(oxdocx.DocxError, match="not an outline heading"):
        doc.add_heading_hyperlink(doc.paragraphs[0], doc.paragraphs[0], "bad")
    assert doc.to_bytes() == before


# ---------------------------------------------------------------------------
# Document.add_hyperlink_to_story
# ---------------------------------------------------------------------------


def test_document_add_hyperlink_to_story_in_place():
    doc = oxdocx.Document()
    doc.add_paragraph("p0")
    doc = reopened(doc)
    p0 = doc.paragraphs[0]
    body_story = next(s for s in doc.stories if s.kind == "body")

    doc.add_hyperlink_to_story(body_story, "visit", "https://example.com/story")
    assert p0.text == "p0"
    assert len(doc.paragraphs) == 2
    assert doc.paragraphs[1].text == "visit"
    re = reopened(doc)
    assert re.hyperlinks[0].url == "https://example.com/story"


# ---------------------------------------------------------------------------
# Document.remove_hyperlink
# ---------------------------------------------------------------------------


def test_document_remove_hyperlink_in_place_prunes_unique_rel_and_keeps_later_handles():
    doc = oxdocx.Document()
    p0 = doc.add_paragraph("start ")
    p0.add_hyperlink("remove me", "https://example.com/gone")
    p1 = doc.add_paragraph("keep ")
    p1.add_hyperlink("stay", "https://example.com/stay")
    doc = reopened(doc)

    p0, p1 = doc.paragraphs[0], doc.paragraphs[1]
    h_gone, h_stay = doc.hyperlinks[0], doc.hyperlinks[1]

    doc.remove_hyperlink(h_gone)
    assert p0.text == "start remove me"
    assert p1.text == "keep stay"
    with pytest.raises(oxdocx.StaleElementError):
        doc.set_hyperlink_url(h_gone, "https://example.com/fail")
    # Later hyperlink handle survives and can still be edited
    assert h_stay.url == "https://example.com/stay"
    doc.set_hyperlink_url(h_stay, "https://example.com/stay2")
    assert "https://example.com/gone" not in rels_xml(doc)
    assert "https://example.com/stay2" in rels_xml(doc)
    re = reopened(doc)
    assert [h.url for h in re.hyperlinks] == ["https://example.com/stay2"]


# ---------------------------------------------------------------------------
# Rollback tests on debug builds (error and panic)
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("mode", ["error", "panic"])
@pytest.mark.parametrize(
    "case",
    [
        "run_add_picture_tracked",
        "doc_add_picture",
        "doc_add_chart",
        "para_add_hyperlink",
        "para_add_hyperlink_tracked",
        "para_add_internal_hyperlink",
        "doc_add_heading_hyperlink",
        "doc_add_hyperlink_to_story",
        "doc_remove_hyperlink",
    ],
)
def test_pictures_charts_hyperlinks_rollback_on_debug_splice_failure(monkeypatch, case, mode):
    if not debug_build():
        pytest.skip("debug splice fault injection is only active on debug builds")

    doc = oxdocx.Document()
    p0 = doc.add_paragraph("alpha ")
    p0.add_run("beta")
    p0.add_hyperlink("existing", "https://example.com/existing")
    doc.add_heading("Heading One", level=1)
    doc.add_paragraph("target")
    doc.add_bookmark(
        "bm_one",
        oxdocx.RunRange(
            start=oxdocx.RunPosition(body_index=2, run_index=0),
            end=oxdocx.RunPosition(body_index=2, run_index=1),
        ),
    )
    doc = reopened(doc)

    p0, h1, p2 = doc.paragraphs[0], doc.paragraphs[1], doc.paragraphs[2]
    r0 = p0.runs[0]
    link0 = doc.hyperlinks[0]
    body_story = next(s for s in doc.stories if s.kind == "body")
    before_bytes = doc.to_bytes()

    block_cases = {"doc_add_picture", "doc_add_chart", "doc_add_hyperlink_to_story"}
    env_var = "OXOFFICE_DEBUG_FAIL_BLOCK_SPLICE" if case in block_cases else "OXOFFICE_DEBUG_FAIL_PARAGRAPH_SPLICE"
    monkeypatch.setenv(env_var, mode)

    with pytest.raises(BaseException):
        if case == "run_add_picture_tracked":
            with doc.track_changes(author="Alice", timestamp="2026-10-01T12:00:00Z"):
                r0.add_picture(PNG, filename="fail.png", width=Inches(1), height=Inches(1))
        elif case == "doc_add_picture":
            doc.add_picture(PNG, filename="fail.png", width=Inches(1), height=Inches(1))
        elif case == "doc_add_chart":
            doc.add_chart(XL_CHART_TYPE.COLUMN_CLUSTERED, chart_data(), Inches(4), Inches(3))
        elif case == "para_add_hyperlink":
            p0.add_hyperlink("fail", "https://example.com/fail")
        elif case == "para_add_hyperlink_tracked":
            with doc.track_changes(author="Alice", timestamp="2026-10-01T12:00:00Z"):
                p0.add_hyperlink("fail", "https://example.com/fail")
        elif case == "para_add_internal_hyperlink":
            p0.add_internal_hyperlink("fail", "bm_one")
        elif case == "doc_add_heading_hyperlink":
            doc.add_heading_hyperlink(p0, h1, "fail")
        elif case == "doc_add_hyperlink_to_story":
            doc.add_hyperlink_to_story(body_story, "fail", "https://example.com/fail")
        elif case == "doc_remove_hyperlink":
            doc.remove_hyperlink(link0)

    monkeypatch.delenv(env_var, raising=False)
    assert doc.to_bytes() == before_bytes
    assert p0.text == "alpha betaexisting"
    assert h1.text == "Heading One"
    assert p2.text == "target"
    assert r0.text == "alpha "
    assert link0.url == "https://example.com/existing"


def test_remove_hyperlink_internal_and_multiple_links_in_same_paragraph():
    doc = oxdocx.Document()
    p0 = doc.add_paragraph("prefix ")
    p0.add_hyperlink("first", "https://example.com/first")
    p0.add_run(" mid ")
    p0.add_hyperlink("second", "https://example.com/second")
    doc.add_paragraph("dest")
    doc.add_bookmark(
        "dest_bm",
        oxdocx.RunRange(
            start=oxdocx.RunPosition(body_index=1, run_index=0),
            end=oxdocx.RunPosition(body_index=1, run_index=1),
        ),
    )
    p0.add_internal_hyperlink("jump", "dest_bm")
    doc = reopened(doc)

    p0 = doc.paragraphs[0]
    links = doc.hyperlinks
    assert len(links) == 3
    # Remove internal hyperlink first (no relationship to prune)
    doc.remove_hyperlink(links[2])
    assert p0.text == "prefix first mid secondjump"
    assert len(doc.hyperlinks) == 2
    # Remove first external hyperlink, keeping second
    doc.remove_hyperlink(doc.hyperlinks[0])
    assert "https://example.com/first" not in rels_xml(doc)
    assert "https://example.com/second" in rels_xml(doc)
    assert [h.url for h in reopened(doc).hyperlinks] == ["https://example.com/second"]


def test_paragraph_add_hyperlink_localizes_hyperlink_style_untracked_and_tracked():
    doc = oxdocx.Document()
    doc.add_paragraph("hello ")
    doc.add_paragraph("tracked ")
    raw = doc.to_bytes()
    # Rewrite styles.xml to use a localized styleId for the built-in "Hyperlink" style
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(raw)) as zin, zipfile.ZipFile(out, "w") as zout:
        for info in zin.infolist():
            data = zin.read(info.filename)
            if info.filename == "word/styles.xml":
                text = data.decode("utf-8")
                if 'w:val="Hyperlink"' not in text:
                    localized = (
                        '<w:style w:type="character" w:styleId="LienHypertexte">'
                        '<w:name w:val="Hyperlink"/>'
                        "</w:style>"
                    )
                    text = text.replace("</w:styles>", localized + "</w:styles>")
                else:
                    text = text.replace('w:styleId="Hyperlink"', 'w:styleId="LienHypertexte"')
                data = text.encode("utf-8")
            zout.writestr(info, data)
    doc = oxdocx.Document.from_bytes(out.getvalue())
    p0, p1 = doc.paragraphs[0], doc.paragraphs[1]
    p0.add_hyperlink("site", "https://example.com/fr")
    assert 'w:val="LienHypertexte"' in document_xml(doc)
    with doc.track_changes(author="Alice", timestamp="2026-10-01T12:00:00Z"):
        p1.add_hyperlink("tracked-site", "https://example.com/fr-tracked")
    re = reopened(doc)
    assert re.paragraphs[0].text == "hello site"
    assert re.paragraphs[1].text == "tracked tracked-site"


def test_add_chart_refusal_under_tracked_changes_leaves_document_unchanged():
    doc = oxdocx.Document()
    doc.add_paragraph("intro")
    doc = reopened(doc)
    before = doc.to_bytes()
    with doc.track_changes(author="Alice", timestamp="2026-10-01T12:00:00Z"):
        with pytest.raises(Exception):
            doc.add_chart(XL_CHART_TYPE.COLUMN_CLUSTERED, chart_data(), Inches(4), Inches(3))
    assert doc.to_bytes() == before

