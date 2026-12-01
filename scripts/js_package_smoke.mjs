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

// A resolution the images cannot be made at is refused with one message, the same in the three formats, never an
// abort of the module (a trap is a RuntimeError, not an Error with this message).
const DPI_REFUSAL = /from above 0 to 600/;
const refusesDpi = (call) => {
  for (const dpi of [0, -5, NaN, Infinity, 601, 3000]) {
    assert.throws(
      () => call(dpi),
      (error) => error instanceof Error && !(error instanceof WebAssembly.RuntimeError) && DPI_REFUSAL.test(error.message),
      `dpi ${dpi}`,
    );
  }
};

check("a resolution the images cannot be made at is refused in every format", () => {
  const doc = new WasmDocument();
  doc.addParagraph("one page");
  refusesDpi((dpi) => doc.renderPage(0, dpi));
  refusesDpi((dpi) => doc.renderAllPages(dpi));

  const deck = new WasmPresentation();
  deck.addSlide(deck.layoutCount() - 1);
  refusesDpi((dpi) => deck.renderPage(0, dpi));
  refusesDpi((dpi) => deck.renderAllPages(dpi));

  const book = new WasmWorkbook();
  book.setValue("Sheet1", "A1", 1);
  refusesDpi((dpi) => book.renderPage(0, dpi));
  refusesDpi((dpi) => book.renderAllPages(dpi));

  // The module is still usable after each refusal, and 600 is the top of the range.
  assert.ok(isPng(doc.renderPage(0, 600)));
});

// An `Error` that says what was asked wrong, never the trap of the module (a `RuntimeError`, which is an `Error` too).
const refusal = (pattern) => (error) =>
  error instanceof Error && !(error instanceof WebAssembly.RuntimeError) && pattern.test(error.message);

check("sizes that would exhaust memory are refused", () => {
  const doc = new WasmDocument();
  assert.throws(() => doc.addTable(100000, 100000), refusal(/at most 100000 cells, not 100000 by 100000/));
  assert.throws(() => doc.addTable(0, 3), refusal(/at least one row and one column/));
  const deck = new WasmPresentation();
  deck.addSlide(deck.layoutCount() - 1);
  for (const [bad, shown] of [[NaN, "NaN"], [Infinity, "Infinity"], [1e30, "1000000000000000000000000000000"], [-1e30, "-1000000000000000000000000000000"]]) {
    assert.throws(() => deck.addTextBox(0, "x", bad, 1, 1, 1), refusal(new RegExp(`left of a text box is a number of inches.*not ${shown}$`)));
    assert.throws(() => deck.addTextBox(0, "x", 1, 1, bad, 1), refusal(new RegExp(`width of a text box is a number of inches.*not ${shown}$`)));
  }
  assert.throws(() => deck.addTextBox(0, "x", 1, 1, -2, 1), refusal(/not negative, not -2 and 1/));
  assert.throws(() => doc.renderPage(0, Infinity), refusal(/not Infinity$/));
});

// A Word file with one page of 22 inches by 22 inches (the largest Word draws), built by hand: a zip of stored
// parts. At 600 dpi its image would be about 700 MB, which the module must refuse by name, not try to allocate.
function storedZip(parts) {
  const crcTable = Array.from({ length: 256 }, (_, n) => {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    return c >>> 0;
  });
  const crc = (bytes) => {
    let c = 0xffffffff;
    for (const byte of bytes) c = crcTable[(c ^ byte) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const locals = [];
  const centrals = [];
  let offset = 0;
  for (const [name, text] of Object.entries(parts)) {
    const nameBytes = Buffer.from(name);
    const data = Buffer.from(text);
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt32LE(crc(data), 14);
    local.writeUInt32LE(data.length, 18);
    local.writeUInt32LE(data.length, 22);
    local.writeUInt16LE(nameBytes.length, 26);
    const central = Buffer.alloc(46);
    central.writeUInt32LE(0x02014b50, 0);
    central.writeUInt16LE(20, 4);
    central.writeUInt16LE(20, 6);
    local.copy(central, 16, 14, 26);
    central.writeUInt16LE(nameBytes.length, 28);
    central.writeUInt32LE(offset, 42);
    locals.push(local, nameBytes, data);
    centrals.push(central, nameBytes);
    offset += local.length + nameBytes.length + data.length;
  }
  const directory = Buffer.concat(centrals);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(Object.keys(parts).length, 8);
  end.writeUInt16LE(Object.keys(parts).length, 10);
  end.writeUInt32LE(directory.length, 12);
  end.writeUInt32LE(offset, 16);
  return new Uint8Array(Buffer.concat([...locals, directory, end]));
}

const W = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"';
const hugePage = storedZip({
  "[Content_Types].xml":
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>',
  "_rels/.rels":
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>',
  "word/document.xml": `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document ${W}><w:body><w:p><w:r><w:t>A large page</w:t></w:r></w:p><w:sectPr><w:pgSz w:w="31680" w:h="31680"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr></w:body></w:document>`,
});

check("an image too large for the memory is refused at a resolution that is accepted", () => {
  const doc = WasmDocument.fromBytes(hugePage);
  assert.match(doc.getText(), /A large page/);
  assert.throws(() => doc.renderPage(0, 600), refusal(/page 1 is too large to draw at 600 dots per inch.*lower the resolution/));
  assert.throws(() => doc.renderAllPages(600), refusal(/page 1 is too large to draw at 600 dots per inch/));
  // The same page at a lower resolution is drawn, and the module is still usable.
  assert.ok(isPng(doc.renderPage(0, 72)));
});

check("a long document is drawn at a resolution that suits a screen, page after page", () => {
  const doc = new WasmDocument();
  for (let i = 0; i < 400; i++) doc.addParagraph("Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt. ".repeat(6));
  assert.ok(doc.pageCount() > 40, `${doc.pageCount()} pages`);
  assert.equal(doc.renderAllPages(150).length, doc.pageCount());

  const deck = new WasmPresentation();
  for (let i = 0; i < 40; i++) deck.addSlide(deck.layoutCount() - 1);
  assert.equal(deck.renderAllPages(150).length, 40);

  const book = new WasmWorkbook();
  for (let row = 1; row <= 3000; row++) book.setValue("Sheet1", `A${row}`, row);
  assert.ok(book.pageCount() > 40, `${book.pageCount()} pages`);
  assert.equal(book.renderAllPages(150).length, book.pageCount());
});

console.log("the packed package works in Node.js", process.version);
