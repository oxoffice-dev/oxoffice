---
date: 2026-12-05
status: accepted
scope: docx, pptx, xlsx, cli, python
---

# Errors that name the file, the near-miss text and the bookmark

## Context

An agent that starts each session without memory pays again for each message
that names nothing (#907 A1, A2, A5) and for a control a removal leaves
empty (#909 item 3).

## Decision

- **A1, a file as given.** An I/O error on a file reads `path: reason`, the path
  as the caller gave it: `OpcError::IoAt` (open, tracked open, ODP, PDF and
  HTML imports), the save and read-back paths of `write_atomic_file`, the
  docx imports, the CLI inputs (replacement maps, CSV, fonts, signing
  material), and in Python an `OSError` with `filename` set for the pictures
  and fonts given by path. The package errors stay `PackageError` (they carry
  the path in the message), so no `except` clause changes.
- **A2, the near miss.** When a counted replacement finds fewer matches than
  expected and the text is there but for a no-break or other space, a curly
  quote, a dash or minus sign, a soft hyphen or a zero-width character, the
  error adds where (the part and item path, or the slide), the character as
  `U+XXXX` with its name and the offset. It is read on the failure only
  (`ReplacementCountMismatch::near_misses`, `oxoffice_core::near_miss`).
  Regular expressions and xlsx (no counted replacement) are not concerned.
- **A5, a stray bookmark.** `toc rebuild` leaves a bookmark start or end with
  no pair alone, and refuses only one inside the result it rewrites, naming
  its id, name and paragraph. `validate` warns of each (id, name,
  paragraph). Cross references, listing and compare already read such a
  bookmark.
- **#909 item 3, a control left empty.** `remove_comment` and `move_comment`
  (both routes) remove the inline content control Google Docs tags
  `goog_rdk_N` that the removal leaves empty. A control that was already
  empty, that still holds anything, or that is not tagged so, stays.
  Accepting or rejecting a revision leaves its control as it is: the
  rejection of a comparison redline must give the original control back,
  empty as it was (`empty_elements`).
