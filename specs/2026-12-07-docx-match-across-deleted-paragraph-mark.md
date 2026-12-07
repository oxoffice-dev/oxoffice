---
date: 2026-12-07
status: accepted
scope: docx
---

# Matching across a deleted paragraph mark

## Context

The last item of #952: the accepted view (`docx text`, `Document::text`, story ranges) joins a body paragraph whose
mark is deleted or moved away (`w:pPr/w:rPr/w:del`, `w:moveFrom`) to the next paragraph, but counting and every
replacement matched one paragraph at a time. "Hello wo" with its mark deleted, then "rld again": `docx text` prints
"Hello world again", `count world` gave 0 and `replace -p world` found nothing.

## Decision

Count and replace read the joined text, where the accepted view joins: body paragraphs and the paragraphs of a block
content control (nested ones included), as `CT_Body::accepted_paragraph_joins_next` and its control twin say. Cells,
headers, footers and notes never join, so nothing changes there.

- One function, `mark_joins::joined_matches`, finds the matches in the joined texts of a join and says where each
  starts and ends. `count_text` counts with it, over the story paragraphs flagged as joining (mark deleted, no
  section break, the next paragraph a sibling); every replacement route uses it to find the matches that cross.
- Before the per-paragraph pass of a whole-document replacement (literal, batch, checked, regex, tracked), the part
  of each crossing match past a mark is moved, as runs, to the end of the paragraph it starts in, last match first.
  The accepted view reads the same, so the unchanged per-paragraph matcher then finds and replaces it there: the
  value takes the first matched run's formatting, the deleted mark stays. Under a session the redline of each
  paragraph writes the tail deleted and the value inserted in the first one, the head deleted in the next.
- Only plain direct runs (text, tabs, breaks) move. A field, link, content control, tracked change, equation or
  ruby in the way leaves both paragraphs as they were and the match is skipped as a straddling match is
  (`SkipCause::DeletedParagraphMark`): refused with the match named, or left and reported under `allow_unreached`.
- A scoped replacement (`try_replace_text_at*`, Python `Paragraph.replace_text` and the in-place route) stays inside
  the paragraphs it names: a match that starts there and crosses a deleted mark is refused with a plain message
  rather than silently not found. Joining inside a scoped route would mean another raw-XML path, while the scoped
  routes are being rerouted in place; the refusal keeps them honest until then.

Not done: moving anything but plain runs, joining in cells (the accepted view does not either).

## Plan

One pull request: the oxml move (`CT_P::move_head_across_deleted_mark`), the shared function, count, the whole
document routes and the scoped refusal. One table-driven Rust test over the routes (count, replace, three
paragraphs, a block control, regex, tracked with accept and reject, a match inside one paragraph, a link in the way,
scoped), each result read through the accepted view and reopened; one Python test (count, `replace_all` with
`allow_unreached`).

## Links

- #952 (last item), #950 (the refusals this follows).
