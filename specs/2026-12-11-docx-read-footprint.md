---
date: 2026-12-11
status: accepted
scope: docx, perf
---

# docx: what a read costs in memory, and the budget that bounds it

## Context

Issue #962 (items 3 and 4) measured 10 to 20 KB of memory per element read.
On hostile files the reader exhausted memory and aborted instead of refusing:

| File | Shape | 0.18.1 |
| --- | --- | --- |
| E1 | 175,000 `<w:p/>` (1 MB of XML) | `text` 1.7 GB |
| E2 | 1.4 million `<w:p/>` (8 MB) | abort |
| E5 | 2 million `<w:p/>` (12 MB) | abort |
| S7 | a table of 100,000 rows | save 6 GB |
| S9 | 1 million comment references in one paragraph | abort at 6.8 GB |

A heap profile (dhat) of an open shows where it goes:

- three copies of each body block: the model, the opening copy that later
  tells what an edit changed, and the copy the block scan keeps as its
  writer-proved child;
- large structs held inline whether the element has them or not: a paragraph
  was 2,424 bytes (its `pPr` inline), a run's content 2,048 (a drawing
  inline), a table 1,408 (its `tblPr`);
- a per-block scan of 736 bytes, half of it caches that most blocks never
  fill.

## Decision

Both a lighter model and a budget, the budget as the safety net.

1. **Box what is often absent.** `CT_P.properties`, `CT_R.properties`,
   `CT_Tbl.properties`, the inline and anchor of `CT_Drawing`, and the
   field variant of a run's content are boxed. A paragraph is now 224 bytes,
   a run 104, a run's content 40. The four proof caches of a body block scan
   are boxed too (736 to about 360 bytes). The change is mechanical: no
   behaviour moves.
2. **A read budget for the whole package,** counted on the bytes of every
   XML part before any model is built (`document/read_budget.rs`): the
   parts together hold at most 1,000,000 Word paragraphs, tables, rows and
   cells (`w:p`, `w:tbl`, `w:tr`, `w:tc`) and 4,000,000 XML elements. Past
   it the open is refused with a message that names the limit and the part
   where it was passed. One total, not a budget per part: nine headers just
   under a per-part budget still took 4 GB. The worst case under the budget
   (empty paragraphs, about 3.3 KB each once read) stays near 3.3 GB; the
   largest real document seen (a 3.7 MB redline) holds 161,000 elements.

Not done:

- **No copy-on-write of the opening copy.** Sharing it with the model would
  save a third, but the first edit would then pay an O(document) clone,
  against the rule that an edit costs its element.
- **Cells and rows are not boxed further.** `CT_TcPr` is present in almost
  every cell Word writes, so boxing it saves nothing.
- The namespace scopes cloned per offset by `story_namespace_scopes_at` stay;
  they are transient (about 2.6 KB per paragraph during `text`) and linear.

## Outcome

Heap at the end of an open (dhat), before and after:

| File | Before | After |
| --- | --- | --- |
| E1 cut to 20,000 paragraphs | 155 MB | 22 MB |
| S7 cut to 5,000 rows | 110 MB | 46 MB |
| S9 cut to 20,000 references | 174 MB | 15 MB |

Release CLI on the full files, under an 8 GB address cap: see the pull
request for the time and peak memory of `text` and open plus save.

## Links

- Issue #962, items 3 and 4.
- Item 1 of the same issue: #970.
