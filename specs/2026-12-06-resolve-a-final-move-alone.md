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
(`tools/word-oracle/trailing-moves/RESULTS.md`, Word 16 for Mac driven by AppleScript) overturned it, and a third
checked this PR's shapes:

- **Unnamed moves** are not read as moves: Word lists two deletions and one insertion; 4 rows of 8 are right.
- **Shape S with two moves** is read as moves, but rejecting one puts its text back without its own mark, glued to
  the next paragraph: 2 rows of 8 are right, and worse after a table.
- **main's compare output** is read as two moves and the insertion of Yankee's mark: 6 rows of 8 are right, with
  and without a table. Rows 1 and 5 (accept one move alone, reject the rest) join Yankee with the accepted
  paragraph (`YankeeAlpha`), because rejecting the insertion of Yankee's mark removes it.
- **Word's own redline** of the same edit fails row 1 the same way: 6 rows of 8 too.
- **Word removes the body's last paragraph with the move whose range holds its mark**: rejecting Bravo's move leaves
  no empty paragraph, and the paragraph before ends the body.
- **v3 (on this PR's first compare change, which named every move at the end): a lone move or block at the end,
  named in that shape, is worse in Word.** Rejecting it keeps the order but
  leaves one `insert ¶` (the mark before the move) that AcceptAll and RejectAll both leave: 2 rows of 8 for a single
  move and for a block. A block beside a separate move, named, gives 12 of 16, only rows 1 and 5 joined: the other
  move's range still holds the last mark.

main wrote other moves to the end differently: a single move, or a block of paragraphs moved together, put its
marker on the mark before its text (shape U), so compare left it unnamed, which Word reads as a deletion and an
insertion (W6 of `tools/word-oracle/revisions-469/RESULTS.md`). With a block beside a separate move
(`[A, W, X, B, C, Y, Z]` to `[W, X, Y, Z, A, B, C]`), Alpha's mark carried two moveTo markers, and rejecting the
block alone then accepting the rest left an empty last paragraph.

## Decision

**Two moves or more at the end of the body are named, in the shape main writes for separate moves; a lone move
keeps main's shape.** The named shape is as good in Word as Word's own redline when two moves or more end the body
(v2, v3), and the shapes tried in #930 are worse. With two moves or more, the mark before the run takes a fresh
insertion or deletion, each moved paragraph but the last carries its move on its own mark, the body's last mark
stays unmarked, and the last move's range holds it (a block is one move, its range holding every paragraph of the
block). That move puts no marker on a mark it does not move, so no mark carries two markers of a kind: the block
beside a separate move no longer marks Alpha's mark twice. A lone move or block at the end is written as main writes
it, its move on the mark before it (shape U), unnamed: named, Word cannot resolve it once rejected (v3), and
oxoffice resolves main's shape as one move in every row. Main's two v2 redlines and its lone shapes are written byte
for byte as main writes them, and the v3 block beside a move byte for byte as Word was shown it.

**A moved paragraph whose mark a moved block control takes is deleted and inserted.** A block control one side alone
holds at the end of the body puts its change on the mark of the paragraph before it (spec
[2026-11-23](2026-11-23-compare-block-content-controls.md)). After a lone move, that is main's shape, which resolves
right. After two moves or more, the paragraph's own move, named, would hold a mark the control's move marks: that
paragraph is written as a deletion and an insertion instead, as Word reads an unnamed move, and no named range holds
a mark another move marks.

**Resolver rule: the body's last mark goes with a move whose range holds it.** main's resolver did not give Word's
results on that output. When a named move's range holds the mark of the body's last paragraph (the paragraph ends
inside the range) and the resolution removes that side's content (rejecting the destination, accepting the source),
the mark is resolved as removed with the move:

- the paragraph, keeping nothing, goes whole, and the paragraph before it ends the body; only a paragraph (past the
  tables and controls the same resolution removes): after a table or block control that stays, Word keeps a
  paragraph to end the body, so the mark stays, as on main;
- the move's paragraphs before it whose marks go with the move (a named move of several paragraphs) go with it;
- a chain from a mark another change removes (an empty paragraph inserted before the moves, a paragraph of
  another move, an inserted paragraph across a table the resolution removes) merges into the last paragraph, which
  keeps its mark, as before: rejecting every change must give back an original that ended with an empty paragraph,
  and the comparison checks that it does;
- when the paragraph keeps content, the last mark stays, untracked (rule A);
- only in the body: at the end of a table cell, header or note, the emptied paragraph stays, as on main (Word not
  checked; compare moves nothing inside a cell).

With it, main's two redlines give Word's 16 results, rows 1 and 5 joined as Word joins them, and Word's own redline
keeps its 8. The same rule covers the source side (a paragraph moved away from the end, accepted) and the shapes the
oracles did not check: a move beside paragraphs added at the end, separate moves after a table, a kept or added
table or block control before the destination. Each gives what Word's rules give (removed marks merge forward, the
last mark never goes unless a move takes it, a control's last mark takes the paragraph after it inside the control);
v3 then checked the single, block and block-beside-move shapes.

Accepted limits, as Word has them:

- **Accepting one move to the end alone, then rejecting the rest, joins the paragraph before the moves with the
  accepted one.** Yankee's mark ended the original body; in the edited one the moves follow it, so compare writes
  it as inserted, the body's last mark staying unmarked. Accepting that insertion too keeps the paragraphs apart.
  Only a comparison shape could avoid the join, and the ones tried are worse in Word (v3: rows 1 and 5 join in
  every file). The limitation file is narrowed to this case.
- **An inserted last paragraph after a move**, rejected while the move is accepted, leaves an empty last paragraph:
  no move holds that mark, and Word keeps the body's last mark too.
- An inserted or deleted paragraph is listed as one revision per element (its text, its mark), as everywhere in a
  story. Moves resolve whole, by any of their ids.

Not covered: a block content control moved to the end of the body keeps its move on the mark before it, unnamed,
as on main. Naming it needs the resolver rule to reach the last mark inside a control.

## Plan

One PR. Comparison: `share_trailing_move` (`comparison/move_pairs.rs`) counts the moves of the run that ends the
body and deletes and inserts the paragraph whose mark a final moved control takes; `trailing_paragraph`
(`comparison/paragraph_marks.rs`) moves no marker onto another mark when the run holds two moves or more. Resolver:
`selected_moves` (`revision/selection.rs`) records, for each selected move, the paragraphs whose mark one of
its ranges holds and which move; `last_mark_goes_with_move` and `chain_within_move` (`revision/paragraph_marks.rs`)
and the chain in `render.rs` resolve the body's last one with the move. Tests in `revisions_and_compare/moves.rs`:
one table of Word's 24 v2 results (main's two redlines and Word's own), which also checks that compare still writes
those two redlines byte for byte; one of the v3 files, byte for byte (main's bytes for the lone move and block,
oxoffice's rows; the block beside a move, Word's 16 rows); one of the shapes the oracles did not check (a move away
from the end, a table, empty paragraphs at either end with a table, a block control after one move or two), each
move resolved alone then the rest, with compare's own round trip and at most one move marker of a kind per mark; a
named move of two paragraphs; and a move ending a table cell. The oracle script and its results are kept under
`tools/word-oracle/trailing-moves/`.

## Links

- Issue #368, PR #605, PR #930 (closed), specs [2026-11-26](2026-11-26-resolving-a-removed-last-mark.md) and
  [2026-11-23](2026-11-23-compare-block-content-controls.md), Word checks
  `tools/word-oracle/revisions-469/RESULTS.md` (W6), `tools/word-oracle/trailing-moves/RESULTS.md`.
