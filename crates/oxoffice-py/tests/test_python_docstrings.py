"""Every public member of a checked format has a docstring, and the stub says what `help()` says."""

import importlib.util
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[3]

# The formats whose docstrings are complete. The pptx and docx pull requests add theirs once they have written
# the missing ones (see specs/2026-12-06-python-docstrings.md).
CHECKED = ["xlsx", "pptx"]


def tool():
    spec = importlib.util.spec_from_file_location("py_docstrings", ROOT / "scripts/py_docstrings.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


@pytest.mark.parametrize("fmt", CHECKED)
def test_every_public_member_has_one_docstring_in_the_rust_and_the_stub(fmt):
    found = tool().problems(fmt)
    assert not found, (
        f"{len(found)} docstring problem(s) in oxoffice.{fmt}. The source of a docstring is the /// comment on the "
        f"Rust item. Write the missing ones there, then: maturin develop -m crates/oxoffice-py/Cargo.toml && "
        f"python3 scripts/py_docstrings.py sync {fmt} && python3 scripts/gen_api_index.py\n" + "\n".join(found)
    )
