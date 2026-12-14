---
date: 2026-12-14
status: accepted
scope: docx, xlsx, cli, python
---

# docx `validate --fix`, and why xlsx has none

## Context

[`validate --fix`](2026-12-14-validate-fix.md) gave pptx a command that
rewrites the faults of form PowerPoint tolerates, under a closed list and a
rule that admits a rewrite only when it cannot change what the file shows.
That spec left docx and xlsx to a survey of real files (#1040).

docx survey: `oxoffice docx validate` on 2,021 real documents that open (the
bench corpus, `tests/corpus/files`; 117 hostile files apart), 146 with at
least one error. The faults of form among them:

| fault | files | producers | Word's PDF beside the file |
|---|---|---|---|
| `w:br` written directly in `w:p` | 9 (~93 places) | PHPWord | 7: Word breaks the line at 91 of 93 places |
| `w:pPr` written twice, copies differ | 3 | test fixtures | 1 |
| `w:rPr` written twice, copies differ | 3 | Word-labelled | 3: Word applies both copies, merged (link at 9 pt from copy 2, blue from copy 1) |
| lone `w:rPr` after `w:t` | 1 (2 runs) | Word-labelled | 1: Word ignores it (11 pt printed, not 9 pt) |
| bookmark start or end inside `w:r` | 1 | test fixture | none |

No real file writes an identical copy of `w:pPr` or `w:rPr`. The other
errors are not of form (undefined styles, comment companions, Word's
`/[trash]/` parts, Strict packages, a missing `m:deg`, a value) and stay
reports.

Findings had a severity and a message only: no kind, no part, no path, so a
`FixReport` could not name what it fixed.

xlsx survey: no `validate` yet. A scan of the children of workbook,
worksheet and style sheet roots (schema order and multiplicity), of rows and
cells (order) and of cell children (order) on 5,165 workbooks, 21,602 parts
(the repository's 51; `KAKA22/SpreadsheetBench` 4,994: Excel for Windows,
Mac, Online, Android, WPS; `tianzl66/Sheetpedia_xlsx` 150, written by
openpyxl) found 0 out of order, 0 repeated, 0 unknown. The detector finds a
repeated `pageMargins` and `cols` and a misplaced `sheetViews` on a mutated
copy.

## Decision

### xlsx: not built

No real file and no known producer shows the fault, so there is nothing to
fix and no evidence to admit a rewrite on (rule 8). `fix_workbook_file`
comes with an xlsx validator, if one is ever written and finds faults.

### docx findings carry kind, part and path

`ValidationFinding` gains `kind` (a stable `&'static str`), `part` and
`path` (both optional). The kinds of the shared spec name the faults of
form: `repeated_xml_child` (`w:pPr is written more than once in its w:p,
where the schema allows one`), `misplaced_xml_child` (`w:rPr comes after w:t
in w:r, where the schema puts it first`, and a child after `w:sectPr`),
`invalid_xml_child` (a child the parent does not allow), and
`missing_xml_child`. Every other check gets its own kind (listed on the
type). The path names each element with its position among all the
parent's elements: `/w:document[1]/w:body[1]/w:p[3]/w:br[2]`. A name has
the usual prefix of its namespace (`w`, `m`, `r`, `mc`, `a`, `wp`, ...),
whatever prefix the part writes, else `{uri}local`, so two equivalent
writings of a document give one path. Python
`ValidationFinding` has the same three properties.

### Rewrites

The rule of the shared spec, with the docx closed list:

- **D1 `wrap_in_run`.** A `w:br` written directly in `w:p` is put in a run
  of its own, `<w:r><w:br/></w:r>`, with the `w:br`'s prefix. Word breaks
  the line at such a `w:br` (91 of 93 places in the PDFs Word printed), the
  same as at a `w:br` in a run, so the run cannot change what Word shows.
  Refused (left, said) when the `w:br` start tag declares a namespace (the
  run around it would not name it), and when it breaks a page or a column
  (`w:type` other than `textWrapping`): the 181 stray `w:br` of the surveyed
  files are all line breaks, so Word was not seen on the others.
- **R1 `drop_identical_copy`.** A `w:pPr` in `w:p` or a `w:rPr` in `w:r`
  written again, byte for byte identical to its first copy while no copy
  before it differs, is dropped (in `A, B, A` the third copy can decide the
  merge, so nothing is dropped). The
  shared spec's admission test (every way of resolving identical copies
  gives the same values). No real file shows it; it costs a few lines and
  keeps parity with pptx.

Left, each with its reason in `LeftIssue.reason`:

- copies of `w:pPr` or `w:rPr` that differ: Word applies all of them,
  merged, so no one copy can go (a merge rewrite is possible later, on more
  observations);
- a `w:rPr` written after its run's content: Word ignores it, so moving it
  to the first slot would change what Word shows. The move is refused, not
  just unbuilt: this is docx's #1039;
- any other child the closed list does not move, drop or add (bookmarks in
  a run, missing children);
- every finding that is not a fault of form.

A rewrite applies only to what `validate` reports: both run on the story
scan `validate` runs (main document, headers, footers, notes, comments). A
story part stored as UTF-16 is not rewritten; its faults are left, said.

### Surface

Rust `fix_document_file(input, output) -> Result<FixReport>`, refusing an
output that is the input before reading it
(`FixOverwritesInput`); CLI `oxoffice docx validate IN --fix -o OUT
[--json]` through the shared `print_fix_report`; Python
`oxoffice.docx.fix_file(input, output) -> FixReport`. No rewrite: the input
bytes are copied. The guide has a section.

### What oxoffice reads, beside Word

Checked on 0.19.0 for the three shapes Word was observed on:

- stray `w:br` in `w:p`: oxoffice reads a line break and renders it, as
  Word does;
- `w:rPr` after `w:t`: oxoffice applies it, Word ignores it;
- two differing `w:rPr`: oxoffice keeps the second only, Word merges both.

The last two are reader differences, not faults `--fix` can touch; they go
to one follow-up issue.

## Plan

One pull request, `Refs #1040`, on the shared core of the pptx pull
request: kinds, part and path on findings; `fix_document_file` with D1 and
R1; CLI, Python, stub, docstrings, api-index, guide. Checked by one
table-driven Rust test (a row per rewrite and refusal: report, written
body, `validate` on the output equal to `left`, same text, a second run
changes no byte), a refusal test for output = input, and CLI and Python
tests for the binding.

## Links

- #1040, [the shared spec](2026-12-14-validate-fix.md), #1039 (the pptx
  case of a move that changes what the application shows).
