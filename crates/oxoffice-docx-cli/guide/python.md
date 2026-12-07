# docx Python: what no single docstring says

Concepts that span many names of `oxoffice.docx`. A name itself: `oxoffice docx api WORD`.

## Lengths, colours and errors

**Lengths are EMU integers: build every one with `oxoffice.docx.Pt(12)`, `oxoffice.docx.Inches(1)`, `oxoffice.docx.Cm(2)`,
`oxoffice.docx.Mm(5)`, `oxoffice.docx.Twips(1440)` or `oxoffice.docx.Emu(n)`.** A bare int is taken as EMU, so one that would store 0 raises
`ValueError` naming the unit: `font.size = 12`, `space_after = 6`, `character_spacing = 2`. A page length (margins, page
size, gutter, header and footer distance) refuses any bare nonzero int under 0.05 inch (45720): `update_section(0,
margin_top=1440)` raises `ValueError`, write `oxoffice.docx.Twips(1440)`; the section getters return `Emu`. A float or a bool raises `TypeError`; `0` and `None` are taken. `line_spacing = 2` (or `2.0`) is a multiple of the
line, a length is exact. Each length has `.pt`,
`.inches`, `.cm`, `.mm`, `.emu`, `.twips`, and widths, margins and sizes read back as `oxoffice.docx.Length`, the int
subclass they share. Colours: an `oxoffice.docx.RGBColor(r, g, b)` (or `RGBColor.from_string("7B1E3A")`), a hex string
with or without `#`, or an `(r, g, b)` triple; they read back as an `RGBColor` (a tuple whose `str()` is the
hex); a wrong type raises `TypeError`, a malformed value `ValueError`. Errors: `oxoffice.docx.DocxError` (base),
`XmlError`, `PackageError`, `LayoutError`, `StaleElementError`, `ReplacementCountError` (an `expect` count not
met); lookups by text raise `ValueError`, refused options `ValueError` or `DocxError`. `XmlError` is also a
`ValueError`: text or a value holding a character XML cannot carry (U+0001 to U+0008, U+000B, U+000C, U+000E to
U+001F, U+FFFE, U+FFFF) is refused with it where it is set (`add_paragraph`, `run.text`, styles, links...), never at the
save; opening a file that holds one raises it too.

## python-docx names

These python-docx calls work as they do there: `doc.add_heading(text, level)` (level 0 is Title), `add_paragraph(text="",
style=None)` (a style the document has: a new one lacks List Bullet and List Number, below), `add_table(rows, cols, style=None)`, `doc.add_page_break()`, `p.insert_paragraph_before(text, style=None)`
(an insert: it retires every `Run`), `run.bold` / `italic` / `underline`, `run.add_break(WD_BREAK.PAGE)`,
`font.highlight_color = WD_COLOR_INDEX.YELLOW` (`oxoffice.docx.enum.text`), `font.color.type == MSO_COLOR_TYPE.RGB`
(`oxoffice.docx.enum.dml`), `doc.custom_properties["k"] = v` (and `del`, `in`, `[k].value`, iteration), `WD_SECTION` and `WD_ORIENT` (alias
`WD_ORIENTATION`, `oxoffice.docx.enum.section`), and a binary stream for `Document(f)`, `save(f)` and `add_picture(f)`. These
need a rewrite; the ones marked "raises" fail with an error that names the oxoffice way:

| python-docx | oxoffice |
|---|---|
| `add_paragraph(text, style="List Bullet")`, `style="List Number"` (raises `KeyError` on a new document) | `doc.add_bullet_list_item(text)`, `doc.add_numbered_list_item(text)`, or a template that has those styles |
| `table.add_column(w)`, `table.columns` (raise) | `t.insert_column(i, before=False)` then `t.set_column_width(i + 1, w)`; `t.column_count` (the grid columns) |
| `doc.sections[i].header`, `section.left_margin = x`, `doc.add_section(WD_SECTION.NEW_PAGE)` (raise) | `doc.section(i).header`, `doc.section(i).left_margin = x` (or `update_section`), `doc.insert_section(i)` |
| a new header's `paragraphs[0]` | `doc.section(i).header.add_paragraph(text)`: a new header holds no paragraph |
| `doc.styles["Normal"]` (raises), and changing it | `next(s for s in doc.styles if s.name == "Normal")` (a snapshot); `doc.set_style("Normal", font_size=oxoffice.docx.Pt(11))` |
| `tab_stops[i].alignment = ...` (raises) | `del tab_stops[i]`, then `add_tab_stop(position, alignment, leader)` |
| `add_picture` with a width alone (raises) | both sizes, `add_picture(image, filename, w, h)` (a picture's `width` and `height` in `doc.pictures()`, or `struct.unpack(">II", data[16:24])` for a PNG's pixels, give the ratio), or neither (the image's own size) |
| `paragraph._p`, `run._r` (raise) | `paragraph.xml` and `replace_xml(xml)` (the section Raw XML) |
| `paragraph.element`, `run.element`, `table.element`, `cell.element`, and the `.element` of `doc.section(i)` (a `SectionHandle`; `doc.sections[i]` has none) | a handle on the same object, for python-docx code that reads `.element`; it is no XML element: read and write the XML with `xml` and `replace_xml(xml)` (the section Raw XML) |

## Three index spaces

| Space | Used by | Counts |
|---|---|---|
| body index | `find_content_index(handle or text)`, `find_content_indices(text)`, `insert_paragraph`, `insert_table`, `remove_content`, `remove_content_range`, `pop_content`, `insert_content`, `clone_content` and `move_content` destinations, `insert_document(at=)`, `split_run(i, ...)`, `RunPosition.body_index`, `LayoutFragment.body_index`, `StoryItem.direct_body_index`, `oxoffice docx text --json` `body_index`, `oxoffice docx comment add --start-paragraph` | top-level children of the body: paragraphs, tables, content-control blocks (the TOC is one block). A bookmark start between blocks (Google Docs writes a heading's `_Toc` start before the heading) goes with the block after it, but takes a body index of its own: inserting at the block's index lands at the first start's index, before the starts, so the heading keeps its bookmark; moving or removing the block takes the starts whose bookmark ends inside it, and `remove_content_range` counts them in what it returns |
| flow index | `doc.paragraphs[i]` | every paragraph outside tables, those inside content-control blocks (TOC entries) included, and the cell paragraphs of a table inside such a block |
| story path | `doc.story_items`, `StoryItem.index_path`, `Hyperlink.index_path`, `set_story_text(item, ...)`, `ContentLocation(story, kind, index_path)` | per story (body, table cell, text box, header, footer, footnote, ...): like the body index plus items for pictures, content controls and fields |

- `find_content_index(handle)` raises `ValueError` for a paragraph that is not a direct child of the body
  (a TOC entry, a paragraph in a content-control block or a table cell).
- `find_content_indices(text)` returns every top-level block whose text contains `text`, the entries of a TOC left
  out (a block control holding a TOC is found by its other paragraphs); it does not search tables. `find_content_index(text)`
  returns the first, or raises `ValueError`.
- The body holds `1 + max(it.direct_body_index for it in doc.story_items if it.direct_body_index is not None)`
  blocks; `len(doc.paragraphs) + len(doc.tables)` counts them only in a body without content-control blocks.
- Run indices of `RunPosition` and `split_run` count the runs `Paragraph.runs` lists, those inside an inline
  content control or a tracked insertion included. `Paragraph.runs` does not hold the text of a simple
  field, a smart tag or a custom XML element, which `Paragraph.text` holds: a character offset in `p.text`
  is not a run offset. `p.find_text(text, occurrence=0)` searches the runs' own text (not a field's result, a smart
  tag or custom XML, and not across a tab or a break) and gives a `TextSpan` (`paragraph`, `start`, `end`, in run
  text), or None when the text is not there, and
  `doc.isolate_span(span)` splits the runs so that it is whole runs, `(first, last)` with `last` excluded; a tab or
  a break right before the text stays out of the span. `doc.add_comment_on_text` finds a text and anchors on it.

## Handles

Every handle is checked: `Paragraph`, `Run`, `Table`, `Row`, `Cell`, `StoryItem`, `doc.section(i)` and the
`HeaderFooter` and `FootnoteEndnote` reached from them raise `StaleElementError` once an edit has retired
them, and the message names the call that did (`First invalidated by Document.add_paragraph`). What each edit
retires:

| Edit | Retires |
|---|---|
| formatting setters (font, paragraph format, style, alignment, numbering, cell width and shading, table style, borders), the document defaults (`set_default_paragraph_format`), `run.add_tab()`, `run.add_break()`, `add_bookmark`, `add_style`, `set_style`, page setup (`update_section`, `doc.section(i).margin_top = ...`), properties, saving, rendering, reading | nothing |
| `Run.text = ...` | story items |
| `replace_xml` on a paragraph, run, table or cell | the handles inside that element (its own handle stays valid) |
| an edit of one paragraph: `paragraph.text = ...`, `paragraph.replace_text`, `paragraph.add_run`, `add_hyperlink`, `split_run`, `run.add_field`, `run.add_picture`, `run.remove()` | the runs of that paragraph and story items |
| an edit of one cell: `cell.add_paragraph`, `cell.add_table`, `cell.add_picture`, `cell.replace_text` | what that cell holds and story items |
| blocks: `add_paragraph`, `add_table`, `insert_paragraph`, `insert_table`, `add_bullet_list_item`, `add_numbered_list_item`, `doc.add_picture`, `add_chart`, `insert_html`, `remove_content`, `remove_content_range`, `pop_content`, `move_content`, `clone_content`; `cell.text = ...`, `add_footnote`, `add_endnote`, a header's or footer's `add_paragraph` (which also retires the `HeaderFooter` handles) | every `Run` handle and story items, and what was removed; paragraphs, tables, rows, cells and `doc.section(i)` stay valid |
| rows, columns, merges: `table.add_row()`, `remove_row(i)`, `clone_row`, `insert_column`, `delete_column`, `set_cell_grid_span`, `cell.merge`, `cell.split` | the same, and that table's rows and cells (the `Table` stays valid) |
| `set_header`, `set_footer` | `doc.section(i)` and the `HeaderFooter` handles |
| everything else: replacements in the whole document (`try_replace_text`, `replace_all`, `replace_all_regex`, `replace_text_at`), comments, `add_heading_hyperlink`, `insert_document`, `set_story_text`, accepting or rejecting revisions, the font table (`embed_font`, `set_font`, `remove_font`, `remove_embedded_font`, their `_at` twins, the embedding flags) | take every handle as retired |

This is for paragraphs and tables directly in the body, with no tracked changes being recorded: inside a content
control, a nested table, a header or a note, or under `doc.track_changes`, an edit may retire more.

Re-navigate from `doc` after an edit (`doc.paragraphs[i].runs[j]`, `doc.tables[t].cell(r, c)`,
`doc.section(i).header`, `doc.story_items`): `doc.paragraphs[2].runs[0].font.bold = True` always works, a run
held across an append does not. When in doubt, re-fetch: a retired handle always raises, it never points at
the wrong element. A note's handle cannot be fetched again: finish with
it before the next edit, or remove the note later by its `id` (`doc.remove_footnote(id)`).

Collect a table's cells once, then edit them: `cell.text = ...` keeps rows and cells valid. Walking handles is
linear on this build: `doc.paragraphs`, and `table.rows`, `row.cells` and `cell.paragraphs` of the body's tables,
resolve without rescanning the document (400 paragraphs and 1,000 cells in 40 tables: under 0.1 s); the first
handle after an edit pays one pass over the document, and a cell of a nested table still reads its story again
(about 15 ms each). Re-walk only after an edit that retires them.

A setter reached through a cell's paragraph or run (`alignment`, `style`, `paragraph_format`, `runs[k].font.*`) and a
cell property setter (`width`, `vertical_alignment`, `shading`, `set_border`, `set_margins`) edit the cell in place: they
cost the same in any row, whatever the body around the table and the size of `styles.xml`, so a table fills cell by
cell in a time linear in its cells. `cell.text` costs the same whatever the body (the section Edit costs). In a cell inside
a content control, a paragraph or run setter still costs a time that grows with the cell's place and the body: for bulk
formatting of such tables, write each table's cell properties with one `table.replace_xml(xml)` (its `table.xml` edited
as a string).

## Edit costs

An edit of a paragraph, a block or a table directly in the body costs the same in a long document as in a short one.
In a document of 1000 paragraphs that oxoffice wrote, after a first edit that reads the document once (about 30 ms):
under 1 ms a call to add, insert, move, copy or remove a block, set `p.text` or `run.text`, replace in one paragraph or
add a picture, and about 3 ms for a row or `cell.replace_text`. What still grows with the document
(`oxoffice limitations docx`):

- A call that searches the whole document (`try_replace_text`, `replace_all`, `add_comment_on_text`): 5 to 25 ms each at
  1000 paragraphs. Make many replacements in one call: `doc.replace_all([(old, new, n), ...])`, or
  `oxoffice docx replace F --map pairs.json -o OUT` (one call, every pair with its count).
- `run.text`, `run.bold`, `p.text` and `p.add_run` inside a table cell: milliseconds in most documents, up to seconds in a
  long one where an element of the body declares its own XML namespace. Set the whole cell with `cell.text`, or write
  its XML with `cell.replace_xml`.
- A table inside another table or a content control: write the outer table once with `table.replace_xml(xml)`.
- The form operations (`validate_form`, `fill_form`, `reset_form`, `protect_form`) check the whole document on each
  call, so pass every rule and assignment in one call (legacy form fields are written in place, content controls
  too).

## Stories other than the body

`doc.story_items` lists the paragraphs, tables, pictures, content controls and fields of every story, with
`item.story.kind` in `body`, `table_cell`, `text_box`, `header`, `footer`, `footnote`, `endnote`, ... and
`item.story.part_name`. A header or footer has one story per variant part, and a text box as Word writes
it (`mc:AlternateContent`, DrawingML with a VML copy) is listed once. `doc.paragraphs` holds the body only,
and `oxoffice docx text` and `text --json` (`stories`) print the others after it. `doc.story_paragraphs` (a
property) gives a `StoryParagraph` for every paragraph of every story, comments included: `kind` (`body`, `header`,
`footer`, `footnote`, `endnote`, `comment`; a table cell or a text box takes the kind around it), `part_name` (OPC,
`/word/header1.xml`), `story`, `index_path` (as in `story_items`), `style` (the document's own style id) and the
`text` a reader sees in the accepted view, smart tags and custom XML included. `doc.count_text(text)` → `{kind: n}`
counts the same text, without overlaps or crossing a paragraph end (CLI `oxoffice docx count`, whose `outside
comments` total is what a replacement can reach). A `field` item's `text` is the result the field shows, read across all its
runs for a complex field. A paragraph inside a content-control block is not listed (its control is), but the
item a `Comment.anchor` or `StoryRunPosition(paragraph=...).item` gives for it has its own `text` and `xml`
(standalone: it declares its namespaces). `item.paragraph` is a `Paragraph` handle on a paragraph item of any
story, text boxes included (`runs`, `paragraph_format`, `replace_text`...), None for another kind of item. In a
text box Word writes twice, a text replacement through it edits both copies, but a format edit reaches only the
listed (DrawingML) copy: an application that shows the VML fallback keeps the old format.

## Raw XML

When a feature has no API, edit the element's XML instead of reaching for lxml: `Paragraph`, `Run`, `Table`
and `Cell` have `xml` (a str: the standalone element with its namespace declarations) and `replace_xml(xml)`
(a str, one element of the same kind), and `doc.section(i).xml` / `replace_xml(xml)` do the same for a
section's `w:sectPr`; `doc.part_xml(name)` reads any other XML part (styles, numbering, settings), read-only. Start from `xml` and change it: every prefix the replacement uses must be declared in it
(`xml` declares them on the root; a bare `<w:p>...` raises `XmlError`). A replacement is refused with an
`DocxError` (`XmlError` for the XML itself), the document unchanged, when the XML is malformed or has a
DOCTYPE, holds another or a second element, leaves a cell without a paragraph, references a relationship id
the part lacks, or adds or removes a section break. An unknown `w:` element, or a foreign one whose namespace
the root's `mc:Ignorable` does not list, is refused too. Body, table-cell, header and footer elements (a
header's relationship ids are those of its own part). A namespace declared on an ancestor inside the
replacement (on the `w:p` rather than on `asvg:svgBlip`) is kept. The element's own handle stays valid; the
handles inside it retire.
