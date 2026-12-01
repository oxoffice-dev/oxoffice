// The browser check of the demo page, run by scripts/js_demo_check.py in a folder that has playwright-core installed:
// it serves the assembled site (scripts/js_site.py) from a local server, opens it in a real browser, and in each tab
// loads the samples (the preview is drawn, the info is filled), runs each call of the cards (the preview is drawn
// again, the info follows), downloads the edited file and the PDF and opens the file again. It fails on any console
// error, uncaught error, failed or error response, and on any request that leaves the site (no CDN); it checks that
// the page shows its downloads and its work, that text from a document is shown as text and not as HTML, that the
// content security policy keeps the page's connections inside the site, that a module that fails to load says so,
// and that a phone-width screen does not scroll sideways in any tab. Plain Node.js, no test framework.

import assert from "node:assert/strict";
import { readFileSync, statSync } from "node:fs";
import http from "node:http";
import { createRequire } from "node:module";
import path from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import zlib from "node:zlib";

const require = createRequire(path.join(process.cwd(), "noop.js"));
let playwright;
try {
  playwright = require("playwright");
} catch {
  playwright = require("playwright-core");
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

// Which folder is served: the site, or (for the stale-cache scenario below) the same site rebuilt. In `frozen`
// mode the server behaves like one that answers by file modification time when every file has the date npm pack
// gives (1985): the same Last-Modified for every file, "not modified" to anyone who asks, and no validator at all for
// a `.wasm`, so a browser that has an old copy of a file keeps it, and fetches a new `.wasm` beside it.
let current = site;
let frozen = false;
const FROZEN_DATE = "Sat, 26 Oct 1985 08:15:00 GMT";

// The server is slow on purpose for the big files (32 KB a millisecond), so that a progress bar has the time to be
// seen between 0 and 100 %, and it compresses the Word module the way GitHub Pages does (Content-Encoding: gzip and a
// Content-Length of the compressed bytes): the page must still get its total right, from sizes.json.
const CHUNK = 32 * 1024;
const gzipped = new Map();
const server = http.createServer(async (request, response) => {
  const url = new URL(request.url, "http://localhost");
  let file = path.join(current, decodeURIComponent(url.pathname));
  if (!file.startsWith(path.resolve(current))) file = "/nonexistent";
  try {
    if (statSync(file).isDirectory()) file = path.join(file, "index.html");
    let body = readFileSync(file);
    const headers = { "content-type": TYPES[path.extname(file)] ?? "application/octet-stream" };
    if (frozen) {
      if (file.endsWith(".wasm")) {
        headers["cache-control"] = "no-cache";
      } else {
        headers["last-modified"] = FROZEN_DATE;
        if (request.headers["if-modified-since"]) {
          response.writeHead(304, { "last-modified": FROZEN_DATE });
          response.end();
          return;
        }
      }
    }
    if (file.endsWith(path.join("docx", "glue_bg.wasm"))) {
      if (!gzipped.has(file)) gzipped.set(file, zlib.gzipSync(body));
      body = gzipped.get(file);
      headers["content-encoding"] = "gzip";
    }
    headers["content-length"] = body.length;
    response.writeHead(200, headers);
    const slow = /\.(wasm|ttf)$/.test(file);
    for (let at = 0; at < body.length; at += CHUNK) {
      if (!response.write(body.subarray(at, at + CHUNK))) await new Promise((resolve) => response.once("drain", resolve));
      if (slow) await sleep(1);
    }
    response.end();
  } catch {
    if (!response.headersSent) response.writeHead(404).end("not found");
    else response.destroy();
  }
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

// The browser engine: chromium (the default), webkit (Safari's) or firefox. WebKit and Firefox run the short check
// (--smoke): the page must start, open a sample of each format, draw it and run a call, with no error; the long one
// uses what only Chromium offers (the clipboard, the browser's PDF viewer).
const browserName = option("--browser") ?? "chromium";
const rebuilt = option("--rebuilt"); // the site again, from a package whose glue and `.wasm` changed
const smoke = flags.includes("--smoke");
const launch = { headless: true };
if (browserName === "chromium") {
  if (option("--executable")) launch.executablePath = option("--executable");
  if (option("--channel")) launch.channel = option("--channel");
}
const browser = await playwright[browserName].launch(launch);
console.log(`${browserName} ${browser.version()}${smoke ? " (short check)" : ""}, site ${site}`);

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

// What the page shows while it works, recorded as it changes (a poll would miss a spinner that lasts 50 ms): the
// percentages of the download bar for each task (module, fonts), and, for each control, whether it was ever busy and
// whether it stopped.
const recorder = () => {
  window.__seen = { percent: {}, busy: {} };
  new MutationObserver((records) => {
    for (const record of records) {
      const element = record.target;
      const id = element.getAttribute("data-testid");
      if (record.attributeName === "data-percent") {
        const key = `${id}:${element.getAttribute("data-task")}`;
        (window.__seen.percent[key] ??= []).push(Number(element.getAttribute("data-percent")));
      }
      if (record.attributeName === "aria-busy") {
        const busy = (window.__seen.busy[id] ??= { on: false, off: false });
        if (element.getAttribute("aria-busy") === "true") busy.on = true;
        else if (busy.on) busy.off = true;
      }
    }
  }).observe(document, { subtree: true, attributes: true, attributeFilter: ["data-percent", "aria-busy"] });
};

const context = await browser.newContext({
  acceptDownloads: true,
  ...(browserName === "chromium" ? { permissions: ["clipboard-read", "clipboard-write"] } : {}),
});
await context.addInitScript(recorder);
const page = await context.newPage();
watch(page);
await page.goto(origin);

/**
 * The page is wired: app.js ends by selecting a tab (the HTML has none selected), after `await app.meta`, so it runs
 * after the `load` event that `goto` waits for. What the module sets (the switch, the tabs, the samples) is read, and
 * clicked, only after this.
 */
const wired = (target) => target.waitForFunction(() => document.querySelector('[role="tab"][aria-selected="true"]') !== null, null, { timeout: 30_000 });
await wired(page);

const sel = (format, what) => `[data-testid="${format}-${what}"]`;
const seen = () => page.evaluate(() => window.__seen);
const pageSrc = (format) => page.getAttribute(sel(format, "page"), "src");
const infoText = (format) => page.textContent(sel(format, "info"));

async function status(format, pattern, timeout = 120_000) {
  const selector = sel(format, "status");
  await page.waitForFunction(
    ([selector, source]) => new RegExp(source).test(document.querySelector(selector).textContent) && document.querySelector(selector).dataset.kind !== "work",
    [selector, pattern.source],
    { timeout },
  );
  const text = await page.textContent(selector);
  assert.notEqual(await page.getAttribute(selector, "data-kind"), "error", `${format}: ${text}`);
  return text;
}

async function download(click) {
  const [saved] = await Promise.all([page.waitForEvent("download"), click()]);
  return readFileSync(await saved.path());
}

/** The tab is shown with its choice of files and nothing else. */
async function openTab(format, label, samples) {
  console.log(`-- ${label}`);
  await page.click(sel("tab", format));
  assert.equal(await page.locator(`[data-testid^="${format}-sample-"]`).count(), samples, `${samples} samples`);
  assert.ok(await page.isVisible(sel(format, "drop")), "a file can be dropped");
  assert.ok(await page.isHidden(`#panel-${format} [data-role="workspace"]`), "nothing but the choice before a file is loaded");
}

/** One sample is loaded: the preview is drawn, the info is filled, the loading indicator is gone. */
async function loadSample(format, name) {
  await page.click(sel(format, `sample-${name}`));
  await status(format, /is open/);
  await page.waitForFunction((selector) => {
    const image = document.querySelector(selector);
    return image && !image.hidden && image.complete && image.naturalWidth > 0;
  }, sel(format, "page"));
  assert.match(await pageSrc(format), /^blob:/);
  assert.ok(await page.isHidden(sel(format, "loading")), "the loading indicator is gone");
  assert.ok((await infoText(format)).length > 50, "the info is filled");
  assert.equal(await page.getAttribute(`#panel-${format}`, "data-sample"), name);
}

/** A download bar rose from a part to the whole: never back, never over 100, ends at 100, was seen in between. */
async function checkDownload(format, task) {
  const { percent } = await seen();
  const steps = percent[`${format}-loading:${task}`];
  assert.ok(steps?.length, `${format} ${task}: the bar was never updated`);
  assert.ok(steps.every((value, at) => value <= 100 && (at === 0 || value >= steps[at - 1])), `${format} ${task}: ${steps.join(", ")}`);
  assert.equal(steps.at(-1), 100, `${format} ${task} ends at 100 %`);
  assert.ok(steps.some((value) => value > 0 && value < 100), `${format} ${task}: seen part-way (${steps.join(", ")})`);
  console.log(`   ${task}: ${steps.length} steps up to 100 %`);
}

/** Controls showed their busy state and cleared it. */
async function checkBusy(...ids) {
  const { busy } = await seen();
  for (const id of ids) assert.ok(busy[id]?.on && busy[id]?.off, `${id} showed a busy state and cleared it (${JSON.stringify(busy[id])})`);
  assert.equal(await page.locator("[aria-busy=true]").count(), 0, "nothing is left busy");
}

/** Runs one card, with fields filled; the preview is drawn again; gives the status text. */
async function runOp(format, op, { fill = {}, expect = /./, redraws = true } = {}) {
  const card = `#panel-${format} [data-op="${op}"]`;
  for (const [name, value] of Object.entries(fill)) {
    if (["format", "action", "formula", "hidden"].includes(name)) await page.selectOption(`${card} [name="${name}"]`, value);
    else await page.fill(`${card} [name="${name}"]`, value);
  }
  const before = await pageSrc(format);
  await page.click(sel(format, `op-${op}`));
  const text = await status(format, expect);
  if (redraws) {
    await page.waitForFunction(([selector, old]) => document.querySelector(selector).getAttribute("src") !== old, [sel(format, "page"), before]);
    await page.waitForFunction((selector) => document.querySelector(selector).complete, sel(format, "page"));
  }
  console.log(`   ${op}: ${text}`);
  return text;
}

const count = async (format, title) => Number(new RegExp(`${title} \\((\\d+)\\)`).exec(await infoText(format))?.[1]);

/** Preview: the pager and the thumbnails, the PDF view, the downloads, the saved file opened again. */
async function checkFiles(format, ext, label) {
  const thumbs = await page.locator(sel(format, "thumb")).count();
  if (thumbs > 1) {
    await page.locator(sel(format, "thumb")).nth(1).click();
    assert.match(await page.textContent(sel(format, "where")), /Page 2|Slide 2/);
    await page.click(`#panel-${format} [data-role="prev"]`);
    assert.match(await page.textContent(sel(format, "where")), /(Page|Slide) 1/);
  }
  await page.click(sel(format, "view-pdf"));
  const src = await page.getAttribute(sel(format, "frame"), "src");
  assert.match(src, /^blob:/, "the PDF view is a blob URL");
  const pdf = Buffer.from(await page.evaluate(async (url) => [...new Uint8Array(await (await fetch(url)).arrayBuffer())], src));
  assert.ok(startsWith(pdf, PDF), "the PDF view is a PDF");
  await page.click(sel(format, "view-pages"));
  assert.ok(await page.isVisible(sel(format, "page")));
  const downloaded = await download(() => page.click(sel(format, "pdf")));
  assert.ok(startsWith(downloaded, PDF), "the downloaded PDF starts with %PDF");
  await status(format, /\.pdf saved/);
  const saved = await download(() => page.click(sel(format, "save")));
  assert.ok(startsWith(saved, ZIP), `a .${ext} is a zip`);
  await status(format, /edited\.\w+ saved/);
  await page.click(sel(format, "change"));
  await page.setInputFiles(sel(format, "file"), { name: `edited.${ext}`, mimeType: "application/octet-stream", buffer: saved });
  await status(format, /edited\.\w+ is open/);
  assert.equal(await page.textContent(sel(format, "name")), `edited.${ext}`);
  console.log(`   ${label}: a PDF of ${(pdf.length / 1024).toFixed(0)} KB, a saved file of ${(saved.length / 1024).toFixed(0)} KB, opened again`);
  return saved;
}

// The short check, for the browsers that are not Chromium: every format starts, opens a sample, draws it, reads it,
// runs a call that draws it again, and the page says so.
if (smoke) {
  for (const [format, label, samples, name, op] of [
    ["docx", "Word", 3, "report", "compare"],
    ["pptx", "PowerPoint", 2, "launch", "reorder"],
    ["xlsx", "Excel", 3, "budget", "input"],
  ]) {
    await openTab(format, label, samples);
    await loadSample(format, name);
    await checkDownload(format, "module");
    await runOp(format, op, { expect: /./ });
  }
  await checkDownload("docx", "fonts");
  await context.close();
  await browser.close();
  server.close();
  assert.deepEqual(problems, [], "no console error, no failed request, no request that leaves the site");
  console.log(`ok  the demo page starts and works in ${browserName}`);
  process.exit(0);
}

assert.match(await page.textContent('[data-testid="privacy"]'), /never leave your browser/);
assert.match(await page.textContent("h1"), /programs and AI agents/);
assert.ok(await page.isVisible('a[href="#install"]'), "a link to install the package");

// ---------------------------------------------------------------- Word
await openTab("docx", "Word", 3);
await loadSample("docx", "report");
await checkDownload("docx", "module");
await checkDownload("docx", "fonts");
assert.match(await infoText("docx"), /Summary[\s\S]*Results by region[\s\S]*Revenue trend/, "the outline lists the headings");
assert.match(await infoText("docx"), /Finance team/, "the properties come from the file");
assert.equal(await page.locator(sel("docx", "thumb")).count(), 2, "a thumbnail for each page");

// The code of a card is what it runs: the fields are written into it.
await page.fill('#panel-docx [data-op="compare"] [name="find"]', "13 %");
assert.match(await page.textContent('#panel-docx [data-op="compare"] [data-role="code"]'), /replacePlaceholder\("13 %"/);
await page.fill('#panel-docx [data-op="compare"] [name="find"]', "12 %");
assert.ok(await page.isDisabled(sel("docx", "op-fill")), "a template card waits for a template");
assert.ok(await page.isVisible('#panel-docx [data-op="fill"] [data-role="note"]'));

await runOp("docx", "chart", { expect: /new data/ });
await runOp("docx", "export", { fill: { format: "HTML" }, expect: /characters/ });
assert.equal(await page.getAttribute(sel("docx", "tab-result"), "aria-selected"), "true", "an export is shown beside the preview");
assert.match(await page.textContent(sel("docx", "result")), /<h1|<p/);
await runOp("docx", "compare", { expect: /tracked changes/ });
assert.ok((await count("docx", "Tracked changes")) > 0, "the comparison made tracked changes");
await runOp("docx", "comment", { expect: /Comment added/ });
assert.equal(await count("docx", "Comments"), 1);
// Text from a document is shown as text: a comment that is HTML does not become HTML.
await runOp("docx", "comment", { fill: { text: '<img src=x onerror="window.__pwned=1"> <b>bold</b>' }, expect: /Comment added/ });
assert.equal(await count("docx", "Comments"), 2);
assert.match(await infoText("docx"), /<img src=x onerror="window.__pwned=1">/, "the HTML is shown as text");
assert.equal(await page.locator(`${sel("docx", "info")} img`).count(), 0, "no image made from a comment");
assert.equal(await page.locator(`${sel("docx", "info")} b`, { hasText: /^bold$/ }).count(), 0, "no bold made from a comment");
assert.equal(await page.evaluate(() => window.__pwned), undefined, "nothing ran");
await runOp("docx", "resolve", { fill: { action: "accept" }, expect: /settled/ });
assert.equal(await count("docx", "Tracked changes"), 0, "accepted");
// The copy button gives a script that runs on its own: the package, the file, the call, the save.
await page.click(sel("docx", "copy-compare"));
const script = await page.evaluate(() => navigator.clipboard.readText());
assert.match(script, /from "oxoffice\/docx"[\s\S]*WasmDocument\.fromBytes\(await readFile\("report\.docx"\)\)[\s\S]*doc\.compare\([\s\S]*writeFile\("edited\.docx"/);
await checkBusy("docx-op-chart", "docx-op-compare", "docx-op-resolve", "docx-sample-report");
const savedDocx = await checkFiles("docx", "docx", "Word");

await page.click(sel("docx", "change"));
await loadSample("docx", "contract");
assert.ok((await count("docx", "Tracked changes")) >= 4, "the contract starts with tracked changes");
assert.equal(await count("docx", "Comments"), 2, "and comments");
assert.match(await infoText("docx"), /Sam Rivera[\s\S]*12,000 euros/, "a comment says who and on what text");
// A card whose code throws midway: the error is shown, and the page is drawn again from the document as it is.
{
  await page.fill('#panel-docx [data-op="compare"] [name="cell"]', "(changed)"); // this document has no table
  const drawn = await pageSrc("docx");
  await page.click(sel("docx", "op-compare"));
  await page.waitForFunction(() => document.querySelector('[data-testid="docx-status"]').dataset.kind === "error");
  assert.match(await page.textContent(sel("docx", "status")), /no table|no cell|table/i, "the library's message is shown");
  await page.waitForFunction(([selector, old]) => document.querySelector(selector).getAttribute("src") !== old, [sel("docx", "page"), drawn]);
  assert.ok((await count("docx", "Tracked changes")) >= 4, "the document is as it was");
  await page.fill('#panel-docx [data-op="compare"] [name="cell"]', "");
}
await page.click(sel("docx", "change"));
await loadSample("docx", "agreement");
assert.match(await runOp("docx", "fill", { expect: /fields filled/ }), /5 fields/);
await runOp("docx", "export", { fill: { format: "Markdown" }, expect: /characters/ });
assert.match(await page.textContent(sel("docx", "result")), /Globex Corp/);
// A file name is text too.
await page.click(sel("docx", "change"));
await page.setInputFiles(sel("docx", "file"), { name: "<img src=x onerror=window.__pwned=2>.docx", mimeType: "application/octet-stream", buffer: savedDocx });
await status("docx", /is open/);
assert.equal(await page.textContent(sel("docx", "name")), "<img src=x onerror=window.__pwned=2>.docx");
assert.equal(await page.evaluate(() => window.__pwned), undefined);

// ---------------------------------------------------------------- PowerPoint
await openTab("pptx", "PowerPoint", 2);
await loadSample("pptx", "launch");
await checkDownload("pptx", "module");
assert.match(await infoText("pptx"), /Slides\s*5/);
assert.equal(await page.locator(sel("pptx", "thumb")).count(), 5, "a thumbnail for each slide");
const titles = () => page.locator(`${sel("pptx", "info")} ol.titles li span:nth-child(2)`).allTextContents();
const before = await titles();
await runOp("pptx", "build", { expect: /Slide 6 added/ });
assert.equal((await titles()).length, 6);
assert.equal(await page.locator(sel("pptx", "thumb")).count(), 6);
await runOp("pptx", "chart", { expect: /new data/ });
await runOp("pptx", "reorder", { expect: /moved/ });
assert.equal((await titles())[1], before[4], "the fifth slide is now the second");
await runOp("pptx", "hide", { expect: /Done/ });
assert.equal(await page.locator(`${sel("pptx", "info")} .tag.hidden`).count(), 1, "a hidden slide is tagged");
await checkBusy("pptx-op-build", "pptx-op-reorder");
await checkFiles("pptx", "pptx", "PowerPoint");
await page.click(sel("pptx", "change"));
await loadSample("pptx", "quarter");

// ---------------------------------------------------------------- Excel
await openTab("xlsx", "Excel", 3);
await loadSample("xlsx", "budget");
await checkDownload("xlsx", "module");
assert.match(await infoText("xlsx"), /Budget[\s\S]*A1:F9[\s\S]*Assumptions/);
assert.match(await infoText("xlsx"), /SUM\(B3:E3\)/, "formulas are listed with their result");
const firstFormula = await page.locator(`${sel("xlsx", "formulas")} li b`).first().textContent();
await runOp("xlsx", "input", { expect: /calculated again/ });
assert.notEqual(await page.locator(`${sel("xlsx", "formulas")} li b`).first().textContent(), firstFormula, "the formulas were calculated again");
await checkBusy("xlsx-op-input");
await checkFiles("xlsx", "xlsx", "Excel");
await page.click(sel("xlsx", "change"));
await loadSample("xlsx", "sales");
assert.ok(await page.isDisabled(sel("xlsx", "op-line")), "the Arabic card waits for the Arabic sheet");
await runOp("xlsx", "spill", { expect: /spilled/ });
assert.match(await infoText("xlsx"), /Analysis\s*A1:I\d+/, "the formulas spilled over cells");
await runOp("xlsx", "input", { fill: { value: "9000" }, expect: /calculated again/ });
await runOp("xlsx", "csv", { expect: /characters/, redraws: false });
assert.match(await page.textContent(sel("xlsx", "result")), /,/);
await page.click(sel("xlsx", "change"));
await loadSample("xlsx", "rtl");
await runOp("xlsx", "line", { expect: /Line added/ });

// The page's connections stay inside the site: a call to another origin is refused by the content security policy.
const mark = problems.length;
const refused = await page.evaluate(() => fetch("https://example.com/").then(() => "reached", () => "refused"));
assert.equal(refused, "refused", "connect-src keeps connections inside the site");
await sleep(200);
// The browser reports the refusal on its console: that is this probe, and nothing else.
const reported = problems.splice(mark);
assert.ok(reported.length > 0 && reported.every((line) => /Content Security Policy/.test(line)), `the refusal is the policy's: ${reported.join(" | ")}`);

// The version and the commit are in the page.
const build = JSON.parse(readFileSync(path.join(site, "build.json"), "utf8"));
assert.equal(await page.textContent('[data-testid="version"]'), `v${build.version}`);
assert.ok((await page.textContent('[data-testid="build"]')).includes(String(build.commit).slice(0, 7)), "the commit is in the footer");
assert.match(await page.textContent('[data-testid="install"]'), new RegExp(`releases/download/v${build.version}/oxoffice-${build.version}\\.tgz`));
await context.close();

// ---------------------------------------------------------------- a site rebuilt under a browser that kept the old one
// What happened to a visitor: the files of the first build stayed in the browser, the server called a changed file "not
// modified" (every file had the same date), and an old glue file ran against a new `.wasm`, with nothing on the page.
// Now every build asks for URLs of its own, so this never mixes two builds, and a page older than the site says so.
if (rebuilt) {
  const buildOf = (dir) => JSON.parse(readFileSync(path.join(dir, "build.json"), "utf8"));
  assert.notEqual(buildOf(site).id, buildOf(rebuilt).id, "the rebuilt site is another build");
  frozen = true;
  const keeper = await browser.newContext(); // one context: one HTTP cache, from the first visit to the last
  const first = await keeper.newPage();
  await first.goto(origin);
  await wired(first);
  await first.click(sel("docx", "sample-report"));
  await first.waitForFunction(() => /is open/.test(document.querySelector('[data-testid="docx-status"]').textContent), null, { timeout: 120_000 });
  await first.close();

  current = rebuilt; // the deploy: the same server, the next build
  const old = await keeper.newPage();
  const failures = [];
  old.on("pageerror", (error) => failures.push(error.message));
  await old.goto(origin); // the browser has index.html and the scripts of the first build: it is the first build's page
  await wired(old);
  await old.waitForSelector(sel("docx", "notice"), { timeout: 30_000 });
  assert.match(await old.textContent(sel("docx", "notice")), /out of date/);
  await old.click(sel("docx", "sample-report"));
  await old.waitForFunction(() => document.querySelector('[data-testid="docx-status"]').dataset.kind === "error", null, { timeout: 60_000 });
  const gone = await old.textContent(sel("docx", "status"));
  assert.match(gone, /could not (load the code of|download|start) the docx module/, `a message, not silence: ${gone}`);
  assert.deepEqual(failures, [], "no uncaught error");
  await old.close();

  // A page of the new build, in the same browser with the old files in its cache: it works, with the new files only.
  const fresh = await keeper.newPage();
  watch(fresh);
  const mark = problems.length;
  await fresh.goto(`${origin}/index.html?after-the-deploy`);
  await wired(fresh);
  await fresh.click(sel("docx", "sample-report"));
  await fresh.waitForFunction(() => /is open/.test(document.querySelector('[data-testid="docx-status"]').textContent), null, { timeout: 120_000 });
  assert.ok((await fresh.textContent('[data-testid="build"]')).includes("stale-t"), "the page is the rebuilt site's");
  assert.equal(await fresh.locator(sel("docx", "notice")).count(), 0, "and not out of date");
  assert.deepEqual(problems.slice(mark), [], "no error");
  console.log(`   a rebuilt site under a browser that kept the old one: the old page says it is out of date ("${gone.slice(0, 60)}..."), the new one works`);
  await keeper.close();
  frozen = false;
  current = site;
}

// ---------------------------------------------------------------- a module that does not load
{
  const broken = await browser.newContext();
  const failing = await broken.newPage();
  const failures = [];
  failing.on("pageerror", (error) => failures.push(error.message));
  await failing.route("**/docx/glue_bg.wasm", (route) => route.abort());
  await failing.goto(origin);
  await wired(failing);
  await failing.click(sel("docx", "sample-report"));
  await failing.waitForFunction(() => document.querySelector('[data-testid="docx-status"]').dataset.kind === "error");
  const message = await failing.textContent(sel("docx", "status"));
  assert.match(message, /^could not (load the code of|download|start) the docx module \(\w+: .+\)/, `which step failed, in the browser's words: ${message}`);
  assert.ok(await failing.isVisible(sel("docx", "drop")), "the choice is still there to try again");
  assert.deepEqual(failures, [], "no uncaught error");
  console.log(`   a module that does not load: "${message}"`);
  await broken.close();
}

// ---------------------------------------------------------------- a phone, in every tab
const phone = await browser.newContext({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true });
const small = await phone.newPage();
watch(small);
await small.goto(origin);
await wired(small);
for (const [format, name] of [["docx", "report"], ["pptx", "launch"], ["xlsx", "budget"]]) {
  await small.click(sel("tab", format));
  const narrow = await small.evaluate(() => window.innerWidth);
  const wideChoice = await small.evaluate(() => document.documentElement.scrollWidth);
  assert.ok(wideChoice <= narrow, `${format}: the choice is ${wideChoice} px wide on a ${narrow} px screen`);
  await small.click(sel(format, `sample-${name}`));
  await small.waitForFunction((id) => /is open/.test(document.querySelector(`[data-testid="${id}-status"]`).textContent), format, { timeout: 120_000 });
  const wide = await small.evaluate(() => document.documentElement.scrollWidth);
  assert.ok(wide <= narrow, `${format}: the page is ${wide} px wide on a ${narrow} px screen`);
}
console.log("   a 390 px screen: no sideways scroll in any tab");
await phone.close();

// ---------------------------------------------------------------- the colour theme
// The page follows the system's scheme unless the visitor chose Light or Dark (the switch in the header, remembered in
// localStorage). The same flow runs under a dark system, and under a dark system with Light chosen; in each, a token
// really has the value of the theme, nothing logs an error, and the text of the page keeps a contrast of 4.5 (WCAG AA).
const THEMES = { light: "#f6f6fb", dark: "#12121c" };
const token = (target) => target.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--bg").trim());

// Text and its background, in the page as it is: every pair that shows must have a contrast of 4.5 or more.
const lowContrast = (target) =>
  target.evaluate(() => {
    const channels = (color) => color.match(/[\d.]+/g).map(Number);
    const luminance = ([r, g, b]) => {
      const lin = (v) => ((v /= 255) <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
      return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
    };
    const backgroundOf = (element) => {
      // The copy button sits on the code block, which is not its ancestor.
      const start = element.matches(".copy") ? element.closest(".code").querySelector("pre") : element;
      for (let node = start; node; node = node.parentElement) {
        const color = channels(getComputedStyle(node).backgroundColor);
        if (color.length < 4 || color[3] > 0.95) return color;
      }
      return [255, 255, 255];
    };
    const selectors = [
      "h1", ".hero .sub", ".privacy", ".top-links a", ".version", '.tabs [aria-selected="true"]', '.tabs [role="tab"][aria-selected="false"]',
      ".lead", ".status", ".filename strong", ".btn:not(.secondary):not(:disabled)", ".btn.secondary:not(:disabled)",
      ".preview-bar .seg-btn[aria-pressed='true']", ".preview-bar .seg-btn[aria-pressed='false']", ".side-tabs .seg-btn[aria-selected='false']",
      ".info-section h4", ".facts dt", ".facts dd", ".tag.insertion", ".tag.deletion", ".op h4", ".op-about", ".op-form label", ".op-form input",
      ".op-form select", ".code code", ".copy", ".op-note:not([hidden])", ".group", ".foot", ".install p", ".sample-about", ".thumb span",
    ];
    const failures = [];
    for (const selector of selectors) {
      for (const element of [...document.querySelectorAll(selector)].slice(0, 3)) {
        if (!element.offsetParent || !element.textContent.trim()) continue;
        const style = getComputedStyle(element);
        const text = channels(style.color);
        const background = backgroundOf(element);
        const alpha = text.length > 3 ? text[3] : 1;
        const mixed = [0, 1, 2].map((at) => text[at] * alpha + background[at] * (1 - alpha));
        const light = Math.max(luminance(mixed), luminance(background));
        const dark = Math.min(luminance(mixed), luminance(background));
        const ratio = (light + 0.05) / (dark + 0.05);
        if (ratio < 4.5) failures.push(`${selector}: ${ratio.toFixed(2)} (${style.color} on rgb(${background.slice(0, 3)}))`);
      }
    }
    return failures;
  });

async function themePass(label, forced) {
  const scheme = await browser.newContext({ colorScheme: "dark" });
  // A stored choice is there before the page loads, as it is for a visitor who chose it on an earlier visit.
  if (forced) await scheme.addInitScript((choice) => { try { localStorage.setItem("oxoffice-theme", choice); } catch { /* no storage */ } }, forced);
  const view = await scheme.newPage();
  watch(view);
  await view.goto(origin);
  await wired(view);
  const chosen = forced ?? "dark";
  assert.equal(await token(view), THEMES[chosen], `${label}: the tokens are the ${chosen} ones`);
  assert.equal(await view.evaluate(() => document.documentElement.getAttribute("data-theme")), forced ?? null);
  assert.equal(await view.getAttribute(sel("theme", forced ?? "system"), "aria-pressed"), "true");
  // The flow: a sample, a call that makes tracked changes, a page drawn.
  await view.click(sel("docx", "sample-report"));
  await view.waitForFunction(() => /is open/.test(document.querySelector('[data-testid="docx-status"]').textContent), null, { timeout: 120_000 });
  await view.click(sel("docx", "op-compare"));
  await view.waitForFunction(() => /tracked changes/.test(document.querySelector('[data-testid="docx-status"]').textContent), null, { timeout: 60_000 });
  assert.ok(await view.evaluate(() => document.querySelector('[data-testid="docx-page"]').naturalWidth > 0), "a page is drawn");
  // The paper stays white, on a darker surround in the dark theme.
  assert.equal(await view.evaluate(() => getComputedStyle(document.querySelector('[data-testid="docx-page"]')).backgroundColor), "rgb(255, 255, 255)");
  assert.deepEqual(await lowContrast(view), [], `${label}: text with a contrast under 4.5`);
  console.log(`   ${label}: the tokens of the ${chosen} theme, the text keeps a contrast of 4.5 or more`);
  return { scheme, view };
}

{
  // The script that applies a stored choice is the first of the head and blocks (no defer, no module): it runs before
  // the first paint, so there is no flash of the other theme.
  const probe = await browser.newPage();
  await probe.goto(origin);
  const first = await probe.evaluate(() => {
    const script = document.head.querySelector("script");
    return { src: script?.getAttribute("src"), type: script?.type, defer: script?.defer, async: script?.async };
  });
  assert.match(first.src, /^theme\.js/);
  assert.ok(first.type !== "module" && !first.defer && !first.async, "theme.js blocks, so it runs before the first paint");
  await probe.close();

  // A dark system, nothing chosen: the dark tokens, and the switch walks through the three choices.
  const { scheme, view } = await themePass("a dark system", null);
  await view.click(sel("theme", "light"));
  assert.equal(await token(view), THEMES.light);
  assert.equal(await view.evaluate(() => localStorage.getItem("oxoffice-theme")), "light");
  await view.reload();
  await wired(view);
  assert.equal(await token(view), THEMES.light, "the choice is remembered");
  await view.click(sel("theme", "system"));
  assert.equal(await token(view), THEMES.dark, "System follows the dark system again");
  assert.equal(await view.evaluate(() => localStorage.getItem("oxoffice-theme")), null);
  await view.click(sel("theme", "dark"));
  assert.equal(await token(view), THEMES.dark);
  assert.equal(await view.evaluate(() => document.documentElement.getAttribute("data-theme")), "dark");
  await scheme.close();

  // The visitor chose Light on a dark system.
  const forced = await themePass("Light chosen on a dark system", "light");
  await forced.scheme.close();

  // Without storage the page works: the switch holds for the visit.
  const bare = await browser.newContext({ colorScheme: "light" });
  await bare.addInitScript(() => {
    Object.defineProperty(window, "localStorage", { get() { throw new Error("no storage"); } });
  });
  const plain = await bare.newPage();
  watch(plain);
  await plain.goto(origin);
  await wired(plain);
  await plain.click(sel("theme", "dark"));
  assert.equal(await token(plain), THEMES.dark, "the switch works without storage");
  await bare.close();
}

await browser.close();
server.close();
assert.deepEqual(problems, [], "no console error, no failed request, no request that leaves the site");
console.log("ok  the demo page: samples, preview, info, every call, downloads, and the checks of its safety");
