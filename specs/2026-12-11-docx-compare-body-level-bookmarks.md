---
date: 2026-12-11
status: accepted
scope: docx
---

# Comparing beside a bookmark start between paragraphs

## Context

Google Docs starts the `_Toc` bookmark of each heading before the heading paragraph, as a child of `w:body`, and ends
it inside the heading (#958). `Document::compare` read such a marker as an opaque body owner:

- Two paragraphs or more inserted (or deleted) right before it: the last one took the "final paragraph" route (its
  change on the mark before it), but the paragraph before it was one of the run, already marked, so the resolution
  left an empty paragraph where the marker stood (`comparison rejection does not reproduce the original stories`).
  One paragraph compared fine.
- A section deleted or inserted with its marker: `comparison cannot delete (insert) an unmatched opaque body node`.
- The same edits inside a block content control failed the same way.
- A `_Toc` start there renamed between the versions (a rebuilt table of contents) was refused (`cannot replace
  unlike body structures`): `reconcile_body_bookmarks` paired only the `_Toc` bookmarks inside paragraphs.

## Decision

- **A marker both versions hold ends a run for the marks**, as the end of the body does: each run of paragraphs one
  side alone holds that ends at one is written as the run that ends the body (`trailing_paragraph`): the paragraph
  before the run marks its mark, each paragraph but the last carries its own change, the last keeps its mark. The end
  of the body is the last such barrier; one paragraph before a marker is written as before.
- **A marker one side alone holds goes into the paragraph of that side beside it**: a start (or an end with a
  paragraph after it) after that paragraph's properties, an end with none after it before the end of the paragraph
  before it, in a revision of its own (`w:del` or `w:ins`). The resolution that removes the paragraph removes the
  marker, the other keeps it at the paragraph's edge, which covers the same text. The postconditions read those
  bookmarks as they read the ones a whole paragraph relocates (`holds_bookmarks_once`, `bookmark_coverage`), on the
  side that keeps them.
- Both rules apply to the body walk and to the block control walk.
- **`reconcile_body_bookmarks` reads the generated starts that lead a body paragraph as that paragraph's**, before its
  own: a paired heading takes the original's `_Toc` names and ids for them too, and the markers read alike when the
  blocks are paired.
- **A marker both versions hold that ends a run with no paragraph before it** (at the start of the story, after a
  table, or after another such marker) goes, with the markers both hold right after it, at the start of the paragraph
  both hold after them, which covers the same text; the run then marks that paragraph as any other. With no such
  paragraph the run is refused.
- A marker one side alone holds with no paragraph of that side beside it (before a table), or beside a moved
  paragraph, is refused with a plain message naming the bookmark marker; so is one of a bookmark the other version
  holds inside a paragraph, and a marker paired with a different one.

## Plan

One pull request. Rust tests by behaviour: one to three paragraphs inserted or deleted before a marker, one on each
side of it; a section deleted or inserted with its marker, a heading alone, a bookmark that also ends between
paragraphs; the same edits in a block control; edits after a table and at the start of the body or of a block
control; two adjacent sections; the refusals; renamed and renumbered `_Toc` starts, with and without an edit. Each checks the text and the bookmark names after
acceptance and rejection; each fails without the fix.

## Links

- #958.
