---
date: 2026-12-14
status: accepted
scope: docx
---

# docx: a run's `w:rPr` written twice or after its content, read as Word reads it

## Context

The survey of #1040 (2,021 real docx) found runs that hold more than one
`w:rPr`, or their only `w:rPr` after their `w:t`, all from Microsoft Word,
each with the PDF Word printed beside it (#1045):

- two differing `w:rPr` in one `w:r`: Word applies both, merged, a later copy
  winning where they set the same property (a link printed in copy 2's size
  and copy 1's colour);
- a lone `w:rPr` after the run's `w:t`: Word ignores it.

The run reader kept the last copy only and applied a copy after content like
a first one. An unedited save kept the stored bytes; an edit of the run wrote
the reading back, so copy 1's formatting was lost, or the ignored copy moved
first and Word started applying it.

## Decision

One rule, in `oxoffice-docx-oxml/src/text/run_property_copies.rs`, used by
the run reader and by every walker that counts a run's children against its
model:

- A run's content starts at its first Word element or `mc:AlternateContent`
  other than `w:rPr`. An element of another namespace does not start it:
  Word opens such a file only when that namespace is ignorable, and drops
  the element before it reads the run.
- The written `w:rPr` copies before content are read merged: each child
  element by its qualified name, a later copy's element replacing an earlier
  one whole in its place, new ones appended; comments and processing
  instructions kept; the start tags' attributes (namespace declarations
  included) joined, a later copy winning. Lossless: every unmodelled child
  stays. The first copy holds the one property slot the raw positions
  count; a run with more than one copy has no source observation (no single
  source range holds the merge), so an edit rewrites it whole: one `w:rPr`,
  the merge plus the edit.
- A `w:rPr` after content is not read. It stays verbatim at its place as an
  unmodelled child, so an edit writes it back where it was and Word still
  ignores it.
- One element in two copies with different attributes (`w:rFonts w:ascii`
  in copy 1, `w:rFonts w:hAnsi` in copy 2): Word's reading is not observed.
  oxoffice takes the later element whole; a test pins it.

An unedited save keeps the stored bytes: the kept-part check compares the
model with a parse of the same bytes, both by this rule.

Two differing `w:pPr` in one `w:p`: no Word evidence (the one PDF shows copy
1's numbering only). Unchanged: the first is read, the second kept verbatim.
#1045 keeps that row.

## Readers that follow

- Count against the run model, changed with it: the complex-field walkers
  (`field_complex.rs`: slot counting, span split; `field_rewrite.rs`:
  where a run's property shell ends) and the comparison run source
  (`comparison/run_source.rs`, a later leading copy never a raw child's
  source), and the comparison's run publication
  (`comparison/leaf_publications.rs`: the run's own `w:rPr` is its leading
  one, `run_property_span`; a copy after content is a raw child restored
  from its source). A field span split or a field publication over a run
  with more than one leading copy falls back to the full route.
- Cheap mirrors: the comment-mark run split and the field-character run
  split in comparison repeat every leading copy in each piece and leave a
  trailing copy in place; a content control's display run reads only a
  leading `w:rPr`.
- Tracked changes: `accept_all` and `reject_all` still resolve a
  `w:rPrChange` inside a copy after content. Word ignores that copy before
  and after, so nothing it shows changes; skipping it would leave a tracked
  change in a file accepted or rejected whole. What Word does with it is not
  observed.
- Left, said in the pull request: readers of paragraph-mark, style and
  `sdtPr` properties (not a run's); `comparison/property_sources.rs`
  `direct_property`, whose run use is an equality guard between runs of one
  fragment; `story_text.rs`, which also clears `w:rStyle` in a trailing copy
  Word ignores.
