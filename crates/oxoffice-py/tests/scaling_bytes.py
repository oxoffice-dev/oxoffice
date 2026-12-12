"""The measure of the scaling tests (test_{docx,pptx,xlsx}_scaling.py): the bytes a call allocates.

A call whose cost does not depend on the size of the document allocates the same number of bytes in a small and in a
large one, and one that copies or walks the document allocates more as it grows. Unlike a clock, the count is the same
from one run to the next, whatever the load of the machine, so every call is checked on every commit.

The counter is the cargo feature `alloc-counter` of oxoffice-py: a counting global allocator and
`oxoffice._oxoffice.allocated() -> (bytes, allocations)`. It is built for these tests only (never a default feature,
never in a release, not in the stubs):

    maturin build --profile scaling -m crates/oxoffice-py/Cargo.toml --features alloc-counter -o dist

The scaling tests need a build without debug assertions too: a debug build checks every edit against a copy of the whole
document, so every call grows with it.

What the count does not see is a cost that grows in time and allocates nothing (a loop over every paragraph). The timed
mode covers it: `OXOFFICE_SCALING=timed pytest -n 0 ...` also asserts, in the same tests, the wall-clock criterion the
timed tests had (a ratio plus a floor, on the least of the calls), on documents 16 times the small one (docx). It is
for a sequential run on a quiet runner (the release gate, full-checks.yml): a clock does not hold on a loaded machine
or under xdist. Unset, only the counts are checked, on every commit."""
import os
import statistics
import time
from typing import NamedTuple

import pytest

CALLS = 3  # fresh targets a call is counted on in each document, the least counting (the first call of a freshly opened
# document pays a one-time read)
BUILD = "maturin build --profile scaling -m crates/oxoffice-py/Cargo.toml --features alloc-counter -o dist"
MODE = os.environ.get("OXOFFICE_SCALING", "")
if MODE not in ("", "timed"):
    raise pytest.UsageError(f"OXOFFICE_SCALING={MODE!r}: use timed, or leave it unset")
TIMED = MODE == "timed"


class Cost(NamedTuple):
    bytes: int  # the least over the calls
    first: int  # the bytes of the first call, which the least hides
    seconds: float  # the least over the calls
    each: tuple = ()  # the bytes of every call, in order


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


def cost_of(action, allocated):
    """The bytes and the seconds of `action()`."""
    before, start = allocated()[0], time.perf_counter()
    action()
    seconds = time.perf_counter() - start
    return allocated()[0] - before, seconds


def measure(readies, calls=CALLS):
    """The Cost of `calls` calls in each of `readies`, each a function of k that makes the k-th fresh target and returns
    the call to count. The documents take turns, so that a change of the machine's load hits all of them."""
    allocated = counter()
    costs = [None] * len(readies)
    for k in range(calls):
        for i, ready in enumerate(readies):
            spent, seconds = cost_of(ready(k), allocated)
            old = costs[i]
            costs[i] = Cost(spent, spent, seconds, (spent,)) if old is None else Cost(
                min(old.bytes, spent), old.first, min(old.seconds, seconds), old.each + (spent,))
    return costs


def slope(small, large, units_small, units_large):
    """The bytes the call allocates for each unit (paragraph, row, slide, cell) the large document has more."""
    return (large.bytes - small.bytes) / (units_large - units_small)


def paired_slope(small, large, units_small, units_large):
    """The median, over k, of the bytes the k-th call allocates for each unit the large document has more: calls of the
    same rank are compared, where their targets grow alike, and a one-time cost (a table that doubles) that lands on
    one call of one document does not count."""
    paired = (large - small for small, large in zip(small.each, large.each))
    return statistics.median(paired) / (units_large - units_small)


def check_growth(name, per_unit, bound, ceiling=None, what="unit"):
    """`per_unit` bytes for each `what` added against `bound`. A call with a `ceiling` is known to grow: over the bound
    and under the ceiling it is an expected failure; under the bound it has become flat (remove it from the set); over
    the ceiling it got worse. fail() and xfail() are not assertions, so one cannot swallow the other."""
    message = f"{name}: {per_unit:.0f} bytes for each {what} added"
    if ceiling is None:
        assert per_unit <= bound, f"{message}, over {bound}"
    elif per_unit <= bound:
        pytest.fail(f"{message}: no longer over {bound}, remove it from the set of the growing calls")
    elif per_unit > ceiling:
        pytest.fail(f"{message}, over the ceiling {ceiling} of its route")
    else:
        pytest.xfail(f"{message}, known to grow (ceiling {ceiling})")


def check_first(name, small, large, linear):
    """The first call at the large size allocates under `linear` times the first call at the small size: a first call
    that grows faster than the document, which the least of the calls hides."""
    assert large.first <= linear * small.first, (
        f"{name}: first call {large.first} bytes at the large size, {small.first} at the small one")


def assert_time(name, small, large, ratio, floor_ms, known=()):
    """Timed mode only: the least time at the large size under `ratio` times the small one plus `floor_ms`. A name of
    `known` is a call that fails on time and passes on bytes: an expected failure here, which fails once it is fast."""
    if not TIMED:
        return
    s, l = small.seconds * 1000, large.seconds * 1000
    message = f"{name}: {l:.2f} ms at the large size, {s:.2f} ms at the small one ({l / max(s, 1e-9):.1f} times)"
    if name not in known:
        assert l < ratio * s + floor_ms, message
    elif l < ratio * s + floor_ms:
        pytest.fail(f"{message}: no longer slow, remove it from the known slow calls")
    else:
        pytest.xfail(f"{message}: {known[name]}")
