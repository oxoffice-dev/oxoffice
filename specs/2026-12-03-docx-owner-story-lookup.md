---
date: 2026-12-03
status: shipped
scope: docx, python, perf
---

# Finding a handle's story without listing every story

## Context

A Python handle bound to an owner (a paragraph, a run, a table or a cell)
finds its location through `PyDocument::current_{paragraph,run,table,cell}_owner`.
Each one refreshed the location the inventory stores with
`ParagraphLocation::refreshed` or `TableLocation::refreshed`, which call
`Document::stories()`: that serializes the main part and lists every story of
the document, one per table cell, to read the fingerprint of one story. So
`Paragraph.paragraph_format` cost the whole document, on a body paragraph as
on a cell paragraph, and the getters of a header paragraph cost the body
(#891). A profile put about 93 %
of the getter in `stories()`, most of it the serialization of the main part.

Measured on a `--profile scaling` build, a body table of 4 and of 256 rows of
4 cells, the fastest of 10 calls:

| Call | 4 rows | 256 rows |
| --- | --- | --- |
| `Paragraph.paragraph_format` in the body | 0.42 ms | 11.71 ms |
| `Paragraph.paragraph_format` in a cell | 0.42 ms | 11.71 ms |
| `Paragraph.paragraph_format` in a header | 0.84 ms | 23.49 ms |
| `Paragraph.alignment` in a header | 1.38 ms | 24.18 ms |

## Decision

- `current_*_owner` return the location the inventory stores, found by the
  owner's generation (`indexed_owner`, with the scan of the owners as the
  fallback). Its story is the owner's own by kind, part and ordinal, which is
  what owner lookups and captures compare (`same_story_owner` leaves the
  fingerprint out), so a capture such as the `paragraph_format` getter's
  reads no story at all.
- That fingerprint may predate an edit of the story, and the body story's is
  never kept (the inventory's rebuild check sets it aside). So every facade
  call that checks it refreshes it first, as before: the `Related` routes of
  `ParagraphLocation` and `TableLocation` already did, and the callers that
  pass the location to the facade directly (`xml` and `replace_xml` of a
  paragraph, a run, a table and a cell) now call
  `PyDocument::refreshed_owner`. The facade's fingerprint check is unchanged.
- One `refreshed` helper replaces the two copies and lists the stories of the
  story's own part (`Document::stories_in_part`): a header, a footer, a note
  or a comment is read alone, without the main part.
- Not done: a story of the main part (a cell, a nested table, a text box) is
  still refreshed by listing the main part's stories, and the facade read
  that follows serializes the main part again. The reads that go to such a
  story by its location (`xml` of a cell paragraph or of a run in a cell, the
  cells of a nested table) still cost the document, twice. Trusting the
  inventory's fingerprint there would save one pass but not the other, and
  making them cost their block needs a facade read of one body block's story,
  as `direct_body_table_xml` reads one body table. That stays in #891.

## Plan

One pull request:

- `test_owner_reads_cost_does_not_grow_with_the_table` in
  `test_docx_scaling.py` times the four calls above on the table documents
  of the row and cell setters, which now have a header (`OXOFFICE_SCALING`
  only); it fails on `main` with the numbers above.
- `test_kept_paragraphs_read_their_format_and_xml_after_edits_of_their_story_and_others`
  in `test_docx_table_edits_in_place.py`: handles into a cell, a nested table,
  a second table and a header read their format and XML as a new handle and
  the saved document do, after a format set on them and each cell edit of
  another cell; a change of rows still retires those of the table.

## Outcome

The same calls after the change, same build and documents:

| Call | 4 rows | 256 rows |
| --- | --- | --- |
| `Paragraph.paragraph_format` in the body | 0.004 ms | 0.004 ms |
| `Paragraph.paragraph_format` in a cell | 0.005 ms | 0.005 ms |
| `Paragraph.paragraph_format` in a header | 0.003 ms | 0.004 ms |
| `Paragraph.alignment` in a header | 0.61 ms | 0.69 ms |

The reproduction of #891 (the format of every cell paragraph of a table of 20
and of 80 rows of 5) went from 0.11 s and 1.44 s to under 0.01 s for both.
`xml` of a cell paragraph or run and the cells of a nested table still grow,
by about 3.5 times from 20 to 80 rows (about 4.6 ms and 17 ms per call).
Without the refresh before a direct facade call, `xml` of a cell paragraph
fails on a stale `TableCell` fingerprint after an edit of the cell: the
inventory's fingerprints of the main part's stories do go stale, so they are
not trusted.

## Links

- #891: the issue; what is not done stays there.
- #889, #890: the cell property setters on the local cell route, which found it.
- #892: an edit of one cell paragraph costs the whole cell.
