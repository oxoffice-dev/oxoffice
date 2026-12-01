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
const xlsx = book.toBytes();

await loadFonts();
const pdf = book.toPdf();
const pngs = book.renderAllPages(96);
```

## In a browser

A bundler such as Vite finds the `.wasm` files and the fonts by URLs the modules build from their own; with Vite,
leave the package out of dependency pre-bundling (`optimizeDeps: { exclude: ["oxoffice"] }`). From a page with no
bundler, unpack the tarball (`tar -xzf oxoffice-@VERSION@.tgz`) and serve its `package` folder with your page: the
modules import from there with a plain `import("./oxoffice/docx/index.js")`, and the fonts are fetched from the same
place as the `fonts/index.js` module. The release URL itself cannot be imported by a page, release assets send no CORS
headers. The [demo page](https://oxoffice-dev.github.io/oxoffice/) is built that way: its
[source](https://github.com/oxoffice-dev/oxoffice/tree/main/site) is a small example of a page with no bundler.

Licence: MIT. See LICENSE and NOTICE; the fonts keep their own licences, in `fonts/`.
