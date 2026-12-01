"""Install the packed JavaScript package into an empty project and use it from Node.js.

    python3 scripts/js_package_smoke.py [oxoffice-X.Y.Z.tgz]

Without an argument it takes the tarball that scripts/build_js_package.py wrote into target/js-package. It makes a
temporary project, installs the tarball with `npm install` as a user would (a file path stands for the release URL),
and runs scripts/js_package_smoke.mjs there: for each format, make or open a small file, edit it, save it, and render
it to a PDF that starts with `%PDF` and to page images. The release workflow runs it on the tarball it is about to
attach (specs/2026-12-01-javascript-package-and-demo.md). The script is Python's standard library only.
"""

import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def main():
    if len(sys.argv) > 2:
        sys.exit("usage: js_package_smoke.py [oxoffice-X.Y.Z.tgz]")
    if len(sys.argv) == 2:
        tarball = Path(sys.argv[1]).resolve()
    else:
        found = sorted((ROOT / "target" / "js-package").glob("oxoffice-*.tgz"))
        if not found:
            sys.exit("no tarball in target/js-package: run scripts/build_js_package.py first")
        tarball = found[-1]
    if not tarball.is_file():
        sys.exit(f"{tarball} is not a file")

    with tempfile.TemporaryDirectory(prefix="oxoffice-js-smoke-") as folder:
        project = Path(folder)
        (project / "package.json").write_text('{"name": "smoke", "private": true, "type": "module"}\n', encoding="utf-8")
        subprocess.run(["npm", "install", "--no-audit", "--no-fund", str(tarball)], cwd=project, check=True)
        script = project / "smoke.mjs"
        script.write_text((ROOT / "scripts" / "js_package_smoke.mjs").read_text(encoding="utf-8"), encoding="utf-8")
        subprocess.run(["node", "--version"], check=True)
        subprocess.run(["node", str(script)], cwd=project, check=True)


if __name__ == "__main__":
    main()
