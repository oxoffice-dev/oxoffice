"""Assemble the demo site: the page of site/ with the JavaScript package inside it.

    python3 scripts/js_site.py [--package TARBALL_OR_FOLDER] [--out DIR] [--python PYTHON] [--commit SHA]

The package is the build a release attaches (`oxoffice-<version>.tgz`, from scripts/build_js_package.py) or its
`package` folder; by default the newest tarball in target/js-package. The site is written to DIR (target/site by
default), the page and its files at the root, the package under `oxoffice/`, which is the path the page imports from
(site/app.js). That folder is an internal path of the demo, not an address to import from. `sizes.json` beside the page
holds the size of each `.wasm` and of the fonts, for the progress bars of the downloads, and `build.json` the version
and the commit the page shows in its footer. The sample files of the page are made here, with the oxoffice Python
package (scripts/js_demo_samples.py, run by the interpreter of --python, which must have `oxoffice` installed: the
wheel of the release, or `maturin develop`), and none is committed. Serve it with
`python3 -m http.server -d target/site`. GitHub Pages serves the same folder (.github/workflows/pages.yml), so what
the maintainer previews is what is deployed. The script is Python's standard library only.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SITE = ROOT / "site"
LOGO = ROOT / "assets" / "logo.svg"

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


def write_sizes(out):
    """sizes.json: the size of each module's `.wasm` and of the fonts together, in bytes as they are on disk. The page
    shows a progress bar for each download and needs the total before the download ends; a server that compresses
    (GitHub Pages) sends a Content-Length of the compressed bytes, while the page counts the decoded ones."""
    package = out / "oxoffice"
    fonts = json.loads((package / "fonts" / "manifest.json").read_text(encoding="utf-8"))["fonts"]
    sizes = {
        "modules": {name: (package / name / "glue_bg.wasm").stat().st_size for name in ("docx", "pptx", "xlsx")},
        "fonts": sum((package / "fonts" / font["file"]).stat().st_size for font in fonts),
    }
    (out / "sizes.json").write_text(json.dumps(sizes, indent=1) + "\n", encoding="utf-8")


def write_samples(out, python):
    """The samples the page offers, made by the library into out/samples."""
    subprocess.run([python, "-I", str(ROOT / "scripts" / "js_demo_samples.py"), str(out / "samples")], check=True)


def write_build(out, commit):
    version = json.loads((out / "oxoffice" / "package.json").read_text(encoding="utf-8"))["version"]
    (out / "build.json").write_text(json.dumps({"version": version, "commit": commit}, indent=1) + "\n", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--package", type=Path, help="the tarball of a release, or a package folder (default: the newest in target/js-package)")
    parser.add_argument("--out", type=Path, default=ROOT / "target" / "site", help="where the site goes (default: target/site)")
    parser.add_argument("--python", default=sys.executable, help="the interpreter that has `oxoffice` installed, for the samples (default: this one)")
    parser.add_argument("--commit", default=os.environ.get("GITHUB_SHA", "local"), help="the commit the page files come from, shown in the footer")
    args = parser.parse_args()
    package = (args.package or default_package()).resolve()
    out = args.out.resolve()

    with tempfile.TemporaryDirectory(prefix="oxoffice-site-") as scratch:
        folder = unpack(package, Path(scratch))
        missing = [name for name in REQUIRED if not (folder / name).is_file()]
        if missing:
            sys.exit(f"{package} is not the JavaScript package: missing {', '.join(missing)}")
        if out.exists():
            shutil.rmtree(out)
        shutil.copytree(SITE, out)
        shutil.copy(LOGO, out / "logo.svg")
        shutil.copytree(folder, out / "oxoffice")
    write_sizes(out)
    write_build(out, args.commit)
    write_samples(out, args.python)
    size = sum(path.stat().st_size for path in out.rglob("*") if path.is_file())
    print(f"{out}: {size / (1024 * 1024):.1f} MiB (Pages limits a site to 1 GiB)")


if __name__ == "__main__":
    main()
