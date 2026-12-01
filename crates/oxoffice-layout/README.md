# oxoffice-layout

Represent fully laid-out pages in a backend-neutral form ready for PDF or
raster rendering.

## Capabilities

- Page frames with positioned text, images, lines, rectangles, and paths.
- Transforms, paints, effects, links, outlines, and logical structure.
- Font discovery, shaping, metrics, and deterministic bundled fonts.
- Multilingual line breaking, bidirectional text, tabs, and inline items.
- Recursive groups, marked content, transforms, source ranges, and logical
  structure give downstream backends one complete positioned-page contract.

## Use it when

Use this crate as the interchange layer between a format-specific layout engine
and an output backend. It does not parse DOCX or PPTX and does not perform
their format-specific pagination.

## Relationship

`oxoffice-docx-layout` and `oxoffice-pptx-render` produce this model. `oxoffice-pdf` consumes it.

Consumers that walk `PageFrame::elements` must recurse through the
containers, `PositionedElement::MarkedContent` and
`PositionedElement::FormField` (a form field fragment, whose `children` draw
the field's value), or use `oxoffice_layout::walk` to perform recursive
traversal. Because `PositionedElement` is non-exhaustive, a wildcard arm that
ignores a new container can otherwise omit visible page content.

## Example

```rust,no_run
use oxoffice_layout::Color;

let accent = Color::from_hex("3366CC");
assert_eq!((accent.r, accent.g, accent.b), (0.2, 0.4, 0.8));
```

Add `oxoffice-layout = { version = "0.1.0", default-features = false }` to your dependencies. Enable the default `system-fonts` feature only when host font discovery is intended.

The bundled fonts are compiled in by the default `bundled-fonts` feature. With `default-features = false` and without that feature, a build has none until it is given them with `bundled_fonts::register_bundled_fonts` (the files of `fonts/`, in the order of `BUNDLED_FONT_FILES`): the WebAssembly modules of the JavaScript package do that, so that the three formats share one copy.
