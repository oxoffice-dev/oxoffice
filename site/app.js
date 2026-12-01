// The demo page: tabs, and the loading of the package that sits in ./oxoffice-<build>/ (the build the release attached
// as a tarball, copied here by scripts/js_site.py, in a folder named by the build). Plain ES modules, no framework,
// nothing fetched from another origin.

import { BUILD, asset } from "./build.js";
import { Workspace } from "./workspace.js";
import docx from "./docx.js";
import pptx from "./pptx.js";
import xlsx from "./xlsx.js";

const PACKAGE = new URL(`./oxoffice-${BUILD}/`, import.meta.url);

/** What went wrong, as a browser words it: its name and message (Safari's are short, the name says most). */
export const describe = (error) => (error instanceof Error ? `${error.name}: ${error.message}` : String(error));

/**
 * Reads a response body chunk by chunk, calling `onBytes(bytes so far)`, and gives the bytes. The count is of the
 * bytes after the browser decoded them (gzip), which is what the sizes of sizes.json and of the font manifest are.
 * A browser that cannot stream a body gives it whole, with the count at the end.
 */
async function readWithProgress(response, onBytes) {
  if (typeof response.body?.getReader !== "function") {
    const bytes = new Uint8Array(await response.arrayBuffer());
    onBytes(bytes.length);
    return bytes;
  }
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
  build: null, // { version, commit }, written by scripts/js_site.py
  samples: null, // { docx: [{ file, title, about }], ... }, written by scripts/js_demo_samples.py
  modules: new Map(),
  fonts: null,
  fontState: { received: 0, total: null },
  fontListeners: new Set(),
  fontsReady: false,
  outdated: false, // this page is not the build the site serves now

  /** The version of the package and the sizes of its files, which the progress bars need before the first download. */
  async loadMeta() {
    try {
      this.version = (await (await fetch(new URL("package.json", PACKAGE))).json()).version;
    } catch {
      // The page says "unknown".
    }
    try {
      this.sizes = await (await fetch(asset("./sizes.json"))).json();
    } catch {
      // Without sizes, a gzipped download shows its bytes and no percentage.
    }
    try {
      this.build = await (await fetch(asset("./build.json"))).json();
    } catch {
      // The footer shows the version alone.
    }
    // A page kept by the browser (or by a cache in front of the site) from before the last deploy asks for files that
    // are gone, or that are not the ones it was made for: ask the site, never the cache, which build it is now.
    try {
      const latest = await (await fetch(new URL("./build.json", import.meta.url).href, { cache: "no-store" })).json();
      if (latest.id && latest.id !== BUILD) this.outdated = true;
    } catch {
      // Offline, or a server without the file: nothing to compare.
    }
    try {
      this.samples = await (await fetch(asset("./samples/index.json"))).json();
    } catch {
      // Without samples, the page offers the choice of a file alone.
    }
  },

  /**
   * Imports the module of a format, downloads its `.wasm` with `onProgress(received, total)` (total null when it is
   * not known), and starts the module from those bytes: `init` takes them as `module_or_path`. Each step says which
   * it was when it fails, with the browser's own words (`describe`), so a page that cannot go on says why.
   */
  loadFormat(id, onProgress) {
    if (!this.modules.has(id)) {
      const step = async (what, work) => {
        try {
          return await work();
        } catch (error) {
          throw new Error(`could not ${what} the ${id} module (${describe(error)})`);
        }
      };
      this.modules.set(
        id,
        (async () => {
          await this.meta;
          const mod = await step("load the code of", () => import(new URL(`${id}/index.js`, PACKAGE).href));
          const bytes = await step("download", async () => {
            const response = await fetch(new URL(`${id}/glue_bg.wasm`, PACKAGE).href);
            if (!response.ok) throw new Error(`${response.status} ${response.statusText}`);
            const total = expectedBytes(response, this.sizes?.modules?.[id]);
            onProgress(0, total);
            const received = await readWithProgress(response, (n) => onProgress(n, total));
            onProgress(received.length, received.length);
            return received;
          });
          await step("start", () => mod.default({ module_or_path: bytes }));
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
      const { loadFontsWith } = await import(new URL("fonts/core.js", PACKAGE).href);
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

await app.meta;

const panels = new Map();
const panelsRoot = document.getElementById("panels");
for (const format of [docx, pptx, xlsx]) {
  const panel = new Workspace(format, app);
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
function showVersion() {
  if (app.version === "unknown") return;
  document.querySelector('[data-testid="version"]').textContent = `v${app.version}`;
  document.querySelector('[data-role="version-foot"]').textContent = `v${app.version}`;
  if (app.build?.commit) document.querySelector('[data-role="build-foot"]').textContent = `(commit ${String(app.build.commit).slice(0, 7)})`;
  const file = `https://github.com/oxoffice-dev/oxoffice/releases/download/v${app.version}/oxoffice-${app.version}.tgz`;
  document.querySelector('[data-role="install"]').textContent = `npm install ${file}`;
}

// The colour theme: System (no `data-theme`, the page follows the system), Light or Dark, remembered in localStorage
// when the browser lets it (theme.js applies the choice before the first paint; here is the switch).
function showTheme(choice) {
  for (const button of document.querySelectorAll("[data-theme-choice]")) {
    button.setAttribute("aria-pressed", String(button.dataset.themeChoice === choice));
  }
}

function setTheme(choice) {
  const root = document.documentElement;
  if (choice === "light" || choice === "dark") root.setAttribute("data-theme", choice);
  else root.removeAttribute("data-theme");
  try {
    if (choice === "light" || choice === "dark") localStorage.setItem("oxoffice-theme", choice);
    else localStorage.removeItem("oxoffice-theme");
  } catch {
    // No storage: the choice holds for this visit.
  }
  showTheme(choice);
}

showTheme(document.documentElement.getAttribute("data-theme") ?? "system");
for (const button of document.querySelectorAll("[data-theme-choice]")) {
  button.addEventListener("click", () => setTheme(button.dataset.themeChoice));
}

showVersion();
select(location.hash.slice(1));

// Whatever throws and nothing catches is shown where the visitor looks, not left in a console: the status line of the
// tab in view.
/** The page is older than the site: say so where the visitor looks, with the way out. */
function showOutdated() {
  for (const panel of panels.values()) {
    panel.notice("This page is out of date: the site was updated since it was loaded.", "Reload", () => location.reload());
  }
}
if (app.outdated) showOutdated();

function showFailure(reason) {
  const panel = panels.get(location.hash.slice(1)) ?? panels.get("docx");
  panel?.say(`Something went wrong: ${describe(reason)}`, "error");
}
window.addEventListener("error", (event) => showFailure(event.error ?? event.message));
window.addEventListener("unhandledrejection", (event) => showFailure(event.reason));
