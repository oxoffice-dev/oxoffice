---
date: 2026-12-01
status: accepted
scope: xlsx
---

# Workbooks: compact style records, `Style.to_dict()` and `copy_style` from a range

## Context

Field report on 0.13.0 ([#845](https://github.com/oxoffice-dev/oxoffice/issues/845)), three gaps on one job (read a
template row, give its look to new rows):

- `cells --json` writes the full nested style of every cell: about 2.5 KB a cell, 65 KB for 26 styled cells, several
  thousand tokens for an agent that only wants to know what is bold or filled.
- `cell.style` in Python has no `to_dict()`: code written from the CLI JSON (`style["font"]["bold"]`) fails with
  `TypeError: 'Style' object is not subscriptable`.
- `copy_style` takes one source cell, so cloning a template row is a loop of one call a cell.

## Decision

### One source for the style records

The builders of the style JSON move from `oxoffice-xlsx-cli` to the facade (`oxoffice_xlsx::style_json`, which already
depends on `serde_json` for the diff): `style(&ResolvedStyle, compact)` is what the CLI prints and what Python's
`Style.to_dict()` returns, so the two cannot drift. A parity test pins Python equal to the CLI for one styled cell.

### `oxoffice xlsx cells F RANGE --json --compact`

`--compact` requires `--json`. The envelope is the same, with **one cell per line** inside it. A cell keeps the keys
that say something: `null`, empty lists and `stale: false` go, and so does the cell-level `number_format` (the style
says it). A `value` or a `text` is never dropped for being `0`, `false` or `""`; only a `null` value (an empty cell)
goes, `type` says `empty`.

The `style` becomes one flat object of the parts that differ from the default, under the keyword names of
`set_style`, so `set_style(range, **record)` writes it back:

| Key | Left out when |
| --- | --- |
| `font_name`, `font_size` | never (unless the font has none) |
| `bold`, `italic`, `strike` | false |
| `underline` (`true` for a single one) | none |
| `font_vertical_align`, `horizontal`, `vertical` | baseline, general, bottom |
| `font_color` (`RRGGBB`, or `auto`) | none, or `theme` 1 untinted (the default text colour; see below) |
| `fill` (`RRGGBB`, a solid fill) | no fill |
| `number_format` | `General` |
| `indent`, `text_rotation`, `reading_order`, `wrap_text`, `shrink_to_fit` | 0 / false |
| `border` and `border_color` (four alike sides) or `border_left`, `_right`, `_top`, `_bottom` with `border_<side>_color` | the side is `none`; an automatic colour names none |
| `border_diagonal` (and `_color`), `border_diagonal_up`, `border_diagonal_down` | none / false |
| `locked` | true (said only when `false`) |
| `hidden` | false (said only when `true`) |

Four alike sides collapse into `border` + `border_color` (what `set_style` writes them with, and the common case: a
26-cell row went from 65 KB to 6 KB, 10x, against 6x with four sides spelt out).

What `set_style` cannot write is told under a key of its own, documented as read only: `underline_style` (an underline
other than single), `fill_pattern` with `fill_pattern_color` / `fill_pattern_background` (a pattern other than solid, or
a solid fill whose colour does not resolve), `fill_gradient` (an object: `gradient`, `degree`, the edges, `stops` with
`RRGGBB` colours), and `style_name` (left out for the workbook's default cell style, the `cellStyle` with `builtinId` 0 or the one of `xfId` 0, whatever its name: `Normal`, `Standard`; there is no key to write it; `ResolvedStyle` says it with `style_name_is_default`). Colours are the resolved RGB
the full record shows; every field of `ResolvedStyle` is either a key above or a default. The colour left out is `theme` 1 untinted, not "what the Normal font says": the round trip (`set_style(**record)` onto a default cell) assumes the workbook's Normal font has the theme's dk1 colour, which Excel, LibreOffice and Google Sheets write. A font with no colour and one with `theme` 1 both read as no key. The system foreground
(`indexed` 64, what `set_style` writes for an automatic side) reads as `auto`.

The runs of a rich text cell are flat too, under the keys of a `rich_text` entry's run (`text`, `bold`, `italic`,
`underline` true or the style, `strike`, `vertical_align`, `font_name`, `font_size`, `font_color`, `family`, `charset`,
`scheme`); a run keeps its colour whatever it is, as the run names what it sets.

### Python `Style.to_dict(compact=False)`

`to_dict()` is exactly the `style` object of `cells --json`, `to_dict(compact=True)` the flat one. The `Style`
docstring lists the property paths (`cell.style.font.size`, `.fill.foreground.rgb`, `.border.bottom.style`,
`.alignment.horizontal`) and says a `Style` is not a dict. `Font`, `Fill`, `Border`, `Alignment` and `Protection`
get no `to_dict` (the snapshots do not hold the resolved types; not required).

### `copy_style(from, to)` with a range

- `from` one cell: unchanged. A one-cell range (`A1:A1`) is one cell.
- `from` a rectangle (`A5:H5`, `Template!A5:H9`): `to` is a range of the same shape or a whole multiple of it in each
  direction (`A20:H22` from `A5:H5`); each target cell takes the record of the source cell at the same offset modulo
  the source's shape (the pattern tiles, as Excel's paste of formats does). Any other shape is refused, naming both
  shapes; a one-cell `to` is refused with the hint to name the whole target range.
- Whole rows or columns as a source (`5:5`, `A:C`) are refused (a later `copy_rows` handles rows with their heights),
  and so are whole rows or columns as the target of a range source.
- Source and target may overlap on a sheet: every source record is read first, then the targets are written, so the
  result is the source as it was before the call. A source cell the sheet does not write gives its row's or its
  column's style, as before. At most 1,000,000 cells (source and target), the limit of `set_style`.
- Records, values, merges, conditional formats and validations: as today (the same records, nothing written, nothing
  else touched).
- The edit map takes it as is (`{"copy_style": "A5:H5", "to": "A20:H22"}`); Python keeps the parameter names
  (`from_cell`, `to_range`) and accepts the range in `from_cell`.

## Plan

One pull request: `style_json` in the facade, `--compact` and the one-cell-a-line envelope, `Style.to_dict`, the range
source of `copy_style` (`style_writes_by` gives each target its own record). Tests: one facade table for the compact
record (written parts, four alike sides, differing sides, protection) and a unit table for the parts `set_style`
cannot write (patterns, gradient, underline style, named style, theme colours); one facade table for the tiling, the
overlap, another sheet and the refusals; a CLI test for `--compact` (keys kept, one cell a line, the style written
back by the edit map, a range copied, `--compact` without `--json` refused) and one for compact runs; a Python test for
the parity with the CLI and the round trip, one for `copy_style` with a range.

## Links

[#845](https://github.com/oxoffice-dev/oxoffice/issues/845); earlier: [put style parts back to their default, and copy
a cell's style](2026-11-29-xlsx-style-reset-and-copy.md), [list the cells that carry a style and no
value](2026-11-29-xlsx-styled-empty-cells.md).
