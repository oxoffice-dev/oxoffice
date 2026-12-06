# PowerPoint decks with oxoffice

oxoffice reads and writes the package natively, keeps every part it does not touch byte for byte, and renders slides
itself, without LibreOffice: the `oxoffice pptx` commands for whole files, the `oxoffice.pptx` Python module for
anything finer. Names follow python-pptx where they can (`oxoffice pptx guide python python-pptx`). Never import
`oxoffice.pptx` as `pptx`, the name of python-pptx.

## Traps at first use

Each one fails at the first call. Look a call up with `oxoffice pptx api WORD` (`api shape picture`, `api Slide`:
signature and one line; the whole docstring, example
included, for an exact name (`api Paragraph.text`), for one match or with `--doc`).

- `Presentation(path)` or `Presentation.open(path)`; the module has no `open`. A seekable binary stream works too.
- `prs.slides`, `slide.shapes`, `slide.comments` are properties: `prs.slides()` raises `TypeError`.
- A property of one kind of shape (`image`, `table`, `chart`, `text_frame`) raises `ShapeKindError` on another kind
  (an `AttributeError` and a `ValueError`): `getattr(shape, "image", None)`, or test `shape.has_text_frame`.
- `slide.shapes` lists the top level: a group's children are in `shape.shapes`, `slide.shapes.walk()` gives all.
- `font.size = 12` and `space_before = 6` raise `ValueError`: `Pt(12)`. `prs.save("x.pdf")` raises: `prs.to_pdf()`.
- A text edit retires the paragraphs and runs of that frame: `StaleElementError` (rule 3); write `prs.slides[i]...`
  again.
- After an edit, look at only what changed: `oxoffice pptx render NEW.pptx -o look --changed-from OLD.pptx`.

## Core calls

```bash
oxoffice pptx outline --notes deck.pptx                    # titles, one line a slide
oxoffice pptx text --json deck.pptx > text.json            # every paragraph with shape_id, path, level, runs; notes
oxoffice pptx shapes deck.pptx --slide 2                   # every shape with id, name, geometry, text; groups indented
oxoffice pptx replace deck.pptx -p "2 April 2025" -v "9 April 2025" --expect 1 -o dated.pptx   # counted; many: --map
oxoffice pptx fit dated.pptx || [ $? -eq 1 ]               # exit 1: a frame overflows, with the scale it needs
oxoffice pptx diff deck.pptx dated.pptx                    # slide text only
oxoffice pptx render dated.pptx -o look --slide 1 --dpi 80 # PNG of the slides touched: look at them
```

```python
import oxoffice.pptx
prs = oxoffice.pptx.Presentation("deck.pptx")
for k, slide in enumerate(prs.slides):
    texts = [sh.text for _, sh in slide.shapes.walk() if sh.has_text_frame and sh.text]   # groups included
prs.replace_all([("EUR 230,000", "EUR 236,000", 2)])      # a wrong count raises, nothing changed
prs.add_comment_author(id="{6F1B3A52-0000-4000-8000-000000000001}", name="Ann", user_id="Ann", provider_id="None", initials="A")
prs.slides[1].add_comment(id="{6F1B3A52-0000-4000-8000-000000000002}", author_id="{6F1B3A52-0000-4000-8000-000000000001}", created="2026-12-03T10:00:00Z", text="Source?")
prs.slides[1].reply_to_comment("{6F1B3A52-0000-4000-8000-000000000002}", id="{6F1B3A52-0000-4000-8000-000000000003}", author_id="{6F1B3A52-0000-4000-8000-000000000001}", created="2026-12-03T10:05:00Z", text="Framework rates.")
for c in prs.slides[1].comments: print(c.id, c.author_id, c.text, c.status, [r.text for r in c.replies])   # also resolve_comment(id); authors: prs.comment_authors
over = [(f.update.slide_index, f.update.name) for f in prs.fit_report().frames if f.overflow]   # once per pass
prs.save("core.pptx")                                      # never the input (rule 1)
```

## Rules that prevent damage

1. **Never write over the input.** `prs.save(out)` refuses the file the deck was opened from (not a `from_bytes`
   copy); the editing commands, `render`, `convert` and `thumbnail` refuse an existing output (`convert`, `render`,
   `thumbnail` and `footer` accept `--force`, never for their own input). Render into a new folder.
2. **Every text replacement declares its expected count**, all or nothing: `oxoffice pptx replace ... --expect N` or
   `--map pairs.json` (slides and notes), `prs.try_replace_text(old, new, expect=n)`,
   `prs.replace_all([(old, new, n), ...])`.
3. **Re-fetch the handles an edit retires**: a handle follows its element through moves, inserts and edits
   elsewhere; `text_frame.text =` / `shape.text =`, `clear()` or a replacement retire the paragraphs and runs of
   that frame, `element.replace_xml` what lies below that element, adding or removing table rows or columns the
   table's cells, removing a shape or slide its own handle; appends keep earlier handles, but not a `runs` or
   `paragraphs` collection taken before them. A retired handle raises `StaleElementError` naming the call: write
   `prs.slides[i].shapes[j]` again (`oxoffice pptx guide python handles`).
4. **Walk groups**: `slide.shapes` lists top-level shapes; a group's children are in `shape.shapes`
   (`shape_type == MSO_SHAPE_TYPE.GROUP`). `slide.shapes.walk()` gives `(depth, shape)` for all of them.
5. **Check the fit after any text change**: `oxoffice pptx fit F` (exit 1 when a frame overflows, with the font scale
   it needs, or cannot be assessed: `cannot-assess`; table cells, layouts and notes too, the whole deck always) or
   `prs.text_layout()` (the slides' text frames) reports every frame whose text overflows, with oxoffice's own line
   breaks; then render the slide and look at it. Render and measure the slides touched, not the deck:
   `render --slide N`, `prs.render_slides(slides=[...])` and `prs.text_layout(slides=[...])` cost those slides only.
6. **The deck will be opened elsewhere** (PowerPoint, Google Slides, Keynote, LibreOffice): edit in place, keep
   placeholders and layouts, never rebuild a deck to change it; a new round of corrections opens the last file
   saved. For Google Slides, `oxoffice pptx check --target google-slides F` first (`oxoffice pptx guide interop`).
7. **Embed a font only when its licence allows embedding** (OFL, Apache 2.0, CC0; a commercial one often does not).
   `FontEmbeddingLicense(authorized=True, identity="OFL-1.1: Example Sans")` is your statement. A face whose
   `fsType` forbids embedding is refused; `overrides_font_restriction=True` only for a separate licence the user
   holds. Unsure: do not embed, tell the user.
8. **Lengths and spacings take `Pt(...)` or `Inches(...)`.** A bare int is EMU: `font.size = 12`,
   `space_before = 6` and `font.spacing = 2` raise `ValueError`; write `Pt(6)`, or a float such as 1.5 for a
   multiple of the line.

## Recipes

- **Check the fit once per pass**: every text edit first, one `prs.fit_report()`, fix what overflows, check once
  more; `text_layout(slides=[...])` only when the line breaks matter; the touched slides rendered in one call.
- **A blank slide**: `prs.slides.add_slide(next(lay for lay in prs.slide_layouts if lay.name == "Blank"))`; a deck
  without a Blank layout: add on another layout and remove its placeholders.
- **One more card, label or picture like this one**: `slide.shapes.duplicate(shape, offset=(x, y))`, or
  `target=other_slide`; never rebuild it property by property.
- **Update the user's deck in place**, only when they ask for that file (rule 1): open the last file saved, save to
  `NAME.new.pptx`, `oxoffice pptx diff`, `oxoffice pptx validate`, `oxoffice pptx render --slide N`, look, then `mv`.

## When a step is blocked

`oxoffice limitations pptx` (`oxoffice.limitations("pptx")`) lists what this build cannot do yet, each with its
workaround and issue. Search with other words first (`oxoffice pptx api`, `oxoffice pptx guide`,
`oxoffice pptx CMD --help`), then say so in one line to the user. Try the element's raw XML before lxml
(`shape.element.xml`, `element.replace_xml(xml)`, also on text frames, paragraphs, runs, tables, cells, slides,
layouts and masters; `oxoffice pptx guide python xml`). Use the workaround, or do **that step only** with another
tool (python-pptx) on the file oxoffice saved; keep oxoffice for everything else, verification included.
