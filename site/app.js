// The demo page: tabs, and the loading of the package that sits in ./oxoffice/ (the build the release attached as a
// tarball, copied here by scripts/js_site.py). Plain ES modules, no framework, nothing fetched from another origin.

import { Panel } from "./panel.js";
import docx from "./docx.js";
import pptx from "./pptx.js";
import xlsx from "./xlsx.js";

const PACKAGE = new URL("./oxoffice/", import.meta.url);

/**
 * Reads a response body chunk by chunk, calling `onBytes(bytes so far)`, and gives the bytes. The count is of the
 * bytes after the browser decoded them (gzip), which is what the sizes of sizes.json and of the font manifest are.
 */
async function readWithProgress(response, onBytes) {
  const chunks = [];
  let total = 0;
  const reader = response.body.getReader();
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    chunks.push(value);
    total += value.length;
    onBytes(total);
  }
  const bytes = new Uint8Array(total);
  let at = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, at);
    at += chunk.length;
  }
  return bytes;
}

/**
 * How many bytes the body will have once decoded: Content-Length when the response is not content-encoded (a plain
 * server, python3 -m http.server), else the size recorded at build time in sizes.json (GitHub Pages sends gzip, and
 * its Content-Length counts the compressed bytes), else unknown (null).
 */
function expectedBytes(response, recorded) {
  const length = Number(response.headers.get("content-length"));
  if (!response.headers.get("content-encoding") && length > 0) return length;
  return recorded ?? null;
}

const app = {
  version: "unknown",
  sizes: null, // { modules: { docx: bytes, ... }, fonts: bytes }, written by scripts/js_site.py
  modules: new Map(),
  fonts: null,
  fontState: { received: 0, total: null },
  fontListeners: new Set(),
  fontsReady: false,

  /** The version of the package and the sizes of its files, which the progress bars need before the first download. */
  async loadMeta() {
    try {
      this.version = (await (await fetch(new URL("package.json", PACKAGE))).json()).version;
    } catch {
      // The page says "unknown".
    }
    try {
      this.sizes = await (await fetch(new URL("./sizes.json", import.meta.url))).json();
    } catch {
      // Without sizes, a gzipped download shows its bytes and no percentage.
    }
  },

  /**
   * Imports the module of a format, downloads its `.wasm` with `onProgress(received, total)` (total null when it is
   * not known), and starts the module from those bytes: `init` takes them as `module_or_path`.
   */
  loadFormat(id, onProgress) {
    if (!this.modules.has(id)) {
      this.modules.set(
        id,
        (async () => {
          await this.meta;
          const [mod, response] = await Promise.all([
            import(new URL(`${id}/index.js`, PACKAGE)),
            fetch(new URL(`${id}/glue_bg.wasm`, PACKAGE)),
          ]);
          if (!response.ok) throw new Error(`could not load the ${id} module: ${response.status} ${response.statusText}`);
          const total = expectedBytes(response, this.sizes?.modules?.[id]);
          onProgress(0, total);
          const bytes = await readWithProgress(response, (received) => onProgress(received, total));
          onProgress(bytes.length, bytes.length);
          await mod.default({ module_or_path: bytes });
          return mod;
        })(),
      );
      this.modules.get(id).catch(() => this.modules.delete(id));
    }
    return this.modules.get(id);
  },

  /**
   * `await loadFonts()` once for the page, the first time a render needs it. The package's loader takes a function
   * that reads each of its files (`loadFontsWith`, in fonts/core.js, the module `oxoffice/fonts` itself is built on:
   * the same instance, so the formats started from the page are given the fonts): the page reads them here, with
   * the progress of all the files together, `onProgress(received, total)`. Many callers share one download.
   */
  ensureFonts(onProgress) {
    if (this.fontsReady) return Promise.resolve();
    this.fontListeners.add(onProgress);
    onProgress(this.fontState.received, this.fontState.total);
    this.fonts ??= (async () => {
      await this.meta;
      const { loadFontsWith } = await import(new URL("fonts/core.js", PACKAGE));
      const received = new Map(); // file -> bytes read so far
      const report = () => {
        const sum = [...received.values()].reduce((a, b) => a + b, 0);
        this.fontState = { received: sum, total: this.fontState.total };
        for (const listener of this.fontListeners) listener(sum, this.fontState.total);
      };
      const read = async (name) => {
        const response = await fetch(new URL(`fonts/${name}`, PACKAGE));
        if (!response.ok) throw new Error(`could not load the font file ${name}: ${response.status} ${response.statusText}`);
        if (name === "manifest.json") {
          // The manifest says how big the fonts are; its own bytes are not part of the bar.
          const bytes = await readWithProgress(response, () => {});
          const sum = JSON.parse(new TextDecoder().decode(bytes)).fonts.reduce((total, font) => total + font.bytes, 0);
          this.fontState = { received: 0, total: this.sizes?.fonts ?? sum };
          report();
          return bytes;
        }
        return readWithProgress(response, (n) => {
          received.set(name, n);
          report();
        });
      };
      await loadFontsWith(read);
      const total = this.fontState.total ?? this.fontState.received;
      this.fontState = { received: total, total };
      for (const listener of this.fontListeners) listener(total, total);
      this.fontsReady = true;
    })();
    this.fonts.catch(() => {
      this.fonts = null;
      this.fontListeners.clear();
    });
    return this.fonts;
  },
};
app.meta = app.loadMeta();

const panels = new Map();
const panelsRoot = document.getElementById("panels");
for (const format of [docx, pptx, xlsx]) {
  const panel = new Panel(format, app);
  panels.set(format.id, panel);
  panelsRoot.append(panel.root);
}

function select(id) {
  if (!panels.has(id)) id = "docx";
  for (const tab of document.querySelectorAll('[role="tab"]')) {
    const on = tab.dataset.format === id;
    tab.setAttribute("aria-selected", String(on));
    tab.tabIndex = on ? 0 : -1;
  }
  for (const [name, panel] of panels) panel.root.hidden = name !== id;
  history.replaceState(null, "", `#${id}`);
  panels.get(id).show();
}

for (const tab of document.querySelectorAll('[role="tab"]')) {
  tab.addEventListener("click", () => select(tab.dataset.format));
  tab.addEventListener("keydown", (event) => {
    const tabs = [...document.querySelectorAll('[role="tab"]')];
    const at = tabs.indexOf(tab) + (event.key === "ArrowRight" ? 1 : event.key === "ArrowLeft" ? -1 : 0);
    if (at !== tabs.indexOf(tab) && tabs[at]) {
      tabs[at].focus();
      select(tabs[at].dataset.format);
    }
  });
}

// The version of the build in this page: written beside the modules by the package, and shown everywhere.
async function showVersion() {
  await app.meta;
  if (app.version === "unknown") return;
  document.querySelector('[data-testid="version"]').textContent = `v${app.version}`;
  document.querySelector('[data-role="version-foot"]').textContent = `v${app.version}`;
  const file = `https://github.com/oxoffice-dev/oxoffice/releases/download/v${app.version}/oxoffice-${app.version}.tgz`;
  document.querySelector('[data-role="install"]').textContent = `npm install ${file}`;
}

showVersion();
select(location.hash.slice(1));
