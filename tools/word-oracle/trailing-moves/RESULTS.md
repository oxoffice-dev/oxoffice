# Word oracle for #368: paragraphs moved to the end of the body, resolved one move at a time

> Kept from PR #930 (closed: its redliner change was worse in Word) for the resolver fix that replaced it. The
> `.docx` files are not committed: `oracle.py build OUTDIR` rebuilds the v2 and v3 inputs byte for byte. Word's own
> file of v1 is written out in the test `two_moves_to_the_end_resolved_alone_then_the_rest_give_what_word_gives`,
> the v3 files in `a_lone_move_to_the_end_stays_as_main_writes_it_and_several_are_named`
> (`crates/oxoffice-docx/tests/docx/revisions_and_compare/moves.rs`).

Word 16 for Mac, driven by AppleScript (object-model calls only, no keystrokes), 2026-12-06. Each file was opened
fresh for each row and closed without saving. Paragraphs are listed in order, with moved-from text hidden: `[]` is
an empty paragraph, `[cell: Table]` the table's cell. R is the number of revisions left after the first call.

The edit: Alpha, Xray, Bravo, Yankee to Xray, Yankee, Alpha, Bravo (Alpha and Bravo moved to the end one after the
other), and the same with a one-cell table "Table" added before them. Each row resolves one move's destination
alone (`Revision.Accept` or `Revision.Reject`), then all the rest (`Revisions.AcceptAll` or `RejectAll`):

| Row | First call | Second call | Right result |
|---|---|---|---|
| 1 | accept Alpha | reject all | Xray, Bravo, Yankee, Alpha |
| 2 | accept Alpha | accept all | Xray, Yankee, Alpha, Bravo |
| 3 | reject Alpha | accept all | Alpha, Xray, Yankee, Bravo |
| 4 | reject Alpha | reject all | Alpha, Xray, Bravo, Yankee |
| 5 | accept Bravo | reject all | Alpha, Xray, Yankee, Bravo |
| 6 | accept Bravo | accept all | Xray, Yankee, Alpha, Bravo |
| 7 | reject Bravo | accept all | Xray, Bravo, Yankee, Alpha |
| 8 | reject Bravo | reject all | Alpha, Xray, Bravo, Yankee |

With the table, the accept rows hold it before the moved paragraphs that follow it.

## Read this first

- **main's compare output is as good in Word as Word's own redline: 6 rows of 8.** Rows 1 and 5 join Yankee with
  the move accepted (`YankeeAlpha`, `YankeeBravo`) because Yankee's mark is a plain insertion, which "reject all"
  removes. Word's own redline fails row 1 the same way.
- **Word removes the body's last paragraph with the move whose range holds its mark.** In main's output, Bravo's
  destination is the body's last paragraph, its mark untracked and held only by Bravo's moveTo range. Rejecting
  Bravo's move (rows 1, 7, 8, and 4 through "reject all") leaves no empty paragraph: the paragraph before ends the
  body. oxoffice left an empty last paragraph in rows 1 and 7; the resolver now does what Word does.
- **A lone move or block at the end, named (v3), leaves Word a revision it cannot resolve.** Rejecting it keeps
  the order right but one `insert ¶` (the mark before the move) survives both AcceptAll and RejectAll: 2 rows of 8.
  With two moves or more at the end (v2, and v3's `block-and-move.docx`), nothing is left over and only rows 1 and
  5 join. So compare names the moves at the end only when there are two or more; a lone one keeps main's shape.
- **The redliner shapes of PR #930 are worse in Word.** Unnamed moves (v1, part 3) are not read as moves. Named
  moves whose destination range holds the mark before their text (shape S, v2 `branch.docx`) are read as moves,
  but only rows 2 and 6 come out right. A single move in shape S is fine (W6 of
  `tools/word-oracle/revisions-469/RESULTS.md`); two in a row are not.

## Oracle v1

**Part 1, Word's own redline of the edit.** AppleScript could not make the clean shape: cutting "Alpha¶" and
pasting it at the end of the story, Word's smart paste joined Alpha onto Yankee ("Yankee Alpha", with a tracked
inserted space) and left an empty last paragraph; the outline's Move Down cannot pass the last paragraph by script.
Word puts each move's moveTo marker on the mark of the paragraph before its text (Alpha's on Yankee's), keeps named
ranges (`move247448087`, `move247448089`), and nests Alpha's destination range end inside the next paragraph. The
body ends with an empty paragraph.

**Part 2, Word resolving its own file.** The source half always goes with the destination; 5 revisions drop to 3.

| Row | After the first call | After the second call | Right |
|---|---|---|---|
| 1 | [Xray], [Yankee Alpha], [Bravo], [] | [Xray], [Bravo], [YankeeAlpha], [] | no |
| 2 | same | [Xray], [Yankee Alpha], [Bravo], [] | yes |
| 3 | [Alpha], [Xray], [Yankee Bravo], [] | same | yes |
| 4 | same | [Alpha], [Xray], [Bravo], [Yankee] | yes |
| 5 | [Xray], [Yankee Alpha], [Bravo], [] | [Alpha], [Xray], [YankeeBravo], [] | no |
| 6 | same | [Xray], [Yankee Alpha], [Bravo], [] | yes |
| 7 | [Xray], [Bravo], [Yankee Alpha], [] | same | yes |
| 8 | same | [Alpha], [Xray], [Bravo], [Yankee] | yes |

"Right" reads Word's own join of Alpha onto Yankee in part 1 as the edit. oxoffice gives these 8 results on Word's
file, before and after the resolver fix.

**Part 3, PR #930's first redline (moves unnamed, no ranges).** Word does not read the moves as moves: it lists
`delete 'Alpha¶'`, `delete 'Bravo¶'` and one `insert '¶Alpha¶Bravo'` that merges both insertions with the moveTo
mark on Yankee's paragraph. No repair prompt. Rows 1 and 5 give duplicates ([Alpha], [Xray], [Bravo], [Yankee],
[Alpha], [Bravo]), rows 3 and 7 lose both paragraphs ([Xray], [Yankee]); only rows 2, 4, 6 and 8 match.

## Oracle v2

`oracle.py` (its `INSTRUCTIONS` are the steps as run). No repair prompt on any file.

**`compared.docx`** (main's compare output, `main.docx` in the run). Word reads 5 revisions: move from 'Alpha¶',
move from 'Bravo¶', insert '¶' (Yankee's mark), move to 'Alpha¶', move to 'Bravo¶'.

| Row | After the first call | R | After the second call | Right |
|---|---|---|---|---|
| 1 | [Xray], [Yankee], [Alpha], [Bravo] | 3 | [Xray], [Bravo], [YankeeAlpha] | no |
| 2 | same | 3 | [Xray], [Yankee], [Alpha], [Bravo] | yes |
| 3 | [Alpha], [Xray], [Yankee], [Bravo] | 3 | same | yes |
| 4 | same | 3 | [Alpha], [Xray], [Bravo], [Yankee] | yes |
| 5 | [Xray], [Yankee], [Alpha], [Bravo] | 3 | [Alpha], [Xray], [YankeeBravo] | no |
| 6 | same | 3 | [Xray], [Yankee], [Alpha], [Bravo] | yes |
| 7 | [Xray], [Bravo], [Yankee], [Alpha] | 3 | same | yes |
| 8 | same | 3 | [Alpha], [Xray], [Bravo], [Yankee] | yes |

**`compared-table.docx`** (`main-table.docx` in the run). Word reads 5 revisions: move from Alpha, move from Bravo,
insert '¶Table¶¶', move to 'Alpha¶', move to 'Bravo¶'. Rows 1 and 5 join, as in `compared.docx`. Word lists one
more paragraph after the table's cell, `[cell: ]`, probably the end-of-row mark; it is not a body paragraph.

| Row | After the first call | R | After the second call | Right |
|---|---|---|---|---|
| 1 | same as when opened | 3 | [Xray], [Bravo], [YankeeAlpha] | no |
| 2 | same as when opened | 3 | [Xray], [Yankee], [cell: Table], [cell: ], [Alpha], [Bravo] | yes |
| 3 | [Alpha], [Xray], [Yankee], [cell: Table], [cell: ], [Bravo] | 3 | same | yes |
| 4 | same as row 3 | 3 | [Alpha], [Xray], [Bravo], [Yankee] | yes |
| 5 | same as when opened | 3 | [Alpha], [Xray], [YankeeBravo] | no |
| 6 | same as when opened | 3 | [Xray], [Yankee], [cell: Table], [cell: ], [Alpha], [Bravo] | yes |
| 7 | [Xray], [Bravo], [Yankee], [cell: Table], [cell: ], [Alpha] | 3 | same | yes |
| 8 | same as row 7 | 3 | [Alpha], [Xray], [Bravo], [Yankee] | yes |

**`branch.docx`** (PR #930's named moves in shape S, not rebuilt by `oracle.py`). Word reads 4 Moved revisions,
each moved-to range holding the mark before its text, but only rows 2 and 6 are right. Rejecting a move puts its
text back without its own mark, glued to the next paragraph, and leaves the borrowed mark empty: row 4 gives [],
[AlphaXray], [], [BravoYankee].

**`branch-table.docx`** (PR #930, with the table). Worse: one `insert ¶` survives AcceptAll and RejectAll in rows 1
to 4, and rows 5 and 7 give Bravo twice or lose it.

## Oracle v3

`oracle.py` (its `INSTRUCTIONS` are the steps as run), PR #932's compare output at ca21fe3d, named moves. Word for
Mac, AppleScript, no repair prompt. Word reads every move as Moved From / Moved To, and the first call resolves both
halves, so rows 5 to 8 (the call on the move's source) give rows 1 to 4. Relayed by the coordinator from the run's
log, which stays on the Mac.

| File | Edit | Right rows | What goes wrong |
|---|---|---|---|
| `single.docx` | Alpha, Xray, Yankee to Xray, Yankee, Alpha | 2 of 8 (2, 6) | rows 1, 5 join (YankeeAlpha); rows 3, 4, 7, 8 keep the order but leave one `insert ¶` (Yankee's mark) that AcceptAll and RejectAll both leave |
| `block.docx` | Alpha, Bravo, Xray, Yankee to Xray, Yankee, Alpha, Bravo | 2 of 8 (2, 6) | the same |
| `block-and-move.docx` | Alpha, Whiskey, Xray, Bravo, Charlie, Yankee, Zulu to Whiskey, Xray, Yankee, Zulu, Alpha, Bravo, Charlie | 12 of 16 | only rows 1 and 5 of each move join (ZuluAlpha, ZuluBravo) |

The leftover `insert ¶` appears when the only move, whose range holds the body's last mark, is rejected. In
`block-and-move.docx` the other move's range still holds that mark and nothing is left over. Hence the split in
compare: two moves or more at the end are named (this shape); a lone move or block keeps main's shape, its move on
the mark before it, unnamed, which Word reads as a deletion and an insertion (W6 of
`tools/word-oracle/revisions-469/RESULTS.md`) and oxoffice resolves as one move.

