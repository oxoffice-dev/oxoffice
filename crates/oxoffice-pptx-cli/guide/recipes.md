# pptx recipes

Tasks that take more than one call, run in CI against the fixture `deck.pptx`, which stands for the user's deck. Blocks run in order in one folder; the last one replaces `deck.pptx`.

## Check the fit once per pass

Make every text edit of a pass first, then one `fit_report()` (the whole deck:
overflow and the font scale each frame needs, table cells, layouts and notes too), fix what overflows, and check
again once. Call `text_layout(slides=[...])` only when the line breaks themselves matter. It and the renders of chosen
slides cost those slides only, whatever the size of the deck; a render of every slide of a deck with many pictures
takes seconds, so render the touched slides, in one call.

```python
import oxoffice.pptx
from oxoffice.pptx.util import Pt
prs = oxoffice.pptx.Presentation("deck.pptx")
prs.replace_all([("seven weeks", "eight weeks", 1)])         # every edit of the pass first
over = [f for f in prs.fit_report().frames if f.overflow]    # one layout of the deck, not one per slide
for f in over:
    u = f.update                                             # slide_index (None on a layout, master, notes), shape_id, name
    print(u.owner_part, u.name, f.needed_scale)
    if u.slide_index is not None and u.cell is None:
        frame = next(sh for _, sh in prs.slides[u.slide_index].shapes.walk() if sh.shape_id == u.shape_id).text_frame
        frame.fit_text(max_size=18)                          # or shorten the text, or widen the box
assert not [f for f in prs.fit_report().frames if f.overflow and f.update.slide_index is not None and f.update.cell is None]
lines = [line.text for f in prs.text_layout(slides=[3]) for line in f.lines]    # where the lines of slide 4 break
pages = prs.render_slides(slides=[3], dpi=80)               # the slides touched, in one call: look at them
open("pass-slide4.png", "wb").write(pages[0])
prs.save("pass.pptx")
```

## A blank slide

Add it on the deck's own `Blank` layout, which has no placeholder; a deck without one takes a
layout's placeholders, removed after.

```python
import oxoffice.pptx
prs = oxoffice.pptx.Presentation("deck.pptx")
blank = next((lay for lay in prs.slide_layouts if lay.name == "Blank"), None)
slide = prs.slides.add_slide(blank or prs.slide_layouts[-1])
while [sh for sh in slide.shapes if sh.is_placeholder]:      # nothing to remove on Blank
    slide.shapes.remove(next(sh for sh in slide.shapes if sh.is_placeholder))
    slide = prs.slides[len(prs.slides) - 1]                  # removing retires the handles: fetch again
assert len(slide.shapes) == 0
prs.save("blank.pptx")
```

## One more shape like this one

`shapes.duplicate(shape)` copies a direct child of the slide with its formatting,
pictures, links and chart data, and gives it its own ids. The copy sits just above the original; `offset` moves it,
`index` sets its z-order, `target` puts it on top of another slide of the same deck. A placeholder becomes a text box
that looks the same; animations are not copied.

```python
import oxoffice.pptx
from oxoffice.pptx.enum.shapes import MSO_SHAPE
from oxoffice.pptx.util import Inches
prs = oxoffice.pptx.Presentation("deck.pptx")
slide = prs.slides[3]
card = slide.shapes.add_shape(MSO_SHAPE.ROUNDED_RECTANGLE, Inches(0.5), Inches(6), Inches(2), Inches(0.6))
card.name, card.text = "Card", "Option A"
second = slide.shapes.duplicate(card, offset=(Inches(2.2), 0))          # beside it, same style
second.text = "Option B"
assert second.left - card.left == Inches(2.2) and second.shape_id != card.shape_id and card.text == "Option A"
elsewhere = prs.slides[2].shapes
n = len(elsewhere)
slide.shapes.duplicate(card, target=prs.slides[2])                      # the same place on slide 3
assert len(elsewhere) == n + 1 and elsewhere[n].text == "Option A"
prs.save("cards.pptx")
```

## Update the user's deck in place

Only when they ask for that file. Each round of corrections opens the last
file saved and changes what the user asked for; rebuilding the whole deck from an earlier version at every round
repeats every step and every layout check. Save to `NAME.new.pptx`, compare, validate, render the touched slides,
look, then replace.

```bash
"$(oxoffice python)" - <<'EOF'
import oxoffice.pptx
prs = oxoffice.pptx.Presentation("deck.pptx")
prs.slides[2].try_replace_text("12 mm", "14 mm", expect=1, notes=False)
prs.save("deck.new.pptx")
EOF
oxoffice pptx diff deck.pptx deck.new.pptx
oxoffice pptx validate deck.new.pptx
oxoffice pptx render deck.new.pptx -o look --slide 3 --dpi 80
mv deck.new.pptx deck.pptx
```
