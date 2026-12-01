// The checks of the packed JavaScript package, run by scripts/js_package_smoke.py in an empty project that has
// installed the tarball: for each format, make or open a small file, edit it, read it back, save it and open the
// saved bytes, and render it to a PDF and to page images. Plain Node.js, no test framework.

import assert from "node:assert/strict";

import initDocx, { WasmDocument } from "oxoffice/docx";
import initPptx, { WasmPresentation } from "oxoffice/pptx";
import initXlsx, { WasmWorkbook } from "oxoffice/xlsx";

const PNG = [0x89, 0x50, 0x4e, 0x47];
const isPdf = (bytes) => bytes instanceof Uint8Array && new TextDecoder().decode(bytes.slice(0, 5)) === "%PDF-";
const isZip = (bytes) => bytes[0] === 0x50 && bytes[1] === 0x4b;
const isPng = (bytes) => PNG.every((byte, at) => bytes[at] === byte);

function check(name, work) {
  work();
  console.log(`ok  ${name}`);
}

// Calling init is the same everywhere, and a second call is harmless.
await initDocx();
await initDocx();
await initPptx();
await initXlsx();

check("docx: make, edit, read, save, open, render", () => {
  const doc = new WasmDocument();
  doc.addHeading("Quarterly report", 1);
  doc.addParagraph("Revenue grew by {growth}.");
  assert.equal(doc.replacePlaceholder("{growth}", "12 %"), 1);
  doc.addTable(2, 2);
  doc.setTableCellText(0, 1, 1, "Region");
  assert.equal(doc.tableCount(), 1);
  assert.equal(doc.tableCellText(0, 1, 1), "Region");
  assert.match(doc.getText(), /Revenue grew by 12 %\./);

  const saved = doc.toBytes();
  assert.ok(isZip(saved), "a docx is a zip");
  const again = WasmDocument.fromBytes(saved);
  assert.match(again.getText(), /Quarterly report/);
  assert.equal(again.tableCellText(0, 1, 1), "Region");

  assert.ok(isPdf(again.toPdf()), "the PDF starts with %PDF");
  assert.ok(again.pageCount() >= 1);
  assert.ok(isPng(again.renderPage(0, 72)), "a page is a PNG");
  const pages = again.renderAllPages(72);
  assert.equal(pages.length, again.pageCount());
  assert.throws(() => again.renderPage(99, 72), (error) => error instanceof Error && /no page 99/.test(error.message));
  assert.throws(() => WasmDocument.fromBytes(new Uint8Array([1, 2, 3])), Error);
});

check("pptx: make, edit, read, save, open, render", () => {
  const deck = new WasmPresentation();
  assert.ok(deck.layoutCount() > 0);
  deck.addSlide(deck.layoutCount() - 1);
  deck.addTextBox(0, "Hello {name}", 1, 1, 6, 1);
  assert.equal(deck.replaceText("{name}", "oxoffice"), 1);
  assert.equal(deck.slideCount(), 1);
  assert.match(deck.slideText(0), /Hello oxoffice/);

  const saved = deck.toBytes();
  assert.ok(isZip(saved), "a pptx is a zip");
  const again = WasmPresentation.fromBytes(saved);
  assert.match(again.getText(), /Hello oxoffice/);

  assert.ok(isPdf(again.toPdf()), "the PDF starts with %PDF");
  const slides = again.renderAllPages(72);
  assert.equal(slides.length, 1);
  assert.ok(isPng(slides[0]), "a slide is a PNG");
  assert.ok(isPng(again.renderPage(0, 72)));
  assert.throws(() => again.addTextBox(5, "x", 0, 0, 1, 1), (error) => error instanceof Error && /no slide 5/.test(error.message));
});

check("xlsx: make, edit, calculate, read, save, open, render", () => {
  const book = new WasmWorkbook();
  assert.deepEqual(book.sheetNames(), ["Sheet1"]);
  book.setValue("Sheet1", "A1", 40);
  book.setValue("Sheet1", "A2", 2);
  book.setValue("Sheet1", "B1", "total");
  book.setFormula("Sheet1", "A3", "SUM(A1:A2)");
  book.setFormula("Sheet1", "C1", "TODAY()");
  book.recalculate();
  assert.equal(book.getValue("Sheet1", "A3"), 42);
  assert.equal(book.getFormula("Sheet1", "A3"), "SUM(A1:A2)");
  assert.equal(book.getValue("Sheet1", "B1"), "total");
  assert.equal(book.getValue("Sheet1", "D9"), null);
  // The page's clock reaches the calculation: a browser's WebAssembly has none of its own.
  assert.ok(book.getValue("Sheet1", "C1") > 46000, "TODAY() is a date serial of this decade");
  assert.equal(book.usedRange("Sheet1"), "A1:C3");

  const saved = book.toBytes();
  assert.ok(isZip(saved), "an xlsx is a zip");
  const again = WasmWorkbook.fromBytes(saved);
  assert.equal(again.getValue("Sheet1", "A3"), 42);
  assert.match(again.toCsv("Sheet1"), /^40,total,/);

  assert.ok(isPdf(again.toPdf()), "the PDF starts with %PDF");
  const pages = again.renderAllPages(72);
  assert.equal(pages.length, again.pageCount());
  assert.ok(isPng(pages[0]), "a page is a PNG");
  assert.throws(() => again.setFormula("Sheet1", "E1", "SUM("), Error);
  assert.throws(() => again.getValue("Nope", "A1"), (error) => error instanceof Error && /no sheet/.test(error.message));
});

console.log("the packed package works in Node.js", process.version);
