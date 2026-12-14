# Architecture

oxoffice reads, edits, writes and renders Office Open XML files in pure Rust,
with no Office suite and no conversion service. This page is a snapshot of how
the code is organised today. Decisions and their history live in `specs/`.

## Crates

One workspace: shared crates, three document families, the entry points, and
two crates of test support.

```
crates/
  # Format-neutral infrastructure
  oxoffice-core          units, XML helpers, lexical validation, raw XML
                         capture, core / app / custom document properties
  oxoffice-opc           ZIP and OPC package, relationships, content types,
                         embedded-content and package-signature checks,
                         what a compound file holds (legacy or encrypted),
                         the core / app / custom property parts patched in
                         place (properties.rs), Strict names rewritten to their
                         Transitional twins (strict.rs, called by the docx and
                         pptx open: a save writes Transitional)
  oxoffice-media         image and media sniffing, dimensions, DPI, MIME,
                         and, behind the `svg` feature, the SVG rasteriser
                         (resvg) that writes the PNG fallback of an SVG picture
  oxoffice-drawing       DrawingML: colour, transforms, geometry, fills,
                         lines, effects, theme, text body
  oxoffice-layout        layout output types, font manager, 33 bundled
                         fonts, line breaking and shaping
  oxoffice-pdf           PDF writer and the tiny-skia rasteriser (PNG)
  oxoffice-numfmt        number format codes to the text Excel displays,
                         in nine locales (separators, short dates, names),
                         serial dates both ways, with the month and day
                         names Word's date controls share
  oxoffice-chart         ChartML model and renderer, for Word and PowerPoint
  oxoffice-sml           minimal SpreadsheetML writer for chart workbooks
  oxoffice-cli-support   shared CLI pieces: ranges, JSON output, paths, the
                         API search and the agent guide's engine
  oxoffice-py-support    shared PyO3 pieces: errors, indexes, lengths, colours, core property
                         dates, caller fonts

  # WordprocessingML
  oxoffice-docx-oxml     the w: types and OfficeMath
  oxoffice-docx-layout   flow engine, paginator, tables, style resolver
  oxoffice-docx-html     HTML and Markdown output (list numbers from docx-layout)
  oxoffice-docx          the facade: Document, Paragraph, Run, Table...,
                         shaped after python-docx, plus HTML import,
                         comparison, fields, templates, conversions
  oxoffice-docx-cli      the `oxoffice docx` commands (library)
  oxoffice-docx-py       the `oxoffice.docx` bindings (library)
  oxoffice-docx-wasm     WebAssembly bindings

  # PresentationML
  oxoffice-pptx-oxml     the p: types, and which layout and master
                         placeholders a slide placeholder follows
  oxoffice-pptx-layout   placeholder inheritance for rendering (master,
                         layout, slide), chart routing, flattening
  oxoffice-pptx-render   resolved slides to page frames
  oxoffice-pptx          the facade: Presentation, Slide, Shape..., shaped
                         after python-pptx, plus the bundled default.pptx
  oxoffice-pptx-cli      the `oxoffice pptx` commands (library)
  oxoffice-pptx-py       the `oxoffice.pptx` bindings (library)
  oxoffice-pptx-wasm     WebAssembly bindings

  # SpreadsheetML
  oxoffice-xlsx-formula  formula tokens, stored and displayed forms, shared
                         formula members moved, the syntax check, the
                         function table (prefixes, argument counts), the public
                         parse tree (`Formula::parse`), how large a result is,
                         read from its formula, and the reference-rewrite
                         module (what a formula becomes when a sheet, a table
                         or a name changes)
  oxoffice-xlsx-calc     the formula evaluator: the dependency graph over the
                         parse tree of -formula, recalculation of what an edit
                         dirtied, change pruning, cycles, array spills, the
                         function registry; no I/O (the facade is its `Source`)
  oxoffice-xlsx-oxml     the parts of a workbook: workbook, shared strings,
                         styles, worksheets (the row index and the splice
                         writer, column widths, frozen panes), page setup,
                         the dynamic array block of metadata.xml, the table
                         part, the byte-level rewriter of a part's values
                         and of a chart's references, comments read only;
                         Strict read as Transitional
  oxoffice-xlsx-layout   the render: a workbook's printed sheets as plain data
                         in, pages out: the geometry of the grid in points,
                         fills, borders and one line of text for each cell,
                         the cut into pages (scale, fit, breaks, titles),
                         headers, footers, gridlines, headings, pictures and
                         charts (a piece of the series of #725 for each, each
                         behind its own module)
  oxoffice-xlsx          the facade: Workbook, Worksheet, WorksheetMut, Cell;
                         open and save without loss, refusals told by
                         content; cells read with their displayed text and
                         resolved style, comments (threads also from and in
                         the text form of Google Sheets, comments_google.rs),
                         column widths, row heights and hidden rows, CSV and
                         Markdown; cells
                         written (values, dates, formulas, clears, bulk
                         writes, CSV imports, styles and number formats); a
                         new workbook from the text files under
                         assets/default/, sheets added, renamed, removed,
                         moved, hidden and shown (every reference following,
                         driven by the registry of holders, holders.toml),
                         rows and columns inserted and deleted (grid_ops/),
                         rows copied as a block (grid_ops/copy_rows.rs),
                         column widths, row heights and frozen panes
  oxoffice-xlsx-cli      the `oxoffice xlsx` commands (library)
  oxoffice-xlsx-py       the `oxoffice.xlsx` bindings (library)
  oxoffice-xlsx-wasm     WebAssembly bindings

  # Entry points
  oxoffice-cli           the `oxoffice` binary
  oxoffice-py            the `oxoffice` Python extension and package

  # Test support (dev-dependency only, never published)
  oxoffice-render-test   the render tests' shared pieces: a PDF read back,
                         page hashes, baseline files and the checks
  oxoffice-xml-test      equivalent writings of a part (another prefix, an
                         end tag, indentation...), the canonical form that
                         proves them the same, and the writings check
```

## The dependency rule

The graph is acyclic and layered. **No `oxoffice-*` shared crate depends on a
`-docx`, `-pptx` or `-xlsx` crate.** Format crates depend on shared ones,
never the other way, and Word, PowerPoint and Excel never depend on each
other. `oxoffice-sml` (the chart workbook writer) and `oxoffice-chart` keep
no edge to the xlsx family.

The one subtle edge: the Word `Theme` type is an adapter over the DrawingML
style sheet, and its `From` impl lives in `oxoffice-docx-oxml`, so the edge
runs from Word to `oxoffice-drawing` like every other.

## How a document flows

```
bytes ─→ oxoffice-opc (package, parts, relationships)
      ─→ *-oxml typed models (CT_* types, unmodelled XML kept verbatim)
      ─→ facade (Document / Presentation): reads and edits
      ─→ save: models serialised back, untouched parts copied as they were

workbook: the workbook part read at open; a sheet indexed at its first read
  (one pass: each row's range, shared formula masters, array ranges); a row
  read when read or edited; the shared strings, the styles (resolved once
  per cell format, colours through the theme) and the persons of threaded
  comments read the first time a cell needs them; an edit stages the rows
  and children of the root it changed beside the sheet (a call that changes
  nothing stages nothing) and the first one marks the workbook edited; a
  write of cells (write.rs, one path for every write) reads the rows it
  writes, refuses what Excel would repair before it changes anything,
  dissolves the shared formula groups it writes into (reading their rows
  once), and appends to the shared strings, the styles (records compared on
  what they say, an identical one reused, format.rs) and metadata.xml, each
  created when the workbook lacks it, the reads seeing what it wrote; rich
  text (rich_text.rs) is read from a shared or inline string's `r` elements
  into `RichRun`s (the font model of a style, through the styles) and
  written as one `si` with runs, reused when its bytes are identical,
  keeping the phonetics of the item the cell held when the text is the same; a
  save copies every part no edit changed, splices the staged rows and
  children into the sheet's source bytes, writes the workbook part with its
  new records and the parts edits appended to and, when the workbook holds
  a formula, asks Excel to calculate it on open (`fullCalcOnLoad`) with the
  calculation chain removed (`drop_cached_values` drops every formula's
  cached value too, for LibreOffice); a package signature the save no
  longer matches is marked invalidated, as docx and pptx do; a workbook
  nobody edited saves as it was read
  names, tables, validations and conditional formats (names.rs, tables.rs,
  validation.rs, cond_format.rs): read from the parts and written
  as whole root children of the sheet (`replace_children`, one block for
  `dataValidations` and `tableParts`, one per `conditionalFormatting`), a
  table as a part of its own (`oxoffice_xlsx_oxml::table`); renaming a
  name, a table or a column, dropping a column and turning a table into a
  range are planned like a sheet change (sheet_ops/objects.rs) over the same
  registry of holders, with the table and name rules of the rewrite module;
  a conditional format's style is a `dxf` of the styles part, reused when
  identical; hyperlinks (hyperlinks.rs) are the `hyperlinks` root child staged as
  one block (`stage_child`, as `cols`), an address outside the workbook a
  relationship of the sheet (`TargetMode="External"`) that a link replaced
  with the same address keeps and a removed link takes away when no link
  names it, a place of the workbook the `location` attribute; a cell reads
  its link through a lookup of the sheet, read once and forgotten by an edit
  of the links
  sheet changes (sheet_ops.rs): a change is planned before it is made: each
  part that holds a reference is found by the registry of holders
  (holders.toml: its element or attribute, what it holds, what a rename, a
  removal, a reorder, rows and columns do to it), read only when its bytes
  mention the sheet (every part when the name is outside ASCII or holds `'`,
  `&`, `<`, `>` or `"`), a part of a kind the registry does not know that
  seems to refer to it refusing the change, and rewritten by the reference-rewrite module of the
  formula crate; a sheet's staged edits are written first; the refusals come
  out of the plan, and only a plan that passed is written: the parts
  rewritten, the parts that go with a removed sheet (those only it and the
  parts that go relate to), the workbook part's sheet and name records
  (`localSheetId`, the tab the workbook opens on). A holder nobody decided
  about fails the corpus walk of the registry
  calculation: the first edit of a workbook that holds formulas (or an explicit
  recalculate) reads every cell once into a store and builds the graph of
  oxoffice-xlsx-calc over it, a shared formula group parsed once; an edit
  patches the rows it wrote, gives the graph the cells it changed and ends with
  the calculation of what they dirtied (automatic, as Excel; `Manual` keeps
  them for recalculate); the values come back as cached `v` and `t` of the
  formulas' cells (only the rows whose value changed are staged), a dynamic
  array's range as its `ref` and the cells it fills as plain values; a formula
  the evaluator lacks keeps its old value, as does every formula that reads
  it, and the save asks Excel to calculate the workbook on open
  rows and columns (grid_ops/): planned as the sheet changes are. The
  changed sheet is one pass over its rows (a row that holds no formula is
  renumbered at the byte level, a row above the change that holds none is
  not read; a shared formula group stays one while its cells keep reading
  what they read, else it dissolves), its other children are read as
  elements (a conditional format or validation whose relative formulas stop
  reading the same cells is cut into rules that do, as Excel does), and the
  other parts follow: tables (the oxml table model), drawing anchors
  (`oxoffice-xlsx-oxml::drawing`), notes and their legacy drawing shapes
  (`vml`), pivot tables, charts, names (a relative reference of a name is an
  offset and stays), links. The geometry (a cell, an area, the row before a
  row, which cells read alike) is the formula crate's `GridChange`.
  Rows copied as a block (`copy_rows`) plan the insertion as above, then
  plan the copy on the sheet as that plan leaves it (the target rows built
  from the source rows, formulas moved as `sort` moves them, the merges,
  validations and conditional formats that cover the source rows extended
  over the copy), and write both in one commit.
  new workbook: Workbook::new assembles a package from text files and the
  package writer's sorted entries and fixed ZIP date give the same bytes
  every time

render:
  Word        facade ─→ docx-layout (flow, pagination) ─→ layout output
  PowerPoint  facade ─→ pptx-layout (inheritance) ─→ pptx-render ─→ layout output
  Excel       facade (feature `render`: a plain WorkbookInput of the printed
              ranges, with its drawings; a copy calculated first when the values
              are not known current, the rules a formula decides calculated with
              xlsx-calc) ─→ xlsx-layout (geometry, sheet layer,
              paginator, page decorators; charts through oxoffice-chart) ─→ layout output
  layout output ─→ oxoffice-pdf ─→ PDF, or rasterised PNG
```

Pictures, in every family, go through one decoder, `oxoffice-pdf`'s
`image.rs`, with one bound: a PNG that decodes to more than 64 MiB (four bytes
a pixel) is decoded row by row and averaged down to the size it is shown at
(300 dpi in a PDF, the render resolution in a PNG), so memory stays bounded.
Interlaced and 16-bit or low-depth PNGs are read the same way. A JPEG in a
PDF is passed through undecoded; in a PNG render a JPEG over 64 megapixels is
read strip by strip (zune-jpeg raw iMCU rows, converted to RGB and averaged
into the displayed size as it goes), so only the output and one strip are held;
a progressive JPEG whose coefficients would pass 512 MiB, or a DNL one, is left
out with a note (see `specs/2026-12-06-render-large-jpeg.md`). Whatever the
render cannot draw is a note carrying `Diagnostic::LEFT_OUT` with the slide or
page and the picture (see [TESTING.md](TESTING.md)). An SVG picture is
written as PowerPoint and Word write it: `a:blip r:embed` is a PNG drawn by
resvg (192 dpi at the displayed size, longest side capped at 4096 px), and the
SVG is `asvg:svgBlip` in the blip's `a:extLst`. The render draws the PNG, or
rasterises the SVG when a producer wrote no PNG.

A workbook render writes its numbers in the locale of `RenderOptions::locale`
(CLI `--locale`, Python `locale=`; en-US by default) for the cells and the
charts alike; `text`, `csv`, `cells` and the calculation stay en-US. A style
that names built-in id 14 or 22 with no `numFmt` follows the locale
(`ResolvedStyle::built_in_format`).

Charts in both families go through `oxoffice-chart`. The caches of a chart
reference are optional in ChartML (openpyxl writes none): the model keeps such
a reference as the file has it (formula, values unknown) and writes it back
without a cache. A spreadsheet render reads the values from the cells the
reference names, the values it draws for them (hidden rows and columns left
out when the chart plots visible cells only), into the copy of the chart it
lays out; a Word or PowerPoint render, whose chart data lives in an embedded
workbook it does not read, draws the placeholder and says why. A chart draws
the title it holds (the text of `c:tx`, each run in the size, weight, colour
and font it sets, theme colours resolved, else 18 pt bold; centred, or where an
edge-mode `c:manualLayout` puts it; a turned title is drawn horizontal and a
diagnostic says so) or the one Excel makes up: no `c:title`, one series named and no
`c:autoTitleDeleted` gives the name of the series; an empty `c:title` gives
that name, or "Chart Title" over several series; `c:autoTitleDeleted` stops
both. Every chart element is read by namespace and local name, whatever prefix
the file spells. A Word render resolves
every font family in the embedded, caller and bundled fonts, so a document
they cover is the same on every machine. The bundled fonts are compiled in by the default
`bundled-fonts` feature of `oxoffice-layout` (`bundled_fonts.rs`, one table of
the files); a build without it, the WebAssembly modules, is given the same files
with `register_bundled_fonts` and builds the same font database. With the default `system-fonts` feature, a
character none of them can draw, such as most Chinese, Japanese or Korean
text, takes a system font found by its glyph coverage (`FontManager::
new_with_system_fallback`: the host's fonts are scanned once per process, at
the first such character, and no family name ever selects a system font); a
diagnostic names the system font. In body text, which the multilingual layout
splits by grapheme (`FontManager::resolve_font_for_split_text`), a run keeps
the bundled face that draws part of it and only the missing graphemes take a
system font; a label, list marker or watermark shaped with one face takes the
system font for all of its text when it holds such a character. `RenderOptions::with_bundled_fonts_only`
(CLI `--bundled-fonts-only`, Python `bundled_fonts_only=True`) never takes a
system font, and `RenderOptions::with_system_fonts` (CLI `--system-fonts`,
Python `system_fonts=True`) resolves families in the system fonts first; the
`*_deterministic` helpers always use the bundled fonts only. A deck render
(`PptxRenderOptions`, the `*_with_diagnostics` entries and
`Presentation::render_with_options`) takes the same fallback for what its
embedded, caller and bundled fonts lack, every East Asian run being split by
grapheme; `PptxRenderOptions::with_bundled_fonts_only` (CLI
`--bundled-fonts-only`, Python `bundled_fonts_only=True`) never takes one, a
deck has no system-fonts-first mode, and its fit checks and `*_deterministic`
helpers use the bundled fonts only. Text no font in use can draw is drawn as
empty boxes and named by a diagnostic with the way out of its family. A colour
bitmap face (Noto Color Emoji, Apple Color Emoji: pictures, no outlines) draws
nothing a renderer can fill or a PDF can embed, so it never counts as a face
that has a character, unless the glyph of that character has an outline (a
text face with an emoji strike keeps its text): one only it maps (most emoji
outside the BMP, when no outline face has them) is such an empty box, whatever
face the text is set in, and the PDF is written all the same. A normal PDF leaves out a face without
outlines that a family name or a caller font still selected, and its text draws
nothing; a PDF/A profile refuses it.

The Rust facades are the reference. The CLI crates and the Python crates are
thin layers over them: a feature lands in the facade first, then reaches the
CLI where it makes sense and Python everywhere.

Word edits written as tracked changes go through `Document::track_changes`,
which returns a `TrackedDocument` holding the document mutably, so nothing
else can edit it while the session lives. Each of its calls makes the edit as
the untracked call would, then the redliner (`document/redline.rs`) compares
each paragraph the edit changed with the paragraph before it, word by word,
and writes the difference as `w:ins` and `w:del` of the session's author;
resolving the result both ways must give the edit and the paragraph before it,
or the edit is refused. Revision ids come from the identifier registry, which
reads every tracked change and move range at open.

A Word document is read only when its XML parts, together, fit the read
budget (`document/read_budget.rs`): at most 1,000,000 Word paragraphs, tables,
rows and cells (`w:p`, `w:tbl`, `w:tr`, `w:tc`) and 4,000,000 XML elements for
the whole package, counted on the bytes of every XML part before any model is
built and refused by name.
The model costs far more than its XML (an empty `w:p` is six bytes and about
three kilobytes read: the model, the opening copy kept to tell what an edit
changed, and the block's own scan), so the budget is what keeps a small
hostile part from exhausting memory. Large property structs (`pPr`, `rPr`,
`tblPr`, drawings, fields) are boxed in the model so that an element without
them costs a pointer; see specs/2026-12-11-docx-read-footprint.md.

## Model conventions

- **quick-xml pull parsing, written by hand.** No serde, no derive, no code
  generation for the XML.
- Types follow the schema names, `CT_*` and `ST_*`.
- Root parts have `from_xml(&[u8])` and `to_xml(&self)`. Nested elements take
  a `&mut Reader` and a `&mut Writer`.
- **Tolerant on read, fixed on write**: any namespace prefix is accepted, the
  canonical one is written. The roots of the main part, headers and footers
  keep the declarations they were read with, a default namespace included:
  the unmodelled XML kept without a prefix stays in it when the part is
  written again, beside the modelled elements written under `w:`. Comments,
  numbering and styles keep their root's attributes (the comments' durable
  ids, UTC dates and people parts stay as written, a new comment appending
  its entries), settings are edited in
  their source, and an existing notes part takes typed additions into its
  own root. A SpreadsheetML element keeps its start tag as read; a row an
  edit writes again takes the fixed writing of the attributes the schema
  types (`1`/`0`, the shortest number), and a new element takes the prefix
  the part's root binds to the SpreadsheetML namespace.
- **Unmodelled XML is preserved verbatim** through
  `oxoffice_core::raw_xml::capture_element`. Parse what you use, keep the
  rest.
- **An element with nothing inside reads the same in both writings.** Every
  reader of a document part goes through `oxoffice_core::xml_reader`
  (`Reader`, `NsReader`), which delivers `<x></x>` as one `Event::Empty`,
  as it delivers `<x/>`: an `Empty` arm models the element whatever its
  writing. `empty_writing()` says how it was written;
  `raw_xml::capture_empty(e, reader.empty_writing())` keeps an unmodelled
  one in its writing, beside `capture_element`, and a loop that writes back
  an `Event::Empty` it read uses `raw_xml::write_empty`. A loop that copies
  events and models none, or that reads XML the model just wrote, reads
  through `Reader::verbatim()`. Where a tag or its content is, is read with
  `oxoffice_core::xml_element` (`start_tag`, `element_span`), never by
  taking `/>` as the close. `crates/oxoffice-core/tests/xml_element.rs`
  refuses a quick-xml reader in the crates that read document parts, and a
  `/>` assumption in `crates/*/src`.
- **Child order is part of the contract.** OOXML schemas use `xsd:sequence`.
  A wrong order makes PowerPoint refuse the file and Word "repair" it. An
  edit moves no child the input has: a `p:presentation` that lists its
  children out of the schema's order (a notes master list after the slide
  list, which PowerPoint opens when the notes master shares a slide master's
  theme) is written back in that order, and a child the edit creates goes at
  the schema's place (`CT_Presentation::to_xml`).
- **A bookmark start between blocks belongs to the block after it**, as
  Google Docs writes a heading's bookmark. Reading (bookmarks, contents
  rebuilds) and block operations agree: an insertion before a block goes
  before its leading starts, and a block that moves, goes or is copied
  takes the leading starts whose bookmark ends inside it or in the
  bookmark ends written just after it (a bookmark around a whole table),
  with those ends, and the ends just after it that close a bookmark
  started inside it. A cut fragment carries them and an insertion writes
  them back.
- **A block location is read by one resolver** (`document/block_locations.rs`)
  for every operation that inserts, copies, moves or removes whole blocks.
  Four shapes, the same in every story: `[i]`, story item `i` (a direct
  child of the story owner, or a block control written in another block
  control's content); `[c, k]`, paragraph `k` of block control `c`, or
  its table `k` with the kind table (the kind says what `k` counts);
  `ContentLocation::end(story)`, before the body's section properties; and
  `ContentLocation::control_end(story, c)`, after the last child of `c`'s
  content. The container of a location is the story owner or that
  control's `w:sdtContent`, and the bookmark rule above applies among the
  container's children. A container keeps a block (a block control, a
  header, footer, note, comment or text box; a cell keeps a paragraph), a
  repeating section takes blocks only in its items and its items stay in
  it, a plain text, date, list, picture or check box control takes no
  second block, and a copy holds whole complex fields. A refusal names the
  route that works.
- `thiserror` for errors, never `anyhow`.
- Edition 2024, MSRV and toolchain pinned in `rust-toolchain.toml`.

## Things that are deliberately wrong

Do not "fix" these without a spec:

- **`oxoffice_docx_oxml::theme::apply_tint_shade`** uses Word's 0 to 255
  convention and a naive sRGB interpolation, because that is what Word draws.
  `oxoffice-drawing` has spec-correct functions under other names for
  PowerPoint.
- **Unit constructors truncate** with `as i64`. Rounding would shift every
  twip, and every layout with it.
- **The `wp:` drawing code in `oxoffice-docx-oxml`'s `drawing.rs`** stays
  Word-only.

## Known hot spot

Edits made through the facade, and above all through Python, re-check and
re-publish much more than the element they touch (owner inventories, staged
save comparisons, whole-body proofs). On documents saved by Word or Google
Docs this makes common edits cost the whole body; it is the workstream under
way.
