---
date: 2026-12-02
status: shipped
scope: pptx, perf
---

# One slide laid out or rendered costs one slide

## Context

An agent adjusting a deck of about 30 picture-heavy slides calls
`text_layout()` once per slide it changes, and renders the slides it touched.
Each call took about 14 s, the same for one slide as for all, and the
second call on an unchanged deck as much as the first (#867). A synthetic
deck of 30 slides with six 1000x750 PNG pictures each, oxoffice 0.13.1:

| Call | Before | After |
|---|---|---|
| `text_layout()` | 14.5 s | 7.0 s |
| `text_layout(slides=[0])` | (none) | 0.23 s |
| `render_slide_to_png(0, 72)` | 14.4 s | 0.32 s |
| `fit_report()` | 0.24 s | 0.29 s |
| `ox pptx render --slide 1`, the file opened too | about 15 s | 1.9 s |

A profile of `ox pptx render --slide 1` shows where it goes:

- `prepare_render_context` prepares every slide of the deck, whichever were
  asked for, and `render_with_options` lays them all out.
- To decide whether a picture draws at all, `render_compatible_media` draws
  it at its pixel size on a black page and on a white one, with and without
  it, and compares the PNG encodings: the PNG compression of those pages is
  about 55 % of the whole call, the drawing 15 %.
- A picture of the master or the layout is checked again on every slide.
- `text_layout` also lays out every page of the deck, which it never reads:
  it lays out each text frame on its own.

## Decision

- The picture check compares the pages' pixels (new
  `oxoffice_pdf::render_page_to_rgba`) instead of their PNG encodings. The
  pages are opaque, so the answer is the same; only the encoding goes.
- Each picture part is checked once per preparation (`MediaChecks`, by
  part name).
- A one-slide read stages the package for its slides only
  (`staged_package_for_slides`): the other slides keep the bytes the
  package holds, and the document properties and the thumbnail, which no
  render reads, are not brought up to date. Staging the whole deck wrote
  every slide again and, after a slide was added, recounted the text of
  every slide.
- `prepare_render_context` takes a `PrepareScope`: the slides to prepare
  (ascending, distinct) and whether to lay them out. A slide prepared alone
  keeps its place in the deck: its displayed number (`first_slide_number +
  index`), its page number and the slide diagnostics name
  (`oxoffice_pptx_render::layout_selected_slides`, which the whole-deck
  layout now calls with every index).
- New facade calls, the rest following them:
  - `Presentation::text_layout_slides_with_fonts(slide_indices,
    width_factor, font_files)`; Python `text_layout(slides=[...])`. It and
    the whole-deck `text_layout` skip the page layout.
  - `Presentation::render_slides_layout_with_options(slide_indices,
    font_files, options)`: page `k` is slide `slide_indices[k]`.
  - `render_slides_with_diagnostics` (Python `render_slides(slides=)`),
    `render_slide_to_png_with_diagnostics` (Python `render_slide_to_png`),
    `slide_png_deterministic(_with_fonts)`, and the CLI `render --slide`,
    `convert --to png|jpg|tiff --slides` and `thumbnail` prepare only the
    slides they draw.
- What a one-slide call reports changes: its diagnostics are the slide's
  own, not the whole deck's; an unknown index of `render_slide_to_png` still
  gives `None`, now without preparing the deck.

Not done here: a cache kept between two calls on an unchanged deck (#867
calls it optional; with one-slide calls it matters less), skipping the
picture check for text measurement (the check decides how a shape is
resolved, so leaving it out needs its own proof), the timeline and
animation exports, which stay whole-deck, and notes and handout pages.

Done after (2026-12-02, same issue): text measurement reads no picture at
all. A text frame depends on a picture only through its shape's fill, and a
shape filled with a picture counts as opaque whether the picture draws or
not, so `PrepareScope { lay_out: false }` skips the check, the decoding and
the copy of the bytes. `text_layout()` on the 30-slide deck above goes from
14.2 s to 0.22 s (both in the `scaling` profile, which is slower than a
release build), and the 848 text frames of the repository's decks are the
same before and after. The cache between two calls is dropped: an unchanged
deck costs 0.2 s again, and a cache would have to be invalidated by every
edit.

## Plan

One pull request, checked by:

- the corpus render baselines (`OXOFFICE_RENDER=subset`): the whole-deck
  render is byte for byte unchanged;
- `a_slide_drawn_or_measured_alone_matches_the_whole_deck` over the corpus:
  every slide rendered alone gives the image of its page in the whole deck,
  and its text frames are those of the whole-deck `text_layout`;
- `a_slide_drawn_alone_keeps_its_number_and_place_in_the_deck`: slide
  numbers from a first number of 10, page numbers, caller order, refused
  selections;
- the Python scaling test: `text_layout(slides=[0])`,
  `render_slides(slides=[0])` and `render_slide_to_png(0)` cost the same at
  N and 4N slides, in a deck with a slide added since it was opened;
- the deck above, before and after.

## Links

- #867
