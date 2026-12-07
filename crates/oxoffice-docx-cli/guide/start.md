# Word documents with oxoffice

oxoffice reads and writes the package natively, keeps every part it does not touch byte for byte, and renders pages
itself, without LibreOffice: the `oxoffice docx` commands for whole files, the `oxoffice.docx` Python module for
anything finer. Names follow python-docx where they can (`oxoffice docx guide python python-docx`). Never import
`oxoffice.docx` as `docx`, the name of python-docx.

## Traps at first use

Each one fails at the first call. Look a call up with `oxoffice docx api WORD` (`api comment`, `api bookmark range`:
signature and one line; the whole docstring, example
included, for an exact name (`api Paragraph.text`), for one match or with `--doc`).

- `doc.comments`, `.bookmarks`, `.revisions`, `.hyperlinks`, `.styles`, `.tables`, `.sections` are properties:
  `doc.comments()` raises `TypeError`.
- `p.style` is the style id (a string, None for the default); the name is `p.style_name`.
- `table.columns` raises `NotImplementedError`: `table.column_count`, or `len(table.rows[0].cells)` for one row.
- `add_picture` takes `width` and `height` both, or neither: one alone raises `DocxError`.
- `doc.paragraphs` is the paragraphs outside tables: a cell is `doc.tables[i].cell(r, c).text`.
  `doc.find_content_index(p)` raises `ValueError` for a paragraph in a table, a TOC or a content control.
- `font.size = 12` raises `ValueError`: `Pt(12)` (rule 9). `doc.save(path)` of the file it was opened from raises
  `PackageError` (rule 1). A stale handle raises `StaleElementError` (rule 3).
- From a bookmark, a comment or a field to its paragraph: `Bookmark.direct_range`, `Comment.anchor`, `Field.anchor`
  of `doc.fields`, never raw XML.
- A part of a long file: `oxoffice docx text F --section "Findings"`, `--grep TEXT --context 2`, `--outline`, not all
  of it. The page of a text: `oxoffice docx layout --find TEXT F` (Python `doc.page_of(paragraph)`), then
  `render --pages N`.

## Core calls

```bash
oxoffice docx text --json report.docx > text.json          # {"paragraphs": [{text, style, body_index, path, runs}], "stories": [...]}
oxoffice docx inspect --json report.docx                   # word_count, page_count, paragraphs, tables, styles_used, pictures
oxoffice docx replace report.docx -p "Issue B" -v "Issue C" --expect 2 -o edited.docx   # counted, all or nothing; many: --map pairs.json
oxoffice docx diff report.docx edited.docx                 # after every edit: changed paragraphs, every story (text only)
oxoffice docx validate edited.docx
oxoffice docx render edited.docx -o look --pages 1 --dpi 100   # PNG of the pages touched: look at them
```

```python
from oxoffice.docx import Document
doc = Document.open("report.docx")
texts = [p.text for p in doc.paragraphs]                   # paragraphs only: the tables are doc.tables[i].cell(r, c).text
counts = doc.replace_all([("Issue B", "Issue C", 2)])      # (2,), one count per pair; a wrong count raises, nothing changed
doc.add_comment_on_text("about 12 mm", author="Ann", text="Which reference?")
for c in doc.comments:                                     # a property: c.id, .author, .text, .anchor_text, .parent_id (a reply), .resolved
    if c.parent_id is None: doc.reply_to(c.id, author="Bob", text="Checked."); doc.resolve_comment(c.id)
doc.add_paragraph("Done.")                                 # style="Caption" if the document has that style
doc.save("core.docx")                                      # never the input (rule 1)
```

## Rules that prevent damage

1. **Never write over the input.** Write to a new path, check it, and replace the original only if the user wants
   it. `doc.save(out)` refuses the file a document was opened from, not a `from_bytes` copy. The editing commands
   refuse an existing output (`render`, `convert`: `--force`, never for their input). Render into a new folder.
2. **Every edit declares its expected count**, all or nothing: `doc.replace_all([(old, new, n), ...])` and
   `oxoffice docx replace ... --expect N` (`--map`) also refuse text left out of their reach.
3. **Re-fetch handles after an edit.** Formatting setters and page setup keep them; an edit of one paragraph
   (`p.text = ...`, `add_run`, `p.replace_text`) retires its runs; adding, moving or removing a block every `Run`;
   row, column and merge edits also that table's rows and cells; replacements in the whole document, comments and
   font edits every handle: the next use raises `StaleElementError`. Re-navigate from `doc`
   (`doc.paragraphs[i].runs[j]`, `doc.section(i).header`; `oxoffice docx guide python handles`).
4. **Know which index an API takes** (`oxoffice docx guide python index`): the body index (`find_content_index`,
   `insert_paragraph`, `remove_content`, `split_run`, `RunPosition`, `comment add --start-paragraph`, `layout()`)
   counts tables and content-control blocks; `doc.paragraphs[i]` counts paragraphs only.
   `find_content_indices(text)` leaves out the entries of a table of contents, so a heading is found at the heading.
5. **Place comments with `doc.add_comment_on_text(anchor, author=, text=)`** (`comment add --anchor`): it splits the
   runs around the text and checks the anchor before writing. Offsets in `p.text` are not run offsets (fields,
   smart tags and custom XML show in `Paragraph.text`, not in `Paragraph.runs`). Cells only: `tables_only`.
6. **Read what reviewers see**: `oxoffice docx text` and `Paragraph.text` show the accepted view (insertions in,
   deletions out), the body then every other story; `doc.story_paragraphs` adds part and style.
7. **Verify after writing**: `oxoffice docx validate OUT`, `oxoffice docx diff IN OUT` (by paragraph, every story,
   text only), render the touched pages to PNG and look at them.
8. **The file will be opened elsewhere** (Word, Google Docs, LibreOffice): keep what you do not understand, edit in
   place rather than rebuild, and read `oxoffice docx guide interop` before touching fields, content controls,
   numbering or tracked changes.
9. **Build lengths with `Pt(...)`, `Inches(...)`, `Twips(...)`** of `oxoffice.docx`: a bare int is EMU, so
   `font.size = 12` and `space_after = 6` raise; a line spacing of `2` is a multiple, a length is exact.
10. **Embed a font only when its licence allows it** (OFL, Apache 2.0, CC0; a commercial one often does not):
    `FontEmbeddingLicense(authorized=True, identity="OFL-1.1: Example Sans")` is your statement. A face whose
    `fsType` forbids embedding is refused; `overrides_font_restriction=True` only for a separate licence the user
    holds. Unsure: do not embed, tell the user.

## Recipes

- **Counted replacements**: `oxoffice docx count F TEXT` says how many to expect, then `replace --map pairs.json` or
  `doc.replace_all([(old, new, n), ...])`: a wrong count writes nothing.
- **From a bookmark, a comment or a field to its paragraph, and back**: `b.direct_range`, `c.anchor.start.item`,
  `f.anchor.start.item` for `f` in `doc.fields`.
- **Update the user's own document in place**, only when they ask for that file (rule 1): save to `NAME.new.docx`,
  `oxoffice docx diff`, `oxoffice docx validate`, `oxoffice docx render --pages N`, look, then `mv`.

## When a step is blocked

`oxoffice limitations docx` (`oxoffice.limitations("docx")`) lists what this build cannot do yet, each with its
workaround and issue. Search with other words first (`oxoffice docx api`, `oxoffice docx guide`,
`oxoffice docx CMD --help`), then say so in one line to the user. Try the element's raw XML before lxml (`p.xml`,
`replace_xml`; `oxoffice docx guide python xml`). Use the workaround, or do **that step only** with another tool
(python-docx, lxml) on the file oxoffice saved; keep oxoffice for everything else, verification included.
