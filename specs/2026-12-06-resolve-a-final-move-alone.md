---
date: 2026-12-06
status: accepted
scope: docx
---

# A move at the end of a redline resolves alone as Word resolves it

## Context

Issue #368 (closed by #605) left the limitation `docx-compare-final-move-by-id`: after compare moved paragraphs to
the end of the body from separate places, resolving only the last move by its id could leave an empty paragraph.
Reproduced on main (2026-12-06) with Alpha, Xray, Bravo, Yankee compared with Xray, Yankee, Alpha, Bravo: accepting
Alpha's move alone and rejecting the rest, or rejecting Bravo's alone and accepting the rest, ended the body with an
empty paragraph.

In that redline, Yankee's mark is a plain insertion, Alpha's destination carries its move on its own mark, and
Bravo's destination is the body's last paragraph: its mark carries nothing (a story's last mark is never marked,
rule A of [2026-11-26](2026-11-26-resolving-a-removed-last-mark.md)) and only Bravo's moveTo range holds it.
Rejecting Bravo's move removed its text and kept that mark, so an empty paragraph stayed.

PR #930 first tried to fix this in the redliner: each trailing change on the mark before its text, as Word writes
one, then every move named with its destination range holding that mark (shape S). Two Word oracles
(`tools/word-oracle/trailing-moves/RESULTS.md`, Word 16 for Mac driven by AppleScript) overturned it:

- **Unnamed moves** are not read as moves: Word lists two deletions and one insertion; 4 rows of 8 are right.
- **Shape S with two moves** is read as moves, but rejecting one puts its text back without its own mark, glued to
  the next paragraph: 2 rows of 8 are right, and worse after a table.
- **main's compare output** is read as two moves and the insertion of Yankee's mark: 6 rows of 8 are right, with
  and without a table. Rows 1 and 5 (accept one move alone, reject the rest) join Yankee with the accepted
  paragraph (`YankeeAlpha`), because rejecting the insertion of Yankee's mark removes it.
- **Word's own redline** of the same edit fails row 1 the same way: 6 rows of 8 too.
- **Word removes the body's last paragraph with the move whose range holds its mark**: rejecting Bravo's move leaves
  no empty paragraph, and the paragraph before ends the body.

main wrote other moves to the end differently: a single move, or a block of paragraphs moved together, put its
marker on the mark before its text (shape U), so compare left it unnamed, which Word reads as a deletion and an
insertion (W6 of `tools/word-oracle/revisions-469/RESULTS.md`). With a block beside a separate move
(`[A, W, X, B, C, Y, Z]` to `[W, X, Y, Z, A, B, C]`), Alpha's mark carried two moveTo markers, and rejecting the
block alone then accepting the rest left an empty last paragraph.

## Decision

**Every move compare writes at the end of the body is named, in the shape main writes for separate moves.** That
shape is as good in Word as Word's own redline, and the shapes tried in #930 are worse. So a single move or a block
moved to the end is written as separate moves are: the mark before its text takes a fresh insertion or deletion,
each moved paragraph but the last carries its move on its own mark, the body's last mark stays unmarked, and the
last move's range holds it (a block is one move, its range holding every paragraph of the block). A move puts no
marker on a mark it does not move, so no mark carries two markers of a kind. Shape U is gone for paragraphs; the
two redlines of the oracle (separate moves, with and without a table) are written byte for byte as main wrote them.
The single and block shapes have not been shown to Word: they follow the oracle's shape, and the resolver gives
Word's rules on them.

**Resolver rule: the body's last mark goes with a move whose range holds it.** main's resolver did not give Word's
results on that output. When a named move's range holds the mark of the body's last paragraph (the paragraph ends
inside the range) and the resolution removes that side's content (rejecting the destination, accepting the source),
the mark is resolved as removed with the move:

- the paragraph, keeping nothing, goes whole, and the owner before it ends the body, as after a table that stays
  (`body_end_goes`); a table or block control before it may end the body, as it already may;
- the move's paragraphs before it whose marks go with the move (a named move of several paragraphs) go with it;
- a chain from a mark another change removes (an empty paragraph inserted before the moves, a paragraph of
  another move) merges into the last paragraph, which keeps its mark, as before: rejecting every change must give
  back an original that ended with an empty paragraph, and the comparison checks that it does;
- when the paragraph keeps content, the last mark stays, untracked (rule A);
- only in the body, and only when an owner comes before the paragraph.

With it, main's two redlines give Word's 16 results, rows 1 and 5 joined as Word joins them, and Word's own redline
keeps its 8. The same rule covers the source side (a paragraph moved away from the end, accepted) and the shapes the
oracles did not check: a move beside paragraphs added at the end, separate moves after a table, a kept or added
table or block control before the destination. Each gives what Word's rules give (removed marks merge forward, the
last mark never goes unless a move takes it, a control's last mark takes the paragraph after it inside the control);
none needed a third oracle.

Accepted limits, as Word has them:

- **Accepting one move to the end alone, then rejecting the rest, joins the paragraph before the moves with the
  accepted one.** Yankee's mark ended the original body; in the edited one the moves follow it, so compare writes
  it as inserted, the body's last mark staying unmarked. Accepting that insertion too keeps the paragraphs apart.
  Only a comparison shape could avoid the join, and the ones tried are worse in Word. A single move or a block
  moved to the end now joins the same way. The limitation file is narrowed to this case.
- **An inserted last paragraph after a move**, rejected while the move is accepted, leaves an empty last paragraph:
  no move holds that mark, and Word keeps the body's last mark too.
- An inserted or deleted paragraph is listed as one revision per element (its text, its mark), as everywhere in a
  story. Moves resolve whole, by any of their ids.

Not covered: a block content control moved to the end of the body still puts its move on the mark before it, so
compare leaves that move unnamed. Naming it needs the resolver rule to reach the last mark inside a control.

## Plan

One PR. Comparison: `trailing_paragraph` (`comparison/paragraph_marks.rs`) no longer moves a marker onto the mark
before the run, and `share_trailing_move` (`comparison/move_pairs.rs`) keeps a block one named move. Resolver:
`selected_moves` (`revision/selection.rs`) records, for each selected move, the paragraphs whose mark one of
its ranges holds and which move; `last_mark_goes_with_move` and `chain_within_move` (`revision/paragraph_marks.rs`)
and the chain in `render.rs` resolve the body's last one with the move. Tests in `revisions_and_compare/moves.rs`:
one table of Word's 24 results (main's two redlines and Word's own), which also checks that compare still writes
those two redlines byte for byte; one of the shapes the oracles did not check (a single move, a block beside a
separate move, a table, an empty paragraph, a move away from the end), each move resolved alone then the rest both
ways, with compare's own round trip and at most one move marker of a kind per mark; and a named move of two
paragraphs. The oracle script and its results are kept under `tools/word-oracle/trailing-moves/`.

## Links

- Issue #368, PR #605, PR #930 (closed), specs [2026-11-26](2026-11-26-resolving-a-removed-last-mark.md) and
  [2026-11-23](2026-11-23-compare-block-content-controls.md), Word checks
  `tools/word-oracle/revisions-469/RESULTS.md` (W6), `tools/word-oracle/trailing-moves/RESULTS.md`.
