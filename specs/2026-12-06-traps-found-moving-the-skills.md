---
date: 2026-12-06
status: accepted
scope: docx, pptx, xlsx, cli, python
---

# The traps found while moving the skills' facts

## Context

Moving the facts of the skills' reference pages into docstrings and help
([the agent guide spec](2026-12-06-agent-guide-in-the-tool.md), pull requests
4-6) meant checking each fact against the code. About twenty facts were
warnings about a trap: a value accepted and ignored, a result that looks
complete and is not, a silent change. Rule 11 says such a trap is designed
away before it is labelled, so none of them was written as a warning. The
maintainer asked for all of them to be fixed before 0.18.0, rather than
filed.

## Decision

Each trap is fixed in the code, reaches the Rust API, the CLI and Python
(rule 3), comes with a test that fails without the fix, and its docstring or
help says the new behaviour. Grouped by cause into six pull requests:

1. **Files that carry a protection** (all formats).
   - A file opened with a password is saved with the same password unless the
     caller asks for a plain file explicitly (as Office does): Python
     `remove_password()` on the document, presentation or workbook, then
     `save`; on the command line `--decrypt`. Today `save` writes it plain
     with no word. `save_encrypted` is unchanged. A caller who used `save` to
     decrypt calls `remove_password()` first (breaking).
   - The "output already exists" error names `--force` only on a command that
     has it.
2. **Word, text and replacement** (CLI and Python).
   - `text` with one unreadable story part keeps every other story and names
     the part it left out, on stderr and in the `left_out` list of
     `text --json`; today it drops them all.
   - `replace` on the command line refuses a pair that matches nothing unless
     the caller says zero is expected; today the Word and Excel commands exit
     0 having replaced nothing. PowerPoint's `replace` already refuses it:
     Word and Excel take its rule and its spelling of "zero is expected".
   - A match that straddles a boundary the replacement cannot edit is refused
     with an error naming it, as `add_comment_on_text` refuses such a range,
     instead of being skipped and left out of the count: `replace_all`,
     `try_replace_text` and `replace_all_regex` alike (breaking for a caller
     that relied on the skip). The boundary may be the start or the end of a
     complex field's result (PAGE, MERGEFIELD, REF), and a match inside that
     result is refused too: the result is the field's own (Word may compute
     it again; a locked field or a form field's text is kept) and the
     replacement cannot edit it. The search knows a complex field's result
     wherever its marks sit: a field left open at the end of its paragraph
     (a table of contents, a REF whose result spans paragraphs) or one
     whose result holds another field inside a hyperlink, as Word writes
     the first entry of every table of contents; the walk of a story
     carries the open fields from one paragraph to the next, and a scoped
     replacement reads them from the story before its block (a cell from
     the paragraphs before the cell, those of the cells before it
     included). The open
     fields are a shared stack with a running count of those that hold
     their text, so thousands of begins a broken file never closes keep
     each paragraph's cost the same. A scoped replacement looks at each
     paragraph before its block without walking it: the first element of
     each raw run child (the run's own attributes skipped), the smart tags
     and custom XML around runs, simple fields, and the runs of content
     controls and insertions; only a paragraph where a mark may sit is
     walked, and debug builds check every skip against the walk. That look
     costs about 0.35 microseconds a paragraph in a timing build (2.8 ms
     before the last paragraph of 8,000, against 120 ms with a byte search
     of every raw child); a per-document index of the paragraphs that
     leave a field open is the follow-up that makes it free. The text of a
     table of contents' entries is the exception: it is replaced like body
     text, so a heading and its entry change together, as Word's update
     would write them, but a field inside an entry (the PAGEREF of its page
     number) is a field result. A match inside a simple field's result
     directly in the paragraph is still replaced; inside a content control
     or a tracked insertion it is a field result, as the replacement does
     not write through that wrapper into the field.
   - Decided at review: the refusal stays the default, and `allow_unreached`
     is its explicit way out on the batches, regex ones included (Python
     `replace_all`, `replace_all_regex`, `replace_all_regex_expected`; Rust
     `ReplaceOptions` on `try_replace_all_checked`,
     `try_replace_all_regex_checked`, `replace_all_regex_with`; CLI
     `--allow-unreached`, now allowed with `--regex`). With it a match across
     an edge or in a field's result is left as it is, the others are
     replaced, the count leaves it out, and it is named: Rust
     `ReplacementReport::left`, Python `UnreachedTextWarning`, CLI stderr and
     `left` in `--json`. Without it the refusal names that way out. Scoped
     replacements stay refuse-only.
   - The pair numbers of a `replace` error count from 1 in the three formats,
     as every other number the CLI prints.
3. **Word, structure** (Python and CLI where a command exists).
   - `find_content_index(text)` and `find_content_indices` skip the blocks of
     a table of contents, so a heading never matches its TOC entry.
   - `bind_content_controls` refuses a key that names no control, unless the
     caller passes `ignore_unknown=True` (one dictionary for several
     templates).
   - `Paragraph.numbering` refuses a `num_id` the document does not define.
   - A bare `int` given as a page geometry length (margins, page size, gutter,
     header and footer distance) below 0.05 inch (45720 EMU) is refused: it is
     EMU, and `1440` meant as twips was stored as 2 twips; the threshold
     catches every page size and margin in twips too (Letter is 15840). A
     `Length` (`Twips(1440)`, `Inches(1)`) and zero are accepted as before.
     This amends [one rule for Python length
     arguments](2026-11-21-one-rule-for-python-length-arguments.md) for page
     geometry only.
4. **Word, conversions and copies**.
   - Markdown and HTML pictures wider than the text column are scaled down to
     it, keeping their aspect ratio, never up.
   - `import_fragment` keeps the source's default font on the text it imports.
   - `clone_content` copies the comments of what it copies, with new ids.
5. **Excel**.
   - A formula that names a sheet the workbook lacks, or a sheet name with a
     space that is not quoted, is refused where it is set.
   - `import_csv` refuses a one-line `str` that names an existing file: a file
     is a `pathlib.Path`.
   - A new workbook in automatic mode is not left asking for a calculation
     after an edit that was calculated; a workbook set to manual stays manual
     once saved and opened again.
6. **PowerPoint**.
   - `XL_CHART_TYPE` takes python-pptx's members and values for lines and
     scatters: today `LINE` carries the value of python-pptx's `LINE_MARKERS`
     (65) and draws markers, and `XY_SCATTER` the value of `XY_SCATTER_LINES`
     (74). `LINE` becomes 4 (no markers) and `XY_SCATTER` -4169 (markers
     only); `LINE_MARKERS`, `XY_SCATTER_LINES` and the other members of the
     two families that python-pptx has are added. A chart read from a file
     reports the member that matches it. A caller who wanted markers with
     `LINE` writes `LINE_MARKERS` (breaking). Word's charts follow the same
     enum.
   - `from_odp` reports a placeholder it turns into a text box.
   - `validate` gives the same verdict in Python and on the command line.
   - The footer command and `set_header_footer` share their defaults.
   - `slide import` takes the destination layout, as Python does.
   - `TextFrame.auto_size` set to fit the text in the shape writes the scale
     the text needs, not only the flag, measuring that frame's slide alone
     (a layout or master frame on the first slide that shows it). A frame it
     cannot measure keeps the flag alone, with a warning, never an error.
     Text that fits at no scale gets the smallest one, as in PowerPoint, from
     the setter and from `refresh_autofit`, which no longer raises for it
     (breaking). A font measured with its metric clone (Carlito for Calibri,
     Caladea for Cambria, Liberation for Arial, Times New Roman and Courier
     New) is not reported; an approximate stand-in is, once per font. A text
     too long for its fonts to be checked is measured all the same, with a
     diagnostic, on every fit path.

Not traps, left as they are:

- The `Shape.text` setter gives the new paragraphs the first run's format:
  the text keeps its look, which is what a caller replacing a title wants.
- `fill.type` reads `None` for a shape drawn from its theme style, as in
  python-pptx: the fill is inherited, not set.
- Core property dates are stored to the second: Office writes whole seconds
  and python-pptx too; the value reads back at the precision the file keeps,
  and the docstring says so.
- Saving an edited signed document (Word, PowerPoint, Excel) keeps the
  signature parts as evidence and marks them invalidated; `verify` reports
  them invalid. That is not silent; the `save` docstrings and the help of the
  signing commands say it.
- `update_bibliography` raising for a style other than APA 6th is not silent:
  it is a feature not written yet.

## Plan

Six pull requests, in parallel, each with its tests and an independent review
(rule 9). A change that alters what an existing caller gets (the password
kept, the straddling refusal, the bare-int threshold, `ignore_unknown`, the
formula and `import_csv` refusals, the chart members) carries a
`BREAKING CHANGE:` footer and a line in the 0.18.0 release notes, with what
to write instead. Release 0.18.0 once they and pull requests 4-6 are merged.

## Links

- [The agent guide lives in the tool](2026-12-06-agent-guide-in-the-tool.md)
