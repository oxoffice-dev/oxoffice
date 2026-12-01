# oxoffice-pptx-wasm

`oxoffice-pptx-wasm` is the PowerPoint module of the `oxoffice` JavaScript package
(`oxoffice/pptx`). It creates decks from the bundled template, opens existing
package bytes, adds slides and text boxes, reads text, replaces placeholders,
and renders to PDF and to one image per slide, with the bundled fonts.

## Capabilities

- Create or open a presentation from bytes; serialize the complete package.
- Count slides and layouts, add a slide from a layout index, add a text box.
- Read the text of a slide or of the deck, replace a placeholder text.
- Render a deterministic PDF and PNG images (the `render` feature, on by
  default; without it the module only edits).
- Complete package serialization preserves relationship-backed and safe
  unmodelled content beyond the focused JavaScript editing surface.

## Use it when

Use the package, not this crate: `scripts/build_js_package.py` builds it, and
each release attaches it. See
[specs/2026-12-01-javascript-package-and-demo.md](../../specs/2026-12-01-javascript-package-and-demo.md).
The crate is deliberately unpublished to crates.io.

## Fonts

The module is built without the bundled fonts (`oxoffice-layout` without its `bundled-fonts` feature). They are
files of the package, loaded once for every format by `loadFonts()` from `oxoffice/fonts`, which calls the
module's `registerFonts`; a render before that throws an `Error` that says so.

## Relationship

The wrapper owns a real `oxoffice_pptx::Presentation` and only calls its
facade; an error reaches JavaScript as an `Error` with the facade's message.

## Example

```javascript
import init, { WasmPresentation } from "oxoffice/pptx";
import { loadFonts } from "oxoffice/fonts";

await init();
await loadFonts(); // the fonts are not in the module: a render needs them
const deck = new WasmPresentation();
deck.addSlide(deck.layoutCount() - 1);
deck.addTextBox(0, "Hello", 1, 1, 6, 1);
const pdf = deck.toPdf();
```
