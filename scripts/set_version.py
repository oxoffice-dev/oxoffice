"""Set the one oxoffice version everywhere it is written.

Usage: python3 scripts/set_version.py 0.2.0

Updates `[workspace.package] version` and the `version` of every internal
crate in `[workspace.dependencies]`: an entry with a `path` to a crate that
takes the workspace version (`version.workspace = true`). A vendored
third-party crate (`vendor/`) keeps its own version. Crates and the Python
package read their version from the workspace, so nothing else needs to
change. Prints the files it changed, nothing when the version is already set.
"""

import re
import sys
from pathlib import Path

SEMVER = re.compile(r"^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$")


def takes_workspace_version(root: Path, line: str) -> bool:
    """Whether the `path` dependency on this line is a crate of this workspace."""
    path = re.search(r'path = "([^"]*)"', line)
    if path is None:
        return False
    manifest = (root / path.group(1) / "Cargo.toml").read_text(encoding="utf-8")
    return (
        re.search(r"^version\.workspace\s*=\s*true", manifest, re.MULTILINE) is not None
    )


def set_version(text: str, version: str, root: Path) -> str:
    out = []
    section = None
    for line in text.splitlines(keepends=True):
        header = re.match(r"^\[([^\]]+)\]\s*$", line)
        if header:
            section = header.group(1)
        elif section == "workspace.package" and re.match(r"^version\s*=", line):
            line = f'version = "{version}"\n'
        elif section == "workspace.dependencies" and takes_workspace_version(
            root, line
        ):
            line = re.sub(r'version = "[^"]*"', f'version = "{version}"', line)
        out.append(line)
    return "".join(out)


def main() -> None:
    if len(sys.argv) != 2 or not SEMVER.match(sys.argv[1]):
        sys.exit("usage: set_version.py X.Y.Z")
    root = Path(__file__).resolve().parent.parent
    path = root / "Cargo.toml"
    text = path.read_text(encoding="utf-8")
    new = set_version(text, sys.argv[1], root)
    if new != text:
        path.write_text(new, encoding="utf-8")
        print(path)


if __name__ == "__main__":
    main()
