---
date: 2026-11-29
status: accepted
scope: xlsx
---

# Render: values calculated first, conditional formats a formula decides

## Context

[#773](https://github.com/oxoffice-dev/oxoffice/issues/773), boxes 1 and 2. The render drew the values a file
caches, so a workbook that asks Excel to calculate it on open (openpyxl: `<v/>` and `fullCalcOnLoad`) was drawn empty
while the engine computes every cell; and an `expression` conditional format was left out, because the layout has
no evaluator ([render spec](2026-11-28-xlsx-render.md), piece 6, "waits for the evaluator"). Excel, LibreOffice and
Google Sheets show both.

## Decision

**Values.** A render calculates a copy of the workbook first, never the caller's, when all of these hold: the
calculation is automatic; the workbook holds a formula; it carries no mark that its values are fresh and was not
calculated in this session; and either the file asks for a calculation (`recalculation_needed`: `fullCalcOnLoad`, or
manual mode not run at the last save) or a formula holds no cached value. Every formula of the copy is calculated,
as `sort` and `filter where` do (`calculate_for_values`, 0.10.2). The "drawn with the value their producer cached"
count then holds only the formulas the evaluator skipped, and an edit made in the session turns nothing off: a
formula still without a value is calculated whoever edited. **A deliberate rule:** a file that does not ask for a
calculation and caches every value, volatile ones (`TODAY`, `NOW`, `RAND`) included, is drawn with its caches, so a
render of the same file is stable from day to day; the volatile cells are counted in the note, and `calc` first gives
current values. A manual workbook keeps its values and the count. In a calculation `TODAY` and `NOW` read the date
the render prints (`--date`, else the file's last-modified date, else the system clock, as `calculate()` reads it) and
`RAND` has a fixed seed. Every entry goes through `Workbook::render_layout`: Rust, the CLI (`render`, `convert -t
pdf`) and Python (`to_pdf`, `render_*`, `*_with_diagnostics`).

**Rules a formula decides.** The layout crate keeps no evaluator (dependency rule). `oxoffice-xlsx` calculates, with
`oxoffice-xlsx-calc` (`Calc::evaluate_in`), what a formula decides and hands the layout the result:

| Rule | What is calculated |
| --- | --- |
| `expression`, `timePeriod` (its stored formula) | the formula in each cell of the rule's ranges that the sheet prints; TRUE or a number other than 0 marks the cell (`CfKind::Matched`) |
| `cellIs` with a formula operand | the comparison as a formula: `A1>(operand)`, `AND(A1>=(a),A1<=(b))` for `between`; a cell holding text or an error is compared as a formula compares it |
| `cfvo` of type `formula`, or `percent` or `percentile` with a formula for its value (colour scale, data bar, icon set) | the formula once, in the top-left cell, as a number, a percent or a percentile |

A relative reference is read from the top-left cell of the first range of the format and moves with the cell, as in a
shared formula (the same anchor `add_conditional_format` writes: proposed, Q43). A formula that cannot be
calculated leaves its rule out with one diagnostic naming the range, the kind and the reason (`the conditional format
of A1:A4 (expression: ... is not computed yet) is not applied`). A rule of a kind the render does not know keeps the
same diagnostic, without the reason.

**Rules only the x14 extension holds.** Excel writes a rule that reads another sheet, and some icon sets, in the
`extLst` of the sheet (`x14:conditionalFormatting/x14:cfRule`: formulas in `xm:f`, range in `xm:sqref`, format in
place as `x14:dxf`). The render reads such a rule (one no main rule points to by `x14:id`) like a main rule: same
kinds, the format of its `x14:dxf` (or `dxfId`), its own `priority` and `stopIfTrue`. The numbering is shared with the
main rules, so the layout orders both together (lowest number first; at the same number the main rule goes first) and
a stop ends both. A `containsText`, `beginsWith`, blanks or errors rule is applied as the formula Excel stores for it
in `xm:f`. A main data bar or icon set that points at an x14 rule is drawn once: its x14 settings are read (bar
colours, axis, direction; the thresholds of an icon set, when as many as the main rule's, which is where a cell of
another sheet is). Two kinds keep the diagnostic: a data bar only the extension holds (the fill colour is in the main
rule only) and an icon set with `custom="1"`, whether the rule is the extension's alone or a main rule whose pair is
custom (icons picked one by one).

## Plan

One pull request. Tests: a table of workbook states (asks or not, value or not, stale or not) for the values; a
table of rules and the rows they mark; one smoke each for the CLI and Python. The two rows of the render spec that
said these wait for the evaluator now point here.

## Links

[#773](https://github.com/oxoffice-dev/oxoffice/issues/773) (boxes 1 and 2), [#771](https://github.com/oxoffice-dev/oxoffice/pull/771),
[render spec](2026-11-28-xlsx-render.md), [compute spec](2026-11-28-xlsx-compute-restructure.md) (Q43).
