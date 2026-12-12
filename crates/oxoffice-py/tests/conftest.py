"""Shared pytest wiring of the Python tests.

The scaling tests (test_*_scaling.py) count the bytes every public mutating call allocates in a small and in a large
document (scaling_bytes.py). They need a wheel built without debug assertions and with the `alloc-counter` feature:
`maturin build --profile scaling --features alloc-counter`.

OXOFFICE_SHARD=I/N runs the I-th of N shards of the tests (the CI of pull requests and main runs them on parallel
runners, specs/2026-11-28-faster-pull-request-ci.md): each test goes to the shard its id's checksum picks, so the
shards' union is every test and a new test moves no other.

`-m system` runs the tests that reach the operating system (the SYSTEM list below): what macOS and Windows run on
every commit, Linux running every test (specs/2026-12-11-one-suite-under-five-minutes.md).
"""
import os
import threading
import zlib

import pytest


# The test files that reach the operating system: files and paths, the command line as a process, the platform's
# dates, fonts and characters, the stack of a thread, the errors the system gives. A file that reaches the system in
# a new way is added here; a name that is no file is refused, so a rename cannot drop one unseen.
SYSTEM = (
    "test_core_property_dates.py", "test_docx_conversion_copies.py", "test_docx_diff.py", "test_docx_field_list.py",
    "test_error_messages.py", "test_limitations.py", "test_missing_glyphs.py", "test_non_xml_characters.py",
    "test_package_errors.py", "test_removed_content_parts.py", "test_render_left_out.py", "test_save.py",
    "test_small_thread_stack.py", "test_xlsx_edits.py", "test_xlsx_render.py", "test_xlsx_sheets.py",
    "test_xlsx_workbook.py",
)


def pytest_configure(config):
    config.addinivalue_line("markers", "system: reaches the operating system (macOS and Windows run these too)")
    here = os.path.dirname(os.path.abspath(__file__))
    missing = [name for name in SYSTEM if not os.path.isfile(os.path.join(here, name))]
    if missing:
        raise pytest.UsageError(f"SYSTEM in conftest.py names no file: {', '.join(missing)}")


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


@pytest.hookimpl(tryfirst=True)
def pytest_collection_modifyitems(config, items):
    for item in items:
        if item.path.name in SYSTEM:
            item.add_marker(pytest.mark.system)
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
