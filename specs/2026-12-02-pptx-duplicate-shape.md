---
date: 2026-12-02
status: shipped
scope: pptx
---

# Duplicate one shape

## Context

Slides and layouts can be duplicated, a single shape cannot (#871). An agent
that needs a second card, label or picture rebuilds it property by property,
or edits the raw XML, which neither renumbers ids nor copies what a chart or
a picture relates to.

What PowerPoint for Mac 16 does when each shape of a probe slide is copied
and pasted, on its own slide and on another one (2026-12-02: a title, a body
placeholder, a linked text box, a rectangle, a picture, a glued connector, a
group holding a glued connector, a chart):

| | Own slide | Another slide |
|---|---|---|
| Position | 152400 EMU right and down | unchanged |
| Name | unchanged ("My card" twice) | unchanged |
| Ids | new, group members too | new |
| `a16:creationId` | new | new |
| Connector glue inside a copied group | follows the copies | follows the copies |
| Glue to a shape outside the copy | dropped | dropped |
| Picture, hyperlink | same relationship | relationship to the same part |
| Chart | its own part and workbook | its own part and workbook |
| Placeholder | a text box: inherited position, body properties and list styles written in | the same |

## Decision

- `Presentation::duplicate_shape(slide, shape, target_slide, offset, index)`
  and `duplicate_shape_at` for any owner (slide, layout, master); it returns
  the copy's z-order index. Python: `shapes.duplicate(shape, *, offset=None,
  index=None, target=None)`, `target` being a slide. Direct children only,
  as `shapes.remove` and `shapes.move`.
- The copy is what the table says, with two choices of our own, from the
  issue: no offset unless asked for, and on its own slide it goes just above
  the original (PowerPoint: on top). On another slide it goes on top.
- An offset moves the shape's own `a:off` only: a group's members are placed
  in the group's own space and follow it.
- Effects are not copied. The media node a video or a sound plays through is
  not an effect: it is copied, with its volume, loop and trigger.
- Theme colours and fonts stay references, also in what is written into a
  copied placeholder: on a slide of another master they take its theme, as
  for any pasted shape.
- A placeholder that has no position and inherits none is refused: it is not
  drawn, and its copy would not be either.
- A placeholder of a layout or a master is refused: a second one would need
  an index the slides do not know.
- No CLI command: the CLI edits slides, notes and text, and has no command
  for a single shape (nor remove, nor move).

The copy is made from the shape's XML by byte edits (ids, glue, GUIDs,
offset, relationship ids), so that what the model does not know is kept.

## Plan

One pull request with what is left of #867
([one slide laid out or rendered costs one slide](2026-12-02-pptx-one-slide-layout-and-render.md)).

Checked on the corpus: each of the 572 shapes of the repository's decks and
of two PowerPoint probes, duplicated and its original removed, leaves the
slide's image as it was; on another slide, the deck still validates.
PowerPoint for Mac opens a deck with copies of every kind of shape of the
probe, and a video, without repair.

## Links

- #871
