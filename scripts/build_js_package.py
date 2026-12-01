"""Build the JavaScript package: one npm package, `oxoffice`, with a WebAssembly module for each format.

    python3 scripts/build_js_package.py [--out DIR] [--no-opt] [--no-pack]

It compiles the three binding crates (`crates/oxoffice-{docx,pptx,xlsx}-wasm`) for `wasm32-unknown-unknown`, runs
`wasm-bindgen --target web` on each, shrinks the module with `wasm-opt`, and writes the package into DIR/package
(`target/js-package` by default): the subpath exports `oxoffice/docx`, `oxoffice/pptx` and `oxoffice/xlsx`, each with
its own `.wasm` loaded on demand, the TypeScript types, a README, the licence, and a `package.json` whose version is
the workspace's. Then `npm pack` writes `oxoffice-<version>.tgz` into DIR and the script prints the size of every
module, raw and gzipped, against its budget (specs/2026-12-01-javascript-package-and-demo.md).

The tools it needs on PATH: cargo with the `wasm32-unknown-unknown` target, `wasm-bindgen` of exactly the version in
Cargo.lock (`cargo install wasm-bindgen-cli --version X --locked`), `wasm-opt` (binaryen; unless --no-opt) and `npm`.
The script is Python's standard library only, as the other scripts of this folder are.
"""

import argparse
import gzip
import json
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

FORMATS = ("docx", "pptx", "xlsx")

# The size a module may reach, in MiB, raw and gzipped, by the spec; over it, the script fails.
BUDGET_MIB = {"docx": (21.0, 10.5), "pptx": (17.5, 9.0), "xlsx": (16.5, 8.8)}

# The binaryen the sizes of the spec were measured with.
WASM_OPT_VERSION = "132"

# What wasm-opt may use: the features rustc turns on for this target, nothing the runtimes lack.
WASM_OPT_FLAGS = [
    "-Oz",
    "--enable-bulk-memory",
    "--enable-nontrapping-float-to-int",
    "--enable-sign-ext",
    "--enable-mutable-globals",
    "--enable-multivalue",
    "--enable-reference-types",
]

# The Node entry: it starts the module at once, from the bytes next to it, so that `await init()` is a no-op there
# and the same code runs in Node and in a browser. A browser takes the default entry (index.js), which fetches the
# module by a URL relative to itself, as bundlers and `<script type="module">` both understand.
NODE_ENTRY = """\
import {{ readFileSync }} from "node:fs";
import {{ initSync }} from "./index.js";

initSync({{ module: readFileSync(new URL("./index_bg.wasm", import.meta.url)) }});

export * from "./index.js";
export {{ default }} from "./index.js";
"""

NODE_TYPES = """\
export * from "./index.js";
export {{ default }} from "./index.js";
"""

README = """\
# oxoffice

Word, PowerPoint and Excel files in the browser and in Node.js, from WebAssembly built from the Rust library: open
or make a file, edit it, read it, render it to PDF or to one image per page, and save it. Nothing leaves the machine.

oxoffice is not published to npm. Each release attaches this package as a file; install it by its URL:

```sh
npm install https://github.com/oxoffice-dev/oxoffice/releases/download/v{version}/oxoffice-{version}.tgz
```

(`pnpm add`, `yarn add` and `bun add` take the same URL.)

Each format is its own module, loaded when you import it: `oxoffice/docx`, `oxoffice/pptx` and `oxoffice/xlsx`.
Import only the ones you use, and only their `.wasm` file is fetched. Every module exports an `init` function (the
default export), and a class: `WasmDocument`, `WasmPresentation` or `WasmWorkbook`. Call `await init()` once before
the first use; in Node.js it does nothing, the module is ready when imported. Every call can throw an `Error` whose
message says what the file or the call got wrong.

Rendering uses the fonts bundled in the module, never the system's: the same file gives the same PDF and images on
every machine, and a character no bundled font has (most Chinese, Japanese and Korean text) is drawn as an empty
box.

## Word

```js
import init, {{ WasmDocument }} from "oxoffice/docx";

await init();
const doc = new WasmDocument(); // or WasmDocument.fromBytes(bytes)
doc.addHeading("Quarterly report", 1);
doc.addParagraph("Revenue grew by {{growth}}.");
doc.replacePlaceholder("{{growth}}", "12 %");
doc.addTable(2, 2);
doc.setTableCellText(0, 0, 0, "Region");

doc.getText(); // the text of the document
const pdf = doc.toPdf(); // Uint8Array
const png = doc.renderPage(0, 150); // page 0 as a PNG, 150 dpi
const docx = doc.toBytes();
```

## PowerPoint

```js
import init, {{ WasmPresentation }} from "oxoffice/pptx";

await init();
const deck = new WasmPresentation(); // or WasmPresentation.fromBytes(bytes)
deck.addSlide(6); // from the layout at index 6 (see layoutCount, layoutName)
deck.addTextBox(0, "Hello", 1, 1, 6, 1); // slide, text, left, top, width, height in inches

deck.slideText(0);
const pdf = deck.toPdf();
const pngs = deck.renderAllPages(96); // an array of Uint8Array, one per slide
const pptx = deck.toBytes();
```

## Excel

```js
import init, {{ WasmWorkbook }} from "oxoffice/xlsx";

await init();
const book = new WasmWorkbook(); // or WasmWorkbook.fromBytes(bytes)
book.setValue("Sheet1", "A1", 40);
book.setValue("Sheet1", "A2", 2);
book.setFormula("Sheet1", "A3", "SUM(A1:A2)");
book.recalculate();

book.getValue("Sheet1", "A3"); // 42
const pdf = book.toPdf();
const pngs = book.renderAllPages(96);
const xlsx = book.toBytes();
```

## In a browser

A bundler such as Vite finds the `.wasm` file by the URL the module builds from its own; with Vite, leave the
package out of dependency pre-bundling (`optimizeDeps: {{ exclude: ["oxoffice"] }}`). From a page with no bundler,
import the module from a URL that sends CORS headers, such as the versioned build on the project's GitHub Pages site.

Licence: MIT. See LICENSE and NOTICE.
"""


def run(command, **kwargs):
    print("+", " ".join(str(part) for part in command), flush=True)
    subprocess.run(command, check=True, **kwargs)


def workspace_version():
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    section = re.search(r"^\[workspace\.package\]\n(.*?)(?=^\[)", text, re.S | re.M)
    return re.search(r'^version\s*=\s*"([^"]+)"', section.group(1), re.M).group(1)


def locked_wasm_bindgen():
    lock = (ROOT / "Cargo.lock").read_text(encoding="utf-8")
    return re.search(r'name = "wasm-bindgen"\nversion = "([^"]+)"', lock).group(1)


def need(tool, hint):
    path = shutil.which(tool)
    if path is None:
        sys.exit(f"{tool} is not on PATH: {hint}")
    return path


def check_tools(optimise):
    need("cargo", "install Rust, with `rustup target add wasm32-unknown-unknown`")
    need("npm", "install Node.js")
    wanted = locked_wasm_bindgen()
    need("wasm-bindgen", f"cargo install wasm-bindgen-cli --version {wanted} --locked")
    found = subprocess.run(["wasm-bindgen", "--version"], capture_output=True, text=True, check=True).stdout.split()[1]
    if found != wanted:
        sys.exit(f"wasm-bindgen {found} is on PATH, Cargo.lock has {wanted}: cargo install wasm-bindgen-cli --version {wanted} --locked --force")
    if optimise:
        need("wasm-opt", "install binaryen (npm install -g binaryen, or your package manager), or pass --no-opt")
        found = subprocess.run(["wasm-opt", "--version"], capture_output=True, text=True, check=True).stdout
        if f"version {WASM_OPT_VERSION}" not in found:
            print(
                f"warning: wasm-opt is `{found.strip()}`, the sizes and budgets of the spec are those of binaryen "
                f"{WASM_OPT_VERSION}: a module over its budget may be the version's doing",
                file=sys.stderr,
            )


def mib(size):
    return size / (1024 * 1024)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--out", type=Path, default=ROOT / "target" / "js-package", help="where the package and the tarball go")
    parser.add_argument("--no-opt", action="store_true", help="skip wasm-opt (a larger module, for a quick local build)")
    parser.add_argument("--no-pack", action="store_true", help="write the package folder, no tarball")
    parser.add_argument("--no-budget", action="store_true", help="report the sizes, do not fail over the budget")
    args = parser.parse_args()
    optimise = not args.no_opt
    check_tools(optimise)
    version = workspace_version()

    run(
        ["cargo", "build", "--locked", "--profile", "wasm", "--target", "wasm32-unknown-unknown"]
        + [part for fmt in FORMATS for part in ("-p", f"oxoffice-{fmt}-wasm")],
        cwd=ROOT,
    )

    out = args.out.resolve()
    package = out / "package"
    if package.exists():
        shutil.rmtree(package)
    package.mkdir(parents=True)

    sizes = {}
    for fmt in FORMATS:
        folder = package / fmt
        built = ROOT / "target" / "wasm32-unknown-unknown" / "wasm" / f"oxoffice_{fmt}_wasm.wasm"
        run(["wasm-bindgen", "--target", "web", "--out-dir", folder, "--out-name", "index", built])
        module = folder / "index_bg.wasm"
        if optimise:
            run(["wasm-opt", *WASM_OPT_FLAGS, module, "-o", module])
        (folder / "node.js").write_text(NODE_ENTRY.format(), encoding="utf-8")
        (folder / "node.d.ts").write_text(NODE_TYPES.format(), encoding="utf-8")
        raw = module.stat().st_size
        sizes[fmt] = (raw, len(gzip.compress(module.read_bytes(), 9)))

    exports = {
        f"./{fmt}": {
            "types": f"./{fmt}/index.d.ts",
            "node": f"./{fmt}/node.js",
            "default": f"./{fmt}/index.js",
        }
        for fmt in FORMATS
    }
    for fmt in FORMATS:
        exports[f"./{fmt}/index_bg.wasm"] = f"./{fmt}/index_bg.wasm"
    manifest = {
        "name": "oxoffice",
        "version": version,
        "description": "Read, edit, render and save Word, PowerPoint and Excel files in the browser and in Node.js",
        "type": "module",
        "license": "MIT",
        "repository": {"type": "git", "url": "git+https://github.com/oxoffice-dev/oxoffice.git"},
        "homepage": "https://github.com/oxoffice-dev/oxoffice",
        "keywords": ["docx", "pptx", "xlsx", "word", "powerpoint", "excel", "wasm", "pdf"],
        "engines": {"node": ">=18"},
        "exports": exports,
        "files": [*FORMATS, "README.md", "LICENSE", "NOTICE"],
    }
    (package / "package.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    (package / "README.md").write_text(README.format(version=version), encoding="utf-8")
    for name in ("LICENSE", "NOTICE"):
        shutil.copy(ROOT / name, package / name)

    print()
    over = []
    for fmt, (raw, gz) in sizes.items():
        raw_budget, gz_budget = BUDGET_MIB[fmt]
        flag = "" if mib(raw) <= raw_budget and mib(gz) <= gz_budget else "  OVER BUDGET"
        if flag:
            over.append(fmt)
        print(f"{fmt}: {mib(raw):6.2f} MiB raw, {mib(gz):6.2f} MiB gzip (budget {raw_budget} / {gz_budget}){flag}")

    if not args.no_pack:
        run(["npm", "pack", "--pack-destination", out, package], cwd=out)
        print(f"\n{out / f'oxoffice-{version}.tgz'}")
    if over and not args.no_budget:
        sys.exit(f"over the size budget: {', '.join(over)}")


if __name__ == "__main__":
    main()
