---
date: 2026-12-11
status: accepted
scope: docx
---

# Comparing documents that hold tracked changes: `accept_existing`

## Context

`Document::compare` keeps the tracked changes a document already holds byte for byte and refuses any change to the
paragraph, table or control that holds one (`comparison cannot change body/paragraph[n], which holds an existing tracked
revision`). 13 of the 57 pairs of two versions of one document in the benchmark of #961 are refused this way: a reviewed
original that the edited version changes. Word compares such files as if their changes were accepted, and says so.

The maintainer decided (2026-12-11): an option the caller turns on, never done silently; the refusal stays the default
and names the option; the result says what was accepted.

## Decision

- **`ComparisonOptions::accept_existing`** (Rust), `--accept-existing` (CLI), `accept_existing=True` (Python); default
  `false`. Not an ignore option: it changes what is compared, not what is kept.
- With it, each input that holds tracked revisions is compared in its accepted view, as `accept_all` leaves it: the
  original, and the edited version (a reviewer's suggestions in it are the same case, and Word treats both alike). The
  redline is made of the accepted original and the accepted edited version, so it holds only the new revisions. The
  inputs are not changed: the work is done on copies, and a refused comparison leaves the document as it was.
- **The result says it**: one `ComparisonDiagnostic` per input that held revisions, location `original` or `edited`,
  message `accepted N existing tracked revision(s) of the original before comparing` (`of the edited version`), followed by `; N comment(s) of the deleted text dropped` when accepting a deletion removed
  comments: nothing the acceptance removes goes unsaid. The CLI
  prints it with the other diagnostics and the JSON record lists it; Python returns it in the tuple.
- **Without the option**, a refusal that comes from a tracked revision of either input (the original's, or the edited
  version's) ends with `; --accept-existing (Python: accept_existing=True) compares the accepted view of their tracked
  changes`. The hint is added only when one of the two inputs holds revisions.
- Nothing else changes: with no revisions in either input the option does nothing and reports nothing.

## Not decided here

A revision `w:id` above `i32` (some web editors write millisecond timestamps) is not read as a revision; that is a
reader matter, not this option.

## Tests

- Rust: an original holding a tracked insertion and a deletion, an edited version that changes both places; refused
  without the option with the hint, compared with it, the diagnostic present, accept gives the edited text, reject gives
  the accepted original; the same for an edited version that holds a suggestion.
- CLI: the flag, the diagnostic and the JSON option.
