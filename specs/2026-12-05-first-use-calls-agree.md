---
date: 2026-12-05
status: accepted
scope: python
---

# First-use calls agree across docx, pptx and xlsx

## Context

Issue #907 counts the calls an agent gets wrong at first use: a name or a
type guessed from another module or from python-docx and python-pptx. This
spec covers rows A3, A4 and B1 to B5; A1, A2 and A5 are in another pull
request.

## Decision

- A3: `docx.Table.column_count` and `pptx.Table.column_count`. The
  `NotImplementedError` of docx `table.columns` names `table.column_count`
  and `len(table.rows[0].cells)` first. No python-docx `columns` object.
- A4: `__str__` and `__repr__` on the validation records (docx
  `ValidationReport`, `ValidationFinding`, `FormValidationIssue`; pptx
  `ValidationIssue`) and on the diagnostics of imports, exports, comparison
  and mail merge. A finding prints `severity: message`; a report prints
  `valid` or `invalid` and one line for each finding. xlsx has no such
  record.
- B1: `Presentation.open(path)`. The three constructors and `open` take a
  path or a seekable binary stream.
- B2: `paragraph.style` keeps giving the style id (documented). `style_name`
  gives the display name on docx paragraph, run, table and story paragraph.
  pptx `Table.style_id` is already named for what it gives.
- B3: a property that exists on one kind of shape raises `ShapeKindError`, an
  `AttributeError` and a `ValueError`, so `getattr(shape, "image", None)`
  works and `except ValueError` still does.
- B4: xlsx `add_thread` and `reply` take `at` as a `datetime` or the ISO 8601
  string `Comment.date` gives. docx and pptx dates are strings both ways, or
  `datetime` both ways: nothing else to change.
- B5: `Paragraph.add_run()` and docx `Cell.add_paragraph()` take an optional
  text (pptx `add_run` already did).

## Plan

One pull request. One Python test module, `test_first_use_calls.py`.
