---
date: 2026-12-03
status: accepted
scope: docx, python, perf
---

# An edit of one cell paragraph costs that paragraph

## Context

An edit of one paragraph of a direct body table cell takes the local cell
route (`PyDocument::try_local_cell_paragraph_edit`, then
`apply_local_cell_edit`): `Paragraph.text` and, since #890, the property
setters of a cell paragraph or run. That route publishes the cell as a unit:
it clones the cell, compares it whole, reads the owner facts of a frame
holding the whole cell (`word_block_owners`), then matches and rebuilds every
owner of the cell. Editing a cell of N paragraphs paragraph by paragraph is
quadratic (#892).

Measured on a `--profile scaling` build of `main`, macOS arm64, one 1x1 table
whose cell holds N paragraphs, each paragraph edited once:

| N | `Paragraph.text` | `Run.bold` | `Paragraph.alignment` |
| --- | --- | --- | --- |
| 100 | 2.83 s (28 ms per edit) | 3.33 s | 3.26 s |
| 200 | 11.00 s (55 ms per edit) | 12.93 s | 12.72 s |

A profile of `Paragraph.text` at N = 200 puts 93 % of an edit in
`word_block_owners` on the cell's frame, about 0.28 ms per paragraph of the
cell.

The cell's story fingerprint is a hash of the cell's bytes, and every owner
of the cell (the cell, its paragraphs, its runs) and the table's piece facts
carry it. Keeping it current after an edit of one paragraph means serializing
the whole cell and stamping every owner of the cell again: cheaper than
today, but still linear in the cell per edit, so still quadratic.

## Decision

- **A paragraph route inside the local cell route.** When the edited
  paragraph's cell is admitted as today, the facade
  (`Document::direct_body_table_cell_paragraph_candidate`) clones paragraph
  `k` alone, runs the edit on it, localizes its run styles, and validates a
  frame holding the table's and the row's properties and the cell's
  properties with that paragraph alone (the model limits bound nesting along
  each path, and the paths through the paragraph are the same). The owner
  facts of that frame are read with the checked reader, as today, and placed
  at paragraph `k` of the cell. Only the paragraph's own owners are touched:
  its read facts, its runs (matched by run path), and the indexes of those
  runs. The piece gets paragraph `k` and its one paragraph fact; its routes,
  counts and the other owners of the cell stay. The facade commit
  (`commit_direct_body_table_cell_paragraph`) moves the paragraph in.
- **Handles as today.** A property edit (`publication` `None`) keeps every
  handle and is refused when the run paths change. `Paragraph.text` retires
  the paragraph's content and its runs, births the runs it adds, keeps the
  paragraph's other states and the document epoch. Every old run must be
  matched, as on the cell route.
- **The cell's story fingerprint is no longer kept current by this route.**
  The owners of the cell and the piece keep the cell story they hold, which
  then predates the edit, as the body story's already does. Nothing outside
  the debug checks trusts it: owner lookups, captures and the matching of old
  owners to new ones compare stories by kind, part and ordinal
  (`same_story_owner`, `property_owner_key`, the form and block route keys),
  and every facade call that checks a fingerprint refreshes the location first
  (#893). Within one piece the paragraphs of a cell share one story id, which
  `word_piece_owner_addresses` groups them by, and the route keeps it so. The
  debug checks of pieces and of local publications
  (`assert_table_piece_reads_fresh`, `assert_local_cell_publication`,
  `assert_word_pieces_rebuild`) set every story fingerprint aside, as the
  inventory's rebuild check (`assert_word_inventory_rebuilds`) already does.
  The piece's block is still compared whole with the live one before any
  local edit (`aligned_block`), which covers what the fingerprint said.
- **The story items of the paragraph stay.** A field or a drawing in a
  paragraph is a story item of the cell of its own, after the paragraph, so
  the paragraphs after it sit further on than their ordinal. The route
  checks that the edited paragraph yields as many items as before (the
  frame's cell items from the paragraph on, past the cell's own items such
  as its properties, against the next paragraph's place in the piece's
  routes), so the paragraphs after it keep their places. A
  `Paragraph.text` that drops a field or a picture falls back. A property
  edit keeps them: a paragraph holding a field, or one half of a field that
  spans paragraphs, stays on the route, and the frame read sets the piece's
  `holds_field` flag as the cell route does.
- **Fallback.** A paragraph that the frame read does not admit alone (a
  text box, a link, a raw cell child, a place other than `k` in the cell,
  as after a field or a drawing, an edit that changes its story items, or
  any check of today's route) goes to today's cell route with the same
  edited paragraph, so nothing that the local route takes today leaves it.
  `Cell.text` and the other whole-cell edits keep the cell route.
- **Not done.** The admission still checks the kinds of the cell's items
  and the piece is still compared whole with the live table (`aligned_block`):
  no copy, no serialization, about 7 % of an edit in a cell of 1600
  paragraphs. A paragraph that falls back still costs its cell: one after a
  field or a drawing of its cell, or in a cell with a raw child. The fixed
  cost of an edit is now the checked read of the one-paragraph frame, about
  90 % of it.

## Plan

One pull request.

1. Facade: the paragraph candidate and its commit, beside the cell ones.
2. Python: the paragraph route in `try_local_cell_paragraph_edit`, falling
   back to `apply_local_cell_edit`; the debug checks set fingerprints aside.
3. Tests: a timed case in `test_docx_scaling.py` that varies the paragraphs
   of one cell (fails on `main`), for `Paragraph.text` and the cell property
   setters, then a `Cell.text` of another cell (the piece stays aligned);
   handle and correctness tests (neighbours, runs retired or kept, a checked
   edit of the table afterwards, cell `Paragraph.xml` through the refresh,
   fields and pictures kept by a property edit or dropped by a text edit).
4. Checks: clippy (dev and scaling), fmt, the targeted files under debug
   assertions, the full checks on the branch.

## Links

- #892 (this), #890 (the property setters on the local cell route), #893
  (stored fingerprints are not trusted), #889.
- [specs/2026-12-03-docx-owner-story-lookup.md](2026-12-03-docx-owner-story-lookup.md)
