# oxoffice-docx-wasm

`oxoffice-docx-wasm` is the Word module of the `oxoffice` JavaScript package
(`oxoffice/docx`). It creates or opens documents from bytes, performs basic
edits, preserves the complete package on serialization, and exports DOCX, PDF,
page images, HTML, or Markdown without a server.

## Capabilities

- Create a document or open complete DOCX bytes.
- Add paragraphs, headings, bold paragraphs, and tables; set table cell text.
- Extract text, read a paragraph or a table cell, and replace literal
  placeholders.
- Export DOCX, deterministic PDF, one PNG per page, HTML, HTML fragments, and
  Markdown, with the bundled fonts.
- Package round trips retain parts and safe unmodelled XML that the focused
  JavaScript facade does not expose for editing.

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

The wrapper owns a real `oxoffice_docx::Document` and only calls its facade;
an error reaches JavaScript as an `Error` with the facade's message.

## Example

```javascript
import init, { WasmDocument } from "oxoffice/docx";
import { loadFonts } from "oxoffice/fonts";

await init();
await loadFonts(); // the fonts are not in the module: a render needs them
const doc = new WasmDocument();
doc.addParagraph("Hello");
const pdf = doc.toPdf();
const firstPage = doc.renderPage(0, 150);
```
