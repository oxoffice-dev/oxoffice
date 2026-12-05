---
date: 2026-12-06
status: accepted
scope: python, docs
---

# python: one source for the docstrings of help() and of the stubs

## Context

Issue #910 item 2: a third to a half of the public members of the Python
classes had no docstring, so `help()` and editors said little. Docstrings
lived in two places that drifted: the `///` comments of the PyO3 bindings
(what `help()` reads, `__doc__` at runtime) and the hand-written
`_native.pyi` (what editors and `oxoffice <format> api` read). In xlsx, of 157
members that had both, 22 were identical.

## Decision

- **The source is the `///` comment on the Rust item** of a binding crate
  (a `#[pymethods]` function, a `#[getter]`, a field of a `get_all` or
  `#[pyo3(get)]` class, the `#[pyclass]`). Only the runtime can carry it:
  PyO3 method and property objects have a read-only `__doc__`, so the stubs
  cannot feed it. The text is reStructuredText (double backticks, `>>>` or
  `::` examples, as `docs/DEVELOPMENT.md` says), a first line that is one
  sentence of what it does or returns, units, and the trap when there is one
  (property or call, str or datetime, stale handle).
- **The stub docstring is a copy**, written by
  `python3 scripts/py_docstrings.py sync <format>` from the installed package
  (`maturin develop` first): it rewrites the docstring of every stub member
  turning `def f(...): ...` into a def with its
  docstring, deterministically (one line when it fits in 120 columns, else
  the text lines then the closing quotes). Then
  `python3 scripts/gen_api_index.py`.
- **A class defined in Rust** follows the same rule: its docstring is the
  `///` on the `#[pyclass]`, and `sync` writes it into the stub (adding one to
  a stub class that has none). `import` copies stub class docstrings too.
- **Layout**: a docstring of several lines has its closing quotes on a line of
  their own; one line stays on one line, however long. `sync` rewrites any
  docstring whose literal differs from that layout, so a second run changes
  nothing.
- **A class written in Python** (`Values`, `Diff`, the exceptions...) has its
  docstring in `__init__.py`, the one place, and is not checked by the guard.
- **Migration of a format whose stub was written by hand**:
  `python3 scripts/py_docstrings.py import <format>` writes the stub
  docstring of each member over its Rust comment (the stub text is the better
  one there); then write the missing ones in the Rust, rebuild, `sync`.
  Run it once per format; the pptx and docx pull requests do.
- **The guard** is `crates/oxoffice-py/tests/test_python_docstrings.py`. For
  each format in its `CHECKED` list it fails, with the regenerate command in
  its message, when a native class or one of its public members has no
  docstring or when a stub docstring differs from the runtime one. xlsx is checked now;
  pptx and docx add their name to `CHECKED` in their pull request, once their
  docstrings are complete.

## Consequences

- A docstring is written once, next to the code it describes, and the
  coverage script of the issue reads the same text `help()` shows.
- `BaseException.args` of the three exception classes stays undocumented (it
  is inherited and has no comment to give); the issue's script counts it.
- The Rust-only docs that existed in single-backtick markdown stay as they
  were: they are valid text, only the stub copies them.
