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
- Google cuts a text at every line that is only `------` or `======`, whatever
  follows; not when a space comes first. It takes the date from the first
  bracket of the line: `Jane (QA) Doe` keeps its name but gets the time of the
  import as its date. A date in the future becomes now.
- Several `======` blocks in one note are several threads on that cell. An
  ordinary note becomes a thread when Google saves.

## Decision

**Write.** The copy of a thread is written in Google's form instead of the
notice, whenever an operation writes the copy (`add_thread`, `reply`,
`edit_comment`, `remove_reply`). Dates are UTC, as `dT`. Its author, `xr:uid`,
`threadedComments` and `persons` do not change. The copy of a thread nobody
touches keeps its text. An entry the old copy already had keeps its `ID#`
line; oxoffice makes no id. An entry without a known author is written
`tc={id}`, as Google does; one without a date takes the date before it.

In the copy only (the thread keeps the text and name as given), the line ends
are those of the form, a line of a text that is only `------` or `======` takes
one leading space, and the brackets of a name are written with their
look-alikes `❨` and `❩`. Reading undoes the last two.

**Read.** A note whose text is in Google's form reads as a thread: authors,
dates (as `dT` is written), replies. `======` opens the text; an entry is an
optional `ID#` line, then a line that ends with four spaces and a date between
brackets (the last one of the line, so names may have brackets), then its
text. A `------` or `======` line separates two entries only when an entry
follows it; otherwise it is text. Several blocks on one cell read as one thread,
by date, since a cell has one comment in oxoffice as in Excel. A note that does
not match stays a note, word for word. `tc={GUID}` is nobody (`None`), and the notice of Excel (recognised
by its link, not by its language) is taken apart into its comments, nobody's
and without a date of their own. Where a reply starts is said by a label in the
language of that Excel: the 28 of Excel for Mac are known; with any other, the
replies stay in the text of the first comment, so that no line is lost.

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
text is (whatever its line ends), its author is (or is unknown on one side) and
its date is to the second (or is missing on one side), so that a save by Google
does not report every reply; one reply is the same as one other at most. The render draws what Excel prints: a note in Google's form is
still that note. Rows, columns and sort move comments by their cell and need
nothing. When the last comment of a sheet goes, so does the private part Google
hangs on the comments (`commentsmeta0`), which nothing would relate to.

**Google's private data** (`commentsmeta0`, `xl/metadata`, the round-trip
signatures) is kept as it is. Tried both ways on files replaced in place in
Drive; see Learnings.

**Repair a workbook.** `Workbook::repair_threads` (CLI `xlsx repair-threads`,
Python `repair_threads`) does for every thread what an answer does for one,
without changing a comment: the notes Google saved threads in are threads
again, and the copies that do not say their thread in Google's form are
written. It returns how many it changed; a second call changes nothing. Not at
each save: an edit writes only what it was asked to. A thread without a copy
gets one (Excel drops such a thread); beside a note that is not its copy it
is left alone. The indexes are read once, so the cost follows the number of
threads (4,000 in half a second), except for threads without a copy: each one
added reads the notes and their drawing again (1,000 in four seconds), which no
known producer leaves in number.

**Not done**: matching the authors of a thread Google saved with those of an
older file.

**What stays a limitation** (`xlsx-threads-google-sheets`): Excel writes its
notice again at each save, so Google shows `tc={GUID}` after it; Google
destroys the threads when it saves, so Excel shows notes until oxoffice
repairs or touches them. Google's form has no resolved state: a thread resolved in Excel
or by oxoffice is open in Google, and one resolved in Google is left out of
the file it saves.

## Plan

One pull request: Rust, CLI, Python, the help texts, the limitation.

1. `comments_google.rs`: the text form both ways, with unit tests.
2. Reading, writing, taking up a Google thread, diff, render, removal.
3. Help of the CLI and Python, `oxoffice limitations xlsx`.
4. Checks in Excel and Google Sheets, with the files replaced in place in
   Drive: comments answered, rows and columns inserted and deleted, sort,
   sheets added, renamed and removed.

## Learnings

- Threads that lose their cell in Google (#878) were not reproduced. The files
  were commented and saved by Google, changed by oxoffice and written back over
  the same Drive file. Changes: rows and a column inserted, a row deleted, a
  sort, a sheet renamed, one added, one removed, a cell edited, a reply, a new
  thread. Every comment was on its cell, and the threads of the deleted row and
  sheet were gone from the panel.
- The same held with the private data removed, but an untouched thread then
  lost the account of its author (the picture, and "from an imported document"
  shown instead). Stale private data did not win over the notes that changed.
  So it is kept.
- Excel kept the threads taken up from Google as threads, with authors and
  replies, after a save.
- A file changed by oxoffice then saved by Google again reads back the same,
  with the dash line in a text and the brackets of a name.
- A name with brackets keeps its date with their look-alikes: `Jane (QA) Doe`,
  dated 20 November, showed that day in Google, as a name without brackets did,
  and Google saved both dates as written. The price: Google shows, and keeps in
  its own data, `Jane ❨QA❩ Doe`. oxoffice and the thread in Excel have the real
  brackets. (Earlier tries had a date in the future, which proves nothing:
  Google makes it now.)
- Excel for Mac 16.115 was run in each of its languages on one thread with a
  reply (`-AppleLanguages`). The title, the two labels and the indentation
  differ: Italian indents neither text, Japanese and Indonesian not the reply.
  "Kommentar:" is German, Danish, Norwegian and Swedish, with three labels for
  a reply, so the title says the language first.
- A thread marked resolved in Google was in no part of the file Google then
  saved: not among the notes, their shapes or the private data. Neither Excel
  nor oxoffice can know it was there.

## Links

- #878
- [Workbooks, second set](2026-11-28-xlsx-compute-restructure.md), piece 6
- [Google Slides: classic comments](2026-12-02-pptx-google-slides-interop.md)
