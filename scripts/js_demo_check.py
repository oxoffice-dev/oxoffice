"""Open the demo page in a real browser and use it.

    python3 scripts/js_demo_check.py [--site DIR] [--channel chrome] [--executable PATH] [--playwright DIR]
                                     [--browser chromium|webkit|firefox] [--smoke] [--install-browser]

The site is the folder scripts/js_site.py wrote (target/site by default). It is served from a local server and opened
with Playwright and Chromium; scripts/js_demo_check.mjs then, in each of the three tabs, edits the sample, reads it
back, converts it to a PDF, draws the pages, saves the file and opens it again, and fails on a console error, a failed
request or a request that leaves the site. The release workflow runs it before it deploys the site, and the pull
requests that touch the page or the package run it too (.github/workflows/ci.yml).

Playwright is installed from npm into a temporary copy of scripts/js_demo_check/ (`playwright-core`, locked by its
package-lock.json with the integrity hash of every file, `npm ci --ignore-scripts`, no browser download). It needs a Chromium: Playwright's own (`npx playwright install chromium`), or an
installed Chrome (`--channel chrome`, which the GitHub runners have) or any Chromium executable (`--executable`).
With --browser webkit (Safari's engine) or firefox, run the short check (--smoke) after `--install-browser`, which
downloads that browser and the system libraries it needs through Playwright's own installer (the version the lock
file pins; the CI runners do it, nothing is installed on a developer machine unless asked). With --playwright, the folder of an existing project that has `playwright` or `playwright-core` installed is used
instead of installing it. The script is Python's standard library only.
"""

import argparse
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# package.json and package-lock.json of the check's tools (Playwright), locked.
TOOLS = ROOT / "scripts" / "js_demo_check"


def rebuild(site, scratch):
    """The same site again from a package whose Word glue and `.wasm` changed (a comment, and a custom section the
    module ignores): the check serves it where the first one was, to a browser that kept the first."""
    package = scratch / "package"
    shutil.copytree(next(site.glob("oxoffice-*")), package)
    glue = package / "docx" / "glue.js"
    glue.write_text(glue.read_text(encoding="utf-8") + "\n// rebuilt\n", encoding="utf-8")
    wasm = package / "docx" / "glue_bg.wasm"
    wasm.write_bytes(wasm.read_bytes() + bytes([0, 6, 5]) + b"stale")
    out = scratch / "rebuilt"
    subprocess.run(
        [sys.executable, str(ROOT / "scripts" / "js_site.py"), "--package", str(package), "--out", str(out), "--samples", str(site / "samples"), "--commit", "stale-test"],
        check=True,
    )
    return out


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--site", type=Path, default=ROOT / "target" / "site", help="the assembled site (default: target/site)")
    parser.add_argument("--channel", help="a browser installed on the machine, for Playwright: chrome, msedge, ...")
    parser.add_argument("--executable", type=Path, help="the path of a Chromium or Chrome executable")
    parser.add_argument("--playwright", type=Path, help="a folder whose node_modules has playwright or playwright-core")
    parser.add_argument("--browser", choices=["chromium", "webkit", "firefox"], default="chromium", help="the engine to run the page in")
    parser.add_argument("--smoke", action="store_true", help="the short check: the page starts, opens a sample of each format, runs a call")
    parser.add_argument("--install-browser", action="store_true", help="download the browser Playwright is about to use, with its system libraries")
    args = parser.parse_args()
    site = args.site.resolve()
    if not (site / "index.html").is_file() or not (site / "build.json").is_file():
        sys.exit(f"{site} is not an assembled site: run scripts/js_site.py first")
    flags = []
    if args.channel:
        flags += ["--channel", args.channel]
    if args.executable:
        flags += ["--executable", str(args.executable.resolve())]
    if args.browser != "chromium" or args.smoke:
        flags += ["--browser", args.browser]
    if args.smoke:
        flags += ["--smoke"]

    script = (ROOT / "scripts" / "js_demo_check.mjs").read_text(encoding="utf-8")
    with tempfile.TemporaryDirectory(prefix="oxoffice-js-demo-") as folder:
        project = args.playwright.resolve() if args.playwright else Path(folder)
        if not args.playwright:
            for name in ("package.json", "package-lock.json"):
                shutil.copy(TOOLS / name, project / name)
            subprocess.run(["npm", "ci", "--no-audit", "--no-fund", "--ignore-scripts"], cwd=project, check=True)
        if args.install_browser:
            installer = project / "node_modules" / "playwright-core" / "cli.js"
            subprocess.run(["node", str(installer), "install", "--with-deps", args.browser], cwd=project, check=True)
        # Run from the project: the script looks for Playwright from the working directory.
        runner = Path(folder) / "js_demo_check.mjs"
        runner.write_text(script, encoding="utf-8")
        if not args.smoke and args.browser == "chromium":
            flags += ["--rebuilt", str(rebuild(site, Path(folder)))]
        subprocess.run(["node", str(runner), str(site), *flags], cwd=project, check=True)


if __name__ == "__main__":
    main()
