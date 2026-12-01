---
date: 2026-12-01
status: accepted
scope: docx, pdf
---

# Fillable PDF forms: fields in every text box the PDF draws

## Context

[Fillable PDF forms](2026-11-21-fillable-pdf-forms.md) ("Where a field goes on
the page" and its amendment of 2026-11-23) left four kinds of controls
static, with the limitation `docx-pdf-forms-outside-body`
([#816](https://github.com/oxoffice-dev/oxoffice/issues/816)):

- controls of a text box drawn in line with text: they were not walked, so
  they exported as page content and said nothing;
- controls in a text box inside another one, in a table inside a text box,
  and in a text box with vertical text: walked, then refused on purpose.

The cause is one: the layout numbers a text box's paragraphs in a registry of
the box's own and rebinds them to the main registry's nodes afterwards. The
inventory that names the fields only knew that route for a floating box
anchored in a paragraph of a story. Anything else (a box in line, a table
cell of a box) drew no marks, so there was nothing to turn into a field.

## Decision

A control in a text box becomes a field where the box draws it, whatever
holds the box.

- **One translation, not one per case.** A box's own registry carries a scope:
  the main registry's node of each of its local nodes, taken from the nodes
  the main registry registered for the box's body. A paragraph's form
  identity (its marks, its block control field) comes from the inventory's
  entry for that main node, so the layout and the inventory cannot disagree
  on a place. The scope is set when the paragraph holding the box is walked
  by the inventory, for a floating box and for a box drawn in line.
- **Boxes drawn in line** are registered in the main registry too, by their
  paragraph, run and drawing, when form fields are on. Their marks name the
  main nodes at once: nothing rebinds them afterwards.
- **Tables in a box** lay out under the box's registry: their cell paragraphs
  ask for their identity through the same scope. Their marks name the main
  nodes at once, since a table's rows keep no marks to rebind.
- **Nesting.** The scope is looked up from the main node of the paragraph that
  holds the box, so a box in a box of any depth finds its own.
- **Vertical text.** Layout draws a text box's vertical text (`vert`,
  `vert270`) across the box, upright, today. The widget follows what is
  drawn: upright, over its text. Its turn comes from the transform its
  fragment is drawn through, as for a rotated cell or a vertical section, so
  it will turn (`/MK /R`) once layout turns the text. There is no second
  rotation path.
- **Drawn in line, in the right place.** A group painted in a text box's text
  (a box drawn in line, a chart) was left at the page's margin, not moved
  with the box. It moves with the box now, with or without fillable forms.
- **Still static, with a diagnostic**, and in the limitation:
  - stacked upright text (a cell or a section in `tbRlV`, `tbLrV`, `lrTbV`,
    East Asian vertical included), since a widget cannot stack its glyphs;
  - a text box turned by an angle other than a multiple of 90 degrees;
  - the signature control of a header or footer drawn on several pages.
- **Not drawn at all, so no field.** A floating text box anchored in a
  paragraph of another text box is not drawn by layout, with fillable forms
  or without, and no file we know of holds one. Its controls say so, naming
  no limitation. A box drawn in line inside any box is drawn, and its
  controls are fields.

## Plan

One pull request, Rust first: the CLI and Python call the same layout, so
they need no change.

- The registry, the inventory and the layout as above.
- One table-driven integration test of the docx forms tests: a text control and
  a check box in each context (inline, nested, in a table, vertical,
  vertical 270 degrees), each a widget of the right type, on the right page,
  inside the box that draws it, with no diagnostic; the places that stay
  static still say why.
- The limitation file keeps the three cases above; the README row and its
  "What stays static" paragraph follow.

## Links

- [#816](https://github.com/oxoffice-dev/oxoffice/issues/816), the issue.
- [2026-11-21-fillable-pdf-forms.md](2026-11-21-fillable-pdf-forms.md),
  where this supersedes in part the places left static.
