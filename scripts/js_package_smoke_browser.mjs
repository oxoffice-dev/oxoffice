// The browser entries of the packed package, run in Node.js with a `fetch` that serves the package's files: what a
// page or a bundler loads (the default export condition, not the `node` one). Run by scripts/js_package_smoke.py in
// the project that installed the tarball, in a process of its own (the loaded fonts are held per process).

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const root = path.join(process.cwd(), "node_modules", "oxoffice");
const entry = (name) => import(pathToFileURL(path.join(root, name)).href);

// A page fetches URLs; this one answers them from the package, and counts the font files it is asked for.
const fetched = [];
globalThis.fetch = async (url) => {
  const file = fileURLToPath(url);
  fetched.push(file);
  try {
    return new Response(readFileSync(file));
  } catch {
    return new Response("not found", { status: 404 });
  }
};

const { default: init, WasmWorkbook } = await entry("xlsx/index.js");
const { loadFonts } = await entry("fonts/index.js");

// A browser starts the module from the bytes it fetched; the wrapper then offers the module to the font loader.
await init({ module_or_path: readFileSync(path.join(root, "xlsx", "glue_bg.wasm")) });

const book = new WasmWorkbook();
book.setValue("Sheet1", "A1", 1);
assert.equal(fetched.length, 0, "starting and editing fetch no font");
assert.throws(() => book.toPdf(), /the fonts are not loaded/);

await Promise.all([loadFonts(), loadFonts()]);
const manifest = JSON.parse(readFileSync(path.join(root, "fonts", "manifest.json"), "utf8"));
assert.equal(fetched.length, 1 + manifest.fonts.length, "the manifest and each font once");
assert.equal(new Set(fetched).size, fetched.length);

assert.equal(new TextDecoder().decode(book.toPdf().slice(0, 5)), "%PDF-");
await loadFonts();
assert.equal(fetched.length, 1 + manifest.fonts.length, "a second load fetches nothing");

// A module started after the fonts were loaded is given them at once.
const { default: initDocx, WasmDocument } = await entry("docx/index.js");
await initDocx({ module_or_path: readFileSync(path.join(root, "docx", "glue_bg.wasm")) });
const doc = new WasmDocument();
doc.addParagraph("Started after the fonts");
assert.equal(new TextDecoder().decode(doc.toPdf().slice(0, 5)), "%PDF-");
assert.equal(fetched.length, 1 + manifest.fonts.length);

const { default: initPptx, WasmPresentation } = await entry("pptx/index.js");
await initPptx({ module_or_path: readFileSync(path.join(root, "pptx", "glue_bg.wasm")) });
const deck = new WasmPresentation();
deck.addSlide(deck.layoutCount() - 1);
deck.addTextBox(0, "Started after the fonts", 1, 1, 6, 1);
assert.equal(new TextDecoder().decode(deck.toPdf().slice(0, 5)), "%PDF-");
assert.equal(deck.renderAllPages(72).length, 1);
assert.equal(fetched.length, 1 + manifest.fonts.length);

console.log("ok  the browser entries load the fonts once with fetch and give them to every module");
