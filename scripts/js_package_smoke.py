"""Install the packed JavaScript package into an empty project and use it from Node.js.

    python3 scripts/js_package_smoke.py [oxoffice-X.Y.Z.tgz] [--reference-cli PATH]

Without a tarball it takes the one that scripts/build_js_package.py wrote into target/js-package. It makes a temporary
project, installs the tarball with `npm install` as a user would (a file path stands for the release URL), and runs
there scripts/js_package_smoke.mjs (Node.js entries: for each format, make or open a small file, edit it, save it,
render it to a PDF that starts with `%PDF` and to page images, with the fonts loaded once and only by a render) and
scripts/js_package_smoke_browser.mjs (the browser entries, with a `fetch` that serves the package).

It first holds the packed fonts to the native list (cargo run -p oxoffice-layout --example bundled_font_files): the
manifest names the same files in the same order, and each file is the crate's. With --reference-cli, the path of a native `oxoffice` executable (cargo build -p oxoffice-cli), the first script also
checks that the PDF of each format is byte for byte the PDF that executable makes with the fonts embedded in it. With
--native-fonts, a file that example printed earlier is read instead of running it: CI makes it in the job that builds the
CLI, so the job of the smoke test needs no Rust build (specs/2026-12-01-parallel-javascript-builds.md). The release workflow runs it on the tarball it is about to attach (specs/2026-12-01-javascript-package-and-demo.md). The
script is Python's standard library only.
"""

import argparse
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LAYOUT_FONTS = ROOT / "crates" / "oxoffice-layout" / "fonts"


def native_font_list(listing=None):
    """The bundled fonts as the native side lists them, `(family, file)` in the order its font database is built in: the
    output of the example, run here unless `listing` is a file it was written to earlier."""
    if listing is not None:
        out = listing.read_text(encoding="utf-8")
    else:
        out = subprocess.run(
            ["cargo", "run", "--quiet", "-p", "oxoffice-layout", "--example", "bundled_font_files"],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=True,
        ).stdout
    return out, [(font["family"], font["file"]) for font in json.loads(out)["fonts"]]


def check_font_files(package, expected):
    """The packed fonts are the native ones: the manifest lists the same files in the same order (a font dropped or two
    swapped is the output of every render that draws with them), and each file is the file of the crate."""
    fonts = package / "fonts"
    manifest = json.loads((fonts / "manifest.json").read_text(encoding="utf-8"))["fonts"]
    packed = [(font["family"], font["file"]) for font in manifest]
    if packed != expected:
        sys.exit(f"the font manifest of the package is not the native list, in the same order:\n packed {packed}\n native {expected}")
    on_disk = sorted(path.name for path in fonts.glob("*.ttf"))
    if on_disk != sorted(file for _, file in expected):
        sys.exit("the font files of the package are not the files the native list names")
    for _, file in expected:
        if (fonts / file).read_bytes() != (LAYOUT_FONTS / file).read_bytes():
            sys.exit(f"{file} of the package is not the file of oxoffice-layout")
    for font in manifest:
        if font["bytes"] != (fonts / font["file"]).stat().st_size:
            sys.exit(f"the manifest gives {font['bytes']} bytes for {font['file']}")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("tarball", nargs="?", type=Path, help="the packed package (default: the newest in target/js-package)")
    parser.add_argument("--reference-cli", type=Path, help="a native oxoffice executable to compare the PDFs with")
    parser.add_argument(
        "--native-fonts",
        type=Path,
        help="the output of `cargo run -p oxoffice-layout --example bundled_font_files`, written earlier (default: run it)",
    )
    args = parser.parse_args()
    if args.tarball:
        tarball = args.tarball.resolve()
    else:
        found = sorted((ROOT / "target" / "js-package").glob("oxoffice-*.tgz"))
        if not found:
            sys.exit("no tarball in target/js-package: run scripts/build_js_package.py first")
        tarball = found[-1]
    if not tarball.is_file():
        sys.exit(f"{tarball} is not a file")
    env = dict(os.environ)
    if args.reference_cli:
        if not args.reference_cli.is_file():
            sys.exit(f"{args.reference_cli} is not a file")
        env["OXOFFICE_REFERENCE_CLI"] = str(args.reference_cli.resolve())
    if args.native_fonts and not args.native_fonts.is_file():
        sys.exit(f"{args.native_fonts} is not a file")

    with tempfile.TemporaryDirectory(prefix="oxoffice-js-smoke-") as folder:
        project = Path(folder)
        (project / "package.json").write_text('{"name": "smoke", "private": true, "type": "module"}\n', encoding="utf-8")
        subprocess.run(["npm", "install", "--no-audit", "--no-fund", str(tarball)], cwd=project, check=True)
        listing, expected = native_font_list(args.native_fonts)
        check_font_files(project / "node_modules" / "oxoffice", expected)
        (project / "expected-fonts.json").write_text(listing, encoding="utf-8")
        env["OXOFFICE_EXPECTED_FONTS"] = str(project / "expected-fonts.json")
        subprocess.run(["node", "--version"], check=True)
        for name in ("js_package_smoke.mjs", "js_package_smoke_browser.mjs"):
            script = project / name
            script.write_text((ROOT / "scripts" / name).read_text(encoding="utf-8"), encoding="utf-8")
            subprocess.run(["node", str(script)], cwd=project, check=True, env=env)


if __name__ == "__main__":
    main()
