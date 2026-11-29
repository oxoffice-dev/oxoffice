---
date: 2026-11-29
status: accepted
scope: xlsx
---

# Workbooks: put style parts back to their default, and copy a cell's style

## Context

Two reports from porting openpyxl scripts on 0.11.1 ([#795](https://github.com/oxoffice-dev/oxoffice/issues/795),
[#800](https://github.com/oxoffice-dev/oxoffice/issues/800)).

`set_style` only changes the parts it is given, and a few parts could be neither written nor put back: the vertical
align of a font (`superscript`), the cell protection (`locked`, `hidden`), a fill (only a solid colour is accepted, so
a fill never goes) and the font colour (a fixed `000000` is not the automatic colour). The only reset left was
`clear(formats=True)`, which drops every part at once. A script that gives a new row the look of a template cell
(`target._style = copy(source._style)`) had no counterpart: `cell.style` is read only and rebuilding it part by part
loses the parts `set_style` cannot write.

## Decision

### Keys of `set_style` (Rust `StylePatch`, the edit map's `style` object, Python keywords)

| Key | Values |
| --- | --- |
| `font_vertical_align` | `superscript`, `subscript`, `baseline` (neither: the `vertAlign` goes) |
| `fill` | `none` takes the fill away (the first fill record, `patternType="none"`), else a solid colour as before |
| `font_color` | `auto` is Excel's automatic colour (`<color auto="1"/>`), else `RRGGBB` as before |
| `locked`, `hidden` | flags of the `protection` element; they count once the sheet is protected |
| `reset` | a list of whole parts put back to their default: `font`, `fill`, `border`, `alignment`, `protection`, `number_format` |

`font_vertical_align` follows `font_name`, `font_size`, `font_color` (the read side is `style.font.vertical_align`);
`vertical` stays the cell's own vertical alignment.

Rules:

- **One shape for a whole part: `reset`.** It is a list of part names, in the Rust struct (`Vec<StylePart>`), the edit
  map (`"reset": ["alignment", "border"]`) and Python (`reset=["alignment", "border"]`). The parts go back to what the
  **first cell format** of the workbook says (the record a cell without style has, which `clear(formats=True)` gives
  back: its font, fill, border and number format ids, its `alignment` and `protection`), not to constants, since
  LibreOffice and Google Sheets write a first record that is not blank. They go back **before** the other keys of the
  same call are written over them, so `reset=["alignment"]` with `horizontal="center"`
  replaces the whole alignment and `reset=["fill"]` takes the fill away. A part the call does not name is kept. The named
  cell style of the cell (`xfId`) is not a part and stays. A list of anything but these names is refused; a bare string
  is refused in Python.
- **Defaults are not written.** A protection at its default (locked, shown) writes no `protection` element and one
  that says only the default is not told from none, so a record that spells `locked="1"` is reused. A cell whose
  parts all come to say what the first cell format says is that record again (`s` gone), as after a clear. A `baseline`
  writes no `vertAlign`. `fill="none"` reuses the first fill.
- **Records.** The `vertAlign` goes in schema order of the font (before `sz`), the `protection` after the `alignment`
  of the cell format; font, fill, border and cell format records are reused when one says the same, else appended, as
  before.
- **Refused, nothing changed.** An unknown vertical align, a colour that is neither six hex digits nor `none` (`fill`)
  or `auto` (`font_color`).
- **Conditional formats** keep taking colours: `fill="none"`, `font_color="auto"`, a font vertical align, the
  protection and a reset are refused with a plain message (a `dxf` has no default to go back to).

### `copy_style(from, to)` (Rust `WorksheetMut::copy_style`, edit map, Python `Worksheet.copy_style`)

- `from` is one cell: `A1` (the sheet of the call), `Template!A1` or `'My Sheet'!$A$1` (a quote is doubled) for a cell
  of another sheet of the same workbook. `to` is a range, whole columns (`C:E`) or rows (`2:5`), with the limits of
  `set_style` (1,000,000 cells, 100,000 rows).
- The target cells point at the **same cell format record** (`s`): number format, font, fill, border, alignment,
  protection, `quotePrefix` and the named cell style all come along, nothing is parsed or rebuilt and no record is
  written. A source cell the sheet does not write gives its row's or its column's style, else the default one (which
  clears the style of the targets). A source index the cell formats do not hold reads as the default one.
- Values and formulas are not touched. **Merged ranges and conditional formats are not part of a cell's style** and are
  neither copied nor changed; the doc of the call says so.
- A cell of **another workbook** is out of scope: a workbook named in the reference (`[Book.xlsx]Sheet1!A1`, quoted or
  not) is refused, "names another workbook". A source that is not one cell, a sheet the workbook does not have, and a
  sheet that holds no cells are refused with nothing changed.
- Edit map: `{"copy_style": "Template!A1", "to": "B2:B10"}`, the sheet of the entry (or the one before it) being the one
  that takes the style.

## Plan

One pull request: `StylePatch` and its check, the `patched` cell format (`reset`, protection, `vertAlign`, none and
auto), `WorksheetMut::copy_style` with a `StyleChange::Set` / `Restyle::Set` that point cells at a record, the edit
map and Python keys. Tests: one facade table for the parts going back, one for `reset`, one for the records written, one
for `copy_style` (sheets, quoting, whole columns and rows, no record added, the default style) and its refusals, the
conditional format refusal; one CLI edit-map smoke and one Python smoke. That openpyxl reads what is written (vertical
align, automatic colour, no fill, protection, copied style) was checked by hand once; openpyxl is not a test dependency.
`<color auto="1"/>` for a font is the schema's own spelling; reading it back in Excel is part of the next Excel check.

## Links

[#795](https://github.com/oxoffice-dev/oxoffice/issues/795), [#800](https://github.com/oxoffice-dev/oxoffice/issues/800);
earlier: [write one side of a border and every alignment part](2026-11-29-xlsx-style-border-sides-indent.md), [Workbooks:
open and save without loss, read and edit cells, a new workbook](2026-11-27-xlsx-open-read-edit.md).
