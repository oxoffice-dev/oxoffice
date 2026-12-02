---
date: 2026-12-02
status: accepted
scope: xlsx, cli, python
---

# Workbooks: comment threads that Google Sheets shows, and reading them back

## Context

An `.xlsx` opened in Google Sheets without conversion stays an `.xlsx`: people
edit it in Google, in Excel and with oxoffice in turn (#878). Google ignores
`threadedComments` there. It shows the copy of each thread among the notes
(`xl/comments1.xml`), which Excel and oxoffice write for old versions of Excel:
author `tc={id}`, text an English (or translated) notice and every comment in
one block. And when Google saves, it drops the threads and their people and
writes each thread as a note without an author, in a text form of its own:

```
======
ID#doco.<id>
Jane Doe    (2026-12-02 15:15:40)
Hello from a thread
------
ID#doco.<id>
John Roe    (2026-12-02 15:21:55)
Hello from a reply
```

oxoffice 0.13 listed that as one note and refused to answer it.

Checked on 2026-12-02 with Google Sheets and Excel for Mac 16.115 (the tables
of what was tried are in #878):

- Google reads this text in a copy as a thread, with or without the `ID#`
  lines; Excel keeps the thread as long as the author of the copy is exactly
  `tc={id}`, whatever its text, and writes its own notice again when it saves.
- An Excel thread saved by Google has `tc={GUID}` as its first author and the
  notice as its text, with `Comment:` and `Reply:` blocks (French:
  `Commentaire :` and `Réponse :`): who wrote them is lost.
- A thread entry without `personId` makes Excel drop **every** thread of the
  sheet. Excel keeps an entry whose person is unknown, or has an empty name,
  with `personId` all zeros and no person: its own form for "nobody". A reply
  without a date is kept.

## Decision

**Write.** The copy of a thread is written in Google's form instead of the
notice, whenever an operation writes the copy (`add_thread`, `reply`,
`edit_comment`, `remove_reply`). Dates are UTC, as `dT`. Its author, `xr:uid`,
`threadedComments` and `persons` do not change. The copy of a thread nobody
touches keeps its bytes. An entry the old copy already had keeps its `ID#`
line; oxoffice makes no id. An entry without a known author is written
`tc={id}`, as Google does; one without a date takes the date before it.

**Read.** A note whose text is in Google's form reads as a thread: authors,
dates (as `dT` is written), replies. `======` opens the text; an entry is an
optional `ID#` line, then a line that ends with four spaces and a date between
brackets (the last one of the line, so names may have brackets), then its
text. A `------` or `======` line separates two entries only when an entry
follows it; otherwise it is text. A note that does not match stays a note, word
for word. `tc={GUID}` is nobody (`None`), and the notice of Excel (recognised
by its link, not by its language) is taken apart into its comments, nobody's
and without a date of their own.

**Answer such a thread.** Compared:

| | Google | Excel |
|---|---|---|
| A. keep the note, append to its text | a thread | a note full of `======` and `------`, no reply, no author; a person cannot answer it |
| B. make it a thread again, its copy in Google's form | a thread, from the copy | a thread: authors, dates, replies, Resolve |

**B**, for the thread an operation touches (`reply`, `edit_comment`, `resolve`,
`remove_reply`): it gives back to Excel what Google took, and costs Google
nothing. Entries with no known author name the all-zero person. The other
threads of the sheet stay as Google wrote them until touched.

**Elsewhere.** `add_note` on a cell that reads as a thread is refused, as on any
thread. The comparison of two workbooks takes a reply as the same when its
text is, its author is (or is unknown on one side) and its date is to the
second (or is missing on one side), so that a save by Google does not report
every reply. The render draws what Excel prints: a note in Google's form is
still that note. Rows, columns and sort move comments by their cell and need
nothing. When the last comment of a sheet goes, so does the private part Google
hangs on the comments (`commentsmeta0`), which nothing would relate to.

**Not done**: converting every Google thread of a workbook at once; matching
the authors of a thread Google saved with those of an older file.

**What stays a limitation** (`xlsx-threads-google-sheets`): Excel writes its
notice again at each save, so Google shows `tc={GUID}` after it; Google
destroys the threads when it saves, so Excel shows notes until oxoffice
touches them.

## Plan

One pull request: Rust, CLI, Python, the help texts, the limitation.

1. `comments_google.rs`: the text form both ways, with unit tests.
2. Reading, writing, taking up a Google thread, diff, render, removal.
3. Help of the CLI and Python, `oxoffice limitations xlsx`.
4. Checks in Excel and Google Sheets, with the files replaced in place in
   Drive: comments answered, rows and columns inserted and deleted, sort,
   sheets added, renamed and removed.

## Links

- #878
- [Workbooks, second set](2026-11-28-xlsx-compute-restructure.md), piece 6
- [Google Slides: classic comments](2026-12-02-pptx-google-slides-interop.md)
