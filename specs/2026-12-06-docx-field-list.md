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
  generated tables use: for a field inside one paragraph the run that holds it,
  `start.run_index..end.run_index` (one run: a complex field split over runs
  is one run of the model); a field inside a hyperlink, control or revision is
  the point at its owner's boundary. A field that spans paragraphs (a table of
  contents, an index) starts in its begin paragraph and ends in its end
  paragraph, and its `result` is empty: the paragraphs between are read from
  the anchor.
- **Stories**: body, table cells, headers, footers, footnotes, endnotes,
  comments and text boxes, the stories `update_fields` walks. Order: the
  stories of a part in document order, text boxes after the paragraphs of
  their part, then the other parts, then comments.
- **Numbering.** `index` counts every field in that order. The update report
  numbers the fields it evaluates in one walk: for the body (cells included)
  the two agree, which a test checks. The report leaves out some fields of
  other stories (a `PAGE` in a comment or text box is not evaluated in
  context), so there the numbers differ; `index` is the position in the listing.
- **Readers reused**: the typed paragraph fields the evaluator walks
  (`accepted_toc_runs`, `collect_preorder_fields`), and the generated tables'
  story inventory with its dynamic spans for the fields that span paragraphs.
  A positions pass was added that reads each source once, so the listing costs
  a whole-document read, not one per story.

Out of scope: editing or removing a field through a snapshot; a handle that
survives an edit (a snapshot is stale after one, as `comments` is); fields
that span paragraphs and are not generated tables (`TOC`, `INDEX`, `TOA`
only), and any field inside a comment that spans paragraphs.

## Plan

One pull request: the Rust facade, the CLI, Python with its stub and docstrings,
the scaling classification (a whole-document read), tests: field kinds across
stories and producers, the numbering against an update report, the anchor
against `comment_anchor_text`, one CLI snapshot, one Python test. The skills
recipe of #910 item 4 is a later text.

## Links

Issue #910.
