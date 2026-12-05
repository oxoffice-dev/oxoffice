"""Every public member of a checked format has a docstring, and the stub says what `help()` says."""

import importlib.util
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[3]

# The formats whose docstrings are complete. The pptx and docx pull requests add theirs once they have written
# the missing ones (see specs/2026-12-06-python-docstrings.md).
CHECKED = ["xlsx", "pptx", "docx"]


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


def test_a_raw_identifier_is_read_as_the_name_python_sees(tmp_path):
    module = tool()
    source = tmp_path / "src"
    source.mkdir()
    (source / "a.rs").write_text(
        '#[pyclass(name = "Thing")]\n'
        "pub struct PyThing {\n"
        "    r#type: u8,\n"
        "    #[pyo3(get)]\n"
        "    r#state: u8,\n"
        "}\n"
        "\n"
        "#[pymethods]\n"
        "impl PyThing {\n"
        "    #[getter]\n"
        "    fn r#kind(&self) -> u8 {\n"
        "        0\n"
        "    }\n"
        "\n"
        "    #[getter(r#type)]\n"
        "    fn kind_of(&self) -> u8 {\n"
        "        0\n"
        "    }\n"
        "}\n",
        encoding="utf-8",
    )
    module.RUST = {"raw": [str(source)]}
    module.ROOT = Path("/")
    members, _ = module.rust_items("raw")
    assert ("Thing", "kind") in members
    assert ("Thing", "type") in members
    assert ("Thing", "state") in members


@pytest.mark.parametrize("fmt", CHECKED)
def test_a_class_only_the_native_module_exports_is_checked_too(fmt):
    module = tool()
    declared = {name for name in module.native_classes(fmt) if not name.startswith("_")}
    assert declared <= set(module.runtime_classes(fmt)), "a class of _native.pyi is not walked"


def test_a_class_and_its_methods_in_different_files_are_matched_whatever_the_file_order(tmp_path):
    module = tool()
    source = tmp_path / "src"
    (source / "sub").mkdir(parents=True)
    # `sub/methods.rs` sorts before `thing.rs`, which holds the class: the methods are read first.
    (source / "sub" / "methods.rs").write_text(
        "#[pymethods]\nimpl PyThing {\n    #[getter]\n    fn size(&self) -> u8 {\n        0\n    }\n}\n",
        encoding="utf-8",
    )
    (source / "thing.rs").write_text(
        '#[pyclass(name = "Thing")]\npub struct PyThing {\n    inner: u8,\n}\n', encoding="utf-8"
    )
    module.RUST = {"split": [str(source)]}
    module.ROOT = Path("/")
    members, classes = module.rust_items("split")
    assert ("Thing", "size") in members
    assert "Thing" in classes
