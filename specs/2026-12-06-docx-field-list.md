---
date: 2026-12-06
status: accepted
scope: docx, cli, python
---

# docx: list the fields of a document with their place

## Context

Issue #910 item 4: an agent needs to go from a bookmark, a comment or a field
to its paragraph and back. Bookmarks have `Bookmark.range`, comments
`Comment.anchor` (a `StoryRunRange` whose `start.item` is the paragraph), but
fields have no listing: the CLI has `docx fields update`, Python only legacy
form fields and the `FieldEvaluation` of an update report (index,
instruction, cached result, no place). Agents read the XML.

## Decision

- **Read only, three layers.** `Document::fields() -> Result<Vec<FieldSnapshot>>`,
  `oxoffice docx fields list FILE [--json]`, `Document.fields` (a property,
  like `comments` and `bookmarks`, returning frozen `Field` snapshots).
  Editing a field stays with the existing calls.
- **One snapshot per field**, nested ones included, in document order: `index`,
  `instruction` (trimmed, as `FieldEvaluation.instruction`), `result` (the
  stored result text), `kind` (simple: `w:fldSimple`; complex: `w:fldChar`),
  `story` (the kind of the story that holds the begin), `anchor`,
  `spans_paragraphs`, `dirty`, `locked` (as written, else none).
- **Anchor** is a `StoryRunRange`, the type of `Comment.anchor`, from the
  field's begin to its end, in the paragraph locations and run boundaries the
  generated tables use. For a field inside one paragraph: the run that holds
  it, `start.run_index..end.run_index` (a complex field split over runs is
  one run of the model). A field inside a hyperlink, content control or
  revision: the whole owner, from its start to just after it, so a comment
  moved onto the anchor wraps the owner. A field that spans paragraphs starts
  in its begin run and ends after the run that holds its end marker.
- **Result.** The text between `separate` and `end`; for a field that spans
  paragraphs, the paragraphs joined with `"\n"`. A field with no separator has
  an empty result.
- **Spanning fields of any name.** One walk of the `fldChar` begin, separate and
  end markers across the paragraphs of each story (nested fields included,
  comments and text boxes too) lists every complex field that spans
  paragraphs (`IF`, `REF`, `BIBLIOGRAPHY`, `TOC`, `INDEX`, `TOA`, ...). The
  fields inside one paragraph come from the typed walk; the walk adds only
  those the typed walk cannot see (inside a field left open over paragraphs).
  No field is listed twice.
- **Stories**: body, table cells, headers, footers, footnotes, endnotes,
  comments and text boxes, the stories `update_fields` walks. Order: the
  stories of a part in document order, text boxes after the paragraphs of
  their part, then the other parts, then comments.
- **Numbering.** `index` is the position of the field in this listing, in
  document order. It is NOT the `field_index` of an update report: the report
  numbers the fields it evaluates (a table of contents is none of them, and
  some fields of notes, text boxes and comments are left out), so the two
  differ, `word/toc.docx` for one. Match by place and instruction.
- **Readers reused**: the typed paragraph fields the evaluator walks
  (`accepted_toc_runs`, `collect_preorder_fields`), and the generated tables'
  story inventory with its dynamic spans, read for every field name, for the
  fields that span paragraphs.
  A positions pass was added that reads each source once, so the listing costs
  a whole-document read, not one per story.

Out of scope: editing or removing a field through a snapshot; a handle that
survives an edit (a snapshot is stale after one, as `comments` is); the
cached result of a field that is no longer valid (it is read as stored).

## Plan

One pull request: the Rust facade, the CLI, Python with its stub and docstrings,
the scaling classification (a whole-document read), tests: field kinds across
stories and producers, the multi-paragraph fields of any name and the numbering, the anchor
against `comment_anchor_text`, one CLI snapshot, one Python test. The skills
recipe of #910 item 4 is a later text.

## Links

Issue #910.
