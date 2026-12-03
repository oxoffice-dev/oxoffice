# oxoffice-xlsx

`oxoffice-xlsx` opens and saves Excel-compatible workbooks (`.xlsx`, `.xlsm`,
`.xltx`, `.xltm`) without loss, from Excel, Google Sheets or LibreOffice, in
Transitional or Strict Open XML.

## Capabilities

- Opening from a path or bytes, a password-protected workbook with its
  password; a legacy `.xls`, a binary `.xlsb`, an OpenDocument spreadsheet,
  a Word or PowerPoint file refused by their content, with a plain message.
- The sheets: name, position, state (visible, hidden, very hidden), kind and
  used range; the date system; each sheet's page setup, merges and comments
  (notes, and threads with their replies); column widths (characters), row
  heights (points), the sheet's defaults and the hidden rows, each hidden by a
  filter or by hand.
- Cells as snapshots: the value (for a formula, the cached one, marked stale
  when the file asks for a recalculation), the formula as Excel displays it
  and as stored (a shared formula's members moved from their master), array
  ranges, the number format and the text Excel displays, dates, and the
  resolved style (theme and indexed colours in RGB). Bulk reads of a range,
  a sheet as CSV, the workbook as Markdown.
- Cells written: numbers, texts (to the shared strings, an identical plain
  item reused), booleans, errors, dates with a format that shows them,
  formulas (checked, stored as Excel stores them, spilling ones marked in
  `metadata.xml` and written over their result's range, or the most the
  data can fill, when the formula gives it), clears, bulk writes, CSV imports with strict typing,
  styles and number formats (identical records reused, the rest appended).
  A write into a shared formula's range turns its other cells into plain
  formulas; what Excel would repair is refused with nothing changed. Reads
  see the edits. `SaveOptions::drop_cached_values` leaves every formula to
  an application that does not calculate on open, as LibreOffice.
- Calculation: an edit calculates the formulas it changes and the formulas
  that read the cells it wrote (automatic, as Excel; `set_calculation` to
  `Calculation::Manual` keeps them for `recalculate`), operators, references
  across sheets, 3D, whole columns, names and table references, arrays and
  dynamic array spills, errors and cycles; the values are written as the
  formulas' cached values. A formula whose function the evaluator lacks, an
  external reference or a cycle keeps its old value, as does every formula
  that reads it (`Recalculation::skipped`), and the save asks Excel to
  calculate the workbook on open.
- Saving without an edit writes every part back byte for byte, except that
  a package signature that already fails verification gets its mark, as in
  docx and pptx. A save is atomic and never replaces the file the workbook
  was opened from unless asked, and then only while that file holds the bytes
  it was opened from; the extension selects the workbook, template
  or macro-enabled class, and one that names another format (`.xls`, `.csv`,
  `.ods`, `.docx`, `.pdf`...) is refused.
- Sheets renamed, removed, moved, inserted at a position, hidden and shown
  (`rename_sheet`, `remove_sheet`, `move_sheet`, `insert_sheet`,
  `set_sheet_state`): every holder of a reference follows the sheet, as
  `holders.toml` lists them (cell, name, conditional format, validation,
  table and chart formulas, hyperlinks, shapes' links, pivot cache
  sources); a removed sheet's references become `#REF!` alone, as Excel writes it (3D spans lose the
  sheet), its parts and tables go with it, the names scoped to the sheets
  after it and the tab the workbook opens on follow the sheets; a change
  that cannot be made whole is refused and changes nothing.
- Rows and columns inserted and deleted (`insert_rows("5:6")`,
  `delete_rows`, `insert_columns("C:D")`, `delete_columns`, named as
  Excel's selection names them): formulas and shared formulas (a group stays
  one while its cells read what they read), array formulas, merges,
  validations and conditional formats (cut into rules where their relative
  formulas stop reading the same cells), names, tables, hyperlinks, drawing
  anchors, notes and threads with their shapes, charts, pivot tables, the
  filter, the print area, panes, breaks, row and column properties follow, as
  Excel's own answers say; the new rows and columns take the format of the
  row above and the column to the left. A change that cannot be made whole
  (rows through an array formula, a table's header, content pushed off the
  sheet, a pivot table cut, a form control below) is refused and changes
  nothing. `copy_rows("5:9", "20", options)` copies rows as a block, as Excel's Copy
  and Insert Copied Cells does: inserted by `insert_rows` itself (or written over
  rows with `insert: false`), each copy with the row's height, style and outline
  level, its cells with their formats and, with `contents`, values and formulas
  written as copies (relative references shift, absolute ones stay); the merges
  inside the rows are copied and the validations and conditional formats that
  cover them cover the copies. `add_conditional_format_with` takes
  `stop_if_true`. `diff` aligns rows inserted or deleted between two versions.
- Render (feature `render`, on by default): `to_pdf`, `to_pdf_with_diagnostics`,
  `render_page_to_png`, `render_pages` and `page_count`, as Excel's own export
  of the whole workbook: every visible sheet laid out on its paper, with its
  scale or fit to pages, manual breaks, print titles, print areas, page order,
  centring, gridlines and headings, headers and footers (`&P`, `&N`, `&D`,
  `&T`, `&F`, `&Z`, `&A`, fonts, sizes, colours), and its pictures and charts
  placed by their anchors (a chart whose references carry no cache, as
  openpyxl writes it, is drawn from the cells they name). `RenderOptions` names the sheets, the fonts and the
  `date` the header codes `&D` and `&T` print (the workbook's modified date by
  default: a render never reads the clock), and the `locale` the numbers and
  dates are written in (`fr-FR`: `135 425,43`, `15/01/2024`, `janvier`; en-US by
  default; also en-GB, de-DE, es-ES, it-IT, nl-NL, pt-PT, pt-BR). CLI:
  `oxoffice xlsx convert` and `render` (`--sheet`, `--pages`, `--date`,
  `--locale`, `--json`); Python: `to_pdf(date=, locale=)`.
  Shapes and text boxes are not drawn yet, a diagnostic names each.
- A new workbook, `Workbook::new()`: one empty sheet, Calibri 11 under the
  Office 2013-2022 theme, the same bytes every time. `add_sheet` adds a
  sheet after the others under Excel's naming rules, `set_column_width`,
  `set_row_height` and `freeze_panes` set the grid of a sheet,
  `set_show_gridlines`, `set_tab_color` and `set_page_setup` (paper,
  orientation, scale or fit to pages, headers and footers), `set_print_area`
  and `set_print_titles` its look and print setup, `set_active_sheet` the tab
  the workbook opens on; `merge_cells`,
  `hide_rows`, `group_rows`, `collapse_rows`, `reset_row_height`,
  `set_default_column_width`, `split_panes` and their column and undoing
  twins lay it out; `set_autofilter` and `set_filter` filter a sheet or a
  table by values, comparisons or blanks and hide the rows that do not pass,
  and `sort` orders the rows of a range, a table or a filter by columns.
  Edits are
  staged and a save writes only the parts they changed, the rest as it was
  read; an edited workbook that holds a formula asks Excel to calculate it on
  open, and a signed one has its package signature marked invalidated.

## Use it when

Use this crate for whole workbooks. `oxoffice-xlsx-oxml` holds the part-level
SpreadsheetML model.

## Example

```rust,no_run
use oxoffice_xlsx::{FormulaOptions, StylePatch, Workbook};

let workbook = Workbook::open("budget.xlsx")?;
for sheet in workbook.sheets() {
    println!("{} {:?} {:?}", sheet.name(), sheet.state(), sheet.used_range()?);
}
let budget = workbook.sheet("Budget").expect("a Budget sheet");
let total = budget.cell("F12")?;
println!("{:?} {}", total.formula, total.text);
workbook.save("copy.xlsx")?;

let mut workbook = Workbook::open("budget.xlsx")?;
let mut budget = workbook.sheet_mut("Budget").expect("a Budget sheet");
budget.set_value("B4", 12_000.0)?;
budget.set_formula("I4", "F4-H4", FormulaOptions::default())?;
budget.set_style("A3:H3", &StylePatch { bold: Some(true), ..StylePatch::default() })?;
workbook.save("edited.xlsx")?;

let mut new = Workbook::new();
let mut data = new.add_sheet("Data")?;
data.set_column_width("A:C", 20.0)?; // characters
data.set_row_height("1", 30.0)?; // points
data.freeze_panes(Some("A2"))?;
new.save("new.xlsx")?;
# Ok::<(), oxoffice_xlsx::Error>(())
```
