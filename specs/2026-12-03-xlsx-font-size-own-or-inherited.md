---
date: 2026-12-03
status: accepted
scope: xlsx, cli, python
---

# Whether a cell font sets its own size or inherits it

## Context

A `font` of `styles.xml` may leave out `sz` (Google Sheets writes such
fonts); the style reader then takes the size, as the name and the colour,
from font 0. `Font::size` reads the same whether the font wrote `sz` or not,
so a tool that checks or copies the form of a cell reads `styles.xml` for it.

## Decision

- Add `ResolvedStyle::font_size_inherited: bool`: `true` when the cell's font
  writes no `sz` and font 0 gives the size; `false` when the font writes it,
  and when no font gives one (font 0 without `sz` has nothing to inherit).
- `Font::size` is unchanged, as every value read today.
- The field sits on `ResolvedStyle`, not on `Font`, because `Font` is also the
  font of a rich text run (`run_font`, `RichRun`, Python `Font`, the `runs`
  records of the CLI), which has no such question, is compared in Rust and in
  Python (`Font.__eq__`) and has exact record tests. On `ResolvedStyle` the
  equality uses that matter are the ones of tests that compare styles of one
  workbook. Nothing in the code compares whole resolved styles: the edits
  dedupe on `cellXfs` ids (`format.rs`, `grid_ops`), `style_changed` in the
  layout compares `Font` only (unchanged), and the workbook diff compares no
  style. A plain bool (not `stored_size: Option<f64>`, the shape of
  `stored_width`) because the default of a style built by hand, `false`, is
  then right for a font that gives its size.
- Only the size: the request is about it. The name and colour inherit the
  same way and a field each can follow when someone asks.
- CLI: the full style record of `cells --json` gains `font_size_inherited`
  next to `font`; the compact record (the `set_style` keywords) is unchanged.
  Python: `Style.font_size_inherited` (`bool`), and in `to_dict()`.
- Read only. An edit appends or reuses a `cellXfs` record and writes no `sz`
  where it did not and keeps it where it did: checked by the test (restyle of
  a cell on a font without `sz`, `sz` count of `styles.xml` unchanged).

## Compatibility

`ResolvedStyle` is not `#[non_exhaustive]`: a caller that builds one with a
struct literal must add the field (a Rust breaking change; the next release is
a minor one). `Default` gives `false`.

## Plan

One pull request: the field, `cells --json`, Python, one Rust test (own,
own, inherited, then a restyle), one Python test, one CLI assertion.

## Links

- Pull request: see the one that adds this spec.
- `specs/2026-12-03-xlsx-stored-default-column-width.md`, the same field
  report.
