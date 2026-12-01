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
- The bundled fonts (9.0 MiB of TrueType, 4.6 MiB gzipped) were compiled
  into every module that renders. They were most of what the modules weigh,
  and the three formats carried three copies. The fonts are now one shared
  asset of the package (see the fonts section); the first pull request left
  them in the modules, the second moved them out.

## Decision

### Package layout

One npm package, `oxoffice`, version of the workspace (`0.12.0` is
`[workspace.package] version`), ES modules only, Node 18 or later.

```
oxoffice/
  package.json   name, version, "type": "module", exports, engines
  README.md  LICENSE  NOTICE
  docx/  index.js  index.d.ts  node.js  node.d.ts  glue.js  glue.d.ts  glue_bg.wasm  glue_bg.wasm.d.ts
  pptx/  (the same)
  xlsx/  (the same)
  fonts/  index.js  index.d.ts  node.js  node.d.ts  core.js  manifest.json  *.ttf  LICENSE-*  NOTICE-*
```

`exports` has four subpaths, `oxoffice/docx`, `oxoffice/pptx`, `oxoffice/xlsx`
and `oxoffice/fonts`, each with conditions `types`, `node` and `default`, and
the three `.wasm` files (`oxoffice/docx/glue_bg.wasm`, ...) and the font
manifest for a user who wants to fetch them by hand. There is no root export:
a user imports the formats they use, and only those `.wasm` files are fetched.
Each module is independent: Word, PowerPoint and Excel never share code at
runtime, as the dependency rule of `docs/ARCHITECTURE.md` says of the crates;
what they share is the font files, as data.

`glue.js` is what `wasm-bindgen` writes; `index.js` and `node.js` are four
files of `scripts/js_package/format/` that every format shares (they name
nothing of the format): the entry a user imports, which starts the module and
offers it to the font loader. The font entries are the files of
`scripts/js_package/fonts/`.

TypeScript types come from wasm-bindgen (`index.d.ts`), nothing is written by
hand. Where wasm-bindgen cannot say it (a `Vec<Vec<u8>>`, a value that is a
number, a text, a boolean or null) the binding names the type with
`unchecked_param_type` and `unchecked_return_type`.

### The wasm-bindgen target

`wasm-bindgen --target web`, one build of each module for every runtime. The
generated module (`glue.js`) exports an `init` function that loads the `.wasm`
from `new URL("glue_bg.wasm", import.meta.url)`, which browsers,
`<script type="module">` and bundlers (Vite was built with it for this spec:
it emits the `.wasm` as an asset and only for the formats imported) all
understand.

Node.js cannot `fetch` a `file:` URL, so the `node` export condition points
to `node.js`, six lines: it reads `glue_bg.wasm` next to it with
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

### The fonts

The 33 bundled font files (9.0 MiB, the same set as the native build) are the
files of the package's `fonts/` folder, listed in order in `fonts/manifest.json`
(`{ "fonts": [{ "family", "file", "bytes" }] }`), and the three modules are
built without them.

- **Rust.** `oxoffice-layout` has a `bundled-fonts` feature, on by default
  (the facades, the CLI and Python forward it in their defaults), that compiles
  the fonts in as before: a native build and its tests are unchanged. The one
  list of the fonts is the `bundled_font_files!` table of
  `bundled_fonts.rs`, which gives both the embedded data and the
  `BUNDLED_FONT_FILES` list a build without the feature is given its files by
  (a test checks the embedded bytes against the files, in order, and that every
  file is listed). Without the feature, `register_bundled_fonts(fonts)` gives
  the build `(family, bytes)` in that order, once, after parsing each face; it
  feeds `bundled_font_data()`, which feeds the one font database
  (`bundled_font_database()`) the embedded fonts feed, so a render with
  registered fonts is the render with embedded ones, the same face order and
  the same bytes. Before that, `FontManager::new_deterministic` refuses with a
  message that names `register_bundled_fonts`. The wasm bindings do not enable
  the feature (`cargo tree` shows it nowhere in their graph) and each exports
  `registerFonts(families, fonts)`. The one face that stays in the modules is
  Liberation Sans Regular (0.35 MiB), compiled into `oxoffice-pdf` for the
  fillable PDF forms it types with.
- **JavaScript.** `oxoffice/fonts` exports `loadFonts()`: it reads the manifest
  and the files once (a browser fetches them by URLs relative to the module,
  Node.js reads them from the disk; the `node` export condition picks which),
  keeps the bytes, and hands them to every format module that has started, or
  starts later (the format entry registers itself with the loader when `init`
  has run). Each module takes its own copy into its memory, so the fonts weigh
  what they did, once for each format in use, but are downloaded once.
- **A render needs the fonts, and says so.** The render calls of a module
  (`toPdf`, `pageCount`, `renderPage`, `renderAllPages`) throw an `Error`
  `the fonts are not loaded: call \`await loadFonts()\` from "oxoffice/fonts"
  before the first render` when `loadFonts()` has not finished. They cannot
  load the fonts themselves: a render is a synchronous call, a fetch is not.
  Opening, editing, reading, saving and the conversions that need no
  layout (Markdown, HTML, CSV, text) never need the fonts and never load them.
  An application that renders calls `await loadFonts()` once at start, or
  before its first render, and a demo can show a progress bar for it.
- The fonts keep their licences: `fonts/` carries the `LICENSE-*` and
  `NOTICE-*` files of the folder they come from.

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
from npm; the speed below is a native Linux Node.js 26 run). The fonts are the
files of `fonts/`, each gzipped on its own as a server sends it.

| | raw | gzip | budget raw / gzip | before (fonts in the module) |
| --- | --- | --- | --- | --- |
| `docx` module | 11.27 MiB | 5.34 MiB | 11.5 / 5.5 MiB | 20.03 / 9.96 MiB |
| `pptx` module | 7.98 MiB | 4.10 MiB | 8.2 / 4.3 MiB | 16.75 / 8.72 MiB |
| `xlsx` module | 7.18 MiB | 3.79 MiB | 7.4 / 4.0 MiB | 15.94 / 8.41 MiB |
| `fonts/` (shared, once) | 9.01 MiB | 4.62 MiB | 9.2 / 4.8 MiB | in each module |

The package tarball is 18.7 MB, 37 MB unpacked (it was 28.5 MB and 55 MB: the
fonts are in it once, not three times). A page that imports one format
downloads that module and, at its first render, the fonts: Word 20.3 MiB
raw and 10.0 MiB gzipped in all (the same as before), PowerPoint 17.0 and
8.7, Excel 16.2 and 8.4. What changed is what is shared and what is not
loaded: a page that edits and never renders downloads the module alone (Word
5.3 MiB gzipped, Excel 3.8), two formats share one copy of the fonts, and the
browser caches the fonts per version, apart from the modules. The workbook
module grew by 2.3 MiB of data between the two pull requests, with the
right-to-left render of the workbook that came into `main`; the cause was not
investigated here.

The budget is the ceiling of today, so that the build fails when a change
makes a module or the fonts bigger. What is left in a module is mostly code
(4.0 to 7.8 MiB, and 3.1 to 3.7 MiB of data), and the fonts are TrueType,
which barely compresses.

What is done when something is over its budget, in this order, each a pull
request of its own:

1. **Fonts subset.** Keep the Latin, Greek and Cyrillic ranges of the
   Office-compatible families; the Arabic, Devanagari and Thai faces (2.2
   MiB) load only for a document that needs them. The manifest can then name
   the files a script needs.
2. **Features off.** The Word module without HTML and Markdown (`pulldown-cmark`,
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
  past the end). It also checks the fonts: nothing reads a font file until
  `loadFonts()`, however a file is opened, edited and saved, and every render
  says it needs them; `loadFonts()` called three times reads the manifest and
  each font file once, for the three formats; and, given a native `oxoffice`
  executable (`--reference-cli`, from `cargo build -p oxoffice-cli`, which has
  the fonts embedded), the PDF of each format is byte for byte the PDF that
  executable makes with `--bundled-fonts-only` for the same file. A second
  script, `scripts/js_package_smoke_browser.mjs`, runs the browser entries
  (the default export condition) in Node.js with a `fetch` that serves the
  package, and counts the fetches. A real browser check is the demo's.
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
- Fonts split in their own npm package (only if npm publishing ever needs
  it), fonts fetched by script, diagnostics from a render, password-protected
  files, signatures, comparison, the CLI's other commands.
- A "What it does" row in the README: it comes with the demo and the release.

## Plan

Four pull requests, in this order (the first is merged).

1. **This one**: the spec; `oxoffice-xlsx-wasm`; the Word and PowerPoint
   bindings to the same surface (the PowerPoint `render` feature on by
   default: the package renders); the clock; the build script; the smoke
   test. Checked by the smoke test, `cargo check --target
   wasm32-unknown-unknown` of the three crates (CI, now with the new crate)
   and clippy in both profiles.
2. **The shared fonts**: the fonts leave the three modules and become the
   `oxoffice/fonts` asset (the `bundled-fonts` feature of `oxoffice-layout`,
   `register_bundled_fonts`, `loadFonts()`), the sizes and budgets above, and
   the smoke checks of the fonts. Checked by the layout tests with and without
   the feature, the native render tests, the wasm checks, and the smoke test
   against a native build.
3. **The demo page**: open or make a file in the browser, edit it, render it,
   download it, from the Pages build.
4. **The workflows**: build and deploy Pages per release, attach the tarball,
   run the smoke test in the release and, if cheap, in a browser.

## Links

- Issue [#826](https://github.com/oxoffice-dev/oxoffice/issues/826).
- [2026-11-20 CI and release from scratch](2026-11-20-ci-and-release.md),
  [2026-11-22 A short release](2026-11-22-a-short-release.md): the release the
  package joins.
- [2026-11-28 Workbooks: render to PDF and PNG](2026-11-28-xlsx-render.md): the
  workbook render the bindings call.
