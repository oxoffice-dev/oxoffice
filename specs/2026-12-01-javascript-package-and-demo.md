---
date: 2026-12-01
status: shipped
scope: js
---

# A JavaScript package at every release, and a web demo

## Context

Issue [#826](https://github.com/oxoffice-dev/oxoffice/issues/826) asks for the
library in a browser and in Node.js. The maintainer's scope of 2026-12-01: each
release attaches one npm package as a tarball (`npm pack`), installed by URL;
release asset URLs send no CORS headers, so a page cannot import them, and
GitHub Pages hosts the demo only (see "How a release ships it"); no npm publish for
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
Rollup alone, Deno, Bun. The smoke test runs Node.js only (the demo
page, `scripts/js_demo_check.py`, is the browser test).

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
| `docx` module | 13.43 MiB | 6.16 MiB | 13.7 / 6.3 MiB | 20.03 / 9.96 MiB |
| `pptx` module | 8.25 MiB | 4.20 MiB | 8.4 / 4.3 MiB | 16.75 / 8.72 MiB |
| `xlsx` module | 7.18 MiB | 3.79 MiB | 7.4 / 4.0 MiB | 15.94 / 8.41 MiB |
| `fonts/` (shared, once) | 9.01 MiB | 4.62 MiB | 9.2 / 4.8 MiB | in each module |

The Word module is 2.2 MiB larger than it was in the first pull request: the review
calls of the demo (the comparison engine, comments, charts) are compiled into it;
PowerPoint grew by 0.3 MiB (chart authoring and replacement). The budgets follow.
The package tarball is about 19 MB, 40 MB unpacked (it was 28.5 MB and 55 MB: the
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

### How a release ships it

- `scripts/build_js_package.py` is what the release workflow runs: it builds
  the three modules, writes the package and `npm pack` writes
  `oxoffice-<version>.tgz`. It needs `wasm-bindgen` of the version in
  `Cargo.lock` and `wasm-opt`; neither is a dependency of the repository. The
  workflows install them with the composite action
  `.github/actions/js-tools`: a prebuilt `wasm-bindgen` of the version found
  in `Cargo.lock` (so a bump of the crate needs no edit of the workflow) and
  binaryen 132 from its GitHub release, checked against its published
  SHA-256, the version the size budgets were measured with.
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
  package, and counts the fetches.
- The **release asset is the distribution**: the `js` job of `release.yml`
  builds the package once, runs the smoke test against the Linux CLI the same
  run built (the reference PDFs), runs the demo check (below), and uploads
  `oxoffice-<version>.tgz`; the `release` job attaches it with the other assets,
  so it is in `SHA256SUMS` and covered by the build provenance.
  `npm install https://github.com/oxoffice-dev/oxoffice/releases/download/v<version>/oxoffice-<version>.tgz`
  works with npm, pnpm, yarn and bun.
- **GitHub Pages hosts the demo only.** The first design of this spec served
  the package itself on Pages, a folder per version and a `latest/`, so that
  a page could `import` it from a URL. It was dropped (maintainer's decision,
  2026-12-01): a versioned copy of 37 MB per release is a second distribution
  channel to keep, to trim and to explain, next to the one that exists; a page
  that wants the package serves it with the page, as the demo does; and a
  direct import from a URL waits for an npm publish, when jsDelivr and unpkg
  serve the package from npm with the right headers and nothing on our side.
  The site is the page of `site/` with the package of the release unpacked
  under `oxoffice-<id>/`, an internal path of the demo that the documentation does
  not offer as an import URL. `scripts/js_site.py` assembles it (the same
  command for a local preview and for the deployment), 36 MiB, far under the
  1 GiB Pages allows. Each deployment replaces the whole site.
- **Deployment** is `.github/workflows/pages.yml`, with the Pages source set
  to "GitHub Actions" (no `gh-pages` branch): it takes the tarball of a
  release (`gh release download`, checked against the release's `SHA256SUMS`;
  only the tag of an existing release is accepted, logged with the commit the
  page files come from), makes the samples with the release's Linux wheel,
  assembles the site, runs the browser check on it and only then deploys it
  (`configure-pages`, `upload-pages-artifact`, `deploy-pages`, pinned by SHA).
  Two jobs, so that nothing that installs tools holds a write token: `build`
  has read-only permissions (the tarball, the wheel, Playwright from a locked
  `package-lock.json`, Chrome) and uploads the site as the Pages artifact;
  `deploy` only deploys it, with `pages: write` and `id-token: write`, in the
  environment `github-pages`. The release workflow calls it after
  the GitHub release is published, with the tag's page files and the release's
  tarball; a `workflow_dispatch` redeploys the demo without a new release, from
  the latest release's tarball (or the `tag` input) and the page files of the
  ref it runs on, so a fix of the page ships on its own and the browser
  check refuses a page that does not work with the package it is given. A
  release made before this one has no tarball and cannot be deployed.
- **Pages serves `.wasm`** as `application/wasm` with
  `access-control-allow-origin: *` (checked on a Pages site that hosts a
  `.wasm`); the demo fetches the module itself to count the bytes and starts
  it from them, so it does not depend on that, and `init` falls back to the
  bytes anyway.

### The demo page

oxoffice is not a live editor: it is a library that programs and AI agents call.
The page shows that, in the order a visitor needs it. `site/`: one page, plain
ES modules, no framework and no build step, nothing from another origin.

1. **A choice of file, and nothing else.** Two or three samples for each format,
   made by the library (`scripts/js_demo_samples.py`, with the Python package,
   run by `scripts/js_site.py`: none is committed), or a file of your own,
   dropped or picked, which is read in the browser and goes nowhere (the page
   says so). Word: a quarterly report (table, bullets, a chart, a header and a
   footer), a service agreement with `{{fields}}`, a contract that already holds
   tracked changes and comments. PowerPoint: a launch deck and a quarter review,
   with charts, a table and bullets. Excel: a budget (two sheets, formulas,
   colours, data bars), a sales sheet to summarise, and an Arabic sheet that
   reads from the right.
2. **The document, big.** A preview of its pages, slides or sheets (the first
   twelve, 110 dpi), with a pager, thumbnails and a PDF view, drawn as soon as
   the file is open and drawn again after every call. One compact indicator
   in the preview shows the work: the byte count of the module and of the fonts
   (streamed by the page, with a total and a percentage), then the drawing.
3. **What the library knows about it**, beside it: pages, words, headings,
   charts and the title and author for Word, with the tracked changes (author,
   kind, text) and the comments (author, text, the text they sit on); the slide
   titles and the hidden slides for PowerPoint; the sheets with their used
   range and some formulas with what they calculated for Excel. An export (Markdown, HTML,
   CSV) shows in a second tab of the same panel.
4. **The calls**, each a card with its arguments as labelled fields, the code,
   a "Copy code" button and a Run button. Word: fill a template, change the
   chart's data, export to Markdown or HTML; and, as review, compare with an
   edited version (the redline is drawn in the preview), add a comment, accept
   or reject every change. PowerPoint: build a slide from data (title, points
   and a chart), change the chart's data, reorder and hide slides. Excel:
   change an input and watch every formula follow, dynamic array formulas
   (`GROUPBY`, `FILTER`, `SORT`) spilling over their cells, a line added to a
   right-to-left sheet; and a CSV export.

**The code is what runs.** A card's code is generated from its fields, shown,
and executed as it is shown (a function made from its text, which the content
security policy allows with `'unsafe-eval'`; `connect-src 'self' blob:` is what
keeps anything it could do inside the site). A `result` it declares is what the
page reports. The copy button gives the same code inside a script that imports
the package, opens the file and saves it. Nothing is editable by hand: no
`contenteditable`, no cursor in the preview, the fields are the arguments of a
call. Text that comes from a document (a title, a comment, a file name) is
written with `textContent` or escaped, and a check feeds it HTML.

**The review calls need three bindings that the first plan did not have**:
`compare(edited, author, timestamp)` (word by word), `revisions()`,
`acceptAll()`, `rejectAll()`, `comments()` and `addComment(anchor, text, author,
timestamp)` on the Word document, `charts()` and `replaceChartData(...)` for its
charts; `addChart`, `replaceChartData`, `moveSlide`, `setSlideHidden` and
`slideHidden` on the presentation; `setSpillFormula` on the workbook. They are as
thin as the others: the facade's message on an error, bounds on the lists, no
clock (the page gives the date). The render calls of Word keep the library's own
defaults, as the Rust, command line and Python renders have them: the accepted
view (a tracked view lays the document out again for every call and bypasses the
layout cache: ten `renderPage` calls of a 43-page document take 0.4 s accepted
and 6.2 s tracked). `setRevisionView("accepted" | "tracked")` and
`setRevisionStyle("plain" | "legal")` choose, and the demo opts in to the tracked
view with the legal style (insertions blue and double underlined, deletions red
and struck through, a change bar). A revision's `kind` is the name the other
surfaces use (`RevisionKind::name()`: `insertion`, `move_from`...). Comments are not
drawn by the render: the info panel lists them with the text they sit on. The
chart data checks of Word and PowerPoint are one function, in the small crate
`oxoffice-wasm-support`.
Comments of PowerPoint and Excel are not exposed: a deck needs an author record
before a comment, a workbook has notes and threads, and the cost was not small;
the facades have them. The review calls add 2.2 MiB to the Word module (the
comparison engine), see the size budget.

**Downloads and work are shown.** The `.wasm` and the font files are streamed
and the bytes given to `init({ module_or_path })` and to the font loader
(`loadFontsWith` of `fonts/core.js`, the module `oxoffice/fonts` is built on, so
no change of the package was needed). The total is the `Content-Length` when
the response is not compressed, else the size `scripts/js_site.py` records in
`sizes.json` (GitHub Pages compresses, and its `Content-Length` counts the
compressed bytes). Every action disables the controls, shows a spinner on the
control and by the status, and waits two animation frames before the
synchronous call of the library, so the spinner is on the screen; no worker (the
document would have to live in it, and the calls of the samples take
milliseconds). A module that fails to load says which step failed (the code, the
download, the start) with the browser's own words, on a line that is always in view.
The footer shows the version and the commit (`build.json`).

**Light and dark.** The colours are custom properties on `:root`; the dark ones
apply under `prefers-color-scheme: dark` unless the visitor chose Light with the
switch of the header (System, Light, Dark: `data-theme` on `<html>`, remembered
in localStorage when the browser allows it, and applied before the first paint by
`theme.js`, a small blocking script loaded first, because the content security
policy forbids an inline one). The pages and slides stay white as the library
renders them, on a darker surround; the check runs the flow under a dark system
and with Light chosen, and asserts that a token switched and that the text keeps a
contrast of 4.5 (WCAG AA).

**A build never mixes with an older one.** A browser had kept the glue file of an
earlier build while the server, answering "not modified" by date (npm pack dates
every file 1985-10-26), kept it there, and the new `.wasm` ran under it: a failed
start, silently. Now every build has an id (a hash of everything it is made of),
the package is the folder `oxoffice-<id>/`, the page's modules, its stylesheet and
the files beside it are requested with `?v=<id>`, and each file's time is the
time of the build, so a new deploy asks for URLs no earlier build used. A page
older than the site (a browser that kept `index.html`) asks `build.json` without
the cache, says that it is out of date and offers a reload; the files it asks for
may be gone from the site (Pages replaces it whole), which it reports as a failed
download, never as silence. The browser check serves the site, rebuilds it from a
package whose glue and `.wasm` changed, and serves it under a server that answers
"not modified" to everything, in the same browser.

`scripts/js_demo_check.py` (with `js_demo_check.mjs`) is the check, in a real
browser (Playwright, locked by `scripts/js_demo_check/package-lock.json`). It
loads every sample, runs every card and, after each, that the preview was drawn
again and the info followed; opens the pager, the thumbnails and the PDF view;
downloads the file and the PDF (they start with `PK` and `%PDF`) and opens the
saved file again; and checks the copied script. It fails on a console error, an
uncaught error, a failed request or a request that leaves the site, and checks:
that each module's bar and the fonts' bar rise to 100 % without going back or
over (its server is slow, and compresses the Word module as Pages does); that
every action showed its busy state and cleared it; that HTML in a comment or in
a file name is shown as text; that the page's policy refuses a request to
another origin; that a module that does not load gives a clear message; and that
a 390 px screen does not scroll sideways in any tab. A pull request runs it,
with the package build and the smoke test, when its change can break the
package (the crates the bindings are built from, the lock file, the toolchain,
the scripts, the page, the workflows that build and deploy it); every push to
`main` and the release run it.

### Not in scope

- `npm publish`. Publishing the same tarball later is one command, only if
  people ask.
- A JavaScript API beyond the bindings, TypeScript source, a CommonJS entry.
- Fonts split in their own npm package (only if npm publishing ever needs
  it), fonts fetched by script, diagnostics from a render, password-protected
  files, signatures, comparison, the CLI's other commands.
- A "What it does" row in the README: the README has a JavaScript section and
  an install row instead.

## Plan

Three pull requests, in this order (all merged).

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
3. **The demo page and the workflows** (the last two pull requests of the
   first plan, made as one): the page, the browser check, the release job
   that attaches the tarball and runs the smoke test and the check, the Pages
   deployment, the path-filtered job of the pull request CI, the README.

## Outcome

Shipped in four pull requests: the package, the shared fonts, then the demo
page with the workflows.

- `oxoffice-<version>.tgz` is attached to every release, and installed by its
  URL it gives `oxoffice/docx`, `oxoffice/pptx`, `oxoffice/xlsx` and
  `oxoffice/fonts`; the release runs the smoke test against the CLI of the same
  run before it attaches it.
- The demo is at <https://oxoffice-dev.github.io/oxoffice/>, deployed after
  every release and redeployable on its own; Pages hosts nothing else, and the
  package is not importable from a URL until it is published to npm.
- The package of this commit measured (binaryen 132): `docx` 13.43 MiB, `pptx`
  8.25, `xlsx` 7.18, fonts 9.01, all inside their budgets; the site is 38 MiB.
- Not done, as the spec said: `npm publish`, a bundler other than Vite
  (tried), Deno and Bun, a worker for the heavy calls (the demo's renders
  hold the page's thread for the length of the call, and show at most twelve
  images), a hosted copy of earlier versions of the demo.

## Links

- Issue [#826](https://github.com/oxoffice-dev/oxoffice/issues/826).
- [2026-11-20 CI and release from scratch](2026-11-20-ci-and-release.md),
  [2026-11-22 A short release](2026-11-22-a-short-release.md): the release the
  package joins.
- [2026-11-28 Workbooks: render to PDF and PNG](2026-11-28-xlsx-render.md): the
  workbook render the bindings call.
