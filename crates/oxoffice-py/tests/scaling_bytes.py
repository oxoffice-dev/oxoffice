"""The measure of the scaling tests (test_{docx,pptx,xlsx}_scaling.py): the bytes a call allocates.

A call whose cost does not depend on the size of the document allocates the same number of bytes in a small and in a
large one, and one that copies or walks the document allocates more as it grows. Unlike a clock, the count is the same
from one run to the next, whatever the load of the machine, so every call is checked on every commit.

The counter is the cargo feature `alloc-counter` of oxoffice-py: a counting global allocator and
`oxoffice._oxoffice.allocated() -> (bytes, allocations)`. It is built for these tests only (never a default feature,
never in a release, not in the stubs):

    maturin build --profile scaling -m crates/oxoffice-py/Cargo.toml --features alloc-counter -o dist

The scaling tests need a build without debug assertions too: a debug build checks every edit against a copy of the whole
document, so every call grows with it."""
import os

import pytest

CALLS = 3  # fresh targets a call is counted on in each document, the least counting (the first call of a freshly opened
# document pays a one-time read)
BUILD = "maturin build --profile scaling -m crates/oxoffice-py/Cargo.toml --features alloc-counter -o dist"


def _refuse(message):
    """Never pass silently: a failure under CI, a skip elsewhere."""
    if os.environ.get("CI"):
        pytest.fail(message, pytrace=False)
    pytest.skip(message)


def counter():
    """`allocated()` of the extension, or a failure (CI) or a skip that names the build command."""
    from oxoffice import _oxoffice

    allocated = getattr(_oxoffice, "allocated", None)
    if allocated is None:
        _refuse(f"this wheel has no allocation counter: build it with `{BUILD}`")
    import oxoffice.docx._native as native

    if native._debug_build:
        _refuse(f"the scaling tests need a build without debug assertions: `{BUILD}`")
    return allocated


def bytes_of(action, allocated):
    """The bytes `action()` allocates."""
    before = allocated()[0]
    action()
    return allocated()[0] - before


def least_bytes(readies, calls=CALLS):
    """The least number of bytes allocated by `calls` calls in each of `readies`, each a function of k that makes the
    k-th fresh target and returns the call to count. The documents take turns, as they did when the clock was the
    measure."""
    allocated = counter()
    best = [None] * len(readies)
    for k in range(calls):
        for i, ready in enumerate(readies):
            action = ready(k)
            spent = bytes_of(action, allocated)
            best[i] = spent if best[i] is None else min(best[i], spent)
    return best


def slope(small, large, units_small, units_large):
    """The bytes the call allocates for each unit (paragraph, row, slide, cell) the large document has more."""
    return (large - small) / (units_large - units_small)
