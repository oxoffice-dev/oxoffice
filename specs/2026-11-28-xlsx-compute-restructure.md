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
| M2 | **One reference-rewrite module**: `rewrite(formula, home, order, change)` and `rewrite_area(sqref, home, change)`; token level, so a reference a change leaves alone keeps its spelling (as `move_references`, which becomes a thin case of it) | `oxoffice-xlsx-formula::rewrite` | 4 (the module, every `Change` variant's skeleton, sheet changes and table changes), 5 (rows and columns), 7 (name renames) | 4, 5, 7, 8 (alignment, after 5) |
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
8 diff (independent; alignment waits for 5)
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
reopen / LibreOffice open; one CLI and one Python smoke.
**Oracle.** Blocking: Q26 to Q35. Not blocking: Q36.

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
comments, merged ranges, optionally resolved styles. No oracle (nothing here is Excel's behaviour); it reads through
the set 1 API and so depends on nothing else. It uses set 1's `Cell` (no recomputation) and, once piece 5's `InsertRows` / `DeleteRows` rules of M2 have
landed, M2 for the alignment below; before that, alignment is off (`--align auto` then behaves as `none`).

```rust
pub fn diff(old: &Workbook, new: &Workbook, options: &DiffOptions) -> Result<Diff>;
pub struct DiffOptions { pub styles: bool, pub align: Align /* Auto | None */, pub sheets: Option<Vec<String>> }
pub struct Diff { pub sheets: Vec<SheetChange>, pub cells: Vec<CellChange>, pub comments: Vec<CommentChange>,
                  pub merges: Vec<MergeChange>, pub summary: Summary }
```

- **Sheets** are matched by `sheetId` (stable across renames), then by name: `added`, `removed`, `renamed`, `moved`,
  `state` (hidden / shown).
- **Cells** matched by address in matched sheets, an empty cell and a missing one the same. `kind`: `added`, `removed`,
  `value`, `formula`, and with `--styles` `style` (number format and resolved style). A formula compares as displayed
  text; values as cached: numbers equal to 15 significant digits, text exactly, errors by code. When the formula is
  equal and the cached value differs the change is `value` with `recalculated: true` (different producer, stale cache);
  `--ignore-recalculated` hides them. A shared-formula member compares by its own moved text.
- **Alignment** (`--align auto`, default when M2 exists): when row (or column) counts differ, rows are aligned by
  longest common subsequence over row hashes of the **cached values and the R1C1-normalized formulas** (a formula
  hashed by its text would differ in every row below an inserted one); unmatched rows are `rows_inserted` / `rows_removed`, and the old
  formulas are rewritten with those changes (`InsertRows` / `DeleteRows` of M2) before comparing, so
  `SUM(A1:A10)` against `SUM(A1:A11)` over an inserted row is no change. `--align none` compares addresses.
- **Comments** by cell: `added`, `removed`, `text` (note text or thread root), `reply_added`, `reply_removed`,
  `resolved`, `reopened`, author and date read from the model.
- **Merges**: added / removed ranges per sheet.
- **Output.** Text: per sheet `## name`, one line per change (`D2  value  12 -> 13`, `H2  formula  B2*C2 -> B2*C3`),
  a summary line. `--json` (schema 1): `{"schema": 1, "summary": {...}, "sheets": [...], "cells": [{"sheet": "Data",
  "ref": "D2", "kind": "value", "old": 12, "new": 13, "recalculated": false}], "comments": [...], "merges": [...],
  "rows": [{"sheet": "Data", "inserted": [5, 6]}]}`. CLI `diff OLD NEW [--sheet S]... [--styles] [--align auto|none]
  [--json] [--exit-code]` (exit 0 unless `--exit-code` and differences, then 1); at most 100,000 changes are listed,
  the summary counts all. Python `oxoffice.xlsx.diff(old, new, *, styles=False, align="auto") -> Diff` with `.cells`,
  `.comments`, `.sheets`, `.summary`, `.to_json()`; `old` and `new` are `Workbook` or paths.
- Refused: a chartsheet's cells are not compared (listed as sheet only).
**Tests.** Pairs built in the test from the corpus (edit one cell, a formula, a comment, insert rows with piece 5 or by
hand in the sheet bytes, rename and move a sheet): expected change tables with one driver; two producers' copies of
`review` give exactly the listed differences (a table in the test: the cells where the producers' cached values or text
spelling differ, empty for the Excel copy against itself); one CLI and one Python smoke.

### Not in this set

`LAMBDA` and its helpers, statistics, financial and engineering functions beyond tier 1, iterative calculation, external
references, data tables (`what-if`), copy and cut / paste of ranges, sheet copy, sorting a range, filter application,
pivot table creation, charts, hidden rows and columns as a feature (they travel with the rows), a per-sheet theme, the
render (#725), the diff of names, tables, validation, conditional formats and styles other than number format and
resolved style.

## Plan

| Piece | Pull request | Content | Needs | Checked by |
| --- | --- | --- | --- | --- |
| 1 | `docs(spec)` | this spec, `oracle-724.md` | | review |
| 2 | `feat(xlsx): evaluate formulas` | M1, M4, M6, `oxoffice-xlsx-calc` (core, no functions beyond a test stub), recalculation, `calc`, spill mechanism | blocking Q1 to Q7 | section 2 tests; corpus recompute against Excel's values |
| 3 | `feat(xlsx): tier-1 functions` | the 84 functions, golden tables | 2; Q12 to Q19 | group tables, arity and corpus gates |
| 4 | `feat(xlsx): rename, remove, move and hide sheets` | M2 (module and skeleton), M3 (shape of `holders.toml`; formula, name and table holders), M8 (table model), M9, the workbook part's list edits | blocking Q20 to Q22, Q25 | rewrite table, holders walk, reopen |
| 5 | `feat(xlsx): insert and delete rows and columns` | M2 (grid rules), M3 (areas, anchors), M5, M7 read and shift | 4; blocking Q26 to Q35 | scenario table on `budget.xlsx`, two invariants |
| 6 | `feat(xlsx): write notes and threaded comments` | M7 write, parts | 5 (M7) | golden XML from Q37, Q38 |
| 7 | `feat(xlsx): write names, tables, validation and conditional formats` | read and write APIs; table creation and resize on M8; `RenameName` | 4 (M2, M3, M8); Q39 to Q43 | per-object tables, rename-table-column table |
| 8 | `feat(xlsx): diff` | `diff`, CLI, Python | none (M2 for alignment) | pairs table |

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
   tier 1, the diff's alignment, `--styles`, merges and `--ignore-recalculated`.
10. **Table part model in piece 4 (M8)**, so pieces 5 and 7 are parallel; piece 4 grows by one typed part and its
    splice writer, not by an API.

## Links

- [#724](https://github.com/oxoffice-dev/oxoffice/issues/724), [#365](https://github.com/oxoffice-dev/oxoffice/issues/365),
  [#715](https://github.com/oxoffice-dev/oxoffice/issues/715) (spill extent); the render, [#725](https://github.com/oxoffice-dev/oxoffice/issues/725).
- [Workbooks: open and save without loss, read and edit cells, a new workbook](2026-11-27-xlsx-open-read-edit.md);
  [Number format codes](2026-11-27-number-format-codes.md);
  [Equivalent XML writings](2026-11-25-equivalent-xml-writings.md);
  [A slimmer test suite](2026-11-28-a-slimmer-test-suite.md).
- Oracle questions: `handoff/xlsx2/oracle-724.md` (Q1 to Q43, C1 to C4).
