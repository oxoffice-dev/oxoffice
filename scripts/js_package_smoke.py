"""Install the packed JavaScript package into an empty project and use it from Node.js.

    python3 scripts/js_package_smoke.py [oxoffice-X.Y.Z.tgz] [--reference-cli PATH]

Without a tarball it takes the one that scripts/build_js_package.py wrote into target/js-package. It makes a temporary
project, installs the tarball with `npm install` as a user would (a file path stands for the release URL), and runs
there scripts/js_package_smoke.mjs (Node.js entries: for each format, make or open a small file, edit it, save it,
render it to a PDF that starts with `%PDF` and to page images, with the fonts loaded once and only by a render) and
scripts/js_package_smoke_browser.mjs (the browser entries, with a `fetch` that serves the package).

With --reference-cli, the path of a native `oxoffice` executable (cargo build -p oxoffice-cli), the first script also
checks that the PDF of each format is byte for byte the PDF that executable makes with the fonts embedded in it. The
release workflow runs it on the tarball it is about to attach (specs/2026-12-01-javascript-package-and-demo.md). The
script is Python's standard library only.
"""

import argparse
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("tarball", nargs="?", type=Path, help="the packed package (default: the newest in target/js-package)")
    parser.add_argument("--reference-cli", type=Path, help="a native oxoffice executable to compare the PDFs with")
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

    with tempfile.TemporaryDirectory(prefix="oxoffice-js-smoke-") as folder:
        project = Path(folder)
        (project / "package.json").write_text('{"name": "smoke", "private": true, "type": "module"}\n', encoding="utf-8")
        subprocess.run(["npm", "install", "--no-audit", "--no-fund", str(tarball)], cwd=project, check=True)
        subprocess.run(["node", "--version"], check=True)
        for name in ("js_package_smoke.mjs", "js_package_smoke_browser.mjs"):
            script = project / name
            script.write_text((ROOT / "scripts" / name).read_text(encoding="utf-8"), encoding="utf-8")
            subprocess.run(["node", str(script)], cwd=project, check=True, env=env)


if __name__ == "__main__":
    main()
