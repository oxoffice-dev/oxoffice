---
date: 2026-12-11
status: accepted
scope: docx, render
---

# docx render: contextual spacing, HTML auto spacing, the top of page 1

## Context

Issue #965 items 5, 6 and 9: the PDF puts paragraphs where Word does not.
The benchmark's 1 000 Word files: `w:contextualSpacing` is on 468 of them (it
sits on Word's List Paragraph style), `w:beforeAutospacing` /
`w:afterAutospacing` on 181. The layout crate read neither (the parser
already did), and dropped the space before the first paragraph of page 1.

## Decision

All of it is in the layout crate, in the places that already price the gap
between two paragraphs.

- **Contextual spacing** (ECMA-376 `w:contextualSpacing`): the paragraph that
  sets it loses the space on the side that faces a neighbour of the same
  style (`w:pStyle`, the default style when absent). A neighbour that does
  not set it keeps its own space on that side. The gap is then the larger of
  the two remaining spaces (or their sum under
  `w:doNotUseHTMLParagraphAutoSpacing`, as before). One function prices it
  (`ParagraphBlock::gap_above`); the body, text boxes, headers and footers,
  table cells and the keep-with-next chain use it.
- **HTML auto spacing**: a side with `w:beforeAutospacing` /
  `w:afterAutospacing` on is 14 pt, whatever `w:before` / `w:after` say.
  With `w:doNotUseHTMLParagraphAutoSpacing` the written value is kept.
  The first paragraph of a story (document, header or footer, table cell)
  takes no auto space before, the last none after: Word's HTML margins do
  not reach past the edge of their container. Observed on the benchmark: a
  14 pt shift of the first line of a document, and a header that grew by
  7.5 pt, both disappear with the rule.
- **Top of page 1**: the space before the first paragraph of the document is
  kept (Word prints `before="480"` 24 pt below the margin). Every later
  page keeps dropping it, after a soft break and after a hard page break
  alike in compatibility mode 15 (seen on three benchmark files).
- The direct and numbering-level layers now merge the three properties
  (`before_autospacing`, `after_autospacing`, `contextual_spacing`), which
  only the style layer did.

Not done here:
- Text boxes: they use the gap function, but the story-edge rule is moot
  there, since a text box already drops the space before its first
  paragraph, whatever it is, and the space after its last one moves nothing.
- A table cell: the edge rule applies to a paragraph that is the first or
  last block of the cell. A paragraph beside a nested table keeps its auto
  space, as nothing shows Word treating a table as the edge of the cell.
- Auto spacing between items of one list: no Word evidence either way, so
  the plain 14 pt gap applies.
- Note paragraphs (footnotes, endnotes) ignore paragraph spacing
  altogether.
- The first page of a later section that starts a page keeps the old rule
  (dropped); no Word evidence either way.

## Plan

One pull request. Tests: `tests/docx/paragraph_spacing.rs` (the gaps, the
page tops). Checked against the benchmark's Word PDFs: line positions of the
442 clean files before and after.

## Links

Issue #965.
