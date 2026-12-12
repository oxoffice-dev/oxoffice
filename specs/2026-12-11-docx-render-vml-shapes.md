---
date: 2026-12-11
status: accepted
scope: docx, render
---

# The docx render draws the shapes of a VML `w:pict`

## Context

Issue #965 item 1, what [the VML picture spec](2026-12-11-docx-render-vml-and-text-box-pictures.md)
left: a `w:pict` that is no lone picture. The benchmark's files hold
`v:rect`, `v:roundrect` and `v:oval` with a fill and an outline (a page-wide
coloured band, a bullet, a frame), `v:line`, and `v:group` of them and of
pictures, each child written in the group's own coordinates (`coordsize`,
`coordorigin`). The run keeps the element verbatim and the layout never read
it: Word draws a full-page colour block that the render left white (one file
scored 0.54 against Word's PDF, 0.98 once drawn).

## Decision

- The reader projects the shapes of a `w:pict` that `vml_picture` does not
  take (its outermost shape is a `v:group`, `v:rect`, `v:roundrect` or
  `v:oval`) into `CT_Inline::vml` or `CT_Anchor::vml`: a list of boxes in
  points from the drawing's top-left corner, each with a geometry (rectangle,
  rounded rectangle with its corner as a fraction of the shorter side, oval,
  line, picture), a fill (`fillcolor` or `v:fill`: colour, opacity; white by
  default, none with `filled="f"` or a gradient, a tile or a picture fill), an
  outline (`strokecolor`, `strokeweight` or `v:stroke`; black, 0.75 pt by
  default, none with `stroked="f"`), a turn (`rotation`, degrees or `fd`) and
  flips (`flip:x`, `flip:y`).
- The outermost shape's style frames the drawing as a picture's does: in line,
  or floating with `position:absolute`, its offsets, frame, wrap and
  distances. A group's children are placed by its `coordsize` and
  `coordorigin` (default 1000 by 1000), a nested group by its own; a bare
  number in a child's style is a coordinate, a number with a unit is points.
- Nothing is written: `CT_Drawing::is_layout_only` keeps the drawing out of the
  pictures list, and the `w:pict` stays in its run as written.
- The layout draws the list as one group of paths, lines and images, in
  document order, each turned and flipped about its own centre, as an anchored
  drawing (behind or in front) or in line standing on the baseline.
- A hidden shape (`visibility:hidden`, `display:none`) and a shape neither
  filled nor outlined draw nothing.
- A VML picture the render cannot place, because its style gives no width and
  height in `pt`, `in`, `cm`, `mm`, `pc` or `px` (none, `em`, `%`) or it names
  its image only by `o:relid`, is a drawing of nothing carrying its reason:
  the render says `VML picture (rId5) left out of the render: ...` (a strict
  render fails on it) instead of dropping it silently.
- A line holding only objects smaller than the paragraph mark keeps the mark's
  line height, as Word does, for a picture and a VML shape alike. The rule was
  in `restore_word_line_heights`; an inline VML group stands on the baseline
  with nothing under it, which it now counts as an object.

## Not done

- `v:textbox` text of these shapes (a run of its own, as before).
- Freeform shapes (`v:shape` with a `path`, curves, polylines), gradient and
  picture fills, shadows, dashes, arrowheads.

## Plan

One pull request. Tests, in `pictures.rs`: one table of shapes (fill and
outline, opacity, turn, a group's space, an origin away from zero, hidden,
neither filled nor outlined), the negative offset of a floating picture.

## Links

#965, [the VML picture spec](2026-12-11-docx-render-vml-and-text-box-pictures.md).
