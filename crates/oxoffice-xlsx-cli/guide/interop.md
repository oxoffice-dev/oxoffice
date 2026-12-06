# Workbooks opened in Excel, Google Sheets and LibreOffice

What other applications do with a workbook oxoffice saved. Edit in place, and say in one line to the user what the
application they named will show differently.

## Comments in Excel and Google Sheets

oxoffice writes each thread in the form Excel reads and in the one Google Sheets reads, and reads both; each
application keeps only its own when it saves the `.xlsx` (what each one loses: `oxoffice limitations xlsx`).

- **Repair right after opening** a workbook that people also open in Excel or Google Sheets: `wb.repair_threads()`
  (`oxoffice xlsx repair-threads F -o OUT [--json]`), before the other edits. It returns how many threads it changed;
  a file that needs nothing gives 0 and saves the same bytes, so the call is safe every time. Every thread then
  shows in both with the authors, dates and replies the file still holds.
- **Calls that repair on their own**: `ws.reply`, `ws.edit_comment` and `ws.remove_reply` repair the thread they
  touch, and `ws.resolve` a thread that Google Sheets saved. The other threads of the workbook wait for
  `repair_threads`.
- **A discussion is a thread**, not a note: `ws.add_thread(cell, author, text)`, then `ws.reply(cell, author,
  text)`; Google Sheets shows the authors of both.
- **Resolving**: when the file must keep a thread, reply in Google Sheets instead of resolving it there, and
  resolve it with `ws.resolve(cell)` or in Excel (why, and what neither application gives back: the limitation).

## Cached values for LibreOffice, pandas and other readers

A reader that does not calculate (pandas, a script, a preview) shows the values cached in the file: oxoffice writes
the ones it calculates, so they are current unless a formula was skipped (`oxoffice xlsx calc F` lists those).
For LibreOffice, `--drop-cached-values` on a writing command drops every formula's cached value, so that it computes
them on open. `--no-calc` and `wb.set_session_calculation("manual")` defer the work of many edits, and
`wb.recalculate()` or `wb.set_session_calculation("automatic")` does it once; neither changes the file's mode.
`wb.calculation = "manual"` is saved: the file reopens manual, in Excel too.
