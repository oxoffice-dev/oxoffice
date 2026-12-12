"""List the paths whose change can break the JavaScript package, for the `scope` job of CI.

    python3 scripts/js_package_inputs.py

One path a line, relative to the repository: the three binding crates (`crates/oxoffice-{docx,pptx,xlsx}-wasm`), the
crate they share (`crates/oxoffice-wasm-support`) and the font files and list that `scripts/build_js_package.py` reads
directly. CI runs the package build, the smoke test and the browser check on a pull request only when it touches one of
them (.github/workflows/ci.yml); a crate the bindings merely depend on does not: the `WebAssembly` step of the `checks`
job compiles all of them for wasm32 on every pull request, and every push to main and the release run the whole
chain (specs/2026-12-12-javascript-chain-on-main.md). The script is Python's standard library only.
"""

import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BINDINGS = ("oxoffice-docx-wasm", "oxoffice-pptx-wasm", "oxoffice-xlsx-wasm")
SUPPORT = "crates/oxoffice-wasm-support"
# What scripts/build_js_package.py reads outside the binding crates: the font files and the list of them.
FONT_INPUTS = ("crates/oxoffice-layout/fonts", "crates/oxoffice-layout/src/bundled_fonts.rs")


def main():
    paths = [*(f"crates/{name}" for name in BINDINGS), SUPPORT, *FONT_INPUTS]
    missing = [path for path in paths if not (ROOT / path).exists()]
    if missing:
        sys.exit(f"not in the repository: {', '.join(missing)}")
    print("\n".join(sorted(paths)))


if __name__ == "__main__":
    main()
