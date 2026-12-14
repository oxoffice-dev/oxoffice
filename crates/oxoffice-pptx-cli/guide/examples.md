# pptx examples

Tested code, one section per subject: CI runs every block against the wheel and the command of the same build, in order in one folder, so a later block may read a file an earlier one wrote. `deck.pptx` is the input; `Aileron-Regular.ttf` (a CC0-1.0 font) and `photo.png` stand for files the user supplies; outputs go to new files.

## Read the deck

```bash
oxoffice pptx outline --notes deck.pptx
oxoffice pptx text --json deck.pptx > deck.json
oxoffice pptx shapes deck.pptx --slide 2                  # every shape, a group's members indented under it
oxoffice pptx shapes deck.pptx --slide 2 --json > shapes-2.json   # with depth and path (z-order index in each group)
oxoffice pptx inspect --json deck.pptx > structure.json     # slide_details: geometry, text and autofit of each shape
```

```python
import json, oxoffice.pptx
prs = oxoffice.pptx.Presentation("deck.pptx")
for k, slide in enumerate(prs.slides):
    title = slide.shapes.title.text if slide.shapes.title else ""
    texts = [sh.text for _, sh in slide.shapes.walk() if sh.has_text_frame and sh.text]   # groups included
    print(k + 1, title, len(texts), (slide.notes_text or "")[:40])    # notes_text is None without notes
# slide 2 holds cards grouped inside a group: walk() and the CLI both reach their members, at depth 2
nested = [sh.name for depth, sh in prs.slides[1].shapes.walk() if depth == 2]
listed = [s["name"] for s in json.load(open("shapes-2.json", encoding="utf-8"))["slides"][0]["shapes"] if s["depth"] == 2]
assert nested and nested == listed, (nested, listed)
```

## Counted replacements, all or nothing

```bash
oxoffice pptx replace deck.pptx -p "2 April 2025" -v "9 April 2025" --expect 1 -o dated.pptx
```

```python
import oxoffice.pptx
prs = oxoffice.pptx.Presentation("deck.pptx")
prs.replace_all([                                    # a wrong count raises ReplacementCountError, nothing changed
    ("EUR 230,000", "EUR 236,000", 2),
    ("seven weeks", "eight weeks", 1),
])
prs.save("edited.pptx")
```

## Replace in one slide or one frame

```python
import oxoffice.pptx
prs = oxoffice.pptx.Presentation("deck.pptx")
prs.slides[2].try_replace_text("12 mm", "14 mm", expect=1, notes=False)   # the deck holds it twice: slides 2 and 3
k = next(i for i, sh in enumerate(prs.slides[5].shapes) if sh.has_text_frame and "Total:" in sh.text)
prs.slides[5].shapes[k].text_frame.try_replace_text("230,000", "236,000", expect=1)  # this frame only, not slide 7
prs.save("scoped.pptx")
```

## Edit a run without losing its formatting

```python
import oxoffice.pptx
prs = oxoffice.pptx.Presentation("deck.pptx")
k = next(i for i, sh in enumerate(prs.slides[5].shapes) if sh.has_text_frame and sh.text.startswith("Works:"))
run = prs.slides[5].shapes[k].text_frame.paragraphs[0].runs[0]
run.text = "Works: EUR 188,000"                                     # the run keeps its font
assert run.font.size is not None
prs.save("run-edited.pptx")
```

## Move, resize, restyle a shape; add a shape, a picture and a connector

```python
import oxoffice.pptx
from oxoffice.pptx.dml.color import RGBColor
from oxoffice.pptx.enum.shapes import MSO_CONNECTOR, MSO_SHAPE
from oxoffice.pptx.util import Inches, Pt
prs = oxoffice.pptx.Presentation("deck.pptx")
s = prs.slides[3]
box = next(i for i, sh in enumerate(s.shapes) if sh.has_text_frame and sh.text.startswith("Option B is recommended"))
prs.slides[3].shapes[box].top = prs.slides[3].shapes[box].top + Inches(0.2)
badge = prs.slides[3].shapes.add_shape(MSO_SHAPE.ROUNDED_RECTANGLE, Inches(8), Inches(0.4), Inches(1.5), Inches(0.5))
badge.fill.solid(); badge.fill.fore_color.rgb = RGBColor(0x7B, 0x1E, 0x3A); badge.line.width = Pt(0.75)
badge.text_frame.text = "Decision"
prs.slides[3].shapes.add_picture("photo.png", Inches(7), Inches(5.2), width=Inches(2))   # a path or a binary stream
prs.slides[3].shapes.add_connector(MSO_CONNECTOR.STRAIGHT, Inches(7), Inches(1), Inches(8), Inches(1))
prs.save("shapes.pptx")
```

## Shadow, dashes and arrowheads, a connector without the theme effect, another preset

```python
import oxoffice.pptx
from oxoffice.pptx.dml.color import RGBColor
from oxoffice.pptx.enum.dml import MSO_ARROWHEAD_LENGTH, MSO_ARROWHEAD_STYLE, MSO_ARROWHEAD_WIDTH, MSO_LINE_DASH_STYLE
from oxoffice.pptx.enum.shapes import MSO_CONNECTOR, MSO_SHAPE
from oxoffice.pptx.util import Inches, Pt
prs = oxoffice.pptx.Presentation("deck.pptx")
card = prs.slides[4].shapes.add_shape(MSO_SHAPE.ROUNDED_RECTANGLE, Inches(0.5), Inches(6.4), Inches(2.5), Inches(0.6))
card.fill.solid(); card.fill.fore_color.rgb = RGBColor(0xF2, 0xF2, 0xF2)   # add_shape writes the theme style
card.line.color.rgb = RGBColor(0x80, 0x80, 0x80)                          # (accent1): direct values replace it
card.auto_shape_type = MSO_SHAPE.RECTANGLE                                # change the preset in place
card.shadow.visible = True; card.shadow.color.rgb = RGBColor(0, 0, 0); card.shadow.alpha = 0.35
card.shadow.blur_radius = Pt(4); card.shadow.distance = Pt(3); card.shadow.direction = 45.0; card.shadow.align = "tl"
arrow = prs.slides[4].shapes.add_connector(MSO_CONNECTOR.STRAIGHT, Inches(3.2), Inches(6.7), Inches(5), Inches(6.7))
arrow.theme_effect_index = 0                     # add_connector references effect 1, a shadow in the default theme
arrow.line.color.rgb = RGBColor(0x40, 0x40, 0x40); arrow.line.width = Pt(1.5)
arrow.line.dash_style = MSO_LINE_DASH_STYLE.DASH
arrow.line.tail_end.type = MSO_ARROWHEAD_STYLE.TRIANGLE
arrow.line.tail_end.width = MSO_ARROWHEAD_WIDTH.WIDE; arrow.line.tail_end.length = MSO_ARROWHEAD_LENGTH.LONG
prs.save("styled.pptx")
```

## Grow a table, fill a group

```python
import oxoffice.pptx
from oxoffice.pptx.enum.shapes import MSO_SHAPE
from oxoffice.pptx.util import Inches
prs = oxoffice.pptx.Presentation("deck.pptx")
t = next(k for k, sh in enumerate(prs.slides[3].shapes) if sh.has_table)
n = len(prs.slides[3].shapes[t].table.rows)
prs.slides[3].shapes[t].table.rows.add_row(n - 1)        # before the last row, formatted like its neighbour
prs.slides[3].shapes[t].table.cell(n - 1, 0).text = "Contingency"
g = len(prs.slides[3].shapes)
prs.slides[3].shapes.add_group_shape()
prs.slides[3].shapes[g].shapes.add_shape(MSO_SHAPE.RECTANGLE, Inches(7), Inches(6), Inches(2), Inches(0.4))
prs.slides[3].shapes[g].shapes.add_textbox(Inches(7), Inches(6.5), Inches(2), Inches(0.4)).text_frame.text = "Legend"
prs.save("grown.pptx")
```

## Slides: notes, order, visibility, new slide

```python
import oxoffice.pptx
prs = oxoffice.pptx.Presentation("deck.pptx")
prs.slides[2].notes_text = "Mention the photo record for each defect."
prs.slides.move(5, 4)                         # costs before the programme
prs.slides[6].hidden = True
prs.slides.add_slide(prs.slide_layouts[1])
new = prs.slides[len(prs.slides) - 1]
new.shapes.title.text = "Questions"
prs.save("reordered.pptx")
```

## Import a slide from another deck

```python
import oxoffice.pptx
other = oxoffice.pptx.Presentation()                     # stands for oxoffice.pptx.Presentation("other.pptx")
other.slides.add_slide(other.slide_layouts[5])
other.slides[0].shapes.title.text = "Appendix: survey method"
prs = oxoffice.pptx.Presentation("deck.pptx")
# without layout=, deck.pptx needs a layout named like the source's, else PptxError "no layout named ..."
prs.slides.import_slide(other.slides[0], layout=prs.slide_layouts[5], index=1)   # second slide
prs.save("imported.pptx")
```

## Merge decks, or import slides with their own formatting

```bash
oxoffice pptx slide import deck.pptx deck.pptx --slides 2-3 --at 2 --json -o merged.pptx   # SOURCE may be any deck
oxoffice pptx slide import deck.pptx deck.pptx --keep-source-formatting -o appended.pptx    # every slide, at the end
```

```python
import oxoffice.pptx
other = oxoffice.pptx.Presentation()                     # stands for oxoffice.pptx.Presentation("other.pptx")
other.slides.add_slide(other.slide_layouts[1]).shapes.title.text = "Appendix A"
other.slides.add_slide(other.slide_layouts[1]).shapes.title.text = "Appendix B"
prs = oxoffice.pptx.Presentation("deck.pptx")
copies, diagnostics = prs.slides.import_slides(other, [0, 1], keep_source_formatting=True)  # source layout, theme
print([s.shapes.title.text for s in copies], copies[0].slide_layout.name, diagnostics)
prs.save("merged-py.pptx")
```

Charts, embedded objects, comments and notes travel with the slides. A slide jump to a slide left behind is
dropped and reported in the diagnostics (Python: the second value `import_slides` returns, or
`import_slide_with_diagnostics`; CLI: a line, and `diagnostics` with `--json`): read them.

## Replace a picture, keeping its frame

```python
import struct, oxoffice.pptx
prs = oxoffice.pptx.Presentation("deck.pptx")
i = next(k for k, sh in enumerate(prs.slides[0].shapes) if int(sh.shape_type or 0) == 13)
old = prs.slides[0].shapes[i].image.blob
new = open("photo.png", "rb").read()
print(struct.unpack(">II", old[16:24]), struct.unpack(">II", new[16:24]))   # PNG sizes: the frame stays, crop if they differ
prs.slides[0].shapes[i].replace_image("photo.png")
prs.save("picture.pptx")
```

## One-shot slide edits, footers and metadata from the CLI

```bash
oxoffice pptx slide add deck.pptx --layout "Title Only" --at 8 -o s1.pptx    # layout name or one-based number
oxoffice pptx slide move s1.pptx 6 --to 5 -o s2.pptx
oxoffice pptx notes set s2.pptx 8 --text "Questions from the board." -o s3.pptx
oxoffice pptx footer s3.pptx --slide-number --footer "Riverton Footbridge" --skip-title -o s4.pptx
oxoffice pptx meta set s4.pptx --title "Footbridge options" --author "Claude" -o s5.pptx
oxoffice pptx meta get s5.pptx
oxoffice pptx fit --json s5.pptx > fit.json || [ $? -eq 1 ]      # exit 1: a frame overflows or cannot be assessed (fit.json)
```

## Brand a deck: theme, logo, slide numbers, transitions, alt text

```python
import oxoffice.pptx
from oxoffice.pptx.util import Inches
prs = oxoffice.pptx.Presentation("deck.pptx")
theme = prs.slide_master.theme
theme.colors["accent1"] = "7B1E3A"                    # every shape that uses accent1 follows
theme.fonts.major.latin = "Georgia"                   # headings
prs.slide_master.shapes.add_picture("photo.png", Inches(9.2), Inches(0.1), width=Inches(0.6))   # a logo on every slide
prs.slide_master.shapes[len(prs.slide_master.shapes) - 1].alt_text = "Company logo"
prs.set_header_footer(footer="Riverton Footbridge")  # slide numbers on, title slides skipped
prs.slides[0].transition.type = "fade"
prs.slides[0].transition.apply_to_all()
prs.core_properties.title = "Footbridge options"
prs.save("branded.pptx")
```

## Bullets, numbering, a fitted text box, a glued connector

```python
import oxoffice.pptx
from oxoffice.pptx.enum.shapes import MSO_CONNECTOR, MSO_SHAPE
from oxoffice.pptx.enum.text import MSO_AUTO_SIZE
from oxoffice.pptx.util import Inches, Pt
prs = oxoffice.pptx.Presentation("deck.pptx")
slide = prs.slides.add_slide(next(lay for lay in prs.slide_layouts if lay.name == "Title Only"))
slide.shapes.title.text = "Next steps"
box = slide.shapes.add_textbox(Inches(0.5), Inches(1.5), Inches(4), Inches(1.5))
box.text_frame.text = "Confirm the bearing survey"
for text in ("Price option B", "Book the closure"):
    box.text_frame.add_paragraph().text = text
for p in box.text_frame.paragraphs:
    p.auto_number = "arabicPeriod"                    # 1. 2. 3.; p.bullet = "\u2022" for bullets
box.text_frame.fit_text(max_size=24)                  # the largest whole size that fits
a = slide.shapes.add_shape(MSO_SHAPE.RECTANGLE, Inches(5), Inches(2), Inches(1.5), Inches(0.8))
b = slide.shapes.add_shape(MSO_SHAPE.RECTANGLE, Inches(7.5), Inches(4), Inches(1.5), Inches(0.8))
line = slide.shapes.add_connector(MSO_CONNECTOR.ELBOW, 0, 0, 0, 0)
line.begin_connect(a, 3); line.end_connect(b, 1)      # right side of a to left side of b, glued
a.alt_text, b.alt_text = "Survey", "Closure"
note = slide.shapes.add_textbox(Inches(0.5), Inches(4.5), Inches(4), Inches(0.5))
note.text_frame.word_wrap = True
note.text_frame.auto_size = MSO_AUTO_SIZE.SHAPE_TO_FIT_TEXT   # the shape grows to its text...
note.text_frame.text = "Closure dates to be agreed with the council and the river authority before booking."
prs.refresh_autofit()                                 # ...once refresh_autofit computes it, before the save
prs.save("steps.pptx")
```

## Raw XML when no API exists

```python
import oxoffice.pptx
prs = oxoffice.pptx.Presentation("deck.pptx")
k = next(i for i, sh in enumerate(prs.slides[3].shapes) if sh.has_text_frame and sh.text.startswith("Option B is recommended"))
body = prs.slides[3].shapes[k].text_frame.element   # the p:txBody
body.replace_xml(body.xml.replace("<a:bodyPr", '<a:bodyPr numCol="2"', 1))   # str in, str out: two columns
try:
    prs.slides[3].shapes[k].element.replace_xml("<p:sp/>")   # refused (unbound prefix), deck unchanged
except oxoffice.pptx.PptxError as e:
    print("refused:", e)
prs.save("raw.pptx")
```

## Comments

```bash
oxoffice pptx comment add deck.pptx --slide 4 --author "Reviewer" --text "Source for the costs?" --date 2026-09-27T12:00:00Z -o c1.pptx
ID=$(oxoffice pptx comment list --json c1.pptx | "$(oxoffice python)" -c 'import json,sys; print(json.load(sys.stdin)["comments"][0]["id"])')
oxoffice pptx comment reply c1.pptx --id "$ID" --author "Author" --text "Framework rates, 2025." --date 2026-09-27T12:05:00Z -o c2.pptx
oxoffice pptx comment resolve c2.pptx --id "$ID" -o c3.pptx
oxoffice pptx comment list c3.pptx
oxoffice pptx check --target google-slides c3.pptx                      # modern comments: not shown there
oxoffice pptx comment convert --classic c3.pptx -o c3-google.pptx       # the copy for Google Slides
```

## Shape links, slide jumps, a comment on a shape

```python
import oxoffice.pptx
prs = oxoffice.pptx.Presentation("deck.pptx")
k = next(i for i, sh in enumerate(prs.slides[3].shapes) if sh.has_text_frame and sh.text.startswith("Option B is recommended"))
prs.slides[3].shapes[k].click_action.target_slide = prs.slides[4]          # a click jumps to slide 5
assert prs.slides[3].shapes[k].click_action.target_slide == prs.slides[4]  # Slide handles compare with ==
prs.slides[0].shapes[3].click_action.hyperlink.address = "https://example.com/footbridge"   # a web link on a shape
author = "{6F1B3A52-0000-4000-8000-000000000001}"
prs.add_comment_author(id=author, name="Claude", user_id="Claude", provider_id="None", initials="C")
prs.slides[3].add_comment(id="{6F1B3A52-0000-4000-8000-000000000002}", author_id=author, created="2026-10-01T12:00:00Z",
                          text="Which option did the board pick?", shape_id=prs.slides[3].shapes[k].shape_id)
prs.save("links.pptx")
```

## Check the fit, then render

```bash
oxoffice pptx fit deck.pptx || [ $? -eq 1 ]            # exit 1: a frame overflows (or cannot be assessed)
oxoffice pptx render deck.pptx -o slide-5 --slide 5 --dpi 80   # a new folder: render refuses a slide that exists
oxoffice pptx convert deck.pptx --to pdf -o deck.pdf   # a new path: convert refuses an existing output without --force
oxoffice pptx thumbnail deck.pptx -o thumb.png --bundled-fonts-only   # no system font: the same pixels on every machine
oxoffice pptx validate deck.pptx
```

```python
import oxoffice.pptx
prs = oxoffice.pptx.Presentation("deck.pptx")
tight = [(f.slide_index + 1, f.name) for f in prs.text_layout(width_factor=0.95) if f.overflow]
print(tight)                                  # frames that would overflow in a 5 % narrower box
```

## Fix what validate reports and PowerPoint tolerates

A paragraph that writes its properties twice, or a list of `ppt/presentation.xml` out of the schema's order, is
reported by `validate` though PowerPoint opens the deck. `--fix` writes a new file with the faults a closed list of
rewrites fixes without changing what the deck shows, and says what it left and why.

```bash
oxoffice pptx validate deck.pptx --fix -o deck.fixed.pptx   # Fixed lines on stdout, Left lines on stderr, exit 1 if any is left
oxoffice pptx validate deck.fixed.pptx                      # reports exactly the Left lines
```

```python
import oxoffice.pptx
report = oxoffice.pptx.fix_file("deck.pptx", "deck.fixed.pptx")   # never the input; save an edited deck first
for issue in report.left:
    print(issue.kind, issue.reason)
```

## A deck from a .potx template

```python
import oxoffice.pptx, zipfile
with zipfile.ZipFile("deck.pptx") as src, zipfile.ZipFile("deck.potx", "w") as dst:   # a .potx for this example
    for info in src.infolist():
        data = src.read(info.filename)
        if info.filename == "[Content_Types].xml":
            data = data.replace(b"presentation.main+xml", b"template.main+xml")
        dst.writestr(info, data)
prs = oxoffice.pptx.Presentation("deck.potx")
prs.slides[0].shapes.title.text = "From the template"
prs.save("from-template.pptx")            # saved as .pptx: a presentation
with zipfile.ZipFile("from-template.pptx") as z:
    assert b"presentationml.presentation.main+xml" in z.read("[Content_Types].xml")
```

## A chart, then new numbers

```python
import oxoffice.pptx
from oxoffice.pptx import XL_CHART_TYPE, CategoryChartData
from oxoffice.pptx.util import Inches
prs = oxoffice.pptx.Presentation("deck.pptx")
data = CategoryChartData()
data.categories = ["Option A", "Option B"]
data.add_series("Cost (EUR k)", (236, 230))
slide = prs.slides.add_slide(prs.slide_layouts[5])
slide.shapes.title.text = "Costs"
frame = slide.shapes.add_chart(XL_CHART_TYPE.COLUMN_CLUSTERED, Inches(1), Inches(1.5), Inches(8), Inches(5), data)
frame.chart.legend_position = "b"                 # legend below the plot ("r" by default)
new = CategoryChartData()                         # later: the same chart, revised figures
new.categories = ["Option A", "Option B", "Option C"]
new.add_series("Cost (EUR k)", (236, 230, 251))
chart = next(sh for sh in prs.slides[len(prs.slides) - 1].shapes if sh.has_chart).chart
chart.replace_data(new)                            # series formatting kept, workbook rewritten
print(chart.categories, [(s.name, s.values) for s in chart.series])
prs.save("chart.pptx")
```

## Markdown or HTML of a deck

```bash
oxoffice pptx convert deck.pptx --to md --notes --skip-hidden -o deck.md    # one section per slide, notes as quotes
oxoffice pptx convert deck.pptx --to html -o deck.html                      # pictures embedded, a section per slide
```

`prs.to_markdown(include_notes=True, skip_hidden=True)` and `prs.to_html()` return the same text from Python.

## A password-protected deck

The password comes from the user, in the environment of the command: never an argument (it would stay in the shell
history), never written into a file that is kept. `--encrypt` protects the file the command writes, with
`OXOFFICE_NEW_PASSWORD` when it is set, else `OXOFFICE_PASSWORD`. A file opened with a password is written with the same one;
`--decrypt` writes it plain.

```bash
OXOFFICE_PASSWORD="correct horse" oxoffice pptx replace deck.pptx -p "2 April 2025" -v "9 April 2025" --expect 1 --encrypt -o locked.pptx
OXOFFICE_PASSWORD="correct horse" oxoffice pptx text locked.pptx
OXOFFICE_PASSWORD="correct horse" OXOFFICE_NEW_PASSWORD="battery staple" oxoffice pptx replace locked.pptx -p "9 April 2025" -v "16 April 2025" --expect 1 --encrypt -o relocked.pptx
```

```python
import oxoffice.pptx
prs = oxoffice.pptx.Presentation.open_encrypted("locked.pptx", "correct horse")
prs.replace_all([("9 April 2025", "23 April 2025", 1)])
prs.save_encrypted("locked-py.pptx", "correct horse")           # `save` writes the same password too; `remove_password()` first for a plain file
data = prs.to_encrypted_bytes("correct horse")                  # or the bytes; `Presentation.from_encrypted_bytes(data, pw)` reads them
```

## Embed a font

First check that the font's licence allows embedding (`oxoffice pptx guide start licence`); here Aileron, CC0-1.0. Embed as the
last step if the receiving application discards embeddings. Native PowerPoint
checks retain uncompressed EOT and use genuine regular and bold faces. Verify
the delivered file after resaving it in the receiving application.

```bash
oxoffice pptx font embed deck.pptx --font Aileron-Regular.ttf --name Aileron --license-authorized \
    --license-identity "CC0-1.0: Aileron" -o embedded.pptx --json
oxoffice pptx font list --json embedded.pptx                    # actual EOT part, stored length and decoded length
oxoffice pptx font settings embedded.pptx --json
```

```python
import oxoffice.pptx
prs = oxoffice.pptx.Presentation("deck.pptx")
prs.embed_font("Aileron", "Aileron-Regular.ttf", "regular",
               license=oxoffice.pptx.FontEmbeddingLicense(authorized=True, identity="CC0-1.0: Aileron"))
assert prs.embed_true_type_fonts                   # embedding enables this flag
prs.save("embedded-py.pptx")
print([(t.typeface, [(f.kind, f.format) for f in t.faces]) for t in oxoffice.pptx.Presentation("embedded-py.pptx").embedded_fonts])
```

Use Python kind `bold_italic` and CLI `--kind bold-italic` for the fourth face.
Embed each physical face separately with the same explicit licence assertion.
The assertion records caller permission, it does not derive permission from the font file.
Check the exact source licence before reusing the Aileron example identity.
Snapshots are detached and immutable. Rendering with explicit caller fonts of
the same document-facing name takes precedence over embedded faces.
