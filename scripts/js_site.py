"""Assemble the demo site: the page of site/ with the JavaScript package inside it.

    python3 scripts/js_site.py [--package TARBALL_OR_FOLDER] [--out DIR] [--python PYTHON | --samples DIR]
                               [--commit SHA]

The package is the build a release attaches (`oxoffice-<version>.tgz`, from scripts/build_js_package.py) or its
`package` folder; by default the newest tarball in target/js-package. The site is written to DIR (target/site by
default): the page and its files at the root, and the package in the folder `oxoffice-<id>/` (an internal path of the
demo, not an address to import from). Serve it with `python3 -m http.server -d target/site`; GitHub Pages serves the same
folder (.github/workflows/pages.yml), so what the maintainer previews is what is deployed.

Every build has an id, a hash of everything it is made of. The id is in the name of every file a page can mix up with
the file of an earlier build: the package is `oxoffice-<id>/`, the page's modules, its stylesheet and the files beside
it (sizes, samples) are requested as `...?v=<id>` (this script writes the id into the imports and the references; see
site/build.js), and every file gets the time of the build as its modification time (npm pack gives its files the date
of 1985, and a server that answers "not modified" from that date keeps a changed file out of the browser's way for
good: an old glue file ran against a new `.wasm`). So a page never runs a file of one build beside a file of another;
a page older than the site finds that out (build.json, always fetched fresh) and says so.

`sizes.json` holds the size of each `.wasm` and of the fonts, for the progress bars of the downloads, and `build.json`
the id, the version and the commit the page shows in its footer. The sample files of the page are made here, with the
oxoffice Python package (scripts/js_demo_samples.py, run by the interpreter of --python, which must have `oxoffice`
installed: the wheel of the release, or `maturin develop`), and none is committed; --samples copies a folder of
samples already made instead. The script is Python's standard library only.
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SITE = ROOT / "site"
LOGO = ROOT / "assets" / "logo.svg"
SAMPLES_SCRIPT = ROOT / "scripts" / "js_demo_samples.py"

# What the page needs from the package.
REQUIRED = ["package.json", "docx/index.js", "docx/glue_bg.wasm", "pptx/index.js", "pptx/glue_bg.wasm",
            "xlsx/index.js", "xlsx/glue_bg.wasm", "fonts/index.js", "fonts/manifest.json"]


def default_package():
    found = sorted((ROOT / "target" / "js-package").glob("oxoffice-*.tgz"))
    if not found:
        sys.exit("no tarball in target/js-package: run scripts/build_js_package.py first, or pass --package")
    return found[-1]


def unpack(package, scratch):
    """The folder that holds package.json: the folder itself, or `package/` inside the tarball (npm pack's layout)."""
    if package.is_dir():
        return package
    if not package.is_file():
        sys.exit(f"{package} is not a tarball or a folder")
    with tarfile.open(package) as tar:
        # The "data" filter refuses links and paths that leave the folder (Python 3.12+; older versions have no filter).
        tar.extractall(scratch, **({"filter": "data"} if hasattr(tarfile, "data_filter") else {}))
    return scratch / "package"


def build_id(package):
    """A hash of every file the build is made of: the package, the page, the logo and the script of the samples."""
    digest = hashlib.sha256()
    for base in (package, SITE):
        for path in sorted(p for p in base.rglob("*") if p.is_file()):
            digest.update(str(path.relative_to(base)).encode())
            digest.update(path.read_bytes())
    digest.update(LOGO.read_bytes())
    digest.update(SAMPLES_SCRIPT.read_bytes())
    return digest.hexdigest()[:12]


def write_sizes(out, folder):
    """sizes.json: the size of each module's `.wasm` and of the fonts together, in bytes as they are on disk. The page
    shows a progress bar for each download and needs the total before the download ends; a server that compresses
    (GitHub Pages) sends a Content-Length of the compressed bytes, while the page counts the decoded ones."""
    package = out / folder
    fonts = json.loads((package / "fonts" / "manifest.json").read_text(encoding="utf-8"))["fonts"]
    sizes = {
        "modules": {name: (package / name / "glue_bg.wasm").stat().st_size for name in ("docx", "pptx", "xlsx")},
        "fonts": sum((package / "fonts" / font["file"]).stat().st_size for font in fonts),
    }
    (out / "sizes.json").write_text(json.dumps(sizes, indent=1) + "\n", encoding="utf-8")


def stamp_references(out, identifier):
    """The page's modules import each other by `./name.js`, and index.html names its script and its stylesheet: each
    reference gets `?v=<id>`, so that a build asks for URLs no earlier build used."""
    for path in out.glob("*.js"):
        text = path.read_text(encoding="utf-8")
        text = re.sub(r'((?:from\s+|import\s*\()\s*"\./[\w.-]+\.js)"', rf'\1?v={identifier}"', text)
        path.write_text(text, encoding="utf-8")
    index = out / "index.html"
    text = index.read_text(encoding="utf-8")
    text = re.sub(r'((?:src|href)="(?:app\.js|style\.css|logo\.svg|theme\.js))"', rf'\1?v={identifier}"', text)
    index.write_text(text, encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--package", type=Path, help="the tarball of a release, or a package folder (default: the newest in target/js-package)")
    parser.add_argument("--out", type=Path, default=ROOT / "target" / "site", help="where the site goes (default: target/site)")
    samples = parser.add_mutually_exclusive_group()
    samples.add_argument("--python", default=sys.executable, help="the interpreter that has `oxoffice` installed, for the samples (default: this one)")
    samples.add_argument("--samples", type=Path, help="a folder of samples already made (by this script, earlier), copied instead of made")
    parser.add_argument("--commit", default=os.environ.get("GITHUB_SHA", "local"), help="the commit the page files come from, shown in the footer")
    args = parser.parse_args()
    package = (args.package or default_package()).resolve()
    out = args.out.resolve()

    with tempfile.TemporaryDirectory(prefix="oxoffice-site-") as scratch:
        folder = unpack(package, Path(scratch))
        missing = [name for name in REQUIRED if not (folder / name).is_file()]
        if missing:
            sys.exit(f"{package} is not the JavaScript package: missing {', '.join(missing)}")
        identifier = build_id(folder)
        if out.exists():
            shutil.rmtree(out)
        shutil.copytree(SITE, out)
        shutil.copy(LOGO, out / "logo.svg")
        name = f"oxoffice-{identifier}"
        shutil.copytree(folder, out / name)
    version = json.loads((out / name / "package.json").read_text(encoding="utf-8"))["version"]
    write_sizes(out, name)
    (out / "build.json").write_text(json.dumps({"id": identifier, "version": version, "commit": args.commit}, indent=1) + "\n", encoding="utf-8")
    if args.samples:
        shutil.copytree(args.samples.resolve(), out / "samples")
    else:
        subprocess.run([args.python, "-I", str(SAMPLES_SCRIPT), str(out / "samples")], check=True)
    stamp_references(out, identifier)
    # The time of the build, on every file: a server that sends it as Last-Modified sends a new one with each build.
    now = time.time()
    for path in [out, *out.rglob("*")]:
        os.utime(path, (now, now))
    size = sum(path.stat().st_size for path in out.rglob("*") if path.is_file())
    print(f"{out}: build {identifier}, {size / (1024 * 1024):.1f} MiB (Pages limits a site to 1 GiB)")


if __name__ == "__main__":
    main()
