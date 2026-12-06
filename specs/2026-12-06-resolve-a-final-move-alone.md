---
date: 2026-12-06
status: accepted
scope: docx
---

# A move at the end of a redline resolves alone to either version

## Context

Issue #368 (closed by #605) left the limitation
`docx-compare-final-move-by-id`: after compare moved paragraphs to the end of
the body, resolving only the last move by its id could leave an empty
paragraph. #605 gave paragraphs moved together one shared id. Reproduced on
main (2026-12-06), each move resolved alone, then the rest resolved both ways:

| Shape | main |
|---|---|
| block moved to the end (`ABCD` to `CDAB`) | right |
| paragraphs moved to the end from separate places | last move alone leaves an empty paragraph; accept one, reject the rest merges two paragraphs (`YA`) |
| a move beside paragraphs added at the end (either order) | accept the move, reject the rest merges (`CA`) |
| separate moves after a table | empty paragraph |
| kept table or control before a moved block, single moves | right |
| Word's named moves, range from the end of the paragraph before (shape S) | right |
| Word's unnamed moves, one id each, marker on the mark before (shape U) | right |
| Word's named moves, range starting in the moved paragraph (shape T) | wrong: the mark before falls outside the range |

The cause is in the redliner, not the resolver. For the run of owners one
side alone holds at the end of the body, compare put the last paragraph's
change on the mark before the run, and every other paragraph's change on its
own mark. Resolving a middle change alone then removed its own mark, which
merges its paragraph with the next one, and resolving the last one alone
removed the mark before the run, far from its text.

## Decision

Write the run as Word writes content typed, deleted or moved at the end of a
story: each change on the mark before its text.

- **Last segment** (the run's paragraphs after its last table or block
  control): the first paragraph's change goes on the mark of the owner before
  the run, each later one's on the mark of the run paragraph before it. The
  final mark stays untracked (rule A of
  [2026-11-26](2026-11-26-resolving-a-removed-last-mark.md)) and takes the
  properties of the side it ends. Resolving one change removes its text and
  the mark before it: only that change is done or undone.
- **Before a table or control of the run**: each paragraph carries its own
  change on its own mark, as in the middle of a story.
- **After a table or control** (of the run, or one the run's resolution
  keeps): no mark before can carry anything. The first paragraph carries its
  own change, the next one's goes on that same mark, and the last paragraph's
  final mark carries its change too, so the chain reaches the body end and
  the paragraphs go (the body ends with the table, `body_end_goes`). With
  two paragraphs there, the final mark carries the first one's change as
  well: both marks then carry the same two changes, so once either is
  resolved alone the mark that ends what is left still carries the other.
- **Two moves on one mark**: a mark holds one marker of a kind. When the two
  first paragraphs after a table are moved by different moves, the second
  takes the first's id: they become one move.
- **A final control** ending with a paragraph, right after a paragraph of the
  run, does not split the run: its mark is the run's final mark.
- Moved paragraphs that follow each other on both sides keep sharing one id
  (#605); paragraphs moved from separate places keep their own moves.
- The fresh-id fallback (a marker on a mark across a marked table) goes: the
  segments make it unneeded.

Accepted limits, inherent to this shape (whether Word's own redlines share
them is part of the oracle below):

- Paragraph properties of the run can come out of the other side in a
  partial order (accept one, reject another), as the mark that stays is not
  the paragraph's own. Text and paragraph count are right when one move is
  resolved alone and the rest either way.
- Trailing moves stay unnamed: one of their marks sits in a paragraph that
  holds none of their text, so `name_moves` cannot give them a range. Word
  may show them as an insertion and a deletion; oxoffice resolves them by id.
- After a table, two separate moves become one (see above). With three
  paragraphs or more there and an insertion or deletion beside a move, the
  first mark carries two changes and only the final mark can repeat one:
  resolving one move alone and then the rest either way is right, a longer
  mixed order can leave an empty paragraph.
- An inserted or deleted paragraph is listed as one revision per element
  (its text, its mark), as everywhere in a story: its text resolved alone by
  id leaves its mark. Moves share one id and resolve whole.

The Word oracle `tools/word-oracle/trailing-moves/oracle.py` asks how Word
writes two paragraphs moved separately to the end (shape S or T) and what
resolving each alone gives, in Word's redline and in oxoffice's. If Word
writes T, the resolver needs a follow-up; if S, the trailing moves can be
named in that shape.

## Plan

One PR: `trailing_paragraph` and `mark_run_paragraph`
(`comparison/paragraph_marks.rs`), `share_moves_on_one_mark` and `splits_run`
(`comparison/move_pairs.rs`), the run's table flags in `comparison/body.rs`.
Test: one table of shapes in `revisions_and_compare/moves.rs`, every move
accepted and rejected alone, then the rest both ways, against hand-written
documents; one test of Word's named shape. The limitation file goes.

## Links

- Issue #368, PR #605, spec
  [2026-11-26](2026-11-26-resolving-a-removed-last-mark.md),
  [2026-11-27](2026-11-27-writing-revisions-and-comments.md).
