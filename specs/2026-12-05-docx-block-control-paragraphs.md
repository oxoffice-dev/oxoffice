---
date: 2026-12-05
status: accepted
scope: docx, layout, cli, python, perf
---

# Paragraphs inside a block content control read flat and have a page

## Context

A table of contents, as Word and Google Docs write it, is a block content
control: one direct body item holding one paragraph per entry. On a Google
Docs file of 335 paragraphs (a body of 1.09 MB) the 42 entries took 129 ms
each for `Paragraph.xml`, against 0.2 ms for the others, and none of them had
a page: the layout spoke in direct body indexes only, so `layout()` gave the
pages of the whole control, `find_content_index` refused an entry, and the
CLI listed every body item to find one page number (#909, #908 item 3).

`Paragraph.xml` of a paragraph that is no direct body block went to the
story route: the whole main story source (the body serialized and scanned),
then the paragraph at its offset. The cost grew with the body. The same held
for `Run.xml` of such a paragraph, `Table.xml` and `Cell.xml` of a table in a
control, and `Paragraph.xml` / `Run.xml` of any body cell paragraph (a direct
table too).

## Decision

### Reads

A paragraph or table of a block content control reads from its direct body
control cut down to the controls on its route and the block itself
(`CT_Sdt::with_only_child`, which keeps the properties, attributes, prefixes
and other root children of each control): the standalone part of that shell
is scanned, the block span taken and closed as a direct body block is. The
cost is that of the block, at any depth. A paragraph or run of a body cell
reads from its table alone (direct, or cut down the same way when a control
holds it), as `Cell.xml` of a direct table already did. The bytes are those
of the story route up to the `w14` declaration, which the direct reads decide
from the root and the block (the same rule as direct body blocks); debug
builds compare both routes.

The block is found by identity in the model (one pointer walk of the body,
no serialization).

### Location and story items

The location of a paragraph inside a block control stays the one the story
model already gives (`paragraph_story_location`, `story_paragraphs`): the
body story, path `[c, k]`, `c` the story item of its innermost control,
`k` its ordinal among that control's paragraphs. `story_items` is unchanged:
it lists the control as one item, whose text holds its paragraphs; listing
the paragraphs too would count their text twice for every consumer that sums
or searches items.

### Pages

The layout records, next to the fragments of each direct body item, one
fragment per page for each paragraph and table of a block control. The
paginator keys a block by its body index and its ordinal among the layout
items of that body item (0 for the item itself), so nothing grows on the hot
path but one small integer per block. The restart cache keeps the item's
fragments only: a body that holds a block control is never a restart record. The layout names a block by its model path: the body
index, then the `w:sdtContent` child index in each control down to it
(`WordLayoutResult::item_layout_fragments`), the same indexes as the
`path` segments of `docx text --json`.

- Rust: `Document::paragraph_pages(layout, i)` and `table_pages(layout, i)`
  give a `BlockPages` (the direct body index that holds the block, and its
  fragments with physical and displayed page and extent). A direct body
  block has the fragments of its body item.
- Python: `Document.page_of(paragraph_or_table)` returns `LayoutFragment`s,
  `body_index` being the direct body item that holds it; the font options
  are those of `layout()`.
- A paragraph of a block control whose mark is deleted or moved away joins
  the next paragraph of that control in the accepted view, as a body
  paragraph joins the next body paragraph: one with no accepted content takes
  no room in the layout or the render, and has no fragment. The last
  paragraph of a control keeps its mark, as the body's last one does.
- CLI: `docx layout --find TEXT` lists only the paragraphs and tables whose
  text contains `TEXT` (a table by its cells), direct or in a block control
  at any depth; `--body-index N` lists body item N and, for a control, the
  blocks it holds; `--path I,J` with it names one block inside the control by
  its content indexes. Each entry carries `body_index`, `path`, `kind`,
  `text` and `fragments`; without a filter the output is unchanged. An
  empty `TEXT` is refused.
- Outline: `Document::outline` (`docx text --outline`, Python `outline`)
  gives a heading inside a block control the page of its own paragraph,
  where it gave none ([text parts](2026-12-05-docx-text-parts.md)).
- `Document::pages_holding` (`render --around`, Python `pages_holding`):
  for a text, a block control gives the pages of the paragraphs and tables
  inside it that hold the text, not every page it spans; a body index still
  gives every page of the control.

Not done: a paragraph of a table cell has no page of its own (rows are laid
out as a whole and cells keep no block fragments). `page_of` refuses it and
names its table by body index and path, as `docx layout --body-index N
--path I,J` does (`Document::table_path`), whose pages it gives.

## Plan

One pull request: reads, layout fragments, facade, CLI, Python, with the
reads in the scaling tests (`READS_TIMED`), a Rust test comparing every new
read with the story route, one placing the paragraphs and the table of a
control on their pages (also after an edit that lays out again), one where
an accepted deletion leaves a paragraph of a control no room, a CLI test
on the Google Docs table of contents of the corpus, and a Python test.

## Links

- #909 (items 1 and 2), #908 (item 3)
- [An edit of one cell paragraph costs that paragraph](2026-12-03-docx-cell-paragraph-edit.md)
