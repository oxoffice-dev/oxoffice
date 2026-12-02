"""docx: in-place routes for the 6 block inserts (`Document.insert_content`,
`Document.clone_content`, `Document.import_fragment`, `Document.insert_document`,
`Document.insert_html`, `Document.insert_bibliography`) and the 6 structural
content controls (`Document.insert_content_control`,
`Document.remove_content_control`, `Document.unwrap_content_control`,
`Document.move_content_control`, `Document.clone_content_control`,
`Document.repeat_content_control`).

Covers handle retention/retirement, save/reopen parity, refusals and staged
fallbacks, and rollback on error and panic via `OXOFFICE_DEBUG_FAIL_BLOCK_SPLICE`."""

import pytest

import oxoffice.docx as oxdocx
from builders import noise_png

PNG = noise_png(8, 1)


def debug_build():
    import oxoffice.docx._native as native

    return native._debug_build


def reopened(doc):
    return oxdocx.Document.from_bytes(doc.to_bytes())


def body_story(doc):
    return next(s for s in doc.stories if s.kind == "body")


def block_control_location(doc, tag):
    needle = f'w:val="{tag}"'.encode()
    for item in doc.story_items:
        if item.story.kind == "body" and item.kind == "content_control":
            if needle in item.xml:
                return oxdocx.ContentLocation(item.story, item.kind, item.index_path)
    raise AssertionError(f"no direct body content control with tag {tag!r}")


def controls_by_tag(doc, tag):
    return [c for c in doc.content_controls() if c.tag == tag]


def paragraph_location(doc, text):
    for item in doc.story_items:
        if item.story.kind == "body" and item.kind == "paragraph" and item.text == text:
            return oxdocx.ContentLocation(item.story, item.kind, item.index_path)
    raise AssertionError(f"no direct body paragraph with text {text!r}")


def make_repeating_section_doc(tag="items"):
    doc = oxdocx.Document()
    doc.add_paragraph("before")
    doc.add_paragraph("after")
    doc = reopened(doc)
    after_loc = paragraph_location(doc, "after")
    doc.insert_content_control(after_loc, "block", "rich_text", tag=tag)
    ctrl_loc = block_control_location(doc, tag)
    doc.set_content_control_type(
        ctrl_loc,
        oxdocx.ContentControlTypePayload.repeating_section(),
    )
    return doc


# ---------------------------------------------------------------------------
# 6 block insertions
# ---------------------------------------------------------------------------


def test_insert_content_in_place_keeps_handles_and_reopens():
    src = oxdocx.Document()
    src.add_paragraph("inserted")
    fragment = src.pop_content(0)

    doc = oxdocx.Document()
    doc.add_paragraph("p0")
    doc.add_paragraph("p1")
    doc = reopened(doc)
    p0, p1 = doc.paragraphs[0], doc.paragraphs[1]

    doc.insert_content(1, fragment)
    assert p0.text == "p0"
    assert p1.text == "p1"
    assert [p.text for p in doc.paragraphs] == ["p0", "inserted", "p1"]

    # Inserting the same fragment again at the end freshens identities cleanly
    doc.insert_content(body_story(doc), fragment)
    assert p0.text == "p0"
    assert p1.text == "p1"
    assert [p.text for p in doc.paragraphs] == ["p0", "inserted", "p1", "inserted"]
    assert [p.text for p in reopened(doc).paragraphs] == ["p0", "inserted", "p1", "inserted"]


def test_clone_content_in_place_keeps_handles_and_reopens():
    doc = oxdocx.Document()
    doc.add_paragraph("first")
    doc.add_paragraph("second")
    doc.add_paragraph("third")
    doc = reopened(doc)
    p0, p1, p2 = doc.paragraphs[0], doc.paragraphs[1], doc.paragraphs[2]

    doc.clone_content(p0, p2)
    assert p0.text == "first"
    assert p1.text == "second"
    assert p2.text == "third"
    assert [p.text for p in doc.paragraphs] == ["first", "second", "first", "third"]
    assert [p.text for p in reopened(doc).paragraphs] == ["first", "second", "first", "third"]


def test_import_fragment_in_place_styles_lists_images_and_links():
    src = oxdocx.Document()
    src.add_heading("Frag Heading", level=2)
    p = src.add_paragraph("with link ")
    p.add_hyperlink("click", "https://example.com/frag")
    src.add_picture(PNG, filename="frag.png")
    src = reopened(src)
    s_body = body_story(src)
    first_loc = next(
        oxdocx.ContentLocation(it.story, it.kind, it.index_path)
        for it in src.story_items
        if it.story.kind == "body"
    )
    frag = oxdocx.DocumentFragment.from_range(src, first_loc, oxdocx.ContentLocation.end(s_body))

    doc = oxdocx.Document()
    doc.add_paragraph("before")
    doc.add_paragraph("after")
    doc = reopened(doc)
    p0, p1 = doc.paragraphs[0], doc.paragraphs[1]

    doc.import_fragment(1, frag)
    assert p0.text == "before"
    assert p1.text == "after"
    texts = [p.text for p in doc.paragraphs]
    assert texts[0] == "before"
    assert texts[1] == "Frag Heading"
    assert "with link click" in texts[2]
    assert texts[-1] == "after"
    assert len(doc.pictures()) == 1

    again = reopened(doc)
    assert [p.text for p in again.paragraphs] == texts
    assert len(again.pictures()) == 1


def test_import_fragment_with_footnote_falls_back_to_staged_cleanly():
    src = oxdocx.Document()
    p = src.add_paragraph("body with note")
    src.add_footnote(p, "a footnote")
    src = reopened(src)
    s_body = body_story(src)
    first_loc = next(
        oxdocx.ContentLocation(it.story, it.kind, it.index_path)
        for it in src.story_items
        if it.story.kind == "body"
    )
    frag = oxdocx.DocumentFragment.from_range(src, first_loc, oxdocx.ContentLocation.end(s_body))

    doc = oxdocx.Document()
    doc.add_paragraph("start")
    doc = reopened(doc)
    doc.import_fragment(1, frag)
    assert sum(1 for s in doc.stories if s.kind == "footnote") == 1
    assert sum(1 for s in reopened(doc).stories if s.kind == "footnote") == 1


def test_insert_document_in_place_at_boundaries_and_empty_source():
    other = oxdocx.Document()
    other.add_paragraph("from other 1")
    other.add_paragraph("from other 2")

    doc = oxdocx.Document()
    doc.add_paragraph("a")
    doc.add_paragraph("b")
    doc = reopened(doc)
    pa, pb = doc.paragraphs[0], doc.paragraphs[1]

    doc.insert_document(other, at=1)
    assert pa.text == "a"
    assert pb.text == "b"
    assert [p.text for p in doc.paragraphs] == ["a", "from other 1", "from other 2", "b"]

    empty = oxdocx.Document()
    doc.insert_document(empty, at=0)
    assert [p.text for p in doc.paragraphs] == ["a", "from other 1", "from other 2", "b"]

    with pytest.raises((ValueError, IndexError, oxdocx.DocxError)):
        doc.insert_document(other, at=99)

    assert [p.text for p in reopened(doc).paragraphs] == [
        "a",
        "from other 1",
        "from other 2",
        "b",
    ]


def test_insert_html_in_place_with_lists_links_and_images():
    doc = oxdocx.Document()
    doc.add_paragraph("intro")
    doc.add_paragraph("outro")
    doc = reopened(doc)
    p0, p1 = doc.paragraphs[0], doc.paragraphs[1]

    diagnostics = doc.insert_html(
        '<p>Hello <b>world</b> <a href="https://example.com">link</a></p>'
        '<ul><li>one</li><li>two</li></ul>'
        '<p><img src="img1"/></p>',
        after=p0,
        images=[("img1", PNG, "pic.png")],
    )
    assert isinstance(diagnostics, tuple)
    assert p0.text == "intro"
    assert p1.text == "outro"
    texts = [p.text for p in doc.paragraphs]
    assert texts[0] == "intro"
    assert texts[1] == "Hello world link"
    assert texts[2] == "one"
    assert texts[3] == "two"
    assert texts[-1] == "outro"
    assert len(doc.pictures()) == 1
    assert [p.text for p in reopened(doc).paragraphs] == texts


def test_insert_bibliography_in_place_fresh_and_existing_store():
    doc = oxdocx.Document()
    doc.add_paragraph("body")
    doc.add_paragraph("tail")
    doc = reopened(doc)
    p0, p1 = doc.paragraphs[0], doc.paragraphs[1]

    doc.insert_bibliography(1, "apa6")
    assert p0.text == "body"
    assert p1.text == "tail"
    assert len(doc.paragraphs) == 3
    assert doc.bibliography_style().style_key == "APA"

    # Second bibliography updates style metadata on existing collection
    doc.insert_bibliography(body_story(doc), "ieee")
    assert p0.text == "body"
    assert p1.text == "tail"
    assert len(doc.paragraphs) == 4
    assert doc.bibliography_style().style_key == "IEEE"

    again = reopened(doc)
    assert len(again.paragraphs) == 4
    assert again.bibliography_style().style_key == "IEEE"


# ---------------------------------------------------------------------------
# 6 structural content controls
# ---------------------------------------------------------------------------


def test_insert_and_remove_content_control_in_place():
    doc = oxdocx.Document()
    doc.add_paragraph("p0")
    doc.add_paragraph("p1")
    doc = reopened(doc)
    p0, p1 = doc.paragraphs[0], doc.paragraphs[1]

    loc_p1 = paragraph_location(doc, "p1")
    doc.insert_content_control(
        loc_p1,
        "block",
        "rich_text",
        tag="box",
        alias="Box",
        lock="unlocked",
        appearance="tags",
        placeholder=False,
    )
    assert p0.text == "p0"
    assert p1.text == "p1"
    controls = controls_by_tag(doc, "box")
    assert len(controls) == 1
    assert controls[0].alias == "Box"

    ctrl_loc = block_control_location(doc, "box")
    doc.remove_content_control(ctrl_loc)
    assert p0.text == "p0"
    assert p1.text == "p1"
    assert controls_by_tag(doc, "box") == []
    assert [p.text for p in reopened(doc).paragraphs] == ["p0", "p1"]


def test_unwrap_content_control_in_place_keeps_surrounding_handles():
    doc = oxdocx.Document()
    doc.add_paragraph("before")
    doc.add_paragraph("after")
    doc = reopened(doc)

    doc.insert_content_control(paragraph_location(doc, "after"), "block", "rich_text", tag="wrap")
    doc.set_content_control_value_by_tag("wrap", "inside")
    p_before, p_after = doc.paragraphs[0], doc.paragraphs[-1]

    ctrl_loc = block_control_location(doc, "wrap")
    doc.unwrap_content_control(ctrl_loc)

    assert p_before.text == "before"
    assert p_after.text == "after"
    assert controls_by_tag(doc, "wrap") == []
    assert [p.text for p in doc.paragraphs] == ["before", "inside", "after"]
    assert [p.text for p in reopened(doc).paragraphs] == ["before", "inside", "after"]


def test_move_content_control_in_place_earlier_later_and_noop():
    doc = oxdocx.Document()
    doc.add_paragraph("p0")
    doc.add_paragraph("p1")
    doc.add_paragraph("p2")
    doc = reopened(doc)

    doc.insert_content_control(paragraph_location(doc, "p1"), "block", "rich_text", tag="mov")
    doc.set_content_control_value_by_tag("mov", "moved")
    p0, p1, p2 = doc.paragraphs[0], doc.paragraphs[2], doc.paragraphs[3]

    # Move later (to end)
    doc.move_content_control(
        block_control_location(doc, "mov"),
        oxdocx.ContentLocation.end(body_story(doc)),
    )
    assert p0.text == "p0"
    assert p1.text == "p1"
    assert p2.text == "p2"
    assert [p.text for p in doc.paragraphs] == ["p0", "p1", "p2", "moved"]

    # Move earlier (before p0)
    doc.move_content_control(
        block_control_location(doc, "mov"),
        paragraph_location(doc, "p0"),
    )
    assert [p.text for p in doc.paragraphs] == ["moved", "p0", "p1", "p2"]

    # No-op move (to itself)
    ctrl_loc = block_control_location(doc, "mov")
    doc.move_content_control(ctrl_loc, ctrl_loc)
    assert [p.text for p in reopened(doc).paragraphs] == ["moved", "p0", "p1", "p2"]


def test_clone_content_control_in_place_assigns_fresh_id():
    doc = oxdocx.Document()
    doc.add_paragraph("p0")
    doc.add_paragraph("p1")
    doc = reopened(doc)

    doc.insert_content_control(paragraph_location(doc, "p1"), "block", "rich_text", tag="cln")
    doc.set_content_control_value_by_tag("cln", "cloned")
    p0, p1 = doc.paragraphs[0], doc.paragraphs[-1]
    orig_id = controls_by_tag(doc, "cln")[0].id

    doc.clone_content_control(
        block_control_location(doc, "cln"),
        oxdocx.ContentLocation.end(body_story(doc)),
    )
    assert p0.text == "p0"
    assert p1.text == "p1"
    controls = controls_by_tag(doc, "cln")
    assert len(controls) == 2
    assert controls[0].id == orig_id
    assert controls[1].id != orig_id
    assert [p.text for p in reopened(doc).paragraphs] == ["p0", "cloned", "p1", "cloned"]


def test_repeat_content_control_in_place_and_refusal():
    doc = make_repeating_section_doc("rep")
    p_before, p_after = doc.paragraphs[0], doc.paragraphs[-1]

    ctrl_loc = block_control_location(doc, "rep")
    before_count = len(doc.content_controls())
    doc.repeat_content_control(ctrl_loc)
    assert p_before.text == "before"
    assert p_after.text == "after"

    # A second consecutive repeat must also stay in place without invalidating handles
    doc.repeat_content_control(block_control_location(doc, "rep"))
    assert p_before.text == "before"
    assert p_after.text == "after"
    assert len(doc.content_controls()) == before_count + 2
    ids = [c.id for c in doc.content_controls()]
    assert len(ids) == len(set(ids))
    assert len(reopened(doc).content_controls()) == before_count + 2

    # Non-repeating control refuses and leaves document unchanged
    doc.insert_content_control(paragraph_location(doc, "after"), "block", "rich_text", tag="plain")
    snapshot = doc.to_bytes()
    with pytest.raises((ValueError, oxdocx.DocxError)):
        doc.repeat_content_control(block_control_location(doc, "plain"))
    assert doc.to_bytes() == snapshot


# ---------------------------------------------------------------------------
# Rollback on error and panic (OXOFFICE_DEBUG_FAIL_BLOCK_SPLICE)
# ---------------------------------------------------------------------------


@pytest.mark.parametrize("mode", ["error", "panic"])
@pytest.mark.parametrize(
    "op",
    [
        "insert_content",
        "clone_content",
        "import_fragment",
        "insert_document",
        "insert_html",
        "insert_bibliography",
        "insert_content_control",
        "remove_content_control",
        "unwrap_content_control",
        "move_content_control",
        "clone_content_control",
        "repeat_content_control",
    ],
)
def test_block_splices_and_controls_rollback_on_injected_failure(monkeypatch, mode, op):
    if not debug_build():
        pytest.skip("debug-only failure injection")

    if op == "repeat_content_control":
        doc = make_repeating_section_doc("ctrl")
    else:
        doc = oxdocx.Document()
        doc.add_paragraph("p0")
        doc.add_paragraph("p1")
        doc = reopened(doc)
        if op in {
            "remove_content_control",
            "unwrap_content_control",
            "move_content_control",
            "clone_content_control",
        }:
            doc.insert_content_control(
                paragraph_location(doc, "p1"), "block", "rich_text", tag="ctrl"
            )
            doc.set_content_control_value_by_tag("ctrl", "inside")

    p0 = doc.paragraphs[0]
    p_last = doc.paragraphs[-1]
    before_bytes = doc.to_bytes()
    before_texts = [p.text for p in doc.paragraphs]

    # Prepare external payloads before arming fault injection (including lists,
    # links, and images so EditUnit::Numbering / Styles / Parts / PreservedPartName
    # rollback paths are exercised under error and panic).
    src_doc = oxdocx.Document()
    src_doc.add_paragraph("ext")
    content_frag = src_doc.pop_content(0)

    frag_doc = oxdocx.Document()
    frag_doc.add_heading("Frag Heading", 1)
    frag_doc.add_bullet_list_item("frag item")
    frag_doc.add_paragraph().add_hyperlink("https://example.com/frag", "link")
    frag_doc = reopened(frag_doc)
    f_body = body_story(frag_doc)
    f_first = next(
        oxdocx.ContentLocation(it.story, it.kind, it.index_path)
        for it in frag_doc.story_items
        if it.story.kind == "body"
    )
    doc_frag = oxdocx.DocumentFragment.from_range(
        frag_doc, f_first, oxdocx.ContentLocation.end(f_body)
    )

    other_doc = oxdocx.Document()
    other_doc.add_heading("Other Heading", 1)
    other_doc.add_bullet_list_item("other item")
    other_doc.add_paragraph().add_hyperlink("https://example.com/other", "other link")

    dest_end = oxdocx.ContentLocation.end(body_story(doc))
    ctrl_loc = block_control_location(doc, "ctrl") if op in {
        "remove_content_control",
        "unwrap_content_control",
        "move_content_control",
        "clone_content_control",
        "repeat_content_control",
    } else None

    monkeypatch.setenv("OXOFFICE_DEBUG_FAIL_BLOCK_SPLICE", mode)
    with pytest.raises(BaseException):
        if op == "insert_content":
            doc.insert_content(1, content_frag)
        elif op == "clone_content":
            doc.clone_content(p0, p_last)
        elif op == "import_fragment":
            doc.import_fragment(1, doc_frag)
        elif op == "insert_document":
            doc.insert_document(other_doc, at=1)
        elif op == "insert_html":
            doc.insert_html(
                '<ul><li>boom</li></ul><p><a href="https://example.com">x</a><img src="pic.png"/></p>',
                after=p0,
                images={"pic.png": PNG},
            )
        elif op == "insert_bibliography":
            doc.insert_bibliography(1, "apa6")
        elif op == "insert_content_control":
            doc.insert_content_control(dest_end, "block", "rich_text", tag="new")
        elif op == "remove_content_control":
            doc.remove_content_control(ctrl_loc)
        elif op == "unwrap_content_control":
            doc.unwrap_content_control(ctrl_loc)
        elif op == "move_content_control":
            doc.move_content_control(ctrl_loc, dest_end)
        elif op == "clone_content_control":
            doc.clone_content_control(ctrl_loc, dest_end)
        elif op == "repeat_content_control":
            doc.repeat_content_control(ctrl_loc)

    monkeypatch.delenv("OXOFFICE_DEBUG_FAIL_BLOCK_SPLICE", raising=False)
    assert [p.text for p in doc.paragraphs] == before_texts
    assert p0.text == before_texts[0]
    assert p_last.text == before_texts[-1]
    assert doc.to_bytes() == before_bytes


def test_insert_html_links_to_existing_document_bookmark():
    doc = oxdocx.Document()
    doc.add_paragraph("Target section")
    doc.add_paragraph("After")
    doc.add_bookmark(
        "existing_target",
        oxdocx.RunRange(
            start=oxdocx.RunPosition(body_index=0, run_index=0),
            end=oxdocx.RunPosition(body_index=0, run_index=1),
        ),
    )
    doc = reopened(doc)
    p0, p1 = doc.paragraphs[0], doc.paragraphs[1]

    doc.insert_html('<p><a href="#existing_target">Jump</a></p>', after=p0)
    assert p0.text == "Target section"
    assert p1.text == "After"
    saved = reopened(doc)
    assert [p.text for p in saved.paragraphs] == ["Target section", "Jump", "After"]
    links = saved.hyperlinks
    assert len(links) == 1
    assert links[0].anchor == "existing_target"
    assert links[0].text == "Jump"


def test_insert_content_control_after_insert_content_has_unique_ids():
    src = oxdocx.Document()
    src.add_paragraph("inside")
    src = reopened(src)
    src.insert_content_control(paragraph_location(src, "inside"), "block", "rich_text", tag="pasted")
    frag = src.pop_content(block_control_location(src, "pasted"))

    doc = oxdocx.Document()
    doc.add_paragraph("p0")
    doc = reopened(doc)
    p0 = doc.paragraphs[0]
    doc.insert_content(1, frag)
    doc.insert_content_control(
        oxdocx.ContentLocation.end(body_story(doc)),
        "block",
        "rich_text",
        tag="fresh",
    )
    assert p0.text == "p0"
    controls = reopened(doc).content_controls()
    ids = [c.id for c in controls]
    assert len(ids) == 2
    assert len(set(ids)) == 2

