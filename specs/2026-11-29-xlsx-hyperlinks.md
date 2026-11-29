---
date: 2026-11-29
status: accepted
scope: xlsx
---

# Workbooks: read and write the hyperlinks of cells

## Context

Hyperlinks are kept through every edit and move with inserted or removed rows, and the render reads them, but no API
reads or writes one ([#775](https://github.com/oxoffice-dev/oxoffice/issues/775), box 2). A script cannot give a new
row the mail link its neighbours have.

## Decision

| Surface | Reads | Writes |
| --- | --- | --- |
| Rust (`oxoffice-xlsx`) | `Cell::hyperlink`, `Worksheet::hyperlinks()` | `WorksheetMut::set_hyperlink(range, Hyperlink)`, `remove_hyperlink(range)` |
| CLI | `cells --json`: `hyperlink` on each cell; `inspect --json`: `objects.hyperlinks` | edit map `{"hyperlink": "B2", "target"?, "location"?, "tooltip"?, "display"?}`, `{"remove_hyperlink": "B2"}` |
| Python | `Cell.hyperlink`, `Worksheet.hyperlinks` | `Worksheet.set_hyperlink(range, target=None, *, location, tooltip, display)`, `remove_hyperlink(range)` |

A `Hyperlink` is `range` (read only, `B2` or `B2:C2`), `target`, `location`, `tooltip`, `display`.

Rules:

- **Where it leads.** `target` is an address outside the workbook, kept as the file stores it (no scheme added). It is a
  relationship of the sheet, type hyperlink (the Strict twin in a Strict workbook), `TargetMode="External"`, named by the
  link's `r:id`. `location` is a place of the workbook (`Sheet2!A1`, `'My Sheet'!B2:C3`, a defined name); with a
  `target` it is a place in the other file. A `target` that starts with `#`, and a relationship that names a place, read
  and write as a `location`; a leading `#` of a `location` is dropped. A link that has a `target` keeps its `location` through every
  change of this workbook (inserted or deleted rows, a sheet renamed): it is a place of the other file.
- **The element.** `hyperlinks` goes at its schema position (after `dataValidations`, before `printOptions` and
  `pageMargins`), staged as one block like `cols`. The links this library does not replace stay as read, attributes
  such as `xr:uid` included; a root that binds no prefix to the relationships namespace gets `xmlns:r` on the element.
- **Replacing and removing.** A link on exactly the cells of `range` is replaced where it was. A link that shares only
  some of them is refused, naming it. `remove_hyperlink(range)` removes every link wholly within `range` (a link that
  reaches beyond it is refused; none found is refused). A relationship goes when no link names it any more (a link that
  deleting rows or columns drops included), and the sheet's relationships part with its last relationship; one the replaced link held for the same address is kept.
- **The cells.** Values and styles are not touched: the caller sets the text and the look of a link.
- **Refused, nothing changed.** A link that leads nowhere, an empty target or location, a control character, a tooltip
  over 255 characters, an internal location that names a sheet the workbook lacks, a range that is not a cell or a
  rectangle.
- **Reading by cell.** `Cell.hyperlink` is the link over the cell (of several, the first of the file); the sheet's
  links are read once into a lookup that an edit of the links forgets.

## Plan

One pull request: facade, CLI, Python, with the Rust table tests and one CLI and one Python smoke test. That openpyxl
reads what is written was checked by hand once; openpyxl is not a test dependency.

## Links

[#775](https://github.com/oxoffice-dev/oxoffice/issues/775); earlier: [Workbooks: open and save without loss, read and
edit cells, a new workbook](2026-11-27-xlsx-open-read-edit.md).
