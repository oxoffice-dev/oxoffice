---
date: 2026-12-11
status: accepted
scope: docx
---

# Reading revision ids wider than 32 bits

## Context

A producer writes a millisecond clock as `w:id` (`1778776725727`). Word opens and prints such a file. `RevisionHeader`
parsed the id as `i32`, the reader then left the whole `w:ins` out: `docx text` lost the inserted text,
`revision list` said no revisions, and `compare` failed its own self-check (#961 item 5).

## Decision

- **A revision id is an `i64`** wherever a tracked change, a move range mark or a property change is read, listed or
  selected (`RevisionRef::id`, `StoryRevision::id`, `accept_revision_id`, `reject_revision_id`, the CLI `--id`, the
  Python `Revision.id`). The bytes of the id stay as written on save.
- **New ids stay in Word's range**: the smallest unused positive `i32`, never one past a huge id the file holds.
  The identifier registry and the comparison allocator hold every id, whatever its width, as occupied.
- **No reader drops an element over a value it cannot parse.** A revision id, a note or note reference id, a
  comment mark id, a bookmark id or a `numPr` value that is no whole number in range is refused when the file is
  read, with a message that names the element and the value (`<w:ins> w:id="abc" is not a whole number in range`).
  It is never read as `0`, never left out with the text it holds.

## Not decided here

Comment, bookmark and note ids stay 32-bit: Word writes them small, and a wide one is refused with the message
above instead of being read. `compare` of a file that holds tracked changes is another change (`accept_existing`).
