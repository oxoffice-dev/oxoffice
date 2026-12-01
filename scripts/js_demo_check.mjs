// The browser check of the demo page, run by scripts/js_demo_check.py in a folder that has playwright-core installed:
// it serves the assembled site (scripts/js_site.py) from a local server, opens it in a real browser, and in each tab
// edits the sample, reads it back, converts it to a PDF, draws the pages, saves the file and opens the saved file.
// It fails on any console error, uncaught error, failed or error response, and on any request that leaves the site (no
// CDN). Plain Node.js, no test framework.

import assert from "node:assert/strict";
import { createReadStream, readFileSync, statSync } from "node:fs";
import http from "node:http";
import { createRequire } from "node:module";
import path from "node:path";

const require = createRequire(path.join(process.cwd(), "noop.js"));
let chromium;
try {
  ({ chromium } = require("playwright"));
} catch {
  ({ chromium } = require("playwright-core"));
}

const [site, ...flags] = process.argv.slice(2);
assert.ok(site, "usage: js_demo_check.mjs SITE_DIR [--channel NAME] [--executable PATH]");
const option = (name) => (flags.includes(name) ? flags[flags.indexOf(name) + 1] : undefined);

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json",
  ".svg": "image/svg+xml",
  ".wasm": "application/wasm",
  ".ttf": "font/ttf",
  ".md": "text/markdown; charset=utf-8",
};

const server = http.createServer((request, response) => {
  const url = new URL(request.url, "http://localhost");
  let file = path.join(site, decodeURIComponent(url.pathname));
  if (!file.startsWith(path.resolve(site))) file = "/nonexistent";
  try {
    if (statSync(file).isDirectory()) file = path.join(file, "index.html");
    const type = TYPES[path.extname(file)] ?? "application/octet-stream";
    response.writeHead(200, { "content-type": type, "content-length": statSync(file).size });
    createReadStream(file).pipe(response);
  } catch {
    response.writeHead(404).end("not found");
  }
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

const launch = { headless: true };
if (option("--executable")) launch.executablePath = option("--executable");
if (option("--channel")) launch.channel = option("--channel");
const browser = await chromium.launch(launch);
console.log(`browser ${browser.version()}, site ${site}`);

const problems = [];
function watch(page) {
  page.on("console", (message) => {
    if (message.type() === "error") problems.push(`console error: ${message.text()}`);
  });
  page.on("pageerror", (error) => problems.push(`uncaught error: ${error.message}`));
  page.on("requestfailed", (request) => problems.push(`request failed: ${request.url()} ${request.failure()?.errorText}`));
  page.on("response", (response) => {
    if (response.status() >= 400) problems.push(`${response.status()} for ${response.url()}`);
  });
  page.on("request", (request) => {
    const url = request.url();
    // The browser's own PDF viewer loads its chrome:// and extension pages into the preview frame: not the page's.
    if (/^(https?|wss?|ftp):/.test(url) && !url.startsWith(origin)) problems.push(`a request leaves the site: ${url}`);
  });
}

const PNG = [0x89, 0x50, 0x4e, 0x47];
const startsWith = (bytes, magic) => magic.every((byte, at) => bytes[at] === byte);
const PDF = [...Buffer.from("%PDF-")];
const ZIP = [0x50, 0x4b];

const context = await browser.newContext({ acceptDownloads: true });
const page = await context.newPage();
watch(page);
await page.goto(origin);

async function status(format, pattern, timeout = 120_000) {
  const selector = `[data-testid="${format}-status"]`;
  await page.waitForFunction(
    ([selector, source]) => new RegExp(source).test(document.querySelector(selector).textContent) && document.querySelector(selector).dataset.kind !== "work",
    [selector, pattern.source],
    { timeout },
  );
  const text = await page.textContent(selector);
  assert.notEqual(await page.getAttribute(selector, "data-kind"), "error", `${format}: ${text}`);
  return text;
}

const text = (format, what) => page.textContent(`[data-testid="${format}-${what}"]`);

async function download(click) {
  const [saved] = await Promise.all([page.waitForEvent("download"), click()]);
  return readFileSync(await saved.path());
}

async function checkFormat(format, ext, label, edit) {
  console.log(`-- ${label}`);
  await page.click(`[data-testid="tab-${format}"]`);
  console.log(`   ${await status(format, /module is ready/)}`);

  // Edit, then read what the edit made.
  await edit();

  // PDF: a blob in the preview frame and a download that is the same file.
  await page.click(`[data-testid="${format}-pdf"]`);
  console.log(`   ${await status(format, /^PDF made/)}`);
  const frame = `[data-testid="${format}-pdf-frame"]`;
  const src = await page.getAttribute(frame, "src");
  assert.match(src, /^blob:/, "the preview is a blob URL");
  const pdf = Buffer.from(await page.evaluate(async (url) => [...new Uint8Array(await (await fetch(url)).arrayBuffer())], src));
  assert.ok(startsWith(pdf, PDF), "the blob is a PDF");
  assert.equal(Number(await page.getAttribute(frame, "data-bytes")), pdf.length);
  const downloaded = await download(() => page.click(`[data-testid="${format}-pdf-link"]`));
  assert.ok(startsWith(downloaded, PDF), "the downloaded PDF starts with %PDF");
  assert.equal(downloaded.length, pdf.length);

  // Images: every one decoded by the browser, and the first is a PNG.
  await page.click(`[data-testid="${format}-images"]`);
  console.log(`   ${await status(format, /image/)}`);
  const gallery = `[data-testid="${format}-gallery"] img`;
  const images = await page.locator(gallery).count();
  assert.ok(images >= 1, "at least one image");
  await page.waitForFunction((selector) => [...document.querySelectorAll(selector)].every((img) => img.complete && img.naturalWidth > 0), gallery);
  const first = Buffer.from(
    await page.evaluate(async (selector) => [...new Uint8Array(await (await fetch(document.querySelector(selector).src)).arrayBuffer())], gallery),
  );
  assert.ok(startsWith(first, PNG), "an image is a PNG");

  // Save the edited file, open it again: the edit survived.
  const saved = await download(() => page.click(`[data-testid="${format}-save"]`));
  assert.ok(startsWith(saved, ZIP), `a .${ext} is a zip`);
  await status(format, /saved/);
  await page.setInputFiles(`[data-testid="${format}-file"]`, { name: `edited.${ext}`, mimeType: "application/octet-stream", buffer: saved });
  console.log(`   ${await status(format, /edited\.\w+ is open/)}`);
  console.log(`   a PDF of ${(pdf.length / 1024).toFixed(0)} KB, ${images} image(s), a saved file of ${(saved.length / 1024).toFixed(0)} KB`);
  return images;
}

assert.match(await page.textContent('[data-testid="privacy"]'), /never leave your browser/);

await checkFormat("docx", "docx", "Word", async () => {
  assert.match(await text("docx", "read"), /Quarterly report/);
  await page.click('[data-testid="docx-replace"]');
  assert.match(await status("docx", /^Replaced 2 times/), /Replaced 2 times/);
  const read = await text("docx", "read");
  assert.match(read, /Prepared for Acme Ltd/);
  assert.ok(!read.includes("{client}"));
  await page.selectOption('[data-testid="docx-as"]', "markdown");
  assert.match(await text("docx", "read"), /# Quarterly report/);
  await page.click('[data-testid="docx-add"]');
  await status("docx", /^Paragraph added/);
  assert.match(await text("docx", "read"), /Added in the browser\./);
});
// After the saved file is opened, the edits are in it.
assert.match(await text("docx", "read"), /Acme Ltd/);

const slides = await checkFormat("pptx", "pptx", "PowerPoint", async () => {
  assert.match(await text("pptx", "read"), /Hello \{name\}/);
  await page.click('[data-testid="pptx-replace"]');
  await status("pptx", /^Replaced 2 times/);
  assert.match(await text("pptx", "read"), /Hello Ada/);
  await page.click('[data-testid="pptx-add"]');
  await status("pptx", /^Slide 4 added/);
  assert.match(await text("pptx", "read"), /A slide added in the browser\./);
});
assert.match(await text("pptx", "read"), /Hello Ada/);
assert.equal(await page.locator('[data-testid="pptx-read"] article').count(), 4);
assert.equal(slides, 4, "one image per slide");

await checkFormat("xlsx", "xlsx", "Excel", async () => {
  assert.match(await text("xlsx", "read"), /Region/);
  const cell = (at) => page.locator('[data-testid="xlsx-read"] tbody tr').nth(Number(at.slice(1)) - 1).locator("td").nth(at.charCodeAt(0) - 65);
  assert.equal(await cell("D2").textContent(), "255");
  await page.click('[data-testid="xlsx-set"]'); // B2 = 500, the default of the form
  assert.match(await status("xlsx", /recalculated/), /recalculated/);
  assert.equal(await cell("B2").textContent(), "500");
  assert.equal(await cell("D2").textContent(), "635", "the formula was recalculated");
  assert.equal(await cell("D6").textContent(), "1296", "the total of the column");
  assert.equal(await page.getAttribute('[data-testid="xlsx-read"] tbody tr:nth-child(2) td:nth-child(5)', "data-formula"), "B2+C2");
  await page.click('[data-testid="xlsx-add"]');
  await status("xlsx", /^Sheet Notes added/);
  assert.deepEqual(await page.locator('[data-testid="xlsx-sheet-read"] option').allTextContents(), ["Sheet1", "Notes"]);
});
assert.equal(await page.locator('[data-testid="xlsx-read"] tbody tr').nth(1).locator("td").nth(1).textContent(), "500");

// A file the library cannot open says why, and the page goes on with the file it had.
await page.setInputFiles('[data-testid="xlsx-file"]', { name: "broken.xlsx", mimeType: "application/octet-stream", buffer: Buffer.from("not a workbook") });
await page.waitForFunction(() => document.querySelector('[data-testid="xlsx-status"]').dataset.kind === "error");
await page.click('[data-testid="xlsx-sample"]');
await status("xlsx", /sample is ready/);

// The page's version is the package's.
const version = JSON.parse(readFileSync(path.join(site, "oxoffice", "package.json"), "utf8")).version;
assert.equal(await page.textContent('[data-testid="version"]'), `v${version}`);
assert.match(await page.textContent('[data-testid="install"]'), new RegExp(`releases/download/v${version}/oxoffice-${version}\\.tgz`));
await context.close();

// A phone: the page does not scroll sideways.
const phone = await browser.newContext({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true });
const small = await phone.newPage();
watch(small);
await small.goto(origin);
await small.waitForFunction(() => /module is ready/.test(document.querySelector('[data-testid="docx-status"]').textContent));
const [wide, narrow] = await small.evaluate(() => [document.documentElement.scrollWidth, window.innerWidth]);
assert.ok(wide <= narrow, `the page is ${wide} px wide on a ${narrow} px screen`);
await phone.close();

await browser.close();
server.close();
assert.deepEqual(problems, [], "no console error, no failed request, no request that leaves the site");
console.log("ok  the demo page: three formats, each edited, read, converted to PDF, drawn, saved and opened again");
