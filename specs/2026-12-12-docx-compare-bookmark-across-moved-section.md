---
date: 2026-12-12
status: accepted
scope: docx
---

# docx compare: a bookmark across a moved section, unrelated comment ids, a second `w:pPr`

## Context

The bench run left three items in #961.

1. **A bookmark carried by a moved section.** A section deleted (or
   inserted) just before a heading that is replaced whole: the heading's
   bookmark, which both versions hold, is written once, its start in the
   inserted heading and its end in the deleted one (see
   `place_shared_bookmarks`). That needs the two paragraphs to be
   neighbours, the insertion first. `pair_gaps_by_kind` pairs the entries
   of a gap by kind alone, in order: the inserted heading paired with the
   first deleted paragraph of the section, and the deleted heading stayed
   alone, after the whole section. The bookmark then covered the section,
   and the self-check refused the pair. Bench pairs: file_8 -> file_9,
   e57ad -> 24ad1aa6e5, 97c3dd2e86 -> 9f5481078e (with `--accept-existing`).
2. **Unrelated comments whose ids overlap.** `reconcile_comment_ids` gave a
   comment of the edited file its own id unless an earlier comment of the
   edited file took it. A removed comment of the original stays in the
   redline under its id, so a new comment numbered the same, by another
   author, held the same id twice. The help already says "a changed author,
   date or paragraph id makes it another comment, which keeps its own id
   unless the original uses it": the code did not.
3. **A paragraph with two `w:pPr`** (#968: the reader keeps the first as the
   properties and the second as written). Inserted, deleted or replaced
   whole, the paragraph wrapped the second `w:pPr` in `w:ins` or `w:del`,
   and acceptance dropped it; a resolution that removed a paragraph mark
   also dropped the second `w:pPr` of the paragraph whose mark stays. The
   debug-only identifier panic itself no longer happens on main; debug and
   release both refused one direction plainly (self-check).

Tracing d07303cf0c -> cbce9c63be found three more writings a second producer
uses that the self-check read as changes: a bookmark start closed with
` />`, a `w:rFonts` written with its own `xmlns:w` declaration (the
comparison writes paragraph-mark properties that way), and namespace
declarations on an `mc:AlternateContent` kept in a header. The first two are
fixed here; the third is left in #961.

## Decision

- **Pair by bookmark first.** In a gap of the alignment, a paragraph on
  each side that holds the same shared bookmark (same id and name in both
  inputs, after the bookmark ids are reconciled) pairs first, the rest by
  kind as before, in order. A shared bookmark names a place of the document
  (a heading), so it is the stronger evidence. Gaps with no such pair keep
  the old pairing, byte for byte. Body, table cells and block controls use
  it alike.
- **Comment identity.** A comment of the edited file that the original
  holds under the same id with the same attributes (author, date, initials),
  or with the same paragraph ids (a producer keeps them on a paragraph it
  edits and gives them to no other), is that comment edited: it keeps its id
  and its text is compared, as before. Any other comment the original does not hold
  takes a fresh id where the original, or an earlier comment of the edited
  file, uses its own.
- **A second `w:pPr` belongs to the paragraph mark.** Whole-paragraph
  emitters write it right after the paragraph's properties, never inside a
  revision mark; a replaced last paragraph refuses a second `w:pPr` that
  differs between the inputs (no producer writes that). A resolution that
  removes paragraph marks keeps every `w:pPr` of the paragraph whose mark
  stays and drops those of the marks that go.
- **Writings that are no change.** An empty raw paragraph child (a bookmark
  or permission marker) compares by its canonical XML; a `w:rFonts`
  declaration of the main namespace is no extra attribute.
- Not done: the header `mc:AlternateContent` declarations (another cause,
  left in #961).

ECMA-376 records no tracked change for a bookmark (17.13.6); Word's
behaviour on a heading replaced after a deleted section is checked by the
probe script `handoff/run-upstream/cmp/probe_bookmark_moved_section.py`
(run on the Mac with Word).

## Plan

One pull request, tests as rows: a heading replaced after a section deleted
or inserted before it (both directions), an unrelated comment numbered as a
removed one and an edited comment under its id, and four writings compared
both ways at every granularity (marker ` />`, two `w:pPr` inserted and
replaced, a mark gaining fonts). Each fails on main. Bench: the 16 pairs of
#961 item 8 and 3 of the 4 bookmark pairs compare.

## Follow-up: the two pairs left

Two more causes kept two bookmark pairs from comparing. Both are fixed for their class:

- **A paragraph holding a comment range, a bookmark or a link** is compared whole at run granularity.
  That route kept the original paragraph properties as written, so a change of its `w:pPr` or of its mark's run properties (an `eastAsia` hint) was neither tracked nor refused.
  It now writes them like the other two routes do (`pPrChange`, mark `rPrChange`), with or without a change of its text.
- **An unmodelled run child under roots that declare other namespaces.**
  The writer declared the whole edited scope on each child of a changed run; it now declares only the bindings the child references and its destination lacks.

All 4 bookmark pairs and the 16 pairs of item 8 compare.

## Links

- #961 (items 1-3 of "State after the bench fix run"), #968.
