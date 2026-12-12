---
date: 2026-12-12
status: accepted
scope: docx, render
---

# Columns across continuous section breaks, balanced as Word does

## Context

A continuous section break that changes the number of columns started a new
page (#965, left item 1). Word keeps the page: the new section starts below
the one before, whose columns it first balances. Word's own prints of the
bench corpus show it (`neurotic_docx_bench`, Word for Mac):

| file | breaks that change columns | Word | before |
| --- | --- | --- | --- |
| `1811a17455` | 1 → 2 → 1 | 1 page | 3 pages |
| `812f9a84da` | 9, between 1 and 2 columns | 3 pages | 10 pages |
| `476ab12079` | 1 → 2 → 1 | 8 pages | 10 pages |
| `e4a3a561ca` | 1 → 2 | 3 pages | 4 pages |
| `732ab791e2` | 1 → 2, and new margins | 2 pages | 2 pages, text on the wrong page |

What the prints show, line by line:

- The two columns before the break hold the same lines as in Word, the first
  column the longer when they cannot be equal (`1811a17455`: 21 and 19
  lines; `812f9a84da`: 3 and 3, 4 and 3).
- The new section starts below the longer column.
- The empty paragraph that holds such a break takes no room: with it, the
  section after starts one empty line (25 pt) lower than Word, and a column
  of three items gets a fourth, empty, line that moves an item to the first
  column.
- A break that changes the margins together with the columns keeps the page
  too (`732ab791e2`).

ECMA-376 Part 1, 17.6.22 (`w:type`): a continuous section starts on the same
page. The compatibility setting `w:noColumnBalance` (17.15.3) turns the
balancing of a section that a continuous break ends off; by default Word
balances. Word does not balance the last section of the document, nor before
a break that starts a new page.

## Decision

- **One group per page run.** Continuous sections with the same page size
  and direction share the pager (before, only margin changes in single-column
  sections did).
- **Bands.** A continuous break where either side has columns opens a band
  on the same page: the new section's column tracks start below the longest
  column of the band before (`band_top`), and a column that fills goes on in
  the next track of the band at `band_top`, then on a new page. A single
  column section with other margins gets one track at its own margins. A
  break between single-column sections keeps what #997 does (the text moves
  to its section's margins as indents).
- **Balancing** (when the section before has columns and
  `noColumnBalance` is off): the pager lays the band out again from where it
  starts on this page, with a lower bottom for its columns, and keeps the
  lowest bottom at which the band still ends on this page. The bottom is
  found by bisection between the height its text takes spread evenly and the
  height of its longest column now, to half a point, twelve tries at most.
  Laying out again needs the pager as it was where the band starts on this
  page: the pass keeps a copy of the pager at each block start of a section a
  later break may balance (sections with columns only), without the records
  of the finished pages, which only ever grow.
- **The empty paragraph that holds such a break** takes no room, with its
  space before and after.
- Column rules (`w:sep`) of a closed band stop at its bottom.

Deliberately not done:

- A break between single-column sections that only changes the margins
  keeps its paragraph's room: no Word print measures it yet.
- Line numbering and vertical alignment of a page with several bands keep
  their single-band rules.
- Balancing in documents with columns that use `w:noColumnBalance`: the band
  ends below its longest column, unbalanced, as Word does.

## Plan

One pull request (Refs #965):

1. The `no_column_balance` setting reaches the page geometry.
2. Grouping, bands and balancing in the pager (`paginator/columns.rs`).
3. Tests: table rows in the docx `sections_and_headers` module, each a body
   built for the case, checking the page count and where the text lands
   (balanced columns, the band below, `noColumnBalance`, three columns, a
   band that spans pages, new margins with the columns).
4. The render baselines of the corpus files with such breaks move
   (`newsletter`, `paper`, `manual`, `toc` of several producers).

## Links

- #965, comment "State after the bench fix run", item 1.
- #997 (continuous sections that change the margins).
