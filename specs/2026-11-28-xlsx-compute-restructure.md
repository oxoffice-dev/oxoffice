---
date: 2026-11-28
status: draft
scope: xlsx
---

# Workbooks, second set: compute formulas, restructure, write objects, compare

## Context

[#724](https://github.com/oxoffice-dev/oxoffice/issues/724) closes what the first set
([workbooks: open, read, edit](2026-11-27-xlsx-open-read-edit.md), #365) leaves out: a workbook computes nothing, cannot
move or remove a sheet, cannot insert a row, and writes none of the objects it keeps. This spec is its piece 1 and
specifies pieces 2 to 8, one pull request each: evaluator core, tier-1 functions, sheets, rows and columns, comments
written, names / tables / validation / conditional formats written, `oxoffice xlsx diff`.

What the code gives today (read for this spec): `oxoffice-xlsx-formula` has the lexer, the stored <-> displayed forms,
a private parse tree (`Node`, token indexes), the reference mover of shared formulas (`move_references`), the syntax
check, the function table (543 functions, argument counts only) and `result_extent`; no public tree, no evaluation.
`oxoffice-xlsx` stages edits per sheet (`SheetEdits`: rows and root children, spliced into the source bytes); a formula
edit sets `fullCalcOnLoad`, removes `calcChain.xml` and reads stale (set 1, section 3); the workbook part model only
appends records (`sheets` never loses or reorders one); merges, validations, conditional formats, hyperlinks, tables
(except their header names), names (except print area and titles), drawings and VML are kept as bytes.

Evidence for the function list (measured now on the 22 corpus workbooks, 662 formulas): `SUM` 77, `SUMIF` 32,
`VLOOKUP` 16, `TEXT` 13, `SUBTOTAL` 8, `NA`, `SQRT`, `TODAY`, `RAND`, `OFFSET`, `INDIRECT`, `COUNTA`, `SORT`; the skills'
examples add `IF`, `XLOOKUP`, `DATE`. The corpus is small and authored, so tier 1 also holds what the issue names and the
everyday working set; a corpus test (piece 3) fails when a corpus formula uses a function outside tier 1 that is not
listed as a later tier.

## Decision

### Taken with the issue

- **Excel is the oracle.** No Excel behaviour is written from memory here. Every rule below carries its source: the code,
  set 1, ECMA-376, or `oracle Qn` for a question answered on Excel for Mac
  (the maintainers' working file `handoff/xlsx2/oracle-724.md`, outside this repository; its answers are copied into each piece's golden tables). A rule marked *proposed (Qn)* is what the
  implementer starts from and the answer confirms or replaces; a piece does not merge while a *blocking* question of its
  own is open. The questions are batteries: the Mac fills a table of formulas and cases, the answer is a saved
  workbook or a list of read-back values, and it becomes a golden `.tsv` of the piece (formula or action on one side,
  Excel's result on the other), so a later reader sees what Excel said.
- **Lossless**, as in set 1: an edit costs what it touches; unmodelled parts stay bytes; a change whose effect on an
  unmodelled part cannot be applied is **refused with a plain message**, never applied by half (a reference left stale
  in a part we do not read is the worst result).
- **Not planned**: creating charts or pivot tables, macros, external data refresh, evaluating external workbook
  references (their cached values stay).
- Rust facade, then CLI, then Python in each piece; lean tables; one smoke test each for CLI and Python.
- **No new known limitation is planned.** A case a real file can hit is fixed; one no real file shows is refused. The
  limitation `xlsx-spill-range-google` narrows with piece 3 and goes when no case is left.

### 1. Shared machinery and order

| # | What | Home | Built by | Used by |
| --- | --- | --- | --- | --- |
| M1 | **Public parse tree** `Expr`, lowered from the parser's `Node`, references resolved (sheet scope, area, `#REF!`) | `oxoffice-xlsx-formula::ast` | 2 | 2, 3 (7 for names) |
| M2 | **One reference-rewrite module**: `rewrite(formula, home, order, change)` and `rewrite_area(sqref, home, change)`; token level, so a reference a change leaves alone keeps its spelling (as `move_references`, which becomes a thin case of it) | `oxoffice-xlsx-formula::rewrite` | 4 (the module, every `Change` variant's skeleton, sheet changes and table changes), 5 (rows and columns), 7 (name renames) | 4, 5 (also the diff's alignment), 7 |
| M3 | **Holders**: the one registry of every place a reference or a sheet name lives (cell formulas, shared and array `ref`, names, cf / validation formulas and `sqref`, `mergeCell`, hyperlink `ref` and `location`, `autoFilter`, `sortState`, table parts, chart `c:f`, comments, VML, drawing anchors, panes and selections, breaks, pivot locations and sources, x14 `xm:f` / `xm:sqref`). Each holder is *rewritten*, *removed with its target*, or *refuses the change*; none is left silently stale | `oxoffice-xlsx::holders` + `holders.toml` | 4 owns the shape of both (one entry per holder: part, element or attribute, action); 4 adds the formula, name and table holders, 5 the area and anchor holders, 7 only entries for what it writes | 4, 5, 7 |
| M4 | **One dependency graph** and evaluator, no I/O: `Calc` over a `Source` trait the facade implements | new `oxoffice-xlsx-calc` (family crate, depends on `-formula` and `numfmt`) | 2 | 2, 3; 4, 5, 7 through the dirty hook |
| M5 | **Staged row shift**: `SheetEdits::shift_rows(from, by)` renumbers `row@r`, `c@r` and `spans` of every row from `from` at the byte level, no row model built (an insertion costs the bytes below it, not a parse) | `oxoffice-xlsx-oxml::worksheet` | 5 | 5 |
| M6 | **The dirty hook**: `Workbook::mark_edited` stays the one call every edit makes; piece 2 gives it the cells it dirtied (`mark_dirty(cells)`). Before piece 2 lands it is set 1's stale rule, so pieces 4, 5, 7 are never blocked by 2 | `oxoffice-xlsx` | 2 | 2, 4, 5, 7 |
| M7 | **VML legacy drawing**: read and shift (piece 5), write (piece 6). Piece 5 creates the module (shapes of `ObjectType="Note"` with their anchor, row and column; shapes of other kinds are kept as bytes and left where they are, and a shift of rows past them is refused when one would move), piece 6 adds writing and merges new note shapes into an existing `legacyDrawing` that holds other shapes | `oxoffice-xlsx-oxml::vml` | 5, then 6 | 5, 6 |
| M8 | **Table part model**: `Table` read from `xl/tables/tableN.xml` (name, `ref`, `autoFilter`, `tableColumn`s with their formulas, totals row, style) and its structural edits (shift, grow or shrink rows, insert or drop a column, rename), spliced like the workbook part; the structured-reference rewrites of M2. Moved here from piece 7 so 5 and 7 stay parallel; 4 uses it to remove a sheet's tables and turn their references into `#REF!`, 5 for rows and columns through a table, 7 adds creation, resize and the API | `oxoffice-xlsx-oxml::table` | 4 | 4, 5, 7 |
| M9 | **Byte-level `c:f` rewriter** for chart parts (the formula text of `c:numRef`, `c:strRef`, `c:multiLvlStrRef`, cached values untouched) through M2; `oxoffice-chart` keeps no xlsx edge | `oxoffice-xlsx-oxml::chart_refs` | 4 | 4, 5, 7 |

The dependency rule is unchanged: `-xlsx-calc` joins the family, no shared crate depends on it. `-formula` gains no
dependency.

**Order.** Starting set, in parallel: **2**, **4**, **8**. After: **3** (needs 2's function registry), **5** and **7**
(need 4's M2, M3, M8 and M9; they do not depend on each other), **6** (needs M7 from 5).

```
2 evaluator ---> 3 functions
4 sheets (M2, M3, M8, M9) ---> 5 rows/columns ---> 6 comments (M7)
                          \--> 7 names, tables, validation, cf
8 diff (independent; its alignment is piece 5's)
```

2 does not need 4 or 5 to be correct, 4 and 5 do not need 2 (M6). When both exist, a structural change ends with a
recalculation of what its rewrite touched. 3 can be built by group in parallel branches (the groups are separate
files) and merged as one pull request, or as two if the review asks.

### 2. Piece 2: evaluator core

**Scope.** Operators, comparison, concatenation, references and ranges (also across sheets, 3D, whole columns and rows,
names, table references), errors, array evaluation (array formulas and dynamic arrays, with the spill mechanism,
section 3 for the functions), the graph, cycles, recalculation on edit, cached values written.

**M1 and the crate.** `Expr`: `Number`, `Text`, `Bool`, `Error`, `Array` (constants), `Ref { scope, area }`
(`scope`: `Home`, `Sheet(name)`, `Span(first, last)` for 3D, `Deleted`, `External(index, sheet)`), `Name`, `TableRef`,
`Prefix { op, x }` (`-`, `+`), `Percent`, `Binary { op, l, r }`, `RangeOp` (`:`), `Union`, `Intersect`, `Spill(x)` (`x#`),
`At(x)` (`@x`), `Call { name, args: Vec<Option<Expr>> }`, `Invoke` (a called LAMBDA; evaluates to *unsupported*).
`Formula::parse(stored) -> Result<Formula, SyntaxError>` (stored form, as the file holds it; one parse path with the
check). `extent` and `forms` keep reading `Node`; moving them is not in this set.

`oxoffice-xlsx-calc` (`Source` is what the facade implements over its staged sheets and the row index):

```rust
pub trait Source {
    fn sheet_names(&self) -> &[String];                       // tab order: decides 3D membership
    fn cells(&self, sheet: usize, area: Area, f: &mut dyn FnMut(CellAddress, &Value)); // stored cells only, row-major
    fn formula(&self, at: CellAddress) -> Option<FormulaSource>;     // text, kind (plain / shared master + offset / array / dynamic)
    fn name(&self, scope: NameScope<'_>, name: &str) -> Option<DefinedName>;
    fn table(&self, name: &str) -> Option<TableInfo>;         // ranges of header, body, totals, column names
    fn date_system(&self) -> DateSystem;
}
pub struct Calc { /* graph, memo */ }
impl Calc {
    pub fn build(source: &dyn Source) -> Calc;                // parses every formula once (a shared group once)
    pub fn mark_dirty(&mut self, cells: &[CellAddress]);
    pub fn update(&mut self, at: CellAddress, formula: Option<&str>);   // edit of a formula, name, table, sheet order
    pub fn recalculate(&mut self, source: &dyn Source, options: &CalcOptions) -> Outcome;
}
pub struct CalcOptions { pub now: Option<DateTime>, pub utc_offset_minutes: i32, pub seed: Option<u64>, pub everything: bool }
pub struct Outcome { pub values: Vec<(CellAddress, Value)>, pub spills: Vec<SpillResult>, pub skipped: Vec<Skipped>, pub cycles: Vec<Vec<CellAddress>> }
```

**The graph (M4).** Edges are *areas*, not cells: a formula's precedents are the areas of its `Ref`s, names and table
references resolved to areas; a shared group is one parse, a member reads the master's tree at its offset. Dependents
of a cell are found through a per-sheet interval index (column, then row interval), so `SUM(A:A)` is one edge. Dirty
set = closure of the seeds over dependents; a result equal to the old value (same type, same number to the last bit)
does not dirty its dependents (**change pruning**), which keeps an edit as cheap as what it truly changes.
Evaluation is **demand-driven with a memo**: a cell needing a dirty precedent evaluates it first, on an explicit stack
(a chain of 1,000,000 formulas must neither overflow the stack nor recurse; tested at the default thread stack); a
precedent found in progress is a **cycle**. Volatile cells (`TODAY`, `NOW`, `RAND`, `RANDBETWEEN`, `OFFSET`, `INDIRECT`:
Excel marks them `ca="1"`, which the corpus's `excel/stream.xlsx` shows for `TODAY()`, `RAND()` and `SUM(OFFSET(...))`) are
seeds of an **explicit** `recalculate()` only, never of the automatic one after an edit (an edit must not rewrite every
`RAND` and `TODAY` cell: byte churn); `OFFSET` and `INDIRECT` are deterministic, so they are dirty only when a precedent
they read (found while evaluating, demand-driven) is. `Calc::build` parses every formula once, at the first edit that
needs the graph: its cost is the workbook's formulas (a shared group once), told in the CLI's progress and not paid by
reads.

**Values.** `Value`: `Empty`, `Number(f64)`, `Text`, `Bool`, `Error(code)`, `Array` (rows x columns, at most
4,000,000 elements, beyond it the cell is *skipped*, `TooLarge`). Stored cells are read sparsely, so `SUM(A:A)` costs the
cells that exist; functions that need positions (`SUMPRODUCT`, lookups) materialize the area bounded by the used range.

| Topic | Rule | Source |
| --- | --- | --- |
| Operators and precedence | `:` `(space)` `,` reference operators; unary `-` `+`; `%`; `^`; `*` `/`; `+` `-`; `&`; comparisons; `^` left to right; unary minus above `^` (`-2^2` is 4) | proposed (Q1) |
| Text to number in arithmetic | en-US only: decimal and scientific text, surrounding spaces, `%`, thousands separators, currency; a date text; `""` and other text are `#VALUE!` | proposed (Q2) |
| Comparison | numbers compare to 15 significant digits; text case-insensitively, text above numbers, `FALSE` below `TRUE` and above text; empty is 0 or `""` by the other side | proposed (Q3) |
| Number to text (`&`, text functions) | General at 15 significant digits, no column width (`1/3&""` is `0.333333333333333`) | proposed (Q4) |
| Errors | an error operand makes the result the error; with two, the left one; `SUM`-like functions ignore text and booleans in ranges, count them as arguments, and return the first error in row-major order | proposed (Q5) |
| Implicit intersection | a plain `<f>` (no `cm`) is a legacy formula: a range where a scalar is wanted is intersected with the formula's row or column, `#VALUE!` without a crossing; `t="array"` and `cm` formulas evaluate arrays | proposed (Q6) |
| Near-zero subtraction | the result of `+` and `-` that is within a few ulps of 0 relative to the operands is 0 | proposed (Q7) |
| 1900 date system | serial 60 is 1900-02-29 (`oxoffice-numfmt`); 1904 per `workbookPr` | set 1 |
| Cross-sheet and 3D | `Jan:Dec!B2` takes the sheets between the two in tab order, hidden ones too; a name resolves as set 1's extent code scopes it | set 1 (extent), ECMA-376 18.17 |
| Relative names | a name with a relative reference is relative to the cell that uses it | proposed (Q11) |
| Unsupported | a function the registry lacks, an external reference, a data table, a called LAMBDA: the cell is *skipped* (below), never an invented `#NAME?` | decided |

**Cached values: when they are written** (extends set 1, section 3):

1. **Automatic** (default, as Excel): every edit call ends with the recalculation of what it dirtied: the cells written,
   the formulas a rewrite changed, the cells reading a changed name, table or sheet order, then the volatile cells and
   the closure over dependents. A bulk `write`, an edit map and a CSV import are one call, one recalculation.
   **Manual** (`Workbook::set_calculation(Calculation::Manual)`, Python `wb.calculation = "manual"`, CLI `--no-calc`)
   keeps the dirty set; set 1's stale rule applies to it until `recalculate()`. A loop of single edits against a large
   `SUM` should use manual or a bulk write (each automatic edit costs its dependents).
2. A computed value replaces `<v>` and `t` (`str`, `b`, `e`, none for a number; shortest double that reads back), keeps
   `s`, `cm`, `ca` and every other attribute; only rows whose value changed are staged. Spilled cells hold plain values
   and no `f`, as Excel writes them.
3. **Skipped** cells (reason: unknown function, external reference, data table, cycle, too large, spill blocked by
   something we cannot see) keep their old `<v>` and read `stale`, **and so does every cell with a skipped precedent**,
   transitively (`DependsOnSkipped`; listed in `Outcome::skipped`; a cell is never computed from a stale `<v>`). The
   save then sets `fullCalcOnLoad` (set 1), so Excel recalculates all of them. `fullCalcOnLoad` is **also set** while
   the workbook holds a computed formula whose function has no Excel answer in its golden table yet (a function of
   a group whose Q12 to Q19 is open), or until Q10 says Excel opens a workbook without chain and flag silently and
   keeps our values; once both hold, a workbook with no skipped cell does **not** set it and its `Cell.stale` and
   `recalculation_needed()` are `false`. Volatile values are written (Excel recalculates them on open anyway).
4. **`calcChain.xml`** is removed on the first edited save of a workbook that holds formulas, never rewritten: Excel
   rebuilds it, a wrong chain is a repair prompt (set 1). Whether Excel opens a workbook without a chain and without
   `fullCalcOnLoad` silently and shows our values: oracle Q10.
5. **Cycles** are never given a value: the cells of a cycle and what depends on them are skipped (`Cycle`, then `DependsOnSkipped`), listed in
   `Outcome::cycles`, and the CLI prints them. What Excel writes for a cycle: oracle Q8 (it may let us write it);
   `calcPr iterate` is read, iteration is not computed (skipped, `Iteration`).
6. **Spill** (array and `cm` formulas): the extent is the evaluated array's, written as the anchor's `ref` (the stored
   extent of set 1's `result_extent` is only the fallback for a formula we cannot evaluate); the old extent's
   value-only cells outside the new one are cleared; a result that meets a value, a formula, a merge or the edge of the
   sheet is `#SPILL!` in the anchor and nothing in the range (what Excel does exactly: oracle Q9, non-blocking, the
   spill commit of the piece waits for it). A write into a spill range is refused as a partial array edit already is.
7. `drop_cached_values` stays (it serves LibreOffice with an uncomputable formula); an unedited save is byte for byte.

**Clock and randomness**: `TODAY`/`NOW` use UTC unless `utc_offset_minutes`; `CalcOptions::now` and `seed` make tests
and CLI runs repeatable (`--now 2026-11-28T10:00:00`). `RAND` values differ from Excel's by nature.

| Surface | Spelling |
| --- | --- |
| Rust | `Workbook::recalculate(&mut self) -> Result<Recalculation>`, `recalculate_with(CalcOptions)`, `set_calculation`, `calculation`; `Recalculation { computed, changed, skipped: Vec<Skipped { cell, reason }>, cycles }`; `Cell::stale` follows rule 3 |
| CLI | `calc FILE [--all] [--now T] [--json]` reads the workbook and **checks**: recomputes every formula and lists those whose cached value differs (exit 0, `--exit-code` for 1); `calc FILE -o OUT` writes the computed values; `set`, `edit`, `import-csv` recalculate unless `--no-calc`, and print skipped cells on stderr as `3 formulas keep their old values (INDIRECT is not computed yet); Excel recalculates them on open` |
| Python | `wb.recalculate(*, everything=False, now=None) -> Recalculation`, `wb.calculation = "automatic" \| "manual"`, `Recalculation.skipped` (list of `(ref, reason)`), `Cell.stale` |

**Tests.** (a) `crates/oxoffice-xlsx-calc/tests/semantics.tsv`: formula, setup cells, Excel's value (Q1 to Q7 answers),
one driver; (b) the main check: **every Excel-saved corpus workbook is recomputed and every formula the registry
supports equals Excel's cached value** (relative difference at most 1e-15, text and errors exactly; `ca` cells excluded);
the other producers' copies equal the Excel copy's values within 1e-12 (their own rounding). Piece 2's stub registry is
`SUM`, `IF`, `ABS`, `ROUND` (so the gate bites at its merge: 77 of the corpus's 662 formulas are `SUM`) and recalculation
on edit is tested on real workbooks, not only synthetic ones; (c) graph tables: edit -> dirty set, change pruning, dynamic precedents, a 1,000,000-formula chain,
cycles, a skipped function -> its dependents skipped and left stale, shared groups, volatile cells untouched by an edit; (d) spill table; (e) an unedited save stays byte for byte; (f) CLI `calc` smoke, Python
`recalculate` smoke.
**Oracle.** Blocking: Q1 to Q7. Not blocking: Q8 to Q11.

### 3. Piece 3: tier-1 functions

**Scope.** 84 functions in 8 groups, each in `crates/oxoffice-xlsx-calc/src/functions/<group>.rs`, registered in one
table next to the argument table of `-formula` (a test checks every registered name is in that table with the same
arity). A function declares per argument `Scalar`, `Number`, `Range`, `Array` or `Any`, whether it ignores text in
ranges, and `volatile`; the evaluator does the coercion, implicit intersection and error ordering from the
declaration, so a group is a table plus small bodies.

| Group | Functions |
| --- | --- |
| Math (13) | `ABS CEILING FLOOR INT MOD POWER PRODUCT RAND ROUND ROUNDDOWN ROUNDUP SQRT TRUNC` |
| Aggregates and conditional (15) | `SUM SUMIF SUMIFS SUMPRODUCT SUBTOTAL AVERAGE AVERAGEIF COUNT COUNTA COUNTBLANK COUNTIF COUNTIFS MAX MIN MEDIAN` |
| Logic (8) | `IF IFS IFERROR IFNA AND OR NOT SWITCH` |
| Text (15) | `CONCAT CONCATENATE TEXTJOIN LEFT RIGHT MID LEN LOWER UPPER TRIM SUBSTITUTE FIND SEARCH TEXT VALUE` |
| Lookup and reference (10) | `VLOOKUP HLOOKUP XLOOKUP INDEX MATCH CHOOSE ROW COLUMN OFFSET INDIRECT` |
| Dates (9) | `DATE DAY MONTH YEAR TODAY NOW EDATE EOMONTH WEEKDAY` |
| Information (7) | `ISBLANK ISERROR ISNA ISNUMBER ISTEXT ISLOGICAL NA` |
| Dynamic arrays (7) | `SORT SORTBY FILTER UNIQUE SEQUENCE TRANSPOSE LET` |

Later tiers (not here): statistics beyond the above (`STDEV`, `RANK`, `LARGE`...), financial, engineering, `LAMBDA` and
its helpers, `GROUPBY`, `TEXTSPLIT`, `XMATCH`, `NETWORKDAYS`, `DATEDIF`. A formula using one is *skipped*.

**Rules shared by the groups** (each pinned by its group's golden table, Q12 to Q19):

- *Criteria* of `COUNTIF`, `SUMIF`, `AVERAGEIF` and their `...IFS` forms: a number, text, or an operator prefix (`=`, `<>`,
  `<`, `<=`, `>`, `>=`), `*` `?` `~` wildcards, case-insensitive, numeric text matching numbers, blank criteria (Q13).
- *Lookups*: exact match case-insensitive with wildcards for text where Excel allows them; approximate matches use
  Excel's binary search, so an unsorted column gives Excel's answer, not the "right" one (Q16); `XLOOKUP` match and
  search modes, `if_not_found`, 2D return arrays; `INDEX` returns a reference where Excel does (`INDEX(...):INDEX(...)`).
- *Text*: lengths and positions in UTF-16 units as Excel counts them; `TEXT` is `oxoffice-numfmt` (en-US) (Q15).
- *Dates*: serials in the workbook's system, `EDATE`/`EOMONTH` on the serial's date, `WEEKDAY` return types 1, 2, 3 (Q17).
- *Dynamic arrays*: spill as piece 2; `FILTER` with no match is `#CALC!`; `UNIQUE` by row or column, `exactly_once`;
  `SORT`/`SORTBY` stable, several keys, `by_col`; `SEQUENCE` argument rules; `LET` with its scope (Q19).
- *Volatile*: `RAND`, `TODAY`, `NOW`, `OFFSET`, `INDIRECT`.

**Surfaces.** None of its own: the functions are what `recalculate` computes. The `result_extent` estimate of set 1 is
kept as the fallback; once a spilling formula can be evaluated its extent is the true one.
**Tests.** One golden table per group (formula, setup, Excel's value, the Q12 to Q19 answers) with one driver; a table
of arity agreement; the corpus gate of section Context; per function the argument matrix of Q12 (number, numeric
text, text, boolean, empty cell, error, range holding each, array constant). **Oracle.** Q12 to Q19, one per group,
non-blocking for 2, 4, 5; each blocks its own group.

### 4. Piece 4: sheets

**Scope.** Rename, remove, reorder, insert at a position, hide and show. Builds M2 and the formula and name holders of
M3 and the workbook part's ability to lose and reorder `sheets` records (the rest of the part stays as read).

```rust
impl Workbook {
    pub fn rename_sheet(&mut self, from: &str, to: &str) -> Result<()>;
    pub fn remove_sheet(&mut self, name: &str) -> Result<()>;
    pub fn move_sheet(&mut self, name: &str, to: usize) -> Result<()>;          // final 0-based position
    pub fn insert_sheet(&mut self, name: &str, at: usize) -> Result<WorksheetMut<'_>>; // add_sheet = insert at the end
    pub fn set_sheet_state(&mut self, name: &str, state: SheetState) -> Result<()>;
}
// M2 (oxoffice-xlsx-formula::rewrite)
pub enum Change<'a> {
    RenameSheet { from: &'a str, to: &'a str },
    RemoveSheet { name: &'a str },
    InsertRows { sheet: &'a str, at: u32, count: u32 },  DeleteRows { sheet: &'a str, at: u32, count: u32 },     // variants declared in 4, rules in 5
    InsertColumns { .. }, DeleteColumns { .. },                                                               // same
    RenameTable { from: &'a str, to: &'a str }, RenameTableColumn { table: &'a str, from: &'a str, to: &'a str }, // skeleton in 4 (M8)
    RemoveTable { name: &'a str }, DeleteTableColumn { table: &'a str, column: &'a str },                       // 4 and 5
    RenameName { from: &'a str, to: &'a str, scope: Option<&'a str> },                                          // used by 7
}
pub struct Order<'a>(pub &'a [&'a str]);                       // sheet names in tab order, for 3D references
pub fn rewrite(formula: &str, home: &str, order: &Order<'_>, change: &Change<'_>) -> Result<Rewritten, SyntaxError>;
pub struct Rewritten { pub text: String, pub changed: bool, pub lost: usize }   // lost: references turned into #REF!
```

| Surface | Spelling |
| --- | --- |
| CLI | `sheet FILE add NAME [--at N]`, `sheet FILE rename OLD NEW`, `sheet FILE remove NAME`, `sheet FILE move NAME --to N`, `sheet FILE hide NAME [--very]`, `sheet FILE show NAME`, each `-o OUT`; edit map `{"rename_sheet": {"from": "A", "to": "B"}}`, `{"remove_sheet": "A"}`, `{"move_sheet": "A", "to": 1}`, `{"add_sheet": "S", "at": 0}`, `{"sheet_state": "A", "state": "hidden"}`; positions 1-based |
| Python | `wb.rename_sheet(old, new)`, `wb.remove_sheet(name)`, `wb.move_sheet(name, to)`, `wb.add_sheet(name, *, at=None)`, `wb.set_sheet_state(name, "hidden")`; and on `Worksheet`: `ws.rename(new)`, `ws.remove()`, `ws.move(to)`, `ws.hide(*, very=False)`, `ws.show()`. A `Worksheet` keeps its relationship id: valid through rename, move and every other edit; after `remove` it raises `XlsxError("this sheet was removed")` |

**Rules.**

| Change | What follows | Source |
| --- | --- | --- |
| Rename | the new name follows the set 1 rules (31 characters, no `: \ / ? * [ ]`, unique ignoring case, a change of case alone is allowed). Rewritten: every formula (cells, shared masters, array `ref` text, names, cf / validation / table formulas, chart `c:f`), pivot cache `worksheetSource@sheet`, the sheet's names `localSheetId` untouched (an index). The prefix is quoted when Excel quotes it | quoting: oracle Q20 (blocking); holders: Q23 |
| Rename: links | a hyperlink's `location` follows the rename (deliberate: a link that goes nowhere after a rename is a defect; Excel's own behaviour is recorded in Q23) | decided, Q23 |
| Remove | refused for the last sheet and the last visible one. The sheet's part and its relationships go; a related part goes when nothing else relates to it (drawing, chart, comments, VML, threaded comments, table); a name scoped to the sheet goes and `localSheetId` of later ones decrements; a table of the sheet goes with its name; pivot cache definitions stay. References to the sheet become `#REF!` in front of the area (`Sheet2!A1:B2` -> `#REF!A1:B2`, the form `forms.tsv` already holds), in formulas, names, cf and validation formulas, chart `c:f`; a 3D span loses the sheet when interior, its end moves inward when the sheet is an end of the span, a span of one sheet becomes that sheet's own reference | proposed (Q21); parts: Q25 |
| Reorder / insert | `sheets` order, `localSheetId` of every name renumbered, `activeTab` and `firstSheet` follow the sheets, not the positions; 3D references keep their text and change their membership by tab order | proposed (Q22) |
| Remove: other effects | structured references to a table of the removed sheet (`T1[c]`, `[@c]`) become `#REF!` (M8); after removing the active sheet `activeTab`, `firstSheet` and `tabSelected` go to the next visible sheet to the right, else to the left (as hiding); a `workbookProtection lockStructure` is **not** a refusal (the library does not enforce protection, here or in piece 5) | proposed (Q21, Q24) |
| Hide / show | `state` of the record; hiding the active sheet moves `activeTab` and `tabSelected` to the next visible sheet to its right, else to its left; `veryHidden` accepted | proposed (Q24) |
| Cached values | recalculated (M6) with piece 2 present; before it set 1's stale rule | M6 |
| `app.xml` | `HeadingPairs` and `TitlesOfParts` dropped, as set 1's `add_sheet` | set 1 |

**Cost.** A rename or remove scans each sheet's bytes once for the old name (quoted or not); a sheet whose bytes lack
it is never parsed; only rows holding a reference to it are rewritten, shared groups by their master. Parts nobody
changed stay bytes.
**Refused.** `cannot remove the last sheet`, `cannot hide the last visible sheet`, a name that repeats or breaks a rule,
a sheet holding a slicer, a timeline or a pivot table the change would orphan (`move`/`hide` do not orphan, `remove` of a
pivot's sheet is allowed, its cache stays), a chartsheet or dialogsheet moved into a 3D span.
**Tests.** `rewrite` table (`tests/sheets.tsv`: formula, change, result) with one driver; a holders table over
`corpus/excel/budget.xlsx` (names, `_FilterDatabase`, print titles, chart, validation) for rename and remove, and a table
table (`Expenses`: structured references after a rename of the table or a removal of its sheet); the M3
completeness walk: every attribute or element of every corpus part that is, or may be, a reference is in
`holders.toml` as *rewritten*, *removed*, *refuses* or *not a reference*, else the test fails (the walk of
`FORMULA_ELEMENTS` of `formulas.rs`, widened); remove / reorder keep the package valid (reopen, every relationship
resolves, LibreOffice headless opens it); one CLI and one Python smoke.
**Oracle.** Blocking: Q20, Q21, Q22, Q25. Not blocking: Q23, Q24.

### 5. Piece 5: rows and columns

**Scope.** Insert and delete rows and columns on a worksheet; every reference follows. The riskiest piece: it builds M5,
the area and anchor holders of M3 (M7 for notes), and reads the geometry of every holder.

```rust
impl WorksheetMut<'_> {
    pub fn insert_rows(&mut self, rows: &str) -> Result<()>;      // "5:6": two new rows at 5 and 6, the old 5.. move down
    pub fn delete_rows(&mut self, rows: &str) -> Result<()>;
    pub fn insert_columns(&mut self, columns: &str) -> Result<()>;  // "C:D"
    pub fn delete_columns(&mut self, columns: &str) -> Result<()>;
}
pub fn rewrite_area(list: &str, home: &str, change: &Change<'_>) -> AreaChange;  // M2, for sqref and ref
pub enum AreaChange { Same, Changed(String), Removed }
```

The argument is the A1 row or column range of set 1 (1-based text, `5:6`, `C:D`), the way Excel's own Insert reads a
selection; typed forms take `(at, count)` 0-based. CLI `insert-rows FILE 5:6 [--sheet S] -o OUT`, `delete-rows`,
`insert-columns`, `delete-columns`; edit map `{"insert_rows": "5:6"}` (`sheet` as in set 1); Python
`ws.insert_rows("5:6")`, `delete_rows`, `insert_columns`, `delete_columns`.

**Shifting.** Let the change start at row `a` (0-based) with `n` rows. Every row `>= a` is renumbered (insert) or
the rows in `[a, a+n)` removed and the later ones renumbered (delete), at the byte level (M5): `row@r`, `c@r`, `spans`
unchanged for columns; columns shift the cells of each row and `cols` spans. An insertion costs the bytes below it
and the rows whose formulas changed.

**Reference rules** (formula references, defined names, cf / validation formulas, chart `c:f`, table formulas: all by M2
`rewrite` with `home` the holding sheet). For a reference to the changed sheet, rows `x` (0-based), proposed (Q26, Q27):

| Reference part | Insert at `a`, count `n` | Delete `[a, a+n)` |
| --- | --- | --- |
| a cell, or an endpoint | `x >= a` -> `x+n`, else same; `$` makes no difference | in the range -> the whole reference `#REF!`; `x >= a+n` -> `x-n` |
| an area `[x1, x2]` | `x1 >= a`: both `+n`; `x1 < a <= x2`: `x2+n` (it grows); `a > x2`: same (so an insertion right below a range does not extend it) | covered entirely -> `#REF!`; `x1` inside -> `x1 = a`, `x2-n`; `x2` inside -> `x2 = a-1`; spanning -> `x2-n`; before -> same; after -> `-n` |
| whole rows `r1:r2` | as an area | as an area |
| whole columns `A:C` | unchanged | unchanged |
| another sheet's reference | unchanged unless it names the changed sheet | same |
| a 3D reference `Jan:Dec!B2` across the changed sheet | proposed: unchanged text (Q27) | same |

Columns are the same with columns. The result is written as `move_references` writes it (`Sheet2!#REF!`, spelling of
untouched references kept). Anything that overflows 1,048,576 rows or 16,384 columns is refused first.

**Shared formulas (re-anchoring).** A group stays a group only when the change is **uniform** over it: every member
lies on one side of the change (no member removed, none straddling it), and for every reference part of the master,
over the offsets the group covers, the targets all fall on one side of the change (all moved by `n`, or none moved).
Then the master's `r`, `ref` and text are rewritten (relative text is rewritten as the master's cells, `rewrite` on the
master) and the members change only their `r`. Otherwise the group **dissolves** (set 1's mechanism: members become plain
formulas with their moved text, every row rewritten) before the rule applies to each. A table (`shared.tsv`) pins
uniform, straddling, partly deleted, and references into the inserted rows.

**Holders** (M3; `E` = exactly the reference rule above applied to the area, `sqref` lists treated range by range):

| Holder | Rule | Source |
| --- | --- | --- |
| Rows, columns | cells, `row` and `col` attributes (`ht`, `hidden`, `outlineLevel`, `collapsed`, `s`, `customFormat`) travel with their row or column; `cols` spans are cut and merged as `set_column_width` does; deleted rows and cells vanish with their `calcChain` entries (removed anyway) | Q34 |
| Inserted rows and columns | take the cell and row (column) formats of the row above (column to the left); empty cells otherwise; `outlineLevel` and `hidden` as that neighbour | proposed (Q34) |
| `dimension`, `rowBreaks`/`colBreaks` `brk@id`, `ignoredErrors`, `protectedRanges`, `dataConsolidate`, `cellWatches` | `E` (areas), breaks by the row or column id | Q33 |
| `mergeCell` | `E`, with insertion inside it growing it, and a merge reduced to one cell removed; a merge cut by a deletion shrinks | proposed (Q28) |
| Array formula and data table `ref` | insertion at or above the first row moves it, strictly inside is **refused**; a deletion covering it removes it, partly covering is **refused**; the cells' values move | proposed (Q29) |
| Spill ranges (`cm`) | the anchor moves; the extent is recomputed (piece 2); inserting through the spill is allowed | proposed (Q29) |
| Tables | rows inserted inside the body grow `ref` and `autoFilter@ref` and the new cells take `calculatedColumnFormula`; at or above the header row, or below the totals row, the table moves; columns inserted inside add `tableColumn`s named `Column1`...; columns deleted inside drop their `tableColumn`s, and structured references to them become `#REF!` (`Change::DeleteTableColumn`, M8); every column deleted removes the table (its cells stay as values); a change that deletes the header row, cuts it, or deletes the totals row alone is **refused** | proposed (Q30) |
| `conditionalFormatting@sqref`, `dataValidation@sqref`, x14 `xm:sqref` / `xm:f` | `E` per range; a rule with no range left is removed. A rule's formulas are stored **relative to the first cell of its `sqref`** (its top-left cell of the first range). Rule: (1) rewrite each formula as if it sat in the old first cell; (2) compute the new first cell (the first surviving range's top-left, after the change; a first range that is deleted or shrunk at its start hands the base to the next range or the new start); (3) if it differs from the old one, shift every relative reference of the formula by the difference, so each cell of the rule still reads the same cells. A rule whose base is deleted and has no range left is removed. A formula whose references cannot be re-based without leaving the grid becomes `#REF!` in that reference | proposed (Q31) |
| Names with a relative reference | a name's relative references are stored relative to cell A1 (Q11 confirms): rewritten by `E` as if the formula sat in A1, then, when the change deletes row 1 or column A (the only way A1's meaning moves), re-based by the difference as a cf formula is | proposed (Q11, Q31) |
| `autoFilter`, `sortState`, `filterColumn@colId`, `_xlnm._FilterDatabase`, `Print_Area`, `Print_Titles`, names | `E`; `colId` is an index inside the filter (a deletion of columns inside it drops its `filterColumn`); `_FilterDatabase` follows the filter | proposed (Q32) |
| Hyperlinks | `ref` by `E`, a deleted cell's link removed; `location` rewritten as a formula (deliberate, Q32) | Q32 |
| Panes and views | `xSplit`/`ySplit`, `topLeftCell`, `selection@activeCell`/`sqref` | proposed (Q33) |
| Comments, threads, VML | `comment@ref`, `threadedComment@ref`, `x:Row`/`x:Column` and `x:Anchor` rows and columns move with the cell; a deleted cell's note or thread is removed with its VML shape (the `persons` list stays) | proposed (Q35) |
| Drawing anchors (`twoCellAnchor`, `oneCellAnchor`, `absoluteAnchor`) | by `editAs`: `twoCell` stretches or moves, `oneCell` moves, `absolute` stays; a shape whose cells are all deleted is removed with its relationship | proposed (Q35) |
| Chart series (`c:f`) | rewritten as a formula; the cached `c:numCache` / `c:strCache` stay (Excel refreshes them on open) | proposed (Q35) |
| Pivot table `location`, cache `worksheetSource@ref` | moved or rewritten when the change leaves the pivot whole; **refused** when it cuts a pivot's location | Q36 |
| `customSheetViews`, slicers, timelines, `controls`, `oleObjects` | any change that would move something they hold is **refused**, named | decided |

**Cached values.** Recalculated as piece 2 does (M6). A value can legitimately change with a move when its formula reads
its own position or builds a reference from text: `ROW`, `COLUMN`, `ROWS`, `COLUMNS`, `OFFSET`, `INDIRECT`, `CELL`,
`INFO`, `ADDRESS`, `SHEET` and `SUBTOTAL`/`AGGREGATE` over rows hidden by a filter: the **position-dependent** set.
**Refused**, each with a plain message that names the way out: `rows 5:6 cut the array formula in D4:D8: clear it first`;
`the last 2 rows hold content (B1048575): Excel does not push content off the sheet`; the table, pivot and holder cases
above (`the table Expenses has its header in row 4: delete its rows from the table instead`); a chartsheet (`it holds no
rows`).
**Tests.** `rewrite` table `rows.tsv` (formula, change, result) with one driver, including cf / validation rows with a
multi-range `sqref` whose first range moves, shrinks at its start or is deleted (relative formula re-based), and a
relative name when row 1 is deleted; one scenario table over
`corpus/excel/budget.xlsx`, each row a change and the holder values expected from Q26 to Q35 (the Excel-saved result is
the golden file); `shared.tsv`; **two invariants over every corpus workbook**: (1) insert rows or columns of empty cells
at several positions, recalculate with piece 2: every cell's value is unchanged where it moved (blank rows add
nothing), for every cell that does not hold a position-dependent function (the set above, a list in the test); the
corpus cells that do (`SUM(OFFSET(E2,0,0,5,1))` of `stream.xlsx`) are asserted to their expected new value instead; (2) insert then delete the same rows: every formula, `ref` and `sqref` reads as it did; M3 completeness;
reopen / LibreOffice open; a `diff --align` pair (a workbook and the same with rows inserted by this piece: no cell change
but the inserted rows); one CLI and one Python smoke.
**Oracle.** Blocking: Q26 to Q35. Not blocking: Q36.

**As built (Excel's answers, Q26 to Q35, win over the proposals above).** `rows-columns.tsv` is the golden table, written from Excel's
files; where the library differs it says so in `DEVIATIONS` of the test.
- *References* (Q26, Q27): as the table; 3D references keep their text; a reference to deleted rows is `Sheet!#REF!`.
- *Conditional formats and validations* (Q31): the inserted rows or columns copy the format of the one before them, so an insertion
  right after a range grows its `sqref`; the formulas are stored relative to the **top-left cell of the bounding box** of the `sqref`
  (not of its first range); a block whose relative formulas stop reading what they read (a reference that does not move with its cell)
  is **cut into several rules**, one for each run of cells that read alike (`read_groups` of the formula crate), the cells that moved
  keep the original rule and priority, the others get new priorities. The same test keeps a shared formula group one.
- *Names* (Q32): a relative reference of a name is an offset and stays; only absolute parts follow. A filter whose header row is
  deleted goes with its name `_FilterDatabase` and the rows it hid show again; a `sortState` grows when rows are inserted at its first
  row; `filterColumn@colId` follows its column, one of a deleted column goes. Hyperlink `location` follows (a decision of this spec; Excel
  leaves it).
- *Arrays* (Q29): Excel refuses an insertion through a CSE array or a data table, and a deletion that cuts one (silently): refused
  here with a plain message; a dynamic array's spill range grows and shrinks.
- *Tables* (Q30): rows inserted inside the body or just above the totals row grow the table (and take the column formulas, and the
  formats of the row above); the totals row alone can be deleted (the table loses its totals); the header row cannot; a table whose
  cells all go goes with its part. Excel keeps one blank data row when every data row is deleted: this library refuses that. New columns
  inside a table are `Column1`... with a header cell of that name.
- *Panes and breaks* (Q33): a frozen split grows with rows or columns inserted before its edge, shrinks with those deleted, never below
  one; a split that is not frozen, the selections and the scroll position are left alone; a break goes with the row it is above.
- *Formats of new rows and columns* (Q34): the row above's height, outline level, style and the styles of its cells that differ from
  what their place has; its hidden state is not copied; a new column takes the style and outline level of the column to its left, and its
  width when the width was set, else the default width.
- *Drawings and notes* (Q35): a shape that stretches (`twoCell`) stretches, shrinks, or goes when all its cells go; `oneCell` shapes move
  and are never removed; `absolute` ones stay (Excel recalculates them from row heights, which this library does not know). A note's shape
  and a thread follow their cell, one whose cell is deleted goes with it; when every note goes, so do the comments part and the legacy
  drawing.
- *Not done*: the position-dependent invariant (insert, recalculate, compare values) waits for piece 2; Excel's filtered-list delete
  (it deletes the visible rows only) and its re-applying of a filter are not reproduced.

### 6. Piece 6: comments written

**Scope.** Notes (the `comments` part and the VML legacy drawing) and threaded comments (`threadedComments`,
`persons`, and the note copies Excel writes). Reading exists (set 1).

```rust
impl WorksheetMut<'_> {
    pub fn add_note(&mut self, cell: &str, author: &str, text: &str) -> Result<()>;
    pub fn add_thread(&mut self, cell: &str, author: &str, text: &str, at: Option<DateTime>) -> Result<()>;
    pub fn reply(&mut self, cell: &str, author: &str, text: &str, at: Option<DateTime>) -> Result<()>;
    pub fn edit_comment(&mut self, cell: &str, text: &str) -> Result<()>;            // a note's text, or a thread's first comment
    pub fn resolve(&mut self, cell: &str, resolved: bool) -> Result<()>;            // threads
    pub fn remove_comment(&mut self, cell: &str) -> Result<()>;                      // a note, or a whole thread
    pub fn remove_reply(&mut self, cell: &str, index: usize) -> Result<()>;
}
```

CLI `comment FILE add|thread|reply|edit|resolve|remove CELL [TEXT] [--author A] [--sheet S] [--at T] -o OUT`, edit map
`{"comment": "B2", "text": "...", "author": "Ann", "thread": true}`; Python `ws.add_note(cell, author, text)`,
`ws.add_thread(...)`, `reply`, `edit_comment`, `resolve`, `remove_comment`, `remove_reply`.

**Rules.**

- One note or one thread per cell (Excel's rule); adding to a cell that holds the other kind is refused naming it;
  `add_note` on a cell that holds a note replaces its text. Text only (a note's rich runs are not written).
- **Note**: `comments` part (created with its relationship and content type when absent): the author in `authors`
  (reused), `comment@ref authorId shapeId="0"` at its row-major place, text as one run in the run properties Excel
  writes (read from `corpus/excel/review.xlsx`: Tahoma 8, `color indexed="81"`); a VML shape of `ObjectType="Note"`:
  `Row`, `Column`, the hidden state, the default box (Excel's anchor is the cell's column + 1 to + 3 and its row - 1 to
  + 3, from `review.xlsx`; the box size is by column width in Excel, ours by column count: the display is checked in C2),
  shape ids `1024 * data + n` with `o:idmap data` the smallest unused integer of the workbook. `legacyDrawing` on the
  sheet at its schema position. Excel's own note defaults and the author prefix: oracle Q37.
- **Thread**: `threadedComments` part (`ref`, `dT` as `2026-11-23T09:10:00.00`, `personId`, `id`, `parentId`, `done`), the
  `persons` part (created: `person` with `displayName`, `userId` = the display name, `providerId="None"`), and **Excel's
  note copy** (so older Excel and this reader's `tc=` rule see one comment): an `authors` entry `tc={rootId}`, a
  `comment` with `xr:uid` = the root id and the text Excel writes (`[Threaded comment]`, the notice, `Comment:` and
  `Reply:` blocks; the corpus's French copy shows it is localized by the saving Excel, so the English text is
  oracle Q38) and a VML shape. Ids are GUIDs derived by hashing (author, cell, time, text) with a fixed namespace
  (UUID v5), never random. `dT` is an argument (`at`); without it the clock is read once per call, so only a call that
  passes `at` writes the same bytes twice (the determinism test passes it); the CLI and Python document that.
- `edit_comment` of a thread rewrites its first comment and the note copy; `resolve` sets `done` on the root;
  `remove_comment` of a thread removes its entries, its copy and its VML shape, and drops the `persons` entry nobody
  uses only when Excel does (Q38); the `comments` part and `legacyDrawing` go when empty (Q38).
- Refused: an empty text, a text over 32,767 characters, a cell outside the grid, `reply` or `resolve` on a cell with no
  thread, a chartsheet.
**Cost.** The comment parts of the sheet, its VML and the sheet's root child; rows are not touched.
**Tests.** Table of operations over copies of `corpus/excel/review.xlsx` and `threads.xlsx`: the parts after each, read
back by set 1's reader (`comments()`), plus golden XML of Q37 and Q38; determinism (two runs equal); one CLI and one
Python smoke. **Oracle.** Q37, Q38 not blocking the other pieces; C2 after the build.

### 7. Piece 7: names, tables, validation, conditional formats written

**Scope.** Create, change, remove; table resize and column rename. Reading comes first, in the same pull request (set 1
reads none of them).

```rust
impl Workbook {
    pub fn names(&self) -> Vec<DefinedName>;   // name, scope, refers_to (displayed), hidden, comment
    pub fn define_name(&mut self, name: &str, refers_to: &str, scope: NameScope<'_>, options: NameOptions) -> Result<()>;
    pub fn remove_name(&mut self, name: &str, scope: NameScope<'_>) -> Result<()>;
    pub fn rename_name(&mut self, from: &str, to: &str, scope: NameScope<'_>) -> Result<()>;   // formulas follow (M2)
}
impl WorksheetMut<'_> {
    pub fn tables(&self) -> Vec<Table>;
    pub fn add_table(&mut self, name: &str, range: &str, options: TableOptions) -> Result<()>;   // header row required
    pub fn resize_table(&mut self, name: &str, range: &str) -> Result<()>;
    pub fn rename_table(&mut self, from: &str, to: &str) -> Result<()>;
    pub fn rename_table_column(&mut self, table: &str, from: &str, to: &str) -> Result<()>;
    pub fn set_table_style(&mut self, name: &str, style: Option<&str>) -> Result<()>;
    pub fn set_totals_row(&mut self, name: &str, on: bool) -> Result<()>;
    pub fn remove_table(&mut self, name: &str) -> Result<()>;                        // the cells stay
    pub fn validations(&self) -> Vec<Validation>;
    pub fn set_validation(&mut self, range: &str, rule: Validation) -> Result<()>;
    pub fn remove_validation(&mut self, range: &str) -> Result<()>;
    pub fn conditional_formats(&self) -> Vec<ConditionalFormat>;
    pub fn add_conditional_format(&mut self, range: &str, rule: Rule, style: StylePatch) -> Result<()>;
    pub fn remove_conditional_format(&mut self, range: &str, priority: Option<u32>) -> Result<()>;
}
```

CLI: `names FILE [--json]`, `tables FILE [--json]`, the rest through the edit map (`{"define_name": "Rate", "refers_to":
"Budget!$B$15", "scope": "Budget"}`, `{"add_table": "Expenses", "range": "A4:F16"}`, `{"validation": "I4:I11", "type":
"whole", "between": [0, 500]}`, `{"conditional_format": "F4:F11", "rule": "cellIs", "operator": "lessThan", "value": "0",
"style": {"bold": true}}`); `inspect --json` lists them. Python: `wb.names`, `wb.define_name`, `ws.tables`,
`ws.add_table(...)`, `ws.set_validation(...)`, `ws.add_conditional_format(...)`, snapshots like `Comment`.

**Rules.**

- **Names**: letters, digits, `_`, `.`, `\`, not starting with a digit, not shaped like a cell reference (`A1`, `R1C1`,
  `R`, `C`), at most 255 characters, unique per scope ignoring case; a sheet-scoped name takes `localSheetId` = the
  sheet's position (piece 4 renumbers it); `refers_to` passes the syntax check; the `definedNames` list is kept sorted as
  Excel writes it; `_xlnm.*` names are read only. A new name dirties the cells whose formulas used it before it
  existed (`#NAME?` becomes a value). Q39.
- **Tables** (the part model and structural edits are M8, built in piece 4; this piece adds creation, resize and the API): the range's first row is the header: every header cell holds unique non-empty text (else refused naming the
  cell: Excel would repair); no overlap with another table, a merge, an array or spill range; a table part
  `xl/tables/tableN.xml` (first free `N`), its relationship, content type, the sheet's `tableParts` (count updated),
  `id` unique in the workbook, `name = displayName`, unique among tables and names, `autoFilter ref` over header and
  body, `tableColumn`s from the header texts, style `TableStyleMedium2` by default with the row stripes Excel writes
  (Q40). `rename_table_column` writes the header cell, the column and **every structured reference** to it (cells,
  `calculatedColumnFormula`, names, cf / validation formulas, charts) through M2 (`RenameTableColumn`), with the
  escaping of brackets, `#`, `'` and `@` in column names (Q41); `rename_table` likewise. `resize_table` keeps the header
  row and overlaps the old range; added columns get `Column1`... header text; new body rows take
  `calculatedColumnFormula`; cells outside a smaller table stay (Q41). `set_totals_row` writes the row below (refused
  when it is not empty) with `totalsRowFunction` and the `SUBTOTAL` cell formula Excel writes (Q40). `remove_table`
  turns structured references into plain ranges as Excel does (Q41).
- **Validation**: types `whole`, `decimal`, `list` (inline text up to 255 characters, or a range or name), `date`, `time`,
  `textLength`, `custom`; operators; `allowBlank`, input and error messages (titles 32 characters, messages 255), error
  style; the formula text passes the syntax check; written range by range in `sqref`; a rule on exactly the range of an
  existing one replaces it, a partly overlapping range is **refused** (Excel splits the old one; we do not), Q42.
- **Conditional formats**: `cellIs`, `expression`, `containsText` / `notContainsText` / `beginsWith` / `endsWith`,
  `duplicateValues` / `uniqueValues`, `top10`, `aboveAverage`, `colorScale` (2 and 3 colours), `dataBar` (the 2007
  form); the style becomes a `dxf` appended to `styles.xml` (reused when identical, like set 1's records); the
  new rule's `priority` is the largest plus one; `sqref` as above; unsupported kinds of existing rules are kept and
  listed read only (`kind: "other"`). Q43.
- All of them are holders of M3: piece 5's changes move or remove them, piece 4's follow renames.
**Refused.** The cases above, each with its message.
**Tests.** Per object, a table (action, expected XML fragment) from the Q39 to Q43 answers; a rename-table-column table
over `budget.xlsx`'s `Expenses` (structured references in `F5:F16`, `D17`, `F17`); reading every corpus workbook's
names, tables, validations and rules back equals the parts; M3 completeness gains the new holders; one CLI and one
Python smoke. **Oracle.** Q39 to Q43 not blocking other pieces; C4 after the build.

### 8. Piece 8: `oxoffice xlsx diff`

**Scope.** What changed between two versions of a workbook, for a review: sheets, cells (values and formulas),
comments, and merged ranges (set 1 reads them, so they cost a list compare). No oracle (nothing here is Excel's
behaviour); it reads through the set 1 API and depends on nothing else. No alignment, no style comparison: see below.

```rust
pub fn diff(old: &Workbook, new: &Workbook, options: &DiffOptions) -> Result<Diff>;
pub struct DiffOptions { pub sheets: Option<Vec<String>> }
pub struct Diff { pub sheets: Vec<SheetChange>, pub cells: Vec<CellChange>, pub comments: Vec<CommentChange>,
                  pub merges: Vec<MergeChange>, pub summary: Summary }
```

- **Sheets** are matched by `sheetId` (stable across renames), then by name: `added`, `removed`, `renamed`, `moved`,
  `state` (hidden / shown).
- **Cells** matched by address in matched sheets, an empty cell and a missing one the same. `kind`: `added`, `removed`,
  `value`, `formula`. A formula compares **R1C1-normalized** (references as offsets from the cell, so the members of a
  shared group and a formula filled down compare by meaning, and `D3` = `B3*C3` equals `D2` = `B2*C2` shifted); it is
  reported as read (displayed text). Values compare as cached: numbers equal to 15 significant digits, text exactly,
  errors by code. When the formula is equal and the cached value differs the change is `value` with
  `recalculated: true` (different producer, stale cache).
- **Comments** by cell: `added`, `removed`, `text` (note text or thread root), `reply_added`, `reply_removed`,
  `resolved`, `reopened`, author and date read from the model.
- **Merges**: added / removed ranges per sheet.
- **Output.** Text: per sheet `## name`, one line per change (`D2  value  12 -> 13`, `H2  formula  B2*C2 -> B2*C3`),
  a summary line. `--json` (schema 1): `{"schema": 1, "summary": {...}, "sheets": [...], "cells": [{"sheet": "Data",
  "ref": "D2", "kind": "value", "old": 12, "new": 13, "recalculated": false}], "comments": [...], "merges": [...]}`.
  CLI `diff OLD NEW [--sheet S]... [--json] [--exit-code]` (exit 0 unless `--exit-code` and differences, then 1); at
  most 100,000 changes are listed, the summary counts all. Python `oxoffice.xlsx.diff(old, new) -> Diff` with `.cells`,
  `.comments`, `.sheets`, `.merges`, `.summary`, `.to_json()`; `old` and `new` are `Workbook` or paths.
- Refused: a chartsheet's cells are not compared (listed as sheet only).
- **Row and column alignment** (rows inserted or deleted between the versions, so the cells below do not read as all
  changed) is **piece 5's**: it adds `--align auto|none` (Python `align=`) to `diff` once `InsertRows` / `DeleteRows`
  exist: rows aligned by longest common subsequence over row hashes of cached values and R1C1-normalized formulas,
  unmatched rows reported `rows_inserted` / `rows_removed`, the old formulas rewritten with those changes by M2 before
  comparing. Piece 8 ships no flag that does nothing.
**Tests.** Pairs built in the test from the corpus (edit one cell, a formula, a comment, rename and move a sheet, a
filled-down formula): expected change tables with one driver; two producers' copies of `review` give exactly the listed
differences (a table in the test: the cells where the producers' cached values or text spelling differ, empty for the
Excel copy against itself); one CLI and one Python smoke.

### Addition: reading column widths and row heights

Added on the user's request (#724). `set_column_width` and `set_row_height` write; users still read the XML to see
what a file holds. The readers give what the file stores, as Excel means it, and measure nothing (rendered sizes are
the render model's, #725).

- **Facade** (`Worksheet`): `sheet_format()` (default column width in characters and row height in points, `customHeight`,
  `zeroHeight`, outline levels); `column_dimensions()` (the `col` runs as written) and `column_dimension("B" | "A:C")`;
  `row_dimensions()` (the rows that write a height, a state, a level or a style) and `row_dimension("3" | "2:5")`;
  `hidden_rows()`. Several columns or rows that do not read alike are refused, not averaged. A sheet that holds no cells
  reads empty.
- **Width** is in characters, the unit `set_column_width` takes: the stored width less the padding of 5 pixels over a
  7-pixel digit, to two decimals; `stored_width` gives the file's value. A width set by the setter reads back as set when
  it is a whole number of pixels (`20`, `8.43`); one between two pixels reads as the pixel Excel stored (`12.3` is
  `12.29`). A `col` that writes a width without `customWidth` (an automatic fit, a column given a style) still gives
  it, with `custom_width` false; `None` means the file writes none and the default applies. `stored_width` is the file's
  value and exact; `width` is exact only for files written by `set_column_width` or by Windows Excel on Calibri 11 /
  Arial 10 (5 px padding on a 7 px digit), approximate (about 0.2 character) for another Normal font (a Mac column
  stored `24.6640625` is 148 px of a 6 px digit, 23.83 digits, and reads `24.0`; the Mac default `8.83203125` reads
  `8.14`) and low by about 0.7 for a producer that stores characters without padding.
- **Height** is the stored `ht` in points, `None` when absent; `custom_height` is `customHeight`.
- **Hidden by whom.** A hidden row is `Filter` when it is a data row (under the header row) of an autofilter that has a
  criterion, the sheet's or a table's, or of the filter range of a sheet whose `sheetPr filterMode` says a filter is
  applied (an advanced filter's `_FilterDatabase`), else `Manual` (by hand). A hidden row with an outline level is
  `Manual` always: Excel does not outline filtered rows, and a collapsed group hides it. The file does not record why a
  row is hidden, so a row hidden by hand inside a filtered range reads as `Filter`; an autofilter with buttons and no
  criterion hides nothing by itself. `SUBTOTAL` 1 to 11 leave out `Filter` rows only, 101 to 111 every hidden row.
  Rows a sheet with `zeroHeight` hides by not writing them are not listed (`SheetFormat::zero_height` says so);
  `row_dimension` reads such a row hidden, `Manual`. `RowDimension` has `row` and `last` as `ColumnDimension` has
  `first` and `last`. Python takes A1-style labels and gives 0-based indexes, as `cell("F3").row` does.
- **CLI** `oxoffice xlsx grid FILE [--sheet S]... [--json]`: per sheet the defaults, the column runs (letters) and the
  rows (from 1). **Python**: `Worksheet.sheet_format`, `column_dimensions`, `column_dimension(...)`, `row_dimensions`,
  `row_dimension(...)`, `hidden_rows`, 0-based as the rest of the binding.

### Not in this set

(Sorting, filtering, hidden rows and columns, merges and fitting a column are the section "Addition: sheet layout, filter and sort" below.) `LAMBDA` and its helpers, statistics, financial and engineering functions beyond tier 1, iterative calculation, external
references, data tables (`what-if`), copy and cut / paste of ranges, sheet copy,
pivot table creation, charts, a per-sheet theme, the
render (#725), the diff of names, tables, validation, conditional formats and styles (`--styles`), and a diff option that hides
recalculated values (`--ignore-recalculated`): not planned now.

## Plan

| Piece | Pull request | Content | Needs | Checked by |
| --- | --- | --- | --- | --- |
| 1 | `docs(spec)` | this spec, `oracle-724.md` | | review |
| 2 | `feat(xlsx): evaluate formulas` | M1, M4, M6, `oxoffice-xlsx-calc` (core, no functions beyond a test stub), recalculation, `calc`, spill mechanism | blocking Q1 to Q7 | section 2 tests; corpus recompute against Excel's values |
| 3 | `feat(xlsx): tier-1 functions` | the 84 functions, golden tables | 2; Q12 to Q19 | group tables, arity and corpus gates |
| 4 | `feat(xlsx): rename, remove, move and hide sheets` | M2 (module and skeleton), M3 (shape of `holders.toml`; formula, name and table holders), M8 (table model), M9, the workbook part's list edits | blocking Q20 to Q22, Q25 | rewrite table, holders walk, reopen |
| 5 | `feat(xlsx): insert and delete rows and columns` | M2 (grid rules), M3 (areas, anchors), M5, M7 read and shift, `diff --align` | 4; blocking Q26 to Q35 | scenario table on `budget.xlsx`, two invariants |
| 6 | `feat(xlsx): write notes and threaded comments` | M7 write, parts | 5 (M7) | golden XML from Q37, Q38 |
| 7 | `feat(xlsx): write names, tables, validation and conditional formats` | read and write APIs; table creation and resize on M8; `RenameName` | 4 (M2, M3, M8); Q39 to Q43 | per-object tables, rename-table-column table |
| 8 | `feat(xlsx): diff` | `diff`, CLI, Python | none | pairs table |

Docs, each piece: the README read / edit examples for its surface and `docs/ARCHITECTURE.md` for `oxoffice-xlsx-calc`
(piece 2) and M2 / M3 (piece 4); set 1's `LIMITATIONS` rule applies (one file per case, with its issue). The first
commits of pieces 2 to 5 each carry the table of their Excel answers as the golden file; this spec adds only its index
row in `specs/README.md`.

**Checks of built files** (the Mac, after each piece builds; not part of this spec's merge): C1 piece 2 and 4, C2
piece 6, C3 piece 5, C4 piece 7 in `oracle-724.md`: Excel opens every output without a repair prompt and shows the
expected values.

## Decided with the spec

1. **Tier 1 is 84 functions** (section 3), chosen from the corpus, the skills' examples and the issue; later tiers
   are separate pull requests.
2. **Automatic recalculation by default, manual on request**, as Excel; skipped cells keep old values and make Excel
   recalculate on open (`fullCalcOnLoad` only then).
3. **`calcChain.xml` is removed, never rewritten.**
4. **Rows and columns are named like Excel's selection** (`5:6`, `C:D`), 1-based as every A1 string; typed forms are
   0-based.
5. **An unmodelled holder is refused, not left stale** (M3 completeness test).
6. **Hyperlink `location` follows renames and row changes** whatever Excel does (Q23, Q32 record it).
7. **A shared formula stays shared only when a change is uniform over it**, else it dissolves (set 1's mechanism).
8. **`rename_sheet`, `remove_sheet` and the other sheet calls keep a Python `Worksheet`'s relationship id**; a removed
   sheet's handle raises.
9. **Beyond the issue's wording, proposed here and kept unless the review of this spec cuts them**: the `calc` checking
   command, `set_table_style` and `set_totals_row`, writing `dataBar` and `colorScale` rules, `LET` and `TRANSPOSE` in
   tier 1, the diff's merges and (in piece 5) its alignment.
10. **Table part model in piece 4 (M8)**, so pieces 5 and 7 are parallel; piece 4 grows by one typed part and its
    splice writer, not by an API.

## Addition: sheet layout, filter and sort

Added by [#724](https://github.com/oxoffice-dev/oxoffice/issues/724) after the spec above (code name s9): the everyday
layout of a sheet, which a user does by hand in the first minute of a workbook. Set 1 writes widths, heights and a
freeze; this adds merges, hiding, outlines, split panes, the autofilter with its criteria, sorting, and fitting a
column to its content. Four new pieces, numbered after the eight above: **9** layout, **10** filter and sort
(two pull requests, **10a** filter and **10b** sort), **11** autofit. Every Excel rule below that is not read in
ECMA-376 or the code is *proposed (Ln)*: `L1` to `L29` are in `handoff/xlsx2/kits/layout-questions.md` (one kit, same
rules as the other questions), and the same rule as above applies: implemented as proposed until the answer lands,
the answer wins, and a piece does not merge while a question marked *blocking* for it is open.

**What exists, what is left.**

| Area | Set 1 and the pieces above | The reader pull request (`feat/xlsx-read-widths-heights`, in review: its names are the ones used here and may change) | Left for this addition |
| --- | --- | --- | --- |
| Column width, row height | `set_column_width`, `set_row_height` (above 0), stored as Excel stores them | `sheet_format()`, `column_dimensions()`, `row_dimensions()`, `hidden_rows()` with `HiddenBy::{Manual, Filter}`, outline level, `collapsed`, `bestFit`, `customWidth` / `customHeight` | write `hidden`, outline level, `collapsed`; reset a width or height to automatic; the sheet's default width and height; `outlinePr` (summary below / right: read and write, the reader gives no field for it) |
| Panes | `freeze_panes(cell)` and its removal; selections | none (the render reads the frozen pane for itself) | read `panes()`; a split that is not frozen; remove any pane |
| Merges | `merged_ranges()`; an edit of a covered cell refused; merges kept over edits; piece 5 moves them; piece 8 diffs them | none | write: merge, unmerge |
| Autofilter, sort | kept as bytes; piece 5 moves `autoFilter`, `sortState`, `_FilterDatabase`; piece 7 owns a table's header names and style | `HiddenBy::Filter` is inferred from a criterion on the range (a row hidden by hand inside a filtered range reads as filtered: the file does not tell them apart) | read and write the filter and its criteria, apply it by hiding rows, sort |
| Fit to content | `bestFit` is dropped by a width set by hand | reads `bestFit` | write a width from the content (piece 11) |

### 9. Piece 9: layout

**Scope.** Merge and unmerge; hide and show rows and columns; group, ungroup, collapse and expand; the dimensions the
reader reads but nothing writes; panes beyond the freeze. One pull request. Builds on the `cols` splice of set 1
(`set_column_width` becomes one case of a general `cols` patch) and on the staged rows of M5.

```rust
impl WorksheetMut<'_> {
    pub fn merge_cells(&mut self, range: &str, across: bool) -> Result<Merged>;      // "A1:C2"; across: one merge per row
    pub fn unmerge_cells(&mut self, range: &str) -> Result<Vec<CellRange>>;           // the merges removed
    pub fn hide_rows(&mut self, rows: &str) -> Result<()>;      pub fn show_rows(&mut self, rows: &str) -> Result<()>;       // "3:5"
    pub fn hide_columns(&mut self, columns: &str) -> Result<()>; pub fn show_columns(&mut self, columns: &str) -> Result<()>; // "B:D"
    pub fn group_rows(&mut self, rows: &str) -> Result<()>;     pub fn ungroup_rows(&mut self, rows: &str) -> Result<()>;     // level +1 / -1
    pub fn group_columns(&mut self, columns: &str) -> Result<()>; pub fn ungroup_columns(&mut self, columns: &str) -> Result<()>;
    pub fn set_row_outline_level(&mut self, rows: &str, level: u8) -> Result<()>;    // 0 to 7, the direct form
    pub fn set_column_outline_level(&mut self, columns: &str, level: u8) -> Result<()>;
    pub fn collapse_rows(&mut self, rows: &str) -> Result<()>;  pub fn expand_rows(&mut self, rows: &str) -> Result<()>;
    pub fn collapse_columns(&mut self, columns: &str) -> Result<()>; pub fn expand_columns(&mut self, columns: &str) -> Result<()>;
    pub fn set_outline_summary(&mut self, below: bool, right: bool) -> Result<()>;   // sheetPr/outlinePr
    pub fn reset_column_width(&mut self, columns: &str) -> Result<()>;               // back to the sheet's default
    pub fn reset_row_height(&mut self, rows: &str) -> Result<()>;                    // `ht` and `customHeight` removed
    pub fn set_default_column_width(&mut self, width: f64) -> Result<()>;            // characters, above 0
    pub fn set_default_row_height(&mut self, height: f64) -> Result<()>;             // points, above 0: `customHeight` on
    pub fn split_panes(&mut self, x: f64, y: f64) -> Result<()>;                     // points from the top-left of the window
    pub fn remove_panes(&mut self) -> Result<()>;                                    // a freeze or a split
}
impl Worksheet<'_> { pub fn panes(&self) -> Result<Option<Panes>>; }
pub struct Merged { pub merges: Vec<CellRange>, pub cleared: Vec<CellRef> }   // what was written, the cells that held content
pub enum Panes { Frozen { rows: u32, columns: u32, top_left: CellRef }, Split { x: f64, y: f64 } }  // read from the first sheetView
```

| Surface | Spelling |
| --- | --- |
| CLI | `merge FILE RANGE [--across] [--sheet S] -o OUT` (prints `3 cells lost their values (B1, C1, B2)` on stderr), `unmerge FILE RANGE`, `rows FILE ROWS ACTION` and `columns FILE COLUMNS ACTION` with `ACTION` one of `hide`, `show`, `group`, `ungroup`, `collapse`, `expand`, `level N`, `reset` (height or width back to automatic), `height H` or `width W` (set 1's, now in one place); `outline FILE --summary-below true\|false --summary-right true\|false`; `panes FILE freeze B2\|split X Y\|remove`; `grid --json` (the reader's) gains `"panes"` and the `summary_below` / `summary_right` fields (schema 1, additive) |
| Edit map | `{"merge": "A1:C2", "across": false}`, `{"unmerge": "A1:C2"}`, `{"rows": "3:5", "hidden": true}`, `{"rows": "3:8", "group": true}` (`false` ungroups), `{"rows": "3:8", "collapse": true}`, `{"rows": "3:8", "level": 2}`, the same for `columns`; `height` and `width` as set 1, `{"rows": "3:5", "reset": true}`; `{"panes": "split", "x": 120, "y": 40}`, `{"panes": null}` removes any; `{"freeze": "B2"}` as set 1. An entry may hold `height` or `width` with `hidden` (applied together, one write) |
| Python | `ws.merge(range, *, across=False) -> list[str]` (the cells that lost content), `ws.unmerge(range)`, `ws.hide_rows(rows)`, `ws.show_rows`, `ws.hide_columns`, `ws.show_columns`, `ws.group_rows`, `ws.ungroup_rows`, `ws.collapse_rows`, `ws.expand_rows`, the same for columns, `ws.set_outline_level(rows_or_columns, level)` (a row span or a column span, told by its spelling as `set_column_width` does), `ws.set_outline_summary(below=True, right=True)`, `ws.reset_column_width`, `ws.reset_row_height`, `ws.default_column_width = w`, `ws.default_row_height = h`, `ws.split_panes(x, y)`, `ws.remove_panes()`, `ws.panes -> Panes \| None` (a snapshot) |

**Rules: merges.** *Proposed (L1 to L5)* unless a source is named.

| Case | Rule | Source |
| --- | --- | --- |
| Value | the top-left cell keeps its content; the other cells lose value and formula (an empty cell stays as it is, a cell with only a style keeps its style); `Merged::cleared` lists those that held content and the CLI and Python say so, so a merge never discards silently | proposed (L1) |
| Style of the other cells | untouched (no style is copied or invented); the same on `unmerge`: the cells keep what they have, nothing is spread from the top-left cell | proposed (L2) |
| Shape | a range of at least two cells, inside the grid, at most 1,048,576 rows x 16,384 columns; `across` makes one merge per row of the range (a single-row range is the plain merge); a one-cell range is **refused** (`a merge covers at least two cells`) | proposed (L3) |
| Existing merges | the same range again: nothing staged. A range that contains whole merges **absorbs** them (they go, the new one is written). A range that cuts a merge (shares cells with it and does not contain it) is **refused**, naming the merge: `B1:C2 is merged and A1:B1 cuts it: merge A1:C2 or unmerge B1:C2 first` | proposed (L3) |
| `unmerge` | removes every merge the range touches whole or in part (Excel unmerges what the selection covers); none to remove stages nothing; `mergeCells@count` is kept true and the element goes when empty | proposed (L3) |
| Arrays and spills | **refused** when the range touches any cell of an array formula's `ref` (a data table too), a spill range as piece 2 knows it (the stored `ref` before piece 2), or a cell another formula's spill would need (then Excel shows `#SPILL!`); the message names the formula's cell and says to clear it first | proposed (L4) |
| Tables | **refused** when the range touches a table (header, body, totals row): Excel does not merge inside a table; `unmerge` is free | proposed (L4) |
| Autofilter | a merge may not span more than one row of a sheet autofilter's body (a filter would hide part of it): **refused**; in the header row, and outside the range, allowed | proposed (L4, L17) |
| Pivot location, `customSheetViews`, slicers | **refused**, named, as piece 5 does | decided |
| Notes, threads, hyperlinks, validations, conditional formats in the other cells | a note, thread or hyperlink in a cell that would lose its content is **refused**, naming the cell (nothing is dropped unseen; the answer may allow it); validations and conditional formats are range holders and stay | proposed (L5) |
| Cached values | the formulas that read a cleared cell are dirty (M6); before piece 2, set 1's stale rule | M6 |
| Writing | `mergeCells` at its schema position (after `sheetData`, `sheetCalcPr`, `sheetProtection`, `protectedRanges`, `scenarios`, `autoFilter`, `sortState`, `dataConsolidate`, `customSheetViews`; before `phoneticPr`, `conditionalFormatting`, `dataValidations`, `hyperlinks`), `count` kept; the merges keep the order they were written in, new ones last | ECMA-376 18.3.1.55, 18.3.1.99 |

**Rules: hidden rows and columns.** The width and height are never lost by hiding: hide sets `hidden`, show removes it.

| Case | Rule | Source |
| --- | --- | --- |
| Hide a column | the `col` runs are cut as `set_column_width` cuts them; `hidden="1"` is set and a width kept (a run with no width gets the sheet's default stored width and `customWidth` as Excel writes it: L6); style, outline level and `collapsed` kept | proposed (L6) |
| Hide a row | `hidden="1"` on the row, written when the row is missing (no cells); `ht`, `customHeight`, the row style and the outline level kept | proposed (L6) |
| Show | `hidden` removed; a row or `col` run left saying nothing (no cells, no attribute) is **removed**, so hide then show gives back the original bytes, **except on a `zeroHeight` sheet where the row element is kept** (see the next row: there the absence of the element is what hides); `customWidth` is not removed (it may have been there before) | proposed (L6) |
| `zeroHeight` sheet (`sheetFormatPr`, rows the file does not list are hidden) | `show_rows` writes the row element without `hidden` (and keeps it when it says nothing else); `hide_rows` removes the element of a row that has no cells and says nothing else, else sets `hidden="1"`; columns are not concerned | proposed (L10) |
| Rows hidden by a filter | `show_rows` on a row the reader reports `HiddenBy::Filter` is **refused**: `row 7 is hidden by the filter on Data!A1:D20: clear the criterion (clear_filter) or reapply it`; a row hidden by hand (including inside a filter range with no criterion) is shown | decided |
| Last visible | hiding every row or column of the sheet is allowed (Excel allows it) | proposed (L7) |
| Width and height 0 | `set_column_width(.., 0)` and `set_row_height(.., 0)` stay **refused**, the message now saying `use hide_columns` / `hide_rows` (Excel's 0 hides and forgets the old size on unhide: whether it does is L7, so no equivalence is written) | decided, L7 |
| `SUBTOTAL` | `SUBTOTAL` 101 to 111 over hidden rows and 1 to 11 over filtered ones change with this: `Source` gains `row_hidden(sheet, row) -> Option<HiddenBy>` (the spec of pieces 2 and 3 does not read hidden rows: if they landed without it, this piece adds it and the golden rows of `SUBTOTAL` over hidden, filtered and collapsed rows) and every call here marks the `SUBTOTAL` / `AGGREGATE` cells over a toggled row dirty (the position-dependent set of piece 5) | M6 |

**Rules: outlines.** An outline level is a row or column attribute, 0 to 7 (Excel's 8 levels counting the base).

| Case | Rule | Source |
| --- | --- | --- |
| Group | `outlineLevel` +1 on every row or column of the span; a span already at 7 is **refused** (`rows 3:5 are at level 7, the deepest Excel groups`); `set_*_outline_level` writes a level directly (the CLI `level`) | proposed (L8), ECMA-376 18.3.1.73 |
| Ungroup | `outlineLevel` -1, 0 stays 0; ungrouping a row that holds a collapsed group's hidden rows to level 0 shows it, and a `collapsed` flag that no longer has a group is removed | proposed (L8) |
| Summary position | `sheetPr/outlinePr summaryBelow` and `summaryRight` (both true when absent) say which row or column carries the `collapsed` flag: the one after the group, or before it when false; `set_outline_summary` writes them (`sheetPr` and `outlinePr` made at their place when missing) and the reader's `SheetFormat` gains `summary_below` and `summary_right` | ECMA-376 18.3.1.31, L8, L9 |
| Collapse | the group is the maximal run of rows (columns) with level at least *k* around the span, *k* the least level in the span, and at least 1; every row of the run is hidden, and the summary row (the neighbour of the run with a lower level, below or above as `summaryBelow` says; none at the edge of the sheet: the flag is written nowhere) gets `collapsed="1"`. A nested group stays as it was inside, so expanding the outer one leaves a collapsed inner one collapsed | proposed (L8) |
| Expand | the run's rows with level *k* are shown and the summary row's `collapsed` goes; rows of a deeper group whose own summary is `collapsed="1"` stay hidden; a row the sheet's filter criteria hide (the run lies in a filtered range) stays hidden: the filter is evaluated for it, as 10a applies it | proposed (L8) |
| Sheet counters | `sheetFormatPr outlineLevelRow` and `outlineLevelCol` are rewritten to the deepest level in the sheet after every call here (Excel draws its outline gutter from them); piece 5's deletion calls the same function | proposed (L8) |
| Rows with only an outline | a missing row is written for a level and its element goes when the level returns to 0 and it says nothing else | as hide |

**Rules: dimensions and panes.**

- `reset_column_width` removes `width`, `customWidth` and `bestFit` of the run (a run that then says nothing but a style keeps
  its style; one that says nothing goes), `reset_row_height` removes `ht` and `customHeight`. This is Excel's row autofit
  as well: a row without `ht` is measured when the file is opened (the render's F4 does the same); L29 asks whether Excel
  re-measures a row that has a stale `ht` without `customHeight`, which decides whether a text edit must reset the row.
  Hidden, outline and style stay.
- `set_default_column_width(w)` writes `defaultColWidth` with set 1's stored form (the padding and the pixel rounding of
  `stored_column_width`, to be replaced by #725's digit-width rule where that lands); `set_default_row_height(h)` writes
  `defaultRowHeight` with `customHeight="1"` (without it Excel measures the font instead: F4 of the render spec).
- `split_panes(x, y)`: `xSplit` and `ySplit` in twentieths of a point (x and y in points, at most the window: no limit is
  written), `state="split"` is **not** written (the absence is a split), the `pane` and `selection` elements Excel writes for a split
  (its `activePane`, `topLeftCell` and selections: L11); a split at a cell needs the column widths in points, which are
  #725's `SheetGeometry` (the Mac's model), so `split_panes_at(cell)` is left until piece 2 of #725 lands and not planned
  here. A frozen pane is replaced and a split is replaced; one of the two axes may be 0 (a one-way split).
  *Proposed (L11).* `freeze_panes` keeps set 1's behaviour, **including** that removing leaves a split; `remove_panes`
  removes both, the selections of the panes that go with them.
- `panes()` reads the first `sheetView` (the others are kept and not reported): `Frozen { rows: ySplit, columns: xSplit,
  top_left }` for `state` `frozen` and `frozenSplit`, `Split { x, y }` in points otherwise; none when there is no `pane`.

**Holders.** All of them already exist in piece 5's table (merges `E`, `row` and `col` attributes travel with their rows
and columns, `pane` and selections follow). The one new rule: a *hidden* or *collapsed* attribute is never touched by
piece 5's insertion except as the neighbour's (piece 5, "Inserted rows"), so an inserted row between two rows of a
collapsed group is hidden.

**Cost.** Rows of the span only (a `cols` patch is the run list); no cell is parsed except for `merge` (the covered cells
and the table, array and spill checks: the used range of the range's rows).
**Refused**, with the plain message naming the way out: the cases above; a chartsheet, a dialogsheet or a macrosheet
(`it holds no rows`, as set 1); a span beyond the grid; more than 100,000 rows in one call (as `set_row_height`).
**Tests.** One table per family with one driver: `layout/merge.tsv` (setup cells, call, expected cells, `mergeCells` and
`Merged::cleared`, one row per refusal), `layout/hide.tsv` (hide, show, round trip equals the original bytes, filter-hidden
refusal, `zeroHeight`), `layout/outline.tsv` (group, ungroup, nested collapse and expand, summary above, level 7,
counters), `layout/panes.tsv` (freeze, split, remove, read); the Excel answers L1 to L11 are copied into them as the
golden rows; every corpus workbook with a merge, a hidden row, an outline or a pane is read, written back unchanged
(unmerge then merge the same range, hide then show, group then ungroup): every such row first asserts the middle state (the `mergeCells`, `hidden` or `outlineLevel` it must hold, different from the start) and then that the end equals the start, so a call that does nothing fails the row; `SUBTOTAL` over hidden rows (the 8 `SUBTOTAL` formulas of the corpus) before and after; a piece 5 pair (insert rows into a collapsed group); one
CLI and one Python smoke.
**Oracle.** Blocking: L1, L3, L4, L6, L8. Not blocking: L2, L5, L7, L9 to L11, L29. Check C5 after the build.

### 10. Piece 10: filter and sort

Two pull requests because they depend on different pieces and share only the model of the filter and its sort state:
**10a** reads the autofilter and its criteria, writes `Values`, `Custom` and `Blanks` and the hiding of rows; **10b** sorts. A table's own filter and
sort buttons, and everything about the table's columns (header names, style, totals row, the `showButton` of a column) are
**piece 7's**: this piece takes a table as a *target* of the same calls and writes only the `autoFilter` and `sortState` of
its part through M8; it does not create tables, rename columns or draw anything of a table.

```rust
pub enum Target<'a> { Range(&'a str), Sheet, Table(&'a str) }   // Range: sort only; Sheet: the sheet's autofilter; Table: a table's
pub enum Col<'a> { Letter(&'a str), Header(&'a str) }           // "C", or the text of a header cell (unique, else refused)
```

#### 10a. Filter

```rust
impl Worksheet<'_> {
    pub fn autofilter(&self, target: Target<'_>) -> Result<Option<AutoFilter>>;
}
pub struct AutoFilter { pub range: CellRange, pub columns: Vec<ColumnFilter>, pub sort: Option<SortState> }
pub struct ColumnFilter { pub column: u32, pub header: Option<String>, pub criterion: Criterion }   // column: 0-based, in the sheet
pub enum Criterion {
    Values { values: Vec<Value>, blanks: bool },                       // the dropdown's checked items; a date by its day
    Custom { first: Comparison, second: Option<(Join, Comparison)> },  // equals, not equals, >, >=, <, <=, begins, ends, contains, not contains
    Blanks, NonBlanks,
    Other { kind: String },                                            // top 10, averages, colour, icon, date filters: read, kept, listed, not written
}
pub struct Comparison { pub operator: Operator, pub operand: Value }  // Operator: Equal, NotEqual, Less, LessEqual, Greater, GreaterEqual, BeginsWith, EndsWith, Contains, NotContains
pub enum Join { And, Or }
pub struct FilterOutcome { pub shown: u32, pub hidden: u32 }          // data rows after the call

impl WorksheetMut<'_> {
    pub fn set_autofilter(&mut self, range: &str) -> Result<()>;      // first row = header; no criterion, no row hidden
    pub fn remove_autofilter(&mut self, target: Target<'_>) -> Result<()>;      // criteria gone, rows shown
    pub fn set_filter(&mut self, target: Target<'_>, column: Col<'_>, criterion: Criterion) -> Result<FilterOutcome>;
    pub fn clear_filter(&mut self, target: Target<'_>, column: Option<Col<'_>>) -> Result<FilterOutcome>;  // one column, or all
    pub fn reapply_filter(&mut self, target: Target<'_>) -> Result<FilterOutcome>;
}
```

| Surface | Spelling |
| --- | --- |
| CLI | `filter FILE set RANGE`, `filter FILE show` (prints the range, criteria, hidden rows; `--json` schema 1), `filter FILE remove`, `filter FILE where COLUMN CRITERION` with `CRITERION` one of `--values "a,b" [--blanks]`, `--equals V`, `--not-equals V`, `--gt V`, `--ge V`, `--lt V`, `--le V` (up to two joined by `--and` / `--or`), `--begins V`, `--ends V`, `--contains V`, `--not-contains V`, `--blanks-only`, `--non-blanks`; `filter FILE clear [COLUMN]`, `filter FILE reapply`; every one takes `--table NAME` for a table's filter and `--sheet S`, `-o OUT`; `COLUMN` is a letter or `--header TEXT` |
| Edit map | `{"autofilter": "A1:F20"}`, `{"filter": "C", "values": ["a", "b"], "blanks": false}`, `{"filter": "C", "gt": 100, "and_lt": 500}`, `{"filter": "C", "clear": true}`, `{"filter": null}` removes, each with optional `"table"` |
| Python | `ws.set_autofilter(range)`, `ws.autofilter(table=None) -> AutoFilter \| None`, `ws.set_filter(column, criterion, *, table=None) -> FilterOutcome`, `ws.clear_filter(column=None, *, table=None)`, `ws.reapply_filter(table=None)`, `ws.remove_autofilter(table=None)`; `column` is `"C"` or `("header", "Amount")`; `criterion` is a small class family (`Values([...], blanks=False)`, `Compare(">", 100)` with `and_` / `or_`, `Blanks()`, `NonBlanks()`) with `Other` read only |

**Rules.** *Proposed (L12 to L19)* unless a source is named.

| Case | Rule | Source |
| --- | --- | --- |
| Where it lives | the sheet's `autoFilter` (one per sheet) or the table part's `autoFilter` (M8); the written `ref` covers the header and the body; a `filterColumn@colId` is the column's index inside it; at most one `filterColumn` per column, in column order | ECMA-376 18.3.1.2 |
| `set_autofilter` | the first row of the range is the header, the range has at least one column; **refused** when the sheet already has an autofilter (`Data!A1:D20 has a filter: remove it first`), when the range touches a table (`a table has its own filter: use the table`), when a merge spans several body rows (as for a merge), when the range is a chartsheet's. Writes `autoFilter@ref`, and the hidden defined name `_xlnm._FilterDatabase` (`localSheetId` = the sheet, the absolute range) through piece 7's names list, as Excel does; a table's filter has no such name | proposed (L18) |
| `remove_autofilter` | the element, the `_FilterDatabase` name and every hidden row of its body (hidden by hand inside it too: the file does not tell them apart, and Excel shows all when the filter goes) **except the rows a collapsed outline hides**, which stay hidden with their `collapsed` flag | proposed (L18, L16) |
| Which values the criteria read | the value of each body cell **as the sheet shows it**: a formula's current value (piece 2 keeps it; stale ones: see below), a number through its number format. Values lists compare the displayed text, ignoring case, and match what `filter@val` holds (`filter` has only `val`); a date-formatted column writes one `dateGroupItem` per chosen day (a child of `filters`, with `dateTimeGrouping="day"`); blanks are `filters@blank="1"` (an attribute of `filters`, not of `filter`) and an empty text from a formula counts as blank | proposed (L12) |
| Custom comparisons | numbers compare as numbers, text through **functions-A's criteria matcher** (`COUNTIF`'s: case-insensitive, `*` `?` `~`, operators), so `begins with x` is `equal` `x*`, `contains` `*x*`, `not contains` `notEqual` `*x*` as the file stores them; booleans and errors match only themselves; a text cell never satisfies a numeric comparison; the empty cell satisfies only `notEqual` and the blank criteria | proposed (L13) |
| `Blanks` and `NonBlanks` | `filters blank="1"` with no `filter` child, and `customFilter notEqual " "` (Excel's own spelling of "non-blanks"); the difference with a space text is read in L13 | proposed (L13) |
| Top and bottom, averages, colour, icon and date filters (`top10`, `dynamicFilter`, `colorFilter`, `iconFilter`, a `dateGroupItem` above the day) | **not written, later** (maintainer's cut: a top 10 needs the other columns' order of evaluation, an average the whole column, a colour filter the fill after conditional formats, a date filter the clock; L14 and L15 stay in the kit for that later pull request). Read as `Other`, kept byte for byte, and counted in the outcome; a call that would reapply or clear while one is present **refuses** that filter alone (`column C has a colour filter: clear it from Excel, or clear_filter(C)`), `clear_filter` of that column removes it | decided |
| Applying | `set_filter`, `clear_filter` and `reapply_filter` end with the application: each body row is shown when it passes **every** column's criterion and hidden otherwise (`hidden="1"` on a written row, a row created when missing); all body rows are re-evaluated, a row hidden by hand that passes becomes visible; **a row hidden by a collapsed outline stays hidden** (a body row with an outline level in a run whose summary row carries `collapsed="1"`: it is never shown by the filter, and the `collapsed` flags and levels are never changed by it); rows outside the range and the header never change. A criterion cannot be written without being applied: the file would hold a filter and rows that disagree | proposed (L16) |
| Editing after a filter | an edit of a cell does **not** change the hidden rows (Excel keeps them until Reapply); `reapply_filter` is the call. | proposed (L16) |
| Stale values | any call that evaluates a criterion (`set_filter`, `reapply_filter`, `clear_filter` while other criteria remain) reads the **current** value like sort's key: a stale value is calculated first (automatic mode); a body cell of a criterion's column whose value is skipped (unknown function), or stale in manual mode, is **refused**, naming it: the rows would be hidden on a guess | decided |
| Cached values | `SUBTOTAL` 1 to 11 and 101 to 111 and `AGGREGATE` over the toggled rows are dirty (piece 9's hook); a hidden row's own formulas are unaffected | M6 |
| Header | `Col::Header` finds the header cell text in the first row (the displayed text, case-insensitive); empty or duplicated headers are reachable by letter only; a header that is a number is its display text | proposed (L17) |
| Table target | the same calls on `Target::Table(name)` read and write `autoFilter` of the part and the sheet's rows; `showButton` per column, the header names, the totals row are piece 7's; a table whose `autoFilter` is absent (filter buttons off) is turned on by `set_filter` as Excel does: the element is added | proposed (L19) |

**Cost.** The body rows of the range (the rows are read, not the other rows); one pass per column; a million-row range
costs its cells, the same as `SUM`.
**Refused**, each with its message: the cases above; a criterion on a column outside the range; more than two comparisons
in a custom filter; an `Other` criterion built by hand; a sheet with
`sheetProtection` that locks `autoFilter` is **not** a refusal (the library does not enforce protection, as piece 4).
**Tests.** `filter/criteria.tsv`: column of cells (value, format), criterion, expected shown rows and the XML written,
the Excel answers L12, L13 and L16 copied in; one row per refusal; table target on `corpus/excel/budget.xlsx`'s `Expenses`;
every corpus workbook with an autofilter is read, its criteria listed, a `reapply` of a filter Excel saved equals the
rows Excel saved hidden (except the criteria listed as `Other`); round trip (set, then remove) equals the original
bytes, with the middle state asserted in the same row (the `autoFilter`, the criteria and the hidden rows written; a collapsed outline's rows still hidden after the removal); `SUBTOTAL` over a filtered column; one CLI and one Python smoke.
**Oracle.** Blocking: L12, L13, L16, L18, L19. Not blocking: L14, L15 (kept for the later criteria), L17. Check C6 after the build.

#### 10b. Sort

```rust
pub struct SortSpec { pub keys: Vec<SortKey>, pub header: bool, pub case_sensitive: bool }   // 1 to 64 keys
pub struct SortKey { pub column: ColumnKey, pub descending: bool }                           // ColumnKey: Col with owned text
pub struct SortOutcome { pub moved: u32, pub rows: u32 }                                    // rows whose place changed, rows sorted
pub struct SortState { pub range: CellRange, pub conditions: Vec<SortCondition>, pub case_sensitive: bool }
pub struct SortCondition { pub column: u32, pub descending: bool }
impl WorksheetMut<'_> {
    pub fn sort(&mut self, target: Target<'_>, spec: &SortSpec) -> Result<SortOutcome>;
}
```

| Surface | Spelling |
| --- | --- |
| CLI | `sort FILE [RANGE] --by COLUMN[:desc] [--by ...] [--header] [--case-sensitive] [--table NAME \| --filter] [--sheet S] -o OUT`; `--header` is required to say the first row is a header, there is no guess; `COLUMN` is a letter, or `name=TEXT` for a header text |
| Edit map | `{"sort": "A1:F20", "by": [{"column": "C", "descending": true}, {"column": "B"}], "header": true, "case_sensitive": false}`, with `"table"` or `"filter": true` in place of the range |
| Python | `ws.sort(range=None, *, by, header=False, case_sensitive=False, table=None, filter=False) -> SortOutcome`, `by` a list of `"C"`, `("C", "desc")` or `("header", "Amount", "desc")` |

**Rules.** *Proposed (L20 to L27)* unless a source is named.

| Case | Rule | Source |
| --- | --- | --- |
| The block | `Range`: exactly the range given, **no expansion** to the current region (Excel expands a one-column selection; the API does what it says and refuses nothing for it). `Sheet`: the autofilter's body, `Table`: the table's body; for both the header is the first row, implied (`header: false` there is **refused**); for a `Range` that includes a header row `header` must be `true`. Sorted: the rows of the block, all columns of the range; columns outside the range never move | proposed (L26) |
| Keys | each key is a column of the block (a letter inside the range, or a header text when `header`); a key outside the block, a repeated key, none, or more than 64 are **refused**; keys apply in order, a later one breaks ties of the earlier | proposed (L21, L25) |
| Order of types | ascending: numbers (dates and times are numbers) from the smallest, text, `FALSE` then `TRUE`, errors, **blanks last**; descending: errors, `TRUE` then `FALSE`, text from the largest, numbers from the largest, **blanks last**; a text that looks like a number is text (sorted with the text, after the numbers); a formula's `""` is text, sorted first among the texts | proposed (L20), Microsoft's documented list |
| Text order | the comparer of the `SORT` function of piece 3 (group A's text ordering, Q15 of the functions questions: accents, punctuation, case): case-insensitive by default; `case_sensitive` puts lower case before upper case at equal letters; en-US collation only | proposed (L20, L21) |
| Errors | all errors compare equal to each other (their original order is kept) | proposed (L20) |
| Stability | rows with equal keys keep their original order, in both directions | proposed (L21) |
| Key values | the cell's current value: a formula's value from piece 2, never a stale one: a key cell whose value is stale or skipped is **refused**, naming it | decided |
| What moves | the cells of the row inside the range: value, formula, style, hyperlink, note and thread (so M7 and hyperlink `ref` follow, piece 5's holders); what belongs to the row stays with its place: height, `hidden`, outline level, row style, `spans` of rows | proposed (L23) |
| What stays | validations, conditional formats, merges (none inside, below), names, charts, print areas: unchanged; a reference from outside the block to a sorted cell keeps pointing at the same address | proposed (L22) |
| Formulas moved | each moved formula is written **as if copied** to its new row: relative references shift by the displacement (`move_references` of set 1, M2's wrapper), absolute ones stay, so a reference to a cell of the same row stays on that row, a reference to the row above reads whatever row is now above; shared formulas of the block are dissolved first (set 1's mechanism); a reference to another sheet shifts as a relative one does | proposed (L22) |
| Filtered block | rows hidden by the filter (`HiddenBy::Filter`) do not move; the visible rows are permuted among the visible places; the filter's criteria stay as written; the hidden rows are not reapplied | proposed (L24) |
| Refused | an array formula (data table) or spill range touching the block; a merge touching the block (same-size merges sort in Excel: L25 may allow them, the answer decides); a block that cuts a table (a table sorts as a whole through `Target::Table`; a range equal to a table's body, or to its header and body with `header`, is that table); a pivot location; a chartsheet; `left_to_right` (a sort of columns, `columnSort`) is not written: `sorting columns is not written yet, transpose the block` | proposed (L25, L26) |
| `sortState` | replaced with the sort: `ref` the body (no header), one `sortCondition@ref` per key (the key column over the body, `descending="1"`), `caseSensitive`. Where: inside the `autoFilter` of the sheet when the block is its body, inside the table's `autoFilter` for a table, else the sheet-level `sortState`. A previous `sortState` of another block stays when it belongs to another filter | proposed (L18, L19, L27) |
| Cached values | every moved formula, every cell reading the block and the `SUBTOTAL` over it are dirty (M6); before piece 2, set 1's stale rule | M6 |

**Mechanism (M10).** `SheetEdits::permute_rows(first, order: &[u32])` in `oxoffice-xlsx-oxml::worksheet`, built beside M5: it
renumbers the rows of the block at the byte level (`r` of `row` and of each `c`), so a block costs the bytes of its own
rows plus a sort of the key values (n log n comparisons, no cell model for the rest of the sheet); a moved formula's text
is rewritten (`move_references`), a cell of the block is parsed only for its formula and its key. The edit of a table or
a filter's part goes through M8.
**Cost.** The block's row bytes and the key columns' values. A 100,000-row block is a table test in the scaling suite.
**Tests.** `sort/order.tsv`: a column (typed cells), direction, case flag, expected order, the Excel answers L20 and L21
copied in; `sort/formulas.tsv` (the L22 cases with the expected moved text and value); `sort/block.tsv` (what moves and
what stays, filtered block, `sortState` written in the three places, refusals one per row); a sort of a corpus
workbook's block against a **fixed expected order** written in the row (keys unique, or ties listed with their original order; the order must differ from the original, so a no-op fails; no inverse sort, which ties would break); a
shared formula in a sorted block; a table sort on `budget.xlsx`'s `Expenses` (structured references stay valid,
`calculatedColumnFormula` untouched); one CLI and one Python smoke.
**Oracle.** Blocking: L20 to L25, L27. Not blocking: L26. Check C6 after the build.

### 11. Piece 11: autofit

**Decision: it belongs to this set (it is a write that changes a column) but is built on #725's measures and lands after
them**, in the same crate as the render's geometry, so a width is measured once and by one model. It is **not** in #725:
that issue renders what a file says and never changes one. Nothing else waits for it.

**Scope.** `autofit_columns`: the width a column needs for its content. **Rows are not measured here**: Excel and the
render measure a row that has no `ht` (F4 of the render spec), so a row autofit is piece 9's `reset_row_height`; L29 pins it.
Measuring a row to write a non-custom `ht` would give no reader anything the missing `ht` does not.

```rust
impl WorksheetMut<'_> {
    pub fn autofit_columns(&mut self, columns: &str, options: AutofitOptions) -> Result<Autofit>;
}
pub struct AutofitOptions { pub min: Option<f64>, pub max: Option<f64>, pub rows: Option<String> }  // characters; rows to read (default: all)
pub struct Autofit { pub widths: Vec<(u32, f64)>, pub substituted: Vec<String> }   // column, characters; fonts that were not measured
```

CLI `columns FILE B:D autofit [--min W] [--max W] [--rows 2:100]` (prints `B 14.66 C 9.14`, and a line naming a
substituted font); edit map `{"columns": "B:D", "autofit": true}`; Python `ws.autofit_columns(columns, *, min=None,
max=None, rows=None) -> dict[str, float]` (and the substituted fonts as `warnings`). Compiled only with the facade's
`render` feature (the layout crate): without it the call is **refused** (`autofit needs the render feature`), as `to_pdf` is.

**Rules.** All *proposed (L28)* until the answer lands; the table is the golden file of the piece.

| Case | Rule | Source |
| --- | --- | --- |
| What is measured | each cell's **displayed text** (number format, General at the width it needs, never `####`) in its own font and size, bold and italic, rich-text runs summed; the widest wins | #725 piece 3 (`format_fitting`, runs), L28 |
| Padding and unit | the width in characters is `(text width in pixels + the padding L28 gives) / digit width` of the Normal font, stored in the file's form (the digit width table of #725 piece 2: **the Mac's, 6 for Calibri 11**, so a column autofitted here is the column Excel for Mac would write, and renders as such) | #725 Q2, L28 |
| Not counted | cells of a merge that spans several columns; cells of hidden rows; empty cells; a cell wider than the cap | proposed (L28) |
| Wrapped text | counted at its longest explicit line, not folded (Excel widens to the unwrapped text up to 255), rotated text by the width it takes, indent added | proposed (L28) |
| Filter and table headers | a header cell with a filter button (sheet autofilter, table) gets the room the button takes | proposed (L28) |
| Range | 0 to 255 characters (set 1's cap); `min` and `max` clamp; an empty column gets the sheet default and is not written | proposed (L28) |
| Written | `width`, `customWidth="1"` as set 1, and `bestFit="1"` (the flag Excel writes for an autofit: whether with `customWidth` is L28) | proposed (L28) |
| Fonts | a font the metrics do not hold (not bundled, not measured) uses the face the render uses for it, the width is written and the font is listed in `Autofit::substituted`: the answer is an estimate there and says so | decided |
| Cached values | needs displayed values: piece 2's, a skipped formula's old value is used and the column is listed | M6 |

**Dependencies.** #725 pieces 2 (`SheetGeometry`, `metrics.rs`: digit width and line height by font and size) and 3 (the
displayed text at a width: `format_fitting`, rich runs, wrap), piece 9 (the `cols` write with `bestFit`), pieces 2 and 3 of
this set (displayed values). The one conversion from characters to a stored width is **#725 piece 2's** (it replaces
`grid.rs`'s 7-pixel `stored_column_width` for new code; set 1's `set_column_width` keeps its documented Windows
conversion, L28 includes a column whose width was set both ways).
**Tests.** `autofit/columns.tsv`: the strings and formats of L28 with Excel's width; no corpus workbook holds `bestFit` (checked on every file of `tests/corpus/files`), so the golden is L28's probes, saved by Excel for Mac (digit width 6),
with a tolerance of one pixel of that model (1/6 character); widths written by Windows Excel (digit width 7) or another producer are never compared; the
substituted-font listing; one CLI and one Python smoke. **Oracle.** Blocking: L28. Check C7 after the build.

### Plan of the addition

| Piece | Pull request | Content | Needs | Checked by |
| --- | --- | --- | --- | --- |
| 9 | `feat(xlsx): merge cells, hide, group and split` | the writes above, the `cols` patch generalized, panes read, `grid --json` panes; `Source::row_hidden` with the `SUBTOTAL` rows once 2 and 3 exist | **build: the reader pull request** (`HiddenBy`, `SheetFormat`, the dimension reads). Nothing else: the merge reads each table's `ref` from its `tableParts` target (a short read that M8 replaces when 4 lands), spill extents are the stored `ref` before 2, dirty marks use M6 (set 1's stale rule before 2), and `row_hidden` and its golden rows are added by whichever of 2, 3 and 9 lands last; L1, L3, L4, L6, L8 | the four tables, round trips, `SUBTOTAL` rows |
| 10a | `feat(xlsx): autofilter and filter criteria` | read of every criterion, write of `Values`, `Custom`, `Blanks`; the application; `_FilterDatabase`; the table target | 9 (hidden write path, collapse), 2 and 3A (values, **the criteria matcher made public** in `oxoffice-xlsx-calc::criteria`); **sheet target: 7's names list edit, for `_FilterDatabase` only**; **table target: 4's M8 only** (it writes the part's `autoFilter`, nothing of 7's API); L12, L13, L16, L18, L19 | `criteria.tsv`, corpus filters |
| 10b | `feat(xlsx): sort a range, a filter or a table` | `sort`, `permute_rows` (M10), `sortState` | 10a (filter model, `sortState`), 5 (M5, M7, the cell holders), 4 (M2, which wraps `move_references`; M8 for a table target), 3 (the `SORT` comparer), 2 (values, dirty); L20 to L25, L27 | `order.tsv`, `formulas.tsv`, `block.tsv` |
| 11 | `feat(xlsx): fit a column to its content` | `autofit_columns` | 9, 2, #725 pieces 2 and 3; L28 | `columns.tsv` |

```
reader PR ---> 9 layout ---> 10a filter ---> 10b sort <--- 5 rows/columns
2, 3A -----------------------^   ^   ^            ^------- 4 (M2, M8)
4 (M8, table target) ------------+   |
7 (names: _FilterDatabase) ----------+
9 ---> 11 autofit <--- #725 pieces 2, 3
```

9 starts as soon as the reader pull request is merged and the Mac answers its blocking questions, in parallel with 4. 10a starts after 9 and when 2 and 3A offer values and the matcher (it can be built against its table target with 4's M8 alone); it **merges** with the sheet target after 7's names list, unless C6 shows Excel opens an autofilter without `_FilterDatabase`, in which case the name is added by 7's pull request or a follow-up. 10b waits for 5 as a build (it can be written
beforehand on the branch of 5). Each piece carries its README rows and the skill text of the xlsx skill (one block for the
layout verbs, one for filter and sort, with the refusals). `diff` keeps comparing merges; hidden rows, outlines, panes and
filters are not compared (not planned).

### Decided in this addition (maintainer, review of #747)

1. **Merging clears the other cells and reports them** (Excel's rule, without its dialog): the call returns the cleared
   cells, the CLI and Python print them; no `confirm` flag.
2. **Hiding keeps the size, 0 stays refused** (L7 may turn 0 into a hide later).
3. **Filtering always applies** (rows hidden in the same call), and an edit never reapplies it: Excel's two behaviours.
4. **Sort takes the exact range, no expansion, and the header is said, not guessed.**
5. **Colour filters come later; colour, icon, date, top 10 and average filters are read and kept, not written; sorting by
   colour or custom list and left to right are not written** (listed, refused with a message).
6. **Piece 10 is two pull requests**, 10a and 10b, so the filter does not wait for the row machinery of piece 5.
7. **Autofit is columns only, in this set, after #725 piece 3**; rows are `reset_row_height`.
8. **`merge_cells` refuses a note, thread or hyperlink in a cleared cell** until L5 says what Excel does.
9. **10a writes `Values`, `Custom` and `Blanks` only** (token budget): top and bottom, averages, colour, icon and date filters
   are a later pull request, their questions L14 and L15 stay in the kit.
10. **A filter never shows a row a collapsed outline hides, and refuses a skipped value, or a stale one in manual mode (automatic: calculated first)** like sort.

### Piece 9 as built

Built as written, with these exceptions: `expand` leaves a filter-hidden row to 10a, which has no filter model yet;
`split_panes(x, y)` writes `topLeftCell` from the sheet's stored widths (7 pixels a digit) and heights, the view not
scrolled (L11); a run of `col` that hiding wrote (default width, `customWidth`) is taken out again by `show`, so hide then
show gives back the bytes (L6); showing a row of a collapsed group takes `collapsed` off its summary row (L8); a call that
changes a row's visibility dirties the cells stored in that row, so `SUBTOTAL` and `AGGREGATE` over it recalculate
(`Source::row_hidden` is #743's, the golden rows are `subtotal_follows_the_rows...`); the merge refusal for slicers is not
written (no slicer relationship is modelled). The proposed rules are marked with their `L` number in `crates/oxoffice-xlsx/tests/xlsx/layout.rs`; the oracle
kit is `handoff/xlsx2/kits/k9/`.

## Links

- [#724](https://github.com/oxoffice-dev/oxoffice/issues/724), [#365](https://github.com/oxoffice-dev/oxoffice/issues/365),
  [#715](https://github.com/oxoffice-dev/oxoffice/issues/715) (spill extent); the render, [#725](https://github.com/oxoffice-dev/oxoffice/issues/725).
- [Workbooks: open and save without loss, read and edit cells, a new workbook](2026-11-27-xlsx-open-read-edit.md);
  [Number format codes](2026-11-27-number-format-codes.md);
  [Equivalent XML writings](2026-11-25-equivalent-xml-writings.md);
  [A slimmer test suite](2026-11-28-a-slimmer-test-suite.md).
- Oracle questions: `handoff/xlsx2/oracle-724.md` (Q1 to Q43, C1 to C4); the layout, filter and sort addition:
  `handoff/xlsx2/kits/layout-questions.md` (L1 to L29, C5 to C7).

### Piece 10a as built

Built as written, with these exceptions: the facade's `Operator` is the validation's, so a comparison's is `FilterOperator`;
`AutoFilter` has no `sort` yet (10b adds `SortState` with the sort); the CLI is `filter FILE set|show|remove|where|clear|reapply`
(two comparisons take `--and` or `--or`, read in the order of the flags `--equals`, `--not-equals`, `--gt`, `--ge`, `--lt`, `--le`,
`--begins`, `--ends`, `--contains`, `--not-contains`); the edit map names a column by its letter only; Python criteria are the plain
classes `Values`, `Compare` (with `and_` / `or_`), `Blanks`, `NonBlanks` and `Other`, dates are given as serial numbers. A values
item that is a number matches a numeric cell of that value (a date column by its day, written as a `dateGroupItem`) or the text the cell
shows, and is written as the text the first such cell shows (L12); `Target::Range` is refused (sort only, piece 10b). Piece 9's `expand_rows`
now re-hides the rows a filter of the sheet hides (L8), and leaves them as the expand made them when the filter cannot be evaluated.
`filterMode` is on the sheet's `sheetPr` while the sheet's filter or a table's holds a criterion. The proposed rules are marked with their
`L` number in `crates/oxoffice-xlsx/tests/xlsx/filter.rs`: L8, L12, L13, L16, L17, L18, L19 (L14 and L15 stay in the kit for the later criteria).

### Piece 10b as built

Built as written, with these exceptions: a key is `SortKey { column: ColumnKey, descending }` with `ColumnKey::{Letter, Header}` (owned
text); the CLI is `sort FILE [RANGE] --by COLUMN[:desc] ... [--header] [--case-sensitive] [--table NAME | --filter]`, a header key
spelled `name=TEXT`; the edit map's keys are `{"column": "C"}` or `{"header": "Amount"}` with `"descending"`, and its `sort` is the range, or
`true` with `"table"` or `"filter": true`; Python's `by` is one key or a list of `"C"`, `("C", "desc")`, `("header", "Amount")`,
`("header", "Amount", "desc")`. The order is `sort_order` of `oxoffice-xlsx-calc`, the comparer `SORT` and `SORTBY` use, with the case flag
(`compare` of two numbers now skips the 15-digit rounding when they differ by more than 1e-13 of their size: it formatted the number on every
comparison). A range equal to the body of the sheet's filter or of a table is that filter's or table's block (the `sortState` goes there); a
range that meets a table or a pivot table in any other way is refused. A table with no filter buttons keeps its `sortState` as a child of the
table part. M10 is `SheetEdits::permute_rows` in `oxoffice-xlsx-oxml::worksheet`: the rows are read, their cells inside the block's columns handed
from row to row, the rest of the row kept, `spans` dropped when a cell now lies outside them. Every shared formula group with a cell in the block
is written cell by cell, members outside the block included. A hyperlink that spans several rows of the block, or crosses its columns, is
refused; a note and a thread follow their cell (the notes are written in Excel's order, row then column) and so does the shape of a note.
After the sort the workbook is calculated whole, as after piece 5 (no narrower dirty set yet): a 100,000-row block with a formula on each row
sorts in about 8 s on the `scaling` profile, 3.5 s of it the sort. Not built: the sort of columns (`columnSort`), custom lists, sort by colour
or icon. The proposed rules are marked with their `L` number in `crates/oxoffice-xlsx/tests/xlsx/sort.rs`: L20 to L27 (L26's merge case
is the refusal).
