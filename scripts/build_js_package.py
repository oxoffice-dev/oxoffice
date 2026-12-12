"""Build the JavaScript package: one npm package, `oxoffice`, with a WebAssembly module for each format.

    python3 scripts/build_js_package.py [--out DIR] [--no-opt] [--no-pack]

It compiles the three binding crates (`crates/oxoffice-{docx,pptx,xlsx}-wasm`) for `wasm32-unknown-unknown`, runs
`wasm-bindgen --target web` on each, shrinks the module with `wasm-opt`, and writes the package into DIR/package
(`target/js-package` by default): the subpath exports `oxoffice/docx`, `oxoffice/pptx` and `oxoffice/xlsx`, each with
its own `.wasm` loaded on demand, `oxoffice/fonts` with the font files the three share (the modules are built without
them, `oxoffice-layout` without its `bundled-fonts` feature) and the manifest that lists them in order, the
TypeScript types, a README, the licence, and a `package.json` whose version is the workspace's. The entries that tie
them together are the files of scripts/js_package/. Then `npm pack` writes `oxoffice-<version>.tgz` into DIR and the
script prints the size of every module and of the fonts, raw and gzipped, against their budgets
(specs/2026-12-01-javascript-package-and-demo.md).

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
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

FORMATS = ("docx", "pptx", "xlsx")

# The size a module may reach, in MiB, raw and gzipped, by the spec; over it, the script fails. "fonts" is the
# folder of font files, each gzipped on its own as a server sends it. Raised by about 0.4 MiB in December 2026: the
# modules grew normally since the first budgets (#837), and a budget is there to catch a regression in size, not a few KiB.
# docx raw raised to 14.8 when Word shapes took any preset (#1019): the preset definitions, about 0.4 MiB of XML text
# the pptx module already held, then 0.06 MiB gzipped.
BUDGET_MIB = {"docx": (14.8, 6.6), "pptx": (8.8, 4.5), "xlsx": (7.8, 4.2), "fonts": (9.2, 4.8)}

JS = ROOT / "scripts" / "js_package"
LAYOUT_FONTS = ROOT / "crates" / "oxoffice-layout" / "fonts"
BUNDLED_FONTS_SOURCE = ROOT / "crates" / "oxoffice-layout" / "src" / "bundled_fonts.rs"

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

def run(command, **kwargs):
    print("+", " ".join(str(part) for part in command), flush=True)
    subprocess.run(command, check=True, **kwargs)


def workspace_version():
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    section = re.search(r"^\[workspace\.package\]\n(.*?)(?=^\[)", text, re.S | re.M)
    return re.search(r'^version\s*=\s*"([^"]+)"', section.group(1), re.M).group(1)


def bundled_font_files():
    """The (family, file) of every bundled font, in the order of `bundled_font_files!` in oxoffice-layout, which is the
    order the font database is built in; the layout crate's tests check the list against the folder."""
    source = BUNDLED_FONTS_SOURCE.read_text(encoding="utf-8")
    block = source[source.index("bundled_font_files! {") :]
    block = block[: block.index("\n}\n")]
    fonts = re.findall(r'\("([^"]+)",\s*"([^"]+\.ttf)"\)', block)
    if not fonts:
        sys.exit(f"no font found in {BUNDLED_FONTS_SOURCE}")
    return fonts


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

    def module_sizes(fmt):
        folder = package / fmt
        built = ROOT / "target" / "wasm32-unknown-unknown" / "wasm" / f"oxoffice_{fmt}_wasm.wasm"
        run(["wasm-bindgen", "--target", "web", "--out-dir", folder, "--out-name", "glue", built])
        module = folder / "glue_bg.wasm"
        if optimise:
            run(["wasm-opt", *WASM_OPT_FLAGS, module, "-o", module])
        for name in ("index.js", "index.d.ts", "node.js", "node.d.ts"):
            shutil.copy(JS / "format" / name, folder / name)
        return module.stat().st_size, len(gzip.compress(module.read_bytes(), 9))

    # The three modules side by side: wasm-opt is most of this step, and no module waits for another.
    with ThreadPoolExecutor() as pool:
        sizes = dict(zip(FORMATS, pool.map(module_sizes, FORMATS)))

    # The fonts the three formats share: the files, their licences, and the manifest, in the order the layout crate
    # builds its font database in.
    fonts = package / "fonts"
    fonts.mkdir()
    for name in ("core.js", "index.js", "index.d.ts", "node.js", "node.d.ts"):
        shutil.copy(JS / "fonts" / name, fonts / name)
    listed = bundled_font_files()
    on_disk = sorted(path.name for path in LAYOUT_FONTS.glob("*.ttf"))
    if sorted(file for _, file in listed) != on_disk:
        sys.exit("the fonts listed in bundled_fonts.rs are not the font files of oxoffice-layout/fonts")
    # The licences, the notices and the records of the subsets the notices refer to travel with the fonts.
    for path in [
        *LAYOUT_FONTS.glob("*.ttf"),
        *LAYOUT_FONTS.glob("LICENSE-*"),
        *LAYOUT_FONTS.glob("NOTICE-*"),
        *LAYOUT_FONTS.glob("SUBSET-*.md"),
    ]:
        shutil.copy(path, fonts / path.name)
    manifest_fonts = [
        {"family": family, "file": file, "bytes": (fonts / file).stat().st_size} for family, file in listed
    ]
    (fonts / "manifest.json").write_text(json.dumps({"fonts": manifest_fonts}, indent=1) + "\n", encoding="utf-8")
    sizes["fonts"] = (
        sum(font["bytes"] for font in manifest_fonts),
        sum(len(gzip.compress((fonts / font["file"]).read_bytes(), 9)) for font in manifest_fonts),
    )

    exports = {
        f"./{name}": {
            "types": f"./{name}/index.d.ts",
            "node": f"./{name}/node.js",
            "default": f"./{name}/index.js",
        }
        for name in (*FORMATS, "fonts")
    }
    for fmt in FORMATS:
        exports[f"./{fmt}/glue_bg.wasm"] = f"./{fmt}/glue_bg.wasm"
    exports["./fonts/manifest.json"] = "./fonts/manifest.json"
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
        "files": [*FORMATS, "fonts", "README.md", "LICENSE", "NOTICE"],
    }
    (package / "package.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    readme = (JS / "README.md").read_text(encoding="utf-8").replace("@VERSION@", version)
    (package / "README.md").write_text(readme, encoding="utf-8")
    shutil.copy(ROOT / "LICENSE", package / "LICENSE")
    # The repository's NOTICE says where the licences of the fonts are in the repository; in the package they are in
    # fonts/.
    notice = (ROOT / "NOTICE").read_text(encoding="utf-8")
    where = "keep their own licences next to them, under crates/*/fonts/,\ncrates/*/assets/ and tools/gen-presets/."
    if where not in notice:
        sys.exit("NOTICE no longer says where the licences of the fonts are: update scripts/build_js_package.py")
    (package / "NOTICE").write_text(
        notice.replace(where, "keep their own licences next to them: those of the fonts are in fonts/ (LICENSE-*, NOTICE-*)."),
        encoding="utf-8",
    )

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
