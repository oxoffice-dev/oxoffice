---
date: 2026-11-29
status: accepted
scope: xlsx
---

# Workbooks: read and write the runs of rich text cells

## Context

Runs (a bold word, a red one) are kept through every edit and the render reads them, but no API reads or writes
them: a rich cell shows only its plain text, and `set_value` turns it plain
([#775](https://github.com/oxoffice-dev/oxoffice/issues/775), box 3).

## Decision

| Surface | Reads | Writes |
| --- | --- | --- |
| Rust (`oxoffice-xlsx`) | `Cell::runs: Vec<RichRun>` | `WorksheetMut::set_rich_text(cell, Vec<RichRun>)`, `CellInput::RichText` in a bulk `write` |
| CLI | `cells --json`: `runs` on a rich cell only | edit map `{"cell": "B3", "rich_text": ["plain ", {"text": "bold", "bold": true, "font_color": "C00000"}]}` |
| Python | `Cell.runs` | `Worksheet.set_rich_text(cell, runs)` |

A `RichRun` is `text`, a `Font` (the type of a style's font) and `family`, `charset` and `scheme`: the parts the run's
`rPr` names, a part it leaves out being not set (`false`, `None`). `Cell::value` is the runs' text joined, so a run read
from a file writes back whole.

Rules:

- **What is read.** The runs of a shared string item or of an inline string (`t="inlineStr"`, `<is><r>`); empty for
  any other cell, and for an item in a single `t`. A colour keeps its source (`rgb`, `theme`, `indexed`, `auto`) and
  its tint, resolved to `RRGGBB` when it can be.
- **What is written.** A shared string item with one `r` for each run, `rPr` children in the order Excel writes them
  (`b i strike u vertAlign sz color rFont family charset scheme`, nothing else; a colour as its source says it: `rgb`,
  `theme` or `indexed` with its `tint`, or `auto`), `xml:space="preserve"` on a text with an edge space. The
  item is reused when an identical one is there (plain items never match: `count` and `uniqueCount` follow the cells
  that point at an item); the shared strings part is created when the workbook has none.
- **Parts of a run.** CLI and Python name them as `set_style` names a font: `bold`, `italic`, `strike`, `underline`
  (`true` or `single`, `double`, `singleAccounting`, `doubleAccounting`), `font_name`, `font_size`, `font_color`
  (`RRGGBB`), `vertical_align` (`superscript`, `subscript`), `family` (0 to 14), `charset` (0 to 255) and `scheme`
  (`major`, `minor`, `none`). In Python a run is a `RichRun` (what `Cell.runs`
  gives, so rich text copies), a `str` (no part set) or a `(text, parts)` pair; in the edit map a string or an object
  with `text`. `cells --json` gives each run as `{"text", "font", "family", "charset", "scheme"}` with the font record
  of `style.font`.
- **Escapes.** `_xHHHH_` is read in each `t` on its own, as Excel does, so the cell's value and its runs agree; a
  literal `_xHHHH_` inside a run is written `_x005F_xHHHH_`, as a plain text is.
- **Phonetics.** The `rPh` and `phoneticPr` of the shared string the cell held are written after the new runs when the
  text is the same (they index into it), else dropped.
- **Empty.** A run without text is dropped; no text at all clears the cell, as an empty text does.
- **`set_value`** over a rich cell writes plain text, as before: the runs are gone.
- **Refused, nothing changed.** What `set_value` refuses of a cell (merged, array, pivot, table header: a header is
  plain text), over 32,767 characters, a size outside 1 to 409, a font name over 31 characters, an unknown underline or
  alignment, a colour that is not six hex digits (a theme index over 11, an indexed one over 65), a family over 14, a character
  set over 255, a scheme other than `major`, `minor` or `none`.
- **Kept as read.** A run's `rPr` parts this model does not name (`condense`, `extend`, `outline`, `shadow`) are not
  read and not written by `set_rich_text`; an edit that does not write the cell keeps them untouched.

## Plan

One pull request: facade, CLI, Python, Rust table tests and one CLI and one Python smoke test. That openpyxl
(`rich_text=True`) reads what is written was checked by hand once; openpyxl is not a test dependency.

## Links

[#775](https://github.com/oxoffice-dev/oxoffice/issues/775); earlier: [Workbooks: open and save without loss, read
and edit cells, a new workbook](2026-11-27-xlsx-open-read-edit.md).
