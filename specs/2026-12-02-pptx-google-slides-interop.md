---
date: 2026-12-02
status: accepted
scope: pptx, cli, python
---

# Google Slides: classic comments and a check of what it shows differently

## Context

A field agent edited a deck of about 30 slides with the oxoffice 0.13 Python
package, then opened it in Google Slides. The comments it had added did not
appear (#872). oxoffice writes modern comments only
(`ppt/comments/modernComment_*.xml`, `ppt/authors.xml`, PowerPoint 365), and
Google Slides reads classic ones only (`p:cmLst`, `ppt/commentAuthors.xml`).
The agent then checked other pictures and effects by hand, because nothing in
oxoffice says what Google Slides shows differently (#873).

A probe deck was uploaded to Google Drive with conversion to Google Slides on
2026-12-02, then exported as PDF and as `.pptx`:

| Item | Google Slides |
|---|---|
| Modern comments, their replies, a resolved one | dropped, none in the export |
| Classic comments, a reply through `p15:threadingInfo` | kept; the author's name is appended to the text, the position ignored |
| EMF and WMF pictures | shown (converted to PNG) |
| Equation in `mc:AlternateContent` with a fallback picture | the fallback picture, not an equation |
| Equation without a fallback, or a bare `a14:m` | nothing shown |
| Soft edges on a picture or a shape | dropped |
| Glow on a picture or a shape | dropped |
| Artistic effect (`a14:imgEffect`) | dropped, the plain picture shown |
| Reflection, outer shadow | kept |

## Decision

- **Convert, do not add a second write path.** `Presentation::convert_comments_to_classic()`
  turns every modern comment of the deck into a classic one and returns a
  report per comment. The comment API stays the modern one: an agent writes
  its comments as today, then converts before handing the deck to Google
  Slides or PowerPoint 2019 and earlier.
  - A modern author becomes the classic author with the same name and
    initials, added to `commentAuthors.xml` when absent; each comment takes
    the author's next `idx`, and `lastIdx` follows.
  - A reply becomes a classic comment whose `p15:threadingInfo/p15:parentCm`
    names its thread, as PowerPoint 2013 to 2019 wrote them.
  - The text is the comment's plain text; the date is kept; the position
    converts from EMU to the classic unit (1/8 point, 1587.5 EMU), `0,0`
    when the comment has none.
  - A slide that already holds classic comments gets the converted ones
    appended to its part; otherwise a new part at a free name.
  - The modern parts go: each slide's comment part, its relationship, its
    `p188:commentRel` extension and content type override, then
    `authors.xml` with its relationship and override.
  - Lost and said in the report: a resolved thread's state (classic
    comments have none: the thread is converted as open), and an anchor on
    a shape or a range of its text (classic comments have only a position).
- **Read classic comments.** `Presentation::classic_comments(slide)` returns
  them (author name and initials, date, text, `idx`, parent), so an agent can
  see what it converted: CLI `comment list` lists them with
  `"format": "classic"`, Python `Slide.classic_comments`. Editing classic
  comments stays out of scope.
- **A report of its own type, not validation issues.**
  `Presentation::compatibility_report(CompatibilityTarget::GoogleSlides)`
  returns one item per finding (slide or part, shape id and name when the
  item is on a shape, kind, message, hint). Validation stays about package
  invariants. Only items the probe confirmed are listed: modern comments
  (hint: convert), an equation shown as its fallback picture, an equation
  with no fallback, soft edges, glow and artistic effects. Slides, layouts
  and masters are checked. EMF, WMF, reflection and shadows are not listed:
  Google Slides shows them.
- CLI: `oxoffice pptx comment convert --classic FILE -o OUT [--json]`,
  `oxoffice pptx check --target google-slides FILE [--json]`. Python:
  `Presentation.convert_comments("classic")`,
  `Presentation.compatibility_report("google-slides")`.

Not done: writing a classic comment directly, a conversion back to modern,
text effects on runs (not probed).

## Plan

One pull request. Checked by Rust tests on the facade (conversion output
parts and relationships, merge into an existing classic part, a converted
deck duplicated and imported, the report items on a deck with each case),
CLI and Python tests, and the probe findings recorded in the corpus README.

## Links

- #872, #873
