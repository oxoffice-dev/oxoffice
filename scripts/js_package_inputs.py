"""List the directories of the workspace crates the JavaScript package is built from.

    python3 scripts/js_package_inputs.py

One path a line, relative to the repository: the three binding crates (`crates/oxoffice-{docx,pptx,xlsx}-wasm`) and every
workspace crate they depend on, directly or not (normal and build dependencies; a development dependency does not
reach the module). CI runs the package build, the smoke test and the browser check when a change touches one of them
(.github/workflows/ci.yml), so that a change in a core crate, which the bindings only call, still runs the module. The
script is Python's standard library only.
"""

import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BINDINGS = ("oxoffice-docx-wasm", "oxoffice-pptx-wasm", "oxoffice-xlsx-wasm")


def main():
    workspace = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    # The crates of the workspace, by name: their directory and the workspace crates they depend on.
    crates = {}
    for member in workspace["workspace"]["members"]:
        manifest = tomllib.loads((ROOT / member / "Cargo.toml").read_text(encoding="utf-8"))
        crates[manifest["package"]["name"]] = (member, manifest)

    def depends_on(manifest):
        found = set()
        tables = [manifest.get(key, {}) for key in ("dependencies", "build-dependencies")]
        for target in manifest.get("target", {}).values():
            tables += [target.get(key, {}) for key in ("dependencies", "build-dependencies")]
        for table in tables:
            found.update(name for name in table if name in crates)
        return found

    wanted, queue = set(), list(BINDINGS)
    while queue:
        name = queue.pop()
        if name in wanted:
            continue
        if name not in crates:
            sys.exit(f"{name} is not a crate of the workspace")
        wanted.add(name)
        queue.extend(depends_on(crates[name][1]))
    for name in sorted(wanted):
        print(crates[name][0])


if __name__ == "__main__":
    main()
