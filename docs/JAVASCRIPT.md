# JavaScript package and demo page

```bash
python3 scripts/build_js_package.py       # the JavaScript package: target/js-package/oxoffice-<version>.tgz
python3 scripts/js_package_smoke.py       # install that tarball in an empty project, run it in Node.js
                                          # (--reference-cli target/debug/oxoffice also compares the PDFs with the native build)
python3 scripts/js_site.py --python .venv/bin/python   # the demo page (site/) with that tarball and its samples: target/site
python3 -m http.server -d target/site     # preview it at http://localhost:8000
python3 scripts/js_demo_check.py --channel chrome   # open it in a browser and use every button (see below)
```

- The JavaScript package (`oxoffice-{docx,pptx,xlsx}-wasm`, built for
  `wasm32-unknown-unknown`) needs `wasm-bindgen-cli` of the version in
  `Cargo.lock`, `wasm-opt` (binaryen) and `npm` on PATH; the build takes
  several minutes (`--no-opt` skips `wasm-opt`). The bindings only call the
  facades. See [the spec](../specs/2026-12-01-javascript-package-and-demo.md).
- The demo page is `site/`: plain ES modules, no framework and no build step.
  It is a library for programs and AI agents shown in a browser: pick a
  sample (or your own file), see it rendered with what the library knows
  about it, and run the calls of the cards; the code of a card is the text
  that runs (a function made from it), so it cannot drift from what the page
  does. `scripts/js_site.py` assembles it into `target/site`, which is what
  GitHub Pages serves: the page, the package unpacked under `oxoffice-<id>/`, and
  the sample files, which `scripts/js_demo_samples.py` makes with the Python
  package (`--python` names an interpreter that has `oxoffice`:
  `maturin develop` in a virtual environment, or a release wheel; no sample
  is committed). Edit the page, reload, and run `scripts/js_site.py` again only
  when the package or a sample changes. Every build has an id (a hash of what
  it is made of), which is in the name of every file a browser could mix up
  with one of an earlier build: the package folder, the page's modules and
  stylesheet (`?v=<id>`) and the files beside the page; each file's
  modification time is the time of the build (npm pack dates its files 1985,
  and a server that answers "not modified" by date kept an old glue file
  beside a new `.wasm`). Preview: `python3 -m http.server -d
  target/site`.
- `scripts/js_demo_check.py` serves that folder and opens it in Chromium
  through Playwright (`playwright-core`, locked by
  `scripts/js_demo_check/package-lock.json` and installed with `npm ci
  --ignore-scripts`; it needs a Chromium: `--channel chrome` for an installed
  Chrome, `--executable PATH`, or Playwright's own after `npx playwright
  install chromium`). In each tab it loads every sample, runs every card (the
  preview is drawn again, the info follows), downloads the file and the PDF
  and opens the file again. It fails on a console error, a failed request or a
  request that leaves the site (nothing of the page may come from a CDN), and
  it checks the progress of the downloads, the busy state of each action, that
  text from a document is shown as text and never as HTML, that the content
  security policy of the page refuses a connection outside the site, that a
  module that does not load says so, that a site rebuilt under a browser that
  kept the old one never mixes the two builds (the server answers "not
  modified" to everything; the old page says it is out of date), and that a
  390 px screen does not scroll sideways in any tab. `--browser webkit --smoke
  --install-browser` runs a short check in Playwright's WebKit (Safari's
  engine), by hand only (it downloads that browser; Playwright's WebKit runs on
  Ubuntu 24.04, not the newest image): CI and the release dropped it, its
  browser crashed or stalled too often for a check of the page alone. The page
  has a dark theme: the colours are custom properties on `:root`, redefined under
  `prefers-color-scheme: dark` and for `data-theme="dark"`; the switch in the header (System, Light, Dark) is
  remembered in localStorage and applied by `site/theme.js`, a blocking script loaded first (an inline one is
  not allowed by the content security policy), so there is no flash. The check runs the flow under a dark
  system and with Light chosen, and asserts a token switched and the text keeps a contrast of 4.5.
- The wasm crates leave the `svg` feature of `oxoffice-pptx` and `oxoffice-docx` off: an SVG
  picture is refused with the format named, and an SVG-only picture is reported as left out of a
  render. The size cost of resvg was not measured; turn the feature on there only after measuring.
- CI builds the package, runs the smoke test against the CLI and the browser
  checks in four jobs (see [CI.md](CI.md)). A pull request runs them
  when its change touches the package or the page directly (the list is
  `scripts/js_package_inputs.py`: the three `*-wasm` crates, `oxoffice-wasm-support` and the font files),
  `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`,
  `scripts/*js*`, `site/`, the `js-tools` or `pinned-rust` action, or `ci.yml`, `pages.yml` or
  `release.yml`; any other pull request only compiles the bindings for wasm32 (the `checks` job), so a change to a
  crate they depend on is run through the module on `main`;
  every push to `main` and every dispatch runs them, and the
  release runs the same checks in one job ([RELEASE.md](RELEASE.md)).
