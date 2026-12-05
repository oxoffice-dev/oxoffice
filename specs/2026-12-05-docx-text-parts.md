---
date: 2026-12-05
status: accepted
scope: docx, cli, python
---

# docx text: a range, a section, a search and an outline

## Context

Issue #908 (items 1 and 2). On a document of 56 pages `docx text` prints
187,793 characters and `docx text --json` 487,227, whatever the question: a
section before editing it, the paragraphs around a change. Agents write the
same script again to cut the output (index, style and text of a range).

## Decision

One command, `docx text`, reads a part of the body and lists the outline,
instead of a second command: the filters are the same for both, so
`--outline --section "Methods"` is the headings of a section for free.

- **Body index**: the direct body child, as `layout --json`, `find_content_index`
  and `RunPosition` count them. A table and a block content control are one
  index.
- **Filters**, combined by intersection (a search inside a section inside a
  range):
  - `--range A-B`, inclusive; `A`, `A-` and `-B` also read. A first index past
    the body or after the last is refused; a last index past the body is cut.
  - `--section TEXT`: the heading and what it holds, down to the next heading
    of its level or higher (smaller or equal level number) on a later body
    index, else to the end of the body. Headings are those of
    `Document::headings` (style named `heading N` or id `HeadingN`, in a body
    paragraph or a block content control, not in table cells); the text is the
    accepted text with no list number. Exact match first, then
    case-insensitive; no match or several refuse and name the candidates
    (headings containing the text, else the first 20 headings).
  - `--grep TEXT` (literal, case-sensitive, `-i`/`--ignore-case`): the body
    indexes whose accepted text contains it, a table by all its cells.
    `--context N`: N body indexes either side, clamped to range and section,
    merged when they overlap or touch; plain text separates the others with
    `--` as grep does. JSON gives `selection.matches` and `selection.shown`.
- **Output**:
  - Plain text: what `text` prints for those indexes, a table one line per
    row. The other stories (headers, notes, comments) are left out of a
    filtered read; JSON says `scope: main` and `stories: []`. A filter that
    reads nothing prints a warning on stderr and exits 0.
  - `--numbered` (plain text only; JSON always carries both): each line is
    prefixed `[104 Heading1] `; no style gives `[104] `; a table and a control
    give `[12 table] ` and `[13 content-control] `, on every line of the item.
    Without a filter the other stories follow unprefixed.
  - `--json` keeps the records of `text --json` (paragraph, runs, path) for
    the selected body indexes, plus a `selection` object.
- **Outline**: `--outline` (also with `--json`): the headings with body index,
  level, style, text and page. Plain text, indented by level:
  `  [13 L2 Heading2 p2] 3.1 Support`. The page is the physical page of the
  first layout fragment of the heading's body index, from the deterministic
  layout (bundled fonts, as `inspect`'s `page_count`; the layout cache is
  shared); a heading inside a block content control has no page (`null`, no
  `pN`) until the page lookup of paragraphs in block controls lands (#909),
  the control's first fragment being wrong for a late heading; JSON adds `displayed_page` and `page_source`. `--numbered` and
  `--context` do not apply. Filters keep the headings inside a range or a
  section, or whose own text contains the search (not other text at its index).
- **Rust**: `Document::body_lines`, `section_range`, `select_text(&TextSelect)`
  and `outline(&TextSelect, pages)`; the CLI only formats. **Python**:
  `doc.select_text(body_range=, section=, grep=, ignore_case=, context=)`,
  `doc.section_range(heading)`, `doc.outline(pages=True, ...)`, with `BodyLine`,
  `TextSelection` and `OutlineEntry`.

A paragraph whose mark is deleted joins the next: its line is read by any
index it spans (`--range 1-1` finds it), and carries the last index.

Not done: heading numbers in `--section` (the layout is not run for a text
read), regular expressions, the other stories inside a filtered read, a page
per fragment of a split paragraph (item 3 of the issue gives pages of a text).

## Plan

One pull request: the facade (`document/text_parts.rs`), the CLI flags, the
Python binding with its stub, a Rust test over a body with a table and a
control, a CLI test on the corpus report, a short Python test, the scaling
suite's list of reads.

## Links

- Issue #908 (items 3 to 6 are in other pull requests).
