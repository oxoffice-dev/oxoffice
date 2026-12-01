// The checks of the packed JavaScript package, run by scripts/js_package_smoke.py in an empty project that has
// installed the tarball: for each format, make or open a small file, edit it, read it back, save it and open the
// saved bytes, and render it to a PDF and to page images. Plain Node.js, no test framework.

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import fsPromises from "node:fs/promises";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";

import initDocx, { WasmDocument } from "oxoffice/docx";
import { loadFonts } from "oxoffice/fonts";
import initPptx, { WasmPresentation } from "oxoffice/pptx";
import initXlsx, { WasmWorkbook } from "oxoffice/xlsx";

// What the font loader reads: the manifest and the font files, from the package's fonts/ folder.
const fontReads = [];
const readFile = fsPromises.readFile;
fsPromises.readFile = (file, ...rest) => {
  if (String(file).includes("/fonts/")) fontReads.push(String(file));
  return readFile.call(fsPromises, file, ...rest);
};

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

// The fonts are not in the modules: they load when asked, and only a render needs them.
check("a file is opened, edited, read and saved without fonts, and a render says that it needs them", () => {
  const needFonts = (error) =>
    error instanceof Error && !(error instanceof WebAssembly.RuntimeError) && /the fonts are not loaded: call `await loadFonts\(\)`/.test(error.message);

  const doc = new WasmDocument();
  doc.addParagraph("No fonts needed");
  doc.addTable(1, 1);
  assert.match(doc.getText(), /No fonts needed/);
  assert.match(doc.toMarkdown(), /No fonts needed/);
  assert.match(doc.toHtml(), /No fonts needed/);
  assert.ok(WasmDocument.fromBytes(doc.toBytes()).paragraphCount() >= 1);
  assert.throws(() => doc.toPdf(), needFonts);
  assert.throws(() => doc.pageCount(), needFonts);
  assert.throws(() => doc.renderPage(0, 72), needFonts);
  assert.throws(() => doc.renderAllPages(72), needFonts);
  // A resolution that cannot be used is the first thing said, in every format, before the fonts are asked for.
  const badDpi = (error) => error instanceof Error && /from above 0 to 600/.test(error.message);
  assert.throws(() => doc.renderPage(0, 0), badDpi);
  assert.throws(() => doc.renderAllPages(-1), badDpi);

  const deck = new WasmPresentation();
  deck.addSlide(deck.layoutCount() - 1);
  deck.addTextBox(0, "No fonts needed", 1, 1, 6, 1);
  assert.match(WasmPresentation.fromBytes(deck.toBytes()).getText(), /No fonts needed/);
  assert.throws(() => deck.toPdf(), needFonts);
  assert.throws(() => deck.renderPage(0, 72), needFonts);
  assert.throws(() => deck.renderAllPages(72), needFonts);
  assert.throws(() => deck.renderPage(0, 0), badDpi);
  assert.throws(() => deck.renderAllPages(-1), badDpi);

  const book = new WasmWorkbook();
  book.setValue("Sheet1", "A1", 1);
  book.setFormula("Sheet1", "A2", "A1+1");
  book.recalculate();
  assert.equal(WasmWorkbook.fromBytes(book.toBytes()).getValue("Sheet1", "A2"), 2);
  assert.match(book.toCsv("Sheet1"), /^1/);
  assert.throws(() => book.toPdf(), needFonts);
  assert.throws(() => book.pageCount(), needFonts);
  assert.throws(() => book.renderPage(0, 72), needFonts);
  assert.throws(() => book.renderAllPages(72), needFonts);
  assert.throws(() => book.renderPage(0, 0), badDpi);
  assert.throws(() => book.renderAllPages(-1), badDpi);

  assert.deepEqual(fontReads, [], "nothing read a font file");
});

// The first call loads the fonts, once: the manifest and every font file, for the three formats.
await Promise.all([loadFonts(), loadFonts()]);
await loadFonts();
check("the fonts are read once, for the three formats", () => {
  const manifest = JSON.parse(readFileSync(new URL(import.meta.resolve("oxoffice/fonts/manifest.json")), "utf8"));
  // The font set and its order are the native table's (the packer checks the files; this is the manifest the loader read).
  const expected = JSON.parse(readFileSync(process.env.OXOFFICE_EXPECTED_FONTS, "utf8")).fonts;
  assert.ok(expected.length > 20, `${expected.length} fonts`);
  assert.deepEqual(
    manifest.fonts.map(({ family, file }) => ({ family, file })),
    expected,
  );
  assert.equal(fontReads.length, 1 + manifest.fonts.length);
  assert.equal(new Set(fontReads).size, fontReads.length, "no file twice");
});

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
/** A Word file of `body` (paragraphs) on a page of `pageTwips` by `pageTwips`, made by hand. */
function wordFile(body, pageTwips = 11906) {
  return storedZip({
    "[Content_Types].xml":
      '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>',
    "_rels/.rels":
      '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>',
    "word/document.xml": `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document ${W}><w:body>${body}<w:sectPr><w:pgSz w:w="${pageTwips}" w:h="${pageTwips}"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr></w:body></w:document>`,
  });
}
const hugePage = wordFile("<w:p><w:r><w:t>A large page</w:t></w:r></w:p>", 31680);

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

// A Word file whose render depends on every kind of face the package carries: the seven families Word documents name
// (each of them regular, bold, italic and bold italic, which are the metric-compatible faces and the two Gelasio and
// Selawik substitutes), and the scripts and symbols only the fallback faces draw. A face that is missing, or in another
// place of the font set, changes a byte of the PDF.
function allFaces() {
  const families = ["Calibri", "Cambria", "Georgia", "Segoe UI", "Arial", "Times New Roman", "Courier New"];
  const styles = [["", "Regular"], ["<w:b/>", "Bold"], ["<w:i/>", "Italic"], ["<w:b/><w:i/>", "Bold italic"]];
  const run = (family, properties, text) =>
    `<w:r><w:rPr><w:rFonts w:ascii="${family}" w:hAnsi="${family}" w:cs="${family}"/>${properties}</w:rPr><w:t xml:space="preserve">${text}</w:t></w:r>`;
  const paragraphs = [];
  for (const family of families) {
    paragraphs.push(`<w:p>${styles.map(([properties, label]) => run(family, properties, `${family} ${label} fi ffl 0123. `)).join("")}</w:p>`);
  }
  const scripts = [
    "Ελληνικά Привет",
    "שלום עולם",
    "مرحبا بالعالم",
    "नमस्ते दुनिया",
    "สวัสดีชาวโลก",
    "你好世界 漢字",
    "こんにちは世界",
    "안녕하세요 세계",
    "∑ ∀ ≤ ∞ ∫ ≈ → ∈",
    "• ☐ ✓ ★",
  ];
  for (const text of scripts) paragraphs.push(`<w:p>${run("Calibri", "", text)}</w:p>`);
  return wordFile(paragraphs.join(""));
}

// The fonts come from files, and the render is the render of a build that has them embedded: the PDF the module
// makes is byte for byte the PDF of the `oxoffice` command line (native, fonts embedded, bundled fonts only) for the
// same file. Run when OXOFFICE_REFERENCE_CLI names that executable.
const reference = process.env.OXOFFICE_REFERENCE_CLI;
if (!reference) {
  console.log("skip  the PDFs are the PDFs of the build with embedded fonts (no OXOFFICE_REFERENCE_CLI)");
} else {
  check("the PDF of each format is the PDF of the build with the fonts embedded", () => {
    const doc = new WasmDocument();
    doc.addHeading("Quarterly report", 1);
    doc.addParagraph("Revenue grew by 12 %, naïve café, Ελληνικά, Привет, שלום, مرحبا.");
    doc.addBoldParagraph("Bold");
    doc.addTable(2, 2);
    doc.setTableCellText(0, 1, 1, "Region");

    const deck = new WasmPresentation();
    deck.addSlide(deck.layoutCount() - 1);
    deck.addTextBox(0, "Hello oxoffice, naïve café", 1, 1, 6, 1);

    const book = new WasmWorkbook();
    book.setValue("Sheet1", "A1", 40);
    book.setValue("Sheet1", "B1", "total, Ελληνικά");
    book.setFormula("Sheet1", "A2", "A1*2");
    book.recalculate();

    const dir = mkdtempSync(path.join(os.tmpdir(), "oxoffice-reference-"));
    const cases = [
      ["docx", doc.toBytes(), (bytes) => WasmDocument.fromBytes(bytes).toPdf()],
      ["docx", allFaces(), (bytes) => WasmDocument.fromBytes(bytes).toPdf(), "faces"],
      ["pptx", deck.toBytes(), (bytes) => WasmPresentation.fromBytes(bytes).toPdf()],
      ["xlsx", book.toBytes(), (bytes) => WasmWorkbook.fromBytes(bytes).toPdf()],
    ];
    for (const [format, bytes, toPdf, name = "sample"] of cases) {
      const input = path.join(dir, `reference-${name}.${format}`);
      const output = path.join(dir, `reference-${name}-${format}.pdf`);
      writeFileSync(input, bytes);
      execFileSync(reference, [format, "convert", input, "--to", "pdf", "-o", output, "--bundled-fonts-only", "--force"], { stdio: "pipe" });
      const native = readFileSync(output);
      const module = Buffer.from(toPdf(bytes));
      assert.ok(native.length > 1000 && module.length > 1000, `${format} ${name}: a PDF with text`);
      let at = 0;
      while (at < native.length && at < module.length && native[at] === module[at]) at++;
      assert.ok(
        native.equals(module),
        `${format} ${name}: the PDF of the module (${module.length} bytes) is not the PDF of the native build (${native.length} bytes), first different at byte ${at}`,
      );
    }
  });
}

console.log("the packed package works in Node.js", process.version);
