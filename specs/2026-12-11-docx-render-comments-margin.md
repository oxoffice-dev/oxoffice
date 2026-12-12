---
date: 2026-12-11
status: accepted
scope: docx, render, cli, python
---

# docx render: comments in a margin, like Word's markup pane

## Context

Issue #965 item 15. When Word prints a document that has comments, it prints
them in a markup pane: the page shrinks to leave a grey pane on its right,
and each comment is a balloon in that pane, joined to its anchor by a dotted
line. We print no comments at all. On the 122 benchmark files with comments
we score 42 and jubarte 78; on the reference file
(`with_comments_clean/1672057675_485599b4e9_rejected_tracking.docx`) we
score 54, jubarte 98.

Measured on the Word for Mac PDFs of the benchmark's 122 comment files
(letter and A4, margins from 54 to 90 pt), in page points before the scale:

- Each page is scaled by `s`, the largest multiple of 1/300 with
  `s * (R + 277) <= W` (`W` the page width, `R` the right edge of the text
  area, `W` minus the right margin). Letter with 72 pt margins: 0.7467; 54
  pt: 0.73; 90 pt: 0.7633; A4 with 72 pt: 0.7433. The paper keeps its size.
  The page goes 0.96 pt from the paper's left edge and is centred
  vertically.
- The pane is a grey (`#F2F2F2`) band from `R + 9.12` to `R + 266.4`, the
  full height of the page. Word draws it on every page, with comments or
  not.
- A balloon is a rounded box from `R + 31.44` to `R + 261.84`, filled with a
  light tint of the author's colour and stroked (0.48 pt) with the colour.
  Its top is the top of the line where the comment's range starts; a
  balloon that would overlap the one above is pushed down to 0.96 pt under
  it. Text starts 4.56 pt in, at 0.912 of its size.
- The text is `Commented [<initials><n>]: ` in bold, then the comment's
  paragraphs. `n` counts the top-level comments in the order of their
  references; a reply reads `[<initials><n>R<k>]`, `k` its place in the
  thread (the parent is 1), and its balloon follows its parent's.
- A dashed line (0.24 pt, 0.72 on, 0.72 off) runs in the author's colour
  from the start of the range, at the bottom of its line, to `R + 4.44`,
  then to the balloon's left edge, 6.12 pt under its top.
- Colours: Word picks a reviewer colour per author per session (the same
  author gets a different colour in two files), a comment with no author is
  grey. We use a fixed palette in the order authors first appear.
- Word printed 38 of the 122 files without the pane (most have a landscape
  section, not all). Nothing in the file tells why; the option prints the
  pane whenever asked.

## Decision

An opt-in render option, the default is unchanged (no comment printed):

- Rust: `RenderOptions::comments: CommentsDisplay` (`None` by default,
  `Margin`), with `with_comments`. Every render path that takes
  `RenderOptions` (PDF, PNG and the other images, `layout_for_render`)
  applies it.
- CLI: `oxoffice docx convert FILE --to pdf|png|... --comments margin`
  (`none` is the default); refused for HTML and Markdown output.
- Python: `comments="margin"` on the same convert and render calls as
  `revision_view`.

How: a pass after layout, in its own module, so pagination and the engine do
not change.

1. The layout crate finds each comment's anchor on the laid-out pages: the
   character offset of its range start (or of its reference when the range
   has no start) in the paragraph's projected text, then the glyph run whose
   source span holds it. A comment whose anchor is not drawn gets no
   balloon. Main body only (tables and content controls included); comments
   in headers, footers, notes and text boxes are left out.
2. The facade lays out every balloon's paragraphs in one extra layout of
   the same document (same styles, fonts and font policy), on a page as wide
   as the balloon's text, and cuts the result into one block per comment.
3. The layout crate wraps each page's elements in a scaled group, then draws
   the pane, the balloons and the dashed lines, and shades each comment's
   range in its balloon colour. The PDF outline moves with the page.
4. Threads follow the reply link (`w15:paraIdParent`), not the anchors: a
   reply sits right under its thread, at the thread's anchor, with or
   without an anchor of its own. A resolved comment is drawn greyed (half
   opacity), as Word greys it.
5. Balloons that run past the foot of the page move up as far as the page
   allows. When they still do not fit, the tallest are cut to one height
   (at least 36 pt) and end with three dots in the author's colour; when
   even that is not enough, the last ones are left out. Each case is a
   render note ("left out of the render", so a strict render fails).
6. One render note counts the comments the margin does not print: those
   of headers, footers, notes and text boxes, those with no anchor drawn,
   and those holding a table or another block, which the balloon leaves
   out.

Word decides per file whether to print the pane (38 of the 122 files have
none); nothing in the file says why, so the option prints it whenever it
is asked. This is not a defect to fix.

## Plan

One pull request, branch `feat/docx-render-comments-margin`:

1. Layout crate: anchors and the margin pass, unit tests on a built page.
2. Facade option and the balloon layout, a render test on a built document
   (pane present, page scaled, a balloon per comment, default unchanged).
3. CLI flag, Python parameter, the guide.

Checked against the reference file's Word PDF with the bench scorer.

## Links

- Issue #965 item 15.
