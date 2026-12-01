---
date: 2026-11-30
status: accepted
scope: xlsx
---

# Workbooks: calculate EXPAND, TEXTSPLIT, the LAMBDA family, GROUPBY and PIVOTBY

## Context

A dynamic array formula written to spill without its range gets the range its
calculated result fills (`write_spill` in `crates/oxoffice-xlsx/src/recalc.rs`,
sized by the evaluator `oxoffice-xlsx-calc`). A formula the evaluator does not
calculate, and whose text gives no size, is stored on its cell alone
(`<f t="array" ref="D1">`): Excel spills it on open, Google Sheets takes the
extent from `ref` and shows the first value. The evaluator does not know
`EXPAND`, `TEXTSPLIT`, `LAMBDA`, `MAP`, `BYROW`, `BYCOL`, `REDUCE`, `SCAN`,
`MAKEARRAY`, `GROUPBY` and `PIVOTBY` (checked on `main`, with A1:A4 = 3, 7, 7, 5
and B1 = 3: `EXPAND(A1:A2,B1)`, `TEXTSPLIT("a,b,c",",")`,
`MAP(A1:A4,LAMBDA(x,x*2))`, `GROUPBY(A1:A4,A1:A4,SUM)` all give `D1` alone).
The limitation is `xlsx-spill-range-google`, issue
[#814](https://github.com/oxoffice-dev/oxoffice/issues/814).

A formula the evaluator cannot calculate is skipped (`SkipReason`): it keeps its
old value, and its spill keeps the range its text gives. That stays the way a
function or an argument we do not support is refused: skipped, never guessed.

Excel's documented semantics are the reference. There is no Excel on the
machine that wrote this spec: where Excel's documentation is silent, the rule
is chosen here and marked *chosen*; each is a candidate for the oracle kit of
the next Mac session, and the table of the function holds it as a case.

## Decision

One pull request, three commits, in this order. Each function is an ordinary
row of the registry (`functions/dynamic.rs` for the first group, a new file
for each of the others), with its arity already in the formula table.

### 1. TEXTSPLIT and EXPAND

`TEXTSPLIT(text, [col_delimiter], [row_delimiter], [ignore_empty], [match_mode], [pad_with])`

- Rows are cut at the row delimiters first, then each row at the column
  delimiters. A delimiter is text, or an array of texts (any of them cuts).
  Numbers and booleans are read as the text they show.
- At least one delimiter is given; a delimiter that is empty text is `#VALUE!`
  (*chosen*, Excel's documentation does not say; Excel returns `#VALUE!`).
- At a position where several delimiters match, the longest one cuts (*chosen*).
- `ignore_empty` (default FALSE): empty pieces are dropped, in columns and as
  whole empty rows. A result with nothing left is `#CALC!` (*chosen*).
- `match_mode` 0 (default) is case-sensitive, 1 case-insensitive; any other
  value is `#VALUE!`.
- A row shorter than the widest is padded with `pad_with`, `#N/A` by default;
  an error value is a valid pad.
- `text` is one value: a range or array of more than one element is `#VALUE!`
  (*chosen*). An error in any argument is the result.
- Empty text with no `ignore_empty` is one empty text.

`EXPAND(array, rows, [columns], [pad_with])`

- `rows` and `columns` are numbers, truncated, read from a cell or an
  expression; left out (`EXPAND(a,,3)`), the array keeps its size on that side.
  A size read from a blank cell is skipped: Excel's answer is not known (*chosen*).
- A size smaller than the array's is `#VALUE!`; a result beyond the worksheet
  is `#NUM!`; added cells hold `pad_with`, `#N/A` by default.

### 2. LAMBDA, and the functions that take one

A lambda is not a value of the evaluator: no cell, array or result holds one.
It exists where Excel lets it: as the last argument of a function of this
group, as the value a `LET` name is bound to, and called at once
(`LAMBDA(x,x+1)(2)`). A formula whose result is a lambda is skipped (Excel
shows `#CALC!`).

- A closure takes the bindings in scope where its `LAMBDA` is written
  (`LET` names, enclosing lambda parameters) and keeps them; parameters
  shadow them. A lambda cannot call itself (that needs a defined name, out
  of this group), so the depth of calls is the depth of the formula's text.
- Parameters written in square brackets are optional; `ISOMITTED` reads them.
  Calling with more arguments than parameters, or fewer than the required
  ones, is `#VALUE!`.
- `MAP(array1, [array2, ...], lambda)`: the arrays share a shape (a
  dimension of 1 does not repeat here: another shape is `#VALUE!`); the lambda
  takes one element of each and must return a scalar, else `#CALC!`.
- `BYROW(array, lambda)` and `BYCOL(array, lambda)`: the lambda takes one row
  (column) as an array and must return a scalar, else `#CALC!`.
- `REDUCE([initial], array, lambda(acc, x))` and `SCAN([initial], array,
  lambda(acc, x))`: row-major over the array; without `initial` the first
  element starts the accumulator. `SCAN` returns every accumulator in the
  shape of the array and needs a scalar from the lambda (`#CALC!` else).
  `REDUCE` accumulates whatever the lambda returns, an array included
  (`REDUCE(,rows,LAMBDA(a,v,VSTACK(a,v)))`), and takes an array `initial`.
- `MAKEARRAY(rows, columns, lambda(r, c))`: `rows` and `columns` at least 1,
  else `#VALUE!`; scalar results.
- An error a lambda returns is the value of that element, not the result of
  the call, except in `REDUCE`, where the accumulator carries it on.
- `LAMBDA(x, ...)` with a name that is not a plain name, or a duplicate
  parameter name, is `#VALUE!`.

Out of this group: a lambda stored in a defined name, a lambda passed through
a cell, the helper functions that return lambdas (`BYROW` of an array of
lambdas), recursion through a defined name. Each is skipped.

### 3. GROUPBY and PIVOTBY

`GROUPBY(row_fields, values, function, [field_headers], [total_depth],
[sort_order], [filter_array], [field_relationship])` and `PIVOTBY(row_fields,
col_fields, values, function, [field_headers], [row_total_depth],
[row_sort_order], [col_total_depth], [col_sort_order], [filter_array],
[relative_to])`.

`function` is a `LAMBDA` taking the values of one group as one column, or an
eta-reduced name (`SUM`, `AVERAGE`, `COUNT`, `COUNTA`, `MIN`, `MAX`, `MEDIAN`,
`PRODUCT`, ...): any function of the registry that takes one range or array
and returns a scalar. A name the registry does not hold, `PERCENTOF`, and an
array of functions (one per values column) are skipped.

Supported:

- one or more columns in `row_fields` (and `col_fields`): rows are grouped on
  the key made of the columns (text compared case-insensitively, as `UNIQUE`
  does); a group is shown with the first spelling met.
- one or more columns in `values`, one output column each, all with the same
  function.
- `field_headers`: missing is automatic (the first row is headers when its
  `values` cell is text and the one under it is a number; *chosen*), 0 none
  (not shown), 1 present and not shown, 3 present and shown; 2 (generated
  names) is skipped.
- `total_depth`, `row_total_depth` and `col_total_depth`: 0 none, 1 the grand
  total at the end (the default), -1 at the start; subtotals (2 and more, -2
  and less) are skipped.
- `sort_order`: a column number of the output (negative for descending), or an
  array of them; the default sorts the groups by the key columns, ascending.
  The order is the one of `SORT`. The total row is never sorted.
- `filter_array`: a column of booleans the height of the data keeps the rows.
- `field_relationship`: 0 hierarchy (the default); 1 is skipped.
- `PIVOTBY` takes one column field and one values column, and does not show
  headers (`field_headers` 0 or 1; 3, or a first row the automatic rule takes
  for headers, is skipped: the layout of its two header rows is not
  documented). `relative_to` is skipped.

What a skipped formula does is the existing behaviour: it keeps its old value
and its spill the range its text gives.

### The output of the two functions (*chosen*: the documentation shows no cell-level layout)

- The total is a row labelled `Total` in the first key column, the other key
  columns empty text; `PIVOTBY` adds a column headed `Total`, and its corner
  cells (above the key columns) are empty text.
- Several key columns are written in full on every row (no blank repeats of
  the outer level; nothing but the grand total is added to them).
- A header shown (`field_headers` 3, or detected) is the source cell's text,
  for key and value columns alike.
- A `filter_array` is as tall as the arrays as given, the header row
  included; its entry for the header row is ignored.
- A `PIVOTBY` cell without rows in its group is empty text.
- `sort_order` numbers the columns of the output, keys first, then the
  aggregated values; `PIVOTBY`'s `row_sort_order` numbers the key columns,
  then the row totals, and `col_sort_order` the column field, then the column
  totals.

### The limitation

`xlsx-spill-range-google` is cut down, not removed: a spill written without
calculation (CLI `--no-calc`), a function the evaluator does not have
(`RANDARRAY(B1)`, whose size is read from a cell) and the skipped arguments
above still give one value in Google Sheets when the text gives no size.
Those cases can happen and cannot be fixed by this work. The ticket stays
open for them, so the pull request says `Refs`, not `Closes`. The README row
turns ✅ with the note of what works.

## Plan

One pull request (`Refs #814`), three commits, each pushed once its tests, `clippy` (both profiles) and `fmt`
pass.

1. TEXTSPLIT and EXPAND, with this spec. Table-driven cases in
   `crates/oxoffice-xlsx-calc/tests/functions/dynamic.tsv` (delimiter arrays,
   row delimiter, `ignore_empty`, `match_mode`, `pad_with`, errors; EXPAND
   sizes from a cell, smaller sizes, padding), and one facade test of the
   spill range of the ticket's two formulas.
2. LAMBDA and `MAP`, `BYROW`, `BYCOL`, `REDUCE`, `SCAN`, `MAKEARRAY`,
   `ISOMITTED`: the cases of each function in a new table, closures over `LET`
   names, a lambda called inline.
3. GROUPBY and PIVOTBY: a table per function (one and two key columns,
   headers, totals, sort, filter, eta-reduced names and lambdas, every
   skipped argument), the limitation and the README row. The facade table
   of the whole ticket (every formula of the issue gets its range with
   calculation) is the end-to-end check.

No Python or CLI surface changes: the spill path is the one of #724, and the
CLI test of `--spill` already covers it.

## Links

- [#814](https://github.com/oxoffice-dev/oxoffice/issues/814), limitation
  `xlsx-spill-range-google`.
- [Workbooks, second set](2026-11-28-xlsx-compute-restructure.md): the
  evaluator and its tiers.
