"""The ``output`` page of the guide: each committed page is what ``scripts/gen_guide_output.py`` builds from the
commands run on the guide's sample files, and every command that prints ``--json`` is in its table or says why not."""

import importlib.util
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[3]
FORMATS = ("docx", "pptx", "xlsx")


@pytest.fixture(scope="module")
def gen():
    spec = importlib.util.spec_from_file_location("gen_guide_output", ROOT / "scripts/gen_guide_output.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


@pytest.mark.parametrize("fmt", FORMATS)
def test_the_output_page_is_built_from_what_the_commands_print(gen, fmt):
    committed = gen.committed(fmt)
    assert committed.read_text(encoding="utf-8") == gen.build(fmt), (
        f"{committed.relative_to(ROOT)} is out of date with what the commands print; "
        "regenerate it with: python3 scripts/gen_guide_output.py"
    )


@pytest.mark.parametrize("fmt", FORMATS)
def test_every_command_that_prints_json_is_in_the_table_or_skipped(gen, fmt):
    leaves = set(gen.json_leaves(fmt))
    listed = set(gen.TABLE[fmt]) | set(gen.SKIP[fmt])
    assert leaves - listed == set(), f"{fmt}: add to TABLE or SKIP in scripts/gen_guide_output.py"
    assert listed - leaves == set(), f"{fmt}: no such command with --json: remove from TABLE or SKIP"
    assert set(gen.TABLE[fmt]).isdisjoint(gen.SKIP[fmt])
    assert all(gen.SKIP[fmt].values()), "a skipped command says why"
