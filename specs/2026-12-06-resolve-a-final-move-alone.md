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

The cause is in the redliner, not the resolver. For the run of owners one
side alone holds at the end of the body, compare put the last paragraph's
change on the mark before the run, and every other paragraph's change on its
own mark. Resolving a middle change alone then removed its own mark, which
merges its paragraph with the next one, and resolving the last one alone
removed the mark before the run, far from its text.

Word oracle (Word 16 for Mac, AppleScript, `tools/word-oracle/trailing-moves/`):

- A first version of this fix wrote the trailing moves unnamed (no
  ranges). Word read them as two deletions and one insertion that merged
  both moves with the moveTo mark before them: no move could be resolved
  alone, and two rows of eight gave duplicated or lost paragraphs.
- Word itself, moving Alpha then Bravo to the end, puts each move's moveTo
  marker on the mark before its text (Alpha's on Yankee's) and keeps named
  ranges, a destination range holding the mark that carries its move. Its
  smart paste joined Alpha to Yankee, so Word's own clean shape is still
  unknown. Word's file, resolved in oxoffice, gives Word's eight results.
- Word check W6 (#469): a move whose destination range starts in the
  paragraph before, after its text, so that it holds the mark carrying the
  move, is read as one move (moved from, moved to).

## Decision

Write the run as Word writes content typed, deleted or moved at the end of a
story: each change on the mark before its text, and every move named.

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
  two paragraphs there and an insertion or deletion first, the final mark
  carries that change as well: both marks then carry the same two changes,
  so once either is resolved alone the mark that ends what is left still
  carries the other. A first move stays off the final mark, where its range
  would hold the other paragraph's text.
- **Two moves on one mark**: a mark holds one marker of a kind, and a Word
  move is one range on each side. When the two first paragraphs after a
  table are moved by different moves, the second is written as a deletion
  and an insertion; the two are not merged into one move.
- **A final control** ending with a paragraph, right after a paragraph of the
  run, does not split the run: its mark is the run's final mark.
- Moved paragraphs that follow each other on both sides keep sharing one
  move (#605); paragraphs moved from separate places keep their own moves.
- **Every move is named** (`name_moves`), with a range on each side, the two
  named alike, every element with an id of its own. A range holds the move's
  wrappers and the marks that carry it, and nothing of another move: it
  starts after the properties of its first paragraph, or, when its first
  mark is the one before its text, at the end of that paragraph (shape S,
  W6); it ends at body level after its last block, or inside that block's
  paragraph when that paragraph's mark carries no part of the move.

Accepted limits, inherent to this shape:

- Paragraph properties of the run can come out of the other side in a
  partial order (accept one, reject another), as the mark that stays is not
  the paragraph's own. Text and paragraph count are right when one move is
  resolved alone and the rest either way.
- After a table, the second of two moves becomes a deletion and an
  insertion. With three paragraphs or more there and an insertion or
  deletion beside a move, the first mark carries two changes and the final
  mark cannot repeat both: resolving one move alone and then the rest either
  way is right, a longer mixed order can leave an empty paragraph.
- An inserted or deleted paragraph is listed as one revision per element
  (its text, its mark), as everywhere in a story: its text resolved alone by
  id leaves its mark. Moves are resolved whole, by any of their ids.

Oracle v2, `tools/word-oracle/trailing-moves/oracle.py`, writes this
shape and main's for the same edit, with and without a table before the
moves, and asks Word whether each move reads as a move and what resolving
each alone gives.

## Plan

One PR: `trailing_paragraph` and `mark_run_paragraph`
(`comparison/paragraph_marks.rs`), `unpair_moves_on_one_mark`, `splits_run`
and the range placement of `name_moves` (`comparison/move_pairs.rs`), the
run's table flags in `comparison/body.rs`. Tests in
`revisions_and_compare/moves.rs`: one table of shapes, every move named
(ranges holding only their move) and accepted and rejected alone, then the
rest both ways, against hand-written documents; Word's file with Word's
results. The limitation file goes.

## Links

- Issue #368, PR #605, PR #930, spec
  [2026-11-26](2026-11-26-resolving-a-removed-last-mark.md),
  [2026-11-27](2026-11-27-writing-revisions-and-comments.md), Word checks
  `tools/word-oracle/revisions-469/RESULTS.md` (W6, W7).
