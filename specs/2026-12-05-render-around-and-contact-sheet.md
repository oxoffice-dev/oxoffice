---
date: 2026-12-05
status: accepted
scope: docx, pptx, cli, python
---

# render: the pages around a text, the pages that changed, a contact sheet

## Context

Issue #908 (items 4 and 6). On a document of 56 pages an agent checks an edit
by reading page images, one page per image, after computing which page holds
the text (a `layout --json` of 131,114 characters) or by rendering them all.
About 180 page or slide images were read in 21 sessions.

## Decision

Three ways to choose the pages `render` draws, one extra output, one lookup.

- **One lookup**: `Document::pages_holding(&WordLayoutResult, PageTarget)`,
  `PageTarget::{BodyIndex(n), Text { text, ignore_case }}`, returns the body
  indexes that hold the target and the one-based physical pages of their
  layout fragments, ascending and once. It takes the layout the render draws
  (the CLI's font switches), so the pages are the rendered ones. A text is
  found as `select_text(grep)` does (a table by all its cells). A block
  content control gives every page it spans, which is more than the pages of
  one paragraph inside it: when the page lookup of paragraphs in block
  controls lands (#909), this function is the one place that switches to it.
- **`docx render --around TEXT [-i]`, `--body-index N`**: render those
  pages. A text found nowhere is an error (a body index past the body too),
  not an empty render. Every match counts; `--max-pages N` (default 6) draws
  the first N as separate images and says so (`capped_to` in JSON). Exclusive
  with `--page`, `--pages` and each other.
- **`--changed-from OTHER` (docx and pptx)**: render the pages (slides) that
  differ from another version. Comparison: page `k` against page `k`, each
  drawn at one pixel a point and compared byte for byte
  (`oxoffice_pdf::changed_pages`, format-neutral, pages drawn on a few
  threads). Why pixels: a text and a formatting change alike (bold, colour,
  size, a picture) move pixels, with no per-format list of what counts as a
  change; a display-list comparison would have to ignore result-local ids
  (source node ids shift when a paragraph is added before, font ids when a
  font appears), a list that grows with the layout. The price is one raster
  of each page of both versions (threads included), small beside laying both
  documents out: on 54 pages, 1.0 s in all against 0.44 s for one page. A change that
  moves the text of the following pages marks them too: they do differ. A
  different page count is compared by position: pages past the other's end
  are changed, pages the new version lost show in `from_page_count` and a
  note. The same `--max-pages` (pptx `--max-slides`) cap applies. No change
  draws nothing, prints "No page differs" and exits 0.
- **`--contact-sheet` (docx and pptx)**: one PNG, `<name>_contact.png`, of
  the selected pages (all by default; `--pages`, `--around` and
  `--changed-from` choose) as thumbnails with their one-based number drawn
  under each (built-in digit bitmaps: no font, the same on every machine),
  a one-pixel frame on a grey ground. `--dpi` is the most the thumbnails use
  (default 150: the cap decides); `--columns N` (default: the number, up to
  12, that makes the thumbnails largest); `--max-size PX` (default 1600, both
  sides, about what an image reader keeps); thumbnails shrink to fit, and a
  selection that would leave them under 15 pixels is refused: select fewer
  pages. All thumbnails share one scale. PNG only. The pptx sheet lays out
  every slide so that labels are slide numbers. `--max-pages` does not apply
  (one image).
- **JSON**: `selection` next to `outputs`: `mode` (`around`, `body-index`,
  `changed-from`), the pages (`pages`, `body_indexes` or `changed`,
  `from_page_count`) and `capped_to`. A contact sheet output carries `width`,
  `height` and `columns`.
- **Rust**: `Document::pages_holding`, `changed_pages(&other)`,
  `contact_sheet(pages, ContactSheetOptions)`; `Presentation::changed_slides`,
  `contact_sheet`; the shared `oxoffice_pdf::{changed_pages,
  render_contact_sheet}`. **Python** (zero-based, the argument of
  `render_pages(pages=)` / `render_slides(slides=)`; bundled fonts only):
  `doc.pages_holding(text=None, *, body_index=None, ignore_case=False)`,
  `doc.changed_pages(other)`, `doc.contact_sheet(pages=None, *, dpi, columns,
  max_size)`, `prs.changed_slides(other)`, `prs.contact_sheet(...)`.

Not done: `--around` for pptx (a slide is already the unit), a page lookup per
paragraph inside a block control (#909), a perceptual or tolerance comparison
(a sub-pixel shift counts as a change), xlsx.

## Plan

One pull request: the shared functions in `oxoffice-pdf/src/sheet.rs`, the
docx facade (`document/page_lookup.rs`), the pptx facade, the CLI arguments
kept in one extra struct per command (`RenderView`, `SlideView`) apart from
the other render options, the Python bindings with stubs, tests on page
choice and image sizes (no pixels).

## Links

- Issue #908; items 1-2 in #911, item 3 in #909 (block control pages), #914
  (render diagnostics, same command).
