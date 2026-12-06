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
     caller asks for a plain file explicitly (as Office does). Today `save`
     writes it plain with no word.
   - A signed document (Word, PowerPoint) whose content changed is not saved
     with a signature that no longer matches: the save is refused with a plain
     error naming the explicit way to drop the signatures. Saving an unchanged
     signed file keeps them.
   - The "output already exists" error names `--force` only on a command that
     has it.
2. **Word, text and replacement** (CLI and Python).
   - `text` with one unreadable story part keeps every other story and names
     the part it left out; today it drops them all.
   - `replace` on the command line refuses a pair that matches nothing unless
     the caller says zero is expected; today it exits 0 having replaced
     nothing. The same rule holds for PowerPoint and Excel `replace`.
   - `try_replace_text` and `replace_all_regex` refuse a match that straddles a
     boundary they cannot edit, as `replace_all` does, instead of skipping it.
   - The pair numbers of a `replace` error count from 1, as every other number
     the CLI prints.
3. **Word, structure** (Python and CLI where a command exists).
   - `find_content_index(text)` and `find_content_indices` skip the blocks of
     a table of contents, so a heading never matches its TOC entry.
   - `bind_content_controls` refuses a key that names no control.
   - `Paragraph.numbering` refuses a `num_id` the document does not define.
   - A bare `int` given as a page geometry length (margins, page size, gutter,
     header and footer distance) below one point is refused: it is EMU, and
     `1440` meant as twips was stored as 2 twips. A `Length` (`Twips(1440)`,
     `Inches(1)`) and zero are accepted as before.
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
   - `XL_CHART_TYPE.LINE` draws lines without markers and `XY_SCATTER` markers
     without lines, as python-pptx (`LINE_MARKERS`, `XY_SCATTER_LINES` draw
     both).
   - `from_odp` reports a placeholder it turns into a text box.
   - `validate` gives the same verdict in Python and on the command line.
   - The footer command and `set_header_footer` share their defaults.
   - `slide import` takes the destination layout, as Python does.
   - `TextFrame.auto_size` set to fit the text in the shape writes the scale
     the text needs, not only the flag.

Not traps, left as they are:

- The `Shape.text` setter gives the new paragraphs the first run's format:
  the text keeps its look, which is what a caller replacing a title wants.
- `fill.type` reads `None` for a shape drawn from its theme style, as in
  python-pptx: the fill is inherited, not set.
- Core property dates are stored to the second: the file format holds
  seconds, as python-pptx writes them.
- `update_bibliography` raising for a style other than APA 6th is not silent:
  it is a feature not written yet.

## Plan

Six pull requests, in parallel, each with its tests and an independent review
(rule 9). Release 0.18.0 once they and pull requests 4-6 are merged.

## Links

- [The agent guide lives in the tool](2026-12-06-agent-guide-in-the-tool.md)
