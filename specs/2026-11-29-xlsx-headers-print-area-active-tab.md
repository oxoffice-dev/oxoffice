---
date: 2026-11-29
status: accepted
scope: xlsx
---

# Workbooks: set the headers and footers, the print area and titles, and the tab a workbook opens on

## Context

[#796](https://github.com/oxoffice-dev/oxoffice/issues/796), [#797](https://github.com/oxoffice-dev/oxoffice/issues/797)
and [#798](https://github.com/oxoffice-dev/oxoffice/issues/798). All three are read today (`page_setup.header_footer`,
`print_area`, `print_titles`) or kept through sheet changes (the active tab) and cannot be written; `define_name` refuses the
built-in `_xlnm.*` names, so no route is left. They follow [the page setup spec](2026-11-29-xlsx-grid-lines-tab-colour-page-setup.md).

## Decision

One pull request, the three layers (Rust, the CLI edit map, Python), written where Excel writes them.

| | Rust | Edit map | Python |
| --- | --- | --- | --- |
| Headers and footers | `PageSetupPatch.header_footer: HeaderFooterPatch` through `set_page_setup` | `{"page_setup": {"odd_header": "&CReport", ...}}` | `ws.set_page_setup(odd_header=..., ...)` |
| Print area | `WorksheetMut::set_print_area(Option<&str>)` | `{"print_area": "A1:B10"}` (or a list, or `null`) | `ws.set_print_area("A1:B10")` (str, list or `None`) |
| Print titles | `WorksheetMut::set_print_titles(rows, columns)` | `{"print_titles": {"rows": "1:2", "columns": "A:B"}}` (or `null`) | `ws.set_print_titles(rows=, columns=)` |
| Active tab | `Workbook::active_sheet()`, `set_active_sheet(name)` | `{"active_sheet": "Summary"}` (name or number from 1) | `wb.active_sheet` (read; assign a sheet, a name or a 0-based position) |

`inspect --json` gains `active_sheet` at the top; the page setup it already prints holds the headers, the print area and
the titles.

**Headers and footers**

- Ten parts, each `None` to leave as it is: `odd_header`, `odd_footer`, `even_header`, `even_footer`, `first_header`,
  `first_footer`, and the flags `different_odd_even`, `different_first`, `scale_with_doc`, `align_with_margins`.
- A text is kept as given, `&L` `&C` `&R` and the other codes included, and stored under `_xHHHH_` escapes for what XML
  cannot carry. `""` removes the element, as Excel writes none for an empty header; an element left with nothing goes.
- A text over 255 characters is `InvalidArgument` (`ValueError`), counted in UTF-16 units with its codes, the limit of
  Excel's header or footer; the whole string, not each of its three sections, as Excel's file limit is.
- Flags as Excel writes them: `differentOddEven` and `differentFirst` `1` when on, `scaleWithDoc` and `alignWithMargins`
  `0` when off, the attribute dropped for the default. A flag already as asked keeps its writing.
- The even and first texts are kept whatever the flags say (Excel keeps them too); setting a text does not turn its flag on.
- Child order is the schema's (`pageSetup`, `headerFooter`, `rowBreaks`...), through the sheet splice.

**Print area and titles**

- The built-in names `_xlnm.Print_Area` and `_xlnm.Print_Titles`, scoped to the sheet with `localSheetId`, the sheet name
  quoted when it needs it and written before each range, every reference absolute: `Sheet1!$A$1:$B$10,Sheet1!$D$1`.
- A print area is cells (`A1:B10`, one cell `A1`), whole rows (`1:3`) or whole columns (`A:C`), several separated by
  commas. The sheet's own name before a `!` is accepted (what `page_setup.print_area` reads); another sheet's, or text
  that is no range, is `InvalidArgument`. A chartsheet is `Refused`.
- Print titles are one span of rows and one of columns, written columns first (`Sheet1!$A:$B,Sheet1!$1:$2`). What is
  not given is cleared: the call sets the titles whole, and no argument clears them.
- A record the sheet already has stays where it is with its other attributes and takes the new text; a second record of
  the same name goes; a new one takes the place Excel sorts it to, and the set of names is not marked when nothing changed.
- `define_name`, `remove_name` and `rename_name` keep refusing `_xlnm.*`, and the refusal now names the setter
  (`set_print_area`, `set_print_titles`, or the autofilter for `_FilterDatabase`). One way to write them, not two.
- The names follow the sheet through a rename, a move, a removal and rows or columns inserted or deleted, by the code
  that rewrites every defined name. The render reads the names as written (`print_areas`, `print_titles`): it prints
  what is set.

**Active tab**

- `workbookView activeTab` is the position of the sheet; `firstSheet` (the first tab shown in the tab bar) is pulled back to
  it when it is past it, so the workbook does not open scrolled away from its tab.
- `tabSelected` is written on the views of that sheet and removed from every other (a selection of several tabs, which
  Excel treats as a group, ends). A sheet with no `sheetViews`, or a workbook with no `bookViews`, gets one.
- A hidden or very hidden sheet is `Refused`: Excel opens on a visible tab. A chartsheet can be active.
- Nothing is marked edited when the sheet already is the active one, selected alone.

Not done: margins, breaks, centring and the other print options; each stays read only. A first tab so far right that Excel's
tab bar scrolls to it by itself is left to Excel (`firstSheet` is only pulled back, never pushed forward).

## Plan

One pull request: oxml functions with table tests of the XML (`set_header_footer`, `set_tab_selected`), the facade, a
table test of whole sheets and workbooks for each of the three (producers' spellings, a prefixed root, refusals, read
back staged and saved, the names through a rename, a move, a removal and new rows, the render's page count), the
equivalent-writings walk of the corpus, one CLI smoke and one Python test.

## Links

[#796](https://github.com/oxoffice-dev/oxoffice/issues/796), [#797](https://github.com/oxoffice-dev/oxoffice/issues/797),
[#798](https://github.com/oxoffice-dev/oxoffice/issues/798); [the page setup](2026-11-29-xlsx-grid-lines-tab-colour-page-setup.md),
which sets the paper and the scale; [the render](2026-11-28-xlsx-render.md), which prints from them.
