---
date: 2026-12-11
status: accepted
scope: docx, render
---

# The docx render draws VML pictures and the first line of a text box

## Context

Issue #965 items 1 and 2. The benchmark's 1 000 real Word files, rendered
and compared with the PDF Word for Mac prints:

- 24 files carry a picture written as VML: a `w:pict` or a `w:object` whose
  `v:shape` holds a `v:imagedata` (Word 2003, scanner software, an OLE
  object's preview). The run keeps the element as raw XML and the layout never
  reads it, so the picture is missing: Word draws 21 photos on one file and we
  draw none; a full-page scanned title page is missing on another, which loses
  a page.
- 8 files hold a picture inside a text box. The picture was read and laid out;
  it was the box that hid it. A fixed-size box shows lines "that fit whole",
  and a picture line is its picture plus the descent of the paragraph mark:
  121.4 pt of picture in a box with 122.55 pt of room is 123.4 pt, over by 0.8
  pt, so the box showed nothing. Word draws that picture.

## Decision

- A `w:pict` or `w:object` run child is still kept verbatim. The reader also
  projects its first picture shape into the drawing layout already draws
  (`CT_R::alt_drawings`, the list `mc:AlternateContent` text boxes use), so
  every consumer of those drawings (inline items, anchors, wrapping, the
  left-out notes, edit-cost fingerprints, run splitting) handles it as it
  handles a DrawingML picture.
  - Size from the style's `width` and `height` (`pt`, `in`, `cm`, `mm`, `pc`,
    `px`). A shape without a positive size draws nothing.
  - In line with the text unless the style says `position:absolute`. Then an
    anchor: `margin-left` plus `left`, `margin-top` plus `top` as the offsets,
    `mso-position-horizontal` and `-vertical` as the alignment when they name
    one, `mso-position-*-relative` as the frame (text means the column and the
    paragraph, Word's default), a negative `z-index` as behind the text,
    `w10:wrap` as the wrapping (none when absent) and `mso-wrap-distance-*`
    as the side distances (0.125 inch left and right by default).
  - A shape with `visibility:hidden` or `display:none` draws nothing.
  - Shapes in a `v:group` or a `v:textbox` are left alone: the first are placed
    by their group's coordinate space, the second are runs of their own.
  - A header's image watermark is the shape whose id says so
    (`PowerPlusWaterMarkObject`, `WordPictureWatermark`): the header draws it,
    centred, and the run projection skips it, so it is drawn once. Every
    other VML picture of a header, a logo, is a picture like the body's and
    is drawn where its style puts it.
- The first line of a fixed-size text box is drawn whole, whatever its
  height. The lines after it keep the rule of #544: the first that does not
  fit whole, and every one after it, is hidden.
- A line wider than its room (a picture, which cannot break) starts at its
  left edge whatever its alignment. A centred 601 pt title page on a 553 pt
  line began 24 pt left of the paper edge; Word starts it at the edge.

Not done, and said so in the pull request: `v:rect` and `v:roundrect` fills,
rotation of a VML picture, several pictures in one `w:pict` (the first is
read), the crop of a picture (`cropleft` and the others, like DrawingML's
`a:srcRect`: the docx render ignores the crop of every picture), `w:object` previews that are DrawingML. pptx has no VML
(`oxoffice-pptx-layout` and `-render` never read it; the only VML of a deck is
the legacy drawing relationship that is copied), so the gap is docx only.

## Plan

One pull request, tests in `crates/oxoffice-docx/tests/docx/pictures.rs`:
inline, floating (offsets and page frame), object preview, table cell, text
box, a picture the render cannot decode (named in the left-out notes), the
watermark drawn once, the text box's first line, the centred overflow.

## Links

#965, #544 (fixed-size text boxes), #906 (left-out pictures).
