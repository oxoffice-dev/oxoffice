# oxoffice

Word, PowerPoint and Excel files in the browser and in Node.js, from WebAssembly built from the Rust library: open
or make a file, edit it, read it, render it to PDF or to one image per page, and save it. Nothing leaves the machine.

oxoffice is not published to npm. Each release attaches this package as a file; install it by its URL:

```sh
npm install https://github.com/oxoffice-dev/oxoffice/releases/download/v@VERSION@/oxoffice-@VERSION@.tgz
```

(`pnpm add`, `yarn add` and `bun add` take the same URL.)

Each format is its own module, loaded when you import it: `oxoffice/docx`, `oxoffice/pptx` and `oxoffice/xlsx`.
Import only the ones you use, and only their `.wasm` file is fetched. Every module exports an `init` function (the
default export), and a class: `WasmDocument`, `WasmPresentation` or `WasmWorkbook`. Call `await init()` once before
the first use; in Node.js it does nothing, the module is ready when imported. Every call can throw an `Error` whose
message says what the file or the call got wrong.

## Fonts

Rendering uses the fonts bundled in the package, never the system's: the same file gives the same PDF and images
on every machine, and a character no bundled font has (most Chinese, Japanese and Korean text) is drawn as an empty
box. The fonts are not in the `.wasm` modules: they are files of the package (`oxoffice/fonts`, about 9 MiB, 4.6 MiB
gzipped), shared by the three formats and loaded once. A render needs them, so call `await loadFonts()` before the
first one; opening, editing, reading and saving never need them and never load them.

```js
import { loadFonts } from "oxoffice/fonts";

await loadFonts(); // fetched next to the module in a browser, read from the disk in Node.js; once
```

A render before that throws an `Error` that says so (`the fonts are not loaded`).

## Word

```js
import init, { WasmDocument } from "oxoffice/docx";
import { loadFonts } from "oxoffice/fonts";

await init();
const doc = new WasmDocument(); // or WasmDocument.fromBytes(bytes)
doc.addHeading("Quarterly report", 1);
doc.addParagraph("Revenue grew by {growth}.");
doc.replacePlaceholder("{growth}", "12 %");
doc.addTable(2, 2);
doc.setTableCellText(0, 0, 0, "Region");

doc.getText(); // the text of the document
const docx = doc.toBytes();

await loadFonts(); // before the first render
const pdf = doc.toPdf(); // Uint8Array
const png = doc.renderPage(0, 150); // page 0 as a PNG, 150 dpi
```

## PowerPoint

```js
import init, { WasmPresentation } from "oxoffice/pptx";
import { loadFonts } from "oxoffice/fonts";

await init();
const deck = new WasmPresentation(); // or WasmPresentation.fromBytes(bytes)
deck.addSlide(6); // from the layout at index 6 (see layoutCount, layoutName)
deck.addTextBox(0, "Hello", 1, 1, 6, 1); // slide, text, left, top, width, height in inches

deck.slideText(0);
const pptx = deck.toBytes();

await loadFonts();
const pdf = deck.toPdf();
const pngs = deck.renderAllPages(96); // an array of Uint8Array, one per slide
```

## Excel

```js
import init, { WasmWorkbook } from "oxoffice/xlsx";
import { loadFonts } from "oxoffice/fonts";

await init();
const book = new WasmWorkbook(); // or WasmWorkbook.fromBytes(bytes)
book.setValue("Sheet1", "A1", 40);
book.setValue("Sheet1", "A2", 2);
book.setFormula("Sheet1", "A3", "SUM(A1:A2)");
book.recalculate();

book.getValue("Sheet1", "A3"); // 42
book.calculation(); // "automatic"; a file saved manual opens "manual": setValue then waits for recalculate()
book.setCalculation("automatic"); // saved with the file; calculates what manual edits left
const xlsx = book.toBytes();

await loadFonts();
const pdf = book.toPdf();
const pngs = book.renderAllPages(96);
```

## Review, charts and the render view

Word, PowerPoint and Excel have calls beyond editing a text. They are as thin as the others: an error is an `Error`
with the library's message, the lists are bounded, and nothing reads a clock (a date is an argument, as an RFC 3339
text such as `new Date().toISOString()`).

```js
// Word: compare, comment, accept, reject.
const edited = WasmDocument.fromBytes(doc.toBytes()); // a copy to change
edited.replacePlaceholder("10 euros", "12 euros");
doc.compare(edited, "Reviewer", new Date().toISOString()); // the differences, word by word, as tracked changes
doc.revisions(); // [{ id, author, kind: "insertion", text }, ...]; kind is a name the command line and Python use too:
                 // insertion, deletion, move_from, move_to, run_property_change... cell_deletion
doc.addComment("12 euros", "Is this agreed?", "Alex", new Date().toISOString()); // on the first occurrence of the text
doc.comments(); // [{ id, author, text, anchor }, ...], anchor is the text the comment sits on
doc.acceptAll(); // or doc.rejectAll(); both give the number of changes settled

// Word: the data of the charts of the document (`charts()` lists them in order), formatting kept.
doc.charts(); // [{ categories, series: [{ name, values }] }, ...]
doc.replaceChartData(0, ["Q1", "Q2"], ["Sales"], [[1, 2]]); // chart, categories, series names, values[series][category]

// PowerPoint: a chart on a slide, its data, the order of the slides, a hidden slide.
deck.addChart(0, "bar", ["Q1", "Q2"], ["Sales"], [[1, 2]], 1, 1.5, 6, 4); // slide, kind, data, left, top, width, height (inches)
deck.replaceChartData(0, ["Q1", "Q2", "Q3"], ["Sales"], [[1, 2, 3]]); // the first chart of slide 0
deck.moveSlide(3, 1);
deck.setSlideHidden(1, true); // deck.slideHidden(1) reads it

// Excel: a dynamic array formula that spills over its cells (SORT, FILTER, UNIQUE, GROUPBY).
book.setSpillFormula("Sheet1", "C1", "SORT(A1:A10)");
book.recalculate();
```

**What a render draws.** The render calls of a Word document (`toPdf`, `pageCount`, `renderPage`, `renderAllPages`)
show the document as if every tracked change were accepted, as every other surface of the library does. To draw the
changes, ask for the tracked view: `doc.setRevisionView("tracked")` (back with `"accepted"`; `doc.revisionView()` reads
it), and choose how they look with `doc.setRevisionStyle("plain")` (insertions underlined, deletions struck through, in
the colour of the text, the default) or `"legal"` (insertions blue and double underlined, deletions red and struck
through, a change bar in each one's colour). The tracked view lays the document out again for each render call, where
the accepted view is cached: on a long document, draw the pages you need. Comments are not drawn; `comments()` lists
them.

## In a browser

A bundler such as Vite finds the `.wasm` files and the fonts by URLs the modules build from their own; with Vite,
leave the package out of dependency pre-bundling (`optimizeDeps: { exclude: ["oxoffice"] }`). From a page with no
bundler, unpack the tarball (`tar -xzf oxoffice-@VERSION@.tgz`) and serve its `package` folder with your page: the
modules import from there with a plain `import("./oxoffice/docx/index.js")`, and the fonts are fetched from the same
place as the `fonts/index.js` module. The release URL itself cannot be imported by a page, release assets send no CORS
headers. The [demo page](https://oxoffice-dev.github.io/oxoffice/) is built that way: its
[source](https://github.com/oxoffice-dev/oxoffice/tree/main/site) is a small example of a page with no bundler.

Licence: MIT. See LICENSE and NOTICE; the fonts keep their own licences, in `fonts/`.
