#!/usr/bin/env bash
# The crates that hold system tests (a `mod system` block in a test or a source
# file), as `-p` arguments of cargo: what the system legs of macOS and Windows
# build and what their cache is filled with (.github/workflows/ci.yml).
set -euo pipefail
cd "$(dirname "$0")/.."
grep -rlE '^[[:space:]]*mod system[[:space:]]*\{' crates --include='*.rs' | cut -d/ -f2 | sort -u | sed 's/^/-p /'
