---
date: 2026-11-29
status: accepted
scope: xlsx
---

# Workbooks: read and write the document properties

## Context

A presentation reads and sets its core, application and custom properties; a workbook has no API for them
([#804](https://github.com/oxoffice-dev/oxoffice/issues/804)). A script that builds or migrates workbooks cannot set a
title, an author, keywords or a custom property (openpyxl's `wb.properties`).

## Decision

| Surface | Reads | Writes |
| --- | --- | --- |
| Rust (`oxoffice-xlsx`) | `Workbook::core_properties()`, `application_properties()`, `custom_properties()`, `custom_property(name)` | `set_core_properties(CoreProperties)`, `set_application_properties(AppProperties)`, `set_custom_property(CustomProperty)`, `remove_custom_property(name)` |
| CLI | `inspect --json`: `metadata` (the fifteen core fields, named as in `oxoffice pptx inspect --json`), `app_properties`, `custom_properties` | edit map `{"core_properties": {...}}`, `{"app_properties": {"company", "manager"}}`, `{"custom_property": name, "value" or "date"}`, `{"remove_custom_property": name}` |
| Python | `Workbook.core_properties`, `app_properties`, `custom_properties`, as `oxoffice.pptx.Presentation` | the same objects: `core_properties.title = ...`, `app_properties.company = ...`, `custom_properties.set(name, value)`, `.delete(name)` |

Rules:

- **The code is shared.** The patching of `docProps/core.xml`, `app.xml` and `custom.xml` (a field changed in place, the
  rest of the part kept, a missing part made with its relationship and content type) is `oxoffice_opc::properties`,
  moved from the PowerPoint facade, which calls it; each facade keeps its own staging. The Python layer shares the
  date helpers of `oxoffice-py-support` (and the file-time check moved there from the Word binding).
- **What is kept.** An edit changes the fields it is given and nothing else of the part (`HeadingPairs` and
  `TitlesOfParts` of `app.xml` stay), the other parts stay byte for byte, and a package without `docProps/custom.xml`
  gets none until a custom property is set.
- **`modified` and `lastModifiedBy`.** A save never changes them, as in a presentation: the caller sets them.
- **Application properties.** All are read; the company and the manager are set (an empty value or `None` removes
  one). The counts of a presentation (slides, notes) have no meaning here.
- **Custom properties.** Typed: text (`lpwstr`, `lpstr` kept when the property was one), number (`i4` for an integer of 32
  bits, `r8` for a float), bool, date (`filetime`, a UTC RFC 3339 text). A property that exists keeps its place and its
  identity; a new one gets the first free identifier from 2. Setting the value a property holds changes nothing;
  removing a name the workbook lacks is nothing to remove.
- **Strict Open XML.** The core and application properties of a Strict workbook read and are edited as in a
  Transitional one (the relationship to `app.xml` is the Strict twin, its root is in the Strict namespace, kept). The
  custom part is in Strict namespaces its model does not read, and a Strict workbook that holds one is not known: the
  custom properties of a Strict workbook read as none and an edit of them is refused, naming the way out (save it as
  Transitional). Supporting them means the Strict namespaces and relationship type in `oxoffice-core` and
  `oxoffice_opc::properties`; it waits for a real file.
- **A change of the sheet list** (add, rename, remove, move) writes `app.xml` again without its lists of sheet names; the
  application properties read afterwards come from the package.
- **A part that does not read** (malformed XML, a relationship to a part that is missing) reads as no properties, and
  refuses an edit with the reason; the workbook opens and saves as it was.

## Tests

Rust: table-driven on the corpus (Excel, LibreOffice, Google, Strict): read, patch in place, parts made, typed
custom values, refusals that change nothing. One CLI smoke test and one Python smoke test; openpyxl reads the result.
