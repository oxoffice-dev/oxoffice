"""Shared pytest wiring of the Python tests.

The scaling tests (test_*_scaling.py) count the bytes every public mutating call allocates in a small and in a large
document (scaling_bytes.py). They need a wheel built without debug assertions and with the `alloc-counter` feature:
`maturin build --profile scaling --features alloc-counter`.

OXOFFICE_SHARD=I/N runs the I-th of N shards of the tests (the CI of pull requests and main runs them on parallel
runners, specs/2026-11-28-faster-pull-request-ci.md): each test goes to the shard its id's checksum picks, so the
shards' union is every test and a new test moves no other.
"""
import os
import threading
import zlib

import pytest


def shard():
    spec = os.environ.get("OXOFFICE_SHARD", "")
    if not spec:
        return None
    try:
        index, count = map(int, spec.split("/"))
        assert 1 <= index <= count
    except (ValueError, AssertionError):
        raise pytest.UsageError(f"OXOFFICE_SHARD={spec!r}: use I/N, with 1 <= I <= N") from None
    return index - 1, count


def in_shard(item, wanted):
    return wanted is None or zlib.crc32(item.nodeid.encode()) % wanted[1] == wanted[0]


def pytest_collection_modifyitems(config, items):
    wanted = shard()
    kept = [item for item in items if in_shard(item, wanted)]
    kept_ids = {id(item) for item in kept}
    config.hook.pytest_deselected(items=[item for item in items if id(item) not in kept_ids])
    items[:] = kept


# Unoptimised builds (the `ci` profile) need more stack for some PowerPoint
# edits than the 1 MiB of the Windows main thread. Each test runs on a thread
# with the 8 MiB the `oxoffice` command gives its own thread.
STACK = 8 * 1024 * 1024


@pytest.hookimpl(tryfirst=True)
def pytest_pyfunc_call(pyfuncitem):
    args = {name: pyfuncitem.funcargs[name] for name in pyfuncitem._fixtureinfo.argnames}
    raised = []

    def run():
        try:
            pyfuncitem.obj(**args)
        except BaseException as error:  # noqa: BLE001 - raised again on the main thread
            raised.append(error)

    previous = threading.stack_size(STACK)
    try:
        thread = threading.Thread(target=run)
        thread.start()
    finally:
        threading.stack_size(previous)
    thread.join()
    if raised:
        raise raised[0]
    return True
