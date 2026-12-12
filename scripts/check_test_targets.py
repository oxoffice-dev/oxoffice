#!/usr/bin/env python3
"""A crate whose library has `test = false` in its Cargo.toml builds no unit-test binary: nothing in its `src/` may be a test.

Most crates of the workspace hold no unit test; building a test binary for each of them costs compile time in every
test job (specs/2026-12-12-workspace-compile-cache.md). The price is that a `#[test]` added to such a crate would
never run, and nothing would say so: this check fails instead, telling to remove `test = false` from the crate.
"""
import re
import sys
import tomllib
from pathlib import Path

TEST = re.compile(r"#\[(?:[\w:]*::)?test\b|#\[cfg\([^\]]*\btest\b|#!\[cfg\([^\]]*\btest\b")


def main():
    bad = []
    skipped = 0
    for manifest in sorted(Path("crates").glob("*/Cargo.toml")):
        lib = tomllib.loads(manifest.read_text()).get("lib", {})
        if lib.get("test", True):
            continue
        skipped += 1
        for path in sorted((manifest.parent / "src").rglob("*.rs")):
            for n, line in enumerate(path.read_text().splitlines(), 1):
                if TEST.search(line):
                    bad.append(f"{path}:{n}: {line.strip()}")
    for entry in bad:
        print(f"::error file={entry.split(':')[0]},line={entry.split(':')[1]}::a test in a crate whose library has `test = false`, so it never runs: remove `test = false` from its Cargo.toml")
    if bad:
        sys.exit(1)
    print(f"{skipped} crates build no unit-test binary, none holds a test")


if __name__ == "__main__":
    main()
