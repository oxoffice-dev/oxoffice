---
date: 2026-12-01
status: accepted
scope: js
---

# A JavaScript package at every release, and a web demo

## Context

Issue [#826](https://github.com/oxoffice-dev/oxoffice/issues/826) asks for the
library in a browser and in Node.js. The maintainer's scope of 2026-12-01: each
release attaches one npm package as a tarball (`npm pack`), installed by URL;
the same build is served per version on GitHub Pages, because release asset
URLs send no CORS headers and a page cannot import them; no npm publish for
now, no `github:` installs (they would need the `.wasm` committed or a Rust
toolchain on the user's machine); a smoke test installs the tarball into an
empty project and runs one call per format.

What exists on `main`: `oxoffice-docx-wasm` (create, a few edits, text, PDF,
HTML, Markdown) and `oxoffice-pptx-wasm` (open, save, add a slide, PDF behind
a `render` feature that nothing turned on), each with a README that names a
`@oxoffice-dev/...` package built by `wasm-pack`, which nobody builds or
ships. The workbook has no bindings. CI only runs `cargo check` for
`wasm32-unknown-unknown`; nothing runs a module.

What running one showed (the first end-to-end run of this work):

- A calculation reads the system clock (`TODAY`, `NOW`, `RAND`, and the
  recalculation after every edit in automatic mode), and `SystemTime::now`
  panics on `wasm32-unknown-unknown`. A workbook edit that touched a formula
  would have aborted the module. The same class in the Word facade (a tracked
  change stamped with the time) already refuses with a message instead.
- The bundled fonts (9.0 MiB of TrueType, 4.6 MiB gzipped) are part of every
  module that renders. They are most of what the modules weigh (see the size
  budget).

## Decision

### Package layout

One npm package, `oxoffice`, version of the workspace (`0.12.0` is
`[workspace.package] version`), ES modules only, Node 18 or later.

```
oxoffice/
  package.json   name, version, "type": "module", exports, engines
  README.md  LICENSE  NOTICE
  docx/  index.js  index.d.ts  index_bg.wasm  index_bg.wasm.d.ts  node.js  node.d.ts
  pptx/  (the same)
  xlsx/  (the same)
```

`exports` has three subpaths, `oxoffice/docx`, `oxoffice/pptx` and
`oxoffice/xlsx`, each with conditions `types`, `node` and `default`, and the
three `.wasm` files (`oxoffice/docx/index_bg.wasm`, ...) for a user who wants
to fetch the module by hand. There is no root export: a user imports the
formats they use, and only those `.wasm` files are fetched. Each module is
independent: Word, PowerPoint and Excel never share code at runtime, as the
dependency rule of `docs/ARCHITECTURE.md` says of the crates.

TypeScript types come from wasm-bindgen (`index.d.ts`), nothing is written by
hand. Where wasm-bindgen cannot say it (a `Vec<Vec<u8>>`, a value that is a
number, a text, a boolean or null) the binding names the type with
`unchecked_param_type` and `unchecked_return_type`.

### The wasm-bindgen target

`wasm-bindgen --target web`, one build of each module for every runtime. The
generated module exports an `init` function (the default export) that loads
the `.wasm` from `new URL("index_bg.wasm", import.meta.url)`, which browsers,
`<script type="module">` and bundlers (Vite was built with it for this spec:
it emits the `.wasm` as an asset and only for the formats imported) all
understand.

Node.js cannot `fetch` a `file:` URL, so the `node` export condition points
to `node.js`, six lines: it reads `index_bg.wasm` next to it with
`readFileSync`, calls `initSync` with the bytes, and re-exports the module.
`init()` is idempotent, so `await init()` is written the same way everywhere
and does nothing in Node.js, where the module is ready when it is imported.
The `.wasm` is the same file in both entries.

Why not the other targets:

- `bundler`: the `.wasm` is imported as an ES module, which only a bundler (or
  a Node.js flag) resolves; Node.js and a plain page fail.
- `nodejs` and `experimental-nodejs-module`: a second build of the same module
  for Node.js, doubling the package, to save six lines.
- `module` (the `.wasm` imported as a module by the platform): not available
  in Node.js 18 or in every browser.

A user installs once and imports the same way in Vite, in a script tag and in
`node`. Vite's dev server pre-bundles dependencies in a way that breaks the
`new URL(..., import.meta.url)` of the module: the README says to put
`optimizeDeps: { exclude: ["oxoffice"] }` in the config. Not tried: webpack,
Rollup alone, Deno, Bun. The smoke test runs Node.js only (the browser
demo, PR 2, is the browser test).

### The API

The same shape in the three formats. Classes keep the names the existing
bindings gave them (`WasmDocument`, `WasmPresentation`, `WasmWorkbook`), so
nothing that works today stops working. Names are `camelCase`; a call that
fails throws an `Error` whose `message` is the facade's message (a bare string
before). Positions are 0-based.

| | Word | PowerPoint | Excel |
| --- | --- | --- | --- |
| make, open | `new WasmDocument()`, `fromBytes(bytes)` | `new WasmPresentation()`, `fromBytes(bytes)` | `new WasmWorkbook()`, `fromBytes(bytes)` |
| save | `toBytes()` (also `toDocxBytes()`) | `toBytes()` | `toBytes()` |
| edit | `addParagraph`, `addHeading`, `addBoldParagraph`, `addTable`, `setTableCellText`, `replacePlaceholder` | `addSlide`, `addTextBox`, `replaceText` | `setValue`, `setFormula`, `addSheet`, `recalculate` |
| read | `getText`, `paragraphCount`, `paragraphText`, `tableCount`, `tableCellText` | `getText`, `slideText`, `slideCount`, `layoutCount`, `layoutName` | `getValue`, `getFormula`, `getDisplayText`, `sheetNames`, `usedRange`, `toCsv` |
| other text forms | `toHtml`, `toHtmlFragment`, `toMarkdown` | | |
| PDF | `toPdf()` | `toPdf()` | `toPdf()` |
| images | `pageCount()`, `renderPage(i, dpi)`, `renderAllPages(dpi)` | the same, a page is a slide | the same, a page is a printed page of the visible sheets |

An image is PNG bytes (`Uint8Array`); `renderAllPages` gives an array of them.
`setValue` takes a number, a text, a boolean or `null`; a text is never read as
a formula. `getValue` gives a number, a text, a boolean or `null`, and an error
value as its code (`"#DIV/0!"`).

Input that would exhaust the module's memory is refused with a message, never
left to abort it (a trap in WebAssembly is a `RuntimeError` that leaves
nothing usable). The resolution of an image is above 0 and at most 600 dpi,
and the image of one page holds at most 256 MiB (four bytes a pixel): pages
are drawn one at a time, so a document of any length passes, and a page of an
unusual size at a high resolution is refused by its number, with a lower
resolution as the way out. The check is one function,
`oxoffice_pdf::check_image_dpi` with `check_image_budget`, called by the three
bindings, so that both messages are the same in every format (the bindings of
PowerPoint and Excel draw from the layout page by page for that; the facades
keep their own, summed limit for the Rust, CLI and Python callers). A table
made from JavaScript has at most 100,000 cells, and the position and size of a
text box are finite numbers of inches, at most 1,000 either way. The smoke test
calls each format with a bad resolution and with these sizes, a 22-inch page
at 600 dpi, and renders 40 slides and 40 pages at 150 dpi.

The bindings stay thin: each call is a facade call, an error is mapped to a
JS `Error`, nothing else. A JS-side API beyond that (a document builder, a
cell range object, promises, streams) is not in this spec.

Rendering uses the **bundled fonts only**. A browser has no system fonts and
the module is built without the `system-fonts` feature, so the same file gives
the same PDF and images everywhere; a character no bundled font has (most
Chinese, Japanese and Korean text) is drawn as an empty box, which the facade
names in its diagnostics (not yet exposed to JS).

### The clock

The calculation takes a clock it can read where the platform has none:
`oxoffice_xlsx_calc::set_clock(fn() -> f64)`, re-exported by `oxoffice-xlsx`,
seconds since 1970. The workbook bindings set it once, at module start, to
`Date.now() / 1000`. Without it, on `wasm32-unknown-unknown`, `TODAY` and `NOW`
read 1970-01-01 and `RAND` a fixed seed, instead of the module aborting. An
explicit `CalcOptions::now` or `seed` still wins. The smoke test checks that
`TODAY()` is a date of this decade.

### Size budget

Measured on this commit with `scripts/build_js_package.py`: the `wasm` cargo
profile (the release profile, `opt-level = "z"`, fat LTO, one codegen unit,
symbols stripped), `wasm-bindgen --target web`, `wasm-opt -Oz` (binaryen 132
from npm; the speed below is a native Linux Node.js 26 run).

| Module | raw | gzip | of which code | of which data (fonts 9.0 MiB) | budget raw / gzip |
| --- | --- | --- | --- | --- | --- |
| `docx` | 20.03 MiB | 9.96 MiB | 7.7 MiB | 12.3 MiB | 21 / 10.5 MiB |
| `pptx` | 16.75 MiB | 8.72 MiB | 4.3 MiB | 12.5 MiB | 17.5 / 9 MiB |
| `xlsx` | 15.94 MiB | 8.41 MiB | 4.1 MiB | 11.9 MiB | 16.5 / 8.8 MiB |

The package tarball is 28.5 MB (the three modules gzipped together, once; 55 MB unpacked). The workbook module grew by 2.3 MiB of data (13.64 to 15.94 MiB raw) when this branch was rebased onto the right-to-left render of the workbook; the cause was not investigated here.

These are large, and the budget says so: it is the ceiling of today, so that
the build fails when a change makes a module bigger, not a size we call
acceptable. The weight is the data, not the code: the bundled fonts are 9.0
MiB raw and 4.6 MiB gzipped in every module that renders, and TrueType
barely compresses. A page that imports one format downloads that one module
once (the browser caches it per version), and an application that bundles it
pays the same.

What is done when a module is over its budget, in this order, each a pull
request of its own, none in this one:

1. **Fonts out of the module, fetched on demand.** The facades already take
   caller fonts (`to_pdf_with_fonts` and the like); the module drops the
   bundled set and the JS side loads the families a document uses from files
   next to the module (`oxoffice/fonts/*.ttf`), once. This takes about 9.0 MiB
   raw and 4.6 MiB gzipped out of each module (Excel to about 4.6 and 2.0
   MiB, Word 11 and 5.3, PowerPoint 7.7 and 4.1) and is the one change that
   matters.
2. **Fonts subset.** Keep the Latin, Greek and Cyrillic ranges of the
   Office-compatible families; the Arabic, Devanagari and Thai faces (2.2
   MiB) load lazily as in 1.
3. **Features off.** The Word module without HTML and Markdown (`pulldown-cmark`,
   `scraper`), the line breaker without the CJK dictionary, fewer hyphenation
   languages; each measured before it is taken.

`opt-level = "z"` trades speed for size: laying out and rendering a 45-page
Word document takes 0.94 s against 0.59 s with `opt-level = 3`, a 2,000-row
workbook edit and calculation 0.13 s against 0.09 s. The download dominates
and the speed is enough; the profile is one line to change if the demo feels
slow.

### How a release ships it (PR 3)

- `scripts/build_js_package.py` is what the release workflow runs: it builds
  the three modules, writes the package and `npm pack` writes
  `oxoffice-<version>.tgz`. It needs `wasm-bindgen` of the version in
  `Cargo.lock` and `wasm-opt`; neither is a dependency of the repository.
- `scripts/js_package_smoke.py` runs on the tarball before it is attached:
  it installs the tarball into an empty project, as the release URL would be,
  and runs `scripts/js_package_smoke.mjs` in Node.js: for each format, make or
  open a small file, edit it, read it back, save it, open the saved bytes,
  render to PDF (it starts with `%PDF`) and to page images (PNG), and
  check the errors that matter (a corrupt file, an unknown sheet, a page
  past the end). A browser check, if it is cheap, is the demo's.
- The release attaches the tarball and publishes the same `package` folder
  under the Pages site, in a folder per version (PR 3 fixes the path), so a
  page imports `.../v<version>/xlsx/index.js` from its URL with no install.
  Pages sends CORS headers and a module can be loaded by `fetch`; whether it
  serves `.wasm` as `application/wasm` (streaming compilation) is checked in
  PR 3, `init` falls back to the bytes when it does not.
- `npm install https://github.com/oxoffice-dev/oxoffice/releases/download/v<version>/oxoffice-<version>.tgz`
  works with npm, pnpm, yarn and bun.

### Not in scope

- `npm publish`. Publishing the same tarball later is one command, only if
  people ask.
- A JavaScript API beyond the bindings, TypeScript source, a CommonJS entry.
- Fonts out of the modules (a follow-up above), diagnostics from a render,
  password-protected files, signatures, comparison, the CLI's other commands.
- A "What it does" row in the README: it comes with the demo and the release.

## Plan

Three pull requests, in this order.

1. **This one**: the spec; `oxoffice-xlsx-wasm`; the Word and PowerPoint
   bindings to the same surface (the PowerPoint `render` feature on by
   default: the package renders); the clock; the build script; the smoke
   test. Checked by the smoke test, `cargo check --target
   wasm32-unknown-unknown` of the three crates (CI, now with the new crate)
   and clippy in both profiles.
2. **The demo page**: open or make a file in the browser, edit it, render it,
   download it, from the Pages build.
3. **The workflows**: build and deploy Pages per release, attach the tarball,
   run the smoke test in the release and, if cheap, in a browser.

## Links

- Issue [#826](https://github.com/oxoffice-dev/oxoffice/issues/826).
- [2026-11-20 CI and release from scratch](2026-11-20-ci-and-release.md),
  [2026-11-22 A short release](2026-11-22-a-short-release.md): the release the
  package joins.
- [2026-11-28 Workbooks: render to PDF and PNG](2026-11-28-xlsx-render.md): the
  workbook render the bindings call.
