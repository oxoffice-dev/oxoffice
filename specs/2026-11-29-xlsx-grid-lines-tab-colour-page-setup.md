---
date: 2026-11-29
status: accepted
scope: xlsx
---

# Workbooks: set the grid lines, the tab colour and the page setup

## Context

[#775](https://github.com/oxoffice-dev/oxoffice/issues/775) box 1. `Worksheet::page_setup` and the sheet's view are
read and kept through every edit but cannot be set, so a script cannot give a new tab what its neighbours have.
The other boxes of the issue (hyperlinks, rich text runs) are their own pull requests.

## Decision

One setter for each of the three, in the three layers (Rust, the CLI edit map, Python), written where Excel
writes them and nothing else touched.

| | Rust (`WorksheetMut`, read on `Worksheet`) | Edit map | Python (`Worksheet`) |
| --- | --- | --- | --- |
| Grid lines | `set_show_gridlines(bool)`; `show_gridlines() -> bool` | `{"show_gridlines": false}` | `ws.show_gridlines = False`, read the same |
| Tab colour | `set_tab_color(Option<&str>)`; `tab_color() -> Option<String>` | `{"tab_color": "1F77B4"}`, `null` clears | `ws.tab_color = "1F77B4"` / `None`, read the same |
| Page setup | `set_page_setup(&PageSetupPatch)` | `{"page_setup": {...}}` | `ws.set_page_setup(*, paper_size, orientation, scale, fit_to_width, fit_to_height)` |

The read side of the page setup stays `Worksheet::page_setup()` / `ws.page_setup` (now as an edit left it), and `inspect --json`
gains `show_gridlines` and `tab_color` on each worksheet next to its `page_setup`.

**Rules**

- Grid lines: `sheetView showGridLines="0"` on every view to hide, the attribute removed to show (true when absent). A
  view that already says so is left as written. A missing `sheetViews` is made only to hide.
- Tab colour: `sheetPr/tabColor rgb="FFRRGGBB"`, the first child of `sheetPr`; `RRGGBB` with or without `#`. A
  `tabColor` the sheet had (theme, index, tint) is replaced whole. Read back as `RRGGBB` as it shows (a theme colour
  resolved), `None` when the tab has none. `sheetPr` is removed when nothing is left in it.
- Page setup, all in `pageSetup` except the fit flag: `paper_size` is the paper id, 1 to 118 (9 A4, 1 Letter), and drops
  a `paperWidth` / `paperHeight` the sheet gave instead; `orientation` is `portrait`, `landscape` or `default`;
  `scale` is 10 to 400; `fit_to_width` and `fit_to_height` are 0 (as many pages as it takes) to 32,767. Each value
  given is written explicitly, each not given stays as the sheet has it (`r:id` of the printer settings, margins,
  headers and footers, breaks and the print area are never touched).
- Scale or fit, never both. A fit (either side) writes `sheetPr/pageSetUpPr fitToPage="1"` (the last child of
  `sheetPr`); a scale removes the flag, and `pageSetUpPr` and `sheetPr` go when they say nothing. A fit side not given
  stays as written, 1 when absent: one page wide and any number tall is `fit_to_width=1, fit_to_height=0`.
- A chartsheet is refused (`Refused`, `XlsxError`); a value out of range is `InvalidArgument` (`ValueError`), naming the
  range; a change that changes nothing marks nothing and keeps the part byte for byte.
- Child order is the schema's (`sheetPr`, `sheetViews`, `pageSetup`), through the sheet splice; unmodelled XML stays.

Not done: names for papers (ids only), margins, headers and footers, breaks, print area and titles, centring and the
other print options; each stays read only.

## Plan

One pull request: the oxml functions (`set_show_gridlines`, `set_tab_color`, `set_fit_to_page`) with table tests of
the XML they write, the facade with a table test of whole sheets (producers' spellings, a prefixed root, refusals,
read back staged and saved), the equivalent-writings walk of the corpus, one CLI smoke and one Python test.

## Links

[#775](https://github.com/oxoffice-dev/oxoffice/issues/775); [the first set](2026-11-27-xlsx-open-read-edit.md),
which reads the page setup; [the render](2026-11-28-xlsx-render.md), which reads it back.
