<div align="center">

<img src="assets/logo.svg" alt="oxoffice logo" width="128">

# oxoffice

**Word, PowerPoint and Excel files in pure Rust: read, write, edit, compare and render `.docx`, `.pptx` and
`.xlsx`, from Rust, the command line or Python.**

[![CI](https://github.com/oxoffice-dev/oxoffice/actions/workflows/ci.yml/badge.svg)](https://github.com/oxoffice-dev/oxoffice/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/oxoffice-dev/oxoffice?label=release&color=4f46e5)](https://github.com/oxoffice-dev/oxoffice/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-22c55e)](LICENSE)
[![Platforms](https://img.shields.io/badge/platforms-Linux%20%7C%20macOS%20%7C%20Windows-0ea5a4)](#-install)
[![Python](https://img.shields.io/badge/python-3.10%2B-f97316)](#-python)

</div>

| ![A redline of two versions of a lab report, rendered by oxoffice](assets/screenshot-docx.png) | ![A slide with a table, a process and three figures, rendered by oxoffice](assets/screenshot-pptx.png) |
|:---:|:---:|
| 📝 A redline of two versions of a report, in reviewer colours | 📊 A slide built and rendered from code |

<p align="center"><sub>Both pictures come straight out of oxoffice: no Word, no PowerPoint, no LibreOffice.</sub></p>

## ✨ Why oxoffice

- 🦀 **One engine, three doors**: a Rust API, an `oxoffice` command for everything that makes sense in a
  shell, and an `oxoffice` Python package that covers nearly all of it for when the shell is not enough.
- 📄 **Word and PowerPoint as equals**, with Excel workbooks joining them: they open, read, edit, calculate, render and save today.
- ✍️ **Edits that keep the file intact**: unmodelled XML is carried over verbatim, child order follows the
  schema, and text changes keep their formatting.
- 🔍 **Real review tools**: list, accept and reject tracked changes, compare two versions into a redline,
  work with comments.
- 🖨️ **Rendering without an office suite**: PDF, PNG, HTML and Markdown, with bundled fonts so the output is
  the same on every machine; a render takes a system font only for characters they lack, such as most
  Chinese, Japanese and Korean text (`--bundled-fonts-only` never does).
- 🚫 **Nothing to install around it**: no Office, no LibreOffice, no conversion service, no network.

## 🚀 Quick start

### 📦 Install

| Channel | Command |
| --- | --- |
| 🐚 Installer, Linux and macOS | `curl -fsSL https://github.com/oxoffice-dev/oxoffice/releases/latest/download/install.sh \| sh` |
| 🪟 Installer, Windows | `powershell -ExecutionPolicy Bypass -c "irm https://github.com/oxoffice-dev/oxoffice/releases/latest/download/install.ps1 \| iex"` |
| 🐍 PyPI | `pip install oxoffice`, `uv add oxoffice` or `uv tool install oxoffice` |
| 🟢 conda | `pixi global install -c https://prefix.dev/hadim/oxoffice -c conda-forge oxoffice` |
| 📦 GitHub release | binaries, wheels and checksums on the [releases page](https://github.com/oxoffice-dev/oxoffice/releases) |
| 🦀 Rust | `oxoffice-docx = { git = "https://github.com/oxoffice-dev/oxoffice", tag = "v0.1.0" }` |
| 🟨 JavaScript | `npm install https://github.com/oxoffice-dev/oxoffice/releases/download/v<version>/oxoffice-<version>.tgz`, see [JavaScript](#javascript) |

The installers and the Python channels all give you the `oxoffice` command, and the Python channels also give
you the `oxoffice` package. Every release ships `SHA256SUMS`, an SBOM and a signed build provenance: check any
file with `gh attestation verify <file> --repo oxoffice-dev/oxoffice`. Details, pinning and verification:
[docs/INSTALL.md](docs/INSTALL.md).

### Command line

```bash
oxoffice docx inspect report.docx
oxoffice docx text report.docx
oxoffice docx text report.docx --outline
oxoffice docx text report.docx --section "Methods" --numbered
oxoffice docx convert report.docx --to pdf
oxoffice docx replace report.docx -p "{{client}}" -v "Acme" -o out.docx
oxoffice docx diff v1.docx v2.docx

oxoffice pptx outline deck.pptx
oxoffice pptx render deck.pptx -o slides/
oxoffice pptx convert deck.pptx --to md
```

### Python

```python
from oxoffice.docx import Document
from oxoffice.pptx import Presentation

doc = Document()
doc.add_heading("Quarterly report", level=1)
doc.add_paragraph("Revenue grew by 12 %.")
doc.save("report.docx")

deck = Presentation("deck.pptx")
for slide in deck.slides:
    for shape in slide.shapes:
        if shape.has_text_frame:
            print(shape.text_frame.text)
```

The Python API starts from the names of python-docx and python-pptx, so most code reads the same, but it is not bound to them: it differs where that makes it safer or simpler, for example `save` refuses to overwrite the file a document was opened from.

### Rust

```toml
[dependencies]
oxoffice-docx = { git = "https://github.com/oxoffice-dev/oxoffice", tag = "v0.1.0" }
```

```rust
use oxoffice_docx::Document;

let mut doc = Document::new();
doc.add_paragraph("Hello from Rust");
doc.save("hello.docx")?;
```

### JavaScript

Word, PowerPoint and Excel files in the browser and in Node.js, from WebAssembly built from the same code, with nothing
uploaded anywhere. **[Try it in your browser](https://oxoffice-dev.github.io/oxoffice/)** (it goes live with the first release
that carries the package): load a sample or a file, see it, and run the calls that change it.

Each release attaches the package as `oxoffice-<version>.tgz`; install it by that URL with npm, pnpm, yarn or bun (it is
not published to npm):

```bash
npm install https://github.com/oxoffice-dev/oxoffice/releases/download/v<version>/oxoffice-<version>.tgz
```

```js
import init, { WasmDocument } from "oxoffice/docx";
import { loadFonts } from "oxoffice/fonts";

await init();
const doc = new WasmDocument();
doc.addHeading("Quarterly report", 1);
doc.addParagraph("Revenue grew by 12 %.");

await loadFonts(); // the fonts a render needs, loaded once
const pdf = doc.toPdf(); // a Uint8Array
```

`oxoffice/docx`, `oxoffice/pptx` and `oxoffice/xlsx` are separate modules, loaded when imported. A page cannot import
the package from a release URL (release assets send no CORS headers), so a page bundles it or serves the files itself,
as the demo does; importing from a CDN has to wait for an npm publish. The package's own
[README](scripts/js_package/README.md) has the API for each format and the notes for Vite.

### For agents

An agent needs nothing but the tool: `oxoffice docx guide` (or `pptx`, `xlsx`) prints how to do a task with this
version, its traps, the rules that keep a file intact and the pages to read next; words search every page
(`oxoffice docx guide comment`). In Python, `print(oxoffice.docx.guide())`. The pages are plain Markdown in
[docx](crates/oxoffice-docx-cli/guide), [pptx](crates/oxoffice-pptx-cli/guide) and
[xlsx](crates/oxoffice-xlsx-cli/guide).

## 🧰 What it does

A tour by family rather than a full list, as `main` stands, a step ahead of the last release: each command's
`--help`, the Python type stubs and the examples of [oxoffice-skills](https://github.com/oxoffice-dev/oxoffice-skills)
go into the details. ✅ works, ⚠️ works with a gap still to fix, ❌ not yet, — does not apply. The note says what a
⚠️ lacks. A row stays ✅ for a case refused on purpose, for edits that cost more on large files and for what is
[not planned](#not-planned). `oxoffice limitations` in a build of `main`, one file per case in
[crates/oxoffice-cli/limitations](crates/oxoffice-cli/limitations), and, from the release after 0.1.0, a limitations
page attached to each [release](https://github.com/oxoffice-dev/oxoffice/releases) give every known limitation its
workaround, ⚠️ or not, with a few that touch whole files: edits and form operations that cost more as a Word document
grows.

### 📝 Word

| Family | Read | Edit | Create | Notes |
| --- | :---: | :---: | :---: | --- |
| Strict Open XML | ✅ | ✅ | — | a document or deck saved by Word or PowerPoint as Strict Open XML (`purl.oclc.org` namespaces) is read as the Transitional one it twins, as a workbook is; a save writes Transitional, which Office opens |
| Text, runs, find and replace | ✅ | ✅ | ✅ | counted replacements that keep formatting and refuse text they cannot reach; non-breaking hyphens and positional tabs read, counted and replaced |
| Styles | ✅ | ✅ | ✅ | |
| Lists and numbering | ✅ | ✅ | ✅ | |
| Tables | ✅ | ✅ | ✅ | merges, borders, shading, nested tables |
| Sections, headers and footers | ✅ | ✅ | ✅ | the document-wide setter changes the header or footer the last section shows, shared with the sections linked to it as in Word; any section's own one through its story |
| Footnotes and endnotes | ✅ | ✅ | ✅ | removing a paragraph, a row or a content control removes its notes, and removing a note its custom mark |
| Comments and replies | ✅ | ✅ | ✅ | anchored on a piece of text, moved, resolved by thread, dated, with the durable ids and UTC dates Word keeps; a new comment takes the file's comment styles, also in a file saved by Word in another language |
| Tracked changes | ✅ | ✅ | ✅ | accept and reject by id, author or date; compare two versions into a redline, which refuses a few edits around bookmarks and simple fields; edits written as tracked changes by a given author (`track_changes` in Rust and Python, CLI `replace --track-author`): text, formatting, paragraphs, rows, tables, sections, notes, pictures and fields added to a run, links and moves |
| Fields and tables of contents | ✅ | ✅ | ✅ | page numbers, page references, dates, sequences, cross-references |
| Content controls and forms | ✅ | ✅ | ✅ | fill, validate, reset and protect in every story, export to fillable PDF fields, in text boxes floating or in line, with vertical text, holding a box in line or a table, except controls in stacked upright text and in a text box turned by another angle, which export as page content; a date control shows month and day names in English, French, German, Spanish, Italian, Portuguese and Dutch (another language takes the names of one of them when a call names it as a fallback), numeric dates in any language, and a time where its format shows one |
| Pictures and watermarks | ✅ | ✅ | ✅ | a replaced picture keeps its frame |
| Charts | ✅ | ✅ | ✅ | an existing chart's legend and data can change; new data keeps the series formatting, in the chart and its embedded workbook, and a chart another drawing shares is copied first; a chart linked to a workbook outside the file is refused |
| Hyperlinks and bookmarks | ✅ | ✅ | ✅ | |
| Mail merge | ✅ | ✅ | ✅ | from Rust and Python |
| Bibliography | ⚠️ | ⚠️ | ⚠️ | sources, citations and the bibliography from Rust, the CLI and Python; every source kind in APA 6th, a one-author book in the 11 other styles; only APA 6th in en-US is checked against Word |
| Conversions | ✅ | — | ✅ | from Markdown and HTML; to PDF and PDF/A, HTML, Markdown, ODT, RTF, EPUB and page images |
| Embedded fonts | ✅ | ✅ | ✅ | you state that the font's licence allows it |
| Signatures | ✅ | — | ✅ | sign and verify, no certificate chain trust |
| Encryption | ✅ | — | ✅ | open and save with a password, from Rust, the CLI (`OXOFFICE_PASSWORD`, `--encrypt`) and Python |

### 📊 PowerPoint

| Family | Read | Edit | Create | Notes |
| --- | :---: | :---: | :---: | --- |
| Strict Open XML | ✅ | ✅ | — | a deck saved by Word or PowerPoint as Strict Open XML (`purl.oclc.org` namespaces) is read as the Transitional one it twins, as a workbook is; a save writes Transitional, which Office opens |
| Slides | ✅ | ✅ | ✅ | add, duplicate, import, move, hide and remove, sections following each slide; after a slide edit the save refreshes the slide counts and drops the title lists and word counts it does not recount; the package thumbnail, which pictures the first slide, is dropped after any edit that can change the first slide (a slide, the slide order or size, a layout, a master, a theme, a chart, a picture or any other part) and kept byte for byte after a save without such an edit (notes and document properties included) |
| Shapes and groups | ✅ | ✅ | ✅ | every shape walked, groups included; align, distribute, z-order, glued connectors |
| Text | ✅ | ✅ | ✅ | replacements that keep run formatting, bullets and numbering |
| Text fit | ✅ | ✅ | — | reports what overflows with oxoffice's own line breaks, shrinks text to fit |
| Tables | ✅ | ✅ | ✅ | merge and split cells, add and remove rows and columns, in tables from PowerPoint, Google and LibreOffice |
| Charts | ✅ | ✅ | ✅ | new data keeps the series formatting |
| Pictures | ✅ | ✅ | ✅ | a replaced picture keeps its frame and crop |
| Speaker notes | ✅ | ✅ | ✅ | notes pages and handouts as PDF |
| Comments and replies | ✅ | ✅ | ✅ | modern comments, on a slide or a shape; converted to classic ones (the format PowerPoint 2007 to 2019 wrote), which Google Slides shows, and classic ones read |
| Google Slides check | ✅ | — | — | lists what Google Slides drops or shows differently, each item checked there: modern comments, equations, soft edges, glow, artistic effects (EMF and WMF are not listed: a simple file of each showed) |
| Themes, masters and layouts | ✅ | ✅ | ✅ | theme colours and fonts, a theme taken from another deck |
| Merging decks | — | ✅ | — | slides imported onto a layout of the deck, or with their own formatting and their notes |
| Rendering and conversions | ✅ | — | ✅ | from ODP; to PDF and PDF/A, PNG and JPEG slides, HTML, Markdown and ODP |
| Embedded fonts | ✅ | ✅ | ✅ | you state that the font's licence allows it |
| Signatures | ✅ | — | ✅ | sign and verify, no certificate chain trust |
| Encryption | ✅ | — | ✅ | open and save with a password, from Rust, the CLI (`OXOFFICE_PASSWORD`, `--encrypt`) and Python |

### 📗 Excel

The spreadsheet plan has landed: opening, saving, reading, editing and making workbooks, the evaluator, sheets, rows
and columns, comments, tables and the render. Charts, pictures and pivot tables are kept as they are; adding them is
[not planned](#not-planned).

| Family | Read | Edit | Create | Notes |
| --- | :---: | :---: | :---: | --- |
| Workbooks | ✅ | ✅ | ✅ | `.xlsx`, `.xlsm`, `.xltx` and `.xltm` from Excel, Google Sheets and LibreOffice, Strict Open XML included: the sheets (name, state, kind, used range), the date system, each sheet's page setup, column widths and row heights, hidden rows; a save without an edit keeps every part byte for byte (a package signature that already fails verification gets its mark, as in docx and pptx); `.xls`, `.xlsb` and `.ods` are told by their content and refused with the way out. A new workbook (the same bytes every time), a sheet added at a position, renamed, removed, moved, hidden or shown, with every reference to it following (formulas, names, conditional formats, validations, charts, links; `#REF!` for a removed sheet), column widths, row heights, frozen panes, grid lines, the tab colour, the paper, orientation, scale or fit to pages, the headers and footers, the print area and titles, and the tab the workbook opens on; charts, pictures and pivot tables are kept, not added |
| Cells, formulas and styles | ✅ | ✅ | ✅ | values, formulas as Excel displays them (shared ones moved to each cell) and as stored, cached values marked stale when the file asks for a recalculation or after an edit, the text Excel displays, dates, merges, the resolved style; the whole workbook as Markdown, a sheet as CSV. Values, dates, formulas (checked, stored as Excel stores them, spilling ones included), clears, bulk writes, CSV imports, styles and number formats, the records reused; a write into a shared formula's range keeps the other cells' formulas; what Excel would repair is refused. An edit calculates the formulas it changes and those that read what it wrote, with oxoffice's own evaluator (`recalculate`, CLI `xlsx calc`, `--no-calc` keeps the old values); a formula it cannot calculate keeps its old value, and an edited workbook still asks Excel to calculate on open. A spilling formula takes the range its calculated result fills, so Google Sheets spills it too (`EXPAND`, `TEXTSPLIT`, `LAMBDA` with `MAP`, `BYROW`, `BYCOL`, `REDUCE`, `SCAN` and `MAKEARRAY`, `GROUPBY` and `PIVOTBY` without subtotals are calculated); one written without calculation, or with a function or an argument the evaluator does not have (`VSTACK` inside a `LAMBDA`, subtotals, `PIVOTBY` with its headers shown), takes the range its text gives, and when the text gives none Google Sheets shows one value until the range is given |
| Comments | ✅ | ✅ | ✅ | notes and threads with their replies, authors and resolution; added, edited, replied to, resolved and removed; threads written so that Google Sheets shows them without conversion, and those it saved read back; every thread repaired in one call after a save by Excel or Google Sheets |
| Rendering and conversions | — | — | ✅ | to PDF and PNG, JPEG or TIFF pages, every visible sheet as Excel prints it (print area, paper, margins, scale or fit to pages, manual breaks, print titles, headers and footers); a sheet to CSV, the workbook to Markdown; Arabic and Hebrew drawn in visual order with joined letters, and a right-to-left sheet printed with column A on the right |
| Encryption | ✅ | — | ✅ | open and save with a password, from Rust, the CLI (`OXOFFICE_PASSWORD`, `--encrypt`) and Python |

```bash
oxoffice xlsx text review.xlsx --markdown                 # every sheet as a table, each value at its address
oxoffice xlsx cells review.xlsx "Orders!F2:F5" --json     # values, formulas, number formats, styles (--compact: a tenth of the size)
oxoffice xlsx csv review.xlsx --sheet Orders -o orders.csv
oxoffice xlsx comments review.xlsx
oxoffice xlsx grid review.xlsx --json                      # column widths (characters), row heights (points), hidden rows and who hid them
oxoffice xlsx diff old.xlsx new.xlsx                       # changed sheets, cells, formulas, comments (--json, --exit-code)
oxoffice xlsx diff old.xlsx new.xlsx --form                # also the form: styles, widths, heights, validations, conditional formats, note boxes (columns at their address: one inserted or deleted shows those after it as changed)
oxoffice xlsx comment review.xlsx edit E5 "Checked" -o edited.xlsx             # add (note), thread, reply, edit, resolve, remove; --author, --at
oxoffice xlsx set review.xlsx "Orders!D2" 12 -o edited.xlsx     # VALUE read as a CSV field: 007 stays text
oxoffice xlsx set review.xlsx G2 "D2*E2" --formula -o edited.xlsx
oxoffice xlsx import-csv review.xlsx orders.csv --sheet Orders --at A40 -o edited.xlsx
oxoffice xlsx edit review.xlsx --map edits.json -o edited.xlsx --drop-cached-values
oxoffice xlsx calc review.xlsx                              # recompute every formula, list the cached values that differ
oxoffice xlsx calc review.xlsx -o computed.xlsx             # write the computed values (--no-calc on set, edit, import-csv keeps the old ones)
#   [{"sheet": "Orders", "cell": "D2", "value": 12}, {"cell": "H2", "formula": "D2*E2"},
#    {"cell": "I2", "date": "2026-01-05"}, {"range": "A1:G1", "style": {"bold": true, "fill": "FFFF00"}},
#    {"range": "F2:F38", "number_format": "#,##0.00"}, {"range": "A39:G39", "clear": "contents"}]
oxoffice xlsx new --sheet Data --sheet Summary -o book.xlsx
oxoffice xlsx sheet review.xlsx rename Orders "Q1 orders" -o edited.xlsx   # every formula, name and chart that reads it follows
oxoffice xlsx sheet review.xlsx add Notes --at 1 -o edited.xlsx             # also remove, move --to N, hide [--very], show
oxoffice xlsx insert-rows review.xlsx 5:6 --sheet Orders -o edited.xlsx      # also delete-rows, insert-columns C:D, delete-columns
oxoffice xlsx copy-rows review.xlsx 5:9 --to 20 --sheet Orders -o edited.xlsx # the rows as a block: heights, styles, formulas as copies, merges, validations and rules follow (--overwrite; --formats-only is Paste Formats)
oxoffice xlsx diff old.xlsx new.xlsx                                         # rows inserted between the versions are one change (--align none: off)
oxoffice xlsx edit book.xlsx --map grid.json -o formatted.xlsx   # [{"columns": "A:C", "width": 20}, {"rows": "1", "height": 30}, {"freeze": "A2"}, {"tab_color": "1F77B4"}, {"page_setup": {"paper_size": 9, "orientation": "landscape", "fit_to_width": 1, "fit_to_height": 0}}]
oxoffice xlsx merge book.xlsx A1:D1 -o merged.xlsx                     # the cells that lost a value are listed; also unmerge, --across
oxoffice xlsx rows book.xlsx 3:8 group -o grouped.xlsx                  # also hide, show, collapse, expand, ungroup, level N, reset, height H; columns the same
oxoffice xlsx panes book.xlsx split 120 40 -o split.xlsx                # also freeze B2, remove; outline --summary-below false
oxoffice xlsx filter book.xlsx where C --gt 100 --and --lt 500 -o f.xlsx  # hides the rows that do not pass; also set A1:F20, --values a,b, --begins, --blanks-only, clear, reapply, remove, show, --table T
oxoffice xlsx sort book.xlsx A1:F20 --header --by C:desc --by name=Region -o s.xlsx  # orders the rows, formulas moved as copies; or --table T, --filter, --case-sensitive
oxoffice xlsx names book.xlsx           # and `tables`; both take --json
oxoffice xlsx edit book.xlsx --map objects.json -o out.xlsx   # [{"define_name": "Rate", "refers_to": "Data!$B$2"}, {"add_table": "Sales", "range": "A1:C9"},
#    {"rename_table_column": "Sales", "from": "Qty", "to": "Quantity"}, {"table_total": "Sales", "column": "Quantity", "function": "average"}, {"validation": "D2:D9", "type": "whole", "between": [0, 500]},
#    {"conditional_format": "B2:B9", "rule": "cellIs", "operator": "lessThan", "value": "0", "style": {"fill": "FFC7CE"}}]
```

```python
from oxoffice.xlsx import Workbook

wb = Workbook("review.xlsx")
ws = wb.sheet("Orders")
total = ws.cell("F38")
print(total.formula, total.value, total.text)   # SUM(F2:F37) 206459.11 206,459.11
rows = ws.values("A1:G37")                      # nested lists, one native call

import datetime
from oxoffice.xlsx import Formula

ws.set_value("D2", 12)                          # the shared formulas of column F stay valid
ws.set_value("I2", datetime.date(2026, 1, 5))   # yyyy-mm-dd in a cell shown as General
ws.set_column_width("I", 12)                    # a date widens its column by itself; an explicit width is kept
ws.set_formula("H2", "XLOOKUP(A2,A3:A37,F3:F37)")   # stored with _xlfn., as Excel stores it
ws.write("A40", [["Total", None, None, Formula("SUM(D2:D37)")]])
ws.set_formula("J2", "SORT(D2:D37)", spill=True)      # over J2:J37, its result, in Excel and Google Sheets
ws.set_style("A1:G1", bold=True, fill="FFFF00", border="thin")
ws.set_number_format("F2:F38", "#,##0.00")
ws.import_csv("north,12\nsouth,007\n", at="A50")  # 12 a number, 007 a str
ws.clear("A39:G39")                             # contents; formats=True for both
wb.save("edited.xlsx")                          # drop_cached_values=True for LibreOffice
ws.set_value("D2", 5)                           # H2, A40... that read D2 are calculated now
wb.set_session_calculation("manual")            # edits wait for wb.recalculate(); the file keeps its mode

wb = Workbook()                      # one empty sheet, Calibri 11
data = wb.add_sheet("Data")
data.set_column_width("A:C", 20)     # characters, as Excel's Column Width box
data.set_row_height("1", 30)         # points
data.freeze_panes("A2")              # the header row stays in view
data.tab_color = "1F77B4"            # also show_gridlines = False
data.set_page_setup(paper_size=9, orientation="landscape", fit_to_width=1, fit_to_height=0)   # A4, one page wide
data.set_page_setup(odd_header="&CReport", odd_footer="&RPage &P of &N")   # Excel's &L &C &R codes
data.set_print_area("A1:C40"); data.set_print_titles(rows="1:1")   # what prints, what repeats
wb.active_sheet = data               # the tab the workbook opens on
wb.save("book.xlsx")

wb.rename_sheet("Data", "Q1 data")   # formulas, names, charts and links that read it follow
wb.add_sheet("Notes", at=0)          # at a position; remove_sheet, move_sheet, set_sheet_state,
data.hide()                          # and rename, remove, move, hide, show on the sheet itself
data.insert_rows("5:6")              # two rows before row 5: formulas, names, tables, merges, validations,
data.delete_columns("C")             # shapes, notes, the filter... follow; delete_rows, insert_columns too
data.copy_rows("5:9", to="20")       # the rows as a block (insert=False writes over rows, contents=False copies formats only)
data.add_note("B2", "Ann", "Check"); data.edit_comment("B2", "Checked")   # add_thread, reply, resolve, remove_comment, remove_reply
wb.repair_threads()                  # after a save by Excel or Google Sheets: threads that both show
```

```rust
use oxoffice_xlsx::Workbook;

let workbook = Workbook::open("review.xlsx")?;
let sheet = workbook.sheet("Orders").expect("the Orders sheet");
for cell in sheet.cells("F2:F5")? {
    println!("{} {:?} {}", cell.address, cell.formula, cell.text);
}

use oxoffice_xlsx::{CellInput, DateValue, FormulaOptions, SaveOptions, StylePatch};

let mut workbook = Workbook::open("review.xlsx")?;
let mut orders = workbook.sheet_mut("Orders").expect("the Orders sheet");
orders.set_value("D2", 12.0)?;
orders.set_value("I2", DateValue::Date { year: 2026, month: 1, day: 5 })?;
orders.set_formula("H2", "D2*E2", FormulaOptions::default())?;
orders.write("A40", vec![vec!["Total".into(), CellInput::Formula("SUM(D2:D37)".into(), FormulaOptions::default())]])?;
orders.set_style("A1:G1", &StylePatch { bold: Some(true), fill: Some("FFFF00".into()), ..StylePatch::default() })?;
workbook.save_with_options("edited.xlsx", SaveOptions { drop_cached_values: true, ..SaveOptions::default() })?;

let mut workbook = Workbook::new();
let mut data = workbook.add_sheet("Data")?;
data.set_column_width("A:C", 20.0)?;
data.set_row_height("1", 30.0)?;
data.freeze_panes(Some("A2"))?;
workbook.rename_sheet("Data", "Q1 data")?;   // every reference to it follows
workbook.insert_sheet("Notes", 0)?;          // also remove_sheet, move_sheet, set_sheet_state
workbook.sheet_mut("Q1 data").unwrap().insert_rows("5:6")?;   // also delete_rows, insert_columns, delete_columns
workbook.sheet_mut("Q1 data").unwrap().copy_rows("5:9", "20", Default::default())?;   // CopyRowsOptions { insert, contents }
workbook.save("book.xlsx")?;
```

### Fillable PDF forms

A Word form exports to a PDF that the recipient fills in, and signs, in Acrobat Reader or any PDF viewer. Its content controls and legacy form fields become fields: text, check boxes, lists and dates, with their current values. Word's own PDF export flattens forms.

```bash
oxoffice docx convert form.docx --to pdf --fillable-forms
```

```python
pdf = Document("form.docx").to_pdf(fillable_forms=True)
```

- **Signature field.** Tag a text or picture content control `signature`, or `signature:<name>` for several, in Word's control properties. It becomes an empty signature field, ready to sign in Acrobat Reader. A tag like `signature_date` stays a text field.
- **Names.** A field takes the control's tag, else its title, or the legacy field's name. A `.` becomes `_`, and a name used again takes `_2`, `_3`... The `signature` tag ignores case.
- **Values.** A control showing its placeholder exports empty, with the placeholder as the field's tooltip.
- **Notes, headers, footers and text boxes.** Controls in footnotes and endnotes become fields too, named after those of the body and of the headers and footers: footnotes first, then endnotes, in the order of their references. A control in a header or footer is one field with a widget on each page that draws it, so a value typed once shows on every page. Controls in a text box, floating or in line, with horizontal or vertical text, and in a table inside it, become fields where the box is drawn. In a rotated cell, a vertical section, a text box turned by a right angle or one with vertical text (`vert`, `vert270`), the widget turns with its text.
- **What stays static.** Controls split across pages or columns stay static, with a diagnostic. So do controls in stacked upright text, in a text box turned by another angle, or around a floating picture, and a signature in a header or footer that repeats on several pages. See `oxoffice limitations`.

## 🧭 How the library is meant to be used

- **Rust first.** Every capability exists in the Rust API first.
- **The CLI covers everything that makes sense from a shell**: inspect,
  convert, render, find and replace, fill a template, compare, accept or
  reject changes.
- **The CLI is made for agents and scripts first, people second.** Its
  `docx` and `pptx` commands give a `--json` record with a versioned
  `schema`, take their lists as JSON where they have one (`replace --map`),
  and name the cause when they refuse. The plain text output stays readable for a person
  checking by hand. `render` and `convert` list what the render left out under `diagnostics`, and
  `--strict` exits with code 3 when something was left out (1 stays for a failure, 2 for
  `diff --exit-code`). When a choice has to be made, the agent's needs decide.
- **Python covers the whole Rust API**, so that when the CLI is not enough
  you switch to Python and keep going, without changing tools.
- Rust, CLI and Python go together. None is preferred over the others, and a
  feature is done when it reaches all three where it makes sense.
- Word and PowerPoint stand as equals, and spreadsheets have joined them.
- **python-docx and python-pptx are a starting point, not a contract.**
  Their names make the API familiar, but we do not keep parity with them:
  the API differs wherever that makes it safer, simpler or faster.

## 🗺️ Status

oxoffice is young: 0.x, and the API can still move. It starts from rdocx 0.17.0 and rpptx 0.15.0, which
already cover a lot of Word and PowerPoint. The workstream under way is edits that cost only the element they touch.
Each workstream gets a spec in `specs/` before work starts; nothing there is a promise of dates.

### Not planned

From the rdocx roadmap we leave out, unless a real need shows up: the
watermark and shadow qualification work, SmartArt and VML authoring, web
extensions and task panes, executable attachments and the external benchmark
campaign. On the spreadsheet
side, unless a real need shows up too: adding charts, pictures and pivot
tables to a workbook (those it holds are kept), the Data Model, Power
Query, Office Scripts, running or writing macros, and the `.xls`, `.xlsb`
and `.ods` formats.

## 🤝 Contributing

Read [CLAUDE.md](CLAUDE.md) and [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md). Non-trivial changes start with
a short spec in [specs/](specs/). Commits and pull request titles follow
[conventional commits](https://www.conventionalcommits.org).

## 🙏 Credits

oxoffice is a friendly fork of [rdocx](https://github.com/tensorbee/rdocx) by Atul Sharma, who built the
Word and PowerPoint engine it starts from. See [NOTICE](NOTICE).

## 📄 License

[MIT](LICENSE).
