---
date: 2026-12-01
status: accepted
scope: xlsx
---

# Workbook render: right-to-left text and right-to-left sheets

## Context

The workbook render (`convert`, `render`, Rust and Python) drew Arabic and
Hebrew text of a cell in logical order with unjoined letters, and kept a
sheet set right to left (`sheetView rightToLeft="1"`) with column A on the
left. It was the limitation `xlsx-render-right-to-left`
([#817](https://github.com/oxoffice-dev/oxoffice/issues/817), Q19 of
[the render spec](2026-11-28-xlsx-render.md)).

Excel for Mac prints right-to-left text in visual order with joined letters;
the corpus holds its PDF for `render-text.xlsx` and `multi.xlsx`
(Arabic, Hebrew), which is what this was checked against, by eye and by word
positions. There is no Excel on the machine that wrote this: what Excel
does is read from those PDFs and from what is documented (ECMA-376 18.3.1.88
`sheetView rightToLeft`, 18.8.1 `alignment readingOrder`); where neither
says, the choice is named below.

## Decision

**One shaping and bidi path.** The Word and PowerPoint layouts shape with
`harfrust` and reorder with `unicode-bidi` in `oxoffice-layout`; the cell
text uses the same code, not another. `oxoffice-layout` gains
`shape_visual_line` (a line of styled runs: one bidi paragraph, spans shaped
with joined letters and returned left to right, which is what
`break_multilingual_into_lines` does after it cuts a paragraph),
`has_right_to_left` and `first_strong_direction`. The face is the one the run
asks for, and a span of letters it lacks takes the bundled Noto face that has
them (Noto Sans Arabic, Noto Sans Hebrew), as in Word.

**Cell text.**

- The reading direction is the cell's `readingOrder` (1 left to right, 2
  right to left); for 0 (context) the direction of the first letter that has
  one (UAX 9, P2-P3), else the sheet's.
- `general` alignment starts a right-to-left text at the right (a number
  keeps the right, as ECMA says); explicit `left` and `right` are what the
  page shows.
- Lines are cut in logical order with the width of the joined forms, then each
  line is shaped and put in visual order on its own (UAX 9 per line). A
  wrapped line's end hangs: its trailing spaces are left off.
- A span of a right-to-left level keeps the advances of the shaping (the
  joined forms meet); a left-to-right span keeps Excel's whole-point advances.
  A span is drawn as a `MultilingualGlyphRun`, which the PDF and image
  writers already handle for Word and PowerPoint.
- Notes printed at the end go through the same path. A stacked text (255)
  stays upright, letter by letter.

**A sheet set right to left.** The sheet is laid out as before, in columns
that run left to right, and each item is mirrored about the page's middle on
its way to the paper:

- columns: A is on the right, and a page of columns B..D sits at the right
  margin (the margins are not swapped); the pages keep their order (A's first);
- gridlines, fills, merged ranges, pictures and charts: their boxes are
  reflected, the content of a picture is not;
- borders and alignment are as the file writes them, as the page shows them: a
  `left` border is on the cell's left edge (the layout swaps `left` and `right`
  before it draws and the mirror swaps them back), a diagonal keeps its slope;
  explicit `left` text starts at the cell's left edge and spills to the right,
  where the columns before it are;
- print titles repeat on the right of the body, headings and the row numbers
  are on the right;
- data bars start from the right for `context` and `rightToLeft`; icons stay
  at the left of their cell, where its number is not (numbers stay right
  aligned), so an icon never lies over its value;
- headers and footers, which are not the sheet's, keep their sides.

The reflected box of an item is its bounds (the extended box of a text that
spills). The pixel a rule starts after its boundary falls on the other side
of it.

## Not documented, chosen

Neither ECMA-376 nor the Excel PDFs say these (the corpus has no right-to-left
sheet from Excel): borders and explicit alignment on a mirrored sheet are
physical (not start and end); General numbers stay right aligned; the page
order of a mirrored sheet is the columns' order; the insets of a text (3
points on its left, 2 on its right) do not move; a data bar's direction
`leftToRight` is not told apart from the default, so it is drawn as a
`context` one.

The edge of the sheet: a left text in column A of a mirrored sheet has no
column to spill into (they would lie right of A), so it is cut at A's box, as a
right text in column A of a left to right sheet is. Excel's export draws a text
whole or not at all when a sheet's paper is wider than the export's page; that
was read from left to right sheets, and a mirrored sheet's text is never left
out by it: it is cut at the page's edge. What Excel does with the overflow
direction of explicit alignments on a right-to-left sheet is not documented. If a right-to-left
workbook from Excel shows otherwise, it is a one-place change each.

## Left

The corpus checks read a shaped run (Arabic, Hebrew) from the PDF without a
position for each word: the reader maps glyphs to characters one to one only
for plain runs, so a shaped word has no x (`NaN` in the recorded findings), and
the invariants that need a word's place (inside its page, no text over text)
do not see Arabic or Hebrew words; their baselines (pixels) do. The entries of
`known-xlsx.toml` say so.

Excel's Arabic is drawn with a narrower face (Geeza on the Mac): ours uses the
bundled Noto Sans Arabic, so a line is up to 15 % wider than Excel's, as the
other substituted faces are. The corpus compare cannot pair an Arabic word with
Excel's, whose PDF text layer holds the visual presentation forms where ours
holds the logical text: those words stay in `known-xlsx.toml`.

## Plan

One pull request: the shared path in `oxoffice-layout`, the cell and sheet
code in `oxoffice-xlsx-layout`, `rightToLeft` read into the layout input,
the limitation file removed, the README row, the corpus baselines of the five
files that moved (their own commit). Checked by layout tests with the bundled
fonts (joined glyphs, glyph order, order of mixed text, wrapped lines, columns,
merge, borders, spill, headings), one test through the library on a corpus
file, and the corpus render tests.

## Links

[#817](https://github.com/oxoffice-dev/oxoffice/issues/817),
[the render spec](2026-11-28-xlsx-render.md) (Q19), `oxoffice-layout`
(`shape_visual_line`).
