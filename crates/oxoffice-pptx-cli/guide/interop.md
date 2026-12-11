# Decks opened in PowerPoint, Google Slides and Keynote

What other applications do with a deck oxoffice saved. Edit in place, keep placeholders and layouts, and say in one
line to the user what the application they named will show differently.

## Google Slides

`oxoffice pptx check --target google-slides F [--json]` (`prs.compatibility_report("google-slides")`) lists what it drops or
shows differently in the deck, each with its slide, shape and a hint: run it before a deck goes to Google Slides
and tell the user the rest in one line. Only what was seen in Google Slides is listed:

- **Comments**: Google Slides shows classic comments only (PowerPoint 2007 to 2019); oxoffice, as PowerPoint 365, writes
  modern ones. Comment as usual, then convert the copy that goes to Google: `oxoffice pptx comment convert --classic F -o OUT`
  or `prs.convert_comments("classic")`, last, since classic comments can no longer be answered, resolved or edited by
  oxoffice. A resolved thread becomes open and an anchor on a shape becomes a position: each loss is listed.
- **Equations**: shown as their fallback picture, not editable; one without a fallback is not shown.
- **Soft edges, glow, artistic effects** of pictures and shapes: dropped. Reflection and outer shadow are kept.
- **EMF and WMF pictures** are shown (simple ones were tried): nothing to replace.

## Strict Open XML

A deck saved by PowerPoint as Strict Open XML (`purl.oclc.org/ooxml` namespaces) is read as the Transitional deck it twins. The save writes
Transitional, so the file no longer says Strict (PowerPoint opens it all the same): keep the original when Strict matters.

## PowerPoint for Mac

It drops embedded fonts when it saves a deck: embed the fonts last (`oxoffice pptx font embed`, `prs.embed_font`), after its last save.
