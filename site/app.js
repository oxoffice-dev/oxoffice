// The demo page: tabs, and the loading of the package that sits in ./oxoffice/ (the build the release attached as a
// tarball, copied here by scripts/js_site.py). Plain ES modules, no framework, nothing fetched from another origin.

import { Panel } from "./panel.js";
import docx from "./docx.js";
import pptx from "./pptx.js";
import xlsx from "./xlsx.js";

const PACKAGE = new URL("./oxoffice/", import.meta.url);

/** Reads a response body chunk by chunk, calling `onBytes(total so far)`, and gives the bytes. */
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

const app = {
  version: "unknown",
  modules: new Map(),
  fonts: null,

  /** Imports the module of a format and starts it from a `.wasm` fetched here, so that the download can be shown. */
  loadFormat(id, onBytes) {
    if (!this.modules.has(id)) {
      this.modules.set(
        id,
        (async () => {
          const [mod, response] = await Promise.all([
            import(new URL(`${id}/index.js`, PACKAGE)),
            fetch(new URL(`${id}/glue_bg.wasm`, PACKAGE)),
          ]);
          if (!response.ok) throw new Error(`could not load the ${id} module: ${response.status} ${response.statusText}`);
          await mod.default({ module_or_path: await readWithProgress(response, onBytes) });
          return mod;
        })(),
      );
      this.modules.get(id).catch(() => this.modules.delete(id));
    }
    return this.modules.get(id);
  },

  /** `await loadFonts()` once for the page, the first time a render needs it, with the progress of the font files. */
  ensureFonts(onFraction) {
    this.fonts ??= (async () => {
      const { loadFonts } = await import(new URL("fonts/index.js", PACKAGE));
      // loadFonts() fetches the manifest and then every font file: watch those fetches to count the bytes.
      const realFetch = window.fetch;
      let total = 0;
      const received = new Map(); // font file -> bytes read so far
      window.fetch = async (input, init) => {
        const response = await realFetch(input, init);
        const url = String(input instanceof Request ? input.url : input);
        if (url.endsWith("/fonts/manifest.json")) {
          total = (await response.clone().json()).fonts.reduce((sum, font) => sum + font.bytes, 0);
        } else if (url.includes("/fonts/")) {
          readWithProgress(response.clone(), (n) => {
            received.set(url, n);
            const sum = [...received.values()].reduce((a, b) => a + b, 0);
            if (total) onFraction(Math.min(1, sum / total));
          });
        }
        return response;
      };
      try {
        onFraction(0);
        await loadFonts();
      } finally {
        window.fetch = realFetch;
      }
    })();
    this.fonts.catch(() => {
      this.fonts = null;
    });
    return this.fonts;
  },
};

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
  try {
    const response = await fetch(new URL("package.json", PACKAGE));
    app.version = (await response.json()).version;
  } catch {
    return;
  }
  document.querySelector('[data-testid="version"]').textContent = `v${app.version}`;
  document.querySelector('[data-role="version-foot"]').textContent = `v${app.version}`;
  const file = `https://github.com/oxoffice-dev/oxoffice/releases/download/v${app.version}/oxoffice-${app.version}.tgz`;
  document.querySelector('[data-role="install"]').textContent = `npm install ${file}`;
}

showVersion();
select(location.hash.slice(1));
