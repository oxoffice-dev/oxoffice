---
date: 2026-11-29
status: accepted
scope: xlsx
---

# Workbooks: anchor colour scales and data bars on values, and size a note

## Context

Two gaps met while moving a workbook writer from openpyxl
([#808](https://github.com/oxoffice-dev/oxoffice/issues/808)):

- A colour scale always wrote `min / percentile 50 / max` and a data bar `min / max`: `thresholds` and
  `threshold_type` were taken by icon sets only and silently dropped for the two other kinds. A scale white at 0 between
  -3 and +3, a bar from 0 to 1, a p-value scale from 0 to 0.05 could not be written. openpyxl writes them
  (`ColorScaleRule(start_type="num", ...)`, `DataBarRule(start_type="num", start_value=0, end_type="max")`). Reading
  ignored the anchors as well: a file anchored on numbers read as if it had the defaults.
- A note always got Excel's default box (`width:108pt;height:59.25pt`, an `x:Anchor` of two columns by about four rows),
  so a long text is cut on hover. openpyxl's `Comment(..., width=, height=)` sets it.

## Decision

**Thresholds.** `Rule::ColorScale` and `Rule::DataBar` take `threshold_type` and `thresholds`, as `Rule::IconSet` does.

- Empty `thresholds` keep the defaults (`min / percentile 50 / max`, `min / max`); `threshold_type` must then be the
  default `percent`, else the call is refused (a type with no values says nothing).
- Otherwise one threshold per colour for a scale, two for a bar, all of `threshold_type` (`num`, `percent`,
  `percentile`, `formula`). The first may be `min` and the last `max` (Excel's lowest and highest value), which writes
  the common mixed anchors (`min / num 0 / max`, a bar from `num 0` to `max`). A numeric type takes a finite number, or
  a reference or formula that starts with `=` (Excel writes `<cfvo type="num" val="$B$1"/>` when one types `=$B$1`);
  a `formula` threshold is checked and stored as `Rule::Expression` is. A count that does not match, `min` or `max`
  elsewhere, `NaN` or an infinity, an empty formula or one Excel would not read are refused. Icon sets share the same
  checks.
- Reading fills them back: empty when the anchors are exactly the defaults, else the list with `min` / `max` at the ends
  and a reference under a numeric type with its `=`, so that what is read writes back.
  A scale or bar whose typed anchors mix types (`num` and `percentile` in one scale) reads as `Other`, kept verbatim,
  rather than as a scale with the wrong anchors.
- The CLI edit map takes `thresholds` and `threshold_type` on `colorScale` and `dataBar` and lists them in `inspect`;
  Python takes them on `add_conditional_format` and gives them on `ConditionalFormat`. Python refuses `thresholds` or a
  non-default `threshold_type` on a rule that takes none.

**Note size.** A new `WorksheetMut::set_note_size(cell, width, height)`, in points, resizes the box of the note on a
cell (a note, or the note copy of a thread): it writes `width` and `height` in the shape's style and an `x:Anchor` that
covers that size from the box's top-left corner, measured on the sheet's column widths and row heights (hidden ones
count 0). A shape another producer wrote without a style or an anchor gets them. The anchor is what Excel draws from, so dropping it (openpyxl, the issue's workaround) is not done: other
edits (sorting, inserted rows, tables) move notes by their anchor. A cell with no note is refused; a size not above 0
or above 4000 points is refused.

- CLI: `comment FILE add|thread CELL TEXT --width W --height H`, and `width` and `height` on a `comment` entry of the
  edit map (both or neither). The CLI sizes a box as it writes the note: it has no command that resizes the box of a
  note already there (rewriting the note with a size does).
- Python: `add_note(cell, author, text, *, width=None, height=None)`, the same on `add_thread`, and
  `set_note_size(cell, width, height)`.
- A size is checked (`check_note_size`) before the note is written, so a refused size leaves nothing changed.

Not done: pixels as a unit (points, as the VML style writes them), and sizing on `reply` (the copy keeps its box).

## Plan

One pull request: Rust model, writer, reader and `set_note_size`, then the CLI, then Python, each with tests that write
and read back the anchors and the box.

## Links

- [#808](https://github.com/oxoffice-dev/oxoffice/issues/808)
