"""docx: Document.fields lists every field with the paragraph that holds it."""
import oxoffice.docx as oxdocx


def test_a_field_leads_to_the_paragraph_that_holds_it():
    doc = oxdocx.Document()
    doc.add_paragraph("Intro")
    doc.add_paragraph("see ").add_run("").add_field("REF intro", "Intro")
    doc.add_paragraph("page ").add_run("").add_field("PAGE", "1")

    fields = doc.fields

    assert [(f.instruction, f.result, f.kind, f.story_kind) for f in fields] == [
        ("REF intro", "Intro", "simple", "body"),
        ("PAGE", "1", "simple", "body"),
    ]
    # The anchor starts in the paragraph that holds the field, the one an edit takes.
    assert [f.anchor.start.item.text for f in fields] == ["see Intro", "page 1"]
    assert {f.anchor.start.item.kind for f in fields} == {"paragraph"}
    assert all(f.anchor.start.run_index < f.anchor.end.run_index for f in fields)
    assert not any(f.spans_paragraphs for f in fields)
    # The number is the one an update report gives the same field.
    report = doc.update_all_fields()
    assert [(f.index, f.instruction) for f in fields] == [
        (e.field_index, e.instruction) for e in report.evaluations
    ]
