---
date: 2026-11-29
status: accepted
scope: xlsx
---

# Workbooks: write one side of a border and every alignment part

## Context

A user report on 0.11.1. `set_style(border=...)` writes the same style on the four sides, so a rule under a row, or a
medium top with a thin bottom, cannot be drawn. `Alignment.indent` is read (`cell.style.alignment.indent`) but neither
`set_style` nor the edit map's `style` object can write it; the same holds for `shrink_to_fit`, `text_rotation` and
`reading_order`, which the read side exposes.

## Decision

`StylePatch` (Rust), the edit map's `style` object and `Worksheet.set_style` (keywords) gain the same keys:

| Part | Keys | Values |
| --- | --- | --- |
| One side | `border_left`, `border_right`, `border_top`, `border_bottom`, `border_diagonal` | a border style, `none` clears the side |
| Its colour | `border_left_color`, ..., `border_diagonal_color` | `RRGGBB`; needs the style of that side |
| The diagonal | `border_diagonal_up`, `border_diagonal_down` | flags; a diagonal style other than `none` needs one of them true |
| Alignment | `shrink_to_fit` | flag |
| | `indent` | 0 to 250 |
| | `text_rotation` | 0 to 180 (as the alignment reads it: 91 to 180 clockwise), or 255 for vertical text |
| | `reading_order` | 0 from the content, 1 left to right, 2 right to left |

Rules:

- **Sides.** A side no key names keeps what the cell has, its colour included (and any XML of the border the model does
  not know). `border` and `border_color` still write the four sides left, right, top, bottom, not the diagonal; a side
  key given next to `border` wins for that side. `border_color` is the colour of every side the call writes that has no
  colour of its own; a side written with no colour is automatic. A colour without a style for its side (its own or
  `border`) is refused.
- **The diagonal.** `border_diagonal="none"` takes its directions away too (a direction the same call names stays), so
  a later diagonal draws only the direction it names and the cell shares the border of a cell that never had one.
- **Records.** Sides are written in schema order (left, right, top, bottom, diagonal) beside the sides already there;
  a border without a `diagonal` element gets it after `bottom`. Border and cell format records are reused when one says
  the same, else appended.
- **Indent.** Excel shows an indent with a left, right or distributed alignment. An indent above 0 written on a
  general alignment (and no `horizontal` in the same call) makes it left, as Excel's Increase Indent does. A part at its
  default (indent, rotation, reading order 0, shrink off) is not written, and an alignment left with nothing is dropped.
- **Wrap and shrink.** Excel's dialog makes `wrap_text` and `shrink_to_fit` exclusive: written on, one takes the other
  off; both on in one call is refused.
- **Refused, nothing changed.** An unknown border style, a bad colour, a colour without its style, a diagonal without
  a direction, wrap and shrink both on, an indent over 250, a rotation outside 0 to 180 and 255, a reading order over 2; Python and the edit
  map also refuse a negative number.
- **Conditional formats** take the sides of a border (a `dxf` holds any of them; the CLI's `style` object and
  `add_conditional_format` take `border_left` ... `border_bottom` and their colours) but not the diagonal, nor any
  alignment part, as before.

## Plan

One pull request: `format.rs` (check, patch), the edit map and Python keys, the facade tables, one CLI and one Python
smoke test. That openpyxl reads what is written was checked by hand once; openpyxl is not a test dependency.

## Links

User report on 0.11.1 (no issue); earlier: [Workbooks: open and save without loss, read and edit cells, a new
workbook](2026-11-27-xlsx-open-read-edit.md).
