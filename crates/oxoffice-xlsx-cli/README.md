# oxoffice-xlsx-cli

This crate is the `oxoffice xlsx` command tree of the `oxoffice` binary,
built by the `oxoffice-cli` crate.

## Capabilities

- `oxoffice xlsx inspect FILE [--json]`: the sheets of a workbook (position,
  name, state, kind, used range), its date system and class; the JSON adds
  each sheet's page setup and `used_range_including_styled`, the used range
  with the cells that carry a style and no value. A file that is not a workbook is refused with a
  plain message naming the way out.
- `oxoffice xlsx new -o FILE [--sheet NAME]... [--force] [--json]`: a new
  workbook, Calibri 11 under the Office 2013-2022 theme, the same bytes every
  time. A file that exists is replaced only with `--force`.
- `oxoffice xlsx edit FILE --map EDITS.json -o OUT [--force]
  [--drop-cached-values] [--json]`: a JSON array of edits applied in order,
  all or nothing, a refusal naming the entry (from 0): `{"cell": "B2",
  "value": 3}` (a number, a string, a boolean or null), `{"cell": "D2",
  "formula": "B2*C2"}` (with `"stored": true`, `"spill": true` or `"spill":
  "J2:J5"`), `{"cell":
  "E2", "date": "2026-01-05"}`, `{"range": "A1:F1", "style": {"bold": true,
  "fill": "FFFF00"}}`, `{"range": "C2:C8", "number_format": "0.00"}`,
  `{"range": "A20:B30", "clear": "contents"}`, `{"add_sheet": "Summary"}`,
  `{"columns": "A:C", "width": 20}` (characters), `{"rows": "2:5", "height":
  30}` (points), `{"freeze": "B2"}` or `{"freeze": null}`,
  `{"show_gridlines": false}`, `{"tab_color": "1F77B4"}` (or `null`) and
  `{"page_setup": {"paper_size": 9, "orientation": "landscape", "fit_to_width":
  1, "fit_to_height": 0}}` (or `"scale": 80`; `inspect --json` reads them back),
  headers and footers in the same object (`"odd_header": "&CReport"`, and
  `odd_footer`, `even_header`, `even_footer`, `first_header`, `first_footer`,
  `different_odd_even`, `different_first`, `scale_with_doc`,
  `align_with_margins`), `{"print_area": "A1:B10"}` (a list of ranges, or
  `null`), `{"print_titles": {"rows": "1:2", "columns": "A:B"}}` (or `null`) and
  `{"active_sheet": "Summary"}` (the tab the workbook opens on). An entry names its
  sheet with `"sheet"` (a name, or a number from 1) and otherwise takes the
  sheet of the entry before it.
- `oxoffice xlsx set FILE CELL VALUE [--sheet S] [--text | --formula
  [--stored] [--spill | --spill-range J2:J5]] -o OUT`: one cell, `VALUE`
  typed as a CSV field (`007` stays text), as text, or a formula; a spilling
  formula over its result's range (or the most the data can fill) when the
  formula gives it, else from its cell alone, or over the range given; Google
  Sheets spills over the range written. A negative number is a value; other text that starts
  with `-` goes after `--`.
- `oxoffice xlsx import-csv FILE CSV [--sheet S] [--at A1] [--text] -o OUT`:
  a UTF-8 CSV written from a cell, fields typed strictly or kept as text.
  An output extension that names another format (`.xls`, `.csv`, `.ods`...) is
  refused. `--force` goes with every command that writes, `--drop-cached-values` with
  `edit`, `set` and `import-csv` (`new` writes no formula). These three calculate
  the formulas they change and the formulas that read them (an edit map once, at
  its end); `--no-calc` keeps the old cached values. A formula the evaluator
  does not compute yet keeps its value and is told on stderr.
- `oxoffice xlsx calc FILE [--all] [--now T] [--exit-code] [--json] [-o OUT]`:
  recalculates every formula and lists those whose cached value differs
  (volatile ones with `--all`), the formulas skipped and the circular
  references; a number is the same when the computed one, rounded to the
  digits the cache is written with (10 at least), is the cache; `--exit-code`
  ends with status 1 when a value differs; with `-o` the workbook is written
  with the computed values.
- `oxoffice xlsx text FILE [--json | --markdown] [--sheet S]...`: the cells of
  each worksheet as Excel displays them, as tab-separated rows, one Markdown
  table per sheet headed by the column letters, or a schema-1 record with
  values, formulas, merges and comments.
- `oxoffice xlsx csv FILE [--sheet S] [--raw] [--delimiter C] [--bom] [-o OUT]`:
  one sheet as CSV, displayed texts or stored values.
- `oxoffice xlsx cells FILE RANGE [--sheet S] [--styled] [--json [--compact]]`: the cells of a range
  (`B3`, `A1:C10`, `A:C`, `2:5`, `'Q1 data'!B3`) with their formulas; the JSON
  adds the stored formula, its kind and range, the number format and the
  resolved style. `--styled` lists the cells that carry a style and no value
  too (a bordered empty table body); a styled row or column is in `grid`.
  `--compact` (with `--json`) keeps only the keys that say something, one cell
  per line, with the style as one flat object of the parts that differ from the
  default under the keywords of `set_style` (about a tenth of the size).
- `oxoffice xlsx comments FILE [--sheet S]... [--json]`: notes and comment
  threads with their replies.
- `oxoffice xlsx grid FILE [--sheet S]... [--json]`: the column widths (in
  characters), row heights (in points) and defaults the file stores, and the
  hidden rows, each hidden by a filter or by hand (what `SUBTOTAL` 1 to 11
  and 101 to 111 tell apart).

Sheets are named, or numbered from 1.
