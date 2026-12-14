---
date: 2026-12-14
status: accepted
scope: pptx, docx, xlsx, cli, python
---

# `validate --fix`: rewrite the faults of form that cannot change what a file shows

## Context

`oxoffice pptx validate` reports faults of form that PowerPoint and Google
Slides open without a word, and nothing in oxoffice fixes them: a slide
template of 38 slides gave 26 issues, all `finite XML child order or
multiplicity is invalid` (#1040). Two kinds made the 26:

- 25: a paragraph that writes its `a:pPr` two or three times
  (`<a:p><a:pPr/><a:r/><a:pPr/><a:r/></a:p>`), every repeat an identical copy
  of the first. PowerPoint for Mac 16.115.3 opens it without a repair dialog;
  the most affected slide looks the same in PowerPoint once the repeats are
  dropped (by eye), and oxoffice renders the 38 slides to the same pixels.
- 1: `p:notesMasterIdLst` written after `p:sldIdLst` in
  `ppt/presentation.xml`. Moving it is safe only together with #1039: a notes
  master that shares the slide master's theme part makes PowerPoint ask to
  repair the deck once the list is in the schema's place; giving the notes
  master its own copy of the theme (part, relationship, content-type
  override) is the hand fix PowerPoint opened. #1041 reports that sharing as
  `shared_master_theme`, whatever the order of the lists.

The message names neither kind, so a reader, or a fix, has to open the XML.

What `validate` checks today (`crates/oxoffice-pptx/src/validation.rs`), and
whether a rewrite of the stored bytes can fix it without changing what the
deck shows:

| Check | Safe rewrite |
| --- | --- |
| part not decodable, XML 1.0 lexical or character fault, root fault | no: the content is unknown |
| `p:presentation` child out of the schema's place | **yes**: move it (R2) |
| `p:presentation` child written twice, unknown child | no: which copy counts is not known |
| frontier child (`p:sld`, `p:sp`, `a:p`, `a:prstGeom` in slides, layouts, masters) written again as an identical copy of a property element | **yes**: drop it (R1) |
| the same, copies that differ; any other repeated element | no: which copy PowerPoint honours is not known |
| frontier child out of place, unknown child, required child absent | no: where PowerPoint applies it is not known |
| shape-tree unknown child, `cNvPr` id or name absent, row against grid | no: an identity or a cell would be invented |
| package metadata, content-type overrides | no (not in this list; a candidate later) |
| model invariants (duplicate ids, dangling relationships, empty text bodies, orphan media, missing layout or theme relationship, shared slide part) | no: each changes an identity or content, or needs a choice |
| `shared_master_theme` (#1041): a notes master on the slide master's theme part | **yes**: give it its own copy (R3) |

## Decision

### Surface: one name in the three formats, found from `validate`

- CLI: `oxoffice <fmt> validate IN --fix -o OUT [--json]`. `--fix` needs
  `-o`, `-o` needs `--fix`. It writes `OUT`, never `IN`: `OUT` naming the
  input (same path, or the same file once resolved) is refused before
  anything is read. The exit status is the verdict on `OUT`: 0 when nothing
  is left, 1 otherwise, as `validate` does.
- Rust: `oxoffice_pptx::fix_presentation_file(input, output) ->
  Result<FixReport>` beside `validate_presentation_file`; docx
  `fix_document_file`.
- Python: `oxoffice.pptx.fix_file(input, output) -> FixReport`, as
  `oxoffice.docx.validate_file` is the module call of `docx validate`; docx
  `oxoffice.docx.fix_file`. xlsx: not built, no need shown (no fault of form
  in 5 165 real workbooks of the docx and xlsx survey); it takes the same
  names (`fix_workbook_file`, `oxoffice.xlsx.fix_file`) if one appears. The docstring of
  `validate` points to it. A deck edited in memory is saved first, then fixed:
  the fix works on stored bytes only (see below), never through the model.
- Not a separate `repair` verb: PowerPoint's "repair" drops content, this
  never does; the flag keeps the one command that reports and fixes the same
  findings.

### The report (shared types, `oxoffice_core::fix`)

```rust
pub struct FixReport { pub fixed: Vec<FixedIssue>, pub left: Vec<LeftIssue> }
pub struct FixedIssue {
    pub kind: String,           // the validate kind fixed, e.g. "repeated_xml_child"
    pub rewrite: &'static str,  // the rewrite of the closed list, e.g. "drop_identical_copy"
    pub part: String,           // "/ppt/slides/slide1.xml"
    pub path: String,           // the path validate printed for it, in the input
    pub message: String,        // what was done, one sentence
}
pub struct LeftIssue {
    pub kind: String,           // the validate kind
    pub message: String,        // the line validate prints for it on OUT
    pub reason: String,         // why it was not fixed, one clause
}
```

- `left` is exactly what `validate` reports on `OUT`, in its order, each with
  the reason the closed list gave. So `validate OUT` prints the left lines and
  nothing else, by construction.
- Text (CLI): one `Fixed <part> <path>: <message>` line per fix on stdout,
  one `Left <validate line> (<reason>)` line per issue on stderr (where
  `validate` prints its issues), then `Written to OUT: N fixed, M left`.
- JSON (CLI `--json`, the schema-1 envelope of `validate --json`): `file`,
  `output`, `valid` (nothing left), `fixed` (objects with the five fields),
  `left` (objects with the three).
- Python: `FixReport` (`fixed`, `left`, `valid`, `str()` the lines),
  `FixedIssue`, `LeftIssue` with the fields above as read-only properties.
- Idempotent: when no rewrite applies, `OUT` is a byte copy of `IN`; so the
  fix run on its own output writes the same bytes and reports the same left
  list with nothing fixed.

### Rewrites on the stored bytes

The fix reads the package the way `validate_presentation_file` does
(`OpcPackage::from_reader` on the file's bytes), rewrites byte ranges of the
parts it owns, and writes the package with `OpcPackage::write_to`. Every
other byte is kept: unchanged parts as stored, relationship and content-type
parts as stored unless a rewrite edits them (their source is kept around the
edit), unmodelled XML verbatim. The ZIP entry order is the writer's
(`zip_entries`: content types, relationships, parts by name). A part stored
as UTF-16 is not rewritten (its faults are left, said).

The closed list, each with why it cannot change what the deck shows:

- **R1 `drop_identical_copy`.** A property element written again in a
  frontier parent, byte for byte identical to its first copy in the same
  parent, is dropped: `a:pPr` and `a:endParaRPr` in `a:p`; `p:spPr` and
  `p:style` in `p:sp`; `a:avLst` in `a:prstGeom`; `p:clrMapOvr` in `p:sld`.
  The schema gives each one slot (`maxOccurs` 1). The admission test of a
  row: a property element, with no position, identity or content of its
  own; with byte-identical copies, every way of resolving them (the first,
  the last, all of them merged) gives the same values, so the drop cannot
  change them, whatever the reader does. It does not rest on PowerPoint;
  `a:pPr` is also observed there (#1040), and an oracle script checks the
  other five (a row the oracle contradicts leaves the list). Content and identity elements written
  twice (`p:txBody`, `p:nvSpPr`, `p:cSld`, `p:transition`, `p:timing`,
  `p:extLst`) are left: a reader that shows both copies would show less once
  one is dropped. Copies that differ are left. Evidence on the docx side
  (Word's own PDFs of real files, the docx and xlsx survey): Word merges
  differing repeated `w:rPr` (both copies apply), so dropping an identical
  copy changes nothing, and dropping a differing one would.
- **R2 `move_to_schema_place`.** The children of `p:presentation` are put in
  the schema's order (`STORED_PRESENTATION_ROOT_ORDER`, one slot each). Only
  the element ranges move; the text, comments and processing instructions
  between them stay where they are, and a child of an ignorable foreign
  namespace keeps its position. The schema order is the order PowerPoint
  writes. Refused (left, said) when the root holds a child the order does not
  rank (unknown, or a repeated slot), and when the move puts a notes or
  handout master list before `p:sldIdLst` while that master shares a theme
  part with another master and R3 does not give it its own (#1039).
- **R3 `give_master_own_theme`** (on #1041). A notes master whose theme
  relationship targets the theme part of a slide master gets a copy of that
  part: a new part at the first free `themeN.xml` of the theme's own folder
  (`/ppt/theme/` in every file seen), the copy of its relationships part if
  it has one (same folder, so the same relative targets resolve to the same
  parts), a content-type override, and the notes master's theme
  relationship retargeted. This is the hand fix PowerPoint opened in #1039.
  Refused (left, said) when the relationship is external or not unique, the
  target is missing, or the part has no content type. A handout master that
  shares a theme is not rewritten (not checked in PowerPoint).

A rewrite applies only to what `validate` reports: R1 runs on the islands of
the frontier scan `validate` runs, so a repeat `validate` does not report is
not touched. A deck whose part the model refuses (`a:endParaRPr` or `p:spPr`
written twice: `MalformedPart`) made `validate` fail before; it now reports
the frontier faults of the stored parts in that case, and the fix opens it.
The refusal itself stays in the report (an `invalid_xml_child` at the root of
the part it names) unless a frontier fault of that same part explains it, so
fixing the faults never hides another cause; when the fixed deck is still
refused, the fix writes it and reports the refusal as left.

A misplaced property element alone is never moved: Word ignores a lone
`w:rPr` written after the run's content (survey), so moving one would change
what the application shows; DrawingML is treated the same. The pptx model
reads a lone misplaced `a:pPr` or `a:endParaRPr` into its place, so
`validate` does not report those today.

### Messages and kinds

Two new `ValidationIssue` variants replace `InvalidXmlChild` for the faults
they name; the enum is `non_exhaustive` and says new checks add variants.
Both are report-only, as `InvalidXmlChild` is.

- `RepeatedXmlChild { part, path, element, parent }`, kind
  `repeated_xml_child`: `{part} {path}: a:pPr is written more than once in its
  a:p, where the schema allows one`.
- `MisplacedXmlChild { part, path, element, parent, after }`, kind
  `misplaced_xml_child`: `{part} {path}: p:notesMasterIdLst comes after
  p:sldIdLst in p:presentation, where the schema puts it before`.

Names use the usual prefixes (`a`, `p`, `r`, `mc`), else `{uri}local`. A
repeat is a name already seen among the siblings; a child of a strictly
lower rank than the one before it is a misplaced child. Two different names
of one choice slot (`a:noFill` then `a:solidFill`) are neither: the slot
holds one, the schema puts neither before the other, so they keep
`invalid_xml_child` (no frontier `validate` checks today has such a slot). Unknown children and absent required children keep
`invalid_xml_child` and their messages. No test, doc or skill asserts on the
old message or on the kind `invalid_xml_child` (searched the repository and
`oxoffice-skills`); a caller that filters on `invalid_xml_child` no longer
sees these two faults (a behaviour change, fine before 1.0).

### Fix the class

- The frontier scan of `validate` also covers notes slides, the notes master
  and the handout master (their roots added to the child-order table), so a
  repeat in speaker notes is reported and fixed like one on a slide.
- docx and xlsx follow the same shape (command, calls, `FixReport`, rule
  below); their findings and rewrites are their own spec's (#1040 follow-up
  by the docx and xlsx survey).

The rule that admits a rewrite, for every format: it edits only the stored
bytes of what `validate` reported; it keeps every other byte; and it states
why it cannot change what the file shows, from the schema (one slot,
property semantics) or an observation of the Office application. A guess
about which copy the application honours is not a reason.

## Plan

One pull request, `Closes #1040`:

1. Kinds and messages (`RepeatedXmlChild`, `MisplacedXmlChild`), the scan of
   notes, notes master and handout master.
2. `oxoffice_core::fix` types; the pptx engine (R1, R2 with the shared-theme
   refusal); `fix_presentation_file`.
3. CLI `validate --fix -o [--json]`, Python `fix_file` and the three classes,
   stub, docstrings, api-index, scaling classification, guide.
4. After #1041 merges: R3, and R2 then moves the notes master list once R3
   gave the notes master its own theme (a second pass of the same fix).

Checked by one table-driven Rust test (a row per rewrite and per refusal,
inputs built from a blank deck as the issue's script does), asserting the
report, `validate` on the output equal to `left`, a second run changing no
byte, and the same text and outline before and after; CLI and Python tests
for the binding only.

## Links

- #1040 (this), #1039 and #1041 (shared theme, root order kept on edits).
